//! Confirmations that only a person can answer.
//!
//! An approval belongs to one caller and one [`ActionHash`]. No answer means no: a closed prompt, a
//! timeout, a dropped call and a restart all end the question without permission.
//!
//! Calls of one caller for the same action share one confirmation. "Allow once" still allows only
//! one of them, and the others ask again. A refusal counts for all of them.

use std::{
    collections::HashMap,
    fmt,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use rawbyte_core::{
    Actor, CommandError, ErrorCode, Risk, Timestamp,
    id::{ApprovalId, IdentityId, ProjectId, RunId},
};
use serde::{Deserialize, Serialize};
use tokio::{
    sync::watch,
    time::{Instant, timeout_at},
};

use crate::{
    Caller, Redacted,
    decision::Situation,
    difference::{Caution, PERMISSION_STATEMENT},
    events::{Event, Events},
    fingerprint::ActionHash,
    grant::deadline,
    lock,
    pace::Pace,
    rule::{Draft, OfferedRule, PROJECT_LIFETIME, Reach, Rules},
};

mod asked;
mod commands;

pub use asked::{Asked, Change, Fact, Fingerprint, MAX_QUESTION, MAX_VALUE, MAX_VALUES, Question};
pub use commands::{WaitForPerson, WaitInput, WaitOutput, WaitState};

/// Open confirmations allowed per caller, over all of its runs. More would only train a person to click without reading.
pub const MAX_OPEN: usize = 8;

/// How long a yes stays valid when the action does not follow. The person decided about this moment.
pub const ANSWER_LIFETIME: Duration = Duration::from_mins(2);

/// Longest message that goes with a refusal, in characters.
pub const MAX_MESSAGE: usize = 2000;

/// What a person decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    /// Allow this action one time.
    Once,
    /// Allow all of this kind until the run ends, as [`OfferedRule::for_run`] says.
    ThisRun,
    /// Allow all of this kind in the project until this time, as [`OfferedRule::until_date`] says.
    ProjectUntil(Timestamp),
    /// Refuse.
    Deny,
}

/// A person's answer.
#[derive(Clone, PartialEq, Eq)]
pub struct Answer {
    choice: Choice,
    message: Option<String>,
    fingerprint: Option<Fingerprint>,
}

impl Answer {
    /// An answer. Every one except a refusal also needs [`Answer::to`].
    pub const fn new(choice: Choice) -> Self {
        Self {
            choice,
            message: None,
            fingerprint: None,
        }
    }

    /// Adds a message to the caller. Only a refusal can have one.
    #[must_use]
    pub fn message(mut self, text: impl Into<String>) -> Self {
        self.message = Some(text.into());
        self
    }

    /// Says which question was answered, with the fingerprint from [`Approvals::question`].
    #[must_use]
    pub const fn to(mut self, fingerprint: Fingerprint) -> Self {
        self.fingerprint = Some(fingerprint);
        self
    }
}

impl fmt::Debug for Answer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Answer")
            .field("choice", &self.choice)
            .field("has_message", &self.message.is_some())
            .finish_non_exhaustive()
    }
}

impl From<Choice> for Answer {
    fn from(choice: Choice) -> Self {
        Self::new(choice)
    }
}

/// One value shown below the question, as plain text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ShownDetail {
    /// Fixed label from the command.
    pub label: &'static str,
    /// Value that a target or agent may control.
    pub untrusted_content: Redacted,
    /// Characters that are left out in the middle of a long value.
    pub not_shown: usize,
}

/// One value before and after a change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ShownDifference {
    /// Fixed label from the command.
    pub label: &'static str,
    /// Value now. `None` when it is added. An agent or target may have written it.
    pub before: Option<Redacted>,
    /// Value afterwards. `None` when it is removed. An agent or target may have written it.
    pub after: Option<Redacted>,
    /// What a new scope rule would open, in words of the engine.
    pub meaning: Option<Redacted>,
}

/// A caution with its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct ShownCaution {
    /// Stable name.
    pub kind: Caution,
    /// Fixed sentence.
    pub text: &'static str,
}

