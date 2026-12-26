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
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use rawbyte_core::{Actor, Timestamp, id::RunId};
use rawbyte_gate::{
    Block, Browsing, Control, Day, Gate, GateError, GateStream, Header, Host, LimitError, Limits,
    Lookup, NotAPerson, ProxyProtocol, Query, ReducedChecks, RequiredHeader, Resolve, ResumeError,
    Scheme, Scope, Setup, SignIn, StartState, StopStore, Target, TestKind, TestingHours, Upstream,
    UpstreamProblem, Upstreams, Verdict, Way, Window,
};
use rawbyte_secrets::{AccessLog, AccessReason, Label, Secret};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    time::timeout,
};

const FAST: Limits = Limits {
    per_second: 1_000_000,
    at_once: 1000,
    connections: 1000,
    total_per_second: None,
    total_at_once: None,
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

type Action = Box<dyn FnOnce() + Send>;

/// Keeps the stopped state in memory, and can be told to fail.
#[derive(Clone, Default)]
struct Saved {
    value: Arc<Mutex<Option<bool>>>,
    fails: Arc<AtomicBool>,
    during_save: Arc<Mutex<Option<Action>>>,
}

impl StopStore for Saved {
    fn load(&self) -> io::Result<Option<bool>> {
        if self.fails.load(Ordering::SeqCst) {
            return Err(io::Error::other("damaged"));
        }
        Ok(*self.value.lock().unwrap())
    }

    fn save(&self, stopped: bool) -> io::Result<()> {
        let action = self.during_save.lock().unwrap().take();
        if let Some(action) = action {
            action();
        }
        if self.fails.load(Ordering::SeqCst) {
            return Err(io::Error::other("disk full"));
        }
        *self.value.lock().unwrap() = Some(stopped);
        Ok(())
    }
}

fn start(scope: Scope, limits: Limits, resolver: impl Resolve + 'static) -> (Gate, Control) {
    start_with(scope, limits, resolver, Saved::default())
}

fn start_with(
    scope: Scope,
    limits: Limits,
    resolver: impl Resolve + 'static,
    store: Saved,
) -> (Gate, Control) {
    Gate::start(Setup {
        scope,
        limits,
        resolver: Box::new(resolver),
        store: Box::new(store),
    })
    .unwrap()
}

async fn open(gate: &Gate, target: &Target) -> Result<GateStream, GateError> {
    gate.connect(target, TestKind::Manual).await
}

fn browsing_of(control: &Control) -> Browsing {
    control.take_browsing().unwrap()
}

fn agent() -> Actor {
    Actor::Agent { run: RunId::new() }
}

/// A raw connection. Most tests here are about connections, not about requests.
fn target(host: &str, port: u16) -> Target {
    Target {
        scheme: Scheme::Tcp,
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
    let (gate, _control) = start(scope(&["127.0.0.1"], &[]), FAST, Never);
    let mut client = open(&gate, &target("127.0.0.1", port)).await.unwrap();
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
    let (gate, _control) = start(scope(&["a.test"], &[]), FAST, Never);
    let error = open(&gate, &target("b.test", 80)).await.unwrap_err();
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
        let (gate, _control) = start(scope(&["a.test"], &[]), FAST, resolver);
        let error = open(&gate, &target("a.test", port)).await.unwrap_err();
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
    let (gate, _control) = start(scope(&["a.test", "127.0.0.1"], &[]), FAST, resolver);
    let stream = open(&gate, &target("a.test", port)).await.unwrap();
    assert_eq!(
        asked.load(Ordering::SeqCst),
        1,
        "the name was looked up again"
    );
    assert_eq!(stream.address(), Some("127.0.0.1".parse().unwrap()));
    listener.accept().await.unwrap();

    // The next connection is a new decision, and the changed answer is refused.
    let second = open(&gate, &target("a.test", port)).await;
    assert!(matches!(
        second,
        Err(GateError::Blocked(Block::SpecialAddress { .. }))
    ));
}

#[tokio::test]
async fn stop_closes_open_sockets_and_wakes_readers() {
    let (listener, port) = server().await;
    let (gate, control) = start(scope(&["127.0.0.1"], &[]), FAST, Never);
    let mut client = open(&gate, &target("127.0.0.1", port)).await.unwrap();
    let (mut accepted, _) = listener.accept().await.unwrap();
    let reader = tokio::spawn(async move { client.read_u8().await });
    tokio::time::sleep(Duration::from_millis(50)).await;

    let started = Instant::now();
    let stopped = gate.stop();
    let stopped_in = started.elapsed();
    assert_eq!(stopped.closed, 1);
    stopped.saved.unwrap();

    let error = timeout(WAIT, reader).await.unwrap().unwrap().unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::ConnectionAborted);
    let seen = timeout(WAIT, accepted.read_u8()).await.unwrap();
    assert!(seen.is_err(), "the server's side is still open");
    assert!(stopped_in < Duration::from_millis(100), "{stopped_in:?}");

    let refused = open(&gate, &target("127.0.0.1", port)).await;
    assert!(matches!(refused, Err(GateError::Stopped)));
    assert_no_connection(&listener).await;
    control.resume(&Actor::User).unwrap();
    assert!(open(&gate, &target("127.0.0.1", port)).await.is_ok());
}

#[tokio::test]
async fn stop_discards_data_that_is_waiting_to_be_sent() {
    let (listener, port) = server().await;
    let (gate, _control) = start(scope(&["127.0.0.1"], &[]), FAST, Never);
    let mut client = open(&gate, &target("127.0.0.1", port)).await.unwrap();
    let (mut accepted, _) = listener.accept().await.unwrap();
    // The server reads nothing yet, so the send buffers fill up.
    let chunk = vec![7; 64 * 1024];
    let mut queued = 0;
    while let Ok(Ok(count)) = timeout(Duration::from_millis(100), client.write(&chunk)).await {
        queued += count;
    }
    assert!(gate.stop().saved.is_ok());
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
    let (gate, control) = start(scope(&["127.0.0.0/8"], &[]), FAST, Never);
    let here = target("127.0.0.1", port);
    let mut client = open(&gate, &here).await.unwrap();
    let mut browsing = browsing_of(&control).connect(&here).await.unwrap();
    let _first = listener.accept().await.unwrap();
    let _second = listener.accept().await.unwrap();

    assert_eq!(
        control.set_scope(&Actor::User, scope(&["127.0.0.0/8"], &["127.0.0.1"])),
        Ok(1)
    );
    let error = client.write_all(b"x").await.unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::ConnectionAborted);
    browsing.write_all(b"x").await.unwrap();
}

#[tokio::test]
async fn browsing_may_leave_scope_but_tools_may_not() {
    let (listener, port) = server().await;
    let (gate, control) = start(Scope::default(), FAST, Never);
    let here = target("127.0.0.1", port);
    assert!(open(&gate, &here).await.is_err());
    assert_no_connection(&listener).await;
    assert!(browsing_of(&control).connect(&here).await.is_ok());
}

#[tokio::test]
async fn own_listeners_are_never_a_target() {
    let (listener, port) = server().await;
    let (gate, control) = start(scope(&["127.0.0.0/8", "[::]"], &[]), FAST, Never);
    control.protect_port(port);
    let browsing = browsing_of(&control);
    for host in ["127.0.0.1", "2130706433", "127.0.0.2", "[::]"] {
        for result in [
            open(&gate, &target(host, port)).await,
            browsing.connect(&target(host, port)).await,
        ] {
            assert!(matches!(result, Err(GateError::OwnListener)), "{host}");
        }
    }
    assert_no_connection(&listener).await;
}

#[tokio::test]
async fn only_one_caller_gets_the_right_to_browse() {
    for _ in 0..200 {
        let (_gate, control) = start(Scope::default(), FAST, Never);
        let mut taken = std::thread::scope(|threads| {
            let take = || control.take_browsing();
            let takers = [threads.spawn(take), threads.spawn(take)];
            takers.map(|taker| taker.join().unwrap())
        });
        let browsing = taken.iter_mut().find_map(Option::take).unwrap();
        assert!(taken.iter().all(Option::is_none), "both threads got it");
        assert_eq!(format!("{browsing:?}"), "Browsing(..)");
        drop(browsing);
        assert!(control.take_browsing().is_none(), "it can be taken again");
    }
}

