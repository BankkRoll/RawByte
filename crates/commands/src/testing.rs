//! Stand-ins for the parts that the engine provides.

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

use rawbyte_core::{
    Actor, AgentMode, CommandError, ErrorCode, PermissionClass, Risk,
    id::{ProjectId, RunId},
};
use rawbyte_secrets::{AccessLog, AccessReason, Label, Redactor, Secret};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Notify;

use crate::{
    Action, Caller, Command, Context, Definition, Effect, Executor, Limits, Outcome, Parts, Policy,
    Preview, Redact, RedactError, Registry, Shared,
    activity::{ActivitySink, Entry, Head, SinkError},
    lock,
    rule::Place,
};

pub(crate) const SECRET: &str = "hunter2-secret";

struct NoLog;

impl AccessLog for NoLog {
    fn record(&self, _: &Label, _: AccessReason) {}
}

/// Knows one secret, `{{admin.token}}`.
pub(crate) fn redactor() -> Redactor {
    let secret = Secret::new(Label::new("admin", "token").unwrap(), SECRET.into());
    Redactor::new([&secret], &NoLog).unwrap()
}

/// A redactor that can be broken.
pub(crate) struct TestRedactor {
    inner: Redactor,
    pub(crate) broken: AtomicBool,
}

impl Redact for TestRedactor {
    fn redact(&self, project: ProjectId, text: &str) -> Result<String, RedactError> {
        if self.broken.load(Ordering::SeqCst) {
            Err(RedactError)
        } else {
            Redact::redact(&self.inner, project, text)
        }
    }
}

/// Answers that a test can change at any moment. Targets that start with `in` are in scope.
pub(crate) struct TestPolicy {
    pub(crate) mode: Mutex<AgentMode>,
    pub(crate) scope_open: AtomicBool,
    pub(crate) revoked: AtomicBool,
    pub(crate) denial_of_service: AtomicBool,
    pub(crate) stopped: AtomicBool,
    pub(crate) asks_person: AtomicBool,
    pub(crate) hidden: Mutex<Vec<&'static str>>,
}

impl Policy for TestPolicy {
    fn mode(&self, _: &Caller) -> AgentMode {
        *lock(&self.mode)
    }

    fn may_use(&self, _: &Caller, definition: &Definition) -> bool {
        !self.revoked.load(Ordering::SeqCst) && !lock(&self.hidden).contains(&definition.name)
    }

    fn in_scope(&self, _: ProjectId, target: &str) -> bool {
        self.scope_open.load(Ordering::SeqCst) && target.starts_with("in")
    }

    fn allows_denial_of_service(&self, _: ProjectId) -> bool {
        self.denial_of_service.load(Ordering::SeqCst)
    }

    fn place(&self, target: &str) -> Option<Place> {
        let host = target.split('/').next()?;
        format!("https://{host}:443").parse().ok()
    }

    fn reach(&self, rule: &str) -> Option<String> {
        (!rule.contains(' ')).then(|| format!("reach of {rule}"))
    }

    fn is_stopped(&self, _: ProjectId) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    fn confirms_own_changes(&self) -> bool {
        self.asks_person.load(Ordering::SeqCst)
    }
}

/// Keeps entries in memory and fails on request.
#[derive(Default)]
pub(crate) struct MemorySink {
    pub(crate) entries: Mutex<Vec<Entry>>,
    pub(crate) failing: AtomicBool,
    /// Number of further entries to accept before failing. Zero means no such limit.
    pub(crate) accept: AtomicUsize,
    /// Runs inside `append`, to act while an entry is being stored.
    pub(crate) during_append: Mutex<Option<Box<dyn FnMut() + Send>>>,
}

impl MemorySink {
    pub(crate) fn bodies(&self) -> Vec<Value> {
        lock(&self.entries)
            .iter()
            .map(|entry| serde_json::from_str(&entry.body).unwrap())
            .collect()
    }

    pub(crate) fn phases(&self) -> Vec<String> {
        self.bodies()
            .iter()
            .map(|body| body["phase"].as_str().unwrap().to_owned())
            .collect()
    }
}

impl ActivitySink for MemorySink {
    fn head(&self, project: ProjectId) -> Result<Option<Head>, SinkError> {
        Ok(lock(&self.entries)
            .iter()
            .rev()
            .find(|entry| entry.project == project)
            .map(|entry| Head {
                sequence: entry.sequence,
                hash: entry.hash,
            }))
    }

    fn append(&self, entry: &Entry) -> Result<(), SinkError> {
        if let Some(action) = &mut *lock(&self.during_append) {
            action();
        }
        if self.failing.load(Ordering::SeqCst) {
            return Err(SinkError);
        }
        if self.accept.load(Ordering::SeqCst) > 0 && self.accept.fetch_sub(1, Ordering::SeqCst) == 1
        {
            self.failing.store(true, Ordering::SeqCst);
        }
        lock(&self.entries).push(entry.clone());
        Ok(())
    }
}

/// An executor with everything a test may want to change.
pub(crate) struct World {
    pub(crate) executor: Executor,
    pub(crate) policy: Arc<TestPolicy>,
    pub(crate) redactor: Arc<TestRedactor>,
    pub(crate) sink: Arc<MemorySink>,
    pub(crate) project: ProjectId,
}

impl World {
    pub(crate) fn new(register: impl FnOnce(&mut Registry, &Shared)) -> Self {
        Self::with_limits(Limits::default(), register)
    }

