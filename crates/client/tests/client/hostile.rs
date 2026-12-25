//! Servers that never end, send nonsense or try to fill the memory.

use std::io;

use proptest::prelude::*;
use rawbyte_client::{
    ClientError, DecodeEnd, End, Memory, Oddity, Response, ResponseLimit, Sink, decode,
};

use crate::support::{OK, Peer, Server, World, get};

/// Sends the head once and then the same part without end.
async fn endless(head: &'static str, part: &'static str) -> Server {
    Server::run(None, move |mut peer: Peer| async move {
        peer.request().await;
        peer.write(head).await;
        let part = part.repeat(1000);
        // A closed connection makes no difference for the writer, so this ends with the test.
        loop {
            peer.write(&part).await;
            tokio::task::yield_now().await;
        }
    })
    .await
}

#[tokio::test]
async fn endless_answers_stop_at_a_limit() {
    let world = World::new(&["a.test"], &[]);
    for (head, part, expected) in [
        ("HTTP/1.1 200 OK\r\nX: ", "x", ResponseLimit::HeadBytes),
        ("HTTP/1.1 200 OK\r\n", "X: y\r\n", ResponseLimit::HeadBytes),
        ("", "HTTP/1.1 100 Continue\r\n\r\n", ResponseLimit::Interim),
        ("HTTP/1.1 200 OK\r\n\r\n", "x", ResponseLimit::BodyBytes),
        (
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n",
            "1\r\nx\r\n",
            ResponseLimit::BodyBytes,
        ),
        (
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1;",
            "x",
            ResponseLimit::BodyBytes,
        ),
        (
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n0\r\nX: ",
            "x",
            ResponseLimit::HeadBytes,
        ),
    ] {
        let server = endless(head, part).await;
        let mut request = get(&server.url("http", "a.test", "/"));
        request.options.limits.body_bytes = 1_000_000;
        let mut memory = Memory::new(16 * 1024 * 1024);
        let failed = world
            .client
            .send(&request, &world.sender, &mut memory)
            .await
            .unwrap_err();
        let limit = matches!(&failed.error, ClientError::Limit(limit) if *limit == expected);
        assert!(limit, "{head:?}: {failed}");
        assert!(memory.raw.len() < 8 * 1024 * 1024);
        assert!(failed.exchange.sent.is_all());
    }
    assert_eq!(world.gate.open_connections(), 0);
}

/// Has no room for the head with this status, or for a body.
struct Full {
    refused: Option<u16>,
}

impl Sink for Full {
    fn raw(&mut self, _: &[u8]) -> io::Result<()> {
        Ok(())
    }

    fn head(&mut self, response: &Response) -> io::Result<()> {
        if self.refused.is_none() || self.refused != response.status {
            return Ok(());
        }
        Err(io::Error::other("the disk is full"))
    }

    fn body(&mut self, _: usize, _: &[u8]) -> io::Result<()> {
        if self.refused.is_some() {
            return Ok(());
        }
        Err(io::Error::other("the disk is full"))
    }
}

#[tokio::test]
async fn a_full_sink_ends_the_exchange() {
    let world = World::new(&["a.test"], &[]);
    let server = Server::answering(OK).await;
    let request = get(&server.url("http", "a.test", "/"));
    for refused in [None, Some(200)] {
        let failed = world
            .client
            .send(&request, &world.sender, &mut Full { refused })
            .await
            .unwrap_err();
        assert!(matches!(failed.error, ClientError::Sink(_)));
        assert_eq!(world.gate.open_connections(), 0);
    }
    let mut small = Memory::new(10);
    let failed = world
        .client
        .send(&request, &world.sender, &mut small)
        .await
        .unwrap_err();
    assert!(matches!(failed.error, ClientError::Sink(_)));
    assert_eq!(world.gate.open_connections(), 0);
}

#[tokio::test]
async fn an_answer_that_is_cut_is_kept_up_to_the_cut() {
    let world = World::new(&["a.test"], &[]);
    for (answer, status, body) in [
        (
            "HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nhalf",
            Some(200),
            &b"half"[..],
        ),
        (
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n9\r\nhalf",
            Some(200),
            b"half",
        ),
        ("HTTP/1.1 200 OK\r\nX-Hal", Some(200), b""),
    ] {
        let server = Server::run(None, move |mut peer| async move {
            peer.request().await;
            peer.write(answer).await;
        })
        .await;
        let request = get(&server.url("http", "a.test", "/"));
        let mut memory = Memory::new(1000);
        let failed = world
            .client
            .send(&request, &world.sender, &mut memory)
            .await
            .unwrap_err();
        assert!(
            matches!(failed.error, ClientError::Closed),
            "{answer:?}: {failed}"
        );
        let response = failed.exchange.response().unwrap();
        assert_eq!(
            (response.status, response.end),
            (status, End::Cut),
            "{answer:?}"
        );
        assert_eq!(memory.body(), body);
        assert_eq!(memory.raw, answer.as_bytes());
    }
}