/// One action in plain language. Secrets are replaced by their labels.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Description {
    /// Command name.
    pub command: &'static str,
    /// Stable name of what the action does, such as `send_read`.
    pub effect: &'static str,
    /// The command's own description of this action. It holds no text of an agent or target.
    pub sentence: Redacted,
    /// Note that the action cannot be reversed.
    pub undo_note: Option<String>,
    /// What would change.
    pub differences: Vec<ShownDifference>,
    /// What to notice first.
    pub cautions: Vec<ShownCaution>,
    /// Statement that the person makes by allowing it.
    pub statement: Option<&'static str>,
    /// Values that a target or agent may control.
    pub details: Vec<ShownDetail>,
    /// First exact targets.
    pub targets: Vec<Redacted>,
    /// Number of all targets.
    pub target_count: usize,
    /// Identity whose session is used.
    pub identity: Option<IdentityId>,
    /// Exact type of the secret that would be revealed.
    pub secret_kind: Option<&'static str>,
    /// Number of requests.
    pub requests: u32,
    /// Risk of the action.
    pub risk: Risk,
    /// It only reduces what is allowed.
    pub tightens: bool,
}

/// What a person sees when asked.
#[derive(Clone, Debug, Serialize)]
pub struct ApprovalRequest {
    /// Identifies the question.
    pub id: ApprovalId,
    /// Project it belongs to.
    pub project: ProjectId,
    /// Who wants to act.
    pub actor: Actor,
    /// Run the action belongs to.
    pub run: Option<RunId>,
    /// The action.
    pub action: Description,
    /// Why the table asks.
    pub reasons: Vec<Situation>,
    /// What "allow all of this kind" would allow. `None` when only one time is possible.
    pub rule: Option<OfferedRule>,
    /// Calls that wait for this answer.
    pub waiting: usize,
    /// The person already allowed an earlier version, but it changed in the meantime.
    pub renewed: bool,
    /// When it was asked.
    pub asked: Timestamp,
    /// When it ends without an answer.
    pub ends: Timestamp,
}

/// Everything that a new confirmation is made of.
pub(crate) struct Opening {
    pub(crate) request: ApprovalRequest,
    pub(crate) caller: Caller,
    pub(crate) hash: ActionHash,
    pub(crate) draft: Option<Draft>,
    pub(crate) lifetime: Duration,
}

struct Slot {
    /// Shared, so that nothing large is copied or described while all slots are locked.
    request: Arc<ApprovalRequest>,
    caller: Caller,
    hash: ActionHash,
    draft: Option<Draft>,
    ends: Instant,
    lifetime: Duration,
    answer: watch::Sender<Option<Answer>>,
    /// Calls that wait at the moment.
    waiters: usize,
    /// A later call will name this confirmation, so it stays without a waiting call.
    kept: bool,
}

impl Slot {
    fn is_live(&self) -> bool {
        self.ends > Instant::now()
    }

    fn is_open(&self) -> bool {
        self.is_live() && self.answer.borrow().is_none()
    }

    fn is_allowed(&self) -> bool {
        let answer = self.answer.borrow();
        answer
            .as_ref()
            .is_some_and(|answer| answer.choice != Choice::Deny)
    }
}

/// How using an answer ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Redeemed {
    /// Allowed one time.
    Once,
    /// Allowed with a new rule, in these words.
    Rule(String),
    /// Refused, with the person's message.
    Refused(Option<String>),
    /// The action is no longer the one that was asked about.
    Changed,
    /// Nobody answered yet.
    Waiting,
    /// The approval was used, has expired, never existed or belongs to somebody else.
    Gone,
}

/// A caller that may not ask at the moment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Paused {
    /// The caller.
    pub actor: Actor,
    /// Since when.
    pub since: Timestamp,
}

/// Every open confirmation.
#[derive(Default)]
pub struct Approvals {
    slots: Mutex<HashMap<ApprovalId, Slot>>,
    pace: Pace,
    events: Events,
    /// Nobody can answer, because the app is not connected.
    unattended: AtomicBool,
    /// Makes fingerprints. A page sees them, and without a key somebody could try out short secrets
    /// until one fits. It exists only in this process.
    key: OnceLock<[u8; 32]>,
}

pub(crate) fn gone() -> CommandError {
    CommandError::before_send(
        ErrorCode::ApprovalInvalid,
        "The approval was used, has expired or never existed.",
    )
    .with_next("Ask again for the action you want now.")
}

pub(crate) fn unanswered() -> CommandError {
    CommandError::before_send(
        ErrorCode::ApprovalInvalid,
        "Nobody answered in time, so the action did not happen.",
    )
    .with_next("Go on with other work, or ask again when the person is back.")
}

