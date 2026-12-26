//! Holding requests and responses for a decision.

use rawbyte_client::Message;
use rawbyte_proxy::{
    Action, Content, DecideError, Decider, Event, Outcome, Part, Reply, Switches, WhenOff,
};

use crate::support::{
    OK, Plan, REQUESTS, Server, World, confirmed, eventually, get, script, short,
};

const RESPONSES: Switches = Switches {
    requests: false,
    responses: true,
    messages: false,
    outside: false,
};

#[tokio::test]
async fn a_request_waits_and_can_be_changed_dropped_or_answered() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.localhost"], &[]).await;
    let port = server.port;
    world.hold(REQUESTS);
    let mut tab = world.browser().await;

    tab.write(get("a.localhost", port, "/1")).await;
    let item = world.held().await;
    let original = short("a.localhost", port, "/1");
    assert_eq!(
        *item.content,
        Content::Request(Message::Http1(original.as_str().into()))
    );
    assert!(tab.is_quiet().await);
    assert_eq!(server.log.connections(), 0, "nothing leaves while it waits");
    world.decide(&item, Action::Forward);
    tab.expect(OK).await;

    tab.write(get("a.localhost", port, "/2")).await;
    // An edit is sent exactly as written.
    let edited = format!("GET /edited HTTP/1.1\r\nhOsT:a.localhost:{port}\r\nX:  y \r\n\r\n");
    let message = Message::Http1(edited.as_str().into());
    world.decide(&world.held().await, Action::EditRequest(message));
    tab.expect(OK).await;

    tab.write(get("a.localhost", port, "/3")).await;
    let answer = "HTTP/1.1 418 No\r\nContent-Length: 3\r\n\r\nown";
    let reply = Reply::Http1(answer.into());
    world.decide(&world.held().await, Action::Answer(reply));
    tab.expect(answer).await;

    tab.write(get("a.localhost", port, "/4")).await;
    world.decide(&world.held().await, Action::Drop);
    assert!(tab.rest_text().await.contains("dropped"));

    assert_eq!(server.log.text(), format!("{original}{edited}"));
    let records = world.notes.finished(4).await;
    assert_eq!(records[0].text(Part::Sent), "");
    assert_eq!(
        records[1].text(Part::Received),
        short("a.localhost", port, "/2")
    );
    assert_eq!(records[1].text(Part::Sent), edited);
    assert_eq!(records[2].text(Part::Delivered), answer);
    assert_eq!(records[2].text(Part::Response), "");
    assert_eq!(records[3].ending().outcome, Outcome::Dropped);
}

#[tokio::test]
async fn an_answer_waits_and_can_be_changed_or_dropped() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.localhost"], &[]).await;
    world.hold(RESPONSES);
    let mut tab = world.browser().await;
    let request = get("a.localhost", server.port, "/");
    let edited = "HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nedited";

    tab.write(&request).await;
    let item = world.held().await;
    assert_eq!(*item.content, Content::Response(Reply::Http1(OK.into())));
    assert!(tab.is_quiet().await);
    world.decide(&item, Action::Forward);
    tab.expect(OK).await;

    tab.write(&request).await;
    let reply = Reply::Http1(edited.into());
    world.decide(&world.held().await, Action::Answer(reply));
    tab.expect(edited).await;

    // Bytes behind the end would become the answer to the next request.
    tab.write(&request).await;
    let reply = Reply::Http1(format!("{edited}HTTP/1.1 200 poison").into());
    world.decide(&world.held().await, Action::Answer(reply));
    assert_eq!(tab.rest_text().await, edited);

    let mut tab = world.browser().await;
    tab.write(&request).await;
    world.decide(&world.held().await, Action::Drop);
    assert!(tab.rest_text().await.contains("dropped"));

    let records = world.notes.finished(4).await;
    assert_eq!(records[1].text(Part::Response), OK);
    assert_eq!(records[1].text(Part::Delivered), edited);
    assert_eq!(records[0].text(Part::Delivered), "");
    assert_eq!(records[3].ending().outcome, Outcome::Dropped);
}

