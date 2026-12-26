//! Plain HTTP/1.1 in scope: the same bytes everywhere, and no message in two readings.

use std::{sync::Arc, time::Duration};

use rawbyte_core::Actor;
use rawbyte_gate::{Host, ProxyProtocol, Upstream};
use rawbyte_proxy::{Outcome, Part, Problem};
use tokio::{sync::Notify, time::sleep};

use crate::support::{OK, Plan, Server, World, eventually, get, short, soon};

#[tokio::test]
async fn the_browser_the_record_and_the_server_agree_on_every_byte() {
    let answer = "HTTP/1.1 200 Fine  \r\nx-ONE:  a \r\nX-One:b\r\ncontent-LENGTH: 3\r\n\r\nabc";
    let server = Server::answering(answer).await;
    let world = World::new(&["a.localhost"], &[]).await;
    let port = server.port;
    let rest = format!(
        "x-odd!:  two  spaces \r\nHOST:   a.localhost:{port}\r\nCookie: a=1\r\ncookie:b=2\r\nEmpty:\r\nContent-length: 5\r\n\r\nhello"
    );
    let mut tab = world.browser().await;
    tab.write(format!(
        "POST http://a.localhost:{port}/%7e/../x?q=%zz&&#1 HTTP/1.1\r\n{rest}"
    ))
    .await;
    assert!(tab.rest_text().await.starts_with("HTTP/1.1 400"));

    let mut tab = world.browser().await;
    tab.write(format!(
        "POST http://a.localhost:{port}/%7e/x?q=%zz&& HTTP/1.1\r\nProxy-Connection: keep-alive\r\n{rest}"
    ))
    .await;
    tab.expect(answer).await;
    let sent = format!("POST /%7e/x?q=%zz&& HTTP/1.1\r\n{rest}");
    assert_eq!(server.log.text(), sent);
    let records = world.notes.finished(1).await;
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].text(Part::Received), sent);
    assert_eq!(records[0].text(Part::Sent), "", "nothing was changed");
    assert_eq!(records[0].text(Part::Response), answer);
    assert_eq!(records[0].text(Part::Delivered), "");
    assert_eq!(records[0].ending().outcome, Outcome::Complete);
    assert_eq!(records[0].ending().status, Some(200));
    assert!(world.notes.facts().is_empty());
}

#[tokio::test]
async fn pipelined_requests_are_answered_in_order_on_one_connection() {
    let server = Server::run(None, |mut peer| async move {
        while let Some(request) = peer.request().await {
            let path = request.split(' ').nth(1).unwrap().to_owned();
            // The first one is the slowest.
            sleep(Duration::from_millis(if path == "/1" { 200 } else { 0 })).await;
            let answer = format!("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{path}");
            peer.write(answer).await;
        }
    })
    .await;
    let world = World::new(&["a.localhost"], &[]).await;
    let mut tab = world.browser().await;
    let all: String = (1..=3)
        .map(|n| get("a.localhost", server.port, &format!("/{n}")))
        .collect();
    tab.write(all).await;
    for n in 1..=3 {
        tab.expect(format!("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n/{n}"))
            .await;
    }
    assert!(tab.is_quiet().await);
    assert_eq!(server.log.connections(), 1, "the connection is used again");
    let expected: String = (1..=3)
        .map(|n| short("a.localhost", server.port, &format!("/{n}")))
        .collect();
    assert_eq!(server.log.text(), expected);
}

#[tokio::test]
async fn chunks_and_trailers_pass_unchanged_in_both_directions() {
    let answer = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3;ext=1\r\nabc\r\n0\r\nX-Sum: 1\r\n\r\n";
    let server = Server::answering(answer).await;
    let world = World::new(&["a.localhost"], &[]).await;
    let mut tab = world.browser().await;
    let port = server.port;
    let rest = format!(
        "Host: a.localhost:{port}\r\nExpect: 100-continue\r\nTransfer-Encoding: chunked\r\n\r\n"
    );
    tab.write(format!("PUT http://a.localhost:{port}/ HTTP/1.1\r\n{rest}"))
        .await;
    tab.expect("HTTP/1.1 100 Continue\r\n\r\n").await;
    let body = "5;a\r\nhello\r\n0\r\nT: 2\r\n\r\n";
    tab.write(body).await;
    tab.expect(answer).await;
    assert_eq!(server.log.text(), format!("PUT / HTTP/1.1\r\n{rest}{body}"));
    tab.write(get("a.localhost", port, "/2")).await;
    tab.expect(answer).await;
}

