//! Accepts connections and decides who is on the other side.

mod connection;
mod door;

use std::{collections::BTreeMap, sync::Arc, time::Duration};

use rawbyte_commands::Executor;
use rawbyte_protocol::{credential::Credential, transport::Listener};
use tokio::{
    sync::{Semaphore, watch},
    time::{sleep, timeout},
};
use tokio_util::{sync::CancellationToken, task::TaskTracker};

use self::{
    connection::Session,
    door::{Admitted, Door},
};
use crate::{commands::Route, engine::Engine, policy::KnownSecrets};

/// Connections that have not proven themselves. Further ones are closed at once.
const MAX_STRANGERS: usize = 16;
/// Time for the whole handshake.
const HANDSHAKE_LIMIT: Duration = Duration::from_secs(5);
/// Pause after the system refused to give a connection, so that a lasting failure uses no
/// processor time.
const FAILURE_PAUSE: Duration = Duration::from_millis(100);

/// Serves connections until `closing` is cancelled.
pub(crate) struct Server {
    door: Arc<Door>,
    session: Arc<Session>,
    tasks: TaskTracker,
    closing: CancellationToken,
}

impl Server {
    pub(crate) fn new(
        credential: Credential,
        engine: Arc<Engine>,
        executor: Executor,
        routes: BTreeMap<&'static str, Route>,
        secrets: Arc<KnownSecrets>,
    ) -> Self {
        Self {
            door: Arc::new(Door::new(credential, secrets, Arc::clone(&engine))),
            session: Arc::new(Session::new(engine, executor, routes)),
            tasks: TaskTracker::new(),
            closing: CancellationToken::new(),
        }
    }

    /// Whether an app is connected, and whether one ever was.
    pub(crate) fn presence(&self) -> watch::Receiver<Presence> {
        self.door.presence()
    }

    /// Accepts connections until [`Server::close`] is called.
    pub(crate) async fn run(&self, listener: Listener) {
        let strangers = Arc::new(Semaphore::new(MAX_STRANGERS));
        loop {
            let stream = tokio::select! {
                () = self.closing.cancelled() => return,
                accepted = listener.accept() => accepted,
            };
            let stream = match stream {
                Ok(stream) => stream,
                Err(error) => {
                    self.session
                        .engine
                        .log
                        .write("a connection was not accepted", &error);
                    sleep(FAILURE_PAUSE).await;
                    continue;
                }
            };
            // A stranger over the limit is dropped here, which closes its connection.
            let Ok(place) = Arc::clone(&strangers).try_acquire_owned() else {
                continue;
            };
            let (door, session) = (Arc::clone(&self.door), Arc::clone(&self.session));
            let closing = self.closing.clone();
            self.tasks.spawn(async move {
                let admitted = timeout(HANDSHAKE_LIMIT, door.admit(stream)).await;
                drop(place);
                if let Ok(Some(admitted)) = admitted {
                    let Admitted { read, write, guest } = *admitted;
                    session.serve(read, write, &guest, &closing).await;
                }
            });
        }
    }

    /// Tells clients that the engine is closing, and stops accepting.
    pub(crate) fn close(&self) {
        self.closing.cancel();
        self.tasks.close();
    }

    /// Waits until every connection has received its last replies.
    pub(crate) async fn closed(&self) {
        self.tasks.wait().await;
    }
}

/// Whether an app is there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Presence {
    /// One is connected now.
    pub(crate) connected: bool,
    /// One was connected before or is now.
    pub(crate) ever: bool,
}