#[tokio::test]
async fn switching_off_says_what_happens_to_waiting_items() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.localhost"], &[]).await;
    for (when_off, start) in [
        (WhenOff::Forward, "HTTP/1.1 200"),
        (WhenOff::Drop, "HTTP/1.1 403"),
    ] {
        world.hold(REQUESTS);
        let mut tab = world.browser().await;
        tab.write(get("a.localhost", server.port, "/")).await;
        world.held().await;
        let intercept = world.proxy.intercept();
        assert_eq!(intercept.set(Switches::default(), when_off), 1);
        assert!(tab.head().await.starts_with(start));
    }
}

#[tokio::test]
async fn a_browser_that_leaves_takes_its_item_along() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.localhost"], &[]).await;
    for switches in [REQUESTS, RESPONSES] {
        world.hold(switches);
        let mut tab = world.browser().await;
        tab.write(get("a.localhost", server.port, "/")).await;
        world.held().await;
        drop(tab);
        eventually(|| world.proxy.intercept().waiting().is_empty().then_some(())).await;
    }
    for record in world.notes.finished(2).await {
        assert_eq!(record.ending().outcome, Outcome::Interrupted);
    }
}

#[tokio::test]
async fn what_cannot_wait_passes_and_is_reported() {
    let large = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: 5000\r\n\r\n{}",
        "x".repeat(5000)
    );
    let events =
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: 3\r\n\r\n:\n\n";
    for answer in [large.as_str(), events] {
        let server = Server::answering(answer).await;
        let world = Plan::new(&["a.localhost"], &[])
            .change(|settings| settings.limits.held_bytes = 1000)
            .start()
            .await;
        world.hold(RESPONSES);
        let mut tab = world.browser().await;
        tab.write(get("a.localhost", server.port, "/")).await;
        tab.expect(answer).await;
        let records = world.notes.finished(1).await;
        let number = records[0].opening.number;
        assert_eq!(world.notes.events(), [Event::NotHeld { number }]);
    }
}

#[tokio::test]
async fn a_redirect_of_a_script_needs_the_person() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.localhost"], &[]).await;
    world.hold(REQUESTS);
    let mut tab = world.browser().await;
    tab.write(get("a.localhost", server.port, "/")).await;
    let item = world.held().await.item;
    let page = "HTTP/1.1 302 Found\r\nLocation: http://c.localhost/\r\nContent-Length: 0\r\n\r\n";
    let action = Action::Answer(Reply::Http1(page.into()));
    let decide = |by: &Decider| world.proxy.intercept().decide(item, by, action.clone());
    assert_eq!(decide(&script()), Err(DecideError::NotConfirmed));
    assert!(tab.is_quiet().await);
    decide(&confirmed(script(), item, &action)).unwrap();
    tab.expect(page).await;
    assert_eq!(server.log.connections(), 0);
}

/// A site in scope can redirect to any address that a request names.
#[tokio::test]
async fn a_request_changed_by_a_script_needs_the_person() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.localhost"], &[]).await;
    world.hold(REQUESTS);
    let mut tab = world.browser().await;
    tab.write(get("a.localhost", server.port, "/")).await;
    let item = world.held().await.item;
    let path = "/login?next=http://c.localhost/";
    let edited = short("a.localhost", server.port, path);
    let action = Action::EditRequest(Message::Http1(edited.as_str().into()));
    let decide = |by: &Decider| world.proxy.intercept().decide(item, by, action.clone());
    assert_eq!(decide(&script()), Err(DecideError::NotConfirmed));
    assert!(tab.is_quiet().await);
    assert_eq!(world.held().await.item, item, "it goes on waiting");
    assert_eq!(server.log.connections(), 0);
    decide(&confirmed(script(), item, &action)).unwrap();
    tab.expect(OK).await;
    assert_eq!(server.log.text(), edited);
    assert_eq!(world.gate.used_requests(), 1, "it counts as a test");
}

