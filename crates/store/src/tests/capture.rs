use std::{
    sync::{Arc, atomic::Ordering::SeqCst},
    time::Duration,
};

use proptest::prelude::*;
use rawbyte_core::{
    Actor, Timestamp,
    id::{ActionId, ProjectId, RunId},
};

use super::{USER, add, damage, project, raw, with_large_body};
use crate::{
    ActivityEntry, Completeness, Context, Direction, LabelKind, NewExchange, NewStream,
    NewStreamMessage, Project, Side, StoreError, StreamContent,
    disk::{Disk, faults::FaultyDisk},
    schema::MIGRATIONS,
    testing::{exchange, message},
};

const ODD_REQUEST: &[u8] =
    b"gEt  /%2e%2e/a?x=1&x=2#f HTTP/1.1\r\nhOST: a\r\nHost: b\r\nHost : c\r\n\
      Transfer-Encoding: chunked\r\nContent-Length: 5\r\nX: \xff\xfe\x00\r\n folded\r\nbroken\r\n\r\n\
      5\r\nab\x00\xffc\r\n0\r\n\r\nGET /smuggled HTTP/1.1\r\n\r\n";

#[test]
fn odd_messages_keep_every_byte() {
    let (_parent, mut project) = project();
    let response = b"HTTP/1.1 200\nset-cookie: a=1\nSet-Cookie: a=2\n\n\r\n\r\nbody";
    let id = add(&mut project, ODD_REQUEST, Some(response));
    let reader = project.reader().unwrap();
    assert_eq!(raw(&reader, id, Side::Request).unwrap(), ODD_REQUEST);
    assert_eq!(raw(&reader, id, Side::Response).unwrap(), response);
    let stored = reader.exchange(id).unwrap();
    assert_eq!(stored.method, "gEt");
    assert_eq!(stored.path, "/%2e%2e/a");
    assert_eq!(stored.query.as_deref(), Some("x=1&x=2#f"));
    assert_eq!(stored.status, Some(200));
    assert!(project.verify().unwrap().is_healthy());
}

#[test]
fn a_response_is_added_once() {
    let (_parent, mut project) = project();
    let id = add(&mut project, b"GET / HTTP/1.1\r\n\r\n", None);
    let reader = project.reader().unwrap();
    assert_eq!(raw(&reader, id, Side::Response), None);
    assert_eq!(reader.exchange(id).unwrap().status, None);

    let bodies = project.bodies();
    let first = message(&bodies, b"HTTP/1.1 404 Not Found\r\n\r\ngone");
    let took = Some(Duration::from_millis(120));
    project.set_response(id, &first, took, USER).unwrap();
    let second = message(&bodies, b"HTTP/1.1 200 OK\r\n\r\nforged");
    assert!(matches!(
        project.set_response(id, &second, None, USER),
        Err(StoreError::AlreadyStored(_))
    ));
    let stored = reader.exchange(id).unwrap();
    assert_eq!((stored.status, stored.duration), (Some(404), took));
    assert_eq!(stored.response_size, Some(4));
    assert!(raw(&reader, id, Side::Response).unwrap().ends_with(b"gone"));
}

