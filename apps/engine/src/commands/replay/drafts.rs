//! What a person writes, and what would be sent for it.

use rawbyte_core::id::{ReplayTabId, ReplayVersionId};
use rawbyte_gate::{Outcome as Passed, Query, TestKind, explain::Step};
use rawbyte_transform::Generated;
use tokio_util::sync::CancellationToken;

use super::{super::shapes::Bytes, prelude::*, tabs::TabInput};
use crate::{
    record::OpenProject,
    replay::{
        draft::Draft,
        message::{AppliedFix, Mark, UsedVariable, build},
        send::sender,
    },
};

// Stored drafts

/// A stored draft.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct DraftOutput {
    /// The draft. It can come from captured traffic.
    draft: Untrusted<Draft>,
    /// Grows with every change. A save names the one that it follows.
    revision: u64,
    /// The version that it continues.
    base: Option<ReplayVersionId>,
}

pub(crate) struct Get(pub(crate) Arc<Engine>);

impl Command for Get {
    type Input = TabInput;
    type Work = (Caller, ReplayTabId);
    type Output = DraftOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "replay.draft_get",
            "Read the stored draft of a request.",
            PermissionClass::Read,
            Risk::Passive,
        )
    }

    async fn prepare(
        &self,
        input: &TabInput,
        caller: &Caller,
    ) -> Result<(Action, Self::Work), CommandError> {
        Ok((
            reading("Read the stored draft of a request."),
            (caller.clone(), input.id),
        ))
    }

    async fn run(
        &self,
        (caller, id): Self::Work,
        _: Context,
    ) -> Result<Outcome<DraftOutput>, CommandError> {
        let open = self.0.project(&caller)?;
        let stored = open
            .storage
            .read(move |reader| reader.replay_draft(id))
            .await
            .map_err(|error| self.0.failed("the draft cannot be read", &error))?;
        let output = DraftOutput {
            draft: Untrusted::new(Draft::read(&stored.draft)?),
            revision: stored.revision,
            base: stored.base,
        };
        Ok(Outcome::new(output, "The draft was read."))
    }
}

/// Input of a save.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SaveInput {
    /// The request.
    tab: ReplayTabId,
    /// The draft.
    draft: Draft,
    /// The version that it continues.
    #[serde(default)]
    base: Option<ReplayVersionId>,
    /// The revision that it follows.
    after: u64,
}

/// What was saved.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct SaveOutput {
    /// The request with its new start.
    tab: TabOutput,
    /// The new revision.
    revision: u64,
}

pub(crate) struct Save(pub(crate) Arc<Engine>);

pub(crate) struct SaveWork {
    caller: Caller,
    tab: ReplayTabId,
    text: String,
    start: rawbyte_store::StartLine,
    base: Option<ReplayVersionId>,
    after: u64,
}

impl Command for Save {
    type Input = SaveInput;
    type Work = SaveWork;
    type Output = SaveOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "replay.draft_save",
            "Store the draft of a request. Nothing is sent.",
            PermissionClass::Write,
            Risk::Passive,
        )
        .cannot_undo(
            "Every send keeps its own version, and only the draft between them is replaced.",
        )
        .max_input(MAX_INPUT)
    }

    async fn prepare(
        &self,
        input: &SaveInput,
        caller: &Caller,
    ) -> Result<(Action, Self::Work), CommandError> {
        input.draft.check_size()?;
        let work = SaveWork {
            caller: caller.clone(),
            tab: input.tab,
            text: input.draft.stored()?,
            start: input.draft.start(),
            base: input.base,
            after: input.after,
        };
        Ok((changing("Store what was written for a request."), work))
    }

    async fn run(&self, work: SaveWork, _: Context) -> Result<Outcome<SaveOutput>, CommandError> {
        let open = self.0.project(&work.caller)?;
        let (tab, revision) = open
            .storage
            .write(move |project, reader| {
                let revision = project.save_replay_draft(
                    work.tab,
                    &work.text,
                    &work.start,
                    work.base,
                    work.after,
                    work.caller.actor(),
                )?;
                Ok((reader.replay_tab(work.tab)?, revision))
            })
            .await
            .map_err(|error| self.0.failed("the draft cannot be saved", &error))?;
        let output = SaveOutput {
            tab: tab.into(),
            revision,
        };
        Ok(Outcome::new(output, "The draft was saved."))
    }
}

