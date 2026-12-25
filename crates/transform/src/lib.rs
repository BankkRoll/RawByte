//! Reversible and one-way transforms, and the variable resolver.
//!
//! Replay, Fuzz, Flows, Rules, mock responses and the Decoder all use this crate, so the same text
//! always gives the same bytes. Everything works on bytes and nothing assumes valid text.
//!
//! - [`Registry`]: every transform with its parameters and properties
//! - [`Chain`]: ordered transforms, with the output of every step and a saved form
//! - [`template`]: text with `{{variables}}`, kept apart from secrets and target data
//! - [`Source`] and [`Scopes`]: where variables come from, and in which order
//! - [`Limits`] and [`Budget`]: protection against input that expands, nests or never ends
//! - [`suggest`]: guesses about the format of some bytes

mod args;
mod chain;
mod definition;
mod error;
mod limits;
mod path;
mod registry;
mod sink;
mod source;
mod suggest;
pub mod template;
mod transforms;
mod value;

pub use args::{ArgValue, Args};
pub use chain::{
    BindCause, BindError, BoundChain, Chain, ChainError, ChainRun, StepFailure, StepOutput,
    StepSpec,
};
pub use definition::{Accepts, Definition, Group, Param, ParamKind, Transform};
pub use error::TransformError;
pub use limits::{Budget, Limits};
pub use path::{Path, PathError};
pub use registry::{RegisterError, Registry};
pub use sink::Sink;
pub use source::{Generated, LookupError, Scopes, Source, Variables};
pub use suggest::{Confidence, Suggestion, suggest};
pub use template::{
    Authored, Outgoing, ResolveCause, ResolveError, Resolved, Template, TemplateError,
    TemplateProblem,
};
pub use value::{Access, Origin, Shown, ShownPart, Value};
