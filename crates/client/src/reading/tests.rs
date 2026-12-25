use std::fmt::Write;

use proptest::prelude::*;
use rawbyte_gate::{Host, Target};

use super::{Place, Reading, Unclear, read_http1, read_http2};
use crate::{Field, Http2Request};

fn connection() -> Target {
    Target::from_url("https://a.test/").unwrap().0
}

fn read(message: impl AsRef<[u8]>) -> Result<Reading, Unclear> {
    read_http1(message.as_ref(), &connection(), None)
}

fn hosts(reading: &Reading) -> Vec<String> {
    let hosts = reading.hosts.iter();
    hosts.map(|found| found.value.host.to_string()).collect()
}

fn paths(reading: &Reading) -> Vec<&str> {
    let paths = reading.paths.iter();
    paths.map(|found| found.value.as_str()).collect()
}

/// Whether the message is refused or known to reach this host.
fn notices_host(message: &[u8], host: &str) -> bool {
    read(message).map_or(true, |reading| hosts(&reading).iter().any(|h| h == host))
}

fn notices_path(message: &[u8], path: &str) -> bool {
    let flat = |text: &str| -> String { text.chars().filter(|c| !c.is_control()).collect() };
    read(message).map_or(true, |reading| {
        paths(&reading).iter().any(|found| flat(found) == path)
    })
}

#[test]
fn an_ordinary_request_has_one_reading() {
    for message in [
        &b"GET /x?y=1 HTTP/1.1\r\nHost: a.test\r\nAccept: */*\r\n\r\n"[..],
        b"POST /x?y=1 HTTP/1.1\r\nHost: a.test\r\nContent-Length: 5\r\n\r\nhello",
        b"POST /x?y=1 HTTP/1.1\r\nhost:a.test\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n0\r\n\r\n",
        b"GET /x?y=1 HTTP/1.0\r\n\r\n",
        b"POST /x?y=1 HTTP/1.1\r\nHost: a.test\r\nReferer: http://other.test/\r\nOrigin: http://other.test\r\nX-Forwarded-For: 10.0.0.1\r\nContent-Length: 48\r\n\r\n\"GET /admin HTTP/1.1\" 200 {\"host\": \"b.test\"}\r\n\r\n",
    ] {
        let reading = read(message).unwrap();
        assert_eq!(hosts(&reading), ["a.test"]);
        assert_eq!(paths(&reading), ["/x?y=1"]);
        assert_eq!(reading.requests.len(), 1);
        assert!(reading.is_clear, "{}", message.escape_ascii());
    }
}

#[test]
fn every_host_in_a_head_is_noticed() {
    for lines in [
        "Host: b.test",
        "Host: a.test\r\nHost: b.test",
        "Host: b.test\r\nHost: a.test",
        "HOST:b.test",
        "Host : b.test",
        " Host: b.test",
        "Host:\r\n b.test",
        "Host:\r\n\tb.test",
        "X: y\r\n Host: b.test",
        "X: y\nHost: b.test",
        "X: y\rHost: b.test",
        "X: y\n\nHost: b.test",
        "X: y\r\r\nHost: b.test",
        "X: y\r\n \r\nHost: b.test",
        "Ho\0st: b.test",
        "Host\x0b: b.test",
        "Host: b.test\t ",
        "Host: B.TEST.",
        "Host: a.test, b.test",
        "Host: a.test b.test",
        "Host: a.test\0b.test",
        "Host: a.test@b.test",
        "Host: a.test:80@b.test",
        "Host: a.test#b.test",
        "Host: a.test\r\n b.test",
        "Host:\rb.test",
        "Host: \r\t\rb.test",
        "Host:\nb.test",
        "Host: a.test\rb.test",
        "X-Forwarded-Host:\rb.test",
        "X-Forwarded-Host: b.test",
        "X-Forwarded-Host: a.test, b.test",
        "x_forwarded_host: b.test",
        "X-Host: b.test",
        "X-Forwarded-Server: b.test",
        "X-HTTP-Host-Override: b.test",
        "Forwarded: for=1.1.1.1;host=b.test;proto=https",
        "Forwarded: for=1.1.1.1, for=2.2.2.2; Host=\"b.test\"",
        "X-Original-URL: https://b.test/",
        "Destination: https://b.test/copy",
    ] {
        let message = format!("GET / HTTP/1.1\r\n{lines}\r\n\r\n");
        assert!(notices_host(message.as_bytes(), "b.test"), "{lines:?}");
    }
    for start in [
        "GET http://b.test/ HTTP/1.1",
        "GET https://b.test HTTP/1.1",
        "get HTTP://B.TEST:443/ HTTP/1.1",
        "GET //b.test/ HTTP/1.1",
        "GET /\\b.test/ HTTP/1.1",
        "GET @b.test/ HTTP/1.1",
        "GET :80@b.test/ HTTP/1.1",
        "GET .b.test/ HTTP/1.1",
        "GET b.test:443 HTTP/1.1",
        "GET http://a.test@b.test/ HTTP/1.1",
        "GET http:/b.test/ HTTP/1.1",
        "GET ftp://b.test/ HTTP/1.1",
        "GET gopher://b.test/ HTTP/1.1",
        "GET\thttp://b.test/\tHTTP/1.1",
        "GET / http://b.test/ HTTP/1.1",
        "GET http://b.test/",
        "CONNECT b.test:443 HTTP/1.1",
        "connect b.test:443 HTTP/1.1",
        "Host: b.test",
        "\r\n\r\nGET http://b.test/ HTTP/1.1",
        "  GET http://b.test/ HTTP/1.1",
    ] {
        let message = format!("{start}\r\nHost: a.test\r\n\r\n");
        assert!(notices_host(message.as_bytes(), "b.test"), "{start:?}");
    }
}

