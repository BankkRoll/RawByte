//! A small HTTP/1.1 server that sends exact bytes.
//!
//! It is strict about what it accepts, so that a test notices when a client sends something odd
//! by mistake: one `Host`, no `Content-Length` next to `Transfer-Encoding`, CRLF line ends.

use std::{sync::Arc, time::Duration};

use rawbyte_lab_support::{
    guard::HostGuard,
    listen::{Bound, Stream},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    time::timeout,
};
use tokio_util::sync::CancellationToken;

use crate::answers::Answers;

const MAX_HEAD_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 1024 * 1024;
const IDLE: Duration = Duration::from_secs(10);

/// Path that returns the request body.
const ECHO: &str = "/echo";

#[derive(Debug, PartialEq, Eq)]
struct Head {
    method: String,
    path: String,
    hosts: Vec<String>,
    body: Framing,
    close: bool,
    waits_for_continue: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Framing {
    Length(usize),
    Chunked,
}

/// The connection ended, or the client broke a rule and gets this answer.
#[derive(Debug, PartialEq, Eq)]
enum End {
    Closed,
    Refused(&'static str),
}

const BAD_REQUEST: End = End::Refused("400 Bad Request");
const TOO_LARGE: End = End::Refused("413 Content Too Large");
const WRONG_HOST: End = End::Refused("421 Misdirected Request");

pub(crate) async fn serve(bound: Bound, stop: CancellationToken, answers: Arc<Answers>) {
    let guard = HostGuard::new(bound.address);
    bound
        .serve(stop, move |stream| {
            let mut connection = Connection {
                stream,
                pending: Vec::new(),
            };
            let answers = Arc::clone(&answers);
            async move {
                if let End::Refused(status) = connection.run(guard, &answers).await {
                    let answer = format!(
                        "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    );
                    // The client may already be gone, and then nobody needs the answer.
                    let _ = connection.stream.write_all(answer.as_bytes()).await;
                }
                let _ = connection.stream.shutdown().await;
            }
        })
        .await;
}

struct Connection {
    stream: Box<dyn Stream>,
    /// Bytes that arrived but belong to a later part, as with pipelined requests.
    pending: Vec<u8>,
}

impl Connection {
    async fn run(&mut self, guard: HostGuard, answers: &Answers) -> End {
        loop {
            match self.exchange(guard, answers).await {
                Ok(true) => {}
                Ok(false) => return End::Closed,
                Err(end) => return end,
            }
        }
    }

    /// Answers one request and returns whether the connection stays open.
    async fn exchange(&mut self, guard: HostGuard, answers: &Answers) -> Result<bool, End> {
        let head = parse_head(&self.take_until(b"\r\n\r\n", MAX_HEAD_BYTES).await?)?;
        if !matches!(head.hosts.as_slice(), [host] if guard.allows(host)) {
            return Err(WRONG_HOST);
        }
        if head.waits_for_continue {
            self.send(b"HTTP/1.1 100 Continue\r\n\r\n").await?;
        }
        let body = match head.body {
            Framing::Length(length) => self.take(length).await?,
            Framing::Chunked => self.take_chunked().await?,
        };
        if head.path == ECHO && head.method == "POST" {
            let start = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\n\r\n",
                body.len()
            );
            self.send(start.as_bytes()).await?;
            self.send(&body).await?;
            return Ok(!head.close);
        }
        let page = answers
            .page
            .iter()
            .find(|page| page.method == head.method && page.path == head.path);
        let Some(page) = page else {
            self.send(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")
                .await?;
            return Ok(!head.close);
        };
        self.send(&page.answer.0).await?;
        Ok(!head.close && !page.close)
    }

    async fn send(&mut self, bytes: &[u8]) -> Result<(), End> {
        match timeout(IDLE, self.stream.write_all(bytes)).await {
            Ok(Ok(())) => Ok(()),
            _ => Err(End::Closed),
        }
    }

    async fn fill(&mut self) -> Result<(), End> {
        match timeout(IDLE, self.stream.read_buf(&mut self.pending)).await {
            Ok(Ok(count)) if count > 0 => Ok(()),
            _ => Err(End::Closed),
        }
    }

    /// Takes everything up to and including the marker.
    async fn take_until(&mut self, marker: &[u8], limit: usize) -> Result<Vec<u8>, End> {
        loop {
            let found = self
                .pending
                .windows(marker.len())
                .position(|window| window == marker)
                .and_then(|start| start.checked_add(marker.len()));
            match found {
                Some(end) if end <= limit => return self.take(end).await,
                None if self.pending.len() < limit => self.fill().await?,
                _ => return Err(TOO_LARGE),
            }
        }
    }

    async fn take(&mut self, length: usize) -> Result<Vec<u8>, End> {
        if length > MAX_BODY_BYTES {
            return Err(TOO_LARGE);
        }
        while self.pending.len() < length {
            self.fill().await?;
        }
        let rest = self.pending.split_off(length);
        Ok(std::mem::replace(&mut self.pending, rest))
    }

    async fn take_chunked(&mut self) -> Result<Vec<u8>, End> {
        let mut body = Vec::new();
        loop {
            let line = self.take_until(b"\r\n", MAX_HEAD_BYTES).await?;
            let size = parse_chunk_size(&line)?;
            if size == 0 {
                while self.take_until(b"\r\n", MAX_HEAD_BYTES).await? != b"\r\n" {}
                return Ok(body);
            }
            if body.len().saturating_add(size) > MAX_BODY_BYTES {
                return Err(TOO_LARGE);
            }
            body.append(&mut self.take(size).await?);
            if self.take(2).await? != b"\r\n" {
                return Err(BAD_REQUEST);
            }
        }
    }
}

fn parse_chunk_size(line: &[u8]) -> Result<usize, End> {
    let text = str::from_utf8(line).map_err(|_| BAD_REQUEST)?;
    let size = text.split(';').next().unwrap_or_default().trim();
    if size.is_empty() || !size.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(BAD_REQUEST);
    }
    usize::from_str_radix(size, 16).map_err(|_| TOO_LARGE)
}

fn parse_head(bytes: &[u8]) -> Result<Head, End> {
    // Header values may hold bytes above 7F. Reading them as Latin-1 keeps each byte apart.
    let text: String = bytes.iter().copied().map(char::from).collect();
    let mut lines = text.trim_end_matches("\r\n").split("\r\n");
    let mut start = lines.next().unwrap_or_default().split(' ');
    let (Some(method), Some(target), Some(version), None) =
        (start.next(), start.next(), start.next(), start.next())
    else {
        return Err(BAD_REQUEST);
    };
    let is_token = |text: &str| !text.is_empty() && text.bytes().all(is_token_byte);
    if !is_token(method) || !matches!(version, "HTTP/1.1" | "HTTP/1.0") {
        return Err(BAD_REQUEST);
    }
    let (authority, path) = split_target(target)?;

    let mut head = Head {
        method: method.to_owned(),
        path: path.to_owned(),
        hosts: Vec::new(),
        body: Framing::Length(0),
        close: version == "HTTP/1.0",
        waits_for_continue: false,
    };
    let mut lengths = Vec::new();
    let mut chunked = false;
    for line in lines {
        let (name, value) = line.split_once(':').ok_or(BAD_REQUEST)?;
        if !is_token(name) || value.contains(['\r', '\n', '\0']) {
            return Err(BAD_REQUEST);
        }
        let value = value.trim_matches([' ', '\t']);
        match name.to_ascii_lowercase().as_str() {
            "host" => head.hosts.push(value.to_owned()),
            "content-length" => lengths.push(parse_length(value)?),
            "transfer-encoding" if value.eq_ignore_ascii_case("chunked") && !chunked => {
                chunked = true;
            }
            "transfer-encoding" => return Err(BAD_REQUEST),
            "connection" => {
                head.close |= value
                    .split(',')
                    .any(|part| part.trim().eq_ignore_ascii_case("close"));
            }
            "expect" => head.waits_for_continue |= value.eq_ignore_ascii_case("100-continue"),
            _ => {}
        }
    }
    head.body = match (chunked, lengths.as_slice()) {
        (true, []) => Framing::Chunked,
        (false, []) => Framing::Length(0),
        (false, [length]) => Framing::Length(*length),
        _ => return Err(BAD_REQUEST),
    };
    // A proxy-style target names the host as well, and both must agree.
    if authority.is_some_and(|name| head.hosts.iter().any(|host| host != name)) {
        return Err(WRONG_HOST);
    }
    Ok(head)
}

fn split_target(target: &str) -> Result<(Option<&str>, &str), End> {
    if target.starts_with('/') {
        return Ok((None, target));
    }
    let rest = target.strip_prefix("http://").ok_or(BAD_REQUEST)?;
    let slash = rest.find('/').ok_or(BAD_REQUEST)?;
    rest.split_at_checked(slash)
        .map(|(host, path)| (Some(host), path))
        .ok_or(BAD_REQUEST)
}

fn parse_length(value: &str) -> Result<usize, End> {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return Err(BAD_REQUEST);
    }
    value.parse().map_err(|_| TOO_LARGE)
}

fn is_token_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{Framing, parse_chunk_size, parse_head};

