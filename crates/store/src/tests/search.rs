use std::{cmp::Ordering, time::Duration};

use proptest::prelude::*;
use rawbyte_core::{
    Timestamp,
    id::{ExchangeId, StreamId},
};
use rawbyte_query::{Area, Evaluator, Field, SortKey, parse};
use rusqlite::Connection;

use super::{USER, project};
use crate::{
    Cancel, Context, Cursor, Direction, LabelKind, NewExchange, NewStream, NewStreamMessage,
    Project, Reader, SearchOptions, StoreError,
    compile::{Compiler, MediaTypes, Target},
    exchange,
    record::{StoredRecord, StreamRecord},
    search::FirstLook,
    testing::message,
};

fn ids(reader: &Reader, query: &str, page_size: u32) -> Vec<ExchangeId> {
    let query = parse(query, Area::Traffic).unwrap();
    let mut options = SearchOptions {
        page_size,
        ..SearchOptions::default()
    };
    let mut found = Vec::new();
    loop {
        let page = reader.search(&query, &options).unwrap();
        assert!(page.exchanges.len() <= page_size as usize);
        assert!(page.unreadable.is_empty());
        found.extend(page.exchanges.iter().map(|exchange| exchange.id));
        match page.next {
            // The text form is what a client sends back.
            Some(next) => options.cursor = Some(next.to_string().parse().unwrap()),
            None => return found,
        }
    }
}

/// What the query language itself says about every stored exchange.
fn expected(reader: &Reader, query: &str) -> Vec<ExchangeId> {
    let query = parse(query, Area::Traffic).unwrap();
    let evaluator = Evaluator::new(&query, Timestamp::now()).unwrap();
    let mut all = load_all(&reader.connection);
    all.sort_by_key(|(seq, exchange)| std::cmp::Reverse((exchange.started, *seq)));
    let records: Vec<_> = all
        .iter()
        .map(|(seq, exchange)| {
            StoredRecord::new(&reader.connection, &reader.bodies, *seq, exchange)
        })
        .collect();
    let mut found: Vec<usize> = (0..records.len())
        .filter(|&number| evaluator.matches(&records[number]))
        .collect();
    found.sort_by(
        |&left, &right| match evaluator.compare(&records[left], &records[right]) {
            Ordering::Equal => left.cmp(&right),
            other => other,
        },
    );
    let limit = query
        .limit
        .as_ref()
        .map_or(usize::MAX, |limit| limit.value as usize);
    found
        .iter()
        .take(limit)
        .map(|&number| all[number].1.id)
        .collect()
}

fn load_all(connection: &Connection) -> Vec<(i64, crate::Exchange)> {
    let mut statement = connection.prepare("SELECT seq FROM exchanges").unwrap();
    let seqs: Vec<i64> = statement
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    seqs.into_iter()
        .map(|seq| (seq, exchange::load(connection, seq).unwrap()))
        .collect()
}

#[derive(Debug)]
struct Sample {
    request: String,
    response: Option<String>,
    context: Context,
    started: i64,
    duration: Option<u64>,
    labels: Vec<(LabelKind, String)>,
}

fn store(project: &mut Project, sample: &Sample) -> ExchangeId {
    let bodies = project.bodies();
    let new = NewExchange {
        started: Timestamp::from_millis(sample.started),
        duration: sample.duration.map(Duration::from_millis),
        context: sample.context.clone(),
        connection: None,
        request: message(&bodies, sample.request.as_bytes()),
        response: sample
            .response
            .as_ref()
            .map(|response| message(&bodies, response.as_bytes())),
    };
    let id = project.add_exchange(&new, USER).unwrap();
    for (kind, value) in &sample.labels {
        project.add_label(id, *kind, value, USER).unwrap();
    }
    id
}