#[test]
fn every_path_in_a_head_is_noticed() {
    for message in [
        "GET /admin HTTP/1.1\r\n\r\n",
        "GET  /admin  HTTP/1.1\r\n\r\n",
        "GET\t/admin\x0bHTTP/1.1\r\n\r\n",
        "GET /admin\r\n\r\n",
        "GET /admin",
        "/admin",
        "/admin HTTP/1.1\r\n\r\n",
        "GET /x /admin HTTP/1.1\r\n\r\n",
        "GET /admin /x HTTP/1.1\r\n\r\n",
        "GET /admin HTTP/1.1 /x HTTP/1.1\r\n\r\n",
        "GET /x HTTP/1.1 /admin HTTP/1.1\r\n\r\n",
        "GET /admin\x1cHTTP/1.1\r\n\r\n",
        "GET /admin\0HTTP/1.1\r\n\r\n",
        "GET /adm\nin HTTP/1.1\r\n\r\n",
        "GET /adm\rin HTTP/1.1\r\n\r\n",
        "GET http://a.test/adm\nin HTTP/1.1\r\n\r\n",
        "GET https://a.test/admin HTTP/1.1\r\n\r\n",
        "GET / HTTP/1.1\r\nX-Original-URL: /admin\r\n\r\n",
        "GET / HTTP/1.1\r\nX-Original-URL: admin\r\n\r\n",
        "GET / HTTP/1.1\r\nX-Rewrite-Url : /admin\r\n\r\n",
        "GET / HTTP/1.1\r\nX_ORIGINAL_URL: /admin\r\n\r\n",
        "GET / HTTP/1.1\r\nX-Original-URL: /x\r\nX-Original-URL: /admin\r\n\r\n",
        "GET / HTTP/1.1\r\nX-Original-URL:\r\n /admin\r\n\r\n",
        "GET / HTTP/1.1\r\nX-Original-URL: /adm\nin\r\n\r\n",
        "GET / HTTP/1.1\r\nX-Original-URL: https://a.test/admin\r\n\r\n",
        "GET / HTTP/1.1\r\nX-Forwarded-Uri: /admin\r\n\r\n",
        "GET / HTTP/1.1\r\nX-Forwarded-Prefix: /admin\r\n\r\n",
        "COPY /x HTTP/1.1\r\nDestination: /admin\r\n\r\n",
    ] {
        assert!(notices_path(message.as_bytes(), "/admin"), "{message:?}");
    }
    let prefixed = read("GET /min HTTP/1.1\r\nX-Forwarded-Prefix: /ad/\r\n\r\n").unwrap();
    assert!(paths(&prefixed).contains(&"/ad/min"));
}

/// Puts a body behind different ways to name its length.
fn with_body(body: &str) -> Vec<String> {
    let length = body.len();
    [
        format!("Content-Length: {length}"),
        "Content-Length: 0".to_owned(),
        String::from("X: y"),
        format!("Content-Length: {length}\r\nTransfer-Encoding: chunked"),
        format!("Content-Length: 0\r\nContent-Length: {length}"),
        format!("Content-Length: +{length}"),
        "Transfer-Encoding: xchunked".to_owned(),
        "Transfer-Encoding: chunked\r\nTransfer-Encoding: x".to_owned(),
        "Transfer-Encoding:\x0bchunked".to_owned(),
    ]
    .into_iter()
    .map(|framing| format!("POST / HTTP/1.1\r\nHost: a.test\r\n{framing}\r\n\r\n{body}"))
    .collect()
}

