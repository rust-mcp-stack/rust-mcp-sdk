use bytes::{Bytes, BytesMut};

use super::find_line_terminator;

const BUFFER_CAPACITY: usize = 1024;

/// A size-bounded line framer for SSE streams.
///
/// Lines may end in `CRLF`, `CR`, or `LF`, per the WHATWG SSE grammar.
/// Oversized lines are dropped through the next line terminator.
#[derive(Debug)]
pub(crate) struct SseLineFramer {
    buffer: BytesMut,
    pending: Bytes,
    max_buffer_bytes: usize,
    discarding: bool,
    /// Set when a line is terminated by a CR that ends the current chunk. The
    /// next chunk may start with the LF of a CRLF pair; that LF belongs to the
    /// previous terminator and must not start a new line.
    skip_lf: bool,
}

pub(crate) enum NextLine {
    Line(Bytes),
    Overflow,
    NeedMore,
}

impl SseLineFramer {
    pub(crate) fn new(max_buffer_bytes: usize) -> Self {
        Self {
            buffer: BytesMut::with_capacity(BUFFER_CAPACITY.min(max_buffer_bytes)),
            pending: Bytes::new(),
            max_buffer_bytes,
            discarding: false,
            skip_lf: false,
        }
    }

    pub(crate) fn reset(&mut self) {
        self.buffer.clear();
        self.pending = Bytes::new();
        self.discarding = false;
        self.skip_lf = false;
    }

    pub(crate) fn push(&mut self, chunk: Bytes) {
        debug_assert!(
            self.pending.is_empty(),
            "SseLineFramer::push called before the previous chunk was drained"
        );
        self.pending = chunk;
    }

    #[cfg(test)]
    pub(crate) fn buffered_len(&self) -> usize {
        self.buffer.len()
    }

    #[cfg(feature = "streamable-http-client")]
    pub(crate) fn max_buffer_bytes(&self) -> usize {
        self.max_buffer_bytes
    }

    pub(crate) fn next_line(&mut self) -> NextLine {
        loop {
            if self.skip_lf {
                if self.pending.is_empty() {
                    return NextLine::NeedMore;
                }
                if self.pending[0] == b'\n' {
                    self.pending = self.pending.slice(1..);
                }
                self.skip_lf = false;
            }

            if self.pending.is_empty() {
                return NextLine::NeedMore;
            }

            if self.discarding {
                if let Some((pos, term_len)) = find_line_terminator(&self.pending) {
                    let trailing_cr = is_trailing_cr(&self.pending, pos, term_len);
                    self.pending = self.pending.slice(pos + term_len..);
                    self.discarding = false;
                    self.skip_lf = trailing_cr;
                    continue;
                }
                self.pending = Bytes::new();
                return NextLine::NeedMore;
            }

            if let Some((pos, term_len)) = find_line_terminator(&self.pending) {
                let line_len = pos + term_len;
                let trailing_cr = is_trailing_cr(&self.pending, pos, term_len);

                if self.buffer.len().saturating_add(line_len) > self.max_buffer_bytes {
                    self.buffer.clear();
                    self.pending = self.pending.slice(line_len..);
                    self.skip_lf = trailing_cr;
                    return NextLine::Overflow;
                }

                if self.buffer.is_empty() {
                    let line = self.pending.split_to(line_len);
                    self.skip_lf = trailing_cr;
                    return NextLine::Line(line);
                }

                let prefix = self.pending.split_to(line_len);
                self.buffer.extend_from_slice(&prefix);
                self.skip_lf = trailing_cr;
                return NextLine::Line(self.buffer.split().freeze());
            }

            if self.buffer.len().saturating_add(self.pending.len()) > self.max_buffer_bytes {
                self.buffer.clear();
                self.pending = Bytes::new();
                self.discarding = true;
                return NextLine::Overflow;
            }

            self.buffer.extend_from_slice(&self.pending);
            self.pending = Bytes::new();
            return NextLine::NeedMore;
        }
    }
}

