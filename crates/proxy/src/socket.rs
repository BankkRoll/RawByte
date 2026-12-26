//! A `WebSocket` in scope: its handshake, and its messages in both directions.
//!
//! Every frame is passed on byte for byte while it arrives, unless the message waits for a
//! decision. A held message is passed on as one piece afterwards, and later messages of the same
//! direction wait behind it, so that their order stays.

use std::{io, sync::Arc, time::Duration};

use bytes::Bytes;
use rawbyte_client::{ClientError, ConnectionDetails, Guard, Message};
use rawbyte_core::Timestamp;
use rawbyte_gate::{Header, Scheme};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    sync::{Mutex, mpsc},
    time::timeout,
};

use crate::{
    Action, Content, Direction, Event, Failure, Fate, Outcome, Part, Piece, Problem, SocketMessage,
    browser::{After, pieces},
    direct::is_for,
    exchange::{Incoming, head_of, hold},
    http1::{RequestHead, switches_as_asked},
    inject::{Handshake, InjectError, Order},
    record::Record,
    route::Lane,
    shared::{Lanes, Shared},
    shares::Account,
    split::Splitter,
    websocket::{Compression, FrameHead, Inflater, frame, mask},
    wire::{Stream, Wire},
};

const HANDSHAKE: Duration = Duration::from_secs(15);

/// Time for the other direction to end after one has ended.
const FAREWELL: Duration = Duration::from_secs(5);

/// Most frames of one message whose lengths are recorded.
const MOST_FRAMES: usize = 1000;

/// Most bytes read ahead while a message waits for a decision.
const MOST_AHEAD: usize = 64 * 1024;

/// Time to write one part to a side that reads nothing.
const WRITE_TIME: Duration = Duration::from_secs(300);

/// Opens the connection, and passes messages on until it ends.
pub(crate) async fn run(
    shared: &Arc<Shared>,
    lanes: &Lanes,
    incoming: &Incoming,
    lane: Lane,
    record: &mut Record,
    wire: &mut Wire,
) -> Result<After, Failure> {
    let target = &incoming.target;
    // SECURITY: the client does not send this request, but it reads and checks it. Only a message
    // with one single receiver is accepted, also after a person edited it.
    let head = head_of(&incoming.message)
        .filter(|head| is_alone(&incoming.message, head.raw().len()))
        .ok_or(Problem::Unclear)?;
    if !is_for(&incoming.message, target) {
        return Err(Problem::WrongHost.into());
    }
    let kind = match lane {
        Lane::Browsing => shared.kind(),
        Lane::Testing(kind) => kind,
    };
    let guard = |message: &Message| Guard::new(shared.gate.clone(), kind, target, message);
    let refused = |error: ClientError| Failure::from(&error);
    // Before the connection opens, so that a refused request contacts nobody.
    let first = guard(&incoming.message).map_err(refused)?;
    first.check().await.map_err(refused)?;
    let stream = shared
        .connect(target, lane)
        .await
        .map_err(|error| Failure::from(&error))?;
    let address = stream.address();
    let mut details = ConnectionDetails {
        number: 0,
        address,
        is_reused: false,
        tls: None,
        certificate: None,
    };
    let mut requests = stream.requests();
    let mut server: Box<dyn Stream> = if target.scheme == Scheme::Https {
        let tls = shared.tls();
        let protocols: [&[u8]; 1] = [b"http/1.1"];
        let secured = tls
            .handshake(stream, true, &protocols, HANDSHAKE, &shared.stop)
            .await;
        match secured {
            Ok(secured) => {
                details.tls = Some(secured.tls);
                details.certificate = secured.certificate;
                requests = secured.requests;
                Box::new(secured.stream)
            }
            Err(failed) => {
                details.certificate = failed.certificate;
                record.ending.connection = Some(details);
                return Err(Failure::from(&failed.error));
            }
        }
    } else {
        Box::new(stream)
    };
    record.ending.connection = Some(details);

    let mut required: Vec<Header> = Vec::new();
    let _permit = requests
        .begin(target, head.target(), &mut required)
        .map_err(|error| Failure::from(&error))?;
    let bytes = head.with_headers(&required);
    // SECURITY: these are the final bytes and the address they go to. Connecting took time, so the
    // scope may have changed. The same guard is asked for every part that follows.
    let guard = guard(&Message::Http1(bytes.as_slice().into()))
        .map_err(refused)?
        .at(address);
    guard.check().await.map_err(refused)?;
    let handshake = Handshake {
        message: Message::Http1(bytes.as_slice().into()),
        address,
        requests: requests.clone(),
    };
    if bytes != head.raw() {
        let piece = Piece::Head(Bytes::copy_from_slice(&bytes));
        record.write(Part::Sent, piece).await;
    }
    let lost = |_: io::Error| Failure::from(Problem::Closed);
    server.write_all(&bytes).await.map_err(lost)?;
    server.flush().await.map_err(lost)?;

    let Some((splitter, rest)) = answer(shared, &head, &guard, record, wire, &mut server).await?
    else {
        return Ok(After::Vanish);
    };
    let Some(head) = splitter.head().filter(|head| head.status == Some(101)) else {
        // An ordinary answer, such as a request to sign in first.
        let is_complete = splitter.is_done() || splitter.may_end_here();
        if is_complete {
            record.ending.outcome = Outcome::Complete;
        }
        return Ok(if splitter.keeps_open() {
            After::KeepOpen
        } else {
            After::Close
        });
    };
    let compression = Compression::agreed(head.values("sec-websocket-extensions"));
    let open = Open {
        shared,
        lanes,
        incoming,
        guard: &guard,
    };
    pump(&open, record, wire, server, rest, compression, handshake).await;
    Ok(After::Close)
}

