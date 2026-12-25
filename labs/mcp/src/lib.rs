//! A practice MCP server with planted tool problems and its fixed twin.
//!
//! It keeps a few notes in memory and does nothing else: no files, no commands, no connections.
//! `lab.toml` lists the planted problems. The state belongs to one session, so a new start is a
//! complete reset.
//!
//! - [`serve`]: one session over any reader and writer
//! - `tools`: the tools, with the planted problems next to the correct versions

mod tools;

use std::io;

use rawbyte_lab_support::{Manifest, Mode, manifest::ManifestError};
use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::tools::Tools;

/// The text of `lab.toml`.
pub const MANIFEST: &str = include_str!("../lab.toml");

/// Protocol versions this server speaks, newest first.
const VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const MAX_LINE_BYTES: u64 = 1024 * 1024;

const PARSE_ERROR: i32 = -32_700;
const INVALID_REQUEST: i32 = -32_600;
const METHOD_NOT_FOUND: i32 = -32_601;
const INVALID_PARAMS: i32 = -32_602;

/// Reads the list of planted problems.
pub fn manifest() -> Result<Manifest, ManifestError> {
    Manifest::parse(MANIFEST)
}

/// Runs one session: one JSON message per line, until the reader ends.
pub async fn serve(
    mut reader: impl AsyncBufRead + Unpin,
    mut writer: impl AsyncWrite + Unpin,
    mode: Mode,
) -> io::Result<()> {
    let mut session = Session::new(mode);
    let mut line = Vec::new();
    loop {
        line.clear();
        let mut limited = (&mut reader).take(MAX_LINE_BYTES);
        if limited.read_until(b'\n', &mut line).await? == 0 {
            return Ok(());
        }
        if limited.limit() == 0 && !line.ends_with(b"\n") {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "a message is longer than one megabyte",
            ));
        }
        if line.trim_ascii().is_empty() {
            continue;
        }
        if let Some(answer) = session.handle(&line) {
            let mut text = answer.to_string();
            text.push('\n');
            writer.write_all(text.as_bytes()).await?;
            writer.flush().await?;
        }
    }
}

struct Session {
    tools: Tools,
    is_open: bool,
}

struct Failure {
    code: i32,
    message: String,
}

impl Failure {
    fn new(code: i32, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl Session {
    fn new(mode: Mode) -> Self {
        Self {
            tools: Tools::new(mode),
            is_open: false,
        }
    }

    /// Answers one message. Notifications get no answer.
    fn handle(&mut self, line: &[u8]) -> Option<Value> {
        let Ok(message) = serde_json::from_slice::<Value>(line) else {
            return Some(failure(
                &Value::Null,
                &Failure::new(PARSE_ERROR, "this is not JSON"),
            ));
        };
        let id = message.get("id").cloned();
        let method = message.get("method").and_then(Value::as_str);
        let is_request = message.get("jsonrpc") == Some(&json!("2.0"))
            && matches!(id, None | Some(Value::String(_) | Value::Number(_)));
        let (true, Some(method)) = (is_request, method) else {
            return Some(failure(
                &Value::Null,
                &Failure::new(INVALID_REQUEST, "this is not a request"),
            ));
        };
        let id = id?;
        let params = message.get("params").unwrap_or(&Value::Null);
        Some(match self.answer(method, params) {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err(error) => failure(&id, &error),
        })
    }

    fn answer(&mut self, method: &str, params: &Value) -> Result<Value, Failure> {
        match method {
            "ping" => Ok(json!({})),
            "initialize" => {
                self.is_open = true;
                let wanted = params.get("protocolVersion").and_then(Value::as_str);
                let version = VERSIONS
                    .iter()
                    .find(|version| Some(**version) == wanted)
                    .or(VERSIONS.first());
                Ok(json!({
                    "protocolVersion": version,
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": "rawbyte-lab-mcp", "version": env!("CARGO_PKG_VERSION") },
                }))
            }
            _ if !self.is_open => Err(Failure::new(INVALID_REQUEST, "initialize first")),
            "tools/list" => Ok(json!({ "tools": self.tools.list() })),
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str);
                let name = name.ok_or_else(|| Failure::new(INVALID_PARAMS, "name is missing"))?;
                let input = params.get("arguments").unwrap_or(&Value::Null);
                let (text, is_error) = match self.tools.call(name, input) {
                    Some(Ok(text)) => (text, false),
                    Some(Err(reason)) => (reason, true),
                    None => {
                        return Err(Failure::new(
                            INVALID_PARAMS,
                            format!("no tool named {name}"),
                        ));
                    }
                };
                Ok(json!({
                    "content": [{ "type": "text", "text": text }],
                    "isError": is_error,
                }))
            }
            _ => Err(Failure::new(
                METHOD_NOT_FOUND,
                format!("no method {method}"),
            )),
        }
    }
}

fn failure(id: &Value, error: &Failure) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": error.code, "message": error.message },
    })
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use rawbyte_lab_support::Mode;
    use serde_json::{Value, json};

    use super::Session;

    fn code(session: &mut Session, line: &str) -> Value {
        session.handle(line.as_bytes()).unwrap()["error"]["code"].clone()
    }

    #[test]
    fn refuses_broken_messages_with_the_right_code() {
        let mut session = Session::new(Mode::Fixed);
        for (line, expected) in [
            ("{", -32_700),
            ("\u{0}", -32_700),
            ("[]", -32_600),
            ("7", -32_600),
            (r#"{"id":1,"method":"ping"}"#, -32_600),
            (r#"{"jsonrpc":"2.0","id":null,"method":"ping"}"#, -32_600),
            (r#"{"jsonrpc":"2.0","id":{},"method":"ping"}"#, -32_600),
            (r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#, -32_600),
        ] {
            assert_eq!(code(&mut session, line), json!(expected), "{line}");
        }
        let open =
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"1"}}"#;
        let answer = session.handle(open.as_bytes()).unwrap();
        assert_eq!(answer["result"]["protocolVersion"], super::VERSIONS[0]);
        for (line, expected) in [
            (r#"{"jsonrpc":"2.0","id":1,"method":"nothing"}"#, -32_601),
            (r#"{"jsonrpc":"2.0","id":1,"method":"tools/call"}"#, -32_602),
            (
                r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"x"}}"#,
                -32_602,
            ),
        ] {
            assert_eq!(code(&mut session, line), json!(expected), "{line}");
        }
        let notice = br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
        assert!(session.handle(notice).is_none());
    }

    proptest! {
        #[test]
        fn never_panics(bytes in proptest::collection::vec(any::<u8>(), 0..200)) {
            let _ = Session::new(Mode::Vulnerable).handle(&bytes);
        }
    }
}
