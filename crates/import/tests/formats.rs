//! Files of each format, and files that try something.

use std::fmt::Write as _;

use data_encoding::BASE64;
use proptest::prelude::*;
use rawbyte_import::{End, Entry, Format, Line, read, work};
use serde_json::{Value, json};

fn import(file: &[u8]) -> Result<(Vec<Entry>, End), String> {
    let mut entries = Vec::new();
    let end = read(file, None, &mut |entry| {
        entries.push(entry);
        Ok(())
    });
    end.map(|end| (entries, end))
        .map_err(|error| error.to_string())
}

fn text(bytes: &[u8]) -> &str {
    str::from_utf8(bytes).unwrap_or("not UTF-8")
}

fn has_left_out(end: &End, what: &str) -> bool {
    end.left_out.iter().any(|left| left.what == what)
}

#[test]
fn a_har_file_becomes_messages() {
    let file = json!({ "log": {
        "version": "1.2", "creator": { "name": "x" },
        "entries": [{
            "startedDateTime": "2026-01-02T03:04:05.678+01:00", "time": 12.7,
            "request": {
                "method": "POST", "url": "https://app.example:8443/a?b=%2F#c",
                "httpVersion": "HTTP/2",
                "headers": [
                    { "name": ":method", "value": "POST" },
                    { "name": "X-One", "value": "1" },
                    { "name": "Content-Length", "value": "99" },
                ],
                "postData": { "mimeType": "text/plain", "text": "user" },
            },
            "response": {
                "status": 200, "statusText": "OK",
                "headers": [{ "name": "Content-Encoding", "value": "gzip" }],
                "content": { "text": BASE64.encode(b"\xFF\0a"), "encoding": "base64" },
            },
            "_custom": "keep me",
        }],
    }});
    let (entries, end) = import(file.to_string().as_bytes()).unwrap();
    assert_eq!(end.format, Format::Har);
    let [entry] = entries.as_slice() else {
        panic!("{entries:?}")
    };
    assert_eq!(
        text(&entry.request),
        "POST /a?b=%2F HTTP/1.1\r\nHost: app.example:8443\r\nX-One: 1\r\nContent-Length: 4\r\n\r\nuser"
    );
    let response = &entry.response.as_ref().unwrap().0;
    assert_eq!(
        response.as_slice(),
        b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\n\xFF\0a"
    );
    assert_eq!(entry.host.as_deref(), Some("app.example"));
    assert_eq!((entry.port, entry.duration_ms), (Some(8443), Some(12)));
    assert_eq!(entry.started_ms, Some(1_767_319_445_678));
    let notes = entry.notes.join("\n");
    for kept in ["HTTP/2", "Content-Encoding: gzip", "_custom: keep me"] {
        assert!(notes.contains(kept), "{kept} is missing in {notes}");
    }
    assert!(has_left_out(&end, "_custom") && has_left_out(&end, "log.creator"));
}

#[test]
fn a_header_of_a_file_cannot_smuggle_a_second_request() {
    let entry = |url: &str, name: &str, value: &str| {
        json!({ "request": {
            "method": "GET", "url": url, "headers": [{ "name": name, "value": value }],
        }})
    };
    let smuggled = "x\r\n\r\nGET /admin HTTP/1.1\r\nHost: b";
    let file = json!({ "log": { "entries": [
        entry("https://a.example/", "X", smuggled),
        entry("https://a.example/", smuggled, "x"),
        entry("https://a.example/ HTTP/1.1\r\nX: y", "X", "x"),
        entry("file:///etc/passwd", "X", "x"),
        entry("https://a.example/good", "X", "x"),
    ]}});
    let (entries, end) = import(file.to_string().as_bytes()).unwrap();
    assert_eq!(entries.len(), 1);
    assert!(text(&entries[0].request).starts_with("GET /good "));
    let left = end.left_out.iter().find(|left| left.what == "entry");
    assert_eq!(left.unwrap().count, 4);
}

