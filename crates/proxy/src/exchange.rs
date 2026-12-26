//! One request in scope: recorded, held if wanted, sent, and answered.
//!
//! Nothing here keeps a queue. The part that reads from the server runs only while no piece waits
//! to be recorded and passed on, so a slow browser or disk slows the server down.

use std::{io, pin::Pin, sync::Arc, time::Duration};

use bytes::Bytes;
use rawbyte_client::{
    Client, ClientError, End, Exchange, Failed, Field, Message, Options, Request, Response,
    ResponseLimits, Sender, Sink, Timeouts, Upload, UploadPlace, UploadSource, upload,
};
use rawbyte_core::Timestamp;
use rawbyte_gate::{Scheme, Target};
use tokio::{
    sync::mpsc,
    time::{Instant, sleep_until, timeout_at},
};

use crate::{
    Action, Content, Decider, Event, Failure, Opening, Outcome, Part, Piece, Problem, Protocol,
    Reply,
    browser::{After, Browser, pieces},
    direct,
    http1::{RequestHead, lists},
    record::Record,
    route::{Lane, Route, lane, route},
    shared::{Lanes, Shared},
    shares::Account,
    socket,
    split::Splitter,
};

/// The browser decides how long it waits, so these only end what nobody would wait for.
const PATIENCE: Duration = Duration::from_hours(24);

/// How long an answer is collected before it is passed on without waiting for a decision.
const COLLECTING: Duration = Duration::from_secs(30);

/// How long a client may pause in the middle of a body that is sent while it arrives.
const PAUSE: Duration = Duration::from_secs(60);

/// A request that was read completely, or up to its body if that is too large for the memory.
pub(crate) struct Incoming {
    /// Number of the browser's connection.
    pub(crate) connection: u64,
    /// Whether it is the first one there. A browser repeats only later ones by itself.
    pub(crate) is_first: bool,
    pub(crate) target: Target,
    pub(crate) method: String,
    pub(crate) path: String,
    /// For the server: with the short target and without lines for the proxy.
    pub(crate) message: Message,
    /// Bytes of a body that is still to come and has to be sent while it arrives.
    pub(crate) upload: u64,
    pub(crate) _memory: Account,
}

/// A part of an answer on its way from the client.
enum Arrived {
    Raw(Bytes),
    Head(Box<Response>),
    Body(Bytes),
}

/// Passes on what arrives. It holds at most what one step of the client reads.
struct Tap {
    is_http2: bool,
    output: mpsc::UnboundedSender<Arrived>,
}

impl Tap {
    fn put(&self, arrived: Arrived) -> io::Result<()> {
        self.output
            .send(arrived)
            .map_err(|_| io::ErrorKind::BrokenPipe.into())
    }
}

impl Sink for Tap {
    fn raw(&mut self, bytes: &[u8]) -> io::Result<()> {
        if self.is_http2 {
            return Ok(());
        }
        self.put(Arrived::Raw(Bytes::copy_from_slice(bytes)))
    }

    fn head(&mut self, response: &Response) -> io::Result<()> {
        if !self.is_http2 {
            return Ok(());
        }
        self.put(Arrived::Head(Box::new(response.clone())))
    }

    fn body(&mut self, _: usize, bytes: &[u8]) -> io::Result<()> {
        if !self.is_http2 {
            return Ok(());
        }
        self.put(Arrived::Body(Bytes::copy_from_slice(bytes)))
    }
}

type Sending = Pin<Box<dyn Future<Output = Result<Exchange, Box<Failed>>> + Send>>;

enum Step {
    Arrived(Arrived),
    Done(Box<Result<Exchange, Box<Failed>>>),
}

/// A request that is being answered.
struct Running {
    sending: Sending,
    input: mpsc::UnboundedReceiver<Arrived>,
    result: Option<Result<Exchange, Box<Failed>>>,
}

