#![allow(
    clippy::arithmetic_side_effects,
    reason = "every number in these tests is small"
)]

use proptest::prelude::*;

use super::{Body, Framing, HeadEnd, MOST_LINES, Malformed, RequestHead, ResponseHead};

fn read(text: &str) -> Result<RequestHead, Malformed> {
    RequestHead::parse(text.as_bytes().to_vec())
}

fn framing(lines: &str) -> Result<Framing, Malformed> {
    read(&format!("POST / HTTP/1.1\r\n{lines}\r\n")).map(|head| head.framing)
}

#[test]
fn a_line_without_cr_never_ends_a_request() {
    for text in ["GET / HTTP/1.1\r\n\n", "GET / HTTP/1.1\nA: b\r\n\r\n"] {
        let mut end = HeadEnd::default();
        assert_eq!(end.find(text.as_bytes(), true), Err(Malformed::LineEnd));
    }
}

#[test]
fn the_number_of_header_lines_is_limited() {
    let head = |count| {
        read(&format!(
            "GET / HTTP/1.1\r\n{}\r\n",
            "A: b\r\n".repeat(count)
        ))
    };
    assert!(head(MOST_LINES).is_ok());
    assert_eq!(head(MOST_LINES + 1).err(), Some(Malformed::TooLarge));
}

#[test]
fn odd_but_clear_heads_keep_every_byte() {
    let text = "gEt http://a.test:81/x?y HTTP/1.1\r\nhOST:a.test:81\r\nX-A:  1 \r\nx-a:\t2\r\n\
                Proxy-Connection: keep-alive\r\nEmpty:\r\nPROXY-Authorization: Basic x\r\nX-a: 3\r\n\r\n";
    let head = read(text).unwrap();
    assert_eq!(head.raw(), text.as_bytes());
    assert_eq!(head.method(), b"gEt");
    let values: Vec<_> = head.values("x-a").collect();
    assert_eq!(values, [b"1", b"2", b"3"]);
    let sent = String::from_utf8(head.for_server("/x?y")).unwrap();
    assert_eq!(
        sent,
        "gEt /x?y HTTP/1.1\r\nhOST:a.test:81\r\nX-A:  1 \r\nx-a:\t2\r\nEmpty:\r\nX-a: 3\r\n\r\n"
    );
}

#[test]
fn heads_with_two_readings_are_refused() {
    for (text, reason) in [
        ("GET / HTTP/1.1\nHost: a\r\n\r\n", Malformed::LineEnd),
        ("GET / HTTP/1.1\r\nHost: a\n\r\n", Malformed::LineEnd),
        (
            "GET / HTTP/1.1\r\nA: b\rHost: c\r\n\r\n",
            Malformed::LineEnd,
        ),
        (
            "GET / HTTP/1.1\r\nA: b\r\n c\r\n\r\n",
            Malformed::HeaderLine,
        ),
        ("GET / HTTP/1.1\r\nA : b\r\n\r\n", Malformed::HeaderLine),
        ("GET / HTTP/1.1\r\nA\r\n\r\n", Malformed::HeaderLine),
        ("GET / HTTP/1.1\r\n: b\r\n\r\n", Malformed::HeaderLine),
        ("GET / HTTP/1.1\r\nA: \0\r\n\r\n", Malformed::HeaderLine),
        ("GET  / HTTP/1.1\r\n\r\n", Malformed::RequestLine),
        ("GET / x HTTP/1.1\r\n\r\n", Malformed::RequestLine),
        ("GET /\r\n\r\n", Malformed::RequestLine),
        ("GET / HTTP/2.0\r\n\r\n", Malformed::RequestLine),
        ("GET / HTTP/1.1 \r\n\r\n", Malformed::RequestLine),
        ("GET /\u{e9} HTTP/1.1\r\n\r\n", Malformed::RequestLine),
        ("G(T / HTTP/1.1\r\n\r\n", Malformed::RequestLine),
    ] {
        assert_eq!(read(text).err(), Some(reason), "{text:?}");
    }
}

