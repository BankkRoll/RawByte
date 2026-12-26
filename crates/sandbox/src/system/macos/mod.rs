//! macOS: a sandbox profile that refuses everything it does not name, and limits.
//!
//! | Layer | What it stops |
//! | --- | --- |
//! | Sandbox profile | Files, network, other processes, services of the system, starting programs |
//! | One process | A child that outlives the run, because there is no first one |
//! | Process limits | Processor time and file size |
//! | Watching from outside | Memory, time and the size of the working folder |
//!
//! macOS has no container for normal programs that an outside program can be put into without
//! being signed for it. `sandbox_init` is marked as deprecated since 2016, but browsers and the
//! system itself still depend on it. If it is missing or fails, nothing starts.
//!
//! macOS also has no way to end all descendants of a process for certain. A program that wants
//! more than one process therefore does not start.

mod inside;
mod kernel;

use std::{
    fs, io,
    os::unix::fs::MetadataExt,
    path::PathBuf,
    time::{Duration, Instant},
};

pub(crate) use inside::isolate;

use super::unix::{Helper, exit_folder, start_helper, user};
use crate::{
    Area, Cover, Isolation, Part, StartError,
    folder::{RunFolder, RunId},
    system::{Ended, Launch, Launched, Used},
};

/// What a person can do when a sandboxed program reaches the network.
pub(crate) const NETWORK_FIX: &str = "Install the current version of Rawbyte for this macOS.";

const PATIENCE: Duration = Duration::from_secs(10);

/// Where the program finds its inputs and working folder.
pub(crate) fn inner_paths(folder: &RunFolder) -> (PathBuf, PathBuf) {
    (folder.input(), folder.work())
}

/// Deletes the folder of the exit, which lies outside of the run's folder.
pub(crate) fn forget(id: &RunId) -> bool {
    let folder = exit_folder(&format!("run-{id}"));
    match fs::symlink_metadata(&folder) {
        Ok(facts) if facts.uid() == user() => fs::remove_dir_all(&folder).is_ok(),
        _ => true,
    }
}

pub(crate) fn launch(launch: &Launch<'_>) -> Result<Launched, StartError> {
    if launch.limits.processes > 1 {
        return Err(StartError::missing(
            Part::Processes,
            "macOS cannot end every process of a program for certain, so it may have only one",
            None,
        ));
    }
    if !launch.stdin.is_empty() {
        fs::write(launch.folder.path().join("stdin"), launch.stdin).map_err(StartError::Folder)?;
    }
    let (helper, stdout, stderr) = start_helper(launch, |_| ())?;
    Ok(Launched {
        running: Running {
            helper,
            used: Used::default(),
        },
        stdin: None,
        stdout,
        stderr,
    })
}

/// A program under its profile. Dropping it ends the program through the helper.
pub(crate) struct Running {
    helper: Helper,
    used: Used,
}

impl Running {
    pub(crate) fn wait(&mut self, time: Duration) -> io::Result<Option<Ended>> {
        self.helper.ended(time)
    }

    #[expect(clippy::unnecessary_wraps, reason = "the other systems can fail here")]
    pub(crate) fn used(&mut self) -> io::Result<Used> {
        // The program can end between two looks. The helper then says how.
        if let Ok(now) = kernel::used(self.helper.first) {
            self.used = Used {
                cpu_time: now.cpu_time.max(self.used.cpu_time),
                memory_bytes: now.memory_bytes,
                written_bytes: now.written_bytes.max(self.used.written_bytes),
            };
        }
        Ok(self.used)
    }

    /// Lets the helper end the program. The helper is its parent, so the number of the program
    /// cannot belong to another process yet.
    pub(crate) fn kill(&mut self) -> io::Result<()> {
        self.helper.close();
        let start = Instant::now();
        while self.helper.child.try_wait()?.is_none() {
            if start.elapsed() > PATIENCE {
                return Err(io::ErrorKind::TimedOut.into());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    }
}

pub(crate) fn isolation() -> Isolation {
    let cover = |area, enforced, remains| Cover {
        area,
        enforced,
        remains,
    };
    Isolation {
        method: "macOS sandbox profile",
        covers: vec![
            cover(
                Area::Files,
                "The program reaches its own copies, its working folder and the libraries of the \
                 system.",
                Some("It can see the names of the folders above its own."),
            ),
            cover(
                Area::Network,
                "It cannot connect to anything. With an exit it reaches only its own forwarder.",
                Some(
                    "Other programs on this computer can reach the forwarder too, but not use it \
                     without the credential.",
                ),
            ),
            cover(
                Area::Processes,
                "It cannot start or reach other processes.",
                Some("Programs that need several processes do not run."),
            ),
            cover(
                Area::Settings,
                "It cannot read or change the settings of the person, or start with macOS.",
                Some("It can read facts about the computer, such as the version of macOS."),
            ),
            cover(
                Area::Desktop,
                "It cannot reach the screen, the clipboard or services of the system.",
                None,
            ),
            cover(
                Area::Resources,
                "Processor time is limited, and memory is measured many times each second.",
                Some("For a moment, a program can use more memory than allowed."),
            ),
            cover(
                Area::Disk,
                "The working folder is measured many times each second, and the run ends when it \
                 is too large.",
                Some("For a moment, a program can use more disk space than allowed."),
            ),
        ],
    }
}
