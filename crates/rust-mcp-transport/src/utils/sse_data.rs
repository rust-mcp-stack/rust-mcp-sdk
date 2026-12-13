use bytes::{Bytes, BytesMut};

/// Accumulates the `data` fields of one SSE event.
///
/// The first LF-terminated value is kept as a zero-copy [`Bytes`] slice of the
/// framed line. A second value promotes the buffer to [`BytesMut`] and joins
/// values with `\n`, matching the SSE dispatch algorithm.
#[derive(Debug, Default)]
pub(crate) struct SseDataBuffer {
    /// Fast path: one `<value>\n` slice borrowed from the framed line.
    single: Option<Bytes>,
    /// Slow path: values joined with `\n`, always ending in `\n`.
    joined: BytesMut,
    /// Set after the payload exceeds the caller's cap.
    discarding: bool,
}

impl SseDataBuffer {
    /// Appends one non-empty `data` value.
    ///
    /// `value_start` is the offset of `value` within `line` (the full framed
    /// line, including its terminator). When the value is the last content
    /// before an LF, `line[value_start..]` is exactly `value + "\n"`, so the
    /// slice can be retained without copying.
    ///
    /// Empty values are ignored: they must not add a blank line to the payload.
    ///
    /// Returns `true` when this call started discarding because the joined
    /// payload would exceed `max_bytes`. The caller should drop the whole
    /// event and must call [`Self::clear`] before the next one.
    pub(crate) fn push(
        &mut self,
        line: &Bytes,
        value_start: usize,
        value: &[u8],
        max_bytes: usize,
    ) -> bool {
        if self.discarding || value.is_empty() {
            return false;
        }

        let projected = if let Some(single) = &self.single {
            // `single` already contains its trailing `\n`; the new value adds
            // itself plus one separator newline.
            single.len().saturating_add(value.len()).saturating_add(1)
        } else {
            self.joined
                .len()
                .saturating_add(value.len())
                .saturating_add(1)
        };
        if projected > max_bytes {
            self.discard();
            return true;
        }

        if let Some(single) = self.single.take() {
            // Second data line: promote the fast-path slice into the joined
            // buffer. `single` ends in `\n`; that newline is the separator.
            self.joined.reserve(projected);
            self.joined.extend_from_slice(&single[..single.len() - 1]);
            self.joined.extend_from_slice(b"\n");
            self.joined.extend_from_slice(value);
            self.joined.extend_from_slice(b"\n");
            return false;
        }

        if !self.joined.is_empty() {
            self.joined.reserve(value.len() + 1);
            self.joined.extend_from_slice(value);
            self.joined.extend_from_slice(b"\n");
            return false;
        }

        // First data line. When it is LF-terminated, the source line already is
        // exactly `value + '\n'`, so retain a zero-copy slice of it. CR and
        // CRLF endings need normalization, so they take the copying path.
        let value_end = value_start + value.len();
        if line.last() == Some(&b'\n') && value_end + 1 == line.len() {
            self.single = Some(line.slice(value_start..));
        } else {
            self.joined.reserve(value.len() + 1);
            self.joined.extend_from_slice(value);
            self.joined.extend_from_slice(b"\n");
        }
        false
    }

    /// Takes the payload, normalized to exactly one trailing `\n`, or `None`
    /// when there is no data (or the event was discarded for exceeding the cap).
    pub(crate) fn take(&mut self) -> Option<Bytes> {
        if self.discarding {
            return None;
        }
        if let Some(single) = self.single.take() {
            return Some(single);
        }
        if self.joined.is_empty() {
            None
        } else {
            Some(std::mem::take(&mut self.joined).freeze())
        }
    }

    /// Clears all values and the discarding flag.
    pub(crate) fn clear(&mut self) {
        self.single = None;
        self.joined.clear();
        self.discarding = false;
    }

    fn discard(&mut self) {
        self.single = None;
        self.joined.clear();
        self.discarding = true;
    }

