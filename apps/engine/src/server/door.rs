//! The handshake.
//!
//! SECURITY: this is where a connection becomes a person. A connection that passes here acts with
//! everything the user may do, so nothing else in the engine may create such a role.
//!
//! - The first app proves that it knows the credential that arrived over standard input. Each
//!   connection uses up its credential and receives the next one.
//! - An app that starts after the old one crashed has no credential. It must run the same program
//!   file as the app that connected first, and no app may be connected.
//! - The command line and MCP clients are refused. Their own, lesser role belongs in
//!   [`Door::admit`] once their grants exist.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use rawbyte_protocol::{
    credential::{Credential, Nonce, Side, Tag},
    frame::{self, MAX_HANDSHAKE},
    handshake::{
        Answer, Challenge, ClientKind, Means, Opening, OpeningError, Proof, Refusal, Refused,
        Welcome,
    },
    transport::{Peer, ReadHalf, Stream, WriteHalf},
};
use tokio::{sync::watch, time::timeout};
use tokio_util::sync::CancellationToken;

use super::Presence;
use crate::policy::KnownSecrets;

/// Time in which a refused client can read the reason. Closing at once could discard it.
const FAREWELL: Duration = Duration::from_secs(1);

struct State {
    credential: Credential,
    /// Counts connections, so a proof against an older credential never counts.
    generation: u64,
    /// Program file of the first app.
    program: Option<PathBuf>,
    /// Ends the connection of the app that is there now.
    current: Option<(u64, CancellationToken)>,
}

pub(super) struct Door {
    state: Mutex<State>,
    secrets: Arc<KnownSecrets>,
    presence: watch::Sender<Presence>,
}

/// An app that has proven itself.
pub(super) struct Admitted {
    pub(super) read: ReadHalf,
    pub(super) write: WriteHalf,
    pub(super) guest: Guest,
}

/// Marks the app as connected until it is dropped.
pub(super) struct Guest {
    door: Arc<Door>,
    generation: u64,
    replaced: CancellationToken,
}

impl Guest {
    /// Completes when the same app has connected again and this connection must end.
    pub(super) async fn replaced(&self) {
        self.replaced.cancelled().await;
    }
}

impl Drop for Guest {
    fn drop(&mut self) {
        let mut state = self.door.state();
        if state
            .current
            .as_ref()
            .is_some_and(|(generation, _)| *generation == self.generation)
        {
            state.current = None;
            self.door
                .presence
                .send_modify(|presence| presence.connected = false);
        }
    }
}

impl Door {
    pub(super) fn new(credential: Credential, secrets: Arc<KnownSecrets>) -> Self {
        secrets.set_connection(&credential.reveal());
        Self {
            state: Mutex::new(State {
                credential,
                generation: 0,
                program: None,
                current: None,
            }),
            secrets,
            presence: watch::channel(Presence::default()).0,
        }
    }

    pub(super) fn presence(&self) -> watch::Receiver<Presence> {
        self.presence.subscribe()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs the handshake. The caller limits its time.
    pub(super) async fn admit(self: Arc<Self>, stream: Stream) -> Option<Admitted> {
        let peer = stream.peer().ok();
        let (mut read, mut write) = stream.split();
        match self.examine(&mut read, &mut write, peer).await {
            Ok((guest, next)) => {
                let welcome = Answer::Welcome(Welcome { next });
                frame::send(&mut write, &welcome, MAX_HANDSHAKE)
                    .await
                    .ok()?;
                Some(Admitted { read, write, guest })
            }
            Err(refusal) => {
                let answer = Answer::Refused(Refused::new(refusal));
                frame::send(&mut write, &answer, MAX_HANDSHAKE).await.ok()?;
                let _ = timeout(FAREWELL, frame::read(&mut read, 0)).await;
                None
            }
        }
    }

    async fn examine(
        self: &Arc<Self>,
        read: &mut ReadHalf,
        write: &mut WriteHalf,
        peer: Option<Peer>,
    ) -> Result<(Guest, Credential), Refusal> {
        let first = frame::read(read, MAX_HANDSHAKE)
            .await
            .map_err(|_| Refusal::Protocol)?;
        let opening = Opening::read(&first).map_err(|error| match error {
            OpeningError::Version(_) => Refusal::Version,
            OpeningError::Frame(_) => Refusal::Protocol,
        })?;
        match opening.client {
            ClientKind::App => {}
            ClientKind::CommandLine | ClientKind::Mcp => return Err(Refusal::NotAllowed),
        }
        let (credential, generation) = {
            let state = self.state();
            (state.credential.duplicate(), state.generation)
        };
        let nonce = Nonce::generate().map_err(|_| Refusal::Protocol)?;
        let tag = match opening.means {
            Means::Credential => Some(Tag::new(&credential, Side::Engine, &opening.nonce, &nonce)),
            Means::Program => None,
        };
        let challenge = Answer::Challenge(Challenge { nonce, tag });
        frame::send(write, &challenge, MAX_HANDSHAKE)
            .await
            .map_err(|_| Refusal::Protocol)?;
        let proof: Proof = frame::receive(read, MAX_HANDSHAKE)
            .await
            .map_err(|_| Refusal::Protocol)?;
        if opening.means == Means::Credential {
            let is_valid = proof
                .tag
                .is_some_and(|tag| tag.proves(&credential, Side::Client, &opening.nonce, &nonce));
            if !is_valid {
                return Err(Refusal::NotAllowed);
            }
        }
        let peer = peer.ok_or(Refusal::NotAllowed)?;
        self.enter(opening.means, generation, peer)
    }

    /// The last checks and the change of state in one step, so two clients cannot both pass.
    fn enter(
        self: &Arc<Self>,
        means: Means,
        generation: u64,
        peer: Peer,
    ) -> Result<(Guest, Credential), Refusal> {
        let next = Credential::generate().map_err(|_| Refusal::Protocol)?;
        let mut state = self.state();
        if means == Means::Credential && state.generation != generation {
            // Someone else used this credential in the meantime.
            return Err(Refusal::NotAllowed);
        }
        match (means, &state.program) {
            // The first app. Knowing the credential is what makes it the app.
            (Means::Credential, None) => {}
            (_, Some(program)) if peer.runs(program) => {}
            _ => return Err(Refusal::NotAllowed),
        }
        if means == Means::Program && state.current.is_some() {
            return Err(Refusal::InUse);
        }
        if let Some((_, old)) = state.current.take() {
            // The credential was given to that connection only, so this is the same app, and its
            // old connection is broken.
            old.cancel();
        }
        state.program.get_or_insert(peer.program);
        state.generation = state.generation.saturating_add(1);
        state.credential = next.duplicate();
        self.secrets.set_connection(&next.reveal());
        let replaced = CancellationToken::new();
        state.current = Some((state.generation, replaced.clone()));
        let guest = Guest {
            door: Arc::clone(self),
            generation: state.generation,
            replaced,
        };
        self.presence.send_replace(Presence {
            connected: true,
            ever: true,
        });
        Ok((guest, next))
    }
}