#[test]
fn requests_hidden_in_a_body_are_noticed() {
    for body in [
        "GET /admin HTTP/1.1\r\nHost: b.test\r\n\r\n",
        "\r\n\r\nGET /admin HTTP/1.1\r\nHost: b.test\r\n\r\n",
        "0\r\n\r\nGET /admin HTTP/1.1\r\nHost: b.test\r\nX: ",
        "x=1&y=\r\nGET /admin HTTP/1.1\r\nhost:b.test\r\n\r\n",
        "x=1&y=GET /admin HTTP/1.1\nHost: b.test\n\n",
        "0\r\n\r\nGET https://b.test/admin HTTP/1.1\r\n\r\n",
        // Split across chunks.
        "7\r\nGET /ad\r\n21\r\nmin HTTP/1.1\r\nHost: b.test\r\n\r\n\r\n0\r\n\r\n",
        "7\r\nGET /ad\r\n14\r\nmin HTTP/1.1\r\nHost: \r\na\r\nb.test\r\n\r\n\r\n0\r\n\r\n",
        "7;x\nGET /ad\n14\nmin HTTP/1.1\r\nHost: \na\nb.test\r\n\r\n\n0\n\n",
        // A chunked body inside a hidden request.
        "GET / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n7\r\nGET /ad\r\n1f\r\nmin HTTP/1.1\r\nHost: b.test\r\n\r\n\r\n0\r\n\r\n",
        // A header line that starts inside a line of the joined text.
        "1\r\nq\r\n7\r\nGET /ad\r\nf\r\nmin HTTP/1.1\r\nX\r\n7\r\n: 1\r\nHo\r\n10\r\nst: b.test\r\n\r\n12\r\n0\r\n\r\n",
    ] {
        for message in with_body(body) {
            assert!(notices_host(message.as_bytes(), "b.test"), "{message:?}");
            assert!(notices_path(message.as_bytes(), "/admin"), "{message:?}");
            let count = read(&message).map_or(2, |reading| reading.requests.len());
            assert!(count >= 2, "counted one request in {message:?}");
        }
    }
}

#[test]
fn a_hidden_request_for_the_whole_server_counts() {
    let message =
        "GET / HTTP/1.1\r\nHost: a.test\r\n\r\nOPTIONS * HTTP/1.1\r\nHost: a.test\r\n\r\n";
    let reading = read(message).unwrap();
    assert_eq!(reading.requests.len(), 2);
    assert_eq!(paths(&reading), ["/", "*"]);
}

/// Some servers merge the fields after a chunked body into the headers.
#[test]
fn hosts_and_paths_in_trailers_are_noticed() {
    let message = |field: &str| {
        format!(
            "POST / HTTP/1.1\r\nHost: a.test\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n{field}\r\n\r\n"
        )
    };
    assert!(notices_host(message("Host: b.test").as_bytes(), "b.test"));
    assert!(notices_path(
        message("X-Original-URL: /admin").as_bytes(),
        "/admin"
    ));
}

#[test]
fn hidden_requests_with_an_unclear_target_are_refused() {
    for body in [
        "GET @b.test/ HTTP/1.1\r\n\r\n",
        "GET b.test:443 HTTP/1.1\r\n\r\n",
        "CONNECT b.test:443 HTTP/1.1\r\n\r\n",
        "x /ok @b.test/ HTTP/1.1\r\n\r\n",
        "PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n\0\0\0\x04\0\0\0\0\0",
    ] {
        for message in with_body(body) {
            assert!(read(&message).is_err(), "{message:?}");
        }
    }
    let version_less = "POST / HTTP/1.1\r\nHost: a.test\r\n\r\nGET @b.test/\r\n";
    assert!(read(version_less).is_err());
}

