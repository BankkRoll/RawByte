//! The helper's work on macOS.
//!
//! The helper itself stays outside of the profile. It starts the program, which puts itself under
//! the profile before its first instruction, serves the forwarder, and ends the program as soon as
//! the engine closes its socket or dies.

use std::{
    ffi::CString,
    fmt::Write,
    fs::File,
    io::{self, Read},
    os::{fd::AsFd, unix::net::UnixStream},
    path::{Path, PathBuf},
    process::{Child, Command, ExitCode},
    time::Duration,
};

use super::{
    super::unix::{Message, Plan, ending, environment, exit_socket, read_plan, send, user},
    kernel,
};
use crate::{Part, helper::forward};

const TICK: Duration = Duration::from_millis(4);

/// Folders of the system that every program may read.
const SYSTEM: [&str; 10] = [
    "/bin",
    "/usr/bin",
    "/usr/lib",
    "/usr/share",
    "/System/Library",
    "/System/Cryptexes",
    "/System/Volumes/Preboot/Cryptexes",
    "/private/etc/ssl",
    "/private/var/db/dyld",
    "/private/var/db/timezone",
];
const DEVICES: [&str; 4] = ["/dev/null", "/dev/random", "/dev/urandom", "/dev/zero"];

pub(crate) fn isolate() -> ExitCode {
    // Standard input is the engine's private socket.
    let Ok(control) = io::stdin().as_fd().try_clone_to_owned() else {
        return ExitCode::FAILURE;
    };
    let control = UnixStream::from(control);
    match read_plan(&control)
        .map_err(|error| refusal(Part::Helper, "the plan of the run cannot be read", &error))
        .and_then(|plan| run(&plan, &control))
    {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            let _ = send(&control, &message);
            ExitCode::FAILURE
        }
    }
}

fn refusal(part: Part, reason: &str, error: &io::Error) -> Message {
    Message::Refused {
        part,
        reason: reason.to_owned(),
        fix: None,
        code: error.raw_os_error(),
    }
}

fn run(plan: &Plan, control: &UnixStream) -> Result<(), Message> {
    if user() == 0 {
        return Err(Message::Refused {
            part: Part::Identity,
            reason: "the engine runs as root".to_owned(),
            fix: Some("Start Rawbyte as a normal user.".to_owned()),
            code: None,
        });
    }
    let network = |error| refusal(Part::Network, "the forwarder could not start", &error);
    let files = |error| refusal(Part::Files, "the profile could not be built", &error);
    let folder = PathBuf::from(&plan.folder);
    let work = folder.join("work");
    // The runtime has one thread, so a copy of this process stays safe to use.
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(network)?;
    let listener = if plan.credential.is_some() {
        Some(runtime.block_on(forward::listen(0)).map_err(network)?)
    } else {
        None
    };
    let port = listener.as_ref().map(|(_, port)| *port);
    let profile = profile(&folder, Path::new(&plan.program), port).map_err(files)?;
    let stdin = File::open(folder.join("stdin")).or_else(|_| File::open("/dev/null"));

    let (mut failed, failure) = io::pipe().map_err(files)?;
    let mut command = Command::new(&plan.program);
    command
        .args(&plan.arguments)
        .env_clear()
        .envs(environment(plan, &work, port.unwrap_or_default()))
        .current_dir(&work)
        .stdin(stdin.map_err(files)?);
    kernel::isolate_on_start(&mut command, profile, plan.limits, failure);
    let started = command.spawn();
    // Closes the last writing end in this process.
    drop(command);
    let mut child = started.map_err(|error| {
        if failed.read_exact(&mut [0; 1]).is_ok() {
            refusal(
                Part::Files,
                "macOS did not apply the sandbox profile",
                &error,
            )
        } else {
            Message::NotAProgram
        }
    })?;
    let told =
        send(control, &Message::First(child.id())).and_then(|()| send(control, &Message::Started));
    if told.is_ok() {
        runtime.block_on(async {
            let watch = watch(&mut child, plan, control);
            match listener {
                None => watch.await,
                Some((listener, _)) => {
                    let exit = exit_socket(&folder);
                    let serve = forward::serve(listener, || {
                        let exit = exit.clone();
                        async move { tokio::net::UnixStream::connect(exit).await }
                    });
                    tokio::select! {
                        () = watch => {}
                        _ = serve => {}
                    }
                }
            }
        });
    }
    let _ = child.kill();
    let _ = child.wait();
    Ok(())
}

