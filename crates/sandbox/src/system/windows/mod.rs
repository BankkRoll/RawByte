//! Windows: an `AppContainer` of its own for each run, inside a job.
//!
//! | Layer | What it stops |
//! | --- | --- |
//! | `AppContainer` without network capability | Files, processes, services and the network of the person |
//! | Restricting SIDs | What the `AppContainer` may read by default, such as the person's part of the registry |
//! | Less privileged `AppContainer` (without an exit) | Creating any socket |
//! | Job | Processes, memory, clipboard, and everything that outlives the run |
//! | Own desktop in another window station | Screen, keyboard, clipboard and windows |
//! | Mitigations | Loading libraries from the working folder or another computer |
//!
//! A program needs both a grant to its own package and a grant to a restricting SID. One of these
//! belongs to this run alone, so only the folders of the run have both.
//!
//! With an exit, the program must be able to reach the forwarder on its own loopback. A less
//! privileged `AppContainer` cannot, so that run uses a normal one without capabilities. There the
//! Windows Filtering Platform blocks everything but the package's own loopback. Since that
//! depends on services, [`crate::Sandbox`] proves it with a real attempt first.

mod command_line;
mod desktop;
mod disk;
mod identity;
mod job;
mod pipe;
mod process;
mod wide;

use std::{
    ffi::OsString,
    fs::File,
    io::{self, Read, pipe},
    os::windows::io::OwnedHandle,
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};

use self::{
    desktop::Desktop,
    identity::{Identity, Network, Rights},
    job::Job,
    process::{Process, Start},
};
pub(crate) use self::{
    desktop::{DESKTOP, keep},
    disk::{free_space, is_at, names, size_on_disk, system_folders, unlock_tree},
    pipe::Endpoint,
    process::creating,
};
use crate::{
    Area, Cover, Isolation, Part, PathError, StartError, exit,
    folder::{RunFolder, RunId},
    system::{Ended, Launch, Launched, Used},
};

/// Variables that only the sandbox sets.
pub(crate) const VARIABLES: &[&str] = &[
    "APPDATA",
    "COMSPEC",
    "HOME",
    "LOCALAPPDATA",
    "NUMBER_OF_PROCESSORS",
    "OS",
    "PATH",
    "PATHEXT",
    "SYSTEMDRIVE",
    "SYSTEMROOT",
    "TEMP",
    "TMP",
    "USERPROFILE",
    "WINDIR",
];

/// What a person can do when a sandboxed program reaches the network.
pub(crate) const NETWORK_FIX: &str = "Turn on the services Windows Defender Firewall and Base \
     Filtering Engine, then try again.";

const HELPER: &str = "rawbyte-sandbox-helper.exe";
const PATIENCE: Duration = Duration::from_secs(10);

/// Name of the `AppContainer` of a run.
fn profile_name(id: &RunId) -> String {
    format!("rawbyte.run.{id}")
}

pub(crate) fn create_private(folder: &Path) -> io::Result<()> {
    if folder.exists() {
        return if folder.is_dir() && !folder.is_symlink() {
            Ok(())
        } else {
            Err(io::ErrorKind::NotADirectory.into())
        };
    }
    if let Some(parent) = folder.parent() {
        std::fs::create_dir_all(parent)?;
    }
    identity::create_folder(folder, &Rights::owner_only()?)
}

/// Creates the folders of a run and says who may use them.
pub(crate) fn prepare(folder: &RunFolder) -> Result<(), StartError> {
    let missing = |error: io::Error| {
        StartError::missing(
            Part::Files,
            "Windows did not create a private folder",
            error,
        )
    };
    let package = identity::package_of(&profile_name(folder.id())).map_err(missing)?;
    let rights = Rights::for_package(&package).map_err(missing)?;
    identity::create_folder(folder.path(), &rights.outer).map_err(missing)?;
    identity::create_folder(&folder.program(), &rights.program).map_err(missing)?;
    identity::create_folder(&helper_folder(folder), &rights.program).map_err(missing)?;
    identity::create_folder(&folder.input(), &rights.input).map_err(missing)?;
    identity::create_folder(&folder.work(), &rights.work).map_err(missing)?;
    // Windows replaces the folder for local data with this one when it starts a program in an
    // AppContainer, and does not create it.
    let local = folder
        .work()
        .join("Packages")
        .join(profile_name(folder.id()));
    std::fs::create_dir_all(local.join("AC").join("Temp")).map_err(missing)
}

fn helper_folder(folder: &RunFolder) -> PathBuf {
    folder.path().join("helper")
}

/// Where the program finds its inputs and working folder.
pub(crate) fn inner_paths(folder: &RunFolder) -> (PathBuf, PathBuf) {
    (plain(&folder.input()), plain(&folder.work()))
}

