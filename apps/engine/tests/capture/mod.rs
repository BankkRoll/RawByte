//! Traffic of a real browser side, through a real engine process, to a real server.
//!
//! The engine has a keychain in memory and trusts only the certificate of the test's server. Only
//! the client in this file trusts the authority of the engine.

use std::{path::PathBuf, sync::Arc, time::Duration};

use rawbyte_core::{ErrorCode, id::ProjectId};
use rawbyte_lab_support::{
    Mode, Options, client,
    listen::{self, Stream},
};
use rawbyte_protocol::message::{Event, Topic};
use rcgen::{CertificateParams, KeyPair};
use rustls::{
    ClientConfig, RootCertStore, ServerConfig,
    crypto::aws_lc_rs,
    pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName, pem::PemObject},
};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
    time::{sleep, timeout},
};
use tokio_rustls::{TlsAcceptor, TlsConnector};
use tokio_util::sync::{CancellationToken, DropGuard};

use crate::support::{App, Home, PROGRAM, Process, SOON};

/// The example of <https://www.rfc-editor.org/rfc/rfc6455#section-1.3>.
const NONCE: &str = "dGhlIHNhbXBsZSBub25jZQ==";
const ACCEPT: &str = "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=";

/// The path that never finishes its answer.
const ENDLESS: &str = "/endless";

/// Answers `ok`, or the path when it is not a plain page, and echoes WebSocket messages.
struct Site {
    port: u16,
    certificate: CertificateDer<'static>,
    _stop: DropGuard,
}

impl Site {
    async fn new(is_secure: bool) -> Self {
        let key = KeyPair::generate().unwrap();
        let params = CertificateParams::new(vec!["127.0.0.1".to_owned()]).unwrap();
        let certificate = params.self_signed(&key).unwrap().der().clone();
        let provider = Arc::new(aws_lc_rs::default_provider());
        let config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![certificate.clone()],
                PrivatePkcs8KeyDer::from(key.serialize_der()).into(),
            )
            .unwrap();
        let acceptor = is_secure.then(|| TlsAcceptor::from(Arc::new(config)));
        let bound = listen::bind(&Options::new(Mode::Vulnerable)).await.unwrap();
        let port = bound.address.port();
        let stop = CancellationToken::new();
        tokio::spawn(bound.serve(stop.clone(), move |stream| {
            let acceptor = acceptor.clone();
            async move {
                match acceptor {
                    None => serve(stream).await,
                    Some(acceptor) => {
                        if let Ok(stream) = acceptor.accept(stream).await {
                            serve(Box::new(stream)).await;
                        }
                    }
                }
            }
        }));
        Self {
            port,
            certificate,
            _stop: stop.drop_guard(),
        }
    }
}

async fn serve(mut stream: Box<dyn Stream>) {
    loop {
        let head = head(&mut stream).await;
        let Some(path) = head.split(' ').nth(1) else {
            return;
        };
        let length = head
            .lines()
            .find_map(|line| line.strip_prefix("Content-Length: "))
            .map_or(0, |length| length.parse().unwrap());
        let body = &mut (&mut stream).take(length);
        if tokio::io::copy(body, &mut tokio::io::sink()).await.ok() != Some(length) {
            return;
        }
        let is_socket = head.contains("Upgrade: websocket");
        let answer = if is_socket {
            format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {ACCEPT}\r\n\r\n"
            )
        } else if path == ENDLESS {
            "HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\nstart".to_owned()
        } else {
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{path}",
                path.len()
            )
        };
        if write(&mut stream, answer.as_bytes()).await.is_err() {
            return;
        }
        if !is_socket {
            continue;
        }
        loop {
            // An unmasked frame with the same content.
            let Ok(message) = receive(&mut stream).await else {
                return;
            };
            if write(&mut stream, &frame(&message, false)).await.is_err() {
                return;
            }
        }
    }
}

async fn write(stream: &mut Box<dyn Stream>, bytes: &[u8]) -> std::io::Result<()> {
    stream.write_all(bytes).await?;
    stream.flush().await
}

