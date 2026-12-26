//! What Linux and macOS have in common.
//!
//! The engine never builds a sandbox in its own process. It starts the helper, sends it a
//! [`Plan`] over a private socket and waits for the answer. The helper isolates itself first and
//! then starts the program, so a failure in between can only end the helper.
#![allow(
    unsafe_code,
    reason = "process limits and disk facts are C functions of the system"
)]

use std::{
    ffi::OsString,
    fs::{self, File, Permissions},
    io::{self, BufRead, BufReader, PipeReader, Read, Write, pipe},
    os::{
        fd::OwnedFd,
        unix::{
            ffi::OsStrExt,
            fs::{DirBuilderExt, MetadataExt, PermissionsExt},
            net::UnixStream,
            process::{CommandExt, ExitStatusExt},
        },
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use tokio::net::UnixListener;

use crate::{
    Limit, Part, PathError, StartError,
    exit::Stream,
    folder::{Budget, RunFolder},
    system::{Ended, Launch},
};

/// The first argument of the helper that builds a sandbox.
pub(crate) const ISOLATE: &str = "isolate";

/// Variables that only the sandbox sets.
pub(crate) const VARIABLES: &[&str] = &["HOME", "LANG", "PATH", "TMPDIR"];

const PATIENCE: Duration = Duration::from_secs(10);
const LONGEST_MESSAGE: u64 = 16 * 1024 * 1024;

/// Everything the helper needs to know. It comes from the engine only.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Plan {
    /// The folder of the run, outside.
    pub(crate) folder: OsString,
    /// The program as the engine sees it.
    pub(crate) program: OsString,
    pub(crate) arguments: Vec<OsString>,
    pub(crate) variables: Vec<(String, OsString)>,
    pub(crate) limits: crate::Limits,
    /// Set if the program may use the exit.
    pub(crate) credential: Option<String>,
}

/// What the helper says, one line of JSON for each.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) enum Message {
    /// The first process of the run, as seen outside. It comes before [`Message::Started`].
    First(u32),
    /// The program runs in isolation.
    Started,
    Refused {
        part: Part,
        reason: String,
        fix: Option<String>,
        code: Option<i32>,
    },
    NotAProgram,
    Exited(i32),
    Killed(i32),
    Reached(ReachedLimit),
}

/// Limits that the system enforces inside.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(crate) enum ReachedLimit {
    CpuTime,
    Memory,
    File,
    Disk,
    Files,
}

pub(crate) fn send(mut stream: &UnixStream, message: &Message) -> io::Result<()> {
    let mut line = serde_json::to_vec(message)?;
    line.push(b'\n');
    stream.write_all(&line)
}

/// Reads the plan on the side of the helper.
pub(crate) fn read_plan(stream: &UnixStream) -> io::Result<Plan> {
    let mut line = Vec::new();
    BufReader::new(stream.take(LONGEST_MESSAGE)).read_until(b'\n', &mut line)?;
    Ok(serde_json::from_slice(&line)?)
}

pub(crate) fn create_private(folder: &Path) -> io::Result<()> {
    match fs::symlink_metadata(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            if let Some(parent) = folder.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::DirBuilder::new().mode(0o700).create(folder)
        }
        Err(error) => Err(error),
        Ok(facts) if !facts.is_dir() || facts.uid() != user() => {
            Err(io::ErrorKind::PermissionDenied.into())
        }
        Ok(_) => fs::set_permissions(folder, Permissions::from_mode(0o700)),
    }
}

pub(crate) fn user() -> u32 {
    // SAFETY: the call takes nothing and cannot fail.
    unsafe { libc::getuid() }
}

pub(crate) fn prepare(folder: &RunFolder) -> Result<(), StartError> {
    let made = [
        folder.path().to_owned(),
        folder.program(),
        folder.input(),
        folder.work(),
        folder.path().join("root"),
    ]
    .iter()
    .try_for_each(|path| fs::DirBuilder::new().mode(0o700).create(path));
    made.map_err(StartError::Folder)
}

/// The helper runs where it is installed.
pub(crate) fn copy_helper(_: &RunFolder, helper: &Path, _: &mut Budget) -> Result<(), StartError> {
    crate::path::open_program(helper).map(drop).map_err(|_| {
        StartError::missing(
            Part::Helper,
            "the helper program of the sandbox is missing",
            None,
        )
    })
}