/// Whether nothing follows the head.
fn is_alone(message: &Message, head: usize) -> bool {
    matches!(message, Message::Http1(payload) if payload.wire_bytes().len() == head)
}

/// Passes on the answer to the handshake. `None` means that the browser is gone.
async fn answer(
    shared: &Shared,
    request: &RequestHead,
    guard: &Guard,
    record: &mut Record,
    wire: &mut Wire,
    server: &mut Box<dyn Stream>,
) -> Result<Option<(Splitter, Bytes)>, Failure> {
    let mut splitter = Splitter::new(false, shared.settings.limits.head_bytes);
    let mut buffer = vec![0; 16 * 1024];
    loop {
        let count = tokio::select! {
            biased;
            () = wire.gone() => return Ok(None),
            read = server.read(&mut buffer) => read.unwrap_or(0),
        };
        if count == 0 {
            if splitter.head().is_none() {
                return Err(Problem::Closed.into());
            }
            return Ok(Some((splitter, Bytes::new())));
        }
        let checked = guard.check().await;
        checked.map_err(|error| Failure::from(&error))?;
        let mut bytes = Bytes::copy_from_slice(buffer.get(..count).unwrap_or_default());
        let parts = splitter
            .feed(&mut bytes)
            .map_err(|_| Failure::from(Problem::ServerProtocol))?;
        if let Some(head) = splitter.head() {
            record.ending.status = head.status;
            if head.status == Some(101) && !switches_as_asked(request, head) {
                return Err(Failure {
                    problem: Problem::ServerProtocol,
                    evidence: "the server switched to a protocol that nobody asked for".into(),
                });
            }
        }
        for (_, piece) in pieces(parts) {
            record.write(Part::Response, piece.clone()).await;
            let (Piece::Head(bytes) | Piece::Body(bytes)) = piece else {
                continue;
            };
            if wire.send(&bytes).await.is_err() {
                return Ok(None);
            }
        }
        if splitter.is_done() {
            return Ok(Some((splitter, bytes)));
        }
    }
}

/// What both directions of an open connection use.
struct Open<'a> {
    shared: &'a Arc<Shared>,
    lanes: &'a Lanes,
    incoming: &'a Incoming,
    guard: &'a Guard,
}

