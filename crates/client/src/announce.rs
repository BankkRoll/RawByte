//! Tells the gate the truth about a message, before and while it is sent.

use std::{fmt, net::IpAddr};

use memchr::memchr;
use rawbyte_gate::{
    Gate, GateError, Header, Host, LimitError, Outcome, Query, RequestPermit, Requests, Scheme,
    Target, TestKind, explain::Step as Check,
};
use tokio::{
    task::yield_now,
    time::{Instant, sleep},
};

use crate::{
    ClientError, Field, Http2Request, Message, Payload, Place, Step,
    exchange::later,
    reading::{Found, Reading, read_http1, read_http2, read_upload},
};

/// What is known about the way to the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Way {
    /// There is no connection yet.
    Unknown,
    /// The connection goes to this checked address.
    Address(IpAddr),
    /// An upstream proxy looks up the name, so no address was checked.
    ByProxy,
}

/// Who asks, and for which connection.
#[derive(Clone)]
pub(crate) struct Asking {
    pub(crate) gate: Gate,
    pub(crate) kind: TestKind,
    pub(crate) connection: Target,
    pub(crate) server_name: Option<Host>,
    /// Whether the message is only a head, and its body follows later.
    pub(crate) has_upload: bool,
}

impl Asking {
    pub(crate) fn read(&self, message: &Message) -> Result<Reading, ClientError> {
        let name = self.server_name.as_ref();
        Ok(match message {
            Message::Http1(head) if self.has_upload => {
                read_upload(head.wire_bytes(), &self.connection, name)?
            }
            Message::Http2(_) if self.has_upload => {
                return Err(ClientError::Settings("an upload needs an HTTP/1.1 head"));
            }
            Message::Http1(bytes) => read_http1(bytes.wire_bytes(), &self.connection, name)?,
            Message::Http2(request) => read_http2(request, &self.connection, name)?,
        })
    }

    /// Checks every host with every path.
    ///
    /// This asks the gate without counting anything. [`Asking::announce`] counts.
    pub(crate) async fn check(&self, reading: &Reading, way: Way) -> Result<(), ClientError> {
        for host in &reading.hosts {
            if way == Way::ByProxy && host.value.host != self.connection.host {
                // Nobody knows the address, so nobody can say what another name would reach.
                return Err(GateError::WrongConnection.into());
            }
            for path in &reading.paths {
                self.ask(&host.value, path, host.place, false).await?;
                // Long paths take time, and the caller must be able to cancel in between.
                yield_now().await;
            }
        }
        if let Way::Address(address) = way {
            let target = Target {
                host: Host::from_ip(address),
                ..self.connection.clone()
            };
            for path in &reading.paths {
                self.ask(&target, path, Place::Connection, true).await?;
            }
        }
        Ok(())
    }

    pub(crate) async fn preview(&self, message: &Message) -> Result<MessagePreview, ClientError> {
        let reading = self.read(message)?;
        let mut hosts = Vec::new();
        for host in &reading.hosts {
            let mut refusal = None;
            for path in &reading.paths {
                match self.ask(&host.value, path, host.place, false).await {
                    Ok(()) => {}
                    Err(ClientError::NotAllowed { reason, .. }) => refusal = Some(reason),
                    Err(error) => refusal = Some(error.to_string()),
                }
                if refusal.is_some() {
                    break;
                }
                yield_now().await;
            }
            hosts.push(NamedHost {
                place: host.place,
                target: host.value.clone(),
                refusal,
            });
        }
        let (_, added_headers) = add_required(message, &self.gate.required_headers())?;
        Ok(MessagePreview {
            hosts,
            requests: reading.requests.len(),
            added_headers,
        })
    }

    /// Asks about one host and path, and names the one that is not allowed.
    async fn ask(
        &self,
        target: &Target,
        path: &Found<String>,
        host_place: Place,
        only_exclusions: bool,
    ) -> Result<(), ClientError> {
        let Some(blocked) = self
            .blocked(target, Some(&path.value), only_exclusions)
            .await
        else {
            return Ok(());
        };
        if blocked.step == Check::StopSwitch {
            return Err(GateError::Stopped.into());
        }
        let is_host = self.blocked(target, None, only_exclusions).await.is_some();
        Err(ClientError::NotAllowed {
            place: if is_host { host_place } else { path.place },
            reason: blocked.reason.unwrap_or_default(),
        })
    }

