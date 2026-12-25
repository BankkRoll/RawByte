//! What a command is: its definition, what it is about to do, and what it did.

use std::{borrow::Cow, fmt, time::Duration};

use rawbyte_core::{
    CommandError, PermissionClass, Risk, Untrusted,
    id::{
        AssetId, EvidenceId, ExchangeId, FindingId, IdentityId, ProjectId, RuleId, RunId, StreamId,
    },
};
use schemars::JsonSchema;
use serde::{Serialize, de::DeserializeOwned};

use crate::{BoxFuture, Caller, history::Change};

pub use crate::job::Context;

/// Largest input a command accepts unless its definition says otherwise.
pub const DEFAULT_MAX_INPUT: usize = 1024 * 1024;

/// Time a command may run unless its definition says otherwise.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);

/// How a command can be reversed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Undo {
    /// It changes nothing.
    NotNeeded,
    /// A run that changes something returns a [`Change`].
    Supported,
    /// The command is itself an undo or redo.
    Reverses,
    /// It cannot be reversed.
    Impossible {
        /// Plain reason, shown in the preview.
        reason: &'static str,
    },
}

/// The fixed facts about a command. The interface, command line, MCP tools and reference pages are
/// all generated from it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Definition {
    /// Stable `area.action` name.
    pub name: &'static str,
    /// Tool name for agents and MCP clients. Without one, only the interface, command line and
    /// scripts can reach the command.
    pub tool: Option<&'static str>,
    /// One plain sentence.
    pub summary: &'static str,
    /// What the command can affect.
    pub class: PermissionClass,
    /// Lowest risk of any use. A single action can raise it.
    pub risk: Risk,
    /// How it can be reversed.
    pub undo: Undo,
    /// Whether only a person may run it. Other callers cannot see that it exists.
    pub person_only: bool,
    /// Largest accepted input in bytes.
    pub max_input: usize,
    /// Longest time it may run.
    #[serde(skip)]
    pub timeout: Duration,
}

impl Definition {
    /// Starts a definition with the usual limits.
    ///
    /// Undo follows from the class: a Write command must support it unless
    /// [`Definition::cannot_undo`] gives a reason.
    pub const fn new(
        name: &'static str,
        summary: &'static str,
        class: PermissionClass,
        risk: Risk,
    ) -> Self {
        Self {
            name,
            tool: None,
            summary,
            class,
            risk,
            undo: match class {
                PermissionClass::Read => Undo::NotNeeded,
                PermissionClass::Write => Undo::Supported,
                PermissionClass::Send => Undo::Impossible {
                    reason: "Sent traffic cannot be taken back.",
                },
                PermissionClass::Sensitive => Undo::Impossible {
                    reason: "A revealed value or used permission cannot be taken back.",
                },
                PermissionClass::Destructive => Undo::Impossible {
                    reason: "The change is permanent.",
                },
            },
            person_only: false,
            max_input: DEFAULT_MAX_INPUT,
            timeout: DEFAULT_TIMEOUT,
        }
    }

    /// Offers the command to agents and MCP clients under this name.
    #[must_use]
    pub const fn tool(mut self, name: &'static str) -> Self {
        self.tool = Some(name);
        self
    }

    /// Reserves the command for a person.
    #[must_use]
    pub const fn person_only(mut self) -> Self {
        self.person_only = true;
        self
    }

    /// Replaces the undo behavior.
    #[must_use]
    pub const fn undo(mut self, undo: Undo) -> Self {
        self.undo = undo;
        self
    }

    /// Declares that the command cannot be reversed, and why.
    #[must_use]
    pub const fn cannot_undo(self, reason: &'static str) -> Self {
        self.undo(Undo::Impossible { reason })
    }

    /// Changes the largest accepted input.
    #[must_use]
    pub const fn max_input(mut self, bytes: usize) -> Self {
        self.max_input = bytes;
        self
    }

    /// Changes the longest time the command may run.
    #[must_use]
    pub const fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// The line that a preview adds when the command cannot be reversed.
    pub fn undo_note(&self) -> Option<String> {
        match self.undo {
            Undo::Impossible { reason } => Some(format!("This cannot be undone. {reason}")),
            Undo::NotNeeded | Undo::Supported | Undo::Reverses => None,
        }
    }
}

/// What one action does. The decision table has a row for each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Effect {
    /// Reads project data.
    ReadProject,
    /// Changes local data.
    ChangeLocal,
    /// Sends traffic that should not change anything on the target.
    SendRead,
    /// Sends traffic that can change something on the target.
    SendChange,
    /// Shows a secret to the caller.
    RevealSecret {
        /// Exact type of value, such as "session cookie". A person sees it when asked.
        kind: &'static str,
    },
    /// Changes scope, limits, permissions or another control.
    ChangeControls,
    /// Deletes local data for good.
    DeleteForGood,
}

