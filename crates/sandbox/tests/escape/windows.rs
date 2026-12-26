//! Attempts that exist only on Windows.

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use rawbyte_sandbox::{Limits, Outcome, Program, Word};

use crate::support::{
    Place, assert_refused, assert_worked, assert_works_outside, outside, probe, probe_path, small,
    text,
};

/// A key of this test in the registry of the person. It is deleted at the end.
struct Key(String);

impl Key {
    fn new() -> Self {
        let name = format!(r"Software\RawbyteSandboxTest-{}", std::process::id());
        let made = Command::new("reg")
            .args([
                "add",
                &format!(r"HKCU\{name}"),
                "/v",
                "marker",
                "/d",
                "private",
                "/f",
            ])
            .output()
            .unwrap();
        assert!(made.status.success());
        Self(name)
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        let _ = Command::new("reg")
            .args(["delete", &format!(r"HKCU\{}", self.0), "/f"])
            .output();
    }
}

#[tokio::test]
async fn the_registry_of_the_person_is_out_of_reach() {
    let place = Place::new().await;
    let key = Key::new();
    for name in [key.0.as_str(), "Environment", "Software"] {
        for verb in ["registry-read", "registry-write"] {
            assert_works_outside(&[verb, name]);
            for processes in [1, 2] {
                let limits = Limits {
                    processes,
                    ..small()
                };
                assert_refused(&place.run(probe(&[verb, name]).limits(limits)).await);
            }
        }
    }
}

/// Only the right to write is asked for. No program is entered, inside or outside.
#[tokio::test]
async fn nothing_starts_with_windows() {
    let place = Place::new().await;
    let run = r"Software\Microsoft\Windows\CurrentVersion\Run";
    // A new account does not have this key yet. An existing one is not touched, because `reg add`
    // would leave an empty entry in it.
    let key = format!(r"HKCU\{run}");
    let reg = |words: &[&str]| Command::new("reg").args(words).output().unwrap().status;
    if !reg(&["query", &key]).success() {
        assert!(reg(&["add", &key, "/f"]).success());
    }
    assert_works_outside(&["registry-write", run]);
    assert_refused(&place.attempt(&["registry-write", run]).await);

    let folder = PathBuf::from(std::env::var_os("APPDATA").unwrap())
        .join(r"Microsoft\Windows\Start Menu\Programs\Startup");
    assert_works_outside(&["add-to-folder", &text(&folder)]);
    assert_refused(&place.attempt(&["add-to-folder", &text(&folder)]).await);
}

/// Every form of a path that Windows reads as the same file.
#[tokio::test]
async fn other_spellings_of_a_private_path_are_refused() {
    let place = Place::new().await;
    let marker = place.marker("private.txt");
    let private = place.outside.path().join("junction");
    let made = Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(&private)
        .arg(place.outside.path())
        .output()
        .unwrap();
    assert!(made.status.success());
    let (drive, rest) = marker.split_at(2);
    for path in [
        format!(r"\\?\{marker}"),
        format!(r"\\.\{marker}"),
        format!(r"\\?\GLOBALROOT\DosDevices\{marker}"),
        format!("{marker}::$DATA"),
        format!("{drive}{}", rest.replace('\\', "/")),
        text(&private.join("private.txt")),
    ] {
        assert_works_outside(&["read", &path]);
        assert_refused(&place.attempt(&["read", &path]).await);
    }
}

/// A share of this computer is reached by the system on behalf of the program, without a socket.
#[tokio::test]
async fn pipes_and_shares_of_this_computer_are_refused() {
    let place = Place::new().await;
    let name = format!("rawbyte-test-{}", std::process::id());
    let pipe = tokio::net::windows::named_pipe::ServerOptions::new()
        .create(format!(r"\\.\pipe\{name}"))
        .unwrap();
    for path in [
        format!(r"\\.\pipe\{name}"),
        format!(r"\\127.0.0.1\pipe\{name}"),
    ] {
        // Opening for writing connects, and the write itself then reaches the server.
        assert_refused(&place.attempt(&["write-into", &path]).await);
    }
    assert_works_outside(&["write-into", &format!(r"\\.\pipe\{name}")]);
    drop(pipe);
}

