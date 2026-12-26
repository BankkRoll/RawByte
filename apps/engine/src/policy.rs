//! What the command layer asks about callers, scope and secrets.

use std::sync::{Arc, PoisonError, RwLock};

use rawbyte_commands::{Caller, Definition, Policy, Redact, RedactError, rule::Place};
use rawbyte_core::{AgentMode, id::ProjectId};
use rawbyte_gate::Rule;
use rawbyte_secrets::{AccessLog, AccessReason, Label, Redactor, Secret};

use crate::controls::Controls;

/// Decides for callers other than the person.
///
/// SECURITY: no such caller can connect yet, so all of them get nothing. When the command line,
/// scripts or MCP clients arrive, their grants belong here and nowhere else.
pub(crate) struct EnginePolicy(pub(crate) Arc<Controls>);

impl Policy for EnginePolicy {
    fn mode(&self, _: &Caller) -> AgentMode {
        AgentMode::Off
    }

    fn may_use(&self, _: &Caller, _: &Definition) -> bool {
        false
    }

    fn in_scope(&self, project: ProjectId, target: &str) -> bool {
        self.0.in_scope(project, target)
    }

    fn place(&self, target: &str) -> Option<Place> {
        Controls::place(target)
    }

    fn reach(&self, rule: &str) -> Option<String> {
        Some(rule.parse::<Rule>().ok()?.reach())
    }

    fn is_stopped(&self, _: ProjectId) -> bool {
        self.0.is_stopped()
    }

    fn confirms_own_changes(&self) -> bool {
        true
    }
}

/// Every secret the engine knows, for removing them from text.
///
/// Today that is the credential of the app's connection. Stored sessions and keys must be added
/// here when they exist.
#[derive(Default)]
pub(crate) struct KnownSecrets(RwLock<Option<Arc<Redactor>>>);

/// Building the search structure is not a use of the secret that anyone needs to know about.
struct Unrecorded;

impl AccessLog for Unrecorded {
    fn record(&self, _: &Label, _: AccessReason) {}
}

impl KnownSecrets {
    /// Replaces the credential of the app's connection.
    ///
    /// After a failure no text can be cleaned, so nothing is recorded or shown until it works.
    pub(crate) fn set_connection(&self, credential: &str) {
        let redactor = Label::new("engine", "connection").ok().and_then(|label| {
            let secret = Secret::new(label, credential.as_bytes().to_vec());
            Redactor::new([&secret], &Unrecorded).ok()
        });
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = redactor.map(Arc::new);
    }

    pub(crate) fn clean(&self, text: &str) -> Option<String> {
        let redactor = self
            .0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()?;
        let clean = redactor.redact(text.as_bytes());
        Some(String::from_utf8_lossy(&clean).into_owned())
    }
}

impl Redact for KnownSecrets {
    fn redact(&self, _: ProjectId, text: &str) -> Result<String, RedactError> {
        self.clean(text).ok_or(RedactError)
    }
}
