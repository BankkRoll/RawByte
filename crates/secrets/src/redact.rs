//! Removal of known secrets from bytes.

use std::fmt::Write as _;

use aho_corasick::{AhoCorasick, BuildError, MatchKind};
use base64::{Engine as _, engine::general_purpose};

use crate::{AccessLog, AccessReason, Secret};

/// Values shorter than this are skipped. Removing a one-letter secret would destroy the text and
/// reveal the secret by the gaps it leaves.
const MIN_LENGTH: usize = 4;

/// Replaces known secrets with their labels.
///
/// It finds the plain value and its URL, JSON, hexadecimal and Base64 forms. Base64 is matched at
/// all three alignments, so a token inside `Authorization: Basic` is found as well.
///
/// Compressed or encrypted data must be decoded before redaction.
pub struct Redactor {
    matcher: AhoCorasick,
    labels: Vec<String>,
}

impl Redactor {
    /// Prepares a redactor for a set of secrets.
    pub fn new<'a>(
        secrets: impl IntoIterator<Item = &'a Secret>,
        log: &dyn AccessLog,
    ) -> Result<Self, BuildError> {
        let mut patterns = Vec::new();
        let mut labels = Vec::new();
        for secret in secrets {
            let forms = secret.expose(AccessReason::Redact, log, encoded_forms);
            for form in forms {
                patterns.push(form);
                labels.push(secret.label().to_string());
            }
        }
        let matcher = AhoCorasick::builder()
            .match_kind(MatchKind::LeftmostLongest)
            .build(patterns)?;
        Ok(Self { matcher, labels })
    }

    /// Replaces every known secret in `input`.
    pub fn redact(&self, input: &[u8]) -> Vec<u8> {
        let mut output = Vec::with_capacity(input.len());
        self.matcher
            .replace_all_with_bytes(input, &mut output, |found, _, output| {
                if let Some(label) = self.labels.get(found.pattern().as_usize()) {
                    output.extend_from_slice(label.as_bytes());
                }
                true
            });
        output
    }

    /// Whether `input` contains a known secret.
    pub fn finds(&self, input: &[u8]) -> bool {
        self.matcher.is_match(input)
    }
}

fn encoded_forms(value: &[u8]) -> Vec<Vec<u8>> {
    if value.len() < MIN_LENGTH {
        return Vec::new();
    }
    let mut forms = vec![value.to_vec()];
    for uppercase in [false, true] {
        forms.push(hex(value, uppercase));
        forms.push(percent_encode(value, uppercase, false));
        forms.push(percent_encode(value, uppercase, true));
    }
    if let Ok(text) = std::str::from_utf8(value) {
        forms.push(json_escape(text, false));
        forms.push(json_escape(text, true));
    }
    for shift in 0..3 {
        for alphabet in [
            &general_purpose::STANDARD_NO_PAD,
            &general_purpose::URL_SAFE_NO_PAD,
        ] {
            forms.push(base64_core(value, shift, alphabet));
        }
    }
    forms.retain(|form| form.len() >= MIN_LENGTH);
    forms.sort_unstable();
    forms.dedup();
    forms
}

fn hex(value: &[u8], uppercase: bool) -> Vec<u8> {
    let mut text = String::new();
    for byte in value {
        // Writing to a `String` cannot fail.
        let _ = if uppercase {
            write!(text, "{byte:02X}")
        } else {
            write!(text, "{byte:02x}")
        };
    }
    text.into_bytes()
}

fn percent_encode(value: &[u8], uppercase: bool, plus_for_space: bool) -> Vec<u8> {
    let mut output = Vec::new();
    for &byte in value {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            output.push(byte);
        } else if byte == b' ' && plus_for_space {
            output.push(b'+');
        } else {
            output.push(b'%');
            output.extend(hex(&[byte], uppercase));
        }
    }
    output
}

