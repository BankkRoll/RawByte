//! Starting and stopping one listener.

use std::{
    fmt, io,
    net::SocketAddr,
    sync::{
        Arc, Mutex, PoisonError, RwLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use rawbyte_authority::Authority;
use rawbyte_client::{Relaxed, TlsSettings};
use rawbyte_gate::{Browsing, Gate, Rule, Scheme};
use thiserror::Error;
use tokio::{sync::Semaphore, time::sleep};
use tokio_util::{sync::CancellationToken, task::TaskTracker};

use crate::{
    InjectError, Injection, Injector, Intercept, Mode, OpenSocket, Recorder, Settings,
    connection::serve,
    inject::{self, Sockets},
    listen::Door,
    shared::Shared,
    shares::Shares,
};

/// How long a listener waits after the system could not accept a connection.
const PAUSE: Duration = Duration::from_millis(50);

/// What the engine provides.
///
/// SECURITY: there is no [`rawbyte_gate::Control`] in here. The proxy cannot change the scope or a
/// limit, nor resume traffic after a stop.
#[derive(Clone)]
pub struct Parts {
    /// The gate of the project.
    pub gate: Gate,
    /// The right to browse, from the same gate. Also needed to protect the port of the listener.
    pub browsing: Arc<Browsing>,
    /// The authority of this install, whose certificates the browser trusts.
    pub authority: Arc<Authority>,
    /// How TLS is spoken with servers. Its trust must not contain the authority above.
    pub tls: Arc<TlsSettings>,
    /// Where everything is recorded.
    pub recorder: Arc<dyn Recorder>,
}

impl fmt::Debug for Parts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Parts(..)")
    }
}

/// Why a listener could not start.
#[derive(Debug, Error)]
pub enum StartError {
    /// The port is in use or not allowed.
    #[error("the port could not be opened: {}", .0.kind())]
    Listen(#[source] io::Error),
}

/// A running listener. Dropping it ends every connection, and [`Proxy::stop`] also waits until
/// every record is written.
pub struct Proxy {
    address: SocketAddr,
    shared: Arc<Shared>,
}

impl fmt::Debug for Proxy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Proxy")
            .field("address", &self.address)
            .field("source", &self.shared.settings.source)
            .finish_non_exhaustive()
    }
}

