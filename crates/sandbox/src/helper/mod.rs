//! What `rawbyte-sandbox-helper` does. It ships next to the engine and is started only by it.
//!
//! | Argument | Where it runs | Work |
//! | --- | --- | --- |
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
    io,
    path::Path,
    process::{Child, Command, ExitCode, Stdio},
};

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