#[test]
fn legitimate_smuggling_tests_are_counted_and_not_reusable() {
    let message = "POST / HTTP/1.1\r\nHost: a.test\r\nContent-Length: 6\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\nGET /next HTTP/1.1\r\nHost: a.test\r\nReferer: http://other.test/\r\nX: ";
    let reading = read(message).unwrap();
    assert_eq!(hosts(&reading), ["a.test"]);
    assert_eq!(paths(&reading), ["/", "/next"]);
    assert_eq!(reading.requests.len(), 2);
    assert!(!reading.is_clear);

    let pipeline = "GET /1 HTTP/1.1\r\nHost: a.test\r\n\r\nGET /1 HTTP/1.1\r\nHost: b.test\r\n\r\nHEAD /1 HTTP/1.1\r\nHost: a.test\r\n\r\n";
    let reading = read(pipeline).unwrap();
    assert_eq!(reading.requests.len(), 3);
    let named: Vec<_> = reading
        .requests
        .iter()
        .map(|seen| seen.host.clone())
        .collect();
    let host = |name| Some(Host::parse(name).unwrap());
    assert_eq!(named, [host("a.test"), host("b.test"), host("a.test")]);
}

#[test]
fn an_unfinished_message_never_allows_reuse() {
    for message in [
        "GET / HTTP/1.1\r\nHost: a.test\r\n",
        "GET / HTTP/1.1\r\nHost: a.test\r\nX: ",
        "POST / HTTP/1.1\r\nContent-Length: 9\r\n\r\nshort",
        "POST / HTTP/1.1\r\nContent-Length: 1\r\n\r\nlong",
        "POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nab",
        "POST / HTTP/1.0\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
        "\r\nGET / HTTP/1.1\r\n\r\n",
        "GET / HTTP/1.1\n\n",
        "GET / HTTP/1.1\r\nContent_Length: 5\r\n\r\n",
    ] {
        assert!(!read(message).unwrap().is_clear, "{message:?}");
    }
    assert_eq!(read("\r\n \t").err(), Some(Unclear::Empty));
}

#[test]
fn a_tunnel_needs_a_clear_message_and_names_its_target() {
    let reading = read("CONNECT b.test:22 HTTP/1.1\r\nHost: a.test\r\n\r\n").unwrap();
    let tunnel = reading.hosts.iter().find(|h| h.place == Place::RequestLine);
    assert_eq!(tunnel.unwrap().value.to_string(), "tcp://b.test:22");
    for message in [
        "CONNECT b.test:22 HTTP/1.1\r\nHost: a.test\r\n\r\ndata",
        "CONNECT b.test:22 HTTP/1.1\r\nContent-Length: 4\r\n\r\ndata",
        "CONNECT b.test:22 HTTP/1.1\nHost: a.test\n\n",
    ] {
        assert!(read(message).is_err(), "{message:?}");
    }
}

#[test]
fn the_server_name_counts_as_a_host() {
    let name = Host::parse("b.test").unwrap();
    let message = b"GET / HTTP/1.1\r\nHost: a.test\r\n\r\n";
    let reading = read_http1(message, &connection(), Some(&name)).unwrap();
    assert_eq!(hosts(&reading), ["a.test", "b.test"]);
}

#[test]
fn too_many_readings_are_refused() {
    let many = |line: &dyn Fn(usize) -> String, count| -> String {
        let lines: String = (0..count).map(line).collect();
        format!("GET / HTTP/1.1\r\n{lines}\r\n")
    };
    let hosts = many(&|i| format!("Host: h{i}.test\r\n"), 40);
    let paths = many(&|i| format!("X-Original-URL: /{i}\r\n"), 100);
    let folds = many(
        &|i| {
            if i == 0 {
                "Host:\r\n".into()
            } else {
                " \r\n".into()
            }
        },
        200,
    );
    for message in [hosts, paths, folds] {
        assert_eq!(read(message).err(), Some(Unclear::TooMany));
    }
    let long = format!("GET /{} HTTP/1.1\r\n\r\n", "a".repeat(300_000));
    assert!(matches!(read(long), Err(Unclear::TooLong(_))));
    let long = "a".repeat(200_000);
    let pairs = many(
        &|i| format!("Host: h{i}.test\r\nX-Original-URL: /{i}{long}\r\n"),
        8,
    );
    assert_eq!(read(pairs).err(), Some(Unclear::TooMany));
}

#[test]
fn large_hostile_messages_are_read_quickly() {
    let started = std::time::Instant::now();
    for part in [
        "\r\n",
        "\n",
        "a ",
        "a:",
        " \r\n",
        "0\r\n",
        "/ ",
        "5\r\n",
        "x\ry ",
        "HTTP/1.1 ",
    ] {
        let body = part.repeat(500_000 / part.len());
        let _ = read(format!("POST / HTTP/1.1\r\nHost: a.test\r\n\r\n{body}"));
        let _ = read(format!("POST / HTTP/1.1\nHost: a.test\n{body}"));
    }
    let elapsed = started.elapsed();
    assert!(elapsed < std::time::Duration::from_secs(30), "{elapsed:?}");
}

