//! What a draft becomes, without sending it.

use proptest::prelude::*;
use rawbyte_client::Message;
use rawbyte_core::Timestamp;

use super::{
    draft::{Destination, Draft, DraftScheme, HttpVersion},
    message::{FixName, MarkKind, VariableState, build, wire},
    parts::{ChangedPart, changes},
};

fn draft(message: &[u8], protocol: HttpVersion) -> Draft {
    let target = Destination {
        scheme: DraftScheme::Https,
        host: "A.test".to_owned(),
        port: 8443,
    };
    Draft {
        message: message.into(),
        protocol,
        target,
        ..Draft::blank()
    }
}

/// The final text and the corrections that were made.
fn built(draft: &Draft) -> (String, Vec<FixName>) {
    let built = build(draft, Timestamp::from_millis(1_000)).unwrap();
    let message = built.message.unwrap();
    for mark in &message.marks {
        assert!(mark.offset.saturating_add(mark.length) <= message.bytes.len());
    }
    let fixes = built.fixes.iter().map(|fix| fix.id).collect();
    (String::from_utf8_lossy(&message.bytes).into_owned(), fixes)
}

#[test]
fn corrections_come_in_their_order() {
    use FixName::{ContentLength, HeadEnd, Host, LineEnds};
    let cases: [(&str, &str, &[FixName]); 8] = [
        (
            "GET / HTTP/1.1\r\nHost: b.test\r\n\r\n",
            "GET / HTTP/1.1\r\nHost: b.test\r\n\r\n",
            &[],
        ),
        (
            "GET / HTTP/1.1",
            "GET / HTTP/1.1\r\nHost: a.test:8443\r\n\r\n",
            &[HeadEnd, Host],
        ),
        (
            "POST / HTTP/1.1\nHost: x\n\na\nb",
            "POST / HTTP/1.1\r\nHost: x\r\nContent-Length: 3\r\n\r\na\nb",
            &[LineEnds, ContentLength],
        ),
        (
            "POST / HTTP/1.1\r\nHost: x\r\ncontent-length:  99\r\n\r\nab",
            "POST / HTTP/1.1\r\nHost: x\r\ncontent-length: 2\r\n\r\nab",
            &[ContentLength],
        ),
        // Two lengths, or chunks, are a test. Nothing is corrected.
        (
            "POST / HTTP/1.1\r\nHost: x\r\nContent-Length: 1\r\nContent-Length: 9\r\n\r\nab",
            "POST / HTTP/1.1\r\nHost: x\r\nContent-Length: 1\r\nContent-Length: 9\r\n\r\nab",
            &[],
        ),
        (
            "POST / HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
            "POST / HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
            &[],
        ),
        (
            "GET /{{time.unix}}/\\{{x}} HTTP/1.1\r\nHost: x\r\n\r\n",
            "GET /1/{{x}} HTTP/1.1\r\nHost: x\r\n\r\n",
            &[],
        ),
        (
            "GET /{{no ?? \"d\\n\"}} HTTP/1.1\r\nHost: x\r\n\r\n",
            "GET /d\r\n HTTP/1.1\r\nHost: x\r\n\r\n",
            &[LineEnds],
        ),
    ];
    for (typed, expected, fixes) in cases {
        let (text, found) = built(&draft(typed.as_bytes(), HttpVersion::Http1));
        assert_eq!(text, expected);
        assert_eq!(found, fixes, "{typed}");
    }
}

#[test]
fn every_correction_has_its_own_switch() {
    let typed = "POST / HTTP/1.1\nA: b";
    let all = draft(typed.as_bytes(), HttpVersion::Http1);
    let mut none = all.clone();
    none.fixes.line_ends = false;
    none.fixes.head_end = false;
    none.fixes.host = false;
    none.fixes.content_length = false;
    assert_eq!(built(&none).0, typed);
    let mut raw = all.clone();
    raw.is_raw = true;
    assert_eq!(built(&raw).0, typed);
    let mut only = none.clone();
    only.fixes.host = true;
    let expected = "POST / HTTP/1.1\nHost: a.test:8443\r\nA: b";
    assert_eq!(built(&only).0, expected);
}

#[test]
fn a_mark_names_exactly_what_was_not_typed() {
    let typed = "GET /{{time.unix}}?{{time.unix}} HTTP/1.1\nHost: x\n\n";
    let built = build(
        &draft(typed.as_bytes(), HttpVersion::Http1),
        Timestamp::from_millis(12_000),
    )
    .unwrap();
    let message = built.message.unwrap();
    let marked: Vec<_> = message
        .marks
        .iter()
        .map(|mark| {
            let bytes = &message.bytes[mark.offset..mark.offset + mark.length];
            (mark.kind, std::str::from_utf8(bytes).unwrap())
        })
        .collect();
    let (value, fix) = (MarkKind::Value, MarkKind::Fix);
    assert_eq!(
        marked,
        [
            (value, "12"),
            (value, "12"),
            (fix, "\r\n"),
            (fix, "\r\n"),
            (fix, "\r\n")
        ]
    );
}