#[test]
#[expect(clippy::too_many_lines, reason = "one table of queries and results")]
fn finds_what_a_person_expects() {
    let (_parent, mut project) = project();
    let login = store(
        &mut project,
        &Sample {
            request: "POST /api/Login?next=%2Fadmin HTTP/1.1\r\nHost: a\r\nCookie: sid=abc\r\n\
                      Content-Type: application/x-www-form-urlencoded\r\n\r\nuser=root&pass=hunter%32"
                .into(),
            response: Some(
                "HTTP/1.1 302 Found\r\nLocation: /home\r\nSet-Cookie: sid=NEW; HttpOnly\r\n\r\n".into(),
            ),
            context: Context {
                host: Some("App.Example".into()),
                ip: Some("10.1.2.3".parse().unwrap()),
                in_scope: Some(true),
                ..Context::default()
            },
            started: 1_000,
            duration: Some(250),
            labels: vec![(LabelKind::Tag, "Entry".into())],
        },
    );
    let page = store(
        &mut project,
        &Sample {
            request: "GET /home HTTP/1.1\r\nHost: a\r\n\r\n".into(),
            response: Some(
                "HTTP/1.1 500 Oops\r\nContent-Type: text/html; charset=utf-8\r\n\r\n\
                 <title>Größe &amp; more</title>Traceback: password reset failed"
                    .into(),
            ),
            context: Context {
                host: Some("app.example".into()),
                ip: Some("fd00::1".parse().unwrap()),
                in_scope: Some(false),
                ..Context::default()
            },
            started: 2_000,
            duration: None,
            labels: vec![],
        },
    );
    let query = store(
        &mut project,
        &Sample {
            request: "POST /graphql HTTP/1.1\r\nContent-Type: application/json\r\n\r\n\
                      {\"query\":\"query GetUser { me }\",\"operationName\":\"GetUser\"}"
                .into(),
            response: None,
            context: Context::default(),
            started: 3_000,
            duration: None,
            labels: vec![],
        },
    );
    let reader = project.reader().unwrap();
    for state in ["queued", "indexed", "rebuilt"] {
        for (text, found) in [
            ("host:app.example", vec![page, login]),
            ("cs:host:app.example", vec![page]),
            ("path~LOGIN", vec![login]),
            ("method:(put,post) path~api", vec![login]),
            ("param:\"pass=hunter2\"", vec![login]),
            ("param:next", vec![login]),
            ("cookie:sid", vec![login]),
            ("cookie~sid=new", vec![login]),
            ("has:auth", vec![login]),
            ("header:location", vec![login]),
            ("response.header~\"httponly\"", vec![login]),
            ("status:5xx body~traceback", vec![page]),
            ("body=/pass(word)? reset/", vec![page]),
            ("title~größe", vec![page]),
            ("title~GRÖSSE", vec![]),
            ("title~GRÖßE", vec![page]),
            ("type:html", vec![page]),
            ("-type:html", vec![query, login]),
            ("ip:10.0.0.0/8", vec![login]),
            ("ip:fd00::/16", vec![page]),
            ("scope:in", vec![login]),
            ("duration>200ms", vec![login]),
            ("tag:entry", vec![login]),
            ("-tag:entry", vec![query, page]),
            ("graphql.operation:getuser", vec![query]),
            ("password reset", vec![page]),
            ("\"password reset\"", vec![page]),
            ("asswor", vec![page]),
            ("\"reset password\"", vec![]),
            ("response.size > request.size", vec![page]),
            ("has:response.body", vec![page]),
            ("sort:time limit:2", vec![login, page]),
            ("sort:-host", vec![page, login, query]),
            ("redirect:/home or path:/home", vec![page, login]),
            ("ws.direction:sent", vec![]),
            ("-ws.direction:sent", vec![query, page, login]),
        ] {
            assert_eq!(ids(&reader, text, 2), found, "{text}, {state}");
        }
        if state == "queued" {
            assert!(project.index_some(100).unwrap().is_current());
            assert_eq!(
                reader.exchange(page).unwrap().title.as_deref(),
                Some("Größe & more")
            );
        } else {
            assert_eq!(project.rebuild_index().unwrap().waiting, 3);
            assert!(project.index_some(100).unwrap().is_current());
        }
    }
}

#[test]
fn values_never_become_sql() {
    let (_parent, mut project) = project();
    let odd = r#"');DROP TABLE exchanges;--" OR 1=1 {search}: NEAR( * ^ " x"#;
    let id = store(
        &mut project,
        &Sample {
            request: format!("GET /x HTTP/1.1\r\nX: {odd}\r\n\r\n{odd}"),
            response: None,
            context: Context {
                identity: Some(odd.into()),
                ..Context::default()
            },
            started: 1,
            duration: None,
            labels: vec![(LabelKind::Tag, odd.into())],
        },
    );
    project.index_some(10).unwrap();
    let reader = project.reader().unwrap();
    let quoted = format!("\"{}\"", odd.replace('\\', "\\\\").replace('"', "\\\""));
    for field in [
        "identity:",
        "identity~",
        "tag:",
        "tag~",
        "body~",
        "header~",
        "",
    ] {
        let text = format!("{field}{quoted}");
        assert_eq!(ids(&reader, &text, 10), [id], "{text}");
        let parsed = parse(&text, Area::Traffic).unwrap();
        let filter = &parsed.filter.as_ref().unwrap().value;
        let media = MediaTypes::load(&reader.connection).unwrap();
        let compiler = Compiler {
            target: Target::Exchange,
            now: Timestamp::now(),
            is_narrowing: true,
            media: &media,
        };
        let condition = compiler.filter(filter);
        assert!(!condition.sql.contains("DROP"), "{}", condition.sql);
        assert!(!condition.parameters.is_empty());
    }
}

#[test]
fn new_traffic_does_not_shift_pages() {
    let (_parent, mut project) = project();
    let at = |started| Sample {
        request: format!("GET /{started} HTTP/1.1\r\n\r\n"),
        response: None,
        context: Context::default(),
        started,
        duration: None,
        labels: vec![],
    };
    let old: Vec<_> = (0..10).map(|n| store(&mut project, &at(n / 3))).collect();
    let reader = project.reader().unwrap();
    let query = parse("", Area::Traffic).unwrap();
    let mut options = SearchOptions {
        page_size: 3,
        ..SearchOptions::default()
    };
    let mut seen = Vec::new();
    loop {
        let page = reader.search(&query, &options).unwrap();
        seen.extend(page.exchanges.iter().map(|exchange| exchange.id));
        store(&mut project, &at(100));
        match page.next {
            Some(next) => options.cursor = Some(next),
            None => break,
        }
    }
    let newest_first: Vec<_> = old.into_iter().rev().collect();
    assert_eq!(seen, newest_first);
}

