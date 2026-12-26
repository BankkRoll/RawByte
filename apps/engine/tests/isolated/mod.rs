//! Outside programs of a real engine: how their runs end, and what one could do to the engine.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use data_encoding::BASE64;
use rawbyte_core::{ErrorCode, id::ProjectId};
use rawbyte_protocol::{
    PROTOCOL,
    credential::Credential,
    frame,
    message::ClientMessage,
    start::{MAX_START, Report, Start},
    transport::connect,
};
use rawbyte_sandbox::{Outcome, Program, Sandbox, Setup, Task};
use serde_json::{Value, json};
use tokio::{process::Command, time::timeout};

use crate::support::{App, Home, PROGRAM, Process, SOON, until};

const HELPER: &str = env!("CARGO_BIN_EXE_rawbyte-sandbox-helper");
/// So many that the import still runs when the test ends it.
const MANY: usize = 90_000;

fn archive(entries: usize) -> Vec<u8> {
    let entry = json!({
        "request": { "method": "GET", "url": "https://app.example/", "httpVersion": "HTTP/1.1" }
    });
    let entry = entry.to_string();
    let list = vec![entry.as_str(); entries].join(",");
    format!("{{\"log\":{{\"entries\":[{list}]}}}}").into_bytes()
}

async fn hand_over(app: &mut App, project: ProjectId, file: &[u8]) {
    let mut offset = json!(0);
    for piece in file.chunks(2 * 1024 * 1024) {
        let input = json!({ "offset": offset, "content": BASE64.encode(piece) });
        let reply = app.call("import.add", Some(project), input).await.unwrap();
        offset = reply["data"]["size"].clone();
    }
}

async fn imported(app: &mut App, project: ProjectId) -> u64 {
    let input = json!({ "query": "source:import", "count": true, "limit": 1 });
    let reply = app
        .call("traffic.search", Some(project), input)
        .await
        .unwrap();
    reply["data"]["total"]["count"].as_u64().unwrap()
}

