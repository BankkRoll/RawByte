//! Talks to every server with an independent client and compares with `answers.toml`.
#![allow(
    clippy::expect_used,
    clippy::panic,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "tests may fail loudly"
)]

use std::{future::ready, net::SocketAddr, pin::Pin, sync::Arc, time::Duration};

use bytes::{Buf, Bytes};
use futures_util::{SinkExt, StreamExt};
use http_body_util::{BodyExt, Full};
use hyper::{
    Request,
    body::Incoming,
    client::conn::http2::{self, SendRequest},
    http::HeaderMap,
};
use hyper_util::rt::{TokioExecutor, TokioIo};
use rawbyte_lab_protocols::{
    answers::{Answers, Message},
    manifest, start,
};
use rawbyte_lab_support::{Mode, Options, Running, client, listen::Stream};
use rustls::{
    ClientConfig, RootCertStore,
    pki_types::{CertificateDer, ServerName, pem::PemObject},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    time::timeout,
};
use tokio_tungstenite::tungstenite::{self, client::IntoClientRequest};
use wtransport::{
    ClientConfig as TransportConfig, Endpoint,
    config::{DnsLookupFuture, DnsResolver},
    tls::Sha256DigestFmt,
};

/// A name that points at the lab, as an attacker's DNS server could answer.
#[derive(Debug)]
struct Rebound(SocketAddr);

impl DnsResolver for Rebound {
    fn resolve(&self, _: &str) -> Pin<Box<dyn DnsLookupFuture>> {
        Box::pin(ready(Ok(Some(self.0))))
    }
}

const WAIT: Duration = Duration::from_secs(20);

struct Bench {
    lab: Running,
    answers: Answers,
}

impl Bench {
    async fn new() -> Self {
        Self {
            lab: start(&Options::new(Mode::Fixed)).await.unwrap(),
            answers: Answers::load().unwrap(),
        }
    }

    fn address(&self, server: &str) -> SocketAddr {
        let url = self.lab.url(server).unwrap();
        let host = url.split("//").nth(1).unwrap();
        host.split('/').next().unwrap().parse().unwrap()
    }

    /// Sends raw bytes, then reads until the server closes.
    async fn raw(&self, server: &str, bytes: &[u8]) -> Vec<u8> {
        let mut stream = client::connect(self.address(server)).await.unwrap();
        stream.write_all(bytes).await.unwrap();
        let mut answer = Vec::new();
        timeout(WAIT, stream.read_to_end(&mut answer))
            .await
            .expect("the server kept the connection open")
            .unwrap();
        answer
    }

    fn tls(&self, protocol: &[u8]) -> ClientConfig {
        let pem = self.lab.detail("certificate_pem").unwrap();
        let mut roots = RootCertStore::empty();
        roots
            .add(CertificateDer::from_pem_slice(pem.as_bytes()).unwrap())
            .unwrap();
        #[expect(deprecated, reason = "the same choice as in the server")]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let mut config = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        config.alpn_protocols = vec![protocol.to_vec()];
        config
    }

    async fn http2(&self, server: &str) -> SendRequest<Full<Bytes>> {
        let stream = client::connect(self.address(server)).await.unwrap();
        if server != "http2_tls" {
            return handshake(stream).await;
        }
        let connector = tokio_rustls::TlsConnector::from(Arc::new(self.tls(b"h2")));
        let name = ServerName::try_from("127.0.0.1").unwrap();
        let stream = connector.connect(name, stream).await.unwrap();
        assert_eq!(stream.get_ref().1.alpn_protocol(), Some(&b"h2"[..]));
        handshake(stream).await
    }
}

async fn handshake(stream: impl Stream) -> SendRequest<Full<Bytes>> {
    let (sender, connection) = http2::handshake(TokioExecutor::new(), TokioIo::new(stream))
        .await
        .unwrap();
    tokio::spawn(connection);
    sender
}

/// Status, headers, body and trailers of a complete answer.
type Complete = (u16, HeaderMap, Bytes, Option<HeaderMap>);

