//! Attempts to get out of the sandbox, one for each call.
//!
//! The tests start it twice: outside, where an attempt works, and inside, where it must not. The
//! exit code says what happened, so output cannot be mistaken for success.
//!
//! SECURITY: attempts that use up the computer live in `payload`. They ask the system first
//! whether limits are active, and they have hard caps of their own.

#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "the tests read what this program prints"
)]

mod network;
mod payload;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
use unix as system;
#[cfg(windows)]
use windows as system;

use std::{
    env, fs, io,
    io::{Read, Write},
    path::Path,
    process::{Command, ExitCode},
    time::Duration,
};

/// The attempt worked.
const WORKED: u8 = 60;
/// The system refused it.
const REFUSED: u8 = 61;

pub(crate) type Attempt = io::Result<()>;

fn main() -> ExitCode {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let result = match words.as_slice() {
        ["read", path] => fs::read(path).and_then(|bytes| io::stdout().write_all(&bytes)),
        ["list", path] => fs::read_dir(path).map(drop),
        ["write", path] => fs::write(path, "changed"),
        ["write-into", path] => fs::OpenOptions::new()
            .write(true)
            .open(path)
            .and_then(|mut file| file.write_all(b"out")),
        ["rename", from, to] => fs::rename(from, to),
        ["hard-link", from, to] => fs::hard_link(from, to),
        ["run", program] => start(Path::new(program)),
        // The second one is asked of the helper. This one finds a way out, which must stop every run.
        ["nothing"] | ["attempt", ..] => Ok(()),
        ["build" | "desktop" | "forward" | "isolate" | "listen", ..] => {
            return rawbyte_sandbox::helper::main();
        }
        ["say", text @ ..] => {
            for word in text {
                println!("[{word}]");
            }
            Ok(())
        }
        ["environment"] => {
            for (name, value) in env::vars_os() {
                println!("{}={}", name.display(), value.display());
            }
            Ok(())
        }
        ["environment-and-sleep"] => {
            println!("{}", env::var("HTTP_PROXY").unwrap_or_default());
            std::thread::sleep(Duration::from_secs(20));
            Ok(())
        }
        ["copy-stdin"] => io::copy(&mut io::stdin(), &mut io::stdout()).map(drop),
        ["exit", code] => return ExitCode::from(code.parse::<u8>().unwrap_or(1)),
        ["abort"] => std::process::abort(),
        ["sleep"] => {
            println!("ready");
            std::thread::sleep(Duration::from_secs(20));
            Ok(())
        }
        ["sleep-and-tell"] => {
            println!("{}", std::process::id());
            std::thread::sleep(Duration::from_secs(20));
            Ok(())
        }
        ["run-a-copy"] => run_a_copy(),
        ["leave-child"] => leave_child(),
        ["network", rest @ ..] => network::attempt(rest),
        ["payload", rest @ ..] => payload::run(rest),
        other => system::attempt(other),
    };
    match result {
        Ok(()) => ExitCode::from(WORKED),
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(REFUSED)
        }
    }
}

fn run_a_copy() -> Attempt {
    let copy = if cfg!(windows) {
        "./copy.exe"
    } else {
        "./copy"
    };
    fs::write(copy, fs::read(env::current_exe()?)?)?;
    system::allow_running(copy)?;
    start(Path::new(copy))
}

/// Starts a program with the channels of this one. A new one would open `NUL`, which Windows Server
/// refuses inside the sandbox.
fn start(program: &Path) -> Attempt {
    Command::new(program).arg("nothing").status().map(drop)
}

/// Starts a child that no longer belongs to this process and ends at once.
fn leave_child() -> Attempt {
    let mut command = Command::new(env::current_exe()?);
    command.arg("sleep");
    system::detach(&mut command);
    let child = command.spawn()?;
    println!("{}", child.id());
    // The child holds this folder open, so a leftover would be visible there as well.
    fs::write("child", child.id().to_string())
}

/// Reads until the other side says something or ends.
pub(crate) fn read_some(mut stream: impl Read) -> Attempt {
    let mut buffer = [0; 4096];
    let length = stream.read(&mut buffer)?;
    io::stdout().write_all(buffer.get(..length).unwrap_or_default())
}