#[tokio::test]
async fn a_request_with_two_readings_never_leaves() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.localhost"], &[]).await;
    let port = server.port;
    let chunked = "Transfer-Encoding: chunked\r\n";
    let mut sent = 0;
    for name in ["a.localhost", "b.localhost"] {
        let hidden = format!("GET /hidden HTTP/1.1\r\nHost: {name}:{port}\r\n\r\n");
        for (version, lines) in [
            (
                "1.1",
                format!("Content-Length: 5\r\n{chunked}\r\n0\r\n\r\n"),
            ),
            (
                "1.1",
                "Content-Length: 0\r\nContent-Length: 5\r\n\r\n".into(),
            ),
            ("1.1", "Content-Length: +0\r\n\r\n".into()),
            ("1.1", "Content-Length: 0x0\r\n\r\n".into()),
            ("1.1", " Content-Length: 0\r\n\r\n".into()),
            (
                "1.1",
                format!("Content_Length: 5\r\n{chunked}\r\n0\r\n\r\n"),
            ),
            ("1.0", format!("{chunked}\r\n0\r\n\r\n")),
            ("1.1", "Transfer-Encoding: xchunked\r\n\r\n".into()),
            ("1.1", "Transfer-Encoding: \x0bchunked\r\n\r\n".into()),
            ("1.1", format!("{chunked}Transfer-Encoding: x\r\n\r\n")),
            ("1.1", "Transfer-Encoding : chunked\r\n\r\n0\r\n\r\n".into()),
            ("1.1", "X: a\n\r\n".into()),
            ("1.1", format!("X: a\r{chunked}\r\n")),
            ("1.1", format!("X: a\r\n {chunked}\r\n")),
            ("1.1", format!("{chunked}\r\n5\nhello\n0\n\n")),
            ("1.1", format!("{chunked}\r\n-1\r\n\r\n")),
            ("1.1", format!("{chunked}\r\n0x1\r\na\r\n0\r\n\r\n")),
            ("1.1", format!("{chunked}\r\n1;a\nb\r\na\r\n0\r\n\r\n")),
            ("1.1", format!("{chunked}\r\n10000000000000001\r\na\r\n")),
            ("1.1", format!("{chunked}\r\n1\r\nab\r\n0\r\n\r\n")),
        ] {
            let mut tab = world.browser().await;
            tab.write(format!(
                "POST http://{name}:{port}/ HTTP/{version}\r\nHost: {name}:{port}\r\n{lines}{hidden}"
            ))
            .await;
            let answer = tab.rest_text().await;
            assert!(
                answer.starts_with("HTTP/1.1 400"),
                "{name} {lines:?}: {answer}"
            );
            assert_eq!(answer.matches("HTTP/1.1").count(), 1, "{lines:?}");
            sent += 1;
        }
    }
    assert_eq!(server.log.connections(), 0);
    let problems = world.notes.problems();
    assert_eq!(problems.len(), sent);
    assert!(
        problems
            .iter()
            .all(|problem| matches!(problem, Problem::Malformed(_)))
    );
}

#[tokio::test]
async fn the_client_checks_every_receiver_of_a_captured_request() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.localhost"], &["a.localhost/private"]).await;
    let port = server.port;
    for lines in [
        format!("Host: other.localhost:{port}\r\n"),
        format!("Host: a.localhost:{port}\r\nX-Forwarded-Host: other.localhost\r\n"),
        format!("Host: a.localhost:{port}\r\nX-Original-URL: /private\r\n"),
    ] {
        let mut tab = world.browser().await;
        tab.write(format!(
            "GET http://a.localhost:{port}/ HTTP/1.1\r\n{lines}\r\n"
        ))
        .await;
        let answer = tab.rest_text().await;
        assert!(answer.starts_with("HTTP/1.1 403"), "{lines:?}: {answer}");
    }
    assert_eq!(server.log.connections(), 0);
    let records = world.notes.finished(3).await;
    for record in records {
        assert_eq!(record.ending().outcome, Outcome::Failed);
        let failure = record.ending().failure.clone().unwrap();
        assert_eq!(failure.problem, Problem::Outside);
    }
}

