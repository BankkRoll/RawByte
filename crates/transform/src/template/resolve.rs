//! Filling in variables, for showing and for sending.

use std::{fmt, ops::Range};

use rawbyte_core::{CommandError, ErrorCode};
use rawbyte_secrets::{AccessLog, AccessReason, Label};
use thiserror::Error;
use zeroize::Zeroizing;

use super::{Piece, Template, Variable};
use crate::{
    Access, BindCause, BoundChain, Budget, LookupError, Origin, Path, Shown, Sink, Source,
    StepFailure, TransformError, Value, chain::add_label,
};

/// The text could not be completed. Nothing may be sent.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum ResolveError {
    /// A variable could not be filled in.
    #[error("variable `{name}` at byte {} {cause}", .span.start)]
    Variable {
        /// The variable.
        name: Path,
        /// Position of its braces in the template.
        span: Range<usize>,
        /// What went wrong.
        cause: ResolveCause,
    },
    /// The whole text became too large, or the work was cancelled.
    #[error("the text could not be completed: {0}")]
    Text(#[from] TransformError),
}

/// Why a variable could not be filled in.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum ResolveCause {
    /// No source has the variable, and it has no default.
    #[error("is missing")]
    Missing,
    /// A source refused the variable.
    #[error("cannot be used: {0}")]
    Lookup(LookupError),
    /// The variable is used as a key but is not stored as a secret.
    #[error("is used as a key and must be stored as a secret")]
    NotSecret,
    /// A transform failed.
    #[error("could not be transformed in {0}")]
    Step(StepFailure),
}

impl From<ResolveError> for CommandError {
    fn from(error: ResolveError) -> Self {
        let code = match &error {
            ResolveError::Variable {
                cause: ResolveCause::Step(failure),
                ..
            } => failure.error.code(),
            ResolveError::Variable { .. } => ErrorCode::InvalidInput,
            ResolveError::Text(error) => error.code(),
        };
        Self::before_send(code, error.to_string())
    }
}

enum Part<'s> {
    /// Nothing secret is involved, so the value is already known.
    Open { origin: Origin, bytes: Vec<u8> },
    /// A secret is involved as the value or as a parameter. It is read only when sending.
    Sealed {
        labels: Vec<Label>,
        value: Value<'s>,
        chain: BoundChain<'s>,
        name: Path,
        span: Range<usize>,
    },
}

/// A template with every variable looked up and no secret read.
pub struct Resolved<'s> {
    parts: Vec<Part<'s>>,
}

/// Log for work that cannot touch a secret.
struct NoSecrets;

impl AccessLog for NoSecrets {
    fn record(&self, _: &Label, _: AccessReason) {}
}

impl Template {
    /// Looks up every variable and runs the transforms that involve no secret.
    ///
    /// Values are inserted as they are. A value that contains `{{` is not looked at again.
    pub fn resolve<'s>(
        &self,
        source: &'s dyn Source,
        budget: Budget<'_>,
    ) -> Result<Resolved<'s>, ResolveError> {
        let limit = budget.limits().max_output;
        let mut left = limit;
        let mut parts = Vec::with_capacity(self.pieces.len());
        for piece in &self.pieces {
            let part = match piece {
                Piece::Literal(bytes) => Part::Open {
                    origin: Origin::Written,
                    bytes: bytes.clone(),
                },
                Piece::Variable(variable) => {
                    variable.resolve(source, budget.with_max_output(left))?
                }
            };
            if let Part::Open { bytes, .. } = &part {
                left = left
                    .checked_sub(bytes.len())
                    .ok_or(TransformError::OutputTooLarge { limit })?;
            }
            parts.push(part);
        }
        Ok(Resolved { parts })
    }
}

impl Variable {
    fn fail(&self, cause: ResolveCause) -> ResolveError {
        ResolveError::Variable {
            name: self.path.clone(),
            span: self.span.clone(),
            cause,
        }
    }

