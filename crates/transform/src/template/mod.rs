//! Text with variables.
//!
//! ```text
//! {{base_url}}              a variable
//! {{login.response.id}}     a variable with a dotted name
//! {{name ?? "guest"}}       a default for a missing variable
//! {{value | url | base64}}  transforms, applied from left to right
//! {{body | hmac_sha256(api.key, format = "base64")}}
//! \{{text}}                 literal braces
//! ```
//!
//! Backslashes only matter directly before `{{`. There, two backslashes stand for one, and an odd
//! one makes the braces literal. All other bytes, valid text or not, are kept exactly.
//!
//! # How secrets and target data are kept apart
//!
//! ```text
//! Authored --parse--> Template --resolve--> Resolved --shown-----> Shown     (labels)
//!                                                   \--assemble--> Outgoing  (real values)
//! ```
//!
//! - Only [`Authored`] text can be parsed. Nothing converts a value, [`Shown`](crate::Shown) or [`Outgoing`] into
//!   it, so text from a target cannot become a template by accident.
//! - [`Resolved`] holds references to secrets and has not read them. Its shown form is made
//!   without access to the values.
//! - [`Outgoing`] has no text form, cannot be copied or serialized, and clears its memory.
//!
//! A value from a target is not a template:
//!
//! ```compile_fail,E0308
//! use rawbyte_core::Untrusted;
//! use rawbyte_transform::{Limits, Registry, Template};
//!
//! let reply = Untrusted::new(b"{{admin.token}}".to_vec());
//! let _ = Template::parse(reply, &Registry::standard(), &Limits::default());
//! ```
//!
//! Resolved text is not a template either:
//!
//! ```compile_fail,E0308
//! use rawbyte_transform::{Limits, Registry, Shown, Template};
//!
//! fn parse_again(shown: Shown) {
//!     let _ = Template::parse(shown.to_bytes(), &Registry::standard(), &Limits::default());
//! }
//! ```
//!
//! Text for sending cannot be printed or serialized:
//!
//! ```compile_fail,E0277
//! fn print(outgoing: rawbyte_transform::Outgoing) {
//!     println!("{outgoing}");
//! }
//! ```
//!
//! ```compile_fail,E0277
//! fn save(outgoing: &rawbyte_transform::Outgoing) -> String {
//!     serde_json::to_string(outgoing).unwrap()
//! }
//! ```

mod parse;
mod resolve;

use std::ops::Range;

use rawbyte_core::{Actor, CommandError, ErrorCode, Untrusted};
use thiserror::Error;

pub use resolve::{Outgoing, ResolveCause, ResolveError, Resolved};

use crate::{Chain, ChainError, Limits, Path, Registry};

/// Template text together with the one who wrote it.
///
/// SECURITY: this is the only input of [`Template::parse`]. Whoever creates one states that the
/// text was written by `author`. Never do that with bytes from a response, page or file of a
/// target: use [`Authored::quoting`], which makes every brace literal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Authored {
    author: Actor,
    text: Vec<u8>,
}

impl Authored {
    /// Text that `author` wrote as a template.
    pub const fn by(author: Actor, text: Vec<u8>) -> Self {
        Self { author, text }
    }

    /// Turns target data into a template that resolves to exactly the same bytes, for example when
    /// a captured request is opened for editing.
    pub fn quoting(author: Actor, captured: &Untrusted<Vec<u8>>) -> Self {
        Self {
            author,
            text: parse::quote(&captured.untrusted_content),
        }
    }

    /// The text, for storing and editing.
    pub fn text(&self) -> &[u8] {
        &self.text
    }
}

#[derive(Clone, Debug)]
enum Piece {
    Literal(Vec<u8>),
    Variable(Variable),
}

#[derive(Clone, Debug)]
struct Variable {
    path: Path,
    default: Option<Vec<u8>>,
    chain: Chain,
    span: Range<usize>,
}

/// Parsed text with variables.
#[derive(Clone, Debug)]
pub struct Template {
    author: Actor,
    pieces: Vec<Piece>,
}

