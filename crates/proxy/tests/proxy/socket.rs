//! `WebSocket` connections: captured frame by frame, passed on byte for byte.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use std::time::Duration;

use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress};
use rawbyte_client::Message;
use rawbyte_core::actor::Actor;
use rawbyte_gate::{RequiredHeader, TestKind};
use rawbyte_proxy::{
    Action, Content, DecideError, Decider, Direction, Event, Fate, Outcome, Part, Problem,
    Protocol, Switches,
};

use tokio::{io::AsyncReadExt, sync::Notify};
use tokio_rustls::TlsAcceptor;

use crate::support::{
    Certificate, Plan, REQUESTS, SAMPLE_NONCE, Server, Tab, World, eventually, get, soon,
};

const MESSAGES: Switches = Switches {
    requests: false,
    responses: false,
    messages: true,
    outside: false,
};

const KEY: [u8; 4] = [1, 2, 3, 4];

pub(crate) fn frame(first: u8, payload: &[u8], is_masked: bool) -> Vec<u8> {
    let flag = if is_masked { 0x80 } else { 0 };
    let mut bytes = vec![first];
    if payload.len() < 126 {
        bytes.push(flag | u8::try_from(payload.len()).unwrap());
    } else {
        bytes.push(flag | 0x7f);
        bytes.extend((payload.len() as u64).to_be_bytes());
    }
    if is_masked {
        bytes.extend(KEY);
        let masked = payload.iter().zip(KEY.iter().cycle());
        bytes.extend(masked.map(|(byte, key)| byte ^ key));
    } else {
        bytes.extend_from_slice(payload);
    }
    bytes
}

fn handshake(url: &str, host: &str, extra: &str) -> String {
    format!(
        "GET {url} HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: keep-alive, Upgrade\r\nSec-WebSocket-Key: {SAMPLE_NONCE}\r\nSec-WebSocket-Version: 13\r\n{extra}\r\n"
    )
}

const SWITCHED: &str = "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n";

/// Sends back exactly the bytes that arrive, with these headers in the handshake.
pub(crate) async fn echo(extra: &'static str) -> Server {
    Server::run(None, move |mut peer| async move {
        peer.request().await;
        peer.write(format!("{SWITCHED}{extra}\r\n")).await;
        while let Some(bytes) = peer.read().await {
            peer.write(bytes).await;
        }
    })
    .await
}

pub(crate) async fn open(world: &World, port: u16, extra: &str) -> Tab {
    let mut tab = world.browser().await;
    let host = format!("a.localhost:{port}");
    tab.write(handshake(&format!("http://{host}/ws"), &host, extra))
        .await;
    let head = tab.head().await;
    assert!(head.starts_with(SWITCHED), "{head}");
    tab
}

#[tokio::test]
async fn frames_pass_byte_for_byte_and_are_all_recorded() {
    let server = echo("").await;
    let world = World::new(&["a.localhost"], &[]).await;
    let mut tab = open(&world, server.port, "").await;
    let frames = [
        frame(0x01, b"Hel", true),
        // A control frame between the parts of a message.
        frame(0x89, b"ping", true),
        frame(0x00, b"lo ", true),
        frame(0x80, b"you", true),
        frame(0x82, &[0; 300], true),
        frame(0x88, &[3, 232], true),
    ]
    .concat();
    tab.write(&frames).await;
    assert_eq!(tab.exactly(frames.len()).await, frames);
    drop(tab);
    let records = world.notes.finished(1).await;
    let record = &records[0];
    assert_eq!(record.opening.protocol, Protocol::WebSocket);
    assert_eq!(record.ending().outcome, Outcome::Complete);
    assert_eq!(record.ending().status, Some(101));
    let sent: Vec<_> = record
        .messages
        .iter()
        .filter(|message| message.direction == Direction::ToServer)
        .collect();
    let found: Vec<_> = sent
        .iter()
        .map(|message| (message.opcode, message.frames.clone(), &message.payload[..]))
        .collect();
    assert_eq!(
        found,
        [
            (9, vec![4], &b"ping"[..]),
            (1, vec![3, 3, 3], b"Hello you"),
            (2, vec![300], &[0; 300]),
            (8, vec![2], &[3, 232]),
        ]
    );
    assert!(
        sent.iter()
            .all(|message| !message.is_odd && message.is_complete)
    );
    let back = record
        .messages
        .iter()
        .filter(|message| message.direction == Direction::ToBrowser);
    // The server sent masked frames, which it must not.
    assert!(back.clone().count() == 4 && back.clone().all(|message| message.is_odd));
}

