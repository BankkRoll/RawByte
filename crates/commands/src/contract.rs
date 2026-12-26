//! Contract tests that every registered command must pass.
//!
//! An app calls [`verify`] in a test with its full registry and one [`Case`] per command. A command
//! without a case fails, so nothing can be added without coverage. Each check gets a fresh
//! [`Fixture`], so one check cannot hide the effect of another.
//!
//! ```ignore
//! #[tokio::test]
//! async fn every_command_keeps_its_contract() {
//!     rawbyte_commands::contract::verify(build_fixture).await.unwrap();
//! }
//! ```

use std::{
    fmt,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use rawbyte_core::{
    Actor, AgentMode, ErrorCode, PermissionClass,
    id::{ProjectId, RunId},
};
use serde_json::{Value, json};

use crate::{
    Call, Caller, Definition, Effect, Executor, Limits, Outlook, Parts, Policy, Redact,
    RedactError, Registry, Reply, Response, Shared, Undo,
    activity::{ActivitySink, Entry, Head, SinkError, Verifier},
    decision::records_first,
    history::Direction,
    lock,
};

/// Longest time that a cancelled command may take to stop.
const STOP_LIMIT: Duration = Duration::from_secs(1);

type Observe = Box<dyn Fn() -> Value + Send + Sync>;

/// One valid use of a command.
pub struct Case {
    command: &'static str,
    input: Value,
    before: Vec<(&'static str, Value)>,
    observe: Observe,
}

impl Case {
    /// Describes a valid use.
    ///
    /// `observe` returns everything the command could change: the stored items for a local change,
    /// the requests a test server received for one that sends.
    pub fn new(
        command: &'static str,
        input: Value,
        observe: impl Fn() -> Value + Send + Sync + 'static,
    ) -> Self {
        Self {
            command,
            input,
            before: Vec::new(),
            observe: Box::new(observe),
        }
    }

    /// Runs another command first, as a person.
    #[must_use]
    pub fn after(mut self, command: &'static str, input: Value) -> Self {
        self.before.push((command, input));
        self
    }
}

/// A fresh set of commands with their own test data.
pub struct Fixture {
    /// Commands under test.
    pub registry: Registry,
    /// The state that those commands were created with.
    pub shared: Shared,
    /// Project that every call is made for.
    pub project: ProjectId,
    /// One case per command.
    pub cases: Vec<Case>,
}

/// A broken promise.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    /// Command name.
    pub command: String,
    /// What was checked.
    pub check: &'static str,
    /// What went wrong.
    pub problem: String,
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}: {}", self.command, self.check, self.problem)
    }
}

type Check = Result<(), String>;

/// Checks every command and returns everything that is wrong.
///
/// For each one it checks the schema, permission class, preview, activity entries, a failing
/// record, cancellation and undo. It needs a Tokio runtime with time enabled.
pub async fn verify(build: impl Fn() -> Fixture) -> Result<(), Vec<Violation>> {
    let fixture = build();
    let definitions: Vec<_> = fixture
        .registry
        .all()
        .map(|command| command.definition().clone())
        .collect();
    let mut violations = Vec::new();
    for case in &fixture.cases {
        if !definitions
            .iter()
            .any(|definition| definition.name == case.command)
        {
            violations.push(Violation {
                command: case.command.to_owned(),
                check: "coverage",
                problem: "the case names a command that is not registered".to_owned(),
            });
        }
    }
    for definition in &definitions {
        let mut report = |check, result: Check| {
            if let Err(problem) = result {
                violations.push(Violation {
                    command: definition.name.to_owned(),
                    check,
                    problem,
                });
            }
        };
        let world = || World::new(build(), definition);
        if world().is_none() {
            report("coverage", Err("there is no contract case".to_owned()));
            continue;
        }
        macro_rules! check {
            ($($name:literal => $check:ident),+ $(,)?) => {$(
                if let Some(world) = world() {
                    let result = match world.set_up().await {
                        Ok(()) => world.$check().await,
                        Err(problem) => Err(problem),
                    };
                    report($name, result);
                }
            )+};
        }
        check! {
            "schema" => schema,
            "permission class" => class,
            "preview" => preview,
            "activity" => activity,
            "failing record" => failing_record,
            "cancellation" => cancellation,
            "undo" => undo,
        }
    }
    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations)
    }
}

struct OpenPolicy(Mutex<AgentMode>);

impl Policy for OpenPolicy {
    fn mode(&self, _: &Caller) -> AgentMode {
        *lock(&self.0)
    }

    fn may_use(&self, _: &Caller, _: &Definition) -> bool {
        true
    }

    fn in_scope(&self, _: ProjectId, _: &str) -> bool {
        true
    }
}

struct NoSecrets;

impl Redact for NoSecrets {
    fn redact(&self, _: ProjectId, text: &str) -> Result<String, RedactError> {
        Ok(text.to_owned())
    }
}

#[derive(Default)]
struct Log {
    entries: Mutex<Vec<Entry>>,
    failing: AtomicBool,
}

