//! What happened, why something did not start, and what the isolation covers.

use std::{borrow::Cow, io, time::Duration};

use serde::Serialize;
use thiserror::Error;

use crate::{FileError, Files, PathError};

/// A run that did not start. No part of the program ran.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum StartError {
    /// This system cannot give the full isolation. There is no way to run without it.
    #[error("the sandbox cannot start: {reason}")]
    Isolation {
        /// The part that is missing.
        part: Part,
        /// Plain explanation for people.
        reason: Cow<'static, str>,
        /// What a person can do about it.
        fix: Option<Cow<'static, str>>,
        /// The answer of the system.
        #[source]
        cause: Option<io::Error>,
    },
    /// The program cannot be used.
    #[error("the program cannot be used: {0}")]
    Program(#[source] PathError),
    /// An input cannot be used.
    #[error("the input {name} cannot be used: {error}")]
    Input {
        /// Name of the input.
        name: String,
        /// What is wrong with it.
        #[source]
        error: PathError,
    },
    /// The description of the run is not valid.
    #[error("{0}")]
    Invalid(&'static str),
    /// A limit is zero or larger than this crate allows.
    #[error("the limit for {0} is zero or too large")]
    Limits(&'static str),
    /// The program and its inputs are larger than the limit for copies.
    #[error("the program and its inputs are too large or have too many files")]
    TooLarge,
    /// The disk is almost full, or would be.
    #[error("the disk has too little free space")]
    DiskFull,
    /// The exit answered a request without the credential of this run.
    #[error("the exit does not ask for the credential of this run")]
    OpenExit,
    /// Someone stopped it before the program started.
    #[error("the run was stopped before it started")]
    Stopped(StopReason),
    /// The folder for runs, or a file in it, cannot be used.
    #[error("the folder for sandboxed runs cannot be used")]
    Folder(#[source] io::Error),
}

impl StartError {
    pub(crate) fn missing(
        part: Part,
        reason: impl Into<Cow<'static, str>>,
        cause: impl Into<Option<io::Error>>,
    ) -> Self {
        Self::Isolation {
            part,
            reason: reason.into(),
            fix: None,
            cause: cause.into(),
        }
    }

    pub(crate) fn with_fix(mut self, text: impl Into<Cow<'static, str>>) -> Self {
        if let Self::Isolation { fix, .. } = &mut self {
            *fix = Some(text.into());
        }
        self
    }
}

/// A part of the isolation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Part {
    /// The identity or namespace that separates the program.
    Identity,
    /// Refusing files.
    Files,
    /// Refusing the network.
    Network,
    /// Refusing system calls and other ways to reach the system.
    System,
    /// Enforcing limits.
    Limits,
    /// Ending every process.
    Processes,
    /// The helper program that ships with Rawbyte.
    Helper,
}

/// How a run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Outcome {
    /// The program ended by itself with this code. Processes that it left were ended.
    Exited {
        /// The exit code.
        code: i32,
    },
    /// The program crashed or was ended by the system.
    Crashed {
        /// The signal, or the exception code on Windows.
        code: u32,
    },
    /// The sandbox ended it because of a limit.
    LimitReached {
        /// The limit.
        limit: Limit,
    },
    /// Someone ended it.
    Stopped {
        /// Who, and why.
        reason: StopReason,
    },
    /// Supervision failed, so the sandbox ended the program.
    LostControl,
}

/// The limit that ended a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Limit {
    /// Time from start to end.
    WallTime,
    /// Processor time.
    CpuTime,
    /// Memory.
    Memory,
    /// Processes at the same time.
    Processes,
    /// Size of the output.
    Output,
    /// Size of one file.
    File,
    /// Size of all files.
    Disk,
    /// Number of files.
    Files,
    /// Bytes written in total.
    Written,
    /// The free space of this computer's disk ran low.
    FreeSpace,
}

/// Who ended a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    /// The person or job that started it cancelled it.
    Cancelled,
    /// The stop button was pressed.
    StopSwitch,
    /// The engine is closing.
    Shutdown,
    /// The engine dropped the run without waiting for it.
    Abandoned,
}

/// What a run used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Usage {
    /// Time from start to end.
    pub wall_time: Duration,
    /// Processor time of all processes.
    pub cpu_time: Duration,
    /// Highest memory use that was seen.
    pub memory_bytes: u64,
    /// Bytes written, where the system counts them.
    pub written_bytes: u64,
}

/// The end of a run.
#[derive(Debug)]
#[must_use]
pub struct Finished {
    /// How it ended.
    pub outcome: Outcome,
    /// Untrusted bytes from standard output that [`crate::Run::output`] had not returned yet.
    pub stdout: Vec<u8>,
    /// The same for standard error.
    pub stderr: Vec<u8>,
    /// What it used.
    pub usage: Usage,
    /// Files that the program left. They are deleted when this value is dropped.
    pub files: Files,
}

impl Finished {
    /// Reads one file that the program left. The content is untrusted.
    pub fn file(&self, name: &str, most_bytes: u64) -> Result<Vec<u8>, FileError> {
        self.files.read(name, most_bytes)
    }
}

/// Something that a program could try to reach.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "schema", schemars(rename = "SandboxArea"))]
#[serde(rename_all = "snake_case")]
pub enum Area {
    /// Files of the person.
    Files,
    /// The network, name lookup and local services.
    Network,
    /// Other processes and their memory.
    Processes,
    /// Settings, sign-in entries and the registry.
    Settings,
    /// Screen, keyboard, clipboard and windows.
    Desktop,
    /// Memory, processor time and process count.
    Resources,
    /// Disk space.
    Disk,
}

/// How well one area is covered on this system.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "schema", schemars(rename = "SandboxCover"))]
pub struct Cover {
    /// The area.
    pub area: Area,
    /// What is enforced.
    pub enforced: &'static str,
    /// What remains possible, if anything.
    pub remains: Option<&'static str>,
}

/// An honest description of the isolation on this computer, for people.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Isolation {
    /// Name of the method.
    pub method: &'static str,
    /// Each area.
    pub covers: Vec<Cover>,
}
