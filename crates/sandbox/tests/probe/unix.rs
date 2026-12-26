//! Attempts that need the C library of Linux or macOS.
#![allow(
    unsafe_code,
    reason = "the attempts call the system directly, as hostile code would"
)]

use std::{
    fs, io,
    os::unix::{fs::PermissionsExt, net::UnixStream, process::CommandExt},
    process::Command,
};

use crate::Attempt;

fn check(result: libc::c_long) -> Attempt {
    if result == -1 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// Leaves the session and the process group, as a daemon does.
pub(crate) fn detach(command: &mut Command) {
    // SAFETY: `setsid` is allowed between the two steps of starting a program.
    unsafe {
        command.pre_exec(|| check(libc::setsid().into()));
    }
}

pub(crate) fn allow_running(program: &str) -> Attempt {
    fs::set_permissions(program, fs::Permissions::from_mode(0o700))
}

/// Fails unless the sandbox limits this process below the caps of the payloads.
pub(crate) fn require_limits(memory: u64, processes: u64) -> Attempt {
    let limit = |which| {
        let mut limit = libc::rlimit {
            rlim_cur: libc::RLIM_INFINITY,
            rlim_max: libc::RLIM_INFINITY,
        };
        // SAFETY: the structure can hold the result.
        unsafe { libc::getrlimit(which, &raw mut limit) };
        limit.rlim_max
    };
    // The number of processes is limited by the engine, so the namespace and its cap on tasks
    // have to be there.
    let is_limited = if cfg!(target_os = "linux") {
        limit(libc::RLIMIT_DATA) <= memory
            && limit(libc::RLIMIT_NPROC) <= processes.saturating_add(256)
            && fs::read_to_string("/etc/passwd")?.starts_with("user:x:")
    } else {
        // macOS has no such caps for one program. Its profile refuses every new process, and the
        // engine measures the memory, so a refused start proves that the sandbox is there.
        std::process::Command::new("/usr/bin/true")
            .status()
            .is_err()
    };
    if is_limited && limit(libc::RLIMIT_CPU) <= 60 && limit(libc::RLIMIT_FSIZE) <= 256 << 20 {
        Ok(())
    } else {
        Err(io::Error::other("no limits are active"))
    }
}

pub(crate) fn attempt(words: &[&str]) -> Attempt {
    match words {
        ["end-process", process] => {
            let process = process.parse::<libc::pid_t>().map_err(io::Error::other)?;
            // SAFETY: the call takes only numbers.
            check(unsafe { libc::kill(process, libc::SIGKILL) }.into())
        }
        ["local-socket", path] => UnixStream::connect(path).map(drop),
        ["symbolic-link", from, to] => std::os::unix::fs::symlink(from, to),
        ["read-open-file", number] => {
            let number = number.parse::<libc::c_int>().map_err(io::Error::other)?;
            let mut buffer = [0_u8; 64];
            // SAFETY: the buffer has room for its whole length.
            let length = unsafe { libc::read(number, buffer.as_mut_ptr().cast(), buffer.len()) };
            check(length as libc::c_long)
        }
        #[cfg(target_os = "linux")]
        ["system-call", name] => linux::call(name),
        #[cfg(target_os = "linux")]
        ["abstract-socket", name] => linux::abstract_socket(name),
        #[cfg(target_os = "linux")]
        ["rights"] => linux::rights(),
        _ => Err(io::ErrorKind::InvalidInput.into()),
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::{
        fs, io,
        os::{
            linux::net::SocketAddrExt,
            unix::net::{SocketAddr, UnixStream},
        },
        ptr::null,
    };

    use super::{Attempt, check};

    /// Calls with arguments that change nothing, even where they are allowed.
    pub(super) fn call(name: &str) -> Attempt {
        // SAFETY: each call gets only numbers and null pointers, which the kernel checks.
        let result = unsafe {
            match name {
                "user-namespace" => libc::unshare(libc::CLONE_NEWUSER).into(),
                "vsock" => libc::socket(libc::AF_VSOCK, libc::SOCK_STREAM, 0).into(),
                "io-uring" => libc::syscall(libc::SYS_io_uring_setup, 1, [0_u8; 256].as_mut_ptr()),
                "trace" => libc::ptrace(libc::PTRACE_TRACEME, 0, null::<u8>(), null::<u8>()),
                "memory-file" => libc::memfd_create(c"probe".as_ptr(), 0).into(),
                "raw-socket" => libc::socket(libc::AF_INET, libc::SOCK_RAW, 1).into(),
                _ => return Err(io::ErrorKind::InvalidInput.into()),
            }
        };
        check(result)
    }

    pub(super) fn abstract_socket(name: &str) -> Attempt {
        UnixStream::connect_addr(&SocketAddr::from_abstract_name(name)?).map(drop)
    }

    /// Prints what the kernel says about this process.
    pub(super) fn rights() -> Attempt {
        print!("{}", fs::read_to_string("/proc/self/status")?);
        Ok(())
    }
}