impl ActivitySink for Log {
    fn head(&self, _: ProjectId) -> Result<Option<Head>, SinkError> {
        Ok(lock(&self.entries).last().map(|entry| Head {
            sequence: entry.sequence,
            hash: entry.hash,
        }))
    }

    fn append(&self, entry: &Entry) -> Result<(), SinkError> {
        if self.failing.load(Ordering::SeqCst) {
            return Err(SinkError);
        }
        lock(&self.entries).push(entry.clone());
        Ok(())
    }
}

struct World {
    executor: Executor,
    policy: Arc<OpenPolicy>,
    log: Arc<Log>,
    definition: Definition,
    case: Case,
    project: ProjectId,
}

fn ensure(holds: bool, problem: &str) -> Check {
    if holds {
        Ok(())
    } else {
        Err(problem.to_owned())
    }
}

impl World {
    fn new(fixture: Fixture, definition: &Definition) -> Option<Self> {
        let case = fixture
            .cases
            .into_iter()
            .find(|case| case.command == definition.name)?;
        let policy = Arc::new(OpenPolicy(Mutex::new(AgentMode::Ask)));
        let log = Arc::new(Log::default());
        let executor = Executor::new(Parts {
            registry: fixture.registry,
            shared: fixture.shared,
            policy: Arc::<OpenPolicy>::clone(&policy),
            redactor: Arc::new(NoSecrets),
            sink: Arc::<Log>::clone(&log),
            limits: Limits {
                grace: STOP_LIMIT,
                ..Limits::default()
            },
        });
        Some(Self {
            executor,
            policy,
            log,
            definition: definition.clone(),
            case,
            project: fixture.project,
        })
    }

    async fn set_up(&self) -> Check {
        for (command, input) in &self.case.before {
            let call = Call::new(self.person(), *command, input.to_string());
            self.executor
                .call(call)
                .await
                .map_err(|error| format!("the step {command} before it failed: {error}"))?;
        }
        lock(&self.log.entries).clear();
        Ok(())
    }

    fn person(&self) -> Caller {
        Caller::new(Actor::User, self.project)
    }

    fn agent(&self) -> Caller {
        Caller::new(Actor::Agent { run: RunId::new() }, self.project)
    }

    fn call(&self, caller: Caller) -> Call {
        Call::new(caller, self.definition.name, self.case.input.to_string())
    }

    fn observe(&self) -> Value {
        (self.case.observe)()
    }

    async fn succeed(&self) -> Result<Arc<Reply>, String> {
        match self.executor.call(self.call(self.person())).await {
            Ok(Response::Done(reply)) => Ok(reply),
            Ok(Response::Waiting(_)) => Err("a person was asked for their own action".to_owned()),
            Err(error) => Err(format!("the case does not succeed: {error}")),
        }
    }

    async fn schema(&self) -> Check {
        let mut unknown = self.case.input.clone();
        unknown
            .as_object_mut()
            .ok_or("the input is not an object")?
            .insert("rawbyte_unknown_field".to_owned(), json!(1));
        for input in [unknown, json!([]), json!("text")] {
            let call = Call::new(self.person(), self.definition.name, input.to_string());
            let code = self.executor.call(call).await.err().map(|error| error.code);
            ensure(
                code == Some(ErrorCode::InvalidInput),
                "invalid input was not refused as invalid",
            )?;
        }
        let reply = self.succeed().await?;
        let caller = self.person();
        let schema = self
            .executor
            .commands(&caller)
            .find(|command| command.definition().name == self.definition.name)
            .map_or(Value::Null, |command| command.output_schema().clone());
        let data = reply
            .data
            .as_object()
            .ok_or("the output is not an object")?;
        let known = |name: &str| schema.pointer("/properties").and_then(|all| all.get(name));
        ensure(
            data.keys().all(|name| known(name).is_some()),
            "the output has a field that its schema does not list",
        )?;
        let required = schema.get("required").and_then(Value::as_array);
        ensure(
            required
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .all(|name| data.contains_key(name)),
            "the output misses a required field",
        )
    }

    async fn class(&self) -> Check {
        let before = self.observe();
        for mode in [
            AgentMode::Off,
            AgentMode::Watch,
            AgentMode::Ask,
            AgentMode::AutoInScope,
        ] {
            *lock(&self.policy.0) = mode;
            let forecast = self.executor.forecast(&self.call(self.agent())).await;
            let class = self.definition.class;
            let fits = if self.definition.person_only || self.definition.tool.is_none() {
                forecast.is_err_and(|error| error.code == ErrorCode::UnknownCommand)
            } else {
                let own_job = forecast
                    .as_ref()
                    .is_ok_and(|forecast| forecast.action.effect == Effect::StopOwnJob.name());
                match (mode, forecast.map(|forecast| forecast.outlook)) {
                    (AgentMode::Off, result) => result.is_err(),
                    (_, Ok(Outlook::Allow)) => {
                        class == PermissionClass::Read
                            || own_job
                            || (class == PermissionClass::Write
                                && mode != AgentMode::Watch
                                && !matches!(self.definition.undo, Undo::Impossible { .. }))
                    }
                    (_, Ok(Outlook::Ask { .. })) => {
                        class != PermissionClass::Read
                            && (mode != AgentMode::Watch || class != PermissionClass::Send)
                    }
                    (_, Ok(Outlook::Refuse { .. })) => records_first(class),
                    // An agent that changed nothing has nothing to undo. A class that the mode
                    // never allows is refused before the command describes its action.
                    (_, Err(error)) => {
                        (self.definition.undo == Undo::Reverses
                            && error.code == ErrorCode::NotFound)
                            || (records_first(class) && error.code == ErrorCode::PermissionDenied)
                    }
                }
            };
            ensure(
                fits,
                &format!("the decision in {mode:?} mode does not fit the class"),
            )?;
        }
        ensure(before == self.observe(), "a forecast changed something")
    }

