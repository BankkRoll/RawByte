//! Tests that use a whole project.

mod capture;
mod cleanup;
mod connection;
mod crash;
mod folders;
mod migration;
mod scale;
mod search;
mod tools;

use std::path::Path;

use rawbyte_core::{Actor, id::ExchangeId};

use crate::{BodyHash, MAX_SMALL_BODY, Project, Reader, Side, testing::exchange};

const USER: &Actor = &Actor::User;

/// A parent folder with one project in it.
fn project() -> (tempfile::TempDir, Project) {
    let parent = tempfile::tempdir().unwrap();
    let project = Project::create(parent.path(), "Test").unwrap();
    (parent, project)
}

fn add(project: &mut Project, request: &[u8], response: Option<&[u8]>) -> ExchangeId {
    let exchange = exchange(&project.bodies(), request, response);
    project.add_exchange(&exchange, USER).unwrap()
}

/// A request whose body is stored in a file.
fn with_large_body(text: &str) -> Vec<u8> {
    format!("POST / HTTP/1.1\r\n\r\n{text}{}", ".".repeat(20_000)).into_bytes()
}

/// Damages a stored body behind the project's back.
fn damage(project: &Project, id: ExchangeId, side: Side) -> BodyHash {
    let message = project.reader().unwrap().message(id, side).unwrap();
    let body = message.unwrap().body.unwrap();
    if body.size > MAX_SMALL_BODY {
        std::fs::write(project.bodies().layout().body(&body.hash), b"junk").unwrap();
    } else {
        let changed = project
            .connection
            .execute(
                "UPDATE bodies SET content = x'00' WHERE hash = ?1",
                [body.hash.as_bytes()],
            )
            .unwrap();
        assert_eq!(changed, 1);
    }
    body.hash
}

/// Joins the stored parts of a message.
fn raw(reader: &Reader, id: ExchangeId, side: Side) -> Option<Vec<u8>> {
    let message = reader.message(id, side).unwrap()?;
    let mut bytes = message.head;
    if let Some(body) = message.body {
        bytes.extend(reader.bodies().read(body, u64::MAX).unwrap());
    }
    Some(bytes)
}

/// Every file below a folder with its content.
fn contents(folder: &Path) -> Vec<(String, Vec<u8>)> {
    let mut found = Vec::new();
    let mut waiting = vec![folder.to_owned()];
    while let Some(next) = waiting.pop() {
        for entry in std::fs::read_dir(next).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                found.push((path.display().to_string(), Vec::new()));
                waiting.push(path);
            } else {
                found.push((path.display().to_string(), std::fs::read(&path).unwrap()));
            }
        }
    }
    found.sort();
    found
}
