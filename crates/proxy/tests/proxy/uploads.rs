//! Bodies that are larger than the memory for them.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use rawbyte_proxy::{Outcome, Part, Problem, Settings, Source};

use crate::support::{
    Certificate, OK, Peer, Plan, REQUESTS, Server, World, eventually, post, soon,
};

/// Far less memory than any body in here needs.
fn small(settings: &mut Settings) {
    settings.limits.request_bytes = 64 * 1024;
    settings.limits.memory_bytes = 1024 * 1024;
}

const LARGE: usize = 24 * 1024 * 1024;

fn upload(port: u16, length: usize) -> String {
    let rest = format!("Content-Length: {length}\r\n\r\n");
    post("a.localhost", port, &rest)
}

/// Reads a head and this many bytes, and returns what the head said.
async fn receive(peer: &mut Peer, length: usize, count: &AtomicUsize) -> Option<String> {
    let mut bytes = Vec::new();
    let end = loop {
        bytes.extend(peer.read().await?);
        if let Some(end) = bytes.windows(4).position(|part| part == b"\r\n\r\n") {
            break end + 4;
        }
    };
    let mut found = bytes.len() - end;
    count.store(found, Ordering::SeqCst);
    while found < length {
        found += peer.read().await?.len();
        count.store(found, Ordering::SeqCst);
    }
    bytes.truncate(end);
    String::from_utf8(bytes).ok()
}

async fn receiver(length: usize) -> (Server, Arc<AtomicUsize>) {
    let count = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&count);
    let server =
        Server::run(None, move |mut peer| {
            let seen = Arc::clone(&seen);
            async move {
                while receive(&mut peer, length, &seen).await.is_some() && peer.write(OK).await {}
            }
        })
        .await;
    (server, count)
}

async fn world(plan: Plan) -> World {
    plan.change(small).start().await
}

#[tokio::test]
async fn a_body_larger_than_the_memory_passes_while_it_arrives() {
    let (server, count) = receiver(LARGE).await;
    let world = world(Plan::new(&["a.localhost"], &[])).await;
    let mut tab = world.browser().await;
    tab.write(upload(server.port, LARGE)).await;
    let part = vec![b'x'; 256 * 1024];
    for index in 0..LARGE / part.len() {
        if index == 4 {
            // The server has most of what was sent, long before the end.
            let sent = index * part.len();
            eventually(|| (count.load(Ordering::SeqCst) + 200_000 > sent).then_some(())).await;
        }
        soon(tab.write(&part)).await;
    }
    tab.expect(OK).await;
    // The browser's connection goes on with an ordinary request.
    tab.write(upload(server.port, 3) + "abc").await;
    let records = world.notes.finished(1).await;
    let received = records[0].bytes(Part::Received);
    let origin = format!("http://a.localhost:{}", server.port);
    let head = upload(server.port, LARGE).replacen(&origin, "", 1);
    assert!(received.starts_with(head.as_bytes()));
    assert_eq!(received.len(), head.len() + LARGE);
    let ending = records[0].ending();
    assert_eq!(ending.outcome, Outcome::Complete);
    assert!(ending.sent.unwrap().is_all());
    // Nothing else uses the connection of an upload.
    eventually(|| (server.log.connections() == 2).then_some(())).await;
}

#[tokio::test]
async fn an_answer_larger_than_the_memory_passes_while_it_arrives() {
    let server = Server::run(None, |mut peer| async move {
        peer.request().await;
        peer.write(format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {LARGE}\r\n\r\n"
        ))
        .await;
        let part = vec![b'y'; 256 * 1024];
        for _ in 0..LARGE / part.len() {
            if !peer.write(&part).await {
                return;
            }
        }
        peer.wait_for_close().await;
    })
    .await;
    let world = world(Plan::new(&["a.localhost"], &[]).change(|settings| {
        settings.limits.stored_bytes = 100_000;
    }))
    .await;
    let mut tab = world.browser().await;
    tab.write(crate::support::get("a.localhost", server.port, "/"))
        .await;
    tab.head().await;
    let mut left = LARGE;
    while left > 0 {
        let count = left.min(64 * 1024);
        assert!(tab.exactly(count).await.iter().all(|byte| *byte == b'y'));
        left -= count;
    }
    let record = &world.notes.finished(1).await[0];
    // What was not kept is named.
    let missing = u64::try_from(LARGE - 100_000).unwrap();
    assert_eq!(record.ending().not_stored, [(Part::Response, missing)]);
}

#[tokio::test]
async fn a_hidden_request_in_an_upload_never_leaves() {
    let length = 1024 * 1024;
    let (server, count) = receiver(length).await;
    let world = world(Plan::new(&["a.localhost"], &["a.localhost/admin"])).await;
    let mut tab = world.browser().await;
    tab.write(upload(server.port, length)).await;
    tab.write(vec![b'x'; 200_000]).await;
    eventually(|| (count.load(Ordering::SeqCst) > 150_000).then_some(())).await;
    let hidden = "\r\nGET /admin HTTP/1.1\r\nHost: a.localhost\r\n\r\n";
    tab.try_write(hidden).await;
    tab.try_write(vec![b'x'; 200_000]).await;
    let answer = tab.rest_text().await;
    assert!(answer.starts_with("HTTP/1.1 400"), "{answer}");
    let record = &world.notes.finished(1).await[0];
    let failure = record.ending().failure.clone().unwrap();
    assert_eq!(failure.problem, Problem::Unclear);
    assert!(!record.ending().sent.unwrap().is_all());
    let sent = server.log.text();
    assert_eq!(sent.matches("HTTP/1.1").count(), 1);
}