    fn resolve<'s>(
        &self,
        source: &'s dyn Source,
        budget: Budget<'_>,
    ) -> Result<Part<'s>, ResolveError> {
        let found = source
            .find(&self.path)
            .map_err(|error| self.fail(ResolveCause::Lookup(error)))?;
        let value = match (found, &self.default) {
            (Some(value), _) => value,
            (None, Some(default)) => Value::text(default.clone()),
            (None, None) => return Err(self.fail(ResolveCause::Missing)),
        };
        let chain = self
            .chain
            .bind(source)
            .map_err(|error| ResolveError::Variable {
                name: error.path,
                span: self.span.clone(),
                cause: match error.cause {
                    BindCause::Missing => ResolveCause::Missing,
                    BindCause::Lookup(error) => ResolveCause::Lookup(error),
                    BindCause::NotSecret => ResolveCause::NotSecret,
                },
            })?;
        let mut labels = Vec::new();
        add_label(&mut labels, value.label());
        for label in chain.labels() {
            add_label(&mut labels, Some(label));
        }
        if !labels.is_empty() {
            return Ok(Part::Sealed {
                labels,
                value,
                chain,
                name: self.path.clone(),
                span: self.span.clone(),
            });
        }
        let access = Access {
            reason: AccessReason::Send,
            log: &NoSecrets,
        };
        let origin = if value.is_target() || chain.uses_target() {
            Origin::Target
        } else {
            Origin::Variable
        };
        let bytes = chain
            .finish(&value, budget, access)
            .map_err(|failure| self.fail(ResolveCause::Step(failure)))?;
        Ok(Part::Open {
            origin,
            bytes: bytes.to_vec(),
        })
    }
}

impl Resolved<'_> {
    /// The text with a label in place of every value that involves a secret.
    ///
    /// This does not read any secret. A label stands for the whole result of its transforms, so an
    /// encoded or shortened secret is not shown either.
    pub fn shown(&self) -> Shown {
        let mut shown = Shown::default();
        for part in &self.parts {
            match part {
                Part::Open { origin, bytes } => shown.push(*origin, bytes),
                Part::Sealed { labels, .. } => shown.push_labels(labels),
            }
        }
        shown
    }

    /// Whether any secret will be read for sending.
    pub fn has_secrets(&self) -> bool {
        self.parts
            .iter()
            .any(|part| matches!(part, Part::Sealed { .. }))
    }

    /// Reads the secrets, records each read as a send, and builds the exact bytes.
    ///
    /// Call this right before sending.
    pub fn assemble(
        &self,
        log: &dyn AccessLog,
        budget: Budget<'_>,
    ) -> Result<Outgoing, ResolveError> {
        let access = Access {
            reason: AccessReason::Send,
            log,
        };
        let mut sink = Sink::new(budget);
        for part in &self.parts {
            match part {
                Part::Open { bytes, .. } => sink.put(bytes)?,
                Part::Sealed {
                    value,
                    chain,
                    name,
                    span,
                    ..
                } => {
                    let left = budget.limits().max_output.saturating_sub(sink.len());
                    let bytes = chain
                        .finish(value, budget.with_max_output(left), access)
                        .map_err(|failure| ResolveError::Variable {
                            name: name.clone(),
                            span: span.clone(),
                            cause: ResolveCause::Step(failure),
                        })?;
                    sink.put(&bytes)?;
                }
            }
        }
        Ok(Outgoing {
            bytes: sink.into_bytes(),
        })
    }
}

/// The exact bytes to send, with real secrets.
///
/// SECURITY: it has no `Display`, `Clone` or `Serialize`, its `Debug` form is empty, and its memory
/// is cleared when it is dropped. Pass [`Outgoing::wire_bytes`] straight to the connection.
pub struct Outgoing {
    bytes: Zeroizing<Vec<u8>>,
}

impl Outgoing {
    /// The bytes for the connection. Never log, store or show them.
    pub fn wire_bytes(&self) -> &[u8] {
        &self.bytes
    }
}

impl fmt::Debug for Outgoing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Outgoing(..)")
    }
}
