//! What may be tested, and how fast.

use rawbyte_core::Timestamp;
use rawbyte_gate::{
    Explanation, Outcome as Passed, Query, Target, Verdict,
    explain::{Check, Step},
};

use super::prelude::*;
use crate::{
    engine::{blocking, to_the_end},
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

fn load(engine: &Engine, project: rawbyte_core::id::ProjectId) -> Result<Confirmed, CommandError> {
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

/// Saves the settings first and enforces them after that, so a restart never brings back a wider
/// scope than the person last saw.
async fn change(
    engine: &Arc<Engine>,
    context: &Context,
    edit: impl FnOnce(Confirmed) -> Confirmed + Send + 'static,
) -> Result<Outcome<ScopeOutput>, CommandError> {
    let id = engine.project(context.caller())?.id();
    let actor = context.caller().actor().clone();
    let engine = Arc::clone(engine);
    let (confirmed, closed) = to_the_end(async move {
        let _changing = engine.changing.lock().await;
        let store = Arc::clone(&engine);
        let confirmed = blocking(move || {
            // An unreadable file is replaced by what the person confirms now.
            let old = load(&store, id).unwrap_or_default();
            let new = edit(old);
            new.scope.build()?;
            store.settings.save(id, &new).map_err(|error| {
                store.log.write("the scope was not saved", &error);
                CommandError::before_send(
                    ErrorCode::Internal,
                    "The change could not be saved, so the old scope and limits stay.",
                )
            })?;
            Ok(new)
        })
        .await?;
        let closed = engine.enforce(id, &actor, &confirmed)?;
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

pub(crate) struct Set(pub(crate) Arc<Engine>);

impl Command for Set {
    type Input = ScopeSettings;
    type Work = ScopeSettings;
    type Output = ScopeOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "scope.set",
            "Replace the scope of the project.",
            PermissionClass::Sensitive,
            Risk::Passive,
        )
        .person_only()
        .cannot_undo("Confirm the old scope again instead.")
        .max_input(1024 * 1024)
    }

    async fn prepare(
        &self,
        input: &ScopeSettings,
        _: &Caller,
    ) -> Result<(Action, ScopeSettings), CommandError> {
        input.build()?;
        let sentence = format!(
            "Allow testing by {} rules, except for {} exclusions.",
            input.include.len(),
            input.exclude.len()
        );
        let preview = Preview::new(sentence)
            .detail("Included", input.include.join("\n"))
            .detail("Excluded", input.exclude.join("\n"));
        Ok((Action::new(Effect::ChangeControls, preview), input.clone()))
    }

    async fn run(
        &self,
        scope: ScopeSettings,
        context: Context,
    ) -> Result<Outcome<ScopeOutput>, CommandError> {
        change(&self.0, &context, move |old| Confirmed {
            scope,
            when: Some(Timestamp::now()),
            ..old
        })
        .await
    }
}

pub(crate) struct SetLimits(pub(crate) Arc<Engine>);

impl Command for SetLimits {
    type Input = LimitSettings;
    type Work = LimitSettings;
    type Output = ScopeOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "scope.set_limits",
            "Change how fast targets may be contacted.",
            PermissionClass::Sensitive,
            Risk::Passive,
        )
        .person_only()
        .cannot_undo("Set the old limits again instead.")
    }

    async fn prepare(
        &self,
        input: &LimitSettings,
        _: &Caller,
    ) -> Result<(Action, LimitSettings), CommandError> {
        let limits = rawbyte_gate::Limits::from(*input);
        let sentence = format!(
            "Allow each host {} requests per second, {} at once and {} connections.",
            limits.per_second, limits.at_once, limits.connections
        );
        Ok((
            Action::new(Effect::ChangeControls, Preview::new(sentence)),
            *input,
        ))
    }

    async fn run(
        &self,
        limits: LimitSettings,
        context: Context,
    ) -> Result<Outcome<ScopeOutput>, CommandError> {
        change(&self.0, &context, move |old| Confirmed { limits, ..old }).await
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
