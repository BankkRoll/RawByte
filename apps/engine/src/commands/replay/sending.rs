//! Sending one request, or several as a group.
//!
//! SECURITY: the action names each target, so the command layer refuses one that is out of scope or
//! stopped before anything runs. That is the first check and not the only one: the client asks the
//! gate about the final bytes.

use std::time::Duration;

use rawbyte_client::Client;
use rawbyte_core::id::{ReplayTabId, ReplayVersionId};
use rawbyte_store::Reader;

use super::{
    drafts::{DecisionOutput, check},
    prelude::*,
};
use crate::{
    engine::to_the_end,
    record::OpenProject,
    replay::{
        draft::Draft,
        message::VariableState,
        parts::Parts,
        send::{Ending, Work},
    },
};

/// Most requests of one group.
pub(crate) const MAX_GROUP: usize = 100;

/// Longest time for one send with all its redirects, and for a group.
const SEND_TIME: Duration = Duration::from_mins(30);
const GROUP_TIME: Duration = Duration::from_hours(2);

/// Methods that only read by their definition.
const READING: [&[u8]; 3] = [b"GET", b"HEAD", b"OPTIONS"];

/// Describes sending some drafts. It must be the same for the same drafts, so variables stay
/// variables here.
fn action(sentence: Preview, drafts: &[&Draft]) -> Result<Action, CommandError> {
    let mut methods = Vec::new();
    let mut targets = Vec::new();
    let mut requests = 0_u32;
    let mut only_reads = true;
    let mut bodies = Vec::new();
    for draft in drafts {
        let message = draft.message.decode()?;
        let parts = Parts::read(&message, draft.protocol);
        only_reads &= READING.contains(&parts.method);
        let method = String::from_utf8_lossy(parts.method).into_owned();
        if !methods.contains(&method) {
            methods.push(method);
        }
        let target = format!("{}{}", draft.target()?, plain_path(parts.path));
        if !targets.contains(&target) {
            targets.push(target);
        }
        let redirects = draft.redirects;
        let followed = if redirects.follow { redirects.most } else { 0 };
        requests = requests
            .saturating_add(1)
            .saturating_add(u32::from(followed));
        bodies.push(draft.stored()?.into_bytes());
    }
    let effect = if only_reads {
        Effect::SendRead
    } else {
        Effect::SendChange
    };
    let mut action = Action::new(effect, sentence)
        .variant(methods.join(","))
        .requests(requests)
        .risk(Risk::Low);
    for target in targets {
        action = action.target(target);
    }
    for body in bodies {
        action = action.body(body);
    }
    Ok(action)
}

/// The part of a path that is certain before variables get their values. The client checks the
/// whole one.
///
/// SECURITY: an action is written to the activity record, which agents can read. A query often holds
/// a secret that a person typed, so it stays out.
fn plain_path(path: &[u8]) -> String {
    let variable = path.windows(2).position(|pair| pair == b"{{");
    let odd = path
        .iter()
        .position(|byte| !byte.is_ascii_graphic() || matches!(byte, b'\\' | b'#' | b'?'));
    let end = [variable, odd]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(path.len());
    let plain = path.get(..end).unwrap_or_default();
    if plain.starts_with(b"/") {
        String::from_utf8_lossy(plain).into_owned()
    } else {
        "/".to_owned()
    }
}

// One request

/// Input of a send.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SendInput {
    /// The request that gets a new version.
    tab: ReplayTabId,
    /// What to send.
    draft: Draft,
    /// The version that it follows. When that one has a successor, a new branch begins.
    #[serde(default)]
    parent: Option<ReplayVersionId>,
}

/// What became of a send.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct SendOutput {
    /// The new version.
    version: ReplayVersionOutput,
    /// Its branch.
    branch: BranchOutput,
}

fn read_version(
    reader: &Reader,
    id: ReplayVersionId,
) -> Result<SendOutput, rawbyte_store::StoreError> {
    let version = reader.replay_version(id)?;
    let branch = reader.replay_branch(version.branch)?;
    Ok(SendOutput {
        version: ReplayVersionOutput::read(version),
        branch: branch.into(),
    })
}

/// Sends one draft to its end. A caller that stops waiting cancels it, but what left is still
/// stored.
async fn send(work: Work) -> Result<SendOutput, CommandError> {
    let (engine, project) = (Arc::clone(&work.engine), Arc::clone(&work.project));
    let id = to_the_end(work.run()).await?;
    project
        .storage
        .read(move |reader| read_version(reader, id))
        .await
        .map_err(|error| engine.failed("the version cannot be read", &error))
}

pub(crate) struct Send(pub(crate) Arc<Engine>);

