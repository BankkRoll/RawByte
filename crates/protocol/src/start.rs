//! What the app and a new engine tell each other through the engine's standard input and output.
//!
//! Only the program that started the engine holds the other ends of those two, so nothing here
//! can be seen by another program. Arguments and environment variables are visible to every
//! program of the same user and carry nothing.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::credential::Credential;

/// Largest start message or report.
pub const MAX_START: usize = 64 * 1024;

/// The one message to a new engine.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Start {
    /// The app's protocol version.
    pub protocol: u32,
    /// Proves the first connection.
    pub credential: Credential,
    /// Folder for the engine's own state. It is created when it is missing.
    pub data: PathBuf,
    /// Folder that holds the projects. It is created when it is missing.
    pub projects: PathBuf,
    /// How long the engine waits for an app when none is connected and nothing runs.
    pub linger_ms: u64,
}

/// The one message from a new engine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Report {
    /// The engine accepts connections here.
    Ready {
        /// Address of its channel.
        address: String,
    },
    /// Another engine of this user is running, so this one ended.
    Running {
        /// Address of the other engine's channel.
        address: String,
    },
    /// The engine did not start.
    Failed {
        /// Plain reason.
        reason: String,
    },
}