#[test]
fn a_foreign_cursor_is_refused() {
    let (_parent, mut project) = project();
    for started in 0..5 {
        let sample = Sample {
            request: "GET / HTTP/1.1\r\n\r\n".into(),
            response: None,
            context: Context::default(),
            started,
            duration: None,
            labels: vec![],
        };
        store(&mut project, &sample);
    }
    let reader = project.reader().unwrap();
    let query = |text| parse(text, Area::Traffic).unwrap();
    let with = |cursor: Cursor| SearchOptions {
        page_size: 1,
        cursor: Some(cursor),
        ..SearchOptions::default()
    };
    let first = SearchOptions {
        page_size: 1,
        ..SearchOptions::default()
    };
    let next = reader
        .search(&query("path:/"), &first)
        .unwrap()
        .next
        .unwrap();
    for (text, cursor) in [
        ("path:/x", next.to_string()),
        ("path:/", String::new()),
        ("path:/", "{}".into()),
        (
            "path:/",
            next.to_string()
                .replace("\"values\":[", "\"values\":[{\"Number\":1},"),
        ),
    ] {
        let cursor = cursor.parse().unwrap();
        assert!(matches!(
            reader.search(&query(text), &with(cursor)),
            Err(StoreError::InvalidCursor)
        ));
    }
    let wrong_type = next
        .to_string()
        .replace("\"Number\"", "\"Text\"")
        .replace("{\"Text\":", "{\"Text\":\"");
    let _ = reader.search(&query("path:/"), &with(wrong_type.parse().unwrap()));
}

#[test]
fn a_search_can_be_cancelled_or_paused() {
    let (_parent, mut project) = project();
    let bodies = project.bodies();
    let many: Vec<_> = (0..3000)
        .map(|n| {
            crate::testing::exchange(
                &bodies,
                format!("GET /{n} HTTP/1.1\r\n\r\n").as_bytes(),
                None,
            )
        })
        .collect();
    project.add_exchanges(&many, USER).unwrap();
    let reader = project.reader().unwrap();
    let query = parse("header=/nothing/", Area::Traffic).unwrap();

    let cancel = Cancel::new();
    cancel.cancel();
    let options = SearchOptions {
        cancel,
        ..SearchOptions::default()
    };
    assert!(matches!(
        reader.search(&query, &options),
        Err(StoreError::Interrupted)
    ));
    // Sorting happens inside the database, before the first row.
    let sorted = parse("sort:path", Area::Traffic).unwrap();
    assert!(matches!(
        reader.search(&sorted, &options),
        Err(StoreError::Interrupted)
    ));
    assert_eq!(
        reader
            .search(&sorted, &SearchOptions::default())
            .unwrap()
            .exchanges
            .len(),
        100
    );

    let mut options = SearchOptions {
        budget: Some(Duration::ZERO),
        ..SearchOptions::default()
    };
    let paused = reader.search(&query, &options).unwrap();
    assert!(paused.exchanges.is_empty() && paused.next.is_some());
    options.budget = None;
    options.cursor = paused.next;
    assert!(reader.search(&query, &options).unwrap().next.is_none());
}

/// Skips and then takes one page, over as many pauses as the budget makes.
fn after_skip(
    reader: &Reader,
    query: &str,
    skip: u64,
    page_size: u32,
    budget: Option<Duration>,
) -> Vec<ExchangeId> {
    let query = parse(query, Area::Traffic).unwrap();
    let mut options = SearchOptions {
        page_size,
        skip,
        budget,
        ..SearchOptions::default()
    };
    let mut found = Vec::new();
    loop {
        let page = reader.search(&query, &options).unwrap();
        found.extend(page.exchanges.iter().map(|exchange| exchange.id));
        let Some(next) = page.next.filter(|_| found.len() < page_size as usize) else {
            found.truncate(page_size as usize);
            return found;
        };
        options.skip = 0;
        options.cursor = Some(next.to_string().parse().unwrap());
    }
}

#[test]
fn a_skip_can_pause_and_be_cancelled() {
    let (_parent, mut project) = project();
    let bodies = project.bodies();
    let many: Vec<_> = (0..300)
        .map(|n| {
            crate::testing::exchange(
                &bodies,
                format!("GET /{n} HTTP/1.1\r\nX: {n}\r\n\r\n").as_bytes(),
                None,
            )
        })
        .collect();
    project.add_exchanges(&many, USER).unwrap();
    let reader = project.reader().unwrap();
    // The first two are decided by the database, the third by the evaluator.
    for text in ["", "method:GET limit:200", "header=/x: [0-9]/ sort:path"] {
        let all = ids(&reader, text, 1000);
        for skip in [0, 1, 150, 199, 200, 299, 300, u64::MAX] {
            let start = usize::try_from(skip).unwrap_or(usize::MAX).min(all.len());
            let end = start.saturating_add(3).min(all.len());
            for budget in [None, Some(Duration::ZERO)] {
                assert_eq!(
                    after_skip(&reader, text, skip, 3, budget),
                    all[start..end],
                    "{text}, {skip}, {budget:?}"
                );
            }
        }
        let query = parse(text, Area::Traffic).unwrap();
        let cancel = Cancel::new();
        cancel.cancel();
        let options = SearchOptions {
            skip: 100,
            cancel,
            ..SearchOptions::default()
        };
        assert!(matches!(
            reader.search(&query, &options),
            Err(StoreError::Interrupted)
        ));
    }
}

