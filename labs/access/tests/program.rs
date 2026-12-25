//! Runs the lab as a program, the way a person or another test starts it.
#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "tests may fail loudly"
)]

use std::{
    io::{BufRead, BufReader, Read},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use rawbyte_lab_support::client::Client;
use serde_json::Value;

fn program(arguments: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_rawbyte-lab-access"));
    command
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

#[tokio::test]
async fn prints_one_line_and_stops_with_its_parent() {
    let arguments = ["--mode", "vulnerable", "--port", "0", "--exit-with-parent"];
    let mut child = program(&arguments).spawn().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    output.read_line(&mut line).unwrap();
    let ready: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(
        (&ready["lab"], &ready["mode"]),
        (&"access".into(), &"vulnerable".into())
    );
    let url = ready["url"].as_str().unwrap();
    let address = url.strip_prefix("http://").unwrap().parse().unwrap();
    assert_eq!(Client::new(address).get("/").await.status, 200);

    drop(child.stdin.take());
    assert!(child.wait().unwrap().success());
    let mut rest = String::new();
    output.read_to_string(&mut rest).unwrap();
    assert_eq!(rest, "");
}

#[test]
fn stops_after_the_given_time() {
    let started = Instant::now();
    let mut child = program(&["--mode", "fixed", "--exit-after", "1"])
        .spawn()
        .unwrap();
    assert!(child.wait().unwrap().success());
    assert!(started.elapsed() < Duration::from_secs(20));
}

#[test]
fn refuses_a_reachable_address_without_the_flag() {
    let output = program(&["--mode", "vulnerable", "--address", "0.0.0.0"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let message = String::from_utf8(output.stderr).unwrap();
    assert!(message.contains("--allow-remote"), "{message}");
}