#[test]
fn unclear_lengths_are_refused() {
    assert_eq!(framing(""), Ok(Framing::Length(0)));
    assert_eq!(framing("content-LENGTH: 12\r\n"), Ok(Framing::Length(12)));
    assert_eq!(
        framing("Transfer-Encoding: Chunked\r\n"),
        Ok(Framing::Chunked)
    );
    for lines in [
        "Content-Length: 1\r\nContent-Length: 1\r\n",
        "Content-Length: 1\r\nTransfer-Encoding: chunked\r\n",
        "Content_Length: 1\r\nTransfer-Encoding: chunked\r\n",
        "Transfer-Encoding: chunked\r\nTransfer-Encoding: chunked\r\n",
        "Transfer-Encoding: gzip, chunked\r\n",
        "Transfer-Encoding: identity\r\n",
        "Transfer-Encoding: \"chunked\"\r\n",
        "Content-Length: +1\r\n",
        "Content-Length: 1, 1\r\n",
        "Content-Length: 0x1\r\n",
        "Content-Length:\r\n",
        "Content-Length: 99999999999999999999\r\n",
    ] {
        assert_eq!(framing(lines), Err(Malformed::Length), "{lines:?}");
    }
    let old = read("POST / HTTP/1.0\r\nTransfer-Encoding: chunked\r\n\r\n");
    assert_eq!(old.err(), Some(Malformed::Length));
}

#[test]
fn a_chunked_body_ends_at_one_byte() {
    let body = b"5;a=b\r\nhello\r\n0\r\nT: x\r\n\r\n";
    let mut reader = Body::new(Framing::Chunked);
    let more = [&body[..], b"GET"].concat();
    assert_eq!(reader.feed(&more), Ok(body.len()));
    assert!(reader.is_done());
    for damaged in [
        "5\nhello\r\n",
        " 5\r\n",
        "5 \r\n",
        "0x5\r\n",
        "\r\n",
        "-1\r\n",
        "1111111111111111\r\n",
        "5\r\nhelloX",
        "5\r\nhello\n",
        "1;a\rb\r\n",
        "0\r\nA: b\n",
        "0\r\n\n",
        "0\r\nA\rB\r\n",
    ] {
        let mut reader = Body::new(Framing::Chunked);
        assert_eq!(
            reader.feed(damaged.as_bytes()),
            Err(Malformed::Chunk),
            "{damaged:?}"
        );
    }
    assert!(Body::new(Framing::Chunked).feed(&[b'1'; 5000]).is_err());
    let mut endless = Body::new(Framing::Chunked);
    endless.feed(b"0\r\n").unwrap();
    assert!(endless.feed(&b"A: b\r\n".repeat(20_000)).is_err());
}

#[test]
fn responses_say_whether_their_end_is_certain() {
    let read = |text: &str, is_head| {
        let head = ResponseHead::parse(text.as_bytes().to_vec(), is_head);
        (head.framing, head.keeps_open())
    };
    for (text, is_head, expected) in [
        (
            "HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\n",
            false,
            (Framing::Length(3), true),
        ),
        (
            "HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\n",
            true,
            (Framing::Length(0), true),
        ),
        (
            "HTTP/1.1 304 x\r\nContent-Length: 3\r\n\r\n",
            false,
            (Framing::Length(0), true),
        ),
        (
            "HTTP/1.1 200 OK\r\n\r\n",
            false,
            (Framing::UntilClose, false),
        ),
        (
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n",
            false,
            (Framing::Chunked, true),
        ),
        (
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Length: 3\r\n\r\n",
            false,
            (Framing::Chunked, false),
        ),
        (
            "HTTP/1.1 200 OK\r\nContent-Length: 3\r\nContent-Length: 4\r\n\r\n",
            false,
            (Framing::UntilClose, false),
        ),
        (
            "HTTP/1.1 200 OK\nContent-Length: 3\n\n",
            false,
            (Framing::Length(3), false),
        ),
        (
            "HTTP/1.0 200 OK\r\nContent-Length: 3\r\n\r\n",
            false,
            (Framing::Length(3), false),
        ),
        (
            "HTTP/1.1 200 OK\r\nConnection: x, Close\r\nContent-Length: 3\r\n\r\n",
            false,
            (Framing::Length(3), false),
        ),
    ] {
        assert_eq!(read(text, is_head), expected, "{text:?}");
    }
}