#[tokio::test]
async fn it_works_over_tls_with_the_required_headers() {
    let certificate = Certificate::new("a.localhost");
    let config = certificate.server(&[]);
    let server = Server::run(Some(config), |mut peer| async move {
        peer.request().await;
        peer.write(format!("{SWITCHED}\r\n")).await;
        peer.write(frame(0x81, b"hello", false)).await;
        peer.wait_for_close().await;
    })
    .await;
    let mut plan = Plan::new(&["a.localhost"], &[]).trusting(&certificate);
    let header = RequiredHeader::new("X-Bug-Bounty", "me").unwrap();
    plan.scope = plan.scope.with_headers([header]);
    let world = plan.start().await;
    let mut browser = world.secure("a.localhost", server.port, &[]).await;
    let host = format!("a.localhost:{}", server.port);
    let request = handshake("/ws", &host, "x-bug-bounty: other\r\n");
    browser.tab.write(&request).await;
    browser.tab.head().await;
    browser.tab.expect(frame(0x81, b"hello", false)).await;
    let expected = handshake("/ws", &host, "X-Bug-Bounty: me\r\n");
    assert_eq!(server.log.text(), expected);
    drop(browser);
    let records = world.notes.finished(1).await;
    assert_eq!(records[0].text(Part::Received), request);
    assert_eq!(records[0].text(Part::Sent), expected);
    let connection = records[0].ending().connection.clone().unwrap();
    assert!(connection.certificate.unwrap().problems.is_empty());
}

#[tokio::test]
async fn an_ordinary_answer_to_a_handshake_is_passed_on() {
    let server = Server::answering("HTTP/1.1 403 No\r\nContent-Length: 2\r\n\r\nno").await;
    let world = World::new(&["a.localhost"], &[]).await;
    let host = format!("a.localhost:{}", server.port);
    let mut tab = world.browser().await;
    let request = handshake(&format!("http://{host}/ws"), &host, "");
    for _ in 0..2 {
        tab.write(&request).await;
        tab.expect("HTTP/1.1 403 No\r\nContent-Length: 2\r\n\r\nno")
            .await;
    }
    let records = world.notes.finished(2).await;
    assert_eq!(records[0].ending().outcome, Outcome::Complete);
}

#[tokio::test]
async fn a_handshake_with_a_second_receiver_is_refused() {
    let server = echo("").await;
    let world = World::new(&["a.localhost"], &["a.localhost/private"]).await;
    let port = server.port;
    let host = format!("a.localhost:{port}");
    for (request, status) in [
        (
            handshake(&format!("http://{host}/ws"), "other.localhost", ""),
            400,
        ),
        (
            handshake(
                &format!("http://{host}/ws"),
                &host,
                "X-Forwarded-Host: other.localhost\r\n",
            ),
            400,
        ),
        (
            handshake(&format!("http://{host}/ws"), &host, "Content-Length: 1\r\n") + "x",
            400,
        ),
    ] {
        let mut tab = world.browser().await;
        tab.write(request).await;
        let answer = tab.rest_text().await;
        assert!(
            answer.starts_with(&format!("HTTP/1.1 {status}")),
            "{answer}"
        );
    }
    assert_eq!(server.log.connections(), 0);
}

