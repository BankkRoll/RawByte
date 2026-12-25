//! Browsing outside the scope: it works, and nothing but facts remains.

use std::time::Duration;

use rawbyte_client::Message;
use rawbyte_core::actor::Actor;
use rawbyte_gate::TestKind;
use rawbyte_proxy::{
    Action, Content, DecideError, Decider, OutsideReason, Problem, Source, Switches,
};

use crate::support::{Certificate, OK, Plan, Server, World, get, short, soon};

/// Whether any note of the proxy contains this text.
fn is_noted(world: &World, text: &str) -> bool {
    let all = format!(
        "{:?}{:?}{:?}",
        world.notes.facts(),
        world.notes.events(),
        world.proxy.intercept().waiting()
    );
    all.contains(text)
}

#[tokio::test]
async fn plain_http_passes_unchanged_and_leaves_only_facts() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.test"], &[]).await;
    let port = server.port;
    let rest =
        format!("Host: b.test:{port}\r\nX-Token: classified\r\nContent-Length: 6\r\n\r\nhidden");
    let mut tab = world.browser().await;
    for _ in 0..2 {
        tab.write(format!(
            "POST http://b.test:{port}/private HTTP/1.1\r\n{rest}"
        ))
        .await;
        tab.expect(OK).await;
    }
    let sent = format!("POST /private HTTP/1.1\r\n{rest}");
    assert_eq!(server.log.text(), sent.repeat(2));
    assert_eq!(server.log.connections(), 1, "the connection is used again");
    let facts = world.notes.all_facts(2).await;
    for fact in facts {
        assert_eq!(fact.method.as_deref(), Some("POST"));
        assert_eq!(fact.status, Some(200));
        assert_eq!(fact.sent, sent.len() as u64);
        assert_eq!(fact.received, OK.len() as u64);
        assert_eq!(fact.reason, OutsideReason::NotIncluded);
    }
    assert!(world.notes.records().is_empty());
    for text in ["private", "classified", "hidden"] {
        assert!(!is_noted(&world, text), "{text}");
    }
}

#[tokio::test]
async fn the_person_can_switch_the_facts_off() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.test"], &[]).await;
    world.proxy.set_stores_outside(false);
    let mut tab = world.browser().await;
    tab.write(get("b.test", server.port, "/")).await;
    tab.expect(OK).await;
    world.proxy.set_stores_outside(true);
    tab.write(get("b.test", server.port, "/")).await;
    tab.expect(OK).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(world.notes.facts().len(), 1);
}

#[tokio::test]
async fn an_excluded_path_passes_only_as_the_browser_sent_it() {
    let certificate = Certificate::new("a.test");
    let server = Server::secure(&certificate, OK).await;
    let world = Plan::new(&["a.test"], &["a.test/admin"])
        .trusting(&certificate)
        .start()
        .await;
    let port = server.port;
    let mut browser = world.secure("a.test", port, &[]).await;
    let sent = format!(
        "GET /admin?token=classified HTTP/1.1\r\nhoST: a.test:{port}\r\nCookie: classified\r\n\r\n"
    );
    browser.tab.write(&sent).await;
    browser.tab.expect(OK).await;
    assert_eq!(server.log.text(), sent, "byte for byte, once");
    let facts = world.notes.all_facts(1).await;
    assert_eq!(
        facts[0].reason,
        OutsideReason::Excluded("a.test/admin".into())
    );
    assert_eq!(facts[0].status, Some(200));
    assert!(world.notes.records().is_empty());
    for text in ["token", "classified"] {
        assert!(!is_noted(&world, text), "{text}");
    }

    // A path in scope on the same connection is captured as usual.
    browser.tab.write(short("a.test", port, "/open")).await;
    browser.tab.expect(OK).await;
    assert_eq!(world.notes.finished(1).await[0].opening.path, "/open");
}

#[tokio::test]
async fn a_failed_request_outside_is_not_repeated() {
    let server = Server::run(None, |mut peer| async move {
        peer.request().await;
    })
    .await;
    let world = World::new(&["a.test"], &["a.test/admin"]).await;
    for (host, path) in [("a.test", "/admin"), ("b.test", "/")] {
        let mut tab = world.browser().await;
        tab.write(get(host, server.port, path)).await;
        assert!(tab.rest_text().await.starts_with("HTTP/1.1 502"));
    }
    assert_eq!(server.log.connections(), 2);
}

