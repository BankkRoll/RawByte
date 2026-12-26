//! Text that is safe to show or store.

use rawbyte_core::{Timestamp, id::ProjectId};
use serde::Serialize;
use unicode_segmentation::UnicodeSegmentation;

use crate::policy::{Redact, RedactError};

const CUT: &str = " [cut]";

/// Characters that may stand on one place. Real writing rarely needs more.
const MAX_CLUSTER: usize = 4;

/// Makes characters visible that could change how a line reads.
///
/// SECURITY: target text ends up next to an approval button. Direction overrides and characters
/// without a shape could make one address look like another, so they are written as `\u{202e}`.
/// Unusual spaces are written the same way, because they can push text out of view. Look-alike
/// letters stay, because normal words of other languages need them.
///
/// A high pile of marks on one letter would cover the lines around it, and a mark without a letter
/// would change what stands before the text. Both become codes too.
pub fn visible(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for (index, cluster) in text.graphemes(true).enumerate() {
        let has_no_base = index == 0 && format!("a{cluster}").graphemes(true).count() == 1;
        for (position, character) in cluster.chars().enumerate() {
            if has_no_base || position >= MAX_CLUSTER || is_hidden(character) {
                output.extend(character.escape_unicode());
            } else {
                output.push(character);
            }
        }
    }
    output
}

fn is_hidden(character: char) -> bool {
    character.is_control()
        || matches!(
            character,
            '\u{a0}'
                | '\u{ad}'
                | '\u{34f}'
                | '\u{600}'..='\u{605}'
                | '\u{61c}'
                | '\u{6dd}'
                | '\u{70f}'
                | '\u{890}'..='\u{891}'
                | '\u{8e2}'
                | '\u{115f}'..='\u{1160}'
                | '\u{1680}'
                | '\u{17b4}'..='\u{17b5}'
                | '\u{180b}'..='\u{180f}'
                | '\u{2000}'..='\u{200f}'
                | '\u{2028}'..='\u{202f}'
                | '\u{205f}'..='\u{206f}'
                | '\u{2800}'
                | '\u{3000}'
                | '\u{3164}'
                | '\u{fe00}'..='\u{fe0f}'
                | '\u{feff}'
                | '\u{ffa0}'
                | '\u{fff0}'..='\u{fffb}'
                | '\u{110bd}'
                | '\u{110cd}'
                | '\u{13430}'..='\u{1343f}'
                | '\u{1bca0}'..='\u{1bca3}'
                | '\u{1d173}'..='\u{1d17a}'
                | '\u{e0000}'..='\u{e0fff}'
        )
}

/// Whether a word mixes plain Latin letters with letters of another alphabet that look like them.
/// It finds an address with a Cyrillic letter and leaves normal foreign words alone.
pub(crate) fn has_mixed_letters(text: &str) -> bool {
    text.split(|character: char| !character.is_alphabetic())
        .any(|word| word.chars().any(|c| c.is_ascii()) && word.chars().any(imitates_latin))
}

/// Whether a name has any letter outside plain Latin ones. Host names rarely need one.
pub(crate) fn has_odd_letters(name: &str) -> bool {
    !name.is_ascii()
}

/// Whether text has characters that [`visible`] replaces, other than line breaks and tabs.
pub(crate) fn has_hidden(text: &str) -> bool {
    text.chars()
        .any(|character| is_hidden(character) && !matches!(character, '\r' | '\n' | '\t'))
}

const fn imitates_latin(character: char) -> bool {
    matches!(
        character,
        '\u{251}'..='\u{2af}'
            | '\u{370}'..='\u{58f}'
            | '\u{13a0}'..='\u{13ff}'
            | '\u{1d00}'..='\u{1dbf}'
            | '\u{2100}'..='\u{214f}'
            | '\u{a4d0}'..='\u{a4ff}'
            | '\u{ff21}'..='\u{ff5a}'
            | '\u{1d400}'..='\u{1d7ff}'
    )
}

/// One value in pieces, for a page that draws codes differently from text.
pub type Value = Vec<Part>;

/// A piece of a [`Value`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "text", rename_all = "snake_case")]
pub enum Part {
    /// Plain text.
    Text(String),
    /// A character that would be hidden or change how the text reads, as a code like `\u{202e}`.
    Code(String),
    /// A moment. The page writes it in the person's time zone.
    Time(Timestamp),
}

fn exact(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for (index, piece) in text.split("\\u{").enumerate() {
        if index > 0 {
            output.push_str("\\u{5c}u{");
        }
        output.push_str(&visible(piece));
    }
    output
}

/// The text before the next code, the code, and the text after it.
fn next_code(text: &str) -> Option<(&str, &str, &str)> {
    let start = text.find("\\u{")?;
    let (before, code) = text.split_at_checked(start)?;
    let (code, after) = code.split_at_checked(code.find('}')?.checked_add(1)?)?;
    Some((before, code, after))
}

/// Text with known secrets replaced by their labels.
///
/// The only constructors run the redactor, so a record or approval cannot be built from raw text by
/// mistake.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Redacted(String);

impl Redacted {
    pub(crate) fn new(
        redactor: &dyn Redact,
        project: ProjectId,
        text: &str,
    ) -> Result<Self, RedactError> {
        redactor
            .redact(project, text)
            .map(|text| Self(visible(&text)))
    }

    /// Redacts first and shortens afterwards. The other order could cut a secret in two and leave
    /// half of it unrecognized.
    pub(crate) fn short(
        redactor: &dyn Redact,
        project: ProjectId,
        text: &str,
        max_chars: usize,
    ) -> Result<Self, RedactError> {
        let mut redacted = Self::new(redactor, project, text)?;
        if let Some((end, _)) = redacted.0.char_indices().nth(max_chars) {
            redacted.0.truncate(end);
            redacted.0.push_str(CUT);
        }
        Ok(redacted)
    }

