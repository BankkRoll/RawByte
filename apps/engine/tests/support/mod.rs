//! Starts the real engine and talks to it over the real channel.

use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use rawbyte_core::{CommandError, id::ProjectId};
use rawbyte_protocol::{
    PROTOCOL,
    client::{Engine, Launch, Request, State},
    credential::{Credential, Nonce, Side, Tag},
    frame::{self, FrameError, MAX_HANDSHAKE, MAX_MESSAGE},
    handshake::{Answer, ClientKind, Means, Opening, Proof, Refusal},
    message::{Call, ClientMessage, EngineMessage, Event},
    start::{MAX_START, Report, Start},
    transport::{ReadHalf, WriteHalf, connect},
};
use serde_json::{
    Value, json,
    value::{RawValue, to_raw_value},
};
use tokio::{
    process::{Child, Command},
    time::timeout,
};

pub(crate) const PROGRAM: &str = env!("CARGO_BIN_EXE_rawbyte-engine");
pub(crate) const SOON: Duration = Duration::from_secs(30);

/// Folders of one test, below the build folder.
pub(crate) struct Home(tempfile::TempDir);

impl Home {
    pub(crate) fn new() -> Self {
        Self(tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap())
    }

    pub(crate) fn data(&self) -> PathBuf {
        self.0.path().join("data")
    }

    pub(crate) fn projects(&self) -> PathBuf {
        self.0.path().join("projects")
    }

    pub(crate) fn launch(&self, linger: Duration) -> Launch {
        Launch {
            program: PROGRAM.into(),
            data: self.data(),
            projects: self.projects(),
            linger,
        }
    }
}

/// A started engine. It is killed when a test ends early.
pub(crate) struct Process {
    pub(crate) child: Child,
    pub(crate) address: String,
    pub(crate) credential: Credential,
}

/// Starts an engine and returns its report.
pub(crate) async fn start(home: &Home, linger: Duration) -> (Child, Report, Credential) {
    let credential = Credential::generate().unwrap();
    let start = Start {
        protocol: PROTOCOL,
        credential: credential.duplicate(),
        data: home.data(),
        projects: home.projects(),
        linger_ms: u64::try_from(linger.as_millis()).unwrap(),
    };
    let (child, report) = start_with(&start).await;
    (child, report.unwrap(), credential)
}

pub(crate) async fn start_with(start: &Start) -> (Child, Result<Report, FrameError>) {
    let mut child = Command::new(PROGRAM)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = child.stdout.take().unwrap();
    frame::send(&mut input, start, MAX_START).await.unwrap();
    let report = timeout(SOON, frame::receive(&mut output, MAX_START))
        .await
        .expect("no report");
    (child, report)
}

impl Process {
    pub(crate) async fn new(home: &Home) -> Self {
        Self::with_linger(home, Duration::from_secs(60)).await
    }

    pub(crate) async fn with_linger(home: &Home, linger: Duration) -> Self {
        let (child, report, credential) = start(home, linger).await;
        let Report::Ready { address } = report else {
            panic!("{report:?}");
        };
        Self {
            child,
            address,
            credential,
        }
    }

    pub(crate) async fn connect(&self) -> App {
        App::open(&self.address, Some(&self.credential))
            .await
            .unwrap()
    }

    pub(crate) async fn ends(&mut self) -> bool {
        timeout(SOON, self.child.wait())
            .await
            .expect("the engine did not end")
            .unwrap()
            .success()
    }
}

/// A connection of the app, one message at a time.
pub(crate) struct App {
    pub(crate) read: ReadHalf,
    pub(crate) write: WriteHalf,
    pub(crate) next: Credential,
    pub(crate) events: Vec<Event>,
    number: u64,
}

pub(crate) fn opening(client: ClientKind, means: Means) -> Opening {
    Opening {
        protocol: PROTOCOL,
        client,
        means,
        nonce: Nonce::generate().unwrap(),
    }
}

