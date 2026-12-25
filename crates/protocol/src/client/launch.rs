//! Starting the engine process.

use std::{io, path::PathBuf, process::Stdio, time::Duration};

use thiserror::Error;
use tokio::{
    process::{Child, Command},
    time::timeout,
};

use crate::{
    PROTOCOL,
    credential::{Credential, NoRandomness},
    frame::{self, FrameError},
    start::{MAX_START, Report, Start},
};

/// Opening a large project can start with an update of its format, but that happens later. A new
/// engine only opens its own small record.
const START_LIMIT: Duration = Duration::from_secs(30);

/// How to start the engine.
#[derive(Clone, Debug)]
pub struct Launch {
    /// The engine's program file. Use the one that was installed beside the app, never a name
    /// that the system searches for.
    pub program: PathBuf,
    /// Folder for the engine's own state, private to the user.
    pub data: PathBuf,
    /// Folder that holds the projects.
    pub projects: PathBuf,
    /// How long the engine stays when no app is connected and nothing runs. A restarted app must
    /// be able to come back within this time.
    pub linger: Duration,
}

/// Why the engine did not start.
#[derive(Debug, Error)]
pub enum LaunchError {
    /// The system could not run the program.
    #[error("the engine program could not be started")]
    Spawn(#[source] io::Error),
    /// The engine says why it does not run.
    #[error("{0}")]
    Refused(String),
    /// The engine did not answer in time. It was stopped.
    #[error("the engine did not start in time")]
    TimedOut,
    /// The engine ended or answered with something else.
    #[error("the engine did not start correctly")]
    Report(#[from] FrameError),
    /// No random values.
    #[error(transparent)]
    NoRandomness(#[from] NoRandomness),
}

/// A new engine, or the one that was already running.
pub(super) enum Launched {
    New {
        child: Box<Child>,
        address: String,
        credential: Credential,
    },
    Running {
        address: String,
    },
}

impl Launch {
    pub(super) async fn run(&self) -> Result<Launched, LaunchError> {
        // SECURITY: the credential goes through standard input. Arguments and environment
        // variables can be read by every program of the same user, and a file would outlive its
        // use.
        let credential = Credential::generate()?;
        let start = Start {
            protocol: PROTOCOL,
            credential: credential.duplicate(),
            data: self.data.clone(),
            projects: self.projects.clone(),
            linger_ms: u64::try_from(self.linger.as_millis()).unwrap_or(u64::MAX),
        };
        let mut command = Command::new(&self.program);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            // Until it has reported, a lost handle must not leave a process behind. The engine
            // also ends by itself when nobody connects.
            .kill_on_drop(false);
        hide_console(&mut command);
        let mut child = command.spawn().map_err(LaunchError::Spawn)?;
        let report = timeout(START_LIMIT, introduce(&mut child, &start))
            .await
            .unwrap_or(Err(LaunchError::TimedOut));
        match report {
            Ok(Report::Ready { address }) => Ok(Launched::New {
                child: Box::new(child),
                address,
                credential,
            }),
            Ok(Report::Running { address }) => Ok(Launched::Running { address }),
            Ok(Report::Failed { reason }) => Err(LaunchError::Refused(reason)),
            Err(error) => {
                // It may have ended already.
                let _ = child.kill().await;
                Err(error)
            }
        }
    }
}

async fn introduce(child: &mut Child, start: &Start) -> Result<Report, LaunchError> {
    let closed = || LaunchError::Report(FrameError::Closed);
    let mut input = child.stdin.take().ok_or_else(closed)?;
    let mut output = child.stdout.take().ok_or_else(closed)?;
    frame::send(&mut input, start, MAX_START).await?;
    drop(input);
    Ok(frame::receive(&mut output, MAX_START).await?)
}

/// Keeps Windows from opening a console window for the engine.
#[cfg(windows)]
fn hide_console(command: &mut Command) {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

/// Keeps a signal for the app's terminal, such as `Ctrl+C`, from ending the engine too.
#[cfg(unix)]
fn hide_console(command: &mut Command) {
    command.process_group(0);
}
