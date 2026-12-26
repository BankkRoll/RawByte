//! The listener itself: who may use it, what it answers, and how it ends.

use std::{sync::Arc, time::Duration};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use rawbyte_core::actor::Actor;
use rawbyte_gate::GateError;
use rawbyte_lab_support::client::connect;
use rawbyte_proxy::{Loopback, Problem};

use crate::support::{
    Certificate, OK, Plan, REQUESTS, Server, World, eventually, get, post, secret, soon, target,
};

#[tokio::test]
async fn it_listens_on_this_machine_only_and_no_tool_reaches_it() {
    for (at, expected) in [(Loopback::V4, "127.0.0.1"), (Loopback::V6, "::1")] {
        let world = Plan::new(&["a.localhost"], &[])
            .change(|settings| settings.at = at)
            .start()
            .await;
        let address = world.proxy.address();
        assert_eq!(address.ip().to_string(), expected);
        let port = address.port();
        for host in [
            "a.localhost",
            "localhost",
            "127.0.0.1",
            "[::1]",
            "[::ffff:127.0.0.1]",
        ] {
            let url = format!("http://{host}:{port}");
            let found = world.browsing.connect(&target(&url)).await;
            assert!(matches!(found, Err(GateError::OwnListener)), "{url}");
        }
        world.proxy.stop().await;
        assert!(connect(address).await.is_err(), "the port is closed");
        let own = target(&format!("http://a.localhost:{port}"));
        assert!(matches!(
            world.browsing.connect(&own).await,
            Err(GateError::Connect(_))
        ));
    }
}

#[tokio::test]
async fn requests_cannot_go_round_in_circles() {
    let world = World::new(&["a.localhost"], &[]).await;
    let port = world.proxy.address().port();
    for host in [
        "a.localhost",
        "b.localhost",
        "localhost",
        "127.0.0.1",
        "2130706433",
        "[::1]",
    ] {
        let mut tab = world.browser().await;
        tab.write(get(host, port, "/")).await;
        let answer = tab.rest_text().await;
        assert!(answer.contains(" 403 "), "{host}: {answer}");
        let mut tab = world.browser().await;
        tab.write(format!("CONNECT {host}:{port} HTTP/1.1\r\n\r\n"))
            .await;
        // A host in scope is accepted first, and then nothing gets through.
        tab.write(format!("GET / HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n"))
            .await;
        let answer = tab.rest_text().await;
        assert!(answer.contains(" 403 "), "{host}: {answer}");
    }
}

#[tokio::test]
async fn a_website_cannot_use_or_read_the_proxy() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.localhost"], &[]).await;
    let port = world.proxy.address().port();
    let inside = get("a.localhost", server.port, "/hidden");
    for request in [
        format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"),
        // After DNS rebinding, the page names its own host.
        format!(
            "GET / HTTP/1.1\r\nHost: evil.localhost:{port}\r\nOrigin: http://evil.localhost\r\n\r\n"
        ),
        format!(
            "OPTIONS * HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: http://evil.localhost\r\n\r\n"
        ),
        // A form can put anything into its body.
        format!(
            "POST / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\r\n{inside}",
            inside.len()
        ),
        format!(
            "POST /{} HTTP/1.1\r\nHost: x\r\n\r\n{inside}",
            "a".repeat(100)
        ),
    ] {
        let mut tab = world.browser().await;
        tab.write(request).await;
        let answer = tab.rest_text().await;
        assert!(answer.starts_with("HTTP/1.1 400"), "{answer}");
        assert_eq!(answer.matches("HTTP/1.1").count(), 1, "{answer}");
        assert!(!answer.to_ascii_lowercase().contains("access-control"));
        assert!(answer.contains("default-src 'none'"));
    }
    assert_eq!(server.log.connections(), 0);
    assert!(world.notes.records().is_empty());
}

