//! Errors with an exact position and a correction.

use std::{fmt, ops::Deref};

use rawbyte_core::{CommandError, ErrorCode};
use serde::Serialize;
use thiserror::Error;

use crate::{
    limits::{MAX_DEPTH, MAX_PROBLEMS},
    span::Span,
};

/// What kind of mistake it is. Programs may depend on these codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ProblemCode {
    /// The query is longer than allowed.
    TooLong,
    /// Too many parentheses or minus signs around one term.
    TooDeep,
    /// Too many terms or regular expressions.
    TooMany,
    /// A quote, regular expression or parenthesis is never closed.
    Unclosed,
    /// A closing parenthesis has no opening one.
    Unopened,
    /// An unknown escape inside quotes.
    BadEscape,
    /// A space is missing, or stands where none is allowed.
    Spacing,
    /// A form from another language, such as `!` or single quotes.
    Unsupported,
    /// `and`, `or`, `-`, `cs:` or parentheses without a term.
    MissingTerm,
    /// An operator without a field.
    MissingField,
    /// A field without a value.
    MissingValue,
    /// No field has this name.
    UnknownField,
    /// The field does not exist in this area.
    WrongArea,
    /// The field does not support this operator.
    WrongOperator,
    /// The value does not fit the field.
    WrongValue,
    /// The regular expression is invalid, too large or not supported.
    BadPattern,
    /// `sort` or `limit` inside parentheses, after a minus sign or given twice.
    Misplaced,
    /// A tree built by hand has a shape that no text produces.
    InvalidTree,
}

/// A change to the query text that corrects a problem.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Fix {
    /// What to replace. Empty for an insertion.
    pub span: Span,
    /// The replacement.
    pub text: String,
}

impl Fix {
    /// The query text with the change applied.
    pub fn apply(&self, query: &str) -> String {
        let before = query.get(..self.span.start).unwrap_or(query);
        let after = query.get(self.span.end..).unwrap_or_default();
        format!("{before}{}{after}", self.text)
    }
}

/// One mistake.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Problem {
    /// Stable code.
    pub code: ProblemCode,
    /// The exact part that is wrong.
    pub span: Span,
    /// Plain explanation. It never repeats a value, because values can hold secrets.
    pub message: String,
    /// The most likely correction.
    pub fix: Option<Fix>,
}

impl Problem {
    pub(crate) fn new(code: ProblemCode, span: Span, message: impl Into<String>) -> Self {
        Self {
            code,
            span,
            message: message.into(),
            fix: None,
        }
    }

    pub(crate) fn with_fix(mut self, span: Span, text: impl Into<String>) -> Self {
        self.fix = Some(Fix {
            span,
            text: text.into(),
        });
        self
    }

    pub(crate) fn too_deep(span: Span) -> Self {
        Self::new(
            ProblemCode::TooDeep,
            span,
            format!("Use at most {MAX_DEPTH} levels of parentheses and minus signs."),
        )
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (at {})", self.message, self.span.start)
    }
}

/// Everything wrong with a query, in text order. It holds at least one problem.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Error)]
#[error("{first}")]
pub struct QueryError {
    #[serde(skip)]
    first: Problem,
    problems: Vec<Problem>,
}

impl QueryError {
    /// Sorts the problems by position. Returns nothing when there are none.
    pub(crate) fn from_problems(mut problems: Vec<Problem>) -> Option<Self> {
        problems.sort_by_key(|problem| problem.span.start);
        problems.truncate(MAX_PROBLEMS);
        let first = problems.first()?.clone();
        Some(Self { first, problems })
    }
}

impl From<Problem> for QueryError {
    fn from(problem: Problem) -> Self {
        Self {
            first: problem.clone(),
            problems: vec![problem],
        }
    }
}

impl Deref for QueryError {
    type Target = [Problem];

    fn deref(&self) -> &[Problem] {
        &self.problems
    }
}

impl From<QueryError> for CommandError {
    fn from(error: QueryError) -> Self {
        let code = match error.first.code {
            ProblemCode::TooLong | ProblemCode::TooDeep | ProblemCode::TooMany => {
                ErrorCode::TooLarge
            }
            _ => ErrorCode::InvalidInput,
        };
        Self::before_send(code, error.first.to_string())
    }
}
