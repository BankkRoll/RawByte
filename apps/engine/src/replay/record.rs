//! Puts one request and its answer into the project.
//!
//! The request is stored after the gate has allowed it and before its first byte leaves. So a
//! request that was refused never appears as traffic, and one that left can never be missing. The
//! answer is written to disk while it arrives and joins the request when the exchange ends.

use std::{io, sync::Arc, time::Duration};

use rawbyte_client::{Exchange, Field, Message, Response, Sink, Timings};
use rawbyte_core::{Actor, id::ExchangeId};
use rawbyte_proxy::Protocol;
use rawbyte_store::{Bodies, MessageWriter, NewExchange, StoredMessage};
use tokio::task::block_in_place;

use crate::{carried, record::OpenProject, storage::StorageError};

/// Name of the source in a project.
const SOURCE: &str = "replay";

/// Keeps one exchange.
pub(crate) struct Keeper {
    project: Arc<OpenProject>,
    bodies: Bodies,
    actor: Actor,
    /// The exchange whose answer redirected here.
    from: Option<ExchangeId>,
    /// The stored request. `None` as long as nothing could have left.
    pub(crate) id: Option<ExchangeId>,
    answer: MessageWriter,
    /// Bytes that arrived before the head of the final answer was complete.
    early: Vec<u8>,
    has_head: bool,
    is_http2: bool,
}

fn failed(error: impl std::error::Error + Send + Sync + 'static) -> io::Error {
    io::Error::other(error)
}

impl Keeper {
    pub(crate) fn new(
        project: Arc<OpenProject>,
        bodies: Bodies,
        actor: Actor,
        from: Option<ExchangeId>,
        is_http2: bool,
    ) -> Self {
        Self {
            answer: bodies.message_writer(None),
            project,
            bodies,
            actor,
            from,
            id: None,
            early: Vec::new(),
            has_head: false,
            is_http2,
        }
    }

    fn request(&self, message: &Message) -> Result<StoredMessage, rawbyte_store::StoreError> {
        let mut writer = self.bodies.message_writer(None);
        match message {
            Message::Http1(bytes) => writer.push(bytes.wire_bytes())?,
            Message::Http2(request) => {
                writer.push(&carried::request_head(&request.fields))?;
                writer.push(request.body.wire_bytes())?;
            }
        }
        writer.finish(true)
    }

    /// Adds the answer to the stored request. Nothing happens when no request was stored.
    ///
    /// `is_whole` says whether the exchange ended normally.
    pub(crate) async fn finish(
        mut self,
        exchange: &Exchange,
        is_whole: bool,
    ) -> Result<(), StorageError> {
        let Some(id) = self.id else { return Ok(()) };
        if !self.has_head {
            let early = std::mem::take(&mut self.early);
            self.answer.push(&early)?;
        }
        let has_answer = self.has_head || exchange.timings.first_received.is_some();
        let duration = duration(&exchange.timings);
        let details = carried::connection(exchange.connection.as_ref(), Some(&exchange.timings));
        let (answer, actor) = (self.answer, self.actor);
        self.project
            .storage
            .write(move |project, _| {
                if has_answer {
                    let answer = answer.finish(is_whole)?;
                    project.set_response(id, &answer, duration, &actor)?;
                }
                project.set_connection(id, &details, &actor)
            })
            .await
    }
}

/// Time from the first byte sent to the end.
pub(crate) fn duration(timings: &Timings) -> Option<Duration> {
    let (sent, finished) = (timings.first_sent?, timings.finished?);
    Some(finished.saturating_sub(sent))
}

impl Sink for Keeper {
    fn sending(&mut self, exchange: &Exchange) -> io::Result<()> {
        let message = exchange
            .message
            .as_ref()
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        let protocol = if self.is_http2 {
            Protocol::Http2
        } else {
            Protocol::Http1
        };
        let mut context =
            carried::context(&exchange.target, protocol, exchange.connection.as_ref());
        context.source = Some(SOURCE.to_owned());
        context.in_scope = Some(true);
        context.redirected_from = self.from;
        let actor = self.actor.clone();
        // The bytes must be on the disk before the first one leaves, so this has to wait.
        let id = block_in_place(|| {
            let new = NewExchange {
                started: exchange.started,
                duration: None,
                context,
                connection: None,
                request: self.request(message).map_err(failed)?,
                response: None,
            };
            self.project
                .storage
                .write_blocking(move |project, _| project.add_exchange(&new, &actor))
                .map_err(failed)
        })?;
        self.id = Some(id);
        Ok(())
    }

    fn raw(&mut self, bytes: &[u8]) -> io::Result<()> {
        if self.is_http2 {
            return Ok(());
        }
        if self.has_head {
            self.answer.push(bytes).map_err(failed)
        } else {
            self.early.extend_from_slice(bytes);
            Ok(())
        }
    }

    fn head(&mut self, response: &Response) -> io::Result<()> {
        if self.has_head {
            return Ok(());
        }
        if response.is_interim() {
            // Only the final answer is kept, so the bytes of an interim one go.
            let end = end_of(&self.early, &response.raw_head);
            self.early.drain(..end);
            return Ok(());
        }
        self.has_head = true;
        if self.is_http2 {
            let head = carried::response_head(&with_status(response));
            return self.answer.push(&head).map_err(failed);
        }
        let early = std::mem::take(&mut self.early);
        self.answer.push(&early).map_err(failed)
    }

    fn body(&mut self, _: usize, bytes: &[u8]) -> io::Result<()> {
        if self.is_http2 {
            self.answer.push(bytes).map_err(failed)
        } else {
            // HTTP/1.1 is kept with its chunk framing, which `raw` has already passed on.
            Ok(())
        }
    }
}

/// Where a head ends in the bytes that hold it.
fn end_of(bytes: &[u8], head: &[u8]) -> usize {
    memchr::memmem::find(bytes, head).map_or(0, |start| start.saturating_add(head.len()))
}

/// The status of an HTTP/2 answer is a field of its own on the wire.
fn with_status(response: &Response) -> Vec<Field> {
    let mut fields = response.headers.clone();
    if !fields.iter().any(|field| field.is(":status"))
        && let Some(status) = response.status
    {
        fields.insert(0, Field::new(":status", status.to_string()));
    }
    fields
}
