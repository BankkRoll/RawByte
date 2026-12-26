//! What the engine tells this crate about the outside world.

use rawbyte_core::{AgentMode, id::ProjectId};
use rawbyte_secrets::Redactor;
use thiserror::Error;

use crate::{Caller, Definition, rule::Place};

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

    /// Scheme, host and port of a target, in the form that the gate compares. Without it, "allow
    /// all of this kind" covers only the unchanged action.
    ///
    /// SECURITY: parse the target with the same code that connects to it. Two readings of one
    /// address would let a rule for one host cover another.
    fn place(&self, target: &str) -> Option<Place> {
        let _ = target;
        None
    }

    /// What a new scope rule would open, in words for the person who is asked about it. `None` if
    /// the gate would refuse the rule. Without it, a question shows the rule and its cautions only.
    ///
    /// SECURITY: let the gate's own rule describe itself. A second reading of the text could tell
    /// the person something else than what the gate then allows.
    fn reach(&self, rule: &str) -> Option<String> {
        let _ = rule;
        None
    }

    /// Whether a person stopped all target traffic. An approval does not change that.
    fn is_stopped(&self, project: ProjectId) -> bool {
        let _ = project;
        false
    }

    /// Whether the app can ask a person about their own actions.
    ///
    /// With `true`, also a person's own change of controls, deletion for good or view of a secret
    /// waits for an answer, unless it is a change that only reduces what is allowed.
    fn confirms_own_changes(&self) -> bool {
        false
    }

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