#[tokio::test]
async fn browsing_has_no_limits_but_obeys_stop() {
    let (listener, port) = server().await;
    let limits = Limits {
        per_second: 0,
        at_once: 0,
        connections: 0,
        total_per_second: Some(0),
        total_at_once: Some(0),
        budget: Some(0),
    };
    let (gate, control) = start(scope(&["127.0.0.1"], &[]), limits, Never);
    let browsing = browsing_of(&control);
    let here = http("127.0.0.1", port);
    let mut stream = browsing.connect(&here).await.unwrap();
    assert_eq!(stream.target(), &here);
    assert_eq!(stream.class(), rawbyte_gate::ConnectionClass::UserBrowsing);
    let (mut accepted, _) = listener.accept().await.unwrap();
    for _ in 0..20 {
        let _permit = stream.requests().begin(&here, "/", &mut vec![]).unwrap();
    }
    assert_eq!(gate.used_requests(), 0);
    gate.stop().saved.unwrap();
    assert!(stream.write_all(b"x").await.is_err());
    assert!(timeout(WAIT, accepted.read_u8()).await.unwrap().is_err());
    let refused = browsing.connect(&here).await;
    assert!(matches!(refused, Err(GateError::Stopped)));
}

#[tokio::test]
async fn browsing_connects_to_the_address_that_was_checked() {
    let (listener, port) = server().await;
    let asked = Arc::new(AtomicUsize::new(0));
    let resolver = Answers {
        list: vec![
            vec!["127.0.0.1".parse().unwrap()],
            vec!["127.0.0.2".parse().unwrap()],
        ],
        asked: Arc::clone(&asked),
    };
    let (_gate, control) = start(scope(&["a.test", "127.0.0.0/8"], &[]), FAST, resolver);
    let browsing = browsing_of(&control);
    let stream = browsing.connect(&target("a.test", port)).await.unwrap();
    assert_eq!(asked.load(Ordering::SeqCst), 1);
    assert_eq!(stream.address(), Some("127.0.0.1".parse().unwrap()));
    listener.accept().await.unwrap();
}

#[tokio::test]
async fn a_website_cannot_point_its_name_at_this_machine() {
    for address in [
        "127.0.0.1",
        "127.8.8.8",
        "::1",
        "0.0.0.0",
        "127.255.255.254",
        "::ffff:127.0.0.1",
        "::",
        "::127.0.0.1",
        "::ffff:0:127.0.0.1",
        "64:ff9b::7f00:1",
        "2002:7f00:1::",
        "fe80::5efe:7f00:1",
    ] {
        let (listener, port) = server().await;
        let start_with = |scope| {
            let resolver = Answers {
                list: vec![vec![address.parse().unwrap()]],
                asked: Arc::default(),
            };
            start(scope, FAST, resolver)
        };
        // A rule for the name does not open the address.
        for rules in [&[][..], &["a.test"]] {
            let (_gate, control) = start_with(scope(rules, &[]));
            let browsing = browsing_of(&control);
            for host in ["a.test", "localhost.a.test"] {
                let result = browsing.connect(&target(host, port)).await;
                assert!(matches!(result, Err(GateError::LeadsHere)), "{address}");
            }
        }
        assert_no_connection(&listener).await;
    }
    let (_listener, port) = server().await;
    let resolver = Answers {
        list: vec![vec!["127.0.0.1".parse().unwrap()]],
        asked: Arc::default(),
    };
    let (_gate, control) = start(Scope::default(), FAST, resolver);
    let browsing = browsing_of(&control);
    for host in ["localhost", "app.localhost", "127.0.0.1"] {
        assert!(
            browsing.connect(&target(host, port)).await.is_ok(),
            "{host}"
        );
    }
}

/// Someone who tests a program on this computer has such a rule.
#[tokio::test]
async fn a_rule_for_this_machine_is_not_for_other_names() {
    let (listener, port) = server().await;
    let connect = async |rules: &[&str], host: &str| {
        let resolver = Answers {
            list: vec![vec!["127.0.0.1".parse().unwrap()]],
            asked: Arc::default(),
        };
        let (_gate, control) = start(scope(rules, &[]), FAST, resolver);
        browsing_of(&control).connect(&target(host, port)).await
    };
    for rule in ["127.0.0.1", "127.0.0.0/8", "localhost"] {
        let refused = connect(&[rule], "evil.test").await;
        assert!(matches!(refused, Err(GateError::LeadsHere)), "{rule}");
    }
    assert_no_connection(&listener).await;
    for host in ["localhost", "127.0.0.1", "app.test"] {
        let rules = ["127.0.0.1", "localhost", "app.test"];
        assert!(connect(&rules, host).await.is_ok(), "{host}");
    }
}

/// The special name lists the addresses of this computer.
#[cfg(windows)]
#[tokio::test]
async fn every_address_of_this_machine_counts_as_local() {
    let own = rawbyte_gate::SystemResolver
        .resolve("..localmachine")
        .await
        .unwrap();
    assert!(!own.is_empty());
    for address in own {
        let resolver = Answers {
            list: vec![vec![address]],
            asked: Arc::default(),
        };
        let (_gate, control) = start(Scope::default(), FAST, resolver);
        // Nothing listens on this port, so any other answer means that it was dialled.
        let result = browsing_of(&control).connect(&target("a.test", 9)).await;
        assert!(
            matches!(result, Err(GateError::LeadsHere)),
            "{address}: {result:?}"
        );
    }
}

#[tokio::test]
async fn browsing_cannot_release_the_port_of_another_listener() {
    let (listener, port) = server().await;
    let (_gate, control) = start(Scope::default(), FAST, Never);
    let browsing = browsing_of(&control);
    let here = target("127.0.0.1", port);
    control.protect_port(port);
    browsing.release_port(port);
    let refused = browsing.connect(&here).await;
    assert!(matches!(refused, Err(GateError::OwnListener)));
    browsing.protect_port(port);
    control.release_port(port);
    let refused = browsing.connect(&here).await;
    assert!(matches!(refused, Err(GateError::OwnListener)));
    assert_no_connection(&listener).await;
    browsing.release_port(port);
    assert!(browsing.connect(&here).await.is_ok());
}

#[tokio::test]
async fn failed_connections_count_against_the_budget() {
    let (listener, port) = server().await;
    drop(listener);
    let limits = Limits {
        budget: Some(1),
        ..FAST
    };
    let (gate, _control) = start(scope(&["127.0.0.1"], &[]), limits, Never);
    let here = target("127.0.0.1", port);
    assert!(matches!(
        open(&gate, &here).await,
        Err(GateError::Connect(_))
    ));
    assert!(matches!(
        open(&gate, &here).await,
        Err(GateError::Limit(LimitError::Budget))
    ));
}

// -----------------------------------------------------------------------------
// Attacks on the stop switch, expiry, limits and own listeners
// -----------------------------------------------------------------------------

struct Slow(Duration, Vec<IpAddr>);

impl Resolve for Slow {
    fn resolve<'a>(&'a self, _: &'a str) -> Lookup<'a> {
        Box::pin(async move {
            tokio::time::sleep(self.0).await;
            Ok(self.1.clone())
        })
    }
}

#[tokio::test]
async fn stop_wakes_a_reader_whose_other_half_writes() {
    let (listener, port) = server().await;
    let (gate, _control) = start(scope(&["127.0.0.1"], &[]), FAST, Never);
    let client = open(&gate, &target("127.0.0.1", port)).await.unwrap();
    let (_accepted, _) = listener.accept().await.unwrap();
    let (mut read, mut write) = tokio::io::split(client);
    let reader = tokio::spawn(async move { read.read_u8().await });
    tokio::time::sleep(Duration::from_millis(50)).await;
    write.write_all(b"x").await.unwrap();
    assert!(gate.stop().saved.is_ok());
    assert!(
        timeout(Duration::from_secs(1), reader).await.is_ok(),
        "the reader still waits"
    );
}

