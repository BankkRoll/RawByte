//! Measures a large project. Run it by hand:
//!
//! ```text
//! cargo test --release -p rawbyte-store builds_a_large_project -- --ignored --nocapture
//! ```
//!
//! `RAWBYTE_SCALE_FOLDER` chooses the drive and `RAWBYTE_SCALE_COUNT` the number of exchanges.
//! Responses have about 2.5 KB. With `RAWBYTE_SCALE_MIXED` they have up to 300 KB, 24 KB on
//! average. The content follows from the number of the exchange, so every run is the same.

#![expect(
    clippy::arithmetic_side_effects,
    clippy::cast_precision_loss,
    reason = "small made-up numbers and rounded times"
)]

use std::{
    env, fmt,
    time::{Duration, Instant},
};

use rawbyte_core::Timestamp;
use rawbyte_query::{Area, parse};

use super::USER;
use crate::{Context, NewExchange, Project, Reader, SearchOptions, testing::message};

const TOGETHER: u64 = 200;
const ROUNDS: usize = 7;

fn words(seed: u64, count: usize) -> String {
    const WORDS: [&str; 40] = [
        "account", "invoice", "session", "profile", "payment", "history", "message", "settings",
        "customer", "product", "delivery", "address", "language", "country", "currency", "balance",
        "status", "active", "pending", "created", "updated", "deleted", "enabled", "disabled",
        "name", "email", "phone", "street", "city", "region", "number", "value", "total", "amount",
        "order", "basket", "coupon", "discount", "review", "rating",
    ];
    let mut bytes = vec![0; count * 2];
    blake3::Hasher::new()
        .update(&seed.to_le_bytes())
        .finalize_xof()
        .fill(&mut bytes);
    bytes
        .chunks(2)
        .map(|pair| {
            let word = WORDS[usize::from(pair[0]) % WORDS.len()];
            if pair[1] < 80 {
                format!("\"{word}_{:x}\":", u64::from(pair[1]) * (seed % 9973))
            } else {
                format!("\"{word}\",")
            }
        })
        .collect()
}

/// Words in a response: many small ones, some pages and scripts, a few large ones.
fn response_length(content: u64) -> usize {
    if env::var_os("RAWBYTE_SCALE_MIXED").is_none() {
        return 250;
    }
    let hash = blake3::hash(&content.to_le_bytes());
    let [kind, size, ..] = *hash.as_bytes();
    let size = usize::from(size);
    match kind {
        0..115 => 20 + size,
        115..179 => 300 + size * 5,
        179..230 => 1700 + size * 18,
        _ => 6500 + size * 100,
    }
}

fn sample(project: &Project, number: u64) -> NewExchange {
    let bodies = project.bodies();
    let method = if number.is_multiple_of(4) {
        "POST"
    } else {
        "GET"
    };
    let area = ["users", "orders", "search", "admin", "static"][(number % 5) as usize];
    let host = format!("host{}.example", number % 37);
    let request = format!(
        "{method} /api/v2/{area}/{number}?page={}&sort=name HTTP/1.1\r\nHost: {host}\r\n\
         User-Agent: Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/140.0\r\n\
         Accept: application/json, text/plain, */*\r\nAccept-Language: en-US,en;q=0.9\r\n\
         Cookie: session={:032x}; theme=dark\r\nContent-Type: application/json\r\n\r\n{}",
        number % 90,
        u128::from(number / 1000) * 0x9e37_79b9_7f4a_7c15,
        if number.is_multiple_of(4) {
            words(number, 30)
        } else {
            String::new()
        },
    );
    let status = [200, 200, 200, 302, 404, 200, 500, 401][(number % 8) as usize];
    // A third of all responses repeat, as pages and scripts do.
    let content = if number.is_multiple_of(3) {
        number % 200
    } else {
        number
    };
    let response = format!(
        "HTTP/1.1 {status} X\r\nDate: Thu, 25 Dec 2026 10:00:00 GMT\r\nServer: nginx\r\n\
         Content-Type: application/json; charset=utf-8\r\nCache-Control: no-store\r\n\
         X-Request-Id: {:x}\r\n\r\n{}{}",
        number * 7919,
        words(content, response_length(content)),
        if number % 25_000 == 17 {
            "rareneedle"
        } else {
            ""
        },
    );
    NewExchange {
        started: Timestamp::from_millis(1_780_000_000_000 + i64::try_from(number).unwrap() * 50),
        duration: Some(Duration::from_millis(number % 900)),
        context: Context {
            scheme: Some("https".into()),
            host: Some(host),
            port: Some(443),
            protocol: Some("http/2".into()),
            tls: Some("1.3".into()),
            source: Some("browser".into()),
            in_scope: Some(!number.is_multiple_of(10)),
            ..Context::default()
        },
        connection: None,
        request: message(&bodies, request.as_bytes()),
        response: Some(message(&bodies, response.as_bytes())),
    }
}