#[tokio::test]
async fn an_unclear_answer_ends_the_connection() {
    for (answer, is_kept) in [
        ("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok", true),
        ("HTTP/1.1 204 No\r\n\r\n", true),
        ("HTTP/1.1 200 OK\nContent-Length: 2\n\nok", false),
        (
            "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nContent-Length: 2\r\n\r\nok",
            false,
        ),
        (
            "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 2\r\n\r\nok",
            false,
        ),
        ("HTTP/1.0 200 OK\r\nContent-Length: 2\r\n\r\nok", false),
    ] {
        let server = Server::answering(answer).await;
        let world = World::new(&["a.localhost"], &[]).await;
        let mut tab = world.browser().await;
        tab.write(get("a.localhost", server.port, "/")).await;
        tab.expect(answer).await;
        if is_kept {
            assert!(tab.is_quiet().await, "{answer:?}");
        } else {
            assert_eq!(tab.rest().await, b"", "{answer:?}");
        }
    }
}

#[tokio::test]
async fn bytes_behind_an_answer_never_reach_the_next_request() {
    let poison = "HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\npoison";
    let server = Server::answering(format!("{OK}{poison}")).await;
    let world = World::new(&["a.localhost"], &[]).await;
    let mut tab = world.browser().await;
    for _ in 0..3 {
        tab.write(get("a.localhost", server.port, "/")).await;
        tab.expect(OK).await;
        assert!(tab.is_quiet().await);
    }
    assert_eq!(server.log.connections(), 3);
}

#[tokio::test]
async fn an_answer_without_a_head_arrives_as_it_is() {
    let server = Server::run(None, |mut peer| async move {
        peer.request().await;
        peer.write("just text").await;
    })
    .await;
    let world = World::new(&["a.localhost"], &[]).await;
    let mut tab = world.browser().await;
    tab.write(get("a.localhost", server.port, "/")).await;
    assert_eq!(tab.rest_text().await, "just text");
}

#[tokio::test]
async fn a_cut_answer_is_not_presented_as_complete() {
    let server = Server::run(None, |mut peer| async move {
        peer.request().await;
        peer.write("HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nhalf")
            .await;
    })
    .await;
    let world = World::new(&["a.localhost"], &[]).await;
    let mut tab = world.browser().await;
    tab.write(get("a.localhost", server.port, "/")).await;
    assert!(tab.rest_text().await.ends_with("\r\n\r\nhalf"));
    let records = world.notes.finished(1).await;
    assert_eq!(records[0].ending().outcome, Outcome::Interrupted);
    assert_eq!(
        records[0].ending().failure.clone().unwrap().problem,
        Problem::Closed
    );
}

#[tokio::test]
async fn an_unknown_upgrade_never_becomes_a_hidden_tunnel() {
    let server = Server::answering(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: h2c\r\nConnection: Upgrade\r\n\r\n",
    )
    .await;
    let world = World::new(&["a.localhost"], &[]).await;
    let port = server.port;
    for asked in ["h2c", "websocket"] {
        let mut tab = world.browser().await;
        tab.write(format!(
            "GET http://a.localhost:{port}/ HTTP/1.1\r\nHost: a.localhost:{port}\r\nUpgrade: {asked}\r\nConnection: Upgrade\r\n\r\n"
        ))
        .await;
        let answer = tab.rest_text().await;
        assert!(answer.starts_with("HTTP/1.1 502"), "{asked}: {answer}");
    }
}

