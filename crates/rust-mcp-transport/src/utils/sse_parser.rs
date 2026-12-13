use bytes::Bytes;

use super::{
    split_sse_field_bytes, strip_line_ending_bytes, strip_utf8_bom, trim_unicode_slice, NextLine,
    SseDataBuffer, SseEvent, SseLineFramer,
};

/// Parses SSE chunks into events.
///
/// Lines may end in LF, CRLF, or CR. Call [`SseParser::push`], then drain
/// [`SseParser::next_event`] until it returns `None`.
#[derive(Debug)]
pub struct SseParser {
    framer: SseLineFramer,
    state: SseEventState,
    /// Bytes accumulated for the current event, bounded by the framer cap.
    event_bytes: usize,
    discarding_event: bool,
    /// A stream-level BOM is only ignored at offset zero.
    at_stream_start: bool,
}

/// Fields accumulated for the event currently being parsed.
///
/// Parsing line-by-line avoids buffering the raw event and then rescanning it,
/// and lets [`SseDataBuffer`] keep a single LF-terminated `data` value as a
/// zero-copy slice of the framed line.
#[derive(Debug, Default)]
struct SseEventState {
    event: Option<Bytes>,
    id: Option<Bytes>,
    retry: Option<u64>,
    data: SseDataBuffer,
    /// Set by any `data` field, even an empty one, so a bare `data:` line is
    /// still a dispatchable empty-data event (SEP-1699 priming).
    saw_data: bool,
}

impl SseParser {
    /// Creates a parser with a hard cap on buffered SSE data.
    pub fn new(max_buffer_bytes: usize) -> Self {
        Self {
            framer: SseLineFramer::new(max_buffer_bytes),
            state: SseEventState::default(),
            event_bytes: 0,
            discarding_event: false,
            at_stream_start: true,
        }
    }

    /// Clears partial line/event state.
    pub fn reset(&mut self) {
        self.framer.reset();
        self.clear_event();
        self.discarding_event = false;
        self.at_stream_start = true;
    }

    /// Queues a chunk. Drain `next_event` before pushing again.
    pub fn push(&mut self, bytes: Bytes) {
        self.framer.push(bytes);
    }

    /// Returns the next event, or `None` when more data is needed.
    ///
    /// Call this in a loop after each [`Self::push`] until it returns `None`.
    pub fn next_event(&mut self) -> Option<SseEvent> {
        loop {
            let line = match self.framer.next_line() {
                NextLine::Overflow => {
                    tracing::warn!(
                        "dropping SSE event exceeding {} bytes",
                        self.framer.max_buffer_bytes()
                    );
                    self.clear_event();
                    self.discarding_event = true;
                    continue;
                }
                NextLine::NeedMore => return None,
                NextLine::Line(line) => line,
            };

            // Ignore a single UTF-8 BOM at offset zero, even when its bytes
            // were split across chunks (the framer reassembles the line).
            let line = if self.at_stream_start {
                self.at_stream_start = false;
                strip_utf8_bom(line)
            } else {
                line
            };

            let content = strip_line_ending_bytes(&line);

            if self.discarding_event {
                // Ignore the rest of a dropped event through its blank line.
                if content.is_empty() {
                    self.clear_event();
                    self.discarding_event = false;
                }
                continue;
            }

            if content.is_empty() {
                let event = self.state.take_event();
                self.event_bytes = 0;
                if event.is_some() {
                    return event;
                }
                continue;
            }

            let max = self.framer.max_buffer_bytes();
            if self.event_bytes.saturating_add(line.len()) > max {
                tracing::warn!("dropping SSE event exceeding {max} bytes");
                self.clear_event();
                self.discarding_event = true;
                continue;
            }
            self.event_bytes += line.len();

            if self.state.on_line(&line, content, max) {
                // The joined `data` payload exceeded the cap; drop the event
                // until its blank line, preserving the #305 memory bound.
                self.clear_event();
                self.discarding_event = true;
            }
        }
    }

