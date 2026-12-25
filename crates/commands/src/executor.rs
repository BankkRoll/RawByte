//! The one path from a call to a result.

mod attempt;

use std::{borrow::Cow, sync::Arc, time::Duration};

use rawbyte_core::{
    CommandError, ErrorCode, Risk,
    id::{ApprovalId, ProjectId, RunId},
};
use tokio::runtime::Handle;
use tokio_util::{sync::CancellationToken, task::TaskTracker};

use self::attempt::Attempt;
use crate::{
    ActionHash, Call, Caller, Definition, Forecast, Limits, Outlook, Parts, Policy, Redact,
    RedactError, Redacted, Registry, Response, Shared,
    activity::{Recorder, Verdict},
    approval::{Description, ShownDetail},
    command::{Action, Ready},
    decision::{self, Acting, Conditions, Decision, Situation},
    grant::Reservation,
    job::{Job, JobHandle, lost},
    operation::{Joined, Key, Operations},
    registry::{Decoded, HARD_MAX_INPUT, Registered, may_see, too_large, unknown_command},
};

/// Characters kept of one free text in an activity entry or error.
const RECORDED_TEXT: usize = 2000;

/// Runs commands. Clones share everything.
#[derive(Clone)]
pub struct Executor(Arc<Inner>);

struct Inner {
    registry: Registry,
    shared: Shared,
    policy: Arc<dyn Policy>,
    redactor: Arc<dyn Redact>,
    recorder: Recorder,
    operations: Operations,
    limits: Limits,
    stop: CancellationToken,
    tasks: TaskTracker,
}

impl Executor {
    /// Connects the parts.
    pub fn new(parts: Parts) -> Self {
        Self(Arc::new(Inner {
            recorder: Recorder::new(parts.sink, parts.limits.record),
            registry: parts.registry,
            shared: parts.shared,
            policy: parts.policy,
            redactor: parts.redactor,
            operations: Operations::default(),
            limits: parts.limits,
            stop: CancellationToken::new(),
            tasks: TaskTracker::new(),
        }))
    }

    /// State shared with commands.
    pub fn shared(&self) -> &Shared {
        &self.0.shared
    }

    /// Commands that this caller may know about.
    pub fn commands<'a>(&'a self, caller: &'a Caller) -> impl Iterator<Item = &'a Registered> {
        self.0.registry.visible(caller, &*self.0.policy)
    }

    /// Runs a command and waits for the result.
    ///
    /// Dropping the future cancels the command. With an operation ID it continues instead, so the
    /// caller can repeat the call and receive the result.
    pub async fn call(&self, call: Call) -> Result<Response, CommandError> {
        let continues = call.operation.is_some();
        let (job, handle) = self.0.start(call)?;
        let _cancel_on_drop = (!continues).then(|| job.cancel_token().clone().drop_guard());
        handle.result().await
    }

    /// Starts a command and returns at once. An error here means that nothing was started.
    ///
    /// A call with a known operation ID returns the job that already exists. It must be called
    /// from within a Tokio runtime.
    pub fn start(&self, call: Call) -> Result<JobHandle, CommandError> {
        self.0.start(call).map(|(_, handle)| handle)
    }

    /// Describes what a call would do and how it would be decided. It changes nothing.
    pub async fn forecast(&self, call: &Call) -> Result<Forecast, CommandError> {
        let caller = &call.caller;
        let clean = |error| self.0.clean(caller.project(), error);
        let (definition, input) = self.0.check(call).map_err(clean)?;
        if let Some(refusal) = decision::refuse_early(self.0.acting(caller), &definition) {
            return Err(refusal.error());
        }
        let never = CancellationToken::new();
        let ready = self
            .0
            .prepare(&definition, &*input, caller, &never)
            .await
            .map_err(clean)?;
        let action = self
            .0
            .describe(caller.project(), &definition, &ready.action)
            .map_err(|_| unredacted())?;
        let outlook = match self.0.decide(caller, &definition, &ready.action) {
            Decision::Allow => Outlook::Allow,
            Decision::Ask(reasons) => Outlook::Ask { reasons },
            Decision::Deny(refusal) => Outlook::Refuse {
                error: refusal.error(),
            },
        };
        Ok(Forecast { action, outlook })
    }

    /// Ends a run: stops its jobs and removes its questions and permissions.
    pub fn end_run(&self, run: RunId) {
        // Permissions go last, because an answer that is being used right now can still add one.
        self.0.shared.jobs.cancel_run(run);
        self.0.shared.approvals.end_run(run);
        self.0.shared.grants.end_run(run);
    }

    /// Closes a project: stops its jobs and forgets its questions, permissions and undo history.
    pub fn close_project(&self, project: ProjectId) {
        self.0.shared.jobs.cancel_project(project);
        self.0.shared.approvals.close_project(project);
        self.0.shared.grants.close_project(project);
        self.0.shared.history.close_project(project);
    }