#[tokio::test]
async fn messages_wait_and_can_be_changed_or_dropped() {
    let server = echo("").await;
    let world = World::new(&["a.localhost"], &[]).await;
    let mut tab = open(&world, server.port, "").await;
    world.hold(MESSAGES);
    let text = |payload: &[u8]| frame(0x81, payload, true);

    tab.write(text(b"one")).await;
    let item = world.held().await;
    let expected = Content::Message {
        direction: Direction::ToServer,
        is_text: true,
        payload: b"one".to_vec(),
    };
    assert_eq!(*item.content, expected);
    let pack = Decider {
        actor: Actor::Pack { name: "p".into() },
        kind: TestKind::Manual,
        confirmed: None,
    };
    let refused = world.proxy.intercept().decide(
        item.item,
        &pack,
        Action::EditMessage(b"by a pack".to_vec()),
    );
    assert_eq!(refused, Err(DecideError::NeedsPerson));
    world.decide(&item, Action::EditMessage(b"changed".to_vec()));
    let item = world.held().await;
    let Content::Message {
        direction, payload, ..
    } = &*item.content
    else {
        panic!("{item:?}");
    };
    assert_eq!(*direction, Direction::ToBrowser);
    assert_eq!(payload, b"changed");
    world.decide(&item, Action::EditMessage(b"again".to_vec()));
    // A message for the browser has no mask.
    tab.expect(frame(0x81, b"again", false)).await;

    tab.write(text(b"gone")).await;
    world.decide(&world.held().await, Action::Drop);
    tab.write(text(b"two")).await;
    world.decide(&world.held().await, Action::Forward);
    world.decide(&world.held().await, Action::Forward);
    tab.expect(text(b"two")).await;
    assert!(!server.log.text().contains("gone"));
    let sent = server.log.all().concat();
    assert!(
        !sent.windows(7).any(|part| part == b"changed"),
        "it is masked"
    );
    drop(tab);
    let records = world.notes.finished(1).await;
    let fates: Vec<_> = records[0]
        .messages
        .iter()
        .map(|message| message.fate.clone())
        .collect();
    assert_eq!(
        fates,
        [
            Fate::Edited(b"changed".to_vec()),
            Fate::Edited(b"again".to_vec()),
            Fate::Dropped,
            Fate::Forwarded,
            Fate::Forwarded,
        ]
    );
}

fn pack(state: &mut Compress, message: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(1000);
    state
        .compress_vec(message, &mut output, FlushCompress::Sync)
        .unwrap();
    output.truncate(output.len() - 4);
    output
}

#[tokio::test]
async fn compressed_messages_stay_readable_after_a_change() {
    let extension = "Sec-WebSocket-Extensions: permessage-deflate\r\n";
    let server = Server::run(None, move |mut peer| async move {
        peer.request().await;
        peer.write(format!("{SWITCHED}{extension}\r\n")).await;
        let mut state = Compress::new(Compression::best(), false);
        // Each message refers to the ones before.
        for _ in 0..4 {
            let packed = pack(&mut state, b"the same words, the same words");
            peer.write(frame(0xc1, &packed, false)).await;
        }
        peer.wait_for_close().await;
    })
    .await;
    let world = World::new(&["a.localhost"], &[]).await;
    world.hold(MESSAGES);
    let mut tab = open(&world, server.port, extension).await;
    let first = world.held().await;
    let expected = Content::Message {
        direction: Direction::ToBrowser,
        is_text: true,
        payload: b"the same words, the same words".to_vec(),
    };
    assert_eq!(*first.content, expected);
    world.decide(&first, Action::Forward);
    // The unchanged one arrives compressed, and the browser can read it.
    let head = tab.exactly(2).await;
    assert_eq!(head[0], 0xc1);
    let packed = tab.exactly(head[1].into()).await;
    let mut content = Vec::with_capacity(1000);
    let packed = [&packed[..], &[0, 0, 0xff, 0xff]].concat();
    Decompress::new(false)
        .decompress_vec(&packed, &mut content, FlushDecompress::Sync)
        .unwrap();
    assert_eq!(content, b"the same words, the same words");

    world.decide(&world.held().await, Action::Drop);
    world.decide(&world.held().await, Action::EditMessage(b"new".to_vec()));
    tab.expect(frame(0x81, b"new", false)).await;
    // The browser lacks two messages, so this one must not refer to them.
    world.hold(Switches::default());
    tab.expect(frame(0x81, b"the same words, the same words", false))
        .await;
    drop(tab);
    let records = world.notes.finished(1).await;
    assert_eq!(records[0].messages.len(), 4);
    for message in &records[0].messages {
        assert!(message.is_compressed);
        assert_eq!(
            message.content.as_deref(),
            Some(&b"the same words, the same words"[..])
        );
        assert_ne!(Some(&message.payload), message.content.as_ref());
    }
}

