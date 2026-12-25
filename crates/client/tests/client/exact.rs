//! The bytes that leave and arrive are the bytes that are recorded.

use std::{io, sync::Arc, time::Duration};

use proptest::prelude::*;
use rawbyte_client::{End, Message, Response, Sent, Sink};
use rawbyte_lab_protocols::answers::Answers;
use rawbyte_lab_support::{Mode, Options, Running};

use crate::support::{Certificate, OK, Server, World, frame, get, get2, raw, with_field};

async fn lab() -> (Running, Answers) {
    let options = Options::new(Mode::Fixed);
    let lab = rawbyte_lab_protocols::start(&options).await.unwrap();
    (lab, Answers::load().unwrap())
}

#[tokio::test]
async fn every_http1_answer_of_the_lab_is_recorded_exactly() {
    let (lab, answers) = lab().await;
    let url = lab.url("http1").unwrap();
    let host = url.trim_start_matches("http://");
    let world = World::new(&["outside.example"], &[]);
    for page in &answers.page {
        let message = format!(
            "{} {} HTTP/1.1\r\nHost: {host}\r\n\r\n",
            page.method, page.path
        );
        let (exchange, memory) = world.send(&raw(url, message)).await.unwrap();
        assert_eq!(memory.raw, page.answer.0, "{}", page.path);
        assert_eq!(memory.body(), page.body.0, "{}", page.path);
        let end = if page.close {
            End::Closed
        } else {
            End::Complete
        };
        assert_eq!(exchange.response().unwrap().end, end, "{}", page.path);
    }
    for conversation in &answers.conversation {
        let message = conversation.send.replace("{host}", host);
        let result = world.send(&raw(url, message)).await;
        let (exchange, memory) = result.unwrap_or_else(|e| panic!("{}: {e}", conversation.id));
        assert_eq!(memory.raw, conversation.receive.0, "{}", conversation.id);
        assert!(exchange.sent.is_all());
    }
    lab.stop().await;
}

#[tokio::test]
async fn every_http2_answer_of_the_lab_is_read() {
    let (lab, answers) = lab().await;
    let world = World::new(&[], &[]);
    let plain = lab.url("http2").unwrap();
    for message in &answers.message {
        let request = get2(&format!("{plain}{}", message.path));
        let request = with_field(request, ":method", &message.method);
        let (exchange, memory) = world.send(&request).await.unwrap();
        let response = exchange.response().unwrap();
        assert_eq!(response.status, Some(message.status));
        assert_eq!(memory.body(), message.full_body().as_bytes());
        for (name, value) in &message.headers {
            assert!(
                response.values(name).any(|found| found == value.as_bytes()),
                "{} lacks {name}",
                message.path
            );
        }
        assert_eq!(response.trailers.len(), message.trailers.len());
    }
    assert_eq!(
        world.gate.open_connections(),
        1,
        "one connection was enough"
    );

    let grpc = lab.url("grpc").unwrap();
    for call in &answers.grpc {
        let mut request = with_field(
            get2(&format!("{grpc}{}", call.path)),
            "content-type",
            "application/grpc",
        );
        request = with_field(request, "te", "trailers");
        request = with_field(request, ":method", "POST");
        let Message::Http2(message) = &mut request.message else {
            unreachable!();
        };
        message.body = call.send.0.clone().into();
        let (exchange, memory) = world.send(&request).await.unwrap();
        assert_eq!(memory.body(), call.receive.0, "{}", call.id);
        let response = exchange.response().unwrap();
        let status = response
            .trailers
            .iter()
            .chain(&response.headers)
            .find(|field| field.is("grpc-status"));
        assert_eq!(status.unwrap().value, call.status.as_bytes(), "{}", call.id);
    }
    lab.stop().await;
}

