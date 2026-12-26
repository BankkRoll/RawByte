//! The helper's work on Linux: it builds the sandbox around itself.
//!
//! 1. The helper reads the plan and moves into new namespaces.
//! 2. It copies itself. The copy is the first process of the PID namespace, and with its end the
//!    kernel ends every other process there.
//! 3. The copy builds a new root, turns on its own loopback and starts the forwarder's listener.
//! 4. It copies itself once more. That copy gives up every right, applies Landlock and seccomp,
//!    and becomes the program.
//! 5. The first process serves the forwarder, waits for the program, ends what is left, copies
//!    the files of the working folder out, and reports.

use std::{
    ffi::OsString,
    fs::{self, File},
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, OwnedFd},
        unix::{
            fs::{OpenOptionsExt, symlink},
            net::UnixStream,
            process::CommandExt,
        },
    },
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    time::{Duration, Instant},
};

use landlock::{
    ABI, Access, AccessFs, AccessNet, CompatLevel, Compatible, NetPort, PathBeneath, PathFd,
    Ruleset, RulesetAttr, RulesetCreatedAttr, RulesetStatus, Scope,
};

use super::{
    super::unix::{
        Message, Plan, ReachedLimit, ending, exit_socket, read_plan, send, set_common_limits,
        set_limit, user,
    },
    filter,
    kernel::{self, Side},
};
use crate::{Limits, Part, helper::forward};

/// The network is the run's own, so the port can be the same for all.
const PORT: u16 = 8118;
/// Threads of all processes together, besides one for each process.
const THREADS: u64 = 256;
const TICK: Duration = Duration::from_millis(4);
/// How long a program may stay busy before its start counts as failed.
const BUSY_PATIENCE: Duration = Duration::from_secs(2);
/// Room for the folders that the sandbox makes itself.
const OWN_FILES: u32 = 8;

/// Folders of the system that every program may read and run.
const SYSTEM: [&str; 7] = [
    "/usr", "/bin", "/sbin", "/lib", "/lib32", "/lib64", "/libx32",
];
/// Settings without which libraries, certificates or time zones are not found.
const SETTINGS: [&str; 10] = [
    "/etc/alternatives",
    "/etc/ca-certificates",
    "/etc/crypto-policies",
    "/etc/ld.so.cache",
    "/etc/ld.so.conf",
    "/etc/ld.so.conf.d",
    "/etc/localtime",
    "/etc/pki/ca-trust",
    "/etc/pki/tls/certs",
    "/etc/ssl/certs",
];
const DEVICES: [&str; 5] = [
    "/dev/full",
    "/dev/null",
    "/dev/random",
    "/dev/urandom",
    "/dev/zero",
];

/// A step that failed, with words for people.
struct Refusal {
    part: Part,
    reason: String,
    fix: Option<String>,
    error: Option<io::Error>,
}

fn refuse(part: Part, reason: &'static str) -> impl Fn(io::Error) -> Refusal {
    move |error| Refusal {
        part,
        reason: reason.to_owned(),
        fix: None,
        error: Some(error),
    }
}

impl Refusal {
    fn message(self) -> Message {
        Message::Refused {
            part: self.part,
            reason: self.reason,
            fix: self.fix,
            code: self.error.and_then(|error| error.raw_os_error()),
        }
    }
}

/// The first process of the helper, outside of every namespace.
pub(crate) fn isolate() -> ExitCode {
    // Standard input is the engine's private socket.
    let Ok(control) = io::stdin().as_fd_owned().map(UnixStream::from) else {
        return ExitCode::FAILURE;
    };
    let result = kernel::die_with_parent()
        .and_then(|()| read_plan(&control))
        .map_err(refuse(Part::Helper, "the plan of the run cannot be read"))
        .and_then(|plan| enter(&plan, &control));
    match result {
        Ok(code) => code,
        Err(refusal) => {
            let _ = send(&control, &refusal.message());
            ExitCode::FAILURE
        }
    }
}

trait Owned {
    fn as_fd_owned(&self) -> io::Result<OwnedFd>;
}

impl Owned for io::Stdin {
    fn as_fd_owned(&self) -> io::Result<OwnedFd> {
        use std::os::fd::AsFd;
        self.as_fd().try_clone_to_owned()
    }
}