fn json_escape(text: &str, escape_slash: bool) -> Vec<u8> {
    let mut output = String::new();
    for character in text.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '/' if escape_slash => output.push_str("\\/"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            other if u32::from(other) < 0x20 => {
                let _ = write!(output, "\\u{:04x}", u32::from(other));
            }
            other => output.push(other),
        }
    }
    output.into_bytes()
}

/// Encodes `value` as it appears after `shift` unknown bytes, keeping only the characters that
/// depend on `value` alone.
fn base64_core(value: &[u8], shift: usize, alphabet: &general_purpose::GeneralPurpose) -> Vec<u8> {
    let mut padded = vec![0; shift];
    padded.extend_from_slice(value);
    let encoded = alphabet.encode(&padded).into_bytes();
    // Characters are 6 bits, so those overlapping a neighbouring byte must be left out.
    let first = shift.saturating_mul(8).div_ceil(6);
    let last = padded.len().saturating_mul(8) / 6;
    encoded.get(first..last).unwrap_or_default().to_vec()
}

#[cfg(test)]
mod tests {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use proptest::prelude::*;

    use super::{Redactor, hex, percent_encode};
    use crate::{AccessLog, AccessReason, Label, Secret};

    struct NoLog;
    impl AccessLog for NoLog {
        fn record(&self, _: &Label, _: AccessReason) {}
    }

    fn redactor(value: &[u8]) -> Redactor {
        let secret = Secret::new(Label::new("admin", "token").unwrap(), value.to_vec());
        Redactor::new([&secret], &NoLog).unwrap()
    }

    #[test]
    fn replaces_the_plain_value() {
        let output = redactor(b"s3cr3t-value").redact(b"a=s3cr3t-value; b=s3cr3t-value");
        assert_eq!(output, b"a={{admin.token}}; b={{admin.token}}");
    }

    #[test]
    fn finds_a_password_inside_basic_authorization() {
        let redactor = redactor(b"correct horse battery");
        for user in ["a", "ab", "abc", "someone@example.com"] {
            let header = STANDARD.encode(format!("{user}:correct horse battery"));
            assert!(redactor.finds(header.as_bytes()), "missed after {user:?}");
        }
    }

    #[test]
    fn finds_json_and_url_forms() {
        let redactor = redactor(b"p@ss/\"word\"");
        assert!(redactor.finds(br#"{"p":"p@ss/\"word\""}"#));
        assert!(redactor.finds(br#"{"p":"p@ss\/\"word\""}"#));
        assert!(redactor.finds(b"p=p%40ss%2F%22word%22"));
        assert!(redactor.finds(b"p=p%40ss%2f%22word%22"));
    }

    #[test]
    fn leaves_other_text_unchanged() {
        let text = b"\xff\x00 nothing to see";
        assert_eq!(redactor(b"s3cr3t-value").redact(text), text);
    }

    #[test]
    fn prefers_the_longest_secret() {
        let short = Secret::new(Label::new("a", "short").unwrap(), b"token".to_vec());
        let long = Secret::new(Label::new("a", "long").unwrap(), b"token-extended".to_vec());
        let redactor = Redactor::new([&short, &long], &NoLog).unwrap();
        assert_eq!(redactor.redact(b"token-extended"), b"{{a.long}}");
    }

    proptest! {
        #[test]
        fn no_encoded_form_survives(
            value in prop::collection::vec(any::<u8>(), 6..40),
            before in prop::collection::vec(any::<u8>(), 0..8),
            after in prop::collection::vec(any::<u8>(), 0..8),
        ) {
            let redactor = redactor(&value);
            let mut joined = before;
            joined.extend(&value);
            joined.extend(after);
            prop_assert!(redactor.finds(&joined));
            prop_assert!(redactor.finds(STANDARD.encode(&joined).as_bytes()));
            prop_assert!(redactor.finds(&hex(&joined, false)));
            prop_assert!(redactor.finds(&percent_encode(&joined, true, false)));
            prop_assert!(!redactor.finds(&redactor.redact(&joined)));
        }
    }
}