/// Whether an open file really lies at this path.
pub(crate) fn is_at(file: &File, path: &Path) -> io::Result<bool> {
    let real = fs::canonicalize(path)?;
    let there = fs::symlink_metadata(&real)?;
    let here = file.metadata()?;
    Ok(real == path && there.dev() == here.dev() && there.ino() == here.ino())
}

pub(crate) fn names(file: &File) -> io::Result<u64> {
    Ok(file.metadata()?.nlink())
}

/// A sparse file can claim more than it takes. The larger number counts.
pub(crate) fn size_on_disk(path: &Path) -> io::Result<u64> {
    let facts = fs::symlink_metadata(path)?;
    if facts.is_dir() {
        return Ok(0);
    }
    Ok(facts.len().max(facts.blocks().saturating_mul(512)))
}

pub(crate) fn free_space(folder: &Path) -> io::Result<u64> {
    let folder = std::ffi::CString::new(folder.as_os_str().as_bytes())?;
    // SAFETY: the structure holds only numbers, for which zero is valid.
    let mut facts: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: the path ends with a zero and `facts` can hold the result.
    if unsafe { libc::statvfs(folder.as_ptr(), &raw mut facts) } != 0 {
        return Err(io::Error::last_os_error());
    }
    #[allow(
        clippy::useless_conversion,
        reason = "the types differ between the two systems"
    )]
    Ok(u64::from(facts.f_bavail).saturating_mul(u64::from(facts.f_frsize)))
}

/// Lets the person delete folders that a program closed.
pub(crate) fn unlock_tree(path: &Path) {
    let mut waiting = vec![path.to_owned()];
    while let Some(path) = waiting.pop() {
        let is_folder = fs::symlink_metadata(&path).is_ok_and(|facts| facts.is_dir());
        if !is_folder {
            continue;
        }
        let _ = fs::set_permissions(&path, Permissions::from_mode(0o700));
        if let Ok(entries) = fs::read_dir(&path) {
            waiting.extend(entries.flatten().map(|entry| entry.path()));
        }
    }
}

/// Folders that only an administrator can change.
pub(crate) struct SystemFolders;

impl SystemFolders {
    #[expect(clippy::unused_self, reason = "Windows has to ask for them")]
    pub(crate) fn contain(&self, path: &Path) -> bool {
        path.starts_with("/usr")
            && !path.starts_with("/usr/local")
            && fs::metadata(path).is_ok_and(|facts| facts.uid() == 0 && facts.mode() & 0o022 == 0)
    }
}

#[expect(clippy::unnecessary_wraps, reason = "Windows has to ask for them")]
pub(crate) fn system_folders() -> io::Result<SystemFolders> {
    Ok(SystemFolders)
}

/// A program for this system, or a script whose first line names one of the system.
pub(crate) fn check_program(file: &File) -> Result<(), PathError> {
    let mut start = [0; 4];
    let mut reader = file;
    reader.read_exact(&mut start)?;
    io::Seek::rewind(&mut reader)?;
    let is_native = if cfg!(target_os = "macos") {
        matches!(
            start,
            [0xcf, 0xfa, 0xed, 0xfe] | [0xca, 0xfe, 0xba, 0xbe | 0xbf]
        )
    } else {
        &start == b"\x7fELF"
    };
    if is_native || start.starts_with(b"#!") {
        Ok(())
    } else {
        Err(PathError::NotAProgram)
    }
}

/// Accepts connections from one run on a socket file in its folder.
pub(crate) struct Endpoint(UnixListener);

#[cfg(target_os = "linux")]
pub(crate) fn exit_socket(folder: &Path) -> PathBuf {
    folder.join("exit")
}

/// The path of a socket may have at most 104 bytes on macOS, so it cannot lie in the run's folder.
#[cfg(target_os = "macos")]
pub(crate) fn exit_socket(folder: &Path) -> PathBuf {
    let run = folder.file_name().unwrap_or_default();
    exit_folder(&run.to_string_lossy()).join("exit")
}

/// `run` is the name of the run's folder, which nobody can guess.
#[cfg(target_os = "macos")]
pub(crate) fn exit_folder(run: &str) -> PathBuf {
    Path::new("/private/tmp").join(format!("rawbyte-{run}"))
}