#[tokio::test]
async fn malformed_answers_are_recorded_and_named() {
    let world = World::new(&["a.test"], &[]);
    for (answer, oddity) in [
        ("hello", Oddity::NoStatusLine),
        (
            "\r\nHTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n",
            Oddity::BlankStart,
        ),
        (
            "HTTP/1.1 2000 OK\r\nContent-Length: 0\r\n\r\n",
            Oddity::StatusLine,
        ),
        ("HTTP/1.1 200 OK\nContent-Length: 0\n\n", Oddity::BareLf),
        (
            "HTTP/1.1 200 OK\r\nX: a\rb\r\nContent-Length: 0\r\n\r\n",
            Oddity::BareCr,
        ),
        (
            "HTTP/1.1 200 OK\r\nX: a\r\n b\r\nContent-Length: 0\r\n\r\n",
            Oddity::FoldedHeader,
        ),
        (
            "HTTP/1.1 200 OK\r\nX : a\r\nContent-Length: 0\r\n\r\n",
            Oddity::SpaceBeforeColon,
        ),
        (
            "HTTP/1.1 200 OK\r\nX\r\nContent-Length: 0\r\n\r\n",
            Oddity::HeaderLine,
        ),
        (
            "HTTP/1.1 200 OK\r\nContent-Length: 1\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
            Oddity::LengthAndChunked,
        ),
        (
            "HTTP/1.1 200 OK\r\nContent-Length: -1\r\n\r\n",
            Oddity::Length,
        ),
        (
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip\r\n\r\n",
            Oddity::TransferEncoding,
        ),
        (
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nxyz\r\n",
            Oddity::Chunk,
        ),
    ] {
        let server = Server::run(None, move |mut peer| async move {
            peer.request().await;
            peer.write(answer).await;
        })
        .await;
        let request = get(&server.url("http", "a.test", "/"));
        let mut memory = Memory::new(1000);
        let result = world
            .client
            .send(&request, &world.sender, &mut memory)
            .await;
        let exchange = result.unwrap_or_else(|failed| failed.exchange);
        assert_eq!(memory.raw, answer.as_bytes());
        let response = exchange.response().unwrap();
        assert!(
            response.oddities.contains(&oddity),
            "{answer:?}: {response:?}"
        );
        assert_eq!(world.gate.open_connections(), 0);
    }
}

#[test]
fn any_answer_is_recorded_without_a_panic() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let part = prop::sample::select(vec![
        "HTTP/1.1 200 OK\r\n",
        "HTTP/1.1 103 x\r\n",
        "HTTP/1.0 204\r\n",
        "Content-Length: 3\r\n",
        "Transfer-Encoding: chunked\r\n",
        "\r\n",
        "\n",
        "3\r\nabc\r\n",
        "0\r\n\r\n",
        "abc",
        "\0",
        " ",
    ]);
    let answers = prop::collection::vec(part, 0..8).prop_map(|parts| parts.concat());
    proptest!(ProptestConfig::with_cases(300), |(answer in answers)| {
        runtime.block_on(async {
            let bytes = answer.clone();
            let server = Server::run(None, move |mut peer| {
                let bytes = bytes.clone();
                async move {
                    peer.request().await;
                    peer.write(bytes).await;
                }
            })
            .await;
            let world = World::new(&["a.test"], &[]);
            let mut memory = Memory::new(10_000);
            let request = get(&server.url("http", "a.test", "/"));
            let _ = world.client.send(&request, &world.sender, &mut memory).await;
            // The rest may be unread when the answer ended before it.
            assert!(answer.as_bytes().starts_with(&memory.raw), "{answer:?}");
        });
    });
}

#[tokio::test]
async fn a_decompression_bomb_stays_small() {
    // 100 MB of zeros: gzip in gzip.
    let bomb = {
        use std::io::Write;
        let zeros = vec![0; 1_000_000];
        let pack = |parts: usize, bytes: &[u8]| {
            let mut encoder =
                flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
            for _ in 0..parts {
                encoder.write_all(bytes).unwrap();
            }
            encoder.finish().unwrap()
        };
        pack(1, &pack(100, &zeros))
    };
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Encoding: gzip, gzip\r\nContent-Length: {}\r\n\r\n",
        bomb.len()
    );
    let server = Server::answering([head.into_bytes(), bomb].concat()).await;
    let world = World::new(&["a.test"], &[]);
    let (exchange, memory) = world
        .send(&get(&server.url("http", "a.test", "/")))
        .await
        .unwrap();
    let decoded = decode(exchange.response().unwrap(), memory.body(), 1_000_000).unwrap();
    assert_eq!(
        (decoded.bytes.len(), decoded.end),
        (1_000_000, DecodeEnd::Limit)
    );
}