/// Removes the `\\?\` in front of a local path, which many programs cannot read.
fn plain(path: &Path) -> PathBuf {
    path.to_str()
        .and_then(|text| text.strip_prefix(r"\\?\"))
        .filter(|rest| rest.len() < 240)
        .map_or_else(|| path.to_owned(), PathBuf::from)
}

/// Only a program file can be started without a shell that would read the arguments again.
pub(crate) fn check_program(file: &File) -> Result<(), PathError> {
    let mut start = [0; 2];
    let mut reader = file;
    reader.read_exact(&mut start)?;
    io::Seek::rewind(&mut reader)?;
    if &start == b"MZ" {
        Ok(())
    } else {
        Err(PathError::NotAProgram)
    }
}

/// Deletes the `AppContainer` profile. Says whether nothing is left of it.
pub(crate) fn forget(id: &RunId) -> bool {
    identity::delete_profile(&profile_name(id))
}

pub(crate) fn copy_helper(
    folder: &RunFolder,
    helper: &Path,
    budget: &mut crate::folder::Budget,
) -> Result<(), StartError> {
    let (file, _) = crate::path::open_program(helper).map_err(|_| no_helper())?;
    budget.copy(
        &file,
        &helper_folder(folder).join(HELPER),
        crate::folder::Mode::Program,
    )
}

fn no_helper() -> StartError {
    StartError::missing(
        Part::Helper,
        "the helper program of the sandbox is missing or does not start",
        None,
    )
}

/// The whole environment of the program. Nothing is taken from the engine.
fn environment(launch: &Launch<'_>, port: Option<u16>) -> io::Result<Vec<(String, OsString)>> {
    let windows = system_folders()?.windows;
    let work = plain(&launch.folder.work());
    let system32 = windows.join("System32");
    let mut path = OsString::from(&system32);
    path.push(";");
    path.push(&windows);
    let drive: String = windows.to_string_lossy().chars().take(2).collect();
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    let mut variables: Vec<(String, OsString)> = vec![
        ("PATH".into(), path),
        ("PATHEXT".into(), ".COM;.EXE".into()),
        ("OS".into(), "Windows_NT".into()),
        ("NUMBER_OF_PROCESSORS".into(), cores.to_string().into()),
        ("SystemDrive".into(), drive.into()),
        ("SystemRoot".into(), windows.clone().into()),
        ("windir".into(), windows.into()),
    ];
    for name in [
        "APPDATA",
        "HOME",
        "LOCALAPPDATA",
        "TEMP",
        "TMP",
        "USERPROFILE",
    ] {
        variables.push((name.into(), work.clone().into()));
    }
    if let (Some(port), Some(credential)) = (port, launch.credential) {
        for (name, value) in exit::variables(port, credential) {
            variables.push((name.into(), value.into()));
        }
    }
    variables.extend_from_slice(launch.variables);
    // Windows expects the block in this order.
    variables.sort_by_key(|(name, _)| name.to_uppercase());
    Ok(variables)
}

pub(crate) fn launch(launch: &Launch<'_>) -> Result<Launched, StartError> {
    let missing = |part, reason: &'static str| {
        move |error: io::Error| StartError::missing(part, reason, error)
    };
    let network = if launch.credential.is_some() {
        Network::OwnLoopback
    } else {
        Network::None
    };
    let identity = Identity::create(&profile_name(launch.folder.id()), network).map_err(
        missing(Part::Identity, "Windows did not create an AppContainer"),
    )?;
    let helpers = u32::from(launch.credential.is_some());
    let job = Job::create(launch.limits, helpers).map_err(missing(
        Part::Limits,
        "Windows did not set the limits of the job",
    ))?;
    let desktop = Desktop::create(launch.helper, identity.package()).map_err(missing(
        Part::System,
        "Windows did not create a separate desktop",
    ))?;
    let place = Place {
        identity: &identity,
        job: &job,
        desktop: &desktop,
    };

    // From here on, dropping `job` ends whatever has started.
    let (forwarder, port) = if launch.credential.is_some() {
        let (process, port) = start_forwarder(launch, &place)?;
        (Some(process), Some(port))
    } else {
        (None, None)
    };

    let broken = missing(Part::System, "Windows did not create a pipe");
    let (stdin_read, stdin) = pipe().map_err(broken)?;
    let (stdout, stdout_write) = pipe().map_err(broken)?;
    let (stderr, stderr_write) = pipe().map_err(broken)?;
    let variables =
        environment(launch, port).map_err(missing(Part::System, "Windows has no system folder"))?;
    let program = plain(launch.program);
    let tool = place.start(&Start {
        program: &program,
        arguments: launch.arguments,
        variables: &variables,
        folder: &plain(&launch.folder.work()),
        stdin: OwnedHandle::from(stdin_read),
        stdout: OwnedHandle::from(stdout_write),
        stderr: OwnedHandle::from(stderr_write),
        may_start_others: launch.limits.processes > 1,
    })?;
    Ok(Launched {
        running: Running {
            tool,
            job,
            _forwarder: forwarder,
            _desktop: desktop,
        },
        stdin: (!launch.stdin.is_empty()).then_some(stdin),
        stdout,
        stderr,
    })
}

struct Place<'a> {
    identity: &'a Identity,
    job: &'a Job,
    desktop: &'a Desktop,
}