#[tokio::test]
async fn large_bodies_go_both_ways_at_once() {
    let (lab, _) = lab().await;
    let world = World::new(&[], &[]);
    let echoed = vec![b'x'; 1_000_000];
    let url = lab.url("http2").unwrap();
    let mut request = with_field(get2(&format!("{url}/echo")), ":method", "POST");
    let Message::Http2(message) = &mut request.message else {
        unreachable!();
    };
    message.body = echoed.clone().into();
    let (exchange, memory) = world.send(&request).await.unwrap();
    assert!(exchange.sent.is_all());
    assert!(memory.body() == echoed);
    lab.stop().await;

    // This server answers while it is still reading, and stops reading when nobody listens.
    let server = Server::run(None, |mut peer| async move {
        let head = "HTTP/1.1 200 OK\r\nContent-Length: 3000000\r\n\r\n";
        peer.write(head).await;
        let mut left = 3_000_000;
        while left > 0 {
            let Some(part) = peer.read().await else {
                return;
            };
            let part = vec![b'y'; part.len().min(left)];
            left -= part.len();
            peer.write(part).await;
        }
        peer.wait_for_close().await;
    })
    .await;
    let url = server.url("http", "a.test", "/");
    let world = World::new(&["a.test"], &[]);
    let body = vec![b'x'; 3_000_000];
    let head = "POST / HTTP/1.1\r\nHost: a.test\r\nContent-Length: 3000000\r\n\r\n";
    let message = [head.as_bytes(), &body].concat();
    let (exchange, memory) = world.send(&raw(&url, message.clone())).await.unwrap();
    assert!(memory.body() == vec![b'y'; 3_000_000]);
    server.log.wait_for(message.len()).await;
    let all = server.log.all();
    assert!(all.len() == 1 && all[0] == message);
    assert!(exchange.sent.is_all());
}

#[tokio::test]
async fn http2_fields_arrive_in_order_and_unchanged() {
    let certificate = crate::support::Certificate::new(&["a.test"]);
    let server = Server::http2(&certificate).await;
    let world = World::new(&["a.test"], &[]);
    let mut request = get2(&server.url("https", "a.test", "/x"));
    let names = ["X-Upper", "x space", "x-\u{e9}", "connection", "x-empty"];
    for name in names {
        request = with_field(request, name, "v");
    }
    request.options.tls = Some(certificate.trusted().into());
    request.options.http2.entries = vec![(4, 70_000), (2, 0), (0xabcd, 5)];
    let (exchange, _) = world.send(&request).await.unwrap();
    assert_eq!(exchange.response().unwrap().status, Some(200));
    let seen = &server.log.all()[0];
    let settings = [
        &[0, 0, 18, 4, 0, 0, 0, 0, 0][..],
        &[
            0, 4, 0, 1, 0x11, 0x70, 0, 2, 0, 0, 0, 0, 0xab, 0xcd, 0, 0, 0, 5,
        ],
    ];
    assert!(seen[24..].starts_with(&settings.concat()));
    let mut last = 0;
    for name in [":method", ":scheme", ":authority", ":path"]
        .iter()
        .chain(&names)
    {
        let at = seen
            .windows(name.len())
            .rposition(|part| part == name.as_bytes());
        assert!(at.unwrap() > last, "{name} is missing or moved");
        last = at.unwrap();
    }
}

/// Requests from ordinary to broken, always for hosts and paths in scope.
fn any_request() -> impl Strategy<Value = Vec<u8>> {
    let end = || prop::sample::select(vec!["\r\n", "\r\n", "\n", "\r\r\n"]);
    let line = (
        prop::sample::select(vec!["X-A", "x b", "", "Content-Length", "Accept", "\u{e9}"]),
        prop::sample::select(vec![":", ": ", " :", ""]),
        prop::collection::vec(
            any::<u8>().prop_filter("not a line end", |b| !b"\r\n".contains(b)),
            0..20,
        ),
        end(),
    )
        .prop_map(|(name, colon, value, end)| {
            [name.as_bytes(), colon.as_bytes(), &value, end.as_bytes()].concat()
        });
    (
        prop::sample::select(vec![
            "GET / HTTP/1.1",
            "POST /x HTTP/1.0",
            "get  /  HTTP/1.1",
            "GET /",
        ]),
        end(),
        prop::collection::vec(line, 0..5),
        end(),
        prop::collection::vec(any::<u8>(), 0..200),
    )
        .prop_map(|(start, a, lines, b, body)| {
            [
                start.as_bytes(),
                a.as_bytes(),
                &lines.concat(),
                b.as_bytes(),
                &body,
            ]
            .concat()
        })
}

#[test]
fn the_server_receives_what_the_result_says() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let sent = std::cell::Cell::new(0);
    let (world, server) = runtime.block_on(async {
        let server = Server::run(None, |mut peer| async move {
            peer.read().await;
            peer.write("HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await;
        })
        .await;
        (World::new(&["a.test"], &[]), server)
    });
    let url = server.url("http", "a.test", "/");
    proptest!(ProptestConfig::with_cases(300), |(message in any_request())| {
        let before = server.log.connections();
        let mut request = raw(&url, message.clone());
        request.options.timeouts.quiet = std::time::Duration::from_millis(50);
        match runtime.block_on(world.send(&request)) {
            Ok((exchange, _)) => {
                sent.set(sent.get() + 1);
                let total = u64::try_from(message.len()).unwrap();
                prop_assert_eq!(exchange.sent, Sent { at_least: total, at_most: total, total });
                prop_assert_eq!(exchange.message, Some(Message::Http1(message.clone().into())));
                prop_assert_eq!(&server.log.all()[before], &message);
            }
            Err(failed) => {
                prop_assert!(failed.exchange.sent.is_nothing(), "{}", failed);
                prop_assert_eq!(server.log.connections(), before);
            }
        }
    });
    assert!(sent.get() > 100, "nearly every message was refused");
}

