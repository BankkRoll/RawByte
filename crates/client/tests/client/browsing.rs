//! The client for a person's own browsing: no limits, but the same scope.

use std::{sync::Arc, time::Duration};

use rawbyte_client::{Client, ClientError, Guard, Memory, Message, Request, Retry};
use rawbyte_gate::{GateError, Limits, Target, TestKind};
use tokio::sync::Notify;

use crate::support::{Certificate, FAST, OK, Peer, Sent, Server, World, get, get2, raw, scope};

/// So strict that a second test fails at once.
const STRICT: Limits = Limits {
    per_second: 1,
    at_once: 1,
    connections: 1,
    budget: Some(1),
    ..FAST
};

fn world(limits: Limits) -> (World, Client) {
    let world = World::with(scope(&["a.test", "127.0.0.1"], &["a.test/admin"]), limits);
    let browsing = Arc::new(world.control.take_browsing().unwrap());
    let client = Client::for_browsing(world.gate.clone(), browsing);
    (world, client)
}

async fn browse(client: &Client, world: &World, request: &Request) -> Sent {
    let mut memory = Memory::new(1_000_000);
    let exchange = client.send(request, &world.sender, &mut memory).await?;
    Ok((exchange, memory))
}

#[tokio::test]
async fn browsing_has_no_limits_and_shares_no_connection_with_tests() {
    let (world, browser) = world(STRICT);
    let server = Server::answering(OK).await;
    let request = get(&server.url("http", "a.test", "/"));
    for _ in 0..20 {
        browse(&browser, &world, &request).await.unwrap();
    }
    assert_eq!(world.gate.used_requests(), 0, "browsing was counted");
    assert_eq!(server.log.connections(), 1);

    // The connection of the browser is unused now, and a test may not have it.
    let (exchange, _) = world.send(&request).await.unwrap();
    assert!(!exchange.connection.unwrap().is_reused);
    assert_eq!(server.log.connections(), 2);
    assert_eq!(world.gate.used_requests(), 1);
    let mut impatient = request.clone();
    impatient.options.timeouts.turn = std::time::Duration::ZERO;
    let failed = world.send(&impatient).await.unwrap_err();
    assert!(
        matches!(failed.error, ClientError::Gate(GateError::Limit(_))),
        "{failed}"
    );

    // Nor the other way round.
    assert_eq!(browser.close_idle(), 1);
    let (exchange, _) = browse(&browser, &world, &request).await.unwrap();
    assert!(!exchange.connection.unwrap().is_reused);
}

#[tokio::test]
async fn browsing_through_the_client_stays_in_scope() {
    let (world, browser) = world(FAST);
    let certificate = Certificate::new(&["a.test"]);
    let server = Server::answering(OK).await;
    let http2 = Server::http2(&certificate).await;
    let url = server.url("http", "a.test", "/");
    let host = "Host: a.test\r\n";
    let refused = [
        get(&server.url("http", "b.test", "/")),
        get(&server.url("http", "a.test", "/admin/x")),
        raw(&url, "GET / HTTP/1.1\r\nHost: b.test\r\n\r\n"),
        raw(
            &url,
            format!("GET / HTTP/1.1\r\n{host}X-Original-URL: /admin\r\n\r\n"),
        ),
        raw(
            &url,
            format!("GET / HTTP/1.1\r\n{host}\r\nGET /admin HTTP/1.1\r\n{host}\r\n"),
        ),
        get2(&http2.url("https", "a.test", "/%61dmin")),
    ];
    for mut request in refused {
        request.options.tls = Some(Arc::new(certificate.trusted()));
        let failed = browse(&browser, &world, &request).await.unwrap_err();
        assert!(
            matches!(failed.error, ClientError::NotAllowed { .. }),
            "{failed}"
        );
        assert!(failed.exchange.sent.is_nothing());
    }
    assert_eq!(server.log.connections() + http2.log.connections(), 0);

    // A connection that stays open does not keep the scope of its first request.
    let request = get(&url);
    browse(&browser, &world, &request).await.unwrap();
    world.set_scope(&["b.test"], &[]);
    assert_eq!(world.gate.open_connections(), 1);
    let failed = browse(&browser, &world, &request).await.unwrap_err();
    assert!(matches!(failed.error, ClientError::NotAllowed { .. }));
    let received = server.log.all().concat();
    assert_eq!(
        received.windows(4).filter(|part| part == b"GET ").count(),
        1
    );
}

