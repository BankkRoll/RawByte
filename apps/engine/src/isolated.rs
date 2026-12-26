//! Programs from outside, which run in the sandbox or not at all.
//!
//! SECURITY: this is the only module of the engine that starts one. There is no way around the
//! sandbox here: a run that cannot be isolated is an error with the missing part and a fix.

use std::{
    env, io,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use rawbyte_core::{CommandError, ErrorCode};
use rawbyte_sandbox::{
    Chunk, Finished, Isolation, Program, Sandbox, Setup, Source, StartError, StopReason, Task,
    helper,
};
use tokio_util::sync::CancellationToken;

use crate::{engine::conflict, log::Log};

/// How long the last processes and files of all runs may take to go when the engine ends.
const CLOSE_LIMIT: Duration = Duration::from_secs(5);

/// Reads files of other tools for an import.
pub(crate) const IMPORT_WORKER: &str = if cfg!(windows) {
    "rawbyte-import-worker.exe"
} else {
    "rawbyte-import-worker"
};

pub(crate) struct Isolated {
    /// The folder of the engine's own programs.
    programs: PathBuf,
    /// The reason stays when it cannot open, so that a person can be told at any time.
    sandbox: Result<Sandbox, StartError>,
    log: Arc<Log>,
}

/// The folder of this program, where its other programs lie too.
///
/// SECURITY: they are never looked up by name in the system. Another program of the same name
/// would decide whether anything is isolated.
pub(crate) fn own_folder() -> io::Result<PathBuf> {
    let mut path = env::current_exe()?;
    path.pop();
    Ok(path)
}

/// Takes the output of a program while it runs.
pub(crate) trait Reader: Send {
    /// SECURITY: the bytes are untrusted, whatever the program was meant to write.
    fn read(&mut self, bytes: Vec<u8>) -> impl Future<Output = Result<(), CommandError>> + Send;
}

impl Isolated {
    /// Opens the sandbox and deletes what the runs of a crashed engine left.
    pub(crate) async fn open(folder: &Path, programs: &Path, log: Arc<Log>) -> Self {
        let setup = Setup {
            folder: folder.to_owned(),
            helper: programs.join(helper::FILE_NAME),
        };
        let sandbox = Sandbox::open(setup).await;
        if let Err(error) = &sandbox {
            log.write("the sandbox cannot open", &causes(error));
        }
        Self {
            programs: programs.to_owned(),
            sandbox,
            log,
        }
    }

    /// A program that ships with the engine, to be run in isolation.
    pub(crate) fn own_program(&self, name: &str) -> Program {
        Program::copied(self.programs.join(name))
    }

    /// Proves the isolation with a real attempt, and describes it.
    pub(crate) async fn describe(&self) -> Result<Isolation, Missing> {
        let sandbox = self.sandbox.as_ref().map_err(Missing::from)?;
        sandbox.isolation().await.map_err(|error| {
            self.log
                .write("the isolation is not complete", &causes(&error));
            Missing::from(&error)
        })
    }

    /// Runs one program to its end, and gives each piece of its standard output to
    /// `reader`.
    ///
    /// The run ends early when `cancelled` is, when `reader` fails, on Stop, and when this
    /// future is dropped.
    pub(crate) async fn run(
        &self,
        task: Task,
        cancelled: &CancellationToken,
        reader: &mut impl Reader,
    ) -> Result<Finished, CommandError> {
        let sandbox = self.sandbox.as_ref().map_err(refusal)?;
        let started = tokio::select! {
            started = sandbox.start(task) => started,
            () = cancelled.cancelled() => return Err(ended()),
        };
        let mut run = started.map_err(|error| {
            self.log
                .write("a program did not start in the sandbox", &causes(&error));
            refusal(&error)
        })?;
        let stopper = run.stopper();
        let reading = async {
            while let Some(Chunk { source, bytes, .. }) = run.output().await {
                if source == Source::Stdout {
                    reader.read(bytes).await?;
                }
            }
            Ok(())
        };
        let outcome = tokio::select! {
            outcome = reading => outcome,
            () = cancelled.cancelled() => Err(ended()),
        };
        if outcome.is_err() {
            stopper.stop(StopReason::Cancelled);
        }
        // Waiting also after a failure, so that nothing of the run is left when the caller goes on.
        let finished = run.wait().await;
        outcome.map(|()| finished)
    }

    /// Ends every run now.
    pub(crate) fn stop(&self) {
        if let Ok(sandbox) = &self.sandbox {
            sandbox.stop_all(StopReason::StopSwitch);
        }
    }

    /// Ends every run and starts no other one.
    pub(crate) async fn close(&self) {
        if let Ok(sandbox) = &self.sandbox
            && !sandbox.close(CLOSE_LIMIT).await
        {
            self.log.write(
                "a sandboxed run left files",
                &"the next start of the engine deletes them",
            );
        }
    }
}

fn ended() -> CommandError {
    CommandError::before_send(ErrorCode::Cancelled, "It was cancelled.")
}

/// Why nothing can run in isolation here, in words for people.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Missing {
    pub(crate) reason: String,
    pub(crate) fix: Option<String>,
}

impl From<&StartError> for Missing {
    fn from(error: &StartError) -> Self {
        let fix = match error {
            StartError::Isolation { fix, .. } => fix.as_deref(),
            StartError::DiskFull => Some("Free some space on the disk and try again."),
            StartError::Folder(_) => {
                Some("Check that the disk is connected and that Rawbyte may use its data folder.")
            }
            _ => None,
        };
        let mut reason = error.to_string();
        if let Some(first) = reason.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        reason.push('.');
        Self {
            reason,
            fix: fix.map(str::to_owned),
        }
    }
}

fn refusal(error: &StartError) -> CommandError {
    if let StartError::Stopped(reason) = error {
        return match reason {
            StopReason::StopSwitch => {
                CommandError::before_send(ErrorCode::Stopped, "It was stopped.")
            }
            _ => conflict("The engine is closing."),
        };
    }
    let Missing { reason, fix } = Missing::from(error);
    let refused = CommandError::before_send(ErrorCode::Internal, reason);
    match fix {
        Some(fix) => refused.with_next(fix),
        None => refused,
    }
}

/// An error with everything behind it, for the log.
fn causes(error: &StartError) -> String {
    let mut text = error.to_string();
    let mut next = std::error::Error::source(error);
    while let Some(cause) = next {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        next = cause.source();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::own_folder;

    #[test]
    fn programs_are_only_looked_for_beside_the_engine() {
        let folder = own_folder().unwrap();
        assert!(folder.is_absolute());
        assert_eq!(Some(&*folder), std::env::current_exe().unwrap().parent());
    }
}