fn http2(fields: &[(&str, &str)], body: &str) -> Result<Reading, Unclear> {
    let request = Http2Request {
        fields: fields
            .iter()
            .map(|(name, value)| Field::new(*name, *value))
            .collect(),
        body: body.into(),
        trailers: Vec::new(),
    };
    read_http2(&request, &connection(), None)
}

const START: [(&str, &str); 4] = [
    (":method", "GET"),
    (":scheme", "https"),
    (":authority", "a.test"),
    (":path", "/"),
];

#[test]
fn http2_requests_have_one_reading() {
    let reading = http2(&START, "hello").unwrap();
    assert_eq!(
        (hosts(&reading), paths(&reading)),
        (vec!["a.test".into()], vec!["/"])
    );
    assert!(reading.is_clear);
    let mut fields = START.to_vec();
    fields.swap(0, 3);
    assert!(http2(&fields, "").unwrap().is_clear);
}

#[test]
fn http2_fields_that_name_another_host_are_noticed() {
    let changed = |index: usize, value: &'static str| {
        let mut fields = START.to_vec();
        fields[index].1 = value;
        fields
    };
    let added = |name: &'static str, value: &'static str| {
        let mut fields = START.to_vec();
        fields.push((name, value));
        fields
    };
    for fields in [
        changed(0, "GET http://b.test/ HTTP/1.1\r\nX: "),
        changed(1, "https://b.test/?"),
        changed(2, "b.test"),
        changed(2, "a.test\r\nHost: b.test"),
        changed(3, "https://b.test/"),
        changed(3, "@b.test/"),
        changed(3, "/ HTTP/1.1\r\nHost: b.test\r\n\r\nGET /x"),
        added(":authority", "b.test"),
        added(":path", "//b.test/"),
        added(":scheme", "ftp"),
        added(":host", "b.test"),
        added("host", "b.test"),
        added("Host", "b.test"),
        added("host: b.test\r\nx", "y"),
        added("host: b.test", "y"),
        added("x", "y\r\nHost: b.test"),
        added("x", "y\nHost: b.test"),
        added("x", "y\r\n\r\nGET / HTTP/1.1\r\nHost: b.test\r\n"),
        added("x-forwarded-host", "b.test"),
    ] {
        let noticed = http2(&fields, "").map_or(true, |r| hosts(&r).iter().any(|h| h == "b.test"));
        assert!(noticed, "{fields:?}");
    }
    let mut fields = START.to_vec();
    fields[0].1 = "CONNECT";
    assert_eq!(http2(&fields, "").err(), Some(Unclear::Connect));
}

#[test]
fn http2_bodies_that_a_gateway_could_split_are_noticed() {
    let hidden = "0\r\n\r\nGET /admin HTTP/1.1\r\nHost: b.test\r\n\r\n";
    for extra in [
        None,
        Some(("content-length", "0")),
        Some(("transfer-encoding", "chunked")),
    ] {
        let mut fields = START.to_vec();
        fields.extend(extra);
        let reading = http2(&fields, hidden).unwrap();
        assert!(hosts(&reading).contains(&"b.test".to_owned()));
        assert!(paths(&reading).contains(&"/admin"));
        assert_eq!(reading.requests.len(), 2);
        assert!(!reading.is_clear);
    }
}

#[test]
fn http2_values_without_tls_can_look_like_a_line() {
    let plain = Target::from_url("http://a.test/").unwrap().0;
    let request = |value: &str| Http2Request {
        fields: vec![
            Field::new(":method", "GET"),
            Field::new(":scheme", "http"),
            Field::new(":authority", "a.test"),
            Field::new(":path", "/"),
            Field::new("x", value),
        ],
        ..Http2Request::default()
    };
    let old = request("GET /admin");
    let reading = read_http2(&old, &plain, None).unwrap();
    assert_eq!(paths(&reading), ["/", "/admin"]);
    assert!(!reading.is_clear);
    let new = request("GET http://b.test/ HTTP/1.1");
    assert!(read_http2(&new, &plain, None).is_err());
    assert!(
        read_http2(&request("text/html"), &plain, None)
            .unwrap()
            .is_clear
    );
    for request in [old, new] {
        let reading = read_http2(&request, &connection(), None).unwrap();
        assert_eq!((hosts(&reading).len(), paths(&reading)), (2, vec!["/"]));
    }
}

