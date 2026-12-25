//! Shared helpers for splitting SSE lines and fields.
//!
//! The WHATWG SSE grammar allows three line endings (`CRLF`, `CR`, and `LF`)
//! and defines the field split as "everything before the first colon, minus one
//! leading space from the value". Keeping the logic in one place ensures the
//! Streamable HTTP parser and the legacy SSE stream agree byte-for-byte.

use bytes::Bytes;

/// UTF-8 byte order mark. A single leading BOM is ignored at the start of an
/// SSE stream.
const UTF8_BOM: &[u8] = b"\xEF\xBB\xBF";

/// Returns `(terminator_index, terminator_len)` for the first CR, LF, or CRLF in
/// `bytes`, or `None` when there is no terminator.
///
/// A CR immediately followed by LF is a single two-byte CRLF terminator; any
/// other CR is a one-byte terminator. CR can never be part of ordinary line
/// content, so this is always unambiguous.
pub(crate) fn find_line_terminator(bytes: &[u8]) -> Option<(usize, usize)> {
    for (index, &byte) in bytes.iter().enumerate() {
        match byte {
            b'\n' => return Some((index, 1)),
            b'\r' => {
                let len = if bytes.get(index + 1) == Some(&b'\n') {
                    2
                } else {
                    1
                };
                return Some((index, len));
            }
            _ => {}
        }
    }
    None
}

/// Strips one trailing line ending (`\r\n`, `\r`, or `\n`), if present.
///
/// The returned slice still borrows `line`, so callers can parse the field
/// without an intermediate `String`.
#[cfg(any(feature = "sse-client", feature = "streamable-http-client"))]
pub(crate) fn strip_line_ending_bytes(line: &[u8]) -> &[u8] {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    line.strip_suffix(b"\r").unwrap_or(line)
}

/// Removes a single leading UTF-8 BOM, if present.
///
/// The BOM is only meaningful at the very start of the stream; callers decide
/// when to apply this. The returned [`Bytes`] is a zero-copy slice.
#[cfg(any(feature = "sse-client", feature = "streamable-http-client"))]
pub(crate) fn strip_utf8_bom(line: Bytes) -> Bytes {
    if line.starts_with(UTF8_BOM) {
        line.slice(UTF8_BOM.len()..)
    } else {
        line
    }
}

/// Splits a terminator-free SSE field line at the first `:`.
///
/// Per the SSE spec, at most one leading space is removed from the value.
/// A line without a colon is a field with an empty value. Callers are
/// responsible for skipping comments (lines starting with `:`) first.
#[cfg(any(feature = "sse-client", feature = "streamable-http-client"))]
pub(crate) fn split_sse_field_bytes(line: &[u8]) -> (&[u8], &[u8]) {
    let (name, value) = match line.iter().position(|&byte| byte == b':') {
        Some(index) => (&line[..index], &line[index + 1..]),
        None => (line, &line[line.len()..]),
    };
    let value = value.strip_prefix(b" ").unwrap_or(value);
    (name, value)
}