#[test]
fn an_exchange_is_completed_in_one_step_and_once() {
    let (_parent, mut project) = project();
    let id = add(&mut project, b"GET /a HTTP/1.1\r\n\r\n", None);
    let bodies = project.bodies();
    let sent = b"GET /b HTTP/1.1\r\n\r\n";
    let delivered = b"HTTP/1.1 200 OK\r\n\r\nedited";
    let completion = || crate::Completion {
        duration: Some(Duration::from_millis(7)),
        tls: Some("1.3".into()),
        ip: Some("127.0.0.1".parse().unwrap()),
        connection: Some(crate::ConnectionDetails::default()),
        request: None,
        response: Some(message(&bodies, b"HTTP/1.1 404 Not Found\r\n\r\ngone")),
        sent: Some(message(&bodies, sent)),
        delivered: Some(message(&bodies, delivered)),
    };
    let reader = project.reader().unwrap();
    // The last message fails, so nothing of the others may stay.
    let too_long = crate::Completion {
        tls: Some("x".repeat(crate::MAX_TEXT_BYTES + 1)),
        ..completion()
    };
    project.complete_exchange(id, &too_long, USER).unwrap_err();
    assert_eq!(raw(&reader, id, Side::Response), None);

    project.complete_exchange(id, &completion(), USER).unwrap();
    let stored = reader.exchange(id).unwrap();
    assert_eq!((stored.path.as_str(), stored.status), ("/a", Some(404)));
    assert_eq!(stored.context.tls.as_deref(), Some("1.3"));
    assert_eq!(raw(&reader, id, Side::Sent).unwrap(), sent);
    assert_eq!(raw(&reader, id, Side::Delivered).unwrap(), delivered);
    assert!(matches!(
        project.complete_exchange(id, &completion(), USER),
        Err(StoreError::AlreadyStored(_))
    ));

    // Evidence covers what was changed on the way as well.
    project.pin_evidence(id, "proof", USER).unwrap();
    assert!(project.verify().unwrap().is_healthy());
    project
        .connection
        .execute_batch(
            "DROP TRIGGER messages_never_change;
             UPDATE messages SET head = x'00' WHERE side = 3",
        )
        .unwrap();
    let report = project.verify().unwrap();
    let is_named = |problem: &String| problem.contains("pinned");
    assert!(report.problems.iter().any(is_named), "{report:?}");
}

#[test]
fn the_body_of_a_request_can_follow_its_head_once() {
    const HEAD: &[u8] = b"POST /a HTTP/1.1\r\nContent-Length: 4\r\n\r\n";
    let (_parent, mut project) = project();
    let bodies = project.bodies();
    let with = |request: &[u8]| crate::Completion {
        request: Some(message(&bodies, request)),
        ..crate::Completion::default()
    };
    let mut writer = bodies.message_writer(None);
    writer.push(HEAD).unwrap();
    writer.push(b"bo").unwrap();
    assert_eq!(writer.missing(), 2);
    let new = NewExchange {
        request: writer.unfinished(),
        ..exchange(&bodies, b"", None)
    };
    let id = project.add_exchange(&new, USER).unwrap();
    let reader = project.reader().unwrap();
    let request = || reader.message(id, Side::Request).unwrap().unwrap();
    assert_eq!(request().completeness, Completeness::Interrupted);
    assert_eq!(raw(&reader, id, Side::Request).unwrap(), HEAD);
    project.pin_evidence(id, "before its body", USER).unwrap();

    let other = b"POST /b HTTP/1.1\r\nContent-Length: 4\r\n\r\nbody";
    assert!(matches!(
        project.complete_exchange(id, &with(other), USER),
        Err(StoreError::AlreadyStored(_))
    ));
    let whole = [HEAD, b"body"].concat();
    project.complete_exchange(id, &with(&whole), USER).unwrap();
    assert_eq!(raw(&reader, id, Side::Request).unwrap(), whole);
    assert_eq!(request().completeness, Completeness::Complete);
    assert_eq!(reader.exchange(id).unwrap().request_size, 4);
    assert!(project.verify().unwrap().is_healthy(), "an addition");

    let forged = [HEAD, b"evil"].concat();
    assert!(matches!(
        project.complete_exchange(id, &with(&forged), USER),
        Err(StoreError::AlreadyStored(_))
    ));
    assert_eq!(raw(&reader, id, Side::Request).unwrap(), whole);
}

#[test]
fn a_message_of_which_only_the_size_is_known_has_no_content() {
    let (_parent, mut project) = project();
    let new = crate::NewExchange {
        request: crate::StoredMessage::size_only(12),
        response: Some(crate::StoredMessage::size_only(3000)),
        ..crate::testing::exchange(&project.bodies(), b"", None)
    };
    let id = project.add_exchange(&new, USER).unwrap();
    let reader = project.reader().unwrap();
    let stored = reader.exchange(id).unwrap();
    assert_eq!(
        (stored.request_size, stored.response_size),
        (12, Some(3000))
    );
    assert_eq!((stored.method.as_str(), stored.path.as_str()), ("", ""));
    assert_eq!(raw(&reader, id, Side::Response).unwrap(), b"");
    assert!(project.verify().unwrap().is_healthy());
}

