//! Every command against its contract, and what the contract does not cover.

use std::{sync::Arc, time::Duration};

use data_encoding::BASE64;
use rawbyte_commands::{
    Action, Call, Caller, Command, Context, Definition, Effect, Executor, Limits, OnAsk, Outcome,
    Parts, Policy, Preview, Response,
    approval::{Answer, Choice},
    contract::{Case, Fixture, verify},
};
use rawbyte_core::{
    Actor, AgentMode, CommandError, ErrorCode, PermissionClass, Risk, Timestamp,
    id::{ApprovalId, ExchangeId, ProjectId, RunId},
};
use rawbyte_keychain::{EntryName, Keychain as _, MemoryKeychain};
use rawbyte_secrets::{AccessLog, AccessReason, Label, Secret};
use rawbyte_store::{NewExchange, Project};
use serde_json::{Value, json};
use tokio::{runtime::Handle, task::block_in_place};

mod capture;
mod data;
mod decoder;
mod import;
mod inspect;
mod replay;
mod server;

use super::{Place, catalog, catalog_of, prelude::NoInput};
use crate::{
    controls::Controls,
    engine::{Engine, Folders},
    isolated::Isolated,
    log::Log,
    policy::KnownSecrets,
    record::{ActivityFiles, OpenProject},
    testing::Folder,
};

const RAW: &[u8] = b"GET /imported HTTP/1.1\r\nHost: app.example\r\n\r\n";
const PASSWORD: &str = "a-password-that-only-the-target-knows";

/// An engine in a temporary folder, with one project that holds two exchanges.
pub(crate) struct World {
    pub(crate) engine: Arc<Engine>,
    pub(crate) project: ProjectId,
    pub(crate) exchange: ExchangeId,
    keychain: Arc<MemoryKeychain>,
    /// The authorities that no server may use, for each start of the capture.
    excepted: Arc<std::sync::Mutex<Vec<[u8; 32]>>>,
    // The last field: the folder goes after everything that holds a file in it.
    _folder: Folder,
}

impl Drop for World {
    /// Closes every file, because a command of the test can hold the engine for longer than this.
    fn drop(&mut self) {
        let engine = &self.engine;
        engine.shared.approvals.close_all();
        wait(async {
            engine.isolated.close().await;
            // A test may have closed them already.
            if let Some(open) = engine.current() {
                let _ = open.storage.close().await;
            }
            let _ = engine.installation.storage.close().await;
        });
    }
}

struct Quiet;

impl AccessLog for Quiet {
    fn record(&self, _: &Label, _: AccessReason) {}
}

fn add(project: &mut Project, request: &[u8], response: &[u8]) -> ExchangeId {
    let mut sent = project.bodies().message_writer(None);
    sent.push(request).unwrap();
    let mut received = project.bodies().message_writer(None);
    received.push(response).unwrap();
    let exchange = NewExchange {
        started: Timestamp::now(),
        duration: Some(Duration::from_millis(12)),
        context: rawbyte_store::Context {
            scheme: Some("https".into()),
            host: Some("app.example".into()),
            port: Some(443),
            ..Default::default()
        },
        connection: None,
        request: sent.finish(true).unwrap(),
        response: Some(received.finish(true).unwrap()),
    };
    project.add_exchange(&exchange, &Actor::User).unwrap()
}

impl World {
    pub(crate) async fn new() -> Self {
        let folder = Folder::new();
        let folders = Folders {
            data: folder.path().join("data"),
            projects: folder.path().join("projects"),
        };
        for path in [
            &folders.heads(),
            &folders.settings(),
            &folders.allowed(),
            &folders.captures(),
            &folders.installation(),
            &folders.projects,
        ] {
            std::fs::create_dir_all(path).unwrap();
        }
        let secrets = Arc::new(KnownSecrets::default());
        secrets.set_connection(&"5".repeat(64));
        let log = Arc::new(Log::new(&folders.data, secrets));
        let (parent, heads, own) = (folders.installation(), folders.heads(), Arc::clone(&log));
        let installation = tokio::task::spawn_blocking(move || {
            OpenProject::open(
                move || Project::create(&parent, "Installation"),
                &heads,
                &own,
            )
            .unwrap()
        })
        .await
        .unwrap();
        let controls = Arc::new(Controls::start(&folders.data).unwrap());
        let keychain = Arc::new(MemoryKeychain::new());
        for name in ["authority-key", "openai"] {
            let secret = Secret::new(Label::new("test", "value").unwrap(), b"x".to_vec());
            keychain
                .set(&EntryName::new(name).unwrap(), &secret, &Quiet)
                .unwrap();
        }
        let isolated = Isolated::open(
            &folders.runs(),
            &crate::testing::programs(),
            Arc::clone(&log),
        )
        .await;
        let excepted = Arc::default();
        let engine = Engine::new(
            folders.clone(),
            controls,
            Arc::new(installation),
            log,
            Arc::<MemoryKeychain>::clone(&keychain),
            isolated,
            Box::new(capture::NoAuthorities(Arc::clone(&excepted))),
        );
        engine.shared.set_attended(true);
        let engine = Arc::new(engine);

        let mut project = Project::create(&folders.projects, "First").unwrap();
        let id = project.id();
        let exchange = add(
            &mut project,
            b"POST /login?next=%2F HTTP/1.1\r\nHost: app.example\r\nContent-Length: 4\r\n\r\nuser",
            format!("HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\n\r\n{PASSWORD}").as_bytes(),
        );
        add(
            &mut project,
            b"GET / HTTP/1.1\r\nHost: app.example\r\n\r\n",
            b"HTTP/1.1 404 Not Found\r\n\r\n",
        );
        project.close().unwrap();
        engine.open_project(id, &Actor::User).await.unwrap();
        Self {
            engine,
            project: id,
            exchange,
            keychain,
            excepted,
            _folder: folder,
        }
    }

