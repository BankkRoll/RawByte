//! Browsing outside the scope: passed on once, unchanged, with facts and nothing else.
//!
//! SECURITY: nothing in here may keep, log or show a path, a header or a body. A request comes
//! here only if nobody changed it, and only the person's own browser reaches this code. Every
//! connection comes from the gate.

use std::{future::poll_fn, io, net::IpAddr, sync::Arc, task::Poll, time::Duration};

use bytes::Bytes;
use http::{HeaderMap, HeaderName, HeaderValue, Method, Request, Uri};
use rawbyte_client::{Field, Http2Request, Message, changes_receiver};
use rawbyte_core::Timestamp;
use rawbyte_gate::{Header, RequestPermit, Requests, Scheme, Target};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    time::Instant,
};

use crate::{
    Facts, Failure, OutsideReason, Piece, Problem,
    browser::{After, Browser, pieces},
    exchange::{Incoming, head_of, refuse},
    http1::{RequestHead, switches_as_asked, trailer_names},
    route::Lane,
    secure::Greeting,
    shared::{Lanes, Shared},
    split::Splitter,
    wire::{Counted, Passed, Stream, Wire, pipe},
};

/// How long an idle connection is kept for the next request of the same browser connection.
const IDLE: Duration = Duration::from_secs(15);

const HANDSHAKE: Duration = Duration::from_secs(15);

/// A connection to a server.
struct Line {
    stream: Counted<Box<dyn Stream>>,
    requests: Requests,
    address: Option<IpAddr>,
}

/// A connection that waits for the next request.
pub(crate) struct Idle {
    target: Target,
    since: Instant,
    line: Line,
}

/// Writes the facts when it is dropped, so that they exist however the exchange ended.
struct Record<'a> {
    shared: &'a Shared,
    start: Instant,
    passed: Passed,
    /// What passed on this connection before.
    before: (u64, u64),
    facts: Facts,
}

impl<'a> Record<'a> {
    fn new(
        shared: &'a Shared,
        connection: u64,
        target: &Target,
        method: Option<String>,
        reason: OutsideReason,
    ) -> Self {
        Self {
            shared,
            start: Instant::now(),
            passed: Passed::default(),
            before: (0, 0),
            facts: Facts {
                connection,
                host: target.host.clone(),
                port: target.port,
                address: None,
                method,
                status: None,
                sent: 0,
                received: 0,
                started: Timestamp::now(),
                duration: Duration::ZERO,
                reason,
            },
        }
    }

    fn follow(&mut self, line: &Line) {
        self.passed = line.stream.passed.clone();
        self.before = (self.passed.read(), self.passed.written());
        self.facts.address = line.address;
    }
}

impl Drop for Record<'_> {
    fn drop(&mut self) {
        let mut facts = self.facts.clone();
        facts.received = self.passed.read().saturating_sub(self.before.0);
        facts.sent = self.passed.written().saturating_sub(self.before.1);
        facts.duration = self.start.elapsed();
        self.shared.store(facts);
    }
}

/// Opens a connection for browsing.
async fn open(shared: &Shared, target: &Target) -> Result<Line, Failure> {
    let stream = shared
        .connect(target, Lane::Browsing)
        .await
        .map_err(|error| Failure::from(&error))?;
    Ok(Line {
        requests: stream.requests(),
        address: stream.address(),
        stream: Counted {
            stream: Box::new(stream),
            passed: Passed::default(),
        },
    })
}

/// Whether the message has one receiver only, and that is this target.
pub(crate) fn is_for(message: &Message, target: &Target) -> bool {
    let names_target = |value: &[u8]| {
        // A URL reader repairs or drops other characters, and a server may not.
        let is_plain = |byte: &u8| byte.is_ascii_alphanumeric() || b".-_:[]".contains(byte);
        if !value.iter().all(is_plain) {
            return false;
        }
        let scheme = if target.scheme == Scheme::Https {
            "https"
        } else {
            "http"
        };
        str::from_utf8(value)
            .ok()
            .and_then(|value| Target::from_url(&format!("{scheme}://{value}")).ok())
            .is_some_and(|(named, _)| named == *target)
    };
    // SECURITY: some servers treat a trailer like a header.
    match message {
        Message::Http1(payload) => head_of(message).is_some_and(|head| {
            let body = payload.wire_bytes().get(head.raw().len()..);
            let trailers = trailer_names(head.framing, body.unwrap_or_default());
            let mut receivers = head.fields().filter(|(name, _)| changes_receiver(name));
            receivers.next().is_some_and(|(name, value)| {
                name.eq_ignore_ascii_case(b"host") && names_target(value)
            }) && receivers.next().is_none()
                && !trailers.into_iter().any(changes_receiver)
        }),
        Message::Http2(request) => {
            let mut receivers = request
                .fields
                .iter()
                .filter(|field| field.is(":authority") || changes_receiver(&field.name));
            receivers
                .next()
                .is_some_and(|field| field.is(":authority") && names_target(&field.value))
                && receivers.next().is_none()
                && !request
                    .trailers
                    .iter()
                    .any(|field| changes_receiver(&field.name))
        }
    }
}