#[tokio::test]
async fn other_protocols_get_nothing() {
    let world = World::new(&["a.localhost"], &[]).await;
    for start in [
        &b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n"[..],
        b"\x05\x01\x00\r\n\r\n",
        b"\x16\x03\x01\x00\x05hello\r\n\r\n",
        b"GET http://a.localhost/\r\n\r\n",
    ] {
        let mut tab = world.browser().await;
        tab.write(start).await;
        let answer = tab.rest_text().await;
        assert!(answer.starts_with("HTTP/1.1 400"), "{answer}");
    }
}

#[tokio::test]
async fn a_credential_keeps_other_programs_out_and_never_leaves() {
    let server = Server::answering(OK).await;
    let world = Plan::new(&["a.localhost"], &[])
        .change(|settings| settings.credential = Some(secret(b"me:pass:word")))
        .start()
        .await;
    let port = server.port;
    let with = |value: &str| {
        format!(
            "GET http://a.localhost:{port}/ HTTP/1.1\r\nHost: a.localhost:{port}\r\nProxy-Authorization: {value}\r\n\r\n"
        )
    };
    let right = STANDARD.encode("me:pass:word");
    let connect_only = format!("CONNECT a.localhost:{port} HTTP/1.1\r\n\r\n");
    for request in [
        get("a.localhost", port, "/"),
        connect_only,
        with("Basic !"),
        with(&format!("Basic {}", STANDARD.encode("me:pass:wor"))),
        with(&format!("Bearer {right}")),
        with(&format!(
            "Basic {right}\r\nProxy-Authorization: Basic {right}"
        )),
    ] {
        let mut tab = world.browser().await;
        tab.write(&request).await;
        let answer = tab.rest_text().await;
        assert!(answer.starts_with("HTTP/1.1 407"), "{request}: {answer}");
        assert!(answer.contains("Proxy-Authenticate: Basic"));
    }
    assert_eq!(server.log.connections(), 0);
    let mut tab = world.browser().await;
    tab.write(with(&format!("basic {right}"))).await;
    tab.expect(OK).await;
    assert!(!server.log.text().to_ascii_lowercase().contains("proxy"));
    let records = world.notes.finished(1).await;
    assert!(!format!("{:?}", records[0].bytes(rawbyte_proxy::Part::Received)).contains(&right));
    let shown = format!("{records:?} {:?} {:?}", world.notes.events(), world.proxy);
    assert!(!shown.contains(&right) && !shown.contains("pass:word"));
}

#[tokio::test]
async fn stopping_all_traffic_ends_every_connection_to_a_server() {
    let certificate = Certificate::new("b.localhost");
    let secure = Server::run(Some(certificate.server(&[])), |mut peer| async move {
        peer.wait_for_close().await;
    })
    .await;
    let server = Server::run(None, |mut peer| async move {
        peer.wait_for_close().await;
    })
    .await;
    let world = World::new(&["a.localhost"], &[]).await;
    let mut captured = world.browser().await;
    captured.write(get("a.localhost", server.port, "/")).await;
    let mut outside = world.browser().await;
    outside.write(get("b.localhost", server.port, "/")).await;
    let tab = world.tunnel(&format!("b.localhost:{}", secure.port)).await;
    let trusted = certificate.certificate.der().clone();
    let mut tunnel = tab.encrypt("b.localhost", trusted, &[]).await.unwrap();
    eventually(|| (world.gate.open_connections() == 3).then_some(())).await;
    let _ = world.gate.stop();
    let answer = captured.rest_text().await;
    assert!(answer.contains(Problem::Stopped.next_step()), "{answer}");
    outside.rest().await;
    soon(tunnel.tab.rest()).await;
    assert_eq!(world.gate.open_connections(), 0);

    for host in ["a.localhost", "b.localhost"] {
        let mut tab = world.browser().await;
        tab.write(get(host, server.port, "/")).await;
        let answer = tab.rest_text().await;
        assert!(answer.starts_with("HTTP/1.1 503"), "{answer}");
        let mut tab = world.browser().await;
        tab.write(format!("CONNECT {host}:{} HTTP/1.1\r\n\r\n", secure.port))
            .await;
        assert!(tab.rest_text().await.starts_with("HTTP/1.1 503"));
    }
    world.control.resume(&Actor::User).unwrap();
    let mut tab = world.browser().await;
    tab.write(get("a.localhost", server.port, "/")).await;
    eventually(|| (world.gate.open_connections() == 1).then_some(())).await;
}

