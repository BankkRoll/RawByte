//! The handshake.
//!
//! SECURITY: this is where a connection becomes a person. A connection that passes here acts with
//! everything the user may do, so nothing else in the engine may create such a role.
//!
//! - The first app proves that it knows the credential that arrived over standard input. Each
//!   connection uses up its credential and receives the next one.
//! - An app that starts after the old one crashed has no credential. It must run the same program
//!   file as the app that connected first, and no app may be connected.
//! - The engine's own program may ask the engine to end while no app is connected and nothing
//!   runs. It gets no role and no connection: the answer is the last message.
//! - The command line and MCP clients are refused. Their own, lesser role belongs in
//!   [`Door::admit`] once their grants exist.

use std::{
    env,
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
use crate::{engine::Engine, policy::KnownSecrets};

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
    /// Set once the engine has promised to end. No app may enter after that.
    is_ending: bool,
}

pub(super) struct Door {
    state: Mutex<State>,
    secrets: Arc<KnownSecrets>,
    presence: watch::Sender<Presence>,
    engine: Arc<Engine>,
}

/// What a client that has proven itself receives.
enum Entry {
    App(Guest, Credential),
    Ending,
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
            // Without the app nobody can answer, so every open confirmation counts as refused.
            self.door.engine.shared.set_attended(false);
            self.door
                .presence
                .send_modify(|presence| presence.connected = false);
        }
    }
}

impl Door {
    pub(super) fn new(
        credential: Credential,
        secrets: Arc<KnownSecrets>,
        engine: Arc<Engine>,
    ) -> Self {
        secrets.set_connection(&credential.reveal());
        Self {
            state: Mutex::new(State {
                credential,
                generation: 0,
                program: None,
                current: None,
                is_ending: false,
            }),
            secrets,
            presence: watch::channel(Presence::default()).0,
            engine,
        }
    }

    pub(super) fn presence(&self) -> watch::Receiver<Presence> {
        self.presence.subscribe()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs the handshake. The caller limits its time.
    pub(super) async fn admit(self: Arc<Self>, stream: Stream) -> Option<Box<Admitted>> {
        let peer = stream.peer().ok();
        let (mut read, mut write) = stream.split();
        match self.examine(&mut read, &mut write, peer).await {
            Ok(Entry::App(guest, next)) => {
                let welcome = Answer::Welcome(Welcome { next });
                frame::send(&mut write, &welcome, MAX_HANDSHAKE)
                    .await
                    .ok()?;
                Some(Box::new(Admitted { read, write, guest }))
            }
            Ok(Entry::Ending) => {
                // The client also sees the end of the engine, so a lost answer changes nothing.
                let _ = frame::send(&mut write, &Answer::Ending {}, MAX_HANDSHAKE).await;
                let _ = timeout(FAREWELL, frame::read(&mut read, 0)).await;
                None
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
    ) -> Result<Entry, Refusal> {
        let first = frame::read(read, MAX_HANDSHAKE)
            .await
            .map_err(|_| Refusal::Protocol)?;
        let opening = Opening::read(&first).map_err(|error| match error {
            OpeningError::Version(_) => Refusal::Version,
            OpeningError::Frame(_) => Refusal::Protocol,
        })?;
        match (opening.client, opening.means) {
            (ClientKind::App, _) | (ClientKind::Ending, Means::Program) => {}
            (ClientKind::CommandLine | ClientKind::Mcp, _)
            | (ClientKind::Ending, Means::Credential) => return Err(Refusal::NotAllowed),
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
        if opening.client == ClientKind::Ending {
            return self.end(&peer).map(|()| Entry::Ending);
        }
        self.enter(opening.means, generation, peer)
    }

    /// Decides whether the engine may end, and closes the door in the same step, so that no app
    /// can enter an engine that is about to go.
    fn end(&self, peer: &Peer) -> Result<(), Refusal> {
        let own = env::current_exe().map_err(|_| Refusal::NotAllowed)?;
        if !peer.runs(&own) {
            return Err(Refusal::NotAllowed);
        }
        let mut state = self.state();
        // Before the first connection the app that started this engine is on its way.
        if state.current.is_some() || !self.presence.borrow().ever {
            return Err(Refusal::InUse);
        }
        if self.engine.is_working() {
            return Err(Refusal::Working);
        }
        state.is_ending = true;
        // In the same step, because a client that stops reading ends this handshake early.
        self.engine.quit.cancel();
        Ok(())
    }

    /// The last checks and the change of state in one step, so two clients cannot both pass.
    fn enter(
        self: &Arc<Self>,
        means: Means,
        generation: u64,
        peer: Peer,
    ) -> Result<Entry, Refusal> {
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
        if state.is_ending {
            return Err(Refusal::Closing);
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
        self.engine.shared.set_attended(true);
        self.presence.send_replace(Presence {
            connected: true,
            ever: true,
        });
        Ok(Entry::App(guest, next))
    }
}

#[cfg(test)]
mod tests {
    use std::{env, sync::Arc};

    use rawbyte_commands::Effect;
    use rawbyte_protocol::{
        credential::Credential,
        handshake::{Means, Refusal},
        transport::Peer,
    };
    use tokio::task::block_in_place;

    use super::{Door, Entry, Guest};
    use crate::{
        commands::tests::{World, ask},
        policy::KnownSecrets,
    };

    fn peer() -> Peer {
        Peer {
            process: std::process::id(),
            program: env::current_exe().unwrap().canonicalize().unwrap(),
        }
    }

    fn door(world: &World) -> Arc<Door> {
        let secrets = Arc::new(KnownSecrets::default());
        let engine = Arc::clone(&world.engine);
        Arc::new(Door::new(Credential::generate().unwrap(), secrets, engine))
    }

    fn enter(door: &Arc<Door>, means: Means, generation: u64) -> Result<Guest, Refusal> {
        match door.enter(means, generation, peer())? {
            Entry::App(guest, _) => Ok(guest),
            Entry::Ending => panic!("no app entered"),
        }
    }

    /// The installer goes on after the promise, so an app that enters then would lose its engine.
    #[tokio::test(flavor = "multi_thread")]
    async fn no_app_enters_after_the_promise_to_end() {
        let world = World::new().await;
        let door = door(&world);
        drop(enter(&door, Means::Credential, 0).unwrap());
        door.end(&peer()).unwrap();
        for means in [Means::Credential, Means::Program] {
            let refusal = enter(&door, means, 1).err();
            assert_eq!(refusal, Some(Refusal::Closing));
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn without_the_app_every_question_is_refused() {
        let world = World::new().await;
        let (engine, door) = (&world.engine, door(&world));
        let guest = enter(&door, Means::Credential, 0).unwrap();
        let (_asking, _, _) = block_in_place(|| ask(engine, world.project, Effect::ChangeLocal));
        assert_eq!(engine.shared.approvals.open(world.project).len(), 1);
        drop(guest);
        assert!(engine.shared.approvals.open(world.project).is_empty());
    }
}