impl Running {
    fn start(client: Client, request: Request, body: Option<Upload>, sender: Sender) -> Self {
        let (output, input) = mpsc::unbounded_channel();
        let is_http2 = matches!(request.message, Message::Http2(_));
        let sending = Box::pin(async move {
            let mut tap = Tap { is_http2, output };
            match body {
                Some(body) => client.send_upload(&request, body, &sender, &mut tap).await,
                None => client.send(&request, &sender, &mut tap).await,
            }
        });
        Self {
            sending,
            input,
            result: None,
        }
    }

    /// The next step. Everything that arrived is taken before the server is read again.
    async fn next(&mut self) -> Step {
        loop {
            if let Ok(arrived) = self.input.try_recv() {
                return Step::Arrived(arrived);
            }
            if let Some(result) = self.result.take() {
                return Step::Done(Box::new(result));
            }
            self.result = Some(tokio::select! {
                biased;
                Some(arrived) = self.input.recv() => return Step::Arrived(arrived),
                result = &mut self.sending => result,
            });
        }
    }
}

/// Handles one request, wherever it belongs.
pub(crate) async fn run(
    shared: &Arc<Shared>,
    lanes: &Lanes,
    incoming: Incoming,
    browser: &mut Browser<'_>,
) -> After {
    let kind = shared.kind();
    let mut is_decided = false;
    loop {
        let target = &incoming.target;
        let reason = match route(&shared.gate, target, Some(&incoming.path), kind).await {
            Route::Stopped => {
                return refuse(shared, &incoming, browser, Problem::Stopped.into()).await;
            }
            Route::InScope => {
                return capture(shared, lanes, incoming, is_decided, browser).await;
            }
            Route::Outside(reason) => reason,
        };
        if !shared.may_leave_scope() {
            return refuse(shared, &incoming, browser, Problem::Outside.into()).await;
        }
        if incoming.upload > 0 {
            return refuse(shared, &incoming, browser, Problem::TooLarge.into()).await;
        }
        // This host left the scope while its connection was intercepted. The next one is a tunnel.
        if target.scheme == Scheme::Https
            && route(&shared.gate, target, None, kind).await != Route::InScope
        {
            return After::Leave;
        }
        let wanted = |switches: crate::Switches| switches.requests && switches.outside;
        if is_decided || !shared.intercept.may_hold(target, wanted) {
            return direct::forward(shared, lanes, incoming, reason, browser).await;
        }
        let content = Content::Outside {
            method: incoming.method.clone(),
        };
        let verdict = tokio::select! {
            biased;
            () = browser.gone() => return After::Vanish,
            verdict = hold(shared, 0, target, content) => verdict,
        };
        if verdict.action != Action::Forward {
            return refuse(shared, &incoming, browser, Problem::Dropped.into()).await;
        }
        // The scope may have changed while it waited, so it is asked again.
        is_decided = true;
    }
}

pub(crate) async fn refuse(
    shared: &Shared,
    incoming: &Incoming,
    browser: &mut Browser<'_>,
    failure: Failure,
) -> After {
    shared
        .failed(incoming.connection, Some(&incoming.target), &failure)
        .await;
    browser.fail(&failure).await
}

/// Why something that waited may not go on, nor its edited form be kept.
async fn left_scope(shared: &Shared, incoming: &Incoming) -> Option<Failure> {
    let path = Some(&*incoming.path);
    match route(&shared.gate, &incoming.target, path, shared.kind()).await {
        Route::InScope => None,
        Route::Outside(_) => Some(Problem::Outside.into()),
        Route::Stopped => Some(Problem::Stopped.into()),
    }
}

pub(crate) async fn hold(
    shared: &Shared,
    exchange: u64,
    target: &Target,
    content: Content,
) -> crate::intercept::Verdict {
    let warn = |item| shared.recorder.event(Event::RunningOut { item });
    shared
        .intercept
        .hold(exchange, shared.settings.source, target, content, warn)
        .await
}