/// The gate leaves this connection open, so only the client can notice.
#[tokio::test]
async fn a_narrower_scope_ends_browsing_before_the_next_part() {
    let (world, browser) = world(FAST);
    let server = Server::run(None, |mut peer: Peer| async move {
        while peer.read().await.is_some() {
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        }
    })
    .await;
    let length = 15_000_000;
    let head = format!("POST / HTTP/1.1\r\nHost: a.test\r\nContent-Length: {length}\r\n\r\n");
    let message = [head.into_bytes(), vec![b'x'; length]].concat();
    let request = raw(&server.url("http", "a.test", "/"), message);
    let (result, ()) = tokio::join!(browse(&browser, &world, &request), async {
        server.log.wait_for(1).await;
        world.set_scope(&["b.test"], &[]);
    });
    let failed = result.unwrap_err();
    assert!(
        matches!(failed.error, ClientError::NotAllowed { .. }),
        "{failed}"
    );
    assert!(!failed.exchange.sent.is_all());
    assert_eq!(world.gate.open_connections(), 0);
}

/// An event stream goes on for hours, and the gate leaves its connection open.
#[tokio::test]
async fn an_answer_is_not_kept_after_the_scope_narrowed() {
    let (world, browser) = world(FAST);
    let more = Arc::new(Notify::new());
    let wait = Arc::clone(&more);
    let server = Server::run(None, move |mut peer: Peer| {
        let wait = Arc::clone(&wait);
        async move {
            peer.request().await;
            peer.write("HTTP/1.1 200 OK\r\n\r\nfirst").await;
            wait.notified().await;
            peer.write("private").await;
            peer.wait_for_close().await;
        }
    })
    .await;
    let request = get(&server.url("http", "a.test", "/"));
    let mut memory = Memory::new(1_000);
    let (result, ()) = tokio::join!(browser.send(&request, &world.sender, &mut memory), async {
        server.log.wait_for(1).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        world.set_scope(&["b.test"], &[]);
        more.notify_one();
    });
    let failed = result.unwrap_err();
    assert!(
        matches!(failed.error, ClientError::NotAllowed { .. }),
        "{failed}"
    );
    assert_eq!(memory.body(), b"first");
}

/// Whoever sends a message without the client asks the same questions.
#[tokio::test]
async fn a_guard_checks_every_reading_and_the_address() {
    let world = World::with(
        scope(&["a.test", "127.0.0.1"], &["127.0.0.1/ws", "c.test"]),
        FAST,
    );
    let (target, _) = Target::from_url("http://a.test").unwrap();
    let guard = |path: &str| {
        let text = format!("GET {path} HTTP/1.1\r\nHost: a.test\r\n\r\n");
        let message = Message::Http1(text.as_str().into());
        Guard::new(world.gate.clone(), TestKind::Manual, &target, &message).unwrap()
    };
    let address = Some("127.0.0.1".parse().unwrap());
    let is_refused = |checked| matches!(checked, Err(ClientError::NotAllowed { .. }));
    assert!(is_refused(guard("//c.test/x").check().await));
    let socket = guard("/ws");
    socket.check().await.unwrap();
    assert!(is_refused(socket.at(address).check().await));
    let open = guard("/open").at(address);
    open.check().await.unwrap();
    world.set_scope(&["b.test"], &[]);
    assert!(is_refused(open.check().await));
}

#[tokio::test]
async fn the_stop_switch_ends_browsing_and_nothing_is_repeated() {
    let (world, browser) = world(FAST);
    let closing = Server::run(None, |mut peer: Peer| async move {
        peer.request().await;
    })
    .await;
    let mut request = get(&closing.url("http", "a.test", "/"));
    request.options.retry = Retry::EvenIfProcessed(5);
    browse(&browser, &world, &request).await.unwrap_err();
    assert_eq!(closing.log.connections(), 1, "the client repeated it");

    let silent = Server::run(
        None,
        |mut peer: Peer| async move { peer.wait_for_close().await },
    )
    .await;
    let request = get(&silent.url("http", "a.test", "/"));
    let (result, ()) = tokio::join!(browse(&browser, &world, &request), async {
        silent.log.wait_for(1).await;
        drop(world.gate.stop());
    });
    let is_stopped = |error: &ClientError| matches!(error, ClientError::Gate(GateError::Stopped));
    assert!(is_stopped(&result.unwrap_err().error));
    let failed = browse(&browser, &world, &request).await.unwrap_err();
    assert!(is_stopped(&failed.error));
    assert_eq!(silent.log.connections(), 1);
}

/// The program's rules about tests hold for a message that goes through this client.
#[tokio::test]
async fn a_forbidden_kind_of_test_is_refused() {
    let rules = scope(&["a.test", "127.0.0.1"], &[]).with_banned([TestKind::Manual]);
    let world = World::with(rules, FAST);
    let browsing = Arc::new(world.control.take_browsing().unwrap());
    let browser = Client::for_browsing(world.gate.clone(), browsing);
    let request = get("http://a.test:9/");
    let failed = browse(&browser, &world, &request).await.unwrap_err();
    assert!(
        matches!(failed.error, ClientError::NotAllowed { .. }),
        "{failed}"
    );
}
