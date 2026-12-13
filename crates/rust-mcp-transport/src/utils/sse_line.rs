//! Shared helpers for splitting SSE lines and fields.
//!
//! The WHATWG SSE grammar allows three line endings (`CRLF`, `CR`, and `LF`)
//! and defines the field split as "everything before the first colon, minus one
//! leading space from the value". Keeping the logic in one place ensures the
//! Streamable HTTP parser and the legacy SSE stream agree byte-for-byte.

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
/// This is the allocation-free byte form used by the legacy SSE stream. The
/// returned slice still borrows `line`.
#[cfg(feature = "sse")]
pub(crate) fn strip_line_ending_bytes(line: &[u8]) -> &[u8] {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    line.strip_suffix(b"\r").unwrap_or(line)
}

/// Splits a terminator-free SSE field line at the first `:`.
///
/// Per the SSE spec, at most one leading space is removed from the value.
/// A line without a colon is a field with an empty value. Callers are
/// responsible for skipping comments (lines starting with `:`) first.
#[cfg(feature = "streamable-http")]
pub(crate) fn split_sse_field(line: &str) -> (&str, &str) {
    let (name, value) = line.split_once(':').unwrap_or((line, ""));
    let value = value.strip_prefix(' ').unwrap_or(value);
    (name, value)
}

/// Byte form of [`split_sse_field`] for hot paths that must not validate or
/// allocate UTF-8.
///
/// Returns `(name, value)` with at most one leading space removed from the
/// value. A line without a colon has an empty value. Callers are responsible
/// for skipping comments (lines starting with `:`) first.
#[cfg(feature = "sse")]
pub(crate) fn split_sse_field_bytes(line: &[u8]) -> (&[u8], &[u8]) {
    let (name, value) = match line.iter().position(|&byte| byte == b':') {
        Some(index) => (&line[..index], &line[index + 1..]),
        None => (line, &line[line.len()..]),
    };
    let value = value.strip_prefix(b" ").unwrap_or(value);
    (name, value)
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
    #[cfg(feature = "sse")]
    fn strips_each_line_ending() {
        assert_eq!(strip_line_ending_bytes(b"abc\n"), b"abc");
        assert_eq!(strip_line_ending_bytes(b"abc\r\n"), b"abc");
        assert_eq!(strip_line_ending_bytes(b"abc\r"), b"abc");
        assert_eq!(strip_line_ending_bytes(b"abc"), b"abc");
        assert_eq!(strip_line_ending_bytes(b""), b"");
    }

    #[test]
    #[cfg(feature = "sse")]
    fn strips_only_one_line_ending() {
        assert_eq!(strip_line_ending_bytes(b"abc\r\r\n"), b"abc\r");
    }

    #[test]
    #[cfg(feature = "streamable-http")]
    fn splits_field_with_space() {
        assert_eq!(split_sse_field("data: x"), ("data", "x"));
    }

    #[test]
    #[cfg(feature = "streamable-http")]
    fn splits_field_without_space() {
        assert_eq!(split_sse_field("data:x"), ("data", "x"));
    }

    #[test]
    #[cfg(feature = "streamable-http")]
    fn strips_only_one_leading_space() {
        assert_eq!(split_sse_field("data:  x"), ("data", " x"));
    }

    #[test]
    #[cfg(feature = "streamable-http")]
    fn does_not_strip_tabs() {
        assert_eq!(split_sse_field("data:\tx"), ("data", "\tx"));
    }

    #[test]
    #[cfg(feature = "streamable-http")]
    fn empty_values_are_allowed() {
        assert_eq!(split_sse_field("data:"), ("data", ""));
        assert_eq!(split_sse_field("data"), ("data", ""));
    }

    #[test]
    #[cfg(feature = "streamable-http")]
    fn splits_at_first_colon_only() {
        assert_eq!(split_sse_field("a:b:c"), ("a", "b:c"));
        assert_eq!(split_sse_field("data:{\"a\":1}"), ("data", "{\"a\":1}"));
    }

    #[test]
    #[cfg(feature = "streamable-http")]
    fn comment_is_not_special_here() {
        // Callers check for comments before calling this helper; the raw split
        // still happens at the first colon.
        assert_eq!(split_sse_field(":comment"), ("", "comment"));
    }

    #[test]
    #[cfg(feature = "sse")]
    fn bytes_split_field_with_space() {
        assert_eq!(
            split_sse_field_bytes(b"data: x"),
            (b"data".as_slice(), b"x".as_slice())
        );
    }

    #[test]
    #[cfg(feature = "sse")]
    fn bytes_split_field_without_space() {
        assert_eq!(
            split_sse_field_bytes(b"data:x"),
            (b"data".as_slice(), b"x".as_slice())
        );
    }

    #[test]
    #[cfg(feature = "sse")]
    fn bytes_strip_only_one_leading_space() {
        assert_eq!(
            split_sse_field_bytes(b"data:  x"),
            (b"data".as_slice(), b" x".as_slice())
        );
    }

    #[test]
    #[cfg(feature = "sse")]
    fn bytes_do_not_strip_tabs() {
        assert_eq!(
            split_sse_field_bytes(b"data:\tx"),
            (b"data".as_slice(), b"\tx".as_slice())
        );
    }

    #[test]
    #[cfg(feature = "sse")]
    fn bytes_empty_values_are_allowed() {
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
    #[cfg(feature = "sse")]
    fn bytes_split_at_first_colon_only() {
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
    #[cfg(feature = "sse")]
    fn bytes_comment_is_not_special_here() {
        assert_eq!(
            split_sse_field_bytes(b":comment"),
            (b"".as_slice(), b"comment".as_slice())
        );
    }
}
