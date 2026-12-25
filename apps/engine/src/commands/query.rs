//! Help while a query is typed.
//!
//! Positions count UTF-16 units, which is how a web view counts characters.

use rawbyte_query::{Area, Span, complete, parse};
use serde_json::Value;

use super::prelude::*;

/// Input of the check.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CheckInput {
    /// Query text.
    text: String,
}

/// Result of the check.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct CheckOutput {
    /// The query in its usual form, when it is valid.
    normalized: Option<String>,
    /// Mistakes. Empty when it is valid.
    problems: Vec<ProblemOutput>,
}

/// One mistake.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct ProblemOutput {
    /// Stable code.
    code: String,
    /// The part that is wrong.
    range: Range,
    /// Plain explanation.
    message: String,
    /// The most likely correction.
    fix: Option<FixOutput>,
}

/// A correction.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct FixOutput {
    /// What to replace.
    range: Range,
    /// The new text.
    text: String,
}

/// A part of the text, in UTF-16 units.
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
pub(crate) struct Range {
    /// First unit.
    start: u64,
    /// First unit after the part.
    end: u64,
}

impl Range {
    fn new(span: Span, text: &str) -> Self {
        let span = span.to_utf16(text);
        Self {
            start: count(span.start),
            end: count(span.end),
        }
    }
}

/// The name that a unit-only enum has in JSON.
fn name(value: impl Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(name)) => name,
        _ => String::new(),
    }
}

pub(crate) struct Check;

impl Command for Check {
    type Input = CheckInput;
    type Work = String;
    type Output = CheckOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "query.check",
            "Check a traffic query and explain its mistakes.",
            PermissionClass::Read,
            Risk::Passive,
        )
    }

    async fn prepare(
        &self,
        input: &CheckInput,
        _: &Caller,
    ) -> Result<(Action, String), CommandError> {
        Ok((reading("Check a query."), input.text.clone()))
    }

    async fn run(&self, text: String, _: Context) -> Result<Outcome<CheckOutput>, CommandError> {
        Ok(match parse(&text, Area::Traffic) {
            Ok(query) => Outcome::new(
                CheckOutput {
                    normalized: Some(query.to_string()),
                    problems: Vec::new(),
                },
                "The query is valid.",
            ),
            Err(error) => {
                let problems = error
                    .iter()
                    .map(|problem| ProblemOutput {
                        code: name(problem.code),
                        range: Range::new(problem.span, &text),
                        message: problem.message.clone(),
                        fix: problem.fix.as_ref().map(|fix| FixOutput {
                            range: Range::new(fix.span, &text),
                            text: fix.text.clone(),
                        }),
                    })
                    .collect();
                Outcome::new(
                    CheckOutput {
                        normalized: None,
                        problems,
                    },
                    "The query has mistakes.",
                )
            }
        })
    }
}

/// Input of the completion.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CompleteInput {
    /// Query text, which may be incomplete.
    text: String,
    /// Place of the cursor, in UTF-16 units.
    cursor: u64,
}

/// Ways to continue the query.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct CompleteOutput {
    /// The part that a suggestion replaces.
    range: Range,
    /// Suggestions, best first.
    suggestions: Vec<CompletionOutput>,
}

/// One suggestion.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct CompletionOutput {
    /// The new text.
    text: String,
    /// `field`, `keyword`, `join` or `value`.
    kind: String,
    /// One line of help.
    help: String,
}

/// The byte position of a UTF-16 position, or the end when it is outside the text.
fn to_bytes(text: &str, units: u64) -> usize {
    let mut seen = 0_u64;
    text.char_indices()
        .find(|(_, character)| {
            let is_there = seen >= units;
            seen = seen.saturating_add(count(character.len_utf16()));
            is_there
        })
        .map_or(text.len(), |(position, _)| position)
}

pub(crate) struct Complete;

impl Command for Complete {
    type Input = CompleteInput;
    type Work = (String, u64);
    type Output = CompleteOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "query.complete",
            "Suggest how to continue a traffic query.",
            PermissionClass::Read,
            Risk::Passive,
        )
    }

    async fn prepare(
        &self,
        input: &CompleteInput,
        _: &Caller,
    ) -> Result<(Action, (String, u64)), CommandError> {
        Ok((
            reading("Suggest how to continue a query."),
            (input.text.clone(), input.cursor),
        ))
    }

    async fn run(
        &self,
        (text, cursor): (String, u64),
        _: Context,
    ) -> Result<Outcome<CompleteOutput>, CommandError> {
        let found = complete(&text, to_bytes(&text, cursor), Area::Traffic, &());
        let output = CompleteOutput {
            range: Range::new(found.span, &text),
            suggestions: found
                .suggestions
                .into_iter()
                .map(|suggestion| CompletionOutput {
                    text: suggestion.text,
                    kind: name(suggestion.kind),
                    help: suggestion.detail.to_owned(),
                })
                .collect(),
        };
        let summary = format!("Found {} suggestions.", output.suggestions.len());
        Ok(Outcome::new(output, summary))
    }
}

#[cfg(test)]
mod tests {
    use super::to_bytes;

    #[test]
    fn positions_count_as_the_web_view_does() {
        let text = "a\u{e9}\u{1f600}b";
        let places = [(0, 0), (1, 1), (2, 3), (4, 7), (5, 8), (9, 8)];
        for (units, bytes) in places {
            assert_eq!(to_bytes(text, units), bytes, "{units}");
        }
        assert!(text.is_char_boundary(to_bytes(text, 3)));
    }
}
