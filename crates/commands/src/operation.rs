//! Operation IDs, which make it safe to repeat a call after a lost reply.

use std::{
    collections::HashMap,
    str::FromStr,
    sync::{Arc, Mutex},
    time::Duration,
};

use rawbyte_core::{Actor, CommandError, ErrorCode, RetrySafety, SentState, id::ProjectId};
use serde::{Deserialize, Serialize};
use tokio::time::Instant;

use crate::{Caller, Response, fingerprint::ActionHash, grant::deadline, job::Job, lock};

const MAX_LENGTH: usize = 64;

/// Identifiers remembered per caller. A full list refuses new ones, because forgetting an old one
/// could let its action happen twice.
pub(crate) const MAX_REMEMBERED: usize = 1024;

/// Size of the results that are kept per caller. After that the oldest ones are dropped, and only
/// their names stay.
const MAX_KEPT_BYTES: usize = 32 * 1024 * 1024;

/// How long a finished call is remembered.
pub const RETENTION: Duration = Duration::from_hours(1);

/// A name that a caller gives to one attempt. Repeating the call with it returns the first result.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct OperationId(String);

impl FromStr for OperationId {
    type Err = CommandError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let valid = (1..=MAX_LENGTH).contains(&text.len())
            && text
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte));
        if valid {
            Ok(Self(text.to_owned()))
        } else {
            Err(CommandError::before_send(
                ErrorCode::InvalidInput,
                "An operation ID has 1 to 64 letters, digits, `-`, `_` or `.`.",
            ))
        }
    }
}

impl TryFrom<String> for OperationId {
    type Error = CommandError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<OperationId> for String {
    fn from(id: OperationId) -> Self {
        id.0
    }
}

/// Operation names belong to one caller, so nobody can read another caller's result by guessing.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Key {
    project: ProjectId,
    actor: Actor,
    id: OperationId,
}

impl Key {
    pub(crate) fn new(caller: &Caller, id: OperationId) -> Self {
        Self {
            project: caller.project(),
            actor: caller.actor().clone(),
            id,
        }
    }

    fn is_of_same_caller(&self, other: &Self) -> bool {
        self.project == other.project && self.actor == other.actor
    }
}

struct Remembered {
    input: ActionHash,
    /// `None` when the result was too large to keep any longer.
    job: Option<Arc<Job>>,
    size: usize,
    ends: Option<Instant>,
}

/// Calls that were made with an operation ID.
#[derive(Default)]
pub(crate) struct Operations(Mutex<HashMap<Key, Remembered>>);

impl Operations {
    /// Returns the job that already does this, or stores the one that `create` makes. Both happen
    /// under one lock, so two calls at the same moment share one job.
    pub(crate) fn join_or_create(
        &self,
        key: &Key,
        input: ActionHash,
        create: impl FnOnce() -> Result<Arc<Job>, CommandError>,
    ) -> Result<Joined, CommandError> {
        let mut calls = lock(&self.0);
        let now = Instant::now();
        calls.retain(|_, call| call.ends.is_none_or(|ends| ends > now));
        if let Some(call) = calls.get(key) {
            return if call.input == input {
                let job = call.job.as_ref().ok_or_else(no_longer_kept)?;
                Ok(Joined::Existing(Arc::clone(job)))
            } else {
                Err(CommandError::before_send(
                    ErrorCode::Conflict,
                    "This operation ID was already used for another action.",
                )
                .with_next("Use a new operation ID."))
            };
        }
        let used = calls.keys().filter(|other| other.is_of_same_caller(key));
        if used.count() >= MAX_REMEMBERED {
            return Err(CommandError::before_send(
                ErrorCode::LimitReached,
                "Too many operation IDs were used in a short time.",
            )
            .with_next("Wait a while, then try again."));
        }
        let job = create()?;
        calls.insert(
            key.clone(),
            Remembered {
                input,
                job: Some(Arc::clone(&job)),
                size: 0,
                ends: None,
            },
        );
        Ok(Joined::Created(job))
    }