impl Command for Send {
    type Input = SendInput;
    type Work = (Caller, ReplayTabId, Draft, Option<ReplayVersionId>);
    type Output = SendOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "replay.send",
            "Send one request, and its redirects when they are followed, and keep every answer.",
            PermissionClass::Send,
            Risk::Low,
        )
        .max_input(MAX_INPUT)
        .timeout(SEND_TIME)
    }

    async fn prepare(
        &self,
        input: &SendInput,
        caller: &Caller,
    ) -> Result<(Action, Self::Work), CommandError> {
        input.draft.check_size()?;
        let sentence = Preview::new("Send one request from Replay.");
        let action = action(sentence, &[&input.draft])?;
        let work = (caller.clone(), input.tab, input.draft.clone(), input.parent);
        Ok((action, work))
    }

    async fn run(
        &self,
        (caller, tab, draft, parent): Self::Work,
        context: Context,
    ) -> Result<Outcome<SendOutput>, CommandError> {
        let output = send(Work {
            engine: Arc::clone(&self.0),
            project: self.0.project(&caller)?,
            actor: caller.actor().clone(),
            client: self.0.replay.client().clone(),
            is_one_connection: false,
            tab,
            parent,
            draft,
            cancel: context.cancel_token(),
        })
        .await?;
        let summary = match output.version.outcome {
            Ending::Answered => "The request was answered.",
            Ending::Failed => "The request failed.",
            Ending::Cancelled => "The request was cancelled.",
        };
        let id = output.version.id;
        Ok(Outcome::new(output, summary).object(id))
    }
}

// A group

/// Which stored drafts to send, and how.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct GroupPlan {
    /// Requests in order, at most 100.
    tabs: Vec<ReplayTabId>,
    /// How they follow each other.
    order: GroupOrder,
}

/// A stored draft of a group.
#[derive(Clone)]
pub(crate) struct Item {
    tab: ReplayTabId,
    draft: Draft,
    base: Option<ReplayVersionId>,
}

/// Reads the stored drafts of a plan.
async fn items(
    engine: &Engine,
    project: &OpenProject,
    plan: &GroupPlan,
) -> Result<Vec<Item>, CommandError> {
    if plan.tabs.is_empty() || plan.tabs.len() > MAX_GROUP {
        return Err(invalid(format!(
            "A group send has 1 to {MAX_GROUP} requests."
        )));
    }
    let tabs = plan.tabs.clone();
    let stored = project
        .storage
        .read(move |reader| {
            tabs.into_iter()
                .map(|tab| Ok((tab, reader.replay_draft(tab)?)))
                .collect::<Result<Vec<_>, rawbyte_store::StoreError>>()
        })
        .await
        .map_err(|error| engine.failed("the requests cannot be read", &error))?;
    let items = stored
        .into_iter()
        .map(|(tab, stored)| {
            Ok(Item {
                tab,
                draft: Draft::read(&stored.draft)?,
                base: stored.base,
            })
        })
        .collect::<Result<Vec<_>, CommandError>>()?;
    let way = |item: &Item| {
        let draft = &item.draft;
        (
            draft.target.clone(),
            draft.server_name.clone(),
            draft.protocol,
        )
    };
    if plan.order == GroupOrder::OneConnection
        && let Some(first) = items.first()
        && items.iter().any(|item| way(item) != way(first))
    {
        return Err(invalid(
            "One connection carries only requests with the same host, port, TLS name and protocol.",
        ));
    }
    Ok(items)
}

/// What one request of a group would do.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct ItemCheck {
    /// The request.
    tab: ReplayTabId,
    /// What the gate says.
    decision: DecisionOutput,
    /// Variables without a value.
    missing: Vec<String>,
    /// Requests of this item without redirects.
    requests: usize,
}

/// What a group send would do.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct GroupCheckOutput {
    /// One entry for each request, in order.
    items: Untrusted<Vec<ItemCheck>>,
    /// Requests without redirects.
    requests: usize,
    /// Requests when every redirect that may be followed is followed.
    most_requests: usize,
}

pub(crate) struct CheckGroup(pub(crate) Arc<Engine>);