impl Proxy {
    /// Opens the listener. It has to be called inside a Tokio runtime.
    ///
    /// A transparent listener with a credential fails as [`io::ErrorKind::Unsupported`], and one
    /// that stands for a site without HTTP as [`io::ErrorKind::InvalidInput`].
    pub async fn start(parts: Parts, settings: Settings) -> Result<Self, StartError> {
        if matches!(settings.mode, Mode::Transparent { .. }) && settings.credential.is_some() {
            // SECURITY: starting without the password would let in everyone it should keep out.
            return Err(StartError::Listen(io::Error::new(
                io::ErrorKind::Unsupported,
                "clients of a transparent listener cannot sign in",
            )));
        }
        if matches!(&settings.mode, Mode::Reverse(target) if target.scheme == Scheme::Tcp) {
            return Err(StartError::Listen(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a reverse listener needs an http or https target",
            )));
        }
        let door = Door::open(settings.at, settings.port, Arc::clone(&parts.browsing))
            .await
            .map_err(StartError::Listen)?;
        let address = door.address();
        let shared = share(parts, settings, address);
        shared.tasks.spawn(accept(Arc::clone(&shared), door));
        Ok(Self { address, shared })
    }

    /// Where the browser has to connect.
    pub const fn address(&self) -> SocketAddr {
        self.address
    }

    /// The intercept queue.
    pub fn intercept(&self) -> &Arc<Intercept> {
        &self.shared.intercept
    }

    /// The open `WebSocket` connections in scope, in the order in which they opened.
    pub fn open_sockets(&self) -> Vec<OpenSocket> {
        self.shared.sockets.open()
    }

    /// Adds a message to an open `WebSocket`, and returns after it was recorded and sent.
    ///
    /// It never goes between the parts of another message, and it waits behind messages that wait
    /// for a decision. A message of a tool to a server also waits for its turn under the rate
    /// limit. Dropping the future before the message is sent means that it is never sent.
    pub async fn inject(&self, injection: Injection, by: Injector) -> Result<(), InjectError> {
        inject::inject(&self.shared, injection, by).await
    }

    /// Changes how TLS is spoken with servers, for the next connections.
    pub fn set_tls(&self, tls: Arc<TlsSettings>) {
        *self
            .shared
            .tls
            .write()
            .unwrap_or_else(PoisonError::into_inner) = tls;
        self.shared
            .versions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }

    /// Hosts whose certificates are not checked in the general way. Show them for as long as the
    /// listener runs.
    pub fn relaxed_tls(&self) -> Vec<Relaxed> {
        self.shared.tls().relaxed()
    }

    /// Changes which hosts stay encrypted, for the next connections.
    pub fn set_pass_through(&self, rules: Vec<Rule>) {
        *self
            .shared
            .pass_through
            .write()
            .unwrap_or_else(PoisonError::into_inner) = rules;
    }

    /// Turns recording facts about browsing outside the scope on or off.
    pub fn set_stores_outside(&self, is_on: bool) {
        self.shared.stores_outside.store(is_on, Ordering::Relaxed);
    }

    /// Ends every connection, and returns after the port is free and every record is finished.
    pub async fn stop(self) {
        self.shared.stop.cancel();
        self.shared.tasks.close();
        self.shared.tasks.wait().await;
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        self.shared.stop.cancel();
        self.shared.tasks.close();
    }
}

/// What the connections of one proxy have in common. `address` is that of its listener.
pub(crate) fn share(parts: Parts, mut settings: Settings, address: SocketAddr) -> Arc<Shared> {
    let limits = settings.limits;
    Arc::new(Shared {
        gate: parts.gate,
        browsing: parts.browsing,
        authority: parts.authority,
        tls: RwLock::new(parts.tls),
        recorder: parts.recorder,
        pass_through: RwLock::new(std::mem::take(&mut settings.pass_through)),
        stores_outside: AtomicBool::new(settings.stores_outside),
        intercept: Arc::new(Intercept::new(limits.patience)),
        sockets: Sockets::default(),
        tasks: TaskTracker::new(),
        stop: CancellationToken::new(),
        // Zero stands for "no exchange" in events.
        numbers: AtomicU64::new(1),
        connections: Arc::new(Semaphore::new(limits.connections)),
        shares: Shares::new(&limits),
        versions: Mutex::default(),
        settings,
        address,
    })
}

/// Clients that have not signed in get places of their own.
///
/// SECURITY: every program on this computer can connect to a listener, and they must not keep the
/// browser out.
pub(crate) fn places(shared: &Shared) -> Arc<Semaphore> {
    if shared.settings.credential.is_some() {
        Arc::new(Semaphore::new(
            shared.settings.limits.connections.div_ceil(8),
        ))
    } else {
        Arc::clone(&shared.connections)
    }
}

async fn accept(shared: Arc<Shared>, door: Door) {
    let free = places(&shared);
    let stop = shared.stop.clone();
    let accepting = async {
        loop {
            // The next connection waits in the system until one here has ended.
            let Ok(slot) = Arc::clone(&free).acquire_owned().await else {
                return;
            };
            let Ok(stream) = door.accept().await else {
                sleep(PAUSE).await;
                continue;
            };
            let connection = Box::pin(serve(Arc::clone(&shared), stream, slot));
            let stop = shared.stop.clone();
            shared.tasks.spawn(async move {
                let _ = stop.run_until_cancelled_owned(connection).await;
            });
        }
    };
    let _ = stop.run_until_cancelled(accepting).await;
}
