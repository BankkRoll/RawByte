//! Stopping, cancelling and time limits at every step, with a true account of what left.

use std::{fmt::Write, sync::Arc, time::Duration};

use rawbyte_client::{ClientError, Failed, Message, Request, Retry, Step};
use rawbyte_gate::GateError;
use tokio_util::sync::CancellationToken;

use crate::support::{Certificate, OK, Peer, Server, World, frame, get, get2, http2_answer, raw};

const SHORT: Duration = Duration::from_millis(150);

/// Runs a request against this server and stops it once the server has received some bytes.
async fn end_after(
    world: &World,
    server: &Server,
    request: &Request,
    bytes: usize,
    end: impl FnOnce(),
) -> Box<Failed> {
    let (result, ()) = tokio::join!(world.send(request), async {
        server.log.wait_for(bytes).await;
        tokio::time::sleep(Duration::from_millis(30)).await;
        end();
    });
    result.unwrap_err()
}

async fn silent() -> Server {
    Server::run(
        None,
        |mut peer: Peer| async move { peer.wait_for_close().await },
    )
    .await
}

/// Accepts, but reads only the first part, so that a large request gets stuck.
async fn stuck() -> Server {
    Server::run(None, |mut peer: Peer| async move {
        peer.read().await;
        std::future::pending::<()>().await;
    })
    .await
}

fn large(server: &Server) -> Request {
    let length = 15_000_000;
    let head = format!("POST / HTTP/1.1\r\nHost: a.test\r\nContent-Length: {length}\r\n\r\n");
    let message = [head.into_bytes(), vec![b'x'; length]].concat();
    raw(&server.url("http", "a.test", "/"), message)
}

#[tokio::test]
async fn the_stop_switch_ends_every_step() {
    // While the answer is awaited.
    let world = World::new(&["a.test"], &[]);
    let server = silent().await;
    let request = get(&server.url("http", "a.test", "/"));
    let failed = end_after(&world, &server, &request, 1, || drop(world.gate.stop())).await;
    assert!(
        matches!(failed.error, ClientError::Gate(GateError::Stopped)),
        "{failed}"
    );
    assert!(failed.exchange.sent.is_all());
    assert!(!failed.is_unprocessed);

    // Before anything else, also with a connection that was open.
    let connections = server.log.connections();
    let failed = world.send(&request).await.unwrap_err();
    assert!(matches!(
        failed.error,
        ClientError::Gate(GateError::Stopped)
    ));
    assert!(failed.exchange.sent.is_nothing() && failed.is_unprocessed);
    assert_eq!(server.log.connections(), connections);

    // While sending.
    let world = World::new(&["a.test"], &[]);
    let server = stuck().await;
    let failed = end_after(&world, &server, &large(&server), 1, || {
        drop(world.gate.stop());
    })
    .await;
    assert!(
        matches!(failed.error, ClientError::Gate(GateError::Stopped)),
        "{failed}"
    );
    let sent = failed.exchange.sent;
    assert!(
        !sent.is_nothing() && !sent.is_all() && sent.at_least > 0,
        "{sent:?}"
    );

    // While receiving. What arrived is kept.
    let world = World::new(&["a.test"], &[]);
    let server = Server::run(None, |mut peer| async move {
        peer.request().await;
        peer.write("HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nhalf")
            .await;
        peer.wait_for_close().await;
    })
    .await;
    let request = get(&server.url("http", "a.test", "/"));
    let failed = end_after(&world, &server, &request, 1, || drop(world.gate.stop())).await;
    assert_eq!(failed.exchange.response().unwrap().body_bytes, 4);

    // In the TLS handshake, which carries no request.
    let world = World::new(&["a.test"], &[]);
    let server = silent().await;
    let mut request = get(&server.url("https", "a.test", "/"));
    request.options.tls = Some(Certificate::new(&["a.test"]).trusted().into());
    let failed = end_after(&world, &server, &request, 1, || drop(world.gate.stop())).await;
    assert!(
        matches!(failed.error, ClientError::Gate(GateError::Stopped)),
        "{failed}"
    );
    assert!(failed.exchange.sent.is_nothing());
}

