//! The proxy for one sandboxed tool.
//!
//! It opens no port. The engine hands it each connection that comes out of the sandbox, so no
//! other program can even try to use it.

use std::{
    fmt,
    net::{Ipv4Addr, SocketAddr},
    sync::Arc,
};

use thiserror::Error;
use tokio::{
    io::{AsyncRead, AsyncWrite},
    sync::Semaphore,
};

use crate::{
    Intercept, Mode, Parts, Settings, Source, connection,
    proxy::{places, share},
    shared::Shared,
};

/// The settings would give a tool the rights of a person, let it in without a credential, or need a
/// listener.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
#[error("a proxy for a tool needs a tool as its source, a credential and the forward mode")]
pub struct NotForTools;

/// A proxy without a listener. Dropping it ends every connection, and [`Inside::stop`] also waits
/// until every record is written.
pub struct Inside {
    shared: Arc<Shared>,
    free: Arc<Semaphore>,
}

impl fmt::Debug for Inside {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Inside")
            .field("source", &self.shared.settings.source)
            .finish_non_exhaustive()
    }
}

impl Inside {
    /// Prepares the proxy. The address and port of the settings are not used.
    ///
    /// SECURITY: with [`Source::Person`] a tool could leave the scope and would have no limits, so
    /// that is refused. The other modes answer clients that did not sign in.
    pub fn new(parts: Parts, settings: Settings) -> Result<Self, NotForTools> {
        if matches!(settings.source, Source::Person)
            || settings.credential.is_none()
            || settings.mode != Mode::Forward
        {
            return Err(NotForTools);
        }
        // No listener exists, and only the other modes look at its address.
        let nowhere = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
        let shared = share(parts, settings, nowhere);
        let free = places(&shared);
        Ok(Self { shared, free })
    }

    /// The intercept queue.
    pub fn intercept(&self) -> &Arc<Intercept> {
        &self.shared.intercept
    }

    /// Serves one connection until it ends or the proxy stops. Dropping the future ends it too.
    pub async fn serve(&self, stream: impl AsyncRead + AsyncWrite + Send + Unpin + 'static) {
        let serving = async {
            let Ok(place) = Arc::clone(&self.free).acquire_owned().await else {
                return;
            };
            connection::serve(Arc::clone(&self.shared), Box::new(stream), place).await;
        };
        let _ = self.shared.stop.run_until_cancelled(serving).await;
    }

    /// Ends every connection, and returns after every record is finished. Later ones end
    /// at once.
    pub async fn stop(&self) {
        self.shared.stop.cancel();
        self.shared.tasks.close();
        self.shared.tasks.wait().await;
    }
}

impl Drop for Inside {
    fn drop(&mut self) {
        self.shared.stop.cancel();
        self.shared.tasks.close();
    }
}
