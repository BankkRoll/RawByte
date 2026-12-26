//! Writes what passes the proxy into the open project.
//!
//! A request is in the project before it waits for a decision and before anything of it is sent.
//! So it can be seen while it is held, and a crash of the engine cannot hide that it was sent. Its
//! answer is added when the exchange ends, in one step.
//!
//! A large body is sent while it arrives. Then only the head is in the project before that, marked as
//! not whole, and the body is added with the answer.
//!
//! Every call runs on a thread that may block, and the proxy reads on only after it returned. The
//! store keeps large bodies in files while they arrive, so the memory stays bounded.

use std::{
    collections::{BTreeMap, VecDeque},
    io,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use rawbyte_client::Field;
use rawbyte_core::{
    Actor, Timestamp,
    id::{ExchangeId, StreamId},
};
use rawbyte_proxy::{
    Direction, Ending, Event, Facts, Failure, Fate, Opening, Outcome, OutsideReason, Part, Piece,
    Recorder, Recording, SocketMessage,
};
use rawbyte_store::{
    Bodies, Completion, ConnectionDetails, Context, Head, MessageWriter, NewExchange, NewStream,
    NewStreamMessage, OutsideFacts, StoreError, StoredMessage,
};
use tokio::sync::Notify;

use crate::{carried, log::Log, record::OpenProject, storage::StorageError};

/// Who recorded it. The listener belongs to the person's own browser.
const RECORDED_BY: Actor = Actor::User;

/// Name of the source in a project.
const SOURCE: &str = "browser";

/// Failures that are kept for showing. Older ones make room.
const MOST_PROBLEMS: usize = 50;

/// A failure as a person sees it.
#[derive(Clone, Debug)]
pub(crate) struct Trouble {
    /// When it happened.
    pub(crate) time: Timestamp,
    /// Host, if it is known and may be shown.
    pub(crate) host: Option<String>,
    /// What happened.
    pub(crate) problem: String,
    /// What was observed. It holds no header value, body, path or secret.
    pub(crate) evidence: String,
    /// What the person can do.
    pub(crate) next: &'static str,
}

/// Tells what changed, without waiting.
#[derive(Default)]
pub(crate) struct Changes {
    /// Something was stored.
    pub(crate) traffic: Notify,
    /// A failure was noted, or an item will soon be given up by its client.
    pub(crate) state: Notify,
}

/// The recorder of one running proxy.
pub(crate) struct ProjectRecorder {
    project: Arc<OpenProject>,
    bodies: Bodies,
    log: Arc<Log>,
    changes: Arc<Changes>,
    shared: Arc<Mutex<Shared>>,
}

#[derive(Default)]
struct Shared {
    /// Stored exchanges that have not ended, by the number that the proxy gave them.
    running: BTreeMap<u64, ExchangeId>,
    troubles: VecDeque<Trouble>,
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

fn failed(error: StorageError) -> io::Error {
    match error {
        StorageError::Closed => io::Error::new(io::ErrorKind::BrokenPipe, "the project is closed"),
        StorageError::Store(error) => store_failed(error),
    }
}

fn store_failed(error: StoreError) -> io::Error {
    if error.is_storage_full() {
        return io::ErrorKind::StorageFull.into();
    }
    match error {
        StoreError::Io { source, .. } => source,
        other => io::Error::other(other),
    }
}

impl ProjectRecorder {
    pub(crate) fn new(
        project: Arc<OpenProject>,
        bodies: Bodies,
        log: Arc<Log>,
        changes: Arc<Changes>,
    ) -> Self {
        Self {
            project,
            bodies,
            log,
            changes,
            shared: Arc::default(),
        }
    }

    /// The stored exchange with this number, while it runs.
    pub(crate) fn exchange(&self, number: u64) -> Option<ExchangeId> {
        lock(&self.shared).running.get(&number).copied()
    }

    /// The last failures, newest first.
    pub(crate) fn troubles(&self) -> Vec<Trouble> {
        lock(&self.shared).troubles.iter().rev().cloned().collect()
    }

    fn begin(&self, opening: &Opening) -> Note {
        Note {
            project: Arc::clone(&self.project),
            bodies: self.bodies.clone(),
            changes: Arc::clone(&self.changes),
            shared: Arc::clone(&self.shared),
            opening: opening.clone(),
            parts: BTreeMap::new(),
            broken: None,
            id: None,
            stream: None,
            interim: Vec::new(),
            trailers: Vec::new(),
        }
    }

    fn note(&self, trouble: Trouble) {
        {
            let mut shared = lock(&self.shared);
            if shared.troubles.len() >= MOST_PROBLEMS {
                shared.troubles.pop_front();
            }
            shared.troubles.push_back(trouble);
        }
        self.changes.state.notify_one();
    }
}

impl Recorder for ProjectRecorder {
    fn open(&self, opening: &Opening) -> io::Result<Box<dyn Recording>> {
        Ok(Box::new(self.begin(opening)))
    }

    fn facts(&self, facts: &Facts) -> io::Result<()> {
        let exchange = outside(facts);
        self.project
            .storage
            .write_blocking(move |project, _| project.add_exchange(&exchange, &RECORDED_BY))
            .map_err(failed)?;
        self.changes.traffic.notify_one();
        Ok(())
    }

    fn event(&self, event: Event) {
        let now = Timestamp::now();
        match event {
            Event::Failed { host, failure, .. } => self.note(Trouble {
                time: now,
                host: host.map(|host| host.to_string()),
                problem: failure.problem.to_string(),
                evidence: failure.evidence,
                next: failure.problem.next_step(),
            }),
            Event::NotRecorded { error, .. } => {
                self.log.write("traffic was not fully recorded", &error);
                self.note(Trouble {
                    time: now,
                    host: None,
                    problem: "traffic passed that is not completely in the project".to_owned(),
                    evidence: error.to_string(),
                    next: "Check the free disk space. The affected exchange is marked.",
                });
            }
            Event::NotHeld { .. } => self.note(Trouble {
                time: now,
                host: None,
                problem: "an answer was passed on without waiting".to_owned(),
                evidence: "it was too large, or it has no end".to_owned(),
                next: "Look at it in the table. To change such an answer, send the request from Replay.",
            }),
            _ => self.changes.state.notify_one(),
        }
    }
}

/// SECURITY: only what [`Facts`] holds. There is no path, header or body in it.
fn outside(facts: &Facts) -> NewExchange {
    let scheme = match (&facts.method, &facts.reason) {
        (Some(_), _) => Some("http"),
        (None, OutsideReason::UnknownProtocol) => None,
        (None, _) => Some("https"),
    };
    let reason = match &facts.reason {
        OutsideReason::Excluded(rule) => format!("excluded by the rule {rule}"),
        OutsideReason::NotIncluded => "no rule of the scope includes it".to_owned(),
        OutsideReason::Closed => "the scope does not allow testing now".to_owned(),
        OutsideReason::PassThrough => "this host is on the pass-through list".to_owned(),
        OutsideReason::OtherName => "the client asked for another name".to_owned(),
        OutsideReason::UnknownProtocol => "it is neither TLS nor HTTP".to_owned(),
    };
    NewExchange {
        started: facts.started,
        duration: Some(facts.duration),
        context: Context {
            scheme: scheme.map(ToOwned::to_owned),
            host: Some(facts.host.to_string()),
            port: Some(facts.port),
            ip: facts.address,
            source: Some(SOURCE.to_owned()),
            in_scope: Some(facts.reason == OutsideReason::PassThrough),
            ..Context::default()
        },
        connection: Some(ConnectionDetails {
            outside: Some(OutsideFacts {
                reason,
                method: facts.method.clone(),
                status: facts.status,
            }),
            ..ConnectionDetails::default()
        }),
        request: StoredMessage::size_only(facts.sent),
        response: Some(StoredMessage::size_only(facts.received)),
    }
}

/// The record of one exchange.
struct Note {
    project: Arc<OpenProject>,
    bodies: Bodies,
    changes: Arc<Changes>,
    shared: Arc<Mutex<Shared>>,
    opening: Opening,
    parts: BTreeMap<u8, Written>,
    /// Why the request could not be written. It decides whether the request may be sent.
    broken: Option<io::Error>,
    id: Option<ExchangeId>,
    stream: Option<StreamId>,
    interim: Vec<u16>,
    trailers: Vec<(String, String)>,
}

struct Written {
    writer: MessageWriter,
    status: Option<u16>,
    has_head: bool,
}

const fn key(part: Part) -> u8 {
    match part {
        Part::Received => 0,
        Part::Sent => 1,
        Part::Response => 2,
        Part::Delivered => 3,
    }
}

fn is_request(part: Part) -> bool {
    matches!(part, Part::Received | Part::Sent)
}

impl Note {
    fn add(&mut self, part: Part, piece: Piece) -> io::Result<()> {
        let (bytes, is_head) = match piece {
            Piece::Head(bytes) => (bytes, true),
            Piece::Body(bytes) => (bytes, false),
            Piece::Fields(fields) if is_request(part) => {
                (carried::request_head(&fields).into(), true)
            }
            Piece::Fields(fields) => (carried::response_head(&fields).into(), true),
            Piece::Trailers(fields) => {
                if part == Part::Response {
                    self.trailers = texts(&fields);
                }
                return Ok(());
            }
        };
        if part == Part::Received && self.id.is_some() && !self.parts.contains_key(&key(part)) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "more of a request came than its head announced",
            ));
        }
        let is_next = is_head
            && self
                .parts
                .get(&key(part))
                .is_some_and(|written| written.has_head);
        if is_next && let Some(before) = self.parts.remove(&key(part)) {
            // Only the final response of a server counts, and only the last form of a request.
            self.interim
                .extend(before.status.filter(|_| part == Part::Response));
        }
        let written = self.parts.entry(key(part)).or_insert_with(|| Written {
            writer: self.bodies.message_writer(None),
            status: None,
            has_head: false,
        });
        if is_head {
            written.has_head = true;
            written.status = status_of(&bytes);
        }
        written.writer.push(&bytes).map_err(store_failed)
    }

    fn take(
        &mut self,
        part: Part,
        is_whole: bool,
        ending: &Ending,
    ) -> io::Result<Option<StoredMessage>> {
        let Some(mut written) = self.parts.remove(&key(part)) else {
            return Ok(None);
        };
        for (_, missing) in ending.not_stored.iter().filter(|(other, _)| *other == part) {
            written.writer.skip(*missing);
        }
        // A request is whole when all of its announced body is here, however the exchange ended.
        let is_whole = if is_request(part) {
            written.writer.missing() == 0
        } else {
            is_whole
        };
        written
            .writer
            .finish(is_whole)
            .map(Some)
            .map_err(store_failed)
    }

    fn tell(&self) {
        self.changes.traffic.notify_one();
    }
}