#[tokio::test]
async fn stop_ends_a_lookup_and_resume_does_not_revive_it() {
    let (listener, port) = server().await;
    let resolver = Slow(
        Duration::from_millis(300),
        vec!["127.0.0.1".parse().unwrap()],
    );
    let (gate, control) = start(scope(&["a.test", "127.0.0.1"], &[]), FAST, resolver);
    let task = tokio::spawn({
        let gate = gate.clone();
        async move { open(&gate, &target("a.test", port)).await }
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    let started = Instant::now();
    assert!(gate.stop().saved.is_ok());
    control.resume(&Actor::User).unwrap();
    let result = timeout(WAIT, task).await.unwrap().unwrap();
    assert!(matches!(result, Err(GateError::Stopped)), "{result:?}");
    assert!(started.elapsed() < Duration::from_millis(200));
    assert_no_connection(&listener).await;
}

#[tokio::test]
async fn protecting_a_port_closes_connections_to_it() {
    let (listener, port) = server().await;
    let (gate, control) = start(scope(&["127.0.0.1"], &[]), FAST, Never);
    let mut client = open(&gate, &target("127.0.0.1", port)).await.unwrap();
    let _accepted = listener.accept().await.unwrap();
    control.protect_port(port);
    assert!(client.write_all(b"x").await.is_err());
}

#[tokio::test]
async fn every_address_that_is_tried_counts() {
    let (listener, port) = server().await;
    drop(listener);
    let resolver = Answers {
        list: vec![(1..=3).map(|n| [127, 0, 0, n].into()).collect()],
        asked: Arc::default(),
    };
    let limits = Limits {
        budget: Some(2),
        ..FAST
    };
    let (gate, _control) = start(scope(&["a.test", "127.0.0.0/8"], &[]), limits, resolver);
    let result = open(&gate, &target("a.test", port)).await;
    assert!(
        matches!(result, Err(GateError::Limit(LimitError::Budget))),
        "{result:?}"
    );
}

#[tokio::test]
async fn an_expired_scope_closes_connections_without_help() {
    let (listener, port) = server().await;
    let soon = Timestamp::now().saturating_add(Duration::from_millis(200));
    let scope = Scope::new(vec!["127.0.0.1".parse().unwrap()], vec![], Some(soon));
    let (gate, _control) = start(scope, FAST, Never);
    let _client = open(&gate, &target("127.0.0.1", port)).await.unwrap();
    let (mut accepted, _) = listener.accept().await.unwrap();
    // Nobody reads or writes on the client's side, so only the gate itself can act.
    let read = timeout(Duration::from_secs(1), accepted.read_u8()).await;
    assert!(read.is_ok(), "the connection is still open");
}

#[tokio::test]
async fn own_listeners_on_a_network_address_see_no_connection() {
    let Some(address) = lan_address() else { return };
    let listener = TcpListener::bind("0.0.0.0:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let text = address.to_string();
    let (gate, control) = start(scope(&[&text], &[]), FAST, Never);
    control.protect_port(port);
    let result = open(&gate, &target(&text, port)).await;
    assert!(matches!(result, Err(GateError::OwnListener)), "{result:?}");
    assert_no_connection(&listener).await;
}

/// This machine's own address on its network. Connecting a UDP socket sends nothing.
fn lan_address() -> Option<IpAddr> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    let address = socket.local_addr().ok()?.ip();
    (!address.is_loopback() && !address.is_unspecified()).then_some(address)
}

#[tokio::test]
async fn expiry_holds_even_when_no_timer_could_run() {
    let (listener, port) = server().await;
    let soon = Timestamp::now().saturating_add(Duration::from_millis(100));
    let scope = Scope::new(vec!["127.0.0.1".parse().unwrap()], vec![], Some(soon));
    let (gate, _control) = start(scope, FAST, Never);
    let mut client = open(&gate, &target("127.0.0.1", port)).await.unwrap();
    let _accepted = listener.accept().await.unwrap();
    // This test has one thread, so blocking it keeps the background task from running.
    std::thread::sleep(Duration::from_millis(150));
    let error = client.write_all(b"late").await.unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::ConnectionAborted);
}

#[tokio::test]
async fn closed_testing_hours_block_connections() {
    // January 1, 1970 was a Thursday. Only the day before yesterday is open, so the test also
    // holds when midnight passes while it runs.
    let days = usize::try_from(Timestamp::now().as_millis() / 86_400_000).unwrap();
    let window = Window::new(Day::ALL[(days + 1) % 7], (0, 0), (24, 0)).unwrap();
    let hours = TestingHours::new("UTC", vec![window]).unwrap();
    let scope = scope(&["127.0.0.1"], &[]).with_hours(hours);
    let (gate, _control) = start(scope, FAST, Never);
    let result = open(&gate, &target("127.0.0.1", 9)).await;
    assert!(matches!(
        result,
        Err(GateError::Blocked(Block::OutsideHours))
    ));
}

#[tokio::test]
async fn a_listener_that_starts_during_a_lookup_is_protected() {
    // It listens on every address, so that 127.0.0.2 would reach it. macOS has only 127.0.0.1.
    let listener = TcpListener::bind("0.0.0.0:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let address = if cfg!(target_os = "macos") {
        "127.0.0.1"
    } else {
        "127.0.0.2"
    };
    let resolver = Slow(Duration::from_millis(100), vec![address.parse().unwrap()]);
    let (gate, control) = start(scope(&["a.test", "127.0.0.0/8"], &[]), FAST, resolver);
    let there = target("a.test", port);
    let attempt = open(&gate, &there);
    let protect = async {
        tokio::time::sleep(Duration::from_millis(30)).await;
        control.protect_port(port);
    };
    let (result, ()) = tokio::join!(attempt, protect);
    assert!(matches!(result, Err(GateError::OwnListener)));
    assert_no_connection(&listener).await;
    control.release_port(port);
    assert!(open(&gate, &there).await.is_ok());
}

#[tokio::test]
async fn a_scope_that_narrows_during_a_lookup_blocks_the_connection() {
    let (listener, port) = server().await;
    let resolver = Slow(
        Duration::from_millis(100),
        vec!["127.0.0.1".parse().unwrap()],
    );
    let (gate, control) = start(scope(&["a.test", "127.0.0.1"], &[]), FAST, resolver);
    let there = target("a.test", port);
    let narrow = async {
        tokio::time::sleep(Duration::from_millis(30)).await;
        control
            .set_scope(&Actor::User, scope(&["127.0.0.1"], &[]))
            .unwrap();
    };
    let (result, ()) = tokio::join!(open(&gate, &there), narrow);
    assert!(matches!(
        result,
        Err(GateError::Blocked(Block::NotIncluded))
    ));
    assert_no_connection(&listener).await;
}

/// Polls once and expects the future to wait.
async fn poll_once<F: Future>(mut future: std::pin::Pin<&mut F>) {
    std::future::poll_fn(|cx| {
        assert!(future.as_mut().poll(cx).is_pending());
        std::task::Poll::Ready(())
    })
    .await;
}

#[tokio::test]
async fn an_answer_that_arrives_together_with_stop_is_not_used() {
    struct Channel(Mutex<Option<tokio::sync::oneshot::Receiver<IpAddr>>>);
    impl Resolve for Channel {
        fn resolve<'a>(&'a self, _: &'a str) -> Lookup<'a> {
            let receiver = self.0.lock().unwrap().take().unwrap();
            Box::pin(async move { Ok(vec![receiver.await.unwrap()]) })
        }
    }
    let (listener, port) = server().await;
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let resolver = Channel(Mutex::new(Some(receiver)));
    let (gate, control) = start(scope(&["a.test", "127.0.0.1"], &[]), FAST, resolver);
    let there = target("a.test", port);
    let mut attempt = std::pin::pin!(open(&gate, &there));
    poll_once(attempt.as_mut()).await;
    // Everything below happens before the attempt runs again.
    sender.send("127.0.0.1".parse().unwrap()).unwrap();
    gate.stop().saved.unwrap();
    control.resume(&Actor::User).unwrap();
    assert!(matches!(attempt.await, Err(GateError::Stopped)));
    assert_no_connection(&listener).await;
}

#[tokio::test]
async fn a_connection_that_completes_together_with_stop_is_not_used() {
    let (listener, port) = server().await;
    let (gate, control) = start(scope(&["127.0.0.1"], &[]), FAST, Never);
    let here = target("127.0.0.1", port);
    let mut attempt = std::pin::pin!(open(&gate, &here));
    poll_once(attempt.as_mut()).await;
    // The connection completes, but the attempt has not noticed.
    let _accepted = listener.accept().await.unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    gate.stop().saved.unwrap();
    control.resume(&Actor::User).unwrap();
    assert!(matches!(attempt.await, Err(GateError::Stopped)));
    assert_eq!(gate.open_connections(), 0);
}

/// Changes the rules while a connection completes, and returns what the attempt reports.
async fn change_while_connecting(change: impl FnOnce(&Control, u16)) -> GateError {
    let (listener, port) = server().await;
    let resolver = Answers {
        list: vec![vec!["127.0.0.1".parse().unwrap()]],
        asked: Arc::default(),
    };
    let (gate, control) = start(scope(&["a.test", "127.0.0.1"], &[]), FAST, resolver);
    let there = target("a.test", port);
    let mut attempt = std::pin::pin!(open(&gate, &there));
    poll_once(attempt.as_mut()).await;
    let _accepted = listener.accept().await.unwrap();
    change(&control, port);
    let error = attempt.await.unwrap_err();
    assert_eq!(gate.open_connections(), 0);
    error
}

#[tokio::test]
async fn rules_that_change_while_connecting_apply() {
    let banned = change_while_connecting(|control, _| {
        let rules = scope(&["a.test", "127.0.0.1"], &[]).with_banned([TestKind::Manual]);
        control.set_scope(&Actor::User, rules).unwrap();
    });
    assert!(matches!(
        banned.await,
        GateError::Blocked(Block::BannedKind { .. })
    ));
    let excluded = change_while_connecting(|control, _| {
        let rules = scope(&["a.test", "127.0.0.1"], &["127.0.0.1"]);
        control.set_scope(&Actor::User, rules).unwrap();
    });
    assert!(matches!(
        excluded.await,
        GateError::Blocked(Block::Excluded { .. })
    ));
    let protected = change_while_connecting(|control, port| {
        control.protect_port(port);
    });
    assert!(matches!(protected.await, GateError::OwnListener));
    let rerouted = change_while_connecting(|control, _| {
        control.set_upstream(&Actor::User, Some(proxy(9))).unwrap();
    });
    assert!(matches!(rerouted.await, GateError::UpstreamChanged));
}

/// Presses stop at many moments of an attempt. Whatever the moment, nothing may arrive after it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn stop_wins_every_race_with_a_connection() {
    let (listener, port) = server().await;
    let received = Arc::new(AtomicUsize::new(0));
    let server = tokio::spawn({
        let received = Arc::clone(&received);
        async move {
            while let Ok((mut accepted, _)) = listener.accept().await {
                let received = Arc::clone(&received);
                tokio::spawn(async move {
                    let mut buffer = [0; 1024];
                    while let Ok(count @ 1..) = accepted.read(&mut buffer).await {
                        received.fetch_add(count, Ordering::SeqCst);
                    }
                });
            }
        }
    });
    let (gate, control) = start(scope(&["127.0.0.1"], &[]), FAST, Never);
    for round in 0..200_u64 {
        let writers: Vec<_> = (0..4)
            .map(|_| {
                let gate = gate.clone();
                tokio::spawn(async move {
                    let Ok(mut client) = open(&gate, &target("127.0.0.1", port)).await else {
                        return;
                    };
                    while client.write_all(b"data").await.is_ok() {}
                })
            })
            .collect();
        tokio::time::sleep(Duration::from_micros(round * 10)).await;
        assert!(gate.stop().saved.is_ok());
        assert_eq!(gate.open_connections(), 0);
        for writer in writers {
            timeout(WAIT, writer).await.unwrap().unwrap();
        }
        control.resume(&Actor::User).unwrap();
    }
    let _ = gate.stop();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let settled = received.load(Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(received.load(Ordering::SeqCst), settled);
    server.abort();
}

/// Prints the time from pressing stop to the last byte a server receives. Run it with
/// `--nocapture` to see the numbers.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_last_byte_arrives_soon_after_stop() {
    const CONNECTIONS: usize = 50;
    let (listener, port) = server().await;
    let begin = Instant::now();
    let (gate, control) = start(scope(&["127.0.0.1"], &[]), FAST, Never);
    let mut delays = Vec::new();
    for _ in 0..10 {
        let last = Arc::new(Mutex::new(Duration::ZERO));
        let mut servers = Vec::new();
        for _ in 0..CONNECTIONS {
            let mut client = open(&gate, &target("127.0.0.1", port)).await.unwrap();
            let (mut accepted, _) = listener.accept().await.unwrap();
            let last = Arc::clone(&last);
            tokio::spawn(async move { while client.write_all(&[1; 16 * 1024]).await.is_ok() {} });
            servers.push(tokio::spawn(async move {
                let mut buffer = vec![0; 64 * 1024];
                while let Ok(1..) = accepted.read(&mut buffer).await {
                    let now = begin.elapsed();
                    let mut last = last.lock().unwrap();
                    *last = now.max(*last);
                }
            }));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        let pressed = begin.elapsed();
        let stopped = gate.stop();
        let closed_in = begin.elapsed().saturating_sub(pressed);
        assert_eq!(stopped.closed, CONNECTIONS);
        for server in servers {
            timeout(WAIT, server).await.unwrap().unwrap();
        }
        delays.push((last.lock().unwrap().saturating_sub(pressed), closed_in));
        control.resume(&Actor::User).unwrap();
    }
    delays.sort_unstable();
    let (median, worst) = (delays[delays.len() / 2].0, delays[delays.len() - 1].0);
    let closed_in = delays.iter().map(|delay| delay.1).max().unwrap();
    println!("last byte after stop: median {median:?}, worst {worst:?}; closed in {closed_in:?}");
    assert!(worst < Duration::from_millis(500), "{worst:?}");
}

// -----------------------------------------------------------------------------
// The stopped state across a restart
// -----------------------------------------------------------------------------

#[tokio::test]
async fn a_restart_stays_stopped_until_a_person_resumes() {
    let (listener, port) = server().await;
    let here = target("127.0.0.1", port);
    let saved = Saved::default();
    let restart = || start_with(scope(&["127.0.0.1"], &[]), FAST, Never, saved.clone());

    let (gate, control) = restart();
    assert!(matches!(control.start_state(), StartState::Running));
    gate.stop().saved.unwrap();

    let (gate, control) = restart();
    assert!(matches!(control.start_state(), StartState::Stopped));
    assert!(matches!(open(&gate, &here).await, Err(GateError::Stopped)));
    assert!(matches!(
        browsing_of(&control).connect(&here).await,
        Err(GateError::Stopped)
    ));
    assert!(matches!(
        control.resume(&agent()),
        Err(ResumeError::NotAPerson(NotAPerson))
    ));
    assert!(gate.is_stopped());
    assert_no_connection(&listener).await;
    control.resume(&Actor::User).unwrap();
    assert!(open(&gate, &here).await.is_ok());

    let (_gate, control) = restart();
    assert!(control.start_state().is_running());
}

#[tokio::test]
async fn an_unreadable_state_starts_stopped() {
    let saved = Saved::default();
    saved.fails.store(true, Ordering::SeqCst);
    let (gate, control) = start_with(scope(&["127.0.0.1"], &[]), FAST, Never, saved.clone());
    assert!(matches!(control.start_state(), StartState::Unreadable(_)));
    assert!(gate.is_stopped());
    // Resuming without being able to save would come back stopped or worse after a crash.
    assert!(matches!(
        control.resume(&Actor::User),
        Err(ResumeError::NotSaved(_))
    ));
    assert!(gate.is_stopped());
    saved.fails.store(false, Ordering::SeqCst);
    control.resume(&Actor::User).unwrap();
    assert!(!gate.is_stopped());
}

#[tokio::test]
async fn a_failed_save_still_stops_and_is_reported() {
    let (listener, port) = server().await;
    let saved = Saved::default();
    let (gate, _control) = start_with(scope(&["127.0.0.1"], &[]), FAST, Never, saved.clone());
    let mut client = open(&gate, &target("127.0.0.1", port)).await.unwrap();
    let _accepted = listener.accept().await.unwrap();
    saved.fails.store(true, Ordering::SeqCst);
    let stopped = gate.stop();
    assert_eq!(stopped.closed, 1);
    assert!(stopped.saved.is_err());
    assert!(client.write_all(b"x").await.is_err());
}

#[tokio::test]
async fn stop_during_a_resume_wins() {
    let saved = Saved::default();
    let (gate, control) = start_with(scope(&["127.0.0.1"], &[]), FAST, Never, saved.clone());
    gate.stop().saved.unwrap();
    let (sender, receiver) = std::sync::mpsc::channel();
    let second = gate.clone();
    *saved.during_save.lock().unwrap() = Some(Box::new(move || {
        let stopping = std::thread::spawn(move || second.stop().saved.is_ok());
        // Long enough for the other thread to press stop and wait for the save.
        std::thread::sleep(Duration::from_millis(100));
        sender.send(stopping).unwrap();
    }));
    assert!(matches!(
        control.resume(&Actor::User),
        Err(ResumeError::StoppedAgain)
    ));
    assert!(receiver.recv().unwrap().join().unwrap());
    assert!(gate.is_stopped());
    assert_eq!(*saved.value.lock().unwrap(), Some(true));
}

#[tokio::test]
async fn only_a_person_changes_the_rules() {
    let (gate, control) = start(scope(&["127.0.0.1"], &[]), FAST, Never);
    let wide = scope(&["0.0.0.0/0"], &[]);
    assert_eq!(control.set_scope(&agent(), wide), Err(NotAPerson));
    assert_eq!(control.set_limits(&agent(), FAST), Err(NotAPerson));
    assert_eq!(control.set_upstream(&agent(), None), Err(NotAPerson));
    let result = open(&gate, &target("127.0.0.9", 9)).await;
    assert!(matches!(
        result,
        Err(GateError::Blocked(Block::NotIncluded))
    ));
}

#[test]
fn the_gate_refuses_to_start_where_it_could_not_enforce_time() {
    let result = Gate::start(Setup {
        scope: Scope::default(),
        limits: FAST,
        resolver: Box::new(Never),
        store: Box::new(Saved::default()),
    });
    assert!(result.is_err());
}

// -----------------------------------------------------------------------------
// Requests on an open connection
// -----------------------------------------------------------------------------

fn http(host: &str, port: u16) -> Target {
    Target {
        scheme: Scheme::Http,
        ..target(host, port)
    }
}

/// Opens an HTTP connection and keeps the server's side, so that it stays open.
async fn http_connection(
    gate: &Gate,
    listener: &TcpListener,
    target: &Target,
) -> (GateStream, tokio::net::TcpStream) {
    let client = open(gate, target).await.unwrap();
    let (accepted, _) = listener.accept().await.unwrap();
    (client, accepted)
}

#[tokio::test]
async fn every_request_on_one_connection_is_counted() {
    let (listener, port) = server().await;
    let here = http("127.0.0.1", port);
    let limits = Limits {
        budget: Some(3),
        ..FAST
    };
    let (gate, _control) = start(scope(&["127.0.0.1"], &[]), limits, Never);
    let (client, _accepted) = http_connection(&gate, &listener, &here).await;
    let requests = client.requests();
    for _ in 0..3 {
        drop(requests.begin(&here, "/", &mut vec![]).unwrap());
    }
    assert_eq!(gate.used_requests(), 3);
    let fourth = requests.begin(&here, "/", &mut vec![]);
    assert!(matches!(fourth, Err(GateError::Limit(LimitError::Budget))));
}

#[tokio::test]
async fn the_rate_holds_across_requests_retries_and_redirects() {
    let (listener, port) = server().await;
    let here = http("127.0.0.1", port);
    let limits = Limits {
        per_second: 10,
        ..FAST
    };
    let (gate, _control) = start(scope(&["127.0.0.1"], &[]), limits, Never);
    let started = Instant::now();
    let (client, _accepted) = http_connection(&gate, &listener, &here).await;
    let requests = client.requests();
    let mut sent = 0;
    while started.elapsed() < Duration::from_millis(950) {
        // A retry and a redirect on the same connection look exactly like this to the gate.
        if requests.begin(&here, "/", &mut vec![]).is_ok() {
            sent += 1;
        }
        // New connections share the same counter.
        let _ = open(&gate, &here).await;
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    let most = 1 + started.elapsed().as_millis() / 100;
    let used = u128::from(gate.used_requests());
    assert!(used <= most, "{used} requests, but {most} are allowed");
    assert!(sent >= 1);
}

#[tokio::test]
async fn an_idle_connection_does_not_use_a_request_slot() {
    let (listener, port) = server().await;
    let here = http("127.0.0.1", port);
    let limits = Limits {
        at_once: 1,
        connections: 2,
        ..FAST
    };
    let (gate, _control) = start(scope(&["127.0.0.1"], &[]), limits, Never);
    let (client, _accepted) = http_connection(&gate, &listener, &here).await;
    let running = client.requests().begin(&here, "/", &mut vec![]).unwrap();
    tokio::time::sleep(Duration::from_millis(5)).await;
    assert!(matches!(
        client.requests().begin(&here, "/", &mut vec![]),
        Err(GateError::Limit(LimitError::Concurrency))
    ));
    drop(running);
    let (_second, _accepted) = http_connection(&gate, &listener, &here).await;
    assert!(matches!(
        open(&gate, &here).await,
        Err(GateError::Limit(LimitError::Connections))
    ));
}

#[tokio::test]
async fn a_reused_connection_checks_every_host_scheme_port_and_path() {
    let (listener, port) = server().await;
    let resolver = Answers {
        list: vec![vec!["127.0.0.1".parse().unwrap()]],
        asked: Arc::default(),
    };
    let rules = scope(
        &["a.test/api", "b.test", "127.0.0.1"],
        &["a.test/api/admin", "c.test"],
    );
    let (gate, control) = start(rules, FAST, resolver);
    let a = http("a.test", port);
    let (mut client, _accepted) = http_connection(&gate, &listener, &a).await;
    let requests = client.requests();
    let begin = |target: &Target, path: &str| requests.begin(target, path, &mut vec![]);

    assert!(begin(&a, "/api/users").is_ok());
    for (target, path) in [
        (a.clone(), "/other"),
        (a.clone(), "/api/admin"),
        (a.clone(), "/api/..%2fother"),
        (http("c.test", port), "/"),
        (http("other.test", port), "/"),
    ] {
        assert!(
            matches!(begin(&target, path), Err(GateError::Blocked(_))),
            "{target} {path}"
        );
    }
    let mut other_scheme = http("b.test", port);
    other_scheme.scheme = Scheme::Https;
    for target in [other_scheme, http("b.test", port ^ 1)] {
        assert!(matches!(
            begin(&target, "/"),
            Err(GateError::WrongConnection)
        ));
    }

    // Excluding a host closes the connection that still carries a request for it.
    let shared = begin(&http("b.test", port), "/").unwrap();
    let narrowed = scope(&["a.test/api", "127.0.0.1"], &[]);
    assert_eq!(control.set_scope(&Actor::User, narrowed), Ok(1));
    assert!(client.write_all(b"x").await.is_err());
    drop(shared);
    assert!(matches!(begin(&a, "/api/users"), Err(GateError::Closed)));
}

#[tokio::test]
async fn a_shared_connection_does_not_reach_an_address_its_host_may_not_use() {
    let (listener, port) = server().await;
    let rules = scope(&["a.test", "b.test", "127.0.0.1"], &["127.0.0.1/secret"]);
    let resolver = Answers {
        list: vec![vec!["127.0.0.1".parse().unwrap()]],
        asked: Arc::default(),
    };
    let (gate, _control) = start(rules, FAST, resolver);
    let a = http("a.test", port);
    let (client, _accepted) = http_connection(&gate, &listener, &a).await;
    let result = client
        .requests()
        .begin(&http("b.test", port), "/secret", &mut vec![]);
    assert!(matches!(
        result,
        Err(GateError::Blocked(Block::Excluded { .. }))
    ));
}

#[tokio::test]
async fn invented_host_names_do_not_multiply_the_rate() {
    let (listener, port) = server().await;
    let limits = Limits {
        per_second: 1,
        ..FAST
    };
    let resolver = Answers {
        list: vec![vec!["127.0.0.1".parse().unwrap()]],
        asked: Arc::default(),
    };
    let (gate, _control) = start(scope(&["*.a.test", "127.0.0.1"], &[]), limits, resolver);
    let (client, _accepted) = http_connection(&gate, &listener, &http("x.a.test", port)).await;
    let allowed = (0..20)
        .filter(|n| {
            let target = http(&format!("h{n}.a.test"), port);
            client.requests().begin(&target, "/", &mut vec![]).is_ok()
        })
        .count();
    assert_eq!(
        allowed, 0,
        "opening the connection used this second's request"
    );
}

#[tokio::test]
async fn an_unannounced_http_request_cannot_be_written() {
    let (listener, port) = server().await;
    let here = http("127.0.0.1", port);
    let (gate, _control) = start(scope(&["127.0.0.1/api"], &[]), FAST, Never);
    let (mut client, mut accepted) = http_connection(&gate, &listener, &here).await;
    let error = client.write_all(b"GET /other").await.unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);

    let permit = client.requests().begin(&here, "/api", &mut vec![]).unwrap();
    client.write_all(b"GET /api").await.unwrap();
    drop(permit);
    assert!(client.write_all(b"GET /other").await.is_err());
    drop(client);
    let mut received = Vec::new();
    accepted.read_to_end(&mut received).await.unwrap();
    assert_eq!(received, b"GET /api");
}

#[tokio::test]
async fn required_headers_are_added_in_scope_only() {
    let (listener, port) = server().await;
    let required = RequiredHeader::new("X-Program", "alex").unwrap();
    let rules = scope(&["127.0.0.1"], &[]).with_headers([required.clone()]);
    let (gate, control) = start(rules, FAST, Never);
    let here = http("127.0.0.1", port);
    let (client, _accepted) = http_connection(&gate, &listener, &here).await;
    let wrong = Header {
        name: b"x-program".to_vec(),
        value: b"other".to_vec(),
    };
    let mut headers = vec![wrong.clone()];
    let _permit = client.requests().begin(&here, "/", &mut headers).unwrap();
    assert_eq!(headers.len(), 1);
    assert_eq!(headers[0].value, b"alex");

    // The person's own browsing outside the scope must not carry the program's header.
    let browsing = browsing_of(&control).connect(&here).await.unwrap();
    let mut headers = vec![];
    let _permit = browsing.requests().begin(&here, "/", &mut headers).unwrap();
    assert_eq!(headers.len(), 1);
    let elsewhere = scope(&["a.test"], &[]).with_headers([required]);
    control.set_scope(&Actor::User, elsewhere).unwrap();
    let mut headers = vec![];
    let _permit = browsing.requests().begin(&here, "/", &mut headers).unwrap();
    assert!(headers.is_empty());
}

#[tokio::test]
async fn a_banned_kind_is_blocked_and_closed() {
    let (listener, port) = server().await;
    let here = target("127.0.0.1", port);
    let (gate, control) = start(scope(&["127.0.0.1"], &[]), FAST, Never);
    let _scan = gate.connect(&here, TestKind::Scan).await.unwrap();
    let _manual = open(&gate, &here).await.unwrap();
    let banned = scope(&["127.0.0.1"], &[]).with_banned([TestKind::Scan]);
    assert_eq!(control.set_scope(&Actor::User, banned), Ok(1));
    assert!(matches!(
        gate.connect(&here, TestKind::Scan).await,
        Err(GateError::Blocked(Block::BannedKind { .. }))
    ));
    assert!(open(&gate, &here).await.is_ok());
    drop(listener);
}

#[tokio::test]
async fn a_redirect_is_a_new_decision() {
    let (listener, port) = server().await;
    let resolver = Answers {
        list: vec![
            vec!["127.0.0.1".parse().unwrap()],
            vec!["10.0.0.1".parse().unwrap()],
        ],
        asked: Arc::default(),
    };
    let rules = scope(&[&format!("http://*.a.test:{port}"), "127.0.0.1"], &[]);
    let (gate, _control) = start(rules, FAST, resolver);
    let first = http("x.a.test", port);
    let _open = http_connection(&gate, &listener, &first).await;
    let mut other_scheme = first.clone();
    other_scheme.scheme = Scheme::Https;
    for redirected in [
        http("other.test", port),
        http("x.a.test", port ^ 1),
        other_scheme,
    ] {
        assert!(matches!(
            open(&gate, &redirected).await,
            Err(GateError::Blocked(Block::NotIncluded))
        ));
    }
    // The name is in scope, but now leads to a private address.
    assert!(matches!(
        open(&gate, &http("y.a.test", port)).await,
        Err(GateError::Blocked(Block::SpecialAddress { .. }))
    ));
}

// -----------------------------------------------------------------------------
// Upstream proxies
// -----------------------------------------------------------------------------

/// A proxy that accepts everything, reports what it was asked for and then echoes one byte.
async fn http_proxy() -> (u16, tokio::sync::mpsc::UnboundedReceiver<String>) {
    let (listener, port) = server().await;
    let (sender, receiver) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Ok((mut accepted, _)) = listener.accept().await {
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let Ok(byte) = accepted.read_u8().await else {
                    return;
                };
                request.push(byte);
            }
            let text = String::from_utf8(request).unwrap();
            let _ = sender.send(text.lines().next().unwrap().to_owned());
            accepted
                .write_all(b"HTTP/1.1 200 OK\r\n\r\n")
                .await
                .unwrap();
            tokio::spawn(async move {
                while let Ok(byte) = accepted.read_u8().await {
                    if accepted.write_u8(byte).await.is_err() {
                        return;
                    }
                }
            });
        }
    });
    (port, receiver)
}

