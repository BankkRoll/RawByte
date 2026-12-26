//! What may be tested, and how fast.

use rawbyte_commands::difference::Caution;
use rawbyte_core::{Timestamp, id::ProjectId};
use rawbyte_gate::{
    Explanation, Outcome as Passed, Query, Target, Verdict,
    explain::{Check, Step},
};

use super::prelude::*;
use crate::{
    engine::{blocking, conflict, to_the_end},
    settings::{Confirmed, Kind, LimitSettings, ScopeSettings},
};

/// The confirmed scope and limits.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct ScopeOutput {
    /// What may be tested.
    scope: ScopeSettings,
    /// How fast.
    limits: LimitSettings,
    /// When a person last confirmed the scope. Never, when it is missing.
    confirmed: Option<Timestamp>,
}

impl From<Confirmed> for ScopeOutput {
    fn from(confirmed: Confirmed) -> Self {
        Self {
            scope: confirmed.scope,
            limits: confirmed.limits,
            confirmed: confirmed.when,
        }
    }
}

fn load(engine: &Engine, project: ProjectId) -> Result<Confirmed, CommandError> {
    engine.settings.load(project).map_err(|error| {
        engine
            .log
            .write("the confirmed scope cannot be read", &error);
        CommandError::before_send(
            ErrorCode::Internal,
            "The confirmed scope cannot be read, so nothing is in scope.",
        )
        .with_next("Confirm the scope again.")
    })
}

pub(crate) struct Show(pub(crate) Arc<Engine>);

impl Command for Show {
    type Input = NoInput;
    type Work = ();
    type Output = ScopeOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "scope.show",
            "Show the confirmed scope and limits.",
            PermissionClass::Read,
            Risk::Passive,
        )
    }

    async fn prepare(&self, _: &NoInput, _: &Caller) -> Result<(Action, ()), CommandError> {
        Ok((reading("Show the scope of the project."), ()))
    }

    async fn run(&self, (): (), context: Context) -> Result<Outcome<ScopeOutput>, CommandError> {
        let id = self.0.project(context.caller())?.id();
        let engine = Arc::clone(&self.0);
        let confirmed = blocking(move || load(&engine, id)).await?;
        let summary = if confirmed.when.is_some() {
            "Read the confirmed scope."
        } else {
            "No scope is confirmed, so nothing may be tested."
        };
        Ok(Outcome::new(confirmed.into(), summary))
    }
}

/// What a person confirms: the settings as they were, and as they would be.
#[derive(Clone)]
pub(crate) struct Change {
    /// `None` when the file could not be read. The confirmation then replaces it.
    old: Option<Confirmed>,
    new: Confirmed,
}

impl Change {
    /// Reads the stored settings and applies the change to them.
    async fn prepare(
        engine: &Arc<Engine>,
        caller: &Caller,
        edit: impl FnOnce(Confirmed) -> Confirmed,
    ) -> Result<Self, CommandError> {
        let id = engine.project(caller)?.id();
        let engine = Arc::clone(engine);
        let old = blocking(move || Ok(load(&engine, id).ok())).await?;
        let new = edit(old.clone().unwrap_or_default());
        Ok(Self { old, new })
    }

    fn before(&self) -> Confirmed {
        self.old.clone().unwrap_or_default()
    }

    /// Saves the settings first and enforces them after that, so a restart never brings back a
    /// wider scope than the person last saw.
    async fn run(
        self,
        engine: &Arc<Engine>,
        id: ProjectId,
    ) -> Result<Outcome<ScopeOutput>, CommandError> {
        let engine = Arc::clone(engine);
        let (confirmed, closed) = to_the_end(async move {
            let _changing = engine.changing.lock().await;
            // Another change can have closed the project while this one waited for its turn.
            if !engine.is_open(id) {
                return Err(conflict("This project is not open."));
            }
            let store = Arc::clone(&engine);
            let confirmed = blocking(move || {
                // SECURITY: the person compared the new settings with exactly these. Without this
                // check a change that was confirmed in the meantime would be overwritten unseen.
                if load(&store, id).ok() != self.old {
                    return Err(
                        conflict("The scope or limits changed since you confirmed this.")
                            .with_next("Look at the current scope and change it again."),
                    );
                }
                store.settings.save(id, &self.new).map_err(|error| {
                    store.log.write("the scope was not saved", &error);
                    CommandError::before_send(
                        ErrorCode::Internal,
                        "The change could not be saved, so the old scope and limits stay.",
                    )
                })?;
                Ok(self.new)
            })
            .await?;
            let closed = engine.enforce(id, &CONFIRMED_BY, &confirmed)?;
            Ok((confirmed, closed))
        })
        .await?;
        let outcome = Outcome::new(confirmed.into(), "Changed the scope or limits.");
        Ok(if closed == 0 {
            outcome
        } else {
            outcome.warning(format!(
                "Closed {closed} connections that are no longer in scope."
            ))
        })
    }
}

