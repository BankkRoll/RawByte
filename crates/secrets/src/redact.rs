//! Removal of known secrets from bytes.

use std::{fmt, fmt::Write as _, ops::Range};

use aho_corasick::{AhoCorasick, BuildError, MatchKind};
use base64::{Engine as _, engine::general_purpose};
use zeroize::Zeroizing;

use crate::{AccessLog, AccessReason, Label, Secret, view::View};

/// Values shorter than this are skipped. Removing a one-letter secret would destroy the text and
/// reveal the secret by the gaps it leaves.
const MIN_LENGTH: usize = 4;

/// Longest beginning of a form that the search structure holds. Its build time grows with the square
/// of this length, so one very long secret could otherwise stop the engine for minutes.
const ANCHOR: usize = 64;

/// Shown instead of a label that contains a secret itself. It is shorter than any secret that is
/// searched for, so it can never contain one.
const REMOVED: &str = "***";

/// Most passes over one text. A second pass is needed only when a replacement and the text around
/// it happen to form a secret again.
const MAX_PASSES: usize = 4;

/// Replaces known secrets with their labels.
///
/// It finds the plain value and its URL, JSON, HTML, hexadecimal and Base64 forms, also when
/// letters changed case, only some characters are encoded, or Base64 is wrapped. Base64 is
/// matched at all three alignments, so a token inside `Authorization: Basic` is found as well.
///
/// Limits that callers must know:
///
/// - Compressed or encrypted data must be decoded before redaction.
/// - A secret that is split between two calls is not found. Pass whole messages.
/// - Secrets of fewer than four bytes are not searched for. [`Redactor::unprotected`] lists them.
/// - The search structure holds copies of the first 64 bytes of each form that are not cleared from
///   memory when it is dropped. Keep a redactor only as long as it is needed.
///
/// A long secret that was cut off after 64 bytes or more is found as well.
pub struct Redactor {
    /// Plain, hexadecimal and similar forms, in any letter case.
    any_case: Matcher,
    /// Base64, where letter case carries data.
    exact: Matcher,
    replacements: Vec<String>,
    unprotected: Vec<Label>,
}

impl fmt::Debug for Redactor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Redactor")
            .field("secrets", &self.replacements.len())
            .field("unprotected", &self.unprotected)
            .finish_non_exhaustive()
    }
}

/// One encoded form of a secret, cleared when dropped.
struct Form {
    text: Zeroizing<Vec<u8>>,
    owner: usize,
}

struct Matcher {
    anchors: AhoCorasick,
    forms: Vec<Form>,
    same: fn(&u8, &u8) -> bool,
}

impl Matcher {
    fn new(forms: Vec<Form>, ignore_case: bool) -> Result<Self, BuildError> {
        let anchor = |form: &Form| Zeroizing::new(form.text.iter().copied().take(ANCHOR).collect());
        let anchors: Vec<Zeroizing<Vec<u8>>> = forms.iter().map(anchor).collect();
        let anchors = AhoCorasick::builder()
            .match_kind(MatchKind::Standard)
            .ascii_case_insensitive(ignore_case)
            .build(anchors.iter().map(|anchor| anchor.as_slice()))?;
        Ok(Self {
            anchors,
            forms,
            same: if ignore_case {
                u8::eq_ignore_ascii_case
            } else {
                u8::eq
            },
        })
    }

    /// Returns the owner and range of every match, which may overlap.
    fn find<'a>(&'a self, text: &'a [u8]) -> impl Iterator<Item = (usize, Range<usize>)> + 'a {
        self.anchors.find_overlapping_iter(text).filter_map(|hit| {
            let form = self.forms.get(hit.pattern().as_usize())?;
            let rest = text.get(hit.end()..)?.iter();
            let expected = form.text.iter().skip(hit.len());
            let more = rest
                .zip(expected)
                .take_while(|(a, b)| (self.same)(a, b))
                .count();
            Some((form.owner, hit.start()..hit.end().saturating_add(more)))
        })
    }
}

