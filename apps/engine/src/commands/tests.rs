//! Every command against its contract, and what the contract does not cover.

use std::{sync::Arc, time::Duration};

use rawbyte_commands::{
    Call, Caller, Command, Context, Definition, Executor, Limits, Outcome, Parts, Policy, Response,
    contract::{Case, Fixture, verify},
};
use rawbyte_core::{
    Actor, AgentMode, CommandError, ErrorCode, PermissionClass, Risk, Timestamp,
    id::{ApprovalId, ExchangeId, ProjectId, RunId},
};
use rawbyte_store::{NewExchange, Project};
use serde_json::{Value, json};
use tokio::{runtime::Handle, task::block_in_place};

use super::{catalog, prelude::NoInput};
use crate::{
    controls::Controls,
    engine::{Engine, Folders},
    log::Log,
    policy::KnownSecrets,
    record::{ActivityFiles, OpenProject},
};

const PASSWORD: &str = "a-password-that-only-the-target-knows";

/// An engine in a temporary folder, with one project that holds two exchanges.
pub(crate) struct World {
    pub(crate) engine: Arc<Engine>,
    pub(crate) project: ProjectId,
    pub(crate) exchange: ExchangeId,
    _folder: tempfile::TempDir,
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
        request: sent.finish(true).unwrap(),
        response: Some(received.finish(true).unwrap()),
    };
    project.add_exchange(&exchange, &Actor::User).unwrap()
}

impl World {
    /// `accepts_any_project` lets the contract checks use a project identity of their own.
    pub(crate) async fn new(accepts_any_project: bool) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let folders = Folders {
            data: folder.path().join("data"),
            projects: folder.path().join("projects"),
        };
        for path in [
            &folders.heads(),
            &folders.settings(),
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
        let mut engine = Engine::new(folders.clone(), controls, Arc::new(installation), log);
        engine.accepts_any_project = accepts_any_project;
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

pub(crate) async fn call(
    executor: &Executor,
    caller: Caller,
    command: &str,
    input: Value,
) -> Result<Value, CommandError> {
    let call = Call::new(caller, command, input.to_string());
    match executor.call(call).await? {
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
    let settings = open
        .as_ref()
        .map(|open| serde_json::to_value(engine.settings.load(open.id()).unwrap()).unwrap());
    json!({
        "questions": open.as_ref().map(|open| engine.shared.approvals.open(open.id()).len()),
        "stopped": engine.controls.is_stopped(),
        "quit": engine.quit.is_cancelled(),
        "open": open.map(|open| open.name()),
        "projects": list(false),
        "deleted": list(true),
        "marks": marks,
        "settings": settings,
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
}

struct Ask;

impl Command for Ask {
    type Input = NoInput;
    type Work = ();
    type Output = crate::commands::tests::Nothing;

    fn definition(&self) -> Definition {
        Definition::new("test.ask", "Ask.", PermissionClass::Write, Risk::Passive)
            .cannot_undo("Test.")
    }

    async fn prepare(
        &self,
        _: &NoInput,
        _: &Caller,
    ) -> Result<(rawbyte_commands::Action, ()), CommandError> {
        Ok((
            rawbyte_commands::Action::new(
                rawbyte_commands::Effect::ChangeLocal,
                rawbyte_commands::Preview::new("Do something."),
            ),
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
fn ask(engine: &Arc<Engine>, project: ProjectId) -> (Executor, RunId, ApprovalId) {
    let mut registry = rawbyte_commands::Registry::new();
    registry.register(Ask).unwrap();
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

#[tokio::test(flavor = "multi_thread")]
async fn every_command_keeps_its_contract() {
    let result = verify(|| wait(fixture())).await;
    if let Err(violations) = result {
        let list: Vec<_> = violations.iter().map(ToString::to_string).collect();
        panic!("{}", list.join("\n"));
    }
}

#[expect(clippy::too_many_lines, reason = "one line per command")]
async fn fixture() -> Fixture {
    let world = Arc::new(World::new(true).await);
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

    let observe = {
        let world = Arc::clone(&world);
        move || {
            let world = Arc::clone(&world);
            block_in_place(move || state_of(&world.engine))
        }
    };
    let case = |command, input| Case::new(command, input, observe.clone());
    let (asking, job, question) = ask(&engine, first);
    let soon = {
        let observe = observe.clone();
        move || {
            // Keeps the agent's action alive, and gives a stopped one time to end.
            let _ = &asking;
            std::thread::sleep(Duration::from_millis(100));
            observe()
        }
    };
    let first_only = json!({ "id": first });
    let content = json!({ "text": "aGVsbG8=" });
    let cases = vec![
        case("engine.status", json!({})),
        case("engine.quit", json!({})),
        case("traffic.stop", json!({})),
        case("traffic.resume", json!({})).after("traffic.stop", json!({})),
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
        case("project.status", json!({})),
        case("scope.show", json!({})),
        case("scope.set", json!({ "include": ["app.example"] })),
        case(
            "scope.set_limits",
            json!({ "per_second": 1, "at_once": 1, "connections": 1 }),
        ),
        case("scope.explain", json!({ "url": "https://app.example/" })),
        case("traffic.search", json!({ "query": "path~login" })),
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
        case("activity.search", json!({})),
        case("approval.list", json!({})),
        Case::new(
            "approval.answer",
            json!({ "id": question, "choice": "once" }),
            soon.clone(),
        ),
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
        case("transform.suggest", json!({ "input": content })),
    ];
    Fixture {
        registry: catalog(&engine).unwrap().registry,
        shared: engine.shared.clone(),
        cases,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_scope_is_enforced_saved_and_never_taken_from_the_project() {
    let world = World::new(false).await;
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
    let world = World::new(false).await;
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
    let world = World::new(false).await;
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
    assert!(world.engine.controls.resume(&agent).is_err());
    call(&executor, world.person(), "traffic.resume", json!({}))
        .await
        .unwrap();
    assert!(!world.engine.controls.is_stopped());
}

#[tokio::test(flavor = "multi_thread")]
async fn callers_other_than_the_person_get_nothing() {
    let world = World::new(false).await;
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
    let world = World::new(false).await;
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
    let world = World::new(false).await;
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
    let world = World::new(false).await;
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
    let world = World::new(false).await;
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
    let world = World::new(false).await;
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
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unusable_project_is_listed_and_a_twin_is_refused() {
    let world = World::new(false).await;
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
    assert_eq!(list["data"]["unusable"][0]["folder"], "broken");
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
    let world = World::new(false).await;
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
