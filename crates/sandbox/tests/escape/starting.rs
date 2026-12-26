//! What a program gets, and what does not start at all.

use std::fs;

use rawbyte_sandbox::{
    Limits, Outcome, Part, PathError, Program, Sandbox, Setup, StartError, Task, Word,
};

use crate::support::{Place, assert_worked, helper_path, probe, probe_path, small, stdout};

#[tokio::test]
async fn arguments_arrive_unchanged() {
    let place = Place::new().await;
    let words = [
        "say", "", "a b", "a\"b", "a\\", "\\\\\"", "%PATH%", "$HOME", "& calc", "*", "日本",
        "-x=\"\"",
    ];
    let finished = place.attempt(&words).await;
    assert_worked(&finished);
    let expected: Vec<String> = words[1..].iter().map(|word| format!("[{word}]")).collect();
    assert_eq!(stdout(&finished).lines().collect::<Vec<_>>(), expected);
}

#[tokio::test]
async fn input_output_and_files_work() {
    let place = Place::new().await;
    let finished = place
        .run(probe(&["copy-stdin"]).stdin(&b"through a pipe"[..]))
        .await;
    assert_worked(&finished);
    assert_eq!(finished.stdout, b"through a pipe");

    place.marker("list.txt");
    let task = Task::new(Program::copied(probe_path()))
        .argument("read")
        .argument(Word::input("targets"))
        .input("targets", place.outside.path(), "list.txt")
        .limits(small());
    let finished = place.run(task).await;
    assert_worked(&finished);
    assert_eq!(stdout(&finished), "marker list.txt");

    let finished = place.attempt(&["write", "report.txt"]).await;
    assert_worked(&finished);
    assert_eq!(finished.file("report.txt", 100).unwrap(), b"changed");
    assert!(finished.file("report.txt", 3).is_err());
    assert!(finished.file("missing", 3).is_err());
}

#[tokio::test]
async fn the_environment_is_built_from_nothing() {
    let place = Place::new().await;
    // Cargo set this one for the test itself.
    assert!(std::env::var_os("CARGO_MANIFEST_DIR").is_some());
    let task = probe(&["environment"]).variable("TOOL_MODE", Word::text("a=b"));
    let finished = place.run(task).await;
    assert_worked(&finished);
    let output = stdout(&finished);
    let names: Vec<&str> = output
        .lines()
        .filter_map(|line| line.split_once('='))
        .map(|(name, _)| name)
        .collect();
    let allowed: &[&str] = if cfg!(windows) {
        &[
            "APPDATA",
            "HOME",
            "LOCALAPPDATA",
            "NUMBER_OF_PROCESSORS",
            "OS",
            "PATH",
            "PATHEXT",
            // Windows adds this one itself on ARM. It names only the kind of processor.
            #[cfg(target_arch = "aarch64")]
            "PROCESSOR_ARCHITECTURE",
            "SystemDrive",
            "SystemRoot",
            "TEMP",
            "TMP",
            "TOOL_MODE",
            "USERPROFILE",
            "windir",
        ]
    } else {
        &["HOME", "LANG", "PATH", "TMPDIR", "TOOL_MODE"]
    };
    for name in &names {
        assert!(allowed.contains(name), "{name} arrived: {output}");
    }
    assert!(output.contains("TOOL_MODE=a=b"));
}

#[tokio::test]
async fn exit_codes_and_crashes_are_told_apart() {
    let place = Place::new().await;
    let finished = place.attempt(&["exit", "3"]).await;
    assert_eq!(finished.outcome, Outcome::Exited { code: 3 });
    let finished = place.attempt(&["abort"]).await;
    assert!(
        matches!(finished.outcome, Outcome::Crashed { .. }),
        "{:?}",
        finished.outcome
    );
}

