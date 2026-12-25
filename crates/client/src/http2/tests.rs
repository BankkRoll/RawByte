use std::io;

use proptest::prelude::*;

use super::{Connection, Exchange, Http2Settings, flag, hpack, kind, push_frame, setting};
use crate::{
    ClientError, Field, Http2Error, Http2Request, Memory, Oddity, Response, ResponseLimit,
    ResponseLimits, Sink,
    exchange::{Progress, Protocol},
};

fn frame(kind: u8, flags: u8, stream: u32, payload: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    push_frame(&mut bytes, kind, flags, stream, payload);
    bytes
}

fn headers(stream: u32, flags: u8, fields: &[(&str, &str)]) -> Vec<u8> {
    let fields: Vec<Field> = fields.iter().map(|(n, v)| Field::new(*n, *v)).collect();
    let flags = flags | flag::END_HEADERS;
    frame(kind::HEADERS, flags, stream, &hpack::encode(&fields))
}

fn ok(stream: u32) -> Vec<u8> {
    headers(stream, flag::END_STREAM, &[(":status", "200")])
}

fn request(body: &[u8]) -> Http2Request {
    Http2Request {
        fields: vec![Field::new(":method", "POST"), Field::new(":path", "/")],
        body: body.into(),
        trailers: Vec::new(),
    }
}

struct Outcome {
    result: Result<(), ClientError>,
    interim: Vec<Response>,
    response: Response,
    is_done: bool,
    is_unprocessed: bool,
    body: Vec<u8>,
    can_continue: bool,
}

/// Sends a small request and receives these bytes in pieces of this size.
fn receive_on(connection: &mut Connection, bytes: &[u8], piece: usize) -> Outcome {
    let limits = ResponseLimits {
        head_bytes: 1000,
        interim: 3,
        body_bytes: 100_000,
        ..ResponseLimits::default()
    };
    let mut exchange = Exchange::new(connection, &request(b""), limits);
    let mut memory = Memory::new(usize::MAX);
    let mut result = Ok(());
    for part in bytes.chunks(piece) {
        while exchange.next_output().is_some() {}
        result = exchange.receive(part, &mut memory);
        if result.is_err() {
            break;
        }
    }
    let is_done = exchange.progress() == Progress::Done;
    let is_unprocessed = exchange.is_unprocessed;
    let (interim, response) = exchange.into_responses();
    Outcome {
        result,
        interim,
        response,
        is_done,
        is_unprocessed,
        body: memory.body().to_vec(),
        can_continue: connection.can_continue(),
    }
}

fn receive(bytes: &[u8]) -> Outcome {
    receive_on(&mut Connection::new(Http2Settings::default()), bytes, 7)
}

fn error(bytes: &[u8]) -> ClientError {
    let outcome = receive(bytes);
    assert!(!outcome.can_continue, "a broken connection stayed in use");
    outcome.result.unwrap_err()
}

fn is_http2_error(bytes: &[u8], expected: Http2Error) -> bool {
    matches!(error(bytes), ClientError::Http2(found) if found == expected)
}

#[test]
fn a_response_keeps_interim_heads_body_and_trailers() {
    let bytes = [
        frame(kind::SETTINGS, 0, 0, &[]),
        headers(1, 0, &[(":status", "103"), ("link", "</a>")]),
        headers(
            1,
            0,
            &[(":status", "200"), ("set-cookie", "a"), ("set-cookie", "b")],
        ),
        frame(kind::DATA, flag::PADDED, 1, b"\x02onexx"),
        frame(99, 0, 1, b"unknown kinds are ignored"),
        frame(kind::DATA, 0, 1, b"two"),
        headers(1, flag::END_STREAM, &[("x-check", "done")]),
    ]
    .concat();
    for piece in [1, 5, 1000] {
        let mut connection = Connection::new(Http2Settings::default());
        let outcome = receive_on(&mut connection, &bytes, piece);
        outcome.result.unwrap();
        assert!(outcome.is_done && outcome.can_continue);
        assert_eq!(outcome.interim.len(), 1);
        assert_eq!(outcome.interim[0].status, Some(103));
        assert_eq!(outcome.response.status, Some(200));
        assert_eq!(outcome.response.values("set-cookie").count(), 2);
        assert_eq!(outcome.response.trailers, [Field::new("x-check", "done")]);
        assert_eq!(outcome.body, b"onetwo");
        assert_eq!(outcome.response.body_bytes, 6);
    }
}

