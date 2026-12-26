//! One call after its input was checked: decide, ask, record, run, record.

use std::sync::Arc;

use rawbyte_core::{CommandError, ErrorCode, Timestamp, id::ApprovalId};

use super::{Inner, Judged, Permit, Reserved, cancelled, unredacted};
use crate::{
    Action, ActionHash, Definition, OnAsk, RedactError, Redacted, Reply, Response,
    activity::{Ending, Phase, Record, SinkError, Verdict},
    approval::{
        ApprovalRequest, Opening, Redeemed, Ticket, changed, denied, gone, unanswered, waiting,
    },
    command::{JsonOutcome, Ready},
    decision::{self, Decision, Refusal, Situation},
    job::{Job, JobState},
    operation::OperationId,
    registry::Decoded,
    rule::OfferedRule,
    supervise,
};

/// Targets written to one activity entry, the characters of each, and of all together. The entry
/// also has the full count.
const RECORDED_TARGETS: usize = 50;
const RECORDED_TARGET: usize = 500;
const RECORDED_IN_TOTAL: usize = 8000;

/// Times that one call asks when the action keeps changing before the person answers.
const MAX_ROUNDS: usize = 3;

const UNRECORDED: &str = "The activity record could not be written, so the entry follows later.";

fn withdrawn() -> CommandError {
    CommandError::before_send(
        ErrorCode::ApprovalInvalid,
        "The permission for this action ended before it started.",
    )
    .with_next("Ask again for the action you want now.")
}

impl Permit {
    /// Whether it rests on a rule or plan that has ended since.
    fn is_withdrawn(&self) -> bool {
        match &self.reserved {
            Some(Reserved::Rule(rule)) => !rule.is_live(),
            Some(Reserved::Plan(reservation)) => !reservation.is_live(),
            None => false,
        }
    }

