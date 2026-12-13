use bytes::{Bytes, BytesMut};
use std::collections::HashMap;

use super::{find_line_terminator, split_sse_field, NextLine, SseEvent, SseLineFramer};

/// Parses SSE chunks into events.
///
/// Lines may end in LF, CRLF, or CR. Call [`SseParser::push`], then drain
/// [`SseParser::next_event`] until it returns `None`.
#[derive(Debug)]
pub struct SseParser {
    framer: SseLineFramer,
    event_buffer: BytesMut,
    discarding_event: bool,
}

impl SseParser {
    /// Creates a parser with a hard cap on buffered SSE data.
    pub fn new(max_buffer_bytes: usize) -> Self {
        Self {
            framer: SseLineFramer::new(max_buffer_bytes),
            event_buffer: BytesMut::new(),
            discarding_event: false,
        }
    }

    /// Clears partial line/event state.
    pub fn reset(&mut self) {
        self.framer.reset();
        self.event_buffer.clear();
        self.discarding_event = false;
    }

    /// Queues a chunk. Drain `next_event` before pushing again.
    pub fn push(&mut self, bytes: Bytes) {
        self.framer.push(bytes);
    }

    /// Returns the next event, or `None` when more data is needed.
    pub fn next_event(&mut self) -> Option<SseEvent> {
        loop {
            match self.framer.next_line() {
                NextLine::Overflow => {
                    tracing::warn!(
                        "dropping SSE event exceeding {} bytes",
                        self.framer.max_buffer_bytes()
                    );
                    self.event_buffer.clear();
                    self.discarding_event = true;
                }
                NextLine::NeedMore => return None,
                NextLine::Line(line) => {
                    if self.discarding_event {
                        if is_blank_line(&line) {
                            self.event_buffer.clear();
                            self.discarding_event = false;
                        }
                        continue;
                    }

                    if is_blank_line(&line) {
                        let event = self.parse_sse_message(&self.event_buffer);
                        self.event_buffer.clear();
                        if let Some(event) = event {
                            return Some(event);
                        }
                        continue;
                    }

                    if self.event_buffer.len().saturating_add(line.len())
                        > self.framer.max_buffer_bytes()
                    {
                        tracing::warn!(
                            "dropping SSE event exceeding {} bytes",
                            self.framer.max_buffer_bytes()
                        );
                        self.event_buffer.clear();
                        self.discarding_event = true;
                        continue;
                    }

                    self.event_buffer.extend_from_slice(&line);
                }
            }
        }
    }

    #[cfg(test)]
    pub fn buffered_len(&self) -> usize {
        self.framer.buffered_len()
    }

    #[cfg(test)]
    pub fn event_buffered_len(&self) -> usize {
        self.event_buffer.len()
    }

    fn parse_sse_message(&self, event: &[u8]) -> Option<SseEvent> {
        let mut fields: HashMap<String, String> = HashMap::new();
        let mut data_parts: Vec<String> = Vec::new();
        // Track whether we saw a `data:` line, even with an empty value, so we
        // can distinguish "no data field at all" from "data: " (empty data).
        let mut saw_data_line = false;

        let mut remaining = event;
        while !remaining.is_empty() {
            // Each line ends in CRLF, CR, or LF; a defensive trailing line
            // without a terminator is still parsed.
            let (line_bytes, rest): (&[u8], &[u8]) = match find_line_terminator(remaining) {
                Some((pos, term_len)) => (&remaining[..pos], &remaining[pos + term_len..]),
                None => (remaining, &[]),
            };
            remaining = rest;

            let line = String::from_utf8_lossy(line_bytes);

            // Skip comments and empty lines
            if line.is_empty() || line.starts_with(':') {
                continue;
            }

            // Per the SSE spec, the value is whatever follows the first ':',
            // minus one leading space if present ("data:x" and "data: x" are
            // equivalent); a line with no ':' is a field with an empty value.
            // Bare/empty `event` and `id` therefore become `Some("")`, and a
            // bare `data` line yields an event with no data.
            let (name, value) = split_sse_field(&line);

            // Data values are collected raw; a single trailing newline is
            // added after joining for backwards compatibility with existing
            // consumers.
            let (key, value) = match name {
                "data" => ("data", value.to_string()),
                "event" => ("event", value.trim().to_string()),
                "id" => ("id", value.trim().to_string()),
                "retry" => ("retry", value.trim().to_string()),
                // Unknown field; skip
                _ => continue,
            };

            if key == "data" {
                saw_data_line = true;
                // Empty data values (`data:` / `data: `) are not collected:
                // they must not become a bare newline. Non-empty values are
                // stored raw and joined with a single newline below.
                if !value.is_empty() {
                    data_parts.push(value);
                }
            } else {
                fields.insert(key.to_string(), value);
            }
        }

        // Join multi-line data with a single newline and keep the legacy
        // trailing-newline convention. MCP only sends single-line JSON, so
        // this mostly affects non-MCP servers.
        let data = if data_parts.is_empty() {
            None
        } else {
            Some(Bytes::from(format!("{}\n", data_parts.join("\n"))))
        };

        // Get event (default to None)
        let event = fields.get("event").cloned();
        let id = fields.get("id").cloned();
        let retry = fields
            .get("retry")
            .and_then(|r| r.trim().parse::<u64>().ok());

        // Emit a priming event (no data) if it carries an `id` or `retry`
        // (SEP-1699 resumability checkpoint / reconnection timing). Skip pure
        // junk messages with no fields at all.
        if data.is_none() && id.is_none() && retry.is_none() && event.is_none() && !saw_data_line {
            return None;
        }

        Some(SseEvent {
            event,
            data,
            id,
            retry,
        })
    }
}

/// A blank line ends an event; SSE allows LF, CRLF, or CR line endings.
fn is_blank_line(line: &[u8]) -> bool {
    matches!(line, b"\n" | b"\r\n" | b"\r")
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
