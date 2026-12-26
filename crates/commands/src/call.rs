//! What goes into the executor and what comes out.

use std::{fmt, sync::Arc, time::Duration};

use rawbyte_core::{
    CommandError,
    id::{ActionId, ApprovalId, RunId},
};
use serde::Serialize;
use serde_json::Value;

use crate::{
    Caller, ObjectId, Policy, Redact, Registry,
    activity::ActivitySink,
    approval::{Approvals, Description},
    decision::Situation,
    events::Events,
    grant::Grants,
    history::History,
    job::Jobs,
    operation::OperationId,
    question::Questions,
    rule::Rules,
};

/// Time limits of the path around a command. The command's own limit is in its definition.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// How long a question stays open. Afterwards it counts as refused.
    pub approval: Duration,
    /// How long a command may take to describe its action.
    pub prepare: Duration,
    /// How long a command may take to stop by itself before it is dropped.
    pub grace: Duration,
    /// How long storing one activity entry may take.
    pub record: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            approval: Duration::from_mins(10),
            prepare: Duration::from_secs(30),
            grace: Duration::from_secs(2),
            record: Duration::from_secs(10),
        }
    }
}

/// State that some commands need as well, such as the ones that answer approvals, list jobs or
/// undo. Clones share it.
#[derive(Clone)]
pub struct Shared {
    /// Confirmations that wait for a person.
    pub approvals: Arc<Approvals>,
    /// Questions of agents to the person.
    pub questions: Arc<Questions>,
    /// What a person allowed for all actions of a kind.
    pub rules: Arc<Rules>,
    /// Plans for runs.
    pub grants: Arc<Grants>,
    /// Local changes.
    pub history: Arc<History>,
    /// Running and recent calls.
    pub jobs: Arc<Jobs>,
    /// Tells the interface what to read again.
    pub events: Events,
}

impl Default for Shared {
    fn default() -> Self {
        let events = Events::default();
        Self {
            approvals: Arc::new(Approvals::with_events(events.clone())),
            questions: Arc::new(Questions::with_events(events.clone())),
            rules: Arc::new(Rules::with_events(events.clone())),
            grants: Arc::default(),
            history: Arc::default(),
            jobs: Arc::new(Jobs::with_events(events.clone())),
            events,
        }
    }
}

impl Shared {
    /// Says whether an app is connected that can ask the person. Call it with `true` when one
    /// connects and with `false` when it leaves. An app that is minimized still counts as
    /// connected.
    ///
    /// Without an app every open confirmation counts as refused, answers that nothing used yet end,
    /// and a call that needs a person fails at once with the advice to open Rawbyte.
    pub fn set_attended(&self, attended: bool) {
        self.approvals.set_attended(attended);
        self.questions.set_attended(attended);
    }
}

/// Everything an executor is made of.
pub struct Parts {
    /// All commands.
    pub registry: Registry,
    /// State shared with commands.
    pub shared: Shared,
    /// Live answers about mode, scope and grants.
    pub policy: Arc<dyn Policy>,
    /// Removes secrets from records, questions and errors.
    pub redactor: Arc<dyn Redact>,
    /// Keeps the activity record.
    pub sink: Arc<dyn ActivitySink>,
    /// Time limits.
    pub limits: Limits,
}

/// What to do when a person has to decide.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OnAsk {
    /// Keep the call open until there is an answer.
    #[default]
    Wait,
    /// Return the approval's identifier. The caller repeats the same call later, with or without
    /// the identifier, and then gets the result or the refusal.
    Return,
}

/// One request to run a command.
#[derive(Clone)]
pub struct Call {
    /// Who is calling. The engine sets it and never copies it from the message.
    pub caller: Caller,
    /// Command or tool name.
    pub command: String,
    /// Input as JSON.
    pub input: Vec<u8>,
    /// Name of this attempt, to make a repeat safe.
    pub operation: Option<OperationId>,
    /// Approval from an earlier [`Response::Waiting`].
    pub approval: Option<ApprovalId>,
    /// What to do when a person has to decide.
    pub on_ask: OnAsk,
}

impl fmt::Debug for Call {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Call")
            .field("caller", &self.caller)
            .field("command", &self.command)
            .field("input", &self.input.len())
            .field("operation", &self.operation)
            .field("approval", &self.approval)
            .field("on_ask", &self.on_ask)
            .finish()
    }
}

impl Call {
    /// Creates a call that waits for a person when needed.
    pub fn new(caller: Caller, command: impl Into<String>, input: impl Into<Vec<u8>>) -> Self {
        Self {
            caller,
            command: command.into(),
            input: input.into(),
            operation: None,
            approval: None,
            on_ask: OnAsk::Wait,
        }
    }
}

/// A successful result in the form every caller receives.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Reply {
    /// Always `true`.
    pub ok: bool,
    /// Short plain summary.
    pub summary: String,
    /// Structured result.
    pub data: Value,
    /// Objects that were created or changed.
    pub objects: Vec<ObjectId>,
    /// Things the caller should know.
    pub warnings: Vec<String>,
    /// Where the next page starts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    /// Identifies the call in the activity record.
    pub action: ActionId,
    /// Identifies the job.
    pub job: RunId,
}

/// A failed result in the form every caller receives.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ErrorReply {
    ok: bool,
    #[serde(flatten)]
    error: CommandError,
}

impl From<CommandError> for ErrorReply {
    fn from(error: CommandError) -> Self {
        Self { ok: false, error }
    }
}

/// How a call ended without an error.
#[derive(Clone, Debug, PartialEq)]
pub enum Response {
    /// The command ran.
    Done(Arc<Reply>),
    /// A person has to decide first. Nothing happened yet.
    Waiting(ApprovalId),
}

/// What would happen if a call were made now.
#[derive(Clone, Debug, Serialize)]
pub struct Forecast {
    /// The action.
    pub action: Description,
    /// Whether it would run, ask or be refused.
    pub outlook: Outlook,
}

/// Expected decision for a call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum Outlook {
    /// It would run.
    Allow,
    /// A person would be asked, for these reasons.
    Ask {
        /// Matching rows of the decision table.
        reasons: Vec<Situation>,
    },
    /// It would be refused.
    Refuse {
        /// The error the call would return.
        error: CommandError,
    },
}