fn proxy(port: u16) -> Upstream {
    Upstream::new(ProxyProtocol::Http, Host::parse("127.0.0.1").unwrap(), port)
}

#[tokio::test]
async fn an_upstream_proxy_receives_only_the_checked_address() {
    let (port, mut asked) = http_proxy().await;
    let resolver = Answers {
        list: vec![
            vec!["93.184.216.34".parse().unwrap()],
            vec!["10.0.0.1".parse().unwrap()],
        ],
        asked: Arc::default(),
    };
    let (gate, control) = start(scope(&["a.test"], &[]), FAST, resolver);
    control
        .set_upstream(&Actor::User, Some(proxy(port)))
        .unwrap();
    assert!(!gate.has_reduced_checks());
    let mut client = open(&gate, &target("a.test", 443)).await.unwrap();
    client.write_u8(7).await.unwrap();
    assert_eq!(client.read_u8().await.unwrap(), 7);
    assert_eq!(
        asked.recv().await.unwrap(),
        "CONNECT 93.184.216.34:443 HTTP/1.1"
    );

    // The proxy hears nothing about an address or a name that fails a check.
    assert!(open(&gate, &target("a.test", 443)).await.is_err());
    assert!(open(&gate, &target("other.test", 443)).await.is_err());
    assert!(asked.try_recv().is_err());

    gate.stop().saved.unwrap();
    assert!(client.write_u8(7).await.is_err());
}