fn enter(plan: &Plan, control: &UnixStream) -> Result<ExitCode, Refusal> {
    let (user, group) = (user(), kernel::group());
    if user == 0 {
        return Err(Refusal {
            part: Part::Identity,
            reason: "the engine runs as root, and limits for processes do not apply to root".into(),
            fix: Some("Start Rawbyte as a normal user.".into()),
            error: None,
        });
    }
    kernel::unshare()
        .and_then(|()| fs::write("/proc/self/setgroups", "deny"))
        .and_then(|()| fs::write("/proc/self/uid_map", format!("{user} {user} 1")))
        .and_then(|()| fs::write("/proc/self/gid_map", format!("{group} {group} 1")))
        // Ubuntu lets the call above succeed and then refuses every right that it gave.
        .and_then(|()| {
            kernel::mount(
                Path::new("none"),
                Path::new("/"),
                "",
                libc::MS_REC | libc::MS_PRIVATE,
                "",
            )
        })
        .map_err(explain_namespaces)?;
    // Changing the identity can clear this.
    kernel::die_with_parent()
        .map_err(refuse(Part::Processes, "the run could outlive the engine"))?;
    let (mut go, mut tell) = io::pipe().map_err(refuse(Part::System, "no pipe"))?;
    match kernel::fork().map_err(refuse(Part::Identity, "no process could be started"))? {
        Side::Parent(first) => {
            drop(go);
            let told = send(control, &Message::First(first.unsigned_abs()))
                .and_then(|()| tell.write_all(b"1"));
            if told.is_err() {
                return Ok(ExitCode::FAILURE);
            }
            drop(tell);
            // Nothing else to do: the engine ends this process, and with it the first one.
            while kernel::next_gone(true).is_ok() {}
            Ok(ExitCode::SUCCESS)
        }
        Side::Child => {
            drop(tell);
            // The engine learns the number of this process before anything else from it.
            let result = kernel::die_with_parent()
                .and_then(|()| go.read_exact(&mut [0; 1]))
                .map_err(refuse(Part::Processes, "the run could outlive the engine"))
                .and_then(|()| first_process(plan, control));
            if let Err(refusal) = result {
                let _ = send(control, &refusal.message());
            }
            std::process::exit(0);
        }
    }
}

/// Says in plain words why this system gives no namespace, and what helps.
fn explain_namespaces(error: io::Error) -> Refusal {
    let setting = |path: &str| {
        fs::read_to_string(path)
            .ok()
            .and_then(|text| text.trim().parse::<u64>().ok())
    };
    let (reason, fix) =
        if setting("/proc/sys/kernel/apparmor_restrict_unprivileged_userns") == Some(1) {
            (
                "AppArmor does not let programs without a profile isolate themselves",
                "Install Rawbyte from its package, which brings an AppArmor profile for \
                 rawbyte-sandbox-helper with the rule `userns,`. Without the package, add such a \
                 profile in /etc/apparmor.d and load it with `apparmor_parser -r`.",
            )
        } else if setting("/proc/sys/kernel/unprivileged_userns_clone") == Some(0) {
            (
                "this system does not let normal users create namespaces",
                "An administrator can allow it with `sysctl kernel.unprivileged_userns_clone=1`.",
            )
        } else if setting("/proc/sys/user/max_user_namespaces") == Some(0) {
            (
                "the number of user namespaces is set to zero",
                "An administrator can raise it with `sysctl user.max_user_namespaces=15000`.",
            )
        } else {
            (
                "the kernel does not let this user create namespaces",
                "Inside a container, allow user namespaces and mounts, or run Rawbyte outside it.",
            )
        };
    Refusal {
        part: Part::Identity,
        reason: reason.into(),
        fix: Some(fix.into()),
        error: Some(error),
    }
}