fn status_of(head: &[u8]) -> Option<u16> {
    let line = Head::new(head).start_line();
    let code = line.split(|byte| *byte == b' ').nth(1)?;
    std::str::from_utf8(code).ok()?.parse().ok()
}

fn texts(fields: &[Field]) -> Vec<(String, String)> {
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    fields
        .iter()
        .map(|field| (text(&field.name), text(&field.value)))
        .collect()
}

fn reason(failure: &Failure) -> String {
    let problem = failure.problem.to_string();
    if failure.evidence == problem {
        problem
    } else {
        format!("{problem}: {}", failure.evidence)
    }
}

impl Recording for Note {
    fn write(&mut self, part: Part, piece: Piece) -> io::Result<()> {
        let result = self.add(part, piece);
        if part != Part::Received || self.id.is_some() {
            return result;
        }
        // Reported by `received`, which refuses the request. Failing here would let it pass.
        if let Err(error) = result {
            self.broken.get_or_insert(error);
        }
        Ok(())
    }

    fn received(&mut self) -> io::Result<()> {
        if let Some(error) = self.broken.take() {
            return Err(error);
        }
        let still_arrives = self
            .parts
            .get(&key(Part::Received))
            .filter(|written| written.writer.missing() > 0)
            .map(|written| written.writer.unfinished());
        let request = match still_arrives {
            Some(head) => head,
            None => self
                .take(Part::Received, true, &Ending::default())?
                .ok_or(io::ErrorKind::InvalidData)?,
        };
        let opening = &self.opening;
        let exchange = NewExchange {
            started: opening.started,
            duration: None,
            context: Context {
                source: Some(SOURCE.to_owned()),
                in_scope: Some(true),
                ..carried::context(&opening.target, opening.protocol, None)
            },
            connection: None,
            request,
            response: None,
        };
        let id = self
            .project
            .storage
            .write_blocking(move |project, _| project.add_exchange(&exchange, &RECORDED_BY))
            .map_err(failed)?;
        self.id = Some(id);
        lock(&self.shared).running.insert(opening.number, id);
        self.tell();
        Ok(())
    }