#[test]
fn http2_trailers_count_as_headers() {
    let mut request = Http2Request {
        fields: START.map(|(name, value)| Field::new(name, value)).to_vec(),
        ..Http2Request::default()
    };
    request.trailers = vec![Field::new("host", "b.test")];
    let reading = read_http2(&request, &connection(), None).unwrap();
    assert!(hosts(&reading).contains(&"b.test".to_owned()));
}

/// Python's `http.server` leaves a body that its handler does not want on the connection and reads it
/// as the next request. It takes any number as a version and any word as a path.
#[test]
fn a_clear_message_hides_no_tolerant_request() {
    for body in [
        "GET admin HTTP/1.10\r\n\r\n",
        "POST admin HTTP/01.1\r\nHost: a.test\r\n\r\n",
        "POST ?admin HTTP/1.01\r\n\r\n",
        "x\r\nGET admin HTTP/1.10\r\n\r\n",
        "GET admin\r\n",
        "GET admin",
        "GET  HTTP/1.1\r\n",
        "GET\x1cadmin\t",
        "\r\nGET \"/admin\"\r\n",
    ] {
        let length = body.len();
        for message in [
            format!("POST / HTTP/1.1\r\nHost: a.test\r\nContent-Length: {length}\r\n\r\n{body}"),
            format!(
                "POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n{length:x}\r\n{body}\r\n0\r\n\r\n"
            ),
        ] {
            assert!(read(&message).is_err(), "{message:?}");
        }
    }
    let versioned = "x\r\nGET /admin HTTP/1.10\r\n\r\n";
    let length = versioned.len();
    let message = format!("POST / HTTP/1.1\r\nContent-Length: {length}\r\n\r\n{versioned}");
    let reading = read(message).unwrap();
    assert_eq!(paths(&reading), ["/", "/admin"]);
    assert_eq!(reading.requests.len(), 2);
}

/// The start of a request line at the end of a body would continue with the next message.
#[test]
fn a_body_that_could_join_the_next_request_ends_the_connection() {
    let is_clear = |body: &str| {
        let length = body.len();
        let message = format!("POST / HTTP/1.1\r\nContent-Length: {length}\r\n\r\n{body}");
        read(message).unwrap().is_clear
    };
    for body in ["POST admin ", "POST ", "PUT\tadmin", "\r\nPOST admin "] {
        assert!(!is_clear(body), "{body:?}");
    }
    for body in ["a=b&c=d", "{\"a\": 1}", "<a b='c'>", "a b\r\n", "a b\nc d"] {
        assert!(is_clear(body), "{body:?}");
    }
}

/// `aiohttp` and Node accept a request without a version and with any method.
#[test]
fn hidden_requests_without_a_version_count() {
    for hidden in [
        "PUT /x\r\n\r\n",
        "PUT http://a.test/x\r\n\r\n",
        "SOURCE /x ICE/1.0\r\n\r\n",
        "DESCRIBE /x RTSP/1.0\r\n\r\n",
        "OPTIONS *\r\n\r\n",
    ] {
        let reading = read(format!("GET / HTTP/1.1\r\nHost: a.test\r\n\r\n{hidden}")).unwrap();
        assert_eq!(reading.requests.len(), 2, "{hidden:?}");
    }
    let prose = read("POST / HTTP/1.1\r\nX: y\r\n\r\nsee /x\r\n").unwrap();
    assert_eq!(prose.requests.len(), 1);
}

/// Python splits a request line at characters that no specification calls a space.
#[test]
fn an_unclear_target_between_odd_spaces_is_refused() {
    for line in [
        &b"GET\x85@b.test/\x85HTTP/1.1"[..],
        b"GET\xa0b.test/x\xa0HTTP/1.1 ",
        b"GET\x1c\"/x\"\x1cHTTP/1.10",
        b"GET\x85@b.test/",
    ] {
        let message = [line, b"\r\nHost: a.test\r\n\r\n"].concat();
        assert!(read(&message).is_err(), "{}", message.escape_ascii());
    }
    assert!(read("GET /voil\u{e0}.html HTTP/1.1\r\nHost: a.test\r\n\r\n").is_ok());
    assert!(read(b"\x16\x03\x01\0raw").is_ok());
}

