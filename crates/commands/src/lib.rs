//! Command definitions, permission decisions, approvals, jobs, undo and the activity record.
//!
//! Every action in Rawbyte is one registered [`Command`]. A button, the command line, a script, a
//! pack, the agent and an MCP client all call it through [`Executor`], and only this crate decides
//! whether it may run:
//!
//! 1. [`registry`]: find the command and check the input. A command that a caller may not use looks
//!    exactly like one that does not exist.
//! 2. [`command`]: the command states what it is about to do, without doing it.
//! 3. [`decision`]: a table decides between allow, ask and refuse.
//! 4. [`approval`], [`rule`] and [`grant`]: a person's answer covers one exact action, a rule in
//!    words that the engine derived from it, or a plan. [`question`] is apart from all of this.
//! 5. [`activity`]: the record is written before anything that sends, reveals or destroys.
//! 6. [`job`] and [`operation`]: progress, cancellation, time limits and safe repeats.
//! 7. [`history`]: undo and redo for local changes.
//!
//! The [`Caller`] comes from the engine and is never part of the input.

pub mod activity;
pub mod approval;
mod call;
mod caller;
pub mod command;
#[cfg(any(test, feature = "contract"))]
pub mod contract;
pub mod decision;
pub mod difference;
pub mod events;
mod executor;
mod fingerprint;
pub mod grant;
pub mod history;
pub mod job;
pub mod operation;
mod pace;
mod policy;
pub mod question;
pub mod registry;
pub mod rule;
mod size;
mod supervise;
#[cfg(test)]
mod testing;
mod text;

use std::{
    pin::Pin,
    sync::{Mutex, MutexGuard, PoisonError},
};

pub use call::{
    Call, ErrorReply, Forecast, Limits, OnAsk, Outlook, Parts, Reply, Response, Shared,
};
pub use caller::Caller;
pub use command::{Action, Command, Context, Definition, Effect, ObjectId, Outcome, Preview, Undo};
pub use executor::Executor;
pub use fingerprint::ActionHash;
pub use policy::{Policy, Redact, RedactError};
pub use registry::{Registry, RegistryError};
pub use text::{Part, Redacted, Value, visible};

/// A boxed future, used where a trait must work behind a pointer.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Locks a mutex even after a panic elsewhere. Every critical section in this crate leaves its data
/// valid at each step, so a poisoned lock carries no danger, while refusing it would block the stop
/// path.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
