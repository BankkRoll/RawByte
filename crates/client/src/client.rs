//! Sending one message, from the first check to the result.

use std::{
    fmt,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use rawbyte_core::{
    Timestamp,
    id::{IdentityId, ProjectId},
};
use rawbyte_gate::{Browsing, Gate, GateError, Host, Scheme, Target, TestKind};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::{
    ClientAuthentication, ClientError, ConnectionDetails, Field, HandshakeProblem, Http2Settings,
    Message, Payload, Response, ResponseLimits, Sent, Sink, Timeouts, Timings, TlsError,
    TlsSettings,
    announce::{Asking, Cleared, MessagePreview, Way},
    connection::{Connection, Key, Opening, Pool, open},
    exchange::Transfer,
    http1_exchange::Http1Exchange,
    http2,
    reading::upload_length,
    upload::{Upload, Uploading},
};

/// Which name the TLS handshake carries.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ServerName {
    /// The host of the connection, if it is a name.
    #[default]
    Target,
    /// Another name. It has to be in scope as well.
    Other(Host),
    /// None at all.
    Omit,
}

/// Whether a failed request may be sent again.
///
/// A repeated request is a new request: it is checked and counted again. It is only repeated while
/// no part of a response has arrived, which for HTTP/2 means no complete head. The sink also gets
/// the raw bytes with which an HTTP/2 server refused an earlier attempt.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Retry {
    /// Send once.
    #[default]
    Never,
    /// Up to this many more times, when the server certainly did not act on it: nothing left, or
    /// an HTTP/2 server said so.
    IfUnprocessed(u8),
    /// Up to this many more times, even if the server may have acted on it.
    EvenIfProcessed(u8),
}

/// How to send a message.
#[derive(Clone, Debug)]
pub struct Options {
    /// Settings for HTTPS. Requests share a connection only if they share this `Arc`.
    pub tls: Option<Arc<TlsSettings>>,
    /// Name in the TLS handshake.
    pub server_name: ServerName,
    /// Settings for HTTP/2.
    pub http2: Http2Settings,
    /// Uses an open connection if there is one, and leaves this one open.
    pub reuse: bool,
    /// Repeats a failed request.
    pub retry: Retry,
    /// Time limits.
    pub timeouts: Timeouts,
    /// Limits on the response.
    pub limits: ResponseLimits,
    /// Most bytes of a request.
    pub most_request_bytes: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            tls: None,
            server_name: ServerName::Target,
            http2: Http2Settings::default(),
            reuse: true,
            retry: Retry::Never,
            timeouts: Timeouts::default(),
            limits: ResponseLimits::default(),
            most_request_bytes: 16 * 1024 * 1024,
        }
    }
}

/// A message and where to send it.
#[derive(Clone, Debug)]
pub struct Request {
    /// Where the connection goes. The message may name other hosts, as long as all are in scope.
    pub target: Target,
    /// What is sent.
    pub message: Message,
    /// How it is sent.
    pub options: Options,
}

/// On whose behalf a request is sent.
///
/// SECURITY: the engine fills this in. A tool, pack or model must not choose its own kind of test
/// or the identity.
#[derive(Clone, Debug)]
pub struct Sender {
    /// Project of the request.
    pub project: ProjectId,
    /// Identity whose session it uses, or `None` for an anonymous one.
    pub identity: Option<IdentityId>,
    /// What the tool is doing.
    pub kind: TestKind,
    /// Ends the exchange when cancelled.
    pub cancel: CancellationToken,
}

/// One request that a server could see, as it was announced to the gate.
#[derive(Clone, PartialEq, Eq)]
pub struct Announced {
    /// Host that the request names, or the host of the connection.
    pub host: Host,
    /// Path as sent.
    pub path: String,
}

impl fmt::Debug for Announced {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // A path can carry a token.
        write!(f, "Announced({}, ..)", self.host)
    }
}