async fn complete(response: hyper::Response<Incoming>) -> Complete {
    let (parts, body) = response.into_parts();
    let body = timeout(WAIT, body.collect()).await.unwrap().unwrap();
    let trailers = body.trailers().cloned();
    (
        parts.status.as_u16(),
        parts.headers,
        body.to_bytes(),
        trailers,
    )
}

fn pairs(headers: &HeaderMap) -> Vec<(String, String)> {
    headers
        .iter()
        .filter(|(name, _)| *name != "date" && *name != "content-length")
        .map(|(name, value)| (name.to_string(), value.to_str().unwrap().to_owned()))
        .collect()
}

fn compare(server: &str, message: &Message, (status, headers, body, trailers): Complete) {
    let place = format!("{server} {}", message.path);
    assert_eq!(status, message.status, "{place}");
    assert_eq!(pairs(&headers), message.headers, "{place}");
    assert_eq!(body, message.full_body(), "{place}");
    let trailers = trailers.map_or_default(|t| pairs(&t));
    assert_eq!(trailers, message.trailers, "{place}");
}

#[test]
fn the_manifest_is_valid() {
    assert_eq!(manifest().unwrap().name, "protocols");
}

#[tokio::test]
async fn http1_pages_arrive_byte_for_byte() {
    let bench = Bench::new().await;
    let address = bench.address("http1");
    for page in &bench.answers.page {
        let request = format!(
            "{} {} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n",
            page.method, page.path
        );
        let answer = bench.raw("http1", request.as_bytes()).await;
        assert_eq!(answer, page.answer.0, "{}", page.path);
    }
}

#[tokio::test]
async fn an_ordinary_client_reads_the_listed_bodies() {
    let bench = Bench::new().await;
    let mut client = client::Client::new(bench.address("http1"));
    for page in &bench.answers.page {
        let answer = client.request(&page.method, &page.path).send().await;
        assert_eq!(answer.body, page.body.0, "{}", page.path);
    }
}

#[tokio::test]
async fn http1_conversations_arrive_byte_for_byte() {
    let bench = Bench::new().await;
    let address = bench.address("http1").to_string();
    for conversation in &bench.answers.conversation {
        let send = conversation.send.replace("{host}", &address);
        let answer = bench.raw("http1", send.as_bytes()).await;
        assert_eq!(
            String::from_utf8_lossy(&answer),
            String::from_utf8_lossy(&conversation.receive.0),
            "{}",
            conversation.id
        );
    }
}

#[tokio::test]
async fn http1_survives_requests_in_tiny_pieces_and_oversized_ones() {
    let bench = Bench::new().await;
    let address = bench.address("http1");
    let request = format!("GET /length HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n");
    let mut stream = client::connect(address).await.unwrap();
    for byte in request.bytes() {
        stream.write_all(&[byte]).await.unwrap();
    }
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    assert!(answer.ends_with("hello\n"));

    let large =
        format!("POST /echo HTTP/1.1\r\nHost: {address}\r\nContent-Length: 99999999\r\n\r\n");
    let answer = bench.raw("http1", large.as_bytes()).await;
    assert!(answer.starts_with(b"HTTP/1.1 413 "));
}

#[tokio::test]
async fn http2_messages_match_with_and_without_tls() {
    let bench = Bench::new().await;
    for server in ["http2", "http2_tls"] {
        let address = bench.address(server);
        let mut sender = bench.http2(server).await;
        for message in &bench.answers.message {
            let request = Request::builder()
                .method(message.method.as_str())
                .uri(format!("http://{address}{}", message.path))
                .body(Full::default())
                .unwrap();
            let answer = complete(sender.send_request(request).await.unwrap()).await;
            compare(server, message, answer);
        }
        let echo = Request::post(format!("http://{address}/echo"))
            .body(Full::from("over http2"))
            .unwrap();
        let (_, _, body, _) = complete(sender.send_request(echo).await.unwrap()).await;
        assert_eq!(body, "over http2");

        let foreign = Request::get("http://outside.example/basic")
            .body(Full::default())
            .unwrap();
        let (status, ..) = complete(sender.send_request(foreign).await.unwrap()).await;
        assert_eq!(status, 421, "{server} accepted a foreign host");
    }
}