impl Endpoint {
    /// COMPAT: the path of a socket may have at most 108 bytes on Linux. The short way through an
    /// open folder works for every length.
    #[cfg(target_os = "linux")]
    pub(crate) fn open(folder: &RunFolder) -> io::Result<Self> {
        use std::os::fd::AsRawFd;
        let path = exit_socket(folder.path());
        let open = File::open(folder.path())?;
        let name = path.file_name().unwrap_or_default();
        let short = Path::new("/proc/self/fd")
            .join(open.as_raw_fd().to_string())
            .join(name);
        UnixListener::bind(short).map(Self)
    }

    /// The folder fails to be created if it exists, so a planted one is never used. It is deleted
    /// together with the folder of the run.
    #[cfg(target_os = "macos")]
    pub(crate) fn open(folder: &RunFolder) -> io::Result<Self> {
        let path = exit_socket(folder.path());
        if let Some(own) = path.parent() {
            fs::DirBuilder::new().mode(0o700).create(own)?;
        }
        UnixListener::bind(path).map(Self)
    }

    pub(crate) async fn accept(&mut self) -> io::Result<Stream> {
        let (stream, _) = self.0.accept().await?;
        Ok(Box::new(stream))
    }
}

/// The engine's side of a running helper.
pub(crate) struct Helper {
    pub(crate) child: Child,
    control: BufReader<UnixStream>,
    line: Vec<u8>,
    /// The first process of the run.
    pub(crate) first: u32,
}

/// Starts the helper and waits until the program runs in isolation.
///
/// `ready` is called between the start of the helper and the moment it learns what to do.
pub(crate) fn start_helper(
    launch: &Launch<'_>,
    ready: impl FnOnce(u32),
) -> Result<(Helper, PipeReader, PipeReader), StartError> {
    let broken = |error| StartError::missing(Part::System, "the system refused a pipe", error);
    let (near, far) = UnixStream::pair().map_err(broken)?;
    let (stdout, stdout_write) = pipe().map_err(broken)?;
    let (stderr, stderr_write) = pipe().map_err(broken)?;
    let child = Command::new(launch.helper)
        .arg(ISOLATE)
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::from(OwnedFd::from(far)))
        .stdout(stdout_write)
        .stderr(stderr_write)
        .process_group(0)
        .spawn()
        .map_err(|error| {
            StartError::missing(
                Part::Helper,
                "the helper program of the sandbox is missing or does not start",
                error,
            )
        })?;
    ready(child.id());
    let mut helper = Helper {
        child,
        control: BufReader::new(near),
        line: Vec::new(),
        first: 0,
    };
    let plan = Plan {
        folder: launch.folder.path().into(),
        program: launch.program.into(),
        arguments: launch.arguments.to_vec(),
        variables: launch.variables.to_vec(),
        limits: *launch.limits,
        credential: launch.credential.map(str::to_owned),
    };
    let sent = serde_json::to_vec(&plan)
        .map_err(io::Error::from)
        .and_then(|mut line| {
            line.push(b'\n');
            helper.control.get_ref().write_all(&line)
        });
    sent.map_err(broken)?;
    let start = Instant::now();
    loop {
        match helper.message(Duration::from_millis(50)) {
            Ok(Some(Message::First(first))) => helper.first = first,
            Ok(Some(Message::Started)) if helper.first != 0 => {
                return Ok((helper, stdout, stderr));
            }
            Ok(Some(Message::Refused {
                part,
                reason,
                fix,
                code,
            })) => {
                let error =
                    StartError::missing(part, reason, code.map(io::Error::from_raw_os_error));
                return Err(match fix {
                    Some(fix) => error.with_fix(fix),
                    None => error,
                });
            }
            Ok(Some(Message::NotAProgram)) => {
                return Err(StartError::Program(PathError::NotAProgram));
            }
            Ok(None) if start.elapsed() < PATIENCE => {}
            other => {
                return Err(StartError::missing(
                    Part::Helper,
                    "the helper program of the sandbox did not answer",
                    other.err(),
                ));
            }
        }
    }
}

