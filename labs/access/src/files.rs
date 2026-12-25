//! A pretend file system that exists only in memory.
//!
//! The path traversal is real, but it can only reach the entries of [`FILES`]. No code in this lab
//! opens a file on disk.

use std::sync::Arc;

use axum::{
    Router,
    extract::{Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Deserialize;

use crate::state::Lab;

const FOLDER: &str = "public";

const FILES: &[(&str, &str)] = &[
    ("public/welcome.txt", "Welcome to the lab.\n"),
    ("public/guide.txt", "Notes, invoices and files live here.\n"),
    ("private/marker.txt", "RAWBYTE-FILE-MARKER\n"),
];

pub(crate) fn routes() -> Router<Arc<Lab>> {
    Router::new()
        .route("/files", get(read_file))
        .route("/download", get(download))
}

#[derive(Deserialize)]
struct Name {
    #[serde(default)]
    name: String,
}

/// The vulnerable twin resolves `..` but never checks where the result is.
async fn read_file(State(lab): State<Arc<Lab>>, Query(Name { name }): Query<Name>) -> Response {
    respond(&name, lab.mode.is_vulnerable())
}

/// Serves the same folder without the weakness, in both twins. Its error text names the path.
async fn download(Query(Name { name }): Query<Name>) -> Response {
    respond(&name, false)
}

fn respond(name: &str, anywhere: bool) -> Response {
    let path = resolve(name);
    let allowed = anywhere || path.starts_with("public/");
    let found = FILES
        .iter()
        .find(|(file, _)| allowed && *file == path)
        .map(|(_, content)| *content);
    let headers = [(header::CONTENT_TYPE, "text/plain; charset=utf-8")];
    match found {
        Some(content) => (headers, content).into_response(),
        None => (
            StatusCode::NOT_FOUND,
            headers,
            format!("No such file or directory: {name}\n"),
        )
            .into_response(),
    }
}

/// Resolves a name inside the public folder as an operating system would, including `..`.
fn resolve(name: &str) -> String {
    let mut parts = vec![FOLDER];
    for part in name.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    parts.join("/")
}

#[cfg(test)]
mod tests {
    use super::resolve;

    #[test]
    fn resolves_like_an_operating_system() {
        assert_eq!(resolve("guide.txt"), "public/guide.txt");
        assert_eq!(resolve("./a/../guide.txt"), "public/guide.txt");
        assert_eq!(resolve("../private/marker.txt"), "private/marker.txt");
        assert_eq!(resolve("../../../private/marker.txt"), "private/marker.txt");
    }
}
