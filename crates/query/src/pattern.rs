//! Regular expressions with bounded cost.
//!
//! The engine runs in time proportional to the pattern size times the text size and never
//! backtracks. Look-around and back-references cannot work that way, so they are refused.

use regex::bytes::{Regex, RegexBuilder};
use regex_syntax::{Parser, ParserBuilder};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::limits::{MAX_PATTERN_DEPTH, MAX_PATTERN_LENGTH, MAX_PATTERN_MEMORY};

/// A regular expression as written, without its slashes.
///
/// `a/b` and `a\/b` mean the same and are equal.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Pattern {
    /// The pattern. A slash stands for itself here and is written `\/` in a query.
    pub source: String,
    /// `i`: upper and lower case are the same.
    #[serde(default)]
    pub ignore_case: bool,
    /// `m`: `^` and `$` match at every line.
    #[serde(default)]
    pub multi_line: bool,
    /// `s`: `.` also matches a line break.
    #[serde(default)]
    pub dot_all: bool,
}

impl PartialEq for Pattern {
    fn eq(&self, other: &Self) -> bool {
        let flags = |it: &Self| (it.ignore_case, it.multi_line, it.dot_all);
        flags(self) == flags(other) && plain_slashes(&self.source) == plain_slashes(&other.source)
    }
}

impl Eq for Pattern {}

/// Replaces `\/` with `/` and leaves every other escape alone.
pub(crate) fn plain_slashes(source: &str) -> String {
    let mut plain = String::with_capacity(source.len());
    let mut chars = source.chars();
    while let Some(char) = chars.next() {
        if char != '\\' {
            plain.push(char);
            continue;
        }
        match chars.next() {
            Some('/') => plain.push('/'),
            Some(escaped) => plain.extend(['\\', escaped]),
            None => plain.push('\\'),
        }
    }
    plain
}

/// Why a pattern was refused.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[error("{message}")]
pub struct PatternError {
    /// Plain explanation.
    pub message: String,
    /// The wrong part, as byte positions in the pattern.
    pub start: usize,
    /// First byte after the wrong part.
    pub end: usize,
}

impl Pattern {
    /// Compiles the pattern. It searches raw bytes, so a body needs no valid text encoding.
    pub fn compile(&self) -> Result<Regex, PatternError> {
        compile(&self.source, self)
    }
}

/// Compiles `source` with the flags of `pattern`. The parser passes the text as written, so that
/// error positions fit the query.
pub(crate) fn compile(source: &str, pattern: &Pattern) -> Result<Regex, PatternError> {
    let error = |message: String, start, end| PatternError {
        message,
        start,
        end,
    };
    if source.len() > MAX_PATTERN_LENGTH {
        let message =
            format!("A regular expression can have at most {MAX_PATTERN_LENGTH} characters.");
        return Err(error(message, 0, source.len()));
    }
    syntax(pattern)
        .parse(source)
        .map_err(|cause| match &cause {
            regex_syntax::Error::Parse(cause) => {
                use regex_syntax::ast::ErrorKind;
                let message = match cause.kind() {
                    ErrorKind::UnsupportedLookAround | ErrorKind::UnsupportedBackreference => {
                        "Look-around and back-references are not supported, because they can take \
                         extremely long."
                            .to_owned()
                    }
                    kind => sentence(&kind.to_string()),
                };
                let span = cause.span();
                error(message, span.start.offset, span.end.offset)
            }
            regex_syntax::Error::Translate(cause) => {
                let span = cause.span();
                let message = sentence(&cause.kind().to_string());
                error(message, span.start.offset, span.end.offset)
            }
            _ => error(
                "This regular expression is not valid.".to_owned(),
                0,
                source.len(),
            ),
        })?;
    RegexBuilder::new(source)
        .case_insensitive(pattern.ignore_case)
        .multi_line(pattern.multi_line)
        .dot_matches_new_line(pattern.dot_all)
        .nest_limit(MAX_PATTERN_DEPTH)
        .size_limit(MAX_PATTERN_MEMORY)
        .dfa_size_limit(MAX_PATTERN_MEMORY)
        .build()
        .map_err(|_| {
            let message = "This regular expression is too large. Use smaller repeat counts.";
            error(message.to_owned(), 0, source.len())
        })
}

fn syntax(pattern: &Pattern) -> Parser {
    ParserBuilder::new()
        .utf8(false)
        .case_insensitive(pattern.ignore_case)
        .multi_line(pattern.multi_line)
        .dot_matches_new_line(pattern.dot_all)
        .nest_limit(MAX_PATTERN_DEPTH)
        .build()
}

fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        format!("{}{}.", first.to_uppercase(), chars.as_str())
    })
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{Pattern, PatternError};

    fn compile(source: &str) -> Result<regex::bytes::Regex, PatternError> {
        Pattern {
            source: source.into(),
            ignore_case: false,
            multi_line: false,
            dot_all: false,
        }
        .compile()
    }

    #[test]
    fn errors_point_at_the_wrong_part() {
        let error = compile("ab(c").unwrap_err();
        assert_eq!((error.start, error.end), (2, 3));
        assert!(
            compile("a(?=b)")
                .unwrap_err()
                .message
                .contains("Look-around")
        );
        assert!(
            compile(r"(a)\1")
                .unwrap_err()
                .message
                .contains("back-references")
        );
    }

    #[test]
    fn huge_patterns_are_refused_quickly() {
        let started = Instant::now();
        for source in [
            "((a{1000}){1000}){1000}".to_owned(),
            r"\w{5000}".to_owned(),
            "(".repeat(900),
            "a".repeat(1001),
            format!("{}a{}", "(".repeat(400), ")".repeat(400)),
        ] {
            assert!(compile(&source).is_err());
        }
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn memory_is_limited_below_the_default_of_the_engine() {
        assert!(compile("[a-z0-9_-]{200}").is_ok());
        assert!(
            compile(r"\w{100}")
                .unwrap_err()
                .message
                .contains("too large")
        );
    }

    #[test]
    fn a_classic_backtracking_trap_stays_fast() {
        let started = Instant::now();
        let text = "a".repeat(200_000);
        assert!(
            !compile("^(a+)+$")
                .unwrap()
                .is_match(format!("{text}!").as_bytes())
        );
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