/// A port of this machine that nothing listens on.
async fn closed_port() -> u16 {
    server().await.1
}

fn problem(result: Result<GateStream, GateError>) -> Option<UpstreamProblem> {
    result.unwrap_err().upstream_problem()
}

#[tokio::test]
async fn a_failed_proxy_never_leads_to_a_direct_connection() {
    let (target_server, port) = server().await;
    let (gate, control) = start(scope(&["127.0.0.1"], &[]), FAST, Never);
    let here = target("127.0.0.1", port);
    let dead = proxy(closed_port().await);
    for way in [
        Way::Through(vec![]),
        Way::Through(vec![dead.clone()]),
        Way::Through(vec![dead.clone(), dead.clone()]),
    ] {
        let ways = Upstreams::new(way);
        control.set_upstreams(&Actor::User, ways).unwrap();
        let problem = problem(open(&gate, &here).await);
        assert_eq!(problem, Some(UpstreamProblem::Unreachable));
        assert!(
            control
                .set_upstreams(&agent(), Upstreams::new(Way::Direct))
                .is_err()
        );
    }
    assert_no_connection(&target_server).await;

    // The next proxy takes over.
    let (working, mut asked) = http_proxy().await;
    let ways = Upstreams::new(Way::Through(vec![dead, proxy(working)]));
    control.set_upstreams(&Actor::User, ways).unwrap();
    open(&gate, &here).await.unwrap();
    let line = asked.recv().await.unwrap();
    assert_eq!(line, format!("CONNECT 127.0.0.1:{port} HTTP/1.1"));
    assert_no_connection(&target_server).await;
}