    fn message(&mut self, message: SocketMessage) -> io::Result<()> {
        let id = self.id.ok_or(io::ErrorKind::InvalidData)?;
        let known = self.stream;
        let stream = self
            .project
            .storage
            .write_blocking(move |project, _| {
                let stream = if let Some(stream) = known {
                    stream
                } else {
                    let new = NewStream {
                        exchange: Some(id),
                        identity: None,
                        protocol: "websocket".to_owned(),
                    };
                    project.add_stream(&new, &RECORDED_BY)?
                };
                for (kind, bytes, cut_from) in forms(&message) {
                    let new = NewStreamMessage {
                        time: message.time,
                        direction: match message.direction {
                            Direction::ToServer => rawbyte_store::Direction::Sent,
                            Direction::ToBrowser => rawbyte_store::Direction::Received,
                        },
                        kind: &kind,
                        bytes,
                        limit: None,
                        cut_from,
                    };
                    project.add_stream_message(stream, &new, &RECORDED_BY)?;
                }
                Ok(stream)
            })
            .map_err(failed)?;
        self.stream = Some(stream);
        self.tell();
        Ok(())
    }

    fn finish(mut self: Box<Self>, ending: Ending) -> io::Result<()> {
        lock(&self.shared).running.remove(&self.opening.number);
        let Some(id) = self.id else {
            // The request was refused because it could not be stored, and that was reported.
            return Ok(());
        };
        let is_whole = matches!(ending.outcome, Outcome::Complete | Outcome::Dropped);
        // Without its body the request stays marked as not whole, and the answer is still worth storing.
        let (request, lost) = match self.take(Part::Received, true, &ending) {
            Ok(request) => (request, None),
            Err(error) => (None, Some(error)),
        };
        let response = self.take(Part::Response, is_whole, &ending)?;
        let sent = self.take(Part::Sent, true, &ending)?;
        let delivered = self.take(Part::Delivered, is_whole, &ending)?;
        let details = ending.connection.as_ref();
        let outcome = match ending.outcome {
            Outcome::Complete => "complete",
            Outcome::Interrupted => "interrupted",
            Outcome::Dropped => "dropped",
            Outcome::Failed => "failed",
        };
        let elapsed = Timestamp::now()
            .as_millis()
            .saturating_sub(self.opening.started.as_millis());
        let completion = Completion {
            duration: Some(std::time::Duration::from_millis(
                u64::try_from(elapsed).unwrap_or(0),
            )),
            tls: details.and_then(carried::tls_version),
            ip: details.and_then(|details| details.address),
            connection: Some(ConnectionDetails {
                outcome: Some(outcome.to_owned()),
                failure: ending.failure.as_ref().map(reason),
                interim: std::mem::take(&mut self.interim),
                trailers: std::mem::take(&mut self.trailers),
                ..carried::connection(details, ending.timings.as_ref())
            }),
            request,
            response,
            sent,
            delivered,
        };
        let stream = self.stream;
        self.project
            .storage
            .write_blocking(move |project, _| {
                if let Some(stream) = stream {
                    project.close_stream(stream, &RECORDED_BY)?;
                }
                project.complete_exchange(id, &completion, &RECORDED_BY)
            })
            .map_err(failed)?;
        self.tell();
        lost.map_or(Ok(()), Err)
    }
}

