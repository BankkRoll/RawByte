//! Tests of the public interface.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::unwrap_used,
    reason = "test helpers may fail loudly"
)]

mod chains;
mod documents;
mod known_answers;
mod properties;
mod secrets;
mod suggestions;
mod templates;

use std::cell::RefCell;

use rawbyte_secrets::{AccessLog, AccessReason, Label, Secret};
use rawbyte_transform::{
    Access, ArgValue, Budget, Chain, Limits, Registry, StepSpec, TransformError, Value, Variables,
};

#[test]
fn shared_types_can_move_between_threads() {
    fn check<T: Send + Sync>() {}
    check::<Registry>();
    check::<Chain>();
    check::<rawbyte_transform::Template>();
    check::<rawbyte_transform::Resolved<'static>>();
    check::<rawbyte_transform::Outgoing>();
}

/// Remembers every read of a secret.
#[derive(Default)]
struct Log(RefCell<Vec<(String, AccessReason)>>);

impl AccessLog for Log {
    fn record(&self, label: &Label, reason: AccessReason) {
        self.0.borrow_mut().push((label.to_string(), reason));
    }
}

fn secret(field: &str, value: impl Into<Vec<u8>>) -> Secret {
    Secret::new(Label::new("test", field).unwrap(), value.into())
}

fn variable(path: &str) -> ArgValue {
    ArgValue::Variable(path.parse().unwrap())
}

/// Runs one transform. `key` is available to its parameters as `test.key`.
fn apply_with_key(step: StepSpec, key: &[u8], input: &[u8]) -> Result<Vec<u8>, TransformError> {
    let limits = Limits::default();
    let chain = Chain::new([step], &Registry::standard(), &limits).unwrap();
    let mut variables = Variables::new();
    variables.set_secret("test.key".parse().unwrap(), secret("key", key));
    let access = Access {
        reason: AccessReason::RevealToPerson,
        log: &Log::default(),
    };
    let run = chain
        .run(&Value::text(input), &variables, Budget::new(limits), access)
        .unwrap();
    match run.failure {
        Some(failure) => Err(failure.error),
        None => Ok(run.outputs[0].reveal(access, <[u8]>::to_vec)),
    }
}

fn apply(step: StepSpec, input: &[u8]) -> Result<Vec<u8>, TransformError> {
    apply_with_key(step, b"", input)
}

/// Runs a transform with default parameters and returns text.
fn text(name: &str, input: impl AsRef<[u8]>) -> String {
    let output = apply(StepSpec::new(name), input.as_ref()).unwrap();
    String::from_utf8(output).unwrap()
}