impl Helper {
    /// The next message, if it comes in time.
    pub(crate) fn message(&mut self, time: Duration) -> io::Result<Option<Message>> {
        let time = time.max(Duration::from_millis(1));
        match self.control.get_ref().set_read_timeout(Some(time)) {
            // COMPAT: macOS refuses this once the helper has closed its side. Its last message can
            // still be read then, and reading no longer waits.
            Err(error)
                if cfg!(target_os = "macos") && error.kind() == io::ErrorKind::InvalidInput => {}
            other => other?,
        }
        let read = (&mut self.control)
            .take(LONGEST_MESSAGE)
            .read_until(b'\n', &mut self.line);
        match read {
            Ok(_) if self.line.ends_with(b"\n") => {
                let message = serde_json::from_slice(&self.line)?;
                self.line.clear();
                Ok(Some(message))
            }
            Ok(_) => Err(io::ErrorKind::UnexpectedEof.into()),
            // A piece that already came stays in `line`.
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    pub(crate) fn ended(&mut self, time: Duration) -> io::Result<Option<Ended>> {
        Ok(match self.message(time)? {
            Some(Message::Exited(code)) => Some(Ended::Exited(code)),
            Some(Message::Killed(signal)) => Some(Ended::Crashed(signal.unsigned_abs())),
            Some(Message::Reached(limit)) => Some(Ended::Limit(match limit {
                ReachedLimit::CpuTime => Limit::CpuTime,
                ReachedLimit::Memory => Limit::Memory,
                ReachedLimit::File => Limit::File,
                ReachedLimit::Disk => Limit::Disk,
                ReachedLimit::Files => Limit::Files,
            })),
            Some(_) => return Err(io::ErrorKind::InvalidData.into()),
            None => None,
        })
    }
}

impl Helper {
    /// Tells the helper that the engine is done with this run.
    pub(crate) fn close(&self) {
        let _ = self.control.get_ref().shutdown(std::net::Shutdown::Both);
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        self.close();
        // On macOS only the helper can end the program, so it gets the time for it.
        let start = Instant::now();
        while cfg!(target_os = "macos")
            && start.elapsed() < PATIENCE
            && matches!(self.child.try_wait(), Ok(None))
        {
            std::thread::sleep(Duration::from_millis(1));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Translates how a program ended. `most_memory` is what its largest process used.
pub(crate) fn ending(
    status: std::process::ExitStatus,
    most_memory: u64,
    limits: &crate::Limits,
) -> Message {
    let has_failed = !status.success();
    match status.signal() {
        Some(libc::SIGXCPU) => Message::Reached(ReachedLimit::CpuTime),
        Some(libc::SIGXFSZ) => Message::Reached(ReachedLimit::File),
        _ if has_failed && most_memory >= limits.memory_bytes => {
            Message::Reached(ReachedLimit::Memory)
        }
        Some(signal) => Message::Killed(signal),
        None => Message::Exited(status.code().unwrap_or_default()),
    }
}

/// Sets one limit for this process and everything it starts, and reads it back.
pub(crate) fn set_limit(which: Resource, value: u64) -> io::Result<()> {
    let limit = libc::rlimit {
        rlim_cur: value,
        rlim_max: value,
    };
    let mut active = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: both structures live during the calls.
    let is_set = unsafe {
        libc::setrlimit(which, &raw const limit) == 0
            && libc::getrlimit(which, &raw mut active) == 0
    };
    if !is_set {
        return Err(io::Error::last_os_error());
    }
    if active.rlim_cur == value && active.rlim_max == value {
        Ok(())
    } else {
        Err(io::Error::other("the system changed a limit"))
    }
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub(crate) type Resource = libc::__rlimit_resource_t;
#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
pub(crate) type Resource = libc::c_int;

/// Limits that both systems set in the same way.
pub(crate) fn set_common_limits(limits: &crate::Limits) -> io::Result<()> {
    // The seconds are rounded up. The engine enforces the exact time from outside.
    set_limit(
        libc::RLIMIT_CPU,
        limits.cpu_time.as_secs().saturating_add(1),
    )?;
    set_limit(libc::RLIMIT_FSIZE, limits.file_bytes)?;
    set_limit(libc::RLIMIT_CORE, 0)?;
    set_limit(libc::RLIMIT_NOFILE, 1024)
}

/// The whole environment of the program. Nothing is taken from the engine.
pub(crate) fn environment(plan: &Plan, work: &Path, port: u16) -> Vec<(OsString, OsString)> {
    let mut variables: Vec<(OsString, OsString)> = vec![
        ("PATH".into(), "/usr/bin:/bin".into()),
        ("HOME".into(), work.into()),
        ("TMPDIR".into(), work.into()),
        ("LANG".into(), "C.UTF-8".into()),
    ];
    if let Some(credential) = &plan.credential {
        for (name, value) in crate::exit::variables(port, credential) {
            variables.push((name.into(), value.into()));
        }
    }
    for (name, value) in &plan.variables {
        variables.push((name.into(), value.clone()));
    }
    variables
}
