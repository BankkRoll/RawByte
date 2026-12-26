//! Lets a test outside Rust use a real engine, over lines of JSON.
//!
//! ```text
//! bridge <engine program> <folder> <number of exchanges> [<projects folder>]
//! ```
//!
//! It creates a project with made-up exchanges, or none when the number is 0, starts the engine the
//! way the app does and writes `{"project": ...}`. Then every line of standard input is `{"id": 1, "do": "call", "with": ...}`,
//! where `do` is `call`, `forecast`, `state` or `cancel`. Every line of standard output is an
//! answer, `{"id": 1, "ok": ...}` or `{"id": 1, "error": ...}`, or a notice, `{"notice": ...}`.
//! The engine quits when the input ends. Without a projects folder it is inside the first folder.

use std::{
    env,
    path::{Path, PathBuf},
    time::Duration,
};

use rawbyte_core::{Actor, Timestamp};
use rawbyte_protocol::client::{Engine, Launch, Notice, Request};
use rawbyte_store::{Context, NewExchange, Project, StoreError};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    runtime::Handle,
    sync::mpsc,
};

type Failure = Box<dyn std::error::Error + Send + Sync>;

#[derive(Deserialize)]
struct Line {
    id: u64,
    #[serde(rename = "do")]
    action: String,
    with: Value,
}

#[tokio::main]
async fn main() -> Result<(), Failure> {
    let mut arguments = env::args_os().skip(1);
    let (Some(program), Some(folder), Some(count)) =
        (arguments.next(), arguments.next(), arguments.next())
    else {
        return Err("name the engine, a folder and a number".into());
    };
    let folder = PathBuf::from(folder);
    let projects = arguments
        .next()
        .map_or_else(|| folder.join("projects"), PathBuf::from);
    std::fs::create_dir_all(&projects)?;
    let count: u32 = count.to_str().unwrap_or_default().parse()?;
    let project = if count == 0 {
        None
    } else {
        Some(fill(&projects, count)?)
    };

    let (say, mut said) = mpsc::unbounded_channel::<Value>();
    let writer = tokio::spawn(async move {
        let mut output = tokio::io::stdout();
        while let Some(value) = said.recv().await {
            let written = output.write_all(format!("{value}\n").as_bytes()).await;
            if written.is_err() || output.flush().await.is_err() {
                return;
            }
        }
    });
    let _ = say.send(json!({ "project": project }));

    let launch = Launch {
        program: program.into(),
        data: folder.join("data"),
        projects,
        linger: Duration::from_secs(5),
    };
    let notices = say.clone();
    let engine = Engine::start(&Handle::current(), launch, move |notice| {
        let _ = notices.send(json!({ "notice": notice }));
    });
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    while let Some(line) = lines.next_line().await? {
        let line: Line = serde_json::from_str(&line)?;
        let (engine, say) = (engine.clone(), say.clone());
        tokio::spawn(async move {
            let _ = say.send(match answer(&engine, &line.action, line.with).await {
                Ok(value) => json!({ "id": line.id, "ok": value }),
                Err(error) => json!({ "id": line.id, "error": error }),
            });
        });
    }
    let _ = engine.quit().await;
    drop((engine, say));
    let _ = tokio::time::timeout(Duration::from_secs(1), writer).await;
    Ok(())
}

async fn answer(engine: &Engine, action: &str, with: Value) -> Result<Value, Value> {
    let unreadable = |error: serde_json::Error| json!(error.to_string());
    match action {
        "state" => Ok(json!(Notice::State(engine.state().borrow().clone()))),
        "cancel" => {
            engine.cancel(with.as_u64().unwrap_or_default());
            Ok(Value::Null)
        }
        _ => {
            let request: Request = serde_json::from_value(with).map_err(unreadable)?;
            let result = if action == "forecast" {
                engine.forecast(request).await
            } else {
                engine.call(request).await
            };
            let reply = result.map_err(|error| json!(error))?;
            serde_json::from_str(reply.get()).map_err(unreadable)
        }
    }
}

/// Exchange `n` goes to `/n`. The first one has a large body for a search that takes long.
fn fill(projects: &Path, count: u32) -> Result<String, StoreError> {
    let mut project = Project::create(projects, "Sample")?;
    let bodies = project.bodies();
    let mut all = Vec::new();
    for number in 0..count {
        let mut request = bodies.message_writer(None);
        request.push(
            format!("GET /{number} HTTP/1.1\r\nHost: app.example\r\nX-N: {number}\r\n\r\n")
                .as_bytes(),
        )?;
        if number == 0 {
            request.push(&vec![b'a'; 30_000_000])?;
        }
        let mut response = bodies.message_writer(None);
        response.push(b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\n\r\nhello")?;
        all.push(NewExchange {
            started: Timestamp::from_millis(1_780_000_000_000_i64.saturating_add(number.into())),
            duration: Some(Duration::from_millis(u64::from(number))),
            context: Context {
                scheme: Some("https".to_owned()),
                host: Some("app.example".to_owned()),
                port: Some(443),
                source: Some("browser".to_owned()),
                ..Context::default()
            },
            connection: None,
            request: request.finish(true)?,
            response: Some(response.finish(true)?),
        });
    }
    project.add_exchanges(&all, &Actor::User)?;
    drop(all);
    let id = project.id().to_string();
    project.close()?;
    Ok(id)
}