/// Passes one request on, at most once.
pub(crate) async fn forward(
    shared: &Shared,
    lanes: &Lanes,
    incoming: Incoming,
    reason: OutsideReason,
    browser: &mut Browser<'_>,
) -> After {
    if !is_for(&incoming.message, &incoming.target) {
        return refuse(shared, &incoming, browser, Problem::WrongHost.into()).await;
    }
    let method = Some(incoming.method.clone());
    let (connection, target) = (incoming.connection, &incoming.target);
    let mut record = Record::new(shared, connection, target, method, reason);
    let sent = match &incoming.message {
        Message::Http1(payload) => {
            let bytes = payload.wire_bytes();
            forward_http1(shared, lanes, &incoming, bytes, &mut record, browser).await
        }
        Message::Http2(request) => {
            forward_http2(shared, &incoming, request, &mut record, browser).await
        }
    };
    match sent {
        Ok(after) => after,
        Err(failure) => refuse(shared, &incoming, browser, failure).await,
    }
}

/// Announces the request, so that the gate can refuse it after a stop.
fn announce(line: &Line, incoming: &Incoming) -> Result<RequestPermit, Failure> {
    // The required headers of a program are for requests in scope only, so there are none here.
    let mut headers: Vec<Header> = Vec::new();
    line.requests
        .begin(&incoming.target, &incoming.path, &mut headers)
        .map_err(|error| Failure::from(&error))
}

/// Speaks TLS with a host in scope whose path is not in scope.
async fn secure(
    shared: &Shared,
    target: &Target,
    record: &mut Record<'_>,
    protocol: &[u8],
) -> Result<Line, Failure> {
    let stream = shared
        .connect(target, Lane::Browsing)
        .await
        .map_err(|error| Failure::from(&error))?;
    let address = stream.address();
    let secured = shared
        .tls()
        .handshake(stream, true, &[protocol], HANDSHAKE, &shared.stop)
        .await
        .map_err(|failed| Failure::from(&failed.error))?;
    let is_http2 = secured.tls.protocol.as_deref() == Some(b"h2");
    if is_http2 != (protocol == b"h2") {
        shared.remember_version(target, None);
        return Err(Failure::from(Problem::ServerProtocol));
    }
    let line = Line {
        stream: Counted {
            stream: Box::new(secured.stream),
            passed: Passed::default(),
        },
        requests: secured.requests,
        address,
    };
    record.follow(&line);
    Ok(line)
}

/// Takes the idle connection if it is for this target and still open.
async fn take_idle(lanes: &Lanes, target: &Target) -> Option<Line> {
    let idle = {
        let mut idle = lanes
            .idle
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        idle.take()
    };
    let mut idle = idle.filter(|idle| idle.target == *target && idle.since.elapsed() < IDLE)?;
    let mut byte = [0];
    let mut buffer = tokio::io::ReadBuf::new(&mut byte);
    // SECURITY: a byte that arrived without a request would become part of the next answer.
    let is_quiet = poll_fn(|cx| {
        let stream = std::pin::Pin::new(&mut idle.line.stream);
        Poll::Ready(stream.poll_read(cx, &mut buffer).is_pending())
    })
    .await;
    is_quiet.then_some(idle.line)
}

/// The answer of an HTTP/1.1 server on its way to the browser.
struct Relay<'a> {
    request: &'a RequestHead,
    splitter: Splitter,
    /// Whether the browser got a part of the final answer.
    has_started: bool,
    /// Whether the request left completely, or cannot.
    is_written: bool,
    /// What followed the answer.
    rest: Bytes,
}

