//! Handshakes in memory between rustls as a client and the settings of the authority.

use std::sync::Arc;

use rustls::{
    CertificateError, ClientConfig, ClientConnection, Error, RootCertStore, ServerConfig,
    ServerConnection, SupportedProtocolVersion,
    crypto::aws_lc_rs,
    pki_types::ServerName,
    version::{TLS12, TLS13},
};

use super::{Install, authority, in_days, name};
use crate::{Authority, server::Resolver};

struct Client<'a> {
    trusts: &'a Authority,
    asks_for: &'a str,
    names_server: bool,
    versions: Vec<&'static SupportedProtocolVersion>,
    protocols: &'a [&'a [u8]],
}

impl<'a> Client<'a> {
    fn new(trusts: &'a Authority, asks_for: &'a str) -> Self {
        Self {
            trusts,
            asks_for,
            names_server: true,
            versions: vec![&TLS13, &TLS12],
            protocols: &[],
        }
    }

    fn connection(&self) -> ClientConnection {
        let mut roots = RootCertStore::empty();
        roots.add(self.trusts.certificate_der().clone()).unwrap();
        let mut config =
            ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
                .with_protocol_versions(&self.versions)
                .unwrap()
                .with_root_certificates(roots)
                .with_no_client_auth();
        config.enable_sni = self.names_server;
        config.alpn_protocols = self.protocols.iter().map(|name| name.to_vec()).collect();
        let host = ServerName::try_from(self.asks_for.to_owned()).unwrap();
        ClientConnection::new(Arc::new(config), host).unwrap()
    }

    /// Runs the handshake and gives the first error of either side.
    fn connect(&self, server: ServerConfig) -> Result<(ClientConnection, ServerConnection), Error> {
        let mut client = self.connection();
        let mut server = ServerConnection::new(Arc::new(server)).unwrap();
        while client.is_handshaking() || server.is_handshaking() {
            let mut bytes = Vec::new();
            while client.wants_write() {
                client.write_tls(&mut bytes).unwrap();
            }
            let mut rest = bytes.as_slice();
            while !rest.is_empty() {
                server.read_tls(&mut rest).unwrap();
                server.process_new_packets()?;
            }
            let mut bytes = Vec::new();
            while server.wants_write() {
                server.write_tls(&mut bytes).unwrap();
            }
            let mut rest = bytes.as_slice();
            while !rest.is_empty() {
                client.read_tls(&mut rest).unwrap();
                client.process_new_packets()?;
            }
        }
        Ok((client, server))
    }
}

#[test]
fn clients_accept_names_and_addresses_in_both_versions() {
    let authority = authority();
    for version in [&TLS12, &TLS13] {
        for host in [
            "example.com",
            "localhost",
            "xn--bcher-kva.example",
            "a_b.example",
            "127.0.0.1",
            "::1",
        ] {
            let server = authority.server_config(name(host), &[]).unwrap();
            let mut client = Client::new(&authority, host);
            client.versions = vec![version];
            let (client, _) = client.connect(server).unwrap();
            assert_eq!(client.protocol_version(), Some(version.version), "{host}");
        }
    }
}

#[test]
fn a_client_that_names_no_server_gets_the_host_it_connected_to() {
    let authority = authority();
    let mut client = Client::new(&authority, "example.com");
    client.names_server = false;
    let server = authority.server_config(name("example.com"), &[]).unwrap();
    client.connect(server).unwrap();
    let other = authority.server_config(name("other.example"), &[]).unwrap();
    assert!(wrong_name(&client.connect(other).unwrap_err()));
}

#[test]
fn the_name_in_the_handshake_comes_first() {
    let authority = authority();
    let server = authority.server_config(name("192.0.2.1"), &[]).unwrap();
    Client::new(&authority, "example.com")
        .connect(server)
        .unwrap();
}

fn wrong_name(error: &Error) -> bool {
    matches!(
        error,
        Error::InvalidCertificate(
            CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. }
        )
    )
}

/// Always presents the certificate for one name at one time.
fn fixed(authority: &Authority, host: &str, days: i64) -> ServerConfig {
    let leaf = authority.issue_at(&name(host), in_days(days)).unwrap();
    let mut config = ServerConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_protocol_versions(&[&TLS13, &TLS12])
        .unwrap()
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(rustls::sign::SingleCertAndKey::from(Arc::clone(
            &leaf.certified,
        ))));
    config.send_tls13_tickets = 0;
    config
}

#[test]
fn a_certificate_for_another_name_is_refused() {
    let authority = authority();
    for (issued, asked) in [
        ("example.com", "www.example.com"),
        ("example.com", "example.org"),
        ("127.0.0.1", "127.0.0.2"),
        ("127.0.0.1", "example.com"),
        ("example.com", "127.0.0.1"),
        ("::1", "::2"),
    ] {
        let error = Client::new(&authority, asked)
            .connect(fixed(&authority, issued, 0))
            .unwrap_err();
        assert!(wrong_name(&error), "{issued} for {asked}: {error:?}");
    }
}

#[test]
fn an_expired_certificate_is_refused() {
    let install = Install::new();
    let authority = Arc::new(install.open_at(in_days(-30)).unwrap());
    let client = Client::new(&authority, "example.com");
    let error = client
        .connect(fixed(&authority, "example.com", -10))
        .unwrap_err();
    assert!(
        matches!(
            error,
            Error::InvalidCertificate(
                CertificateError::Expired | CertificateError::ExpiredContext { .. }
            )
        ),
        "{error:?}"
    );
    let server = authority.server_config(name("example.com"), &[]).unwrap();
    client.connect(server).unwrap();
}

#[test]
fn a_certificate_of_another_install_is_refused() {
    let (ours, theirs) = (authority(), authority());
    let server = theirs.server_config(name("example.com"), &[]).unwrap();
    let error = Client::new(&ours, "example.com")
        .connect(server)
        .unwrap_err();
    assert!(
        matches!(
            error,
            Error::InvalidCertificate(CertificateError::UnknownIssuer)
        ),
        "{error:?}"
    );
}

#[test]
fn the_caller_chooses_the_application_protocol() {
    let authority = authority();
    let mut client = Client::new(&authority, "example.com");
    client.protocols = &[b"http/1.1", b"h2"];
    for (offered, expected) in [
        (vec![b"h2".as_slice(), b"http/1.1"], Some(b"h2".as_slice())),
        (vec![b"http/1.1".as_slice()], Some(b"http/1.1".as_slice())),
        (Vec::new(), None),
    ] {
        let server = authority
            .server_config(name("example.com"), &offered)
            .unwrap();
        let (client, server) = client.connect(server).unwrap();
        assert_eq!(client.alpn_protocol(), expected);
        assert_eq!(server.alpn_protocol(), expected);
    }
    let server = authority
        .server_config(name("example.com"), &[b"h3"])
        .unwrap();
    assert!(client.connect(server).is_err());
}

#[test]
fn sessions_are_never_resumed() {
    let authority = authority();
    let config = authority.server_config(name("example.com"), &[]).unwrap();
    assert_eq!(config.send_tls13_tickets, 0);
    assert!(!config.session_storage.can_cache());
    assert!(!config.ticketer.enabled());
    assert!(!config.enable_secret_extraction);
}

#[test]
fn debug_text_of_the_settings_names_only_the_host() {
    let resolver = Resolver {
        authority: authority(),
        host: name("example.com"),
    };
    assert_eq!(format!("{resolver:?}"), "Resolver(example.com)");
}
