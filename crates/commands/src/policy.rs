//! What the engine tells this crate about the outside world.

use rawbyte_core::{AgentMode, id::ProjectId};
use rawbyte_secrets::Redactor;
use thiserror::Error;

use crate::{Caller, Definition};

/// Live answers that a decision depends on.
///
/// Every method is asked again after a person has answered, so a scope that narrowed or a client
/// that was revoked during the wait takes effect. Methods must answer from memory: they run on the
/// async runtime.
pub trait Policy: Send + Sync {
    /// Mode for a caller that is not a person. For a script, pack or MCP client this is the mode
    /// that a person granted it.
    fn mode(&self, caller: &Caller) -> AgentMode;

    /// Whether a caller that is not a person was granted this command.
    fn may_use(&self, caller: &Caller, definition: &Definition) -> bool;

    /// Whether the target is inside the confirmed scope. Anything unclear is `false`.
    fn in_scope(&self, project: ProjectId, target: &str) -> bool;

    /// Whether a person switched on denial-of-service tests for this project.
    fn allows_denial_of_service(&self, project: ProjectId) -> bool {
        let _ = project;
        false
    }
}

/// Secrets could not be removed, so the text must not be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
#[error("secrets could not be removed from the text")]
pub struct RedactError;

/// Removes a project's secrets from text.
pub trait Redact: Send + Sync {
    /// Returns the text with every known secret replaced by its label.
    fn redact(&self, project: ProjectId, text: &str) -> Result<String, RedactError>;
}

impl Redact for Redactor {
    fn redact(&self, _: ProjectId, text: &str) -> Result<String, RedactError> {
        let clean = Self::redact(self, text.as_bytes());
        Ok(String::from_utf8_lossy(&clean).into_owned())
    }
}