impl Relay<'_> {
    /// Runs until the answer or the connection ends. Returns false if the browser is gone.
    async fn run(
        &mut self,
        reader: &mut (impl AsyncRead + Unpin),
        writing: impl Future<Output = io::Result<()>>,
        status: &mut Option<u16>,
        browser: &mut Browser<'_>,
    ) -> Result<bool, Failure> {
        tokio::pin!(writing);
        let mut buffer = vec![0; 32 * 1024];
        while !self.splitter.is_done() {
            let count = tokio::select! {
                biased;
                () = browser.gone() => return Ok(false),
                // A server may answer and close before it has read everything, so an error here
                // does not end the exchange.
                _ = &mut writing, if !self.is_written => {
                    self.is_written = true;
                    continue;
                }
                read = reader.read(&mut buffer) => read.unwrap_or(0),
            };
            if count == 0 {
                break;
            }
            let mut bytes = Bytes::copy_from_slice(buffer.get(..count).unwrap_or_default());
            let parts = self
                .splitter
                .feed(&mut bytes)
                .map_err(|_| Failure::from(Problem::ServerProtocol))?;
            *status = self.splitter.head().and_then(|head| head.status);
            // SECURITY: after this answer the connection is a pipe to that server. A browser that
            // did not ask for it goes on with requests, which can be for other sites and contain
            // the password of this listener.
            if let Some(head) = self.splitter.head()
                && head.status == Some(101)
                && !switches_as_asked(self.request, head)
            {
                return Err(Failure {
                    problem: Problem::ServerProtocol,
                    evidence: "the server switched to a protocol that nobody asked for".into(),
                });
            }
            for (interim, piece) in pieces(parts) {
                if interim == Some(100) {
                    continue;
                }
                self.has_started |= interim.is_none();
                if browser.send(piece).await.is_err() {
                    return Ok(false);
                }
            }
            self.rest = bytes;
        }
        Ok(true)
    }
}

async fn forward_http1(
    shared: &Shared,
    lanes: &Lanes,
    incoming: &Incoming,
    message: &[u8],
    record: &mut Record<'_>,
    browser: &mut Browser<'_>,
) -> Result<After, Failure> {
    let target = &incoming.target;
    let head = head_of(&incoming.message).ok_or(Problem::Unclear)?;
    let idle = take_idle(lanes, target).await;
    let is_reused = idle.is_some();
    let line = match (idle, target.scheme) {
        (Some(line), _) => line,
        (None, Scheme::Https) => secure(shared, target, record, b"http/1.1").await?,
        (None, _) => open(shared, target).await?,
    };
    record.follow(&line);
    let permit = announce(&line, incoming)?;
    let Line {
        stream,
        requests,
        address,
    } = line;
    let (mut reader, mut writer) = tokio::io::split(stream);

    let splitter = Splitter::new(incoming.method == "HEAD", shared.settings.limits.head_bytes);
    let mut relay = Relay {
        request: &head,
        splitter,
        has_started: false,
        is_written: false,
        rest: Bytes::new(),
    };
    let writing = async {
        writer.write_all(message).await?;
        writer.flush().await
    };
    let status = &mut record.facts.status;
    if !relay.run(&mut reader, writing, status, browser).await? {
        return Ok(After::Vanish);
    }
    let Relay {
        mut splitter,
        has_started,
        is_written,
        rest,
        ..
    } = relay;

    let stream = reader.unsplit(writer);
    if record.facts.status == Some(101)
        && let Browser::Http1 { wire, .. } = browser
    {
        if wire.send(&rest).await.is_ok() {
            pipe(&mut **wire, stream).await;
        }
        return Ok(After::Close);
    }
    drop(permit);
    if splitter.is_done() {
        if is_written && rest.is_empty() && splitter.keeps_open() && target.scheme == Scheme::Http {
            let idle = Idle {
                target: target.clone(),
                since: Instant::now(),
                line: Line {
                    stream,
                    requests,
                    address,
                },
            };
            *lanes
                .idle
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(idle);
        }
        return Ok(browser.finish(splitter.keeps_open()));
    }
    if splitter.may_end_here() {
        return Ok(browser.finish(false));
    }
    if has_started {
        return Ok(browser.abort());
    }
    let rest = splitter.rest();
    if !rest.is_empty() {
        let _ = browser.send(Piece::Body(rest.into())).await;
        return Ok(After::Close);
    }
    if is_reused && !incoming.is_first {
        return Ok(After::Vanish);
    }
    Err(Problem::Closed.into())
}

fn http2_request(request: &Http2Request) -> Option<Request<()>> {
    let pseudo = |name| {
        let field = request.fields.iter().find(|field| field.is(name))?;
        str::from_utf8(&field.value).ok()
    };
    let uri = Uri::builder()
        .scheme(pseudo(":scheme")?)
        .authority(pseudo(":authority")?)
        .path_and_query(pseudo(":path")?)
        .build()
        .ok()?;
    // SECURITY: the path was checked as it is, so another spelling must not leave.
    if uri.path_and_query()?.as_str() != pseudo(":path")? {
        return None;
    }
    let mut output = Request::new(());
    *output.method_mut() = Method::from_bytes(pseudo(":method")?.as_bytes()).ok()?;
    *output.uri_mut() = uri;
    let headers = request.fields.iter();
    *output.headers_mut() = header_map(headers.filter(|field| !field.name.starts_with(b":")))?;
    Some(output)
}