pub(crate) struct Set(pub(crate) Arc<Engine>);

impl Command for Set {
    type Input = ScopeSettings;
    type Work = Change;
    type Output = ScopeOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "scope.set",
            "Replace the scope of the project.",
            PermissionClass::Sensitive,
            Risk::Passive,
        )
        .tool("scope_set")
        .cannot_undo("Confirm the old scope again instead.")
        .max_input(1024 * 1024)
    }

    async fn prepare(
        &self,
        input: &ScopeSettings,
        caller: &Caller,
    ) -> Result<(Action, Change), CommandError> {
        input.build()?;
        let scope = input.clone();
        let change = Change::prepare(&self.0, caller, |old| Confirmed { scope, ..old }).await?;
        let sentence = format!(
            "Allow testing by {} rules, except for {} exclusions.",
            input.include.len(),
            input.exclude.len()
        );
        let action = Action::new(Effect::ChangeControls, Preview::new(sentence))
            .scope_change(&change.before().scope.text(), &input.text());
        Ok((action, change))
    }

    async fn run(
        &self,
        mut change: Change,
        context: Context,
    ) -> Result<Outcome<ScopeOutput>, CommandError> {
        change.new.when = Some(Timestamp::now());
        change.run(&self.0, context.caller().project()).await
    }
}

pub(crate) struct SetLimits(pub(crate) Arc<Engine>);

impl Command for SetLimits {
    type Input = LimitSettings;
    type Work = Change;
    type Output = ScopeOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "scope.set_limits",
            "Change how fast targets may be contacted.",
            PermissionClass::Sensitive,
            Risk::Passive,
        )
        .tool("scope_set_limits")
        .cannot_undo("Set the old limits again instead.")
    }

    async fn prepare(
        &self,
        input: &LimitSettings,
        caller: &Caller,
    ) -> Result<(Action, Change), CommandError> {
        let limits = *input;
        let change = Change::prepare(&self.0, caller, |old| Confirmed { limits, ..old }).await?;
        let before = change.before().limits;
        let sentence = "Change how fast targets may be contacted.";
        let mut action = Action::new(Effect::ChangeControls, Preview::new(sentence))
            // The answer belongs to all old limits, also to those that stay the same.
            .body(format!("{before:?}"))
            .tightens(input.is_within(&before));
        for (label, old, new) in before.compare(input) {
            action = action.difference(Difference::changed(label, old, new));
        }
        if !input.is_within(&before) {
            action = action.caution(Caution::LimitRaised);
        }
        Ok((action, change))
    }

    async fn run(
        &self,
        change: Change,
        context: Context,
    ) -> Result<Outcome<ScopeOutput>, CommandError> {
        change.run(&self.0, context.caller().project()).await
    }
}

/// Input of the scope test.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ExplainInput {
    /// Address of the request, such as `https://app.example/api`.
    url: String,
    /// Kind of test. A single manual request when left out.
    #[serde(default)]
    kind: Kind,
}

/// Every check of the gate for one request.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct ExplainOutput {
    /// The target after normalization.
    target: String,
    /// The overall answer. It is `unknown` when nothing blocks the request so far, because its
    /// address is only looked up when it is really sent.
    verdict: Answer,
    /// Checks in the order in which the gate runs them.
    checks: Vec<ExplainedCheck>,
}

/// The overall answer.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Answer {
    Allowed,
    Blocked,
    Unknown,
}

/// One check.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct ExplainedCheck {
    /// Which check.
    step: CheckStep,
    /// How it ended.
    outcome: CheckOutcome,
    /// The rule that decided it, as written.
    rule: Option<String>,
    /// Why it blocked or did not run.
    reason: Option<String>,
}