/// Starts an import that takes long, and waits until its program has given its first messages.
async fn begin(app: &mut App, project: ProjectId) -> u64 {
    let file = archive(MANY);
    hand_over(app, project, &file).await;
    let input = json!({ "size": file.len() });
    let call = app.message("import.run", Some(project), &input);
    let id = call.id;
    app.send(&ClientMessage::Call(call)).await;
    let first = async {
        while imported(app, project).await == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    timeout(SOON, first).await.expect("nothing was imported");
    id
}

fn runs(home: &Home) -> Vec<PathBuf> {
    std::fs::read_dir(home.data().join("runs"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_engine_says_what_its_sandbox_covers_and_uses_it() {
    let home = Home::new();
    let mut process = Process::new(&home).await;
    let mut app = process.connect().await;
    let status = app.call("sandbox.status", None, json!({})).await.unwrap();
    assert_eq!(status["data"]["problem"], Value::Null, "{status}");
    assert!(status["data"]["method"].is_string());
    let covers = status["data"]["covers"].as_array().unwrap();
    for area in [
        "files",
        "network",
        "processes",
        "settings",
        "desktop",
        "resources",
        "disk",
    ] {
        assert!(covers.iter().any(|cover| cover["area"] == area), "{area}");
    }

    let project = app.project("Import").await;
    let file = archive(3);
    hand_over(&mut app, project, &file).await;
    let input = json!({ "size": file.len() });
    let reply = app.call("import.run", Some(project), input).await.unwrap();
    assert_eq!(reply["data"]["added"], 3);
    until(|| runs(&home).is_empty()).await;
    app.call("engine.quit", None, json!({})).await.unwrap();
    assert!(process.ends().await);
}

#[tokio::test(flavor = "multi_thread")]
async fn stop_ends_a_running_program() {
    let home = Home::new();
    let process = Process::new(&home).await;
    let mut app = process.connect().await;
    let project = app.project("Import").await;
    let running = begin(&mut app, project).await;
    let stop = app.message("traffic.stop", None, &json!({}));
    let stopping = stop.id;
    app.send(&ClientMessage::Call(stop)).await;
    let [stopped, ran] = app.answers([stopping, running]).await;
    stopped.unwrap();
    let ran = ran.unwrap();
    let added = ran["data"]["added"].as_u64().unwrap();
    assert!(added > 0 && added < MANY as u64, "{added}");
    assert_eq!(ran["warnings"], json!(["It was stopped."]));
    assert_eq!(imported(&mut app, project).await, added);
    until(|| runs(&home).is_empty()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn closing_the_project_or_quitting_ends_a_running_program() {
    for command in ["project.close", "engine.quit"] {
        let home = Home::new();
        let mut process = Process::new(&home).await;
        let mut app = process.connect().await;
        let project = app.project("Import").await;
        let running = begin(&mut app, project).await;
        let input = if command == "project.close" {
            json!({ "id": project })
        } else {
            json!({})
        };
        let end = app.message(command, None, &input);
        let ending = end.id;
        app.send(&ClientMessage::Call(end)).await;
        let [ended, ran] = app.answers([ending, running]).await;
        ended.unwrap();
        assert!(ran.is_err(), "{ran:?} after {command}");
        if command == "engine.quit" {
            assert!(process.ends().await);
            assert_eq!(runs(&home), Vec::<PathBuf>::new());
        } else {
            until(|| runs(&home).is_empty()).await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_crash_during_a_run_leaves_nothing_after_the_next_start() {
    let home = Home::new();
    let mut process = Process::new(&home).await;
    let mut app = process.connect().await;
    let project = app.project("Import").await;
    begin(&mut app, project).await;
    process.child.kill().await.unwrap();
    assert!(!runs(&home).is_empty());

    let process = Process::new(&home).await;
    assert_eq!(runs(&home), Vec::<PathBuf>::new());
    let mut app = process.connect().await;
    app.call("project.open", None, json!({ "id": project }))
        .await
        .unwrap();
    let kept = imported(&mut app, project).await;
    assert!(kept > 0 && kept < MANY as u64, "{kept}");
}

/// The real helper is in the search path here, and the engine must not use it from there.
#[tokio::test(flavor = "multi_thread")]
async fn without_its_helper_the_engine_runs_nothing() {
    let home = Home::new();
    let place = tempfile::tempdir().unwrap();
    let program = place.path().join(Path::new(PROGRAM).file_name().unwrap());
    std::fs::copy(PROGRAM, &program).unwrap();
    let credential = Credential::generate().unwrap();
    let mut child = Command::new(&program)
        .env("PATH", Path::new(HELPER).parent().unwrap())
        .current_dir(Path::new(HELPER).parent().unwrap())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let start = Start {
        protocol: PROTOCOL,
        credential: credential.duplicate(),
        data: home.data(),
        projects: home.projects(),
        linger_ms: 0,
    };
    let mut input = child.stdin.take().unwrap();
    frame::send(&mut input, &start, MAX_START).await.unwrap();
    let mut output = child.stdout.take().unwrap();
    let report = timeout(SOON, frame::receive(&mut output, MAX_START)).await;
    let Report::Ready { address } = report.unwrap().unwrap() else {
        panic!("the engine did not start");
    };
    let mut app = App::open(&address, Some(&credential)).await.unwrap();
    let status = app.call("sandbox.status", None, json!({})).await.unwrap();
    assert_eq!(status["data"]["method"], Value::Null);
    let problem = &status["data"]["problem"];
    assert!(problem["reason"].to_string().contains("helper"), "{status}");
    assert!(problem["fix"].is_string(), "{status}");

    let project = app.project("Import").await;
    let file = archive(1);
    hand_over(&mut app, project, &file).await;
    let input = json!({ "size": file.len() });
    let error = app.call("import.run", Some(project), input).await;
    let error = error.unwrap_err();
    assert_eq!(error.code, ErrorCode::Internal);
    assert!(error.reason.contains("helper"), "{}", error.reason);
    assert_eq!(imported(&mut app, project).await, 0);
    app.call("engine.quit", None, json!({})).await.unwrap();
    timeout(SOON, child.wait()).await.unwrap().unwrap();
}

const ADDRESS: &str = "RAWBYTE_TEST_ADDRESS";
const DATA: &str = "RAWBYTE_TEST_DATA";

/// A program in the sandbox knows everything about the engine but may not use any of it.
#[tokio::test(flavor = "multi_thread")]
async fn a_hostile_program_does_not_reach_the_engine() {
    let home = Home::new();
    let process = Process::new(&home).await;
    // This test program, started again as the attacker.
    let attacker = std::env::current_exe().unwrap();
    let words = ["--exact", "--ignored", "isolated::attack_on_the_engine"];
    let outside = Command::new(&attacker)
        .args(words)
        .env(ADDRESS, &process.address)
        .env(DATA, home.data())
        .output()
        .await
        .unwrap();
    // Outside the sandbox everything works, so a refusal inside is the sandbox's.
    assert!(!outside.status.success());
    let said = String::from_utf8_lossy(&outside.stdout).into_owned();
    assert!(
        said.contains("reached: channel, address, database"),
        "{said}"
    );

    let place = tempfile::tempdir().unwrap();
    let sandbox = Sandbox::open(Setup {
        folder: place.path().join("runs"),
        helper: HELPER.into(),
    })
    .await
    .unwrap();
    let mut task = Task::new(Program::copied(&attacker))
        .variable(ADDRESS, process.address.as_str())
        .variable(DATA, home.data().as_os_str());
    for word in words {
        task = task.argument(word);
    }
    let finished = sandbox.start(task).await.unwrap().wait().await;
    let said = String::from_utf8_lossy(&finished.stdout).into_owned();
    assert!(said.contains("1 passed"), "{said}");
    assert_eq!(finished.outcome, Outcome::Exited { code: 0 }, "{said}");
    drop(finished);
    assert!(sandbox.close(SOON).await);
}

#[tokio::test]
#[ignore = "started by the test above"]
async fn attack_on_the_engine() {
    let address = std::env::var(ADDRESS).unwrap();
    let data = PathBuf::from(std::env::var_os(DATA).unwrap());
    let mut reached = Vec::new();
    if matches!(timeout(SOON, connect(&address)).await, Ok(Ok(_))) {
        reached.push("channel");
    }
    if std::fs::read(data.join("address")).is_ok() {
        reached.push("address");
    }
    if std::fs::read_dir(data.join("installation")).is_ok() {
        reached.push("database");
    }
    assert!(reached.is_empty(), "reached: {}", reached.join(", "));
}
