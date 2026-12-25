//! Why a transform failed.

use std::borrow::Cow;

use rawbyte_core::{CommandError, ErrorCode};
use thiserror::Error;

/// A transform could not produce its output.
///
/// SECURITY: the input may be a secret, so an error describes the problem with fixed text only. It
/// never quotes the input.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum TransformError {
    /// The input is not in the expected format.
    #[error("{reason}")]
    Input {
        /// What is wrong.
        reason: &'static str,
        /// Position of the first bad byte, when it is known and safe to show.
        offset: Option<usize>,
    },
    /// A parameter has a value that cannot be used.
    #[error("parameter `{name}` {reason}")]
    Parameter {
        /// Parameter name.
        name: Cow<'static, str>,
        /// What is wrong.
        reason: &'static str,
    },
    /// The input is larger than allowed.
    #[error("the input is larger than the limit of {limit} bytes")]
    InputTooLarge {
        /// Largest allowed input.
        limit: usize,
    },
    /// The output would be larger than allowed.
    #[error("the output is larger than the limit of {limit} bytes")]
    OutputTooLarge {
        /// Largest allowed output.
        limit: usize,
    },
    /// Compressed input expands suspiciously much.
    #[error("the input expands to more than {ratio} times its size")]
    ExpandsTooMuch {
        /// Largest allowed expansion.
        ratio: usize,
    },
    /// Structured input is nested too deeply.
    #[error("the input is nested more than {limit} levels deep")]
    TooDeep {
        /// Largest allowed depth.
        limit: usize,
    },
    /// Structured input holds too many values.
    #[error("the input holds more than {limit} values")]
    TooManyItems {
        /// Largest allowed number of values.
        limit: usize,
    },
    /// The caller cancelled the work.
    #[error("the transform was cancelled")]
    Cancelled,
}

impl TransformError {
    /// The input is wrong at an unknown position.
    pub const fn input(reason: &'static str) -> Self {
        Self::Input {
            reason,
            offset: None,
        }
    }

    /// The input is wrong at `offset`.
    pub const fn input_at(reason: &'static str, offset: usize) -> Self {
        Self::Input {
            reason,
            offset: Some(offset),
        }
    }

    /// A parameter is wrong.
    pub fn parameter(name: impl Into<Cow<'static, str>>, reason: &'static str) -> Self {
        Self::Parameter {
            name: name.into(),
            reason,
        }
    }

    /// Removes the position, which would reveal something about a secret input.
    pub(crate) fn without_position(self) -> Self {
        match self {
            Self::Input { reason, .. } => Self::input(reason),
            other => other,
        }
    }

    /// Stable code for the command layer.
    pub const fn code(&self) -> ErrorCode {
        match self {
            Self::Input { .. } | Self::Parameter { .. } => ErrorCode::InvalidInput,
            Self::InputTooLarge { .. }
            | Self::OutputTooLarge { .. }
            | Self::ExpandsTooMuch { .. }
            | Self::TooDeep { .. }
            | Self::TooManyItems { .. } => ErrorCode::TooLarge,
            Self::Cancelled => ErrorCode::Cancelled,
        }
    }
}

impl From<TransformError> for CommandError {
    fn from(error: TransformError) -> Self {
        Self::before_send(error.code(), error.to_string())
    }
}