#[tokio::test]
async fn a_large_message_passes_and_only_its_start_is_kept() {
    let server = echo("").await;
    let world = Plan::new(&["a.localhost"], &[])
        .change(|settings| {
            settings.limits.message_bytes = 1000;
            settings.limits.held_bytes = 2000;
        })
        .start()
        .await;
    let mut tab = open(&world, server.port, "").await;
    world.hold(MESSAGES);
    let large = frame(0x82, &vec![7; 1_000_000], true);
    let expected = large.clone();
    let (mut reader, mut writer) = tokio::io::split(tab.stream);
    let writing = tokio::spawn(async move {
        use tokio::io::AsyncWriteExt;
        writer.write_all(&large).await.unwrap();
        writer
    });
    let mut received = vec![0; expected.len()];
    soon(tokio::io::AsyncReadExt::read_exact(
        &mut reader,
        &mut received,
    ))
    .await
    .unwrap();
    assert!(received == expected);
    tab = Tab {
        stream: Box::new(reader.unsplit(writing.await.unwrap())),
        unread: Vec::new(),
    };
    drop(tab);
    let records = world.notes.finished(1).await;
    for message in &records[0].messages {
        assert_eq!(message.payload.len(), 1000);
        assert_eq!(message.wire_bytes, 1_000_000);
        assert!(!message.is_complete);
    }
    let number = records[0].opening.number;
    assert_eq!(world.notes.events(), vec![Event::NotHeld { number }; 2]);
}

#[tokio::test]
async fn a_socket_ends_when_its_scope_ends() {
    let server = echo("").await;
    let world = World::new(&["a.localhost"], &[]).await;
    let mut tab = open(&world, server.port, "").await;
    let hello = frame(0x81, b"hello", true);
    tab.write(&hello).await;
    tab.expect(&hello).await;
    world.set_scope(&["a.localhost"], &["a.localhost/ws"]);
    tab.write(frame(0x81, b"later", true)).await;
    assert_eq!(tab.rest().await, b"");
    let seen = &server.log.all()[0];
    let first = seen.iter().position(|byte| *byte == 0x81);
    assert!(first.is_some());
    assert_eq!(first, seen.iter().rposition(|byte| *byte == 0x81));
    let records = world.notes.finished(1).await;
    assert_eq!(records[0].messages.len(), 2);

    let mut tab = open(world_again(&world), server.port, "").await;
    let _ = world.gate.stop();
    assert_eq!(tab.rest().await, b"");
    eventually(|| (world.gate.open_connections() == 0).then_some(())).await;
    let mut tab = world.browser().await;
    tab.write(get("a.localhost", server.port, "/")).await;
    assert!(tab.rest_text().await.contains(Problem::Stopped.next_step()));
}

/// Opens the scope again.
fn world_again(world: &World) -> &World {
    world.set_scope(&["a.localhost"], &[]);
    world
}

/// Accepts a socket and only listens.
async fn quiet() -> Server {
    Server::run(None, |mut peer| async move {
        peer.request().await;
        peer.write(format!("{SWITCHED}\r\n")).await;
        peer.wait_for_close().await;
    })
    .await
}

fn has(server: &Server, bytes: &[u8]) -> bool {
    let all = server.log.all().concat();
    all.windows(bytes.len()).any(|window| window == bytes)
}

