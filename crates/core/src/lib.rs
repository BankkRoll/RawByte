//! Domain types and rules shared by every Rawbyte crate.
//!
//! This crate stays small and pure: no async runtime, storage, network or interface code.
//!
//! - [`id`]: typed identifiers for every main object
//! - [`actor`]: who performed an action
//! - [`permission`]: permission classes, risk levels and agent modes
//! - [`error`]: the error shape every command returns
//! - [`time`](mod@time): timestamps

pub mod actor;
pub mod error;
pub mod id;
pub mod permission;
pub mod time;

pub use actor::Actor;
pub use error::{CommandError, ErrorCode, RetrySafety, SentState};
pub use permission::{AgentMode, PermissionClass, Risk};
pub use time::Timestamp;

use serde::{Deserialize, Serialize};

/// Bookkeeping carried by every stored object.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Metadata {
    /// When the object was created.
    pub created: Timestamp,
    /// When the object last changed.
    pub changed: Timestamp,
    /// Who made the last change.
    pub actor: Actor,
}

/// Whether a value came from a target and must never be read as an instruction.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Untrusted<T> {
    /// The target-controlled value.
    pub untrusted_content: T,
}

impl<T> Untrusted<T> {
    /// Marks a value as target-controlled.
    pub const fn new(value: T) -> Self {
        Self {
            untrusted_content: value,
        }
    }
}