/// True when the terminator at `pos` is a CR that ends the slice, meaning the
/// next chunk may begin with the LF of a CRLF pair.
fn is_trailing_cr(bytes: &[u8], pos: usize, term_len: usize) -> bool {
    term_len == 1 && bytes.get(pos) == Some(&b'\r') && pos + 1 == bytes.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drain(framer: &mut SseLineFramer) -> (Vec<Bytes>, usize) {
        let mut lines = Vec::new();
        let mut overflows = 0;
        loop {
            match framer.next_line() {
                NextLine::Line(line) => lines.push(line),
                NextLine::Overflow => overflows += 1,
                NextLine::NeedMore => break,
            }
        }
        (lines, overflows)
    }

    fn push_and_drain(framer: &mut SseLineFramer, chunk: &[u8]) -> (Vec<Bytes>, usize) {
        framer.push(Bytes::copy_from_slice(chunk));
        drain(framer)
    }

    #[test]
    fn yields_a_complete_line() {
        let mut framer = SseLineFramer::new(64);
        let (lines, overflows) = push_and_drain(&mut framer, b"data: hello\n");

        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].as_ref(), b"data: hello\n");
        assert_eq!(overflows, 0);
        assert_eq!(framer.buffered_len(), 0);
    }

    #[test]
    fn yields_multiple_lines_in_order() {
        let mut framer = SseLineFramer::new(64);
        let (lines, overflows) = push_and_drain(&mut framer, b"a\nb\nc\n");

        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].as_ref(), b"a\n");
        assert_eq!(lines[1].as_ref(), b"b\n");
        assert_eq!(lines[2].as_ref(), b"c\n");
        assert_eq!(overflows, 0);
    }

    #[test]
    fn joins_a_line_split_across_chunks() {
        let mut framer = SseLineFramer::new(64);
        let (first, overflows) = push_and_drain(&mut framer, b"data: 12");
        assert!(first.is_empty());
        assert_eq!(overflows, 0);
        assert_eq!(framer.buffered_len(), 8);

        let (second, overflows) = push_and_drain(&mut framer, b"3\n");
        assert_eq!(second.len(), 1);
        assert_eq!(second[0].as_ref(), b"data: 123\n");
        assert_eq!(overflows, 0);
        assert_eq!(framer.buffered_len(), 0);
    }

    #[test]
    fn accepts_a_line_exactly_at_the_cap() {
        let mut framer = SseLineFramer::new(6);
        let (lines, overflows) = push_and_drain(&mut framer, b"12345\n");

        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].as_ref(), b"12345\n");
        assert_eq!(overflows, 0);
    }

    #[test]
    fn drops_a_line_one_byte_over_the_cap() {
        let mut framer = SseLineFramer::new(5);
        let (lines, overflows) = push_and_drain(&mut framer, b"12345\n");

        assert!(lines.is_empty());
        assert_eq!(overflows, 1);
        assert_eq!(framer.buffered_len(), 0);
    }

    #[test]
    fn recovers_after_an_oversized_line_with_a_newline() {
        let mut framer = SseLineFramer::new(8);
        let (lines, overflows) = push_and_drain(&mut framer, b"toolong!!\nok\n");

        assert_eq!(overflows, 1);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].as_ref(), b"ok\n");
        assert_eq!(framer.buffered_len(), 0);
    }

    #[test]
    fn recovers_after_an_oversized_line_without_a_newline() {
        let mut framer = SseLineFramer::new(8);
        let (lines, overflows) = push_and_drain(&mut framer, b"toolong!!");
        assert!(lines.is_empty());
        assert_eq!(overflows, 1);

        let (lines, overflows) = push_and_drain(&mut framer, b"tail\nok\n");
        assert_eq!(overflows, 0);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].as_ref(), b"ok\n");
        assert_eq!(framer.buffered_len(), 0);
    }

    #[test]
    fn discards_until_newline_after_a_split_oversized_line() {
        let mut framer = SseLineFramer::new(8);
        let (lines, overflows) = push_and_drain(&mut framer, b"toolong");
        assert!(lines.is_empty());
        assert_eq!(overflows, 0);
        assert_eq!(framer.buffered_len(), 7);

        let (lines, overflows) = push_and_drain(&mut framer, b"tail");
        assert!(lines.is_empty());
        assert_eq!(overflows, 1);
        assert_eq!(framer.buffered_len(), 0);

        let (lines, overflows) = push_and_drain(&mut framer, b"\nok\n");
        assert_eq!(overflows, 0);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].as_ref(), b"ok\n");
    }

    #[test]
    fn empty_chunk_needs_more_data() {
        let mut framer = SseLineFramer::new(8);
        let (lines, overflows) = push_and_drain(&mut framer, b"");

        assert!(lines.is_empty());
        assert_eq!(overflows, 0);
        assert_eq!(framer.buffered_len(), 0);
    }

    #[test]
    fn reset_clears_buffered_and_discarding_state() {
        let mut framer = SseLineFramer::new(8);
        let (lines, overflows) = push_and_drain(&mut framer, b"toolong!!");
        assert!(lines.is_empty());
        assert_eq!(overflows, 1);

        framer.reset();
        assert_eq!(framer.buffered_len(), 0);

        let (lines, overflows) = push_and_drain(&mut framer, b"ok\n");
        assert_eq!(overflows, 0);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].as_ref(), b"ok\n");
    }

    #[test]
    fn repeated_oversized_pushes_stay_bounded() {
        let mut framer = SseLineFramer::new(8);
        for _ in 0..100 {
            framer.push(Bytes::from_static(b"oversized"));
            let (lines, _) = drain(&mut framer);
            assert!(lines.is_empty());
            assert!(framer.buffered_len() <= 8);
        }

        let (lines, overflows) = push_and_drain(&mut framer, b"\nok\n");
        assert_eq!(overflows, 0);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].as_ref(), b"ok\n");
    }

    #[test]
    fn zero_cap_drops_non_empty_lines_without_panicking() {
        let mut framer = SseLineFramer::new(0);
        let (lines, overflows) = push_and_drain(&mut framer, b"\n");

        assert!(lines.is_empty());
        assert_eq!(overflows, 1);
        assert_eq!(framer.buffered_len(), 0);
    }

    #[test]
    fn preserves_non_utf8_bytes() {
        let mut framer = SseLineFramer::new(8);
        let (lines, overflows) = push_and_drain(&mut framer, b"\xff\n");

        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].as_ref(), b"\xff\n");
        assert_eq!(overflows, 0);
    }

    #[test]
    fn yields_many_tiny_lines_one_at_a_time() {
        let mut framer = SseLineFramer::new(128 * 1024);
        let input = b"\n".repeat(10_000);
        framer.push(Bytes::from(input));

        let mut count = 0;
        loop {
            match framer.next_line() {
                NextLine::Line(line) => {
                    assert_eq!(line.as_ref(), b"\n");
                    count += 1;
                }
                NextLine::Overflow => panic!("unexpected overflow"),
                NextLine::NeedMore => break,
            }
        }

        assert_eq!(count, 10_000);
        assert_eq!(framer.buffered_len(), 0);
    }

    #[test]
    fn yields_a_cr_terminated_line() {
        let mut framer = SseLineFramer::new(64);
        let (lines, overflows) = push_and_drain(&mut framer, b"data: hi\r");

        assert_eq!(overflows, 0);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].as_ref(), b"data: hi\r");
        assert_eq!(framer.buffered_len(), 0);
    }

    #[test]
    fn yields_a_crlf_line() {
        let mut framer = SseLineFramer::new(64);
        let (lines, overflows) = push_and_drain(&mut framer, b"data: hi\r\n");

        assert_eq!(overflows, 0);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].as_ref(), b"data: hi\r\n");
        assert_eq!(framer.buffered_len(), 0);
    }

    #[test]
    fn crlf_is_a_single_terminator() {
        let mut framer = SseLineFramer::new(64);
        let (lines, overflows) = push_and_drain(&mut framer, b"a\r\nb\r\n");

        assert_eq!(overflows, 0);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].as_ref(), b"a\r\n");
        assert_eq!(lines[1].as_ref(), b"b\r\n");
    }

    #[test]
    fn cr_at_chunk_boundary_then_lf() {
        let mut framer = SseLineFramer::new(64);

        let (lines, overflows) = push_and_drain(&mut framer, b"data: hi\r");
        assert_eq!(overflows, 0);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].as_ref(), b"data: hi\r");

        // The LF completing the CRLF pair must not start a new line.
        let (lines, overflows) = push_and_drain(&mut framer, b"\n");
        assert_eq!(overflows, 0);
        assert!(lines.is_empty());

        let (lines, overflows) = push_and_drain(&mut framer, b"next\n");
        assert_eq!(overflows, 0);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].as_ref(), b"next\n");
    }

    #[test]
    fn cr_at_chunk_boundary_then_non_lf() {
        let mut framer = SseLineFramer::new(64);

        let (lines, _) = push_and_drain(&mut framer, b"data: hi\r");
        assert_eq!(lines.len(), 1);

        let (lines, overflows) = push_and_drain(&mut framer, b"data: x\n");
        assert_eq!(overflows, 0);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].as_ref(), b"data: x\n");
    }

    #[test]
    fn bare_cr_blank_line_is_yielded() {
        let mut framer = SseLineFramer::new(64);
        let (lines, overflows) = push_and_drain(&mut framer, b"data: hi\r\r");

        assert_eq!(overflows, 0);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].as_ref(), b"data: hi\r");
        assert_eq!(lines[1].as_ref(), b"\r");
    }

    #[test]
    fn recovers_after_oversized_cr_line() {
        let mut framer = SseLineFramer::new(8);
        let (lines, overflows) = push_and_drain(&mut framer, b"toolong!\rok\r");

        assert_eq!(overflows, 1);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].as_ref(), b"ok\r");
        assert_eq!(framer.buffered_len(), 0);
    }

    #[test]
    fn recovers_after_oversized_crlf_line() {
        let mut framer = SseLineFramer::new(8);
        let (lines, overflows) = push_and_drain(&mut framer, b"toolong!\r\nok\r\n");

        assert_eq!(overflows, 1);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].as_ref(), b"ok\r\n");
        assert_eq!(framer.buffered_len(), 0);
    }

    #[test]
    fn reset_clears_skip_lf() {
        let mut framer = SseLineFramer::new(64);

        let (lines, _) = push_and_drain(&mut framer, b"a\r");
        assert_eq!(lines.len(), 1);

        framer.reset();

        let (lines, overflows) = push_and_drain(&mut framer, b"\nb\n");
        assert_eq!(overflows, 0);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].as_ref(), b"\n");
        assert_eq!(lines[1].as_ref(), b"b\n");
    }

    #[test]
    fn zero_cap_with_cr_does_not_panic() {
        let mut framer = SseLineFramer::new(0);
        let (lines, overflows) = push_and_drain(&mut framer, b"\r");

        assert!(lines.is_empty());
        assert_eq!(overflows, 1);
        assert_eq!(framer.buffered_len(), 0);
    }

    #[test]
    fn buffered_line_with_cr_at_chunk_boundary() {
        let mut framer = SseLineFramer::new(1024);

        // First chunk buffers a partial line.
        let (lines, overflows) = push_and_drain(&mut framer, b"data: hi");
        assert_eq!(overflows, 0);
        assert!(lines.is_empty());
        assert_eq!(framer.buffered_len(), 8);

        // Second chunk completes the line with a CR at the very end, so the
        // line is flushed and skip_lf is armed while the buffer was non-empty.
        let (lines, overflows) = push_and_drain(&mut framer, b" there\r");
        assert_eq!(overflows, 0);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].as_ref(), b"data: hi there\r");

        // The LF of the split CRLF pair is swallowed.
        let (lines, overflows) = push_and_drain(&mut framer, b"\n");
        assert_eq!(overflows, 0);
        assert!(lines.is_empty());

        // The real blank line that follows is still delivered.
        let (lines, overflows) = push_and_drain(&mut framer, b"\n");
        assert_eq!(overflows, 0);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].as_ref(), b"\n");
    }

    #[test]
    fn oversized_cr_at_chunk_boundary_swallows_lf() {
        let mut framer = SseLineFramer::new(8);

        // The CR of an oversized CRLF line is the last byte of this chunk.
        let (lines, overflows) = push_and_drain(&mut framer, b"toolong!\r");
        assert!(lines.is_empty());
        assert_eq!(overflows, 1);

        // The LF completing the CRLF pair must not surface as a blank line.
        let (lines, overflows) = push_and_drain(&mut framer, b"\n");
        assert_eq!(overflows, 0);
        assert!(lines.is_empty());

        let (lines, overflows) = push_and_drain(&mut framer, b"ok\n");
        assert_eq!(overflows, 0);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].as_ref(), b"ok\n");
    }
}