#[tokio::test]
async fn rules_choose_between_proxies_and_the_direct_way() {
    let (direct_server, port) = server().await;
    let (first, mut first_asked) = http_proxy().await;
    let (second, mut second_asked) = http_proxy().await;
    let (gate, control) = start(
        scope(&["a.test", "b.test", "c.test", "127.0.0.1"], &[]),
        FAST,
        Answers {
            list: vec![vec!["127.0.0.1".parse().unwrap()]],
            asked: Arc::default(),
        },
    );
    let ways = Upstreams::new(Way::Through(vec![proxy(first)]))
        .with_rule("b.test".parse().unwrap(), Way::Through(vec![proxy(second)]))
        .unwrap()
        .with_rule("c.test".parse().unwrap(), Way::Direct)
        .unwrap();
    control.set_upstreams(&Actor::User, ways).unwrap();
    let expected = format!("CONNECT 127.0.0.1:{port} HTTP/1.1");
    let first_open = open(&gate, &target("a.test", port)).await.unwrap();
    assert_eq!(first_asked.try_recv().unwrap(), expected);
    let _second_open = open(&gate, &target("b.test", port)).await.unwrap();
    assert_eq!(second_asked.try_recv().unwrap(), expected);
    let _direct = open(&gate, &target("c.test", port)).await.unwrap();
    direct_server.accept().await.unwrap();
    assert!(first_asked.try_recv().is_err() && second_asked.try_recv().is_err());

    // New rules close what took the old way.
    let closed = control.set_upstreams(&Actor::User, Upstreams::new(Way::Direct));
    assert_eq!(closed, Ok(3));
    drop(first_open);
}

