//! Guesses about the format of some bytes.
//!
//! This never changes anything. The caller shows the suggestions and a person or an agent picks one.

use serde::Serialize;

/// Only the start of a long input is examined, so suggesting is always fast.
const EXAMINED: usize = 64 * 1024;

/// How likely a suggestion is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    /// The input is allowed in this format, but also in many others.
    Low,
    /// Several signs point to this format.
    Medium,
    /// The input has a clear mark of this format.
    High,
}

/// A transform that may fit the input.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Suggestion {
    /// Name of the transform.
    pub transform: &'static str,
    /// How likely it is.
    pub confidence: Confidence,
    /// What was noticed. It never quotes the input.
    pub reason: &'static str,
}

/// Lists formats that `input` may have, most likely first.
pub fn suggest(input: &[u8]) -> Vec<Suggestion> {
    let complete = input.len() <= EXAMINED;
    let start = input.get(..EXAMINED).unwrap_or(input);
    let mut found = Vec::new();
    let mut add = |transform, confidence, reason| {
        found.push(Suggestion {
            transform,
            confidence,
            reason,
        });
    };
    binary(start, &mut add);
    let text = start.trim_ascii();
    if !text.is_empty()
        && text
            .iter()
            .all(|byte| !byte.is_ascii_control() || b"\t\r\n".contains(byte))
    {
        structure(text, complete, &mut add);
        escapes(text, &mut add);
        alphabets(text, complete, &mut add);
        numbers(text, &mut add);
    }
    found.sort_by_key(|suggestion| std::cmp::Reverse(suggestion.confidence));
    found
}

type Add<'a> = &'a mut dyn FnMut(&'static str, Confidence, &'static str);

fn binary(start: &[u8], add: Add<'_>) {
    if start.starts_with(&[0x1f, 0x8b, 0x08]) {
        add(
            "gzip_decompress",
            Confidence::High,
            "starts with the gzip mark",
        );
    }
    if start.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        add(
            "zstd_decompress",
            Confidence::High,
            "starts with the Zstandard mark",
        );
    }
    if let [
        first @ (0x08 | 0x18 | 0x28 | 0x38 | 0x48 | 0x58 | 0x68 | 0x78),
        second,
        ..,
    ] = start
        && u16::from_be_bytes([*first, *second]).is_multiple_of(31)
    {
        add(
            "zlib_decompress",
            Confidence::Medium,
            "starts with a valid zlib header",
        );
    }
    if start.starts_with(&[0xd9, 0xd9, 0xf7]) {
        add("cbor_decode", Confidence::High, "starts with the CBOR mark");
    }
}

fn structure(text: &[u8], complete: bool, add: Add<'_>) {
    if matches!(text.first(), Some(b'{' | b'[')) {
        if complete && serde_json::from_slice::<serde::de::IgnoredAny>(text).is_ok() {
            add("json_format", Confidence::High, "is valid JSON");
        } else if !complete {
            add("json_format", Confidence::Medium, "starts like JSON");
        }
    }
    if text.starts_with(b"<?xml") {
        add(
            "xml_format",
            Confidence::High,
            "starts with an XML declaration",
        );
    } else if text.first() == Some(&b'<') && text.last() == Some(&b'>') {
        add(
            "xml_format",
            Confidence::Medium,
            "starts and ends like XML or HTML",
        );
    }
    let mut parts = text.split(|&byte| byte == b'.');
    let shape = (parts.next(), parts.next(), parts.next(), parts.next());
    if let (Some(header), Some(payload), Some(signature), None) = shape
        // Base64URL of `{"`.
        && header.starts_with(b"eyJ")
        && [header, payload, signature].iter().all(|part| part.iter().all(|&b| is_url_safe(b)))
    {
        add(
            "jwt_decode",
            Confidence::High,
            "has the three parts of a JSON Web Token",
        );
    }
}

fn is_url_safe(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'
}

/// Counts places where `mark` is followed by something that `accept` recognizes.
fn count(text: &[u8], mark: &[u8], accept: impl Fn(&[u8]) -> bool) -> usize {
    text.windows(mark.len())
        .enumerate()
        .filter(|(at, window)| {
            *window == mark
                && text
                    .get(at.saturating_add(mark.len())..)
                    .is_some_and(&accept)
        })
        .count()
}

fn starts_with_hex(text: &[u8], digits: usize) -> bool {
    text.get(..digits)
        .is_some_and(|digits| digits.iter().all(u8::is_ascii_hexdigit))
}

