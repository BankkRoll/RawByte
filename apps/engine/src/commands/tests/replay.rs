//! Replay against a real server on this machine.

use std::time::Duration;

use data_encoding::BASE64;
use rawbyte_commands::{Call, Caller};
use rawbyte_core::{Actor, CommandError, ErrorCode, SentState, id::RunId};
use rawbyte_gate::{Limits, RequiredHeader, Scope};
use rawbyte_store::Side;
use serde_json::{Value, json};
use tokio::task::block_in_place;

use super::{World, call, server::Server, wait};

const FAST: Limits = Limits {
    per_second: 10_000,
    at_once: 100,
    connections: 100,
    total_per_second: None,
    total_at_once: None,
    budget: None,
};

fn scope(include: &[&str], exclude: &[&str]) -> Scope {
    let rules = |list: &[&str]| list.iter().map(|rule| rule.parse().unwrap()).collect();
    Scope::new(rules(include), rules(exclude), None)
}

fn enforce(world: &World, scope: Scope, limits: Limits) {
    world
        .engine
        .controls
        .apply(&Actor::User, world.project, scope, limits)
        .unwrap();
}

/// Allows some hosts from now on.
pub(super) fn allow(world: &World, include: &[&str]) {
    enforce(world, scope(include, &[]), FAST);
}

/// A draft that sends this text to the server.
pub(super) fn draft(server: &Server, message: &str) -> Value {
    json!({
        "message": { "encoding": "text", "text": message },
        "protocol": "http1",
        "target": { "scheme": "http", "host": "127.0.0.1", "port": server.port },
        "server_name": { "kind": "target" },
        "redirects": { "follow": false, "most": 5 },
        "reuses_connection": false,
        "fixes": { "line_ends": true, "head_end": true, "host": true, "content_length": true },
        "is_raw": false,
    })
}

/// Objects that exist before a case of the contract runs.
pub(super) struct Old {
    pub(super) tab: Value,
    pub(super) closed: Value,
    pub(super) group: Value,
    pub(super) version: Value,
    pub(super) branch: Value,
    /// Of the stored draft.
    pub(super) revision: Value,
}

impl Old {
    pub(super) async fn make(world: &World, server: &Server) -> Self {
        let tool = Tool::new(world);
        let group = tool.done("replay.group_create", json!({ "name": "First" }));
        let group = group.await["group"]["id"].take();
        let (closed, tab) = (tool.tab().await, tool.tab().await);
        tool.done("replay.tab_close", json!({ "id": closed })).await;
        let message = draft(server, "GET /old HTTP/1.1\r\n\r\n");
        let sent = tool.send(&tab, &message, &Value::Null).await.unwrap();
        let input = json!({ "tab": tab, "draft": message, "after": 1 });
        let saved = tool.done("replay.draft_save", input).await;
        Self {
            tab,
            closed,
            group,
            version: sent["version"]["id"].clone(),
            branch: sent["branch"]["id"].clone(),
            revision: saved["revision"].clone(),
        }
    }
}

/// Everything that the commands of Replay can change.
pub(super) fn state(world: &World) -> Value {
    let Some(open) = world.engine.current() else {
        return Value::Null;
    };
    wait(open.storage.read(|reader| {
        let list = reader.replay_list()?;
        let mut tabs = Vec::new();
        for tab in &list.tabs {
            let versions = reader.replay_versions(tab.id, 0, 100)?;
            let branches = reader.replay_branches(tab.id)?;
            let draft = reader.replay_draft(tab.id)?;
            tabs.push(format!("{tab:?} {versions:?} {branches:?} {draft:?}"));
        }
        Ok(json!([
            tabs,
            format!("{:?} {:?}", list.groups, list.active)
        ]))
    }))
    .unwrap()
}

/// Calls commands as the person in front of the app.
struct Tool<'a> {
    world: &'a World,
    executor: rawbyte_commands::Executor,
}

impl<'a> Tool<'a> {
    fn new(world: &'a World) -> Self {
        Self {
            world,
            executor: world.executor(),
        }
    }

    async fn run(&self, command: &str, input: Value) -> Result<Value, CommandError> {
        let mut reply = call(&self.executor, self.world.person(), command, input).await?;
        Ok(reply["data"].take())
    }

