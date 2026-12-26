use rawbyte_core::{Timestamp, id::ExchangeId};
use rawbyte_query::{Area, parse};

use super::{USER, add, contents, project, raw, with_large_body};
use crate::{
    CleanupRule, LabelKind, NewExchange, NewStream, Project, SearchOptions, Side, StoreError,
    testing::exchange,
};

fn add_at(project: &mut Project, host: &str, started: i64, body: &str) -> ExchangeId {
    let response = format!("HTTP/1.1 200 OK\r\nContent-Type: image/png\r\n\r\n{body}");
    let mut new = exchange(
        &project.bodies(),
        b"GET / HTTP/1.1\r\n\r\n",
        Some(response.as_bytes()),
    );
    new.context.host = Some(host.into());
    project
        .add_exchange(
            &NewExchange {
                started: Timestamp::from_millis(started),
                ..new
            },
            USER,
        )
        .unwrap()
}

fn matching(query: &str) -> CleanupRule {
    CleanupRule::Matching(Box::new(parse(query, Area::Traffic).unwrap()))
}

fn body_files(project: &Project) -> usize {
    project.bodies().files().unwrap().len()
}

#[test]
fn a_preview_changes_nothing_and_a_cleanup_removes_exactly_it() {
    let (_parent, mut project) = project();
    let shared = "shared body";
    let old = add_at(&mut project, "cdn.example", 1, shared);
    let pinned = add_at(&mut project, "cdn.example", 2, "pinned body");
    let other = add_at(&mut project, "app.example", 3, shared);
    let labeled = add_at(&mut project, "cdn.example", 4, "labeled body");
    let alone = add_at(&mut project, "cdn.example", 5, "only here");
    let evidence = project.pin_evidence(pinned, "proof", USER).unwrap();
    project.index_some(100).unwrap();

    let before = contents(&project.folder().join("bodies"));
    let preview = project
        .preview_cleanup(&matching("host:CDN.example type:image"))
        .unwrap();
    assert_eq!(preview.ids().collect::<Vec<_>>(), [old, labeled, alone]);
    assert_eq!(preview.kept_as_evidence, 1);
    assert_eq!(preview.hosts, [("cdn.example".into(), 3)]);
    assert_eq!(preview.oldest, Some(Timestamp::from_millis(1)));
    assert_eq!(preview.newest, Some(Timestamp::from_millis(5)));
    assert_eq!(contents(&project.folder().join("bodies")), before);

    project
        .add_label(labeled, LabelKind::Tag, "keep", USER)
        .unwrap();
    let late = add_at(&mut project, "cdn.example", 1, "after the preview");

    let result = project.run_cleanup(&preview, "too old", USER).unwrap();
    assert_eq!((result.removed, result.skipped), (2, 1));
    assert_eq!(result.bodies.bodies, 1, "the shared body stays");
    let reader = project.reader().unwrap();
    for id in [pinned, other, labeled, late] {
        assert!(reader.exchange(id).is_ok());
        assert!(raw(&reader, id, Side::Response).is_some());
    }
    for id in [old, alone] {
        assert!(matches!(
            reader.exchange(id),
            Err(StoreError::Removed { reason, .. }) if reason == "too old"
        ));
    }
    let query = parse("only", Area::Traffic).unwrap();
    let page = reader.search(&query, &SearchOptions::default()).unwrap();
    assert!(page.exchanges.is_empty());
    assert_eq!(reader.evidence(pinned).unwrap()[0].id, evidence);
    assert!(project.verify().unwrap().is_healthy());

    project.unpin_evidence(evidence).unwrap();
    let preview = project
        .preview_cleanup(&CleanupRule::KeepNewest(0))
        .unwrap();
    assert_eq!(preview.exchanges(), 4);
    project.run_cleanup(&preview, "all", USER).unwrap();
    assert_eq!(body_files(&project), 0);
}