#[test]
fn a_chosen_order_replaces_the_one_of_the_query() {
    let (_parent, mut project) = project();
    for path in ["b", "c", "a"] {
        let request = format!("GET /{path} HTTP/1.1\r\n\r\n");
        super::add(&mut project, request.as_bytes(), None);
    }
    let reader = project.reader().unwrap();
    let query = parse("method:GET sort:time", Area::Traffic).unwrap();
    let mut options = SearchOptions {
        page_size: 2,
        sort: Some(SortKey {
            field: Field::Path,
            descending: true,
        }),
        ..SearchOptions::default()
    };
    let page = reader.search(&query, &options).unwrap();
    let paths: Vec<_> = page.exchanges.iter().map(|row| row.path.as_str()).collect();
    assert_eq!(paths, ["/c", "/b"]);
    options.cursor = page.next;
    let rest = reader.search(&query, &options).unwrap().exchanges;
    assert_eq!(rest.len(), 1);
    assert_eq!(rest[0].path, "/a");
    assert!(rest[0].number > 0 && rest[0].number < 4);
    options.sort = Some(SortKey {
        field: Field::Path,
        descending: false,
    });
    assert!(matches!(
        reader.search(&query, &options),
        Err(StoreError::InvalidCursor)
    ));
}

#[test]
fn a_cursor_with_a_skip_belongs_to_its_query() {
    let (_parent, mut project) = project();
    for _ in 0..5 {
        super::add(&mut project, b"GET / HTTP/1.1\r\n\r\n", None);
    }
    let reader = project.reader().unwrap();
    let query = |text| parse(text, Area::Traffic).unwrap();
    let options = SearchOptions {
        skip: 3,
        budget: Some(Duration::ZERO),
        ..SearchOptions::default()
    };
    let next = reader.search(&query(""), &options).unwrap().next.unwrap();
    let text = next.to_string();
    assert!(text.contains("\"skip\":2"), "{text}");
    let with = |cursor: &str, skip| SearchOptions {
        cursor: Some(cursor.parse().unwrap()),
        skip,
        ..SearchOptions::default()
    };
    assert!(matches!(
        reader.search(&query("method:GET"), &with(&text, 0)),
        Err(StoreError::InvalidCursor)
    ));
    let most = text.replace("\"skip\":2", &format!("\"skip\":{}", u64::MAX));
    let page = reader.search(&query(""), &with(&most, u64::MAX)).unwrap();
    assert!(page.exchanges.is_empty() && page.next.is_none());
    for wrong in ["-1", "18446744073709551616", "null", "\"2\""] {
        let wrong = text.replace("\"skip\":2", &format!("\"skip\":{wrong}"));
        assert!(matches!(
            reader.search(&query(""), &with(&wrong, 0)),
            Err(StoreError::InvalidCursor)
        ));
    }
}

#[test]
fn a_count_says_when_it_is_only_a_lower_bound() {
    let (_parent, mut project) = project();
    let bodies = project.bodies();
    let many: Vec<_> = (0..3000)
        .map(|_| crate::testing::exchange(&bodies, b"GET / HTTP/1.1\r\n\r\nneedle", None))
        .collect();
    project.add_exchanges(&many, USER).unwrap();
    let damaged = super::add(&mut project, b"GET / HTTP/1.1\r\n\r\nneedle 2", None);
    super::damage(&project, damaged, crate::Side::Request);
    let reader = project.reader().unwrap();
    let count = |text: &str, budget: Option<Duration>, cancel: &Cancel| {
        reader.count(&parse(text, Area::Traffic).unwrap(), budget, cancel)
    };
    let free = Cancel::new();
    for (text, found, is_exact) in [
        ("", 3001, true),
        ("limit:7", 7, true),
        ("method:GET", 3001, true),
        ("method:GET limit:7", 7, true),
        ("method:POST", 0, true),
        ("body~needle", 3000, false),
        ("body~needle limit:7", 7, true),
    ] {
        let counted = count(text, None, &free).unwrap();
        assert_eq!(
            (counted.found, counted.is_exact),
            (found, is_exact),
            "{text}"
        );
    }
    // The last one returns no row at all, so only the database itself can notice the time.
    for text in [
        "method:GET",
        "body~needle",
        "identity:(a,b,c,d,e,f,g,h,i,j)",
    ] {
        let counted = count(text, Some(Duration::ZERO), &free).unwrap();
        assert!(!counted.is_exact && counted.found < 3000, "{text}");
    }
    let cancelled = Cancel::new();
    cancelled.cancel();
    for budget in [None, Some(Duration::ZERO)] {
        assert!(matches!(
            count("body~needle", budget, &cancelled),
            Err(StoreError::Interrupted)
        ));
    }
    // A limit of one call must not end the next.
    assert_eq!(count("", None, &free).unwrap().found, 3001);
}

#[test]
fn an_unreadable_body_is_reported_by_the_search() {
    let (_parent, mut project) = project();
    let id = super::add(&mut project, b"GET / HTTP/1.1\r\n\r\nneedle", None);
    super::damage(&project, id, crate::Side::Request);
    let query = parse("body~needle", Area::Traffic).unwrap();
    let page = project
        .reader()
        .unwrap()
        .search(&query, &SearchOptions::default())
        .unwrap();
    assert_eq!(page.unreadable, [id]);
    assert!(page.exchanges.is_empty());
}

fn word() -> impl Strategy<Value = String> {
    prop_oneof![
        4 => prop::sample::select(vec![
            "admin", "Admin", "api", "ap", "a", "token", "éclair", "ÉCLAIR", "K", "k", "\u{212a}elvin",
            "x y", "%41dmin", "ad\u{0}min", "\"quo", "it's", "日本語", "日本",
        ]).prop_map(str::to_owned),
        1 => "[a-cA-C]{1,6}",
    ]
}

