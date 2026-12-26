//! The proxy of a project, with a server, a browser and a keychain that belong to the test.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use rawbyte_client::Trust;
use rawbyte_commands::{Call, Caller, approval::Choice};
use rawbyte_core::{
    Actor, ErrorCode,
    id::{ProjectId, RunId},
};
use rawbyte_gate::{Limits, Scope};
use rawbyte_keychain::{EntryName, Keychain as _, KeychainError};
use rawbyte_lab_support::{
    Mode, Options, client,
    listen::{self, Stream},
};
use rawbyte_proxy::{Switches, WhenOff};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    time::{sleep, timeout},
};
use tokio_util::sync::{CancellationToken, DropGuard};

use super::{World, call, question_in};
use crate::{
    capture::{CaptureSettings, Trusted, View},
    engine::Engine,
};

const SOON: Duration = Duration::from_secs(20);

const REQUESTS: Switches = Switches {
    requests: true,
    responses: false,
    messages: false,
    outside: false,
};

/// Trusts no server, and notes which authority the engine wants to leave out.
pub(super) struct NoAuthorities(pub(super) Arc<Mutex<Vec<[u8; 32]>>>);

impl Trusted for NoAuthorities {
    fn authorities(&self, except: [u8; 32]) -> Trust {
        self.0.lock().unwrap().push(except);
        Trust::only([]).unwrap()
    }
}

/// What a command could change about the capture.
pub(super) fn state_of(engine: &Engine, project: ProjectId) -> Value {
    let view = engine.capture.view(project);
    let running = view.map(|view| {
        let items: Vec<_> = view.intercept.waiting();
        let items: Vec<_> = items.iter().map(|waiting| waiting.item).collect();
        json!([view.run, format!("{:?}", view.intercept.switches()), items])
    });
    json!({
        "running": running,
        "settings": engine.capture_settings.load(project).unwrap(),
        "key": authority_file(engine),
    })
}

/// The public certificate on the disk, which changes with the authority.
fn authority_file(engine: &Engine) -> Vec<String> {
    let folder = engine.folders.leftovers().authority;
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut all: Vec<_> = entries
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_file() && !path.ends_with("authority.lock"))
        .filter_map(|path| std::fs::read(path).ok())
        .map(|bytes| blake3::hash(&bytes).to_string())
        .collect();
    all.sort();
    all
}

/// A server that answers every request with `ok`.
struct Site {
    port: u16,
    requests: Arc<AtomicUsize>,
    _stop: DropGuard,
}

impl Site {
    async fn new() -> Self {
        let bound = listen::bind(&Options::new(Mode::Vulnerable)).await.unwrap();
        let port = bound.address.port();
        let stop = CancellationToken::new();
        let requests = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&requests);
        tokio::spawn(bound.serve(stop.clone(), move |mut stream| {
            let counter = Arc::clone(&counter);
            async move {
                while !head(&mut stream).await.is_empty() {
                    counter.fetch_add(1, Ordering::SeqCst);
                    let answer = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok";
                    if stream.write_all(answer).await.is_err() || stream.flush().await.is_err() {
                        return;
                    }
                }
            }
        }));
        Self {
            port,
            requests,
            _stop: stop.drop_guard(),
        }
    }

    fn requests(&self) -> usize {
        self.requests.load(Ordering::SeqCst)
    }
}

/// Reads up to an empty line. Empty at the end of the connection.
async fn head(stream: &mut (impl AsyncReadExt + Unpin)) -> String {
    let mut bytes = Vec::new();
    while !bytes.ends_with(b"\r\n\r\n") {
        match stream.read_u8().await {
            Ok(byte) => bytes.push(byte),
            Err(_) => return String::new(),
        }
    }
    String::from_utf8(bytes).unwrap()
}

/// Allows this machine and nothing else.
fn allow_here(world: &World) {
    let scope = Scope::new(vec!["127.0.0.1".parse().unwrap()], Vec::new(), None);
    world
        .engine
        .controls
        .apply(&Actor::User, world.project, scope, Limits::default())
        .unwrap();
}

/// Removes the unusable key that the world starts with.
pub(super) fn without_key(world: &World) {
    world
        .keychain
        .remove(&EntryName::new("authority-key").unwrap())
        .unwrap();
}

