//! The helper must accept good commands and name each kind of broken one.

use std::{
    future::ready,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use rawbyte_core::{
    CommandError, ErrorCode, PermissionClass, Risk,
    id::{FindingId, ProjectId},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Case, Fixture, Violation, verify};
use crate::{
    Action, BoxFuture, Caller, Command, Context, Definition, Effect, ObjectId, Outcome, Preview,
    Registry, Shared,
    difference::Difference,
    history::{
        Change, Direction, ItemChange, RedoCommand, ReverseError, Reversible, UndoCommand, Version,
    },
    lock,
};

/// How a command breaks its promise.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fault {
    None,
    ReadsAndWrites,
    ChangingPreview,
    EmptyPreview,
    NoUndo,
    WrongUndo,
    IgnoresCancel,
    HiddenField,
    NoEffect,
}

#[derive(Default)]
struct Store {
    text: Mutex<String>,
    version: AtomicU64,
}

impl Store {
    fn set(&self, text: &str) -> Version {
        text.clone_into(&mut lock(&self.text));
        self.version.fetch_add(1, Ordering::SeqCst);
        self.version()
    }

    fn version(&self) -> Version {
        Version::new(self.version.load(Ordering::SeqCst).to_string())
    }
}

struct Restore {
    store: Arc<Store>,
    before: String,
    after: String,
}

impl Reversible for Restore {
    fn apply<'a>(
        &'a self,
        direction: Direction,
        expected: &'a [Version],
    ) -> BoxFuture<'a, Result<Vec<Version>, ReverseError>> {
        Box::pin(async move {
            if expected != [self.store.version()] {
                return Err(ReverseError::Failed);
            }
            let text = match direction {
                Direction::Undo => &self.before,
                Direction::Redo => &self.after,
            };
            Ok(vec![self.store.set(text)])
        })
    }
}

struct Sample {
    class: PermissionClass,
    store: Arc<Store>,
    fault: Fault,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Input {
    text: String,
}

#[derive(Serialize, JsonSchema)]
struct Output {
    text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    extra: Option<u8>,
}

impl Command for Sample {
    type Input = Input;
    type Work = String;
    type Output = Output;

    fn definition(&self) -> Definition {
        match self.class {
            PermissionClass::Read => {
                Definition::new("test.read", "Reads.", self.class, Risk::Passive)
            }
            PermissionClass::Write => {
                Definition::new("test.write", "Writes.", self.class, Risk::Passive)
            }
            PermissionClass::Send => Definition::new("test.send", "Sends.", self.class, Risk::Low),
            PermissionClass::Sensitive => {
                Definition::new("test.control", "Changes a control.", self.class, Risk::Low)
                    .person_only()
            }
            PermissionClass::Destructive => {
                Definition::new("test.delete", "Deletes.", self.class, Risk::Low)
            }
        }
    }

    fn prepare(
        &self,
        input: &Input,
        _: &Caller,
    ) -> impl Future<Output = Result<(Action, String), CommandError>> + Send {
        let effect = match self.class {
            PermissionClass::Read => Effect::ReadProject,
            PermissionClass::Write => Effect::ChangeLocal,
            PermissionClass::Send => Effect::SendRead,
            PermissionClass::Sensitive => Effect::ChangeControls,
            PermissionClass::Destructive => Effect::DeleteForGood,
        };
        let preview = match self.fault {
            Fault::ChangingPreview => Preview::new(format!("Act {}.", FindingId::new())),
            Fault::EmptyPreview => Preview::new(" "),
            _ => Preview::new("Act.").detail("Text", &input.text),
        };
        let action = Action::new(effect, preview)
            .target("in")
            .difference(Difference::changed("Text", "", &input.text));
        ready(Ok((action, input.text.clone())))
    }