#[tokio::test]
async fn stopping_the_proxy_finishes_every_record() {
    let server = Server::run(None, |mut peer| async move {
        peer.request().await;
        peer.write("HTTP/1.1 200 OK\r\n\r\nstart").await;
        peer.wait_for_close().await;
    })
    .await;
    let world = World::new(&["a.localhost"], &[]).await;
    let mut tabs = Vec::new();
    for _ in 0..5 {
        let mut tab = world.browser().await;
        tab.write(get("a.localhost", server.port, "/")).await;
        tab.head().await;
        tabs.push(tab);
    }
    let notes = world.notes.clone();
    soon(world.proxy.stop()).await;
    let records = notes.records();
    assert_eq!(records.len(), 5);
    assert!(records.iter().all(|record| record.ending.is_some()));
    assert_eq!(world.gate.open_connections(), 0);
}

#[tokio::test]
async fn connections_and_requests_beyond_the_limit_wait() {
    let release = Arc::new(tokio::sync::Semaphore::new(0));
    let waiting = Arc::clone(&release);
    let server = Server::run(None, move |mut peer| {
        let release = Arc::clone(&waiting);
        async move {
            while peer.request().await.is_some() {
                release.acquire().await.unwrap().forget();
                peer.write(OK).await;
            }
        }
    })
    .await;
    let world = Plan::new(&["a.test", "b.test", "c.test", "d.test"], &[])
        .change(|settings| {
            settings.limits.connections = 3;
            settings.limits.exchanges = 2;
        })
        .start()
        .await;
    let mut tabs = Vec::new();
    // Each one is another site, because one site has only a part of the places.
    for host in ["a.test", "b.test", "c.test", "d.test"] {
        let mut tab = world.browser().await;
        tab.write(get(host, server.port, "/")).await;
        tabs.push(tab);
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(server.log.connections(), 2, "two requests at once");
    release.add_permits(4);
    let mut last = tabs.pop().unwrap();
    for tab in &mut tabs {
        tab.expect(OK).await;
    }
    assert!(last.is_quiet().await, "three connections are open");
    drop(tabs);
    last.expect(OK).await;
}

#[tokio::test]
async fn an_upload_waits_until_there_is_memory_for_it() {
    let server = Server::answering(OK).await;
    let world = Plan::new(&["a.localhost"], &[])
        .change(|settings| settings.limits.memory_bytes = 4096)
        .start()
        .await;
    let host = format!("a.localhost:{}", server.port);
    let head =
        format!("POST http://{host}/ HTTP/1.1\r\nHost: {host}\r\nContent-Length: 1000\r\n\r\n");
    let mut first = world.browser().await;
    first.write(&head).await;
    first.write([b'x'; 999]).await;
    assert!(first.is_quiet().await);
    let mut second = world.browser().await;
    second.write(&head).await;
    second.write([b'x'; 1000]).await;
    assert!(second.is_quiet().await, "the first one has all the memory");
    first.write("x").await;
    first.expect(OK).await;
    second.expect(OK).await;
}

/// Large ones of one site take turns, and small ones never wait for them.
#[tokio::test]
async fn slow_or_held_uploads_do_not_stop_others() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.localhost"], &[]).await;
    let port = server.port;
    let started = "Transfer-Encoding: chunked\r\n\r\n1\r\na\r\n";
    let small = "Content-Length: 2\r\n\r\nhi";
    let mut slow = Vec::new();
    for _ in 0..3 {
        let mut tab = world.browser().await;
        tab.write(post("b.localhost", port, started)).await;
        slow.push(tab);
    }
    for host in ["b.localhost", "c.localhost"] {
        let mut tab = world.browser().await;
        tab.write(post(host, port, small)).await;
        assert!(tab.answer_within(10).await.is_some(), "{host}");
    }

    world.hold(REQUESTS);
    for _ in 0..3 {
        let mut tab = world.browser().await;
        tab.write(post("a.localhost", port, &format!("{started}0\r\n\r\n")))
            .await;
        slow.push(tab);
    }
    let intercept = world.proxy.intercept();
    eventually(|| (intercept.waiting().len() == 3).then_some(())).await;
}

