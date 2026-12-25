//! Chunked bodies, joined the way different servers join them.
//!
//! A request can hide in chunk data so that no line of the raw bytes shows it: `GET /ad` in one
//! chunk and `min HTTP/1.1` in the next. A front server that passes the joined body on makes it
//! visible, so every joined form is read as well.

use super::lines::{LineEnd, is_wide_space, lines, trim};

/// Joins a body that every server reads the same way: plain sizes, CRLF everywhere, no trailers
/// and nothing after the end. Returns `None` for anything else.
pub(super) fn join_strict(mut rest: &[u8]) -> Option<Vec<u8>> {
    let mut joined = Vec::new();
    loop {
        let (_, line) = lines(rest, LineEnd::CrLf).next()?;
        let is_plain = (1..=8).contains(&line.len()) && line.iter().all(u8::is_ascii_hexdigit);
        if !is_plain {
            return None;
        }
        let size = usize::from_str_radix(str::from_utf8(line).ok()?, 16).ok()?;
        rest = rest.get(line.len()..)?.strip_prefix(b"\r\n")?;
        if size == 0 {
            return (rest == b"\r\n").then_some(joined);
        }
        let (data, after) = rest.split_at_checked(size)?;
        joined.extend_from_slice(data);
        rest = after.strip_prefix(b"\r\n")?;
    }
}

/// How a server reads a chunk size with more digits than fit in 32 bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Overflow {
    /// As a huge number, so that everything left is data.
    Huge,
    /// By its last 32 bits.
    Wraps,
}

/// Joins as much as a tolerant server would. Data after damage is kept as it is.
pub(super) fn join_tolerant(mut rest: &[u8], end: LineEnd, overflow: Overflow) -> Vec<u8> {
    let mut joined = Vec::new();
    loop {
        let mut split = lines(rest, end);
        let line = split.next().map_or(&b""[..], |(_, line)| line);
        let Some(size) = size(line, overflow) else {
            joined.extend_from_slice(rest);
            return joined;
        };
        let Some((start, _)) = split.next() else {
            return joined;
        };
        rest = rest.get(start..).unwrap_or_default();
        if size == 0 {
            // Trailers, or whatever a server that stops here reads next.
            joined.extend_from_slice(rest);
            return joined;
        }
        let (data, after) = rest.split_at_checked(size).unwrap_or((rest, b""));
        joined.extend_from_slice(data);
        rest = after
            .strip_prefix(b"\r\n")
            .or_else(|| after.strip_prefix(b"\n"))
            .unwrap_or(after);
        if rest.is_empty() {
            return joined;
        }
    }
}

/// Reads a size with spaces, a sign, `0x` or an extension around it.
fn size(line: &[u8], overflow: Overflow) -> Option<usize> {
    let line = trim(line, is_wide_space);
    let line = line.strip_prefix(b"+").unwrap_or(line);
    let line = match line {
        [b'0', b'x' | b'X', rest @ ..] => rest,
        other => other,
    };
    let digits = line
        .iter()
        .position(|byte| !byte.is_ascii_hexdigit())
        .unwrap_or(line.len());
    let (digits, after) = line.split_at_checked(digits)?;
    let ends_clearly = after
        .first()
        .is_none_or(|&byte| byte == b';' || is_wide_space(byte));
    if digits.is_empty() || !ends_clearly {
        return None;
    }
    let mut value = 0_u64;
    let mut is_huge = false;
    for &digit in digits {
        is_huge |= value >> 28 != 0;
        value = (value << 4) | u64::from(char::from(digit).to_digit(16).unwrap_or(0));
        value &= 0xffff_ffff;
    }
    if is_huge && overflow == Overflow::Huge {
        return Some(usize::MAX);
    }
    usize::try_from(value).ok()
}

