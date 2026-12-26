//! What `rawbyte-sandbox-helper` does. It ships next to the engine and is started only by it.
//!
//! | Argument | Where it runs | Work |
//! | --- | --- | --- |
//! | `build` | outside | Names the source code that it was built from |
//! | `forward` | inside | Passes connections from the program to the engine |
//! | `attempt` | inside | Tries to reach the network, to prove that it cannot |
//! | `listen` | outside | Counts what arrives from that attempt |
//! | `desktop` | outside, Windows | Keeps the empty desktop of a run |
//! | `isolate` | Linux and macOS | Builds the sandbox around itself and starts the program |
//!
//! SECURITY: nothing that this program does inside the sandbox is trusted. A tool that takes it
//! over gains nothing that it did not have.

pub(crate) mod check;
pub(crate) mod forward;

use std::{
    ffi::OsString,
    fs,
    io::{self, Read, Write},
    path::Path,
    process::{Child, Command, ExitCode, Stdio},
    thread,
    time::{Duration, Instant},
};

use crate::{Part, StartError};

/// File name of the helper program, which lies beside the engine.
pub const FILE_NAME: &str = if cfg!(windows) {
    "rawbyte-sandbox-helper.exe"
} else {
    "rawbyte-sandbox-helper"
};

const BUILD: &str = "build";
/// The engine and its helper are one program in two files, so both must come from the same code.
const THIS_BUILD: &str = env!("SANDBOX_BUILD");
/// A virus scanner can look at a new program for a while before it starts.
const ANSWER_LIMIT: Duration = Duration::from_secs(20);

/// Refuses a helper that is missing, is a link, or was built from other source code. It blocks.
///
/// It finds a broken installation and an outdated build. It cannot find an attacker who may
/// replace the file, because the engine beside it could be replaced as well.
pub(crate) fn verify(helper: &Path) -> Result<(), StartError> {
    let refuse = |reason: &'static str, error: Option<io::Error>| {
        StartError::missing(Part::Helper, reason, error)
            .with_fix("Install Rawbyte again. A development build needs `cargo build`.")
    };
    let missing = |error| {
        refuse(
            "the helper program of the sandbox is missing or does not start",
            Some(error),
        )
    };
    if !fs::symlink_metadata(helper).map_err(missing)?.is_file() {
        return Err(refuse(
            "the helper program of the sandbox is not a file",
            None,
        ));
    }
    if ask_build(helper).map_err(missing)? != THIS_BUILD.as_bytes() {
        return Err(refuse(
            "the helper program of the sandbox belongs to another version of Rawbyte",
            None,
        ));
    }
    Ok(())
}

fn ask_build(helper: &Path) -> io::Result<Vec<u8>> {
    const TICK: Duration = Duration::from_millis(5);
    let mut child = start(helper, &[BUILD])?;
    let since = Instant::now();
    // The answer is shorter than any pipe, so the helper never waits for a reader.
    let ended = loop {
        match child.try_wait() {
            Ok(None) if since.elapsed() < ANSWER_LIMIT => thread::sleep(TICK),
            Ok(None) => break Err(io::ErrorKind::TimedOut.into()),
            Ok(Some(_)) => break Ok(()),
            Err(error) => break Err(error),
        }
    };
    if let Err(error) = ended {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
    let mut answer = Vec::new();
    let most = u64::try_from(THIS_BUILD.len())
        .unwrap_or(0)
        .saturating_add(1);
    if let Some(out) = child.stdout.take() {
        out.take(most).read_to_end(&mut answer)?;
    }
    Ok(answer)
}

/// Starts the helper outside of any sandbox. It ends when its standard input closes, so it cannot
/// outlive the engine.
pub(crate) fn start(helper: &Path, arguments: &[&str]) -> io::Result<Child> {
    let mut command = Command::new(helper);
    command
        .args(arguments)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        /// `CREATE_NO_WINDOW`
        const NO_WINDOW: u32 = 0x0800_0000;
        // Winsock does not start without this variable.
        if let Some(root) = std::env::var_os("SystemRoot") {
            command.env("SystemRoot", root);
        }
        command.creation_flags(NO_WINDOW);
    }
    #[cfg(windows)]
    let _creating = crate::system::creating();
    command.spawn()
}

/// Runs the helper with the arguments of this process.
pub fn main() -> ExitCode {
    let mut arguments = std::env::args_os().skip(1);
    let work = arguments.next().unwrap_or_default();
    let rest: Vec<OsString> = arguments.collect();
    let done = match work.to_str() {
        Some(BUILD) => io::stdout().write_all(THIS_BUILD.as_bytes()),
        #[cfg(windows)]
        Some("forward") => forward::run(&rest),
        #[cfg(windows)]
        Some(crate::system::DESKTOP) => crate::system::keep(&rest),
        Some(check::ATTEMPT) => return check::attempt(&rest),
        Some(check::LISTEN) => check::listen(),
        #[cfg(unix)]
        Some(crate::system::unix::ISOLATE) => return crate::system::isolate(),
        _ => Err(io::ErrorKind::InvalidInput.into()),
    };
    if done.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[cfg(test)]
#[cfg(windows)]
mod tests {
    use std::{path::Path, thread, time::Duration};

    #[test]
    fn no_helper_starts_while_the_output_of_a_run_can_be_inherited() {
        let creating = crate::system::creating();
        let start = thread::spawn(|| super::start(Path::new("where.exe"), &[]));
        thread::sleep(Duration::from_millis(300));
        assert!(!start.is_finished());
        drop(creating);
        start.join().unwrap().unwrap().wait().unwrap();
    }
}