impl Redactor {
    /// Prepares a redactor for a set of secrets.
    pub fn new<'a>(
        secrets: impl IntoIterator<Item = &'a Secret>,
        log: &dyn AccessLog,
    ) -> Result<Self, BuildError> {
        let mut any_case = Vec::new();
        let mut exact = Vec::new();
        let mut replacements = Vec::new();
        let mut unprotected = Vec::new();
        for secret in secrets {
            let owner = replacements.len();
            let is_searched = secret.expose(AccessReason::Redact, log, |value| {
                if value.len() < MIN_LENGTH {
                    return false;
                }
                let add = |forms: &mut Vec<Form>, text: Zeroizing<Vec<u8>>| {
                    if text.len() >= MIN_LENGTH {
                        forms.push(Form { text, owner });
                    }
                };
                add(&mut any_case, Zeroizing::new(value.to_vec()));
                add(&mut any_case, hex(value));
                if value.contains(&b' ') {
                    add(&mut any_case, spaces_as_plus(value));
                }
                for shift in 0..3 {
                    for alphabet in [
                        &general_purpose::STANDARD_NO_PAD,
                        &general_purpose::URL_SAFE_NO_PAD,
                    ] {
                        add(&mut exact, base64_core(value, shift, alphabet));
                    }
                }
                true
            });
            if is_searched {
                replacements.push(secret.label().to_string());
            } else {
                unprotected.push(secret.label().clone());
            }
        }
        let mut redactor = Self {
            any_case: Matcher::new(any_case, true)?,
            exact: Matcher::new(exact, false)?,
            replacements: Vec::new(),
            unprotected,
        };
        for label in &mut replacements {
            // A secret may equal a part of a label, such as the word `admin`.
            if redactor.finds(label.as_bytes()) {
                REMOVED.clone_into(label);
            }
        }
        redactor.replacements = replacements;
        Ok(redactor)
    }

    /// Secrets that are too short to search for. Warn the person before showing or sending text
    /// that may contain them.
    pub fn unprotected(&self) -> &[Label] {
        &self.unprotected
    }

    /// Replaces every known secret in `input`.
    ///
    /// Secrets that overlap are replaced together by the label of the longest one, so no part of
    /// the others stays behind.
    pub fn redact(&self, input: &[u8]) -> Vec<u8> {
        let mut output = input.to_vec();
        for _ in 0..MAX_PASSES {
            let found = self.find_all(&output);
            if found.is_empty() {
                return output;
            }
            output = self.replace(&output, &found);
        }
        if self.finds(&output) {
            return REMOVED.into();
        }
        output
    }

    /// Whether `input` contains a known secret.
    pub fn finds(&self, input: &[u8]) -> bool {
        View::all(input).iter().any(|view| {
            self.any_case.anchors.is_match(view.bytes())
                || self.exact.anchors.is_match(view.bytes())
        })
    }

    /// Finds every match in every reading of the input, as sorted ranges that do not touch.
    fn find_all(&self, input: &[u8]) -> Vec<Found> {
        let mut found = Vec::new();
        for view in View::all(input) {
            for matcher in [&self.any_case, &self.exact] {
                for (owner, range) in matcher.find(view.bytes()) {
                    let range = view.source(range);
                    found.push(Found {
                        longest: range.len(),
                        range,
                        owner,
                    });
                }
            }
        }
        found.sort_unstable_by_key(|found| found.range.start);
        let mut joined: Vec<Found> = Vec::new();
        for next in found {
            match joined.last_mut() {
                Some(last) if next.range.start < last.range.end => {
                    last.range.end = last.range.end.max(next.range.end);
                    if next.longest > last.longest {
                        last.longest = next.longest;
                        last.owner = next.owner;
                    }
                }
                _ => joined.push(next),
            }
        }
        joined
    }

    fn replace(&self, input: &[u8], found: &[Found]) -> Vec<u8> {
        let mut output = Vec::with_capacity(input.len());
        let mut done = 0;
        for Found { range, owner, .. } in found {
            output.extend_from_slice(input.get(done..range.start).unwrap_or_default());
            let label = self.replacements.get(*owner);
            output.extend_from_slice(label.map_or(REMOVED, String::as_str).as_bytes());
            done = range.end;
        }
        output.extend_from_slice(input.get(done..).unwrap_or_default());
        output
    }
}