impl Command for CheckGroup {
    type Input = GroupPlan;
    type Work = (Caller, Vec<Item>);
    type Output = GroupCheckOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "replay.group_check",
            "Count what a group send would do, and show what the scope says. It sends nothing.",
            PermissionClass::Read,
            Risk::Passive,
        )
    }

    async fn prepare(
        &self,
        input: &GroupPlan,
        caller: &Caller,
    ) -> Result<(Action, Self::Work), CommandError> {
        let open = self.0.project(caller)?;
        let items = items(&self.0, &open, input).await?;
        Ok((
            reading("Check a group of requests without sending it."),
            (caller.clone(), items),
        ))
    }

    async fn run(
        &self,
        (caller, items): Self::Work,
        context: Context,
    ) -> Result<Outcome<GroupCheckOutput>, CommandError> {
        let open = self.0.project(&caller)?;
        let mut checks = Vec::new();
        let (mut requests, mut redirects) = (0_usize, 0_usize);
        for item in items {
            if context.is_cancelled() {
                return Err(CommandError::before_send(
                    ErrorCode::Cancelled,
                    "The check was stopped.",
                ));
            }
            let checked = check(&self.0, &open, &item.draft).await?;
            let missing = checked
                .variables
                .into_iter()
                .filter(|variable| variable.state != VariableState::Ready)
                .map(|variable| variable.text)
                .collect();
            let own = checked.decision.requests;
            requests = requests.saturating_add(own);
            if item.draft.redirects.follow {
                redirects = redirects.saturating_add(usize::from(item.draft.redirects.most));
            }
            checks.push(ItemCheck {
                tab: item.tab,
                decision: checked.decision,
                missing,
                requests: own,
            });
        }
        let summary = format!("The group would send {requests} requests.");
        let output = GroupCheckOutput {
            items: Untrusted::new(checks),
            requests,
            most_requests: requests.saturating_add(redirects),
        };
        Ok(Outcome::new(output, summary))
    }
}

/// The result of one request of a group.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct ItemResult {
    /// The request.
    tab: ReplayTabId,
    /// Its new version, or null when it was not sent.
    version: Option<ReplayVersionOutput>,
    /// Why it was not sent.
    refused: Option<String>,
}

/// Results of a group send.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct GroupSendOutput {
    /// One entry for each request, in the order of the plan.
    results: Vec<ItemResult>,
}

pub(crate) struct SendGroup(pub(crate) Arc<Engine>);

impl SendGroup {
    fn work(
        &self,
        item: Item,
        client: &Client,
        one: bool,
        context: &Context,
    ) -> Result<Work, CommandError> {
        Ok(Work {
            engine: Arc::clone(&self.0),
            project: self.0.project(context.caller())?,
            actor: context.caller().actor().clone(),
            client: client.clone(),
            is_one_connection: one,
            tab: item.tab,
            parent: item.base,
            draft: item.draft,
            cancel: context.cancel_token(),
        })
    }
}

fn result_of(tab: ReplayTabId, result: Result<SendOutput, CommandError>) -> ItemResult {
    match result {
        Ok(sent) => ItemResult {
            tab,
            version: Some(sent.version),
            refused: None,
        },
        Err(error) => ItemResult {
            tab,
            version: None,
            refused: Some(error.reason.to_string()),
        },
    }
}

impl Command for SendGroup {
    type Input = GroupPlan;
    type Work = (Vec<Item>, GroupOrder);
    type Output = GroupSendOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "replay.group_send",
            "Send the stored drafts of several requests, and keep every answer.",
            PermissionClass::Send,
            Risk::Low,
        )
        .timeout(GROUP_TIME)
    }

    async fn prepare(
        &self,
        input: &GroupPlan,
        caller: &Caller,
    ) -> Result<(Action, Self::Work), CommandError> {
        let open = self.0.project(caller)?;
        let items = items(&self.0, &open, input).await?;
        let number = count(items.len());
        let sentence = Preview::with_numbers("Send {} requests from Replay.", &[number]);
        let drafts: Vec<_> = items.iter().map(|item| &item.draft).collect();
        let action = action(sentence, &drafts)?;
        Ok((action, (items, input.order)))
    }

    async fn run(
        &self,
        (items, order): Self::Work,
        context: Context,
    ) -> Result<Outcome<GroupSendOutput>, CommandError> {
        let total = count(items.len());
        let mut results = Vec::new();
        if order == GroupOrder::Parallel {
            let client = self.0.replay.client();
            let mut running = Vec::new();
            for item in items {
                let tab = item.tab;
                let work = self.work(item, client, false, &context)?;
                running.push((tab, tokio::spawn(send(work))));
            }
            for (tab, task) in running {
                let result = task.await.unwrap_or_else(|_| {
                    Err(CommandError::before_send(
                        ErrorCode::Internal,
                        "The engine failed.",
                    ))
                });
                results.push(result_of(tab, result));
                context.progress("sending", count(results.len()), Some(total));
            }
        } else {
            let is_one = order == GroupOrder::OneConnection;
            let client = if is_one {
                // Nobody else can take or add a connection here.
                self.0.replay.own_client()
            } else {
                self.0.replay.client().clone()
            };
            for item in items {
                let tab = item.tab;
                let result = if context.is_cancelled() {
                    Err(CommandError::before_send(
                        ErrorCode::Cancelled,
                        "The group was cancelled before this request.",
                    ))
                } else {
                    send(self.work(item, &client, is_one, &context)?).await
                };
                results.push(result_of(tab, result));
                context.progress("sending", count(results.len()), Some(total));
            }
        }
        let sent = results.iter().filter(|one| one.version.is_some()).count();
        let summary = format!("Sent {sent} of {total} requests.");
        Ok(Outcome::new(GroupSendOutput { results }, summary))
    }
}