fn report(what: impl fmt::Display, count: u64, took: Duration) {
    let each = took.as_secs_f64() * 1e6 / count as f64;
    println!("{what}: {:.1} s, {each:.0} us each", took.as_secs_f64());
}

/// Queries that need different ways through the index.
const SEARCHES: &[&str] = &[
    "",
    "status:500",
    "host:host7.example",
    "method:POST status>=400",
    "host:host7.example status:404 scope:in",
    "duration>890ms",
    "path~admin/99",
    "path~nothinghere",
    "rareneedle",
    "response.body~rareneedle",
    "invoice",
    "header:x-request-id",
    "-type:json",
    "sort:-duration",
    "sort:duration",
    "sort:path",
    "sort:-size",
    "path~admin sort:-path",
    "status:500 sort:-duration",
    "-invoice",
    "-status:200",
    "header:x-missing",
    "type:html",
    "invoice nothinghere",
    "body=/rare[n]eedle/",
    "body=/(?i)INVOICE_[0-9a-f]+/",
    "body=/[g-z]{10}[0-9]{3}/",
];

fn measure_searches(reader: &Reader) {
    for text in SEARCHES {
        let query = parse(text, Area::Traffic).unwrap();
        let mut times = Vec::new();
        let mut found = 0;
        for _ in 0..ROUNDS {
            let start = Instant::now();
            let page = reader.search(&query, &SearchOptions::default()).unwrap();
            times.push(start.elapsed());
            found = page.exchanges.len();
            if times.iter().sum::<Duration>() > Duration::from_secs(20) {
                break;
            }
        }
        times.sort();
        println!(
            "search {text:?}: {found} rows, first page in {:.1} ms (median of {})",
            times[times.len() / 2].as_secs_f64() * 1e3,
            times.len()
        );
    }
}

#[test]
#[ignore = "takes minutes and a gigabyte of disk"]
fn builds_a_large_project() {
    let count: u64 = env::var("RAWBYTE_SCALE_COUNT").map_or(100_000, |text| text.parse().unwrap());
    let parent = match env::var("RAWBYTE_SCALE_FOLDER") {
        Ok(folder) => tempfile::tempdir_in(folder).unwrap(),
        Err(_) => tempfile::tempdir().unwrap(),
    };
    let mut project = Project::create(parent.path(), "Scale").unwrap();

    let start = Instant::now();
    let single = 1000.min(count);
    for number in 0..single {
        let new = sample(&project, number);
        project.add_exchange(&new, USER).unwrap();
    }
    report("stored one by one", single, start.elapsed());

    let start = Instant::now();
    let (mut writing, mut committing) = (Duration::ZERO, Duration::ZERO);
    let mut number = single;
    while number < count {
        let end = (number + TOGETHER).min(count);
        let started = Instant::now();
        let batch: Vec<_> = (number..end).map(|n| sample(&project, n)).collect();
        writing += started.elapsed();
        let started = Instant::now();
        project.add_exchanges(&batch, USER).unwrap();
        committing += started.elapsed();
        number = end;
    }
    let batched = (count - single).max(1);
    report("stored in batches", batched, start.elapsed());
    report("  of which body files", batched, writing);
    report("  of which database", batched, committing);

    let start = Instant::now();
    while !project.index_some(2000).unwrap().is_current() {}
    report("indexed", count, start.elapsed());
    let size: u64 = std::fs::metadata(project.folder().join("project.db"))
        .unwrap()
        .len();
    println!("database: {} MB", size / 1_000_000);

    let start = Instant::now();
    let reader = project.reader().unwrap();
    println!(
        "reader opened: {:.1} ms",
        start.elapsed().as_secs_f64() * 1e3
    );
    measure_searches(&reader);

    let start = Instant::now();
    project.snapshot("scale", USER).unwrap();
    report("snapshot", 1, start.elapsed());
    drop(reader);
    let folder = project.folder().to_owned();
    project.close().unwrap();
    let start = Instant::now();
    let project = Project::open(&folder).unwrap();
    println!(
        "project opened: {:.1} ms",
        start.elapsed().as_secs_f64() * 1e3
    );
    let start = Instant::now();
    assert!(project.verify().unwrap().is_healthy());
    report("full check", count, start.elapsed());
}