/// The pieces of a message as they are recorded.
pub(crate) fn message_pieces(message: &Message) -> Vec<Piece> {
    match message {
        Message::Http1(payload) => {
            let bytes = Bytes::copy_from_slice(payload.wire_bytes());
            let end = crate::http1::HeadEnd::default()
                .find(&bytes, false)
                .ok()
                .flatten()
                .unwrap_or(bytes.len());
            vec![
                Piece::Head(bytes.slice(..end)),
                Piece::Body(bytes.slice(end..)),
            ]
        }
        Message::Http2(request) => {
            let mut all = vec![
                Piece::Fields(request.fields.clone()),
                Piece::Body(Bytes::copy_from_slice(request.body.wire_bytes())),
            ];
            if !request.trailers.is_empty() {
                all.push(Piece::Trailers(request.trailers.clone()));
            }
            all
        }
    }
}

fn is_websocket(head: &RequestHead) -> bool {
    head.method() == b"GET"
        && head
            .values("upgrade")
            .any(|value| lists(value, "websocket"))
        && head
            .values("connection")
            .any(|value| lists(value, "upgrade"))
}

/// The head of an HTTP/1.1 message with one request.
pub(crate) fn head_of(message: &Message) -> Option<RequestHead> {
    let Message::Http1(payload) = message else {
        return None;
    };
    let bytes = payload.wire_bytes();
    let end = crate::http1::HeadEnd::default().find(bytes, true).ok()??;
    RequestHead::parse(bytes.get(..end)?.to_vec()).ok()
}

async fn capture(
    shared: &Arc<Shared>,
    lanes: &Lanes,
    mut incoming: Incoming,
    is_decided: bool,
    browser: &mut Browser<'_>,
) -> After {
    let head = head_of(&incoming.message).filter(|_| incoming.upload == 0);
    let socket = head.as_ref().is_some_and(is_websocket);
    let opening = Opening {
        number: shared.number(),
        connection: incoming.connection,
        source: shared.settings.source,
        target: incoming.target.clone(),
        protocol: match &incoming.message {
            Message::Http1(_) if socket => Protocol::WebSocket,
            Message::Http1(_) => Protocol::Http1,
            Message::Http2(_) => Protocol::Http2,
        },
        method: incoming.method.clone(),
        path: incoming.path.clone(),
        started: Timestamp::now(),
    };
    let limit = shared.settings.limits.stored_bytes;
    let record = Record::open(&shared.recorder, &shared.tasks, opening, limit).await;
    // SECURITY: nothing is sent that would be missing in the record.
    let not_recorded = |error: io::Error| Failure {
        problem: Problem::NotRecorded,
        evidence: format!("the recorder failed: {}", error.kind()),
    };
    let mut record = match record {
        Ok(record) => record,
        Err(error) => return refuse(shared, &incoming, browser, not_recorded(error)).await,
    };
    for piece in message_pieces(&incoming.message) {
        record.write(Part::Received, piece).await;
    }
    if let Err(error) = record.received().await {
        let failure = not_recorded(error);
        record.ending.outcome = Outcome::Failed;
        record.ending.failure = Some(failure.clone());
        return refuse(shared, &incoming, browser, failure).await;
    }

    let editor = if is_decided {
        None
    } else {
        match hold_request(shared, &mut incoming, &mut record, browser).await {
            Ok(editor) => editor,
            Err(after) => return after,
        }
    };
    let lane = lane(shared.settings.source, editor.as_ref());
    let after = if socket && let Browser::Http1 { wire, .. } = browser {
        // It stays open for long, and the number of connections limits it already.
        socket::run(shared, lanes, &incoming, lane, &mut record, wire).await
    } else {
        // A request that waits for a decision has no place yet, so it cannot stop others.
        let _place = tokio::select! {
            biased;
            () = browser.gone() => return After::Vanish,
            place = shared.shares.place(&incoming.target.host) => place,
        };
        send(shared, lanes, &incoming, lane, &mut record, browser).await
    };
    match after {
        Ok(after) => after,
        Err(failure) => {
            record.ending.outcome = Outcome::Failed;
            record.ending.failure = Some(failure.clone());
            refuse(shared, &incoming, browser, failure).await
        }
    }
}