/// Returns `value` trimmed of Unicode whitespace.
///
/// `value_start` is the offset of `value` within `line`. For valid UTF-8 the
/// result is a zero-copy [`Bytes`] slice of `line`; only invalid UTF-8 falls
/// back to a lossy decode, matching the previous string-based behavior.
#[cfg(any(feature = "sse-client", feature = "streamable-http-client"))]
pub(crate) fn trim_unicode_slice(line: &Bytes, value_start: usize, value: &[u8]) -> Bytes {
    match std::str::from_utf8(value) {
        Ok(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                return Bytes::new();
            }
            let leading = value.len() - value.trim_start().len();
            let start = value_start + leading;
            line.slice(start..start + trimmed.len())
        }
        Err(_) => {
            let lossy = String::from_utf8_lossy(value);
            let trimmed = lossy.trim();
            if trimmed.is_empty() {
                Bytes::new()
            } else {
                Bytes::from(trimmed.to_owned())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_lf_terminator() {
        assert_eq!(find_line_terminator(b"abc\n"), Some((3, 1)));
        assert_eq!(find_line_terminator(b"\n"), Some((0, 1)));
    }

    #[test]
    fn finds_crlf_terminator() {
        assert_eq!(find_line_terminator(b"abc\r\n"), Some((3, 2)));
        assert_eq!(find_line_terminator(b"\r\n"), Some((0, 2)));
    }

    #[test]
    fn finds_cr_terminator() {
        assert_eq!(find_line_terminator(b"abc\r"), Some((3, 1)));
        assert_eq!(find_line_terminator(b"\r"), Some((0, 1)));
    }

    #[test]
    fn finds_first_terminator_in_mixed_content() {
        assert_eq!(find_line_terminator(b"abc\rdef\n"), Some((3, 1)));
        assert_eq!(find_line_terminator(b"abc\ndef\r"), Some((3, 1)));
    }

    #[test]
    fn no_terminator_returns_none() {
        assert_eq!(find_line_terminator(b"abc"), None);
        assert_eq!(find_line_terminator(b""), None);
    }

    #[test]
    #[cfg(any(feature = "sse-client", feature = "streamable-http-client"))]
    fn strips_each_line_ending() {
        assert_eq!(strip_line_ending_bytes(b"abc\n"), b"abc");
        assert_eq!(strip_line_ending_bytes(b"abc\r\n"), b"abc");
        assert_eq!(strip_line_ending_bytes(b"abc\r"), b"abc");
        assert_eq!(strip_line_ending_bytes(b"abc"), b"abc");
        assert_eq!(strip_line_ending_bytes(b""), b"");
    }

    #[test]
    #[cfg(any(feature = "sse-client", feature = "streamable-http-client"))]
    fn strips_only_one_line_ending() {
        assert_eq!(strip_line_ending_bytes(b"abc\r\r\n"), b"abc\r");
    }

    #[test]
    #[cfg(any(feature = "sse-client", feature = "streamable-http-client"))]
    fn strips_a_leading_bom() {
        assert_eq!(
            strip_utf8_bom(Bytes::from_static(b"\xEF\xBB\xBFabc")).as_ref(),
            b"abc"
        );
    }

    #[test]
    #[cfg(any(feature = "sse-client", feature = "streamable-http-client"))]
    fn leaves_a_non_leading_bom_alone() {
        assert_eq!(
            strip_utf8_bom(Bytes::from_static(b"a\xEF\xBB\xBFb")).as_ref(),
            b"a\xEF\xBB\xBFb"
        );
    }

    #[test]
    #[cfg(any(feature = "sse-client", feature = "streamable-http-client"))]
    fn leaves_a_partial_bom_alone() {
        assert_eq!(
            strip_utf8_bom(Bytes::from_static(b"\xEF\xBB")).as_ref(),
            b"\xEF\xBB"
        );
    }

    #[test]
    #[cfg(any(feature = "sse-client", feature = "streamable-http-client"))]
    fn splits_field_with_space() {
        assert_eq!(
            split_sse_field_bytes(b"data: x"),
            (b"data".as_slice(), b"x".as_slice())
        );
    }

    #[test]
    #[cfg(any(feature = "sse-client", feature = "streamable-http-client"))]
    fn splits_field_without_space() {
        assert_eq!(
            split_sse_field_bytes(b"data:x"),
            (b"data".as_slice(), b"x".as_slice())
        );
    }

    #[test]
    #[cfg(any(feature = "sse-client", feature = "streamable-http-client"))]
    fn strips_only_one_leading_space() {
        assert_eq!(
            split_sse_field_bytes(b"data:  x"),
            (b"data".as_slice(), b" x".as_slice())
        );
    }

    #[test]
    #[cfg(any(feature = "sse-client", feature = "streamable-http-client"))]
    fn does_not_strip_tabs() {
        assert_eq!(
            split_sse_field_bytes(b"data:\tx"),
            (b"data".as_slice(), b"\tx".as_slice())
        );
    }

    #[test]
    #[cfg(any(feature = "sse-client", feature = "streamable-http-client"))]
    fn empty_values_are_allowed() {
        assert_eq!(
            split_sse_field_bytes(b"data:"),
            (b"data".as_slice(), b"".as_slice())
        );
        assert_eq!(
            split_sse_field_bytes(b"data"),
            (b"data".as_slice(), b"".as_slice())
        );
    }

    #[test]
    #[cfg(any(feature = "sse-client", feature = "streamable-http-client"))]
    fn splits_at_first_colon_only() {
        assert_eq!(
            split_sse_field_bytes(b"a:b:c"),
            (b"a".as_slice(), b"b:c".as_slice())
        );
        assert_eq!(
            split_sse_field_bytes(b"data:{\"a\":1}"),
            (b"data".as_slice(), b"{\"a\":1}".as_slice())
        );
    }

    #[test]
    #[cfg(any(feature = "sse-client", feature = "streamable-http-client"))]
    fn comment_is_not_special_here() {
        // Callers check for comments before calling this helper; the raw split
        // still happens at the first colon.
        assert_eq!(
            split_sse_field_bytes(b":comment"),
            (b"".as_slice(), b"comment".as_slice())
        );
    }

    /// Splits a raw field line and returns its Unicode-trimmed value.
    fn trimmed(line: Bytes, field: &[u8]) -> Bytes {
        let content = strip_line_ending_bytes(&line);
        let (name, value) = split_sse_field_bytes(content);
        assert_eq!(name, field);
        let value_start = content.len() - value.len();
        trim_unicode_slice(&line, value_start, value)
    }

    #[test]
    #[cfg(any(feature = "sse-client", feature = "streamable-http-client"))]
    fn trims_ascii_whitespace() {
        assert_eq!(
            trimmed(Bytes::from_static(b"event:  message \n"), b"event").as_ref(),
            b"message"
        );
    }

    #[test]
    #[cfg(any(feature = "sse-client", feature = "streamable-http-client"))]
    fn trims_unicode_whitespace() {
        let line = Bytes::from("event: \u{00A0}message\u{3000}\n");
        assert_eq!(trimmed(line, b"event").as_ref(), b"message");
    }

    #[test]
    #[cfg(any(feature = "sse-client", feature = "streamable-http-client"))]
    fn preserves_unicode_event_names() {
        let line = Bytes::from("event: رسالة 🚀\n");
        assert_eq!(trimmed(line, b"event").as_ref(), "رسالة 🚀".as_bytes());
    }

    #[test]
    #[cfg(any(feature = "sse-client", feature = "streamable-http-client"))]
    fn unicode_trim_is_zero_copy() {
        // "event: " is 7 bytes, NBSP is 2, so "message" starts at offset 9.
        let line = Bytes::from("event: \u{00A0}message\u{3000}\n");
        let expected_ptr = line[9..16].as_ptr();

        let result = trimmed(line, b"event");

        assert_eq!(result.as_ref(), b"message");
        assert_eq!(result.as_ptr(), expected_ptr, "value was copied");
    }

    #[test]
    #[cfg(any(feature = "sse-client", feature = "streamable-http-client"))]
    fn all_unicode_whitespace_trims_to_empty() {
        let line = Bytes::from("id: \u{00A0}\u{3000}\n");
        assert!(trimmed(line, b"id").is_empty());
    }

    #[test]
    #[cfg(any(feature = "sse-client", feature = "streamable-http-client"))]
    fn invalid_utf8_falls_back_to_lossy_trim() {
        let line = Bytes::from_static(b"id: \xff \n");
        assert_eq!(trimmed(line, b"id").as_ref(), "\u{FFFD}".as_bytes());
    }
}