    pub(crate) fn with_limits(
        limits: Limits,
        register: impl FnOnce(&mut Registry, &Shared),
    ) -> Self {
        let policy = Arc::new(TestPolicy {
            mode: Mutex::new(AgentMode::Ask),
            scope_open: AtomicBool::new(true),
            revoked: AtomicBool::new(false),
            denial_of_service: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
            asks_person: AtomicBool::new(false),
            hidden: Mutex::default(),
        });
        let redactor = Arc::new(TestRedactor {
            inner: redactor(),
            broken: AtomicBool::new(false),
        });
        let sink = Arc::new(MemorySink::default());
        let shared = Shared::default();
        let mut registry = Registry::new();
        register(&mut registry, &shared);
        let executor = Executor::new(Parts {
            registry,
            shared,
            policy: Arc::<TestPolicy>::clone(&policy),
            redactor: Arc::<TestRedactor>::clone(&redactor),
            sink: Arc::<MemorySink>::clone(&sink),
            limits,
        });
        Self {
            executor,
            policy,
            redactor,
            sink,
            project: ProjectId::new(),
        }
    }

    pub(crate) fn person(&self) -> Caller {
        Caller::new(Actor::User, self.project)
    }

    pub(crate) fn agent(&self) -> Caller {
        Caller::new(Actor::Agent { run: RunId::new() }, self.project)
    }

    pub(crate) fn set_mode(&self, mode: AgentMode) {
        *lock(&self.policy.mode) = mode;
    }
}

/// Input of [`Probe`].
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProbeInput {
    pub(crate) text: Option<String>,
    pub(crate) count: Option<u32>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct ProbeOutput {
    pub(crate) run: usize,
}

/// What a [`Probe`] does when it runs.
#[derive(Clone)]
pub(crate) enum Behavior {
    Return,
    /// Waits for the test, then returns.
    WaitFor(Arc<Notify>),
    /// Stops when asked.
    UntilCancelled,
    /// Never stops by itself.
    Hang,
    Panic,
    Fail(CommandError),
}

type Describe = Arc<dyn Fn(&ProbeInput) -> Action + Send + Sync>;

/// A command whose every part a test can choose.
#[derive(Clone)]
pub(crate) struct Probe {
    pub(crate) definition: Definition,
    pub(crate) describe: Describe,
    pub(crate) behavior: Behavior,
    /// Never finishes describing the action.
    pub(crate) stuck: bool,
    /// Times that `run` was entered.
    pub(crate) runs: Arc<AtomicUsize>,
    /// Runs that still hold their resource.
    pub(crate) held: Arc<AtomicUsize>,
}

struct Held(Arc<AtomicUsize>);

impl Drop for Held {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Probe {
    pub(crate) fn new(
        definition: Definition,
        describe: impl Fn(&ProbeInput) -> Action + Send + Sync + 'static,
    ) -> Self {
        let mut definition = definition;
        if definition.tool.is_none() && !definition.person_only {
            definition.tool = Some(definition.name.replace('.', "_").leak());
        }
        Self {
            definition,
            describe: Arc::new(describe),
            behavior: Behavior::Return,
            stuck: false,
            runs: Arc::default(),
            held: Arc::default(),
        }
    }

    pub(crate) fn read() -> Self {
        let definition =
            Definition::new("test.read", "Reads.", PermissionClass::Read, Risk::Passive);
        Self::new(definition, |_| {
            Action::new(Effect::ReadProject, Preview::new("Read one item."))
        })
    }

    /// Sends `text` to `in-target`.
    pub(crate) fn send() -> Self {
        let definition = Definition::new("test.send", "Sends.", PermissionClass::Send, Risk::Low);
        Self::new(definition, |input| {
            let text = input.text.clone().unwrap_or_default();
            Action::new(
                Effect::SendRead,
                Preview::new("Send one request.").detail("Body", &text),
            )
            .target("in-target")
            .body(text)
            .requests(input.count.unwrap_or(1))
        })
    }

    pub(crate) fn behaves(mut self, behavior: Behavior) -> Self {
        self.behavior = behavior;
        self
    }

    pub(crate) fn runs(&self) -> usize {
        self.runs.load(Ordering::SeqCst)
    }
}

impl Command for Probe {
    type Input = ProbeInput;
    type Work = ();
    type Output = ProbeOutput;

    fn definition(&self) -> Definition {
        self.definition.clone()
    }

    fn prepare(
        &self,
        input: &ProbeInput,
        _: &Caller,
    ) -> impl Future<Output = Result<(Action, ()), CommandError>> + Send {
        let input = ProbeInput {
            text: input.text.clone(),
            count: input.count,
        };
        // Called inside the future, as a real command would, so a panic happens there too.
        async move {
            if self.stuck {
                std::future::pending::<()>().await;
            }
            Ok(((self.describe)(&input), ()))
        }
    }

    async fn run(&self, (): (), context: Context) -> Result<Outcome<ProbeOutput>, CommandError> {
        let run = self.runs.fetch_add(1, Ordering::SeqCst).saturating_add(1);
        self.held.fetch_add(1, Ordering::SeqCst);
        let _held = Held(Arc::clone(&self.held));
        match &self.behavior {
            Behavior::Return => {}
            Behavior::WaitFor(ready) => ready.notified().await,
            Behavior::UntilCancelled => {
                context.cancelled().await;
                return Err(CommandError::before_send(
                    ErrorCode::Cancelled,
                    "Stopped by itself.",
                ));
            }
            Behavior::Hang => std::future::pending().await,
            Behavior::Panic => panic!("deliberate"),
            Behavior::Fail(error) => return Err(error.clone()),
        }
        Ok(Outcome::new(ProbeOutput { run }, "Finished."))
    }
}