impl App {
    /// Connects with a credential, or as the known program without one.
    pub(crate) async fn open(
        address: &str,
        credential: Option<&Credential>,
    ) -> Result<Self, Refusal> {
        let (mut read, mut write) = connect(address).await.unwrap().split();
        let means = credential.map_or(Means::Program, |_| Means::Credential);
        let opening = opening(ClientKind::App, means);
        frame::send(&mut write, &opening, MAX_HANDSHAKE)
            .await
            .unwrap();
        let challenge = match receive_answer(&mut read).await {
            Answer::Challenge(challenge) => challenge,
            Answer::Refused(refused) => return Err(refused.reason),
            Answer::Welcome(_) => panic!("welcome without a proof"),
        };
        let tag =
            credential.map(|known| Tag::new(known, Side::Client, &opening.nonce, &challenge.nonce));
        frame::send(&mut write, &Proof { tag }, MAX_HANDSHAKE)
            .await
            .unwrap();
        match receive_answer(&mut read).await {
            Answer::Welcome(welcome) => Ok(Self {
                read,
                write,
                next: welcome.next,
                events: Vec::new(),
                number: 0,
            }),
            Answer::Refused(refused) => Err(refused.reason),
            Answer::Challenge(_) => panic!("two challenges"),
        }
    }

    pub(crate) fn message(
        &mut self,
        command: &str,
        project: Option<ProjectId>,
        input: &Value,
    ) -> Call {
        self.number = self.number.saturating_add(1);
        Call {
            id: self.number,
            command: command.to_owned(),
            input: to_raw_value(input).unwrap(),
            project,
            operation: None,
        }
    }

    pub(crate) async fn send(&mut self, message: &ClientMessage) {
        frame::send(&mut self.write, message, MAX_MESSAGE)
            .await
            .unwrap();
    }

    /// Waits for the next answer and keeps the events before it.
    pub(crate) async fn answer(&mut self) -> (u64, Result<Value, CommandError>) {
        loop {
            let message = timeout(SOON, frame::receive(&mut self.read, MAX_MESSAGE))
                .await
                .expect("no answer")
                .expect("the connection ended");
            match message {
                EngineMessage::Event(event) => self.events.push(event),
                EngineMessage::Reply(reply) => {
                    return (
                        reply.id,
                        Ok(serde_json::from_str(reply.result.get()).unwrap()),
                    );
                }
                EngineMessage::Failed(failed) => return (failed.id, Err(failed.error)),
            }
        }
    }

    pub(crate) async fn call(
        &mut self,
        command: &str,
        project: Option<ProjectId>,
        input: Value,
    ) -> Result<Value, CommandError> {
        let call = self.message(command, project, &input);
        let id = call.id;
        self.send(&ClientMessage::Call(call)).await;
        let (answered, result) = self.answer().await;
        assert_eq!(answered, id);
        result
    }

    /// Creates and opens a project.
    pub(crate) async fn project(&mut self, name: &str) -> ProjectId {
        let created = self
            .call("project.create", None, json!({ "name": name }))
            .await
            .unwrap();
        let id: ProjectId = serde_json::from_value(created["data"]["id"].clone()).unwrap();
        self.call("project.open", None, json!({ "id": id }))
            .await
            .unwrap();
        id
    }
}

pub(crate) async fn receive_answer(read: &mut ReadHalf) -> Answer {
    timeout(SOON, frame::receive(read, MAX_HANDSHAKE))
        .await
        .expect("no answer")
        .expect("the connection ended")
}

/// Waits until a condition holds.
pub(crate) async fn until(mut holds: impl FnMut() -> bool) {
    timeout(SOON, async {
        while !holds() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("it did not happen in time");
}

/// Ends a process at once, as a crash does.
pub(crate) fn kill(process: u32) {
    let (program, arguments) = if cfg!(windows) {
        ("taskkill", vec!["/F".to_owned(), "/PID".to_owned()])
    } else {
        ("kill", vec!["-9".to_owned()])
    };
    let status = std::process::Command::new(program)
        .args(arguments)
        .arg(process.to_string())
        .stdout(Stdio::null())
        .status()
        .unwrap();
    assert!(status.success());
}

pub(crate) fn read_address(data: &Path) -> Option<String> {
    std::fs::read_to_string(data.join("address")).ok()
}

/// Waits until the supervised engine can be used.
pub(crate) async fn ready(engine: &Engine) {
    let mut state = engine.state();
    timeout(SOON, state.wait_for(|state| *state == State::Ready))
        .await
        .unwrap()
        .unwrap();
}

/// Asks a supervised engine for its status.
pub(crate) async fn status_of(engine: &Engine) -> Result<Value, CommandError> {
    let reply = engine
        .call(Request {
            command: "engine.status".into(),
            input: RawValue::from_string("{}".into()).unwrap(),
            project: None,
            operation: None,
        })
        .await?;
    Ok(serde_json::from_str(reply.get()).unwrap())
}