fn first_process(plan: &Plan, control: &UnixStream) -> Result<(), Refusal> {
    let files = refuse(Part::Files, "the private file system could not be built");
    let outside = PathBuf::from(&plan.folder);
    let work_outside = File::open(outside.join("work")).map_err(&files)?;
    let stdin = File::open(outside.join("stdin")).or_else(|_| File::open("/dev/null"));
    let stdin = stdin.map_err(&files)?;
    let program = build_root(plan, &outside).map_err(&files)?;
    kernel::start_loopback().map_err(refuse(
        Part::Network,
        "the private network could not be built",
    ))?;
    kernel::hide_from_others().map_err(refuse(
        Part::Processes,
        "the first process could not be protected",
    ))?;

    // The runtime has one thread, so copying the process below stays safe.
    let network = refuse(Part::Network, "the forwarder could not start");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(&network)?;
    let listener = if plan.credential.is_some() {
        Some(runtime.block_on(forward::listen(PORT)).map_err(&network)?)
    } else {
        None
    };
    let filters = filter::programs(plan.limits.processes == 1).map_err(|error| {
        refuse(
            Part::System,
            "the filter for system calls could not be built",
        )(io::Error::other(error))
    })?;

    // This pipe closes when the program starts, and brings the reason if it does not.
    let (mut failed, failure) = io::pipe().map_err(refuse(Part::System, "no pipe"))?;
    match kernel::fork().map_err(refuse(Part::Processes, "no process could be started"))? {
        Side::Child => {
            drop(failed);
            let refusal = become_program(plan, &program, &stdin, &filters);
            let message = if refusal.part == Part::Helper {
                Message::NotAProgram
            } else {
                refusal.message()
            };
            let _ = serde_json::to_writer(failure, &message);
            std::process::exit(1);
        }
        Side::Parent(tool) => {
            drop(failure);
            drop(stdin);
            let mut text = Vec::new();
            failed
                .read_to_end(&mut text)
                .map_err(refuse(Part::System, "the program did not answer"))?;
            if let Ok(message) = serde_json::from_slice::<Message>(&text) {
                let _ = send(control, &message);
                return Ok(());
            }
            send(control, &Message::Started)
                .map_err(refuse(Part::Processes, "the engine is gone"))?;
            runtime.block_on(async {
                let watch = watch(tool, plan, control, &work_outside);
                match listener {
                    None => watch.await,
                    Some((listener, _)) => {
                        let serve = forward::serve(listener, || {
                            tokio::net::UnixStream::connect("/run/exit")
                        });
                        tokio::select! {
                            () = watch => {}
                            _ = serve => {}
                        }
                    }
                }
            });
            Ok(())
        }
    }
}

/// Builds a file system that contains nothing but what the program may see, and enters it.
fn build_root(plan: &Plan, outside: &Path) -> io::Result<PathBuf> {
    let root = outside.join("root");
    let nothing = Path::new("none");
    let own = libc::MS_NOSUID | libc::MS_NODEV;
    let closed = libc::MOUNT_ATTR_NOSUID | libc::MOUNT_ATTR_NODEV;
    let data = closed | libc::MOUNT_ATTR_NOEXEC;
    kernel::mount(nothing, &root, "tmpfs", own, "size=1m,mode=755")?;
    let inner = |path: &str| root.join(path.trim_start_matches('/'));

    for path in SYSTEM {
        match fs::symlink_metadata(path) {
            // `/bin` and others are links to a part of `/usr` on current systems.
            Ok(facts) if facts.is_symlink() => symlink(fs::read_link(path)?, inner(path))?,
            Ok(_) => show(Path::new(path), &inner(path), closed)?,
            Err(_) => {}
        }
    }
    for path in SETTINGS {
        if fs::metadata(path).is_ok() {
            show(&fs::canonicalize(path)?, &inner(path), data)?;
        }
    }
    fs::create_dir_all(inner("/etc"))?;
    let user = user();
    fs::write(
        inner("/etc/passwd"),
        format!(
            "user:x:{user}:{}:user:/work:/usr/sbin/nologin\n",
            kernel::group()
        ),
    )?;
    fs::write(inner("/etc/hosts"), "127.0.0.1 localhost\n::1 localhost\n")?;

    show(&outside.join("program"), &inner("/program"), closed)?;
    show(&outside.join("input"), &inner("/input"), data)?;
    for device in DEVICES {
        // Devices do not work on a mount without them, so only this flag is left out.
        show(
            Path::new(device),
            &inner(device),
            libc::MOUNT_ATTR_NOSUID | libc::MOUNT_ATTR_NOEXEC,
        )?;
    }
    symlink("/proc/self/fd", inner("/dev/fd"))?;
    if plan.credential.is_some() {
        show(&exit_socket(outside), &inner("/run/exit"), data)?;
    }

    let size = format!(
        "size={},nr_inodes={},mode=700",
        plan.limits.disk_bytes,
        plan.limits.files.saturating_add(OWN_FILES)
    );
    let quiet = own | libc::MS_NOEXEC;
    fs::create_dir(inner("/work"))?;
    kernel::mount(nothing, &inner("/work"), "tmpfs", quiet, &size)?;
    symlink("/work", inner("/tmp"))?;
    fs::create_dir(inner("/proc"))?;
    kernel::mount(nothing, &inner("/proc"), "proc", quiet, "")?;

    kernel::change_root(&root)?;
    kernel::mount(
        nothing,
        Path::new("/"),
        "",
        libc::MS_REMOUNT | libc::MS_RDONLY | own,
        "",
    )?;
    // A program of the system keeps its place. A copy lies in the folder of the run.
    let program = Path::new(&plan.program);
    Ok(program.strip_prefix(outside.join("program")).map_or_else(
        |_| program.to_owned(),
        |rest| Path::new("/program").join(rest),
    ))
}