struct Found {
    range: Range<usize>,
    longest: usize,
    owner: usize,
}

fn hex(value: &[u8]) -> Zeroizing<Vec<u8>> {
    // The full capacity is reserved first, because growing would leave a copy behind.
    let mut text = Zeroizing::new(String::with_capacity(value.len().saturating_mul(2)));
    for byte in value {
        // Writing to a `String` cannot fail.
        let _ = write!(text, "{byte:02x}");
    }
    Zeroizing::new(text.as_bytes().to_vec())
}

fn spaces_as_plus(value: &[u8]) -> Zeroizing<Vec<u8>> {
    let plus = |&byte: &u8| if byte == b' ' { b'+' } else { byte };
    Zeroizing::new(value.iter().map(plus).collect())
}

/// Encodes `value` as it appears after `shift` unknown bytes, keeping only the characters that
/// depend on `value` alone.
fn base64_core(
    value: &[u8],
    shift: usize,
    alphabet: &general_purpose::GeneralPurpose,
) -> Zeroizing<Vec<u8>> {
    let mut padded = Zeroizing::new(Vec::with_capacity(value.len().saturating_add(shift)));
    padded.resize(shift, 0);
    padded.extend_from_slice(value);
    let encoded = Zeroizing::new(alphabet.encode(&padded));
    // Characters are 6 bits, so those overlapping a neighbouring byte must be left out.
    let first = shift.saturating_mul(8).div_ceil(6);
    let last = padded.len().saturating_mul(8) / 6;
    let core = encoded.as_bytes().get(first..last).unwrap_or_default();
    Zeroizing::new(core.to_vec())
}

#[cfg(test)]
mod tests {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use proptest::prelude::*;

    use super::{REMOVED, Redactor};
    use crate::{AccessLog, AccessReason, Label, Secret};

    struct NoLog;
    impl AccessLog for NoLog {
        fn record(&self, _: &Label, _: AccessReason) {}
    }

    fn hex(value: &[u8]) -> Vec<u8> {
        super::hex(value).to_vec()
    }

    fn percent_encode(value: &[u8]) -> Vec<u8> {
        let mut output = Vec::new();
        for &byte in value {
            if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                output.push(byte);
            } else {
                output.extend(format!("%{byte:02X}").bytes());
            }
        }
        output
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

    #[test]
    fn overlapping_secrets_leave_no_part_behind() {
        let first = Secret::new(Label::new("a", "one").unwrap(), b"alpha-bravo".to_vec());
        let second = Secret::new(Label::new("a", "two").unwrap(), b"bravo-charlie".to_vec());
        let redactor = Redactor::new([&first, &second], &NoLog).unwrap();
        let output = redactor.redact(b"x alpha-bravo-charlie y");
        let text = String::from_utf8(output).unwrap();
        assert!(
            !text.contains("charlie") && !text.contains("alpha"),
            "{text}"
        );
        assert!(text.starts_with("x ") && text.ends_with(" y"), "{text}");
    }

    #[test]
    fn a_label_never_brings_the_secret_back() {
        for value in ["admin", "token", "admin.token", "{{admin", "redacted"] {
            let redactor = redactor(value.as_bytes());
            let output = redactor.redact(format!("x={value};").as_bytes());
            assert!(!redactor.finds(&output), "{value} is still in the output");
        }
    }