    #[cfg(test)]
    pub fn buffered_len(&self) -> usize {
        self.framer.buffered_len()
    }

    #[cfg(test)]
    pub fn event_buffered_len(&self) -> usize {
        self.event_bytes
    }

    /// Drops the event being accumulated without touching the framer.
    fn clear_event(&mut self) {
        self.state.clear();
        self.event_bytes = 0;
    }
}

impl SseEventState {
    /// Parses one non-blank line. Returns `true` when the joined payload
    /// exceeded `max_event_bytes`.
    fn on_line(&mut self, line: &Bytes, content: &[u8], max_event_bytes: usize) -> bool {
        // Comments never affect event state.
        if content[0] == b':' {
            return false;
        }

        let (name, value) = split_sse_field_bytes(content);
        // `value` is always a suffix of `content`.
        let value_start = content.len() - value.len();

        match name {
            b"data" => {
                // Empty values are not collected, but the field still makes the
                // event dispatchable (SEP-1699 priming / empty-data event).
                self.saw_data = true;
                self.data.push(line, value_start, value, max_event_bytes)
            }
            b"event" => {
                self.event = Some(trim_unicode_slice(line, value_start, value));
                false
            }
            b"id" => {
                // The spec ignores an `id` containing NUL; such a value could
                // not be sent back as a header anyway.
                if !value.contains(&0) {
                    self.id = Some(trim_unicode_slice(line, value_start, value));
                }
                false
            }
            b"retry" => {
                self.retry = std::str::from_utf8(value)
                    .ok()
                    .and_then(|value| value.trim().parse::<u64>().ok());
                false
            }
            _ => false,
        }
    }

    fn take_event(&mut self) -> Option<SseEvent> {
        let data = self.data.take();
        let event = self.event.take().map(bytes_to_string);
        let id = self.id.take().map(bytes_to_string);
        let retry = self.retry.take();
        let saw_data = std::mem::take(&mut self.saw_data);
        self.data.clear();

        // Emit a priming event (no data) when it carries an `id` or `retry`
        // (SEP-1699), an event name, or an explicit (possibly empty) data line.
        if data.is_none() && id.is_none() && retry.is_none() && event.is_none() && !saw_data {
            return None;
        }

        Some(SseEvent {
            event,
            data,
            id,
            retry,
        })
    }

    fn clear(&mut self) {
        self.event = None;
        self.id = None;
        self.retry = None;
        self.saw_data = false;
        self.data.clear();
    }
}

