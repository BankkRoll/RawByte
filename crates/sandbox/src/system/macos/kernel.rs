//! System calls that the standard library does not offer, each behind a safe function.
#![allow(
    unsafe_code,
    reason = "the sandbox of macOS and its accounting are only C functions"
)]

use std::{
    ffi::{CStr, CString, c_char, c_int},
    io::{self, Write},
    mem::zeroed,
    os::{fd::AsRawFd, unix::process::CommandExt},
    process::Command,
    ptr::{null, null_mut},
    time::Duration,
};

use crate::system::Used;

// Both are part of `libSystem`, which every program loads.
unsafe extern "C" {
    fn sandbox_init(profile: *const c_char, flags: u64, error: *mut *mut c_char) -> c_int;
    fn sandbox_free_error(error: *mut c_char);
    fn sandbox_check(process: libc::pid_t, operation: *const c_char, kind: c_int, ...) -> c_int;
}

/// More than the limit for open files allows.
const MOST_FILES: c_int = 1024;

fn check(result: c_int) -> io::Result<()> {
    if result == -1 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// Applies a profile to this process for good, and asks the system whether it is active.
fn apply(profile: &CStr) -> io::Result<()> {
    let mut error = null_mut();
    // SAFETY: the profile ends with a zero and `error` can hold a pointer.
    if unsafe { sandbox_init(profile.as_ptr(), 0, &raw mut error) } != 0 {
        if !error.is_null() {
            // SAFETY: the function allocated this text, and nothing reads it afterwards.
            unsafe { sandbox_free_error(error) };
        }
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    // SAFETY: a null operation only asks whether the process has a sandbox.
    if unsafe { sandbox_check(libc::getpid(), null(), 0) } == 1 {
        Ok(())
    } else {
        Err(io::ErrorKind::PermissionDenied.into())
    }
}

/// Lets `command` give up everything right before the program starts.
///
/// If a step fails, the program does not start, and `failure` gets one byte.
///
/// IMPORTANT: only the helper may call this, and only while it has one thread. Otherwise the
/// steps could wait for a lock that no thread holds any more.
pub(super) fn isolate_on_start(
    command: &mut Command,
    profile: CString,
    limits: crate::Limits,
    mut failure: impl Write + Send + Sync + 'static,
) {
    let steps = move || -> io::Result<()> {
        // SAFETY: the call takes nothing.
        check(unsafe { libc::setsid() })?;
        crate::system::unix::set_common_limits(&limits)?;
        for file in 3..MOST_FILES {
            // A number that is not open is fine.
            // SAFETY: the call takes only numbers and closes nothing in this process.
            unsafe { libc::fcntl(file, libc::F_SETFD, libc::FD_CLOEXEC) };
        }
        apply(&profile)
    };
    // SAFETY: the process that starts the program has one thread, so its copy may allocate.
    unsafe {
        command.pre_exec(move || {
            steps().inspect_err(|_| {
                let _ = failure.write_all(b"1");
            })
        })
    };
}

/// What a process has used so far.
pub(super) fn used(process: u32) -> io::Result<Used> {
    let process = libc::pid_t::try_from(process).map_err(io::Error::other)?;
    // SAFETY: the structure holds only numbers, for which zero is valid.
    let mut facts: libc::rusage_info_v2 = unsafe { zeroed() };
    // SAFETY: the structure is the one that belongs to this version.
    check(unsafe {
        libc::proc_pid_rusage(process, libc::RUSAGE_INFO_V2, (&raw mut facts).cast())
    })?;
    let ticks = facts.ri_user_time.saturating_add(facts.ri_system_time);
    Ok(Used {
        cpu_time: Duration::from_nanos(nanos(ticks)?),
        memory_bytes: facts.ri_phys_footprint,
        written_bytes: facts.ri_diskio_byteswritten,
    })
}

/// The system counts time in units that differ between processors.
#[allow(
    deprecated,
    reason = "the replacement is another crate for this one call"
)]
fn nanos(ticks: u64) -> io::Result<u64> {
    let mut base = libc::mach_timebase_info { numer: 0, denom: 0 };
    // SAFETY: the structure can hold the result.
    if unsafe { libc::mach_timebase_info(&raw mut base) } != 0 {
        return Err(io::ErrorKind::Unsupported.into());
    }
    let nanos = u128::from(ticks)
        .saturating_mul(base.numer.into())
        .checked_div(base.denom.into())
        .ok_or(io::ErrorKind::Unsupported)?;
    Ok(u64::try_from(nanos).unwrap_or(u64::MAX))
}

/// Whether the system has ended the other side of a socket.
pub(super) fn is_closed(socket: &std::os::unix::net::UnixStream) -> bool {
    let mut one = [0_u8; 1];
    // SAFETY: the buffer has room for one byte. The call neither waits nor takes the byte.
    let result = unsafe {
        libc::recv(
            socket.as_raw_fd(),
            one.as_mut_ptr().cast(),
            1,
            libc::MSG_PEEK | libc::MSG_DONTWAIT,
        )
    };
    result == 0
}
