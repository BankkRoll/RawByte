//! New messages on an open `WebSocket`.

use std::time::Duration;

use rawbyte_core::actor::Actor;
use rawbyte_gate::{Limits, TestKind};
use rawbyte_proxy::{
    ConfirmedInjection, Direction, Fate, InjectError, Injection, Injector, Problem, Source,
    Switches,
};
use tokio::time::{sleep, timeout};

use crate::{
    socket::{echo, frame, open},
    support::{FAST, Plan, Server, Tab, World, eventually},
};

fn message(world: &World, direction: Direction, payload: &[u8]) -> Injection {
    Injection {
        exchange: world.proxy.open_sockets()[0].exchange,
        direction,
        is_text: true,
        payload: payload.to_vec(),
    }
}

const fn person() -> Injector {
    Injector {
        actor: Actor::User,
        kind: TestKind::Manual,
        confirmed: None,
    }
}

fn tool(confirmed: Option<Injection>) -> Injector {
    Injector {
        actor: Actor::Script { name: "s".into() },
        kind: TestKind::Scan,
        confirmed: confirmed.map(ConfirmedInjection::new),
    }
}

/// Reads one short masked frame.
async fn masked(tab: &mut Tab) -> Vec<u8> {
    let head = tab.exactly(6).await;
    assert_eq!((head[0], head[1] & 0x80), (0x81, 0x80));
    let mut payload = tab.exactly(usize::from(head[1] & 0x7f)).await;
    for (byte, key) in payload.iter_mut().zip(head[2..].iter().cycle()) {
        *byte ^= key;
    }
    payload
}

fn holds(server: &Server, bytes: &[u8]) -> bool {
    let all = server.log.all().concat();
    all.windows(bytes.len()).any(|part| part == bytes)
}

#[tokio::test]
async fn a_person_adds_messages_in_both_directions() {
    let server = echo("").await;
    let world = World::new(&["a.localhost"], &[]).await;
    assert!(world.proxy.open_sockets().is_empty());
    let mut tab = open(&world, server.port, "").await;
    let socket = eventually(|| world.proxy.open_sockets().into_iter().next()).await;
    assert_eq!(socket.target.host.to_string(), "a.localhost");

    let to_server = message(&world, Direction::ToServer, b"new");
    world.proxy.inject(to_server, person()).await.unwrap();
    assert!(!holds(&server, b"new"), "a browser masks what it sends");
    assert_eq!(masked(&mut tab).await, b"new");
    let to_browser = message(&world, Direction::ToBrowser, b"hi");
    world.proxy.inject(to_browser, person()).await.unwrap();
    tab.expect(frame(0x81, b"hi", false)).await;
    // The connection goes on as before.
    tab.write(frame(0x81, b"own", true)).await;
    tab.expect(frame(0x81, b"own", true)).await;
    drop(tab);

    let record = world.notes.finished(1).await.remove(0);
    let found: Vec<_> = record
        .messages
        .iter()
        .map(|m| (m.direction, &m.payload[..], m.added_by.clone()))
        .collect();
    assert_eq!(
        found,
        [
            (Direction::ToServer, &b"new"[..], Some(Actor::User)),
            (Direction::ToBrowser, b"new", None),
            (Direction::ToBrowser, b"hi", Some(Actor::User)),
            (Direction::ToServer, b"own", None),
            (Direction::ToBrowser, b"own", None),
        ]
    );
    assert!(record.messages.iter().all(|m| m.fate == Fate::Forwarded));
    eventually(|| world.proxy.open_sockets().is_empty().then_some(())).await;
}

#[tokio::test]
async fn a_new_message_never_splits_another_one() {
    let server = echo("").await;
    let world = World::new(&["a.localhost"], &[]).await;
    let mut tab = open(&world, server.port, "").await;
    eventually(|| world.proxy.open_sockets().pop()).await;
    let start = frame(0x01, b"first ", true);
    let end = frame(0x80, b"part", true);
    tab.write(&start).await;
    tab.expect(&start).await;
    let injection = message(&world, Direction::ToServer, b"new");
    let adding = world.proxy.inject(injection, person());
    let finishing = async {
        assert!(tab.is_quiet().await, "it waits for the end of the message");
        tab.write(&end).await;
        tab.expect(&end).await;
        assert_eq!(masked(&mut tab).await, b"new");
    };
    let (added, ()) = tokio::join!(adding, finishing);
    added.unwrap();
}