    async fn run(&self, text: String, context: Context) -> Result<Outcome<Output>, CommandError> {
        if self.fault == Fault::IgnoresCancel {
            std::future::pending::<()>().await;
        }
        let output = Output {
            text: text.clone(),
            extra: (self.fault == Fault::HiddenField).then_some(1),
        };
        let mut outcome = Outcome::new(output, "Done.");
        let writes = match self.class {
            PermissionClass::Read => self.fault == Fault::ReadsAndWrites,
            _ => self.fault != Fault::NoEffect,
        };
        if context.is_cancelled() {
            return Err(CommandError::before_send(ErrorCode::Cancelled, "Stopped."));
        }
        if writes {
            let before = lock(&self.store.text).clone();
            let old = self.store.version();
            let new = self.store.set(&text);
            if self.class == PermissionClass::Write && self.fault != Fault::NoUndo {
                let item: ObjectId = FindingId::new().into();
                outcome = outcome.object(FindingId::new()).change(Change::new(
                    vec![ItemChange {
                        item,
                        before: old,
                        after: new,
                    }],
                    Restore {
                        store: Arc::clone(&self.store),
                        before: if self.fault == Fault::WrongUndo {
                            "wrong".to_owned()
                        } else {
                            before
                        },
                        after: text,
                    },
                ));
            }
        }
        Ok(outcome)
    }
}

fn fixture(faulty: PermissionClass, fault: Fault) -> Fixture {
    let store = Arc::new(Store::default());
    let shared = Shared::default();
    let mut registry = Registry::new();
    let mut cases = Vec::new();
    let observe = |store: &Arc<Store>| {
        let store = Arc::clone(store);
        move || Value::from(lock(&store.text).clone())
    };
    for class in PermissionClass::ALL {
        let sample = Sample {
            class,
            store: Arc::clone(&store),
            fault: if class == faulty { fault } else { Fault::None },
        };
        cases.push(Case::new(
            sample.definition().name,
            json!({"text": "new"}),
            observe(&store),
        ));
        registry.register(sample).unwrap();
    }
    let write = json!({"text": "first"});
    registry
        .register(UndoCommand::new(Arc::clone(&shared.history)))
        .unwrap();
    registry
        .register(RedoCommand::new(Arc::clone(&shared.history)))
        .unwrap();
    cases.push(
        Case::new("history.undo", json!({}), observe(&store)).after("test.write", write.clone()),
    );
    cases.push(
        Case::new("history.redo", json!({}), observe(&store))
            .after("test.write", write)
            .after("history.undo", json!({})),
    );
    Fixture {
        registry,
        shared,
        project: ProjectId::new(),
        cases,
    }
}

async fn violations(faulty: PermissionClass, fault: Fault) -> Vec<Violation> {
    verify(|| fixture(faulty, fault))
        .await
        .err()
        .unwrap_or_default()
}

#[tokio::test]
async fn good_commands_of_every_class_pass() {
    assert_eq!(violations(PermissionClass::Read, Fault::None).await, []);
}

#[tokio::test]
async fn a_command_without_a_case_fails() {
    let found = verify(|| {
        let mut fixture = fixture(PermissionClass::Read, Fault::None);
        fixture.cases.retain(|case| case.command != "test.send");
        fixture
            .cases
            .push(Case::new("test.gone", json!({}), || Value::Null));
        fixture
    })
    .await
    .unwrap_err();
    let names: Vec<_> = found
        .iter()
        .map(|violation| (violation.command.as_str(), violation.check))
        .collect();
    assert_eq!(
        names,
        [("test.gone", "coverage"), ("test.send", "coverage")]
    );
}

#[tokio::test(start_paused = true)]
async fn each_broken_promise_is_named() {
    for (class, fault, check) in [
        (PermissionClass::Read, Fault::ReadsAndWrites, "activity"),
        (PermissionClass::Read, Fault::HiddenField, "schema"),
        (PermissionClass::Write, Fault::ChangingPreview, "preview"),
        (PermissionClass::Send, Fault::EmptyPreview, "preview"),
        (PermissionClass::Write, Fault::NoUndo, "undo"),
        (PermissionClass::Write, Fault::WrongUndo, "undo"),
        (PermissionClass::Send, Fault::NoEffect, "activity"),
        (PermissionClass::Send, Fault::IgnoresCancel, "cancellation"),
    ] {
        let found = violations(class, fault).await;
        assert!(
            found.iter().any(|violation| violation.check == check),
            "{fault:?} gave {found:?}"
        );
    }
}
