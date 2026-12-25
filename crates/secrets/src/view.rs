//! Readings of a text with one kind of encoding removed.
//!
//! An encoder may escape any selection of characters, so there is no fixed list of encoded forms
//! to search for. Decoding the text and searching the result finds every selection. Each reading
//! remembers where its bytes came from, so that a match can be removed from the original.

use std::ops::Range;

/// Longest HTML entity that is decoded, without `&` and `;`.
const MAX_ENTITY: usize = 8;

/// One decoded unit: how many input bytes it used and what they mean.
type Unit = Option<(usize, Decoded)>;

enum Decoded {
    Byte(u8),
    Character(char),
    Nothing,
}

/// A text after decoding.
pub(crate) struct View {
    bytes: Vec<u8>,
    /// Which part of the original each byte came from. Empty for the original itself.
    origins: Vec<(usize, usize)>,
}

impl View {
    /// Returns the original text and every reading that differs from it.
    pub(crate) fn all(input: &[u8]) -> Vec<Self> {
        let original = Self {
            bytes: input.to_vec(),
            origins: Vec::new(),
        };
        let mut views = Vec::new();
        for (marker, decode) in [
            (b'%', percent as fn(&[u8]) -> Unit),
            (b'\\', json),
            (b'&', html),
        ] {
            // Twice, because a value is often encoded again when it is put into another message.
            if let Some(once) = original.decode(marker, decode) {
                let twice = once.decode(marker, decode);
                views.push(once);
                views.extend(twice);
            }
        }
        let joined: Vec<Self> = std::iter::once(&original)
            .chain(&views)
            .filter_map(|view| view.decode(b'\n', line_break))
            .collect();
        views.extend(joined);
        views.push(original);
        views
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The part of the original that a range of this reading came from.
    pub(crate) fn source(&self, range: Range<usize>) -> Range<usize> {
        let last = range.end.saturating_sub(1).max(range.start);
        self.origin(range.start).0..self.origin(last).1
    }

    fn origin(&self, index: usize) -> (usize, usize) {
        let itself = (index, index.saturating_add(1));
        self.origins.get(index).copied().unwrap_or(itself)
    }

    fn decode(&self, marker: u8, decode: fn(&[u8]) -> Unit) -> Option<Self> {
        if !self.bytes.contains(&marker) {
            return None;
        }
        let mut bytes = Vec::with_capacity(self.bytes.len());
        let mut origins = Vec::with_capacity(self.bytes.len());
        let mut index = 0_usize;
        while let Some(rest) = self.bytes.get(index..)
            && let Some(&first) = rest.first()
        {
            let (length, decoded) = decode(rest).unwrap_or((1, Decoded::Byte(first)));
            match decoded {
                Decoded::Byte(byte) => bytes.push(byte),
                Decoded::Character(character) => {
                    let mut buffer = [0; 4];
                    bytes.extend_from_slice(character.encode_utf8(&mut buffer).as_bytes());
                }
                Decoded::Nothing => {}
            }
            let next = index.saturating_add(length);
            let source = self.source(index..next);
            origins.resize(bytes.len(), (source.start, source.end));
            index = next;
        }
        Some(Self { bytes, origins })
    }
}

fn number(digits: &[u8], radix: u32) -> Option<u32> {
    // `from_str_radix` would also accept a sign.
    if !digits.iter().all(u8::is_ascii_alphanumeric) {
        return None;
    }
    u32::from_str_radix(std::str::from_utf8(digits).ok()?, radix).ok()
}

fn percent(rest: &[u8]) -> Unit {
    let digits = rest.strip_prefix(b"%")?.get(..2)?;
    let byte = u8::try_from(number(digits, 16)?).ok()?;
    Some((3, Decoded::Byte(byte)))
}

fn json(rest: &[u8]) -> Unit {
    let escape = rest.strip_prefix(b"\\")?;
    let byte = match escape.first()? {
        b'n' => b'\n',
        b'r' => b'\r',
        b't' => b'\t',
        b'b' => 8,
        b'f' => 12,
        b'u' => return unicode(rest),
        b'x' => {
            let code = u8::try_from(number(escape.get(1..3)?, 16)?).ok()?;
            return Some((4, Decoded::Byte(code)));
        }
        byte @ (b'"' | b'\\' | b'/' | b'\'') => *byte,
        _ => return None,
    };
    Some((2, Decoded::Byte(byte)))
}

fn unicode(rest: &[u8]) -> Unit {
    let unit = |text: &[u8]| number(text.strip_prefix(b"\\u")?.get(..4)?, 16);
    let first = unit(rest)?;
    if let Some(character) = char::from_u32(first) {
        return Some((6, Decoded::Character(character)));
    }
    // Characters beyond the first plane are written as two escapes.
    let second = unit(rest.get(6..)?)?;
    let pair = [u16::try_from(first).ok()?, u16::try_from(second).ok()?];
    let character = char::decode_utf16(pair).next()?.ok()?;
    Some((12, Decoded::Character(character)))
}

fn html(rest: &[u8]) -> Unit {
    let entity = rest.strip_prefix(b"&")?;
    let length = entity.iter().take(MAX_ENTITY).position(|&b| b == b';')?;
    let name = entity.get(..length)?;
    let character = match name {
        b"amp" => '&',
        b"lt" => '<',
        b"gt" => '>',
        b"quot" => '"',
        b"apos" => '\'',
        [b'#', b'x' | b'X', digits @ ..] => char::from_u32(number(digits, 16)?)?,
        [b'#', digits @ ..] => char::from_u32(number(digits, 10)?)?,
        _ => return None,
    };
    Some((length.saturating_add(2), Decoded::Character(character)))
}

/// Joins wrapped lines, as in Base64 of mail and key files.
fn line_break(rest: &[u8]) -> Unit {
    matches!(rest.first(), Some(b'\r' | b'\n')).then_some((1, Decoded::Nothing))
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::View;

    fn readings(input: &str) -> Vec<String> {
        View::all(input.as_bytes())
            .iter()
            .map(|view| String::from_utf8_lossy(view.bytes()).into_owned())
            .collect()
    }

    #[test]
    fn decodes_each_kind_of_escape() {
        for (input, expected) in [
            ("a%2fb%zz%", "a/b%zz%"),
            ("a%252fb", "a/b"),
            (r#"a\/b\"\u0063\ud83d\ude00\q"#, "a/b\"c\u{1f600}\\q"),
            (r"\x41\ud83d", r"A\ud83d"),
            ("&amp;&#47;&#x2F;&lt;&unknown;&", "&//<&unknown;&"),
            ("ab\r\ncd", "abcd"),
        ] {
            assert!(readings(input).iter().any(|r| r == expected), "{input}");
        }
    }

    #[test]
    fn a_range_leads_back_to_the_encoded_text() {
        let input = b"x=%41%42;";
        let view = View::all(input).into_iter().next().unwrap();
        assert_eq!(view.bytes(), b"x=AB;");
        assert_eq!(view.source(2..4), 2..8);
        assert_eq!(view.source(4..5), 8..9);
        let joined = View::all(b"ab\ncd").into_iter().next().unwrap();
        assert_eq!(joined.source(0..2), 0..2);
        assert_eq!(joined.source(1..3), 1..4);
    }

    proptest! {
        #[test]
        fn ranges_always_fit_the_original(input in prop::collection::vec(any::<u8>(), 0..60)) {
            for view in View::all(&input) {
                let length = view.bytes().len();
                if length > 0 {
                    let all = view.source(0..length);
                    prop_assert!(all.end <= input.len() && all.start < all.end);
                }
            }
        }
    }
}