// Checking

/// Input of a check.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CheckInput {
    /// The draft.
    draft: Draft,
}

/// The message as it would be sent.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct FinalMessage {
    /// Its bytes.
    bytes: Bytes,
    /// Places that were filled in or corrected.
    marks: Vec<Mark>,
}

/// Whether the request may be sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SendVerdict {
    /// Nothing refuses it now. The address of a name is only checked when it is really sent.
    Allowed,
    Blocked,
}

/// A host that some server could read from the message.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct NamedOutput {
    /// Where it stands.
    place: String,
    /// The host.
    name: String,
    /// Whether the scope allows it with every path of the message.
    is_allowed: bool,
    /// Why not.
    reason: Option<String>,
}

/// What the gate says about the destination and every host in the message.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct DecisionOutput {
    /// The answer.
    pub(super) verdict: SendVerdict,
    /// Host and port of the connection.
    destination: String,
    /// The reason or rule behind the answer.
    reason: String,
    /// Other hosts in the message.
    hosts: Vec<NamedOutput>,
    /// Requests that would count against the budget, also hidden ones.
    pub(super) requests: usize,
    /// Whether a proxy looks up the name, so that no address can be checked.
    has_reduced_checks: bool,
}

/// What would be sent now.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct CheckedDraft {
    /// The message, or null when a variable has no value.
    message: Option<FinalMessage>,
    /// Corrections that apply.
    fixes: Vec<AppliedFix>,
    /// Names of headers that the program requires and that are added.
    added_headers: Vec<String>,
    /// Variables in the message.
    pub(super) variables: Vec<UsedVariable>,
    /// What the gate says.
    pub(super) decision: DecisionOutput,
}

/// Result of a check.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct CheckOutput {
    /// What would be sent. The request can come from captured traffic.
    check: Untrusted<CheckedDraft>,
}

/// Looks at a draft the way sending does. It opens no connection, looks up no name and counts
/// nothing.
pub(super) async fn check(
    engine: &Engine,
    project: &OpenProject,
    draft: &Draft,
) -> Result<CheckedDraft, CommandError> {
    let built = build(draft, Timestamp::now())?;
    let bytes = built.message.as_ref().map(|message| message.bytes.clone());
    let (decision, added_headers) = decide(engine, project, draft, bytes).await;
    Ok(CheckedDraft {
        message: built.message.map(|message| FinalMessage {
            bytes: message.bytes.as_slice().into(),
            marks: message.marks,
        }),
        fixes: built.fixes,
        added_headers,
        variables: built.variables,
        decision,
    })
}

async fn decide(
    engine: &Engine,
    project: &OpenProject,
    draft: &Draft,
    bytes: Option<Vec<u8>>,
) -> (DecisionOutput, Vec<String>) {
    let mut decision = DecisionOutput {
        verdict: SendVerdict::Blocked,
        destination: format!("{}:{}", draft.target.host, draft.target.port),
        reason: String::new(),
        hosts: Vec::new(),
        requests: 0,
        has_reduced_checks: false,
    };
    let target = match draft.target() {
        Ok(target) => target,
        Err(error) => {
            decision.reason = error.reason.to_string();
            return (decision, Vec::new());
        }
    };
    decision.destination = format!("{}:{}", target.host, target.port);
    let explained = engine
        .controls
        .explain(&Query {
            target,
            path: None,
            kind: TestKind::Manual,
            lookup: false,
        })
        .await;
    decision.has_reduced_checks = explained.reduced_checks;
    // Sending waits for its turn, so a rate that is used up at this moment refuses nothing.
    let refused = explained
        .checks
        .iter()
        .find(|check| check.outcome == Passed::Blocked && check.step != Step::Limits);
    if let Some(check) = refused {
        decision.reason = check.reason.clone().unwrap_or_default();
    } else {
        decision.verdict = SendVerdict::Allowed;
        let rule = explained
            .checks
            .iter()
            .find(|check| check.step == Step::Inclusions)
            .and_then(|check| check.rule.as_deref());
        decision.reason = rule.map_or_else(
            || "The scope allows it.".to_owned(),
            |rule| format!("Rule: {rule}"),
        );
    }
    let Some(bytes) = bytes else {
        return (decision, Vec::new());
    };
    let request = match engine.replay.request(draft, bytes) {
        Ok(request) => request,
        Err(error) => {
            decision.refuse(error.reason.to_string());
            return (decision, Vec::new());
        }
    };
    let sender = sender(project, CancellationToken::new());
    let preview = match engine.replay.client().preview(&request, &sender).await {
        Ok(preview) => preview,
        Err(error) => {
            decision.refuse(error.to_string());
            return (decision, Vec::new());
        }
    };
    decision.requests = preview.requests;
    for host in preview.hosts {
        if let Some(reason) = &host.refusal {
            decision.refuse(format!("{} is not allowed: {reason}", host.target.host));
        }
        if host.place != rawbyte_client::Place::Connection {
            decision.hosts.push(NamedOutput {
                place: host.place.to_string(),
                name: host.target.host.to_string(),
                is_allowed: host.refusal.is_none(),
                reason: host.refusal,
            });
        }
    }
    let added = preview
        .added_headers
        .iter()
        .map(|name| String::from_utf8_lossy(name).into_owned())
        .collect();
    (decision, added)
}