prop_compose! {
    fn sample()(
        method in prop::sample::select(vec!["GET", "get", "POST", "PÖST"]),
        path in word(),
        parameter in word(),
        header in word(),
        body in prop::option::of(word()),
        kind in prop::sample::select(vec!["text/html", "Application/JSON; a=b", "image/png", "application/x-www-form-urlencoded", ""]),
        status in prop::option::of(prop::sample::select(vec!["200", "302", "404", "500", "abc"])),
        answer in word(),
        host in prop::option::of(prop::sample::select(vec!["a.example", "A.example", "b.example", "ü.example", "Ü.example"])),
        ip in prop::option::of(prop::sample::select(vec!["10.0.0.1", "10.0.0.200", "10.9.0.1", "::1", "fd00::5"])),
        port in prop::option::of(prop::sample::select(vec![80_u16, 443, 8080])),
        (scope, started, duration, tag) in (any::<Option<bool>>(), 0_i64..6, prop::option::of(0_u64..4), prop::option::of(word())),
    ) -> Sample {
        let request = format!(
            "{method} /{path}?q={parameter} HTTP/1.1\r\nX-One: {header}\r\nCookie: c={header}\r\nContent-Type: {kind}\r\n\r\n{}",
            body.map_or_default(|body| format!("f={body}&g")),
        );
        let response = status.map(|status| format!(
            "HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nLocation: /{answer}\r\n\r\n<title>{answer}</title>{header}"
        ));
        Sample {
            request,
            response,
            context: Context {
                host: host.map(Into::into),
                ip: ip.map(|ip| ip.parse().unwrap()),
                port,
                in_scope: scope,
                identity: tag.clone(),
                ..Context::default()
            },
            started,
            duration,
            labels: tag.map(|tag| (LabelKind::Tag, tag)).into_iter().collect(),
        }
    }
}

fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

fn term() -> impl Strategy<Value = String> {
    let text_field = prop::sample::select(vec![
        "method",
        "host",
        "path",
        "query",
        "param",
        "header",
        "cookie",
        "body",
        "type",
        "request.header",
        "request.body",
        "request.type",
        "response.header",
        "response.body",
        "response.type",
        "title",
        "redirect",
        "identity",
        "tag",
        "comment",
        "process",
    ]);
    let number = prop::sample::select(vec![
        "status:200",
        "status:4xx",
        "status>=302",
        "status<404",
        "status:(200,500)",
        "port:443",
        "port:80..500",
        "size>40",
        "request.size:0",
        "duration:2ms",
        "duration>1ms",
        "time>1970-01-01",
        "count:1",
        "count>1",
        "response.size > request.size",
        "request.size >= response.size",
        "status > port",
        "scope:in",
        "scope:out",
        "ip:10.0.0.0/24",
        "ip:10.0.0.1",
        "ip:::1",
        "ip:fd00::/8",
        "ip:(10.9.0.0/16,::1)",
        "type:image",
        "type:json",
        "type:(html,json)",
        "has:auth",
        "ws.direction:sent",
        "param:q",
        "header:x-one",
        "cookie:\"c=admin\"",
        "header:\"x-one: api\"",
        "host:(a.example,ü.example)",
    ]);
    let has = prop::sample::select(vec![
        "body",
        "request.body",
        "response.body",
        "status",
        "host",
        "ip",
        "port",
        "param",
        "header",
        "cookie",
        "type",
        "title",
        "redirect",
        "tag",
        "scope",
        "duration",
        "graphql.operation",
        "run",
    ]);
    prop_oneof![
        4 => (text_field.clone(), word(), any::<bool>()).prop_map(|(field, word, sensitive)| {
            format!("{}{field}~{}", if sensitive { "cs:" } else { "" }, quoted(&word))
        }),
        2 => (prop::sample::select(vec!["method", "host", "path", "tag", "identity", "title"]), word())
            .prop_map(|(field, word)| format!("{field}:{}", quoted(&word))),
        2 => word().prop_map(|word| quoted(&word)),
        4 => number.prop_map(str::to_owned),
        2 => has.prop_map(|field| format!("has:{field}")),
        3 => (text_field, expression(), any::<bool>()).prop_map(|(field, pattern, ignore_case)| {
            let flags = if ignore_case { "i" } else { "" };
            format!("{field}=/{}/{flags}", pattern.replace('/', "\\/"))
        }),
    ]
}

/// Regular expressions that match some of the words above, in every form that matters for the index.
fn expression() -> impl Strategy<Value = String> {
    let part = prop_oneof![
        6 => word().prop_map(|word| regex_syntax::escape(&word)),
        2 => prop::sample::select(vec![
            ".", ".*", "\\w+", "[ad]", "[^x]", "\\b", "^", "$", "[0-9]", "\\x{212a}", "(?-u:\\xc3)", "[kK]",
        ]).prop_map(str::to_owned),
    ];
    part.prop_recursive(3, 10, 3, |inner| {
        prop_oneof![
            3 => (inner.clone(), inner.clone()).prop_map(|(a, b)| format!("{a}{b}")),
            2 => (inner.clone(), inner.clone()).prop_map(|(a, b)| format!("(?:{a}|{b})")),
            1 => (inner.clone(), prop::sample::select(vec!["?", "+", "*", "{2}", "{1,3}"]))
                .prop_map(|(a, count)| format!("(?:{a}){count}")),
            1 => inner.prop_map(|a| format!("(?i:{a})")),
        ]
    })
}

