//! One sandbox for each test, and the same attempt outside and inside.

use std::{
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    time::Duration,
};

use rawbyte_sandbox::{Finished, Limits, Outcome, Program, Sandbox, Setup, Task, Word};
use tempfile::TempDir;

/// Exit codes of the probe.
const WORKED: i32 = 60;
const REFUSED: i32 = 61;

const MIB: u64 = 1024 * 1024;

/// Cargo says where it put a program. Read when the tests run, so that they can also run on a
/// computer that did not build them.
fn built(name: &str) -> PathBuf {
    std::env::var_os(name).unwrap().into()
}

pub(crate) fn probe_path() -> PathBuf {
    built("CARGO_BIN_EXE_rawbyte-sandbox-probe")
}

pub(crate) fn helper_path() -> PathBuf {
    built("CARGO_BIN_EXE_rawbyte-sandbox-test-helper")
}

/// Far below the caps that the payloads carry themselves.
pub(crate) fn small() -> Limits {
    Limits {
        wall_time: Duration::from_secs(15),
        cpu_time: Duration::from_secs(5),
        memory_bytes: 64 * MIB,
        output_bytes: 4 * MIB,
        file_bytes: 8 * MIB,
        disk_bytes: 16 * MIB,
        files: 200,
        written_bytes: 40 * MIB,
        ..Limits::default()
    }
}

pub(crate) struct Place {
    /// Markers of the test. The sandbox knows nothing about this folder.
    pub(crate) outside: TempDir,
    pub(crate) runs: TempDir,
    pub(crate) sandbox: Sandbox,
}

impl Place {
    pub(crate) async fn new() -> Self {
        let runs = tempfile::tempdir().unwrap();
        let sandbox = Sandbox::open(Setup {
            folder: runs.path().join("runs"),
            helper: helper_path(),
        })
        .await
        .unwrap();
        Self {
            outside: tempfile::tempdir().unwrap(),
            runs,
            sandbox,
        }
    }

    /// Runs one attempt inside, without anything else.
    pub(crate) async fn attempt(&self, words: &[&str]) -> Finished {
        self.run(probe(words)).await
    }

    pub(crate) async fn run(&self, task: Task) -> Finished {
        self.sandbox.start(task).await.unwrap().wait().await
    }

    /// A marker file with this content.
    pub(crate) fn marker(&self, name: &str) -> String {
        let path = self.outside.path().join(name);
        std::fs::write(&path, format!("marker {name}")).unwrap();
        text(&path)
    }

    /// Entries that are left for runs.
    pub(crate) fn leftovers(&self) -> Vec<PathBuf> {
        std::fs::read_dir(self.runs.path().join("runs"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect()
    }
}

pub(crate) fn text(path: &Path) -> String {
    path.to_str().unwrap().to_owned()
}

pub(crate) fn probe(words: &[&str]) -> Task {
    words
        .iter()
        .fold(Task::new(Program::copied(probe_path())), |task, word| {
            task.argument(Word::text(*word))
        })
        .limits(small())
}

/// The same program without any protection.
pub(crate) fn outside(words: &[&str]) -> Output {
    // SECURITY: a payload never runs here. The probe would refuse as well.
    assert_ne!(words.first(), Some(&"payload"));
    Command::new(probe_path())
        .args(words)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

#[track_caller]
pub(crate) fn assert_works_outside(words: &[&str]) {
    let output = outside(words);
    let errors = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(WORKED), "{words:?}: {errors}");
}

#[track_caller]
pub(crate) fn assert_worked(finished: &Finished) {
    assert_code(finished, WORKED);
}

#[track_caller]
pub(crate) fn assert_refused(finished: &Finished) {
    assert_code(finished, REFUSED);
}

#[track_caller]
fn assert_code(finished: &Finished, code: i32) {
    assert_eq!(
        finished.outcome,
        Outcome::Exited { code },
        "{}{}",
        String::from_utf8_lossy(&finished.stdout),
        String::from_utf8_lossy(&finished.stderr)
    );
}

pub(crate) fn stdout(finished: &Finished) -> String {
    String::from_utf8_lossy(&finished.stdout).into_owned()
}

/// Proves the first line of defense of the payloads themselves.
pub(crate) fn outside_refuses_payloads() {
    let output = Command::new(probe_path())
        .args(["payload", "child"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(REFUSED));
}
