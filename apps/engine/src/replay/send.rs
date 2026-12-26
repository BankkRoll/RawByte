//! Sends one draft, follows its redirects, and stores what became of it.
//!
//! SECURITY: [`Client`] is the only way out. It asks the gate for the connection, for every host
//! and path in the message, and for each redirect as for a new request. Nothing here decides what
//! is in scope.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
};

use rawbyte_authority::Authority;
use rawbyte_client::{
    Client, ClientError, Exchange, Failed, Message, NotFollowed, Options, Request, Response,
    Sender, ServerName, Step, TlsSettings, next_request,
};
use rawbyte_core::{
    Actor, CommandError, ErrorCode, RetrySafety, SentState, Timestamp,
    id::{ExchangeId, ReplayTabId, ReplayVersionId},
};
use rawbyte_gate::{Gate, GateError, Host, TestKind};
use rawbyte_store::NewReplayVersion;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use super::{
    draft::{Draft, DraftScheme, HandshakeName, HttpVersion},
    message::{Built, VariableState, build, url, wire},
    parts::{Change, Parts, changes},
    record::{Keeper, duration},
};
use crate::{capture::Trusted, engine::Engine, record::OpenProject};

/// Longest address or reason that is stored, in characters. A target writes the address of a
/// redirect.
const MAX_TEXT: usize = 2000;

/// How many bytes left.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub(crate) struct Left {
    /// Bytes that certainly left.
    pub(crate) at_least: u64,
    /// Bytes that may have left. It is higher when an encrypted record was cut.
    pub(crate) at_most: u64,
    /// Bytes of the whole request.
    pub(crate) total: u64,
}

/// One request of a send. There are several when redirects are followed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub(crate) struct Hop {
    /// The stored request and answer, or null when nothing left.
    pub(crate) exchange: Option<ExchangeId>,
    /// Address.
    pub(crate) url: String,
    /// Status of the answer.
    pub(crate) status: Option<u16>,
    /// Size of its body as received, without chunk framing.
    pub(crate) size: Option<u64>,
    /// Time from the first byte sent to the end of the answer.
    pub(crate) duration_ms: Option<u64>,
    /// Why this redirect was not followed.
    pub(crate) blocked: Option<String>,
}

/// How a send ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Ending {
    /// A complete answer came.
    Answered,
    /// Something went wrong.
    Failed,
    /// Somebody cancelled it.
    Cancelled,
}

/// What became of a send, as the project keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Sending {
    pub(crate) changes: Vec<Change>,
    pub(crate) hops: Vec<Hop>,
    pub(crate) outcome: Ending,
    pub(crate) reason: Option<String>,
    pub(crate) sent: Left,
}

/// Connections of Replay.
pub(crate) struct Replay {
    client: Client,
    gate: Gate,
    /// Where the certificate of this install's own authority lies.
    authority: PathBuf,
    trusted: Arc<dyn Trusted>,
    /// With the fingerprint of the authority that they leave out.
    tls: Mutex<Option<([u8; 32], Arc<TlsSettings>)>>,
}

impl Replay {
    pub(crate) fn new(gate: &Gate, authority: PathBuf, trusted: Arc<dyn Trusted>) -> Self {
        Self {
            client: Client::new(gate.clone()),
            gate: gate.clone(),
            authority,
            trusted,
            tls: Mutex::new(None),
        }
    }

    /// The client that shares open connections between sends.
    pub(crate) const fn client(&self) -> &Client {
        &self.client
    }

    /// A client whose connections nobody else uses.
    pub(crate) fn own_client(&self) -> Client {
        Client::new(self.gate.clone())
    }

    /// Requests share a connection only when they share these settings.
    ///
    /// SECURITY: the system may trust the authority of the proxy, because the browser needs that. No
    /// real server uses it, so it is left out here. It can appear or change while the engine runs.
    fn tls(&self) -> Result<Arc<TlsSettings>, CommandError> {
        let own = Authority::fingerprint_in(&self.authority)
            .map_err(|_| {
                refused(
                    ErrorCode::Internal,
                    "The certificate of Rawbyte cannot be read.".to_owned(),
                )
            })?
            // No certificate has this one.
            .map_or([0; 32], |fingerprint| *fingerprint.as_bytes());
        let mut known = self.tls.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((except, settings)) = &*known
            && *except == own
        {
            return Ok(Arc::clone(settings));
        }
        let settings = Arc::new(TlsSettings::new(self.trusted.authorities(own)));
        *known = Some((own, Arc::clone(&settings)));
        Ok(settings)
    }

    /// Builds the request for the client from the final bytes.
    pub(crate) fn request(&self, draft: &Draft, bytes: Vec<u8>) -> Result<Request, CommandError> {
        let server_name = match &draft.server_name {
            // Without TLS there is no name to send or to leave out.
            _ if draft.target.scheme == DraftScheme::Http => ServerName::Target,
            HandshakeName::Target {} => ServerName::Target,
            HandshakeName::None {} => ServerName::Omit,
            HandshakeName::Name { name } => {
                ServerName::Other(Host::parse(name).map_err(|error| {
                    refused(
                        ErrorCode::InvalidInput,
                        format!("The TLS server name cannot be used: {error}."),
                    )
                })?)
            }
        };
        Ok(Request {
            target: draft.target()?,
            message: wire(bytes, draft.protocol)?,
            options: Options {
                tls: Some(self.tls()?),
                server_name,
                reuse: draft.reuses_connection,
                ..Options::default()
            },
        })
    }
}