#[tokio::test]
async fn programs_without_the_password_cannot_keep_the_browser_out() {
    let server = Server::answering(OK).await;
    let world = Plan::new(&["a.localhost"], &[])
        .change(|settings| {
            settings.limits.connections = 4;
            settings.credential = Some(secret(b"n:p"));
        })
        .start()
        .await;
    let mut silent = Vec::new();
    for _ in 0..3 {
        silent.push(world.browser().await);
    }
    let host = format!("a.localhost:{}", server.port);
    let password = format!("Proxy-Authorization: Basic {}", STANDARD.encode("n:p"));
    let mut tab = world.browser().await;
    tab.write(format!(
        "GET http://{host}/ HTTP/1.1\r\nHost: {host}\r\n{password}\r\n\r\n"
    ))
    .await;
    assert!(tab.answer_within(19).await.unwrap().contains(" 200 "));
    tab.expect("ok").await;
    // A signed-in connection may rest for longer than the time to sign in.
    tokio::time::sleep(Duration::from_secs(6)).await;
    assert!(tab.is_quiet().await);
}

/// They would each hold one place and wait for another one if both came from the same count.
#[tokio::test]
async fn clients_that_sign_in_together_all_get_a_place() {
    let server = Server::answering(OK).await;
    let world = Plan::new(&["a.localhost"], &[])
        .change(|settings| {
            settings.limits.connections = 4;
            settings.credential = Some(secret(b"n:p"));
        })
        .start()
        .await;
    let password = format!("Proxy-Authorization: Basic {}", STANDARD.encode("n:p"));
    let mut tabs = Vec::new();
    for _ in 0..4 {
        tabs.push(world.browser().await);
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    for (name, tab) in ["a", "a", "b", "b"].into_iter().zip(&mut tabs) {
        let host = format!("{name}.localhost:{}", server.port);
        tab.write(format!(
            "GET http://{host}/ HTTP/1.1\r\nHost: {host}\r\n{password}\r\n\r\n"
        ))
        .await;
    }
    for tab in &mut tabs {
        assert!(tab.answer_within(4).await.unwrap().contains(" 200 "));
    }
}

#[tokio::test]
async fn one_site_cannot_use_every_connection() {
    let silent = Server::run(None, |mut peer| async move { peer.wait_for_close().await }).await;
    let server = Server::answering(OK).await;
    let world = Plan::new(&["a.localhost"], &[])
        .change(|settings| settings.limits.connections = 4)
        .start()
        .await;
    let mut tunnels = Vec::new();
    for _ in 0..2 {
        tunnels.push(
            world
                .tunnel(&format!("x.evil.localhost:{}", silent.port))
                .await,
        );
    }
    let mut tab = world.browser().await;
    tab.write("CONNECT y.evil.localhost:443 HTTP/1.1\r\n\r\n")
        .await;
    assert!(tab.rest_text().await.contains(Problem::Busy.next_step()));
    let mut tab = world.browser().await;
    tab.write(get("b.localhost", server.port, "/")).await;
    tab.expect(OK).await;
}