    pub(crate) fn executor(&self) -> Executor {
        Executor::new(Parts {
            registry: catalog(&self.engine).unwrap().registry,
            shared: self.engine.shared.clone(),
            policy: Arc::new(crate::policy::EnginePolicy(Arc::clone(
                &self.engine.controls,
            ))),
            redactor: Arc::new({
                let secrets = KnownSecrets::default();
                secrets.set_connection(&"5".repeat(64));
                secrets
            }),
            sink: Arc::new(ActivityFiles {
                installation: Arc::clone(&self.engine.installation),
                open: Arc::clone(&self.engine.open),
                log: Arc::clone(&self.engine.log),
            }),
            limits: Limits::default(),
        })
    }

    pub(crate) fn person(&self) -> Caller {
        Caller::new(Actor::User, self.project)
    }

    fn library(&self) -> Caller {
        Caller::new(Actor::User, self.engine.installation.id())
    }
}

/// Runs a command, and answers yes when the person has to confirm it.
pub(crate) async fn call(
    executor: &Executor,
    caller: Caller,
    command: &str,
    input: Value,
) -> Result<Value, CommandError> {
    let (project, approvals) = (caller.project(), &executor.shared().approvals);
    let mut changes = executor.shared().events.subscribe();
    let result = executor.call(Call::new(caller, command, input.to_string()));
    let confirming = async {
        loop {
            for request in approvals.open(project) {
                if request.actor.is_person() {
                    let Ok(asked) = approvals.question(request.id, Choice::Once) else {
                        continue;
                    };
                    let answer = Answer::new(Choice::Once).to(asked.fingerprint);
                    let _ = approvals.answer(&Actor::User, request.id, answer);
                }
            }
            let _ = changes.recv().await;
        }
    };
    let response = tokio::select! {
        response = result => response,
        () = confirming => unreachable!(),
    };
    match response? {
        Response::Done(reply) => Ok(serde_json::to_value(&*reply).unwrap()),
        Response::Waiting(id) => panic!("a question was returned: {id}"),
    }
}

fn wait<T>(future: impl Future<Output = T>) -> T {
    block_in_place(|| Handle::current().block_on(future))
}

/// Everything that a command could change.
fn state_of(engine: &Arc<Engine>) -> Value {
    let list = |deleted| {
        let mut projects: Vec<_> = engine
            .list(deleted)
            .unwrap()
            .into_iter()
            .map(|found| found.info.unwrap())
            .map(|info| json!([info.name, info.archived.is_some()]))
            .collect();
        projects.sort_by_key(Value::to_string);
        projects
    };
    let open = engine.current();
    let marks = open.as_ref().map(|open| {
        wait(open.storage.read(|reader| {
            let all = rawbyte_query::parse("", rawbyte_query::Area::Traffic).unwrap();
            let page = reader.search(&all, &rawbyte_store::SearchOptions::default())?;
            page.exchanges
                .iter()
                .map(|exchange| {
                    let pins = reader.evidence(exchange.id)?;
                    let notes: Vec<_> = pins.into_iter().map(|pin| pin.note).collect();
                    Ok(json!([exchange.color, reader.labels(exchange.id)?, notes]))
                })
                .collect::<Result<Vec<_>, rawbyte_store::StoreError>>()
        }))
        .unwrap()
    });
    let chains = open.as_ref().map(|open| {
        let found = wait(open.storage.read(rawbyte_store::Reader::chains)).unwrap();
        let known = found
            .into_iter()
            .map(|chain| json!([chain.id, chain.name, chain.latest.version]));
        known.collect::<Vec<_>>()
    });
    let settings = open
        .as_ref()
        .map(|open| serde_json::to_value(engine.settings.load(open.id()).unwrap()).unwrap());
    json!({
        "rules": open.as_ref().map(|open| engine.shared.rules.list(open.id()).len()),
        "questions": open.as_ref().map(|open| engine.shared.approvals.open(open.id()).len()),
        "stopped": engine.controls.is_stopped(),
        "quit": engine.quit.is_cancelled(),
        "open": open.map(|open| open.name()),
        "projects": list(false),
        "secrets": engine.keychain.names().unwrap().len(),
        "deleted": list(true),
        "marks": marks,
        "chains": chains,
        "to_import": engine.current().map(|open| open.to_import.lock().unwrap().len()),
        "settings": settings,
        "capture": engine.current().map(|open| capture::state_of(engine, open.id())),
    })
}

/// Lets an agent ask for something, so that there is a question and a running job.
struct Asking;

impl Policy for Asking {
    fn mode(&self, _: &Caller) -> AgentMode {
        AgentMode::Ask
    }

    fn may_use(&self, _: &Caller, _: &Definition) -> bool {
        true
    }

    fn in_scope(&self, _: ProjectId, _: &str) -> bool {
        true
    }

    fn place(&self, target: &str) -> Option<rawbyte_commands::rule::Place> {
        Controls::place(target)
    }

    fn reach(&self, _: &str) -> Option<String> {
        None
    }
}

/// An agent's action, on the project or on a target.
struct Ask(Effect);

impl Command for Ask {
    type Input = NoInput;
    type Work = ();
    type Output = crate::commands::tests::Nothing;

    fn definition(&self) -> Definition {
        let (class, risk) = if self.0.sends() {
            (PermissionClass::Send, Risk::Low)
        } else {
            (PermissionClass::Write, Risk::Passive)
        };
        Definition::new("test.ask", "Ask.", class, risk)
            .cannot_undo("Test.")
            .tool("test_ask")
    }

    async fn prepare(&self, _: &NoInput, _: &Caller) -> Result<(Action, ()), CommandError> {
        let action = Action::new(self.0, Preview::new("Do something."));
        Ok((
            if self.0.sends() {
                action.target("https://app.example/a").requests(1)
            } else {
                action
            },
            (),
        ))
    }

    async fn run(&self, (): (), _: Context) -> Result<Outcome<Nothing>, CommandError> {
        Ok(Outcome::new(Nothing {}, "Done."))
    }
}

