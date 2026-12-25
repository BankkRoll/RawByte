//! Connections are shared only between requests that belong together.

use std::sync::Arc;

use rawbyte_client::{Exchange, ServerName, TlsVersion};
use rawbyte_core::id::{IdentityId, ProjectId};
use rawbyte_gate::{Host, TestKind};

use crate::support::{
    Certificate, OK, Server, World, answer_each, frame, get, get2, http2_answer, raw,
};

fn number(exchange: &Exchange) -> u64 {
    exchange.connection.as_ref().unwrap().number
}

#[tokio::test]
async fn only_the_same_owner_and_settings_share_a_connection() {
    let certificate = Certificate::new(&["a.test"]);
    let server = Server::run(
        Some(certificate.server(b"http/1.1")),
        answer_each(OK.into()),
    )
    .await;
    let world = World::new(&["a.test", "b.test"], &[]);
    let mut base = get(&server.url("https", "a.test", "/"));
    base.options.tls = Some(Arc::new(certificate.trusted()));
    let (first, _) = world.send(&base).await.unwrap();
    let (second, _) = world.send(&base).await.unwrap();
    assert_eq!(number(&first), number(&second));
    assert!(second.connection.as_ref().unwrap().is_reused);
    assert!(second.timings.connected.is_none() && second.timings.secured.is_none());

    let mut seen = vec![number(&first)];
    let mut check = |exchange: &Exchange| {
        assert!(!seen.contains(&number(exchange)), "a connection was shared");
        seen.push(number(exchange));
    };
    let mut sender = world.sender.clone();
    sender.identity = Some(IdentityId::new());
    check(&world.send_as(&base, &sender).await.unwrap().0);
    sender.identity = Some(IdentityId::new());
    check(&world.send_as(&base, &sender).await.unwrap().0);
    let mut sender = world.sender.clone();
    sender.project = ProjectId::new();
    check(&world.send_as(&base, &sender).await.unwrap().0);
    let mut sender = world.sender.clone();
    sender.kind = TestKind::Scan;
    check(&world.send_as(&base, &sender).await.unwrap().0);

    let mut request = base.clone();
    request.options.tls = Some(Arc::new(
        certificate.trusted().with_versions([TlsVersion::Tls12]),
    ));
    check(&world.send(&request).await.unwrap().0);
    let name = Host::parse("b.test").unwrap();
    let mut request = base.clone();
    request.options.tls = Some(Arc::new(certificate.trusted().accepting_invalid(&name)));
    request.options.server_name = ServerName::Other(name);
    check(&world.send(&request).await.unwrap().0);
    let mut request = base.clone();
    request.options.server_name = ServerName::Omit;
    check(&world.send(&request).await.unwrap().0);
    let mut request = base.clone();
    request.options.reuse = false;
    let kept = world.gate.open_connections();
    check(&world.send(&request).await.unwrap().0);
    assert_eq!(world.gate.open_connections(), kept);
    assert_eq!(server.log.connections(), 9);

    assert!(world.client.close_idle() > 1);
    check(&world.send(&base).await.unwrap().0);
}

#[tokio::test]
async fn an_answer_that_nobody_asked_for_is_never_taken() {
    // The second answer is ready before the second request.
    let server = Server::run(None, |mut peer| async move {
        peer.request().await;
        peer.write(OK).await;
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        peer.write("HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\npoison")
            .await;
        peer.wait_for_close().await;
    })
    .await;
    let world = World::new(&["a.test"], &[]);
    let request = get(&server.url("http", "a.test", "/"));
    world.send(&request).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    let (exchange, memory) = world.send(&request).await.unwrap();
    assert_eq!(memory.body(), b"ok");
    assert!(!exchange.connection.unwrap().is_reused);

    // The same with both answers in one piece.
    let server = Server::answering(OK.repeat(2)).await;
    let request = get(&server.url("http", "a.test", "/"));
    let (first, _) = world.send(&request).await.unwrap();
    assert_eq!(first.surplus, OK.as_bytes());
    let (second, _) = world.send(&request).await.unwrap();
    assert!(!second.connection.unwrap().is_reused);
}

