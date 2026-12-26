//! Nothing passes without a record, and nothing piles up while the disk or the browser is slow.

use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use rawbyte_proxy::{Event, Outcome, Part, Problem};

use crate::support::{OK, Plan, REQUESTS, Server, World, eventually, get};

#[tokio::test]
async fn without_a_record_nothing_is_sent() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.localhost"], &[]).await;
    world.notes.fails_to_open.store(true, Ordering::SeqCst);
    let mut tab = world.browser().await;
    tab.write(get("a.localhost", server.port, "/")).await;
    let answer = tab.rest_text().await;
    assert!(answer.starts_with("HTTP/1.1 503"), "{answer}");
    assert_eq!(server.log.connections(), 0);
    assert_eq!(world.notes.problems(), [Problem::NotRecorded]);
}

#[tokio::test]
async fn a_request_that_cannot_be_kept_is_neither_held_nor_sent() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.localhost"], &[]).await;
    world.hold(REQUESTS);
    world.notes.fails_to_keep.store(true, Ordering::SeqCst);
    let mut tab = world.browser().await;
    tab.write(get("a.localhost", server.port, "/")).await;
    let answer = tab.rest_text().await;
    assert!(answer.starts_with("HTTP/1.1 503"), "{answer}");
    assert_eq!(server.log.connections(), 0);
    let records = world.notes.finished(1).await;
    assert_eq!(records[0].ending().outcome, Outcome::Failed);
    assert_eq!(world.notes.problems(), [Problem::NotRecorded]);
}

#[tokio::test]
async fn a_record_that_breaks_is_reported() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.localhost"], &[]).await;
    world.notes.fails_to_write.store(true, Ordering::SeqCst);
    let mut tab = world.browser().await;
    tab.write(get("a.localhost", server.port, "/")).await;
    tab.expect(OK).await;
    let records = world.notes.finished(1).await;
    let expected = Event::NotRecorded {
        number: records[0].opening.number,
        error: std::io::ErrorKind::StorageFull,
    };
    assert_eq!(world.notes.events(), [expected]);
}

#[tokio::test]
async fn a_large_body_is_cut_in_the_record_and_not_for_the_browser() {
    let body = vec![b'x'; 5_000_000];
    let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len());
    let server = Server::answering([head.as_bytes(), &body].concat()).await;
    let world = Plan::new(&["a.localhost"], &[])
        .change(|settings| settings.limits.stored_bytes = 1_000_000)
        .start()
        .await;
    let mut tab = world.browser().await;
    tab.write(get("a.localhost", server.port, "/")).await;
    assert_eq!(tab.head().await, head);
    assert_eq!(tab.exactly(body.len()).await, body);
    let records = world.notes.finished(1).await;
    assert_eq!(
        records[0].bytes(Part::Response).len(),
        head.len() + 1_000_000
    );
    let ending = records[0].ending();
    assert_eq!(ending.not_stored, [(Part::Response, 4_000_000)]);
    assert_eq!(ending.outcome, Outcome::Complete);
}

/// A server that sends without an end, and counts what it could send.
async fn endless() -> (Server, Arc<AtomicUsize>) {
    let sent = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&sent);
    let server = Server::run(None, move |mut peer| {
        let sent = Arc::clone(&counter);
        async move {
            peer.request().await;
            peer.write("HTTP/1.1 200 OK\r\n\r\n").await;
            let part = vec![b'x'; 64 * 1024];
            while peer.write(&part).await {
                sent.fetch_add(part.len(), Ordering::SeqCst);
            }
        }
    })
    .await;
    (server, sent)
}

/// Waits until the number no longer grows.
async fn settled(sent: &AtomicUsize) -> usize {
    let mut before = usize::MAX;
    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(200)).await;
        let now = sent.load(Ordering::SeqCst);
        if now == before {
            return now;
        }
        before = now;
    }
    panic!("the server is never slowed down");
}

/// What the operating system and one step of the client may hold.
const BUFFERS: usize = 32 * 1024 * 1024;

#[tokio::test]
async fn a_browser_that_does_not_read_slows_the_server_down() {
    let (server, sent) = endless().await;
    for host in ["a.localhost", "outside.localhost"] {
        let world = World::new(&["a.localhost"], &[]).await;
        let mut tab = world.browser().await;
        sent.store(0, Ordering::SeqCst);
        tab.write(get(host, server.port, "/")).await;
        let count = settled(&sent).await;
        assert!(count < BUFFERS, "{host}: {count}");
        drop(tab);
        eventually(|| (world.gate.open_connections() == 0).then_some(())).await;
    }
}

#[tokio::test]
async fn a_slow_disk_slows_the_server_down() {
    let (server, sent) = endless().await;
    let world = World::new(&["a.localhost"], &[]).await;
    *world.notes.delay.lock().unwrap() = Duration::from_secs(2);
    let mut tab = world.browser().await;
    tab.write(get("a.localhost", server.port, "/")).await;
    tab.head().await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let count = sent.load(Ordering::SeqCst);
    assert!(count < BUFFERS, "{count}");
}