fn burp(declarations: &str, comment: &str) -> String {
    format!(
        r#"<?xml version="1.0"?>
<!DOCTYPE items [
<!ELEMENT items (item*)>
<!ATTLIST items burpVersion CDATA "">
{declarations}]>
<items burpVersion="2026.1" exportTime="x">
  <item>
    <time>Fri Jan 02 03:04:05 CET 2026</time>
    <url><![CDATA[https://app.example/a]]></url>
    <host ip="192.0.2.7">app.example</host>
    <port>443</port>
    <protocol>https</protocol>
    <request base64="true"><![CDATA[{}]]></request>
    <status>200</status>
    <response base64="true"><![CDATA[{}]]></response>
    <comment>{comment}</comment>
  </item>
</items>"#,
        BASE64.encode(b"GET /a HTTP/1.1\r\nHost: app.example\r\n\r\n"),
        BASE64.encode(b"HTTP/1.1 200 OK\r\n\r\n\xFF"),
    )
}

#[test]
fn burp_items_keep_their_exact_bytes() {
    let (entries, end) = import(burp("", "a &lt;b&gt; &#65;").as_bytes()).unwrap();
    assert_eq!(end.format, Format::BurpXml);
    let entry = &entries[0];
    assert_eq!(
        entry.request,
        b"GET /a HTTP/1.1\r\nHost: app.example\r\n\r\n"
    );
    let response = entry.response.as_ref().unwrap();
    assert_eq!(response.0, b"HTTP/1.1 200 OK\r\n\r\n\xFF");
    assert_eq!(entry.scheme.as_deref(), Some("https"));
    assert_eq!(entry.port, Some(443));
    let notes = entry.notes.join("\n");
    for kept in ["ip: 192.0.2.7", "comment: a <b> A", "time: Fri Jan 02"] {
        assert!(notes.contains(kept), "{notes}");
    }
}

#[test]
fn entities_are_refused() {
    let bomb = r#"<!ENTITY a "aaaaaaaaaa"><!ENTITY b "&a;&a;&a;&a;">"#;
    for (declarations, comment) in [
        (bomb, "&b;"),
        (r#"<!ENTITY x SYSTEM "file:///etc/passwd">"#, "&x;"),
        (r#"<!ENTITY % x SYSTEM "http://192.0.2.1/x"> %x;"#, "x"),
        (bomb, "unused"),
        ("", "&unknown;"),
        ("", "&#0;"),
    ] {
        let refused = import(burp(declarations, comment).as_bytes()).unwrap_err();
        assert!(refused.contains("entity"), "{refused}");
    }
    let outside = r#"<!DOCTYPE items SYSTEM "http://192.0.2.1/x.dtd"><items></items>"#;
    assert!(import(outside.as_bytes()).unwrap_err().contains("entity"));
    for broken in ["<items><item>", "<other></other>", "<items></item>"] {
        import(broken.as_bytes()).unwrap_err();
    }
}

fn collection(items: &Value) -> String {
    json!({
        "info": { "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json" },
        "variable": [
            { "key": "base", "value": "https://api.example/v1" },
            { "key": "loop", "value": "{{loop}}{{loop}}" },
        ],
        "item": items,
    })
    .to_string()
}

#[test]
fn a_postman_collection_never_runs_or_reads_anything() {
    let file = collection(&json!([{
        "name": "Folder",
        "item": [{
            "name": "Upload",
            "event": [{ "listen": "prerequest", "script": { "exec": ["steal()", "more()"] } }],
            "request": {
                "method": "POST",
                "url": { "raw": "{{base}}/up?t={{token}}" },
                "header": [
                    { "key": "A", "value": "1" }, { "key": "B", "value": "2", "disabled": true },
                ],
                "auth": { "type": "bearer" },
                "body": { "mode": "formdata", "formdata": [{ "key": "f", "src": "/etc/passwd" }] },
            },
        }],
    }]));
    let (entries, end) = import(file.as_bytes()).unwrap();
    assert_eq!(end.format, Format::Postman);
    let entry = &entries[0];
    assert_eq!(
        text(&entry.request),
        "POST /v1/up?t={{token}} HTTP/1.1\r\nHost: api.example\r\nA: 1\r\n\r\n"
    );
    let notes = entry.notes.join("\n");
    for kept in [
        "Folder / Upload",
        "steal()\nmore()",
        "never runs",
        "B: 2",
        "/etc/passwd",
        "bearer",
    ] {
        assert!(notes.contains(kept), "{kept} is missing in {notes}");
    }
    assert!(has_left_out(&end, "script of a request") && has_left_out(&end, "request.body"));
}

#[test]
fn variables_of_a_collection_cannot_grow_without_end() {
    let request = |url: String| json!([{ "name": "x", "request": url }]);
    let file = collection(&request("https://a.example/{{loop}}".into()));
    let (entries, _) = import(file.as_bytes()).unwrap();
    assert!(text(&entries[0].request).starts_with("GET /{{loop}}{{loop}} "));

    let long = json!({
        "info": { "schema": "/v2.1.0/" },
        "variable": [{ "key": "a", "value": "a".repeat(100_000) }],
        "item": [{ "request": format!("https://a.example/{}", "{{a}}".repeat(100_000)) }],
    });
    let (entries, end) = import(long.to_string().as_bytes()).unwrap();
    assert!(entries.is_empty() && has_left_out(&end, "request"));
}

#[test]
fn an_openapi_file_becomes_one_request_for_each_operation() {
    let yaml = "openapi: 3.1.0
info: { title: Shop }
servers: [{ url: 'https://{at}.example/v1', variables: { at: { default: api } } }]
paths:
  /orders/{id}:
    parameters: [{ name: id, in: path }]
    get:
      operationId: readOrder
      parameters:
        - { $ref: '#/components/parameters/page' }
        - { $ref: 'http://192.0.2.1/evil.json' }
        - { name: X-Tenant, in: header, example: 7 }
      responses: { '200': { description: ok } }
    post:
      requestBody: { content: { application/json: { example: { a: 1 } } } }
components:
  parameters:
    page: { name: page, in: query, schema: { default: 2 } }
";
    let (entries, end) = import(yaml.as_bytes()).unwrap();
    assert_eq!(end.format, Format::OpenApi);
    let requests: Vec<&str> = entries.iter().map(|entry| text(&entry.request)).collect();
    assert_eq!(
        requests,
        [
            "GET /v1/orders/{id}?page=2 HTTP/1.1\r\nHost: api.example\r\nX-Tenant: 7\r\n\r\n",
            "POST /v1/orders/{id} HTTP/1.1\r\nHost: api.example\r\n\
             Content-Type: application/json\r\nContent-Length: 7\r\n\r\n{\"a\":1}",
        ]
    );
    assert!(entries[0].notes.contains(&"readOrder".to_owned()));
    assert!(has_left_out(&end, "$ref") && has_left_out(&end, "components"));
}

#[test]
fn a_yaml_bomb_is_refused() {
    let mut yaml = "openapi: 3.0.0\na0: &a0 [x, x, x, x, x, x, x, x, x, x]\n".to_owned();
    for level in 1..12 {
        let before = format!("*a{}", level - 1);
        let list = vec![before; 10].join(", ");
        writeln!(yaml, "a{level}: &a{level} [{list}]").unwrap();
    }
    let refused = import(yaml.as_bytes()).unwrap_err();
    assert!(refused.contains("too large"), "{refused}");
}

#[test]
fn a_raw_request_keeps_its_bytes() {
    let exact = b"POST /a HTTP/1.1\r\nhost: app.example:81\r\n\r\n\xFF\0\n\n";
    let (entries, end) = import(exact).unwrap();
    assert_eq!(end.format, Format::Raw);
    assert_eq!(entries[0].request, exact);
    assert_eq!(entries[0].host.as_deref(), Some("app.example"));
    assert_eq!((entries[0].port, &entries[0].scheme), (Some(81), &None));
    let (entries, _) = import(b"GET / HTTP/1.1\nHost: a\n\nbody\n").unwrap();
    assert_eq!(
        entries[0].request,
        b"GET / HTTP/1.1\r\nHost: a\r\n\r\nbody\n"
    );
    assert_eq!(entries[0].notes.len(), 1);
}

#[test]
fn the_worker_writes_lines_that_the_engine_reads() {
    let lines = |format: &str, file: &[u8]| {
        let mut output = Vec::new();
        work(format, file, &mut output).map(|()| {
            output
                .strip_suffix(b"\n")
                .unwrap()
                .split(|byte| *byte == b'\n')
                .map(|line| serde_json::from_slice::<Line>(line).unwrap())
                .collect::<Vec<_>>()
        })
    };
    let request = b"GET / HTTP/1.1\r\nHost: a\r\n\r\n";
    for format in ["auto", "raw"] {
        let lines = lines(format, request).unwrap();
        assert!(
            matches!(&lines[..], [Line::Entry(entry), Line::End(_)] if entry.request == request)
        );
    }
    assert!(matches!(
        &lines("auto", b"\0\x01").unwrap()[..],
        [Line::Failed(_)]
    ));
    assert!(matches!(
        &lines("har", request).unwrap()[..],
        [Line::Failed(_)]
    ));
    lines("other", request).unwrap_err();
}

proptest! {
    #[test]
    fn no_file_makes_a_parser_panic(
        start in prop_oneof![
            Just(""), Just("<items><item>"), Just("{\"log\":{\"entries\":["),
            Just("openapi: 3\n"), Just("GET / HTTP/1.1\r\n"), Just("{\"item\":[{\"request\":"),
        ],
        rest in proptest::collection::vec(any::<u8>(), 0..200),
        text in "[<>&;/a-z{}\\[\\]\",:%#0-9 \r\n]{0,200}",
    ) {
        for (format, _) in Format::ALL {
            for rest in [&rest[..], text.as_bytes()] {
                let file = [start.as_bytes(), rest].concat();
                let _ = read(&file, Some(format), &mut |_| Ok(()));
            }
        }
    }
}