    #[cfg(test)]
    pub(crate) fn is_discarding(&self) -> bool {
        self.discarding
    }

    #[cfg(test)]
    pub(crate) fn buffered_len(&self) -> usize {
        self.single.as_ref().map_or(self.joined.len(), Bytes::len)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pushes a raw `data:` line through the same split the parsers use.
    fn push(state: &mut SseDataBuffer, line: &'static [u8], max: usize) -> bool {
        let line = Bytes::from_static(line);
        let content = crate::utils::strip_line_ending_bytes(&line);
        let (name, value) = crate::utils::split_sse_field_bytes(content);
        assert_eq!(name, b"data");
        let value_start = content.len() - value.len();
        state.push(&line, value_start, value, max)
    }

    #[test]
    fn single_lf_line_is_zero_copy() {
        let line = Bytes::from_static(b"data: hello\n");
        let value_ptr = line[6..].as_ptr();
        let mut state = SseDataBuffer::default();

        assert!(!state.push(&line, 6, b"hello", 1024));
        let data = state.take().expect("data");

        assert_eq!(data.as_ref(), b"hello\n");
        assert_eq!(data.as_ptr(), value_ptr, "data was copied");
    }

    #[test]
    fn crlf_is_normalized_to_lf() {
        let mut state = SseDataBuffer::default();

        assert!(!push(&mut state, b"data: hello\r\n", 1024));
        let data = state.take().expect("data");

        assert_eq!(data.as_ref(), b"hello\n");
        assert!(!data.contains(&b'\r'));
    }

    #[test]
    fn cr_only_is_normalized_to_lf() {
        let mut state = SseDataBuffer::default();

        assert!(!push(&mut state, b"data: hello\r", 1024));
        let data = state.take().expect("data");

        assert_eq!(data.as_ref(), b"hello\n");
    }

    #[test]
    fn joins_multiple_values() {
        let mut state = SseDataBuffer::default();

        assert!(!push(&mut state, b"data: a\n", 1024));
        assert!(!push(&mut state, b"data: b\r\n", 1024));
        assert!(!push(&mut state, b"data: c\r", 1024));
        let data = state.take().expect("data");

        assert_eq!(data.as_ref(), b"a\nb\nc\n");
    }

    #[test]
    fn empty_values_do_not_add_newlines() {
        let mut state = SseDataBuffer::default();

        assert!(!push(&mut state, b"data:\n", 1024));
        assert!(!push(&mut state, b"data: a\n", 1024));
        assert!(!push(&mut state, b"data:\n", 1024));
        let data = state.take().expect("data");

        assert_eq!(data.as_ref(), b"a\n");
    }

    #[test]
    fn no_data_returns_none() {
        let mut state = SseDataBuffer::default();
        assert!(state.take().is_none());
    }

    #[test]
    fn oversized_joined_value_discards_and_recovers_after_clear() {
        let mut state = SseDataBuffer::default();
        let max = 8;

        assert!(!push(&mut state, b"data: 1234\n", max));
        // 5 (first value + LF) + 4 (value) + 1 (separator LF) = 10 > 8.
        assert!(push(&mut state, b"data: 5678\n", max));
        assert!(state.is_discarding());
        assert!(state.take().is_none());

        state.clear();
        assert!(!state.is_discarding());
        assert!(!push(&mut state, b"data: ok\n", max));
        assert_eq!(state.take().as_deref(), Some(b"ok\n".as_ref()));
    }

    #[test]
    fn buffered_len_tracks_the_payload() {
        let mut state = SseDataBuffer::default();

        assert_eq!(state.buffered_len(), 0);
        push(&mut state, b"data: a\n", 1024);
        assert_eq!(state.buffered_len(), 2);
        push(&mut state, b"data: b\n", 1024);
        assert_eq!(state.buffered_len(), 4);
    }
}