#[test]
fn stored_messages_cannot_be_changed_in_the_database() {
    let (_parent, mut project) = project();
    add(&mut project, b"GET / HTTP/1.1\r\n\r\nx", None);
    for statement in [
        "UPDATE messages SET head = x'00'",
        "UPDATE stream_messages SET kind = 'x'; UPDATE messages SET body = NULL",
        "PRAGMA writable_schema = ON; DELETE FROM sqlite_schema",
    ] {
        let changed = project.connection.execute_batch(statement);
        assert!(changed.is_err(), "{statement}");
    }
}

#[test]
fn context_and_labels_are_kept() {
    let (_parent, mut project) = project();
    let context = Context {
        scheme: Some("https".into()),
        host: Some("münchen.example".into()),
        port: Some(8443),
        protocol: Some("http/2".into()),
        tls: Some("1.3".into()),
        ip: Some("::ffff:10.1.2.3".parse().unwrap()),
        process: Some("firefox".into()),
        device: Some("laptop".into()),
        source: Some("browser".into()),
        identity: Some("admin".into()),
        role: Some("owner".into()),
        tenant: Some("one".into()),
        run: Some(RunId::new()),
        in_scope: Some(true),
        redirected_from: Some(rawbyte_core::id::ExchangeId::new()),
    };
    let new = NewExchange {
        context: context.clone(),
        ..exchange(&project.bodies(), b"GET / HTTP/2\r\n\r\n", None)
    };
    let script = Actor::Script { name: "s".into() };
    let id = project.add_exchange(&new, &script).unwrap();
    let reader = project.reader().unwrap();
    let stored = reader.exchange(id).unwrap();
    let expected = Context {
        ip: Some("10.1.2.3".parse().unwrap()),
        ..context
    };
    assert_eq!(stored.context, expected);
    assert_eq!(stored.actor.kind, "script");
    assert_eq!(stored.actor.name.as_deref(), Some("s"));

    for _ in 0..2 {
        project.add_label(id, LabelKind::Tag, "auth", USER).unwrap();
    }
    project
        .add_label(id, LabelKind::Comment, "look", USER)
        .unwrap();
    project.set_color(id, Some("red"), USER).unwrap();
    let labels = reader.labels(id).unwrap();
    assert_eq!(
        labels,
        [
            ("tag".into(), "auth".into()),
            ("comment".into(), "look".into())
        ]
    );
    assert_eq!(reader.exchange(id).unwrap().actor.kind, "user");
    project
        .remove_label(id, LabelKind::Tag, "auth", USER)
        .unwrap();
    assert_eq!(reader.labels(id).unwrap().len(), 1);

    let long = "x".repeat(crate::MAX_TEXT_BYTES + 1);
    assert!(matches!(
        project.add_label(id, LabelKind::Tag, &long, USER),
        Err(StoreError::TooLarge { .. })
    ));
}

#[test]
fn a_batch_is_stored_whole_or_not_at_all() {
    let (_parent, mut project) = project();
    let bodies = project.bodies();
    let good = || exchange(&bodies, b"GET / HTTP/1.1\r\n\r\n", None);
    let mut bad = good();
    bad.context.host = Some("x".repeat(crate::MAX_TEXT_BYTES + 1));
    assert!(project.add_exchanges(&[good(), bad], USER).is_err());
    assert_eq!(project.reader().unwrap().index_status().unwrap().total, 0);
    let ids = project.add_exchanges(&[good(), good()], USER).unwrap();
    assert_eq!(ids.len(), 2);
}