fn escapes(text: &[u8], add: Add<'_>) {
    let total = count(text, b"%", |_| true);
    let encoded = count(text, b"%", |rest| starts_with_hex(rest, 2));
    if encoded > 0 && encoded == total {
        if count(text, b"%25", |rest| starts_with_hex(rest, 2)) > 0 {
            add(
                "double_url_decode",
                Confidence::Medium,
                "has percent signs that are encoded again",
            );
        }
        add(
            "url_decode",
            Confidence::High,
            "every % is followed by two hexadecimal digits",
        );
    } else if encoded > 0 {
        add(
            "url_decode",
            Confidence::Low,
            "some % are followed by two hexadecimal digits",
        );
    }
    let entity = |rest: &[u8]| {
        let name = rest.iter().take(32).position(|&byte| byte == b';');
        name.and_then(|end| rest.get(..end)).is_some_and(|name| {
            !name.is_empty() && name.iter().all(|&b| b.is_ascii_alphanumeric() || b == b'#')
        })
    };
    if count(text, b"&", entity) > 0 {
        add(
            "html_decode",
            Confidence::High,
            "has HTML character references",
        );
    }
    let braces = |rest: &[u8]| {
        rest.first() == Some(&b'{') && starts_with_hex(rest.get(1..).unwrap_or_default(), 1)
    };
    if count(text, b"\\u", |rest| {
        starts_with_hex(rest, 4) || braces(rest)
    }) > 0
    {
        add("unicode_unescape", Confidence::High, "has \\u escapes");
    }
    if count(text, b"=", |rest| {
        rest.starts_with(b"\r\n") || rest.starts_with(b"\n")
    }) > 0
        && count(text, b"=", |rest| starts_with_hex(rest, 2)) > 0
    {
        add(
            "quoted_printable_decode",
            Confidence::Medium,
            "has = escapes and lines that end in =",
        );
    }
    if text.split(|&byte| byte == b'.').any(|label| {
        label
            .get(..4)
            .is_some_and(|start| start.eq_ignore_ascii_case(b"xn--"))
    }) {
        add(
            "punycode_decode",
            Confidence::High,
            "has a host name label that starts with xn--",
        );
    }
}

fn alphabets(text: &[u8], complete: bool, add: Add<'_>) {
    let has = |accept: fn(&u8) -> bool| text.iter().any(accept);
    let only_digits = text.iter().all(u8::is_ascii_digit);
    if text.len() >= 8
        && text.iter().all(|&byte| matches!(byte, b'0' | b'1' | b' '))
        && text
            .split(|&byte| byte == b' ')
            .all(|word| word.len().is_multiple_of(8))
    {
        add(
            "binary_decode",
            Confidence::High,
            "has only groups of eight 0 and 1",
        );
        return;
    }
    let even = !complete || text.len().is_multiple_of(2);
    if text.len() >= 8 && even && text.iter().all(u8::is_ascii_hexdigit) {
        let (confidence, reason) = if only_digits {
            (Confidence::Low, "has an even number of digits")
        } else {
            (Confidence::Medium, "has only pairs of hexadecimal digits")
        };
        add("hex_decode", confidence, reason);
    }
    let end = text
        .iter()
        .rposition(|&byte| byte != b'=')
        .map_or(0, |last| last.saturating_add(1));
    let (body, padding) = (
        text.get(..end).unwrap_or_default(),
        text.len().saturating_sub(end),
    );
    // One character left over cannot encode a byte.
    if body.len() < 8 || padding > 2 || (complete && body.len() % 4 == 1) {
        return;
    }
    let padded = padding > 0 && text.len().is_multiple_of(4);
    let varied =
        has(u8::is_ascii_uppercase) && has(u8::is_ascii_lowercase) && has(u8::is_ascii_digit);
    let confidence = match (padded, varied) {
        (true, _) => Confidence::High,
        (false, true) => Confidence::Medium,
        (false, false) => Confidence::Low,
    };
    if body
        .iter()
        .all(|&b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/')
    {
        add(
            "base64_decode",
            confidence,
            "has only characters of the Base64 alphabet",
        );
    } else if body.iter().all(|&byte| is_url_safe(byte)) {
        add(
            "base64url_decode",
            confidence,
            "has only characters of the URL-safe Base64 alphabet",
        );
    }
    if text.len().is_multiple_of(8)
        && body
            .iter()
            .all(|b| b.is_ascii_uppercase() || (b'2'..=b'7').contains(b))
    {
        add(
            "base32_decode",
            Confidence::Medium,
            "has only characters of the Base32 alphabet",
        );
    }
}

fn numbers(text: &[u8], add: Add<'_>) {
    if text.iter().all(u8::is_ascii_digit) {
        match text.len() {
            // From 2001 to 2286, in seconds and milliseconds.
            10 => add(
                "unix_to_iso",
                Confidence::Medium,
                "has the length of a Unix time in seconds",
            ),
            13 => add(
                "unix_to_iso",
                Confidence::Medium,
                "has the length of a Unix time in milliseconds",
            ),
            17..=19 => add(
                "snowflake_inspect",
                Confidence::Low,
                "has the length of a Snowflake identifier",
            ),
            _ => {}
        }
    }
    if text.len() == 36
        && std::str::from_utf8(text).is_ok_and(|text| uuid::Uuid::try_parse(text).is_ok())
    {
        add("uuid_inspect", Confidence::High, "is a UUID");
    }
    if text.len() == 24 && text.iter().all(u8::is_ascii_hexdigit) {
        add(
            "objectid_inspect",
            Confidence::Low,
            "has the length of a MongoDB ObjectId",
        );
    }
    let ulid =
        |byte: &u8| byte.is_ascii_digit() || (byte.is_ascii_uppercase() && !b"ILOU".contains(byte));
    if text.len() == 26 && matches!(text.first(), Some(b'0'..=b'7')) && text.iter().all(ulid) {
        add(
            "ulid_inspect",
            Confidence::Medium,
            "has the length and alphabet of a ULID",
        );
    }
    if text.len() >= 20
        && text.get(4) == Some(&b'-')
        && text.get(7) == Some(&b'-')
        && text.get(10) == Some(&b'T')
    {
        add(
            "iso_to_unix",
            Confidence::High,
            "is written like an ISO 8601 time",
        );
    }
}