impl Open<'_> {
    /// Asks whether the connection may still be used.
    ///
    /// SECURITY: this is called for every piece that arrives, before it is sent or kept, and for
    /// every message that waited. A scope can become narrower at any time, and the gate leaves a
    /// connection of the person's browsing open.
    async fn allowed(&self) -> Result<(), Ended> {
        self.guard.check().await.map_err(|_| Ended)
    }
}

async fn pump(
    open: &Open<'_>,
    record: &mut Record,
    wire: &mut Wire,
    server: Box<dyn Stream>,
    rest: Bytes,
    compression: Option<Compression>,
    handshake: Handshake,
) {
    let number = record.number();
    let target = &open.incoming.target;
    let mut orders = open.shared.sockets.add(number, target, handshake);
    let record = Mutex::new(record);
    let (browser_reader, browser_writer) = tokio::io::split(wire);
    let (server_reader, server_writer) = tokio::io::split(server);
    let inflater = |keeps_state: fn(Compression) -> bool| {
        compression.map(|agreed| Inflater::new(keeps_state(agreed)))
    };
    let mut to_server = Flow {
        open,
        number,
        record: &record,
        direction: Direction::ToServer,
        reader: browser_reader,
        writer: server_writer,
        pending: Vec::new(),
        inflater: inflater(|agreed| agreed.browser_keeps_state),
        orders: orders.to_server.take(),
        is_rewritten: false,
        has_closed: false,
    };
    let mut to_browser = Flow {
        open,
        number,
        record: &record,
        direction: Direction::ToBrowser,
        reader: server_reader,
        writer: browser_writer,
        pending: rest.to_vec(),
        inflater: inflater(|agreed| agreed.server_keeps_state),
        orders: orders.to_browser.take(),
        is_rewritten: false,
        has_closed: false,
    };
    {
        let (first, second) = (to_server.run(), to_browser.run());
        tokio::pin!(first, second);
        tokio::select! {
            () = &mut first => { let _ = timeout(FAREWELL, second).await; }
            () = &mut second => { let _ = timeout(FAREWELL, first).await; }
        }
    }
    let has_closed = to_server.has_closed || to_browser.has_closed;
    drop((to_server, to_browser));
    record.into_inner().ending.outcome = if has_closed {
        Outcome::Complete
    } else {
        Outcome::Interrupted
    };
}

/// Bytes kept up to a limit, and only while there is memory for them.
struct Kept {
    bytes: Vec<u8>,
    limit: usize,
    memory: Account,
    is_cut: bool,
}

impl Kept {
    const fn new(limit: usize, memory: Account) -> Self {
        Self {
            bytes: Vec::new(),
            limit,
            memory,
            is_cut: false,
        }
    }

    fn push(&mut self, part: &[u8]) {
        if self.is_cut || part.is_empty() {
            return;
        }
        let left = self.limit.saturating_sub(self.bytes.len());
        let kept = part.get(..left.min(part.len())).unwrap_or_default();
        if !self
            .memory
            .try_reach(self.bytes.len().saturating_add(kept.len()))
        {
            self.is_cut = true;
            return;
        }
        self.bytes.extend_from_slice(kept);
        self.is_cut = kept.len() < part.len();
    }
}

/// A message that is arriving.
struct Arriving {
    opcode: u8,
    is_compressed: bool,
    is_odd: bool,
    frames: Vec<u64>,
    wire_bytes: u64,
    payload: Kept,
    content: Kept,
    /// Its exact bytes while it is held back.
    raw: Option<Kept>,
}

/// One direction.
struct Flow<'a, 'r, R, W> {
    open: &'a Open<'a>,
    number: u64,
    record: &'a Mutex<&'r mut Record>,
    direction: Direction,
    reader: R,
    writer: W,
    pending: Vec<u8>,
    inflater: Option<Inflater>,
    /// New messages from Rawbyte.
    orders: Option<mpsc::Receiver<Order>>,
    /// Whether a compressed message was changed or dropped. The receiver lacks its content, so
    /// later messages, which may refer to it, have to go uncompressed.
    is_rewritten: bool,
    /// Whether a close frame passed.
    has_closed: bool,
}

