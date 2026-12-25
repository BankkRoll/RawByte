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
}

struct Remembered {
    input: ActionHash,
    job: Arc<Job>,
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
                Ok(Joined::Existing(Arc::clone(&call.job)))
            } else {
                Err(CommandError::before_send(
                    ErrorCode::Conflict,
                    "This operation ID was already used for another action.",
                )
                .with_next("Use a new operation ID."))
            };
        }
        let same_caller = |other: &&Key| other.project == key.project && other.actor == key.actor;
        if calls.keys().filter(same_caller).count() >= MAX_REMEMBERED {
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
                job: Arc::clone(&job),
                ends: None,
            },
        );
        Ok(Joined::Created(job))
    }

    /// Keeps the result for later repeats, unless nothing happened and trying again is safe.
    pub(crate) fn finish(&self, key: &Key, result: &Result<Response, CommandError>) {
        let mut calls = lock(&self.0);
        if acted(result) {
            if let Some(call) = calls.get_mut(key) {
                call.ends = Some(deadline(RETENTION));
            }
        } else {
            calls.remove(key);
        }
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
    use super::OperationId;

    #[test]
    fn names_are_short_and_plain() {
        assert!("send-01.a_B".parse::<OperationId>().is_ok());
        for text in ["", "a b", "a\n", "\u{e9}", &"a".repeat(65)] {
            assert!(text.parse::<OperationId>().is_err(), "{text:?}");
        }
        assert!(serde_json::from_str::<OperationId>("\"a b\"").is_err());
    }
}