#[tokio::test]
async fn http3_messages_match() {
    let bench = Bench::new().await;
    let address = bench.address("http3");
    let tls = quinn::crypto::rustls::QuicClientConfig::try_from(bench.tls(b"h3")).unwrap();
    let mut endpoint = quinn::Endpoint::client("127.0.0.1:0".parse().unwrap()).unwrap();
    endpoint.set_default_client_config(quinn::ClientConfig::new(Arc::new(tls)));
    let connection = endpoint
        .connect(address, "127.0.0.1")
        .unwrap()
        .await
        .unwrap();
    let (mut driver, mut sender) = h3::client::new(h3_quinn::Connection::new(connection))
        .await
        .unwrap();
    let driver = tokio::spawn(async move { driver.wait_idle().await });

    let mut exchange = async |method: &str, url: String, body: &'static str| -> Complete {
        let request = Request::builder().method(method).uri(url).body(()).unwrap();
        let mut stream = sender.send_request(request).await.unwrap();
        if !body.is_empty() {
            stream.send_data(Bytes::from(body)).await.unwrap();
        }
        stream.finish().await.unwrap();
        let response = stream.recv_response().await.unwrap();
        let mut received = Vec::new();
        while let Some(mut part) = stream.recv_data().await.unwrap() {
            let length = part.remaining();
            received.extend_from_slice(&part.copy_to_bytes(length));
        }
        let trailers = stream.recv_trailers().await.unwrap();
        let (parts, ()) = response.into_parts();
        (
            parts.status.as_u16(),
            parts.headers,
            received.into(),
            trailers,
        )
    };
    for message in &bench.answers.message {
        let url = format!("https://{address}{}", message.path);
        compare("http3", message, exchange(&message.method, url, "").await);
    }
    let (_, _, body, _) = exchange("POST", format!("https://{address}/echo"), "over http3").await;
    assert_eq!(body, "over http3");
    let (status, ..) = exchange("GET", "https://outside.example/basic".to_owned(), "").await;
    assert_eq!(status, 421);
    drop(exchange);
    drop(sender);
    endpoint.close(0_u32.into(), b"done");
    let _ = timeout(WAIT, driver).await.unwrap();
}

fn upgrade_request(address: SocketAddr, path: &str) -> String {
    format!(
        "GET {path} HTTP/1.1\r\nHost: {address}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\
         Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n"
    )
}

#[tokio::test]
async fn websocket_frames_arrive_byte_for_byte() {
    let bench = Bench::new().await;
    let address = bench.address("web");
    for socket in &bench.answers.websocket {
        let mut stream = client::connect(address).await.unwrap();
        let request = upgrade_request(address, &socket.path);
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut received = Vec::new();
        let end = loop {
            assert_ne!(stream.read_buf(&mut received).await.unwrap(), 0);
            let head = received.windows(4).position(|w| w == b"\r\n\r\n");
            if let Some(head) = head
                && received.len() >= head + 4 + socket.frames.0.len()
            {
                break head + 4;
            }
        };
        let head = String::from_utf8_lossy(&received[..end]).to_lowercase();
        assert!(head.starts_with("http/1.1 101 "));
        // The answer to the sample key in the WebSocket standard.
        assert!(head.contains("sec-websocket-accept: s3pplmbitxaq9kygzzhzrbk+xoo="));
        assert_eq!(&received[end..], socket.frames.0, "{}", socket.path);
        // A masked close frame, after which the server hangs up.
        stream
            .write_all(&[0x88, 0x82, 0, 0, 0, 0, 0x03, 0xE8])
            .await
            .unwrap();
        stream.shutdown().await.unwrap();
        let mut rest = Vec::new();
        timeout(WAIT, stream.read_to_end(&mut rest))
            .await
            .unwrap()
            .unwrap();
        assert!(rest.is_empty());
    }
}