/// How a message is stored: once as it was meant, and again if somebody changed it on the way.
fn forms(message: &SocketMessage) -> Vec<(String, &[u8], Option<u64>)> {
    let name = match message.opcode {
        1 => "text".to_owned(),
        2 => "binary".to_owned(),
        8 => "close".to_owned(),
        9 => "ping".to_owned(),
        10 => "pong".to_owned(),
        other => format!("opcode {other}"),
    };
    let (bytes, is_readable) = match &message.content {
        Some(content) => (content.as_slice(), true),
        None => (message.payload.as_slice(), !message.is_compressed),
    };
    // The size on the wire can be the smaller one, because it counts compressed bytes.
    let size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    let cut_from = (!message.is_complete).then_some(message.wire_bytes.max(size));
    let mut kind = name.clone();
    if !is_readable {
        kind.push_str(" compressed");
    }
    match &message.fate {
        Fate::Forwarded => vec![(kind, bytes, cut_from)],
        Fate::Dropped => vec![(format!("{kind} dropped"), bytes, cut_from)],
        Fate::Edited(edited) => vec![
            (format!("{kind} replaced"), bytes, cut_from),
            (format!("{name} edited"), edited, None),
        ],
    }
}

#[cfg(test)]
mod tests {
    use rawbyte_gate::Target;
    use rawbyte_proxy::{Protocol, Source};
    use rawbyte_store::{Completeness, Side};