pub(crate) fn waiting() -> CommandError {
    CommandError::before_send(
        ErrorCode::ApprovalRequired,
        "A person has not answered yet.",
    )
    .with_next("Wait, then repeat the call with the same approval.")
}

pub(crate) fn denied(message: Option<&str>) -> CommandError {
    let error = match message {
        None => CommandError::before_send(
            ErrorCode::ApprovalInvalid,
            "A person did not allow this action.",
        ),
        Some(message) => CommandError::before_send(
            ErrorCode::ApprovalInvalid,
            format!("A person did not allow this action and wrote: {message}"),
        ),
    };
    error.with_next("Do not repeat it. Choose another approach or ask for guidance.")
}

pub(crate) fn changed() -> CommandError {
    CommandError::before_send(
        ErrorCode::ApprovalInvalid,
        "The action changed after it was approved.",
    )
    .with_next("Ask again for the action you want now.")
}

pub(crate) fn unattended() -> CommandError {
    CommandError::before_send(
        ErrorCode::ApprovalRequired,
        "A person must decide, but Rawbyte is not open.",
    )
    .with_next("Ask the person to open Rawbyte, then repeat the call.")
}

pub(crate) fn person_only() -> CommandError {
    CommandError::before_send(ErrorCode::PermissionDenied, "Only a person can answer.")
}

impl Approvals {
    pub(crate) fn with_events(events: Events) -> Self {
        Self {
            events,
            ..Self::default()
        }
    }

    /// Open confirmations in a project, oldest first.
    pub fn open(&self, project: ProjectId) -> Vec<ApprovalRequest> {
        let open: Vec<_> = lock(&self.slots)
            .values()
            .filter(|slot| slot.request.project == project && slot.is_open())
            .map(|slot| (Arc::clone(&slot.request), slot.waiters.max(1)))
            .collect();
        let mut open: Vec<_> = open
            .into_iter()
            .map(|(request, waiting)| ApprovalRequest {
                waiting,
                ..ApprovalRequest::clone(&request)
            })
            .collect();
        open.sort_unstable_by_key(|request| request.id);
        open
    }

    /// Records a person's answer.
    ///
    /// SECURITY: this is the only way to allow something. The engine must pass the actor of the
    /// connection that the answer arrived on.
    pub fn answer(
        &self,
        by: &Actor,
        id: ApprovalId,
        answer: impl Into<Answer>,
    ) -> Result<(), CommandError> {
        if !by.is_person() {
            return Err(person_only());
        }
        let mut answer = answer.into();
        let (request, hash) = {
            let mut slots = lock(&self.slots);
            let slot = unanswered_slot(&mut slots, id)?;
            (Arc::clone(&slot.request), slot.hash)
        };
        check(&mut answer, &request)?;
        if answer.choice != Choice::Deny {
            let given = answer.fingerprint.ok_or_else(|| {
                CommandError::before_send(
                    ErrorCode::ApprovalRequired,
                    "The answer does not say which question it belongs to.",
                )
            })?;
            let shown = request.question(answer.choice)?;
            if given != self.fingerprint(id, hash, answer.choice, &shown)? {
                return Err(CommandError::before_send(
                    ErrorCode::Conflict,
                    "The answer belongs to another question or choice.",
                ));
            }
        }
        let mut slots = lock(&self.slots);
        let slot = unanswered_slot(&mut slots, id)?;
        if answer.choice == Choice::Deny {
            slot.ends = deadline(slot.lifetime);
            self.pace.declined(&slot.caller, Some(slot.hash));
        } else {
            slot.ends = deadline(slot.lifetime.min(ANSWER_LIFETIME));
        }
        let project = slot.request.project;
        slot.answer.send_replace(Some(answer));
        drop(slots);
        self.events.send(Event::Approvals(project));
        Ok(())
    }

    /// What the person reads before one answer to an open confirmation, and the fingerprint that
    /// [`Answer::to`] needs for it.
    ///
    /// The choices "all of this kind" exist only where [`ApprovalRequest::rule`] offers them.
    pub fn question(&self, id: ApprovalId, choice: Choice) -> Result<Asked, CommandError> {
        let (request, hash) = lock(&self.slots)
            .get(&id)
            .filter(|slot| slot.is_open())
            .map(|slot| (Arc::clone(&slot.request), slot.hash))
            .ok_or_else(gone)?;
        let question = request.question(choice)?;
        let fingerprint = self.fingerprint(id, hash, choice, &question)?;
        Ok(Asked {
            question,
            fingerprint,
        })
    }