#[tokio::test]
async fn bytes_that_nobody_asked_for_end_an_idle_connection() {
    for is_late in [false, true] {
        let server = Server::run(None, move |mut peer| async move {
            let request = peer.request().await.unwrap_or_default();
            if request.starts_with("GET /end ") {
                return;
            }
            let answer = [OK, if is_late { "" } else { OK }].concat();
            peer.write(answer).await;
            if is_late {
                tokio::time::sleep(Duration::from_millis(50)).await;
                peer.write(OK).await;
            }
            peer.wait_for_close().await;
        })
        .await;
        let world = World::new(&["a.test"], &[]).await;
        let mut tab = world.browser().await;
        for _ in 0..2 {
            tab.write(get("b.test", server.port, "/")).await;
            tab.expect(OK).await;
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
        assert_eq!(server.log.connections(), 2);
        // The first request on a new connection to the server, so its failure is shown.
        tab.write(get("b.test", server.port, "/end")).await;
        assert!(tab.rest_text().await.starts_with("HTTP/1.1 502"));
        assert_eq!(server.log.connections(), 3);
    }
}

#[tokio::test]
async fn a_second_receiver_ends_a_request_outside() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.test"], &["a.test/admin"]).await;
    let port = server.port;
    for (host, lines) in [
        ("a.test", "Host: b.test\r\n".to_owned()),
        ("a.test", String::new()),
        (
            "a.test",
            format!("Host: a.test:{port}\r\nX-Forwarded-Host: b.test\r\n"),
        ),
        (
            "b.test",
            format!("Host: b.test:{port}\r\nHost: a.test:{port}\r\n"),
        ),
        (
            "b.test",
            format!("Host: b.test:{port}\r\nX-Rewrite-URL: /x\r\n"),
        ),
    ] {
        let mut tab = world.browser().await;
        tab.write(format!(
            "GET http://{host}:{port}/admin HTTP/1.1\r\n{lines}\r\n"
        ))
        .await;
        let answer = tab.rest_text().await;
        assert!(answer.starts_with("HTTP/1.1 400"), "{lines:?}: {answer}");
    }
    assert_eq!(server.log.connections(), 0);
}

#[tokio::test]
async fn what_somebody_changed_never_leaves_the_scope() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.test"], &["a.test/admin"]).await;
    let port = server.port;
    world.hold(Switches {
        requests: true,
        ..Switches::default()
    });
    for actor in [Actor::User, Actor::Pack { name: "p".into() }] {
        let mut tab = world.browser().await;
        tab.write(get("a.test", port, "/open")).await;
        let item = world.held().await;
        let edited = Message::Http1(short("a.test", port, "/admin").as_str().into());
        let by = Decider {
            actor,
            kind: TestKind::Scan,
        };
        world
            .proxy
            .intercept()
            .decide(item.item, &by, Action::EditRequest(edited))
            .unwrap();
        let answer = tab.rest_text().await;
        assert!(answer.starts_with("HTTP/1.1 403"), "{answer}");
    }
    assert_eq!(server.log.connections(), 0);
}

#[tokio::test]
async fn a_held_request_outside_shows_only_that_it_waits() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.test"], &["a.test/admin"]).await;
    let port = server.port;
    let requests_only = Switches {
        requests: true,
        ..Switches::default()
    };
    world.hold(requests_only);
    let mut tab = world.browser().await;
    tab.write(get("a.test", port, "/admin/detail")).await;
    tab.expect(OK).await;

    world.hold(Switches {
        outside: true,
        ..requests_only
    });
    let mut tab = world.browser().await;
    tab.write(get("a.test", port, "/admin/detail")).await;
    let item = world.held().await;
    let expected = Content::Outside {
        method: "GET".into(),
    };
    assert_eq!(*item.content, expected);
    assert_eq!(item.exchange, 0);
    assert!(!is_noted(&world, "detail"));
    let edit = Action::EditRequest(Message::Http1("GET / HTTP/1.1\r\n\r\n".into()));
    let decided = world
        .proxy
        .intercept()
        .decide(item.item, &crate::support::person(), edit);
    assert_eq!(decided, Err(DecideError::Outside));
    world.decide(&item, Action::Forward);
    tab.expect(OK).await;

    tab.write(get("a.test", port, "/admin/detail")).await;
    let item = world.held().await;
    world.decide(&item, Action::Drop);
    assert!(tab.rest_text().await.starts_with("HTTP/1.1 403"));
    assert_eq!(server.log.text().matches("/admin").count(), 2);
}