async fn browse(view: &View, site: &Site, path: &str) -> Box<dyn Stream> {
    let mut stream = client::connect(view.address).await.unwrap();
    let port = site.port;
    let request =
        format!("GET http://127.0.0.1:{port}{path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    Box::new(stream)
}

/// A running capture in which one request waits.
pub(super) struct Held {
    pub(super) view: View,
    pub(super) item: u64,
    site: Site,
    browser: Box<dyn Stream>,
}

impl Held {
    pub(super) async fn new(world: &World) -> Self {
        without_key(world);
        allow_here(world);
        let started = world.engine.start_capture(world.project, None).await;
        let view = started.unwrap().view;
        view.intercept.set(REQUESTS, WhenOff::Forward);
        let site = Site::new().await;
        let browser = browse(&view, &site, "/old").await;
        let item = item(&view).await;
        Self {
            view,
            item,
            site,
            browser,
        }
    }

    async fn answer(&mut self) -> String {
        timeout(SOON, head(&mut self.browser)).await.unwrap()
    }
}

/// Waits until something waits.
async fn item(view: &View) -> u64 {
    let found = async {
        loop {
            if let Some(waiting) = view.intercept.waiting().first() {
                return waiting.item;
            }
            sleep(Duration::from_millis(5)).await;
        }
    };
    timeout(SOON, found).await.expect("nothing waits")
}

async fn run(
    world: &World,
    command: &str,
    input: Value,
) -> Result<Value, rawbyte_core::CommandError> {
    call(&world.executor(), world.person(), command, input)
        .await
        .map(|mut reply| reply["data"].take())
}

/// The outcome of the exchange that the proxy recorded last.
async fn details(world: &World) -> Value {
    let found = run(world, "traffic.search", json!({ "query": "path~old" }))
        .await
        .unwrap();
    let id = found["rows"][0]["id"].clone();
    assert!(id.is_string(), "{found}");
    run(world, "traffic.details", json!({ "id": id }))
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_locked_keychain_is_never_taken_for_the_first_use() {
    let world = World::new().await;
    without_key(&world);
    let engine = &world.engine;
    world.keychain.fail_with(Some(KeychainError::Locked));
    let error = run(&world, "capture.start", json!({})).await.unwrap_err();
    assert!(error.next.is_some(), "{error:?}");
    run(&world, "capture.authority", json!({}))
        .await
        .unwrap_err();
    assert!(authority_file(engine).is_empty());
    assert!(engine.capture.view(world.project).is_none());

    world.keychain.fail_with(None);
    let none = run(&world, "capture.authority", json!({})).await.unwrap();
    assert_eq!(none["authority"], Value::Null, "looking creates nothing");
    assert!(authority_file(engine).is_empty());

    run(&world, "capture.start", json!({})).await.unwrap();
    let shown = run(&world, "capture.authority", json!({})).await.unwrap();
    let first = shown["authority"]["fingerprint"].clone();
    assert_eq!(first.as_str().unwrap().len(), 95);
    let text = shown.to_string();
    assert!(
        text.contains("BEGIN CERTIFICATE") && !text.contains("PRIVATE"),
        "{text}"
    );

    // Locked again, and nothing in memory: the authority from before stays.
    engine.end_authority().await;
    world.keychain.fail_with(Some(KeychainError::Locked));
    run(&world, "capture.start", json!({})).await.unwrap_err();
    world.keychain.fail_with(None);
    run(&world, "capture.start", json!({})).await.unwrap();
    let shown = run(&world, "capture.authority", json!({})).await.unwrap();
    assert_eq!(shown["authority"]["fingerprint"], first);
}

#[tokio::test(flavor = "multi_thread")]
async fn closing_the_project_ends_the_proxy_and_finishes_every_record() {
    let world = World::new().await;
    let mut held = Held::new(&world).await;
    let address = held.view.address;
    let id = json!({ "id": world.project });
    let executor = world.executor();
    call(&executor, world.library(), "project.close", id.clone())
        .await
        .unwrap();
    assert!(world.engine.capture.view(world.project).is_none());
    assert!(
        client::connect(address).await.is_err(),
        "the port is closed"
    );
    assert!(!held.answer().await.contains("200"));
    assert_eq!(held.site.requests(), 0);
    call(&executor, world.library(), "project.open", id)
        .await
        .unwrap();
    assert!(
        world.engine.capture.view(world.project).is_none(),
        "it never starts by itself"
    );
    let details = details(&world).await;
    assert_eq!(details["outcome"], "interrupted", "{details}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_stop_switch_ends_the_proxy_and_a_stopped_engine_starts_none() {
    let world = World::new().await;
    let mut held = Held::new(&world).await;
    run(&world, "traffic.stop", json!({})).await.unwrap();
    assert!(world.engine.capture.view(world.project).is_none());
    assert!(!held.answer().await.contains("200"));
    let error = run(&world, "capture.start", json!({})).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    run(&world, "traffic.resume", json!({})).await.unwrap();
    assert!(world.engine.capture.view(world.project).is_none());
    run(&world, "capture.start", json!({})).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_settings_stay_and_a_damaged_file_never_starts_a_capture() {
    let world = World::new().await;
    without_key(&world);
    allow_here(&world);
    let set = json!({ "pass_through": ["*.bank.example"], "records_outside": false });
    run(&world, "capture.set", set.clone()).await.unwrap();
    let started = run(&world, "capture.start", json!({})).await.unwrap();
    let address = started["proxy"]["address"].clone();
    assert!(address.as_str().unwrap().starts_with("127.0.0.1:"));
    run(&world, "capture.start", json!({})).await.unwrap_err();
    run(&world, "capture.stop", json!({})).await.unwrap();
    let again = run(&world, "capture.start", json!({})).await.unwrap();
    assert_eq!(
        again["proxy"]["address"], address,
        "the same port as before"
    );
    assert_eq!(again["settings"]["pass_through"], set["pass_through"]);

    let wrong = json!({ "pass_through": ["a b"], "records_outside": true });
    let error = run(&world, "capture.set", wrong).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);

    run(&world, "capture.stop", json!({})).await.unwrap();
    let file = world
        .engine
        .folders
        .captures()
        .join(format!("{}.json", world.project));
    std::fs::write(&file, "{").unwrap();
    let shown = run(&world, "capture.status", json!({})).await.unwrap();
    assert_eq!(shown["settings"], Value::Null);
    // Otherwise a host that must stay private would be read.
    run(&world, "capture.start", json!({})).await.unwrap_err();
    run(&world, "capture.set", set).await.unwrap();
    run(&world, "capture.start", json!({})).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_used_port_is_named_when_a_person_chose_it_and_replaced_otherwise() {
    let world = World::new().await;
    without_key(&world);
    let other = Site::new().await;
    let error = run(&world, "capture.start", json!({ "port": other.port }))
        .await
        .unwrap_err();
    assert!(error.reason.contains(&other.port.to_string()), "{error:?}");
    let settings = CaptureSettings {
        port: other.port,
        ..CaptureSettings::default()
    };
    world
        .engine
        .capture_settings
        .save(world.project, &settings)
        .unwrap();
    let executor = world.executor();
    let reply = call(&executor, world.person(), "capture.start", json!({}))
        .await
        .unwrap();
    assert_eq!(reply["warnings"].as_array().unwrap().len(), 1, "{reply}");
}

/// Someone who has its key could otherwise deceive the engine as well as the browser.
#[tokio::test(flavor = "multi_thread")]
async fn no_server_is_trusted_because_of_our_own_authority() {
    let world = World::new().await;
    without_key(&world);
    run(&world, "capture.start", json!({})).await.unwrap();
    let authority = world.engine.authority(false).await.unwrap().unwrap();
    let excepted = world.excepted.lock().unwrap().clone();
    assert_eq!(excepted, [*authority.fingerprint().as_bytes()]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_that_cannot_be_stored_is_not_sent() {
    let world = World::new().await;
    without_key(&world);
    allow_here(&world);
    let started = world.engine.start_capture(world.project, None).await;
    let view = started.unwrap().view;
    let site = Site::new().await;
    // Nothing can be written any more, as with a disk that was removed.
    world
        .engine
        .current()
        .unwrap()
        .storage
        .close()
        .await
        .unwrap();
    let mut browser = browse(&view, &site, "/old").await;
    let answer = timeout(SOON, head(&mut browser)).await.unwrap();
    assert!(!answer.contains("200"), "{answer}");
    assert_eq!(site.requests(), 0);
    assert!(!view.troubles().is_empty(), "the person is told");
}

#[tokio::test(flavor = "multi_thread")]
async fn removing_all_data_ends_the_proxy_and_removes_its_files() {
    let world = World::new().await;
    let _held = Held::new(&world).await;
    let executor = world.executor();
    let remove = |kinds| {
        let input = json!({ "kinds": kinds });
        call(&executor, world.library(), "data.remove", input)
    };
    remove(json!(["authority"])).await.unwrap();
    // It would go on with a key that the person believes to be gone.
    assert!(world.engine.capture.view(world.project).is_none());
    assert!(world.engine.authority(false).await.unwrap().is_none());
    assert!(authority_file(&world.engine).is_empty());

    run(&world, "capture.start", json!({})).await.unwrap();
    let kinds = json!(["authority", "projects", "settings"]);
    remove(kinds).await.unwrap();
    assert!(world.engine.capture.view(world.project).is_none());
    let left = std::fs::read_dir(world.engine.folders.captures());
    assert_eq!(left.map_or(0, Iterator::count), 0);
    assert_eq!(
        world.keychain.names().unwrap().len(),
        1,
        "only the other one"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_person_changes_answers_and_drops_what_waits() {
    let world = World::new().await;
    let mut held = Held::new(&world).await;
    let (run_id, item) = (held.view.run, held.item);
    let list = run(&world, "intercept.list", json!({})).await.unwrap();
    assert_eq!(
        list["items"][0]["traffic"]["untrusted_content"]["path"],
        "/old"
    );
    assert!(list["items"][0]["exchange"].is_string());
    let one = json!({ "run": run_id, "item": item });
    let shown = run(&world, "intercept.get", one).await.unwrap();
    assert_eq!(shown["is_editable"], true);
    let text = shown["content"]["untrusted_content"]["text"]
        .as_str()
        .unwrap();
    let edited = text.replace("/old", "/old/edited");

    // The numbers of another run mean something else.
    let other = json!({ "run": RunId::new(), "item": item, "content": { "text": edited } });
    let error = run(&world, "intercept.edit", other).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    assert_eq!(held.site.requests(), 0);

    let edit = json!({ "run": run_id, "item": item, "content": { "text": edited } });
    run(&world, "intercept.edit", edit.clone()).await.unwrap();
    assert!(held.answer().await.contains("200"));
    let error = run(&world, "intercept.edit", edit).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound, "it no longer waits");

    let mut browser = browse(&held.view, &held.site, "/old/2").await;
    let answer = json!({
        "run": run_id, "item": self::item(&held.view).await,
        "content": { "text": "HTTP/1.1 418 Mine\r\nContent-Length: 0\r\n\r\n" },
    });
    run(&world, "intercept.answer", answer).await.unwrap();
    assert!(
        timeout(SOON, head(&mut browser))
            .await
            .unwrap()
            .contains("418 Mine")
    );

    let mut browser = browse(&held.view, &held.site, "/old/3").await;
    let drop = json!({ "run": run_id, "items": [self::item(&held.view).await, 9999] });
    let dropped = run(&world, "intercept.drop", drop).await.unwrap();
    assert_eq!(dropped, json!({ "decided": 1, "gone": 1 }));
    assert!(
        !timeout(SOON, head(&mut browser))
            .await
            .unwrap()
            .contains("200")
    );
    assert_eq!(held.site.requests(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn switching_off_asks_what_happens_to_waiting_items() {
    let world = World::new().await;
    let mut held = Held::new(&world).await;
    let off = json!({ "requests": false, "responses": false, "messages": false, "outside": false });
    let input = json!({ "switches": off });
    let error = run(&world, "intercept.set", input).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(held.view.intercept.waiting().len(), 1);
    let input = json!({ "switches": off, "when_off": "forward", "skip_hosts": ["static.example"] });
    run(&world, "intercept.set", input).await.unwrap();
    assert!(held.answer().await.contains("200"));
    let status = run(&world, "capture.status", json!({})).await.unwrap();
    assert_eq!(status["proxy"]["skip_hosts"], json!(["static.example"]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tool_changes_browser_traffic_only_after_the_person_confirmed_that_change() {
    let world = World::new().await;
    let mut held = Held::new(&world).await;
    let engine = &world.engine;
    let tools = capture_tools(&world);
    let agent = Caller::new(Actor::Agent { run: RunId::new() }, world.project);
    let new = "GET /old/tool HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n";
    let input = json!({
        "run": held.view.run, "item": held.item, "purpose": "edit", "content": { "text": new },
    });
    // The commands of the person do not exist for it.
    for command in [
        "intercept.edit",
        "intercept.answer",
        "intercept.forward",
        "intercept.drop",
        "intercept.set",
        "intercept.list",
        "capture.start",
        "capture.stop",
        "capture.set",
        "capture.authority",
    ] {
        let error = tools
            .call(Call::new(agent.clone(), command, "{}"))
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::UnknownCommand, "{command}");
    }

    let approvals = &engine.shared.approvals;
    let propose = |path: &str| {
        let input = input.to_string().replace("/old/tool", path);
        Call::new(agent.clone(), "intercept.propose", input)
    };
    let job = tools.start(propose("/old/tool")).unwrap();
    let id = tokio::select! {
        id = question_in(engine, world.project) => id,
        result = job.result() => panic!("{:?}", result.map(|_| ())),
    };
    let shown = approvals.question(id, Choice::Once).unwrap();
    let text = format!("{:?}", shown.question.changes);
    assert!(
        text.contains("/old/tool") && text.contains("/old HTTP"),
        "{text}"
    );
    approvals.question(id, Choice::ThisRun).unwrap_err();
    let no = rawbyte_commands::approval::Answer::new(Choice::Deny);
    approvals.answer(&Actor::User, id, no).unwrap();
    job.result().await.unwrap_err();
    assert_eq!(held.view.intercept.waiting().len(), 1);
    assert_eq!(held.site.requests(), 0);

    let long = json!({
        "run": held.view.run, "item": held.item, "purpose": "edit",
        "content": { "text": format!("{new}{}", "x".repeat(9000)) },
    });
    let call = tools.call(Call::new(
        agent.clone(),
        "intercept.propose",
        long.to_string(),
    ));
    let error = tokio::time::timeout(Duration::from_secs(20), call)
        .await
        .expect("it is refused without a question")
        .unwrap_err();
    assert_eq!(
        error.code,
        ErrorCode::InvalidInput,
        "nobody could read all of it"
    );

    // What the person refused is not asked again, so this is another change.
    let job = tools.start(propose("/old/other")).unwrap();
    let id = tokio::select! {
        id = question_in(engine, world.project) => id,
        result = job.result() => panic!("{:?}", result.map(|_| ())),
    };
    let shown = approvals.question(id, Choice::Once).unwrap();
    let yes = rawbyte_commands::approval::Answer::new(Choice::Once).to(shown.fingerprint);
    approvals.answer(&Actor::User, id, yes).unwrap();
    job.result().await.unwrap();
    assert!(held.answer().await.contains("200"));
    assert_eq!(held.site.requests(), 1);
}

/// The commands with a policy under which an agent may ask.
fn capture_tools(world: &World) -> rawbyte_commands::Executor {
    rawbyte_commands::Executor::new(rawbyte_commands::Parts {
        registry: super::catalog(&world.engine).unwrap().registry,
        shared: world.engine.shared.clone(),
        policy: Arc::new(super::Asking),
        redactor: Arc::new({
            let secrets = crate::policy::KnownSecrets::default();
            secrets.set_connection(&"5".repeat(64));
            secrets
        }),
        sink: Arc::new(crate::record::ActivityFiles {
            installation: Arc::clone(&world.engine.installation),
            open: Arc::clone(&world.engine.open),
            log: Arc::clone(&world.engine.log),
        }),
        limits: rawbyte_commands::Limits::default(),
    })
}