#[tokio::test]
async fn a_held_message_does_not_leave_after_the_scope_narrowed() {
    let message = frame(0x82, b"waiting", true);
    for (action, is_in_scope) in [
        (Action::Forward, true),
        (Action::Forward, false),
        (Action::EditMessage(b"changed".to_vec()), false),
    ] {
        let server = quiet().await;
        let world = World::new(&["a.localhost"], &[]).await;
        let mut tab = open(&world, server.port, "").await;
        let before = server.log.all()[0].len();
        world.hold(MESSAGES);
        tab.write(&message).await;
        let item = world.held().await;
        if !is_in_scope {
            world.set_scope(&["c.localhost"], &[]);
        }
        world.decide(&item, action);
        if is_in_scope {
            eventually(|| has(&server, &message).then_some(())).await;
            continue;
        }
        assert_eq!(tab.rest().await, b"");
        let records = world.notes.finished(1).await;
        assert_eq!(records[0].messages[0].fate, Fate::Dropped);
        assert_eq!(server.log.all()[0].len(), before);
    }
}

#[tokio::test]
async fn the_rest_of_a_message_stops_when_the_scope_narrows() {
    let server = quiet().await;
    let world = World::new(&["a.localhost"], &[]).await;
    let mut tab = open(&world, server.port, "").await;
    let first = frame(0x02, b"before", true);
    tab.write(&first).await;
    eventually(|| has(&server, &first).then_some(())).await;
    world.set_scope(&["c.localhost"], &[]);
    let later = frame(0x00, b"afterwards", true);
    for _ in 0..3 {
        tab.try_write(&later).await;
    }
    assert_eq!(tab.rest().await, b"");
    let records = world.notes.finished(1).await;
    assert_eq!(records[0].messages.len(), 1);
    assert_eq!(records[0].messages[0].payload, b"before");
    assert_eq!(records[0].messages[0].frames, [6]);
    assert!(!has(&server, &later));

    // The same inside one long frame.
    world.set_scope(&["a.localhost"], &[]);
    let mut tab = open(&world, server.port, "").await;
    let long = frame(0x82, &vec![7; 100_000], true);
    let (start, end) = long.split_at(1000);
    tab.write(start).await;
    eventually(|| has(&server, start).then_some(())).await;
    world.set_scope(&["c.localhost"], &[]);
    tab.try_write(end).await;
    assert_eq!(tab.rest().await, b"");
    let records = world.notes.finished(2).await;
    assert_eq!(records[1].messages[0].payload.len(), start.len() - 14);
}

/// Connecting and the TLS handshake take time.
#[tokio::test]
async fn a_handshake_does_not_leave_after_the_scope_narrowed() {
    let certificate = Certificate::new("a.localhost");
    let config = certificate.server(&[b"http/1.1"]);
    let (hello, go) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    let received = Arc::new(AtomicUsize::new(0));
    let server = Server::run(None, {
        let (hello, go, received) = (hello.clone(), go.clone(), received.clone());
        move |peer| {
            let (hello, go, received) = (hello.clone(), go.clone(), received.clone());
            let config = config.clone();
            async move {
                hello.notify_one();
                go.notified().await;
                let accepted = TlsAcceptor::from(config).accept(peer.stream).await;
                let mut buffer = [0; 4096];
                if let Ok(count) = accepted.unwrap().read(&mut buffer).await {
                    received.fetch_add(count, Ordering::SeqCst);
                }
            }
        }
    })
    .await;
    let world = Plan::new(&["a.localhost"], &[])
        .trusting(&certificate)
        .start()
        .await;
    let mut tab = world.secure("a.localhost", server.port, &[]).await.tab;
    let host = format!("a.localhost:{}", server.port);
    tab.write(handshake("/ws", &host, "")).await;
    soon(hello.notified()).await;
    world.set_scope(&["c.localhost"], &[]);
    go.notify_one();
    assert!(tab.rest_text().await.starts_with("HTTP/1.1 403"));
    assert_eq!(received.load(Ordering::SeqCst), 0);
    assert_eq!(world.notes.finished(1).await[0].text(Part::Sent), "");
}