/// Why a direction ended.
struct Ended;

/// Reads more bytes. Nothing is lost when this is dropped early.
async fn fill(reader: &mut (impl AsyncRead + Unpin), pending: &mut Vec<u8>) -> Result<(), Ended> {
    pending.reserve(16 * 1024);
    if reader.read_buf(pending).await? == 0 {
        return Err(Ended);
    }
    Ok(())
}

impl From<io::Error> for Ended {
    fn from(_: io::Error) -> Self {
        Self
    }
}

impl<R, W> Flow<'_, '_, R, W>
where
    R: AsyncRead + Unpin + Send,
    W: AsyncWrite + Unpin + Send,
{
    async fn run(&mut self) {
        let mut message = None;
        while self.frame(&mut message).await.is_ok() {}
        if let Some(message) = message {
            // The rest never came.
            let fate = if message.raw.is_some() {
                Fate::Dropped
            } else {
                Fate::Forwarded
            };
            self.write_down(message, None, fate, false).await;
        }
        let _ = timeout(Duration::from_secs(1), self.writer.shutdown()).await;
    }

    async fn fill(&mut self) -> Result<(), Ended> {
        fill(&mut self.reader, &mut self.pending).await
    }

    /// Records and sends a new message. An error means that the connection ends.
    async fn add(&mut self, order: Order) -> Result<(), Ended> {
        let Order {
            injection,
            actor,
            guard,
            _permit,
            done,
        } = order;
        // Whoever asked for it has changed their mind.
        if done.is_closed() {
            return Ok(());
        }
        if self.has_closed {
            let _ = done.send(Err(InjectError::Gone));
            return Ok(());
        }
        self.open.allowed().await?;
        if let Some(guard) = guard
            && let Err(error) = guard.check().await
        {
            let _ = done.send(Err(InjectError::Refused(Failure::from(&error))));
            return Ok(());
        }
        let opcode = if injection.is_text { 1 } else { 2 };
        let bytes = self.encode(opcode, &injection.payload)?;
        let length = u64::try_from(injection.payload.len()).unwrap_or(u64::MAX);
        let message = SocketMessage {
            direction: self.direction,
            time: Timestamp::now(),
            opcode,
            is_compressed: false,
            frames: vec![length],
            wire_bytes: length,
            payload: injection.payload,
            content: None,
            is_complete: true,
            fate: Fate::Forwarded,
            is_odd: false,
            added_by: Some(actor),
        };
        self.record.lock().await.message(message).await;
        self.write(&bytes).await?;
        let _ = done.send(Ok(()));
        Ok(())
    }

    async fn write(&mut self, bytes: &[u8]) -> Result<(), Ended> {
        let write = async {
            self.writer.write_all(bytes).await?;
            self.writer.flush().await
        };
        timeout(WRITE_TIME, write).await.map_err(|_| Ended)??;
        Ok(())
    }

    fn start(&self, head: &FrameHead) -> Arriving {
        let limits = &self.open.shared.settings.limits;
        let is_held = !head.is_control()
            && self
                .open
                .shared
                .intercept
                .may_hold(&self.open.incoming.target, |switches| switches.messages);
        let is_buffered = is_held || (self.is_rewritten && head.is_compressed());
        let kept = |limit| {
            let host = &self.open.incoming.target.host;
            let memory = self
                .open
                .shared
                .shares
                .message(host, &self.open.lanes.share);
            Kept::new(limit, memory)
        };
        Arriving {
            opcode: head.opcode,
            is_compressed: head.is_compressed(),
            is_odd: head.opcode == 0,
            frames: Vec::new(),
            wire_bytes: 0,
            payload: kept(limits.message_bytes),
            content: kept(limits.message_bytes),
            raw: is_buffered.then(|| kept(limits.held_bytes)),
        }
    }

    /// Handles the next frame.
    async fn frame(&mut self, message: &mut Option<Arriving>) -> Result<(), Ended> {
        let is_between = message.is_none();
        let head = loop {
            // Also while frames arrive without a pause, or a busy connection would never take one.
            if is_between
                && let Some(order) = self
                    .orders
                    .as_mut()
                    .and_then(|orders| orders.try_recv().ok())
            {
                self.add(order).await?;
            }
            if let Some(head) = FrameHead::read(&self.pending) {
                break head;
            }
            let order = {
                let Self {
                    orders,
                    reader,
                    pending,
                    ..
                } = self;
                let next = async {
                    match orders {
                        Some(orders) if is_between => orders.recv().await,
                        _ => std::future::pending().await,
                    }
                };
                tokio::select! {
                    filled = fill(reader, pending) => {
                        filled?;
                        None
                    }
                    order = next => order,
                }
            };
            if let Some(order) = order {
                self.add(order).await?;
            }
        };
        let is_new = head.is_control() || head.opcode != 0 || message.is_none();
        self.open.allowed().await?;
        // Control frames may stand between the frames of a message.
        let mut single = head.is_control().then(|| self.start(&head));
        if single.is_none() && is_new {
            if let Some(unfinished) = message.take() {
                self.write_down(unfinished, None, Fate::Forwarded, false)
                    .await;
            }
            *message = Some(self.start(&head));
        }
        let Some(current) = single.as_mut().or(message.as_mut()) else {
            return Err(Ended);
        };
        current.is_odd |= head.is_odd(self.direction == Direction::ToServer);
        if current.frames.len() < MOST_FRAMES {
            current.frames.push(head.length);
        }
        let rest = self.pending.split_off(head.size);
        let raw_head = std::mem::replace(&mut self.pending, rest);
        self.pass(current, &raw_head).await?;
        self.payload(current, &head).await?;
        if head.is_control() {
            self.has_closed |= head.opcode == 8;
            if let Some(single) = single {
                self.complete(single).await?;
            }
        } else if head.is_final
            && let Some(whole) = message.take()
        {
            self.complete(whole).await?;
        }
        Ok(())
    }

    /// Passes bytes on, or keeps them if the message is held.
    async fn pass(&mut self, message: &mut Arriving, bytes: &[u8]) -> Result<(), Ended> {
        let Some(raw) = &mut message.raw else {
            return self.write(bytes).await;
        };
        let before = raw.bytes.len();
        raw.push(bytes);
        if !raw.is_cut {
            return Ok(());
        }
        // Too large to wait for a decision.
        if self.is_rewritten && message.is_compressed {
            return Err(Ended);
        }
        let kept = raw.bytes.len().saturating_sub(before);
        let raw = message.raw.take().map_or_default(|raw| raw.bytes);
        self.open.shared.recorder.event(Event::NotHeld {
            number: self.number,
        });
        self.write(&raw).await?;
        self.write(bytes.get(kept..).unwrap_or_default()).await
    }

    async fn payload(&mut self, message: &mut Arriving, head: &FrameHead) -> Result<(), Ended> {
        let mut at = 0;
        while at < head.length {
            if self.pending.is_empty() {
                self.fill().await?;
            }
            self.open.allowed().await?;
            let left = usize::try_from(head.length.saturating_sub(at)).unwrap_or(usize::MAX);
            let count = self.pending.len().min(left);
            let rest = self.pending.split_off(count);
            let mut part = std::mem::replace(&mut self.pending, rest);
            self.pass(message, &part).await?;
            if let Some(key) = head.mask {
                mask(&mut part, key, at);
            }
            message.payload.push(&part);
            if message.is_compressed
                && let Some(inflater) = &mut self.inflater
            {
                let content = &mut message.content;
                inflater.feed(&part, |bytes| content.push(bytes));
            }
            let count = u64::try_from(count).unwrap_or(u64::MAX);
            at = at.saturating_add(count);
            message.wire_bytes = message.wire_bytes.saturating_add(count);
        }
        Ok(())
    }

    /// Decides about a complete message, records it and passes it on if it was held back.
    async fn complete(&mut self, mut message: Arriving) -> Result<(), Ended> {
        let mut content = None;
        if message.is_compressed
            && let Some(inflater) = &mut self.inflater
        {
            let kept = &mut message.content;
            let is_right = inflater.end(|bytes| kept.push(bytes));
            if is_right {
                content = Some(std::mem::take(&mut message.content.bytes));
            }
        }
        let is_whole = !message.payload.is_cut && !message.content.is_cut;
        let Some(raw) = message.raw.take() else {
            self.write_down(message, content, Fate::Forwarded, is_whole)
                .await;
            return Ok(());
        };
        let readable = content.as_ref().unwrap_or(&message.payload.bytes).clone();
        let action = if is_whole {
            let action = self.decide(&message, readable.clone()).await?;
            if self.open.allowed().await.is_err() {
                self.write_down(message, content, Fate::Dropped, is_whole)
                    .await;
                return Err(Ended);
            }
            action
        } else {
            self.open.shared.recorder.event(Event::NotHeld {
                number: self.number,
            });
            Action::Forward
        };
        let uses_state =
            message.is_compressed && self.inflater.as_ref().is_some_and(Inflater::keeps_state);
        let (bytes, fate) = match action {
            Action::EditMessage(new) if new != readable => {
                self.is_rewritten |= uses_state;
                let bytes = self.encode(message.opcode, &new)?;
                (Some(bytes), Fate::Edited(new))
            }
            Action::Drop => {
                self.is_rewritten |= uses_state;
                (None, Fate::Dropped)
            }
            _ if self.is_rewritten && message.is_compressed => {
                if content.is_none() || !is_whole {
                    return Err(Ended);
                }
                (
                    Some(self.encode(message.opcode, &readable)?),
                    Fate::Forwarded,
                )
            }
            _ => (Some(raw.bytes), Fate::Forwarded),
        };
        self.write_down(message, content, fate, is_whole).await;
        match bytes {
            Some(bytes) => self.write(&bytes).await,
            None => Ok(()),
        }
    }

    async fn decide(&mut self, message: &Arriving, payload: Vec<u8>) -> Result<Action, Ended> {
        let shared = Arc::clone(self.open.shared);
        let content = Content::Message {
            direction: self.direction,
            is_text: message.opcode == 1,
            payload,
        };
        let held = hold(&shared, self.number, &self.open.incoming.target, content);
        tokio::pin!(held);
        loop {
            tokio::select! {
                biased;
                verdict = &mut held => return Ok(verdict.action),
                // Notices when the sender leaves. It reads ahead only a little.
                filled = self.fill(), if self.pending.len() < MOST_AHEAD => filled?,
            }
        }
    }

    /// Writes a message as this direction needs it. A browser has to mask, with a key that nobody
    /// can guess.
    fn encode(&self, opcode: u8, payload: &[u8]) -> Result<Vec<u8>, Ended> {
        if self.direction == Direction::ToBrowser {
            return Ok(frame(opcode, payload, None));
        }
        let mut key = [0; 4];
        aws_lc_rs::rand::fill(&mut key).map_err(|_| Ended)?;
        Ok(frame(opcode, payload, Some(key)))
    }

    async fn write_down(
        &mut self,
        message: Arriving,
        content: Option<Vec<u8>>,
        fate: Fate,
        is_complete: bool,
    ) {
        let message = SocketMessage {
            direction: self.direction,
            time: Timestamp::now(),
            opcode: message.opcode,
            is_compressed: message.is_compressed,
            frames: message.frames,
            wire_bytes: message.wire_bytes,
            payload: message.payload.bytes,
            content,
            is_complete,
            fate,
            is_odd: message.is_odd,
            added_by: None,
        };
        self.record.lock().await.message(message).await;
    }
}