    /// The first check that refuses. For the address of a connection only exclusions matter: it
    /// was included by its name.
    async fn blocked(
        &self,
        target: &Target,
        path: Option<&str>,
        only_exclusions: bool,
    ) -> Option<rawbyte_gate::explain::Check> {
        let query = Query {
            target: target.clone(),
            path: path.map(ToOwned::to_owned),
            kind: self.kind,
            lookup: false,
        };
        let checks = self.gate.explain(&query).await.checks.into_iter();
        checks
            .filter(|check| check.outcome == Outcome::Blocked)
            .find(|check| match check.step {
                Check::StopSwitch | Check::Exclusions => true,
                // The permit of the request takes care of limits.
                Check::Limits | Check::Lookup => false,
                _ => !only_exclusions,
            })
    }

    /// Announces and counts every request that a server could see, and adds what the program
    /// requires.
    pub(crate) async fn announce(
        &self,
        requests: &Requests,
        message: &Message,
        way: Way,
        patience: std::time::Duration,
    ) -> Result<Cleared, ClientError> {
        let end = later(Instant::now(), patience);
        let first = self.read(message)?;
        self.check(&first, way).await?;
        let mut permits = Vec::new();
        let mut required = Vec::new();
        for request in &first.requests {
            // The gate wants the scheme and port of the connection. Another one that the message
            // names was checked above.
            let target = Target {
                host: request
                    .host
                    .clone()
                    .unwrap_or_else(|| self.connection.host.clone()),
                ..self.connection.clone()
            };
            let permit = loop {
                required.clear();
                match requests.begin(&target, &request.path, &mut required) {
                    Err(GateError::Limit(LimitError::Rate(wait))) => wait_turn(wait, end).await?,
                    result => break result?,
                }
            };
            permits.push(permit);
        }
        let (message, added) = add_required(message, &required)?;

        // SECURITY: this reads the final bytes. Nothing may change them after this point. The
        // transfer checks this reading before it sends the first part.
        let reading = self.read(&message)?;
        let is_announced = reading.requests == first.requests;
        if !is_announced || !has_required(&message, &required, reading.requests.len()) {
            return Err(ClientError::RequiredHeader);
        }
        Ok(Cleared {
            message,
            added,
            reading,
            way,
            asking: self.clone(),
            _permits: permits,
        })
    }
}

/// The check of [`Client::send`](crate::Client::send) for a message that somebody else sends, such
/// as the handshake of a `WebSocket`.
///
/// The connection stays open after such a message, so ask again before each part that is sent or
/// kept. It counts nothing: announce the message on its connection as well.
pub struct Guard {
    asking: Asking,
    reading: Reading,
    way: Way,
}

impl fmt::Debug for Guard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Guard(..)")
    }
}

impl Guard {
    /// Reads the message in every reasonable way. For HTTPS, the TLS server name has to be the
    /// host of `connection`.
    pub fn new(
        gate: Gate,
        kind: TestKind,
        connection: &Target,
        message: &Message,
    ) -> Result<Self, ClientError> {
        let is_named = connection.scheme == Scheme::Https && connection.host.name().is_some();
        let asking = Asking {
            gate,
            kind,
            connection: connection.clone(),
            server_name: is_named.then(|| connection.host.clone()),
            has_upload: false,
        };
        Ok(Self {
            reading: asking.read(message)?,
            asking,
            way: Way::Unknown,
        })
    }

    /// Takes the address of the open connection into account. `None` means that an upstream proxy
    /// looked it up.
    #[must_use]
    pub fn at(mut self, address: Option<IpAddr>) -> Self {
        self.way = address.map_or(Way::ByProxy, Way::Address);
        self
    }

    /// Whether every host is allowed with every path at this moment.
    ///
    /// # Errors
    ///
    /// [`ClientError::NotAllowed`] names the part of the message that is not allowed, and a stop
    /// is [`GateError::Stopped`].
    pub async fn check(&self) -> Result<(), ClientError> {
        self.asking.check(&self.reading, self.way).await
    }
}

/// A host that some server could read from a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedHost {
    /// Where it stands.
    pub place: Place,
    /// The host with the scheme and port that count for it.
    pub target: Target,
    /// Why it is not allowed with some path of the message, or `None` when it is.
    pub refusal: Option<String>,
}

/// What would happen with a message. See [`Client::preview`](crate::Client::preview).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessagePreview {
    /// Every host, the one of the connection first.
    pub hosts: Vec<NamedHost>,
    /// Requests that would be announced and counted, also hidden ones.
    pub requests: usize,
    /// Names of headers that would be added because the program requires them.
    pub added_headers: Vec<Vec<u8>>,
}