#[tokio::test]
async fn a_folder_with_a_program_runs() {
    let place = Place::new().await;
    let folder = place.outside.path().join("tool");
    fs::create_dir_all(folder.join("data")).unwrap();
    let name = probe_path().file_name().unwrap().to_owned();
    fs::copy(probe_path(), folder.join(&name)).unwrap();
    fs::write(folder.join("data/list"), "from the folder").unwrap();
    let task = Task::new(Program::folder(&folder, &name)).limits(small());
    let finished = place.run(task.argument("exit").argument("5")).await;
    assert_eq!(finished.outcome, Outcome::Exited { code: 5 });
}

#[tokio::test]
async fn what_is_not_a_program_does_not_start() {
    let place = Place::new().await;
    let script = place.outside.path().join("tool.cmd");
    fs::write(&script, "echo hello").unwrap();
    for (program, name) in [
        (Program::copied(&script), "script"),
        (Program::copied(place.outside.path()), "folder"),
        (Program::copied("tool"), "relative"),
        (Program::installed(probe_path()), "not installed"),
        (Program::folder(place.outside.path(), "../x"), "outside"),
    ] {
        let started = place
            .sandbox
            .start(Task::new(program).limits(small()))
            .await;
        assert!(
            matches!(started, Err(StartError::Program(_))),
            "{name}: {started:?}"
        );
    }
    let started = place
        .sandbox
        .start(probe(&["nothing"]).limits(Limits {
            processes: 0,
            ..small()
        }))
        .await;
    assert!(matches!(started, Err(StartError::Limits(_))));
    let started = place
        .sandbox
        .start(probe(&["nothing"]).limits(Limits {
            copied_bytes: 10,
            ..small()
        }))
        .await;
    assert!(matches!(started, Err(StartError::TooLarge)));
    assert_eq!(place.leftovers(), Vec::<std::path::PathBuf>::new());
}

#[tokio::test]
async fn hostile_inputs_are_refused() {
    let place = Place::new().await;
    place.marker("secret");
    let project = place.outside.path().join("project");
    fs::create_dir(&project).unwrap();
    fs::hard_link(place.outside.path().join("secret"), project.join("linked")).unwrap();
    for inner in ["../secret", "linked"] {
        let started = place
            .sandbox
            .start(probe(&["nothing"]).input("a", &project, inner))
            .await;
        assert!(
            matches!(&started, Err(StartError::Input { error, .. })
                if matches!(error, PathError::Outside | PathError::SecondName)),
            "{inner}: {started:?}"
        );
    }
}

#[tokio::test]
async fn without_the_helper_nothing_runs() {
    let place = Place::new().await;
    let sandbox = Sandbox::open(Setup {
        folder: place.outside.path().join("runs"),
        helper: place.outside.path().join("missing"),
    })
    .await
    .unwrap();
    let started = sandbox.start(probe(&["nothing"])).await;
    assert!(
        matches!(started, Err(StartError::Isolation { .. })),
        "{started:?}"
    );

    // A helper from another build could understand its orders differently.
    let sandbox = Sandbox::open(Setup {
        folder: place.outside.path().join("runs"),
        helper: std::env::current_exe().unwrap(),
    })
    .await
    .unwrap();
    let started = sandbox.start(probe(&["nothing"])).await;
    let Err(StartError::Isolation { reason, .. }) = started else {
        panic!("{started:?}");
    };
    assert!(reason.contains("another version"), "{reason}");
    assert!(helper_path().exists());
}

/// The probe does the work of the helper, but reports that it got out.
#[tokio::test]
async fn a_failed_proof_stops_every_run() {
    let place = Place::new().await;
    let sandbox = Sandbox::open(Setup {
        folder: place.outside.path().join("runs"),
        helper: probe_path(),
    })
    .await
    .unwrap();
    // The second one must not count the first as a proof.
    for _ in 0..2 {
        let started = sandbox.start(probe(&["nothing"])).await;
        let reason = Part::Network;
        assert!(
            matches!(&started, Err(StartError::Isolation { part, .. }) if *part == reason),
            "{started:?}"
        );
    }
}

#[tokio::test]
async fn the_isolation_describes_itself() {
    let place = Place::new().await;
    let isolation = place.sandbox.isolation().await.unwrap();
    assert!(isolation.covers.len() >= 6);
}