#[tokio::test]
async fn a_new_message_that_nobody_waits_for_is_not_sent() {
    let server = echo("").await;
    let world = World::new(&["a.localhost"], &[]).await;
    let mut tab = open(&world, server.port, "").await;
    eventually(|| world.proxy.open_sockets().pop()).await;
    let start = frame(0x01, b"first ", true);
    tab.write(&start).await;
    tab.expect(&start).await;
    let injection = message(&world, Direction::ToServer, b"new");
    let adding = world.proxy.inject(injection, person());
    assert!(timeout(Duration::from_millis(100), adding).await.is_err());
    let end = frame(0x80, b"part", true);
    tab.write(&end).await;
    tab.expect(&end).await;
    assert!(tab.is_quiet().await);
    drop(tab);
    let record = world.notes.finished(1).await.remove(0);
    assert!(record.messages.iter().all(|m| m.added_by.is_none()));
}

#[tokio::test]
async fn a_new_message_waits_behind_a_held_one() {
    let server = echo("").await;
    let world = World::new(&["a.localhost"], &[]).await;
    let mut tab = open(&world, server.port, "").await;
    eventually(|| world.proxy.open_sockets().pop()).await;
    world.hold(Switches {
        messages: true,
        ..Switches::default()
    });
    tab.write(frame(0x81, b"held", true)).await;
    let item = world.held().await;
    let injection = message(&world, Direction::ToServer, b"new");
    let deciding = async {
        assert!(tab.is_quiet().await);
        world.hold(Switches::default());
        tab.expect(frame(0x81, b"held", true)).await;
        assert_eq!(masked(&mut tab).await, b"new");
    };
    let (added, ()) = tokio::join!(world.proxy.inject(injection, person()), deciding);
    added.unwrap();
    assert_eq!(item.item, 1);
}

#[tokio::test]
async fn a_tool_needs_a_person_for_exactly_this_message() {
    let server = echo("").await;
    let world = World::new(&["a.localhost"], &[]).await;
    let mut tab = open(&world, server.port, "").await;
    eventually(|| world.proxy.open_sockets().pop()).await;
    for direction in [Direction::ToServer, Direction::ToBrowser] {
        let wanted = message(&world, direction, b"new");
        let other = [
            None,
            Some(message(&world, direction, b"old")),
            Some(Injection {
                exchange: 999,
                ..wanted.clone()
            }),
            Some(Injection {
                is_text: false,
                ..wanted.clone()
            }),
        ];
        for confirmed in other {
            let result = world.proxy.inject(wanted.clone(), tool(confirmed)).await;
            assert_eq!(result, Err(InjectError::NotConfirmed));
        }
    }
    assert!(tab.is_quiet().await);
    let wanted = message(&world, Direction::ToServer, b"new");
    let confirmed = tool(Some(wanted.clone()));
    world.proxy.inject(wanted, confirmed).await.unwrap();
    assert_eq!(masked(&mut tab).await, b"new");
    let wanted = message(&world, Direction::ToBrowser, b"new");
    let confirmed = tool(Some(wanted.clone()));
    world.proxy.inject(wanted, confirmed).await.unwrap();
    tab.expect(frame(0x81, b"new", false)).await;
}

#[tokio::test]
async fn a_tool_on_its_own_listener_needs_no_person_but_every_limit() {
    let server = echo("").await;
    let mut plan = Plan::new(&["a.localhost"], &[])
        .change(|settings| settings.source = Source::Tool(TestKind::Crawl));
    // One for the connection, and one for a message.
    plan.limits = Limits {
        budget: Some(2),
        ..FAST
    };
    let world = plan.start().await;
    let mut tab = open(&world, server.port, "").await;
    eventually(|| world.proxy.open_sockets().pop()).await;
    let new = |direction| message(&world, direction, b"new");
    let sent = world.proxy.inject(new(Direction::ToServer), tool(None));
    sent.await.unwrap();
    assert_eq!(masked(&mut tab).await, b"new");
    // Its own browser is not the target.
    let sent = world.proxy.inject(new(Direction::ToBrowser), tool(None));
    sent.await.unwrap();
    tab.expect(frame(0x81, b"new", false)).await;
    for by in [tool(None), person()] {
        let refused = world.proxy.inject(new(Direction::ToServer), by).await;
        let Err(InjectError::Refused(failure)) = refused else {
            panic!("{refused:?}");
        };
        assert_eq!(failure.problem, Problem::Limit);
    }
}

