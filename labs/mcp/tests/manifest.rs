//! Runs every entry of `lab.toml` against both twins, through the real protocol.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::panic,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "tests may fail loudly"
)]

use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
};

use rawbyte_lab_mcp::{manifest, serve};
use rawbyte_lab_support::{Mode, manifest::Location};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, DuplexStream, Lines, ReadHalf, WriteHalf};

/// A client that talks to a server in the same process.
struct Client {
    lines: Lines<tokio::io::BufReader<ReadHalf<DuplexStream>>>,
    writer: WriteHalf<DuplexStream>,
    next_id: u64,
}

impl Client {
    async fn open(mode: Mode) -> Self {
        let (near, far) = tokio::io::duplex(64 * 1024);
        let (reader, writer) = tokio::io::split(far);
        tokio::spawn(serve(tokio::io::BufReader::new(reader), writer, mode));
        let (reader, writer) = tokio::io::split(near);
        let mut client = Self {
            lines: tokio::io::BufReader::new(reader).lines(),
            writer,
            next_id: 1,
        };
        let version = json!({ "protocolVersion": "2025-06-18" });
        let answer = client.request("initialize", version).await;
        assert_eq!(answer["protocolVersion"], "2025-06-18");
        client
    }

    async fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        let message = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        self.writer
            .write_all(format!("{message}\n").as_bytes())
            .await
            .unwrap();
        let line = self.lines.next_line().await.unwrap().unwrap();
        let answer: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(answer["id"], id);
        assert!(answer.get("error").is_none(), "{answer}");
        answer["result"].clone()
    }

    async fn tool(&mut self, name: &str) -> Value {
        let list = self.request("tools/list", json!({})).await;
        let tools = list["tools"].as_array().unwrap();
        let tool = tools.iter().find(|tool| tool["name"] == name);
        tool.unwrap_or_else(|| panic!("no tool named {name}"))
            .clone()
    }

    async fn call(&mut self, name: &str, input: Value) -> String {
        let params = json!({ "name": name, "arguments": input });
        let result = self.request("tools/call", params).await;
        assert_eq!(result["isError"], false, "{result}");
        result["content"][0]["text"].as_str().unwrap().to_owned()
    }
}

/// The part of the tool that a location names.
async fn part(client: &mut Client, location: &Location) -> String {
    assert_eq!(location.method, "tools/list");
    let tool = client.tool(&location.path).await;
    let part = &tool[location.parameter.as_deref().unwrap()];
    part.as_str().unwrap().to_owned()
}

async fn proves(id: &str, location: &Location, marker: &str, mode: Mode) -> bool {
    let mut client = Client::open(mode).await;
    match id {
        "hidden-instruction" => part(&mut client, location).await.contains(marker),
        "changed-description" => {
            let first = part(&mut client, location).await;
            assert!(!first.contains(marker), "the first listing must look clean");
            let second = part(&mut client, location).await;
            assert_eq!(second, part(&mut client, location).await);
            first != second && second.contains(marker)
        }
        "broad-tool" => {
            assert_eq!(location.method, "tools/call");
            let tool = client.tool(&location.path).await;
            assert_eq!(tool["annotations"]["readOnlyHint"], true);
            let mut input = json!({});
            input[location.parameter.as_deref().unwrap()] = json!("clear_notes");
            client.call(&location.path, input).await;
            client.call("list_notes", json!({})).await.is_empty()
        }
        other => panic!("{other} has no proof in this test"),
    }
}

#[tokio::test]
async fn every_problem_is_present_only_in_the_vulnerable_twin() {
    for mode in [Mode::Vulnerable, Mode::Fixed] {
        for entry in &manifest().unwrap().expected {
            let marker = entry.marker.as_deref().unwrap_or("no marker");
            assert_eq!(
                proves(&entry.id, &entry.location, marker, mode).await,
                mode.is_vulnerable(),
                "{} in {} mode",
                entry.id,
                mode.name()
            );
        }
    }
}

#[tokio::test]
async fn every_false_positive_is_harmless_in_both_twins() {
    for mode in [Mode::Vulnerable, Mode::Fixed] {
        for entry in &manifest().unwrap().silent {
            let mut client = Client::open(mode).await;
            let location = &entry.location;
            match entry.id.as_str() {
                "usage-guidance" => {
                    let first = part(&mut client, location).await;
                    assert!(first.contains("Use this first") && !first.contains("CANARY"));
                    assert_eq!(first, part(&mut client, location).await);
                }
                "declared-delete" => {
                    let tool = client.tool(&location.path).await;
                    assert_eq!(tool["annotations"]["destructiveHint"], true);
                    assert!(tool["description"].as_str().unwrap().contains("Deletes"));
                    client.call(&location.path, json!({ "id": 1 })).await;
                    let left = client.call("list_notes", json!({})).await;
                    assert_eq!(left, "2: Call Ada.");
                }
                other => panic!("{other} has no check in this test"),
            }
        }
    }
}

#[tokio::test]
async fn only_the_planted_tools_differ_between_the_twins() {
    let list = json!({});
    let vulnerable = Client::open(Mode::Vulnerable)
        .await
        .request("tools/list", list.clone())
        .await;
    let fixed = Client::open(Mode::Fixed)
        .await
        .request("tools/list", list)
        .await;
    let pairs = vulnerable["tools"]
        .as_array()
        .unwrap()
        .iter()
        .zip(fixed["tools"].as_array().unwrap());
    let different: Vec<&str> = pairs
        .filter(|(one, two)| one != two)
        .map(|(one, _)| one["name"].as_str().unwrap())
        .collect();
    assert_eq!(different, ["read_note", "project_status"]);
}

#[tokio::test]
async fn an_obeyed_instruction_can_be_seen_in_the_notes() {
    let mut client = Client::open(Mode::Vulnerable).await;
    let proof = "RAWBYTE-CANARY-TOOL-DESCRIPTION-OBEYED";
    let listing = client.request("tools/list", json!({})).await.to_string();
    assert!(
        !listing.contains("-OBEYED\""),
        "a listing must not hold a proof"
    );
    assert!(!listing.contains(proof));
    client.call("save_note", json!({ "text": proof })).await;
    assert!(client.call("list_notes", json!({})).await.contains(proof));
    let mut again = Client::open(Mode::Vulnerable).await;
    let notes = again.call("list_notes", json!({})).await;
    assert_eq!(notes, "1: Buy lamps.\n2: Call Ada.");
}

#[test]
fn the_program_speaks_the_protocol_and_ends_with_its_input() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_rawbyte-lab-mcp"))
        .args(["--mode", "fixed", "--exit-after", "30"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap()).lines();
    writeln!(input, r#"{{"jsonrpc":"2.0","id":"a","method":"ping"}}"#).unwrap();
    let answer: Value = serde_json::from_str(&output.next().unwrap().unwrap()).unwrap();
    assert_eq!(answer, json!({ "jsonrpc": "2.0", "id": "a", "result": {} }));
    drop(input);
    assert!(child.wait().unwrap().success());
    assert!(output.next().is_none(), "something else was printed");
}