#[test]
fn evidence_pinned_after_the_preview_stays() {
    let (_parent, mut project) = project();
    let id = add_at(&mut project, "a", 1, "proof");
    let preview = project
        .preview_cleanup(&CleanupRule::KeepNewest(0))
        .unwrap();
    project.pin_evidence(id, "", USER).unwrap();
    let result = project.run_cleanup(&preview, "x", USER).unwrap();
    assert_eq!((result.removed, result.skipped), (0, 1));
    // The database itself refuses too, whatever the code above it does.
    for statement in ["DELETE FROM exchanges", "DELETE FROM bodies"] {
        assert!(project.connection.execute_batch(statement).is_err());
    }
    assert!(raw(&project.reader().unwrap(), id, Side::Response).is_some());
}

#[test]
fn retention_limits_choose_the_oldest() {
    let (_parent, mut project) = project();
    let ids: Vec<_> = (0..5)
        .map(|n| add_at(&mut project, "a", n, "0123456789"))
        .collect();
    let mut chosen = |rule| {
        let preview = project.preview_cleanup(&rule).unwrap();
        preview.ids().collect::<Vec<_>>()
    };
    let moment = Timestamp::from_millis(2);
    assert_eq!(chosen(CleanupRule::OlderThan(moment)), ids[..2]);
    assert_eq!(chosen(CleanupRule::KeepNewest(4)), ids[..1]);
    assert_eq!(chosen(CleanupRule::KeepNewest(9)), []);
    assert_eq!(chosen(CleanupRule::KeepBytes(35)), ids[..2]);
    assert_eq!(chosen(matching("limit:2")), ids[3..]);
}

#[test]
fn a_body_that_is_being_captured_survives_cleanup() {
    for request in [
        b"POST / HTTP/1.1\r\n\r\nsame body".to_vec(),
        with_large_body("same body"),
    ] {
        let (_parent, mut project) = project();
        let first = add(&mut project, &request, None);
        let preview = project
            .preview_cleanup(&CleanupRule::KeepNewest(0))
            .unwrap();
        // The new capture has the same body and will refer to it soon.
        let waiting = exchange(&project.bodies(), &request, None);
        assert_eq!(project.run_cleanup(&preview, "x", USER).unwrap().removed, 1);
        let second = project.add_exchange(&waiting, USER).unwrap();
        drop(waiting);
        let reader = project.reader().unwrap();
        assert!(reader.exchange(first).is_err());
        assert_eq!(raw(&reader, second, Side::Request).unwrap(), request);
        assert_eq!(project.remove_unused_bodies().unwrap().bodies, 0);
    }
}

#[test]
fn cleanup_and_capture_race_without_loss() {
    let (_parent, mut project) = project();
    let bodies = project.bodies();
    let (send, receive) = std::sync::mpsc::sync_channel(4);
    let capture = std::thread::spawn(move || {
        for n in 0..300 {
            let request = with_large_body(&(n % 3).to_string());
            send.send(exchange(&bodies, &request, None)).unwrap();
        }
    });
    for new in receive {
        let id = project.add_exchange(&new, USER).unwrap();
        drop(new);
        assert!(raw(&project.reader().unwrap(), id, Side::Request).is_some());
        let preview = project
            .preview_cleanup(&CleanupRule::KeepNewest(0))
            .unwrap();
        project.run_cleanup(&preview, "race", USER).unwrap();
    }
    capture.join().unwrap();
    assert!(project.verify().unwrap().is_healthy());
}

