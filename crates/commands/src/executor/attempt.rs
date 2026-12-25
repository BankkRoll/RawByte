//! One call after its input was checked: decide, ask, record, run, record.

use std::sync::Arc;

use rawbyte_core::{Actor, CommandError, ErrorCode, Timestamp, id::ApprovalId};

use super::{Inner, Judged, Permit, cancelled, unredacted};
use crate::{
    Action, ActionHash, Definition, OnAsk, RedactError, Redacted, Reply, Response,
    activity::{Ending, Phase, Record, SinkError, Verdict},
    approval::{ApprovalRequest, Choice, Ticket},
    command::{JsonOutcome, Ready},
    decision::{self, Decision, Refusal, Situation},
    job::{Job, JobState},
    operation::OperationId,
    registry::Decoded,
    supervise,
};

/// Targets written to one activity entry. The entry also has the full count.
const RECORDED_TARGETS: usize = 50;

const UNRECORDED: &str = "The result could not be added to the activity record.";

/// One call on its way through the steps.
pub(super) struct Attempt {
    pub(super) inner: Arc<Inner>,
    pub(super) job: Arc<Job>,
    pub(super) definition: Definition,
    pub(super) operation: Option<OperationId>,
}

impl Attempt {
    pub(super) async fn run(
        &self,
        input: &dyn Decoded,
        approval: Option<ApprovalId>,
        on_ask: OnAsk,
    ) -> Result<Response, CommandError> {
        let acting = self.inner.acting(self.job.caller());
        if let Some(refusal) = decision::refuse_early(acting, &self.definition) {
            return Err(self.refuse(None, refusal.error()).await);
        }
        let (mut ready, mut hash) = self.prepare(input).await?;
        let permit = match self.judge(&ready.action, hash).await? {
            Judged::Allowed(permit) => permit,
            Judged::Ask(reasons) => {
                let id = match (approval, on_ask) {
                    (Some(id), _) => id,
                    (None, OnAsk::Return) => {
                        return self
                            .ask_for_later(&ready.action, hash, reasons)
                            .map(Response::Waiting);
                    }
                    (None, OnAsk::Wait) => {
                        let mut ticket = self.ask(&ready.action, hash, reasons)?;
                        self.job.enter(JobState::WaitingForPerson(ticket.id()));
                        tokio::select! {
                            biased;
                            () = self.job.cancel_token().cancelled() => return Err(cancelled()),
                            () = ticket.answered() => {}
                        }
                        self.job.enter(JobState::Preparing);
                        // SECURITY: drafts and other stored values may have changed during the
                        // wait. Only the action as it is now counts, and it must still have the
                        // hash that the person approved.
                        (ready, hash) = self.prepare(input).await?;
                        return self.approved(ready, hash, ticket.id()).await;
                    }
                };
                return self.approved(ready, hash, id).await;
            }
        };
        self.act(ready, permit).await
    }

    async fn prepare(&self, input: &dyn Decoded) -> Result<(Ready, ActionHash), CommandError> {
        let caller = self.job.caller();
        let ready = self
            .inner
            .prepare(&self.definition, input, caller, self.job.cancel_token())
            .await?;
        let hash = ActionHash::of_action(
            caller.project(),
            self.definition.name,
            input.input(),
            &ready.action,
            ready.action.risk,
        );
        Ok((ready, hash))
    }

    async fn judge(&self, action: &Action, hash: ActionHash) -> Result<Judged, CommandError> {
        let judged = self
            .inner
            .judge(self.job.caller(), &self.definition, action, hash);
        match judged {
            Ok(judged) => Ok(judged),
            Err(error) => Err(self.refuse(Some(action), error).await),
        }
    }