    /// Requests of a plan that are set aside for the action.
    const fn held(&self) -> u32 {
        match &self.reserved {
            Some(Reserved::Plan(reservation)) => reservation.requests(),
            Some(Reserved::Rule(_)) | None => 0,
        }
    }
}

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
        let mut reasons = match self.judge(&ready.action, hash).await? {
            Judged::Allowed(permit) => return self.act(ready, permit).await,
            Judged::Ask(reasons) => reasons,
        };
        let earlier = match (approval, on_ask) {
            (None, OnAsk::Return) => self.inner.shared.approvals.find(self.job.caller(), hash),
            (named, _) => named,
        };
        if let Some(id) = earlier {
            return self.follow_up(ready, hash, id, on_ask).await;
        }
        if on_ask == OnAsk::Return {
            let ticket = self.ask(&ready.action, hash, reasons, false)?;
            return Ok(Response::Waiting(ticket.keep()));
        }
        let mut renewed = false;
        for _ in 0..MAX_ROUNDS {
            let mut ticket = self.ask(&ready.action, hash, reasons, renewed)?;
            self.job.enter(JobState::WaitingForPerson(ticket.id()));
            let answered = tokio::select! {
                biased;
                () = self.job.cancel_token().cancelled() => return Err(cancelled()),
                answered = ticket.answered() => answered,
            };
            self.job.enter(JobState::Preparing);
            if !answered {
                return Err(self.refuse(Some(&ready.action), unanswered()).await);
            }
            // SECURITY: drafts and other stored values may have changed during the wait. Only the
            // action as it is now counts, and it must still have the hash that the person
            // approved.
            (ready, hash) = self.prepare(input).await?;
            match self.redeem(ticket.id(), hash)? {
                Redeemed::Once => return self.approved(ready, hash, ticket.id(), None).await,
                Redeemed::Rule(words) => {
                    return self.approved(ready, hash, ticket.id(), Some(words)).await;
                }
                Redeemed::Refused(message) => {
                    let error = denied(message.as_deref());
                    return Err(self.refuse(Some(&ready.action), error).await);
                }
                Redeemed::Changed => renewed = true,
                // Another call for the same action used the answer. This one needs its own.
                Redeemed::Gone | Redeemed::Waiting => renewed = false,
            }
            reasons = match self.judge(&ready.action, hash).await? {
                Judged::Allowed(permit) => return self.act(ready, permit).await,
                Judged::Ask(reasons) => reasons,
            };
        }
        Err(self.refuse(Some(&ready.action), changed()).await)
    }

    fn redeem(&self, id: ApprovalId, hash: ActionHash) -> Result<Redeemed, CommandError> {
        let shared = &self.inner.shared;
        shared
            .approvals
            .redeem(id, self.job.caller(), hash, &shared.rules)
    }

    /// Continues with a confirmation that an earlier call opened.
    async fn follow_up(
        &self,
        ready: Ready,
        hash: ActionHash,
        id: ApprovalId,
        on_ask: OnAsk,
    ) -> Result<Response, CommandError> {
        let error = match self.redeem(id, hash)? {
            Redeemed::Once => return self.approved(ready, hash, id, None).await,
            Redeemed::Rule(words) => return self.approved(ready, hash, id, Some(words)).await,
            Redeemed::Waiting if on_ask == OnAsk::Return => return Ok(Response::Waiting(id)),
            Redeemed::Waiting => return Err(waiting()),
            Redeemed::Refused(message) => denied(message.as_deref()),
            Redeemed::Changed => changed(),
            Redeemed::Gone => gone(),
        };
        Err(self.refuse(Some(&ready.action), error).await)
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

    /// Decides again with the facts of this moment, then acts with the person's answer.
    async fn approved(
        &self,
        ready: Ready,
        hash: ActionHash,
        id: ApprovalId,
        rule: Option<String>,
    ) -> Result<Response, CommandError> {
        let judged = self.judge(&ready.action, hash).await?;
        let permit = match (rule, judged) {
            (Some(words), Judged::Allowed(permit)) => Permit {
                verdict: Verdict::ApprovedKind,
                approval: Some(id),
                rule: Some(words),
                ..permit
            },
            // The rule ended or was used up between the answer and now.
            (Some(_), Judged::Ask(_)) => {
                return Err(self.refuse(Some(&ready.action), withdrawn()).await);
            }
            (None, _) => Permit {
                approval: Some(id),
                ..Permit::new(Verdict::ApprovedOnce)
            },
        };
        self.act(ready, permit).await
    }

    fn ask(
        &self,
        action: &Action,
        hash: ActionHash,
        reasons: Vec<Situation>,
        renewed: bool,
    ) -> Result<Ticket, CommandError> {
        if action.preview.is_replaced() {
            return Err(CommandError::before_send(
                ErrorCode::Internal,
                "The command described itself with text of others, so nobody can confirm it.",
            ));
        }
        let caller = self.job.caller();
        let inner = &self.inner;
        let situations = inner.situations(caller, &self.definition, action);
        let lifetime = inner.limits.approval;
        let asked = Timestamp::now();
        let description = inner
            .describe(caller.project(), &self.definition, action)
            .map_err(|_| unredacted())?;
        let draft = inner
            .facts(caller, &self.definition, action, hash, &situations)
            .draft(&description.targets);
        let request = ApprovalRequest {
            id: ApprovalId::new(),
            project: caller.project(),
            actor: caller
                .shown_actor(&*inner.redactor)
                .map_err(|_| unredacted())?,
            run: caller.run(),
            action: description,
            reasons,
            rule: draft
                .as_ref()
                .and_then(|draft| OfferedRule::new(draft, caller)),
            waiting: 1,
            renewed,
            asked,
            ends: asked.saturating_add(lifetime),
        };
        request.fits()?;
        let ticket = inner.shared.approvals.ask(Opening {
            request,
            caller: caller.clone(),
            hash,
            draft,
            lifetime,
        })?;
        // The run can end just before the question exists, and nothing else would remove it.
        if self.job.cancel_token().is_cancelled() {
            return Err(cancelled());
        }
        Ok(ticket)
    }

    async fn act(&self, ready: Ready, permit: Permit) -> Result<Response, CommandError> {
        let Ready { action, run } = ready;
        let cancel = self.job.cancel_token();
        if cancel.is_cancelled() {
            return Err(cancelled());
        }
        let entry = |phase, result| self.record(phase, Some(&action), &permit, result);
        let first = decision::records_first(self.definition.class) && !action.takes_back();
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
            let now =
                self.inner
                    .decide(self.job.caller(), &self.definition, &action, permit.held());
            let stopped = match now {
                Decision::Deny(refusal) => Some(Refusal::error(refusal)),
                _ if cancel.is_cancelled() => Some(cancelled()),
                _ if permit.is_withdrawn() => Some(withdrawn()),
                // Nobody answered for this action, so a change of mode or plan counts.
                Decision::Ask(_) if permit.approval.is_none() => Some(withdrawn()),
                Decision::Allow | Decision::Ask(_) => None,
            };
            if let Some(error) = stopped {
                return Err(self.close(&action, &permit, Phase::Finished, error).await);
            }
        }
        let effect = action.effect;
        let permit = Permit {
            reserved: {
                match permit.reserved {
                    Some(Reserved::Plan(reservation)) => reservation.spend(),
                    Some(Reserved::Rule(rule)) => rule.spend(),
                    None => {}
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
            let permit = Permit::new(Verdict::Refused);
            let ending = Ending::Error {
                code: error.code,
                sent: error.sent,
                reason,
            };
            if let Ok(record) = self.build_record(Phase::Refused, action, &permit, Some(ending)) {
                self.inner.recorder.refuse(record).await;
            }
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
            actor: caller.shown_actor(&*self.inner.redactor)?,
            project,
            run: caller.run(),
            job: self.job.id(),
            operation: self.operation.clone(),
            command: self.definition.name,
            class: self.definition.class,
            risk: action.map_or(self.definition.risk, |action| action.risk),
            effect: action.map(|action| action.effect.name()),
            targets: self.recorded_targets(targets)?,
            target_count: targets.len(),
            identity: action.and_then(|action| action.identity),
            summary: self.inner.short(project, summary)?,
            decision: permit.verdict,
            approval: permit.approval,
            rule: permit.rule.clone(),
            result,
            not_listed: 0,
        })
    }

    /// The first targets, as many as an entry has room for.
    fn recorded_targets(&self, targets: &[String]) -> Result<Vec<Redacted>, RedactError> {
        let project = self.job.caller().project();
        let mut recorded = Vec::new();
        let mut total: usize = 0;
        for target in targets.iter().take(RECORDED_TARGETS) {
            let target = Redacted::short(&*self.inner.redactor, project, target, RECORDED_TARGET)?;
            total = total.saturating_add(target.as_str().chars().count());
            if total > RECORDED_IN_TOTAL {
                break;
            }
            recorded.push(target);
        }
        Ok(recorded)
    }
}
