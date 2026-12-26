//! System calls that the standard library does not offer, each behind a safe function.
#![allow(
    unsafe_code,
    reason = "namespaces, mounts and capabilities are only system calls"
)]

use std::{
    ffi::CString,
    fs::File,
    io,
    mem::zeroed,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::{ffi::OsStrExt, process::ExitStatusExt},
    },
    path::Path,
    process::ExitStatus,
};

fn check(result: libc::c_int) -> io::Result<libc::c_int> {
    if result == -1 {
        Err(io::Error::last_os_error())
    } else {
        Ok(result)
    }
}

fn text(path: &Path) -> io::Result<CString> {
    CString::new(path.as_os_str().as_bytes()).map_err(io::Error::from)
}

pub(super) fn ticks_per_second() -> u64 {
    // SAFETY: the call takes a constant and has no effect.
    u64::try_from(unsafe { libc::sysconf(libc::_SC_CLK_TCK) })
        .unwrap_or(100)
        .max(1)
}

/// Moves this process into new namespaces. Its next child is the first process of the PID one.
pub(super) fn unshare() -> io::Result<()> {
    let flags = libc::CLONE_NEWUSER
        | libc::CLONE_NEWNS
        | libc::CLONE_NEWPID
        | libc::CLONE_NEWNET
        | libc::CLONE_NEWIPC
        | libc::CLONE_NEWUTS
        | libc::CLONE_NEWCGROUP;
    // SAFETY: the call takes only flags, and this process has one thread.
    check(unsafe { libc::unshare(flags) }).map(drop)
}

/// Which side of a fork this is.
pub(super) enum Side {
    Child,
    Parent(libc::pid_t),
}

/// Copies this process.
///
/// IMPORTANT: only the helper may call this, and only while it has one thread. In a process with
/// several threads, the copy could wait forever for a lock that no thread holds any more.
pub(super) fn fork() -> io::Result<Side> {
    // SAFETY: the helper has one thread here, so every lock is in a normal state in the copy.
    match check(unsafe { libc::fork() })? {
        0 => Ok(Side::Child),
        child => Ok(Side::Parent(child)),
    }
}

/// Asks the kernel to end this process as soon as the thread that started it ends.
pub(super) fn die_with_parent() -> io::Result<()> {
    // SAFETY: the call takes only numbers.
    check(unsafe { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL, 0, 0, 0) }).map(drop)
}

/// Closes `/proc/<n>` of this process and its memory to others with the same user.
pub(super) fn hide_from_others() -> io::Result<()> {
    // SAFETY: the call takes only numbers.
    check(unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) }).map(drop)
}

pub(super) fn mount(
    source: &Path,
    target: &Path,
    kind: &str,
    flags: libc::c_ulong,
    options: &str,
) -> io::Result<()> {
    let (source, target) = (text(source)?, text(target)?);
    let (kind, options) = (CString::new(kind)?, CString::new(options)?);
    // SAFETY: all four texts end with a zero and live during the call.
    check(unsafe {
        libc::mount(
            source.as_ptr(),
            target.as_ptr(),
            kind.as_ptr(),
            flags,
            options.as_ptr().cast(),
        )
    })
    .map(drop)
}

/// Adds restrictions to a mount and to everything mounted below it.
pub(super) fn restrict_mount(target: &Path, attributes: u64) -> io::Result<()> {
    let target = text(target)?;
    let change = libc::mount_attr {
        attr_set: attributes,
        attr_clr: 0,
        propagation: 0,
        userns_fd: 0,
    };
    // SAFETY: the path ends with a zero, and the size is that of the structure behind the pointer.
    let result = unsafe {
        libc::syscall(
            libc::SYS_mount_setattr,
            libc::AT_FDCWD,
            target.as_ptr(),
            libc::AT_RECURSIVE,
            &raw const change,
            size_of::<libc::mount_attr>(),
        )
    };
    check(i32::try_from(result).unwrap_or(-1)).map(drop)
}

/// Makes a folder the root, and removes the old one with everything below it.
pub(super) fn change_root(root: &Path) -> io::Result<()> {
    std::env::set_current_dir(root)?;
    let here = c".";
    // SAFETY: the texts are constants. The old root is stacked over the new one and then removed.
    let result = unsafe { libc::syscall(libc::SYS_pivot_root, here.as_ptr(), here.as_ptr()) };
    check(i32::try_from(result).unwrap_or(-1))?;
    // SAFETY: the text is a constant.
    check(unsafe { libc::umount2(here.as_ptr(), libc::MNT_DETACH) })?;
    std::env::set_current_dir("/")
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::unnecessary_cast,
    reason = "the type of this argument differs between C libraries"
)]
const READ_FLAGS: libc::Ioctl = libc::SIOCGIFFLAGS as libc::Ioctl;
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::unnecessary_cast,
    reason = "as above"
)]
const WRITE_FLAGS: libc::Ioctl = libc::SIOCSIFFLAGS as libc::Ioctl;

/// Turns on the loopback of a new network namespace.
pub(super) fn start_loopback() -> io::Result<()> {
    // SAFETY: the call takes only numbers.
    let socket =
        check(unsafe { libc::socket(libc::AF_INET, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, 0) })?;
    // SAFETY: the call succeeded, so the number is open and belongs to nobody else.
    let socket = unsafe { OwnedFd::from_raw_fd(socket) };
    // SAFETY: the structure holds only numbers, for which zero is valid.
    let mut request: libc::ifreq = unsafe { zeroed() };
    for (place, letter) in request.ifr_name.iter_mut().zip(b"lo") {
        *place = libc::c_char::from_ne_bytes([*letter]);
    }
    // SAFETY: the request names an interface and has room for the answer.
    check(unsafe { libc::ioctl(socket.as_raw_fd(), READ_FLAGS, &raw mut request) })?;
    // SAFETY: the call above filled this member of the union.
    let flags = unsafe { request.ifr_ifru.ifru_flags };
    request.ifr_ifru.ifru_flags = flags | libc::c_short::try_from(libc::IFF_UP).unwrap_or(1);
    // SAFETY: as above.
    check(unsafe { libc::ioctl(socket.as_raw_fd(), WRITE_FLAGS, &raw mut request) }).map(drop)
}