/// Waits for the end of the program or of the engine.
async fn watch(child: &mut Child, plan: &Plan, control: &UnixStream) {
    while !kernel::is_closed(control) {
        match child.try_wait() {
            Ok(Some(status)) => {
                // The engine measures memory from outside.
                let _ = send(control, &ending(status, 0, &plan.limits));
                return;
            }
            Ok(None) => tokio::time::sleep(TICK).await,
            Err(_) => return,
        }
    }
}

/// Writes a path as text of the profile language.
fn quoted(path: &Path) -> io::Result<String> {
    let text = path.to_str().ok_or(io::ErrorKind::InvalidFilename)?;
    if text.chars().any(char::is_control) {
        return Err(io::ErrorKind::InvalidFilename.into());
    }
    Ok(format!(
        "\"{}\"",
        text.replace('\\', "\\\\").replace('"', "\\\"")
    ))
}

/// Everything that is not named here is refused, including new processes and system services.
///
/// `dyld-support.sb` belongs to macOS. It allows what loading any program needs, which changes
/// between versions, and nothing else.
fn profile(folder: &Path, program: &Path, port: Option<u16>) -> io::Result<CString> {
    let work = quoted(&folder.join("work"))?;
    let copies = quoted(&folder.join("program"))?;
    let input = quoted(&folder.join("input"))?;
    let program = quoted(program)?;
    let list = |kind: &str, paths: &[&str]| -> io::Result<String> {
        paths
            .iter()
            .map(|path| Ok(format!("({kind} {}) ", quoted(Path::new(path))?)))
            .collect()
    };
    let system = list("subpath", &SYSTEM)?;
    let devices = list("literal", &DEVICES)?;
    let above: String = folder
        .ancestors()
        .map(|path| Ok(format!("(literal {}) ", quoted(path)?)))
        .collect::<io::Result<_>>()?;
    let mut text = format!(
        "(version 1)\n\
         (deny default)\n\
         (import \"dyld-support.sb\")\n\
         (allow process-exec* (literal {program}) (subpath \"/bin\") (subpath \"/usr/bin\"))\n\
         (allow file-map-executable {system}(subpath {copies}))\n\
         (allow file-read* {system}{devices}(subpath {copies}) (subpath {input}) (subpath {work}))\n\
         (allow file-read-metadata {above})\n\
         (allow file-write* (subpath {work}))\n\
         (allow file-write-data (literal \"/dev/null\"))\n\
         (allow process-info* (target self))\n\
         (allow signal (target self))\n\
         (allow sysctl-read)\n"
    );
    if let Some(port) = port {
        let _ = writeln!(
            text,
            "(allow network-outbound (remote tcp \"localhost:{port}\"))"
        );
    }
    Ok(CString::new(text)?)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{profile, quoted};

    #[test]
    fn a_path_cannot_add_a_rule() {
        let path = Path::new("/a\") (allow default) (\"\\");
        assert_eq!(quoted(path).unwrap(), r#""/a\") (allow default) (\"\\""#);
        assert!(quoted(Path::new("/a\nb")).is_err());
    }

    #[test]
    fn the_network_is_named_only_with_an_exit() {
        let text = |port| {
            let folder = Path::new("/private/runs/1");
            let profile = profile(folder, &folder.join("program/tool"), port).unwrap();
            profile.into_string().unwrap()
        };
        assert!(text(None).contains("(deny default)"));
        assert!(!text(None).contains("network"));
        assert!(text(Some(8000)).contains("(remote tcp \"localhost:8000\")"));
        assert!(!text(Some(8000)).contains("fork"));
    }
}