    /// Uses a person's answer, then decides again with the facts of this moment.
    async fn approved(
        &self,
        ready: Ready,
        hash: ActionHash,
        id: ApprovalId,
    ) -> Result<Response, CommandError> {
        let shared = &self.inner.shared;
        let redeemed = shared
            .approvals
            .redeem(id, self.job.caller(), hash, &shared.grants);
        let choice = match redeemed {
            Ok(choice) => choice,
            Err(error) if error.code == ErrorCode::ApprovalRequired => return Err(error),
            Err(error) => return Err(self.refuse(Some(&ready.action), error).await),
        };
        let mut permit = match self.judge(&ready.action, hash).await? {
            Judged::Allowed(permit) => permit,
            Judged::Ask(_) => Permit {
                verdict: match choice {
                    Choice::ThisRun => Verdict::ApprovedForRun,
                    Choice::Once | Choice::Deny => Verdict::ApprovedOnce,
                },
                approval: None,
                reservation: None,
            },
        };
        permit.approval = Some(id);
        self.act(ready, permit).await
    }

    fn ask(
        &self,
        action: &Action,
        hash: ActionHash,
        reasons: Vec<Situation>,
    ) -> Result<Ticket, CommandError> {
        let caller = self.job.caller();
        let request = ApprovalRequest {
            id: ApprovalId::new(),
            project: caller.project(),
            actor: self.shown_actor().map_err(|_| unredacted())?,
            run: caller.run(),
            action: self
                .inner
                .describe(caller.project(), &self.definition, action)
                .map_err(|_| unredacted())?,
            reasons,
            offers_run: caller.run().is_some(),
            asked: Timestamp::now(),
        };
        self.inner
            .shared
            .approvals
            .ask(request, caller.clone(), hash, self.inner.limits.approval)
    }

    fn ask_for_later(
        &self,
        action: &Action,
        hash: ActionHash,
        reasons: Vec<Situation>,
    ) -> Result<ApprovalId, CommandError> {
        match self.inner.shared.approvals.find(self.job.caller(), hash) {
            Some(open) => Ok(open),
            None => self.ask(action, hash, reasons).map(Ticket::keep),
        }
    }

    async fn act(&self, ready: Ready, permit: Permit) -> Result<Response, CommandError> {
        let Ready { action, run } = ready;
        let cancel = self.job.cancel_token();
        if cancel.is_cancelled() {
            return Err(cancelled());
        }
        let entry = |phase, result| self.record(phase, Some(&action), &permit, result);
        let first = decision::records_first(self.definition.class);
        if first {
            // SECURITY: no entry, no action. A crash or a full disk must not hide what was sent.
            entry(Phase::Started, None).await.map_err(|_| {
                CommandError::before_send(
                    ErrorCode::Internal,
                    "The activity record could not be written, so the command did not run.",
                )
                .with_next("Check free disk space and the project file.")
            })?;
            // Storing takes time, so look again at everything that can stop the action.
            let now = self
                .inner
                .decide(self.job.caller(), &self.definition, &action);
            let stopped = match now {
                Decision::Deny(refusal) => Some(Refusal::error(refusal)),
                _ if cancel.is_cancelled() => Some(cancelled()),
                Decision::Allow | Decision::Ask(_) => None,
            };
            if let Some(error) = stopped {
                return Err(self.close(&action, &permit, Phase::Finished, error).await);
            }
        }
        let effect = action.effect;
        let permit = Permit {
            reservation: {
                if let Some(reservation) = permit.reservation {
                    reservation.spend();
                }
                None
            },
            ..permit
        };
        self.job.enter(JobState::Running);
        let ended = supervise::run(
            run,
            &self.job,
            effect,
            self.definition.timeout,
            self.inner.limits.grace,
            &self.inner.tasks,
        )
        .await;
        if ended.forced {
            self.job.mark_forced();
        }
        let phase = if first {
            Phase::Finished
        } else {
            Phase::Completed
        };
        match ended.result {
            Ok(outcome) => {
                let reply = self.finish(&action, &permit, phase, outcome).await;
                Ok(Response::Done(Arc::new(reply)))
            }
            Err(error) => Err(self.close(&action, &permit, phase, error).await),
        }
    }