/// Removes every line that looks like a chunk size, together with the line ends around it.
///
/// It finds what the exact joins miss: chunked bodies inside a hidden request, or after a point
/// where servers disagree.
pub(super) fn without_size_lines(bytes: &[u8], end: LineEnd) -> Vec<u8> {
    let mut joined = Vec::with_capacity(bytes.len());
    let mut kept = 0_usize;
    let mut before = 0_usize;
    let mut split = lines(bytes, end).peekable();
    while let Some((start, line)) = split.next() {
        let next = split.peek().map_or(bytes.len(), |(next, _)| *next);
        if size(line, Overflow::Huge).is_some() {
            joined.extend_from_slice(bytes.get(kept..before.max(kept)).unwrap_or_default());
            kept = next;
        }
        before = start.saturating_add(line.len());
    }
    joined.extend_from_slice(bytes.get(kept..).unwrap_or_default());
    joined
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{LineEnd, Overflow, join_strict, join_tolerant, without_size_lines};

    fn chunked(parts: &[Vec<u8>]) -> Vec<u8> {
        let mut body = Vec::new();
        for part in parts.iter().filter(|part| !part.is_empty()) {
            body.extend(format!("{:x}\r\n", part.len()).into_bytes());
            body.extend_from_slice(part);
            body.extend_from_slice(b"\r\n");
        }
        body.extend_from_slice(b"0\r\n\r\n");
        body
    }

    #[test]
    fn only_one_clear_form_is_strict() {
        assert_eq!(join_strict(b"3\r\nabc\r\n0\r\n\r\n").unwrap(), b"abc");
        for body in [
            &b""[..],
            b"3\r\nabc\r\n0\r\n",
            b"3\r\nabc\r\n0\r\n\r\nx",
            b"3;x\r\nabc\r\n0\r\n\r\n",
            b"3 \r\nabc\r\n0\r\n\r\n",
            b"+3\r\nabc\r\n0\r\n\r\n",
            b"3\nabc\r\n0\r\n\r\n",
            b"3\r\nabcd\r\n0\r\n\r\n",
            b"0\r\nX: y\r\n\r\n",
            b"100000003\r\nabc\r\n0\r\n\r\n",
        ] {
            assert_eq!(join_strict(body), None, "{}", body.escape_ascii());
        }
    }

    #[test]
    fn tolerant_joins_follow_odd_sizes() {
        for body in [
            &b"3\r\nGET\r\n2\r\n /\r\n0\r\n"[..],
            b"3;a=b\r\nGET\r\n2 ; c\r\n /\r\n0\r\n",
            b" 3\nGET\n0x2\n /\n0\n",
            b"100000003\r\nGET\r\n+2\r\n /\r\n0\r\n",
        ] {
            assert_eq!(
                join_tolerant(body, LineEnd::Lf, Overflow::Wraps),
                b"GET /",
                "{}",
                body.escape_ascii()
            );
        }
        let huge = b"100000003\r\nGET\r\n2\r\n /";
        assert_eq!(
            join_tolerant(huge, LineEnd::Lf, Overflow::Huge),
            b"GET\r\n2\r\n /"
        );
    }

    proptest! {
        #[test]
        fn every_join_restores_the_data(
            parts in prop::collection::vec(prop::collection::vec(b' '..=b'~', 0..20), 0..6)
        ) {
            let body = chunked(&parts);
            let data = parts.concat();
            prop_assert_eq!(join_strict(&body).unwrap(), data.clone());
            let tolerant = join_tolerant(&body, LineEnd::Lf, Overflow::Huge);
            prop_assert!(tolerant.starts_with(&data));
        }

        #[test]
        fn removing_size_lines_joins_split_words(
            first in "[g-z]{1,20}", second in "[g-z]{1,20}", middle in "[g-z]{0,9}"
        ) {
            let parts = [first.clone().into(), middle.clone().into(), second.clone().into()];
            let joined = without_size_lines(&chunked(&parts), LineEnd::CrLf);
            let text = String::from_utf8(joined).unwrap();
            prop_assert!(text.contains(&format!("{first}{middle}{second}")), "{}", text);
        }

        #[test]
        fn joins_never_panic_or_grow(body in prop::collection::vec(any::<u8>(), 0..200)) {
            for end in [LineEnd::Any, LineEnd::Lf, LineEnd::CrLf] {
                for overflow in [Overflow::Huge, Overflow::Wraps] {
                    prop_assert!(join_tolerant(&body, end, overflow).len() <= body.len());
                }
                prop_assert!(without_size_lines(&body, end).len() <= body.len());
            }
            let _ = join_strict(&body);
        }
    }
}
