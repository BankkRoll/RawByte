//! Questions that only a person can answer.
//!
//! An approval belongs to one caller and one [`ActionHash`]. No answer means no: a closed prompt, a
//! timeout, a dropped call and a restart all end the question without permission.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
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
    fingerprint::ActionHash,
    grant::{Grants, deadline},
    lock,
};

/// Open questions allowed per caller. More would only train a person to click without reading.
const MAX_OPEN: usize = 32;

/// A person's answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    /// Allow this action one time.
    Once,
    /// Allow this exact action until the run ends.
    ThisRun,
    /// Refuse.
    Deny,
}

/// One value shown below the question, as plain text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ShownDetail {
    /// Fixed label from the command.
    pub label: &'static str,
    /// Value that a target or agent may control.
    pub untrusted_content: Redacted,
}

/// One action in plain language. Secrets are replaced by their labels.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Description {
    /// Command name.
    pub command: &'static str,
    /// The command's own description of this action.
    pub sentence: Redacted,
    /// Note that the action cannot be reversed.
    pub undo_note: Option<String>,
    /// Values that a target or agent may control.
    pub details: Vec<ShownDetail>,
    /// Exact targets.
    pub targets: Vec<Redacted>,
    /// Identity whose session is used.
    pub identity: Option<IdentityId>,
    /// Exact type of the secret that would be revealed.
    pub secret_kind: Option<&'static str>,
    /// Number of requests.
    pub requests: u32,
    /// Risk of the action.
    pub risk: Risk,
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
    /// Whether [`Choice::ThisRun`] is possible.
    pub offers_run: bool,
    /// When it was asked.
    pub asked: Timestamp,
}

struct Slot {
    request: ApprovalRequest,
    caller: Caller,
    hash: ActionHash,
    ends: Instant,
    lifetime: Duration,
    answer: watch::Sender<Option<Choice>>,
}

/// Every open question.
#[derive(Default)]
pub struct Approvals(Mutex<HashMap<ApprovalId, Slot>>);

fn gone() -> CommandError {
    CommandError::before_send(
        ErrorCode::ApprovalInvalid,
        "The approval was used, has expired or never existed.",
    )
    .with_next("Ask again for the action you want now.")
}

pub(crate) fn denied() -> CommandError {
    CommandError::before_send(
        ErrorCode::ApprovalInvalid,
        "A person did not allow this action.",
    )
    .with_next("Do not repeat it. Choose another approach or ask for guidance.")
}

pub(crate) fn changed() -> CommandError {
    CommandError::before_send(
        ErrorCode::ApprovalInvalid,
        "The action changed after it was approved.",
    )
    .with_next("Ask again for the action you want now.")
}

impl Approvals {
    /// Open questions in a project, oldest first.
    pub fn open(&self, project: ProjectId) -> Vec<ApprovalRequest> {
        let now = Instant::now();
        let mut open: Vec<_> = lock(&self.0)
            .values()
            .filter(|slot| {
                slot.request.project == project && slot.ends > now && slot.answer.borrow().is_none()
            })
            .map(|slot| slot.request.clone())
            .collect();
        open.sort_unstable_by_key(|request| request.id);
        open
    }

    /// Records a person's answer.
    ///
    /// SECURITY: this is the only way to allow something. The engine must pass the actor of the
    /// connection that the answer arrived on.
    pub fn answer(&self, by: &Actor, id: ApprovalId, choice: Choice) -> Result<(), CommandError> {
        if !by.is_person() {
            return Err(CommandError::before_send(
                ErrorCode::PermissionDenied,
                "Only a person can answer an approval.",
            ));
        }
        let mut slots = lock(&self.0);
        let slot = slots
            .get_mut(&id)
            .filter(|slot| slot.ends > Instant::now())
            .ok_or_else(gone)?;
        if slot.answer.borrow().is_some() {
            return Err(CommandError::before_send(
                ErrorCode::Conflict,
                "This approval was already answered.",
            ));
        }
        if choice == Choice::ThisRun && !slot.request.offers_run {
            return Err(CommandError::before_send(
                ErrorCode::InvalidInput,
                "This action does not belong to a run, so it can only be allowed once.",
            ));
        }
        slot.ends = deadline(slot.lifetime);
        slot.answer.send_replace(Some(choice));
        Ok(())
    }

    /// Ends a question whose prompt was closed. It counts as a refusal.
    pub fn close(&self, id: ApprovalId) {
        self.deny_where(|slot| slot.request.id == id);
    }

