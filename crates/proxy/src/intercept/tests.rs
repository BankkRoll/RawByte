use std::{sync::Arc, time::Duration};

use rawbyte_client::Message;
use rawbyte_core::Actor;
use rawbyte_gate::{Host, Target, TestKind};

use super::{Action, Content, DecideError, Direction, Intercept, Reply, Switches, WhenOff};
use crate::{Confirmed, Decider, Source};

const ALL: Switches = Switches {
    requests: true,
    responses: true,
    messages: true,
    outside: true,
};

fn person() -> Decider {
    Decider {
        actor: Actor::User,
        kind: TestKind::Manual,
        confirmed: None,
    }
}

fn pack() -> Decider {
    Decider {
        actor: Actor::Pack { name: "p".into() },
        kind: TestKind::Scan,
        confirmed: None,
    }
}

fn target() -> Target {
    Target::from_url("https://a.test").unwrap().0
}

fn request() -> Content {
    Content::Request(Message::Http1("GET / HTTP/1.1\r\n\r\n".into()))
}

fn message(direction: Direction) -> Content {
    Content::Message {
        direction,
        is_text: true,
        payload: b"secret".to_vec(),
    }
}

fn queue() -> Arc<Intercept> {
    let queue = Arc::new(Intercept::new(Duration::from_secs(60)));
    queue.set(ALL, WhenOff::Forward);
    queue
}

fn hold(queue: &Arc<Intercept>, content: Content) -> tokio::task::JoinHandle<Action> {
    let queue = Arc::clone(queue);
    tokio::spawn(async move {
        let target = target();
        let held = queue.hold(1, Source::Person, &target, content, |_| ());
        held.await.action
    })
}

async fn wait_for(queue: &Intercept, count: usize) {
    let mut changes = queue.changes();
    while queue.waiting().len() != count {
        changes.changed().await.unwrap();
    }
}

#[tokio::test]
async fn each_switch_releases_only_its_own_items() {
    for (when_off, expected) in [
        (WhenOff::Forward, Action::Forward),
        (WhenOff::Drop, Action::Drop),
    ] {
        let queue = queue();
        let first = hold(&queue, request());
        wait_for(&queue, 1).await;
        let second = hold(&queue, message(Direction::ToBrowser));
        wait_for(&queue, 2).await;
        let waiting = queue.waiting();
        assert!(waiting[0].item < waiting[1].item);
        let switches = Switches {
            requests: false,
            ..ALL
        };
        assert_eq!(queue.set(switches, when_off), 1);
        assert_eq!(first.await.unwrap(), expected);
        assert_eq!(queue.waiting().len(), 1);
        assert_eq!(hold(&queue, request()).await.unwrap(), Action::Forward);
        queue
            .decide(
                waiting[1].item,
                &person(),
                Action::EditMessage(b"x".to_vec()),
            )
            .unwrap();
        assert_eq!(second.await.unwrap(), Action::EditMessage(b"x".to_vec()));
    }
}

#[tokio::test]
async fn an_item_disappears_with_its_client() {
    let queue = queue();
    let held = hold(&queue, request());
    wait_for(&queue, 1).await;
    let item = queue.waiting()[0].item;
    held.abort();
    wait_for(&queue, 0).await;
    let result = queue.decide(item, &person(), Action::Forward);
    assert_eq!(result, Err(DecideError::Gone));
}

#[tokio::test]
async fn actions_have_to_fit() {
    let queue = queue();
    let http1 = || Action::Answer(Reply::Http1(Vec::new()));
    let http2 = || {
        Action::Answer(Reply::Http2 {
            fields: Vec::new(),
            body: Vec::new(),
            trailers: Vec::new(),
        })
    };
    let edit = || Action::EditMessage(Vec::new());
    let send = || Action::EditRequest(Message::Http1("x".into()));
    let outside = Content::Outside {
        method: "GET".into(),
    };
    for (content, by, action, expected) in [
        (request(), person(), http2(), DecideError::WrongAction),
        (request(), person(), edit(), DecideError::WrongAction),
        (outside.clone(), person(), send(), DecideError::Outside),
        (outside.clone(), person(), http1(), DecideError::Outside),
        (outside, person(), edit(), DecideError::Outside),
        (
            message(Direction::ToServer),
            pack(),
            edit(),
            DecideError::NeedsPerson,
        ),
        (
            message(Direction::ToServer),
            person(),
            http1(),
            DecideError::WrongAction,
        ),
    ] {
        let held = hold(&queue, content);
        wait_for(&queue, 1).await;
        let item = queue.waiting()[0].item;
        assert_eq!(queue.decide(item, &by, action), Err(expected));
        assert_eq!(queue.waiting().len(), 1, "a refused action keeps the item");
        queue.decide(item, &by, Action::Drop).unwrap();
        assert_eq!(held.await.unwrap(), Action::Drop);
    }
}