    fn fingerprint(
        &self,
        id: ApprovalId,
        hash: ActionHash,
        choice: Choice,
        question: &Question,
    ) -> Result<Fingerprint, CommandError> {
        let key = if let Some(key) = self.key.get() {
            key
        } else {
            let mut random = [0; 32];
            getrandom::fill(&mut random).map_err(|_| {
                CommandError::before_send(ErrorCode::Internal, "The system gave no random values.")
            })?;
            self.key.get_or_init(|| random)
        };
        Fingerprint::new(key, id, hash, choice, question)
    }

    /// Ends a question whose prompt was closed. It counts as a refusal.
    pub fn close(&self, id: ApprovalId) {
        for (caller, hash) in self.deny_where(|slot| slot.request.id == id) {
            self.pace.declined(&caller, Some(hash));
        }
    }

    /// Ends every question, for example when a person stops everything. It is no refusal that
    /// counts against a caller.
    pub fn close_all(&self) {
        self.deny_where(|_| true);
    }

    /// Takes back every yes that no action has used yet. Call it when a person stops all target
    /// traffic, so that nothing starts from an old answer later.
    pub fn forget_answers(&self) {
        self.remove_where(Slot::is_allowed);
    }

    /// Ends every question and unused answer of a run.
    pub fn end_run(&self, run: RunId) {
        self.pace.end_run(run);
        self.remove_where(|slot| slot.caller.run() == Some(run));
    }

    /// Ends every question and unused answer in a project.
    pub fn close_project(&self, project: ProjectId) {
        self.pace.close_project(project);
        self.remove_where(|slot| slot.request.project == project);
    }

    /// Callers that may not ask, because a person refused several times in a short time.
    pub fn paused(&self, project: ProjectId) -> Vec<Paused> {
        self.pace
            .paused(project)
            .into_iter()
            .map(|(actor, since)| Paused { actor, since })
            .collect()
    }

    /// Lets a caller ask again. Only a person can do this.
    pub fn resume(
        &self,
        by: &Actor,
        project: ProjectId,
        actor: &Actor,
    ) -> Result<(), CommandError> {
        if !by.is_person() {
            return Err(person_only());
        }
        if !self.pace.resume(project, actor) {
            return Err(CommandError::before_send(
                ErrorCode::NotFound,
                "This caller is not paused.",
            ));
        }
        self.events.send(Event::Approvals(project));
        Ok(())
    }

    /// Says whether an app is connected that can show a confirmation. Without one, a call that
    /// needs a person fails at once instead of waiting for nobody.
    pub(crate) fn set_attended(&self, attended: bool) {
        self.unattended.store(!attended, Ordering::SeqCst);
        if !attended {
            self.close_all();
            self.forget_answers();
        }
    }

    fn remove_where(&self, matches: impl Fn(&Slot) -> bool) {
        let mut projects = Vec::new();
        lock(&self.slots).retain(|_, slot| {
            let remove = matches(slot);
            if remove && !projects.contains(&slot.request.project) {
                projects.push(slot.request.project);
            }
            !remove
        });
        for project in projects {
            self.events.send(Event::Approvals(project));
        }
    }

    /// Refuses open questions and returns whose they were.
    fn deny_where(&self, matches: impl Fn(&Slot) -> bool) -> Vec<(Caller, ActionHash)> {
        let mut denied = Vec::new();
        for slot in lock(&self.slots).values().filter(|slot| matches(slot)) {
            let closed = slot.answer.send_if_modified(|answer| {
                let open = answer.is_none();
                if open {
                    *answer = Some(Choice::Deny.into());
                }
                open
            });
            if closed {
                denied.push((slot.caller.clone(), slot.hash));
                self.events.send(Event::Approvals(slot.request.project));
            }
        }
        denied
    }