    async fn finish(
        &self,
        action: &Action,
        permit: &Permit,
        phase: Phase,
        outcome: JsonOutcome,
    ) -> Reply {
        let project = self.job.caller().project();
        if let Some(change) = outcome.change {
            self.inner.shared.history.push(
                self.job.caller(),
                self.job.action(),
                self.definition.name,
                change,
            );
        }
        let ending = self
            .inner
            .short(project, &outcome.summary)
            .map(|summary| Ending::Ok {
                summary,
                objects: outcome.objects.clone(),
            });
        let mut warnings: Vec<_> = outcome
            .warnings
            .iter()
            .map(|warning| self.inner.clean_text(project, warning))
            .collect();
        let recorded = match ending {
            Ok(ending) => self.record(phase, Some(action), permit, Some(ending)).await,
            Err(RedactError) => Err(SinkError),
        };
        if recorded.is_err() {
            warnings.push(UNRECORDED.to_owned());
        }
        Reply {
            ok: true,
            summary: self.inner.clean_text(project, &outcome.summary),
            data: outcome.output,
            objects: outcome.objects,
            warnings,
            next_cursor: outcome.next_cursor,
            action: self.job.action(),
            job: self.job.id(),
        }
    }

    /// Records a failure and returns the error for the caller.
    async fn close(
        &self,
        action: &Action,
        permit: &Permit,
        phase: Phase,
        mut error: CommandError,
    ) -> CommandError {
        let project = self.job.caller().project();
        let recorded = match self.inner.short(project, &error.reason) {
            Ok(reason) => {
                let ending = Ending::Error {
                    code: error.code,
                    sent: error.sent,
                    reason,
                };
                self.record(phase, Some(action), permit, Some(ending)).await
            }
            Err(RedactError) => Err(SinkError),
        };
        if recorded.is_err() {
            error.reason = format!("{} {UNRECORDED}", error.reason).into();
        }
        error
    }

    /// Records a refusal and returns the error. A failed write changes nothing for the caller,
    /// because the action does not happen either way.
    async fn refuse(&self, action: Option<&Action>, error: CommandError) -> CommandError {
        let project = self.job.caller().project();
        if let Ok(reason) = self.inner.short(project, &error.reason) {
            let permit = Permit {
                verdict: Verdict::Refused,
                approval: None,
                reservation: None,
            };
            let ending = Ending::Error {
                code: error.code,
                sent: error.sent,
                reason,
            };
            let _ = self
                .record(Phase::Refused, action, &permit, Some(ending))
                .await;
        }
        error
    }

    async fn record(
        &self,
        phase: Phase,
        action: Option<&Action>,
        permit: &Permit,
        result: Option<Ending>,
    ) -> Result<(), SinkError> {
        let record = self
            .build_record(phase, action, permit, result)
            .map_err(|_| SinkError)?;
        self.inner.recorder.write(record).await
    }

    fn build_record(
        &self,
        phase: Phase,
        action: Option<&Action>,
        permit: &Permit,
        result: Option<Ending>,
    ) -> Result<Record, RedactError> {
        let caller = self.job.caller();
        let project = caller.project();
        let targets = action.map_or(&[][..], |action| &action.targets);
        let summary = action.map_or(self.definition.summary, |action| action.preview.sentence());
        Ok(Record {
            phase,
            action: self.job.action(),
            time: Timestamp::now(),
            actor: self.shown_actor()?,
            project,
            run: caller.run(),
            job: self.job.id(),
            operation: self.operation.clone(),
            command: self.definition.name,
            class: self.definition.class,
            risk: action.map_or(self.definition.risk, |action| action.risk),
            effect: action.map(|action| action.effect.name()),
            targets: targets
                .iter()
                .take(RECORDED_TARGETS)
                .map(|target| self.inner.short(project, target))
                .collect::<Result<_, _>>()?,
            target_count: targets.len(),
            identity: action.and_then(|action| action.identity),
            summary: self.inner.short(project, summary)?,
            decision: permit.verdict,
            approval: permit.approval,
            result,
        })
    }

    /// Script and pack names come from files, so they are treated like any other outside text.
    fn shown_actor(&self) -> Result<Actor, RedactError> {
        let caller = self.job.caller();
        let clean = |name: &str| {
            self.inner
                .short(caller.project(), name)
                .map(Redacted::into_string)
        };
        Ok(match caller.actor() {
            Actor::Script { name } => Actor::Script { name: clean(name)? },
            Actor::Pack { name } => Actor::Pack { name: clean(name)? },
            other => other.clone(),
        })
    }
}