    #[test]
    fn finds_changed_case_and_mixed_encodings() {
        let redactor = redactor(b"S3cr/t &\"Value");
        for text in [
            "s3cr/t &\"value",
            "S3CR/T &\"VALUE",
            "S3cr%2ft%20%26%22Value",
            "S3cr%2Ft+%26%22Value",
            "%533cr/t%20&%22Value",
            "S3cr%252Ft%2520%2526%2522Value",
            "533363722f7420262256616C7565",
            "S3cr\\u002ft \\u0026\\u0022Value",
            "S3cr\\/t &\\\"Value",
            "S3cr/t &amp;&quot;Value",
            "S3cr&#x2F;t &#38;&#34;Value",
        ] {
            assert!(redactor.finds(text.as_bytes()), "missed {text}");
            let output = redactor.redact(format!("<{text}>").as_bytes());
            assert_eq!(output, b"<{{admin.token}}>", "{text}");
        }
    }

    #[test]
    fn finds_base64_that_is_wrapped_or_url_encoded() {
        let value: Vec<u8> = (0..90_u32).map(|n| (n * 7 % 251) as u8).collect();
        let redactor = redactor(&value);
        let encoded = STANDARD.encode(&value);
        let (start, end) = encoded.split_at(64);
        assert!(redactor.finds(format!("{start}\r\n{end}").as_bytes()));
        assert!(redactor.finds(&percent_encode(encoded.as_bytes())));
    }

    #[test]
    fn a_secret_that_is_too_short_is_reported() {
        let short = Secret::new(Label::new("card", "cvv").unwrap(), b"123".to_vec());
        let long = Secret::new(
            Label::new("card", "number").unwrap(),
            b"4111222233334444".to_vec(),
        );
        let redactor = Redactor::new([&short, &long], &NoLog).unwrap();
        assert_eq!(redactor.unprotected(), [Label::new("card", "cvv").unwrap()]);
        assert_eq!(redactor.redact(b"4111222233334444"), b"{{card.number}}");
    }

    #[test]
    fn keeps_the_line_break_after_a_secret() {
        let output = redactor(b"s3cr3t-value").redact(b"a: s3cr3t-value\r\nb: 1\n");
        assert_eq!(output, b"a: {{admin.token}}\r\nb: 1\n");
    }

    #[test]
    fn debug_output_shows_no_value() {
        let text = format!("{:?}", redactor(b"s3cr3t-value"));
        assert!(!text.contains("s3cr3t"), "{text}");
    }

    #[test]
    fn a_label_that_is_a_secret_is_replaced_as_well() {
        assert_eq!(redactor(b"admin").redact(b"x=admin"), b"x=***");
        assert_eq!(REMOVED.len(), super::MIN_LENGTH - 1);
    }

    #[test]
    fn a_long_secret_that_was_cut_off_is_found() {
        let value: Vec<u8> = (0..500_u32).map(|n| (n * n % 251) as u8).collect();
        let redactor = redactor(&value);
        let output = redactor.redact(&value[..200]);
        assert_eq!(output, b"{{admin.token}}");
    }

    #[test]
    fn repeated_bytes_are_handled() {
        let redactor = redactor(&b"q".repeat(5_000));
        assert_eq!(redactor.redact(&b"q".repeat(20_000)), b"{{admin.token}}");
    }

    #[test]
    fn a_long_secret_and_a_large_text_are_handled() {
        let value: Vec<u8> = (0..20_000_u32).map(|n| (n * 31 % 253) as u8).collect();
        let redactor = redactor(&value);
        let text = [b"a".repeat(500_000), value, b"%26".repeat(100_000)].concat();
        let output = redactor.redact(&text);
        assert_eq!(output.len(), 500_000 + "{{admin.token}}".len() + 300_000);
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
            prop_assert!(redactor.finds(&hex(&joined)));
            prop_assert!(redactor.finds(&percent_encode(&joined)));
            prop_assert!(!redactor.finds(&redactor.redact(&joined)));
        }
    }
}