#[tokio::test]
async fn an_address_of_this_machine_is_not_sent_to_another_one() {
    // 192.0.2.1 is reserved for documentation, and nothing may be sent there.
    let elsewhere = Upstream::new(ProxyProtocol::Http, Host::parse("192.0.2.1").unwrap(), 9);
    let (gate, control) = start(scope(&["127.0.0.1", "localhost"], &[]), FAST, Never);
    let accepted = ReducedChecks::accept(&Actor::User).unwrap();
    for (upstream, host) in [
        (elsewhere.clone(), "127.0.0.1"),
        (elsewhere.with_reduced_checks(accepted), "localhost"),
    ] {
        control.set_upstream(&Actor::User, Some(upstream)).unwrap();
        let started = Instant::now();
        let result = timeout(WAIT, open(&gate, &target(host, 80))).await.unwrap();
        assert_eq!(
            problem(result),
            Some(UpstreamProblem::OtherComputer),
            "{host}"
        );
        assert!(started.elapsed() < Duration::from_secs(1), "it was dialled");
    }
}

/// Counts every use of the password.
#[derive(Clone, Default)]
struct Uses(Arc<AtomicUsize>);

impl AccessLog for Uses {
    fn record(&self, _: &Label, _: AccessReason) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

fn sign_in(uses: &Uses) -> SignIn {
    let password = Secret::new(Label::new("office", "proxy").unwrap(), b"pass".to_vec());
    SignIn::new("alex", password, Box::new(uses.clone())).unwrap()
}

#[tokio::test]
async fn a_refused_password_is_not_tried_again() {
    let (listener, port) = server().await;
    let (backup, mut asked) = http_proxy().await;
    // Two addresses, so a careless client would send the password twice.
    let addresses = ["192.0.2.7", "192.0.2.8"].map(|text| text.parse().unwrap());
    let (gate, control) = start(
        scope(&["a.test", "192.0.2.0/24"], &[]),
        FAST,
        Answers {
            list: vec![addresses.to_vec()],
            asked: Arc::default(),
        },
    );
    let uses = Uses::default();
    let signed = Upstream::new(
        ProxyProtocol::Socks5,
        Host::parse("127.0.0.1").unwrap(),
        port,
    );
    let ways = vec![signed.with_sign_in(sign_in(&uses)), proxy(backup)];
    control
        .set_upstreams(&Actor::User, Upstreams::new(Way::Through(ways)))
        .unwrap();
    let play = async {
        let (mut accepted, _) = listener.accept().await.unwrap();
        let mut offer = [0; 4];
        accepted.read_exact(&mut offer).await.unwrap();
        accepted.write_all(&[5, 2]).await.unwrap();
        let mut message = [0; 11];
        accepted.read_exact(&mut message).await.unwrap();
        assert_eq!(&message, b"\x01\x04alex\x04pass");
        accepted.write_all(&[1, 1]).await.unwrap();
        let mut rest = Vec::new();
        let _ = accepted.read_to_end(&mut rest).await;
        assert!(rest.is_empty(), "the target was named");
    };
    let here = target("a.test", 443);
    let (result, ()) = tokio::join!(open(&gate, &here), play);
    assert_eq!(problem(result), Some(UpstreamProblem::SignInRefused));
    assert_eq!(uses.0.load(Ordering::SeqCst), 1);
    assert_no_connection(&listener).await;
    assert!(
        asked.try_recv().is_err(),
        "a wrong password hid behind the next proxy"
    );
}

/// Once a proxy knows the target, the target may have been contacted.
#[tokio::test]
async fn a_proxy_that_was_told_the_target_is_the_last_one() {
    let (listener, port) = server().await;
    let (backup, mut asked) = http_proxy().await;
    let (gate, control) = start(scope(&["127.0.0.1"], &[]), FAST, Never);
    let ways = Upstreams::new(Way::Through(vec![proxy(port), proxy(backup)]));
    control.set_upstreams(&Actor::User, ways).unwrap();
    let play = async {
        let (mut accepted, _) = listener.accept().await.unwrap();
        let mut buffer = [0; 1024];
        assert!(accepted.read(&mut buffer).await.unwrap() > 0);
        accepted
            .write_all(b"HTTP/1.1 504 Gateway Timeout\r\n\r\n")
            .await
            .unwrap();
    };
    let here = target("127.0.0.1", 9);
    let (result, ()) = tokio::join!(open(&gate, &here), play);
    assert_eq!(problem(result), Some(UpstreamProblem::TargetUnreachable));
    assert!(asked.try_recv().is_err());
    assert_eq!(gate.used_requests(), 1);
}

#[tokio::test]
async fn an_excluded_address_is_named_to_no_proxy() {
    let (port, mut asked) = http_proxy().await;
    let resolver = Answers {
        list: vec![vec!["93.184.216.34".parse().unwrap()]],
        asked: Arc::default(),
    };
    let rules = scope(&["a.test"], &["93.184.216.0/24"]);
    let (gate, control) = start(rules, FAST, resolver);
    let dead = proxy(closed_port().await);
    let ways = Upstreams::new(Way::Through(vec![dead, proxy(port)]));
    control.set_upstreams(&Actor::User, ways).unwrap();
    let result = open(&gate, &target("a.test", 443)).await;
    assert!(matches!(
        result,
        Err(GateError::Blocked(Block::Excluded { .. }))
    ));
    assert!(asked.try_recv().is_err());
}

#[tokio::test]
async fn reduced_checks_send_names_and_are_visible() {
    let (port, mut asked) = http_proxy().await;
    let (gate, control) = start(scope(&["*.corp.test"], &["x.corp.test"]), FAST, Never);
    let accepted = ReducedChecks::accept(&Actor::User).unwrap();
    let upstream = proxy(port).with_reduced_checks(accepted);
    control.set_upstream(&Actor::User, Some(upstream)).unwrap();
    assert!(gate.has_reduced_checks());
    let client = open(&gate, &http("a.corp.test", 80)).await.unwrap();
    assert_eq!(client.address(), None);
    assert_eq!(
        asked.recv().await.unwrap(),
        "CONNECT a.corp.test:80 HTTP/1.1"
    );
    let other = client
        .requests()
        .begin(&http("b.corp.test", 80), "/", &mut vec![]);
    assert!(matches!(other, Err(GateError::WrongConnection)));

    // Names, addresses and own ports are still checked.
    control.protect_port(8080);
    for blocked in [
        http("x.corp.test", 80),
        http("127.0.0.1", 80),
        http("a.corp.test", 8080),
    ] {
        assert!(open(&gate, &blocked).await.is_err(), "{blocked}");
    }
    assert!(asked.try_recv().is_err());

    // Leaving the reduced state closes what was opened in it.
    assert_eq!(control.set_upstream(&Actor::User, None), Ok(1));
    assert!(!gate.has_reduced_checks());
}

#[tokio::test]
async fn an_own_listener_cannot_be_reached_through_a_proxy() {
    let (port, mut asked) = http_proxy().await;
    let (gate, control) = start(scope(&["127.0.0.1"], &[]), FAST, Never);
    control
        .set_upstream(&Actor::User, Some(proxy(port)))
        .unwrap();
    control.protect_port(4321);
    let through = open(&gate, &target("127.0.0.1", 4321)).await;
    assert!(matches!(through, Err(GateError::OwnListener)));
    // A loop through Rawbyte's own capture listener.
    control.protect_port(port);
    let looped = open(&gate, &target("127.0.0.1", 9)).await;
    assert!(matches!(looped, Err(GateError::OwnListener)));
    assert!(asked.try_recv().is_err());
}

#[tokio::test]
async fn a_proxy_that_becomes_an_own_listener_is_refused() {
    let (listener, port) = server().await;
    let (gate, control) = start(scope(&["127.0.0.1"], &[]), FAST, Never);
    control
        .set_upstream(&Actor::User, Some(proxy(port)))
        .unwrap();
    let here = target("127.0.0.1", 9);
    let play_proxy = async {
        let (mut accepted, _) = listener.accept().await.unwrap();
        control.protect_port(port);
        accepted
            .write_all(b"HTTP/1.1 200 OK\r\n\r\n")
            .await
            .unwrap();
        accepted
    };
    let (result, _accepted) = tokio::join!(open(&gate, &here), play_proxy);
    assert!(matches!(result, Err(GateError::OwnListener)));
}

#[tokio::test]
async fn stop_ends_a_proxy_that_never_answers() {
    let (listener, port) = server().await;
    let (gate, control) = start(scope(&["127.0.0.1"], &[]), FAST, Never);
    control
        .set_upstream(&Actor::User, Some(proxy(port)))
        .unwrap();
    let task = tokio::spawn({
        let gate = gate.clone();
        async move { open(&gate, &target("127.0.0.1", 9)).await }
    });
    let (mut accepted, _) = listener.accept().await.unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    gate.stop().saved.unwrap();
    let result = timeout(Duration::from_secs(1), task).await.unwrap();
    assert!(matches!(result.unwrap(), Err(GateError::Stopped)));
    let mut received = Vec::new();
    let end = timeout(WAIT, accepted.read_to_end(&mut received)).await;
    assert!(end.is_ok(), "the socket to the proxy is still open");
}

// -----------------------------------------------------------------------------
// Explanations
// -----------------------------------------------------------------------------

#[tokio::test]
async fn an_explanation_agrees_with_the_gate() {
    let (listener, port) = server().await;
    let resolver = || Answers {
        list: vec![vec!["127.0.0.1".parse().unwrap()]],
        asked: Arc::default(),
    };
    let (gate, control) = start(
        scope(
            &["a.test", "127.0.0.0/24", "8.8.8.0/24"],
            &["x.a.test", "127.0.0.7"],
        )
        .with_banned([TestKind::Load]),
        FAST,
        resolver(),
    );
    control.protect_port(9);
    let mut allowed = 0;
    for host in [
        "a.test",
        "x.a.test",
        "b.test",
        "127.0.0.1",
        "127.0.0.7",
        "127.0.1.1",
    ] {
        for port in [port, 9] {
            for kind in [TestKind::Manual, TestKind::Load] {
                let query = Query {
                    target: target(host, port),
                    path: None,
                    kind,
                    lookup: true,
                };
                let explained = gate.explain(&query).await;
                let real = gate.connect(&query.target, kind).await;
                assert_eq!(
                    explained.verdict == Verdict::Allowed,
                    real.is_ok(),
                    "{explained:?} but {real:?}"
                );
                allowed += usize::from(real.is_ok());
            }
        }
    }
    assert_eq!(allowed, 2);
    let used = gate.used_requests();
    let query = Query {
        target: target("a.test", port),
        path: Some("/".into()),
        kind: TestKind::Manual,
        lookup: false,
    };
    assert_eq!(gate.explain(&query).await.verdict, Verdict::Unknown);
    assert_eq!(gate.used_requests(), used, "explaining is free");
    gate.stop().saved.unwrap();
    assert_eq!(gate.explain(&query).await.verdict, Verdict::Blocked);
    drop(listener);
}

#[tokio::test]
async fn an_explanation_lists_every_check_and_names_the_rule() {
    let (gate, _control) = start(scope(&["*.a.test"], &["x.a.test/admin"]), FAST, Never);
    // `Never` also proves that a blocked name is not looked up.
    let explained = gate
        .explain(&Query {
            target: http("x.a.test", 80),
            path: Some("/%61dmin".into()),
            kind: TestKind::Manual,
            lookup: true,
        })
        .await;
    assert_eq!(
        serde_json::to_value(&explained).unwrap(),
        serde_json::json!({
            "target": "http://x.a.test:80",
            "verdict": "blocked",
            "reduced_checks": false,
            "checks": [
                {"step": "stop_switch", "outcome": "passed", "rule": null, "address": null, "reason": null},
                {"step": "expiry", "outcome": "passed", "rule": null, "address": null, "reason": null},
                {"step": "testing_hours", "outcome": "passed", "rule": null, "address": null, "reason": null},
                {"step": "exclusions", "outcome": "blocked", "rule": "x.a.test/admin", "address": null,
                 "reason": "excluded by the rule `x.a.test/admin`"},
                {"step": "inclusions", "outcome": "passed", "rule": "*.a.test", "address": null, "reason": null},
                {"step": "test_kind", "outcome": "passed", "rule": null, "address": null, "reason": null},
                {"step": "limits", "outcome": "passed", "rule": null, "address": null, "reason": null},
                {"step": "lookup", "outcome": "not_checked", "rule": null, "address": null,
                 "reason": "an earlier check blocks this target"},
                {"step": "address", "outcome": "not_checked", "rule": null, "address": null,
                 "reason": "an earlier check blocks this target"},
            ]
        })
    );
}

#[tokio::test]
async fn a_message_of_a_tool_counts_on_every_connection() {
    let (_listener, port) = server().await;
    let limits = Limits {
        budget: Some(1),
        ..FAST
    };
    let (gate, control) = start(scope(&["127.0.0.1"], &[]), limits, Never);
    let here = target("127.0.0.1", port);
    let stream = browsing_of(&control).connect(&here).await.unwrap();
    let requests = stream.requests();
    let banned = scope(&["127.0.0.1"], &[]).with_banned([TestKind::Scan]);
    control.set_scope(&Actor::User, banned).unwrap();
    let refused = requests.count_message(TestKind::Scan);
    assert!(matches!(refused, Err(GateError::Blocked(_))));
    assert_eq!(gate.used_requests(), 0);
    let permit = requests.count_message(TestKind::Manual).unwrap();
    assert_eq!(gate.used_requests(), 1);
    drop(permit);
    let refused = requests.count_message(TestKind::Manual);
    assert!(matches!(refused, Err(GateError::Limit(LimitError::Budget))));
    control
        .set_scope(&Actor::User, scope(&["b.test"], &[]))
        .unwrap();
    let refused = requests.count_message(TestKind::Manual);
    assert!(matches!(refused, Err(GateError::Blocked(_))));
    let _ = gate.stop();
    let refused = requests.count_message(TestKind::Manual);
    assert!(matches!(refused, Err(GateError::Stopped)));
}