    /// Stops everything and waits until every result is recorded, for at most `limit`. Returns
    /// whether all work ended in time. No new call is accepted.
    pub async fn shutdown(&self, limit: Duration) -> bool {
        self.0.stop.cancel();
        self.0.shared.approvals.close_all();
        self.0.tasks.close();
        tokio::time::timeout(limit, self.0.tasks.wait())
            .await
            .is_ok()
    }
}

/// Permission to run one action, and where it came from.
struct Permit {
    verdict: Verdict,
    approval: Option<ApprovalId>,
    reservation: Option<Reservation>,
}

enum Judged {
    Allowed(Permit),
    Ask(Vec<Situation>),
}

impl Inner {
    fn start(self: &Arc<Self>, call: Call) -> Result<(Arc<Job>, JobHandle), CommandError> {
        let project = call.caller.project();
        self.try_start(call)
            .map_err(|error| self.clean(project, error))
    }

    fn try_start(self: &Arc<Self>, call: Call) -> Result<(Arc<Job>, JobHandle), CommandError> {
        let runtime = Handle::try_current().map_err(|_| {
            CommandError::before_send(ErrorCode::Internal, "The engine is not running.")
        })?;
        if self.stop.is_cancelled() {
            return Err(CommandError::before_send(
                ErrorCode::Stopped,
                "The engine is shutting down.",
            ));
        }
        let (definition, input) = self.check(&call)?;
        let create = || {
            self.shared.jobs.create(
                definition.name,
                call.caller.clone(),
                self.stop.child_token(),
            )
        };
        let key = call
            .operation
            .clone()
            .map(|operation| Key::new(&call.caller, operation));
        let job = match &key {
            None => create()?,
            Some(key) => {
                let hash = ActionHash::of_input(definition.name, input.input());
                match self.operations.join_or_create(key, hash, create)? {
                    Joined::Created(job) => job,
                    Joined::Existing(job) => {
                        return Ok((Arc::clone(&job), JobHandle::new(job)));
                    }
                }
            }
        };
        let handle = JobHandle::new(Arc::clone(&job));
        let attempt = Attempt {
            inner: Arc::clone(self),
            job: Arc::clone(&job),
            definition,
            operation: call.operation,
        };
        let settle = Settle {
            inner: Arc::clone(self),
            job: Arc::clone(&job),
            key,
            result: None,
        };
        let (approval, on_ask) = (call.approval, call.on_ask);
        self.tasks.spawn_on(
            async move {
                let result = attempt.run(&*input, approval, on_ask).await;
                settle.publish(result);
            },
            &runtime,
        );
        Ok((job, handle))
    }

    /// Finds the command and checks the input. Nothing else happens before this.
    fn check(&self, call: &Call) -> Result<(Definition, Box<dyn Decoded>), CommandError> {
        if call.input.len() > HARD_MAX_INPUT {
            return Err(too_large(HARD_MAX_INPUT));
        }
        let command = self
            .registry
            .find(&call.command, &call.caller, &*self.policy)?;
        Ok((command.definition().clone(), command.decode(&call.input)?))
    }

    async fn prepare(
        &self,
        definition: &Definition,
        input: &dyn Decoded,
        caller: &Caller,
        cancel: &CancellationToken,
    ) -> Result<Ready, CommandError> {
        let mut ready = tokio::select! {
            biased;
            () = cancel.cancelled() => return Err(cancelled()),
            ready = tokio::time::timeout(self.limits.prepare, input.prepare(caller)) => {
                ready.map_err(|_| CommandError::before_send(
                    ErrorCode::TimedOut,
                    "Preparing the command took too long.",
                ))??
            }
        };
        let action = &mut ready.action;
        action.risk = action.risk.max(definition.risk);
        let consistent = action.effect.fits(definition.class)
            && (!action.effect.sends()
                || (!action.targets.is_empty()
                    && action.requests > 0
                    && action.risk != Risk::Passive));
        if consistent {
            Ok(ready)
        } else {
            Err(CommandError::before_send(
                ErrorCode::Internal,
                "The command described an action that does not fit its definition.",
            ))
        }
    }

    fn acting(&self, caller: &Caller) -> Acting {
        if caller.is_person() {
            Acting::Person
        } else {
            Acting::InMode(self.policy.mode(caller))
        }
    }