#[test]
fn a_change_in_the_same_millisecond_is_noticed() {
    let (_parent, mut project) = project();
    let id = add_at(&mut project, "a", 1, "body");
    let preview = project
        .preview_cleanup(&CleanupRule::KeepNewest(0))
        .unwrap();
    let stored = project.reader().unwrap().exchange(id).unwrap();
    let same_moment = stored.changed.as_millis();
    project
        .change(|transaction| {
            let seq = crate::exchange::find(transaction, id)?;
            crate::exchange::touch(transaction, seq, same_moment, r#"{"kind":"user"}"#)
        })
        .unwrap();
    assert_eq!(project.run_cleanup(&preview, "x", USER).unwrap().removed, 0);
}

#[test]
fn a_snapshot_during_cleanup_keeps_its_bodies() {
    let (_parent, mut project) = project();
    add_at(&mut project, "a", 0, &format!("body {:020000}", 0));
    let reader = project.reader().unwrap();
    let snapshots = std::thread::spawn(move || {
        for _ in 0..60 {
            reader.snapshot("race", USER).unwrap();
        }
    });
    let mut n = 0;
    while !snapshots.is_finished() {
        n += 1;
        add_at(&mut project, "a", n, &format!("body {n:020000}"));
        // One exchange always stays, so every snapshot has a body to lose.
        let preview = project
            .preview_cleanup(&CleanupRule::KeepNewest(1))
            .unwrap();
        project.run_cleanup(&preview, "race", USER).unwrap();
    }
    snapshots.join().unwrap();
    project.remove_unused_bodies().unwrap();

    let mut seen = 0;
    for snapshot in project.open_snapshots().unwrap() {
        let mut statement = snapshot
            .prepare("SELECT body FROM messages WHERE body IS NOT NULL")
            .unwrap();
        for hash in statement.query_map([], |row| row.get(0)).unwrap() {
            let hash = crate::BodyHash::from_bytes(hash.unwrap());
            assert!(project.bodies.stored_size(&hash).unwrap().is_some());
            seen += 1;
        }
    }
    assert!(seen >= 60, "a snapshot was made without an exchange");
}

#[test]
fn a_stream_that_goes_on_keeps_its_exchange() {
    let (_parent, mut project) = project();
    let id = add(&mut project, b"GET /ws HTTP/1.1\r\n\r\n", None);
    let stream = NewStream {
        exchange: Some(id),
        identity: None,
        protocol: "websocket".into(),
    };
    let stream = project.add_stream(&stream, USER).unwrap();
    let preview = project
        .preview_cleanup(&CleanupRule::KeepNewest(0))
        .unwrap();
    let message = crate::NewStreamMessage {
        time: Timestamp::now(),
        direction: crate::Direction::Received,
        kind: "text",
        bytes: b"after the preview",
        limit: None,
        cut_from: None,
    };
    project.add_stream_message(stream, &message, USER).unwrap();
    assert_eq!(project.run_cleanup(&preview, "x", USER).unwrap().removed, 0);
}

#[test]
fn streams_leave_with_their_exchange() {
    let (_parent, mut project) = project();
    let id = add(&mut project, b"GET /ws HTTP/1.1\r\n\r\n", None);
    let stream = NewStream {
        exchange: Some(id),
        identity: None,
        protocol: "websocket".into(),
    };
    let stream = project.add_stream(&stream, USER).unwrap();
    let message = crate::NewStreamMessage {
        time: Timestamp::now(),
        direction: crate::Direction::Received,
        kind: "binary",
        bytes: &vec![1; 50_000],
        limit: None,
        cut_from: None,
    };
    project.add_stream_message(stream, &message, USER).unwrap();
    assert_eq!(project.remove_unused_bodies().unwrap().bodies, 0);
    let preview = project
        .preview_cleanup(&CleanupRule::KeepNewest(0))
        .unwrap();
    assert!(preview.body_bytes > 0);
    let result = project.run_cleanup(&preview, "x", USER).unwrap();
    assert_eq!(result.bodies.bytes, preview.body_bytes);
    assert!(project.reader().unwrap().stream(stream).is_err());
}

#[test]
fn streams_without_an_exchange_follow_the_rules_too() {
    let (_parent, mut project) = project();
    let mut stream = |times: &[i64], fill: usize| {
        let new = NewStream {
            exchange: None,
            identity: None,
            protocol: "sse".into(),
        };
        let id = project.add_stream(&new, USER).unwrap();
        // The time of storing would count as well, so it is set back as if this were long ago.
        project
            .connection
            .execute(
                "UPDATE streams SET created = 0 WHERE id = ?1",
                [id.to_string()],
            )
            .unwrap();
        for time in times {
            let message = crate::NewStreamMessage {
                time: Timestamp::from_millis(*time),
                direction: crate::Direction::Received,
                kind: "text",
                bytes: &vec![b'x'; fill],
                limit: None,
                cut_from: None,
            };
            project.add_stream_message(id, &message, USER).unwrap();
        }
        id
    };
    let old = stream(&[1, 2], 40_000);
    let long_running = stream(&[1, 50], 10);
    let exchange = add_at(&mut project, "a", 20, "body");
    while !project.index_some(100).unwrap().is_current() {}

    let mut chosen = |rule| {
        let preview = project.preview_cleanup(&rule).unwrap();
        let exchanges = preview.ids().collect::<Vec<_>>();
        (preview.stream_ids().collect::<Vec<_>>(), exchanges)
    };
    let moment = Timestamp::from_millis(10);
    assert_eq!(chosen(CleanupRule::OlderThan(moment)), (vec![old], vec![]));
    assert_eq!(
        chosen(CleanupRule::KeepNewest(1)),
        (vec![old], vec![exchange])
    );
    assert_eq!(chosen(CleanupRule::KeepNewest(2)), (vec![old], vec![]));
    assert_eq!(chosen(CleanupRule::KeepBytes(100)), (vec![old], vec![]));
    assert_eq!(chosen(matching("limit:9")), (vec![], vec![exchange]));

    let preview = project
        .preview_cleanup(&CleanupRule::KeepNewest(0))
        .unwrap();
    assert_eq!((preview.streams(), preview.exchanges()), (2, 1));
    let message = crate::NewStreamMessage {
        time: Timestamp::now(),
        direction: crate::Direction::Received,
        kind: "text",
        bytes: b"still alive",
        limit: None,
        cut_from: None,
    };
    project
        .add_stream_message(long_running, &message, USER)
        .unwrap();
    let result = project.run_cleanup(&preview, "too old", USER).unwrap();
    assert_eq!(
        (result.removed, result.removed_streams, result.skipped),
        (1, 1, 1)
    );
    let reader = project.reader().unwrap();
    assert!(matches!(
        reader.stream(old),
        Err(StoreError::Removed { reason, .. }) if reason == "too old"
    ));
    assert_eq!(reader.stream_messages(long_running, 0, 9).unwrap().len(), 3);
    let indexed: i64 = project
        .connection
        .query_row(
            "SELECT count(*) FROM stream_search WHERE stream_search MATCH 'xxx'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(indexed, 2, "only the stream that stays");
    assert_eq!(body_files(&project), 0);
    assert!(project.verify().unwrap().is_healthy());
}

#[test]
fn a_body_that_a_kept_stream_uses_is_not_counted_as_freed() {
    let (_parent, mut project) = project();
    // An exchange is chosen as well, since the check on it must not hide the kept stream.
    add_at(&mut project, "old", 1, "");
    let mut say = |time| {
        let new = NewStream {
            exchange: None,
            identity: None,
            protocol: "sse".into(),
        };
        let stream = project.add_stream(&new, USER).unwrap();
        let message = crate::NewStreamMessage {
            time: Timestamp::from_millis(time),
            direction: crate::Direction::Received,
            kind: "text",
            bytes: &vec![b'x'; 40_000],
            limit: None,
            cut_from: None,
        };
        project.add_stream_message(stream, &message, USER).unwrap();
    };
    let now = Timestamp::now().as_millis();
    say(now + 10_000);
    say(now + 20_000);
    let mut freed = |keep| {
        let preview = project
            .preview_cleanup(&CleanupRule::KeepNewest(keep))
            .unwrap();
        (preview.streams(), preview.body_bytes > 0)
    };
    assert_eq!(freed(1), (1, false));
    assert_eq!(freed(0), (2, true));
}

#[test]
fn files_left_by_a_crash_are_removed() {
    let (_parent, mut project) = project();
    // The body was stored, but the process died before the exchange was.
    drop(exchange(&project.bodies(), &with_large_body("lost"), None));
    let foreign = project.folder().join("bodies").join("notes.txt");
    std::fs::write(&foreign, b"mine").unwrap();
    assert_eq!(body_files(&project), 1);
    assert_eq!(project.remove_unused_bodies().unwrap().bodies, 1);
    assert_eq!(body_files(&project), 0);
    assert!(foreign.exists(), "files that are not bodies are left alone");
}