impl DecisionOutput {
    /// The first reason stays, because it is about the destination itself.
    fn refuse(&mut self, reason: String) {
        if self.verdict == SendVerdict::Allowed {
            self.verdict = SendVerdict::Blocked;
            self.reason = reason;
        }
    }
}

pub(crate) struct Check(pub(crate) Arc<Engine>);

impl Command for Check {
    type Input = CheckInput;
    type Work = (Caller, Draft);
    type Output = CheckOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "replay.check",
            "Show what would be sent for a draft, and whether the scope allows it. It sends nothing.",
            PermissionClass::Read,
            Risk::Passive,
        )
        .max_input(MAX_INPUT)
    }

    async fn prepare(
        &self,
        input: &CheckInput,
        caller: &Caller,
    ) -> Result<(Action, Self::Work), CommandError> {
        input.draft.check_size()?;
        Ok((
            reading("Check a request without sending it."),
            (caller.clone(), input.draft.clone()),
        ))
    }

    async fn run(
        &self,
        (caller, draft): Self::Work,
        context: Context,
    ) -> Result<Outcome<CheckOutput>, CommandError> {
        let open = self.0.project(&caller)?;
        // A message can name many hosts and long paths, so this can take a moment.
        let checked = tokio::select! {
            checked = check(&self.0, &open, &draft) => checked?,
            () = context.cancelled() => {
                return Err(CommandError::before_send(
                    ErrorCode::Cancelled,
                    "The check was stopped.",
                ));
            }
        };
        let summary = match checked.decision.verdict {
            SendVerdict::Allowed => "The scope allows the request.",
            SendVerdict::Blocked => "The request would be blocked.",
        };
        let check = Untrusted::new(checked);
        Ok(Outcome::new(CheckOutput { check }, summary))
    }
}

// Variables

/// A variable that can be put into a message.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct KnownVariable {
    /// Name between the braces.
    name: String,
    /// An example. Each send gets a new value.
    example: String,
}

/// Every variable.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct VariablesOutput {
    /// Variables. All of them are generated for each send.
    variables: Vec<KnownVariable>,
}

pub(crate) struct Variables;

impl Command for Variables {
    type Input = NoInput;
    type Work = ();
    type Output = VariablesOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "replay.variables",
            "List the variables that a request can use.",
            PermissionClass::Read,
            Risk::Passive,
        )
    }

    async fn prepare(&self, _: &NoInput, _: &Caller) -> Result<(Action, ()), CommandError> {
        Ok((reading("List the variables for requests."), ()))
    }

    async fn run(&self, (): (), _: Context) -> Result<Outcome<VariablesOutput>, CommandError> {
        let variables: Vec<_> = Generated::at(Timestamp::now())
            .examples()
            .map(|(name, example)| KnownVariable {
                name: name.to_owned(),
                example,
            })
            .collect();
        let summary = format!("Found {} variables.", variables.len());
        Ok(Outcome::new(VariablesOutput { variables }, summary))
    }
}
