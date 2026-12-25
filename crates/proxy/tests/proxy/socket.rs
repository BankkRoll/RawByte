//! `WebSocket` connections: captured frame by frame, passed on byte for byte.

use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress};
use rawbyte_core::actor::Actor;
use rawbyte_gate::{RequiredHeader, TestKind};
use rawbyte_proxy::{
    Action, Content, DecideError, Decider, Direction, Event, Fate, Outcome, Part, Problem,
    Protocol, Switches,
};

use crate::support::{Certificate, Plan, SAMPLE_NONCE, Server, Tab, World, eventually, get, soon};

const MESSAGES: Switches = Switches {
    requests: false,
    responses: false,
    messages: true,
    outside: false,
};

const KEY: [u8; 4] = [1, 2, 3, 4];

fn frame(first: u8, payload: &[u8], is_masked: bool) -> Vec<u8> {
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
async fn echo(extra: &'static str) -> Server {
    Server::run(None, move |mut peer| async move {
        peer.request().await;
        peer.write(format!("{SWITCHED}{extra}\r\n")).await;
        while let Some(bytes) = peer.read().await {
            peer.write(bytes).await;
        }
    })
    .await
}

async fn open(world: &World, port: u16, extra: &str) -> Tab {
    let mut tab = world.browser().await;
    let host = format!("a.test:{port}");
    tab.write(handshake(&format!("http://{host}/ws"), &host, extra))
        .await;
    let head = tab.head().await;
    assert!(head.starts_with(SWITCHED), "{head}");
    tab
}

#[tokio::test]
async fn frames_pass_byte_for_byte_and_are_all_recorded() {
    let server = echo("").await;
    let world = World::new(&["a.test"], &[]).await;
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
    let certificate = Certificate::new("a.test");
    let config = certificate.server(&[]);
    let server = Server::run(Some(config), |mut peer| async move {
        peer.request().await;
        peer.write(format!("{SWITCHED}\r\n")).await;
        peer.write(frame(0x81, b"hello", false)).await;
        peer.wait_for_close().await;
    })
    .await;
    let mut plan = Plan::new(&["a.test"], &[]).trusting(&certificate);
    let header = RequiredHeader::new("X-Bug-Bounty", "me").unwrap();
    plan.scope = plan.scope.with_headers([header]);
    let world = plan.start().await;
    let mut browser = world.secure("a.test", server.port, &[]).await;
    let host = format!("a.test:{}", server.port);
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
    let world = World::new(&["a.test"], &[]).await;
    let host = format!("a.test:{}", server.port);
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
    let world = World::new(&["a.test"], &["a.test/private"]).await;
    let port = server.port;
    let host = format!("a.test:{port}");
    for (request, status) in [
        (
            handshake(&format!("http://{host}/ws"), "other.test", ""),
            400,
        ),
        (
            handshake(
                &format!("http://{host}/ws"),
                &host,
                "X-Forwarded-Host: other.test\r\n",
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
    let world = World::new(&["a.test"], &[]).await;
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
    let world = World::new(&["a.test"], &[]).await;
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
    let world = Plan::new(&["a.test"], &[])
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
    let world = World::new(&["a.test"], &[]).await;
    let mut tab = open(&world, server.port, "").await;
    let hello = frame(0x81, b"hello", true);
    tab.write(&hello).await;
    tab.expect(&hello).await;
    world.set_scope(&["a.test"], &["a.test/ws"]);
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
    tab.write(get("a.test", server.port, "/")).await;
    assert!(tab.rest_text().await.contains(Problem::Stopped.next_step()));
}

/// Opens the scope again.
fn world_again(world: &World) -> &World {
    world.set_scope(&["a.test"], &[]);
    world
}
