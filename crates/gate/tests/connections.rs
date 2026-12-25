//! Tests with real sockets. They check what a server receives, not only what the gate reports.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::disallowed_types,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::unwrap_used,
    reason = "test helpers run their own loopback servers and may fail loudly"
)]

use std::{
    io,
    net::IpAddr,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use rawbyte_core::Timestamp;
use rawbyte_gate::{
    Block, ConnectionClass, Gate, GateError, Host, LimitError, Limits, Resolve, Scheme, Scope,
    Target, connect::Lookup,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    time::timeout,
};

const FAST: Limits = Limits {
    per_second: 1_000_000,
    at_once: 1000,
    budget: None,
};
const WAIT: Duration = Duration::from_secs(5);

/// Returns the next answer on each lookup and repeats the last one.
struct Answers {
    list: Vec<Vec<IpAddr>>,
    asked: Arc<AtomicUsize>,
}

impl Resolve for Answers {
    fn resolve<'a>(&'a self, _: &'a str) -> Lookup<'a> {
        let index = self.asked.fetch_add(1, Ordering::SeqCst);
        let answer = self.list[index.min(self.list.len() - 1)].clone();
        Box::pin(async move { Ok(answer) })
    }
}

struct Never;

impl Resolve for Never {
    fn resolve<'a>(&'a self, name: &'a str) -> Lookup<'a> {
        panic!("looked up {name}");
    }
}

fn scope(include: &[&str], exclude: &[&str]) -> Scope {
    let rules = |list: &[&str]| list.iter().map(|rule| rule.parse().unwrap()).collect();
    Scope::new(rules(include), rules(exclude), None)
}

fn target(host: &str, port: u16) -> Target {
    Target {
        scheme: Scheme::Http,
        host: Host::parse(host).unwrap(),
        port,
    }
}

async fn server() -> (TcpListener, u16) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    (listener, port)
}

async fn assert_no_connection(listener: &TcpListener) {
    let accepted = timeout(Duration::from_millis(150), listener.accept()).await;
    assert!(accepted.is_err(), "a connection reached the server");
}

#[tokio::test]
async fn an_allowed_connection_carries_data() {
    let (listener, port) = server().await;
    let gate = Gate::new(scope(&["127.0.0.1"], &[]), FAST, false, Never);
    let mut client = gate
        .connect(ConnectionClass::Target, &target("127.0.0.1", port))
        .await
        .unwrap();
    let (mut accepted, _) = listener.accept().await.unwrap();
    client.write_all(b"ping").await.unwrap();
    let mut buffer = [0; 4];
    accepted.read_exact(&mut buffer).await.unwrap();
    assert_eq!(&buffer, b"ping");
    accepted.write_all(b"pong").await.unwrap();
    client.read_exact(&mut buffer).await.unwrap();
    assert_eq!(&buffer, b"pong");
    assert_eq!(gate.open_connections(), 1);
    drop(client);
    assert_eq!(gate.open_connections(), 0);
}

#[tokio::test]
async fn out_of_scope_names_are_never_looked_up() {
    let gate = Gate::new(scope(&["a.test"], &[]), FAST, false, Never);
    let error = gate
        .connect(ConnectionClass::Target, &target("b.test", 80))
        .await
        .unwrap_err();
    assert!(matches!(error, GateError::Blocked(Block::NotIncluded)));
}

#[tokio::test]
async fn a_name_that_points_to_this_machine_is_blocked() {
    let (listener, port) = server().await;
    for answer in [
        vec!["127.0.0.1".parse().unwrap()],
        vec!["::ffff:127.0.0.1".parse().unwrap()],
        // One acceptable address does not excuse the other.
        vec!["8.8.8.8".parse().unwrap(), "127.0.0.1".parse().unwrap()],
    ] {
        let resolver = Answers {
            list: vec![answer],
            asked: Arc::default(),
        };
        let gate = Gate::new(scope(&["a.test"], &[]), FAST, false, resolver);
        let error = gate
            .connect(ConnectionClass::Target, &target("a.test", port))
            .await
            .unwrap_err();
        assert!(matches!(
            error,
            GateError::Blocked(Block::SpecialAddress { .. })
        ));
    }
    assert_no_connection(&listener).await;
}

#[tokio::test]
async fn a_changing_dns_answer_cannot_redirect_a_checked_connection() {
    let (listener, port) = server().await;
    let asked = Arc::new(AtomicUsize::new(0));
    let resolver = Answers {
        list: vec![
            vec!["127.0.0.1".parse().unwrap()],
            vec!["127.0.0.2".parse().unwrap()],
        ],
        asked: Arc::clone(&asked),
    };
    let gate = Gate::new(scope(&["a.test", "127.0.0.1"], &[]), FAST, false, resolver);
    let stream = gate
        .connect(ConnectionClass::Target, &target("a.test", port))
        .await
        .unwrap();
    assert_eq!(
        asked.load(Ordering::SeqCst),
        1,
        "the name was looked up again"
    );
    assert_eq!(
        stream.address().ip(),
        "127.0.0.1".parse::<IpAddr>().unwrap()
    );
    listener.accept().await.unwrap();

    // The next connection is a new decision, and the changed answer is refused.
    let second = gate
        .connect(ConnectionClass::Target, &target("a.test", port))
        .await;
    assert!(matches!(
        second,
        Err(GateError::Blocked(Block::SpecialAddress { .. }))
    ));
}