#[tokio::test]
async fn interim_answers_and_events_arrive_at_once() {
    let next = Arc::new(Notify::new());
    let waiting = Arc::clone(&next);
    let server = Server::run(None, move |mut peer| {
        let next = Arc::clone(&waiting);
        async move {
            peer.request().await;
            peer.write("HTTP/1.1 103 Early Hints\r\nLink: </a>\r\n\r\n")
                .await;
            next.notified().await;
            peer.write("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\ndata: 1\n\n")
                .await;
            next.notified().await;
            peer.write("data: 2\n\n").await;
        }
    })
    .await;
    let world = World::new(&["a.localhost"], &[]).await;
    let mut tab = world.browser().await;
    tab.write(get("a.localhost", server.port, "/")).await;
    tab.expect("HTTP/1.1 103 Early Hints\r\nLink: </a>\r\n\r\n")
        .await;
    next.notify_one();
    tab.head().await;
    tab.expect("data: 1\n\n").await;
    next.notify_one();
    assert_eq!(tab.rest_text().await, "data: 2\n\n");
    let records = world.notes.finished(1).await;
    assert_eq!(records[0].ending().outcome, Outcome::Complete);
}

#[tokio::test]
async fn a_browser_that_leaves_ends_the_request_at_the_server() {
    let ended = Arc::new(Notify::new());
    let seen = Arc::clone(&ended);
    let server = Server::run(None, move |mut peer| {
        let ended = Arc::clone(&seen);
        async move {
            peer.request().await;
            peer.wait_for_close().await;
            ended.notify_one();
        }
    })
    .await;
    let world = World::new(&["a.localhost"], &[]).await;
    let mut tab = world.browser().await;
    tab.write(get("a.localhost", server.port, "/")).await;
    eventually(|| (server.log.connections() == 1).then_some(())).await;
    drop(tab);
    soon(ended.notified()).await;
    let records = world.notes.finished(1).await;
    assert_eq!(records[0].ending().outcome, Outcome::Interrupted);
    eventually(|| (world.gate.open_connections() == 0).then_some(())).await;
}

#[tokio::test]
async fn a_stale_connection_is_left_to_the_browser() {
    let server = Server::run(None, |mut peer| async move {
        if peer.request().await.is_some() {
            peer.write(OK).await;
            // The next request arrives, and the connection ends without an answer.
            peer.request().await;
        }
    })
    .await;
    let world = World::new(&["a.localhost"], &[]).await;
    let mut tab = world.browser().await;
    tab.write(get("a.localhost", server.port, "/1")).await;
    tab.expect(OK).await;
    tab.write(get("a.localhost", server.port, "/2")).await;
    assert_eq!(tab.rest_text().await, "");
    let received = server.log.text();
    assert_eq!(received.matches("/2 ").count(), 1, "it was sent once");
}

#[tokio::test]
async fn failures_name_their_cause_and_a_next_step() {
    let world = World::new(&["a.localhost", "missing.localhost"], &[]).await;
    for (host, status, problem) in [
        ("missing.localhost", "502", Problem::Lookup),
        ("a.localhost", "502", Problem::Refused),
    ] {
        let mut tab = world.browser().await;
        // Nothing listens on port 1.
        tab.write(get(host, 1, "/secret-path")).await;
        let answer = tab.rest_text().await;
        assert!(
            answer.starts_with(&format!("HTTP/1.1 {status}")),
            "{answer}"
        );
        assert!(answer.contains(problem.next_step()), "{answer}");
        assert!(!answer.contains("secret-path"), "{answer}");
        assert!(world.notes.problems().contains(&problem));
    }
}