impl Place<'_> {
    /// Creates a process that does not run yet, checks its isolation, and lets it run.
    fn start(&self, start: &Start<'_>) -> Result<Process, StartError> {
        let suspended =
            Process::create(start, self.identity, self.job, self.desktop).map_err(|error| {
                match error.raw_os_error() {
                    // `ERROR_BAD_EXE_FORMAT` and `ERROR_EXE_MACHINE_TYPE_MISMATCH`
                    Some(193 | 216) => StartError::Program(PathError::NotAProgram),
                    _ => StartError::missing(
                        Part::Identity,
                        "Windows did not start the program in an AppContainer",
                        error,
                    ),
                }
            })?;
        // SECURITY: a flag that Windows ignored would otherwise go unnoticed.
        suspended.check(self.identity, self.job).map_err(|error| {
            StartError::missing(Part::Identity, "the isolation is not complete", error)
        })?;
        suspended.resume().map_err(|error| {
            StartError::missing(Part::Processes, "Windows did not start the program", error)
        })
    }
}

/// Starts the forwarder and waits until it says on which port it listens.
fn start_forwarder(launch: &Launch<'_>, place: &Place<'_>) -> Result<(Process, u16), StartError> {
    let broken = |error| StartError::missing(Part::System, "Windows did not create a pipe", error);
    let (stdin, _) = pipe().map_err(broken)?;
    let (mut answer, stdout) = pipe().map_err(broken)?;
    let (_, stderr) = pipe().map_err(broken)?;
    let variables = environment(launch, None).map_err(broken)?;
    let process = place.start(&Start {
        program: &plain(&helper_folder(launch.folder).join(HELPER)),
        arguments: &["forward".into(), pipe::address(launch.folder).into()],
        variables: &variables,
        folder: &plain(&launch.folder.work()),
        stdin: OwnedHandle::from(stdin),
        stdout: OwnedHandle::from(stdout),
        stderr: OwnedHandle::from(stderr),
        may_start_others: false,
    })?;
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let mut port = [0; 2];
        let _ = send.send(
            answer
                .read_exact(&mut port)
                .map(|()| u16::from_be_bytes(port)),
        );
    });
    match receive.recv_timeout(PATIENCE) {
        Ok(Ok(port)) if port != 0 => Ok((process, port)),
        _ => Err(no_helper()),
    }
}

/// A program inside its job. Dropping it ends every process.
pub(crate) struct Running {
    tool: Process,
    job: Job,
    _forwarder: Option<Process>,
    _desktop: Desktop,
}

impl Running {
    /// Waits this long for the program to end or to reach a limit that Windows enforces.
    pub(crate) fn wait(&mut self, time: Duration) -> io::Result<Option<Ended>> {
        let code = self.tool.wait(time)?;
        if let Some(limit) = self.job.reached() {
            return Ok(Some(Ended::Limit(limit)));
        }
        Ok(code.map(|code| match code {
            0xC000_0000..=0xCFFF_FFFF | 0x8000_0001..=0x8000_00FF => Ended::Crashed(code),
            _ => Ended::Exited(code.cast_signed()),
        }))
    }

    pub(crate) fn used(&mut self) -> io::Result<Used> {
        self.job.used()
    }

    /// Ends every process and waits until the last one is gone.
    pub(crate) fn kill(&mut self) -> io::Result<()> {
        self.job.terminate()?;
        let start = Instant::now();
        while self.job.processes()? > 0 {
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
        method: "Windows AppContainer, restricted token and job",
        covers: vec![
            cover(
                Area::Files,
                "The program reaches its own copies, its working folder, and the files that \
                 Windows shows to every program.",
                Some("It can read the folders of Windows and of programs installed for everyone."),
            ),
            cover(
                Area::Network,
                "Without an exit it cannot create a socket. With an exit it reaches only its own \
                 forwarder. Name lookup is refused.",
                Some(
                    "With an exit, blocking depends on the Windows Filtering Platform, which is \
                     tested before the run. The program can learn the name and addresses of this \
                     computer.",
                ),
            ),
            cover(
                Area::Processes,
                "It cannot open other processes, and all of its own end with the run.",
                None,
            ),
            cover(
                Area::Settings,
                "It cannot read or change the settings of the person, or start with Windows.",
                Some("It can read the settings of this computer that every program may read."),
            ),
            cover(
                Area::Desktop,
                "It has an empty desktop of its own and no clipboard.",
                None,
            ),
            cover(
                Area::Resources,
                "Memory, processor time and processes are limited for the whole tree.",
                None,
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