    /// Asks a question, or joins the open one for the same action. The returned ticket ends it
    /// when the last one is dropped.
    pub(crate) fn ask(self: &Arc<Self>, opening: Opening) -> Result<Ticket, CommandError> {
        if self.unattended.load(Ordering::SeqCst) {
            return Err(unattended());
        }
        let Opening {
            request,
            caller,
            hash,
            draft,
            lifetime,
        } = opening;
        let mut slots = lock(&self.slots);
        slots.retain(|_, slot| slot.is_live());
        let same = slots
            .values_mut()
            .find(|slot| slot.hash == hash && slot.caller == caller && slot.is_open());
        if let Some(slot) = same {
            slot.waiters = slot.waiters.saturating_add(1);
            return Ok(self.ticket(slot));
        }
        // A client could otherwise open a new run for every further question.
        let of_actor = |slot: &&Slot| {
            slot.request.project == request.project && slot.caller.actor() == caller.actor()
        };
        if slots.values().filter(of_actor).count() >= MAX_OPEN {
            return Err(CommandError::before_send(
                ErrorCode::LimitReached,
                "Too many actions already wait for a person.",
            )
            .with_next("Wait for the open approvals."));
        }
        self.pace.admit(&caller, Some(hash))?;
        let (id, project) = (request.id, request.project);
        let slot = Slot {
            request: Arc::new(request),
            caller,
            hash,
            draft,
            ends: deadline(lifetime),
            lifetime,
            answer: watch::channel(None).0,
            waiters: 1,
            kept: false,
        };
        let ticket = self.ticket(&slot);
        slots.insert(id, slot);
        drop(slots);
        self.events.send(Event::Approvals(project));
        Ok(ticket)
    }

    fn ticket(self: &Arc<Self>, slot: &Slot) -> Ticket {
        Ticket {
            approvals: Arc::clone(self),
            id: slot.request.id,
            project: slot.request.project,
            answered: slot.answer.subscribe(),
            ends: slot.ends,
        }
    }

    /// Finds a live confirmation for the same action, so repeating a call neither asks twice nor
    /// misses the answer.
    pub(crate) fn find(&self, caller: &Caller, hash: ActionHash) -> Option<ApprovalId> {
        lock(&self.slots)
            .values()
            .find(|slot| slot.hash == hash && &slot.caller == caller && slot.is_live())
            .map(|slot| slot.request.id)
    }

    /// Uses an answer. It works once: the question is removed under the same lock that reads it.
    ///
    /// Another caller gets the same result as for a missing question and cannot use it up. A rule
    /// is also stored under this lock, so ending the run at the same moment removes it.
    pub(crate) fn redeem(
        &self,
        id: ApprovalId,
        caller: &Caller,
        hash: ActionHash,
        rules: &Rules,
    ) -> Result<Redeemed, CommandError> {
        let mut slots = lock(&self.slots);
        let Some(slot) = slots.get_mut(&id).filter(|slot| &slot.caller == caller) else {
            return Ok(Redeemed::Gone);
        };
        if !slot.is_live() {
            slots.remove(&id);
            return Ok(Redeemed::Gone);
        }
        let answer = slot.answer.borrow().clone();
        if let Some(Answer {
            choice: Choice::Deny,
            message,
            ..
        }) = answer
        {
            // Other calls that wait for the same answer still have to read it.
            if slot.waiters == 0 {
                slots.remove(&id);
            }
            return Ok(Redeemed::Refused(message));
        }
        if slot.hash != hash {
            slots.remove(&id);
            return Ok(Redeemed::Changed);
        }
        let Some(answer) = answer else {
            return Ok(Redeemed::Waiting);
        };
        let draft = slot.draft.take();
        slots.remove(&id);
        let reach = match answer.choice {
            Choice::Once => return Ok(Redeemed::Once),
            Choice::Deny => return Ok(Redeemed::Refused(None)),
            Choice::ThisRun => caller.run().map(Reach::Run),
            Choice::ProjectUntil(until) => Some(Reach::Until(until)),
        };
        match (draft, reach) {
            (Some(draft), Some(reach)) => rules.add(id, caller, draft, reach).map(Redeemed::Rule),
            _ => Ok(Redeemed::Gone),
        }
    }