fn header_map<'a>(fields: impl IntoIterator<Item = &'a Field>) -> Option<HeaderMap> {
    let mut map = HeaderMap::new();
    for field in fields {
        map.append(
            HeaderName::from_bytes(&field.name).ok()?,
            HeaderValue::from_bytes(&field.value).ok()?,
        );
    }
    Some(map)
}

fn http2_failed(error: &h2::Error) -> Failure {
    Failure {
        problem: if error.is_io() {
            Problem::Closed
        } else {
            Problem::ServerProtocol
        },
        evidence: error.reason().map_or_else(
            || "the HTTP/2 connection failed".to_owned(),
            |reason| format!("the HTTP/2 server answered with {reason:?}"),
        ),
    }
}

async fn forward_http2(
    shared: &Shared,
    incoming: &Incoming,
    message: &Http2Request,
    record: &mut Record<'_>,
    browser: &mut Browser<'_>,
) -> Result<After, Failure> {
    let request = http2_request(message).ok_or(Problem::Unclear)?;
    let line = secure(shared, &incoming.target, record, b"h2").await?;
    let _permit = announce(&line, incoming)?;
    let (client, connection) = h2::client::Builder::new()
        .enable_push(false)
        .max_header_list_size(256 * 1024)
        .initial_window_size(1024 * 1024)
        .initial_connection_window_size(1024 * 1024)
        .handshake::<_, Bytes>(line.stream)
        .await
        .map_err(|error| http2_failed(&error))?;
    let exchange = exchange_http2(client, request, message, record, browser);
    tokio::pin!(connection);
    tokio::pin!(exchange);
    let mut is_open = true;
    loop {
        tokio::select! {
            biased;
            result = &mut exchange => return result,
            // Its end wakes the exchange with the reason.
            _ = &mut connection, if is_open => is_open = false,
        }
    }
}

async fn exchange_http2(
    client: h2::client::SendRequest<Bytes>,
    request: Request<()>,
    message: &Http2Request,
    record: &mut Record<'_>,
    browser: &mut Browser<'_>,
) -> Result<After, Failure> {
    let failed = |error: h2::Error| http2_failed(&error);
    let body = message.body.wire_bytes();
    let trailers = &message.trailers;
    let mut client = client.ready().await.map_err(failed)?;
    let (response, mut output) = client
        .send_request(request, body.is_empty() && trailers.is_empty())
        .map_err(failed)?;
    let upload = async {
        let mut bytes = Bytes::copy_from_slice(body);
        while !bytes.is_empty() {
            output.reserve_capacity(bytes.len());
            let Some(ready) = poll_fn(|cx| output.poll_capacity(cx)).await else {
                break;
            };
            let part = bytes.split_to(ready?.min(bytes.len()));
            let is_last = bytes.is_empty() && trailers.is_empty();
            output.send_data(part, is_last)?;
        }
        if !trailers.is_empty() {
            output.send_trailers(header_map(trailers).ok_or(h2::Reason::INTERNAL_ERROR)?)?;
        }
        Ok(())
    };
    tokio::select! {
        biased;
        () = browser.gone() => return Ok(After::Vanish),
        sent = upload => sent.map_err(failed)?,
    }
    let response = tokio::select! {
        biased;
        () = browser.gone() => return Ok(After::Vanish),
        response = response => response.map_err(failed)?,
    };
    let (head, mut input) = response.into_parts();
    record.facts.status = Some(head.status.as_u16());
    let mut fields = vec![Field::new(":status", head.status.as_str())];
    fields.extend(
        head.headers
            .iter()
            .map(|(name, value)| Field::new(name.as_str(), value.as_bytes())),
    );
    if browser.send(Piece::Fields(fields)).await.is_err() {
        return Ok(After::Vanish);
    }
    loop {
        let data = tokio::select! {
            biased;
            () = browser.gone() => return Ok(After::Vanish),
            data = input.data() => data,
        };
        let Some(data) = data else { break };
        let Ok(data) = data else {
            return Ok(browser.abort());
        };
        let count = data.len();
        if browser.send(Piece::Body(data)).await.is_err() {
            return Ok(After::Vanish);
        }
        // An error means that the stream is over, which the next read says.
        let _ = input.flow_control().release_capacity(count);
    }
    match input.trailers().await {
        Ok(None) => {}
        Ok(Some(trailers)) => {
            let fields = trailers
                .iter()
                .map(|(name, value)| Field::new(name.as_str(), value.as_bytes()))
                .collect();
            if browser.send(Piece::Trailers(fields)).await.is_err() {
                return Ok(After::Vanish);
            }
        }
        Err(_) => return Ok(browser.abort()),
    }
    Ok(browser.finish(true))
}