/// `gunicorn` takes the path from these when they come from a trusted proxy.
#[test]
fn headers_that_set_the_path_in_gunicorn_are_noticed() {
    for line in [
        "PATH_INFO: /admin",
        "Path-Info: /admin",
        "SCRIPT_NAME: /admin",
        "X-Script-Name: /admin",
    ] {
        let message = format!("GET / HTTP/1.1\r\nHost: a.test\r\n{line}\r\n\r\n");
        assert!(notices_path(message.as_bytes(), "/admin"), "{line}");
    }
}

/// Every line continues the one before and is a header itself, so each was read with all others.
#[test]
fn continued_headers_are_read_quickly() {
    let line = format!(" Forwarded: {}\r\n", "=;".repeat(2000));
    let group = format!("X: y\r\n{}", line.repeat(60));
    let message = format!("GET / HTTP/1.1\r\n{}\r\n", group.repeat(60));
    let started = std::time::Instant::now();
    assert_eq!(read(message).err(), Some(Unclear::TooMany));
    let elapsed = started.elapsed();
    assert!(elapsed < std::time::Duration::from_secs(20), "{elapsed:?}");
}

/// The length byte before a field can end a line, and the one between a name and its value can be a
/// space, for a server that reads HTTP/2 frames as text.
#[test]
fn http2_names_without_tls_can_look_like_a_line() {
    let plain = Target::from_url("http://a.test/").unwrap().0;
    for (name, value) in [("GET /admin", "0123456789a"), ("x-abcdeGET", "/admin/abcd")] {
        let mut fields = START.map(|(name, value)| Field::new(name, value)).to_vec();
        fields[1] = Field::new(":scheme", "http");
        fields.push(Field::new(name, value));
        let request = Http2Request {
            fields,
            ..Http2Request::default()
        };
        let reading = read_http2(&request, &plain, None).unwrap();
        let paths = paths(&reading);
        assert!(
            paths.contains(&"/admin") || paths.contains(&"/admin/abcd"),
            "{name}"
        );
        assert!(!reading.is_clear);
    }
}

// -----------------------------------------------------------------------------
// Comparison with other parsers
// -----------------------------------------------------------------------------

/// A request with the oddities that parsers disagree on.
fn odd_request() -> impl Strategy<Value = String> {
    let space = || prop::sample::select(vec![" ", "  ", "\t", " \t", "\x0b", "\x0c", "\0"]);
    let end = || prop::sample::select(vec!["\r\n", "\r\n", "\r\n", "\n", "\r", "\r\r\n", "\n\n"]);
    let target = prop::sample::select(vec![
        "/",
        "/x",
        "//b.test/x",
        "http://b.test/x",
        "https://c.test",
        "*",
        "/a b",
        "/a\u{85}b",
        "/%2e%2e/x",
        "/x?y=http://b.test/",
        "b.test:80",
        "@b.test/",
        "",
    ]);
    let name = prop::sample::select(vec![
        "Host",
        "host",
        "Host ",
        " Host",
        "\tHost",
        "HOST\t",
        "X-A",
        "Content-Length",
        "Transfer-Encoding",
        "X-Forwarded-Host",
        "Content_Length",
        "",
    ]);
    let value = prop::sample::select(vec![
        "a.test",
        "b.test",
        " b.test ",
        "c.test:443",
        "5",
        "0",
        "chunked",
        "",
        "a.test,b.test",
        "\r\n b.test",
        "\n c.test",
        "x\0y",
    ]);
    let field = (
        name,
        prop::sample::select(vec![":", ": ", ":\t", " :", ""]),
        value,
        end(),
    )
        .prop_map(|(name, colon, value, end)| format!("{name}{colon}{value}{end}"));
    let start = (
        prop::sample::select(vec!["", "", "", "\r\n", "\n", " "]),
        prop::sample::select(vec!["GET", "POST", "get", "X-Y", "G\0T"]),
        space(),
        target,
        space(),
        prop::sample::select(vec![
            "HTTP/1.1", "HTTP/1.1", "HTTP/1.0", "http/1.1", "HTTP/1.2", "",
        ]),
        end(),
    )
        .prop_map(|(blank, method, a, target, b, version, end)| {
            format!("{blank}{method}{a}{target}{b}{version}{end}")
        });
    let one = (start, prop::collection::vec(field, 0..5), end())
        .prop_map(|(start, fields, end)| format!("{start}{}{end}", fields.concat()));
    prop::collection::vec(one, 1..4).prop_map(|parts| parts.concat())
}