impl Effect {
    /// Every effect, with an example value where it carries one.
    pub const ALL: [Self; 7] = [
        Self::ReadProject,
        Self::ChangeLocal,
        Self::SendRead,
        Self::SendChange,
        Self::RevealSecret { kind: "secret" },
        Self::ChangeControls,
        Self::DeleteForGood,
    ];

    /// Stable name used in the activity record.
    pub const fn name(self) -> &'static str {
        match self {
            Self::ReadProject => "read_project",
            Self::ChangeLocal => "change_local",
            Self::SendRead => "send_read",
            Self::SendChange => "send_change",
            Self::RevealSecret { .. } => "reveal_secret",
            Self::ChangeControls => "change_controls",
            Self::DeleteForGood => "delete_for_good",
        }
    }

    /// Type of the secret, when one is revealed.
    pub const fn secret_kind(self) -> Option<&'static str> {
        match self {
            Self::RevealSecret { kind } => Some(kind),
            _ => None,
        }
    }

    /// Whether traffic leaves the machine.
    pub const fn sends(self) -> bool {
        matches!(self, Self::SendRead | Self::SendChange)
    }

    /// Whether a command of this class may do this. It stops a command from declaring a harmless
    /// class and then doing more.
    pub const fn fits(self, class: PermissionClass) -> bool {
        matches!(
            (self, class),
            (Self::ReadProject, PermissionClass::Read)
                | (Self::ChangeLocal, PermissionClass::Write)
                | (Self::SendRead, PermissionClass::Send)
                | (
                    Self::SendChange,
                    PermissionClass::Send | PermissionClass::Destructive
                )
                | (
                    Self::RevealSecret { .. } | Self::ChangeControls,
                    PermissionClass::Sensitive
                )
                | (Self::DeleteForGood, PermissionClass::Destructive)
        )
    }
}

/// One labeled value in a preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Detail {
    /// Fixed label from the command.
    pub label: &'static str,
    /// Value that may come from a target. It is shown apart from the sentence, as plain text.
    pub value: Untrusted<String>,
}

/// Plain-language description of one action.
///
/// SECURITY: a person decides by reading this. The sentence must be written by the command and may
/// include counts, but never text that a target or agent controls. That text belongs in a detail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    sentence: Cow<'static, str>,
    details: Vec<Detail>,
}

impl Preview {
    /// Starts a preview with the command's own sentence.
    pub fn new(sentence: impl Into<Cow<'static, str>>) -> Self {
        Self {
            sentence: sentence.into(),
            details: Vec::new(),
        }
    }

    /// Adds a value that may come from a target or an agent.
    #[must_use]
    pub fn detail(mut self, label: &'static str, value: impl Into<String>) -> Self {
        self.details.push(Detail {
            label,
            value: Untrusted::new(value.into()),
        });
        self
    }

    /// The command's own sentence.
    pub fn sentence(&self) -> &str {
        &self.sentence
    }

    /// Values shown below the sentence.
    pub fn details(&self) -> &[Detail] {
        &self.details
    }
}

/// Exactly what a command is about to do. Everything here is covered by an approval.
///
/// It must depend only on the action itself. A clock value, for example, would make every approval
/// fail, because the action is described again after a person answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    /// What it does.
    pub effect: Effect,
    /// Every target it contacts. An effect that sends needs at least one.
    pub targets: Vec<String>,
    /// Identity whose session is used.
    pub identity: Option<IdentityId>,
    /// Exact bytes it sends or stores, when they are not already part of the input.
    pub bodies: Vec<Vec<u8>>,
    /// Risk of this action. The definition's risk applies when it is higher.
    pub risk: Risk,
    /// Whether it tests for denial of service.
    pub denial_of_service: bool,
    /// Number of requests it will send.
    pub requests: u32,
    /// Description for a person.
    pub preview: Preview,
}

impl Action {
    /// Describes an action. One that sends counts as one request until
    /// [`Action::requests`] says otherwise.
    pub fn new(effect: Effect, preview: Preview) -> Self {
        Self {
            effect,
            targets: Vec::new(),
            identity: None,
            bodies: Vec::new(),
            risk: Risk::Passive,
            denial_of_service: false,
            requests: u32::from(effect.sends()),
            preview,
        }
    }

    /// Adds a target.
    #[must_use]
    pub fn target(mut self, target: impl Into<String>) -> Self {
        self.targets.push(target.into());
        self
    }

    /// Sets the identity whose session is used.
    #[must_use]
    pub const fn identity(mut self, identity: IdentityId) -> Self {
        self.identity = Some(identity);
        self
    }

    /// Adds exact bytes that are sent or stored.
    #[must_use]
    pub fn body(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.bodies.push(body.into());
        self
    }

    /// Sets the risk of this action.
    #[must_use]
    pub const fn risk(mut self, risk: Risk) -> Self {
        self.risk = risk;
        self
    }