#[tokio::test]
async fn a_name_that_leads_here_is_refused_outside_the_scope() {
    let server = Server::answering(OK).await;
    let mut plan = Plan::new(&[], &[]);
    // Without the rule for this machine's address.
    plan.scope = crate::support::scope(&["a.test"], &[]);
    let world = plan.start().await;
    let mut tab = world.browser().await;
    tab.write(get("rebound.test", server.port, "/")).await;
    let answer = tab.rest_text().await;
    assert!(answer.starts_with("HTTP/1.1 403"), "{answer}");
    assert!(answer.contains(Problem::LocalAddress.next_step()));
    let mut tab = world.browser().await;
    tab.write(format!(
        "CONNECT rebound.test:{} HTTP/1.1\r\n\r\n",
        server.port
    ))
    .await;
    assert!(tab.rest_text().await.starts_with("HTTP/1.1 403"));
    assert_eq!(server.log.text(), "", "nothing was sent");

    for host in ["localhost", "127.0.0.1"] {
        let mut tab = world.browser().await;
        tab.write(get(host, server.port, "/")).await;
        tab.expect(OK).await;
    }
    // In scope, an address of this machine needs its own rule as well.
    let mut tab = world.browser().await;
    tab.write(get("a.test", server.port, "/")).await;
    assert!(tab.rest_text().await.starts_with("HTTP/1.1 403"));
}

#[tokio::test]
async fn a_website_may_switch_protocols_outside() {
    let server = Server::run(None, |mut peer| async move {
        peer.request().await;
        peer.write("HTTP/1.1 101 Go\r\nUpgrade: websocket\r\n\r\nfirst")
            .await;
        assert_eq!(peer.read().await.unwrap(), b"ping");
        peer.write("pong").await;
    })
    .await;
    let world = World::new(&["a.test"], &[]).await;
    let mut tab = world.browser().await;
    let port = server.port;
    tab.write(format!(
        "GET http://b.test:{port}/ HTTP/1.1\r\nHost: b.test:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\r\n"
    ))
    .await;
    tab.expect("HTTP/1.1 101 Go\r\nUpgrade: websocket\r\n\r\nfirst")
        .await;
    tab.write("ping").await;
    assert_eq!(tab.rest_text().await, "pong");
    drop(tab);
    let facts = world.notes.all_facts(1).await;
    assert_eq!(facts[0].status, Some(101));
    assert!(world.notes.records().is_empty());
}

#[tokio::test]
async fn browsing_has_no_limits_and_a_tool_has_them() {
    let server = Server::answering(OK).await;
    let slow = rawbyte_gate::Limits {
        budget: Some(2),
        ..crate::support::FAST
    };
    let mut plan = Plan::new(&["a.test"], &[]);
    plan.limits = slow;
    let world = plan.start().await;
    let mut tab = world.browser().await;
    for _ in 0..10 {
        tab.write(get("a.test", server.port, "/")).await;
        tab.expect(OK).await;
    }
    assert_eq!(world.gate.used_requests(), 0);

    let mut plan = Plan::new(&["a.test"], &[]);
    plan.limits = slow;
    plan.settings.source = Source::Tool(TestKind::Crawl);
    let world = plan.start().await;
    let mut tab = world.browser().await;
    for _ in 0..2 {
        tab.write(get("a.test", server.port, "/")).await;
        tab.expect(OK).await;
    }
    tab.write(get("a.test", server.port, "/")).await;
    let answer = soon(tab.rest_text()).await;
    assert!(answer.starts_with("HTTP/1.1 503"), "{answer}");
}

#[tokio::test]
async fn an_edit_by_a_tool_has_limits_and_one_by_the_person_has_none() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.test"], &[]).await;
    world.hold(Switches {
        requests: true,
        ..Switches::default()
    });
    for (actor, used) in [(Actor::User, 0), (Actor::Script { name: "s".into() }, 1)] {
        let mut tab = world.browser().await;
        tab.write(get("a.test", server.port, "/1")).await;
        let item = world.held().await;
        let edited = Message::Http1(short("a.test", server.port, "/2").as_str().into());
        let by = Decider {
            actor,
            kind: TestKind::Manual,
        };
        world
            .proxy
            .intercept()
            .decide(item.item, &by, Action::EditRequest(edited))
            .unwrap();
        tab.expect(OK).await;
        assert_eq!(world.gate.used_requests(), used);
    }
}