    /// Waits until a caller's confirmation has an answer, at most for `limit`.
    pub(crate) async fn state(
        &self,
        caller: &Caller,
        id: ApprovalId,
        limit: Duration,
    ) -> WaitState {
        let watching = lock(&self.slots)
            .get(&id)
            .filter(|slot| &slot.caller == caller && slot.is_live())
            .map(|slot| (slot.answer.subscribe(), slot.ends));
        let Some((mut answer, ends)) = watching else {
            return WaitState::Ended;
        };
        let until = deadline(limit).min(ends);
        match timeout_at(until, answer.wait_for(Option::is_some)).await {
            Err(_) if ends <= Instant::now() => WaitState::Ended,
            Err(_) => WaitState::Waiting,
            Ok(Err(_)) => WaitState::Ended,
            Ok(Ok(answer)) => match answer.as_ref().map(|answer| answer.choice) {
                Some(Choice::Deny) => WaitState::Refused,
                Some(_) => WaitState::Allowed,
                None => WaitState::Waiting,
            },
        }
    }
}

fn unanswered_slot(
    slots: &mut HashMap<ApprovalId, Slot>,
    id: ApprovalId,
) -> Result<&mut Slot, CommandError> {
    let slot = slots
        .get_mut(&id)
        .filter(|slot| slot.is_live())
        .ok_or_else(gone)?;
    if slot.answer.borrow().is_some() {
        return Err(CommandError::before_send(
            ErrorCode::Conflict,
            "This approval was already answered.",
        ));
    }
    Ok(slot)
}

/// Refuses an answer that the confirmation does not offer.
fn check(answer: &mut Answer, request: &ApprovalRequest) -> Result<(), CommandError> {
    let invalid = |reason: &'static str| CommandError::before_send(ErrorCode::InvalidInput, reason);
    if let Some(message) = &mut answer.message {
        if answer.choice != Choice::Deny {
            return Err(invalid("Only a refusal can have a message."));
        }
        if message.chars().count() > MAX_MESSAGE {
            return Err(invalid("The message is too long."));
        }
        if message.trim().is_empty() {
            answer.message = None;
        }
    }
    request.offers(answer.choice)
}

impl ApprovalRequest {
    /// Refuses a choice that does not exist here.
    fn offers(&self, choice: Choice) -> Result<(), CommandError> {
        let invalid = |reason| CommandError::before_send(ErrorCode::InvalidInput, reason);
        let rule = self.rule.as_ref();
        match choice {
            Choice::Deny | Choice::Once => Ok(()),
            Choice::ThisRun if rule.is_some_and(|rule| rule.for_run.is_some()) => Ok(()),
            Choice::ProjectUntil(until) if rule.is_some_and(|rule| rule.until_date.is_some()) => {
                let now = Timestamp::now();
                if until <= now || until > now.saturating_add(PROJECT_LIFETIME) {
                    return Err(invalid("Choose a time within the next 30 days."));
                }
                Ok(())
            }
            Choice::ThisRun | Choice::ProjectUntil(_) => {
                Err(invalid("This action cannot be allowed in this way."))
            }
        }
    }
}

/// A call that waits for a question.
pub(crate) struct Ticket {
    approvals: Arc<Approvals>,
    id: ApprovalId,
    project: ProjectId,
    answered: watch::Receiver<Option<Answer>>,
    ends: Instant,
}

impl Ticket {
    pub(crate) const fn id(&self) -> ApprovalId {
        self.id
    }

    /// Leaves the question open after this call ends, for a later call that names it.
    pub(crate) fn keep(self) -> ApprovalId {
        if let Some(slot) = lock(&self.approvals.slots).get_mut(&self.id) {
            slot.kept = true;
        }
        self.id
    }

    /// Waits until there is an answer, or no answer can come any more. Returns whether a person
    /// answered.
    pub(crate) async fn answered(&mut self) -> bool {
        let answer = self.answered.wait_for(Option::is_some);
        matches!(timeout_at(self.ends, answer).await, Ok(Ok(_)))
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        let mut slots = lock(&self.approvals.slots);
        let Some(slot) = slots.get_mut(&self.id) else {
            return;
        };
        slot.waiters = slot.waiters.saturating_sub(1);
        if slot.waiters == 0 && !slot.kept {
            slots.remove(&self.id);
            drop(slots);
            self.approvals.events.send(Event::Approvals(self.project));
        }
    }
}

impl fmt::Debug for Approvals {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Approvals")
    }
}

/// The fixed statement of an action that opens something new.
pub(crate) const fn statement(states_permission: bool) -> Option<&'static str> {
    if states_permission {
        Some(PERMISSION_STATEMENT)
    } else {
        None
    }
}

#[cfg(test)]
mod tests;