/// Text that is close to a request, so that random changes reach every rule.
fn nearly_a_request() -> impl Strategy<Value = Vec<u8>> {
    let part = prop::sample::select(vec![
        "GET / HTTP/1.1\r\n",
        "POST http://a.test/x HTTP/1.1\r\n",
        "Host: a.test\r\n",
        "Content-Length: 3\r\n",
        "Content-Length: 30\r\n",
        "content_length: 1\r\n",
        "Transfer-Encoding: chunked\r\n",
        "transfer-encoding:chunked\r\n",
        "X: y",
        "\r\n",
        "\n",
        "\r",
        " ",
        "\t",
        ":",
        "\0",
        "\u{e9}",
        "0\r\n\r\n",
        "3\r\nabc\r\n",
    ]);
    prop::collection::vec(part, 0..12).prop_map(|parts| parts.concat().into_bytes())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4000))]

    /// Whatever is accepted here, an independent parser reads the same way.
    #[test]
    fn accepted_requests_mean_the_same_to_another_parser(bytes in nearly_a_request()) {
        let mut end = HeadEnd::default();
        if let Ok(Some(length)) = end.find(&bytes, true)
            && let Ok(head) = RequestHead::parse(bytes[..length].to_vec())
        {
            let mut fields = [httparse::EMPTY_HEADER; 64];
            let mut other = httparse::Request::new(&mut fields);
            let parsed = other.parse(&bytes).unwrap();
            prop_assert_eq!(parsed, httparse::Status::Complete(length));
            prop_assert_eq!(other.path, Some(head.target()));
            prop_assert_eq!(other.method.map(str::as_bytes), Some(head.method()));
            let theirs: Vec<(&[u8], &[u8])> = other
                .headers
                .iter()
                .map(|field| (field.name.as_bytes(), field.value))
                .collect();
            let ours: Vec<(&[u8], &[u8])> = head.fields().collect();
            prop_assert_eq!(theirs, ours);
        }
    }

    /// The result does not depend on how the bytes are divided.
    #[test]
    fn division_does_not_matter(bytes in nearly_a_request(), cuts in prop::collection::vec(1_usize..9, 1..40)) {
        let whole = HeadEnd::default().find(&bytes, true);
        let mut finder = HeadEnd::default();
        let mut parts = Ok(None);
        let mut at = 0;
        for cut in cuts.iter().cycle().take(bytes.len() + 1) {
            at = (at + cut).min(bytes.len());
            parts = finder.find(&bytes[..at], true);
            if !matches!(parts, Ok(None)) || at == bytes.len() {
                break;
            }
        }
        prop_assert_eq!(whole, parts);

        let mut once = Body::new(Framing::Chunked);
        let whole = once.feed(&bytes);
        let mut body = Body::new(Framing::Chunked);
        let mut used = 0;
        let mut result = Ok(());
        for byte in &bytes {
            match body.feed(std::slice::from_ref(byte)) {
                Ok(count) => used += count,
                Err(error) => {
                    result = Err(error);
                    break;
                }
            }
        }
        match whole {
            Ok(count) => {
                prop_assert_eq!(result, Ok(()));
                prop_assert_eq!(count, used);
                prop_assert_eq!(once.is_done(), body.is_done());
            }
            Err(error) => prop_assert_eq!(result, Err(error)),
        }
    }

    #[test]
    fn nothing_panics(bytes in prop::collection::vec(any::<u8>(), 0..300), is_head in any::<bool>()) {
        let _ = RequestHead::parse(bytes.clone());
        let head = ResponseHead::parse(bytes.clone(), is_head);
        let _ = head.fields().count();
        let _ = Body::new(head.framing).feed(&bytes);
    }
}