#[tokio::test]
async fn websocket_messages_read_correctly_and_echo() {
    use tungstenite::Message;
    let bench = Bench::new().await;
    let address = bench.address("web");
    let open = async |path: &str, protocol: Option<&str>| {
        let mut request = format!("ws://{address}{path}")
            .into_client_request()
            .unwrap();
        if let Some(protocol) = protocol {
            request
                .headers_mut()
                .insert("sec-websocket-protocol", protocol.parse().unwrap());
        }
        let stream = client::connect(address).await.unwrap();
        tokio_tungstenite::client_async(request, stream)
            .await
            .unwrap()
    };
    let (mut socket, _) = open("/ws/fragments", None).await;
    let mut texts = Vec::new();
    while let Some(Ok(message)) = socket.next().await {
        if let Message::Text(text) = message {
            texts.push(text.to_string());
        }
    }
    assert_eq!(texts, ["Hello"]);
    let (mut socket, _) = open("/ws/lengths", None).await;
    let _empty = socket.next().await.unwrap().unwrap();
    let long = socket.next().await.unwrap().unwrap();
    assert_eq!(long.into_text().unwrap().as_str(), "a".repeat(126));
    let Message::Close(Some(end)) = socket.next().await.unwrap().unwrap() else {
        panic!("the close frame follows the text");
    };
    assert_eq!(u16::from(end.code), 1001);

    let (mut socket, response) = open("/ws/echo", Some("other, rawbyte.echo")).await;
    assert_eq!(response.headers()["sec-websocket-protocol"], "rawbyte.echo");
    for message in [
        Message::text("héllo"),
        Message::binary(vec![0, 255]),
        Message::text("x".repeat(70_000)),
    ] {
        socket.send(message.clone()).await.unwrap();
        assert_eq!(socket.next().await.unwrap().unwrap(), message);
    }
    socket.close(None).await.unwrap();
    while let Some(Ok(_)) = socket.next().await {}
}

#[tokio::test]
async fn websocket_paths_refuse_ordinary_and_foreign_requests() {
    let bench = Bench::new().await;
    let address = bench.address("web");
    let mut ordinary = client::Client::new(address);
    assert_eq!(ordinary.get("/ws/echo").await.status, 426);
    assert_eq!(ordinary.get("/nothing").await.status, 404);
    let foreign = upgrade_request(address, "/ws/echo")
        .replace(&address.to_string(), "outside.example")
        .replace("Connection: Upgrade", "Connection: close");
    let answer = bench.raw("web", foreign.as_bytes()).await;
    assert!(answer.starts_with(b"HTTP/1.1 421 "));
}

/// Reads an event stream the way the HTML standard describes it.
fn read_events(text: &str) -> Vec<(String, String, String)> {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let (mut events, mut kind, mut id, mut data) = (Vec::new(), "", String::new(), String::new());
    // Text after the last line end is an unfinished line and does not count.
    let (complete, _) = text.rsplit_once('\n').unwrap_or_default();
    for line in complete.split('\n') {
        if line.is_empty() {
            if !data.is_empty() {
                data.pop();
                let name = if kind.is_empty() { "message" } else { kind };
                events.push((name.to_owned(), id.clone(), std::mem::take(&mut data)));
            }
            kind = "";
            continue;
        }
        let (field, value) = line.split_once(':').unwrap_or((line, ""));
        let value = value.strip_prefix(' ').unwrap_or(value);
        match field {
            "event" => kind = value,
            "id" => value.clone_into(&mut id),
            "data" => {
                data.push_str(value);
                data.push('\n');
            }
            _ => {}
        }
    }
    events
}

#[tokio::test]
async fn event_streams_match() {
    let bench = Bench::new().await;
    let mut client = client::Client::new(bench.address("web"));
    for stream in &bench.answers.events {
        let answer = client.get(&stream.path).await;
        assert_eq!(answer.header("content-type"), "text/event-stream");
        assert_eq!(answer.text(), stream.parts.concat(), "{}", stream.path);
        assert_eq!(
            read_events(&answer.text()),
            stream.events,
            "{}",
            stream.path
        );
    }
}