    /// Keeps the result, which has `size` bytes, for later repeats, unless nothing happened and
    /// trying again is safe.
    pub(crate) fn finish(&self, key: &Key, result: &Result<Response, CommandError>, size: usize) {
        let mut calls = lock(&self.0);
        if !acted(result) {
            calls.remove(key);
            return;
        }
        if let Some(call) = calls.get_mut(key) {
            call.ends = Some(deadline(RETENTION));
            call.size = size;
        }
        let mut finished: Vec<_> = calls
            .iter_mut()
            .filter(|(other, call)| {
                other.is_of_same_caller(key) && call.ends.is_some() && call.job.is_some()
            })
            .map(|(_, call)| call)
            .collect();
        finished.sort_unstable_by_key(|call| std::cmp::Reverse(call.ends));
        let mut kept: usize = 0;
        // The newest result always stays.
        for (index, call) in finished.into_iter().enumerate() {
            kept = kept.saturating_add(call.size);
            if index > 0 && kept > MAX_KEPT_BYTES {
                call.job = None;
            }
        }
    }
}

fn no_longer_kept() -> CommandError {
    CommandError {
        code: ErrorCode::Conflict,
        reason: "This operation has already happened, but its result is no longer kept.".into(),
        sent: SentState::Unknown,
        retry: RetrySafety::Unsafe,
        next: Some("Check the activity record before trying again.".into()),
    }
}

fn acted(result: &Result<Response, CommandError>) -> bool {
    match result {
        Ok(Response::Done(_)) => true,
        Ok(Response::Waiting(_)) => false,
        Err(error) => error.sent != SentState::Nothing || error.retry == RetrySafety::Unsafe,
    }
}

pub(crate) enum Joined {
    Existing(Arc<Job>),
    Created(Arc<Job>),
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use rawbyte_core::{
        Actor, ErrorCode, RetrySafety,
        id::{ProjectId, RunId},
    };
    use serde_json::Value;
    use tokio_util::sync::CancellationToken;

    use super::{Joined, Key, MAX_KEPT_BYTES, OperationId, Operations};
    use crate::{
        ActionHash, Caller,
        job::{Jobs, lost},
    };

    #[tokio::test]
    async fn a_dropped_result_still_blocks_a_second_run() {
        let (jobs, operations) = (Jobs::default(), Operations::default());
        let caller = Caller::new(Actor::Agent { run: RunId::new() }, ProjectId::new());
        let input = ActionHash::of_input("a.b", &Value::Null, None);
        let key = |name: &str| Key::new(&caller, name.parse().unwrap());
        let join = |name: &str| {
            let create = || jobs.create("a.b", caller.clone(), CancellationToken::new());
            operations.join_or_create(&key(name), input, create)
        };
        for name in ["one", "two"] {
            assert!(matches!(join(name), Ok(Joined::Created(_))));
            operations.finish(&key(name), &Err(lost()), MAX_KEPT_BYTES);
            assert!(matches!(join(name), Ok(Joined::Existing(_))));
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        let error = join("one").err().unwrap();
        assert_eq!(
            (error.code, error.retry),
            (ErrorCode::Conflict, RetrySafety::Unsafe)
        );
        let Ok(Joined::Existing(job)) = join("two") else {
            panic!("the newest result is gone");
        };
        assert!(Arc::strong_count(&job) > 1);
    }

    #[test]
    fn names_are_short_and_plain() {
        assert!("send-01.a_B".parse::<OperationId>().is_ok());
        for text in ["", "a b", "a\n", "\u{e9}", &"a".repeat(65)] {
            assert!(text.parse::<OperationId>().is_err(), "{text:?}");
        }
        assert!(serde_json::from_str::<OperationId>("\"a b\"").is_err());
    }
}