/// Passes an encrypted connection on, end to end. With a greeting the client still waits for an
/// answer, which it gets once the server is reached.
pub(crate) async fn tunnel(
    shared: &Arc<Shared>,
    connection: u64,
    target: &Target,
    reason: OutsideReason,
    mut wire: Wire,
    greeting: Option<Greeting>,
) {
    let mut record = Record::new(shared, connection, target, None, reason);
    let line = match open(shared, target).await {
        Ok(line) => line,
        Err(failure) => {
            shared.failed(connection, Some(target), &failure).await;
            if let Some(greeting) = greeting {
                let _ = wire.send(&greeting.refused(failure.problem)).await;
                wire.close().await;
            }
            return;
        }
    };
    record.follow(&line);
    if let Some(greeting) = greeting
        && wire.send(&greeting.opened()).await.is_err()
    {
        return;
    }
    pipe(wire, line.stream).await;
}

#[cfg(test)]
mod tests {
    use rawbyte_client::{Field, Http2Request, Message};
    use rawbyte_gate::Target;

    use super::{http2_request, is_for};

    fn http1(headers: &str) -> Message {
        Message::Http1(format!("GET / HTTP/1.1\r\n{headers}\r\n").as_str().into())
    }

    fn http2(fields: &[(&str, &str)]) -> Message {
        let fields = fields.iter().map(|(name, value)| Field::new(*name, *value));
        Message::Http2(Http2Request {
            fields: fields.collect(),
            ..Http2Request::default()
        })
    }

    #[test]
    fn a_second_receiver_is_refused() {
        let (target, _) = Target::from_url("http://a.test:8080").unwrap();
        for (headers, expected) in [
            ("Host: a.test:8080\r\n", true),
            ("hOST: A.test.:8080\r\nCookie: x\r\n", true),
            ("", false),
            ("Host: a.test\r\n", false),
            ("Host: b.test:8080\r\n", false),
            ("Host: a.test:8080/x\r\n", false),
            ("Host: a.test:8080/\r\n", false),
            ("Host: a.test:8080#c.test\r\n", false),
            ("Host: a.test:8080?c.test\r\n", false),
            ("Host: a.test:8080\\\r\n", false),
            ("Host: a.te\tst:8080\r\n", false),
            ("Host: %61.test:8080\r\n", false),
            ("Host: a.test:8080\r\nHost: a.test:8080\r\n", false),
            ("Host: a.test:8080\r\nX-Forwarded-Host: b.test\r\n", false),
            ("Host: a.test:8080\r\nX-Original-URL: /admin\r\n", false),
        ] {
            assert_eq!(is_for(&http1(headers), &target), expected, "{headers:?}");
        }
        for (trailer, expected) in [
            ("X-Sum: 1", true),
            ("X-Forwarded-Host: b.test", false),
            ("Host: b.test", false),
        ] {
            let message = format!(
                "POST / HTTP/1.1\r\nHost: a.test:8080\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n{trailer}\r\n\r\n"
            );
            let message = Message::Http1(message.as_str().into());
            assert_eq!(is_for(&message, &target), expected, "{trailer}");
        }
        let (target, _) = Target::from_url("https://a.test").unwrap();
        for (fields, expected) in [
            (&[(":authority", "a.test")][..], true),
            (&[(":authority", "b.test")], false),
            (&[(":authority", "a.test"), ("host", "b.test")], false),
            (&[("host", "a.test")], false),
        ] {
            assert_eq!(is_for(&http2(fields), &target), expected, "{fields:?}");
        }
        let Message::Http2(mut request) = http2(&[(":authority", "a.test")]) else {
            panic!()
        };
        request.trailers = vec![Field::new("x-forwarded-host", "b.test")];
        assert!(!is_for(&Message::Http2(request), &target));
    }

    #[test]
    fn a_path_leaves_as_it_was_checked() {
        for (path, is_fine) in [("/a%2fb?c=%20", true), ("/a#b", false), ("/a b", false)] {
            let Message::Http2(request) = http2(&[
                (":method", "GET"),
                (":scheme", "https"),
                (":authority", "a.test"),
                (":path", path),
            ]) else {
                panic!()
            };
            assert_eq!(http2_request(&request).is_some(), is_fine, "{path}");
        }
    }
}