/// What the gate allowed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Decision {
    /// Every request that was announced and counted. More than one means that a server could see
    /// a request hidden in the message.
    pub announced: Vec<Announced>,
    /// Every host that was found in the message and allowed.
    pub hosts: Vec<Target>,
    /// Names of headers that were added because the program requires them.
    pub added_headers: Vec<Vec<u8>>,
    /// Whether an upstream proxy looked up the name, so that no address was checked.
    pub has_reduced_checks: bool,
}

/// One message and everything that came back.
#[derive(Clone)]
pub struct Exchange {
    /// When it started.
    pub started: Timestamp,
    /// Where the connection went.
    pub target: Target,
    /// The message exactly as it was sent, with added headers. `None` if it was refused before.
    pub message: Option<Message>,
    /// How much of it left.
    pub sent: Sent,
    /// Interim responses, such as `103 Early Hints`.
    pub interim: Vec<Response>,
    /// Responses in order. Usually there is one. The last one may be incomplete.
    pub responses: Vec<Response>,
    /// First bytes that followed the last expected response.
    pub surplus: Vec<u8>,
    /// The connection, if there was one.
    pub connection: Option<ConnectionDetails>,
    /// What the gate allowed.
    pub decision: Decision,
    /// How long each part took.
    pub timings: Timings,
    /// How often the message was sent before this result.
    pub earlier_attempts: u8,
}

impl fmt::Debug for Exchange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The surplus comes from the target and can hold a session.
        f.debug_struct("Exchange")
            .field("started", &self.started)
            .field("target", &self.target)
            .field("message", &self.message)
            .field("sent", &self.sent)
            .field("interim", &self.interim)
            .field("responses", &self.responses)
            .field("surplus_bytes", &self.surplus.len())
            .field("connection", &self.connection)
            .field("decision", &self.decision)
            .field("timings", &self.timings)
            .field("earlier_attempts", &self.earlier_attempts)
            .finish_non_exhaustive()
    }
}

impl Exchange {
    /// The first response.
    pub fn response(&self) -> Option<&Response> {
        self.responses.first()
    }
}

/// A failed exchange, with everything that happened before the failure.
#[derive(Debug, thiserror::Error)]
#[error("{error}")]
pub struct Failed {
    /// Why it failed.
    #[source]
    pub error: ClientError,
    /// What was sent and received until then.
    pub exchange: Exchange,
    /// Whether the server certainly did not act on the request.
    pub is_unprocessed: bool,
}

/// Sends messages through the gate. Clones share their open connections.
#[derive(Clone)]
pub struct Client {
    gate: Gate,
    opening: Opening,
    pool: Arc<Pool>,
    connections: Arc<AtomicU64>,
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Client(..)")
    }
}

impl Client {
    /// Creates a client that has no way out except this gate.
    ///
    /// Its connections are always tests, with the rate, the number at once and the budget of the
    /// gate. Nothing that a request says can change that.
    pub fn new(gate: Gate) -> Self {
        Self::with(gate.clone(), Opening::Testing(gate))
    }

    /// Creates a client for requests of a person's own browsing that are in scope.
    ///
    /// Only the opening of a connection differs: it has no rate, no most at once and no budget,
    /// and the gate closes it at a stop, but not when the scope narrows. Every message is read and
    /// checked against the scope as with [`Client::new`], before and while it is sent, so a
    /// request out of scope is refused here as well. Its connections are its own, and it ignores
    /// [`Retry`], because only the person may repeat what a page did.
    ///
    /// SECURITY: `browsing` has to come from the same gate, whose scope is the one that counts.
    /// Never give this client to a tool, pack, script or model, nor to a browser that one of them
    /// controls: it has no limits.
    pub fn for_browsing(gate: Gate, browsing: Arc<Browsing>) -> Self {
        Self::with(gate, Opening::Browsing(browsing))
    }

    fn with(gate: Gate, opening: Opening) -> Self {
        Self {
            gate,
            opening,
            pool: Arc::default(),
            connections: Arc::default(),
        }
    }

    /// Closes every unused connection and returns how many there were.
    pub fn close_idle(&self) -> usize {
        self.pool.clear()
    }