#[tokio::test]
async fn no_byte_leaves_after_the_stop() {
    let world = World::new(&["a.test"], &[]);
    let server = Server::run(None, |mut peer: Peer| async move {
        while peer.read().await.is_some() {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await;
    let request = large(&server);
    let failed = end_after(&world, &server, &request, 100_000, || {
        drop(world.gate.stop());
    })
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let arrived = u64::try_from(server.log.all().concat().len()).unwrap();
    assert!(
        arrived <= failed.exchange.sent.at_most,
        "more arrived than was reported"
    );
    assert!(arrived < failed.exchange.sent.total);
}

#[tokio::test]
async fn cancelling_ends_every_step() {
    let server = silent().await;
    let world = World::new(&["a.test"], &[]);
    let request = get(&server.url("http", "a.test", "/"));
    let cancel = world.sender.cancel.clone();
    let failed = end_after(&world, &server, &request, 1, || cancel.cancel()).await;
    assert!(matches!(failed.error, ClientError::Cancelled));
    assert!(failed.exchange.sent.is_all());
    assert_eq!(world.gate.open_connections(), 0);

    let connections = server.log.connections();
    let failed = world.send(&request).await.unwrap_err();
    assert!(matches!(failed.error, ClientError::Cancelled));
    assert!(failed.exchange.sent.is_nothing());
    assert_eq!(server.log.connections(), connections);

    let world = World::new(&["a.test"], &[]);
    let cancel = world.sender.cancel.clone();
    let mut request = get(&server.url("https", "a.test", "/"));
    request.options.tls = Some(Certificate::new(&["a.test"]).trusted().into());
    let failed = end_after(&world, &server, &request, 200, || cancel.cancel()).await;
    assert!(matches!(failed.error, ClientError::Cancelled));
    assert!(failed.exchange.sent.is_nothing());
}

fn step(failed: &Failed) -> Step {
    match failed.error {
        ClientError::TimedOut(step) => step,
        ref other => panic!("{other}"),
    }
}

#[tokio::test]
async fn each_step_has_its_own_time_limit() {
    let world = World::new(&["a.test"], &[]);
    let server = silent().await;
    let mut request = get(&server.url("http", "a.test", "/"));
    request.options.timeouts.first_byte = SHORT;
    let failed = world.send(&request).await.unwrap_err();
    assert_eq!(step(&failed), Step::FirstByte);
    assert!(failed.exchange.sent.is_all() && !failed.is_unprocessed);

    let mut request = get(&server.url("http", "a.test", "/"));
    request.options.timeouts.total = SHORT;
    assert_eq!(step(&world.send(&request).await.unwrap_err()), Step::Total);

    let mut request = get(&server.url("https", "a.test", "/"));
    request.options.tls = Some(Certificate::new(&["a.test"]).trusted().into());
    request.options.timeouts.handshake = SHORT;
    let failed = world.send(&request).await.unwrap_err();
    assert_eq!(step(&failed), Step::Handshake);
    assert!(failed.exchange.sent.is_nothing() && failed.is_unprocessed);

    let server = stuck().await;
    let mut request = large(&server);
    request.options.timeouts.send = SHORT;
    let failed = world.send(&request).await.unwrap_err();
    assert_eq!(step(&failed), Step::Send);
    assert!(!failed.exchange.sent.is_nothing() && !failed.exchange.sent.is_all());

    // One byte at a time resets the wait for more, but not the limit for everything.
    let server = Server::run(None, |mut peer| async move {
        peer.request().await;
        peer.write("HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\n")
            .await;
        for _ in 0..100 {
            peer.write("x").await;
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        peer.wait_for_close().await;
    })
    .await;
    let mut request = get(&server.url("http", "a.test", "/"));
    request.options.timeouts.idle = Duration::from_secs(1);
    request.options.timeouts.total = Duration::from_millis(600);
    assert_eq!(step(&world.send(&request).await.unwrap_err()), Step::Total);
    request.options.timeouts.total = Duration::from_secs(20);
    let failed = world.send(&request).await.unwrap_err();
    assert_eq!(step(&failed), Step::Idle);
    assert_eq!(failed.exchange.response().unwrap().body_bytes, 100);
}

#[tokio::test]
async fn a_tls_request_that_is_cut_reports_a_range() {
    let certificate = Certificate::new(&["a.test"]);
    let server = Server::run(
        Some(certificate.server(b"http/1.1")),
        |mut peer: Peer| async move {
            peer.read().await;
            std::future::pending::<()>().await;
        },
    )
    .await;
    let world = World::new(&["a.test"], &[]);
    let mut request = large(&server);
    request.target = crate::support::target(&server.url("https", "a.test", "/"));
    request.options.tls = Some(certificate.trusted().into());
    request.options.timeouts.send = SHORT;
    let failed = world.send(&request).await.unwrap_err();
    let sent = failed.exchange.sent;
    assert!(sent.at_least > 0 && sent.at_least <= sent.at_most && sent.at_most < sent.total);
}

#[tokio::test]
async fn a_request_is_repeated_only_as_far_as_the_caller_allows() {
    // Closes without an answer, so the server may have acted.
    let server = Server::run(None, |mut peer| async move {
        peer.request().await;
        if peer.number == 2 {
            peer.write(OK).await;
        }
    })
    .await;
    let world = World::new(&["a.test"], &[]);
    let mut request = get(&server.url("http", "a.test", "/"));
    let failed = world.send(&request).await.unwrap_err();
    assert!(matches!(
        failed.error,
        ClientError::Closed | ClientError::Connection(_)
    ));
    assert_eq!(server.log.connections(), 1);
    request.options.retry = Retry::IfUnprocessed(3);
    world.send(&request).await.unwrap_err();
    assert_eq!(server.log.connections(), 2);
    request.options.retry = Retry::EvenIfProcessed(3);
    let (exchange, _) = world.send(&request).await.unwrap();
    assert_eq!(exchange.earlier_attempts, 0);
    world.send(&request).await.unwrap_err();
    assert_eq!(server.log.connections(), 7, "one attempt and three repeats");
    assert_eq!(
        world.gate.used_requests(),
        7,
        "a repeated request was not counted"
    );
}

#[tokio::test]
async fn nothing_is_repeated_once_an_answer_has_begun() {
    let server = Server::run(None, |mut peer| async move {
        peer.request().await;
        peer.write("HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nhalf")
            .await;
    })
    .await;
    let world = World::new(&["a.test"], &[]);
    let mut request = get(&server.url("http", "a.test", "/"));
    request.options.retry = Retry::EvenIfProcessed(3);
    world.send(&request).await.unwrap_err();
    assert_eq!(server.log.connections(), 1);
}

#[tokio::test]
async fn a_request_that_the_server_refused_may_be_repeated() {
    let certificate = Certificate::new(&["a.test"]);
    let server = Server::run(Some(certificate.server(b"h2")), |mut peer| async move {
        while let Some(stream) = peer.http2_request().await {
            if peer.number == 0 {
                peer.write(frame(4, 0, 0, b"")).await;
                peer.write(frame(3, 0, stream, &[0, 0, 0, 7])).await;
            } else {
                peer.write(http2_answer(stream, "ok")).await;
            }
        }
    })
    .await;
    let world = World::new(&["a.test"], &[]);
    let mut request = get2(&server.url("https", "a.test", "/"));
    request.options.tls = Some(Arc::new(certificate.trusted()));
    request.options.retry = Retry::IfUnprocessed(1);
    let (exchange, memory) = world.send(&request).await.unwrap();
    assert_eq!(exchange.earlier_attempts, 1);
    assert_eq!(memory.body(), b"ok");
}

#[tokio::test]
async fn an_answer_before_the_end_of_the_request_is_kept() {
    let server = Server::run(None, |mut peer: Peer| async move {
        peer.read().await;
        peer.write("HTTP/1.1 413 Too Large\r\nContent-Length: 2\r\nConnection: close\r\n\r\nno")
            .await;
        std::future::pending::<()>().await;
    })
    .await;
    let world = World::new(&["a.test"], &[]);
    let (exchange, memory) = world.send(&large(&server)).await.unwrap();
    assert_eq!(exchange.response().unwrap().status, Some(413));
    assert_eq!(memory.body(), b"no");
    assert!(!exchange.sent.is_all(), "the rest was sent for nothing");
    assert_eq!(world.gate.open_connections(), 0);
    assert!(matches!(exchange.message, Some(Message::Http1(_))));
}

/// Every path of a message is checked with every host. That can take a while, and nothing has been
/// sent yet, so it has to end like any other step.
#[tokio::test]
async fn cancel_and_time_limits_end_a_long_check() {
    let world = World::new(&["a.test"], &["a.test/admin"]);
    let mut lines = String::new();
    for number in 0..50 {
        let path = "a/".repeat(20_000);
        write!(lines, "X-Original-URL: /{number}/{path}\r\n").unwrap();
    }
    let message = format!("GET / HTTP/1.1\r\nHost: a.test\r\n{lines}\r\n");
    let mut request = raw("http://a.test:9/", message);
    let mut sender = world.sender.clone();
    sender.cancel = CancellationToken::new();
    let cancel = sender.cancel.clone();
    let started = std::time::Instant::now();
    let (result, ()) = tokio::join!(world.send_as(&request, &sender), async {
        tokio::time::sleep(Duration::from_millis(10)).await;
        cancel.cancel();
    });
    assert!(matches!(result.unwrap_err().error, ClientError::Cancelled));
    request.options.timeouts.total = Duration::from_millis(10);
    let failed = world.send(&request).await.unwrap_err();
    assert!(matches!(failed.error, ClientError::TimedOut(Step::Total)));
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(world.gate.used_requests(), 0);
}