fn refused(code: ErrorCode, reason: String) -> CommandError {
    CommandError::before_send(code, reason)
}

/// Who sends in Replay: always a single test by hand.
pub(crate) fn sender(project: &OpenProject, cancel: CancellationToken) -> Sender {
    Sender {
        project: project.id(),
        identity: None,
        kind: TestKind::Manual,
        cancel,
    }
}

/// The bytes of a draft, or why they cannot be sent.
pub(crate) fn ready(draft: &Draft) -> Result<Vec<u8>, CommandError> {
    let Built {
        message, variables, ..
    } = build(draft, Timestamp::now())?;
    if let Some(message) = message {
        return Ok(message.bytes);
    }
    let bad = variables
        .iter()
        .find(|variable| variable.state != VariableState::Ready);
    Err(bad.map_or_else(
        || refused(ErrorCode::Internal, "A variable has no value.".to_owned()),
        |variable| {
            // The code tells a missing value from other mistakes in the message.
            refused(
                ErrorCode::NotFound,
                format!("No value for `{}`: {}", variable.text, variable.source),
            )
        },
    ))
}

/// One draft on its way.
pub(crate) struct Work {
    pub(crate) engine: Arc<Engine>,
    pub(crate) project: Arc<OpenProject>,
    pub(crate) actor: Actor,
    pub(crate) client: Client,
    /// Whether every request goes over the connection of the client, whatever the draft says.
    pub(crate) is_one_connection: bool,
    pub(crate) tab: ReplayTabId,
    pub(crate) parent: Option<ReplayVersionId>,
    pub(crate) draft: Draft,
    pub(crate) cancel: CancellationToken,
}

/// What one request led to.
struct Attempt {
    hop: Hop,
    left: Left,
    result: Result<Exchange, Box<Failed>>,
}

impl Work {
    /// Sends the draft and stores the result as a version.
    ///
    /// # Errors
    ///
    /// Fails without a version when nothing left and something refused the request: the scope, a
    /// stop, a limit, or the message itself.
    pub(crate) async fn run(self) -> Result<ReplayVersionId, CommandError> {
        let mut request = self
            .engine
            .replay
            .request(&self.draft, ready(&self.draft)?)?;
        request.options.reuse |= self.is_one_connection;
        let sending = self.follow(request).await?;
        let text = serde_json::to_string(&sending).map_err(|_| {
            refused(
                ErrorCode::Internal,
                "The result cannot be written.".to_owned(),
            )
        })?;
        let has_left = sending.sent.at_most > 0;
        let version = NewReplayVersion {
            tab: self.tab,
            parent: self.parent,
            draft: self.draft.stored()?,
            result: text,
        };
        let actor = self.actor.clone();
        self.project
            .storage
            .write(move |project, _| project.add_replay_version(&version, &actor))
            .await
            .map_err(|error| {
                let mut reply = self.engine.failed("the result cannot be saved", &error);
                if has_left {
                    reply.sent = SentState::Sent;
                    reply.retry = RetrySafety::Unsafe;
                }
                reply
            })
    }

    async fn follow(&self, mut request: Request) -> Result<Sending, CommandError> {
        let old = self.previous().await?;
        let most = if self.draft.redirects.follow {
            self.draft.redirects.most
        } else {
            0
        };
        let mut hops: Vec<Hop> = Vec::new();
        let mut sent = Left::default();
        let mut outcome = Ending::Answered;
        let mut reason = None;
        loop {
            let from = hops.last().and_then(|hop| hop.exchange);
            let step = self.once(&request, from).await?;
            let is_first = hops.is_empty();
            let exchange = match step.result {
                Ok(exchange) => exchange,
                Err(failed) if step.hop.exchange.is_none() && is_refusal(&failed.error) => {
                    if is_first {
                        return Err(sentence(&failed));
                    }
                    hops.push(Hop {
                        blocked: Some(cut(&failed.error.to_string())),
                        ..step.hop
                    });
                    break;
                }
                Err(failed) => {
                    sent = step.left;
                    outcome = if matches!(failed.error, ClientError::Cancelled) {
                        Ending::Cancelled
                    } else {
                        reason = Some(cut(&failed.error.to_string()));
                        Ending::Failed
                    };
                    hops.push(step.hop);
                    break;
                }
            };
            sent = step.left;
            hops.push(step.hop);
            if hops.len() > usize::from(most) {
                break;
            }
            match next_request(&request, &exchange) {
                Ok(None) => break,
                Ok(Some(next)) => request = next,
                Err(refusal) => {
                    hops.push(not_followed(&exchange, refusal));
                    break;
                }
            }
        }
        Ok(Sending {
            changes: changes(&self.draft, old.as_ref()),
            hops,
            outcome,
            reason,
            sent,
        })
    }