fn condition() -> impl Strategy<Value = String> {
    term().prop_recursive(3, 12, 3, |inner| {
        prop_oneof![
            (inner.clone(), inner.clone()).prop_map(|(a, b)| format!("({a} or {b})")),
            (inner.clone(), inner.clone()).prop_map(|(a, b)| format!("({a} {b})")),
            inner.prop_map(|a| format!("-({a})")),
        ]
    })
}

fn ending() -> impl Strategy<Value = &'static str> {
    prop::sample::select(vec![
        "",
        "",
        " sort:time",
        " sort:-status",
        " sort:status sort:host",
        " sort:-host",
        " sort:ip",
        " sort:-ip limit:3",
        " sort:path",
        " sort:-method sort:duration",
        " limit:4",
        " sort:scope",
        " sort:count",
        " sort:-size sort:-time",
        " sort:response.type",
    ])
}

fn is_accepted(query: &str) -> bool {
    parse(query, Area::Traffic).is_ok()
}

fn found_messages(reader: &Reader, query: &str, page_size: u32) -> Vec<(StreamId, u64)> {
    let query = parse(query, Area::Traffic).unwrap();
    let mut options = SearchOptions {
        page_size,
        ..SearchOptions::default()
    };
    let mut found = Vec::new();
    loop {
        let page = reader.search_messages(&query, &options).unwrap();
        assert!(page.unreadable.is_empty());
        found.extend(
            page.messages
                .iter()
                .map(|hit| (hit.stream, hit.message.position)),
        );
        match page.next {
            Some(next) => options.cursor = Some(next.to_string().parse().unwrap()),
            None => return found,
        }
    }
}

fn whole_message<'a>(
    time: i64,
    direction: Direction,
    kind: &'a str,
    text: &'a str,
) -> NewStreamMessage<'a> {
    NewStreamMessage {
        time: Timestamp::from_millis(time),
        direction,
        kind,
        bytes: text.as_bytes(),
        limit: None,
        cut_from: None,
    }
}

#[test]
fn stream_messages_are_found_by_what_they_say() {
    let (_parent, mut project) = project();
    let context = Context {
        host: Some("chat.example".into()),
        ..Context::default()
    };
    let opener = store(
        &mut project,
        &Sample {
            request: "GET /socket HTTP/1.1\r\n\r\n".into(),
            response: None,
            context,
            started: 1,
            duration: None,
            labels: vec![(LabelKind::Tag, "live".into())],
        },
    );
    let mut stream = |exchange, protocol: &str| {
        let new = NewStream {
            exchange,
            identity: Some("admin".into()),
            protocol: protocol.into(),
        };
        project.add_stream(&new, USER).unwrap()
    };
    let socket = stream(Some(opener), "websocket");
    let events = stream(None, "sse");
    let large = format!("{} late needle", "x".repeat(30_000));
    let mut say = |stream, time, direction, kind, text: &str| {
        let message = whole_message(time, direction, kind, text);
        let position = project.add_stream_message(stream, &message, USER).unwrap();
        (stream, position)
    };
    let hello = say(socket, 1, Direction::Sent, "text", "Hello Server");
    let reply = say(socket, 2, Direction::Received, "text", "hello client");
    let long = say(socket, 3, Direction::Received, "binary", &large);
    let price = say(events, 4, Direction::Received, "price", "{\"value\": 5}");
    let empty = say(events, 5, Direction::Received, "ping", "");

    for state in ["queued", "indexed", "rebuilt"] {
        let reader = project.reader().unwrap();
        for (text, expected) in [
            ("", vec![empty, price, long, reply, hello]),
            ("hello", vec![reply, hello]),
            ("cs:body~Hello", vec![hello]),
            ("hello ws.direction:sent", vec![hello]),
            (
                "ws.direction:received -event:text",
                vec![empty, price, long],
            ),
            ("event:price", vec![price]),
            ("\"late needle\"", vec![long]),
            ("body=/v[a]lue/", vec![price]),
            ("size>1000", vec![long]),
            ("-has:body", vec![empty]),
            ("host:chat.example tag:live size<13", vec![reply, hello]),
            ("-host:chat.example", vec![empty, price]),
            ("protocol:sse sort:time", vec![price, empty]),
            ("sort:-size limit:2", vec![long, price]),
            ("status:200", vec![]),
            ("response.body~hello", vec![]),
        ] {
            assert_eq!(
                found_messages(&reader, text, 2),
                expected,
                "{text}, {state}"
            );
        }
        // A plain search finds exchanges, and a message is not a part of one.
        assert!(ids(&reader, "hello", 10).is_empty());
        if state == "queued" {
            assert_eq!(reader.index_status().unwrap().waiting_messages, 5);
            while !project.index_some(2).unwrap().is_current() {}
        } else {
            assert_eq!(project.rebuild_index().unwrap().waiting_messages, 5);
            assert!(project.index_some(100).unwrap().is_current());
        }
    }

    let reader = project.reader().unwrap();
    let first = SearchOptions {
        page_size: 1,
        ..SearchOptions::default()
    };
    let query = parse("", Area::Traffic).unwrap();
    let page = reader.search_messages(&query, &first).unwrap();
    assert_eq!(page.messages[0].exchange, None);
    let options = SearchOptions {
        cursor: page.next,
        ..SearchOptions::default()
    };
    assert!(
        matches!(
            reader.search(&query, &options),
            Err(StoreError::InvalidCursor)
        ),
        "a cursor for messages says nothing about exchanges"
    );
}

