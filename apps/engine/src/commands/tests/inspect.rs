//! Searching with an order and a place, and looking closer at one exchange.

use std::time::{Duration, Instant};

use rawbyte_core::{Actor, ErrorCode, Timestamp, id::ExchangeId};
use rawbyte_store::{Certificate, ConnectionDetails, NewExchange, Timings, TlsFacts};
use serde_json::{Value, json};

use super::{World, call};

/// What a test says about an exchange.
#[derive(Default)]
struct New {
    request: Vec<u8>,
    response: Option<Vec<u8>>,
    context: rawbyte_store::Context,
    connection: Option<ConnectionDetails>,
}

async fn add(world: &World, new: New) -> ExchangeId {
    let open = world.engine.current().unwrap();
    open.storage
        .write(move |project, _| {
            let bodies = project.bodies();
            let message = |bytes: &[u8]| {
                let mut writer = bodies.message_writer(None);
                writer.push(bytes)?;
                writer.finish(true)
            };
            let exchange = NewExchange {
                started: Timestamp::now(),
                duration: None,
                context: new.context,
                connection: new.connection,
                request: message(&new.request)?,
                response: new.response.as_deref().map(message).transpose()?,
            };
            project.add_exchange(&exchange, &Actor::User)
        })
        .await
        .unwrap()
}

fn get(path: &str) -> New {
    New {
        request: format!("GET {path} HTTP/1.1\r\n\r\n").into_bytes(),
        ..New::default()
    }
}

async fn ask(
    world: &World,
    command: &'static str,
    input: Value,
) -> Result<Value, rawbyte_core::CommandError> {
    call(&world.executor(), world.person(), command, input).await
}