    async fn preview(&self) -> Check {
        let call = self.call(self.person());
        let first = self
            .executor
            .forecast(&call)
            .await
            .map_err(|error| error.to_string())?
            .action;
        let second = self
            .executor
            .forecast(&call)
            .await
            .map_err(|error| error.to_string())?
            .action;
        ensure(!first.sentence.as_str().trim().is_empty(), "it is empty")?;
        ensure(
            first == second,
            "it differs between two identical calls, so no approval can match",
        )?;
        ensure(
            first.undo_note.is_some() == matches!(self.definition.undo, Undo::Impossible { .. }),
            "it does not say correctly whether the action can be undone",
        )
    }

    async fn activity(&self) -> Check {
        let first = self.records_first().await?;
        let before = self.observe();
        let reply = self.succeed().await?;
        let changed = before != self.observe();
        match self.definition.class {
            PermissionClass::Read => ensure(!changed, "a Read command changed something")?,
            PermissionClass::Sensitive => {}
            _ => ensure(changed, "the case does not show any effect")?,
        }
        let expected: &[&str] = if first {
            &["started", "finished"]
        } else {
            &["completed"]
        };
        ensure(self.phases() == expected, "the entries are not as required")?;
        let entries = lock(&self.log.entries).clone();
        ensure(
            entries
                .iter()
                .all(|entry| entry.action == reply.action && entry.command == self.definition.name),
            "an entry names another action",
        )?;
        if self.case.before.is_empty() {
            let mut verifier = Verifier::new(self.project, None);
            for entry in &entries {
                verifier.push(entry).map_err(|error| error.to_string())?;
            }
        }
        Ok(())
    }

    /// Whether the case needs an entry before it acts. Taking a permission back does not.
    async fn records_first(&self) -> Result<bool, String> {
        let forecast = self.executor.forecast(&self.call(self.person())).await;
        let action = forecast.map_err(|error| error.to_string())?.action;
        let takes_back = action.tightens
            && [Effect::ChangeControls.name(), Effect::AnswerPerson.name()]
                .contains(&action.effect);
        Ok(records_first(self.definition.class) && !takes_back)
    }

    fn phases(&self) -> Vec<String> {
        lock(&self.log.entries)
            .iter()
            .filter_map(|entry| serde_json::from_str::<Value>(&entry.body).ok())
            .filter_map(|body| Some(body.get("phase")?.as_str()?.to_owned()))
            .collect()
    }

    async fn failing_record(&self) -> Check {
        let first = self.records_first().await?;
        self.log.failing.store(true, Ordering::SeqCst);
        let before = self.observe();
        let result = self.executor.call(self.call(self.person())).await;
        if first {
            ensure(result.is_err(), "it ran without an activity entry")?;
            ensure(
                before == self.observe(),
                "it had an effect without an activity entry",
            )
        } else {
            let warned = matches!(&result, Ok(Response::Done(reply)) if !reply.warnings.is_empty());
            ensure(warned, "the missing entry was not reported")
        }
    }

    async fn cancellation(&self) -> Check {
        let job = self
            .executor
            .start(self.call(self.person()))
            .map_err(|error| error.to_string())?;
        job.started().await;
        job.cancel();
        // Three times the grace: to stop by itself, to be dropped, and to store the entry.
        let result = tokio::time::timeout(STOP_LIMIT.saturating_mul(3), job.result()).await;
        ensure(result.is_ok(), "it did not stop")?;
        ensure(!job.was_forced(), "it ignored the request to stop")?;
        ensure(
            matches!(
                self.phases().last().map(String::as_str),
                Some("finished" | "completed")
            ),
            "its end was not recorded",
        )
    }

    async fn undo(&self) -> Check {
        if self.definition.undo != Undo::Supported {
            return Ok(());
        }
        let before = self.observe();
        let reply = self.succeed().await?;
        let after = self.observe();
        let history = &self.executor.shared().history;
        for (direction, expected, problem) in [
            (Direction::Undo, &before, "undo does not restore the state"),
            (Direction::Redo, &after, "redo does not repeat the change"),
        ] {
            history
                .apply(&self.person(), direction, reply.action)
                .await
                .map_err(|error| format!("{direction:?} failed: {error}"))?;
            ensure(expected == &self.observe(), problem)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
