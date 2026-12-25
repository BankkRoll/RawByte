//! Text that is safe to show or store.

use rawbyte_core::id::ProjectId;
use serde::Serialize;

use crate::policy::{Redact, RedactError};

const CUT: &str = " [cut]";

/// Makes characters visible that could change how a line reads.
///
/// SECURITY: target text ends up next to an approval button. Direction overrides and characters
/// without a shape could make one address look like another, so they are written as `\u{202e}`.
/// Look-alike letters are left as they are.
pub fn visible(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for character in text.chars() {
        if is_hidden(character) {
            output.extend(character.escape_unicode());
        } else {
            output.push(character);
        }
    }
    output
}

fn is_hidden(character: char) -> bool {
    character.is_control()
        || matches!(
            character,
            '\u{ad}'
                | '\u{34f}'
                | '\u{61c}'
                | '\u{115f}'..='\u{1160}'
                | '\u{17b4}'..='\u{17b5}'
                | '\u{180b}'..='\u{180f}'
                | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{3164}'
                | '\u{fe00}'..='\u{fe0f}'
                | '\u{feff}'
                | '\u{ffa0}'
                | '\u{fff0}'..='\u{fffb}'
                | '\u{1d173}'..='\u{1d17a}'
                | '\u{e0000}'..='\u{e0fff}'
        )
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

    use super::{Redacted, visible};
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
    fn a_secret_on_the_cut_line_does_not_leak() {
        let text = "0123456789hunter2-secret";
        let short = Redacted::short(&redactor(), ProjectId::new(), text, 14).unwrap();
        assert_eq!(short.as_str(), "0123456789{{ad [cut]");
    }
}