/// Shows a file or folder of the system, read only, with everything mounted below it.
fn show(from: &Path, to: &Path, flags: u64) -> io::Result<()> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    if fs::metadata(from)?.is_dir() {
        fs::create_dir_all(to)?;
    } else {
        File::create(to)?;
    }
    kernel::mount(from, to, "", libc::MS_BIND | libc::MS_REC, "")?;
    kernel::restrict_mount(to, libc::MOUNT_ATTR_RDONLY | flags)
}

/// Gives up everything and starts the program. It returns only if that fails.
fn become_program(
    plan: &Plan,
    program: &Path,
    stdin: &File,
    filters: &[seccompiler::BpfProgram; 2],
) -> Refusal {
    let isolate = || -> Result<(), Refusal> {
        let limits = refuse(Part::Limits, "the system did not set a limit");
        kernel::new_session().map_err(&limits)?;
        set_common_limits(&plan.limits).map_err(&limits)?;
        // The kernel counts threads here, so there has to be room for them. The engine counts the
        // processes, and with a limit of one the filter below refuses a second.
        let tasks = u64::from(plan.limits.processes).saturating_add(THREADS);
        set_limit(libc::RLIMIT_NPROC, tasks).map_err(&limits)?;
        // A little more than allowed, so that the engine sees the limit pass and can name it.
        let memory = plan.limits.memory_bytes;
        let memory = memory.saturating_add(memory.checked_div(4).unwrap_or(0));
        set_limit(libc::RLIMIT_DATA, memory).map_err(&limits)?;
        set_limit(libc::RLIMIT_MEMLOCK, 0).map_err(&limits)?;
        std::env::set_current_dir("/work").map_err(&limits)?;
        kernel::use_as_stdin(stdin).map_err(&limits)?;
        kernel::close_the_rest_on_start()
            .map_err(refuse(Part::System, "open files could reach the program"))?;
        kernel::no_new_rights()
            .and_then(|()| kernel::drop_capabilities())
            .map_err(refuse(
                Part::Identity,
                "the rights of the program could not be taken",
            ))?;
        close_files(plan.credential.is_some()).map_err(|error| Refusal {
            part: Part::Files,
            reason: format!("Landlock does not work on this kernel: {error}"),
            fix: Some("Use a kernel of 5.13 or later with `landlock` in its `lsm=` list.".into()),
            error: None,
        })?;
        for filter in filters {
            seccompiler::apply_filter(filter).map_err(|error| {
                refuse(Part::System, "the filter for system calls was refused")(io::Error::other(
                    error,
                ))
            })?;
        }
        Ok(())
    };
    if let Err(refusal) = isolate() {
        return refusal;
    }
    let variables: Vec<(OsString, OsString)> =
        super::super::unix::environment(plan, Path::new("/work"), PORT);
    let mut command = Command::new(program);
    command.args(&plan.arguments).env_clear().envs(variables);
    let start = Instant::now();
    let mut error = command.exec();
    // A run that starts at the same moment holds the engine's open files until its helper begins.
    // The copy of this program can be one of them, and many kernels start no file that is open for
    // writing.
    while error.kind() == io::ErrorKind::ExecutableFileBusy && start.elapsed() < BUSY_PATIENCE {
        std::thread::sleep(Duration::from_millis(5));
        error = command.exec();
    }
    // `Helper` stands for a file that the kernel cannot start. Everything else is isolation.
    refuse(Part::Helper, "the program could not be started")(error)
}