#[test]
fn streams_keep_order_and_bytes() {
    let (_parent, mut project) = project();
    let opened = add(&mut project, b"GET /ws HTTP/1.1\r\n\r\n", None);
    let stream = project
        .add_stream(
            &NewStream {
                exchange: Some(opened),
                identity: None,
                protocol: "websocket".into(),
            },
            USER,
        )
        .unwrap();
    let large = vec![0xfe; 100_000];
    let sent = |bytes, limit| NewStreamMessage {
        time: Timestamp::now(),
        direction: Direction::Sent,
        kind: "binary",
        bytes,
        limit,
        cut_from: None,
    };
    for (position, message) in [
        (1, sent(b"\x00\xff", None)),
        (2, sent(&large, None)),
        (3, sent(b"", None)),
        (4, sent(&large, Some(20_000))),
        (5, sent(b"12345", Some(3))),
        (
            6,
            NewStreamMessage {
                cut_from: Some(900),
                ..sent(b"cut", None)
            },
        ),
    ] {
        let stored = project.add_stream_message(stream, &message, USER).unwrap();
        assert_eq!(stored, position);
    }
    let reader = project.reader().unwrap();
    let read: Vec<_> = reader
        .stream_messages(stream, 0, 100)
        .unwrap()
        .into_iter()
        .map(|message| {
            let bytes = match message.content {
                StreamContent::Inline(bytes) => bytes,
                StreamContent::Body(body) => reader.bodies().read(body, u64::MAX).unwrap(),
            };
            (bytes, message.wire_size, message.completeness)
        })
        .collect();
    assert_eq!(
        read,
        [
            (b"\x00\xff".to_vec(), 2, Completeness::Complete),
            (large.clone(), 100_000, Completeness::Complete),
            (Vec::new(), 0, Completeness::Complete),
            (large[..20_000].to_vec(), 100_000, Completeness::SizeLimit),
            (b"123".to_vec(), 5, Completeness::SizeLimit),
            (b"cut".to_vec(), 900, Completeness::SizeLimit),
        ]
    );
    assert_eq!(reader.stream_messages(stream, 3, 1).unwrap()[0].position, 4);
    assert_eq!(reader.streams(opened).unwrap(), [stream]);
    assert_eq!(reader.stream(stream).unwrap().closed, None);
    project.close_stream(stream, USER).unwrap();
    assert!(reader.stream(stream).unwrap().closed.is_some());
    assert!(project.verify().unwrap().is_healthy());
}

pub(super) fn entry(
    project: ProjectId,
    last: Option<(u64, [u8; 32])>,
    body: &str,
) -> ActivityEntry {
    let (sequence, previous) =
        last.map_or((1, [0; 32]), |(last, hash)| (last.saturating_add(1), hash));
    let mut hasher = blake3::Hasher::new();
    hasher.update(&previous);
    hasher.update(body.as_bytes());
    ActivityEntry {
        project,
        sequence,
        action: ActionId::new(),
        time: Timestamp::now(),
        command: "traffic.search".into(),
        body: body.into(),
        previous,
        hash: *hasher.finalize().as_bytes(),
    }
}

#[test]
fn the_activity_record_only_grows() {
    let (_parent, mut project) = project();
    let reader = project.reader().unwrap();
    let mut entries = Vec::new();
    for body in ["{\"a\" :  1}", "{\"zero\":\"\\u0000\"}", "{}"] {
        let next = entry(
            project.id(),
            reader.activity_head(project.id()).unwrap(),
            body,
        );
        project.append_activity(&next).unwrap();
        entries.push(next);
    }
    assert_eq!(reader.activity(project.id(), 0, 100).unwrap(), entries);
    assert_eq!(reader.activity(project.id(), 2, 100).unwrap(), entries[2..]);

    let last = reader.activity_head(project.id()).unwrap();
    let good = entry(project.id(), last, "{}");
    for wrong in [
        entries[2].clone(),
        ActivityEntry {
            sequence: 9,
            ..good.clone()
        },
        ActivityEntry {
            previous: [7; 32],
            ..good
        },
    ] {
        assert!(project.append_activity(&wrong).is_err());
    }
    for statement in ["DELETE FROM activity", "UPDATE activity SET body = ''"] {
        assert!(project.connection.execute_batch(statement).is_err());
    }
    assert_eq!(reader.activity(project.id(), 0, 100).unwrap(), entries);
    assert!(project.verify().unwrap().is_healthy());
}