#[tokio::test]
async fn a_message_or_answer_with_an_unclear_end_is_the_last_one() {
    let world = World::new(&["a.test"], &[]);
    for answer in [
        "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
        "HTTP/1.0 200 OK\r\nContent-Length: 0\r\n\r\n",
        "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nContent-Length: 0\r\n\r\n",
        "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
        "HTTP/1.1 200 OK\nContent-Length : 0\n\n",
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: x\r\n\r\n",
    ] {
        let server = Server::answering(answer).await;
        let request = get(&server.url("http", "a.test", "/"));
        world.send(&request).await.unwrap();
        assert_eq!(world.gate.open_connections(), 0, "{answer:?}");
    }
    let server = Server::answering(OK).await;
    let url = server.url("http", "a.test", "/");
    for message in [
        "GET / HTTP/1.1\r\nHost: a.test\r\nContent-Length: 4\r\n\r\nabcdef",
        "GET / HTTP/1.1\r\nHost: a.test\r\nContent-Length: 4\r\nX : y\r\n\r\nabcd",
    ] {
        let mut request = raw(&url, message);
        request.options.timeouts.quiet = std::time::Duration::from_millis(50);
        world.send(&request).await.unwrap();
        assert_eq!(world.gate.open_connections(), 0, "{message:?}");
    }
}

#[tokio::test]
async fn nothing_is_reused_after_an_error() {
    let server = Server::run(None, |mut peer| async move {
        while let Some(request) = peer.request().await {
            if request.contains("/slow") {
                tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                peer.write("HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nslow")
                    .await;
            } else {
                peer.write(OK).await;
            }
        }
    })
    .await;
    let world = World::new(&["a.test"], &[]);
    world
        .send(&get(&server.url("http", "a.test", "/")))
        .await
        .unwrap();
    let mut slow = get(&server.url("http", "a.test", "/slow"));
    slow.options.timeouts.first_byte = std::time::Duration::from_millis(100);
    world.send(&slow).await.unwrap_err();
    assert_eq!(world.gate.open_connections(), 0);
    let (_, memory) = world
        .send(&get(&server.url("http", "a.test", "/")))
        .await
        .unwrap();
    assert_eq!(
        memory.body(),
        b"ok",
        "the late answer went to the next request"
    );
}

#[tokio::test]
async fn http2_shares_one_connection_and_never_mixes_answers() {
    let certificate = Certificate::new(&["a.test"]);
    let server = Server::http2(&certificate).await;
    let world = World::new(&["a.test"], &[]);
    let mut request = get2(&server.url("https", "a.test", "/"));
    let tls = Arc::new(certificate.trusted());
    request.options.tls = Some(Arc::clone(&tls));
    for _ in 0..5 {
        world.send(&request).await.unwrap();
    }
    assert_eq!(server.log.connections(), 1);

    // After the first answer comes one for a stream that does not exist yet.
    let server = Server::run(Some(certificate.server(b"h2")), |mut peer| async move {
        while let Some(stream) = peer.http2_request().await {
            peer.write(http2_answer(stream, "ok")).await;
            let early = http2_answer(stream + 2, "poison");
            peer.write(&early[9..]).await;
        }
    })
    .await;
    let mut request = get2(&server.url("https", "a.test", "/"));
    request.options.tls = Some(tls);
    for _ in 0..3 {
        // The early answer either spoils this exchange or its connection, but is never a result.
        if let Ok((_, memory)) = world.send(&request).await {
            assert_eq!(memory.body(), b"ok");
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(server.log.connections(), 3);
}

#[tokio::test]
async fn a_server_that_says_goodbye_gets_a_new_connection() {
    let certificate = Certificate::new(&["a.test"]);
    let server = Server::run(Some(certificate.server(b"h2")), |mut peer| async move {
        while let Some(stream) = peer.http2_request().await {
            let last = [stream.to_be_bytes(), [0; 4]].concat();
            let goodbye = frame(7, 0, 0, &last);
            peer.write([goodbye, http2_answer(stream, "ok")].concat())
                .await;
        }
    })
    .await;
    let world = World::new(&["a.test"], &[]);
    let mut request = get2(&server.url("https", "a.test", "/"));
    request.options.tls = Some(Arc::new(certificate.trusted()));
    for _ in 0..3 {
        world.send(&request).await.unwrap();
        assert_eq!(world.gate.open_connections(), 0);
    }
    assert_eq!(server.log.connections(), 3);
}

/// After `CONNECT`, every byte goes to the other end of the tunnel, whatever the answer says about
/// its own length.
#[tokio::test]
async fn a_tunnel_never_carries_the_next_request() {
    let server = Server::answering("HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n").await;
    let world = World::new(&["a.test", "b.test"], &[]);
    let url = server.url("http", "a.test", "/");
    let connect = raw(&url, "CONNECT b.test:443 HTTP/1.1\r\nHost: a.test\r\n\r\n");
    world.send(&connect).await.unwrap();
    assert_eq!(world.gate.open_connections(), 0);
    let (exchange, _) = world.send(&get(&url)).await.unwrap();
    assert!(!exchange.connection.unwrap().is_reused);
    let received = server.log.all();
    assert_eq!(received.len(), 2);
    assert!(!received[0].windows(4).any(|part| part == b"GET "));
}