    use super::*;
    use crate::commands::tests::World;

    const HEAD: &[u8] = b"POST / HTTP/1.1\r\nContent-Length: 100000\r\n\r\n";

    async fn recorder(world: &World) -> ProjectRecorder {
        let open = world.engine.current().unwrap();
        let bodies = open
            .storage
            .write(|project, _| Ok(project.bodies()))
            .await
            .unwrap();
        ProjectRecorder::new(
            Arc::clone(&open),
            bodies,
            Arc::clone(&world.engine.log),
            Arc::default(),
        )
    }

    fn opening() -> Opening {
        Opening {
            number: 1,
            connection: 1,
            source: Source::Person,
            target: Target::from_url("http://shop.example/").unwrap().0,
            protocol: Protocol::Http1,
            method: "POST".to_owned(),
            path: "/".to_owned(),
            started: Timestamp::now(),
        }
    }

    /// The stored bytes of a message, and how much of it that is.
    fn stored(
        recorder: &ProjectRecorder,
        id: ExchangeId,
        side: Side,
    ) -> Option<(Vec<u8>, u64, Completeness)> {
        let read = move |project: &mut rawbyte_store::Project, _: &_| {
            let Some(message) = project.reader()?.message(id, side)? else {
                return Ok(None);
            };
            let mut bytes = message.head;
            if let Some(body) = message.body {
                bytes.extend(project.bodies().read(body, 1 << 20)?);
            }
            Ok(Some((bytes, message.wire_size, message.completeness)))
        };
        recorder.project.storage.write_blocking(read).unwrap()
    }