#[tokio::test]
async fn too_large_requests_are_refused() {
    let server = Server::answering(OK).await;
    let world = Plan::new(&["a.localhost"], &[])
        .change(|settings| {
            settings.limits.request_bytes = 1000;
            settings.limits.head_bytes = 2000;
            // Larger bodies would be sent while they arrive.
            settings.limits.upload_bytes = 0;
        })
        .start()
        .await;
    let port = server.port;
    let start = format!("POST http://a.localhost:{port}/ HTTP/1.1\r\nHost: a.localhost:{port}\r\n");
    let chunk = format!("400\r\n{}\r\n", "a".repeat(1024));
    for (request, status) in [
        (format!("{start}Content-Length: 1001\r\n\r\n"), 413),
        (
            format!("{start}Transfer-Encoding: chunked\r\n\r\n{chunk}"),
            413,
        ),
        (format!("{start}X: {}", "a".repeat(3000)), 431),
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

/// An event stream goes on for hours.
#[tokio::test]
async fn an_answer_ends_when_its_host_leaves_the_scope() {
    let more = Arc::new(Notify::new());
    let wait = Arc::clone(&more);
    let server = Server::run(None, move |mut peer| {
        let wait = Arc::clone(&wait);
        async move {
            peer.request().await;
            peer.write("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\ndata: 1\n\n")
                .await;
            wait.notified().await;
            peer.write("data: private\n\n").await;
            peer.wait_for_close().await;
        }
    })
    .await;
    let world = World::new(&["a.localhost"], &[]).await;
    let mut tab = world.browser().await;
    tab.write(get("a.localhost", server.port, "/events")).await;
    tab.head().await;
    tab.expect("data: 1\n\n").await;
    world.set_scope(&["c.localhost"], &[]);
    more.notify_one();
    assert_eq!(tab.rest_text().await, "");
    let records = world.notes.finished(1).await;
    let text = records[0].text(Part::Response);
    assert!(text.ends_with("data: 1\n\n"), "{text}");
    let failure = records[0].ending().failure.clone();
    assert_eq!(failure.unwrap().problem, Problem::Outside);
}

#[tokio::test]
async fn a_strange_answer_never_becomes_the_next_one() {
    let bank = Server::answering(OK).await;
    let spoof = "HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nspoof";
    for head in [
        "204 No\r\nContent-Length: 43",
        "304 No\r\nTransfer-Encoding: chunked",
        "200 OK\r\nContent-Length: 0",
        "200 OK\r\nContent-Length: 0\r\nContent-Length: 43",
        "200 OK\r\nContent-Length : 0",
        "200 OK\r\nTransfer-Encoding: chunked, x\r\nContent-Length: 0",
        "+20 OK\r\nContent-Length: 0",
        " 200 OK\r\nContent-Length: 0",
        "103 E\r\nContent-Length: 5\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 0",
    ] {
        for host in ["a.localhost", "b.localhost"] {
            let answer = format!("HTTP/1.1 {head}\r\n\r\n{spoof}").into_bytes();
            let evil = Server::run(None, move |mut peer| {
                let answer = answer.clone();
                async move {
                    peer.request().await;
                    peer.write(&answer).await;
                }
            })
            .await;
            let world = World::new(&["a.localhost"], &[]).await;
            let mut tab = world.browser().await;
            tab.write(get(host, evil.port, "/")).await;
            sleep(Duration::from_millis(100)).await;
            let next = "Host: bank.localhost\r\nConnection: close\r\n\r\n";
            let next = format!(
                "GET http://bank.localhost:{}/ HTTP/1.1\r\n{next}",
                bank.port
            );
            tab.try_write(next).await;
            let all = tab.rest_text().await;
            // The connection ended after the strange answer, or the bytes are gone.
            let has_next = all.contains("HTTP/1.1 400") || all.ends_with(OK);
            assert!(
                !(all.contains("spoof") && has_next),
                "{host} {head:?}: {all}"
            );
        }
    }
}

/// What an upstream proxy does wrong is not the fault of the site, and nothing goes around it.
#[tokio::test]
async fn a_failure_of_an_upstream_proxy_is_named() {
    let site = Server::answering(OK).await;
    let refusing = Server::answering("HTTP/1.1 407 No\r\n\r\n").await;
    let world = World::new(&["a.localhost"], &[]).await;
    let gone = {
        let server = Server::answering(OK).await;
        server.port
    };
    for (port, problem) in [
        (refusing.port, Problem::UpstreamSignIn),
        (gone, Problem::Upstream),
    ] {
        let here = Host::parse("127.0.0.1").unwrap();
        let upstream = Upstream::new(ProxyProtocol::Http, here, port);
        let control = &world.control;
        control.set_upstream(&Actor::User, Some(upstream)).unwrap();
        // In scope and outside, because both take the same way.
        for host in ["a.localhost", "b.localhost"] {
            let mut browser = world.browser().await;
            browser.write(get(host, site.port, "/")).await;
            let answer = browser.rest_text().await;
            assert!(answer.contains(problem.next_step()), "{host}: {answer}");
            assert_eq!(world.notes.problems().last(), Some(&problem));
        }
    }
    assert_eq!(site.log.connections(), 0);
}
