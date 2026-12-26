//! The one path from a call to a result.

mod attempt;

use std::{borrow::Cow, sync::Arc, time::Duration};

use rawbyte_core::{
    CommandError, ErrorCode, Risk,
    id::{ApprovalId, ProjectId, RunId},
};
use serde_json::Value;
use tokio::runtime::Handle;
use tokio_util::{sync::CancellationToken, task::TaskTracker};

use self::attempt::Attempt;
use crate::{
    ActionHash, Call, Caller, Definition, Forecast, Limits, Outlook, Parts, Policy, Redact,
    RedactError, Redacted, Registry, Response, Shared,
    activity::{Recorder, Verdict},
    approval::{
        Description, MAX_VALUE, MAX_VALUES, ShownCaution, ShownDetail, ShownDifference, statement,
    },
    command::{Action, Effect, Ready},
    decision::{self, Acting, Conditions, Decision, Refusal, Situation},
    difference::Caution,
    grant::Reservation,
    job::{Job, JobHandle, lost},
    operation::{Joined, Key, Operations},
    registry::{Decoded, HARD_MAX_INPUT, Registered, may_see, too_large, unknown_command},
    rule::{Facts, RuleUse},
    size::json_size,
    text::{has_hidden, has_mixed_letters},
};

/// Characters kept of one free text in an activity entry or error.
const RECORDED_TEXT: usize = 2000;

/// Characters shown of one value in a forecast. A longer one loses its middle, and nobody can
/// confirm it.
const SHOWN_DETAIL: usize = MAX_VALUE;

/// Targets listed in a forecast, which also has the full count.
const SHOWN_TARGETS: usize = MAX_VALUES;

/// Longest target, in bytes.
const MAX_TARGET: usize = 64 * 1024;

/// Longest sentence of a confirmation, in bytes.
const MAX_SENTENCE: usize = 300;

/// Shortest outside text that is looked for in a sentence. Shorter ones appear by chance.
const NOTABLE: usize = 8;

/// Runs commands. Clones share everything.
#[derive(Clone)]
pub struct Executor(Arc<Inner>);

struct Inner {
    registry: Registry,
    shared: Shared,
    policy: Arc<dyn Policy>,
    redactor: Arc<dyn Redact>,
    recorder: Arc<Recorder>,
    operations: Operations,
    limits: Limits,
    stop: CancellationToken,
    tasks: TaskTracker,
}