/// Waits for the rate limit, unless that would take longer than the caller allows.
pub(crate) async fn wait_turn(wait: std::time::Duration, end: Instant) -> Result<(), ClientError> {
    if later(Instant::now(), wait) > end {
        return Err(if end <= Instant::now() {
            GateError::Limit(LimitError::Rate(wait)).into()
        } else {
            ClientError::TimedOut(Step::Turn)
        });
    }
    sleep(wait).await;
    Ok(())
}

/// A message whose every reading was checked, counted and allowed.
///
/// SECURITY: only [`Asking::announce`] creates one, and only the message in here is ever written
/// to a connection. The permits end when it is dropped.
pub(crate) struct Cleared {
    pub(crate) message: Message,
    /// Names of the headers that the program requires.
    pub(crate) added: Vec<Vec<u8>>,
    pub(crate) reading: Reading,
    pub(crate) way: Way,
    asking: Asking,
    _permits: Vec<RequestPermit>,
}

impl Cleared {
    /// Checks again, because the scope may have changed. Call it before each part is sent.
    pub(crate) async fn check(&self) -> Result<(), ClientError> {
        self.asking.check(&self.reading, self.way).await
    }
}

/// Adds the program's headers to the first request. Without any, the message stays as it is.
fn add_required(
    message: &Message,
    required: &[Header],
) -> Result<(Message, Vec<Vec<u8>>), ClientError> {
    if required.is_empty() || has_exactly(message, required) {
        return Ok((message.clone(), Vec::new()));
    }
    let message = match message {
        Message::Http1(bytes) => Message::Http1(add_lines(bytes.wire_bytes(), required)?),
        Message::Http2(request) => {
            let mut request = request.clone();
            for header in required {
                let is_same = |field: &Field| is_name(&field.name, &header.name);
                request.fields.retain(|field| !is_same(field));
                request.trailers.retain(|field| !is_same(field));
                let name = header.name.to_ascii_lowercase();
                request.fields.push(Field::new(name, header.value.clone()));
            }
            Message::Http2(request)
        }
    };
    let names = required.iter().map(|header| header.name.clone()).collect();
    Ok((message, names))
}

fn is_name(name: &[u8], expected: &[u8]) -> bool {
    name.trim_ascii().eq_ignore_ascii_case(expected)
}

/// Whether the first request already has each header once, with the right value.
fn has_exactly(message: &Message, required: &[Header]) -> bool {
    let fields: Vec<Field> = match message {
        Message::Http2(Http2Request {
            fields, trailers, ..
        }) => fields.iter().chain(trailers).cloned().collect(),
        Message::Http1(bytes) => head_lines(bytes.wire_bytes())
            .filter_map(|(_, line)| split_line(line))
            .collect(),
    };
    required.iter().all(|header| {
        let mut same = fields
            .iter()
            .filter(|field| is_name(&field.name, &header.name));
        same.next().is_some_and(|field| field.value == header.value) && same.next().is_none()
    })
}

/// Header lines of the first request with their range, line end included.
fn head_lines(bytes: &[u8]) -> impl Iterator<Item = (std::ops::Range<usize>, &[u8])> {
    let mut at = 0_usize;
    let mut has_request_line = false;
    let mut has_ended = false;
    std::iter::from_fn(move || {
        loop {
            let rest = bytes
                .get(at..)
                .filter(|rest| !rest.is_empty() && !has_ended)?;
            let length = memchr(b'\n', rest).map_or(rest.len(), |end| end.saturating_add(1));
            let range = at..at.saturating_add(length);
            at = range.end;
            let line = bytes.get(range.clone())?;
            let is_blank = line.trim_ascii().is_empty();
            if !has_request_line {
                has_request_line = !is_blank;
                continue;
            }
            has_ended = is_blank;
            if has_ended {
                return None;
            }
            return Some((range, line));
        }
    })
}

fn split_line(line: &[u8]) -> Option<Field> {
    let (name, value) = line.split_at_checked(memchr(b':', line)?)?;
    Some(Field::new(name, value.get(1..)?.trim_ascii()))
}