    /// Sends a message exactly as written, if every request that a server could see in it is in
    /// scope.
    ///
    /// 1. Read the message in every reasonable way and check each host with each path.
    /// 2. Connect, or take an unused connection of the same project, identity and settings.
    /// 3. Announce and count each request, and add the headers that the program requires.
    /// 4. Read and check the final bytes again, then send them, checking before each part.
    /// 5. Check again for each part of the answer, and end the exchange if it is out of scope now.
    ///
    /// # Errors
    ///
    /// The failure says how much was sent, and holds whatever arrived before it.
    pub async fn send(
        &self,
        request: &Request,
        sender: &Sender,
        sink: &mut dyn Sink,
    ) -> Result<Exchange, Box<Failed>> {
        let mut earlier_attempts = 0;
        loop {
            let result = self
                .send_once(request, None, sender, sink, earlier_attempts)
                .await;
            let failed = match result {
                Ok(exchange) => return Ok(exchange),
                Err(failed) => failed,
            };
            let has_answer = failed.exchange.timings.first_received.is_some();
            let left = match request.options.retry {
                _ if matches!(self.opening, Opening::Browsing(_)) => 0,
                Retry::IfUnprocessed(most) if failed.is_unprocessed => most,
                Retry::Never | Retry::IfUnprocessed(_) => 0,
                Retry::EvenIfProcessed(most) => most,
            };
            // An HTTP/2 server that refuses a request has to say so, which is not an answer.
            let may_repeat = !has_answer || failed.is_unprocessed;
            if !may_repeat || earlier_attempts >= left || !is_worth_repeating(&failed.error) {
                return Err(failed);
            }
            earlier_attempts = earlier_attempts.saturating_add(1);
        }
    }

    /// Sends a request whose body arrives while it is sent, so it never has to fit in memory.
    ///
    /// The message is only the head, and [`upload_length`](crate::upload_length) says whether it
    /// can be sent like this. It passes the same checks as with [`Client::send`].
    ///
    /// SECURITY: a body in memory is searched for hidden requests before anything is sent, and
    /// each of them is checked against the scope. That is impossible here. So a body with anything
    /// that looks like one ends the exchange with [`Unclear::Upload`](crate::Unclear::Upload),
    /// before the byte that would complete it. The server may have received the part before.
    ///
    /// It is never repeated, and has a new connection for itself.
    ///
    /// # Errors
    ///
    /// As with [`Client::send`]. The message of the exchange holds the head only.
    pub async fn send_upload(
        &self,
        head: &Request,
        upload: Upload,
        sender: &Sender,
        sink: &mut dyn Sink,
    ) -> Result<Exchange, Box<Failed>> {
        self.send_once(head, Some(upload), sender, sink, 0).await
    }

    /// Says what [`Client::send`] would do with a message now. It opens no connection, looks up no
    /// name and counts nothing.
    ///
    /// # Errors
    ///
    /// Fails when nobody can say where the message could go, or when it cannot be sent this way.
    pub async fn preview(
        &self,
        request: &Request,
        sender: &Sender,
    ) -> Result<MessagePreview, ClientError> {
        if size_of(&request.message)
            > u64::try_from(request.options.most_request_bytes).unwrap_or(u64::MAX)
        {
            return Err(ClientError::TooLarge);
        }
        let asking = Asking {
            gate: self.gate.clone(),
            kind: sender.kind,
            connection: request.target.clone(),
            server_name: key(request, sender)?.server_name,
            has_upload: false,
        };
        asking.preview(&request.message).await
    }