    /// Marks a denial-of-service test.
    #[must_use]
    pub const fn denial_of_service(mut self, applies: bool) -> Self {
        self.denial_of_service = applies;
        self
    }

    /// Sets the number of requests.
    #[must_use]
    pub const fn requests(mut self, count: u32) -> Self {
        self.requests = count;
        self
    }
}

/// Identifier of any main object, as text.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct ObjectId(String);

impl fmt::Display for ObjectId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

macro_rules! object_ids {
    ($($id:ty),+) => {$(
        impl From<$id> for ObjectId {
            fn from(id: $id) -> Self {
                Self(id.to_string())
            }
        }
    )+};
}

object_ids!(
    ProjectId, ExchangeId, StreamId, AssetId, IdentityId, RuleId, RunId, EvidenceId, FindingId
);

/// What a command did.
pub struct Outcome<T> {
    /// Structured result. Target-controlled text inside it belongs in [`Untrusted`].
    pub output: T,
    /// Short plain summary without target text.
    pub summary: Cow<'static, str>,
    /// Objects that it created or changed.
    pub objects: Vec<ObjectId>,
    /// Things the caller should know.
    pub warnings: Vec<Cow<'static, str>>,
    /// Where the next page starts.
    pub next_cursor: Option<String>,
    /// How to reverse a local change. `None` means that nothing changed.
    pub change: Option<Change>,
}

impl<T> Outcome<T> {
    /// Creates a result with a short plain summary.
    pub fn new(output: T, summary: impl Into<Cow<'static, str>>) -> Self {
        Self {
            output,
            summary: summary.into(),
            objects: Vec::new(),
            warnings: Vec::new(),
            next_cursor: None,
            change: None,
        }
    }

    /// Links an object that was created or changed.
    #[must_use]
    pub fn object(mut self, id: impl Into<ObjectId>) -> Self {
        self.objects.push(id.into());
        self
    }

    /// Adds a warning.
    #[must_use]
    pub fn warning(mut self, warning: impl Into<Cow<'static, str>>) -> Self {
        self.warnings.push(warning.into());
        self
    }

    /// Says where the next page starts.
    #[must_use]
    pub fn next_cursor(mut self, cursor: impl Into<String>) -> Self {
        self.next_cursor = Some(cursor.into());
        self
    }

    /// Adds the way to reverse the change.
    #[must_use]
    pub fn change(mut self, change: Change) -> Self {
        self.change = Some(change);
        self
    }
}

/// One thing Rawbyte can do.
///
/// A command never checks permission itself. It describes the action in [`Command::prepare`], and
/// [`Command::run`] is only called when the action may happen.
pub trait Command: Send + Sync + 'static {
    /// Typed input. It must refuse unknown fields, which registration checks.
    type Input: DeserializeOwned + JsonSchema + Send + Sync + 'static;
    /// Everything that `run` needs.
    type Work: Send + 'static;
    /// Typed result.
    type Output: Serialize + JsonSchema + Send + 'static;

    /// The fixed facts about this command.
    fn definition(&self) -> Definition;

    /// Works out exactly what would happen, without sending or changing anything.
    ///
    /// SECURITY: load drafts and other stored values here and pass them on as the work. If `run`
    /// loaded them again, they could differ from what the person approved.
    fn prepare(
        &self,
        input: &Self::Input,
        caller: &Caller,
    ) -> impl Future<Output = Result<(Action, Self::Work), CommandError>> + Send;

    /// Does the prepared work. It should stop soon after [`Context::cancelled`] completes. If it
    /// does not, it is dropped at its next await.
    fn run(
        &self,
        work: Self::Work,
        context: Context,
    ) -> impl Future<Output = Result<Outcome<Self::Output>, CommandError>> + Send;
}

/// An outcome after its typed output became JSON.
pub(crate) type JsonOutcome = Outcome<serde_json::Value>;

/// Work that is described and waiting for a decision.
pub(crate) struct Ready {
    pub(crate) action: Action,
    pub(crate) run: RunWork,
}

pub(crate) type RunWork =
    Box<dyn FnOnce(Context) -> BoxFuture<'static, Result<JsonOutcome, CommandError>> + Send>;

#[cfg(test)]
mod tests {
    use rawbyte_core::PermissionClass;

    use super::Effect;

    #[test]
    fn every_class_has_an_effect_and_no_class_can_exceed_itself() {
        for class in PermissionClass::ALL {
            assert!(Effect::ALL.iter().any(|effect| effect.fits(class)));
        }
        for effect in Effect::ALL {
            if effect.fits(PermissionClass::Read) {
                assert_eq!(effect, Effect::ReadProject);
            }
            if effect.fits(PermissionClass::Write) {
                assert_eq!(effect, Effect::ChangeLocal);
            }
        }
    }
}