impl Executor {
    /// Connects the parts.
    pub fn new(parts: Parts) -> Self {
        Self(Arc::new(Inner {
            recorder: Arc::new(Recorder::new(parts.sink, parts.limits.record)),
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
        let _counted = self.0.shared.jobs.forecast(caller).map_err(clean)?;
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
        let outlook = match self.0.decide(caller, &definition, &ready.action, 0) {
            Decision::Allow => Outlook::Allow,
            Decision::Ask(reasons) => Outlook::Ask { reasons },
            Decision::Deny(refusal) => Outlook::Refuse {
                error: refusal.error(),
            },
        };
        Ok(Forecast { action, outlook })
    }

    /// Ends a run for good: stops its jobs, removes its questions and permissions, and accepts no
    /// further call for it.
    pub fn end_run(&self, run: RunId) {
        // Permissions go last, because an answer that is being used right now can still add one.
        self.0.shared.jobs.end_run(run);
        self.0.shared.approvals.end_run(run);
        self.0.shared.questions.end_run(run);
        self.0.shared.rules.end_run(run);
        self.0.shared.grants.end_run(run);
    }

    /// Closes a project: stops its jobs and forgets its questions, permissions and undo history.
    pub fn close_project(&self, project: ProjectId) {
        self.0.shared.jobs.cancel_project(project);
        self.0.shared.approvals.close_project(project);
        self.0.shared.questions.close_project(project);
        self.0.shared.rules.close_project(project);
        self.0.shared.grants.close_project(project);
        self.0.shared.history.close_project(project);
    }

    /// Stops everything and waits until every result is recorded, for at most `limit`. Returns
    /// whether all work ended in time and every entry is stored. No new call is accepted.
    pub async fn shutdown(&self, limit: Duration) -> bool {
        self.0.stop.cancel();
        self.0.shared.approvals.close_all();
        self.0.tasks.close();
        let end = async {
            self.0.tasks.wait().await;
            self.0.recorder.flush().await
        };
        tokio::time::timeout(limit, end).await.unwrap_or(false)
    }
}

/// Permission to run one action, and where it came from.
struct Permit {
    verdict: Verdict,
    approval: Option<ApprovalId>,
    /// Words of a rule that began with this action.
    rule: Option<String>,
    reserved: Option<Reserved>,
}

impl Permit {
    const fn new(verdict: Verdict) -> Self {
        Self {
            verdict,
            approval: None,
            rule: None,
            reserved: None,
        }
    }
}

/// A part of a limit that the action uses up. It returns when the action does not start.
enum Reserved {
    Plan(Reservation),
    Rule(RuleUse),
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
                let hash =
                    ActionHash::of_input(definition.name, input.input(), call.caller.identity());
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
        if action
            .targets
            .iter()
            .any(|target| target.len() > MAX_TARGET)
        {
            return Err(CommandError::before_send(
                ErrorCode::InvalidInput,
                "A target is longer than 64 KiB.",
            ));
        }
        if action.preview.is_built() && !is_own_sentence(input.input(), action) {
            action.preview.replace(definition.summary);
        }
        let consistent = action.effect.fits(definition.class)
            && (!action.effect.sends()
                || (!action.targets.is_empty()
                    && action.requests > 0
                    && action.risk != Risk::Passive));
        if consistent && self.confirms(caller, action) {
            explains_itself(action)?;
        }
        if consistent {
            Ok(ready)
        } else {
            Err(CommandError::before_send(
                ErrorCode::Internal,
                "The command described an action that does not fit its definition.",
            ))
        }
    }

    /// Whether a change of this caller waits for an answer, also when the table allows it to a
    /// person.
    fn confirms(&self, caller: &Caller, action: &Action) -> bool {
        !caller.is_person()
            || (self.policy.confirms_own_changes()
                && !(action.tightens && action.effect == Effect::ChangeControls))
    }

    fn acting(&self, caller: &Caller) -> Acting {
        if caller.is_person() {
            Acting::Person
        } else {
            Acting::InMode(self.policy.mode(caller))
        }
    }

    fn situations(
        &self,
        caller: &Caller,
        definition: &Definition,
        action: &Action,
    ) -> Vec<Situation> {
        let project = caller.project();
        let other_identity = action
            .identity
            .is_some_and(|identity| Some(identity) != caller.identity());
        let out_of_scope = action.effect.sends()
            && !action
                .targets
                .iter()
                .all(|target| self.policy.in_scope(project, target));
        decision::situations(
            action.effect,
            definition.undo,
            action.risk,
            action.denial_of_service,
            other_identity,
            out_of_scope,
        )
    }

    /// Asks the table. `held` requests of a plan are already set aside for this action.
    fn decide(
        &self,
        caller: &Caller,
        definition: &Definition,
        action: &Action,
        held: u32,
    ) -> Decision {
        let project = caller.project();
        if action.effect.sends() && self.policy.is_stopped(project) {
            return Decision::Deny(Refusal::Stopped);
        }
        let coverage =
            self.shared
                .grants
                .coverage(caller.holder().as_ref(), definition.name, action, held);
        decision::decide(
            self.acting(caller),
            &self.situations(caller, definition, action),
            Conditions {
                within_budget: coverage.within_budget,
                change_in_plan: coverage.change,
                identity_in_plan: coverage.identity,
                denial_of_service_on: self.policy.allows_denial_of_service(project),
                confirm_own: self.confirms(caller, action),
            },
        )
    }

    fn facts<'a>(
        &self,
        caller: &Caller,
        definition: &'a Definition,
        action: &'a Action,
        hash: ActionHash,
        situations: &'a [Situation],
    ) -> Facts<'a> {
        Facts {
            definition,
            action,
            hash,
            situations,
            places: action
                .targets
                .iter()
                .map(|target| {
                    // The words of a rule name the place, so one with a secret cannot have a rule.
                    self.policy.place(target).filter(|place| {
                        let clean = self.redactor.redact(caller.project(), place.as_str());
                        clean.is_ok_and(|clean| clean == place.as_str())
                    })
                })
                .collect(),
        }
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
        let holder = caller.holder();
        let reasons = match self.decide(caller, definition, action, 0) {
            Decision::Deny(refusal) => return Err(refusal.error()),
            Decision::Allow if caller.is_person() || !action.effect.sends() => {
                return Ok(Judged::Allowed(Permit::new(Verdict::Allowed)));
            }
            Decision::Allow => {
                let reservation = holder
                    .as_ref()
                    .and_then(|holder| self.shared.grants.reserve(holder, action));
                match reservation {
                    Some(reservation) => {
                        return Ok(Judged::Allowed(Permit {
                            reserved: Some(Reserved::Plan(reservation)),
                            ..Permit::new(Verdict::AllowedByPlan)
                        }));
                    }
                    // Another call took the last requests since the decision.
                    None => vec![Situation::SendRead],
                }
            }
            Decision::Ask(reasons) => reasons,
        };
        let situations = self.situations(caller, definition, action);
        let facts = self.facts(caller, definition, action, hash, &situations);
        Ok(match self.shared.rules.take(caller, &facts) {
            Some(rule) => Judged::Allowed(Permit {
                approval: Some(rule.id()),
                reserved: Some(Reserved::Rule(rule)),
                ..Permit::new(Verdict::AllowedByRule)
            }),
            None => Judged::Ask(reasons),
        })
    }