#[tokio::test]
async fn stop_closes_open_sockets_and_wakes_readers() {
    let (listener, port) = server().await;
    let gate = Gate::new(scope(&["127.0.0.1"], &[]), FAST, false, Never);
    let mut client = gate
        .connect(ConnectionClass::Target, &target("127.0.0.1", port))
        .await
        .unwrap();
    let (mut accepted, _) = listener.accept().await.unwrap();
    let reader = tokio::spawn(async move { client.read_u8().await });
    tokio::time::sleep(Duration::from_millis(50)).await;

    let started = Instant::now();
    assert_eq!(gate.stop(), 1);
    let stopped_in = started.elapsed();

    let error = timeout(WAIT, reader).await.unwrap().unwrap().unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::ConnectionAborted);
    let seen = timeout(WAIT, accepted.read_u8()).await.unwrap();
    assert!(seen.is_err(), "the server's side is still open");
    assert!(stopped_in < Duration::from_millis(100), "{stopped_in:?}");

    let refused = gate
        .connect(ConnectionClass::Target, &target("127.0.0.1", port))
        .await;
    assert!(matches!(refused, Err(GateError::Stopped)));
    assert_no_connection(&listener).await;
    gate.resume();
    assert!(
        gate.connect(ConnectionClass::Target, &target("127.0.0.1", port))
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn stop_discards_data_that_is_waiting_to_be_sent() {
    let (listener, port) = server().await;
    let gate = Gate::new(scope(&["127.0.0.1"], &[]), FAST, false, Never);
    let mut client = gate
        .connect(ConnectionClass::Target, &target("127.0.0.1", port))
        .await
        .unwrap();
    let (mut accepted, _) = listener.accept().await.unwrap();
    // The server reads nothing yet, so the send buffers fill up.
    let chunk = vec![7; 64 * 1024];
    let mut queued = 0;
    while let Ok(Ok(count)) = timeout(Duration::from_millis(100), client.write(&chunk)).await {
        queued += count;
    }
    gate.stop();
    let mut received = 0;
    let mut buffer = vec![0; 64 * 1024];
    while let Ok(count @ 1..) = timeout(WAIT, accepted.read(&mut buffer)).await.unwrap() {
        received += count;
    }
    assert!(
        received < queued,
        "{received} of {queued} queued bytes arrived"
    );
}

#[tokio::test]
async fn narrowing_the_scope_closes_only_what_it_excludes() {
    let (listener, port) = server().await;
    let gate = Gate::new(scope(&["127.0.0.0/8"], &[]), FAST, false, Never);
    let here = target("127.0.0.1", port);
    let mut client = gate.connect(ConnectionClass::Target, &here).await.unwrap();
    let mut browsing = gate
        .connect(ConnectionClass::UserBrowsing, &here)
        .await
        .unwrap();
    let _first = listener.accept().await.unwrap();
    let _second = listener.accept().await.unwrap();

    assert_eq!(gate.set_scope(scope(&["127.0.0.0/8"], &["127.0.0.1"])), 1);
    let error = client.write_all(b"x").await.unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::ConnectionAborted);
    browsing.write_all(b"x").await.unwrap();
}

#[tokio::test]
async fn an_expired_scope_closes_connections() {
    let (listener, port) = server().await;
    let soon = Timestamp::now().saturating_add(Duration::from_millis(400));
    let scope = Scope::new(vec!["127.0.0.1".parse().unwrap()], vec![], Some(soon));
    let gate = Gate::new(scope, FAST, false, Never);
    let _client = gate
        .connect(ConnectionClass::Target, &target("127.0.0.1", port))
        .await
        .unwrap();
    let _accepted = listener.accept().await.unwrap();
    assert_eq!(gate.enforce_expiry(), 0);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(gate.enforce_expiry(), 1);
}

#[tokio::test]
async fn browsing_may_leave_scope_but_tools_may_not() {
    let (listener, port) = server().await;
    let gate = Gate::new(Scope::default(), FAST, false, Never);
    let here = target("127.0.0.1", port);
    assert!(gate.connect(ConnectionClass::Target, &here).await.is_err());
    assert_no_connection(&listener).await;
    assert!(
        gate.connect(ConnectionClass::UserBrowsing, &here)
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn own_listeners_are_never_a_target() {
    let (listener, port) = server().await;
    let gate = Gate::new(scope(&["127.0.0.0/8", "[::]"], &[]), FAST, false, Never);
    gate.protect_port(port);
    for class in [ConnectionClass::Target, ConnectionClass::UserBrowsing] {
        for host in ["127.0.0.1", "2130706433", "127.0.0.2", "[::]"] {
            let result = gate.connect(class, &target(host, port)).await;
            assert!(matches!(result, Err(GateError::OwnListener)), "{host}");
        }
    }
    assert_no_connection(&listener).await;
}

#[tokio::test]
async fn failed_connections_count_against_the_budget() {
    let (listener, port) = server().await;
    drop(listener);
    let limits = Limits {
        budget: Some(1),
        ..FAST
    };
    let gate = Gate::new(scope(&["127.0.0.1"], &[]), limits, false, Never);
    let here = target("127.0.0.1", port);
    assert!(matches!(
        gate.connect(ConnectionClass::Target, &here).await,
        Err(GateError::Connect(_))
    ));
    assert!(matches!(
        gate.connect(ConnectionClass::Target, &here).await,
        Err(GateError::Limit(LimitError::Budget))
    ));
}