/// A check of the gate.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CheckStep {
    StopSwitch,
    Expiry,
    TestingHours,
    Exclusions,
    Inclusions,
    TestKind,
    Limits,
    Lookup,
    Address,
}

/// How a check ended.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CheckOutcome {
    Passed,
    Blocked,
    NotChecked,
}

impl From<Explanation> for ExplainOutput {
    fn from(explanation: Explanation) -> Self {
        Self {
            target: explanation.target,
            verdict: match explanation.verdict {
                Verdict::Allowed => Answer::Allowed,
                Verdict::Blocked => Answer::Blocked,
                Verdict::Unknown => Answer::Unknown,
            },
            checks: explanation
                .checks
                .into_iter()
                .map(ExplainedCheck::from)
                .collect(),
        }
    }
}

impl From<Check> for ExplainedCheck {
    fn from(check: Check) -> Self {
        Self {
            step: match check.step {
                Step::StopSwitch => CheckStep::StopSwitch,
                Step::Expiry => CheckStep::Expiry,
                Step::TestingHours => CheckStep::TestingHours,
                Step::Exclusions => CheckStep::Exclusions,
                Step::Inclusions => CheckStep::Inclusions,
                Step::TestKind => CheckStep::TestKind,
                Step::Limits => CheckStep::Limits,
                Step::Lookup => CheckStep::Lookup,
                Step::Address => CheckStep::Address,
            },
            outcome: match check.outcome {
                Passed::Passed => CheckOutcome::Passed,
                Passed::Blocked => CheckOutcome::Blocked,
                Passed::NotChecked => CheckOutcome::NotChecked,
            },
            rule: check.rule,
            reason: check.reason,
        }
    }
}

pub(crate) struct Explain(pub(crate) Arc<Engine>);

impl Command for Explain {
    type Input = ExplainInput;
    type Work = Query;
    type Output = ExplainOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "scope.explain",
            "Show whether a request would be allowed, and by which rule. It sends nothing.",
            PermissionClass::Read,
            Risk::Passive,
        )
        .tool("scope_explain")
    }

    async fn prepare(
        &self,
        input: &ExplainInput,
        _: &Caller,
    ) -> Result<(Action, Query), CommandError> {
        let (target, path) = Target::from_url(&input.url)
            .map_err(|error| invalid(format!("The address cannot be used: {error}.")))?;
        let action = Action::new(
            Effect::ReadProject,
            Preview::new("Check a request against the scope without sending it.")
                .detail("Address", &input.url),
        );
        // A lookup would contact a name server, which a command that only reads must not do.
        let query = Query {
            target,
            path: Some(path),
            kind: input.kind.into(),
            lookup: false,
        };
        Ok((action, query))
    }

    async fn run(
        &self,
        query: Query,
        context: Context,
    ) -> Result<Outcome<ExplainOutput>, CommandError> {
        self.0.project(context.caller())?;
        let output = ExplainOutput::from(self.0.controls.explain(&query).await);
        let summary = match output.verdict {
            Answer::Allowed | Answer::Unknown => "The scope allows the request.",
            Answer::Blocked => "The request would be blocked.",
        };
        Ok(Outcome::new(output, summary))
    }
}

#[cfg(test)]
mod tests {
    use rawbyte_core::{Actor, ErrorCode};

    use super::{Change, Confirmed};
    use crate::commands::tests::World;

    /// The command layer compares once more before it runs a command. This is about a change that
    /// is confirmed after that.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_scope_that_changed_since_is_not_overwritten() {
        let world = World::new().await;
        let person = rawbyte_commands::Caller::new(Actor::User, world.project);
        let prepare = |host: &'static str| {
            Change::prepare(&world.engine, &person, |old| {
                let mut new = old;
                new.scope.include = vec![host.to_owned()];
                new
            })
        };
        let (late, first) = (prepare("late.example"), prepare("first.example"));
        let (late, first) = (late.await.unwrap(), first.await.unwrap());
        first.run(&world.engine, world.project).await.unwrap();
        let error = late.run(&world.engine, world.project).await.err().unwrap();
        assert_eq!(error.code, ErrorCode::Conflict);
        let kept: Confirmed = world.engine.settings.load(world.project).unwrap();
        assert_eq!(kept.scope.include, ["first.example"]);
    }
}