/// Gives up every capability, now and for programs that are started later.
pub(super) fn drop_capabilities() -> io::Result<()> {
    /// `_LINUX_CAPABILITY_VERSION_3`
    const VERSION: u32 = 0x2008_0522;
    #[repr(C)]
    struct Header {
        version: u32,
        process: libc::c_int,
    }
    for capability in 0..64 {
        // SAFETY: the call takes only numbers.
        let result = unsafe { libc::prctl(libc::PR_CAPBSET_DROP, capability, 0, 0, 0) };
        if result == -1 {
            let error = io::Error::last_os_error();
            // The kernel knows fewer than 64.
            if error.raw_os_error() == Some(libc::EINVAL) {
                break;
            }
            return Err(error);
        }
    }
    // SAFETY: the call takes only numbers.
    check(unsafe {
        libc::prctl(
            libc::PR_CAP_AMBIENT,
            libc::PR_CAP_AMBIENT_CLEAR_ALL,
            0,
            0,
            0,
        )
    })?;
    let header = Header {
        version: VERSION,
        process: 0,
    };
    let nothing = [0_u32; 6];
    // SAFETY: version 3 reads a header and two sets of three numbers, which is what this is.
    let result = unsafe {
        libc::syscall(
            libc::SYS_capset,
            &raw const header,
            nothing.as_ptr().cast::<libc::c_void>(),
        )
    };
    check(i32::try_from(result).unwrap_or(-1)).map(drop)
}

pub(super) fn no_new_rights() -> io::Result<()> {
    // SAFETY: the calls take only numbers.
    check(unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) })?;
    // SAFETY: as above.
    if check(unsafe { libc::prctl(libc::PR_GET_NO_NEW_PRIVS, 0, 0, 0, 0) })? == 1 {
        Ok(())
    } else {
        Err(io::ErrorKind::PermissionDenied.into())
    }
}

/// Ends every process of this PID namespace except the first one, which must be the caller.
pub(super) fn end_all_others() {
    // Outside a namespace, -1 would mean everything that the person runs.
    if std::process::id() == 1 {
        // SAFETY: the call takes only numbers.
        unsafe { libc::kill(-1, libc::SIGKILL) };
    }
}

/// A child that ended.
pub(super) struct Gone {
    pub(super) process: libc::pid_t,
    pub(super) status: ExitStatus,
    /// The most memory it had at once, in bytes.
    pub(super) memory: u64,
}

/// Takes one child that has ended.
///
/// Returns `None` if none has ended yet, and an error if there is no child left.
pub(super) fn next_gone(should_wait: bool) -> io::Result<Option<Gone>> {
    let mut status = 0;
    // SAFETY: the structure holds only numbers, for which zero is valid.
    let mut usage: libc::rusage = unsafe { zeroed() };
    let flags = if should_wait { 0 } else { libc::WNOHANG };
    // SAFETY: both places can hold the results.
    let process =
        check(unsafe { libc::wait4(-1, &raw mut status, flags | libc::__WALL, &raw mut usage) })?;
    Ok((process != 0).then(|| Gone {
        process,
        status: ExitStatus::from_raw(status),
        memory: u64::try_from(usage.ru_maxrss)
            .unwrap_or_default()
            .saturating_mul(1024),
    }))
}

/// Whether the file system of a folder is full, and whether it has room for more files.
pub(super) fn is_full(folder: &Path) -> io::Result<(bool, bool)> {
    let folder = text(folder)?;
    // SAFETY: the structure holds only numbers, for which zero is valid.
    let mut facts: libc::statvfs = unsafe { zeroed() };
    // SAFETY: the path ends with a zero and `facts` can hold the result.
    check(unsafe { libc::statvfs(folder.as_ptr(), &raw mut facts) })?;
    Ok((facts.f_bavail == 0, facts.f_favail == 0))
}

/// Replaces standard input. The other two streams were set by the engine.
pub(super) fn use_as_stdin(file: &File) -> io::Result<()> {
    // SAFETY: both numbers are open.
    check(unsafe { libc::dup2(file.as_raw_fd(), 0) }).map(drop)
}

/// Marks everything but the three streams to be closed when the program starts.
pub(super) fn close_the_rest_on_start() -> io::Result<()> {
    let flag = libc::CLOSE_RANGE_CLOEXEC;
    // SAFETY: the call takes only numbers. It closes nothing in this process.
    let result = unsafe { libc::syscall(libc::SYS_close_range, 3, u32::MAX, flag) };
    check(i32::try_from(result).unwrap_or(-1)).map(drop)
}

/// Leaves the terminal of the engine, if it has one.
pub(super) fn new_session() -> io::Result<()> {
    // SAFETY: the call takes nothing.
    check(unsafe { libc::setsid() }).map(drop)
}

/// The group of this process. Its number stays the same inside the namespace.
pub(super) fn group() -> libc::gid_t {
    // SAFETY: the call takes nothing and cannot fail.
    unsafe { libc::getgid() }
}