impl Template {
    /// Parses text and checks every transform in it.
    ///
    /// # Example
    ///
    /// ```
    /// use rawbyte_core::Actor;
    /// use rawbyte_transform::{Authored, Limits, Registry, Template};
    ///
    /// let text = Authored::by(Actor::User, b"id={{user.id ?? \"1\" | url}}".to_vec());
    /// let template = Template::parse(text, &Registry::standard(), &Limits::default())?;
    /// let names: Vec<_> = template.variables().map(|(path, _)| path.as_str()).collect();
    /// assert_eq!(names, ["user.id"]);
    /// # Ok::<(), rawbyte_transform::TemplateError>(())
    /// ```
    pub fn parse(
        text: Authored,
        registry: &Registry,
        limits: &Limits,
    ) -> Result<Self, TemplateError> {
        Ok(Self {
            pieces: parse::pieces(&text.text, registry, limits)?,
            author: text.author,
        })
    }

    /// Who wrote the template.
    pub const fn author(&self) -> &Actor {
        &self.author
    }

    /// Every variable, including those used as parameters, with the position of its braces.
    pub fn variables(&self) -> impl Iterator<Item = (&Path, Range<usize>)> {
        self.pieces
            .iter()
            .filter_map(|piece| match piece {
                Piece::Variable(variable) => Some(variable),
                Piece::Literal(_) => None,
            })
            .flat_map(|variable| {
                std::iter::once(&variable.path)
                    .chain(variable.chain.variables())
                    .map(|path| (path, variable.span.clone()))
            })
    }
}

/// Template text is not valid.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[error("{problem} (at byte {})", .span.start)]
pub struct TemplateError {
    /// What is wrong.
    pub problem: TemplateProblem,
    /// The bytes to highlight.
    pub span: Range<usize>,
}

/// What is wrong with template text.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum TemplateProblem {
    /// The text is too long.
    #[error("the template is larger than the limit of {limit} bytes")]
    TooLarge {
        /// Largest allowed size.
        limit: usize,
    },
    /// There are too many variables.
    #[error("the template has more than {limit} variables")]
    TooManyVariables {
        /// Largest allowed number.
        limit: usize,
    },
    /// Braces are not closed.
    #[error("`{{{{` is never closed; write `\\{{{{` for literal braces")]
    Unclosed,
    /// A variable name is missing or not valid.
    #[error("a variable name is expected; write `\\{{{{` for literal braces")]
    Name,
    /// The text after `??` is not in quotes.
    #[error("a default value in double quotes is expected after `??`")]
    Default,
    /// Text in quotes is not closed before the end of the line.
    #[error("the text in quotes is never closed")]
    UnclosedText,
    /// A backslash in quotes is followed by an unknown character.
    #[error("only \\\", \\\\, \\n, \\r, \\t and \\xHH can follow a backslash in quotes")]
    Escape,
    /// A transform name is missing.
    #[error("a transform name is expected after `|`")]
    TransformName,
    /// A parameter is malformed.
    #[error("a parameter is expected: text in double quotes, a number, true, false or a variable")]
    Param,
    /// A parameter is given twice.
    #[error("the parameter `{0}` is given twice")]
    RepeatedParam(String),
    /// There are more parameters than the transform has.
    #[error("too many parameters")]
    TooManyParams,
    /// A parameter without a name follows one with a name.
    #[error("parameters without a name come first")]
    PositionalAfterNamed,
    /// Something else was expected.
    #[error("`|` or `}}}}` is expected")]
    Unexpected,
    /// A transform or its parameters are not valid.
    #[error("{0}")]
    Chain(ChainError),
}

impl From<TemplateError> for CommandError {
    fn from(error: TemplateError) -> Self {
        let code = match &error.problem {
            TemplateProblem::TooLarge { .. }
            | TemplateProblem::TooManyVariables { .. }
            | TemplateProblem::Chain(ChainError::TooManySteps { .. }) => ErrorCode::TooLarge,
            _ => ErrorCode::InvalidInput,
        };
        Self::before_send(code, error.to_string())
    }
}