    #[test]
    fn reads_a_request_head() {
        let head = parse_head(
            b"POST /echo?x=1 HTTP/1.1\r\nHOST:  127.0.0.1:1 \r\nTransfer-Encoding: Chunked\r\n\r\n",
        )
        .unwrap();
        assert_eq!(
            (head.method.as_str(), head.path.as_str()),
            ("POST", "/echo?x=1")
        );
        assert_eq!(head.hosts, ["127.0.0.1:1"]);
        assert_eq!(head.body, Framing::Chunked);
        assert!(!head.close);
    }

    #[test]
    fn refuses_heads_that_two_servers_could_read_differently() {
        for lines in [
            "Content-Length: 1\r\nTransfer-Encoding: chunked",
            "Content-Length: 1\r\nContent-Length: 1",
            "Content-Length: +1",
            "Content-Length:",
            "Transfer-Encoding: chunked\r\nTransfer-Encoding: chunked",
            "Transfer-Encoding: gzip, chunked",
            "Bad Name: x",
            "Name : x",
            " folded: x",
            "no colon",
            "X: a\nb",
        ] {
            let text = format!("POST / HTTP/1.1\r\nHost: a\r\n{lines}\r\n\r\n");
            assert!(parse_head(text.as_bytes()).is_err(), "accepted {lines:?}");
        }
        for line in [
            "GET /",
            "GET  / HTTP/1.1",
            "GET / HTTP/2.0",
            "GET x HTTP/1.1",
            "",
        ] {
            let text = format!("{line}\r\nHost: a\r\n\r\n");
            assert!(parse_head(text.as_bytes()).is_err(), "accepted {line:?}");
        }
    }

    proptest! {
        #[test]
        fn parsing_never_panics(bytes in proptest::collection::vec(any::<u8>(), 0..200)) {
            let _ = parse_head(&bytes);
            let _ = parse_chunk_size(&bytes);
        }
    }
}