fn paths(reply: &Value) -> Vec<String> {
    reply["data"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            let text = &row["traffic"]["untrusted_content"]["path"];
            text.as_str().unwrap().to_owned()
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_can_start_anywhere_in_any_order() {
    let world = World::new().await;
    for path in ["/3", "/1", "/2"] {
        let mut new = get(path);
        new.context.source = Some("browser".into());
        new.context.in_scope = Some(false);
        add(&world, new).await;
    }
    let sorted = json!({
        "query": "source:browser sort:time",
        "sort": { "field": "path", "descending": true },
        "skip": 1, "limit": 1, "count": true,
    });
    let first = ask(&world, "traffic.search", sorted).await.unwrap();
    assert_eq!(paths(&first), ["/2"]);
    assert_eq!(
        first["data"]["total"],
        json!({ "count": 3, "is_exact": true })
    );
    assert_eq!(first["data"]["newest_first"], false);
    let context = &first["data"]["rows"][0]["context"]["untrusted_content"];
    assert_eq!(context["source"], "browser");
    assert_eq!(context["in_scope"], false);
    assert_eq!(context["number"], 5);

    let next = json!({
        "query": "source:browser sort:time",
        "sort": { "field": "path", "descending": true },
        "cursor": first["next_cursor"],
    });
    let second = ask(&world, "traffic.search", next).await.unwrap();
    assert_eq!(paths(&second), ["/1"]);
    assert_eq!(second["data"]["total"], Value::Null);

    let past = json!({ "skip": u64::MAX, "count": true });
    let past = ask(&world, "traffic.search", past).await.unwrap();
    assert!(paths(&past).is_empty());
    assert_eq!(past["data"]["total"]["count"], 5);

    for (input, newest_first) in [
        (json!({}), true),
        (json!({ "query": "sort:-time" }), true),
        (json!({ "query": "sort:time" }), false),
        (json!({ "query": "sort:-time sort:path" }), true),
        (json!({ "query": "sort:path sort:-time" }), false),
        (
            json!({ "query": "sort:time", "sort": { "field": "time", "descending": true } }),
            true,
        ),
    ] {
        let reply = ask(&world, "traffic.search", input).await.unwrap();
        assert_eq!(reply["data"]["newest_first"], newest_first);
    }
    // Another order needs a cursor of its own, and a field outside the list is no order.
    for wrong in [
        json!({ "query": "source:browser sort:time", "cursor": first["next_cursor"] }),
        json!({ "sort": { "field": "body" } }),
        json!({ "skip": -1 }),
    ] {
        let error = ask(&world, "traffic.search", wrong).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn details_say_only_what_was_recorded() {
    let world = World::new().await;
    let reply = |id| ask(&world, "traffic.details", json!({ "id": id }));

    // The connection was protected, and nothing else is known.
    let data = &reply(world.exchange).await.unwrap()["data"];
    assert_eq!(data["is_encrypted"], true);
    assert_eq!(data["is_reused"], Value::Null);
    assert_eq!(data["timings"], Value::Null);
    let text = &data["traffic"]["untrusted_content"];
    assert_eq!(text["tls"], Value::Null);
    assert_eq!(text["redirects"], json!([]));

    let data = &reply(add(&world, get("/")).await).await.unwrap()["data"];
    assert_eq!(data["is_encrypted"], Value::Null);

    let hostile = "\u{1b}]0;x\u{7}".repeat(5000);
    let mut first = get("/start?a=1");
    first.request = format!("GET /start?a=1 HTTP/1.1\r\nReferer: {hostile}\r\n\r\n").into_bytes();
    first.response = Some(b"HTTP/1.1 302 Found\r\nLocation: /next\r\n\r\n".to_vec());
    first.context.scheme = Some("https".into());
    first.context.host = Some("::1".into());
    first.context.port = Some(8443);
    first.context.tls = Some("1.3".into());
    first.context.process = Some("firefox".into());
    first.connection = Some(ConnectionDetails {
        is_reused: Some(false),
        timings: Some(Timings {
            connected: Some(4),
            ..Timings::default()
        }),
        tls: Some(TlsFacts {
            sent_name: Some(false),
            certificate: Some(Certificate {
                subject: Some(hostile.clone()),
                problems: Some(vec!["expired".into()]),
                ..Certificate::default()
            }),
            ..TlsFacts::default()
        }),
        outcome: Some("dropped".into()),
        ..ConnectionDetails::default()
    });
    let first = add(&world, first).await;
    let mut second = get("/next");
    second.context.redirected_from = Some(first);
    second.context.scheme = Some("http".into());
    second.context.host = Some("a.example".into());
    second.context.port = Some(80);
    second.response = Some(b"HTTP/1.1 301 Moved\r\nLocation: //b.example/\r\n\r\n".to_vec());
    let second = add(&world, second).await;

    let data = &reply(first).await.unwrap()["data"];
    assert_eq!(data["is_reused"], false);
    assert_eq!(data["timings"]["connected"], 4);
    assert_eq!(data["outcome"], "dropped");
    assert_eq!(data["timings"]["secured"], Value::Null);
    let text = &data["traffic"]["untrusted_content"];
    assert_eq!(text["tls"]["version"], "1.3");
    assert_eq!(text["tls"]["cipher"], Value::Null);
    assert_eq!(text["tls"]["problems"], json!(["expired"]));
    assert_eq!(text["process"], "firefox");
    let referrer = text["referrer"].as_str().unwrap();
    assert!(referrer.len() <= 8 * 1024 && !referrer.contains('\u{1b}'));
    let chain = json!([
        { "id": first, "status": 302, "url": "https://[::1]:8443/start?a=1" },
        { "id": second, "status": 301, "url": "http://a.example/next" },
        { "id": null, "status": null, "url": "//b.example/" },
    ]);
    assert_eq!(text["redirects"], chain);
    let other = &reply(second).await.unwrap()["data"];
    assert_eq!(other["traffic"]["untrusted_content"]["redirects"], chain);
    assert_eq!(other["is_encrypted"], false);

    let error = reply(ExchangeId::new()).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
}

#[tokio::test(flavor = "multi_thread")]
async fn header_values_fit_in_a_table() {
    let world = World::new().await;
    let long = "\u{1}\"\\".repeat(100_000);
    let mut new = get("/");
    new.request = format!(
        "GET / HTTP/1.1\r\nX-A: one\r\nx-a:\ttwo \r\nX-Empty:\r\nX-Long: {long}\r\nX-Bad: \u{e9}\r\n\r\n"
    )
    .into_bytes();
    let id = add(&world, new).await;
    let request = |name: &str| json!({ "side": "request", "name": name });
    let input = json!({
        "exchanges": [id, ExchangeId::new(), world.exchange],
        "columns": [
            request("X-a"), request("x-empty"), request("x-long"), request("host"),
            { "side": "response", "name": "content-type" },
        ],
    });
    let reply = ask(&world, "traffic.headers", input).await.unwrap();
    let rows = &reply["data"]["values"]["untrusted_content"];
    assert_eq!(rows[0][0], "one, two");
    assert_eq!(rows[0][1], "");
    assert_eq!(rows[0][3], Value::Null);
    assert_eq!(rows[1], json!([null, null, null, null, null]));
    assert_eq!(rows[2][3], "app.example");
    assert_eq!(rows[2][4], "text/plain");
    let value = rows[0][2].as_str().unwrap();
    assert!(value.len() <= 256 && value.ends_with('…') && !value.contains('\u{1}'));

    // The largest answer still fits into one message of the channel.
    let input = json!({
        "exchanges": vec![id; 500],
        "columns": vec![request("x-long"); 8],
    });
    let reply = ask(&world, "traffic.headers", input).await.unwrap();
    assert!(reply.to_string().len() < rawbyte_protocol::frame::MAX_MESSAGE);

    let column = || request("a");
    for wrong in [
        json!({ "exchanges": vec![id; 501], "columns": [column()] }),
        json!({ "exchanges": [id], "columns": [] }),
        json!({ "exchanges": [id], "columns": vec![column(); 9] }),
        json!({ "exchanges": [id], "columns": [request("")] }),
        json!({ "exchanges": [id], "columns": [request(&"a".repeat(257))] }),
    ] {
        let error = ask(&world, "traffic.headers", wrong).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn text_is_found_in_the_head_and_the_body() {
    let world = World::new().await;
    let find = |input: Value| {
        let mut whole = json!({ "id": world.exchange, "side": "request" });
        whole
            .as_object_mut()
            .unwrap()
            .extend(input.as_object().unwrap().clone());
        ask(&world, "traffic.find", whole)
    };
    // The body begins right after the head of 71 bytes.
    let found = find(json!({ "pattern": "USER" })).await.unwrap();
    assert_eq!(
        found["data"],
        json!({
            "matches": [{ "offset": 71, "length": 4 }], "more": false, "is_whole": true
        })
    );
    let found = find(json!({ "pattern": "USER", "match_case": true })).await;
    assert_eq!(found.unwrap()["data"]["matches"], json!([]));
    let found = find(json!({ "pattern": "e", "limit": 1 })).await.unwrap();
    assert_eq!(found["data"]["more"], true);
    assert_eq!(found["data"]["is_whole"], false);
    let error = find(json!({ "pattern": "(", "is_regex": true }))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);

    // Offsets follow the content that was asked for.
    let mut chunked = get("/");
    chunked.response = Some(
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nne\r\n4\r\nedle\r\n0\r\n\r\n"
            .to_vec(),
    );
    let id = add(&world, chunked).await;
    for (decoded, matches) in [
        (true, json!([{ "offset": 47, "length": 6 }])),
        (false, json!([])),
    ] {
        let input = json!({
            "id": id, "side": "response", "pattern": "needle", "decoded": decoded
        });
        let found = ask(&world, "traffic.find", input).await.unwrap();
        assert_eq!(found["data"]["matches"], matches);
    }
    // An exchange without a response has nothing to find in it, a missing one is an error.
    let id = add(&world, get("/")).await;
    let input = json!({ "id": id, "side": "response", "pattern": "a" });
    let found = ask(&world, "traffic.find", input).await.unwrap();
    assert_eq!(found["data"]["is_whole"], true);
    let input = json!({ "id": ExchangeId::new(), "side": "response", "pattern": "a" });
    let error = ask(&world, "traffic.find", input).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
}

/// An answer has to fit in one message, whatever the caller asks for.
#[tokio::test(flavor = "multi_thread")]
async fn no_answer_is_longer_than_its_limit() {
    let world = World::new().await;
    let mut large = get("/");
    large.request.extend(std::iter::repeat_n(b'x', 10_001));
    let id = add(&world, large).await;
    let input = json!({ "id": id, "side": "request", "pattern": "x", "limit": u32::MAX });
    let found = ask(&world, "traffic.find", input).await.unwrap();
    assert_eq!(found["data"]["matches"].as_array().unwrap().len(), 10_000);
    assert_eq!(found["data"]["more"], true);

    for _ in 0..500 {
        add(&world, get("/")).await;
    }
    let input = json!({ "limit": u32::MAX });
    let page = ask(&world, "traffic.search", input).await.unwrap();
    assert_eq!(page["data"]["rows"].as_array().unwrap().len(), 500);
}

/// Four such searches would otherwise keep every reader busy.
#[tokio::test(flavor = "multi_thread")]
async fn a_search_that_nobody_waits_for_frees_its_reader() {
    let world = World::new().await;
    let mut large = get("/");
    large.request.extend(std::iter::repeat_n(b'a', 30_000_000));
    let id = add(&world, large).await;
    let executor = world.executor();
    let mut waiting = tokio::task::JoinSet::new();
    for _ in 0..4 {
        let (executor, person) = (executor.clone(), world.person());
        waiting.spawn(async move {
            let input = json!({
                "id": id, "side": "request", "pattern": "a.*?b|a", "is_regex": true, "limit": 10_000
            });
            call(&executor, person, "traffic.find", input).await
        });
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    let start = Instant::now();
    waiting.abort_all();
    let open = world.engine.current().unwrap();
    let read = open.storage.read(rawbyte_store::Reader::index_status);
    read.await.unwrap();
    assert!(start.elapsed() < Duration::from_secs(3));
}