    async fn done(&self, command: &str, input: Value) -> Value {
        let result = self.run(command, input).await;
        result.unwrap_or_else(|error| panic!("{command}: {error:?}"))
    }

    async fn tab(&self) -> Value {
        let input = json!({ "origin": { "kind": "blank" } });
        self.done("replay.tab_create", input).await["tab"]["id"].take()
    }

    async fn send(
        &self,
        tab: &Value,
        draft: &Value,
        parent: &Value,
    ) -> Result<Value, CommandError> {
        let input = json!({ "tab": tab, "draft": draft, "parent": parent });
        self.run("replay.send", input).await
    }

    /// Head and body of a stored message, and whether it is complete.
    async fn stored(&self, exchange: &Value, side: Side) -> Option<(String, String)> {
        let id = exchange.as_str().unwrap().parse().unwrap();
        let open = self.world.engine.current().unwrap();
        open.storage
            .read(move |reader| {
                let Some(message) = reader.message(id, side)? else {
                    return Ok(None);
                };
                let body = match message.body {
                    Some(body) => reader.bodies().read(body, 1 << 20)?,
                    None => Vec::new(),
                };
                let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
                Ok(Some((text(&message.head), text(&body))))
            })
            .await
            .unwrap()
    }

    async fn exchanges(&self) -> usize {
        let found = self.done("traffic.search", json!({ "query": "" })).await;
        found["rows"].as_array().unwrap().len()
    }
}