fn bytes_to_string(bytes: Bytes) -> String {
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytes::Bytes;

    fn parser() -> SseParser {
        SseParser::new(1024 * 1024)
    }

    fn process(parser: &mut SseParser, input: Bytes) -> Vec<SseEvent> {
        parser.push(input);
        let mut events = Vec::new();
        while let Some(event) = parser.next_event() {
            events.push(event);
        }
        events
    }

    #[test]
    fn test_single_data_event() {
        let mut parser = parser();
        let input = Bytes::from("data: hello\n\n");
        let events = process(&mut parser, input);

        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].data.as_deref(),
            Some(Bytes::from("hello\n").as_ref())
        );
        assert!(events[0].event.is_none());
        assert!(events[0].id.is_none());
    }

    #[test]
    fn test_event_with_id_and_data() {
        let mut parser = parser();
        let input = Bytes::from("event: message\nid: 123\ndata: hello\n\n");
        let events = process(&mut parser, input);

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event.as_deref(), Some("message"));
        assert_eq!(events[0].id.as_deref(), Some("123"));
        assert_eq!(
            events[0].data.as_deref(),
            Some(Bytes::from("hello\n").as_ref())
        );
    }

    #[test]
    fn test_event_chunks_in_different_orders() {
        let mut parser = parser();
        let input = Bytes::from("data: hello\nevent: message\nid: 123\n\n");
        let events = process(&mut parser, input);

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event.as_deref(), Some("message"));
        assert_eq!(events[0].id.as_deref(), Some("123"));
        assert_eq!(
            events[0].data.as_deref(),
            Some(Bytes::from("hello\n").as_ref())
        );
    }

    #[test]
    fn test_comment_line_ignored() {
        let mut parser = parser();
        let input = Bytes::from(": this is a comment\n\n");
        let events = process(&mut parser, input);
        assert_eq!(events.len(), 0);
    }

    #[test]
    fn test_leading_bom_is_stripped() {
        let mut parser = parser();
        let input = Bytes::from("\u{feff}event: message\ndata: hi\n\n");
        let events = process(&mut parser, input);

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event.as_deref(), Some("message"));
        assert_eq!(
            events[0].data.as_deref(),
            Some(Bytes::from("hi\n").as_ref())
        );
    }

    #[test]
    fn test_leading_bom_before_comment_is_stripped() {
        let mut parser = parser();
        let input = Bytes::from("\u{feff}: keepalive\n\ndata: hi\n\n");
        let events = process(&mut parser, input);

        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].data.as_deref(),
            Some(Bytes::from("hi\n").as_ref())
        );
    }

    #[test]
    fn test_bom_split_across_chunks_is_stripped() {
        let mut parser = parser();

        let events = process(&mut parser, Bytes::from_static(b"\xEF"));
        assert!(events.is_empty());
        let events = process(&mut parser, Bytes::from_static(b"\xBB"));
        assert!(events.is_empty());
        let events = process(&mut parser, Bytes::from_static(b"\xBFdata: hi\n\n"));

        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].data.as_deref(),
            Some(Bytes::from("hi\n").as_ref())
        );
    }

    #[test]
    fn test_bom_after_stream_start_is_content() {
        // A BOM only has special meaning at offset zero. Once the stream has
        // started, it is part of the field name and the line is unknown.
        let mut parser = parser();
        let events = process(
            &mut parser,
            Bytes::from_static(b"\n\xEF\xBB\xBFdata: hi\n\n"),
        );

        assert!(events.is_empty());
    }

    #[test]
    fn test_id_with_nul_is_ignored_and_keeps_previous_id() {
        let mut parser = parser();
        let input = Bytes::from_static(b"id: keep\nid: bad\0id\ndata: hi\n\n");
        let events = process(&mut parser, input);

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].id.as_deref(), Some("keep"));
    }

    #[test]
    fn test_unicode_whitespace_is_trimmed_from_event_and_id() {
        let mut parser = parser();
        let input = Bytes::from("event: \u{00A0}message\u{3000}\nid: 42\u{00A0}\ndata: hi\n\n");
        let events = process(&mut parser, input);

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event.as_deref(), Some("message"));
        assert_eq!(events[0].id.as_deref(), Some("42"));
    }

    #[test]
    fn test_unicode_event_name_is_preserved() {
        let mut parser = parser();
        let input = Bytes::from("event: رسالة 🚀\ndata: hi\n\n");
        let events = process(&mut parser, input);

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event.as_deref(), Some("رسالة 🚀"));
        // The data path is never trimmed or rewritten.
        assert_eq!(
            events[0].data.as_deref(),
            Some(Bytes::from("hi\n").as_ref())
        );
    }

    #[test]
    fn test_single_lf_data_line_is_zero_copy() {
        let mut parser = parser();
        let input = Bytes::from_static(b"data: hello\n\n");
        let value_ptr = input[6..].as_ptr();

        parser.push(input);
        let event = parser.next_event().expect("event");

        assert_eq!(event.data.as_deref(), Some(Bytes::from("hello\n").as_ref()));
        assert_eq!(
            event.data.as_ref().expect("data").as_ptr(),
            value_ptr,
            "data was copied"
        );
        assert!(parser.next_event().is_none());
    }

    #[test]
    fn test_data_preserves_non_utf8_bytes() {
        // Data is forwarded as raw bytes; the parser never validates or
        // lossily rewrites it on the hot path.
        let mut parser = parser();
        let events = process(&mut parser, Bytes::from_static(b"data: \xff\x00\n\n"));

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].data.as_deref(), Some(b"\xff\x00\n".as_ref()));
    }

    #[test]
    fn test_event_with_empty_data() {
        // SEP-1699: A `data:` line with no value is a valid SSE field. When
        // accompanied by `id` and/or `retry` it functions as a priming event
        // for resumability and reconnection. Standalone `data:` with no other
        // fields is preserved as an empty-data event.
        let mut parser = parser();
        let input = Bytes::from("data:\n\n");
        let events = process(&mut parser, input);
        assert_eq!(events.len(), 1);
        assert!(events[0].data.is_none());
        assert!(events[0].id.is_none());
        assert!(events[0].retry.is_none());
    }

    #[test]
    fn test_priming_event_with_id_and_retry() {
        // SEP-1699 priming event: `id` + `retry` + empty `data` line, no result.
        let mut parser = parser();
        let input = Bytes::from("id: event-1\nretry: 500\ndata: \n\n");
        let events = process(&mut parser, input);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].id.as_deref(), Some("event-1"));
        assert_eq!(events[0].retry, Some(500));
        assert!(events[0].data.is_none());
    }

    #[test]
    fn test_partial_chunks() {
        let mut parser = parser();

        let part1 = Bytes::from("data: hello");
        let part2 = Bytes::from(" world\n\n");

        let events1 = process(&mut parser, part1);
        assert_eq!(events1.len(), 0); // incomplete

        let events2 = process(&mut parser, part2);
        assert_eq!(events2.len(), 1);
        assert_eq!(
            events2[0].data.as_deref(),
            Some(Bytes::from("hello world\n").as_ref())
        );
    }

    #[test]
    fn test_data_line_across_chunks_with_preceding_event_line() {
        let mut parser = parser();

        let part1 = Bytes::from("event: message\ndata: ");
        let part2 = Bytes::from("hello\n\n");

        let events1 = process(&mut parser, part1);
        assert_eq!(events1.len(), 0);

        let events2 = process(&mut parser, part2);
        assert_eq!(events2.len(), 1);
        assert_eq!(events2[0].event.as_deref(), Some("message"));
        assert_eq!(
            events2[0].data.as_deref(),
            Some(Bytes::from("hello\n").as_ref())
        );
    }

    #[test]
    fn test_data_line_across_multiple_chunks_with_preceding_event() {
        let mut parser = parser();

        let part1 = Bytes::from("event: message\ndata: alpha bra");
        let part2 = Bytes::from("vo charlie del");
        let part3 = Bytes::from("ta echo foxtrot\n\n");

        let events1 = process(&mut parser, part1);
        assert_eq!(events1.len(), 0);

        let events2 = process(&mut parser, part2);
        assert_eq!(events2.len(), 0);

        let events3 = process(&mut parser, part3);
        assert_eq!(events3.len(), 1);
        assert_eq!(events3[0].event.as_deref(), Some("message"));
        assert_eq!(
            events3[0].data.as_deref(),
            Some(Bytes::from("alpha bravo charlie delta echo foxtrot\n").as_ref())
        );
    }

    #[test]
    fn test_multiple_events_split_across_chunks() {
        let mut parser = parser();

        let part1 = Bytes::from("data: one\n\ndata: t");
        let part2 = Bytes::from("wo\n\n");

        let events1 = process(&mut parser, part1);
        assert_eq!(events1.len(), 1);
        assert_eq!(
            events1[0].data.as_deref(),
            Some(Bytes::from("one\n").as_ref())
        );

        let events2 = process(&mut parser, part2);
        assert_eq!(events2.len(), 1);
        assert_eq!(
            events2[0].data.as_deref(),
            Some(Bytes::from("two\n").as_ref())
        );
    }

    #[test]
    fn test_malformed_lines() {
        let mut parser = parser();
        let input = Bytes::from("something invalid\ndata: ok\n\n");

        let events = process(&mut parser, input);

        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].data.as_deref(),
            Some(Bytes::from("ok\n").as_ref())
        );
    }

    #[test]
    fn test_multiple_events_in_one_chunk() {
        let mut parser = parser();
        let input = Bytes::from("data: first\n\ndata: second\n\n");
        let events = process(&mut parser, input);

        assert_eq!(events.len(), 2);
        assert_eq!(
            events[0].data.as_deref(),
            Some(Bytes::from("first\n").as_ref())
        );
        assert_eq!(
            events[1].data.as_deref(),
            Some(Bytes::from("second\n").as_ref())
        );
    }

    #[test]
    fn test_basic_sse_event() {
        let mut parser = parser();
        let input = Bytes::from("event: message\ndata: Hello\nid: 1\nretry: 5000\n\n");

        let events = process(&mut parser, input);

        assert_eq!(events.len(), 1);

        let event = &events[0];
        assert_eq!(event.event.as_deref(), Some("message"));
        assert_eq!(event.data.as_deref(), Some(Bytes::from("Hello\n").as_ref()));
        assert_eq!(event.id.as_deref(), Some("1"));
        assert_eq!(event.retry, Some(5000));
    }

    #[test]
    fn test_oversized_line_is_dropped_and_stream_recovers() {
        let mut parser = SseParser::new(16);
        let input = Bytes::from("data: this line is far too long\n\n");

        let events = process(&mut parser, input);
        assert!(events.is_empty());
        assert_eq!(parser.buffered_len(), 0);
        assert_eq!(parser.event_buffered_len(), 0);

        let events = process(&mut parser, Bytes::from("data: ok\n\n"));
        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].data.as_deref(),
            Some(Bytes::from("ok\n").as_ref())
        );
    }

    #[test]
    fn test_oversized_event_without_blank_line_recovers() {
        let mut parser = SseParser::new(16);
        let input = Bytes::from("data: a\ndata: b\ndata: c\n");

        let events = process(&mut parser, input);
        assert!(events.is_empty());
        assert!(parser.event_buffered_len() <= 16);

        let events = process(&mut parser, Bytes::from("\ndata: ok\n\n"));
        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].data.as_deref(),
            Some(Bytes::from("ok\n").as_ref())
        );
    }

    #[test]
    fn test_oversized_event_then_valid_event_in_same_chunk() {
        let mut parser = SseParser::new(16);
        let input = Bytes::from("data: a\ndata: b\ndata: c\n\ndata: ok\n\n");

        let events = process(&mut parser, input);
        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].data.as_deref(),
            Some(Bytes::from("ok\n").as_ref())
        );
    }

    #[test]
    fn test_event_exactly_at_cap_is_accepted() {
        let mut parser = SseParser::new(16);
        let input = Bytes::from("data: a\ndata: b\n\n");

        let events = process(&mut parser, input);
        assert_eq!(events.len(), 1);
    }

    #[test]
    fn test_event_one_byte_over_cap_is_dropped() {
        let mut parser = SseParser::new(16);
        let input = Bytes::from("data: a\ndata: bc\n\n");

        let events = process(&mut parser, input);
        assert!(events.is_empty());
    }

    #[test]
    fn test_oversized_line_without_newline_then_recovery() {
        let mut parser = SseParser::new(16);
        parser.push(Bytes::from("x".repeat(100)));
        assert!(parser.next_event().is_none());
        assert_eq!(parser.buffered_len(), 0);

        let events = process(&mut parser, Bytes::from("\n\ndata: ok\n\n"));
        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].data.as_deref(),
            Some(Bytes::from("ok\n").as_ref())
        );
    }

    #[test]
    fn test_repeated_oversized_pushes_stay_bounded() {
        let mut parser = SseParser::new(8);
        for _ in 0..100 {
            parser.push(Bytes::from("oversized"));
            assert!(parser.next_event().is_none());
            assert!(parser.buffered_len() <= 8);
            assert!(parser.event_buffered_len() <= 8);
        }
    }

    #[test]
    fn test_reset_clears_partial_event() {
        let mut parser = SseParser::new(64);
        parser.push(Bytes::from("data: partial"));
        assert!(parser.next_event().is_none());
        assert!(parser.buffered_len() > 0);

        parser.reset();
        assert_eq!(parser.buffered_len(), 0);
        assert_eq!(parser.event_buffered_len(), 0);

        let events = process(&mut parser, Bytes::from("data: ok\n\n"));
        assert_eq!(events.len(), 1);
    }

    #[test]
    fn test_fields_without_space_after_colon() {
        let mut parser = parser();
        let input = Bytes::from("event:message\nid:7\nretry:500\ndata:{\"a\":1}\n\n");
        let events = process(&mut parser, input);

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event.as_deref(), Some("message"));
        assert_eq!(events[0].id.as_deref(), Some("7"));
        assert_eq!(events[0].retry, Some(500));
        assert_eq!(
            events[0].data.as_deref(),
            Some(Bytes::from("{\"a\":1}\n").as_ref())
        );
    }

    #[test]
    fn test_only_one_leading_space_is_stripped_from_data() {
        let mut parser = parser();
        let events = process(&mut parser, Bytes::from("data:  x\n\n"));

        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].data.as_deref(),
            Some(Bytes::from(" x\n").as_ref())
        );
    }

    #[test]
    fn test_crlf_line_endings() {
        let mut parser = parser();
        let input = Bytes::from("event: message\r\ndata: hi\r\n\r\n");
        let events = process(&mut parser, input);

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event.as_deref(), Some("message"));
        assert_eq!(
            events[0].data.as_deref(),
            Some(Bytes::from("hi\n").as_ref())
        );
    }

    #[test]
    fn test_crlf_without_space_after_colon() {
        let mut parser = parser();
        let input = Bytes::from("event:message\r\nid:1\r\ndata:hi\r\n\r\n");
        let events = process(&mut parser, input);

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event.as_deref(), Some("message"));
        assert_eq!(events[0].id.as_deref(), Some("1"));
        assert_eq!(
            events[0].data.as_deref(),
            Some(Bytes::from("hi\n").as_ref())
        );
    }

    #[test]
    fn test_crlf_pair_split_across_chunks() {
        let mut parser = parser();

        // The blank line's CR arrives at the end of the first chunk. CR is a
        // valid terminator on its own, so the event is flushed one byte early;
        // the LF that completes the CRLF pair is swallowed by the framer.
        let events = process(&mut parser, Bytes::from("data: hi\r\n\r"));
        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].data.as_deref(),
            Some(Bytes::from("hi\n").as_ref())
        );

        let events = process(&mut parser, Bytes::from("\ndata: next\r\n\r\n"));
        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].data.as_deref(),
            Some(Bytes::from("next\n").as_ref())
        );
    }

    #[test]
    fn test_multi_line_data_is_joined_with_single_newlines() {
        let mut parser = parser();
        let events = process(&mut parser, Bytes::from("data:a\r\ndata: b\r\n\r\n"));

        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].data.as_deref(),
            Some(Bytes::from("a\nb\n").as_ref())
        );
    }

    #[test]
    fn test_oversized_event_recovers_with_crlf() {
        let mut parser = SseParser::new(16);
        let input = Bytes::from("data: a\r\ndata: b\r\ndata: c\r\n\r\ndata: ok\r\n\r\n");

        let events = process(&mut parser, input);
        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].data.as_deref(),
            Some(Bytes::from("ok\n").as_ref())
        );
    }

    #[test]
    fn test_many_tiny_events_are_yielded_one_at_a_time() {
        let mut parser = SseParser::new(1024 * 1024);
        parser.push(Bytes::from("data: x\n\n".repeat(10_000)));

        let mut count = 0;
        while let Some(event) = parser.next_event() {
            assert_eq!(event.data.as_deref(), Some(Bytes::from("x\n").as_ref()));
            count += 1;
        }
        assert_eq!(count, 10_000);
    }

    #[test]
    fn test_cr_only_line_endings() {
        let mut parser = parser();
        let events = process(&mut parser, Bytes::from("event: message\rdata: hi\r\r"));

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event.as_deref(), Some("message"));
        assert_eq!(
            events[0].data.as_deref(),
            Some(Bytes::from("hi\n").as_ref())
        );
    }

    #[test]
    fn test_cr_only_fields_without_space() {
        let mut parser = parser();
        let events = process(&mut parser, Bytes::from("event:message\rid:1\rdata:hi\r\r"));

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event.as_deref(), Some("message"));
        assert_eq!(events[0].id.as_deref(), Some("1"));
        assert_eq!(
            events[0].data.as_deref(),
            Some(Bytes::from("hi\n").as_ref())
        );
    }

    #[test]
    fn test_mixed_lf_crlf_cr_in_one_event() {
        let mut parser = parser();
        let events = process(&mut parser, Bytes::from("event: message\rdata: hi\r\n\r"));

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event.as_deref(), Some("message"));
        assert_eq!(
            events[0].data.as_deref(),
            Some(Bytes::from("hi\n").as_ref())
        );
    }

    #[test]
    fn test_cr_at_chunk_boundary() {
        let mut parser = parser();

        // The CR ends the line; the LF starting the next chunk is the second
        // half of a CRLF pair and must be swallowed rather than forming a
        // spurious blank line.
        let events = process(&mut parser, Bytes::from("data: hi\r"));
        assert!(events.is_empty());

        let events = process(&mut parser, Bytes::from("\n\r\n"));
        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].data.as_deref(),
            Some(Bytes::from("hi\n").as_ref())
        );
    }

    #[test]
    fn test_double_cr_is_a_line_plus_blank_line() {
        let mut parser = parser();
        let events = process(&mut parser, Bytes::from("data: x\r\r\n"));

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].data.as_deref(), Some(Bytes::from("x\n").as_ref()));
    }

    #[test]
    fn test_bare_data_field_is_empty_data_event() {
        let mut parser = parser();
        let events = process(&mut parser, Bytes::from("data\r\r"));

        assert_eq!(events.len(), 1);
        assert!(events[0].data.is_none());
    }

    #[test]
    fn test_bare_event_field_is_empty_event() {
        let mut parser = parser();
        let events = process(&mut parser, Bytes::from("event\r\ndata: x\r\n\r\n"));

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event.as_deref(), Some(""));
        assert_eq!(events[0].data.as_deref(), Some(Bytes::from("x\n").as_ref()));
    }

    #[test]
    fn test_bare_id_field_is_empty_id() {
        let mut parser = parser();
        let events = process(&mut parser, Bytes::from("id\r\ndata: x\r\n\r\n"));

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].id.as_deref(), Some(""));
        assert_eq!(events[0].data.as_deref(), Some(Bytes::from("x\n").as_ref()));
    }

    #[test]
    fn test_unknown_colonless_field_is_ignored() {
        let mut parser = parser();
        let events = process(&mut parser, Bytes::from("foo\ndata: x\n\n"));

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].data.as_deref(), Some(Bytes::from("x\n").as_ref()));
    }

    #[test]
    fn test_four_line_data_join_is_spec_compliant() {
        let mut parser = parser();
        let events = process(
            &mut parser,
            Bytes::from("data:a\ndata:b\ndata:c\ndata:d\n\n"),
        );

        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].data.as_deref(),
            Some(Bytes::from("a\nb\nc\nd\n").as_ref())
        );
    }

    #[test]
    fn test_oversized_event_recovers_with_cr() {
        let mut parser = SseParser::new(16);
        let input = Bytes::from("data: a\rdata: b\rdata: c\r\rdata: ok\r\r");

        let events = process(&mut parser, input);
        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].data.as_deref(),
            Some(Bytes::from("ok\n").as_ref())
        );
    }

    #[test]
    fn test_trailing_cr_never_appears_in_data() {
        for input in [
            "data: x\r\r",
            "data: x\r\n\r\n",
            "data: x\rdata: y\r\r",
            "data: x\r\ndata: y\r\n\r\n",
        ] {
            let mut parser = parser();
            let events = process(&mut parser, Bytes::from(input));

            assert_eq!(events.len(), 1, "input: {input:?}");
            let data = events[0].data.as_deref().expect("data");
            assert!(
                !data.contains(&b'\r'),
                "input {input:?} leaked CR into {data:?}"
            );
        }
    }

    #[test]
    fn test_oversized_line_with_split_crlf_recovers() {
        let mut parser = SseParser::new(32);

        // The CR of the oversized CRLF line is the last byte of the chunk.
        let overflow = process(&mut parser, Bytes::from(format!("{}\r", "x".repeat(40))));
        assert!(overflow.is_empty());

        // The LF must be swallowed, and the following data lines belong to the
        // dropped event, so only the final `ok` event is emitted.
        let events = process(
            &mut parser,
            Bytes::from("\ndata: partial\r\ndata: more\r\n\r\ndata: ok\r\n\r\n"),
        );

        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].data.as_deref(),
            Some(Bytes::from("ok\n").as_ref())
        );
    }

    #[derive(Debug, PartialEq, Eq)]
    struct EventSnapshot {
        event: Option<String>,
        data: Option<Vec<u8>>,
        id: Option<String>,
        retry: Option<u64>,
    }

    fn snapshot(events: &[SseEvent]) -> Vec<EventSnapshot> {
        events
            .iter()
            .map(|event| EventSnapshot {
                event: event.event.clone(),
                data: event.data.as_ref().map(|data| data.to_vec()),
                id: event.id.clone(),
                retry: event.retry,
            })
            .collect()
    }

    fn process_byte_by_byte(parser: &mut SseParser, body: &[u8]) -> Vec<SseEvent> {
        let mut events = Vec::new();
        for byte in body {
            parser.push(Bytes::copy_from_slice(&[*byte]));
            while let Some(event) = parser.next_event() {
                events.push(event);
            }
        }
        events
    }

    #[test]
    fn test_event_parsing_is_independent_of_chunk_boundaries() {
        let bodies = [
            "event: message\r\nid: 7\r\ndata: hello\r\n\r\n",
            "event:message\rdata:hello\r\r",
            "data:a\ndata: b\r\n\r",
            "id: 1\r\nretry: 500\r\n\r\nevent: message\r\ndata: {}\r\n\r\n",
            "data: x\r\r\n",
            "data: x\r\n\r\n",
            "\u{feff}event: message\r\ndata: hello\r\n\r\n",
            "\u{feff}data: x\r\r",
            "\n\u{feff}data: not-ignored\r\n\r\n",
        ];

        for body in bodies {
            let bytes = body.as_bytes();
            let expected = snapshot(&process(&mut parser(), Bytes::copy_from_slice(bytes)));

            for split in 0..=bytes.len() {
                let mut parser = parser();
                let mut events = process(&mut parser, Bytes::copy_from_slice(&bytes[..split]));
                events.extend(process(
                    &mut parser,
                    Bytes::copy_from_slice(&bytes[split..]),
                ));

                assert_eq!(
                    snapshot(&events),
                    expected,
                    "body {body:?} split at byte {split}"
                );
            }

            let mut parser = parser();
            let events = process_byte_by_byte(&mut parser, bytes);
            assert_eq!(
                snapshot(&events),
                expected,
                "body {body:?} pushed byte-by-byte"
            );
        }
    }
}