/// Applies Landlock: the file system once more, sockets and signals.
fn close_files(has_exit: bool) -> Result<(), Box<dyn std::error::Error>> {
    // Every right up to this version is refused where the kernel knows it. The first version is
    // required, because a sandbox without any Landlock is not the one that was promised.
    let known = ABI::V6;
    let read = AccessFs::from_read(known);
    let look = AccessFs::ReadFile | AccessFs::ReadDir;
    let mut rules = Ruleset::default()
        .set_compatibility(CompatLevel::HardRequirement)
        .handle_access(AccessFs::from_all(ABI::V1))?
        .set_compatibility(CompatLevel::BestEffort)
        .handle_access(AccessFs::from_all(known))?
        .handle_access(AccessNet::from_all(known))?
        .scope(Scope::from_all(known))?
        .create()?;
    for path in SYSTEM.into_iter().chain(["/program"]) {
        if fs::metadata(path).is_ok() {
            rules = rules.add_rule(PathBeneath::new(PathFd::new(path)?, read))?;
        }
    }
    for path in ["/etc", "/input", "/proc"] {
        rules = rules.add_rule(PathBeneath::new(PathFd::new(path)?, look))?;
    }
    for path in DEVICES {
        let rights = AccessFs::ReadFile | AccessFs::WriteFile;
        rules = rules.add_rule(PathBeneath::new(PathFd::new(path)?, rights))?;
    }
    let work = AccessFs::from_all(known) & !AccessFs::Execute;
    rules = rules.add_rule(PathBeneath::new(PathFd::new("/work")?, work))?;
    if has_exit {
        rules = rules.add_rule(NetPort::new(PORT, AccessNet::ConnectTcp))?;
    }
    let status = rules.restrict_self()?;
    if status.ruleset == RulesetStatus::NotEnforced || !status.no_new_privs {
        return Err("the kernel did not apply it".into());
    }
    Ok(())
}

/// Waits for the program, then ends everything and reports.
async fn watch(tool: libc::pid_t, plan: &Plan, control: &UnixStream, outside: &File) {
    let _ = control.set_nonblocking(true);
    let mut most_memory = 0;
    let status = loop {
        match kernel::next_gone(false) {
            Ok(Some(gone)) => {
                most_memory = gone.memory.max(most_memory);
                if gone.process == tool {
                    break gone.status;
                }
            }
            Ok(None) => {
                // The engine never says anything more. The end of the socket is its death.
                let mut nothing = [0; 1];
                let mut engine = control;
                if matches!(engine.read(&mut nothing), Ok(0)) {
                    return;
                }
                tokio::time::sleep(TICK).await;
            }
            Err(_) => return,
        }
    };
    kernel::end_all_others();
    while kernel::next_gone(true).is_ok() {}
    let _ = control.set_nonblocking(false);
    let full = kernel::is_full(Path::new("/work")).unwrap_or_default();
    let message = if !status.success() && full.0 {
        Message::Reached(ReachedLimit::Disk)
    } else if !status.success() && full.1 {
        Message::Reached(ReachedLimit::Files)
    } else {
        ending(status, most_memory, &plan.limits)
    };
    let message = match copy_out(outside, &plan.limits) {
        Ok(None) => message,
        Ok(Some(limit)) => Message::Reached(limit),
        // Without a message, the engine reports that it lost control.
        Err(_) => return,
    };
    let _ = send(control, &message);
}

/// Copies normal files and folders of the working folder to the folder that the engine reads.
///
/// Every other process is gone, so nothing changes any more. Links and pipes are left behind.
/// Returns the limit that the files pass. A file with holes can be larger than the folder.
fn copy_out(outside: &File, limits: &Limits) -> io::Result<Option<ReachedLimit>> {
    // The folder lies outside of the new root. This process still holds it open.
    let target = PathBuf::from(format!("/proc/self/fd/{}", outside.as_raw_fd()));
    let mut waiting = vec![PathBuf::new()];
    let mut left = limits.files;
    let mut bytes = limits.disk_bytes;
    while let Some(inner) = waiting.pop() {
        for entry in fs::read_dir(Path::new("/work").join(&inner))? {
            let entry = entry?;
            let Some(rest) = left.checked_sub(1) else {
                return Ok(Some(ReachedLimit::Files));
            };
            left = rest;
            let inner = inner.join(entry.file_name());
            let kind = entry.file_type()?;
            if kind.is_dir() {
                fs::create_dir(target.join(&inner))?;
                waiting.push(inner);
            } else if kind.is_file() {
                // A program can take the right to read from its own file.
                let Ok(mut from) = fs::OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_NOFOLLOW)
                    .open(entry.path())
                else {
                    continue;
                };
                let Some(rest) = bytes.checked_sub(from.metadata()?.len()) else {
                    return Ok(Some(ReachedLimit::Disk));
                };
                bytes = rest;
                let mut to = fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open(target.join(&inner))?;
                io::copy(&mut from, &mut to)?;
            }
        }
    }
    Ok(None)
}