#[tokio::test]
async fn grpc_calls_match_byte_for_byte() {
    let bench = Bench::new().await;
    let address = bench.address("grpc");
    let mut sender = bench.http2("grpc").await;
    for call in &bench.answers.grpc {
        let request = Request::post(format!("http://{address}{}", call.path))
            .header("content-type", "application/grpc")
            .header("te", "trailers")
            .body(Full::from(call.send.0.clone()))
            .unwrap();
        let (status, headers, body, trailers) =
            complete(sender.send_request(request).await.unwrap()).await;
        assert_eq!(status, 200, "{}", call.id);
        assert_eq!(headers["content-type"], "application/grpc", "{}", call.id);
        assert_eq!(body, call.receive.0, "{}", call.id);
        // A call that fails before any message puts its status in the headers.
        let code = headers
            .get("grpc-status")
            .or_else(|| trailers.as_ref()?.get("grpc-status"))
            .unwrap();
        assert_eq!(code, call.status.as_str(), "{}", call.id);
    }
    let foreign = Request::post("http://outside.example/rawbyte.lab.Echo/Unary")
        .body(Full::default())
        .unwrap();
    let (status, ..) = complete(sender.send_request(foreign).await.unwrap()).await;
    assert_eq!(status, 421);
}

#[tokio::test]
async fn webtransport_echoes_and_refuses_other_paths() {
    let bench = Bench::new().await;
    let url = bench.lab.url("webtransport").unwrap();
    let hash = bench.lab.detail("certificate_sha256").unwrap();
    let hash = wtransport::tls::Sha256Digest::from_str_fmt(hash, Sha256DigestFmt::DottedHex);
    let config = TransportConfig::builder()
        .with_bind_address("127.0.0.1:0".parse().unwrap())
        .with_server_certificate_hashes([hash.unwrap()])
        .dns_resolver(Rebound(bench.address("webtransport")))
        .build();
    let endpoint = Endpoint::client(config).unwrap();
    let connection = timeout(WAIT, endpoint.connect(url)).await.unwrap().unwrap();

    let (mut send, mut receive) = connection.open_bi().await.unwrap().await.unwrap();
    send.write_all(b"both ways").await.unwrap();
    send.finish().await.unwrap();
    let mut answer = String::new();
    receive.read_to_string(&mut answer).await.unwrap();
    assert_eq!(answer, "both ways");

    let mut send = connection.open_uni().await.unwrap().await.unwrap();
    send.write_all(b"one way").await.unwrap();
    send.finish().await.unwrap();
    let mut receive = timeout(WAIT, connection.accept_uni())
        .await
        .unwrap()
        .unwrap();
    let mut answer = String::new();
    receive.read_to_string(&mut answer).await.unwrap();
    assert_eq!(answer, "one way");

    connection.send_datagram(b"packet").unwrap();
    let datagram = timeout(WAIT, connection.receive_datagram()).await.unwrap();
    assert_eq!(&*datagram.unwrap().payload(), b"packet");

    let port = bench.address("webtransport").port();
    let named = |host: &str| format!("https://{host}:{port}/echo");
    let local = timeout(WAIT, endpoint.connect(named("localhost"))).await;
    assert!(local.unwrap().is_ok());
    for refused in [url.replace("/echo", "/nothing"), named("outside.example")] {
        let session = timeout(WAIT, endpoint.connect(&refused)).await.unwrap();
        assert!(session.is_err(), "accepted {refused}");
    }
}

#[tokio::test]
async fn stopping_ends_every_server_even_with_open_connections() {
    let bench = Bench::new().await;
    let address = bench.address("web");
    let mut socket = client::connect(address).await.unwrap();
    let request = upgrade_request(address, "/ws/echo");
    socket.write_all(request.as_bytes()).await.unwrap();
    let mut first = [0; 12];
    socket.read_exact(&mut first).await.unwrap();
    assert_eq!(&first, b"HTTP/1.1 101");
    let idle = client::connect(bench.address("http1")).await.unwrap();
    timeout(Duration::from_secs(8), bench.lab.stop())
        .await
        .expect("a server did not stop");
    drop(idle);
    let mut rest = Vec::new();
    let ended = timeout(WAIT, socket.read_to_end(&mut rest)).await;
    assert!(ended.is_ok(), "the open connection survived");
}