/// A server chooses its content types, so their list must not grow without a limit.
#[test]
fn many_or_long_content_types_change_no_result() {
    for (count, length) in [(3, 10_000), (250, 5)] {
        let (_parent, mut project) = project();
        for number in 0..=count {
            let media = match number {
                0 => "application/json".to_owned(),
                _ => format!("text/{number}{}", "x".repeat(length)),
            };
            store(
                &mut project,
                &Sample {
                    request: "GET / HTTP/1.1\r\n\r\n".into(),
                    response: Some(format!("HTTP/1.1 200 OK\r\nContent-Type: {media}\r\n\r\n")),
                    context: Context::default(),
                    started: 1,
                    duration: None,
                    labels: vec![],
                },
            );
        }
        let reader = project.reader().unwrap();
        let media = MediaTypes::load(&reader.connection).unwrap();
        assert!(media.request.is_some() && media.response.is_none());
        assert_eq!(ids(&reader, "type:json", 100).len(), 1);
        assert_eq!(ids(&reader, "-type:json", 100).len(), count);
    }
}

/// The searches that must stay fast in a large project never sort or list all of it first.
#[test]
fn common_searches_read_an_index_in_order() {
    let (_parent, project) = project();
    let reader = project.reader().unwrap();
    for (index, order) in [
        ("exchanges_started", "e.started DESC, e.seq DESC"),
        (
            "exchanges_path",
            "e.path_key ASC NULLS LAST, e.started DESC, e.seq DESC",
        ),
        (
            "exchanges_duration",
            "e.duration_ms ASC NULLS LAST, e.started DESC, e.seq DESC",
        ),
        (
            "exchanges_duration",
            "e.duration_ms DESC, e.started DESC, e.seq DESC",
        ),
        (
            "exchanges_response_size",
            "e.response_size DESC, e.started DESC, e.seq DESC",
        ),
        (
            "exchanges_status",
            "e.status DESC, e.started DESC, e.seq DESC",
        ),
        (
            "exchanges_status_up",
            "e.status ASC NULLS LAST, e.started DESC, e.seq DESC",
        ),
        (
            "exchanges_host",
            "e.host_key DESC, e.started DESC, e.seq DESC",
        ),
        (
            "exchanges_host_up",
            "e.host_key ASC NULLS LAST, e.started DESC, e.seq DESC",
        ),
        (
            "exchanges_method",
            "e.method_key DESC, e.started DESC, e.seq DESC",
        ),
        (
            "exchanges_method_up",
            "e.method_key ASC NULLS LAST, e.started DESC, e.seq DESC",
        ),
        (
            "exchanges_response_type_key",
            "e.response_type_key DESC, e.started DESC, e.seq DESC",
        ),
        (
            "exchanges_response_type_up",
            "e.response_type_key ASC NULLS LAST, e.started DESC, e.seq DESC",
        ),
    ] {
        let plan: Vec<String> = reader
            .connection
            .prepare(&format!(
                "EXPLAIN QUERY PLAN SELECT * FROM exchanges e INDEXED BY {index}
                 WHERE 1 ORDER BY {order} LIMIT 2000"
            ))
            .unwrap()
            .query_map([], |row| row.get(3))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        let sorts = plan
            .iter()
            .any(|step| step == "USE TEMP B-TREE FOR ORDER BY");
        assert!(!sorts, "{order}: {plan:?}");
    }
}

prop_compose! {
    fn said()(
        text in word(),
        repeat in prop::sample::select(vec![0_usize, 1, 2, 9000]),
        time in 0_i64..5,
        is_sent in any::<bool>(),
        kind in prop::sample::select(vec!["text", "binary", "price"]),
        stream in 0_usize..3,
    ) -> (String, i64, bool, &'static str, usize) {
        (text.repeat(repeat), time, is_sent, kind, stream)
    }
}

/// What the query language says about every stored stream message.
fn expected_messages(reader: &Reader, streams: &[StreamId], query: &str) -> Vec<(StreamId, u64)> {
    let query = parse(query, Area::Traffic).unwrap();
    let evaluator = Evaluator::new(&query, Timestamp::now()).unwrap();
    let (connection, bodies) = (&reader.connection, &reader.bodies);
    let mut all = Vec::new();
    for id in streams {
        let stream = reader.stream(*id).unwrap();
        let opener = stream.exchange.map(|id| {
            let seq = exchange::find(connection, id).unwrap();
            (seq, exchange::load(connection, seq).unwrap())
        });
        for message in reader.stream_messages(*id, 0, 1000).unwrap() {
            let row: i64 = connection
                .query_row(
                    "SELECT m.id FROM stream_messages m JOIN streams s ON s.seq = m.stream
                     WHERE s.id = ?1 AND m.position = ?2",
                    rusqlite::params![id.to_string(), message.position.cast_signed()],
                    |row| row.get(0),
                )
                .unwrap();
            all.push((row, *id, message, stream.clone(), opener.clone()));
        }
    }
    all.sort_by_key(|(row, _, message, ..)| std::cmp::Reverse((message.time, *row)));
    let records: Vec<_> = all
        .iter()
        .map(|(_, _, message, stream, opener)| {
            let opener = opener
                .as_ref()
                .map(|(seq, exchange)| StoredRecord::new(connection, bodies, *seq, exchange));
            StreamRecord::new(connection, bodies, message, stream, opener).unwrap()
        })
        .collect();
    let mut found: Vec<usize> = (0..records.len())
        .filter(|&number| evaluator.matches(&records[number]))
        .collect();
    // This sort is stable, so equal messages stay in the order from new to old.
    found.sort_by(|&left, &right| evaluator.compare(&records[left], &records[right]));
    let limit = query
        .limit
        .as_ref()
        .map_or(usize::MAX, |limit| limit.value as usize);
    found
        .iter()
        .take(limit)
        .map(|&number| (all[number].1, all[number].2.position))
        .collect()
}

