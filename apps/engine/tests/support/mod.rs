//! Starts the real engine and talks to it over the real channel.

use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, Instant},
};

use rawbyte_core::{
    CommandError, ErrorCode,
    id::{ApprovalId, ProjectId},
};
use rawbyte_protocol::{
    PROTOCOL,
    client::{Asked, Engine, Launch, Notice, Request, State},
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
    sync::mpsc,
    time::timeout,
};

pub(crate) const PROGRAM: &str = env!("CARGO_BIN_EXE_rawbyte-engine");
pub(crate) const SOON: Duration = Duration::from_secs(30);

/// Folders of one test. They must be gone afterwards, or the test fails.
pub(crate) struct Home(Option<tempfile::TempDir>);

impl Drop for Home {
    fn drop(&mut self) {
        let path = self.0.take().unwrap().keep();
        let start = Instant::now();
        // Windows deletes no file that a process still has open, and an engine takes a moment.
        while let Err(error) = std::fs::remove_dir_all(&path) {
            if error.kind() == ErrorKind::NotFound {
                break;
            }
            if start.elapsed() > SOON {
                assert!(
                    std::thread::panicking(),
                    "{} stays: {error}",
                    path.display()
                );
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Home {
    pub(crate) fn new() -> Self {
        Self(Some(tempfile::tempdir().unwrap()))
    }

    fn path(&self) -> &Path {
        self.0.as_ref().unwrap().path()
    }

    pub(crate) fn data(&self) -> PathBuf {
        self.path().join("data")
    }

    pub(crate) fn projects(&self) -> PathBuf {
        self.path().join("projects")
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
    start_as(Command::new(PROGRAM), home, linger).await
}

/// The same with another program.
pub(crate) async fn start_as(
    program: Command,
    home: &Home,
    linger: Duration,
) -> (Child, Report, Credential) {
    let credential = Credential::generate().unwrap();
    let start = Start {
        protocol: PROTOCOL,
        credential: credential.duplicate(),
        data: home.data(),
        projects: home.projects(),
        linger_ms: u64::try_from(linger.as_millis()).unwrap(),
    };
    let (child, report) = start_program(program, &start).await;
    (child, report.unwrap(), credential)
}

pub(crate) async fn start_with(start: &Start) -> (Child, Result<Report, FrameError>) {
    start_program(Command::new(PROGRAM), start).await
}

/// Starts a program that speaks like the engine.
pub(crate) async fn start_program(
    mut program: Command,
    start: &Start,
) -> (Child, Result<Report, FrameError>) {
    let mut child = program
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
        Self::with_program(Command::new(PROGRAM), home, linger).await
    }

    pub(crate) async fn with_program(program: Command, home: &Home, linger: Duration) -> Self {
        let (child, report, credential) = start_as(program, home, linger).await;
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
    /// Confirmations that calls wait for, as the call and the confirmation.
    pub(crate) asked: Vec<(u64, ApprovalId)>,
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
            answer => panic!("{answer:?} without a proof"),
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
                asked: Vec::new(),
                number: 0,
            }),
            Answer::Refused(refused) => Err(refused.reason),
            answer => panic!("{answer:?} after a proof"),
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

    async fn receive(&mut self) -> EngineMessage {
        timeout(SOON, frame::receive(&mut self.read, MAX_MESSAGE))
            .await
            .expect("no message")
            .expect("the connection ended")
    }

    /// Starts a call that waits for the person. Returns its number and the confirmation.
    pub(crate) async fn begin(
        &mut self,
        command: &str,
        project: Option<ProjectId>,
        input: Value,
    ) -> (u64, ApprovalId) {
        let call = self.message(command, project, &input);
        let id = call.id;
        self.send(&ClientMessage::Call(call)).await;
        (id, self.asked_by(id).await)
    }

    /// Waits until a call asks the person.
    pub(crate) async fn asked_by(&mut self, call: u64) -> ApprovalId {
        loop {
            let known = self.asked.iter().position(|(id, _)| *id == call);
            if let Some(position) = known {
                return self.asked.remove(position).1;
            }
            match self.receive().await {
                EngineMessage::Event(event) => self.events.push(event),
                EngineMessage::Asking(asking) => self.asked.push((asking.id, asking.approval)),
                other => panic!("{other:?} before a question"),
            }
        }
    }

    /// Reads a question as the interface shows it.
    pub(crate) async fn read(
        &mut self,
        project: Option<ProjectId>,
        approval: ApprovalId,
        choice: Value,
    ) -> Result<Value, CommandError> {
        let input = json!({ "id": approval, "choice": choice });
        let reply = self.call("approval.question", project, input).await?;
        Ok(reply["data"].clone())
    }

    /// Sends an answer without waiting for its result. Returns its number.
    pub(crate) async fn answer_with(&mut self, project: Option<ProjectId>, input: Value) -> u64 {
        let call = self.message("approval.answer", project, &input);
        let id = call.id;
        self.send(&ClientMessage::Call(call)).await;
        id
    }

    /// Refuses. Returns the number of the answer.
    pub(crate) async fn refuse(&mut self, project: Option<ProjectId>, approval: ApprovalId) -> u64 {
        let input = json!({ "id": approval, "choice": "deny" });
        self.answer_with(project, input).await
    }

    /// Allows an action one time, in the words that were shown. Returns the number of the answer.
    pub(crate) async fn allow(&mut self, project: Option<ProjectId>, approval: ApprovalId) -> u64 {
        let question = self.read(project, approval, json!("once")).await.unwrap();
        let input = json!({
            "id": approval, "choice": "once", "fingerprint": question["fingerprint"]
        });
        self.answer_with(project, input).await
    }

    /// Tries to read a question that must be over.
    pub(crate) async fn read_error(
        &mut self,
        project: Option<ProjectId>,
        approval: ApprovalId,
    ) -> ErrorCode {
        let question = self.read(project, approval, json!("once")).await;
        question.unwrap_err().code
    }

    /// Waits for the answers of these messages, in any order.
    pub(crate) async fn answers<const N: usize>(
        &mut self,
        ids: [u64; N],
    ) -> [Result<Value, CommandError>; N] {
        let mut found: [Option<Result<Value, CommandError>>; N] = [const { None }; N];
        while found.iter().any(Option::is_none) {
            let (id, result) = self.answer().await;
            let position = ids.iter().position(|wanted| *wanted == id).unwrap();
            found[position] = Some(result);
        }
        found.map(Option::unwrap)
    }

    /// Waits for the next answer and keeps the events before it.
    pub(crate) async fn answer(&mut self) -> (u64, Result<Value, CommandError>) {
        loop {
            let message = self.receive().await;
            match message {
                EngineMessage::Event(event) => self.events.push(event),
                EngineMessage::Asking(asking) => self.asked.push((asking.id, asking.approval)),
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

/// Runs the engine's program with options and returns its exit code.
pub(crate) async fn run(arguments: &[&str]) -> Option<i32> {
    let output = Command::new(PROGRAM)
        .args(arguments)
        .output()
        .await
        .unwrap();
    output.status.code()
}

/// Asks the engine of a home to end, as the installer does.
pub(crate) async fn quit(home: &Home) -> Option<i32> {
    run(&["--quit", home.data().to_str().unwrap()]).await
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
            ticket: None,
        })
        .await?;
    Ok(serde_json::from_str(reply.get()).unwrap())
}

/// Waits until the call with this ticket asks the person.
pub(crate) async fn question_of(
    notices: &mut mpsc::UnboundedReceiver<Notice>,
    wanted: u64,
) -> ApprovalId {
    timeout(SOON, async {
        loop {
            if let Notice::Asking(Asked { ticket, approval }) = notices.recv().await.unwrap() {
                assert_eq!(ticket, wanted);
                return approval;
            }
        }
    })
    .await
    .expect("no question")
}