    /// Records a request whose body follows after [`Recording::received`], and an answer.
    fn upload(
        recorder: &ProjectRecorder,
        late: &[&[u8]],
        ending: Ending,
    ) -> (ExchangeId, io::Result<()>) {
        let mut note: Box<dyn Recording> = recorder.open(&opening()).unwrap();
        note.write(Part::Received, Piece::Head(HEAD.into()))
            .unwrap();
        note.received().unwrap();
        let id = recorder.exchange(1).unwrap();
        let before = stored(recorder, id, Side::Request).unwrap();
        assert_eq!((&*before.0, before.2), (HEAD, Completeness::Interrupted));

        let answer = b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n";
        note.write(Part::Response, Piece::Head(answer.to_vec().into()))
            .unwrap();
        for piece in late {
            note.write(Part::Received, Piece::Body(piece.to_vec().into()))
                .unwrap();
        }
        note.write(Part::Sent, Piece::Head(HEAD.into())).unwrap();
        let result = note.finish(ending);
        assert!(stored(recorder, id, Side::Response).is_some());
        (id, result)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_body_that_arrives_while_it_is_sent_is_stored_whole() {
        let world = World::new().await;
        let recorder = recorder(&world).await;
        let ending = |outcome| Ending {
            outcome,
            ..Ending::default()
        };
        tokio::task::block_in_place(|| {
            let (first, second) = (vec![b'a'; 60_000], vec![b'b'; 40_000]);
            let whole = [HEAD, &*first, &*second].concat();
            let size = whole.len() as u64;
            // A server can refuse or break off after it got everything.
            for outcome in [Outcome::Complete, Outcome::Interrupted] {
                let (id, result) = upload(&recorder, &[&first, &second], ending(outcome));
                result.unwrap();
                let request = stored(&recorder, id, Side::Request).unwrap();
                assert_eq!(request, (whole.clone(), size, Completeness::Complete));
                // Its body is recorded once, so this version says that it is not all.
                let sent = stored(&recorder, id, Side::Sent).unwrap();
                assert_eq!((&*sent.0, sent.2), (HEAD, Completeness::Interrupted));
            }
        });
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_body_of_which_pieces_are_missing_is_marked() {
        let world = World::new().await;
        let recorder = recorder(&world).await;
        tokio::task::block_in_place(|| {
            let first = vec![b'a'; 60_000];
            let partly = [HEAD, &*first].concat();
            let seen = partly.len() as u64;

            // Not all of it came, although the exchange ended well.
            let complete = || Ending {
                outcome: Outcome::Complete,
                ..Ending::default()
            };
            let (id, result) = upload(&recorder, &[&first], complete());
            result.unwrap();
            let request = stored(&recorder, id, Side::Request).unwrap();
            assert_eq!(request, (partly.clone(), seen, Completeness::Interrupted));

            // All of it passed, but not all was recorded.
            let ending = Ending {
                not_stored: vec![(Part::Received, 40_000)],
                ..complete()
            };
            let (id, result) = upload(&recorder, &[&first], ending);
            result.unwrap();
            let request = stored(&recorder, id, Side::Request).unwrap();
            assert_eq!(request, (partly, seen + 40_000, Completeness::SizeLimit));

            // Nothing of it came.
            let (id, result) = upload(&recorder, &[], complete());
            result.unwrap();
            let request = stored(&recorder, id, Side::Request).unwrap();
            assert_eq!((&*request.0, request.2), (HEAD, Completeness::Interrupted));
        });
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn more_than_the_head_announced_is_reported() {
        let world = World::new().await;
        let recorder = recorder(&world).await;
        tokio::task::block_in_place(|| {
            let mut note = recorder.open(&opening()).unwrap();
            let request = b"GET / HTTP/1.1\r\n\r\n".to_vec();
            note.write(Part::Received, Piece::Head(request.into()))
                .unwrap();
            note.received().unwrap();
            note.write(Part::Received, Piece::Body(b"late".to_vec().into()))
                .unwrap_err();
        });
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_request_that_was_written_only_in_part_is_refused() {
        let world = World::new().await;
        let recorder = recorder(&world).await;
        let opening = opening();
        let arrive = |note: &mut Note| {
            let head = Piece::Head(HEAD.into());
            note.write(Part::Received, head).unwrap();
        };
        tokio::task::block_in_place(|| {
            let mut whole = recorder.begin(&opening);
            arrive(&mut whole);
            whole.received().unwrap();

            let mut partly = recorder.begin(&opening);
            arrive(&mut partly);
            partly.broken = Some(io::ErrorKind::StorageFull.into());
            let error = partly.received().unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::StorageFull);
            assert_eq!(partly.id, None, "nothing claims to be the whole request");
        });
    }
}