/// Lets a request wait if it should. An error means that it was answered or is gone.
async fn hold_request(
    shared: &Shared,
    incoming: &mut Incoming,
    record: &mut Record,
    browser: &mut Browser<'_>,
) -> Result<Option<Decider>, After> {
    if !shared
        .intercept
        .may_hold(&incoming.target, |switches| switches.requests)
    {
        return Ok(None);
    }
    if incoming.upload > 0 {
        // SECURITY: nothing passes unseen that somebody wants to see first.
        let failure = Failure::from(Problem::TooLarge);
        record.ending.outcome = Outcome::Failed;
        record.ending.failure = Some(failure.clone());
        return Err(refuse(shared, incoming, browser, failure).await);
    }
    let content = Content::Request(incoming.message.clone());
    let verdict = tokio::select! {
        biased;
        () = browser.gone() => return Err(After::Vanish),
        verdict = hold(shared, record.number(), &incoming.target, content) => verdict,
    };
    if let Some(failure) = left_scope(shared, incoming).await {
        record.ending.outcome = Outcome::Failed;
        record.ending.failure = Some(failure.clone());
        return Err(refuse(shared, incoming, browser, failure).await);
    }
    match verdict.action {
        Action::EditRequest(message) if message != incoming.message => {
            for piece in message_pieces(&message) {
                record.write(Part::Sent, piece).await;
            }
            incoming.message = message;
            Ok(verdict.by)
        }
        Action::Forward | Action::EditRequest(_) => Ok(None),
        Action::Answer(reply) => {
            record.ending.outcome = Outcome::Complete;
            Err(deliver(reply, record, browser).await)
        }
        Action::Drop | Action::EditMessage(_) => {
            record.ending.outcome = Outcome::Dropped;
            let failure = Failure::from(Problem::Dropped);
            record.ending.failure = Some(failure.clone());
            Err(browser.fail(&failure).await)
        }
    }
}

/// Records and sends an answer that does not come from the server like this.
async fn deliver(reply: Reply, record: &mut Record, browser: &mut Browser<'_>) -> After {
    let pieces = match &reply {
        Reply::Http1(bytes) => message_pieces(&Message::Http1(bytes.as_slice().into())),
        Reply::Http2 {
            fields,
            body,
            trailers,
        } => vec![
            Piece::Fields(fields.clone()),
            Piece::Body(Bytes::copy_from_slice(body)),
            Piece::Trailers(trailers.clone()),
        ],
    };
    for piece in pieces {
        record.write(Part::Delivered, piece).await;
    }
    browser.reply(reply).await.unwrap_or_else(|_| {
        record.ending.outcome = Outcome::Interrupted;
        After::Vanish
    })
}

/// An answer that is collected, because it waits for a decision when it is complete.
struct Collected {
    pieces: Vec<Piece>,
    bytes: usize,
    until: Instant,
    memory: Account,
}

impl Collected {
    fn into_reply(self) -> Reply {
        let mut raw = Vec::new();
        let (mut all, mut last, mut is_http2) = (Vec::new(), Vec::new(), false);
        for piece in self.pieces {
            match piece {
                Piece::Head(bytes) | Piece::Body(bytes) => raw.extend_from_slice(&bytes),
                Piece::Fields(fields) => (all, is_http2) = (fields, true),
                Piece::Trailers(fields) => last = fields,
            }
        }
        if is_http2 {
            Reply::Http2 {
                fields: all,
                body: raw,
                trailers: last,
            }
        } else {
            Reply::Http1(raw)
        }
    }
}

/// The answer on its way to the browser.
struct Answer<'a, 'b> {
    shared: &'a Shared,
    incoming: &'a Incoming,
    record: &'a mut Record,
    browser: &'a mut Browser<'b>,
    collected: Option<Collected>,
    /// Whether the browser got the final head, or a part of it.
    has_started: bool,
    /// Whether a complete final head arrived.
    has_head: bool,
}

impl Answer<'_, '_> {
    async fn interim(&mut self, status: Option<u16>, piece: Piece) -> io::Result<()> {
        self.record.write(Part::Response, piece.clone()).await;
        // The proxy itself has asked the browser for the body already.
        if status == Some(100) {
            return Ok(());
        }
        self.browser.send(piece).await
    }

