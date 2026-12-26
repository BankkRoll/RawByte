//! What each operating system does differently.
//!
//! Every system has the same functions with the same promises:
//!
//! - `launch` starts the program with the whole isolation, or returns an error and leaves nothing
//!   running. It checks with the system that isolation and limits are active before the first
//!   instruction of the program runs.
//! - `Running::kill` returns only when no process of the run is left.
//! - `forget` removes what the system remembers about a run.

use std::{
    ffi::OsString,
    io::{PipeReader, PipeWriter},
    path::Path,
};

use crate::{Limit, Limits, StopReason, folder::RunFolder};

#[cfg(target_os = "linux")]
pub(crate) mod linux;
#[cfg(target_os = "linux")]
pub(crate) use linux::*;

#[cfg(target_os = "macos")]
pub(crate) mod macos;
#[cfg(target_os = "macos")]
pub(crate) use macos::*;

#[cfg(unix)]
pub(crate) mod unix;
#[cfg(unix)]
pub(crate) use unix::*;

#[cfg(windows)]
pub(crate) mod windows;
#[cfg(windows)]
pub(crate) use windows::*;

/// Everything about a program whose files are in place.
pub(crate) struct Launch<'a> {
    pub(crate) folder: &'a RunFolder,
    /// The program as the engine sees it.
    pub(crate) program: &'a Path,
    pub(crate) arguments: &'a [OsString],
    pub(crate) variables: &'a [(String, OsString)],
    pub(crate) limits: &'a Limits,
    /// Set if the program may use the exit.
    pub(crate) credential: Option<&'a str>,
    pub(crate) helper: &'a Path,
    pub(crate) stdin: &'a [u8],
}

/// A started program and the engine's ends of its streams.
pub(crate) struct Launched {
    pub(crate) running: Running,
    pub(crate) stdin: Option<PipeWriter>,
    pub(crate) stdout: PipeReader,
    pub(crate) stderr: PipeReader,
}

/// How the first process of a run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ended {
    Exited(i32),
    Crashed(u32),
    Limit(Limit),
}

/// What a run has used so far.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Used {
    pub(crate) cpu_time: std::time::Duration,
    pub(crate) memory_bytes: u64,
    pub(crate) written_bytes: u64,
}

/// Keeps a stop reason in one byte, so that it can be set from any thread.
pub(crate) const fn reason_code(reason: StopReason) -> u8 {
    match reason {
        StopReason::Cancelled => 1,
        StopReason::StopSwitch => 2,
        StopReason::Shutdown => 3,
        StopReason::Abandoned => 4,
    }
}