fn message_condition() -> impl Strategy<Value = String> {
    let own = prop::sample::select(vec![
        "ws.direction:sent",
        "ws.direction:received",
        "event:price",
        "event~e",
        "size>10",
        "size:0",
        "has:body",
        "has:event",
        "time>1970-01-01",
        "protocol:websocket",
        "identity:admin",
        "size < time",
    ]);
    let term = prop_oneof![3 => own.prop_map(str::to_owned), 4 => term()];
    term.prop_recursive(2, 6, 2, |inner| {
        prop_oneof![
            (inner.clone(), inner.clone()).prop_map(|(a, b)| format!("({a} or {b})")),
            (inner.clone(), inner.clone()).prop_map(|(a, b)| format!("({a} {b})")),
            inner.prop_map(|a| format!("-({a})")),
        ]
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(40))]

    #[test]
    fn message_search_and_evaluator_agree(
        opener in sample(),
        said in prop::collection::vec(said(), 1..12),
        queries in prop::collection::vec((message_condition(), prop::sample::select(vec![
            "", "", " sort:time", " sort:-size", " sort:event", " sort:ws.direction limit:3",
            " sort:host", " sort:identity", " sort:protocol sort:-time", " sort:path", " sort:status",
        ])), 40),
        indexed in 0_u32..14,
        page_size in 1_u32..6,
        look in prop::sample::select(vec![1_u32, 2, 5, 1000]),
    ) {
        let (_parent, mut project) = project();
        let opener = store(&mut project, &opener);
        let streams: Vec<_> = [
            (Some(opener), Some("admin"), "websocket"),
            (None, None, "sse"),
            (Some(opener), None, "SSE"),
        ].map(|(exchange, identity, protocol)| {
            let new = NewStream { exchange, identity: identity.map(Into::into), protocol: protocol.into() };
            project.add_stream(&new, USER).unwrap()
        }).into();
        for (text, time, is_sent, kind, stream) in &said {
            let message = NewStreamMessage {
                time: Timestamp::from_millis(*time),
                direction: if *is_sent { Direction::Sent } else { Direction::Received },
                kind,
                bytes: text.as_bytes(),
                limit: None,
                cut_from: None,
            };
            project.add_stream_message(streams[*stream], &message, USER).unwrap();
        }
        project.index_some(indexed).unwrap();
        let mut reader = project.reader().unwrap();
        reader.first_look = FirstLook { with_index: look, without_index: look };
        for (condition, ending) in queries {
            let query = format!("{condition}{ending}");
            if is_accepted(&query) {
                prop_assert_eq!(
                    found_messages(&reader, &query, page_size),
                    expected_messages(&reader, &streams, &query),
                    "{}", query
                );
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(40))]

    #[test]
    fn sql_and_evaluator_agree(
        samples in prop::collection::vec(sample(), 1..14),
        queries in prop::collection::vec((condition(), ending()), 40),
        indexed in 0_u32..14,
        relabeled in any::<prop::sample::Index>(),
        skip in 0_usize..16,
        page_size in 1_u32..6,
        look in prop::sample::select(vec![1_u32, 2, 5, 1000]),
    ) {
        let (_parent, mut project) = project();
        let stored: Vec<_> = samples.iter().map(|sample| store(&mut project, sample)).collect();
        project.index_some(indexed).unwrap();
        // The index entry of this one is now out of date.
        project.add_label(stored[relabeled.index(stored.len())], LabelKind::Comment, "admin api", USER).unwrap();
        let mut reader = project.reader().unwrap();
        reader.first_look = FirstLook { with_index: look, without_index: look };
        let mut accepted = 0_usize;
        for (condition, ending) in queries {
            let query = format!("{condition}{ending}");
            if !is_accepted(&query) {
                continue;
            }
            accepted = accepted.saturating_add(1);
            let all = expected(&reader, &query);
            prop_assert_eq!(&ids(&reader, &query, page_size), &all, "{}", query);
            let start = skip.min(all.len());
            let end = start.saturating_add(page_size as usize).min(all.len());
            for budget in [None, Some(Duration::ZERO)] {
                prop_assert_eq!(
                    &after_skip(&reader, &query, skip as u64, page_size, budget)[..],
                    &all[start..end],
                    "{} after {}", query, skip
                );
            }
            let counted = reader
                .count(&parse(&query, Area::Traffic).unwrap(), None, &Cancel::new())
                .unwrap();
            prop_assert_eq!(counted.found, all.len() as u64, "{}", query);
            prop_assert!(counted.is_exact);
        }
        prop_assert!(accepted > 20, "only {} queries were valid", accepted);
        project.index_some(100).unwrap();
        prop_assert_eq!(ids(&reader, "sort:title", page_size), expected(&reader, "sort:title"));
        prop_assert_eq!(ids(&reader, "sort:-title", page_size), expected(&reader, "sort:-title"));
    }
}