    async fn piece(&mut self, piece: Piece) -> io::Result<()> {
        self.record.write(Part::Response, piece.clone()).await;
        if let Some(collected) = &mut self.collected {
            let size = match &piece {
                Piece::Head(bytes) | Piece::Body(bytes) => bytes.len(),
                Piece::Fields(fields) | Piece::Trailers(fields) => size_of_fields(fields),
            };
            collected.bytes = collected.bytes.saturating_add(size);
            let is_too_large = collected.bytes > self.shared.settings.limits.held_bytes
                || !collected.memory.try_reach(collected.bytes);
            collected.pieces.push(piece);
            if is_too_large {
                self.release().await?;
            }
            return Ok(());
        }
        self.has_started = true;
        self.browser.send(piece).await
    }

    /// Passes on what was collected, because it cannot wait for a decision.
    async fn release(&mut self) -> io::Result<()> {
        if let Some(collected) = self.collected.take() {
            self.shared.recorder.event(Event::NotHeld {
                number: self.record.number(),
            });
            self.has_started = true;
            for piece in collected.pieces {
                self.browser.send(piece).await?;
            }
        }
        Ok(())
    }

    /// Lets a complete answer wait for its decision.
    async fn decide(&mut self, is_clear: bool) -> After {
        let Some(collected) = self.collected.take() else {
            return self.browser.finish(is_clear);
        };
        let reply = collected.into_reply();
        let content = Content::Response(reply.clone());
        let held = hold(
            self.shared,
            self.record.number(),
            &self.incoming.target,
            content,
        );
        let verdict = tokio::select! {
            biased;
            () = self.browser.gone() => {
                self.record.ending.outcome = Outcome::Interrupted;
                return After::Vanish;
            }
            verdict = held => verdict,
        };
        match verdict.action {
            Action::Answer(edited) if edited != reply => {
                if let Some(failure) = left_scope(self.shared, self.incoming).await {
                    self.record.ending.outcome = Outcome::Failed;
                    self.record.ending.failure = Some(failure.clone());
                    return refuse(self.shared, self.incoming, self.browser, failure).await;
                }
                deliver(edited, self.record, self.browser).await
            }
            Action::Drop => {
                self.record.ending.outcome = Outcome::Dropped;
                self.browser.fail(&Problem::Dropped.into()).await
            }
            _ => match self.browser.reply(reply).await {
                Ok(After::KeepOpen) if !is_clear && !self.browser.is_http2() => After::Close,
                Ok(after) => after,
                Err(_) => {
                    self.record.ending.outcome = Outcome::Interrupted;
                    After::Vanish
                }
            },
        }
    }
}

fn size_of_fields(fields: &[Field]) -> usize {
    fields
        .iter()
        .map(|field| field.name.len().saturating_add(field.value.len()))
        .fold(0, usize::saturating_add)
}

/// Whether an answer goes on without an end, so that it cannot be collected first.
fn is_stream<'a>(mut types: impl Iterator<Item = &'a [u8]>) -> bool {
    types.any(|value| value.to_ascii_lowercase().starts_with(b"text/event-stream"))
}

fn request(shared: &Shared, incoming: &Incoming) -> Request {
    let limits = &shared.settings.limits;
    Request {
        target: incoming.target.clone(),
        message: incoming.message.clone(),
        options: Options {
            tls: (incoming.target.scheme == Scheme::Https).then(|| shared.tls()),
            timeouts: Timeouts {
                first_byte: PATIENCE,
                idle: PATIENCE,
                total: PATIENCE,
                ..Timeouts::default()
            },
            limits: ResponseLimits {
                body_bytes: u64::MAX,
                ..ResponseLimits::default()
            },
            most_request_bytes: limits.request_bytes.saturating_add(limits.head_bytes),
            ..Options::default()
        },
    }
}