#[test]
fn a_failure_at_any_step_loses_nothing() {
    let parent = tempfile::tempdir().unwrap();
    let disk = FaultyDisk::healthy();
    let shared: Arc<dyn Disk> = Arc::new(disk.clone());
    let mut project = Project::create_on(parent.path(), "Test", &shared).unwrap();
    let mut stored = Vec::new();
    for step in 0..12 {
        for bytes in [u64::MAX, step * 40] {
            disk.actions_left
                .store(if bytes == u64::MAX { step } else { u64::MAX }, SeqCst);
            disk.bytes_left.store(bytes, SeqCst);
            let request = format!(
                "POST /{step}/{bytes} HTTP/1.1\r\n\r\n{}",
                "ab\u{e9}".repeat(200 + 6000 * usize::from(step % 2 == 0))
            );
            let mut writer = project.bodies().message_writer(None);
            let result = writer
                .push(request.as_bytes())
                .and_then(|()| writer.finish(true))
                .and_then(|message| {
                    let mut new = exchange(&project.bodies(), b"", None);
                    new.request = message;
                    project.add_exchange(&new, USER)
                });
            disk.actions_left.store(u64::MAX, SeqCst);
            disk.bytes_left.store(u64::MAX, SeqCst);
            if let Ok(id) = result {
                stored.push((id, request));
            }
        }
    }
    assert!(stored.len() > 5 && stored.len() < 24, "{}", stored.len());
    let folder = project.folder().to_owned();
    drop(project);
    let project = Project::open(&folder).unwrap();
    let reader = project.reader().unwrap();
    assert_eq!(reader.index_status().unwrap().total, stored.len() as u64);
    for (id, request) in stored {
        assert_eq!(raw(&reader, id, Side::Request).unwrap(), request.as_bytes());
    }
    assert!(project.verify().unwrap().is_healthy());
}

#[test]
fn a_full_disk_in_the_database_is_reported_and_undone() {
    let (_parent, mut project) = project();
    let first = add(&mut project, b"GET /first HTTP/1.1\r\n\r\n", None);
    let pages: i64 = project
        .connection
        .query_row("PRAGMA page_count", [], |row| row.get(0))
        .unwrap();
    project
        .connection
        .execute_batch(&format!("PRAGMA max_page_count = {pages}"))
        .unwrap();
    let head = format!("GET / HTTP/1.1\r\nX: {}\r\n\r\n", "x".repeat(200_000));
    let large = exchange(&project.bodies(), head.as_bytes(), None);
    let error = project.add_exchange(&large, USER).unwrap_err();
    assert!(error.is_storage_full(), "{error}");
    project
        .connection
        .execute_batch("PRAGMA max_page_count = 4294967294")
        .unwrap();
    let second = project.add_exchange(&large, USER).unwrap();
    let reader = project.reader().unwrap();
    assert_eq!(reader.index_status().unwrap().total, 2);
    assert!(reader.exchange(first).is_ok());
    assert_eq!(
        raw(&reader, second, Side::Request).unwrap(),
        head.as_bytes()
    );
    assert!(project.verify().unwrap().is_healthy());
}

#[test]
fn damage_is_named_by_the_full_check() {
    let (_parent, mut project) = project();
    let small = add(&mut project, b"GET / HTTP/1.1\r\n\r\nbody one", None);
    let large = add(&mut project, &with_large_body("two"), None);
    let mut damaged = [
        damage(&project, small, Side::Request),
        damage(&project, large, Side::Request),
    ];
    project
        .connection
        .execute_batch("UPDATE exchanges SET path = '/forged'")
        .unwrap();
    let report = project.verify().unwrap();
    let mut unreadable = report.unreadable.clone();
    unreadable.sort_unstable();
    damaged.sort_unstable();
    assert_eq!(unreadable, damaged);
    assert_eq!(report.problem_count, 4, "{report:?}");
    assert!(
        report
            .problems
            .iter()
            .any(|problem| problem.contains("exact bytes"))
    );

    project
        .connection
        .execute_batch("UPDATE exchanges SET path = '/', path_key = '/forged'")
        .unwrap();
    assert_eq!(
        project.verify().unwrap().problem_count,
        4,
        "a wrong key would sort it wrongly"
    );
    for wrong in ["host_key", "method_key", "response_type_key"] {
        project
            .connection
            .execute_batch(&format!(
                "UPDATE exchanges SET path_key = '/', {wrong} = 'forged'"
            ))
            .unwrap();
        assert_eq!(project.verify().unwrap().problem_count, 4, "{wrong}");
        project
            .connection
            .execute_batch(
                "UPDATE exchanges SET host_key = lower(host), method_key = lower(method),
                    response_type_key = lower(response_type)",
            )
            .unwrap();
    }

    // The index still goes on past a lost body.
    add(&mut project, b"GET /next HTTP/1.1\r\n\r\n", None);
    assert!(project.index_some(10).unwrap().is_current());
}