#[tokio::test]
async fn an_early_answer_ends_the_upload_and_its_connection() {
    let no = "HTTP/1.1 413 No\r\nContent-Length: 2\r\n\r\nno";
    let server = Server::run(None, move |mut peer| async move {
        peer.read().await;
        peer.write(no).await;
        peer.wait_for_close().await;
    })
    .await;
    let world = world(Plan::new(&["a.localhost"], &[])).await;
    let mut tab = world.browser().await;
    tab.write(upload(server.port, LARGE)).await;
    tab.write(vec![b'x'; 1000]).await;
    tab.expect(no).await;
    // What follows still belongs to the body, whatever it looks like.
    tab.try_write(crate::support::get("a.localhost", server.port, "/other"))
        .await;
    assert_eq!(tab.rest().await, b"");
    assert_eq!(world.notes.finished(1).await.len(), 1);
}

#[tokio::test]
async fn an_upload_ends_with_its_browser_its_scope_and_the_proxy() {
    let (server, count) = receiver(LARGE).await;
    for case in ["browser", "scope", "stop"] {
        count.store(0, Ordering::SeqCst);
        let world = world(Plan::new(&["a.localhost"], &[])).await;
        let mut tab = world.browser().await;
        tab.write(upload(server.port, LARGE)).await;
        tab.write(vec![b'x'; 200_000]).await;
        eventually(|| (count.load(Ordering::SeqCst) == 200_000).then_some(())).await;
        match case {
            "browser" => drop(tab),
            "scope" => {
                world.set_scope(&["b.localhost"], &[]);
                tab.try_write(vec![b'x'; 200_000]).await;
            }
            _ => {
                let _ = world.gate.stop();
            }
        }
        let record = world.notes.finished(1).await.remove(0);
        assert_ne!(record.ending().outcome, Outcome::Complete, "{case}");
        let sent = record.ending().sent.unwrap_or_default();
        assert!(!sent.is_all(), "{case}");
        assert_eq!(count.load(Ordering::SeqCst), 200_000, "{case}");
    }
}

#[tokio::test]
async fn what_cannot_be_checked_while_it_arrives_is_refused() {
    let server = Server::answering(OK).await;
    let world = world(Plan::new(&["a.localhost"], &[])).await;
    let port = server.port;
    let length = "Content-Length: 100000\r\n";
    let refused = async |world: &World, request: String, status: &str| {
        let mut tab = world.browser().await;
        tab.write(&request).await;
        tab.try_write(vec![b'x'; 70_000]).await;
        let answer = tab.rest_text().await;
        assert!(answer.starts_with(status), "{request}: {answer}");
    };
    // Outside the scope.
    let outside = post("b.localhost", port, &format!("{length}\r\n"));
    refused(&world, outside, "HTTP/1.1 413").await;
    // More than nine digits.
    let huge = post("a.localhost", port, "Content-Length: 1000000000\r\n\r\n");
    refused(&world, huge, "HTTP/1.1 413").await;
    // Without a length.
    let chunked = post(
        "a.localhost",
        port,
        "Transfer-Encoding: chunked\r\n\r\n20000\r\n",
    );
    refused(&world, chunked, "HTTP/1.1 413").await;
    // For another host.
    let other = format!("X-Forwarded-Host: b.localhost\r\n{length}\r\n");
    let other = post("a.localhost", port, &other);
    refused(&world, other, "HTTP/1.1 403").await;
    // Somebody wants to see it first.
    world.hold(REQUESTS);
    let held = post("a.localhost", port, &format!("{length}\r\n"));
    refused(&world, held, "HTTP/1.1 413").await;
    assert!(world.proxy.intercept().waiting().is_empty());
    assert_eq!(server.log.connections(), 0);
}

#[tokio::test]
async fn a_tool_uploads_over_tls_with_the_required_header() {
    let certificate = Certificate::new("a.localhost");
    let count = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&count);
    let config = certificate.server(&[b"http/1.1"]);
    let server = Server::run(Some(config), move |mut peer| {
        let seen = Arc::clone(&seen);
        async move {
            let head = receive(&mut peer, 300_000, &seen).await;
            assert!(head.unwrap().contains("\r\nX-Bug-Bounty: me\r\n"));
            peer.write(OK).await;
            peer.wait_for_close().await;
        }
    })
    .await;
    let mut plan = Plan::new(&["a.localhost"], &[])
        .trusting(&certificate)
        .change(|settings| settings.source = Source::Tool(rawbyte_gate::TestKind::Scan));
    let header = rawbyte_gate::RequiredHeader::new("X-Bug-Bounty", "me").unwrap();
    plan.scope = plan.scope.with_headers([header]);
    let world = world(plan).await;
    let mut tab = world
        .secure("a.localhost", server.port, &[b"http/1.1"])
        .await
        .tab;
    tab.write(format!(
        "PUT /x HTTP/1.1\r\nHost: a.localhost:{}\r\nExpect: 100-continue\r\nContent-Length: 300000\r\n\r\n",
        server.port
    ))
    .await;
    tab.expect("HTTP/1.1 100 Continue\r\n\r\n").await;
    tab.write(vec![0; 300_000]).await;
    tab.expect(OK).await;
    assert_eq!(count.load(Ordering::SeqCst), 300_000);
}