#[test]
fn a_variable_without_a_value_leaves_no_message() {
    for (typed, state) in [
        ("GET /{{nobody}} HTTP/1.1", VariableState::Missing),
        ("GET /{{nobody HTTP/1.1", VariableState::Broken),
        (
            "GET /{{time.unix | nothing}} HTTP/1.1",
            VariableState::Broken,
        ),
    ] {
        let draft = draft(typed.as_bytes(), HttpVersion::Http1);
        let built = build(&draft, Timestamp::now()).unwrap();
        assert!(built.message.is_none(), "{typed}");
        assert_eq!(built.variables[0].state, state, "{typed}");
    }
}

#[test]
fn an_http2_request_has_a_line_for_each_field() {
    let typed = b":method: GET\n:path: /a:b\nx: 1\r\n\r\nbody";
    let (text, _) = built(&draft(typed, HttpVersion::Http2));
    let Message::Http2(request) = wire(text.into_bytes(), HttpVersion::Http2).unwrap() else {
        panic!("another protocol");
    };
    let fields: Vec<_> = request
        .fields
        .iter()
        .map(|field| {
            let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
            (text(&field.name), text(&field.value))
        })
        .collect();
    let expected = [
        (":authority", "a.test:8443"),
        (":method", "GET"),
        (":path", "/a:b"),
        ("x", "1"),
        ("content-length", "4"),
    ];
    let expected = expected.map(|(name, value)| (name.to_owned(), value.to_owned()));
    assert_eq!(fields, expected);
    assert_eq!(request.body.wire_bytes(), b"body");
    let error = wire(b"no colon\r\n\r\n".to_vec(), HttpVersion::Http2).unwrap_err();
    assert!(error.reason.contains("Line 1"));
}

#[test]
fn a_stored_http2_head_becomes_its_fields_again() {
    let head = b"GET /a HTTP/2\r\n:scheme: https\r\n:authority: a.test\r\ncookie: {{a}}\r\n\r\n";
    let target = draft(b"", HttpVersion::Http2).target;
    let back = Draft::from_stored(head, b"x", true, target);
    assert_eq!(
        String::from_utf8(back.message.decode().unwrap()).unwrap(),
        ":method: GET\r\n:path: /a\r\n:scheme: https\r\n:authority: a.test\r\n\
         cookie: \\{{a}}\r\n\r\nx"
    );
}

#[test]
fn a_difference_is_never_missed() {
    let old = draft(b"GET / HTTP/1.1\r\n\r\n", HttpVersion::Http1);
    assert!(changes(&old, Some(&old)).is_empty());
    assert_eq!(changes(&old, None)[0].part, ChangedPart::First);
    let odd = draft(b"GET / HTTP/1.1\r\nodd\r\n\r\n", HttpVersion::Http1);
    assert_eq!(changes(&odd, Some(&old))[0].part, ChangedPart::Body);
}

#[test]
fn a_damaged_or_hostile_draft_is_refused() {
    let good = draft(b"GET / HTTP/1.1\r\n\r\n", HttpVersion::Http1);
    let text = good.stored().unwrap();
    assert!(Draft::read(&text).is_ok());
    for bad in [
        "",
        "{}",
        &text.replace("\"most\":5", "\"most\":255"),
        &text.replace("A.test", &"a".repeat(2000)),
        &text.replacen('{', "{\"more\":1,", 1),
    ] {
        assert!(Draft::read(bad).is_err(), "{bad}");
    }
    let large = draft(&vec![b'a'; (1 << 20) + 1], HttpVersion::Http1);
    assert!(build(&large, Timestamp::now()).is_err());
}

#[test]
fn a_message_of_line_ends_is_corrected_in_one_pass() {
    let large = draft(&vec![b'\n'; 1 << 20], HttpVersion::Http1);
    let start = std::time::Instant::now();
    let _ = built(&large);
    let mut typed = b"GET / HTTP/1.1\n".to_vec();
    typed.extend(b"a:b\n".repeat(200_000));
    let _ = built(&draft(&typed, HttpVersion::Http1));
    assert!(start.elapsed() < std::time::Duration::from_secs(20));
}

proptest! {
    #[test]
    fn any_bytes_are_built_or_refused(bytes in proptest::collection::vec(any::<u8>(), 0..300)) {
        for protocol in [HttpVersion::Http1, HttpVersion::Http2] {
            let one = draft(&bytes, protocol);
            let _ = one.start();
            let _ = changes(&one, Some(&Draft::blank()));
            if let Some(message) = build(&one, Timestamp::now()).unwrap().message {
                for mark in &message.marks {
                    prop_assert!(mark.offset.saturating_add(mark.length) <= message.bytes.len());
                }
                let _ = wire(message.bytes, protocol);
            }
        }
    }

    #[test]
    fn captured_text_is_sent_as_it_was(text in "[a-z{}\\\\ \r\n:/.|\"]{0,60}") {
        let head = format!("GET / HTTP/1.1\r\nHost: a\r\nA: {text}");
        let target = Destination { scheme: DraftScheme::Http, host: "a".into(), port: 80 };
        let mut back = Draft::from_stored(head.as_bytes(), b"", false, target);
        back.fixes.line_ends = false;
        back.fixes.head_end = false;
        back.fixes.host = false;
        back.fixes.content_length = false;
        prop_assert_eq!(built(&back).0, head);
    }
}