    /// Ends every question, for example when the interface disconnects.
    pub fn close_all(&self) {
        self.deny_where(|_| true);
    }

    /// Ends every question and unused answer of a run.
    pub fn end_run(&self, run: RunId) {
        lock(&self.0).retain(|_, slot| slot.caller.run() != Some(run));
    }

    /// Ends every question and unused answer in a project.
    pub fn close_project(&self, project: ProjectId) {
        lock(&self.0).retain(|_, slot| slot.request.project != project);
    }

    fn deny_where(&self, matches: impl Fn(&Slot) -> bool) {
        for slot in lock(&self.0).values().filter(|slot| matches(slot)) {
            slot.answer.send_if_modified(|answer| {
                let open = answer.is_none();
                if open {
                    *answer = Some(Choice::Deny);
                }
                open
            });
        }
    }

    /// Asks a question. The returned ticket ends it when dropped.
    pub(crate) fn ask(
        self: &Arc<Self>,
        request: ApprovalRequest,
        caller: Caller,
        hash: ActionHash,
        lifetime: Duration,
    ) -> Result<Ticket, CommandError> {
        let id = request.id;
        let mut slots = lock(&self.0);
        let now = Instant::now();
        slots.retain(|_, slot| slot.ends > now);
        if slots.values().filter(|slot| slot.caller == caller).count() >= MAX_OPEN {
            return Err(CommandError::before_send(
                ErrorCode::LimitReached,
                "Too many actions already wait for a person.",
            )
            .with_next("Wait for the open approvals."));
        }
        let (answer, answered) = watch::channel(None);
        let ends = deadline(lifetime);
        slots.insert(
            id,
            Slot {
                request,
                caller,
                hash,
                ends,
                lifetime,
                answer,
            },
        );
        Ok(Ticket {
            approvals: Arc::clone(self),
            id,
            answered,
            ends,
            keep: false,
        })
    }

    /// Finds an open question for the same action, so repeating a call does not ask twice.
    pub(crate) fn find(&self, caller: &Caller, hash: ActionHash) -> Option<ApprovalId> {
        let now = Instant::now();
        lock(&self.0)
            .values()
            .find(|slot| slot.hash == hash && &slot.caller == caller && slot.ends > now)
            .map(|slot| slot.request.id)
    }

    /// Uses an answer. It works once: the question is removed under the same lock that reads it.
    ///
    /// Another caller gets the same error as for a missing question and cannot use it up. A run
    /// grant is also stored under this lock, so ending the run at the same moment removes it.
    pub(crate) fn redeem(
        &self,
        id: ApprovalId,
        caller: &Caller,
        hash: ActionHash,
        grants: &Grants,
    ) -> Result<Choice, CommandError> {
        let mut slots = lock(&self.0);
        let slot = slots
            .get(&id)
            .filter(|slot| &slot.caller == caller)
            .ok_or_else(gone)?;
        let (same, live) = (slot.hash == hash, slot.ends > Instant::now());
        let answer = *slot.answer.borrow();
        if live && same && answer.is_none() {
            return Err(CommandError::before_send(
                ErrorCode::ApprovalRequired,
                "A person has not answered yet.",
            )
            .with_next("Wait, then repeat the call with the same approval."));
        }
        slots.remove(&id);
        match answer {
            _ if !live => Err(gone()),
            _ if !same => Err(changed()),
            None | Some(Choice::Deny) => Err(denied()),
            Some(Choice::Once) => Ok(Choice::Once),
            Some(Choice::ThisRun) => {
                let holder = caller.holder().ok_or_else(denied)?;
                grants.allow_exact(holder, hash);
                Ok(Choice::ThisRun)
            }
        }
    }
}

/// A question that a call is waiting on.
pub(crate) struct Ticket {
    approvals: Arc<Approvals>,
    id: ApprovalId,
    answered: watch::Receiver<Option<Choice>>,
    ends: Instant,
    keep: bool,
}

impl Ticket {
    pub(crate) const fn id(&self) -> ApprovalId {
        self.id
    }

    /// Leaves the question open after this call ends, for a later call that names it.
    pub(crate) fn keep(mut self) -> ApprovalId {
        self.keep = true;
        self.id
    }

    /// Waits until there is an answer, or no answer can come any more.
    pub(crate) async fn answered(&mut self) {
        let answer = self.answered.wait_for(Option::is_some);
        let _ = timeout_at(self.ends, answer).await;
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        if !self.keep {
            lock(&self.approvals.0).remove(&self.id);
        }
    }
}

#[cfg(test)]
mod tests;