    fn decide(&self, caller: &Caller, definition: &Definition, action: &Action) -> Decision {
        let project = caller.project();
        let other_identity = action
            .identity
            .is_some_and(|identity| Some(identity) != caller.identity());
        let out_of_scope = action.effect.sends()
            && !action
                .targets
                .iter()
                .all(|target| self.policy.in_scope(project, target));
        let coverage =
            self.shared
                .grants
                .coverage(caller.holder().as_ref(), definition.name, action);
        decision::decide(
            self.acting(caller),
            &decision::situations(
                action.effect,
                definition.undo,
                action.risk,
                action.denial_of_service,
                other_identity,
                out_of_scope,
            ),
            Conditions {
                within_budget: coverage.within_budget,
                change_in_plan: coverage.change,
                identity_in_plan: coverage.identity,
                denial_of_service_on: self.policy.allows_denial_of_service(project),
            },
        )
    }

    /// Combines the table with permissions that were given earlier.
    fn judge(
        &self,
        caller: &Caller,
        definition: &Definition,
        action: &Action,
        hash: ActionHash,
    ) -> Result<Judged, CommandError> {
        // A client can be revoked while it waits.
        if !may_see(definition, caller, &*self.policy) {
            return Err(unknown_command());
        }
        let permit = |verdict, reservation| {
            Ok(Judged::Allowed(Permit {
                verdict,
                approval: None,
                reservation,
            }))
        };
        let holder = caller.holder();
        let reasons = match self.decide(caller, definition, action) {
            Decision::Deny(refusal) => return Err(refusal.error()),
            Decision::Allow if caller.is_person() || !action.effect.sends() => {
                return permit(Verdict::Allowed, None);
            }
            Decision::Allow => {
                let reservation = holder
                    .as_ref()
                    .and_then(|holder| self.shared.grants.reserve(holder, action));
                match reservation {
                    Some(reservation) => {
                        return permit(Verdict::AllowedByPlan, Some(reservation));
                    }
                    // Another call took the last requests since the decision.
                    None => vec![Situation::SendRead],
                }
            }
            Decision::Ask(reasons) => reasons,
        };
        if self.shared.grants.has_exact(holder.as_ref(), hash) {
            permit(Verdict::ApprovedForRun, None)
        } else {
            Ok(Judged::Ask(reasons))
        }
    }

    fn describe(
        &self,
        project: ProjectId,
        definition: &Definition,
        action: &Action,
    ) -> Result<Description, RedactError> {
        let redact = |text: &str| Redacted::new(&*self.redactor, project, text);
        Ok(Description {
            command: definition.name,
            sentence: redact(action.preview.sentence())?,
            undo_note: definition.undo_note(),
            details: action
                .preview
                .details()
                .iter()
                .map(|detail| {
                    Ok(ShownDetail {
                        label: detail.label,
                        untrusted_content: redact(&detail.value.untrusted_content)?,
                    })
                })
                .collect::<Result<_, RedactError>>()?,
            targets: action
                .targets
                .iter()
                .map(|target| redact(target))
                .collect::<Result<_, _>>()?,
            identity: action.identity,
            secret_kind: action.effect.secret_kind(),
            requests: action.requests,
            risk: action.risk,
        })
    }

    fn short(&self, project: ProjectId, text: &str) -> Result<Redacted, RedactError> {
        Redacted::short(&*self.redactor, project, text, RECORDED_TEXT)
    }

    /// Removes secrets from text that a caller receives.
    fn clean_text(&self, project: ProjectId, text: &str) -> String {
        self.short(project, text).map_or_else(
            |_| "This text is hidden, because secrets could not be removed from it.".to_owned(),
            Redacted::into_string,
        )
    }

    fn clean(&self, project: ProjectId, mut error: CommandError) -> CommandError {
        for text in std::iter::once(&mut error.reason).chain(&mut error.next) {
            // Fixed text comes from the source code and holds no secret.
            if let Cow::Owned(owned) = text {
                *owned = self.clean_text(project, owned);
            }
        }
        error
    }
}

fn cancelled() -> CommandError {
    CommandError::before_send(
        ErrorCode::Cancelled,
        "The command was cancelled before it started.",
    )
}

fn unredacted() -> CommandError {
    CommandError::before_send(
        ErrorCode::Internal,
        "Secrets could not be removed from the description, so the command did not run.",
    )
}

/// Publishes the result even when the task that computes it panics or is dropped, so nobody waits
/// forever.
struct Settle {
    inner: Arc<Inner>,
    job: Arc<Job>,
    key: Option<Key>,
    result: Option<Result<Response, CommandError>>,
}

impl Settle {
    fn publish(mut self, result: Result<Response, CommandError>) {
        self.result = Some(result);
    }
}

impl Drop for Settle {
    fn drop(&mut self) {
        let result = self.result.take().unwrap_or_else(|| Err(lost()));
        let project = self.job.caller().project();
        let result = result.map_err(|error| self.inner.clean(project, error));
        if let Some(key) = &self.key {
            self.inner.operations.finish(key, &result);
        }
        self.inner.shared.jobs.finish(&self.job, result);
    }
}

#[cfg(test)]
mod tests;