/// Writes down in which order the parts of a response come.
#[derive(Default)]
struct Order {
    raw: Vec<u8>,
    parts: Vec<String>,
}

impl Sink for Order {
    fn raw(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.raw.extend_from_slice(bytes);
        Ok(())
    }

    fn head(&mut self, response: &Response) -> io::Result<()> {
        let value = response.values("x-order").next().unwrap();
        let has_arrived = self.raw.windows(value.len()).any(|part| part == value);
        assert!(has_arrived, "a head came before its bytes");
        assert!(response.trailers.is_empty());
        self.parts
            .push(format!("head {}", response.status.unwrap()));
        Ok(())
    }

    fn body(&mut self, index: usize, bytes: &[u8]) -> io::Result<()> {
        assert!(self.raw.windows(bytes.len()).any(|part| part == bytes));
        let text = String::from_utf8_lossy(bytes);
        self.parts.push(format!("body {index} {text}"));
        Ok(())
    }
}

const WAIT: Duration = Duration::from_millis(100);

#[tokio::test]
async fn a_head_follows_its_bytes_and_precedes_its_body() {
    let certificate = Certificate::new(&["a.test"]);
    let http1 = Server::answering(
        "HTTP/1.1 103 Early Hints\r\nX-Order: first\r\n\r\n\
         HTTP/1.1 200 OK\r\nX-Order: final\r\nTransfer-Encoding: chunked\r\n\r\n\
         2\r\nok\r\n0\r\nX-End: 1\r\n\r\n",
    )
    .await;
    let http2 = Server::run(Some(certificate.server(b"h2")), |mut peer| async move {
        while let Some(stream) = peer.http2_request().await {
            // Fields without an index: length and text of the name, then of the value.
            let head = |status: &str, value: &str| {
                let fields = format!("\0\x07:status\x03{status}\0\x07x-order\x05{value}");
                frame(1, 4, stream, fields.as_bytes())
            };
            // This is about the connection, so the response has not begun.
            peer.write(frame(4, 0, 0, b"")).await;
            tokio::time::sleep(WAIT).await;
            let answer = [
                head("103", "first"),
                head("200", "final"),
                frame(0, 0, stream, b"ok"),
                frame(1, 5, stream, b"\x00\x05x-end\x011"),
            ];
            peer.write(answer.concat()).await;
        }
    })
    .await;
    let world = World::new(&["a.test"], &[]);
    let mut second = get2(&http2.url("https", "a.test", "/"));
    second.options.tls = Some(Arc::new(certificate.trusted()));
    for request in [get(&http1.url("http", "a.test", "/")), second] {
        let mut order = Order::default();
        let sent = world.client.send(&request, &world.sender, &mut order);
        let exchange = sent.await.unwrap();
        assert_eq!(order.parts, ["head 103", "head 200", "body 0 ok"]);
        assert_eq!(exchange.response().unwrap().trailers.len(), 1);
        let timings = exchange.timings;
        assert!(timings.first_received <= timings.finished);
        if exchange.target.port == http2.port {
            assert!(timings.first_received.unwrap() >= WAIT, "{timings:?}");
        }
    }
}

#[tokio::test]
async fn an_interim_answer_and_what_follows_the_last_one_are_kept() {
    let answer = format!("HTTP/1.1 100 Continue\r\nX: y\r\n\r\n{OK}HTTP/1.1 200 OK\r\n");
    let server = Server::answering(answer.clone()).await;
    let world = World::new(&["a.test"], &[]);
    let (exchange, memory) = world
        .send(&get(&server.url("http", "a.test", "/")))
        .await
        .unwrap();
    assert_eq!(exchange.interim.len(), 1);
    assert_eq!(
        exchange.interim[0].raw_head,
        b"HTTP/1.1 100 Continue\r\nX: y\r\n\r\n"
    );
    assert_eq!(exchange.surplus, b"HTTP/1.1 200 OK\r\n");
    assert_eq!(memory.raw, answer.as_bytes());
    assert_eq!(memory.body(), b"ok");
}
