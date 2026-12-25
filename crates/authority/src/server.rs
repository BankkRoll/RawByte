//! TLS settings that answer a client in place of a host.

use std::{fmt, sync::Arc};

use rustls::{
    ServerConfig,
    server::{ClientHello, NoServerSessionStorage, ResolvesServerCert},
    sign::CertifiedKey,
    version::{TLS12, TLS13},
};

use crate::{Authority, IssueError, LeafName};

impl Authority {
    /// Gives the settings for one intercepted connection, for TLS 1.2 and 1.3.
    ///
    /// `host` is where the client asked to connect. If the client names a server in its handshake,
    /// it gets a certificate for that name instead, because that is the one it checks.
    ///
    /// SECURITY: that name is only the client's claim. Compare it with the scope and with `host`
    /// before anything is sent on.
    ///
    /// `protocols` are the application protocols to offer, the preferred one first, such as `h2`
    /// and `http/1.1`. A client that offers only others is refused. With an empty list, none is
    /// chosen.
    pub fn server_config(
        self: &Arc<Self>,
        host: LeafName,
        protocols: &[&[u8]],
    ) -> Result<ServerConfig, IssueError> {
        let mut config = ServerConfig::builder_with_provider(Arc::clone(&self.provider))
            .with_protocol_versions(&[&TLS13, &TLS12])
            .map_err(|_| IssueError::Cryptography)?
            .with_no_client_auth()
            .with_cert_resolver(Arc::new(Resolver {
                authority: Arc::clone(self),
                host,
            }));
        config.alpn_protocols = protocols.iter().map(|name| name.to_vec()).collect();
        // A resumed session would skip the certificate and could outlive a replaced authority.
        config.session_storage = Arc::new(NoServerSessionStorage {});
        config.send_tls13_tickets = 0;
        Ok(config)
    }
}

pub(crate) struct Resolver {
    pub(crate) authority: Arc<Authority>,
    pub(crate) host: LeafName,
}

impl ResolvesServerCert for Resolver {
    fn resolve(&self, hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        let named = match hello.server_name() {
            Some(name) => &LeafName::parse(name).ok()?,
            None => &self.host,
        };
        self.authority.issue(named).ok()
    }
}

impl fmt::Debug for Resolver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Resolver({})", self.host)
    }
}
