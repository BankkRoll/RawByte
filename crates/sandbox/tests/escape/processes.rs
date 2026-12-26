//! Other processes, and children that try to outlive the run.

use std::{process::Command, time::Duration};

use rawbyte_sandbox::{Outcome, StartError, StopReason};

use crate::support::{Place, assert_refused, assert_worked, probe};

/// Whether a process with this number exists, as the system tells everyone.
fn is_running(process: &str) -> bool {
    if cfg!(windows) {
        let output = Command::new("tasklist")
            .args(["/NH", "/FO", "CSV", "/FI", &format!("PID eq {process}")])
            .output()
            .unwrap();
        String::from_utf8_lossy(&output.stdout).contains(&format!("\"{process}\""))
    } else if cfg!(target_os = "macos") {
        let found = Command::new("ps").args(["-p", process]).output().unwrap();
        found.status.success()
    } else {
        std::path::Path::new(&format!("/proc/{process}")).exists()
    }
}

#[tokio::test]
async fn one_process_means_one_process() {
    let place = Place::new().await;
    let finished = place.attempt(&["leave-child"]).await;
    assert_refused(&finished);
}

/// A program on macOS has no child, because only one process may run.
#[cfg(not(target_os = "macos"))]
#[tokio::test]
async fn a_child_that_detached_ends_with_the_run() {
    let place = Place::new().await;
    let limits = rawbyte_sandbox::Limits {
        processes: 4,
        ..crate::support::small()
    };
    let finished = place.run(probe(&["leave-child"]).limits(limits)).await;
    assert_worked(&finished);
    // The child writes to the same stream, and may be faster.
    let output = crate::support::stdout(&finished);
    let child = output.lines().find(|line| line.parse::<u32>().is_ok());
    let child = child.expect(&output).to_owned();
    // Numbers of a Linux namespace mean nothing outside.
    if cfg!(windows) {
        assert!(is_running(&std::process::id().to_string()));
        assert!(!is_running(&child), "{child} is still there");
    }
    drop(finished);
    assert_eq!(place.leftovers(), Vec::<std::path::PathBuf>::new());
}

/// Starts one test of this program alone. Other tests start programs without the sandbox, which
/// can hold the output of a run open on Windows, so times are measured apart from them.
fn run_alone(test: &str) {
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "--ignored", test])
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && said.contains("1 passed"),
        "{said}"
    );
}

#[test]
fn stopping_ends_everything_soon() {
    run_alone("processes::stop_and_measure");
}

#[test]
fn runs_do_not_hold_each_other_open() {
    run_alone("processes::start_together_and_measure");
}

#[tokio::test]
#[ignore = "started by a test above, alone"]
async fn start_together_and_measure() {
    let place = Place::new().await;
    for _ in 0..8 {
        let sleeping = || place.sandbox.start(probe(&["sleep"]));
        let short = || place.run(probe(&["nothing"]));
        let (first, one, second, two, third, three) = tokio::join!(
            sleeping(),
            short(),
            sleeping(),
            short(),
            sleeping(),
            short()
        );
        for finished in [one, two, three] {
            assert_worked(&finished);
            assert!(
                finished.usage.wall_time < Duration::from_secs(2),
                "{:?}",
                finished.usage
            );
        }
        for run in [first, second, third] {
            let run = run.unwrap();
            run.stopper().stop(StopReason::Cancelled);
            let _finished = run.wait().await;
        }
    }
}

#[tokio::test]
#[ignore = "started by a test above, alone"]
async fn stop_and_measure() {
    let place = Place::new().await;
    for reason in [
        StopReason::Cancelled,
        StopReason::StopSwitch,
        StopReason::Shutdown,
    ] {
        let mut run = place.sandbox.start(probe(&["sleep"])).await.unwrap();
        assert!(run.output().await.is_some());
        let start = std::time::Instant::now();
        if reason == StopReason::Cancelled {
            run.stopper().stop(reason);
        } else {
            place.sandbox.stop_all(reason);
        }
        let finished = run.wait().await;
        assert_eq!(finished.outcome, Outcome::Stopped { reason });
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "{:?}",
            start.elapsed()
        );
    }
}

#[tokio::test]
async fn a_dropped_run_ends_and_leaves_nothing() {
    let place = Place::new().await;
    let mut run = place.sandbox.start(probe(&["sleep"])).await.unwrap();
    assert!(run.output().await.is_some());
    drop(run);
    let mut left = place.leftovers();
    for _ in 0..100 {
        if left.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        left = place.leftovers();
    }
    assert_eq!(left, Vec::<std::path::PathBuf>::new());
}