/// Asserts that a host and target found by another parser are part of our reading.
fn assert_covers(message: &str, target: &str, hosts_found: &[String]) {
    let Ok(reading) = read(message) else {
        return;
    };
    if target.starts_with('/') {
        assert!(
            paths(&reading).contains(&target),
            "missed {target:?} in {message:?}"
        );
    }
    let known = hosts(&reading);
    let from_target = Target::from_url(target).map(|(target, _)| target.host.to_string());
    for host in hosts_found.iter().cloned().chain(from_target) {
        let Ok(host) = Host::parse(host.trim()) else {
            continue;
        };
        assert!(
            known.contains(&host.to_string()),
            "missed {host} in {message:?}"
        );
    }
}

fn latin1(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// What a strict or tolerant setting of `httparse`, the parser of hyper, finds at every line.
fn check_with_httparse(message: &str) {
    let mut tolerant = httparse::ParserConfig::default();
    tolerant
        .allow_multiple_spaces_in_request_line_delimiters(true)
        .allow_space_before_first_header_name(true)
        .ignore_invalid_headers_in_requests(true);
    for config in [httparse::ParserConfig::default(), tolerant] {
        let starts = (0..message.len()).filter(|&at| message.is_char_boundary(at));
        for start in starts.filter(|&at| at == 0 || message[..at].ends_with('\n')) {
            let mut space = [httparse::EMPTY_HEADER; 32];
            let mut request = httparse::Request::new(&mut space);
            let result = config.parse_request(&mut request, &message.as_bytes()[start..]);
            let (Ok(_), Some(target)) = (result, request.path) else {
                continue;
            };
            let named = |header: &&httparse::Header<'_>| header.name.eq_ignore_ascii_case("host");
            let hosts: Vec<String> = request
                .headers
                .iter()
                .filter(named)
                .map(|header| latin1(header.value))
                .collect();
            assert_covers(message, target, &hosts);
        }
    }
}

/// A second opinion in the style of Python's `http.server`: any space splits the request line, a
/// lone LF ends a line, and names are trimmed.
fn check_with_tolerant_reader(message: &str) {
    let mut rest = message.trim_start_matches(['\r', '\n']);
    while let Some((line, after)) = rest.split_once('\n') {
        let words: Vec<&str> = line
            .split(|c: char| c.is_whitespace() || ('\x1c'..='\x1f').contains(&c))
            .filter(|word| !word.is_empty())
            .collect();
        rest = after;
        let target = match words.as_slice() {
            [_, target] => *target,
            [_, target, version] if version.starts_with("HTTP/") => *target,
            _ => return,
        };
        let mut hosts = Vec::new();
        while let Some((line, after)) = rest.split_once('\n') {
            rest = after;
            if line.trim().is_empty() {
                break;
            }
            if let Some((name, value)) = line.split_once(':')
                && name.trim().eq_ignore_ascii_case("host")
            {
                hosts.push(value.trim().to_owned());
            }
        }
        assert_covers(message, target, &hosts);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4000))]

    #[test]
    fn no_other_parser_finds_a_host_or_path_that_was_missed(message in odd_request()) {
        check_with_httparse(&message);
        check_with_tolerant_reader(&message);
    }

    #[test]
    fn reading_never_panics(message in prop::collection::vec(any::<u8>(), 0..300)) {
        let _ = read(&message);
    }

    #[test]
    fn reading_text_never_panics(message in "[GET/ :HTP1.0aost\r\n\t@,;]{0,200}") {
        let _ = read(&message);
    }

    /// A chunked body cut at any points hides nothing.
    #[test]
    fn chunk_borders_hide_nothing(cuts in prop::collection::vec(1..12usize, 1..20), end in "\r?\n") {
        let hidden = "GET /admin HTTP/1.1\r\nHost: b.test\r\n\r\n";
        let mut body = String::new();
        let mut rest = hidden;
        for cut in cuts {
            let (part, after) = rest.split_at(cut.min(rest.len()));
            if !part.is_empty() {
                write!(body, "{:x}{end}{part}{end}", part.len()).unwrap();
            }
            rest = after;
        }
        if !rest.is_empty() {
            write!(body, "{:x}{end}{rest}{end}", rest.len()).unwrap();
        }
        write!(body, "0{end}{end}").unwrap();
        for lines in ["Transfer-Encoding: chunked", "Transfer-Encoding: chunked\r\nContent-Length: 4"] {
            let message = format!("POST / HTTP/1.1\r\nHost: a.test\r\n{lines}\r\n\r\n{body}");
            prop_assert!(notices_host(message.as_bytes(), "b.test"), "{:?}", message);
            prop_assert!(notices_path(message.as_bytes(), "/admin"), "{:?}", message);
        }
    }
}