async fn send(
    shared: &Shared,
    lanes: &Lanes,
    incoming: &Incoming,
    lane: Lane,
    record: &mut Record,
    browser: &mut Browser<'_>,
) -> Result<After, Failure> {
    let cancel = shared.stop.child_token();
    let _cancel = cancel.clone().drop_guard();
    let request = request(shared, incoming);
    let is_head_request = match &request.message {
        Message::Http1(payload) => payload.wire_bytes().starts_with(b"HEAD "),
        Message::Http2(_) => false,
    };
    let sender = shared.sender(lane, &cancel);
    let mut left = incoming.upload;
    let (mut source, body) = (left > 0).then(upload).unzip();
    let mut last_part = Instant::now();
    let mut running = Running::start(lanes.client(lane).clone(), request, body, sender);
    let mut splitter = Splitter::new(is_head_request, shared.settings.limits.head_bytes);
    browser.answers(is_head_request);
    let holds = shared
        .intercept
        .may_hold(&incoming.target, |switches| switches.responses);
    let mut answer = Answer {
        shared,
        incoming,
        record,
        browser,
        collected: holds.then(|| Collected {
            pieces: Vec::new(),
            bytes: 0,
            until: Instant::now()
                .checked_add(COLLECTING)
                .unwrap_or_else(Instant::now),
            memory: shared.shares.answer(&incoming.target.host, &lanes.share),
        }),
        has_started: false,
        has_head: false,
    };
    let result = loop {
        if left == 0 {
            source = None;
        }
        let until = answer.collected.as_ref().map(|collected| collected.until);
        let step = tokio::select! {
            biased;
            place = next_place(answer.browser, source.as_ref(), last_part) => {
                let Some(place) = place else {
                    return Ok(After::Vanish);
                };
                let part = answer.browser.part(left);
                left = left.saturating_sub(u64::try_from(part.len()).unwrap_or(u64::MAX));
                let piece = Piece::Body(Bytes::copy_from_slice(&part));
                answer.record.write(Part::Received, piece).await;
                place.fill(part);
                last_part = Instant::now();
                continue;
            }
            step = running.next() => step,
            () = sleep_until(until.unwrap_or_else(Instant::now)), if until.is_some() && answer.has_head => {
                if answer.release().await.is_err() {
                    return Ok(After::Vanish);
                }
                continue;
            }
        };
        let arrived = match step {
            Step::Done(result) => break *result,
            Step::Arrived(arrived) => arrived,
        };
        let passed = pass_on(&mut answer, &mut splitter, arrived).await?;
        if passed.is_err() {
            return Ok(After::Vanish);
        }
    };
    let after = finish(shared, incoming, answer, splitter, result).await?;
    // The server answered before it had everything. The rest would look like another request.
    let is_cut = left > 0 && after == After::KeepOpen;
    Ok(if is_cut { After::Close } else { after })
}

/// Waits until the next part of an upload has arrived and fits. `None` means that the browser is
/// gone or paused for too long. Nothing is lost when this future is dropped.
async fn next_place<'a>(
    browser: &mut Browser<'_>,
    source: Option<&'a UploadSource>,
    last_part: Instant,
) -> Option<UploadPlace<'a>> {
    let Some(source) = source else {
        browser.gone().await;
        return None;
    };
    let end = last_part.checked_add(PAUSE).unwrap_or(last_part);
    if timeout_at(end, browser.has_more()).await != Ok(true) {
        return None;
    }
    match source.place().await {
        Some(place) => Some(place),
        // The exchange is over, and its result says why.
        None => std::future::pending().await,
    }
}

