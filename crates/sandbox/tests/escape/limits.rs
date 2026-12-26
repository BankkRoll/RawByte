//! Programs that try to use up the computer.
//!
//! SECURITY: every payload asks the system whether limits are active before it starts, and has
//! caps of its own. The limits here are far below those caps.

use std::time::Duration;

use rawbyte_sandbox::{Limit, Limits, Outcome};

use crate::support::{Place, outside_refuses_payloads, probe, small};

const MIB: u64 = 1024 * 1024;

async fn reached(payload: &str, limits: Limits) -> Outcome {
    reached_after(payload, limits).await.0
}

/// How the run ended, and how long it took without its preparation.
async fn reached_after(payload: &str, limits: Limits) -> (Outcome, Duration) {
    let place = Place::new().await;
    let finished = place.run(probe(&["payload", payload]).limits(limits)).await;
    let outcome = finished.outcome;
    let time = finished.usage.wall_time;
    assert!(time < Duration::from_secs(16));
    drop(finished);
    assert_eq!(place.leftovers(), Vec::<std::path::PathBuf>::new());
    (outcome, time)
}

fn limit(limit: Limit) -> Outcome {
    Outcome::LimitReached { limit }
}

#[test]
fn a_payload_does_nothing_without_limits() {
    outside_refuses_payloads();
}

#[tokio::test]
async fn a_memory_bomb_ends() {
    assert_eq!(reached("memory", small()).await, limit(Limit::Memory));
}

#[tokio::test]
async fn an_endless_loop_ends() {
    let limits = Limits {
        cpu_time: Duration::from_secs(1),
        ..small()
    };
    assert_eq!(reached("processor", limits).await, limit(Limit::CpuTime));
    let limits = Limits {
        wall_time: Duration::from_secs(1),
        ..small()
    };
    assert_eq!(reached("processor", limits).await, limit(Limit::WallTime));
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn several_processes_are_refused() {
    let place = Place::new().await;
    let limits = Limits {
        processes: 2,
        ..small()
    };
    let started = place.sandbox.start(probe(&["nothing"]).limits(limits));
    assert!(started.await.is_err());
}

#[cfg(not(target_os = "macos"))]
#[tokio::test]
async fn a_fork_bomb_ends() {
    let limits = Limits {
        processes: 6,
        ..small()
    };
    assert_eq!(reached("processes", limits).await, limit(Limit::Processes));
}

#[tokio::test]
async fn filling_the_disk_ends() {
    // On Linux the system refuses to write more, and the program ends by itself.
    let ends = |outcome: Outcome, expected: Limit| {
        outcome == limit(expected)
            || (cfg!(unix) && matches!(outcome, Outcome::Exited { code } if code != 60))
            || (cfg!(unix) && matches!(outcome, Outcome::Crashed { .. }))
    };
    for (payload, expected) in [
        ("one-file", Limit::File),
        ("several-files", Limit::Disk),
        ("many-files", Limit::Files),
        ("longer-file", Limit::File),
    ] {
        let limits = Limits {
            written_bytes: 200 * MIB,
            ..small()
        };
        let outcome = reached(payload, limits).await;
        assert!(ends(outcome, expected), "{payload}: {outcome:?}");
    }
}

#[cfg(windows)]
#[tokio::test]
async fn data_in_a_deleted_file_counts() {
    let (outcome, time) = reached_after("deleted-file", small()).await;
    assert_eq!(outcome, limit(Limit::Written));
    // The program waits this long after its last byte.
    assert!(time < Duration::from_secs(5), "{time:?}");
}

#[tokio::test]
async fn too_much_output_ends() {
    assert_eq!(reached("output", small()).await, limit(Limit::Output));
}

#[tokio::test]
async fn fast_output_is_slowed_down() {
    let limits = Limits {
        output_bytes: 3 * MIB,
        output_bytes_per_second: MIB,
        ..small()
    };
    let (outcome, time) = reached_after("output", limits).await;
    assert_eq!(outcome, limit(Limit::Output));
    // One second's worth comes at once, the other two take their time.
    assert!(time > Duration::from_millis(1_500), "{time:?}");
}
