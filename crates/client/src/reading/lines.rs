//! Splitting bytes the way tolerant and strict parsers do.

use memchr::{memchr, memchr2, memmem};

/// What ends a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LineEnd {
    /// CRLF, a lone LF or a lone CR, as in the most tolerant parsers.
    Any,
    /// LF. A CR before it stays part of the line.
    Lf,
    /// CRLF only.
    CrLf,
}

/// Lines with their start position. The last one may have no line end.
#[derive(Clone)]
pub(super) struct Lines<'a> {
    bytes: &'a [u8],
    at: usize,
    end: LineEnd,
    done: bool,
}

pub(super) const fn lines(bytes: &[u8], end: LineEnd) -> Lines<'_> {
    Lines {
        bytes,
        at: 0,
        end,
        done: false,
    }
}

impl<'a> Iterator for Lines<'a> {
    type Item = (usize, &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let start = self.at;
        let rest = self.bytes.get(start..).unwrap_or_default();
        let found = match self.end {
            LineEnd::Any => memchr2(b'\r', b'\n', rest).map(|at| {
                let is_pair = rest.get(at..).is_some_and(|end| end.starts_with(b"\r\n"));
                (at, if is_pair { 2 } else { 1 })
            }),
            LineEnd::Lf => memchr(b'\n', rest).map(|at| (at, 1)),
            LineEnd::CrLf => memmem::find(rest, b"\r\n").map(|at| (at, 2)),
        };
        let (length, skip) = found.unwrap_or_else(|| {
            self.done = true;
            (rest.len(), 0)
        });
        self.at = start.saturating_add(length).saturating_add(skip);
        Some((start, rest.get(..length).unwrap_or_default()))
    }
}

/// Characters that some parser treats as space: everything up to `0x20`, and the two that
/// Python's text functions also split at.
pub(super) const fn is_wide_space(byte: u8) -> bool {
    byte <= b' ' || matches!(byte, 0x7f | 0x85 | 0xa0)
}

/// Spaces between the parts of a request line, for most parsers.
pub(super) const fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | 0x0b | 0x0c)
}

pub(super) fn trim(mut bytes: &[u8], is_space: fn(u8) -> bool) -> &[u8] {
    while let [first, rest @ ..] = bytes
        && is_space(*first)
    {
        bytes = rest;
    }
    while let [rest @ .., last] = bytes
        && is_space(*last)
    {
        bytes = rest;
    }
    bytes
}

/// Bytes that belong to a header name or method in the specification.
pub(super) const fn is_token_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'!' | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'-'
                | b'.'
                | b'^'
                | b'_'
                | b'`'
                | b'|'
                | b'~'
        )
}

pub(super) fn is_token(bytes: &[u8]) -> bool {
    !bytes.is_empty() && bytes.iter().copied().all(is_token_byte)
}

#[cfg(test)]
mod tests {
    use super::{LineEnd, lines};

    fn split(bytes: &[u8], end: LineEnd) -> Vec<(usize, &[u8])> {
        lines(bytes, end).collect()
    }

    #[test]
    fn each_kind_of_line_end_is_its_own_reading() {
        let text = b"a\r\nb\nc\rd";
        assert_eq!(
            split(text, LineEnd::Any),
            [(0, &b"a"[..]), (3, b"b"), (5, b"c"), (7, b"d")]
        );
        assert_eq!(
            split(text, LineEnd::Lf),
            [(0, &b"a\r"[..]), (3, b"b"), (5, b"c\rd")]
        );
        assert_eq!(
            split(text, LineEnd::CrLf),
            [(0, &b"a"[..]), (3, b"b\nc\rd")]
        );
        assert_eq!(split(b"", LineEnd::Any), [(0, &b""[..])]);
        assert_eq!(split(b"\n\r", LineEnd::Any).len(), 3);
    }
}