/// Passes on one part. The outer error is the server's fault, the inner one the browser's.
async fn pass_on(
    answer: &mut Answer<'_, '_>,
    splitter: &mut Splitter,
    arrived: Arrived,
) -> Result<io::Result<()>, Failure> {
    // SECURITY: after this answer the connection could carry anything. Only WebSockets may do
    // that, and they do not come through here.
    let switched = || Failure {
        problem: Problem::ServerProtocol,
        evidence: "the server switched to another protocol that Rawbyte does not capture".into(),
    };
    match arrived {
        Arrived::Raw(mut bytes) => {
            let had_head = splitter.head().is_some();
            let parts = splitter
                .feed(&mut bytes)
                .map_err(|_| Failure::from(Problem::ServerProtocol))?;
            if let Some(head) = splitter.head().filter(|_| !had_head) {
                answer.has_head = true;
                answer.record.ending.status = head.status;
                if head.status == Some(101) {
                    return Err(switched());
                }
                if is_stream(head.values("content-type")) && answer.release().await.is_err() {
                    return Ok(Err(io::ErrorKind::BrokenPipe.into()));
                }
            }
            for (interim, piece) in pieces(parts) {
                let sent = if interim.is_some() {
                    answer.interim(interim, piece).await
                } else {
                    answer.piece(piece).await
                };
                if sent.is_err() {
                    return Ok(sent);
                }
            }
            Ok(Ok(()))
        }
        Arrived::Head(response) => {
            let mut fields = response.headers.clone();
            if !fields.iter().any(|field| field.is(":status")) {
                let status = response.status.unwrap_or(502).to_string();
                fields.insert(0, Field::new(":status", status));
            }
            let piece = Piece::Fields(fields);
            if response.is_interim() {
                return Ok(answer.interim(response.status, piece).await);
            }
            answer.has_head = true;
            answer.record.ending.status = response.status;
            if is_stream(response.values("content-type")) && answer.release().await.is_err() {
                return Ok(Err(io::ErrorKind::BrokenPipe.into()));
            }
            Ok(answer.piece(piece).await)
        }
        Arrived::Body(bytes) => Ok(answer.piece(Piece::Body(bytes)).await),
    }
}

/// Completes the record and the answer once the client is done.
async fn finish(
    shared: &Shared,
    incoming: &Incoming,
    mut answer: Answer<'_, '_>,
    mut splitter: Splitter,
    result: Result<Exchange, Box<Failed>>,
) -> Result<After, Failure> {
    let (exchange, failure) = match result {
        Ok(exchange) => (exchange, None),
        Err(failed) => (failed.exchange, Some(failed.error)),
    };
    let last = exchange.responses.last();
    let is_reused = exchange
        .connection
        .as_ref()
        .is_some_and(|connection| connection.is_reused);
    let has_arrived = exchange.timings.first_received.is_some();
    let sent = exchange
        .message
        .as_ref()
        .filter(|sent| **sent != incoming.message)
        .map_or_default(message_pieces);
    for piece in sent {
        answer.record.write(Part::Sent, piece).await;
    }
    let ending = &mut answer.record.ending;
    ending.oddities = last.map_or_default(|last| last.oddities.clone());
    ending.connection.clone_from(&exchange.connection);
    ending.decision = Some(exchange.decision.clone());
    ending.sent = Some(exchange.sent);
    ending.timings = Some(exchange.timings);

    if let Some(error) = failure {
        if matches!(error, ClientError::Tls(_)) {
            // The server may have changed the HTTP versions that it speaks.
            shared.remember_version(&incoming.target, None);
        }
        let failure = Failure::from(&error);
        let is_stale = is_reused
            && !has_arrived
            && !incoming.is_first
            && matches!(failure.problem, Problem::Closed)
            && !answer.browser.is_http2();
        if is_stale {
            // The server closed an idle connection. The browser knows what it may repeat.
            answer.record.ending.failure = Some(failure);
            answer.record.ending.outcome = Outcome::Failed;
            return Ok(After::Vanish);
        }
        if !answer.has_started {
            return Err(failure);
        }
        answer.record.ending.failure = Some(failure.clone());
        shared
            .failed(incoming.connection, Some(&incoming.target), &failure)
            .await;
        return Ok(answer.browser.abort());
    }

    let trailers = last.map_or_default(|last| last.trailers.clone());
    let is_cut = last.is_none_or(|last| last.end == End::Cut);
    if answer.browser.is_http2() {
        if !trailers.is_empty() && answer.piece(Piece::Trailers(trailers)).await.is_err() {
            return Ok(After::Vanish);
        }
    } else if !answer.has_head {
        // An answer without a head, as from HTTP/0.9. The browser gets what the server sent.
        let rest = splitter.rest();
        if rest.is_empty() {
            return Err(Problem::Closed.into());
        }
        if answer.piece(Piece::Body(rest.into())).await.is_err() {
            return Ok(After::Vanish);
        }
    }
    if is_cut {
        return Ok(answer.browser.abort());
    }
    answer.record.ending.outcome = Outcome::Complete;
    Ok(answer.decide(splitter.keeps_open()).await)
}