#[tokio::test]
async fn the_edited_path_counts_for_as_long_as_it_is_open() {
    let server = quiet().await;
    let world = World::new(&["a.localhost"], &[]).await;
    let host = format!("a.localhost:{}", server.port);
    world.hold(REQUESTS);
    let mut tab = world.browser().await;
    tab.write(handshake(&format!("http://{host}/ws"), &host, ""))
        .await;
    let edited = handshake("/secret", &host, "");
    let edit = Action::EditRequest(Message::Http1(edited.as_str().into()));
    world.decide(&world.held().await, edit);
    assert!(tab.head().await.starts_with(SWITCHED));
    world.set_scope(&["a.localhost"], &["a.localhost/secret"]);
    let message = frame(0x82, b"payload", true);
    tab.write(&message).await;
    assert_eq!(tab.rest().await, b"");
    assert!(!has(&server, &message));
}

/// Every reading of the path, and the address as well.
#[tokio::test]
async fn a_handshake_gets_the_same_checks_as_a_request() {
    for (exclude, path) in [
        ("127.0.0.1/ws", "/ws"),
        ("c.localhost", "//c.localhost/ws"),
        ("a.localhost/admin", "/ws/..%2fadmin"),
        ("a.localhost/admin", "/x/..;/admin"),
    ] {
        let server = quiet().await;
        let world = World::new(&["a.localhost"], &[exclude]).await;
        let host = format!("a.localhost:{}", server.port);
        world.hold(REQUESTS);
        let mut tab = world.browser().await;
        tab.write(handshake(&format!("http://{host}/start"), &host, ""))
            .await;
        // An edited request never leaves as browsing outside the scope, so it shows the check.
        let edited = handshake(path, &host, "");
        let edit = Action::EditRequest(Message::Http1(edited.as_str().into()));
        world.decide(&world.held().await, edit);
        let answer = tab.rest_text().await;
        assert!(answer.starts_with("HTTP/1.1 403"), "{path}: {answer}");
        assert_eq!(server.log.text(), "", "{path}");
        // The first case needs the address, which is known only after connecting.
        assert!(
            path == "/ws" || server.log.connections() == 0,
            "{path}: a refused request contacts nobody"
        );
    }
}

#[tokio::test]
async fn unfinished_messages_leave_memory_for_others() {
    let mut state = Compress::new(Compression::best(), false);
    let mut packed = pack(&mut state, &vec![0; 5 * 1024 * 1024]);
    packed.push(0);
    // The first frame of a compressed message whose end never comes.
    let start = frame(0x41, &packed, false);
    let evil = Server::run(None, move |mut peer| {
        let start = start.clone();
        async move {
            peer.request().await;
            let extension = "Sec-WebSocket-Extensions: permessage-deflate";
            peer.write(format!("{SWITCHED}{extension}\r\n\r\n")).await;
            peer.write(start).await;
            peer.wait_for_close().await;
        }
    })
    .await;
    let good = echo("").await;
    let world = Plan::new(&["a.localhost", "b.localhost"], &[])
        .change(|settings| settings.limits.message_memory_bytes = 16 * 1024 * 1024)
        .start()
        .await;
    let mut tabs = Vec::new();
    for _ in 0..16 {
        tabs.push(open(&world, evil.port, "").await);
    }
    tokio::time::sleep(Duration::from_secs(1)).await;
    let host = format!("b.localhost:{}", good.port);
    let mut tab = world.browser().await;
    tab.write(handshake(&format!("http://{host}/ws"), &host, ""))
        .await;
    tab.head().await;
    let message = frame(0x82, &vec![1; 200_000], true);
    tab.write(&message).await;
    tab.expect(&message).await;
    drop(tab);
    let records = world.notes.finished(1).await;
    let record = records.iter().find(|record| record.ending.is_some());
    assert!(
        record
            .unwrap()
            .messages
            .iter()
            .all(|message| message.is_complete)
    );
}