fn hops(sent: &Value) -> &Vec<Value> {
    sent["version"]["traffic"]["untrusted_content"]["hops"]
        .as_array()
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_server_and_the_project_get_the_same_bytes() {
    let (world, server) = (World::new().await, Server::start().await);
    allow(&world, &["127.0.0.1"]);
    let tool = Tool::new(&world);
    let tab = tool.tab().await;
    let typed = "POST /a?x={{time.unix}} HTTP/1.1\nX-Odd:  two\n\nbody";
    let sent = tool
        .send(&tab, &draft(&server, typed), &Value::Null)
        .await
        .unwrap();
    assert_eq!(sent["version"]["outcome"], "answered");
    assert_eq!(sent["version"]["number"], 1);
    let received = server.received();
    let [bytes] = received.as_slice() else {
        panic!("{received:?}");
    };
    let port = server.port;
    assert!(bytes.starts_with("POST /a?x=1"), "{bytes}");
    assert!(
        bytes.ends_with(&format!(
            " HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Odd:  two\r\nContent-Length: 4\r\n\r\nbody"
        )),
        "{bytes}"
    );
    let [hop] = hops(&sent).as_slice() else {
        panic!("{sent}");
    };
    assert_eq!((&hop["status"], &hop["size"]), (&json!(200), &json!(5)));
    let total = json!(bytes.len());
    assert_eq!(
        sent["version"]["sent"],
        json!({ "at_least": total, "at_most": total, "total": total })
    );
    let (head, body) = tool.stored(&hop["exchange"], Side::Request).await.unwrap();
    assert_eq!(format!("{head}{body}"), *bytes);
    let (head, body) = tool.stored(&hop["exchange"], Side::Response).await.unwrap();
    assert!(head.starts_with("HTTP/1.1 200 OK\r\n"));
    assert_eq!(body, "hello");
    // The version keeps what was written, not what was sent.
    let input = json!({ "id": sent["version"]["id"] });
    let version = tool.done("replay.version_get", input).await;
    assert_eq!(
        version["draft"]["untrusted_content"]["message"]["text"],
        typed
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_raw_request_is_not_touched() {
    let (world, server) = (World::new().await, Server::start().await);
    allow(&world, &["127.0.0.1"]);
    let tool = Tool::new(&world);
    let tab = tool.tab().await;
    let typed = b"GET /{{time.unix}} HTTP/1.1\r\nHost: 127.0.0.1\r\nA: \xff\0\r\n\r\n";
    let mut raw = draft(&server, "");
    raw["message"] = json!({ "encoding": "base64", "text": BASE64.encode(typed) });
    raw["is_raw"] = json!(true);
    tool.send(&tab, &raw, &Value::Null).await.unwrap();
    let expected = String::from_utf8_lossy(typed).into_owned();
    assert_eq!(server.received(), [expected]);
}

#[tokio::test(flavor = "multi_thread")]
async fn chunks_and_interim_answers_are_kept_as_they_came() {
    let (world, server) = (World::new().await, Server::start().await);
    allow(&world, &["127.0.0.1"]);
    let tool = Tool::new(&world);
    let tab = tool.tab().await;
    for (path, expected) in [("/chunked", "5\r\nhello\r\n0\r\n\r\n"), ("/early", "late")] {
        let message = draft(&server, &format!("GET {path} HTTP/1.1\r\n\r\n"));
        let sent = tool.send(&tab, &message, &Value::Null).await.unwrap();
        let exchange = &hops(&sent)[0]["exchange"];
        let (head, body) = tool.stored(exchange, Side::Response).await.unwrap();
        assert!(head.starts_with("HTTP/1.1 200 OK\r\n"), "{head}");
        assert_eq!(body, expected);
    }
}

/// Every way to name a host that is not allowed, and a stop, sends nothing and keeps nothing.
#[tokio::test(flavor = "multi_thread")]
async fn what_is_refused_leaves_no_trace_of_traffic() {
    let (world, server) = (World::new().await, Server::start().await);
    let tool = Tool::new(&world);
    let tab = tool.tab().await;
    let before = tool.exchanges().await;
    let good = draft(&server, "GET / HTTP/1.1\r\n\r\n");
    let refuse = async |message: &Value, code: ErrorCode| {
        let error = tool.send(&tab, message, &Value::Null).await.unwrap_err();
        assert_eq!(error.code, code, "{message}: {error:?}");
        assert_eq!(error.sent, SentState::Nothing);
    };
    // Nothing is in scope yet.
    refuse(&good, ErrorCode::OutOfScope).await;
    enforce(&world, scope(&["127.0.0.1"], &["127.0.0.1/secret"]), FAST);
    for message in [
        "GET / HTTP/1.1\r\nHost: other.example\r\n\r\n",
        "GET / HTTP/1.1\r\nX-Forwarded-Host: other.example\r\n\r\n",
        "GET /secret HTTP/1.1\r\n\r\n",
        "GET /%73ecret HTTP/1.1\r\n\r\n",
        "POST / HTTP/1.1\r\n\r\nGET / HTTP/1.1\r\nHost: other.example\r\n\r\n",
    ] {
        let hidden = draft(&server, message);
        refuse(&hidden, ErrorCode::OutOfScope).await;
        let check = tool.done("replay.check", json!({ "draft": hidden })).await;
        let decision = &check["check"]["untrusted_content"]["decision"];
        assert_eq!(decision["verdict"], "blocked", "{message}");
    }
    refuse(&draft(&server, ""), ErrorCode::InvalidInput).await;
    refuse(
        &draft(&server, "GET /{{nobody}} HTTP/1.1\r\n\r\n"),
        ErrorCode::NotFound,
    )
    .await;
    let mut elsewhere = good.clone();
    elsewhere["target"]["host"] = json!("");
    refuse(&elsewhere, ErrorCode::InvalidInput).await;

    let large = format!("POST / HTTP/1.1\r\n\r\n{}", "a".repeat(1 << 20));
    refuse(&draft(&server, &large), ErrorCode::TooLarge).await;

    // Only looking up the name shows that it leads to an excluded address.
    let excluded = scope(&["localhost"], &["127.0.0.1", "[::1]"]);
    enforce(&world, excluded, FAST);
    let mut named = good.clone();
    named["target"]["host"] = json!("localhost");
    refuse(&named, ErrorCode::OutOfScope).await;

    let used = Limits {
        budget: Some(0),
        ..FAST
    };
    enforce(&world, scope(&["127.0.0.1"], &[]), used);
    refuse(&good, ErrorCode::LimitReached).await;
    allow(&world, &["127.0.0.1"]);
    let _ = world.engine.controls.stop();
    refuse(&good, ErrorCode::Stopped).await;

    assert!(server.received().iter().all(String::is_empty));
    assert_eq!(tool.exchanges().await, before);
    let versions = tool.done("replay.versions", json!({ "tab": tab })).await;
    assert_eq!(versions["versions"], json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn every_redirect_asks_again() {
    let (world, server) = (World::new().await, Server::start().await);
    enforce(&world, scope(&["127.0.0.1"], &["127.0.0.1/secret"]), FAST);
    let tool = Tool::new(&world);
    let tab = tool.tab().await;
    let follow = |to: &str| {
        let message = format!("GET /redirect?{to} HTTP/1.1\r\nCookie: a=1\r\n\r\n");
        let mut message = draft(&server, &message);
        message["redirects"] = json!({ "follow": true, "most": 2 });
        message
    };
    let sent = tool.send(&tab, &follow("/next"), &Value::Null).await;
    let sent = sent.unwrap();
    let [first, second] = hops(&sent).as_slice() else {
        panic!("{sent}");
    };
    assert_eq!(
        (&first["status"], &second["status"]),
        (&json!(302), &json!(200))
    );
    let id = second["exchange"].as_str().unwrap().parse().unwrap();
    let open = world.engine.current().unwrap();
    let context = open.storage.read(move |reader| reader.exchange(id));
    let from = context.await.unwrap().context.redirected_from.unwrap();
    assert_eq!(json!(from), first["exchange"]);

    let count = server.received().len();
    for (to, address) in [
        ("/secret", "/secret"),
        ("http://other.example/x", "http://other.example/x"),
        ("//other.example/x", "http://other.example/x"),
    ] {
        let sent = tool.send(&tab, &follow(to), &Value::Null).await.unwrap();
        assert_eq!(sent["version"]["outcome"], "answered");
        let [_, last] = hops(&sent).as_slice() else {
            panic!("{sent}");
        };
        assert_eq!(last["exchange"], Value::Null);
        assert!(last["blocked"].is_string());
        assert!(last["url"].as_str().unwrap().ends_with(address), "{last}");
    }
    let received = server.received();
    assert_eq!(received.len(), count + 3);
    assert!(!received.iter().any(|all| all.starts_with("GET /secret")));

    // An endless redirect ends at the limit.
    let sent = tool.send(&tab, &follow("/redirect?/x"), &Value::Null).await;
    assert_eq!(hops(&sent.unwrap()).len(), 3);
    let endless = follow("/redirect?/redirect?/redirect?/x");
    let sent = tool.send(&tab, &endless, &Value::Null).await.unwrap();
    assert_eq!(hops(&sent).len(), 3);
    assert_eq!(hops(&sent)[2]["status"], 302);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failure_is_a_version_that_says_what_left() {
    let (world, server) = (World::new().await, Server::start().await);
    allow(&world, &["127.0.0.1"]);
    let tool = Tool::new(&world);
    let tab = tool.tab().await;
    let closing = draft(&server, "GET /close HTTP/1.1\r\n\r\n");
    let sent = tool.send(&tab, &closing, &Value::Null).await.unwrap();
    let version = &sent["version"];
    assert_eq!(version["outcome"], "failed");
    assert!(version["reason"].is_string());
    assert_eq!(version["sent"]["at_least"], version["sent"]["total"]);
    assert!(hops(&sent)[0]["exchange"].is_string());

    // Nobody listens on this port any more, so no byte can leave.
    let mut nowhere = closing.clone();
    let port = Server::start().await.port;
    tokio::time::sleep(Duration::from_millis(100)).await;
    nowhere["target"]["port"] = json!(port);
    let before = tool.exchanges().await;
    let sent = tool.send(&tab, &nowhere, &Value::Null).await.unwrap();
    assert_eq!(sent["version"]["outcome"], "failed");
    assert_eq!(sent["version"]["sent"]["at_most"], 0);
    assert_eq!(hops(&sent)[0]["exchange"], Value::Null);
    assert_eq!(tool.exchanges().await, before);
}

/// Starts a send, waits until the server has it, and ends it in some way.
async fn interrupted(
    path: &str,
    end: impl FnOnce(&World, &rawbyte_commands::job::JobHandle),
) -> Value {
    let (world, server) = (World::new().await, Server::start().await);
    allow(&world, &["127.0.0.1"]);
    let tool = Tool::new(&world);
    let tab = tool.tab().await;
    let message = draft(&server, &format!("GET {path} HTTP/1.1\r\n\r\n"));
    let input = json!({ "tab": tab, "draft": message }).to_string();
    let job = block_in_place(|| {
        tool.executor
            .start(Call::new(world.person(), "replay.send", input))
            .unwrap()
    });
    server.wait_for("\r\n\r\n").await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    end(&world, &job);
    let ended = tokio::time::timeout(Duration::from_secs(10), job.result()).await;
    let _ = ended.expect("the send went on");
    let versions = tool.done("replay.versions", json!({ "tab": tab })).await;
    let version = versions["versions"][0].clone();
    let hop = &version["traffic"]["untrusted_content"]["hops"][0];
    let stored = tool.stored(&hop["exchange"], Side::Request).await.unwrap();
    assert!(stored.0.starts_with(&format!("GET {path} ")));
    if path == "/half" {
        let answer = tool.stored(&hop["exchange"], Side::Response).await;
        assert_eq!(answer.unwrap().1, "half");
    }
    assert_eq!(world.engine.controls.open_connections(), 0);
    version
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancel_and_a_stop_end_a_send_and_keep_what_happened() {
    for path in ["/hang", "/half"] {
        let version = interrupted(path, |_, job| job.cancel()).await;
        assert_eq!(version["outcome"], "cancelled", "{path}");
        assert_eq!(version["sent"]["at_least"], version["sent"]["total"]);
        let version = interrupted(path, |world, _| {
            let _ = world.engine.controls.stop();
        })
        .await;
        assert_eq!(version["outcome"], "failed", "{path}");
        assert!(version["reason"].as_str().unwrap().contains("stopped"));
        let version = interrupted(path, |world, _| allow(world, &["other.example"])).await;
        assert_eq!(version["outcome"], "failed", "{path}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn versions_branch_and_the_stored_draft_follows() {
    let (world, server) = (World::new().await, Server::start().await);
    allow(&world, &["127.0.0.1"]);
    let tool = Tool::new(&world);
    let (tab, other) = (tool.tab().await, tool.tab().await);
    let first = draft(&server, "GET /1 HTTP/1.1\r\nA: 1\r\n\r\n");
    let second = draft(&server, "POST /2 HTTP/1.1\r\nA: 2\r\n\r\nx");
    let one = tool.send(&tab, &first, &Value::Null).await.unwrap();
    let one = &one["version"]["id"];
    let stored = tool.done("replay.draft_get", json!({ "id": tab })).await;
    assert_eq!((&stored["base"], &stored["revision"]), (one, &json!(1)));
    let two = tool.send(&tab, &second, one).await.unwrap();
    let three = tool.send(&tab, &second, one).await.unwrap();
    assert_ne!(two["branch"]["id"], three["branch"]["id"]);
    let changes = &two["version"]["traffic"]["untrusted_content"]["changes"];
    let parts: Vec<_> = changes.as_array().unwrap().iter().collect();
    assert_eq!(
        parts,
        [
            &json!({ "part": "method", "name": null }),
            &json!({ "part": "path", "name": null }),
            &json!({ "part": "header", "name": "a" }),
            &json!({ "part": "body", "name": null }),
        ]
    );
    let list = tool.done("replay.list", json!({})).await;
    let counts = list["tabs"].as_array().unwrap();
    let counts: Vec<_> = counts.iter().map(|tab| &tab["versions"]).collect();
    assert_eq!(counts, [&json!(3), &json!(0)]);
    let taken = json!({ "id": two["branch"]["id"], "name": three["branch"]["name"] });
    tool.run("replay.branch_name", taken).await.unwrap_err();

    // A version of another request is no parent, and nothing is sent for it.
    let count = server.received().len();
    let error = tool.send(&other, &first, one).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    assert_eq!(server.received().len(), count);

    // The draft of another window is never overwritten.
    let save = |after: u64| json!({ "tab": tab, "draft": first, "after": after });
    tool.done("replay.draft_save", save(1)).await;
    let error = tool.run("replay.draft_save", save(1)).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_group_is_counted_and_sent_in_its_order() {
    let (world, server) = (World::new().await, Server::start().await);
    allow(&world, &["127.0.0.1"]);
    let tool = Tool::new(&world);
    let mut tabs = Vec::new();
    for number in 1..=4 {
        let tab = tool.tab().await;
        let path = if number == 3 {
            "/{{nobody}}".to_owned()
        } else {
            format!("/{number}")
        };
        let mut draft = draft(&server, &format!("GET {path} HTTP/1.1\r\n\r\n"));
        draft["redirects"]["follow"] = json!(number == 1);
        let input = json!({ "tab": tab, "draft": draft, "after": 1 });
        tool.done("replay.draft_save", input).await;
        tabs.push(tab);
    }
    let plan = |order: &str| json!({ "tabs": tabs, "order": order });
    let check = tool.done("replay.group_check", plan("sequence")).await;
    assert_eq!(check["requests"], 3);
    assert_eq!(check["most_requests"], 8);
    let items = &check["items"]["untrusted_content"];
    assert_eq!(items[2]["missing"], json!(["nobody"]));
    assert_eq!(server.received().len(), 0);

    let mut opened = 0;
    for (order, connections) in [("sequence", 3), ("parallel", 3), ("one_connection", 1)] {
        let sent = tool.done("replay.group_send", plan(order)).await;
        let results = sent["results"].as_array().unwrap();
        let order_kept = results.iter().zip(&tabs);
        assert!(
            order_kept
                .clone()
                .all(|(result, tab)| result["tab"] == *tab)
        );
        for (index, result) in results.iter().enumerate() {
            assert_eq!(result["version"].is_null(), index == 2, "{order}: {result}");
            assert_eq!(result["refused"].is_string(), index == 2);
        }
        let received = server.received();
        assert_eq!(received.len() - opened, connections, "{order}");
        if order == "one_connection" {
            let all = received.last().unwrap();
            let places = ["GET /1 ", "GET /2 ", "GET /4 "].map(|line| all.find(line).unwrap());
            assert!(places.is_sorted());
        }
        opened = received.len();
    }
    let mut elsewhere = draft(&server, "GET / HTTP/1.1\r\n\r\n");
    elsewhere["target"]["host"] = json!("localhost");
    let input = json!({ "tab": tabs[1], "draft": elsewhere, "after": 2 });
    tool.done("replay.draft_save", input).await;
    let error = tool.run("replay.group_check", plan("one_connection")).await;
    assert_eq!(error.unwrap_err().code, ErrorCode::InvalidInput);
    for tabs in [vec![], vec![tabs[0].clone(); 101]] {
        let plan = json!({ "tabs": tabs, "order": "sequence" });
        let error = tool.run("replay.group_send", plan).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput);
    }
    // One request out of scope refuses the whole group before the first one leaves.
    let error = tool.run("replay.group_send", plan("sequence")).await;
    assert_eq!(error.unwrap_err().code, ErrorCode::OutOfScope);
    assert_eq!(server.received().len(), opened);
}

#[tokio::test(flavor = "multi_thread")]
async fn braces_of_captured_text_stay_text() {
    let (world, server) = (World::new().await, Server::start().await);
    allow(&world, &["127.0.0.1"]);
    let tool = Tool::new(&world);
    let port = server.port;
    let captured = format!("GET /{{{{time.unix}}}} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n");
    let bytes = captured.clone().into_bytes();
    let open = world.engine.current().unwrap();
    let id = open
        .storage
        .write(move |project, _| Ok(super::add(project, &bytes, b"HTTP/1.1 200 OK\r\n\r\n")))
        .await
        .unwrap();
    let input = json!({ "origin": { "kind": "exchange", "id": id } });
    let tab = tool.done("replay.tab_create", input).await["tab"].take();
    let stored = tool.done("replay.draft_get", json!({ "id": tab["id"] }));
    let mut draft = stored.await["draft"]["untrusted_content"].take();
    assert_eq!(draft["target"]["host"], "app.example");
    draft["target"] = json!({ "scheme": "http", "host": "127.0.0.1", "port": port });
    tool.send(&tab["id"], &draft, &Value::Null).await.unwrap();
    assert_eq!(server.received(), [captured]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_header_of_the_program_is_shown_and_sent() {
    let (world, server) = (World::new().await, Server::start().await);
    let program = RequiredHeader::new("X-Bug-Bounty", "alex").unwrap();
    enforce(
        &world,
        scope(&["127.0.0.1"], &[]).with_headers([program]),
        FAST,
    );
    let tool = Tool::new(&world);
    let tab = tool.tab().await;
    let message = draft(&server, "GET / HTTP/1.1\r\n\r\n");
    let check = tool.done("replay.check", json!({ "draft": message })).await;
    let check = &check["check"]["untrusted_content"];
    assert_eq!(check["added_headers"], json!(["X-Bug-Bounty"]));
    let sent = tool.send(&tab, &message, &Value::Null).await.unwrap();
    assert!(server.received()[0].contains("X-Bug-Bounty: alex\r\n"));
    let exchange = &hops(&sent)[0]["exchange"];
    let (head, _) = tool.stored(exchange, Side::Request).await.unwrap();
    assert_eq!(server.received(), [head]);
}

/// An agent can read the activity record, but nothing of Replay.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_person_types_is_not_in_the_activity_record() {
    let (world, server) = (World::new().await, Server::start().await);
    allow(&world, &["127.0.0.1"]);
    let tool = Tool::new(&world);
    let tab = tool.tab().await;
    let message = "POST /in?token=hunter2 HTTP/1.1\r\nX-Own: hunter2\r\n\r\nhunter2";
    let message = draft(&server, message);
    let input = json!({ "tab": tab, "draft": message, "after": 1 });
    tool.done("replay.draft_save", input).await;
    tool.send(&tab, &message, &Value::Null).await.unwrap();
    let plan = json!({ "tabs": [tab], "order": "sequence" });
    tool.done("replay.group_send", plan).await;
    let record = tool.done("activity.search", json!({})).await.to_string();
    assert!(record.contains("replay.group_send"), "{record}");
    assert!(!record.contains("hunter2"), "{record}");
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_but_the_person_can_use_replay() {
    let world = World::new().await;
    let catalog = crate::commands::catalog(&world.engine).unwrap();
    let mut count = 0;
    for command in catalog.registry.all() {
        let definition = command.definition();
        if definition.name.starts_with("replay.") {
            assert_eq!(definition.tool, None, "{}", definition.name);
            count += 1;
        }
    }
    assert!(count > 20);
    let executor = world.executor();
    let agent = Caller::new(Actor::Agent { run: RunId::new() }, world.project);
    for command in ["replay.list", "replay.tab_create", "replay.send"] {
        let error = call(&executor, agent.clone(), command, json!({})).await;
        assert_eq!(error.unwrap_err().code, ErrorCode::UnknownCommand);
    }
}

/// The browser trusts the authority of the proxy, and a server must not get by with it.
#[tokio::test(flavor = "multi_thread")]
async fn a_server_with_our_own_authority_is_not_trusted() {
    let world = World::new().await;
    let engine = &world.engine;
    let folder = engine.folders.leftovers().authority;
    let server = Server::start().await;
    let mut draft = draft(&server, "GET / HTTP/1.1\r\n\r\n");
    draft["target"]["scheme"] = json!("https");
    let draft: crate::replay::draft::Draft = serde_json::from_value(draft).unwrap();
    let request = || {
        engine
            .replay
            .request(&draft, b"GET / HTTP/1.1\r\n\r\n".to_vec())
    };
    let excepted = || world.excepted.lock().unwrap().clone();

    request().unwrap();
    request().unwrap();
    assert_eq!(excepted(), [[0; 32]], "nothing is read twice");
    // The authority appears after the first send, and is replaced later.
    super::capture::without_key(&world);
    let first = engine.authority(true).await.unwrap().unwrap().fingerprint();
    request().unwrap();
    let second = engine.replace_authority().await.unwrap().fingerprint();
    request().unwrap();
    assert_eq!(excepted()[1..], [*first.as_bytes(), *second.as_bytes()]);
    // Without knowing which one to leave out, nothing is sent.
    std::fs::remove_file(folder.join("authority.der")).unwrap();
    std::fs::create_dir(folder.join("authority.der")).unwrap();
    assert!(request().is_err());
}