/// Puts the headers directly after the request line, where even a broken head has room, and
/// removes others with the same name.
fn add_lines(bytes: &[u8], required: &[Header]) -> Result<Payload, ClientError> {
    let mut output = Vec::with_capacity(bytes.len().saturating_add(256));
    let blank = bytes
        .iter()
        .take_while(|byte| matches!(byte, b'\r' | b'\n' | b' ' | b'\t'))
        .count();
    let line = bytes.get(blank..).and_then(|rest| memchr(b'\n', rest));
    let first = blank
        .saturating_add(line.ok_or(ClientError::RequiredHeader)?)
        .saturating_add(1);
    let (start, rest) = bytes
        .split_at_checked(first)
        .ok_or(ClientError::RequiredHeader)?;
    if matches!(rest, [b' ' | b'\t', ..]) {
        // The next line would continue the added header.
        return Err(ClientError::RequiredHeader);
    }
    output.extend_from_slice(start);
    for header in required {
        output.extend_from_slice(&header.name);
        output.extend_from_slice(b": ");
        output.extend_from_slice(&header.value);
        output.extend_from_slice(b"\r\n");
    }
    let mut kept = first;
    let mut is_removing = false;
    for (range, line) in head_lines(bytes) {
        let is_continued = matches!(line, [b' ' | b'\t', ..]);
        let is_same = split_line(line).is_some_and(|field| {
            required
                .iter()
                .any(|header| is_name(&field.name, &header.name))
        });
        is_removing = is_same || (is_removing && is_continued);
        if is_removing {
            output.extend_from_slice(bytes.get(kept..range.start).unwrap_or_default());
            kept = range.end;
        }
    }
    output.extend_from_slice(bytes.get(kept..).unwrap_or_default());
    Ok(output.into())
}

/// Whether the message carries each header as often as there are requests in it. The client cannot
/// add one to a hidden request, because that would change the lengths around it.
fn has_required(message: &Message, required: &[Header], requests: usize) -> bool {
    let (fields, body) = match message {
        Message::Http1(bytes) => (&[][..], bytes.wire_bytes()),
        Message::Http2(request) => (request.fields.as_slice(), request.body.wire_bytes()),
    };
    required.iter().all(|header| {
        let is_it =
            |field: &Field| is_name(&field.name, &header.name) && field.value == header.value;
        let in_fields = fields.iter().filter(|field| is_it(field)).count();
        let in_body = body
            .split(|&byte| byte == b'\n')
            .filter_map(split_line)
            .filter(is_it)
            .count();
        in_fields.saturating_add(in_body) >= requests
    })
}

#[cfg(test)]
mod tests {
    use rawbyte_gate::Header;

    use super::{add_required, has_required};
    use crate::Message;

    fn required() -> Vec<Header> {
        vec![Header {
            name: b"X-Program".to_vec(),
            value: b"alex".to_vec(),
        }]
    }

    fn add(text: &str) -> Option<String> {
        let message = Message::Http1(text.into());
        let (message, _) = add_required(&message, &required()).ok()?;
        let Message::Http1(bytes) = message else {
            return None;
        };
        Some(String::from_utf8(bytes.wire_bytes().to_vec()).unwrap())
    }

    #[test]
    fn a_required_header_follows_the_request_line() {
        for (before, after) in [
            (
                "GET / HTTP/1.1\r\nA: b\r\n\r\n",
                "GET / HTTP/1.1\r\nX-Program: alex\r\nA: b\r\n\r\n",
            ),
            (
                "\r\nGET / HTTP/1.1\r\nx-program : other\r\n folded\r\nA: b\r\nX-PROGRAM: x\r\n\r\nX-Program: body",
                "\r\nGET / HTTP/1.1\r\nX-Program: alex\r\nA: b\r\n\r\nX-Program: body",
            ),
            (
                "GET / HTTP/1.1\n\n",
                "GET / HTTP/1.1\nX-Program: alex\r\n\n",
            ),
        ] {
            assert_eq!(add(before).unwrap(), after);
        }
        let same = "GET / HTTP/1.1\r\nA: b\r\nx-program:alex\r\n\r\n";
        assert_eq!(add(same).unwrap(), same, "a correct message was changed");
        assert_eq!(add("GET / HTTP/1.1"), None);
        assert_eq!(add("GET / HTTP/1.1\r\n A: b\r\n\r\n"), None);
    }

    #[test]
    fn hidden_requests_need_the_header_too() {
        let has =
            |text: &str, count| has_required(&Message::Http1(text.into()), &required(), count);
        let one = "GET / HTTP/1.1\r\nX-Program: alex\r\n\r\n";
        assert!(has(one, 1));
        assert!(!has(one, 2));
        assert!(has(&one.repeat(2), 2));
        assert!(!has("GET / HTTP/1.1\r\nX-Program: other\r\n\r\n", 1));
    }
}