    async fn send_once(
        &self,
        request: &Request,
        upload: Option<Upload>,
        sender: &Sender,
        sink: &mut dyn Sink,
        earlier_attempts: u8,
    ) -> Result<Exchange, Box<Failed>> {
        let mut exchange = Exchange {
            started: Timestamp::now(),
            target: request.target.clone(),
            message: None,
            sent: Sent {
                total: size_of(&request.message),
                ..Sent::default()
            },
            interim: Vec::new(),
            responses: Vec::new(),
            surplus: Vec::new(),
            connection: None,
            decision: Decision::default(),
            timings: Timings::default(),
            earlier_attempts,
        };
        let start = Instant::now();
        let mut is_refused = false;
        let result = self
            .exchange(
                request,
                upload,
                sender,
                sink,
                &mut exchange,
                start,
                &mut is_refused,
            )
            .await;
        exchange.timings.finished = Some(start.elapsed());
        match result {
            Ok(()) => Ok(exchange),
            Err(error) => Err(Box::new(Failed {
                error: self.explain(error, &exchange),
                is_unprocessed: is_refused || exchange.sent.is_nothing(),
                exchange,
            })),
        }
    }

    /// A connection that the gate closed looks like any other broken one, so ask the gate.
    fn explain(&self, error: ClientError, exchange: &Exchange) -> ClientError {
        if is_lost(&error) && self.gate.is_stopped() {
            return GateError::Stopped.into();
        }
        // With TLS 1.3 a server refuses a missing certificate only after the handshake.
        let tls = exchange.connection.as_ref().and_then(|c| c.tls.as_ref());
        let is_missing =
            tls.is_some_and(|tls| tls.client_certificate == ClientAuthentication::Missing);
        if is_missing
            && let ClientError::Connection(source) = &error
            && is_alert(source)
        {
            return TlsError::Handshake(HandshakeProblem::CertificateRequired).into();
        }
        error
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "each one is a separate part of the exchange, and only one caller exists"
    )]
    async fn exchange(
        &self,
        request: &Request,
        upload: Option<Upload>,
        sender: &Sender,
        sink: &mut dyn Sink,
        exchange: &mut Exchange,
        start: Instant,
        is_refused: &mut bool,
    ) -> Result<(), ClientError> {
        let options = &request.options;
        if exchange.sent.total > u64::try_from(options.most_request_bytes).unwrap_or(u64::MAX) {
            return Err(ClientError::TooLarge);
        }
        let key = key(request, sender)?;
        let asking = Asking {
            gate: self.gate.clone(),
            kind: sender.kind,
            connection: request.target.clone(),
            server_name: key.server_name.clone(),
            has_upload: upload.is_some(),
        };
        // Checked before the connection opens, so that a refused message contacts nobody.
        let reading = asking.read(&request.message)?;
        let (mut connection, cleared) = tokio::select! {
            biased;
            () = sender.cancel.cancelled() => return Err(ClientError::Cancelled),
            () = tokio::time::sleep_until(crate::exchange::later(start, options.timeouts.total)) => {
                return Err(ClientError::TimedOut(crate::Step::Total));
            }
            ready = async {
                asking.check(&reading, Way::Unknown).await?;
                self.prepare(request, &key, &asking, exchange, start).await
            } => ready?,
        };
        exchange.connection = Some(connection.details.clone());
        exchange.decision = decision(&cleared, &request.target);
        let upload = upload.map(|upload| {
            let length = match &cleared.message {
                Message::Http1(head) => upload_length(head.wire_bytes()),
                Message::Http2(_) => None,
            };
            let length = length.unwrap_or(0);
            (Uploading::new(upload, length), length)
        });
        let follows = upload.as_ref().map_or(0, |(_, length)| *length);
        exchange.sent.total = size_of(&cleared.message).saturating_add(follows);
        exchange.message = Some(cleared.message.clone());
        sink.sending(exchange).map_err(ClientError::Sink)?;

        let result = run(
            &mut connection,
            &cleared,
            upload.map(|(upload, _)| upload),
            sender,
            options,
            sink,
            exchange,
            start,
            is_refused,
        )
        .await;
        if result.as_ref().is_err_and(is_lost) {
            // The gate closes a connection when the scope narrows. Then this names the reason.
            cleared.check().await?;
        }
        // The requests are over before the connection can be used again.
        drop(cleared);
        if result? && options.reuse {
            self.pool.put(key, connection);
        }
        Ok(())
    }

    /// Finds a connection and announces the message on it.
    async fn prepare(
        &self,
        request: &Request,
        key: &Key,
        asking: &Asking,
        exchange: &mut Exchange,
        start: Instant,
    ) -> Result<(Connection, Cleared), ClientError> {
        let timeouts = &request.options.timeouts;
        // An upload cannot be repeated, and the server may just be closing an unused connection.
        while request.options.reuse
            && !asking.has_upload
            && let Some(connection) = self.pool.take(key).await
        {
            let way = connection.way();
            let announced = asking
                .announce(&connection.requests, &request.message, way, timeouts.turn)
                .await;
            match announced {
                // The gate closed this one in the meantime. Nothing was sent on it.
                Err(ClientError::Gate(GateError::Closed)) => {}
                announced => return Ok((connection, announced?)),
            }
        }
        let number = self.connections.fetch_add(1, Ordering::SeqCst);
        let timings = &mut exchange.timings;
        let opened = open(
            &self.opening,
            key,
            &self.pool,
            number,
            timeouts,
            start,
            timings,
        )
        .await;
        let connection = opened.map_err(|(error, details)| {
            exchange.connection = details.map(|details| *details);
            error
        })?;
        exchange.connection = Some(connection.details.clone());
        let way = connection.way();
        let cleared = asking
            .announce(&connection.requests, &request.message, way, timeouts.turn)
            .await?;
        Ok((connection, cleared))
    }
}