/// Whoever writes an answer or changes a request chooses what the person's browser asks for next.
#[tokio::test]
async fn a_tool_needs_a_confirmation_for_every_change() {
    let answer = |text: &str| Action::Answer(Reply::Http1(text.into()));
    let response = Content::Response(Reply::Http1(b"old".to_vec()));
    let message = message(Direction::ToBrowser);
    let edit = |text: &str| Action::EditMessage(text.into());
    let send = |text: &str| Action::EditRequest(Message::Http1(text.into()));
    for (content, action, other) in [
        (request(), answer("new"), answer("other")),
        (request(), send("new"), send("other")),
        (response, answer("new"), answer("other")),
        (message, edit("new"), edit("other")),
    ] {
        let queue = queue();
        let held = hold(&queue, content);
        wait_for(&queue, 1).await;
        let item = queue.waiting()[0].item;
        let confirmed = |item, action: &Action| Decider {
            confirmed: Some(Arc::new(Confirmed {
                item,
                action: action.clone(),
            })),
            ..pack()
        };
        let another_item = confirmed(item + 1, &action);
        let another_change = confirmed(item, &other);
        for by in [pack(), another_item, another_change] {
            let decided = queue.decide(item, &by, action.clone());
            assert_eq!(decided, Err(DecideError::NotConfirmed), "{by:?}");
            assert_eq!(queue.waiting().len(), 1, "it goes on waiting");
        }
        let by = confirmed(item, &action);
        queue.decide(item, &by, action.clone()).unwrap();
        assert_eq!(held.await.unwrap(), action);
    }

    // A tool's own browser is not the person's.
    let queue = queue();
    let task = tokio::spawn({
        let queue = Arc::clone(&queue);
        async move {
            let source = Source::Tool(TestKind::Scan);
            let target = target();
            let held = queue.hold(1, source, &target, request(), |_| ());
            held.await.action
        }
    });
    wait_for(&queue, 1).await;
    let item = queue.waiting()[0].item;
    queue.decide(item, &pack(), answer("own")).unwrap();
    assert_eq!(task.await.unwrap(), answer("own"));
}

#[tokio::test(start_paused = true)]
async fn a_warning_comes_before_the_client_gives_up() {
    let queue = queue();
    let (sender, mut warned) = tokio::sync::oneshot::channel();
    let task = tokio::spawn({
        let queue = Arc::clone(&queue);
        async move {
            let warn = |item| sender.send(item).unwrap();
            queue
                .hold(1, Source::Person, &target(), request(), warn)
                .await
                .action
        }
    });
    wait_for(&queue, 1).await;
    tokio::time::sleep(Duration::from_secs(44)).await;
    assert!(warned.try_recv().is_err());
    tokio::time::sleep(Duration::from_secs(2)).await;
    let item = warned.try_recv().unwrap();
    queue.decide(item, &person(), Action::Forward).unwrap();
    assert_eq!(task.await.unwrap(), Action::Forward);
}

#[tokio::test]
async fn filters_and_skipped_hosts_let_traffic_pass() {
    let queue = queue();
    queue.skip_hosts(vec![Host::parse("a.test").unwrap()]);
    assert!(!queue.may_hold(&target(), |switches| switches.requests));
    assert_eq!(hold(&queue, request()).await.unwrap(), Action::Forward);
    queue.skip_hosts(Vec::new());
    queue.set_filter(Some(Arc::new(|_, content| {
        matches!(content, Content::Message { .. })
    })));
    assert_eq!(hold(&queue, request()).await.unwrap(), Action::Forward);
    let held = hold(&queue, message(Direction::ToBrowser));
    wait_for(&queue, 1).await;
    assert!(!format!("{:?}", queue.waiting()).contains("secret"));
    queue.set(Switches::default(), WhenOff::Drop);
    assert_eq!(held.await.unwrap(), Action::Drop);
}