    /// The draft of the version that this one follows. It has to belong to the same request.
    async fn previous(&self) -> Result<Option<Draft>, CommandError> {
        let (tab, parent) = (self.tab, self.parent);
        let found = self
            .project
            .storage
            .read(move |reader| {
                reader.replay_tab(tab)?;
                let Some(parent) = parent else {
                    return Ok(None);
                };
                if reader.replay_version(parent)?.tab != tab {
                    return Err(rawbyte_store::StoreError::NotFound(parent.to_string()));
                }
                reader.replay_version_draft(parent).map(Some)
            })
            .await
            .map_err(|error| self.engine.failed("the request cannot be read", &error))?;
        // A damaged old version is no reason to send nothing.
        Ok(found.and_then(|text| Draft::read(&text).ok()))
    }

    /// Sends one request and keeps it with its answer.
    async fn once(
        &self,
        request: &Request,
        from: Option<ExchangeId>,
    ) -> Result<Attempt, CommandError> {
        let bodies = self
            .project
            .storage
            .read(|reader| Ok(reader.bodies().clone()))
            .await
            .map_err(|error| self.engine.failed("the project cannot be written", &error))?;
        let is_http2 = matches!(request.message, Message::Http2(_));
        let mut keeper = Keeper::new(
            Arc::clone(&self.project),
            bodies,
            self.actor.clone(),
            from,
            is_http2,
        );
        let sender = sender(&self.project, self.cancel.clone());
        let mut result = self.client.send(request, &sender, &mut keeper).await;
        let id = keeper.id;
        let exchange = match &result {
            Ok(exchange) => exchange,
            Err(failed) => &failed.exchange,
        };
        if let Err(failed) = &result
            && let ClientError::Sink(error) = &failed.error
        {
            self.engine.log.write("an answer cannot be saved", error);
        }
        if let Err(error) = keeper.finish(exchange, result.is_ok()).await {
            self.engine.log.write("an answer cannot be saved", &error);
            // The answer came, but what the project holds is not all of it.
            result = Err(Box::new(Failed {
                error: ClientError::Sink(std::io::ErrorKind::Other.into()),
                exchange: exchange.clone(),
                is_unprocessed: false,
            }));
        }
        let exchange = match &result {
            Ok(exchange) => exchange,
            Err(failed) => &failed.exchange,
        };
        let answer = exchange.response();
        let hop = Hop {
            exchange: id,
            url: cut(&url(&request.target, &path_of(&request.message))),
            status: answer.and_then(|answer| answer.status),
            size: answer.map(|answer| answer.body_bytes),
            duration_ms: answer
                .and_then(|_| duration(&exchange.timings))
                .map(|time| u64::try_from(time.as_millis()).unwrap_or(u64::MAX)),
            blocked: None,
        };
        let left = Left {
            at_least: exchange.sent.at_least,
            at_most: exchange.sent.at_most,
            total: exchange.sent.total,
        };
        Ok(Attempt { hop, left, result })
    }
}

/// Whether something refused the request, in contrast to a connection that failed.
const fn is_refusal(error: &ClientError) -> bool {
    match error {
        ClientError::Unclear(_)
        | ClientError::NotAllowed { .. }
        | ClientError::RequiredHeader
        | ClientError::TooLarge
        | ClientError::Settings(_)
        | ClientError::Sink(_)
        | ClientError::TimedOut(Step::Turn) => true,
        ClientError::Gate(error) => matches!(
            error,
            GateError::Stopped
                | GateError::Blocked(_)
                | GateError::Limit(_)
                | GateError::OwnListener
                | GateError::LeadsHere
                | GateError::WrongConnection
        ),
        _ => false,
    }
}

/// The refusal as a reply.
fn sentence(failed: &Failed) -> CommandError {
    let mut reply = failed.error.to_command_error(&failed.exchange.sent);
    if matches!(failed.error, ClientError::TimedOut(Step::Turn)) {
        reply.code = ErrorCode::LimitReached;
    }
    reply
}

fn cut(text: &str) -> String {
    text.chars().take(MAX_TEXT).collect()
}

fn path_of(message: &Message) -> String {
    let path = match message {
        Message::Http1(bytes) => Parts::read(bytes.wire_bytes(), HttpVersion::Http1).path,
        Message::Http2(request) => request
            .fields
            .iter()
            .find(|field| field.is(":path"))
            .map_or(&[][..], |field| &field.value),
    };
    String::from_utf8_lossy(path).into_owned()
}

/// A redirect that the client would not turn into a request.
fn not_followed(exchange: &Exchange, refusal: NotFollowed) -> Hop {
    let location = exchange
        .response()
        .and_then(|answer: &Response| answer.values("location").next())
        .map_or_else(String::new, |value| {
            String::from_utf8_lossy(value).into_owned()
        });
    Hop {
        exchange: None,
        url: cut(&location),
        status: None,
        size: None,
        duration_ms: None,
        blocked: Some(refusal.to_string()),
    }
}