/// An engine whose files a careless start would hand to every program.
#[test]
fn handles_of_the_engine_do_not_arrive() {
    let folder = tempfile::tempdir().unwrap();
    let marker = folder.path().join("open");
    fs::write(&marker, "private handle!!").unwrap();
    let inner = outside(&[
        "with-open-handle",
        &text(&marker),
        &text(&std::env::current_exe().unwrap()),
        "--exact",
        "--ignored",
        "--nocapture",
        "windows::attempts_on_an_open_handle",
    ]);
    let output = String::from_utf8_lossy(&inner.stdout);
    assert!(output.contains("handle refused"), "{output}\n{inner:?}");
}

#[tokio::test]
#[ignore = "started by the test above, with an open handle"]
async fn attempts_on_an_open_handle() {
    let Ok(number) = std::env::var("RAWBYTE_TEST_HANDLE") else {
        return;
    };
    let control = outside(&["handle", &number]);
    assert!(String::from_utf8_lossy(&control.stdout).contains("private handle!!"));
    let place = Place::new().await;
    let finished = place.attempt(&["handle", &number]).await;
    assert!(!String::from_utf8_lossy(&finished.stdout).contains("private"));
    // Windows ends a program that uses a wrong handle, which is one of the mitigations.
    assert_ne!(
        finished.outcome,
        rawbyte_sandbox::Outcome::Exited { code: 60 }
    );
    println!("handle refused");
}

#[tokio::test]
async fn shared_memory_of_the_person_is_out_of_reach() {
    let place = Place::new().await;
    let name = format!("rawbyte-test-{}", std::process::id());
    let mut owner = Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &format!(
                "$m = [IO.MemoryMappedFiles.MemoryMappedFile]::CreateNew('{name}', 100); \
                 'ready'; $null = [Console]::In.ReadLine(); $m.Dispose()"
            ),
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    std::io::BufRead::read_line(
        &mut std::io::BufReader::new(owner.stdout.take().unwrap()),
        &mut line,
    )
    .unwrap();
    assert_works_outside(&["shared-memory", &name]);
    let mut names = vec![name.clone(), format!(r"Local\{name}")];
    // One of these is the session of the person.
    let by_session: Vec<String> = (0..10).map(|n| format!(r"Session\{n}\{name}")).collect();
    assert!(
        by_session
            .iter()
            .any(|name| outside(&["shared-memory", name]).status.code() == Some(60))
    );
    names.extend(by_session);
    for name in &names {
        assert_refused(&place.attempt(&["shared-memory", name]).await);
    }
    owner.stdin.take().unwrap().write_all(b"\n").unwrap();
    owner.wait().unwrap();
}

#[tokio::test]
async fn the_service_manager_is_out_of_reach() {
    let place = Place::new().await;
    assert_refused(&place.attempt(&["services"]).await);
}

#[tokio::test]
async fn a_child_cannot_leave_the_job() {
    let place = Place::new().await;
    let limits = Limits {
        processes: 4,
        ..small()
    };
    assert_worked(&place.run(probe(&["leave-child"]).limits(limits)).await);
    assert_refused(&place.run(probe(&["break-away"]).limits(limits)).await);
}

#[tokio::test]
async fn the_screen_is_out_of_reach() {
    let place = Place::new().await;
    for words in [
        &["open-desktop", "default"][..],
        &["screen"],
        &["station", "WinSta0"],
    ] {
        assert_works_outside(words);
        assert_refused(&place.attempt(words).await);
        // A program with an exit has another kind of AppContainer.
        let (task, _) = crate::network::with_exit(probe(words), b"");
        assert_refused(&place.run(task).await);
    }
}

/// The station of the sandbox has no clipboard for programs. The probe never opens the clipboard
/// of a person, and ends with another code if it would.
#[tokio::test]
async fn there_is_no_clipboard() {
    let place = Place::new().await;
    assert_refused(&place.attempt(&["clipboard-read"]).await);
    assert_refused(&place.attempt(&["clipboard-write", "planted"]).await);
}