#[derive(serde::Serialize, schemars::JsonSchema)]
struct Nothing {}

/// Starts an agent's action that waits for a person. The returned executor keeps it alive.
pub(crate) fn ask(
    engine: &Arc<Engine>,
    project: ProjectId,
    effect: Effect,
) -> (Executor, RunId, ApprovalId) {
    let mut registry = rawbyte_commands::Registry::new();
    registry.register(Ask(effect)).unwrap();
    let executor = Executor::new(Parts {
        registry,
        shared: engine.shared.clone(),
        policy: Arc::new(Asking),
        redactor: Arc::new({
            let secrets = KnownSecrets::default();
            secrets.set_connection(&"5".repeat(64));
            secrets
        }),
        sink: Arc::new(ActivityFiles {
            installation: Arc::clone(&engine.installation),
            open: Arc::clone(&engine.open),
            log: Arc::clone(&engine.log),
        }),
        limits: Limits::default(),
    });
    let agent = Caller::new(Actor::Agent { run: RunId::new() }, project);
    let job = executor.start(Call::new(agent, "test.ask", "{}")).unwrap();
    let approval = loop {
        if let Some(request) = engine.shared.approvals.open(project).pop() {
            break request.id;
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    (executor, job.id(), approval)
}

/// Waits for a question in a project.
async fn question_in(engine: &Engine, project: ProjectId) -> ApprovalId {
    let asked = async {
        loop {
            if let Some(request) = engine.shared.approvals.open(project).pop() {
                return request.id;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(10), asked)
        .await
        .expect("nothing was asked")
}

/// A rule for the built-in agent that outlasts its run.
fn allow_for_an_hour(engine: &Engine, project: ProjectId) -> ApprovalId {
    let rule = ApprovalId::new();
    let kept = json!({
        "id": rule, "holder": { "kind": "agent" }, "command": "http.send",
        "places": ["https://app.example:443"], "variant": null, "identity": null,
        "max_risk": "low", "most_requests": 1, "limit": 10, "used": 0,
        "created": Timestamp::now(),
        "until": Timestamp::now().saturating_add(Duration::from_hours(1)),
    });
    let kept = vec![serde_json::from_value(kept).unwrap()];
    assert_eq!(engine.shared.rules.restore(project, kept), 1);
    rule
}

#[tokio::test(flavor = "multi_thread")]
async fn what_a_person_allowed_is_kept_until_they_end_it() {
    let world = World::new().await;
    let (engine, executor) = (&world.engine, world.executor());
    let relay = tokio::spawn(Arc::clone(engine).relay());
    let id = json!({ "id": world.project });
    let reopen = || async {
        for command in ["project.close", "project.open"] {
            call(&executor, world.library(), command, id.clone())
                .await
                .unwrap();
        }
        engine.shared.rules.list(world.project)
    };
    let rule = allow_for_an_hour(engine, world.project);
    assert_eq!(reopen().await[0].id, rule);

    let file = engine
        .folders
        .allowed()
        .join(format!("{}.json", world.project));
    assert!(file.exists());
    let end = json!({ "rule": rule });
    call(&executor, world.person(), "rule.end_allowed", end)
        .await
        .unwrap();
    // It is gone from the disk too, so a crash cannot bring it back.
    for _ in 0..500 {
        if !file.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(!file.exists());
    assert_eq!(reopen().await, []);

    // The rule was ended, but the new list cannot be written: the old one must not come back.
    std::fs::write(&file, "old").unwrap();
    let blocked = file.with_extension("json.new");
    std::fs::create_dir(&blocked).unwrap();
    allow_for_an_hour(engine, world.project);
    call(&executor, world.library(), "project.close", id.clone())
        .await
        .unwrap();
    assert!(!file.exists());
    std::fs::remove_dir(&blocked).unwrap();
    call(&executor, world.library(), "project.open", id.clone())
        .await
        .unwrap();

    for damaged in ["{", "[1]", r#"[{"id":"apr_x"}]"#] {
        call(&executor, world.library(), "project.close", id.clone())
            .await
            .unwrap();
        std::fs::write(&file, damaged).unwrap();
        call(&executor, world.library(), "project.open", id.clone())
            .await
            .unwrap();
        assert_eq!(engine.shared.rules.list(world.project), []);
    }
    relay.abort();
}

/// Each of the three answers has words of its own, and the answer counts for those words only.
#[tokio::test(flavor = "multi_thread")]
async fn a_question_offers_all_of_a_kind_for_a_run_and_until_a_date() {
    let world = World::new().await;
    let (engine, executor) = (&world.engine, world.executor());
    let use_it = |command: &'static str, input| call(&executor, world.person(), command, input);
    let hours = |hours| Timestamp::now().saturating_add(Duration::from_hours(hours));
    let choices = [
        json!("once"),
        json!("this_run"),
        json!({ "project_until": hours(24) }),
    ];
    for (choice, rules) in choices.iter().zip([0, 1, 1]) {
        let (_asking, _, id) = block_in_place(|| ask(engine, world.project, Effect::SendRead));
        let read =
            |choice: &Value| use_it("approval.question", json!({ "id": id, "choice": choice }));
        let question = read(choice).await.unwrap()["data"].take();
        assert_eq!(question["rule"].is_string(), rules == 1);
        let given = &question["fingerprint"];
        for other in choices.iter().filter(|other| *other != choice) {
            let words = read(other).await.unwrap()["data"].take();
            assert_ne!(words["rule"], question["rule"]);
            let swapped = json!({ "id": id, "choice": other, "fingerprint": given });
            let error = use_it("approval.answer", swapped).await.unwrap_err();
            assert_eq!(error.code, ErrorCode::Conflict);
        }
        let too_late = json!({ "project_until": hours(24 * 31) });
        let error = read(&too_late).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput);

        let before = engine.shared.rules.list(world.project).len();
        let answer = json!({ "id": id, "choice": choice, "fingerprint": given });
        use_it("approval.answer", answer).await.unwrap();
        for _ in 0..500 {
            if engine.shared.rules.list(world.project).len() == before + rules {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let now = engine.shared.rules.list(world.project).len();
        assert_eq!(now, before + rules, "{choice}");
    }
    let ended = use_it("rule.end_all_allowed", json!({})).await.unwrap();
    assert_eq!(ended["data"]["ended"], 2);
    assert_eq!(engine.shared.rules.list(world.project), []);
}

/// A yes that nothing has used yet must not let anything through after a stop.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_takes_back_an_unused_yes() {
    let world = World::new().await;
    let (engine, person) = (&world.engine, world.executor());
    for is_stopped in [false, true] {
        let effect = Effect::ChangeLocal;
        let (agents, _, other) = block_in_place(|| ask(engine, ProjectId::new(), effect));
        engine.shared.approvals.close(other);
        let agent = Caller::new(Actor::Agent { run: RunId::new() }, world.project);
        let mut action = Call::new(agent, "test.ask", "{}");
        action.on_ask = OnAsk::Return;
        let Response::Waiting(id) = agents.call(action.clone()).await.unwrap() else {
            panic!("nothing was asked");
        };
        let asked = engine.shared.approvals.question(id, Choice::Once).unwrap();
        let yes = Answer::new(Choice::Once).to(asked.fingerprint);
        engine
            .shared
            .approvals
            .answer(&Actor::User, id, yes)
            .unwrap();
        if is_stopped {
            call(&person, world.library(), "traffic.stop", json!({}))
                .await
                .unwrap();
        }
        action.approval = Some(id);
        let result = agents.call(action).await;
        if is_stopped {
            assert_eq!(result.unwrap_err().code, ErrorCode::ApprovalInvalid);
        } else {
            assert!(matches!(result, Ok(Response::Done(_))), "{result:?}");
        }
    }
}

/// The only way to an answer is closed to everybody but the person.
#[tokio::test(flavor = "multi_thread")]
async fn nobody_else_can_answer_or_read_a_question() {
    let world = World::new().await;
    let (engine, executor) = (&world.engine, world.executor());
    let (_asking, _, id) = block_in_place(|| ask(engine, world.project, Effect::ChangeLocal));
    let asked = engine.shared.approvals.question(id, Choice::Once).unwrap();
    let fingerprint = data_encoding::HEXLOWER.encode(&asked.fingerprint.to_bytes());
    let answer = json!({ "id": id, "choice": "once", "fingerprint": fingerprint });
    for actor in [
        Actor::Agent { run: RunId::new() },
        Actor::Script { name: "x".into() },
        Actor::Pack { name: "x".into() },
        Actor::McpClient {
            client: rawbyte_core::id::ClientId::new(),
        },
    ] {
        let caller = Caller::new(actor.clone(), world.project);
        for (command, input) in [
            ("approval.question", json!({ "id": id, "choice": "once" })),
            ("approval.answer", answer.clone()),
            ("rule.end_all_allowed", json!({})),
        ] {
            let error = call(&executor, caller.clone(), command, input).await;
            assert_eq!(error.unwrap_err().code, ErrorCode::UnknownCommand);
        }
        let given = Answer::new(Choice::Once).to(asked.fingerprint);
        engine
            .shared
            .approvals
            .answer(&actor, id, given)
            .unwrap_err();
    }
    assert_eq!(engine.shared.approvals.open(world.project).len(), 1);
    // A question of another project is out of reach from this one.
    let (_asking, _, hidden) =
        block_in_place(|| ask(engine, ProjectId::new(), Effect::ChangeLocal));
    for command in ["approval.question", "approval.answer"] {
        let input = if command == "approval.answer" {
            json!({ "id": hidden, "choice": "deny" })
        } else {
            json!({ "id": hidden, "choice": "once" })
        };
        let error = call(&executor, world.person(), command, input).await;
        assert_eq!(error.unwrap_err().code, ErrorCode::ApprovalInvalid);
    }
    call(&executor, world.person(), "approval.answer", answer)
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn every_command_keeps_its_contract() {
    let places: [fn(Place) -> bool; 2] = [
        |place| place == Place::Installation,
        |place| place != Place::Installation,
    ];
    for is_here in places {
        let result = verify(|| wait(fixture(is_here))).await;
        if let Err(violations) = result {
            let list: Vec<_> = violations.iter().map(ToString::to_string).collect();
            panic!("{}", list.join("\n"));
        }
    }
}

#[expect(clippy::too_many_lines, reason = "one line per command")]
async fn fixture(is_here: fn(Place) -> bool) -> Fixture {
    let world = Arc::new(World::new().await);
    let engine = Arc::clone(&world.engine);
    let (first, exchange) = (world.project, world.exchange);
    let make = |name: &str| {
        let project = Project::create(&engine.folders.projects, name).unwrap();
        let id = project.id();
        project.close().unwrap();
        id
    };
    let (other, archived, deleted) = (make("Other"), make("Archived"), make("Deleted"));
    for (id, step) in [
        (archived, crate::engine::Step::Archive),
        (deleted, crate::engine::Step::Delete),
    ] {
        engine.move_project(id, step).await.unwrap();
    }
    let author = Actor::User;
    let pin = engine
        .current()
        .unwrap()
        .storage
        .write(move |project, _| project.pin_evidence(exchange, "old pin", &author))
        .await
        .unwrap();

    let author = Actor::User;
    let chain = engine
        .current()
        .unwrap()
        .storage
        .write(move |project, _| project.save_chain(None, None, "Old", "[]", 0, &author))
        .await
        .unwrap()
        .0;

    let server = Arc::new(server::Server::start().await);
    replay::allow(&world, &["127.0.0.1"]);
    let old = replay::Old::make(&world, &server).await;
    let draft = replay::draft(&server, "GET /new HTTP/1.1\r\n\r\n");

    let held = if is_here(Place::Project) {
        Some(Arc::new(std::sync::Mutex::new(
            capture::Held::new(&world).await,
        )))
    } else {
        None
    };
    let (run, item) = held.as_ref().map_or_else(Default::default, |held| {
        let held = held.lock().unwrap();
        (json!(held.view.run), json!(held.item))
    });
    let one = json!({ "run": run, "item": item });
    let some = json!({ "run": run, "items": [item] });
    let new = |text: &str| json!({ "run": run, "item": item, "content": { "text": text } });
    let observe = {
        let world = Arc::clone(&world);
        move || {
            let _ = &held;
            let (world, server) = (Arc::clone(&world), Arc::clone(&server));
            block_in_place(move || {
                let mut state = state_of(&world.engine);
                state["replay"] = replay::state(&world);
                state["received"] = json!(server.received());
                state
            })
        }
    };
    let case = |command, input| Case::new(command, input, observe.clone());
    let (asking, job, question) = ask(&engine, first, Effect::ChangeLocal);
    let soon = {
        let observe = observe.clone();
        move || {
            // Keeps the agent's action alive, and gives a stopped one time to end.
            let _ = &asking;
            std::thread::sleep(Duration::from_millis(100));
            observe()
        }
    };
    let rule = allow_for_an_hour(&engine, first);
    let asked = engine.shared.approvals.question(question, Choice::Once);
    let fingerprint = data_encoding::HEXLOWER.encode(&asked.unwrap().fingerprint.to_bytes());
    let first_only = json!({ "id": first });
    let content = json!({ "text": "aGVsbG8=" });
    let about_projects = vec![
        case("engine.quit", json!({})),
        case("project.list", json!({})),
        case("project.create", json!({ "name": "New" })),
        case("project.open", json!({ "id": other })).after("project.close", first_only.clone()),
        case("project.close", first_only.clone()),
        case("project.rename", json!({ "id": first, "name": "Renamed" })),
        case("project.duplicate", json!({ "id": first, "name": "Copy" })),
        case("project.archive", json!({ "id": other })),
        case("project.unarchive", json!({ "id": archived })),
        case("project.delete", json!({ "id": other })),
        case("project.restore", json!({ "id": deleted })),
        case(
            "project.delete_forever",
            json!({ "id": deleted, "name": "Deleted" }),
        ),
        case("data.find", json!({})),
        case("data.remove", json!({ "kinds": ["secrets", "projects"] })),
    ];
    let about_one = vec![
        case("engine.status", json!({})),
        case("sandbox.status", json!({})),
        case(
            "import.add",
            json!({ "offset": 0, "content": BASE64.encode(RAW) }),
        ),
        case("import.run", json!({ "size": RAW.len(), "format": "raw" })).after(
            "import.add",
            json!({ "offset": 0, "content": BASE64.encode(RAW) }),
        ),
        case("traffic.stop", json!({})),
        case("traffic.resume", json!({})).after("traffic.stop", json!({})),
        case("project.status", json!({})),
        case("scope.show", json!({})),
        case("scope.set", json!({ "include": ["app.example"] })),
        case(
            "scope.set_limits",
            json!({ "per_second": 1, "at_once": 1, "connections": 1 }),
        ),
        case("scope.explain", json!({ "url": "https://app.example/" })),
        case(
            "traffic.search",
            json!({
                "query": "path~login",
                "sort": { "field": "host" },
                "skip": 0,
                "count": true,
            }),
        ),
        case("traffic.messages", json!({ "id": exchange })),
        case("traffic.details", json!({ "id": exchange })),
        case(
            "traffic.headers",
            json!({
                "exchanges": [exchange],
                "columns": [{ "side": "request", "name": "host" }],
            }),
        ),
        case(
            "traffic.find",
            json!({ "id": exchange, "side": "request", "pattern": "login" }),
        ),
        case(
            "traffic.get",
            json!({ "id": exchange, "body": { "side": "response" } }),
        ),
        case(
            "traffic.annotate",
            json!({
                "exchanges": [exchange], "add_tags": ["auth"], "add_notes": ["look"],
                "color": "red"
            }),
        ),
        case(
            "evidence.pin",
            json!({ "exchange": exchange, "note": "new" }),
        ),
        case("evidence.unpin", json!({ "evidence": pin })),
        case("capture.status", json!({})),
        case("capture.start", json!({})).after("capture.stop", json!({})),
        case("capture.stop", json!({})),
        case(
            "capture.set",
            json!({ "pass_through": ["bank.example"], "records_outside": false }),
        ),
        case("capture.authority", json!({})),
        case("capture.replace_authority", json!({})),
        case(
            "intercept.set",
            json!({ "switches": { "requests": true, "responses": true, "messages": false, "outside": false } }),
        ),
        case("intercept.list", json!({})),
        case("intercept.get", one),
        case("intercept.forward", some.clone()),
        case("intercept.drop", some),
        case(
            "intercept.edit",
            new("GET /new HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"),
        ),
        case("intercept.answer", new("HTTP/1.1 204 No Content\r\n\r\n")),
        case(
            "intercept.propose",
            json!({
                "run": run, "item": item, "purpose": "edit",
                "content": { "text": "GET /new HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n" },
            }),
        ),
        case("activity.search", json!({})),
        case("approval.list", json!({})),
        Case::new(
            "approval.answer",
            json!({ "id": question, "choice": "once", "fingerprint": fingerprint }),
            soon.clone(),
        ),
        case(
            "approval.question",
            json!({ "id": question, "choice": "this_run" }),
        ),
        case("approval.wait", json!({ "approval": question })),
        case("rule.list_allowed", json!({})),
        case("rule.end_allowed", json!({ "rule": rule })),
        case("rule.end_all_allowed", json!({})),
        case("job.list", json!({})),
        Case::new("job.cancel", json!({ "id": job }), soon),
        case("history.undo", json!({})).after(
            "traffic.annotate",
            json!({ "exchanges": [exchange], "color": "blue" }),
        ),
        case("history.redo", json!({}))
            .after(
                "traffic.annotate",
                json!({ "exchanges": [exchange], "color": "blue" }),
            )
            .after("history.undo", json!({})),
        case("query.check", json!({ "text": "status:200" })),
        case("query.complete", json!({ "text": "sta", "cursor": 3 })),
        case("transform.list", json!({})),
        case(
            "transform.run",
            json!({ "input": content, "steps": [{ "transform": "base64_decode" }] }),
        ),
        case("transform.hold", json!({ "at": 0, "piece": content })),
        case(
            "transform.read",
            json!({ "run": 1, "step": 0, "offset": 0, "length": 2 }),
        )
        .after(
            "transform.run",
            json!({ "input": content, "steps": [{ "transform": "hex_encode" }] }),
        ),
        case("transform.suggest", json!({ "input": content })),
        case("chain.list", json!({})),
        case("chain.versions", json!({ "id": chain })),
        case("chain.get", json!({ "id": chain, "version": 1 })),
        case(
            "chain.save",
            json!({ "name": "New", "steps": [{ "transform": "url", "params": {}, "on": true }] }),
        ),
        case("replay.list", json!({})),
        case(
            "replay.tab_create",
            json!({ "origin": { "kind": "exchange", "id": exchange }, "group": old.group }),
        ),
        case(
            "replay.tab_change",
            json!({ "id": old.tab, "name": "Named" }),
        ),
        case(
            "replay.tab_move",
            json!({ "id": old.tab, "group": old.group, "before": null }),
        ),
        case("replay.tab_close", json!({ "id": old.tab })),
        case("replay.tab_reopen", json!({ "id": old.closed })),
        case("replay.tab_activate", json!({ "id": old.tab })),
        case(
            "replay.group_create",
            json!({ "name": "Second", "color": "red" }),
        ),
        case(
            "replay.group_change",
            json!({ "id": old.group, "name": "Other" }),
        ),
        case("replay.group_remove", json!({ "id": old.group })),
        case("replay.draft_get", json!({ "id": old.tab })),
        case(
            "replay.draft_save",
            json!({ "tab": old.tab, "draft": draft, "base": null, "after": old.revision }),
        ),
        case("replay.check", json!({ "draft": draft })),
        case("replay.variables", json!({})),
        case("replay.versions", json!({ "tab": old.tab })),
        case("replay.version_get", json!({ "id": old.version })),
        case(
            "replay.version_name",
            json!({ "id": old.version, "name": "Named" }),
        ),
        case(
            "replay.branch_name",
            json!({ "id": old.branch, "name": "Named" }),
        ),
        case(
            "replay.send",
            json!({ "tab": old.tab, "draft": draft, "parent": old.version }),
        ),
        case(
            "replay.group_check",
            json!({ "tabs": [old.tab], "order": "sequence" }),
        ),
        case(
            "replay.group_send",
            json!({ "tabs": [old.tab], "order": "sequence" }),
        ),
    ];
    // The installation is where a call without a project runs.
    let (project, cases) = if is_here(Place::Installation) {
        // Data is only removed when no other work runs.
        engine.shared.approvals.close_all();
        (engine.installation.id(), about_projects)
    } else {
        (first, about_one)
    };
    Fixture {
        registry: catalog_of(&engine, is_here).unwrap().registry,
        shared: engine.shared.clone(),
        project,
        cases,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_scope_is_enforced_saved_and_never_taken_from_the_project() {
    let world = World::new().await;
    let (engine, executor) = (&world.engine, world.executor());
    let project = world.project;
    assert!(!engine.controls.in_scope(project, "https://app.example/"));

    let scope =
        json!({ "include": ["*.app.example", "app.example"], "exclude": ["pay.app.example"] });
    call(&executor, world.person(), "scope.set", scope)
        .await
        .unwrap();
    assert!(engine.controls.in_scope(project, "https://app.example/x"));
    assert!(
        !engine
            .controls
            .in_scope(project, "https://pay.app.example/")
    );
    assert!(!engine.controls.in_scope(project, "not a url"));
    assert!(
        !engine
            .controls
            .in_scope(ProjectId::new(), "https://app.example/")
    );

    let wrong = json!({ "include": ["app.example", "a b"] });
    let error = call(&executor, world.person(), "scope.set", wrong)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert!(engine.controls.in_scope(project, "https://app.example/"));

    let id = json!({ "id": project });
    call(&executor, world.library(), "project.close", id.clone())
        .await
        .unwrap();
    assert!(!engine.controls.in_scope(project, "https://app.example/"));
    call(&executor, world.library(), "project.open", id.clone())
        .await
        .unwrap();
    assert!(engine.controls.in_scope(project, "https://app.example/"));

    // The same project folder on a computer where nobody confirmed anything.
    call(&executor, world.library(), "project.close", id.clone())
        .await
        .unwrap();
    engine.settings.remove(project).unwrap();
    call(&executor, world.library(), "project.open", id.clone())
        .await
        .unwrap();
    assert!(!engine.controls.in_scope(project, "https://app.example/"));

    // A damaged file never means the scope from before.
    call(&executor, world.library(), "project.close", id.clone())
        .await
        .unwrap();
    let file = engine.folders.settings().join(format!("{project}.json"));
    std::fs::write(file, "{").unwrap();
    let reply = call(&executor, world.library(), "project.open", id)
        .await
        .unwrap();
    assert!(
        reply["warnings"][0]
            .as_str()
            .unwrap()
            .contains("nothing is in scope")
    );
    assert!(!engine.controls.in_scope(project, "https://app.example/"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_scope_that_cannot_be_saved_is_not_used() {
    let world = World::new().await;
    let executor = world.executor();
    // A folder in place of the file makes every write fail.
    let settings = world.engine.folders.settings();
    std::fs::create_dir(settings.join(format!("{}.json", world.project))).unwrap();
    let scope = json!({ "include": ["app.example"] });
    let error = call(&executor, world.person(), "scope.set", scope)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Internal);
    assert!(
        !world
            .engine
            .controls
            .in_scope(world.project, "https://app.example/")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn stop_works_without_a_record_and_only_a_person_resumes() {
    let world = World::new().await;
    let executor = world.executor();
    let scope = json!({ "include": ["127.0.0.1"] });
    call(&executor, world.person(), "scope.set", scope)
        .await
        .unwrap();
    // The record cannot be written any more, as with a full disk.
    world.engine.installation.storage.close().await.unwrap();
    let reply = call(&executor, world.library(), "traffic.stop", json!({}))
        .await
        .unwrap();
    assert!(!reply["warnings"].as_array().unwrap().is_empty());
    assert!(world.engine.controls.is_stopped());
    let connected = world
        .engine
        .controls
        .try_connect("http://127.0.0.1:9/")
        .await;
    assert!(matches!(connected, Err(rawbyte_gate::GateError::Stopped)));

    let error = call(&executor, world.library(), "traffic.resume", json!({}))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Internal, "resuming needs a record");
    assert!(world.engine.controls.is_stopped());
    let agent = Actor::Agent { run: RunId::new() };
    assert!(world.engine.controls.resume(&agent, 1).is_err());
    call(&executor, world.person(), "traffic.resume", json!({}))
        .await
        .unwrap();
    assert!(!world.engine.controls.is_stopped());
}

#[tokio::test(flavor = "multi_thread")]
async fn callers_other_than_the_person_get_nothing() {
    let world = World::new().await;
    let executor = world.executor();
    for actor in [
        Actor::Agent { run: RunId::new() },
        Actor::Script { name: "x".into() },
        Actor::McpClient {
            client: rawbyte_core::id::ClientId::new(),
        },
    ] {
        let caller = Caller::new(actor, world.project);
        assert_eq!(executor.commands(&caller).count(), 0);
        for command in ["engine.status", "traffic.search", "approval.answer"] {
            let error = call(&executor, caller.clone(), command, json!({}))
                .await
                .unwrap_err();
            assert_eq!(error.code, ErrorCode::UnknownCommand);
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_shortened_or_changed_record_is_noticed() {
    let world = World::new().await;
    let (engine, executor) = (&world.engine, world.executor());
    let copy = |from: &std::path::Path, to: &std::path::Path| {
        std::fs::create_dir_all(to).unwrap();
        let mut folders = vec![(from.to_owned(), to.to_owned())];
        while let Some((from, to)) = folders.pop() {
            for entry in std::fs::read_dir(from).unwrap() {
                let entry = entry.unwrap();
                let target = to.join(entry.file_name());
                if entry.file_type().unwrap().is_dir() {
                    std::fs::create_dir_all(&target).unwrap();
                    folders.push((entry.path(), target));
                } else {
                    std::fs::copy(entry.path(), target).unwrap();
                }
            }
        }
    };
    let id = json!({ "id": world.project });
    let status = || call(&executor, world.person(), "project.status", json!({}));
    let settled = || async {
        loop {
            let record = status().await.unwrap()["data"]["record"].clone();
            if record["state"] != "checking" {
                return record;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    assert_eq!(settled().await["state"], "intact");
    call(&executor, world.library(), "project.close", id.clone())
        .await
        .unwrap();
    let (folder, _) = engine.find(world.project, false).unwrap();
    let old = engine.folders.data.join("old");
    copy(&folder, &old);

    call(&executor, world.library(), "project.open", id.clone())
        .await
        .unwrap();
    assert_eq!(settled().await["state"], "intact", "a real chain verifies");
    call(&executor, world.library(), "project.close", id.clone())
        .await
        .unwrap();

    // Someone puts the older copy back, which removes the last entries.
    std::fs::remove_dir_all(&folder).unwrap();
    copy(&old, &folder);
    call(&executor, world.library(), "project.open", id.clone())
        .await
        .unwrap();
    assert_eq!(settled().await["state"], "altered");

    // The record goes on, and the notice stays.
    call(&executor, world.library(), "project.close", id.clone())
        .await
        .unwrap();
    call(&executor, world.library(), "project.open", id)
        .await
        .unwrap();
    assert_eq!(settled().await["state"], "altered");
}

#[tokio::test(flavor = "multi_thread")]
async fn undo_never_overwrites_a_later_change() {
    let world = World::new().await;
    let executor = world.executor();
    let mark = |change: Value| {
        let mut input = json!({ "exchanges": [world.exchange] });
        input
            .as_object_mut()
            .unwrap()
            .extend(change.as_object().unwrap().clone());
        call(&executor, world.person(), "traffic.annotate", input)
    };
    let first = mark(json!({ "add_tags": ["one"] })).await.unwrap();
    mark(json!({ "add_tags": ["two"] })).await.unwrap();
    let undo = json!({ "action": first["action"] });
    let error = call(&executor, world.person(), "history.undo", undo)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    call(&executor, world.person(), "history.undo", json!({}))
        .await
        .unwrap();
    let row = call(
        &executor,
        world.person(),
        "traffic.get",
        json!({ "id": world.exchange }),
    )
    .await
    .unwrap();
    assert_eq!(row["data"]["row"]["tags"], json!(["one"]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_mark_changes_no_exchange() {
    let world = World::new().await;
    let executor = world.executor();
    // The first tag is stored, the second one is too long.
    let input = json!({
        "exchanges": [world.exchange], "add_tags": ["a", "z".repeat(2_000_000)]
    });
    let error = call(&executor, world.person(), "traffic.annotate", input)
        .await
        .unwrap_err();
    assert!(matches!(error.code, ErrorCode::TooLarge), "{error:?}");
    let missing = json!({ "exchanges": [world.exchange, ExchangeId::new()], "add_tags": ["a"] });
    assert!(
        call(&executor, world.person(), "traffic.annotate", missing)
            .await
            .is_err()
    );
    let row = call(
        &executor,
        world.person(),
        "traffic.get",
        json!({ "id": world.exchange }),
    )
    .await
    .unwrap();
    assert_eq!(row["data"]["row"]["tags"], json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn bodies_are_read_in_parts() {
    let world = World::new().await;
    let executor = world.executor();
    let part = |offset: u64, length: u64, decoded: bool| {
        let body = json!({
            "side": "response", "offset": offset, "length": length, "decoded": decoded
        });
        call(
            &executor,
            world.person(),
            "traffic.get",
            json!({ "id": world.exchange, "body": body }),
        )
    };
    for decoded in [false, true] {
        let mut seen = String::new();
        loop {
            let offset = u64::try_from(seen.len()).unwrap();
            let reply = part(offset, 7, decoded).await.unwrap();
            let body = &reply["data"]["body"];
            seen.push_str(
                body["content"]["untrusted_content"]["text"]
                    .as_str()
                    .unwrap(),
            );
            if body["more"] == false {
                break;
            }
        }
        assert_eq!(seen, PASSWORD);
    }
    let far = part(u64::MAX, 7, false).await.unwrap();
    assert_eq!(far["data"]["body"]["length"], 0);
    assert_eq!(
        part(u64::MAX, 7, true).await.unwrap_err().code,
        ErrorCode::TooLarge
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_activity_is_read_back_page_by_page() {
    let world = World::new().await;
    let executor = world.executor();
    for _ in 0..7 {
        call(&executor, world.person(), "project.status", json!({}))
            .await
            .unwrap();
    }
    let scope = json!({ "include": ["app.example"] });
    call(&executor, world.person(), "scope.set", scope)
        .await
        .unwrap();
    let mut seen = Vec::new();
    let mut before = Value::Null;
    loop {
        let input = json!({ "command": "project", "before": before, "limit": 3 });
        let page = call(&executor, world.person(), "activity.search", input)
            .await
            .unwrap();
        for entry in page["data"]["entries"].as_array().unwrap() {
            assert_eq!(entry["command"], "project.status");
            seen.push(entry["sequence"].as_u64().unwrap());
        }
        before = page["data"]["before"].clone();
        if before.is_null() {
            break;
        }
    }
    assert_eq!(seen, [7, 6, 5, 4, 3, 2, 1]);
    let input = json!({ "command": "scope.set", "text": "RULES" });
    let page = call(&executor, world.person(), "activity.search", input)
        .await
        .unwrap();
    assert_eq!(page["data"]["entries"].as_array().unwrap().len(), 2);

    let wider = json!({ "include": ["b.example"] }).to_string();
    let job = executor
        .start(Call::new(world.person(), "scope.set", wider))
        .unwrap();
    let approvals = &world.engine.shared.approvals;
    let id = question_in(&world.engine, world.project).await;
    let no = Answer::new(Choice::Deny).message("Later.");
    approvals.answer(&Actor::User, id, no).unwrap();
    job.result().await.unwrap_err();
    let page = call(
        &executor,
        world.person(),
        "activity.search",
        json!({ "asked": true }),
    )
    .await
    .unwrap();
    let entries = page["data"]["entries"].as_array().unwrap();
    let shown: Vec<_> = entries
        .iter()
        .map(|entry| (entry["command"].as_str().unwrap(), &entry["answered"]))
        .collect();
    assert_eq!(
        shown,
        [
            ("scope.set", &json!("declined")),
            ("scope.set", &json!("allowed_once"))
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unusable_project_is_listed_and_a_twin_is_refused() {
    let world = World::new().await;
    let (engine, executor) = (&world.engine, world.executor());
    let folder = engine.folders.projects.join("broken");
    std::fs::create_dir(&folder).unwrap();
    let mut other = Project::create(&engine.folders.projects, "Other").unwrap();
    let id = other.id();
    let (twin, original) = (
        engine.folders.projects.join("twin"),
        other.folder().to_owned(),
    );
    other.rename("Twin").unwrap();
    other.close().unwrap();
    std::fs::create_dir(&twin).unwrap();
    for entry in std::fs::read_dir(&original).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_file() {
            std::fs::copy(entry.path(), twin.join(entry.file_name())).unwrap();
            std::fs::copy(entry.path(), folder.join(entry.file_name())).unwrap();
        }
    }
    let manifest = std::fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.extension().is_some_and(|end| end == "json"))
        .unwrap();
    let mut json: Value = serde_json::from_slice(&std::fs::read(&manifest).unwrap()).unwrap();
    json["format"] = json!(999);
    std::fs::write(manifest, json.to_string()).unwrap();
    let list = call(&executor, world.library(), "project.list", json!({}))
        .await
        .unwrap();
    let unusable = &list["data"]["unusable"][0];
    assert_eq!(unusable["folder"], "broken");
    assert!(unusable["next"].is_string(), "{unusable}");
    let archive = call(
        &executor,
        world.library(),
        "project.archive",
        json!({ "id": id }),
    )
    .await;
    assert_eq!(archive.unwrap_err().code, ErrorCode::Conflict);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_project_that_disappears_while_open_does_not_block_the_engine() {
    let world = World::new().await;
    let (engine, executor) = (&world.engine, world.executor());
    let folder = engine.find(world.project, false).unwrap().0;
    // Windows keeps open files, other systems remove them.
    let _ = std::fs::remove_dir_all(&folder);
    let get = json!({ "id": world.exchange, "body": { "side": "response" } });
    let _ = call(&executor, world.person(), "traffic.get", get).await;
    let id = json!({ "id": world.project });
    let _ = call(&executor, world.library(), "project.close", id).await;
    assert!(engine.current().is_none());
    let create = json!({ "name": "Next" });
    call(&executor, world.library(), "project.create", create)
        .await
        .unwrap();
}
