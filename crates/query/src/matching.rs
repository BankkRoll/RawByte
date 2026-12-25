//! How text is compared.
//!
//! Every search path must use this module, or produce the same result, so that an index and the
//! evaluator never disagree.
//!
//! Ignoring case means comparing the [folded](fold) forms:
//!
//! - An ASCII letter equals only the same ASCII letter in either case. An index that ignores ASCII
//!   case is therefore exact whenever the searched text is ASCII.
//! - Any other character equals the characters that share its single-character lowercase form.
//! - Bytes that are not valid UTF-8 equal only themselves.
//!
//! Text is not normalized otherwise: a composed `é` differs from `e` with a combining accent,
//! because the difference can matter in a security test.

use std::borrow::Cow;

use memchr::memmem::Finder;

use crate::tree::Case;

/// Lowercases text for comparison. The input may be any bytes.
pub fn fold(text: &[u8]) -> Cow<'_, [u8]> {
    if text.is_ascii() {
        return if text.iter().any(u8::is_ascii_uppercase) {
            Cow::Owned(text.to_ascii_lowercase())
        } else {
            Cow::Borrowed(text)
        };
    }
    let mut folded = Vec::with_capacity(text.len());
    for chunk in text.utf8_chunks() {
        for char in chunk.valid().chars() {
            let mut buffer = [0; 4];
            folded.extend_from_slice(fold_char(char).encode_utf8(&mut buffer).as_bytes());
        }
        folded.extend_from_slice(chunk.invalid());
    }
    Cow::Owned(folded)
}

fn fold_char(char: char) -> char {
    if char.is_ascii() {
        return char.to_ascii_lowercase();
    }
    let mut lower = char.to_lowercase();
    match (lower.next(), lower.next()) {
        // The Kelvin sign lowercases to an ASCII k, which would break exact ASCII indexes.
        (Some(single), None) if !single.is_ascii() => single,
        _ => char,
    }
}

/// Text to look for, prepared once for many comparisons.
#[derive(Clone, Debug)]
pub struct Needle {
    // Boxed because a finder takes about 300 bytes.
    finder: Box<Finder<'static>>,
    case: Case,
}

impl Needle {
    /// Prepares the text.
    pub fn new(text: &str, case: Case) -> Self {
        let bytes = match case {
            Case::Ignore => fold(text.as_bytes()),
            Case::Sensitive => Cow::Borrowed(text.as_bytes()),
        };
        Self {
            finder: Box::new(Finder::new(&bytes).into_owned()),
            case,
        }
    }

    /// Whether the whole text is the same.
    pub fn equals(&self, text: &[u8]) -> bool {
        *self.prepare(text) == *self.finder.needle()
    }

    /// Whether the text contains the needle anywhere.
    pub fn is_in(&self, text: &[u8]) -> bool {
        self.finder.find(&self.prepare(text)).is_some()
    }

    fn prepare<'a>(&self, text: &'a [u8]) -> Cow<'a, [u8]> {
        match self.case {
            Case::Ignore => fold(text),
            Case::Sensitive => Cow::Borrowed(text),
        }
    }

    /// Whether a content type is the same type or belongs to the named group.
    ///
    /// `application/problem+json; charset=utf-8` matches `application/problem+json`,
    /// `application`, `problem+json` and `json`. Parameters are ignored.
    pub fn is_media_type(&self, content_type: &[u8]) -> bool {
        let essence = content_type
            .split(|byte| *byte == b';')
            .next()
            .unwrap_or_default()
            .trim_ascii();
        if self.equals(essence) {
            return true;
        }
        let Some(slash) = memchr::memchr(b'/', essence) else {
            return false;
        };
        let (main, rest) = essence.split_at_checked(slash).unwrap_or_default();
        let subtype = rest.strip_prefix(b"/").unwrap_or(rest);
        let suffix = subtype.rsplit(|byte| *byte == b'+').next();
        self.equals(main) || self.equals(subtype) || suffix.is_some_and(|it| self.equals(it))
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{Needle, fold};
    use crate::tree::Case;

    #[test]
    fn case_is_ignored_unless_asked() {
        let ignore = Needle::new("ÄdMin", Case::Ignore);
        assert!(ignore.equals("äDMIN".as_bytes()));
        assert!(ignore.is_in("x-ÄDMIN-x".as_bytes()));
        let exact = Needle::new("Admin", Case::Sensitive);
        assert!(exact.is_in(b"xAdminx"));
        assert!(!exact.is_in(b"xadminx"));
        assert!(!exact.equals(b"admin"));
    }

    #[test]
    fn ascii_never_equals_another_script() {
        assert!(!Needle::new("k", Case::Ignore).is_in("\u{212a}".as_bytes()));
        assert!(!Needle::new("s", Case::Ignore).is_in("ſ".as_bytes()));
    }

    #[test]
    fn invalid_bytes_stay_and_do_not_hide_text() {
        assert_eq!(&*fold(b"\xffABC\xc3"), b"\xffabc\xc3");
        assert!(Needle::new("abc", Case::Ignore).is_in(b"\xff\xfeABC\xff"));
    }

    #[test]
    fn media_types_match_by_group() {
        let matches =
            |text, media: &str| Needle::new(text, Case::Ignore).is_media_type(media.as_bytes());
        for text in [
            "application/problem+json",
            "application",
            "problem+json",
            "JSON",
        ] {
            assert!(
                matches(text, "Application/Problem+JSON ; charset=utf-8"),
                "{text}"
            );
        }
        assert!(matches("image", "image/png"));
        assert!(!matches("image", "text/x-image"));
        assert!(!matches("utf-8", "text/html; charset=utf-8"));
        assert!(!matches("json", "text/html"));
        assert!(matches("broken", "broken"));
        assert!(!matches("text", ""));
    }

    proptest! {
        #[test]
        fn ascii_needles_agree_with_ascii_case_rules(needle in "[ -~]{1,3}", text in "\\PC{0,20}") {
            let expected = text
                .as_bytes()
                .windows(needle.len())
                .any(|part| part.eq_ignore_ascii_case(needle.as_bytes()));
            prop_assert_eq!(Needle::new(&needle, Case::Ignore).is_in(text.as_bytes()), expected);
        }

        #[test]
        fn folding_twice_changes_nothing(text: Vec<u8>) {
            let once = fold(&text).into_owned();
            prop_assert_eq!(&*fold(&once), &once[..]);
        }
    }
}