struct NoHead(u16);

impl Sink for NoHead {
    fn raw(&mut self, _: &[u8]) -> io::Result<()> {
        Ok(())
    }

    fn head(&mut self, response: &Response) -> io::Result<()> {
        if response.status == Some(self.0) {
            return Err(io::ErrorKind::StorageFull.into());
        }
        Ok(())
    }

    fn body(&mut self, _: usize, _: &[u8]) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_sink_that_refuses_a_head_ends_the_connection() {
    let bytes = [headers(1, 0, &[(":status", "103")]), ok(1)].concat();
    for status in [103, 200] {
        let mut connection = Connection::new(Http2Settings::default());
        let limits = ResponseLimits::default();
        let mut exchange = Exchange::new(&mut connection, &request(b""), limits);
        let result = exchange.receive(&bytes, &mut NoHead(status));
        assert!(matches!(result, Err(ClientError::Sink(_))), "{status}");
        exchange.into_responses();
        assert!(!connection.can_continue());
    }
}

#[test]
fn a_header_block_may_span_frames_but_nothing_may_stand_between() {
    let block = hpack::encode(&[Field::new(":status", "200"), Field::new("x", "y")]);
    let (a, b) = block.split_at(4);
    let start = frame(kind::HEADERS, flag::END_STREAM, 1, a);
    let end = frame(kind::CONTINUATION, flag::END_HEADERS, 1, b);
    let whole = receive(&[start.clone(), end.clone()].concat());
    assert!(whole.result.is_ok() && whole.is_done);
    for between in [
        frame(kind::PING, 0, 0, &[0; 8]),
        ok(1),
        frame(kind::DATA, 0, 1, b"x"),
    ] {
        let bytes = [start.clone(), between, end.clone()].concat();
        assert!(is_http2_error(&bytes, Http2Error::Frame));
    }
    assert!(is_http2_error(&end, Http2Error::Frame));
}

#[test]
fn an_answer_for_another_stream_is_never_taken() {
    let wrong = Http2Error::WrongStream;
    assert!(is_http2_error(&ok(3), wrong));
    assert!(is_http2_error(&ok(0), wrong));
    assert!(is_http2_error(&ok(2), wrong));
    let bytes = [
        headers(1, 0, &[(":status", "200")]),
        frame(kind::DATA, 0, 3, b"x"),
    ]
    .concat();
    assert!(is_http2_error(&bytes, wrong));
    // More than one answer to the same request.
    assert!(is_http2_error(&[ok(1), ok(1)].concat(), wrong));

    let mut connection = Connection::new(Http2Settings::default());
    assert!(receive_on(&mut connection, &ok(1), 99).result.is_ok());
    // The second request has stream 3, so a late answer for stream 1 belongs to nobody.
    let late = receive_on(&mut connection, &ok(1), 99);
    assert!(matches!(late.result, Err(ClientError::Http2(found)) if found == wrong));
    assert!(!late.can_continue);
}

#[test]
fn an_unused_connection_accepts_no_content() {
    let mut connection = Connection::new(Http2Settings::default());
    assert!(receive_on(&mut connection, &ok(1), 99).result.is_ok());
    connection
        .receive_idle(&frame(kind::PING, 0, 0, &[1; 8]))
        .unwrap();
    assert!(connection.can_continue());
    connection.receive_idle(&ok(3)).unwrap_err();
    assert!(!connection.can_continue());

    let mut connection = Connection::new(Http2Settings::default());
    assert!(receive_on(&mut connection, &ok(1), 99).result.is_ok());
    let away = frame(kind::GO_AWAY, 0, 0, &[0; 8]);
    connection.receive_idle(&away).unwrap();
    assert!(!connection.can_continue());
}

#[test]
fn damaged_frames_end_the_connection() {
    let head = headers(1, 0, &[(":status", "200")]);
    for bytes in [
        frame(kind::PING, 0, 0, b"short"),
        frame(kind::PING, 0, 1, &[0; 8]),
        frame(kind::SETTINGS, 0, 0, b"12345"),
        frame(kind::SETTINGS, 0, 1, b""),
        frame(kind::SETTINGS, flag::ACK, 0, &[0; 6]),
        frame(kind::SETTINGS, 0, 0, &[0, 5, 0, 0, 0, 1]),
        frame(kind::WINDOW, 0, 0, b"123"),
        frame(kind::WINDOW, 0, 5, &[0, 0, 0, 1]),
        frame(kind::RESET, 0, 1, b"123"),
        frame(kind::RESET, 0, 0, &[0; 4]),
        frame(kind::GO_AWAY, 0, 0, b"1234567"),
        frame(kind::PRIORITY, 0, 1, b"1234"),
        frame(kind::PUSH, flag::END_HEADERS, 1, &[0, 0, 0, 2]),
        frame(kind::DATA, 0, 1, b"before the headers"),
        frame(
            kind::HEADERS,
            flag::PADDED | flag::END_HEADERS,
            1,
            b"\x05abc",
        ),
        frame(kind::HEADERS, flag::PRIORITY | flag::END_HEADERS, 1, b"abc"),
        [head.clone(), frame(kind::DATA, flag::PADDED, 1, b"")].concat(),
        // Trailers that do not end the stream.
        [head.clone(), headers(1, 0, &[("x", "y")])].concat(),
        // A frame that is longer than agreed, known from its head alone.
        [&[0, 0x40, 1, kind::DATA, 0][..], &[0, 0, 0, 1]].concat(),
    ] {
        assert!(is_http2_error(&bytes, Http2Error::Frame), "{bytes:?}");
    }
    let bytes = frame(kind::HEADERS, flag::END_HEADERS, 1, &[0xff, 0xff, 0xff]);
    assert!(is_http2_error(&bytes, Http2Error::Compression));
}

#[test]
fn endless_responses_stop_at_a_limit() {
    let limit = |bytes: Vec<u8>| match error(&bytes) {
        ClientError::Limit(limit) => limit,
        other => panic!("{other}"),
    };
    let ping = frame(kind::PING, flag::ACK, 0, &[0; 8]);
    assert_eq!(limit(ping.repeat(3000)), ResponseLimit::IdleFrames);
    let settings = frame(kind::SETTINGS, 0, 0, &[]);
    assert_eq!(limit(settings.repeat(3000)), ResponseLimit::IdleFrames);
    let head = headers(1, 0, &[(":status", "200")]);
    let empty = frame(kind::DATA, 0, 1, b"").repeat(3000);
    assert_eq!(
        limit([head.clone(), empty].concat()),
        ResponseLimit::IdleFrames
    );

    let start = frame(kind::HEADERS, 0, 1, b"");
    let more = frame(kind::CONTINUATION, 0, 1, &[0; 100]).repeat(20);
    assert_eq!(
        limit([start.clone(), more].concat()),
        ResponseLimit::HeadBytes
    );
    let nothing = frame(kind::CONTINUATION, 0, 1, b"").repeat(3000);
    assert_eq!(limit([start, nothing].concat()), ResponseLimit::IdleFrames);

    let hint = headers(1, 0, &[(":status", "103")]).repeat(10);
    assert_eq!(limit(hint), ResponseLimit::Interim);
    let data = frame(kind::DATA, 0, 1, &[0; 10_000]).repeat(11);
    assert_eq!(limit([head, data].concat()), ResponseLimit::BodyBytes);
}

#[test]
fn unread_answers_to_pings_stay_bounded() {
    // Nothing is written here, as with a server that never reads.
    let mut connection = Connection::new(Http2Settings::default());
    let limits = ResponseLimits::default();
    let mut exchange = Exchange::new(&mut connection, &request(b""), limits);
    let mut memory = Memory::new(usize::MAX);
    let head = headers(1, 0, &[(":status", "200")]);
    exchange.receive(&head, &mut memory).unwrap();
    let round = [
        frame(kind::PING, 0, 0, &[0; 8]),
        frame(kind::DATA, 0, 1, b"x"),
    ]
    .concat();
    let failed = (0..10_000).position(|_| exchange.receive(&round, &mut memory).is_err());
    assert!(failed.is_some_and(|rounds| rounds < 5000));
}

#[test]
fn the_server_must_respect_the_windows() {
    let settings = Http2Settings {
        entries: vec![(setting::PUSH, 0)],
        window_increment: 0,
    };
    let head = headers(1, 0, &[(":status", "200")]);
    // All of it at once, before the client could give new room.
    let data = frame(kind::DATA, 0, 1, &[0; 16_000]).repeat(5);
    let mut connection = Connection::new(settings.clone());
    let limits = ResponseLimits::default();
    let mut exchange = Exchange::new(&mut connection, &request(b""), limits);
    let mut memory = Memory::new(usize::MAX);
    exchange.receive(&head, &mut memory).unwrap();
    exchange.receive(&data, &mut memory).unwrap();
    let mut answers = Vec::new();
    while let Some(output) = exchange.next_output() {
        answers.extend(output.bytes);
    }
    let room = frame(kind::WINDOW, 0, 1, &48_000_u32.to_be_bytes());
    let has_room = answers.windows(room.len()).any(|part| part == room);
    assert!(has_room, "the client did not give new room");

    let mut connection = Connection::new(settings);
    let padded = [&[255][..], &[0; 16_000]].concat();
    let head_only = frame(kind::DATA, flag::PADDED, 1, &padded);
    connection.received = 65_000;
    let bytes = [head, head_only].concat();
    let outcome = receive_on(&mut connection, &bytes, 99_999);
    assert!(matches!(
        outcome.result,
        Err(ClientError::Http2(Http2Error::FlowControl))
    ));
    let huge = frame(kind::WINDOW, 0, 0, &0x7fff_ffff_u32.to_be_bytes());
    assert!(is_http2_error(&huge, Http2Error::FlowControl));
    let zero = frame(kind::WINDOW, 0, 0, &[0; 4]);
    assert!(is_http2_error(&zero, Http2Error::FlowControl));
}

/// Kind, flags and payload length of each frame of the request.
fn sent(exchange: &mut Exchange<'_>) -> Vec<(u8, u8, usize)> {
    let mut bytes = Vec::new();
    while let Some(output) = exchange.next_output() {
        bytes.extend(output.bytes);
    }
    let mut rest = bytes.strip_prefix(super::PREFACE).unwrap_or(&bytes);
    let mut frames = Vec::new();
    while !rest.is_empty() {
        let length = usize::from(rest[1]) << 8 | usize::from(rest[2]);
        frames.push((rest[3], rest[4], length));
        rest = &rest[length.saturating_add(9)..];
    }
    frames
}

#[test]
fn a_request_body_waits_for_the_window() {
    let mut connection = Connection::new(Http2Settings::default());
    let body = vec![7; 100_000];
    let mut exchange = Exchange::new(&mut connection, &request(&body), ResponseLimits::default());
    let first: usize = sent(&mut exchange)
        .iter()
        .filter(|(kind, ..)| *kind == kind::DATA)
        .map(|(_, flags, length)| {
            assert_eq!(*flags, 0);
            length
        })
        .sum();
    assert_eq!(first, 65_535);
    let more = |stream| frame(kind::WINDOW, 0, stream, &50_000_u32.to_be_bytes());
    exchange.receive_bytes(&more(0), &mut |_| Ok(())).unwrap();
    assert_eq!(sent(&mut exchange), [], "only one of two windows has room");
    exchange.receive_bytes(&more(1), &mut |_| Ok(())).unwrap();
    assert_eq!(
        sent(&mut exchange),
        [
            (kind::DATA, 0, 16_384),
            (kind::DATA, 0, 16_384),
            (kind::DATA, flag::END_STREAM, 1697)
        ]
    );
}

#[test]
fn a_long_head_is_split_and_sent_without_change() {
    let mut connection = Connection::new(Http2Settings::default());
    let long = Http2Request {
        fields: vec![Field::new("X-Long", vec![b'a'; 40_000])],
        ..Http2Request::default()
    };
    let mut exchange = Exchange::new(&mut connection, &long, ResponseLimits::default());
    let frames = sent(&mut exchange);
    let kinds: Vec<_> = frames
        .iter()
        .map(|(kind, flags, _)| (*kind, *flags))
        .collect();
    assert_eq!(
        kinds,
        [
            (kind::SETTINGS, 0),
            (kind::WINDOW, 0),
            (kind::HEADERS, flag::END_STREAM),
            (kind::CONTINUATION, 0),
            (kind::CONTINUATION, flag::END_HEADERS)
        ]
    );
}

#[test]
fn a_refused_request_is_known_to_be_unprocessed() {
    let refused = receive(&frame(kind::RESET, 0, 1, &[0, 0, 0, 7]));
    assert!(refused.is_unprocessed);
    let cancelled = receive(&frame(kind::RESET, 0, 1, &[0, 0, 0, 8]));
    assert!(!cancelled.is_unprocessed);
    let ignored = receive(&frame(kind::GO_AWAY, 0, 0, &[0; 8]));
    assert!(ignored.is_unprocessed && !ignored.can_continue);
    // The server may still answer stream 1 after this.
    let last = [&[0, 0, 0, 1][..], &[0; 4]].concat();
    let bytes = [frame(kind::GO_AWAY, 0, 0, &last), ok(1)].concat();
    let answered = receive(&bytes);
    assert!(answered.result.is_ok() && answered.is_done && !answered.can_continue);
}

/// Such a server contradicts itself. Another attempt would mix two answers.
#[test]
fn a_request_that_was_answered_is_never_unprocessed() {
    for status in ["103", "200"] {
        let head = headers(1, 0, &[(":status", status)]);
        for end in [
            frame(kind::RESET, 0, 1, &[0, 0, 0, 7]),
            frame(kind::GO_AWAY, 0, 0, &[0; 8]),
        ] {
            let outcome = receive(&[head.clone(), end].concat());
            assert!(outcome.result.is_err() && !outcome.is_unprocessed);
        }
    }
}

#[test]
fn odd_lengths_and_statuses_are_noted() {
    let head = headers(1, 0, &[(":status", "200"), ("content-length", "9")]);
    let bytes = [head, frame(kind::DATA, flag::END_STREAM, 1, b"four")].concat();
    assert_eq!(receive(&bytes).response.oddities, [Oddity::WrongLength]);
    for fields in [
        &[(":status", "+20")][..],
        &[(":status", "200"), (":status", "404")],
        &[],
    ] {
        let outcome = receive(&headers(1, flag::END_STREAM, fields));
        assert_eq!(outcome.response.status, None);
        assert_eq!(outcome.response.oddities, [Oddity::StatusLine]);
    }
}

#[test]
fn settings_that_weaken_the_client_are_refused() {
    let with = |name, value| {
        Http2Settings {
            entries: vec![(name, value)],
            window_increment: 0,
        }
        .check()
    };
    Http2Settings::default().check().unwrap();
    with(0xabcd, u32::MAX).unwrap();
    with(setting::PUSH, 1).unwrap_err();
    with(setting::TABLE_SIZE, 1 << 30).unwrap_err();
    with(setting::FRAME_SIZE, 1 << 23).unwrap_err();
    with(setting::FRAME_SIZE, 1).unwrap_err();
    with(setting::WINDOW, u32::MAX).unwrap_err();
}

proptest! {
    #[test]
    fn any_frames_never_panic(
        frames in prop::collection::vec(
            (0..11_u8, any::<u8>(), 0..5_u32, prop::collection::vec(any::<u8>(), 0..40)),
            0..12,
        ),
        noise in prop::collection::vec(any::<u8>(), 0..40),
        piece in 1..50_usize,
    ) {
        let mut bytes = headers(1, 0, &[(":status", "200")]);
        for (kind, flags, stream, payload) in frames {
            bytes.extend(frame(kind, flags, stream, &payload));
        }
        bytes.extend(noise);
        let mut connection = Connection::new(Http2Settings::default());
        let outcome = receive_on(&mut connection, &bytes, piece);
        prop_assert!(outcome.body.len() <= bytes.len());
    }
}

/// Padding is no progress, although the frames are not empty.
#[test]
fn endless_padding_stops_at_a_limit() {
    let mut connection = Connection::new(Http2Settings::default());
    let start = headers(1, 0, &[(":status", "200")]);
    let padding = frame(kind::DATA, flag::PADDED, 1, &[1, 0]).repeat(5000);
    let outcome = receive_on(&mut connection, &[start, padding].concat(), 1000);
    assert!(matches!(
        outcome.result,
        Err(ClientError::Limit(ResponseLimit::IdleFrames))
    ));
}