    fn describe(
        &self,
        project: ProjectId,
        definition: &Definition,
        action: &Action,
    ) -> Result<Description, RedactError> {
        let redact = |text: &str| Redacted::exact(&*self.redactor, project, text);
        let one_line = |text: &Option<String>| -> Result<Option<Redacted>, RedactError> {
            let text = text.as_deref().map(redact).transpose()?;
            Ok(text.map(Redacted::on_one_line))
        };
        let details = action
            .preview
            .details()
            .iter()
            .map(|detail| {
                let text = &detail.value.untrusted_content;
                let (untrusted_content, not_shown) =
                    Redacted::ends(&*self.redactor, project, text, SHOWN_DETAIL)?;
                Ok(ShownDetail {
                    label: detail.label,
                    untrusted_content,
                    not_shown,
                })
            })
            .collect::<Result<Vec<_>, RedactError>>()?;
        let differences = action
            .differences
            .iter()
            .map(|difference| {
                Ok(ShownDifference {
                    label: difference.label,
                    before: one_line(&difference.before)?,
                    after: one_line(&difference.after)?,
                    meaning: one_line(
                        &difference
                            .added_rule()
                            .and_then(|rule| self.policy.reach(rule)),
                    )?,
                })
            })
            .collect::<Result<_, RedactError>>()?;
        let cautions = cautions(action, details.iter().any(|detail| detail.not_shown > 0));
        Ok(Description {
            command: definition.name,
            effect: action.effect.name(),
            sentence: redact(action.preview.sentence())?,
            undo_note: definition.undo_note(),
            differences,
            cautions,
            statement: statement(action.states_permission),
            details,
            targets: action
                .targets
                .iter()
                .take(SHOWN_TARGETS)
                // One that is cut is longer than a question may show, so nobody is asked about it.
                .map(|target| {
                    Redacted::ends(&*self.redactor, project, target, MAX_VALUE)
                        .map(|(text, _)| text)
                })
                .collect::<Result<_, _>>()?,
            target_count: action.targets.len(),
            identity: action.identity,
            secret_kind: action.effect.secret_kind(),
            requests: action.requests,
            risk: action.risk,
            tightens: action.tightens,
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

/// Checks that a change says what it does.
///
/// SECURITY: it applies to the person's own change too. Otherwise a program that acts in the
/// person's name could get a yes for something that the confirmation does not say.
fn explains_itself(action: &Action) -> Result<(), CommandError> {
    if let Effect::RevealSecret { .. } = action.effect {
        let details = action.preview.details();
        let is_named = details
            .iter()
            .any(|detail| !detail.value.untrusted_content.trim().is_empty());
        return if is_named {
            Ok(())
        } else {
            Err(CommandError::before_send(
                ErrorCode::Internal,
                "The command did not say which secret it would show, so nobody can confirm it.",
            ))
        };
    }
    if !matches!(
        action.effect,
        Effect::ChangeControls | Effect::DeleteForGood
    ) {
        return Ok(());
    }
    if action.differences.is_empty() {
        return Err(CommandError::before_send(
            ErrorCode::Internal,
            "The command did not say what it would change, so nobody can confirm it.",
        ));
    }
    Ok(())
}

/// Whether a built sentence has neither text of others nor characters that change how it reads.
///
/// SECURITY: a command must keep such text out of its sentence. This catches one that does not, so
/// that nothing written by an agent or target looks like a statement of the engine.
fn is_own_sentence(input: &Value, action: &Action) -> bool {
    let sentence = action.preview.sentence();
    let repeats = |text: &str| text.len() >= NOTABLE && sentence.contains(text);
    let has_outside_text = holds_text(input, &repeats)
        || action.targets.iter().any(|target| repeats(target))
        || action
            .preview
            .details()
            .iter()
            .any(|detail| repeats(&detail.value.untrusted_content))
        || action
            .differences
            .iter()
            .flat_map(|difference| [&difference.before, &difference.after])
            .flatten()
            .any(|value| repeats(value));
    !has_outside_text
        && sentence.len() <= MAX_SENTENCE
        && !sentence.chars().any(char::is_control)
        && !has_hidden(sentence)
}

/// Whether a string anywhere in the value matches. The JSON parser limits the depth.
fn holds_text(value: &Value, matches: &impl Fn(&str) -> bool) -> bool {
    match value {
        Value::String(text) => matches(text),
        Value::Array(items) => items.iter().any(|item| holds_text(item, matches)),
        Value::Object(fields) => fields
            .iter()
            .any(|(key, value)| matches(key) || holds_text(value, matches)),
        Value::Null | Value::Bool(_) | Value::Number(_) => false,
    }
}

/// The command's own cautions, and those that follow from the shown text.
fn cautions(action: &Action, is_cut: bool) -> Vec<ShownCaution> {
    let names: Vec<&str> = action
        .targets
        .iter()
        .map(String::as_str)
        .chain(
            action
                .differences
                .iter()
                .flat_map(|difference| [&difference.before, &difference.after])
                .flatten()
                .map(String::as_str),
        )
        .collect();
    let has_hidden_text = names.iter().any(|name| has_hidden(name))
        || action
            .preview
            .details()
            .iter()
            .any(|detail| has_hidden(&detail.value.untrusted_content));
    let has_lookalike = names
        .iter()
        .any(|name| has_mixed_letters(name) || name.contains("xn--"));
    let mut all = action.cautions.clone();
    all.extend(
        [
            (has_hidden_text, Caution::HiddenCharacters),
            (has_lookalike, Caution::LookalikeName),
            (is_cut, Caution::LongText),
        ]
        .into_iter()
        .filter_map(|(applies, caution)| applies.then_some(caution)),
    );
    all.sort_unstable();
    all.dedup();
    all.into_iter()
        .map(|kind| ShownCaution {
            kind,
            text: kind.text(),
        })
        .collect()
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
        let size = match &result {
            Ok(Response::Done(reply)) => json_size(&**reply, usize::MAX).unwrap_or(usize::MAX),
            Ok(Response::Waiting(_)) | Err(_) => 0,
        };
        if let Some(key) = &self.key {
            self.inner.operations.finish(key, &result, size);
        }
        self.inner.shared.jobs.finish(&self.job, result, size);
    }
}

#[cfg(test)]
mod tests;