/// A browser reads no body after `HEAD`, so these bytes would be its answer from another site.
#[tokio::test]
async fn an_edited_method_cannot_split_the_answer() {
    let inner = "HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nspoof";
    let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", inner.len());
    let server = Server::answering(format!("{head}{inner}")).await;
    let world = World::new(&["a.localhost"], &[]).await;
    let port = server.port;
    let asked = get("a.localhost", port, "/");
    let edited = short("a.localhost", port, "/");
    let as_head = |text: &str| text.replacen("GET", "HEAD", 1);
    for (asked, edited) in [
        (as_head(&asked), edited.clone()),
        (asked.clone(), as_head(&edited)),
    ] {
        world.hold(REQUESTS);
        let mut tab = world.browser().await;
        tab.write(asked).await;
        let edit = Action::EditRequest(Message::Http1(edited.as_str().into()));
        world.decide(&world.held().await, edit);
        world.hold(Switches::default());
        assert_eq!(tab.head().await, head);
        tab.try_write(get("b.localhost", port, "/")).await;
        assert_eq!(tab.rest_text().await, "", "the connection ends");
    }

    // The same with an answer that somebody wrote.
    world.hold(REQUESTS);
    let mut tab = world.browser().await;
    tab.write(as_head(&get("a.localhost", port, "/"))).await;
    let reply = Reply::Http1(format!("{head}{inner}").into());
    world.decide(&world.held().await, Action::Answer(reply));
    assert_eq!(tab.head().await, head);
    assert_eq!(tab.rest_text().await, "");
}

#[tokio::test]
async fn an_edit_is_not_kept_when_the_host_has_left_the_scope() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.localhost"], &[]).await;
    world.hold(REQUESTS);
    let mut tab = world.browser().await;
    tab.write(get("a.localhost", server.port, "/")).await;
    let item = world.held().await;
    world.set_scope(&["c.localhost"], &[]);
    let edited = short("a.localhost", server.port, "/edited");
    let edit = Action::EditRequest(Message::Http1(edited.as_str().into()));
    world.decide(&item, edit);
    assert!(tab.rest_text().await.starts_with("HTTP/1.1 403"));
    let records = world.notes.finished(1).await;
    assert_eq!(records[0].text(Part::Sent), "");

    world.set_scope(&["a.localhost"], &[]);
    world.hold(RESPONSES);
    let mut tab = world.browser().await;
    tab.write(get("a.localhost", server.port, "/")).await;
    let item = world.held().await;
    world.set_scope(&["c.localhost"], &[]);
    let edited = Reply::Http1("HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n".into());
    world.decide(&item, Action::Answer(edited));
    assert!(tab.rest_text().await.starts_with("HTTP/1.1 403"));
    let records = world.notes.finished(2).await;
    assert_eq!(records[1].text(Part::Delivered), "");
    assert_eq!(server.log.connections(), 1);
}

#[tokio::test]
async fn a_request_that_enters_the_scope_while_it_waits_is_recorded() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.localhost"], &[]).await;
    world.hold(Switches {
        outside: true,
        ..REQUESTS
    });
    let mut tab = world.browser().await;
    tab.write(get("b.localhost", server.port, "/")).await;
    let item = world.held().await;
    world.set_scope(&["a.localhost", "b.localhost"], &[]);
    world.decide(&item, Action::Forward);
    tab.expect(OK).await;
    assert_eq!(world.notes.finished(1).await[0].text(Part::Response), OK);
    assert!(world.notes.facts().is_empty());
}

#[tokio::test]
async fn items_that_wait_do_not_stop_other_sites() {
    let server = Server::answering(OK).await;
    let world = Plan::new(&["a.localhost", "c.localhost"], &[])
        .change(|settings| settings.limits.exchanges = 2)
        .start()
        .await;
    world.hold(REQUESTS);
    let mut tabs = Vec::new();
    for _ in 0..3 {
        let mut tab = world.browser().await;
        tab.write(get("a.localhost", server.port, "/")).await;
        tabs.push(tab);
    }
    let intercept = world.proxy.intercept();
    eventually(|| (intercept.waiting().len() == 3).then_some(())).await;
    intercept.skip_hosts(vec![rawbyte_gate::Host::parse("c.localhost").unwrap()]);
    for host in ["b.localhost", "c.localhost"] {
        let mut tab = world.browser().await;
        tab.write(get(host, server.port, "/")).await;
        tab.expect(OK).await;
    }
}