#[tokio::test]
async fn a_message_of_a_tool_is_a_test_on_the_connection_of_a_person() {
    let server = echo("").await;
    let mut plan = Plan::new(&["a.localhost"], &[]);
    plan.limits = Limits {
        per_second: 4,
        budget: Some(2),
        ..FAST
    };
    let world = plan.start().await;
    let mut tab = open(&world, server.port, "").await;
    eventually(|| world.proxy.open_sockets().pop()).await;
    let started = tokio::time::Instant::now();
    for _ in 0..2 {
        let wanted = message(&world, Direction::ToServer, b"new");
        let by = tool(Some(wanted.clone()));
        world.proxy.inject(wanted, by).await.unwrap();
        assert_eq!(masked(&mut tab).await, b"new");
    }
    assert!(started.elapsed() >= Duration::from_millis(250));
    assert_eq!(world.gate.used_requests(), 2);
    let wanted = message(&world, Direction::ToServer, b"new");
    let by = tool(Some(wanted.clone()));
    let refused = world.proxy.inject(wanted.clone(), by).await;
    assert!(matches!(refused, Err(InjectError::Refused(f)) if f.problem == Problem::Limit));
    // The person has no limits here.
    world.proxy.inject(wanted, person()).await.unwrap();
    assert_eq!(masked(&mut tab).await, b"new");
}

#[tokio::test]
async fn a_kind_of_test_that_the_program_bans_sends_no_message() {
    let server = echo("").await;
    let mut plan = Plan::new(&["a.localhost"], &[]);
    plan.scope = plan.scope.with_banned([TestKind::Scan]);
    let world = plan.start().await;
    let mut tab = open(&world, server.port, "").await;
    eventually(|| world.proxy.open_sockets().pop()).await;
    let wanted = message(&world, Direction::ToServer, b"new");
    let by = tool(Some(wanted.clone()));
    let refused = world.proxy.inject(wanted, by).await;
    assert!(matches!(refused, Err(InjectError::Refused(f)) if f.problem == Problem::Outside));
    assert!(tab.is_quiet().await);
}

#[tokio::test]
async fn a_scope_that_changes_while_a_message_waits_counts() {
    let server = echo("").await;
    let world = World::new(&["a.localhost"], &[]).await;
    let mut tab = open(&world, server.port, "").await;
    eventually(|| world.proxy.open_sockets().pop()).await;
    let start = frame(0x01, b"first ", true);
    tab.write(&start).await;
    tab.expect(&start).await;
    let wanted = message(&world, Direction::ToServer, b"new");
    let by = tool(Some(wanted.clone()));
    let narrowing = async {
        sleep(Duration::from_millis(200)).await;
        let scope = crate::support::scope(&["a.localhost", "127.0.0.1"], &[]);
        let scope = scope.with_banned([TestKind::Scan]);
        world.control.set_scope(&Actor::User, scope).unwrap();
        tab.write(frame(0x80, b"part", true)).await;
    };
    let (refused, ()) = tokio::join!(world.proxy.inject(wanted, by), narrowing);
    assert!(matches!(refused, Err(InjectError::Refused(f)) if f.problem == Problem::Outside));
    tab.expect(frame(0x80, b"part", true)).await;
    assert!(tab.is_quiet().await);
}

#[tokio::test]
async fn a_closed_or_unknown_connection_takes_nothing() {
    let server = echo("").await;
    let world = Plan::new(&["a.localhost"], &[])
        .change(|settings| settings.limits.message_bytes = 10)
        .start()
        .await;
    let mut tab = open(&world, server.port, "").await;
    eventually(|| world.proxy.open_sockets().pop()).await;
    let large = message(&world, Direction::ToServer, &[b'x'; 11]);
    let refused = world.proxy.inject(large, person()).await;
    assert_eq!(refused, Err(InjectError::TooLarge));
    let last = message(&world, Direction::ToServer, b"new");
    let other = Injection {
        exchange: 999,
        ..last.clone()
    };
    let refused = world.proxy.inject(other, person()).await;
    assert_eq!(refused, Err(InjectError::Gone));
    let close = frame(0x88, &[3, 232], true);
    tab.write(&close).await;
    tab.expect(&close).await;
    let refused = world.proxy.inject(last, person()).await;
    assert_eq!(refused, Err(InjectError::Gone));
    assert!(tab.is_quiet().await);
}