/// Whether the other side ended the connection with a TLS alert.
fn is_alert(error: &std::io::Error) -> bool {
    error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<rustls::Error>())
        .is_some_and(|error| matches!(error, rustls::Error::AlertReceived(_)))
}

/// Whether the connection broke, for whatever reason.
const fn is_lost(error: &ClientError) -> bool {
    matches!(
        error,
        ClientError::Connection(_) | ClientError::Closed | ClientError::Tls(_)
    )
}

/// Moves the bytes, and returns whether the connection can be used again.
#[expect(
    clippy::too_many_arguments,
    reason = "each one is a separate part of the exchange, and only one caller exists"
)]
async fn run(
    connection: &mut Connection,
    cleared: &Cleared,
    upload: Option<Uploading>,
    sender: &Sender,
    options: &Options,
    sink: &mut dyn Sink,
    exchange: &mut Exchange,
    start: Instant,
    is_refused: &mut bool,
) -> Result<bool, ClientError> {
    let transfer = Transfer {
        is_encrypted: connection.details.tls.is_some(),
        wire: &mut connection.wire,
        taken: &connection.taken,
        cleared,
        cancel: &sender.cancel,
        timeouts: &options.timeouts,
        start,
        sent: &mut exchange.sent,
        timings: &mut exchange.timings,
    };
    match (&cleared.message, &mut connection.http2) {
        (Message::Http1(bytes), None) => {
            let expected = cleared.reading.requests.iter();
            let expected = expected.map(|request| request.is_head).collect();
            let mut protocol = Http1Exchange::new(bytes.clone(), expected, options.limits);
            if let Some(upload) = upload {
                protocol = protocol.with_upload(upload);
            }
            let result = transfer.run(&mut protocol, sink).await;
            let received = protocol.into_result();
            exchange.interim = received.interim;
            exchange.responses = received.responses;
            exchange.surplus = received.surplus;
            result?;
            // SECURITY: after a message with several readings, or an incomplete one, the server
            // may hold back bytes that would join the next request.
            let is_whole = exchange.sent.is_all() && cleared.reading.is_clear;
            Ok(is_whole && received.is_reusable)
        }
        (Message::Http2(request), Some(state)) => {
            let mut protocol = http2::Exchange::new(state, request, options.limits);
            let result = transfer.run(&mut protocol, sink).await;
            *is_refused = protocol.is_unprocessed;
            let has_started = crate::exchange::Protocol::has_started(&protocol);
            let (interim, response) = protocol.into_responses();
            exchange.interim = interim;
            if has_started {
                exchange.responses.push(response);
            }
            result?;
            Ok(exchange.sent.is_all() && state.can_continue())
        }
        _ => Err(ClientError::Settings(
            "the message does not fit the HTTP version of the connection",
        )),
    }
}