/// An engine that is ended by force cannot clean up. The system must do it.
#[tokio::test]
async fn the_program_dies_with_the_engine() {
    let place = Place::new().await;
    let folder = place.outside.path().join("runs");
    // This test program, started again as an engine of its own.
    let mut engine = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "--ignored",
            "--nocapture",
            "processes::engine_that_is_killed",
        ])
        .env("RAWBYTE_TEST_RUNS", &folder)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = std::io::BufRead::lines(std::io::BufReader::new(engine.stdout.take().unwrap()));
    let tool = lines
        .find_map(|line| {
            line.unwrap()
                .split_once("tool=")
                .map(|(_, tool)| tool.to_owned())
        })
        .unwrap();
    assert!(is_running(&tool));
    engine.kill().unwrap();
    engine.wait().unwrap();
    let mut alive = true;
    for _ in 0..100 {
        alive = is_running(&tool);
        if !alive {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!alive, "{tool} outlived its engine");

    assert!(std::fs::read_dir(&folder).unwrap().count() > 0);
    let _next = rawbyte_sandbox::Sandbox::open(rawbyte_sandbox::Setup {
        folder: folder.clone(),
        helper: crate::support::helper_path(),
    })
    .await
    .unwrap();
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
}

#[tokio::test]
#[ignore = "started by the test above"]
async fn engine_that_is_killed() {
    let Some(folder) = std::env::var_os("RAWBYTE_TEST_RUNS") else {
        return;
    };
    let sandbox = rawbyte_sandbox::Sandbox::open(rawbyte_sandbox::Setup {
        folder: folder.into(),
        helper: crate::support::helper_path(),
    })
    .await
    .unwrap();
    let mut run = sandbox.start(probe(&["sleep-and-tell"])).await.unwrap();
    let first = run.output().await.unwrap();
    let inside = String::from_utf8_lossy(&first.bytes).trim().to_owned();
    println!("tool={}", outside_number(&inside));
    let _finished = run.wait().await;
}

/// On Linux the program knows only its number in the namespace, so this looks for its name.
fn outside_number(inside: &str) -> String {
    if !cfg!(target_os = "linux") {
        return inside.to_owned();
    }
    let found = std::fs::read_dir("/proc").unwrap().flatten().find(|entry| {
        std::fs::read(entry.path().join("cmdline"))
            .is_ok_and(|line| line.windows(14).any(|part| part == b"sleep-and-tell"))
    });
    found.unwrap().file_name().into_string().unwrap()
}

#[cfg(windows)]
#[tokio::test]
async fn processes_of_the_person_are_out_of_reach() {
    let place = Place::new().await;
    let secret = *b"private memory!!";
    let own = std::process::id().to_string();
    let address = (secret.as_ptr() as usize).to_string();
    let words = ["memory-of", own.as_str(), address.as_str()];
    let output = crate::support::outside(&words);
    assert!(String::from_utf8_lossy(&output.stdout).contains("private memory!!"));
    let finished = place.attempt(&words).await;
    assert_refused(&finished);

    let sleeper = || {
        Command::new(crate::support::probe_path())
            .arg("sleep")
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap()
    };
    let mut control = sleeper();
    crate::support::assert_works_outside(&["end-process", &control.id().to_string()]);
    control.wait().unwrap();
    let mut target = sleeper();
    assert_refused(
        &place
            .attempt(&["end-process", &target.id().to_string()])
            .await,
    );
    assert!(target.try_wait().unwrap().is_none());
    target.kill().unwrap();
    target.wait().unwrap();
    std::hint::black_box(&secret);
}

/// Runs are stopped at many moments of their start. None may go on.
#[tokio::test]
async fn a_stop_reaches_a_run_that_is_still_starting() {
    let place = Place::new().await;
    assert_worked(&place.attempt(&["nothing"]).await);
    let mut stopped_early = false;
    for delay in [0, 1, 3, 6, 12, 25, 50, 100, 200] {
        let start = place.sandbox.start(probe(&["sleep"]));
        tokio::pin!(start);
        let started = tokio::select! {
            biased;
            started = &mut start => {
                place.sandbox.stop_all(StopReason::StopSwitch);
                started
            }
            () = tokio::time::sleep(Duration::from_millis(delay)) => {
                place.sandbox.stop_all(StopReason::StopSwitch);
                start.await
            }
        };
        match started {
            Err(StartError::Stopped(StopReason::StopSwitch)) => stopped_early = true,
            Err(error) => panic!("{error:?} after {delay} ms"),
            Ok(run) => {
                let reason = StopReason::StopSwitch;
                assert_eq!(run.wait().await.outcome, Outcome::Stopped { reason });
            }
        }
    }
    assert!(stopped_early);
}

#[tokio::test]
async fn closing_ends_every_run_and_lets_none_start() {
    let place = Place::new().await;
    let run = place.sandbox.start(probe(&["sleep"])).await.unwrap();
    let waiting = tokio::spawn(async move { run.wait().await.outcome });
    assert!(place.sandbox.close(Duration::from_secs(10)).await);
    assert_eq!(place.leftovers(), Vec::<std::path::PathBuf>::new());
    let reason = StopReason::Shutdown;
    assert_eq!(waiting.await.unwrap(), Outcome::Stopped { reason });
    let started = place.sandbox.start(probe(&["nothing"])).await;
    assert!(
        matches!(started, Err(StartError::Stopped(StopReason::Shutdown))),
        "{started:?}"
    );
}