    /// Keeps the start and the end of a long text and says how much is missing between them.
    ///
    /// SECURITY: showing only the start would let someone hide the important part behind padding.
    pub(crate) fn ends(
        redactor: &dyn Redact,
        project: ProjectId,
        text: &str,
        max_chars: usize,
    ) -> Result<(Self, usize), RedactError> {
        let whole = Self::exact(redactor, project, text)?;
        let count = whole.0.chars().count();
        if count <= max_chars {
            return Ok((whole, 0));
        }
        let half = max_chars / 2;
        let missing = count.saturating_sub(half.saturating_mul(2));
        let start: String = whole.0.chars().take(half).collect();
        let end: String = whole.0.chars().skip(half.saturating_add(missing)).collect();
        Ok((
            Self(format!("{start} [{missing} characters not shown] {end}")),
            missing,
        ))
    }

    /// Like [`Redacted::new`], but text that looks like a code cannot be mistaken for one, because
    /// its backslash becomes a code itself.
    pub(crate) fn exact(
        redactor: &dyn Redact,
        project: ProjectId,
        text: &str,
    ) -> Result<Self, RedactError> {
        let text = redactor.redact(project, text)?;
        Ok(Self(exact(&text)))
    }

    /// Writes every space after another one as a code. A page shows a row of spaces as one, so two
    /// different values could look the same.
    pub(crate) fn on_one_line(self) -> Self {
        let mut after_space = false;
        let mut line = String::with_capacity(self.0.len());
        for character in self.0.chars() {
            let is_space = character == ' ';
            if is_space && after_space {
                line.push_str("\\u{20}");
            } else {
                line.push(character);
            }
            after_space = is_space;
        }
        Self(line)
    }

    /// The text in pieces. It must come from [`Redacted::exact`].
    pub(crate) fn parts(&self) -> Value {
        let line = self.clone().on_one_line().0;
        let mut parts = Vec::new();
        let mut rest = line.as_str();
        while let Some((before, code, after)) = next_code(rest) {
            if !before.is_empty() {
                parts.push(Part::Text(before.to_owned()));
            }
            parts.push(Part::Code(code.to_owned()));
            rest = after;
        }
        if !rest.is_empty() {
            parts.push(Part::Text(rest.to_owned()));
        }
        parts
    }

    /// The pieces of a text that has no secrets any more.
    pub(crate) fn parts_of(text: &str) -> Value {
        Self(exact(text)).parts()
    }

    /// The text.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn into_string(self) -> String {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use rawbyte_core::id::ProjectId;

    use super::{Redacted, has_mixed_letters, visible};
    use crate::testing::redactor;

    #[test]
    fn direction_tricks_become_visible() {
        assert_eq!(
            visible("https://a.test/\u{202e}moc.live"),
            "https://a.test/\\u{202e}moc.live"
        );
        assert_eq!(
            visible("a\r\nb\u{0}\u{200b}"),
            "a\\u{d}\\u{a}b\\u{0}\\u{200b}"
        );
        assert_eq!(visible("caf\u{e9} \u{65e5}"), "caf\u{e9} \u{65e5}");
    }

    #[test]
    fn unusual_spaces_cannot_push_text_away() {
        assert_eq!(visible("a\u{a0}b\u{3000}c d"), "a\\u{a0}b\\u{3000}c d");
    }

    #[test]
    fn every_format_character_is_visible() {
        for character in [
            '\u{600}',
            '\u{605}',
            '\u{6dd}',
            '\u{70f}',
            '\u{890}',
            '\u{8e2}',
            '\u{110bd}',
            '\u{110cd}',
            '\u{13430}',
            '\u{1343f}',
            '\u{1bca3}',
        ] {
            let expected = format!("a{}b", character.escape_unicode());
            assert_eq!(visible(&format!("a{character}b")), expected);
        }
    }

    #[test]
    fn piles_of_marks_and_marks_without_a_letter_become_codes() {
        let pile = format!("a{}b", "\u{301}".repeat(5));
        assert_eq!(visible(&pile), "a\u{301}\u{301}\u{301}\\u{301}\\u{301}b");
        assert_eq!(visible("\u{301}x"), "\\u{301}x");
        assert_eq!(visible("e\u{301}"), "e\u{301}");
    }

    #[test]
    fn letters_that_imitate_latin_are_found() {
        for text in ["\u{430}pi.test", "log\u{3bf}ut", "see p\u{430}ypal now"] {
            assert!(has_mixed_letters(text), "{text}");
        }
        for text in ["caf\u{e9}", "\u{43c}\u{438}\u{440}", "a \u{3b2} b", "plain"] {
            assert!(!has_mixed_letters(text), "{text}");
        }
    }

    #[test]
    fn both_ends_of_a_long_text_are_kept() {
        let text = format!("start{}end", "x".repeat(500));
        let (shown, missing) = Redacted::ends(&redactor(), ProjectId::new(), &text, 10).unwrap();
        assert_eq!(shown.as_str(), "start [498 characters not shown] xxend");
        assert_eq!(missing, 498);
    }

    #[test]
    fn a_secret_on_the_cut_line_does_not_leak() {
        let text = "0123456789hunter2-secret";
        let short = Redacted::short(&redactor(), ProjectId::new(), text, 14).unwrap();
        assert_eq!(short.as_str(), "0123456789{{ad [cut]");
    }
}