fn key(request: &Request, sender: &Sender) -> Result<Key, ClientError> {
    let Request {
        target,
        message,
        options,
    } = request;
    let tls = match (target.scheme, &options.tls) {
        (Scheme::Https, Some(tls)) => Some(Arc::clone(tls)),
        (Scheme::Https, None) => {
            return Err(ClientError::Settings("HTTPS needs TLS settings"));
        }
        (Scheme::Http, _) => None,
        (Scheme::Tcp, _) => {
            return Err(ClientError::Settings("use http or https as the scheme"));
        }
    };
    let server_name = match (&tls, &options.server_name) {
        (None, ServerName::Target) | (Some(_), ServerName::Omit) => None,
        (None, _) => {
            return Err(ClientError::Settings(
                "only HTTPS carries a TLS server name",
            ));
        }
        // An address is never sent as a server name.
        (Some(_), ServerName::Target) => Some(target.host.clone()).filter(|h| h.name().is_some()),
        (Some(_), ServerName::Other(host)) if host.name().is_none() => {
            return Err(ClientError::Settings(
                "a TLS server name cannot be an address",
            ));
        }
        (Some(_), ServerName::Other(host)) => Some(host.clone()),
    };
    let http2 = match message {
        Message::Http1(_) => None,
        Message::Http2(_) => {
            options.http2.check()?;
            Some(options.http2.clone())
        }
    };
    Ok(Key {
        project: sender.project,
        identity: sender.identity,
        kind: sender.kind,
        verified_name: server_name.clone().unwrap_or_else(|| target.host.clone()),
        target: target.clone(),
        server_name,
        tls,
        http2,
    })
}

fn decision(cleared: &Cleared, target: &Target) -> Decision {
    let reading = &cleared.reading;
    Decision {
        announced: reading
            .requests
            .iter()
            .map(|request| Announced {
                host: request.host.clone().unwrap_or_else(|| target.host.clone()),
                path: request.path.clone(),
            })
            .collect(),
        hosts: reading.hosts.iter().map(|h| h.value.clone()).collect(),
        added_headers: cleared.added.clone(),
        has_reduced_checks: cleared.way == Way::ByProxy,
    }
}

/// Bytes of a message, counted as in [`Sent`].
fn size_of(message: &Message) -> u64 {
    match message {
        Message::Http1(bytes) => u64::try_from(bytes.wire_bytes().len()).unwrap_or(u64::MAX),
        Message::Http2(request) => http2::size_of(request),
    }
}

/// Whether the same request could succeed if it is sent again.
///
/// Not if this machine has no free port: another attempt at once would only need one more.
const fn is_worth_repeating(error: &ClientError) -> bool {
    matches!(
        error,
        ClientError::Connection(_)
            | ClientError::Closed
            | ClientError::Http2(_)
            | ClientError::TimedOut(_)
            | ClientError::Gate(GateError::Connect(_) | GateError::Closed)
    )
}

impl From<Payload> for Message {
    fn from(bytes: Payload) -> Self {
        Self::Http1(bytes)
    }
}

impl From<Vec<Field>> for Message {
    fn from(fields: Vec<Field>) -> Self {
        Self::Http2(crate::Http2Request {
            fields,
            ..crate::Http2Request::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use std::io::ErrorKind;

    use rawbyte_gate::GateError;

    use super::is_worth_repeating;

    #[test]
    fn a_machine_without_free_ports_is_not_asked_again() {
        let refused = GateError::Connect(ErrorKind::ConnectionRefused.into());
        assert!(is_worth_repeating(&refused.into()));
        let no_port = GateError::NoLocalPort(ErrorKind::AddrInUse.into());
        assert!(!is_worth_repeating(&no_port.into()));
    }
}