#[test]
fn a_damaged_small_body_is_repaired_by_a_new_copy() {
    let (_parent, mut project) = project();
    let request = b"POST / HTTP/1.1\r\n\r\nthe same small body";
    let first = add(&mut project, request, None);
    damage(&project, first, Side::Request);
    let folder = project.folder().to_owned();
    project.close().unwrap();
    let mut project = Project::open(&folder).unwrap();
    let reader = project.reader().unwrap();
    let body = reader.message(first, Side::Request).unwrap().unwrap().body;
    assert!(matches!(
        reader.bodies().read(body.unwrap(), 100),
        Err(StoreError::BodyCorrupted(_))
    ));
    add(&mut project, request, None);
    assert_eq!(raw(&reader, first, Side::Request).unwrap(), request);
    assert!(project.verify().unwrap().is_healthy());
}

#[test]
fn changed_evidence_is_found() {
    let (_parent, mut project) = project();
    let id = add(&mut project, b"GET /a HTTP/1.1\r\n\r\n", None);
    project.pin_evidence(id, "proof", USER).unwrap();
    assert!(project.verify().unwrap().is_healthy());
    let response = message(&project.bodies(), b"HTTP/1.1 200 OK\r\n\r\nlate");
    project.set_response(id, &response, None, USER).unwrap();
    assert!(project.verify().unwrap().is_healthy(), "an addition");
    // Someone with a database editor removes the trigger first.
    project
        .connection
        .execute_batch(
            "DROP TRIGGER messages_never_change;
             UPDATE messages SET head = x'474554202f62'",
        )
        .unwrap();
    let report = project.verify().unwrap();
    assert!(
        report
            .problems
            .iter()
            .any(|problem| problem.contains("pinned"))
    );
}

#[test]
fn an_unknown_exchange_is_named() {
    let (_parent, project) = project();
    let id = rawbyte_core::id::ExchangeId::new();
    assert!(matches!(
        project.reader().unwrap().exchange(id),
        Err(StoreError::NotFound(name)) if name == id.to_string()
    ));
    assert_eq!(MIGRATIONS.len() + 1, crate::schema::FORMAT_VERSION as usize);
}

/// Sometimes long enough for a body file.
fn any_message() -> impl Strategy<Value = Vec<u8>> {
    (prop::collection::vec(any::<u8>(), 0..600), any::<bool>())
        .prop_map(|(bytes, is_long)| bytes.repeat(if is_long { 60 } else { 1 }))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(12))]

    #[test]
    fn any_bytes_round_trip(
        messages in prop::collection::vec(
            (any_message(), prop::option::of(any_message())),
            1..12,
        ),
    ) {
        let (_parent, mut project) = project();
        let ids: Vec<_> = messages
            .iter()
            .map(|(request, response)| add(&mut project, request, response.as_deref()))
            .collect();
        project.index_some(5).unwrap();
        let folder = project.folder().to_owned();
        project.close().unwrap();
        let project = Project::open(&folder).unwrap();
        let reader = project.reader().unwrap();
        for (id, (request, response)) in ids.into_iter().zip(messages) {
            prop_assert_eq!(raw(&reader, id, Side::Request), Some(request));
            prop_assert_eq!(raw(&reader, id, Side::Response), response);
        }
        prop_assert!(project.verify().unwrap().is_healthy());
    }
}