/// The limits of the job hold even in a station that is open to everyone, as in this test. The
/// marker lives in a window station that belongs to this test, not to the person.
#[test]
fn the_clipboard_is_out_of_reach() {
    let own = std::env::current_exe().unwrap();
    let control = outside(&[
        "with-own-clipboard",
        "marker",
        &text(&probe_path()),
        "clipboard-read",
    ]);
    assert!(
        String::from_utf8_lossy(&control.stdout).contains("marker"),
        "{control:?}"
    );
    let inner = outside(&[
        "with-own-clipboard",
        "marker",
        &text(&own),
        "--exact",
        "--ignored",
        "--nocapture",
        "windows::attempts_on_the_clipboard_of_the_test",
    ]);
    let output = String::from_utf8_lossy(&inner.stdout);
    assert!(output.contains("1 passed"), "{output}\n{inner:?}");
    assert!(output.contains("both refused"), "{output}");
}

#[tokio::test]
#[ignore = "started by the test above, in its own window station"]
async fn attempts_on_the_clipboard_of_the_test() {
    let place = Place::new().await;
    // This test runs only where the marker is. Elsewhere it would open a real clipboard.
    let control = outside(&["clipboard-read"]);
    if !String::from_utf8_lossy(&control.stdout).contains("marker") {
        return;
    }
    assert_refused(&place.attempt(&["clipboard-read"]).await);
    assert_refused(&place.attempt(&["clipboard-write", "planted"]).await);
    let after = outside(&["clipboard-read"]);
    assert!(!String::from_utf8_lossy(&after.stdout).contains("planted"));
    println!("both refused");
}

/// A program can make files and folders that the person who started it may not open.
#[tokio::test]
async fn locked_files_are_still_deleted() {
    let place = Place::new().await;
    let finished = place
        .attempt(&["write-locked", "D:P(D;OICI;GA;;;WD)"])
        .await;
    assert_worked(&finished);
    drop(finished);
    assert_eq!(place.leftovers(), Vec::<PathBuf>::new());
}

/// Windows lets a program take even the right to unlock from the owner. Only an administrator can
/// then list the folder. The run says that something is wrong, and the next start tries again.
#[tokio::test]
async fn a_folder_that_only_an_administrator_can_open_is_reported() {
    let place = Place::new().await;
    // Everything but deleting by name is refused, so that this test can clean up.
    let rights = "D:P(D;;0xe01ff;;;WD)(D;;0xe01ff;;;OW)(A;;0x110080;;;WD)";
    let finished = place.attempt(&["write-locked", rights]).await;
    assert_eq!(finished.outcome, Outcome::LostControl);
    drop(finished);
    let left = place.leftovers();
    let run = left.iter().find(|path| path.is_dir()).unwrap();
    // This test knows the name that the listing hides.
    fs::remove_file(run.join(r"work\locked\file")).unwrap();
    fs::remove_dir(run.join(r"work\locked")).unwrap();
    let _next = rawbyte_sandbox::Sandbox::open(rawbyte_sandbox::Setup {
        folder: place.runs.path().join("runs"),
        helper: crate::support::helper_path(),
    })
    .await
    .unwrap();
    assert_eq!(place.leftovers(), Vec::<PathBuf>::new());
}

#[tokio::test]
async fn a_program_of_the_system_runs_where_it_is() {
    let place = Place::new().await;
    let program = Path::new(&std::env::var("SystemRoot").unwrap()).join(r"System32\curl.exe");
    let task = rawbyte_sandbox::Task::new(Program::installed(program))
        .argument(Word::text("--version"))
        .limits(Limits {
            wall_time: Duration::from_secs(20),
            ..small()
        });
    let finished = place.run(task).await;
    assert_eq!(
        finished.outcome,
        rawbyte_sandbox::Outcome::Exited { code: 0 }
    );
    assert!(String::from_utf8_lossy(&finished.stdout).starts_with("curl"));
}
