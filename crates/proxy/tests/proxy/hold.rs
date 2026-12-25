//! Holding requests and responses for a decision.

use rawbyte_client::Message;
use rawbyte_proxy::{Action, Content, Event, Outcome, Part, Reply, Switches, WhenOff};

use crate::support::{OK, Plan, Server, World, eventually, get, short};

const REQUESTS: Switches = Switches {
    requests: true,
    responses: false,
    messages: false,
    outside: false,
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
    let world = World::new(&["a.test"], &[]).await;
    let port = server.port;
    world.hold(REQUESTS);
    let mut tab = world.browser().await;

    tab.write(get("a.test", port, "/1")).await;
    let item = world.held().await;
    let original = short("a.test", port, "/1");
    assert_eq!(
        *item.content,
        Content::Request(Message::Http1(original.as_str().into()))
    );
    assert!(tab.is_quiet().await);
    assert_eq!(server.log.connections(), 0, "nothing leaves while it waits");
    world.decide(&item, Action::Forward);
    tab.expect(OK).await;

    tab.write(get("a.test", port, "/2")).await;
    // An edit is sent exactly as written.
    let edited = format!("GET /edited HTTP/1.1\r\nhOsT:a.test:{port}\r\nX:  y \r\n\r\n");
    let message = Message::Http1(edited.as_str().into());
    world.decide(&world.held().await, Action::EditRequest(message));
    tab.expect(OK).await;

    tab.write(get("a.test", port, "/3")).await;
    let answer = "HTTP/1.1 418 No\r\nContent-Length: 3\r\n\r\nown";
    let reply = Reply::Http1(answer.into());
    world.decide(&world.held().await, Action::Answer(reply));
    tab.expect(answer).await;

    tab.write(get("a.test", port, "/4")).await;
    world.decide(&world.held().await, Action::Drop);
    assert!(tab.rest_text().await.contains("dropped"));

    assert_eq!(server.log.text(), format!("{original}{edited}"));
    let records = world.notes.finished(4).await;
    assert_eq!(records[0].text(Part::Sent), "");
    assert_eq!(records[1].text(Part::Received), short("a.test", port, "/2"));
    assert_eq!(records[1].text(Part::Sent), edited);
    assert_eq!(records[2].text(Part::Delivered), answer);
    assert_eq!(records[2].text(Part::Response), "");
    assert_eq!(records[3].ending().outcome, Outcome::Dropped);
}

#[tokio::test]
async fn an_answer_waits_and_can_be_changed_or_dropped() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.test"], &[]).await;
    world.hold(RESPONSES);
    let mut tab = world.browser().await;
    let request = get("a.test", server.port, "/");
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
    assert!(tab.rest_text().await.starts_with(edited));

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
    let world = World::new(&["a.test"], &[]).await;
    for (when_off, start) in [
        (WhenOff::Forward, "HTTP/1.1 200"),
        (WhenOff::Drop, "HTTP/1.1 403"),
    ] {
        world.hold(REQUESTS);
        let mut tab = world.browser().await;
        tab.write(get("a.test", server.port, "/")).await;
        world.held().await;
        let intercept = world.proxy.intercept();
        assert_eq!(intercept.set(Switches::default(), when_off), 1);
        assert!(tab.head().await.starts_with(start));
    }
}

#[tokio::test]
async fn a_browser_that_leaves_takes_its_item_along() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.test"], &[]).await;
    for switches in [REQUESTS, RESPONSES] {
        world.hold(switches);
        let mut tab = world.browser().await;
        tab.write(get("a.test", server.port, "/")).await;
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
        let world = Plan::new(&["a.test"], &[])
            .change(|settings| settings.limits.held_bytes = 1000)
            .start()
            .await;
        world.hold(RESPONSES);
        let mut tab = world.browser().await;
        tab.write(get("a.test", server.port, "/")).await;
        tab.expect(answer).await;
        let records = world.notes.finished(1).await;
        let number = records[0].opening.number;
        assert_eq!(world.notes.events(), [Event::NotHeld { number }]);
    }
}
