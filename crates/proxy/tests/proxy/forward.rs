//! Plain HTTP/1.1 in scope: the same bytes everywhere, and no message in two readings.

use std::{sync::Arc, time::Duration};

use rawbyte_proxy::{Outcome, Part, Problem};
use tokio::{sync::Notify, time::sleep};

use crate::support::{OK, Plan, Server, World, eventually, get, short, soon};

#[tokio::test]
async fn the_browser_the_record_and_the_server_agree_on_every_byte() {
    let answer = "HTTP/1.1 200 Fine  \r\nx-ONE:  a \r\nX-One:b\r\ncontent-LENGTH: 3\r\n\r\nabc";
    let server = Server::answering(answer).await;
    let world = World::new(&["a.test"], &[]).await;
    let port = server.port;
    let rest = format!(
        "x-odd!:  two  spaces \r\nHOST:   a.test:{port}\r\nCookie: a=1\r\ncookie:b=2\r\nEmpty:\r\nContent-length: 5\r\n\r\nhello"
    );
    let mut tab = world.browser().await;
    tab.write(format!(
        "POST http://a.test:{port}/%7e/../x?q=%zz&&#1 HTTP/1.1\r\n{rest}"
    ))
    .await;
    assert!(tab.rest_text().await.starts_with("HTTP/1.1 400"));

    let mut tab = world.browser().await;
    tab.write(format!(
        "POST http://a.test:{port}/%7e/x?q=%zz&& HTTP/1.1\r\nProxy-Connection: keep-alive\r\n{rest}"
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
    let world = World::new(&["a.test"], &[]).await;
    let mut tab = world.browser().await;
    let all: String = (1..=3)
        .map(|n| get("a.test", server.port, &format!("/{n}")))
        .collect();
    tab.write(all).await;
    for n in 1..=3 {
        tab.expect(format!("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n/{n}"))
            .await;
    }
    assert!(tab.is_quiet().await);
    assert_eq!(server.log.connections(), 1, "the connection is used again");
    let expected: String = (1..=3)
        .map(|n| short("a.test", server.port, &format!("/{n}")))
        .collect();
    assert_eq!(server.log.text(), expected);
}

#[tokio::test]
async fn chunks_and_trailers_pass_unchanged_in_both_directions() {
    let answer = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3;ext=1\r\nabc\r\n0\r\nX-Sum: 1\r\n\r\n";
    let server = Server::answering(answer).await;
    let world = World::new(&["a.test"], &[]).await;
    let mut tab = world.browser().await;
    let port = server.port;
    let rest = format!(
        "Host: a.test:{port}\r\nExpect: 100-continue\r\nTransfer-Encoding: chunked\r\n\r\n"
    );
    tab.write(format!("PUT http://a.test:{port}/ HTTP/1.1\r\n{rest}"))
        .await;
    tab.expect("HTTP/1.1 100 Continue\r\n\r\n").await;
    let body = "5;a\r\nhello\r\n0\r\nT: 2\r\n\r\n";
    tab.write(body).await;
    tab.expect(answer).await;
    assert_eq!(server.log.text(), format!("PUT / HTTP/1.1\r\n{rest}{body}"));
    tab.write(get("a.test", port, "/2")).await;
    tab.expect(answer).await;
}

#[tokio::test]
async fn a_request_with_two_readings_never_leaves() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.test"], &[]).await;
    let port = server.port;
    let host = format!("Host: a.test:{port}\r\n");
    let hidden = format!("GET /hidden HTTP/1.1\r\n{host}\r\n");
    for lines in [
        format!("{host}Content-Length: 5\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n{hidden}"),
        format!("{host}Content-Length: 0\r\nContent-Length: 5\r\n\r\n{hidden}"),
        format!("{host}Content_Length: 5\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n{hidden}"),
        format!("{host}Transfer-Encoding: xchunked\r\n\r\n{hidden}"),
        format!("{host}Transfer-Encoding: chunked\r\nTransfer-Encoding: x\r\n\r\n{hidden}"),
        format!("{host}Transfer-Encoding : chunked\r\n\r\n0\r\n\r\n{hidden}"),
        format!("{host}X: a\n\r\n{hidden}"),
        format!("{host}X: a\rTransfer-Encoding: chunked\r\n\r\n{hidden}"),
        format!("{host}X: a\r\n Transfer-Encoding: chunked\r\n\r\n{hidden}"),
        format!("{host}Transfer-Encoding: chunked\r\n\r\n5\nhello\n0\n\n{hidden}"),
        format!("{host}Transfer-Encoding: chunked\r\n\r\n-1\r\n\r\n{hidden}"),
    ] {
        let mut tab = world.browser().await;
        tab.write(format!("POST http://a.test:{port}/ HTTP/1.1\r\n{lines}"))
            .await;
        let answer = tab.rest_text().await;
        assert!(answer.starts_with("HTTP/1.1 400"), "{lines:?}: {answer}");
        assert_eq!(answer.matches("HTTP/1.1").count(), 1, "{lines:?}");
    }
    assert_eq!(server.log.connections(), 0);
    let problems = world.notes.problems();
    assert_eq!(problems.len(), 11);
    assert!(
        problems
            .iter()
            .all(|problem| matches!(problem, Problem::Malformed(_)))
    );
}

#[tokio::test]
async fn the_client_checks_every_receiver_of_a_captured_request() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.test"], &["a.test/private"]).await;
    let port = server.port;
    for lines in [
        format!("Host: other.test:{port}\r\n"),
        format!("Host: a.test:{port}\r\nX-Forwarded-Host: other.test\r\n"),
        format!("Host: a.test:{port}\r\nX-Original-URL: /private\r\n"),
    ] {
        let mut tab = world.browser().await;
        tab.write(format!("GET http://a.test:{port}/ HTTP/1.1\r\n{lines}\r\n"))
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
        let world = World::new(&["a.test"], &[]).await;
        let mut tab = world.browser().await;
        tab.write(get("a.test", server.port, "/")).await;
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
    let world = World::new(&["a.test"], &[]).await;
    let mut tab = world.browser().await;
    for _ in 0..3 {
        tab.write(get("a.test", server.port, "/")).await;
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
    let world = World::new(&["a.test"], &[]).await;
    let mut tab = world.browser().await;
    tab.write(get("a.test", server.port, "/")).await;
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
    let world = World::new(&["a.test"], &[]).await;
    let mut tab = world.browser().await;
    tab.write(get("a.test", server.port, "/")).await;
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
    let world = World::new(&["a.test"], &[]).await;
    let port = server.port;
    for asked in ["h2c", "websocket"] {
        let mut tab = world.browser().await;
        tab.write(format!(
            "GET http://a.test:{port}/ HTTP/1.1\r\nHost: a.test:{port}\r\nUpgrade: {asked}\r\nConnection: Upgrade\r\n\r\n"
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
    let world = World::new(&["a.test"], &[]).await;
    let mut tab = world.browser().await;
    tab.write(get("a.test", server.port, "/")).await;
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
    let world = World::new(&["a.test"], &[]).await;
    let mut tab = world.browser().await;
    tab.write(get("a.test", server.port, "/")).await;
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
    let world = World::new(&["a.test"], &[]).await;
    let mut tab = world.browser().await;
    tab.write(get("a.test", server.port, "/1")).await;
    tab.expect(OK).await;
    tab.write(get("a.test", server.port, "/2")).await;
    assert_eq!(tab.rest_text().await, "");
    let received = server.log.text();
    assert_eq!(received.matches("/2 ").count(), 1, "it was sent once");
}

#[tokio::test]
async fn failures_name_their_cause_and_a_next_step() {
    let world = World::new(&["a.test", "missing.test"], &[]).await;
    for (host, status, problem) in [
        ("missing.test", "502", Problem::Lookup),
        ("a.test", "502", Problem::Refused),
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
    let world = Plan::new(&["a.test"], &[])
        .change(|settings| {
            settings.limits.request_bytes = 1000;
            settings.limits.head_bytes = 2000;
        })
        .start()
        .await;
    let port = server.port;
    let start = format!("POST http://a.test:{port}/ HTTP/1.1\r\nHost: a.test:{port}\r\n");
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
