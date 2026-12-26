//! The one form of a request that every server reads the same way.

use super::{
    chunks::join_strict,
    ends_with_connect,
    lines::{LineEnd, is_token, lines, trim},
    names::{Role, role},
};

use crate::Field;

/// Most header lines of a clear message. A longer one is read as text.
const MAX_FIELDS: usize = 10_000;

/// Largest body length with a single reading. Beyond 32 bits some servers wrap around.
const MAX_LENGTH_DIGITS: usize = 9;

pub(super) struct Clear<'a> {
    pub(super) fields: Vec<(&'a [u8], &'a [u8])>,
    pub(super) body: &'a [u8],
    pub(super) is_chunked: bool,
}

/// A clear request, taken apart into owned pieces.
pub(crate) struct ClearRequest {
    pub(crate) method: Vec<u8>,
    pub(crate) target: Vec<u8>,
    pub(crate) fields: Vec<Field>,
    pub(crate) body: Vec<u8>,
}

/// Takes a message apart if every server reads it the same way.
pub(crate) fn clear_request(message: &[u8]) -> Option<ClearRequest> {
    let clear = parse(message)?;
    let mut words = message.split(|&byte| byte == b' ');
    Some(ClearRequest {
        method: words.next()?.to_vec(),
        target: words.next()?.to_vec(),
        fields: clear
            .fields
            .iter()
            .map(|(name, value)| Field::new(*name, value.trim_ascii()))
            .collect(),
        body: clear.body.to_vec(),
    })
}

/// Splits a message, or returns `None` if any part of it leaves room for a second reading.
///
/// It asks for: three words in the request line with single spaces, CRLF line ends, valid header
/// names directly before the colon, no control characters, no continuation lines, and exactly one
/// way to find the end of the body, which is also the end of the message.
pub(super) fn parse(message: &[u8]) -> Option<Clear<'_>> {
    let Split {
        clear,
        length,
        is_newer,
        is_tunnel,
    } = split(message)?;
    let ends_here = if clear.is_chunked {
        is_newer && join_strict(clear.body).is_some()
    } else {
        clear.body.len() == length.unwrap_or(0)
    };
    let has_body = clear.is_chunked || !clear.body.is_empty();
    (ends_here && !(is_tunnel && has_body)).then_some(clear)
}

/// Splits the head of a message whose body follows later, and returns the length of that body.
pub(super) fn parse_head(head: &[u8]) -> Option<(Clear<'_>, usize)> {
    let split = split(head)?;
    let length = split.length.filter(|length| *length > 0)?;
    (split.clear.body.is_empty() && !split.is_tunnel).then_some((split.clear, length))
}

/// A message whose head has one reading. Whether its body ends right is still open.
struct Split<'a> {
    clear: Clear<'a>,
    /// The length that the head names.
    length: Option<usize>,
    /// Whether it is HTTP/1.1, which knows chunks.
    is_newer: bool,
    is_tunnel: bool,
}

fn split(message: &[u8]) -> Option<Split<'_>> {
    let head = memchr::memmem::find(message, b"\r\n\r\n")?;
    let body = message.get(head.checked_add(4)?..)?;
    let mut rows = lines(message.get(..head)?, LineEnd::CrLf);
    let (_, first) = rows.next()?;
    let mut words = first.split(|&byte| byte == b' ');
    let (method, target, version) = (words.next()?, words.next()?, words.next()?);
    let is_plain = words.next().is_none()
        && is_token(method)
        && !target.is_empty()
        && target.iter().all(u8::is_ascii_graphic)
        && matches!(version, b"HTTP/1.1" | b"HTTP/1.0");
    if !is_plain {
        return None;
    }

    let mut fields = Vec::new();
    let mut length = None;
    let mut is_chunked = false;
    for (_, line) in rows {
        let colon = memchr::memchr(b':', line)?;
        let (name, value) = line.split_at_checked(colon)?;
        let value = value.get(1..)?;
        let is_valid = is_token(name)
            && value
                .iter()
                .all(|&byte| byte == b'\t' || (byte >= b' ' && byte != 0x7f));
        if !is_valid || fields.len() >= MAX_FIELDS {
            return None;
        }
        if role(name, false) == Some(Role::Framing) {
            let value = trim(value, |byte| matches!(byte, b' ' | b'\t'));
            if length.is_some() || is_chunked {
                return None;
            }
            if name.eq_ignore_ascii_case(b"content-length") {
                let is_plain = (1..=MAX_LENGTH_DIGITS).contains(&value.len())
                    && value.iter().all(u8::is_ascii_digit);
                if !is_plain {
                    return None;
                }
                length = Some(str::from_utf8(value).ok()?.parse::<usize>().ok()?);
            } else if name.eq_ignore_ascii_case(b"transfer-encoding") && value == b"chunked" {
                is_chunked = true;
            } else {
                return None;
            }
        }
        fields.push((name, value));
    }
    Some(Split {
        clear: Clear {
            fields,
            body,
            is_chunked,
        },
        length,
        is_newer: version == b"HTTP/1.1",
        is_tunnel: ends_with_connect(method),
    })
}