/// Reads up to an empty line. Empty at the end of the connection.
async fn head(stream: &mut Box<dyn Stream>) -> String {
    let mut bytes = Vec::new();
    while !bytes.ends_with(b"\r\n\r\n") {
        match stream.read_u8().await {
            Ok(byte) => bytes.push(byte),
            Err(_) => return String::new(),
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// A text message of less than 126 bytes.
fn frame(text: &[u8], is_masked: bool) -> Vec<u8> {
    const KEY: [u8; 4] = [9, 8, 7, 6];
    let length = u8::try_from(text.len()).unwrap();
    assert!(length < 126);
    let mut bytes = vec![0x81, length | if is_masked { 0x80 } else { 0 }];
    if is_masked {
        bytes.extend(KEY);
        bytes.extend(
            text.iter()
                .zip(KEY.iter().cycle())
                .map(|(byte, key)| byte ^ key),
        );
    } else {
        bytes.extend_from_slice(text);
    }
    bytes
}

async fn receive(stream: &mut Box<dyn Stream>) -> std::io::Result<Vec<u8>> {
    stream.read_u8().await?;
    let length = stream.read_u8().await?;
    let mut key = [0; 4];
    if length & 0x80 != 0 {
        stream.read_exact(&mut key).await?;
    }
    let mut text = vec![0; usize::from(length & 0x7f)];
    stream.read_exact(&mut text).await?;
    for (byte, key) in text.iter_mut().zip(key.iter().cycle()) {
        *byte ^= key;
    }
    Ok(text)
}

/// The engine of the tests, next to the real one.
fn lab_engine(home: &Home, trusted: &[&Site]) -> Command {
    let program = PathBuf::from(PROGRAM)
        .parent()
        .unwrap()
        .join("examples")
        .join(format!("lab_engine{}", std::env::consts::EXE_SUFFIX));
    assert!(
        program.exists(),
        "build it with `cargo build -p rawbyte-engine --examples`"
    );
    let mut command = Command::new(program);
    let folder = home.data().parent().unwrap().to_owned();
    for site in trusted {
        let file = folder.join(format!("{}.der", site.port));
        std::fs::write(&file, &site.certificate).unwrap();
        command.arg(file);
    }
    command
}

/// An engine with an open project that allows this machine, and a running proxy.
struct Lab {
    process: Process,
    app: App,
    project: ProjectId,
    address: std::net::SocketAddr,
    run: Value,
}

impl Lab {
    async fn new(home: &Home, trusted: &[&Site]) -> Self {
        let linger = Duration::from_secs(60);
        let process = Process::with_program(lab_engine(home, trusted), home, linger).await;
        let mut app = process.connect().await;
        let project = app.project("Lab").await;
        let scope = json!({ "include": ["127.0.0.1"] });
        let (call, approval) = app.begin("scope.set", Some(project), scope).await;
        let answer = app.allow(Some(project), approval).await;
        for result in app.answers([call, answer]).await {
            result.unwrap();
        }
        let started = app.call("capture.start", Some(project), json!({})).await;
        let proxy = started.unwrap()["data"]["proxy"].take();
        Self {
            process,
            app,
            project,
            address: proxy["address"].as_str().unwrap().parse().unwrap(),
            run: proxy["run"].clone(),
        }
    }

    async fn call(&mut self, command: &str, input: Value) -> Value {
        let result = self.app.call(command, Some(self.project), input).await;
        result.unwrap()["data"].take()
    }

    async fn browser(&self) -> Box<dyn Stream> {
        Box::new(client::connect(self.address).await.unwrap())
    }

    async fn get(&self, site: &Site, path: &str) -> Box<dyn Stream> {
        let (mut browser, port) = (self.browser().await, site.port);
        let request =
            format!("GET http://127.0.0.1:{port}{path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n");
        write(&mut browser, request.as_bytes()).await.unwrap();
        browser
    }

    /// Chooses what waits.
    async fn hold(&mut self, requests: bool, messages: bool) {
        let switches = json!({
            "requests": requests, "responses": false, "messages": messages, "outside": false,
        });
        let input = json!({ "switches": switches, "when_off": "forward" });
        self.call("intercept.set", input).await;
    }

    /// Waits until something waits, and returns it.
    async fn held(&mut self) -> Value {
        for _ in 0..500 {
            let mut list = self.call("intercept.list", json!({})).await;
            if !list["items"][0].is_null() {
                return list["items"][0].take();
            }
            sleep(Duration::from_millis(20)).await;
        }
        panic!("nothing waits");
    }

    /// Waits for an exchange that matches, and returns its number and its row.
    async fn row(&mut self, query: &str) -> Value {
        for _ in 0..500 {
            let mut found = self.call("traffic.search", json!({ "query": query })).await;
            if !found["rows"][0].is_null() {
                return found["rows"][0].take();
            }
            sleep(Duration::from_millis(20)).await;
        }
        panic!("{query} is not recorded");
    }

    /// The details of an exchange after its end.
    async fn ended(&mut self, id: &Value) -> Value {
        for _ in 0..500 {
            let details = self.call("traffic.details", json!({ "id": id })).await;
            if !details["outcome"].is_null() {
                return details;
            }
            sleep(Duration::from_millis(20)).await;
        }
        panic!("the exchange has no end");
    }
}

async fn answer(browser: &mut Box<dyn Stream>) -> String {
    timeout(SOON, head(browser)).await.expect("no answer")
}

#[tokio::test(flavor = "multi_thread")]
async fn plain_and_encrypted_traffic_is_recorded_while_it_happens() {
    let (home, plain, secure) = (Home::new(), Site::new(false).await, Site::new(true).await);
    let mut lab = Lab::new(&home, &[&secure]).await;
    lab.app.events.clear();
    let mut browser = lab.get(&plain, "/plain?a=1").await;
    assert!(answer(&mut browser).await.starts_with("HTTP/1.1 200 OK"));
    let row = lab.row("path~plain status:200").await;
    let changed = Event::Changed {
        topic: Topic::Traffic,
    };
    assert!(lab.app.events.contains(&changed), "{:?}", lab.app.events);
    let details = lab.ended(&row["id"]).await;
    assert_eq!(details["outcome"], "complete");
    assert_eq!(details["is_encrypted"], false);
    assert!(details["timings"]["finished"].is_u64(), "{details}");
    let stored = lab.call(
        "traffic.get",
        json!({ "id": row["id"], "body": { "side": "response" } }),
    );
    let stored = stored.await;
    assert_eq!(
        stored["body"]["content"]["untrusted_content"]["text"],
        "/plain?a=1"
    );
    assert_eq!(stored["sent"], Value::Null, "nobody changed it");

    // The certificate of the authority is trusted here and nowhere else.
    let shown = lab.call("capture.authority", json!({})).await;
    let pem = shown["authority"]["certificate"].as_str().unwrap();
    let mut roots = RootCertStore::empty();
    roots
        .add(CertificateDer::from_pem_slice(pem.as_bytes()).unwrap())
        .unwrap();
    let config = ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let mut tunnel = lab.browser().await;
    let host = format!("127.0.0.1:{}", secure.port);
    let connect = format!("CONNECT {host} HTTP/1.1\r\nHost: {host}\r\n\r\n");
    write(&mut tunnel, connect.as_bytes()).await.unwrap();
    assert!(answer(&mut tunnel).await.starts_with("HTTP/1.1 200"));
    let name = ServerName::try_from("127.0.0.1").unwrap();
    let connector = TlsConnector::from(Arc::new(config));
    let mut browser: Box<dyn Stream> = Box::new(
        timeout(SOON, connector.connect(name, tunnel))
            .await
            .unwrap()
            .unwrap(),
    );
    let request = format!("GET /secret HTTP/1.1\r\nHost: {host}\r\n\r\n");
    write(&mut browser, request.as_bytes()).await.unwrap();
    assert!(answer(&mut browser).await.starts_with("HTTP/1.1 200 OK"));
    let row = lab.row("path~secret status:200").await;
    let details = lab.ended(&row["id"]).await;
    assert_eq!(details["is_encrypted"], true);
    let tls = &details["traffic"]["untrusted_content"]["tls"];
    assert_eq!(tls["problems"], json!([]), "{details}");
    assert!(
        tls["version"].is_string() && tls["cipher"].is_string(),
        "{details}"
    );
}

/// It does not fit into the memory for requests, so it is sent while it arrives.
#[tokio::test(flavor = "multi_thread")]
async fn a_large_upload_is_whole_only_when_all_of_it_arrived() {
    const LENGTH: usize = 65 * 1024 * 1024;
    let (home, site) = (Home::new(), Site::new(false).await);
    let mut lab = Lab::new(&home, &[]).await;
    for (path, sent) in [("/whole", LENGTH), ("/cut", LENGTH / 2)] {
        let (mut browser, port) = (lab.browser().await, site.port);
        let head = format!(
            "POST http://127.0.0.1:{port}{path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Length: {LENGTH}\r\n\r\n"
        );
        write(&mut browser, head.as_bytes()).await.unwrap();
        write(&mut browser, &vec![b'a'; sent]).await.unwrap();
        if sent == LENGTH {
            assert!(answer(&mut browser).await.starts_with("HTTP/1.1 200 OK"));
        }
        drop(browser);
        let row = lab.row(&format!("path~{path}")).await;
        lab.ended(&row["id"]).await;
        let input = json!({ "id": row["id"], "body": { "side": "request", "length": 1 } });
        let stored = lab.call("traffic.get", input).await;
        let completeness = if sent == LENGTH {
            "complete"
        } else {
            "interrupted"
        };
        let request = &stored["request"];
        assert_eq!(request["completeness"], completeness, "{path}: {request}");
        if sent == LENGTH {
            assert_eq!(request["body_size"], LENGTH, "{request}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_the_engine_does_not_trust_gets_nothing() {
    let (home, secure) = (Home::new(), Site::new(true).await);
    let mut lab = Lab::new(&home, &[]).await;
    let mut tunnel = lab.browser().await;
    let host = format!("127.0.0.1:{}", secure.port);
    let connect = format!("CONNECT {host} HTTP/1.1\r\nHost: {host}\r\n\r\n");
    write(&mut tunnel, connect.as_bytes()).await.unwrap();
    answer(&mut tunnel).await;
    let shown = lab.call("capture.authority", json!({})).await;
    let pem = shown["authority"]["certificate"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut roots = RootCertStore::empty();
    roots
        .add(CertificateDer::from_pem_slice(pem.as_bytes()).unwrap())
        .unwrap();
    let config = ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let name = ServerName::try_from("127.0.0.1").unwrap();
    let connected = TlsConnector::from(Arc::new(config)).connect(name, tunnel);
    if let Ok(browser) = timeout(SOON, connected).await.unwrap() {
        let mut browser: Box<dyn Stream> = Box::new(browser);
        let request = format!("GET /secret HTTP/1.1\r\nHost: {host}\r\n\r\n");
        let _ = write(&mut browser, request.as_bytes()).await;
        assert!(!answer(&mut browser).await.contains("200 OK"));
    }
    for _ in 0..500 {
        let status = lab.call("capture.status", json!({})).await;
        if let Some(trouble) = status["proxy"]["troubles"].get(0) {
            assert!(trouble["next"].is_string(), "{trouble}");
            return;
        }
        sleep(Duration::from_millis(20)).await;
    }
    panic!("nobody was told");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_socket_message_is_held_edited_and_recorded_in_both_forms() {
    let (home, site) = (Home::new(), Site::new(false).await);
    let mut lab = Lab::new(&home, &[]).await;
    let (mut browser, port) = (lab.browser().await, site.port);
    let request = format!(
        "GET http://127.0.0.1:{port}/ws HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {NONCE}\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    write(&mut browser, request.as_bytes()).await.unwrap();
    assert!(answer(&mut browser).await.starts_with("HTTP/1.1 101"));
    write(&mut browser, &frame(b"first", true)).await.unwrap();
    assert_eq!(receive(&mut browser).await.unwrap(), b"first");

    lab.hold(false, true).await;
    write(&mut browser, &frame(b"second", true)).await.unwrap();
    let item = lab.held().await;
    assert_eq!(item["kind"], "message_to_server");
    let run = lab.run.clone();
    let edit = json!({ "run": run, "item": item["item"], "content": { "text": "changed" } });
    lab.call("intercept.edit", edit).await;
    let item = lab.held().await;
    assert_eq!(item["kind"], "message_to_browser");
    let forward = json!({ "run": run, "items": [item["item"]] });
    lab.call("intercept.forward", forward).await;
    assert_eq!(receive(&mut browser).await.unwrap(), b"changed");

    let row = lab.row("path~ws").await;
    drop(browser);
    lab.ended(&row["id"]).await;
    let stream = lab
        .call("traffic.messages", json!({ "id": row["id"] }))
        .await;
    let shown: Vec<_> = stream["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|message| {
            let text = &message["traffic"]["untrusted_content"];
            let word = |value: &Value| value.as_str().unwrap().to_owned();
            [
                word(&message["direction"]),
                word(&text["kind"]),
                word(&text["content"]["text"]),
            ]
        })
        .collect();
    assert_eq!(
        shown,
        [
            ["sent", "text", "first"],
            ["received", "text", "first"],
            ["sent", "text replaced", "second"],
            ["sent", "text edited", "changed"],
            ["received", "text", "changed"],
        ]
    );
    assert_eq!(stream["is_closed"], true);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_held_request_is_seen_edited_and_kept_in_both_forms() {
    let (home, site) = (Home::new(), Site::new(false).await);
    let mut lab = Lab::new(&home, &[]).await;
    lab.hold(true, false).await;
    let mut browser = lab.get(&site, "/before").await;
    let item = lab.held().await;
    // It is in the table while it waits.
    let row = lab.row("path~before").await;
    assert_eq!(row["id"], item["exchange"]);
    let one = json!({ "run": lab.run, "item": item["item"] });
    let shown = lab.call("intercept.get", one).await;
    let text = shown["content"]["untrusted_content"]["text"]
        .as_str()
        .unwrap();
    let new = text.replace("/before", "/after");
    let edit = json!({ "run": lab.run, "item": item["item"], "content": { "text": new } });
    // No second call has been asked for it: the person's own edit is the decision.
    lab.call("intercept.edit", edit).await;
    assert!(answer(&mut browser).await.contains("Content-Length: 6"));
    lab.ended(&row["id"]).await;
    let stored = lab.call("traffic.get", json!({ "id": row["id"] })).await;
    let head = |side: &str| stored[side]["head"]["untrusted_content"]["text"].to_string();
    assert!(
        head("request").contains("/before") && head("sent").contains("/after"),
        "{stored}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn stop_ends_running_and_waiting_traffic_and_finishes_the_records() {
    let (home, site) = (Home::new(), Site::new(false).await);
    let mut lab = Lab::new(&home, &[]).await;
    let mut running = lab.get(&site, ENDLESS).await;
    assert!(answer(&mut running).await.contains("Content-Length: 1000"));
    lab.hold(true, false).await;
    let mut waiting = lab.get(&site, "/waiting").await;
    lab.held().await;
    lab.call("traffic.stop", json!({})).await;
    let mut rest = Vec::new();
    let _ = timeout(SOON, running.read_to_end(&mut rest))
        .await
        .expect("it goes on");
    assert!(rest.len() < 1000);
    assert!(!answer(&mut waiting).await.contains("200 OK"));
    assert!(client::connect(lab.address).await.is_err());
    for path in ["path~endless", "path~waiting"] {
        let row = lab.row(path).await;
        // No waiting: the stop returned after the last record.
        let details = lab
            .call("traffic.details", json!({ "id": row["id"] }))
            .await;
        assert!(details["outcome"].is_string(), "{path}: {details}");
        assert_ne!(details["outcome"], "complete");
    }
    let error = lab
        .app
        .call("capture.start", Some(lab.project), json!({}))
        .await;
    assert_eq!(error.unwrap_err().code, ErrorCode::Conflict);
}

#[tokio::test(flavor = "multi_thread")]
async fn quitting_ends_the_proxy_with_open_connections() {
    let (home, site) = (Home::new(), Site::new(false).await);
    let mut lab = Lab::new(&home, &[]).await;
    let mut running = lab.get(&site, ENDLESS).await;
    answer(&mut running).await;
    lab.app.call("engine.quit", None, json!({})).await.unwrap();
    assert!(lab.process.ends().await);
    let project = rawbyte_store::Project::open(&home.projects().join("Lab")).unwrap();
    let id = {
        let reader = project.reader().unwrap();
        let all = rawbyte_query::parse("path~endless", rawbyte_query::Area::Traffic).unwrap();
        let page = reader
            .search(&all, &rawbyte_store::SearchOptions::default())
            .unwrap();
        let id = page.exchanges[0].id;
        let details = reader.connection(id).unwrap().unwrap();
        assert_eq!(details.outcome.as_deref(), Some("interrupted"));
        id
    };
    assert!(!id.to_string().is_empty());
    project.close().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_crash_loses_no_request_that_was_sent() {
    let (home, site) = (Home::new(), Site::new(false).await);
    let mut lab = Lab::new(&home, &[]).await;
    let mut running = lab.get(&site, ENDLESS).await;
    answer(&mut running).await;
    let mut done = lab.get(&site, "/done").await;
    answer(&mut done).await;
    let row = lab.row("path~done status:200").await;
    lab.ended(&row["id"]).await;
    crate::support::kill(lab.process.child.id().unwrap());
    lab.process.child.wait().await.unwrap();

    let linger = Duration::from_secs(60);
    let process = Process::with_program(lab_engine(&home, &[]), &home, linger).await;
    let mut app = process.connect().await;
    app.call("project.open", None, json!({ "id": lab.project }))
        .await
        .unwrap();
    let find = json!({ "query": "path~endless" });
    let found = app
        .call("traffic.search", Some(lab.project), find)
        .await
        .unwrap();
    let id = found["data"]["rows"][0]["id"].clone();
    let details = json!({ "id": id });
    let details = app
        .call("traffic.details", Some(lab.project), details)
        .await
        .unwrap();
    assert_eq!(
        details["data"]["outcome"],
        Value::Null,
        "its end is not known"
    );
    let get = json!({ "id": id });
    let stored = app
        .call("traffic.get", Some(lab.project), get)
        .await
        .unwrap();
    assert_eq!(stored["data"]["request"]["completeness"], "complete");
    let status = app
        .call("capture.status", Some(lab.project), json!({}))
        .await
        .unwrap();
    assert_eq!(
        status["data"]["proxy"],
        Value::Null,
        "it does not start by itself"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn hostile_input_ends_its_own_connection_only() {
    let (home, site) = (Home::new(), Site::new(false).await);
    let mut lab = Lab::new(&home, &[]).await;
    let port = site.port;
    let hostile: Vec<Vec<u8>> = vec![
        vec![0; 4096],
        (0..=255).cycle().take(100_000).collect(),
        format!("GET http://127.0.0.1:{port}/a HTTP/1.1\r\nX: {}", "x".repeat(3_000_000)).into(),
        format!("GET http://127.0.0.1:{port}/b HTTP/1.1\r\nHost: evil.example\r\n\r\n").into(),
        b"CONNECT 127.0.0.1:99999 HTTP/1.1\r\n\r\n".to_vec(),
        b"CONNECT [::1 HTTP/1.1\r\n\r\n".to_vec(),
        format!("POST http://127.0.0.1:{port}/c HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Length: 5\r\nContent-Length: 6\r\n\r\nabcdef").into(),
        b"\x16\x03\x01\xff\xff\x01".to_vec(),
    ];
    let mut open = Vec::new();
    for bytes in hostile {
        let mut browser = lab.browser().await;
        // The proxy may close before it has read all of it.
        let _ = timeout(SOON, write(&mut browser, &bytes)).await;
        open.push(browser);
    }
    // Text with commands for a terminal arrives as data, in a request that waits.
    lab.hold(true, false).await;
    let mut browser = lab.browser().await;
    let request = format!(
        "GET http://127.0.0.1:{port}/x\u{1b}]0;own\u{7} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"
    );
    write(&mut browser, request.as_bytes()).await.unwrap();
    let list = lab.call("intercept.list", json!({})).await;
    for item in list["items"].as_array().unwrap() {
        assert!(item["traffic"]["untrusted_content"].is_object());
    }
    lab.hold(false, false).await;
    let mut browser = lab.get(&site, "/still").await;
    assert!(answer(&mut browser).await.starts_with("HTTP/1.1 200 OK"));
    lab.row("path~still status:200").await;
}
