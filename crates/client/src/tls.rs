//! TLS settings, and an honest record of what a server presented.
//!
//! The cryptography comes from AWS-LC through `aws-lc-rs`, chosen on purpose:
//!
//! - Security: it descends from `BoringSSL`, parts of it are formally verified, and it offers the
//!   hybrid post-quantum key exchange that modern servers prefer. rustls has marked its other
//!   provider, `ring`, as deprecated because that one has none.
//! - Maintenance: a paid team maintains it and publishes security advisories.
//! - License: ISC, Apache-2.0, MIT and BSD-3-Clause, all compatible with AGPL-3.0-or-later.
//! - Build: a C compiler on every system, as for `ring`. `CMake` is not needed on the supported
//!   systems. On Windows it uses its own ready assembler output, so NASM is not needed either.
//!
//! SECURITY: the provider is always passed on explicitly. Another crate that installs or enables a
//! different one changes nothing here.
//!
//! What cannot be tested with rustls: SSL 2 and 3, TLS 1.0 and 1.1, RSA key exchange, finite-field
//! Diffie-Hellman, CBC, RC4 and 3DES cipher suites, compression, renegotiation and SHA-1
//! signatures. A server that offers only these fails in the handshake with a clear error.

use std::{
    collections::BTreeSet,
    fmt,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use aws_lc_rs::digest::{SHA256, digest};
use rawbyte_gate::{GateStream, Host, Requests, Rule, RuleHasPath, Target};
use rawbyte_secrets::{AccessLog, AccessReason, Secret};
use rustls::{
    CertificateError, ClientConfig, DigitallySignedStruct, DistinguishedName, RootCertStore,
    SignatureScheme, SupportedProtocolVersion,
    client::{
        ResolvesClientCert, Resumption,
        danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
        verify_server_cert_signed_by_trust_anchor, verify_server_name,
    },
    crypto::{
        CryptoProvider,
        aws_lc_rs::{default_provider, sign::any_supported_type},
        verify_tls12_signature, verify_tls13_signature,
    },
    pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime, pem::PemObject},
    server::ParsedCertificate,
    sign::CertifiedKey,
    version::{TLS12, TLS13},
};
use thiserror::Error;
use tokio::{
    io::{AsyncRead, AsyncWrite},
    time::{Instant, timeout_at},
};
use tokio_rustls::{TlsConnector, client::TlsStream};
use tokio_util::sync::CancellationToken;
use zeroize::Zeroize;

use crate::{ClientError, Step, certificate::CertificateFacts, exchange::later};

/// Most problems recorded for one certificate chain.
const MAX_PROBLEMS: usize = 8;

/// Why TLS could not be used.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum TlsError {
    /// The certificate has problems, and the caller did not accept them for this host.
    #[error("the server certificate is not valid; its problems are in the connection details")]
    Certificate,
    /// The handshake failed for another reason.
    #[error("the TLS handshake failed: {0}")]
    Handshake(HandshakeProblem),
    /// The server chose another protocol than the message needs.
    #[error("the server does not speak the chosen HTTP version")]
    Protocol,
    /// The host cannot be used as a server name.
    #[error("this host cannot be used as a TLS server name")]
    ServerName,
    /// The client certificate or its key cannot be read.
    #[error("the client certificate or its private key cannot be read")]
    ClientCertificate,
    /// A trusted certificate cannot be read.
    #[error("a trusted certificate cannot be read")]
    Trust,
}

/// Why a handshake failed, without any text from the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Error)]
pub enum HandshakeProblem {
    /// No common version, cipher suite or key exchange. The server may support only old ones,
    /// which cannot be tested.
    #[error("the server and this client have no TLS version or cipher in common")]
    NothingInCommon,
    /// The server asked for a client certificate, got none that it can use, and gave up.
    #[error("the server asked for a client certificate and got none that it accepts")]
    CertificateRequired,
    /// The server refused with an alert.
    #[error("the server refused the handshake")]
    Refused,
    /// The server does not prove that it owns the certificate, which is never acceptable.
    #[error("the server could not prove that it owns its certificate")]
    Signature,
    /// The answer is not TLS.
    #[error("the server did not answer with TLS")]
    NotTls,
    /// The connection ended.
    #[error("the connection ended during the handshake")]
    Closed,
    /// Anything else.
    #[error("the server broke the protocol")]
    Protocol,
}

/// A TLS version that can be tested.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TlsVersion {
    /// TLS 1.2.
    Tls12,
    /// TLS 1.3.
    Tls13,
}

/// A certificate and key that identify the user to a server.
///
/// SECURITY: the key is taken over once and then lives only inside the cryptography library, which
/// clears it. Nothing here can show or return it.
pub struct ClientCertificate(Arc<CertifiedKey>);

impl ClientCertificate {
    /// Reads a PEM certificate chain and a private key in PEM form, and checks that they belong
    /// together. An encrypted key has to be decrypted first.
    pub fn from_pem(chain: &[u8], key: &Secret, log: &dyn AccessLog) -> Result<Self, TlsError> {
        let chain: Vec<CertificateDer<'static>> = CertificateDer::pem_slice_iter(chain)
            .collect::<Result<_, _>>()
            .map_err(|_| TlsError::ClientCertificate)?;
        if chain.is_empty() {
            return Err(TlsError::ClientCertificate);
        }
        let mut key = key
            .expose(AccessReason::Send, log, PrivateKeyDer::from_pem_slice)
            .map_err(|_| TlsError::ClientCertificate)?;
        let signing = any_supported_type(&key);
        key.zeroize();
        let certified = CertifiedKey::new(chain, signing.map_err(|_| TlsError::ClientCertificate)?);
        certified
            .keys_match()
            .map_err(|_| TlsError::ClientCertificate)?;
        Ok(Self(Arc::new(certified)))
    }
}

impl fmt::Debug for ClientCertificate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ClientCertificate(..)")
    }
}

/// Authorities whose certificates count as valid.
#[derive(Clone, Debug)]
pub struct Trust(Arc<RootCertStore>);

impl Trust {
    /// The authorities that the operating system trusts, and how many of them cannot be read.
    /// Read them once and share the value, because this reads many files.
    ///
    /// SECURITY: `except` holds the SHA-256 fingerprint of each authority that this program itself
    /// created for its proxy. The user's browser has to trust it, but no real server uses it. With
    /// it, someone who steals its key could also deceive this client.
    pub fn system(except: &[[u8; 32]]) -> (Self, usize) {
        let found = rustls_native_certs::load_native_certs();
        let (store, ignored) = without(found.certs, except);
        let unreadable = ignored.saturating_add(found.errors.len());
        (Self(Arc::new(store)), unreadable)
    }

    /// Only these authorities, in DER form.
    pub fn only<'a>(certificates: impl IntoIterator<Item = &'a [u8]>) -> Result<Self, TlsError> {
        let mut store = RootCertStore::empty();
        for certificate in certificates {
            store
                .add(CertificateDer::from(certificate.to_vec()))
                .map_err(|_| TlsError::Trust)?;
        }
        Ok(Self(Arc::new(store)))
    }

    /// These authorities and further ones in DER form, such as the one of a test environment.
    pub fn and<'a>(
        &self,
        certificates: impl IntoIterator<Item = &'a [u8]>,
    ) -> Result<Self, TlsError> {
        let mut store = RootCertStore::clone(&self.0);
        for certificate in certificates {
            store
                .add(CertificateDer::from(certificate.to_vec()))
                .map_err(|_| TlsError::Trust)?;
        }
        Ok(Self(Arc::new(store)))
    }
}

/// TLS settings for some hosts. What is not set here comes from the general [`TlsSettings`].
///
/// The rule is about the host that the connection goes to. It is written like a scope rule, so
/// `*.a.test` does not cover `a.test`.
#[derive(Debug)]
pub struct HostTls {
    rule: Rule,
    trust: Option<Trust>,
    versions: Vec<TlsVersion>,
    certificate: Option<Arc<ClientCertificate>>,
}

impl HostTls {
    /// Settings for the hosts of this rule, without any difference yet.
    pub fn new(rule: Rule) -> Result<Self, RuleHasPath> {
        if rule.has_path() {
            return Err(RuleHasPath);
        }
        Ok(Self {
            rule,
            trust: None,
            versions: Vec::new(),
            certificate: None,
        })
    }

    /// Accepts certificates of these authorities instead of the general ones. Use [`Trust::and`]
    /// to keep those as well.
    #[must_use]
    pub fn with_trust(mut self, trust: Trust) -> Self {
        self.trust = Some(trust);
        self
    }

    /// Offers only these versions.
    #[must_use]
    pub fn with_versions(mut self, versions: impl IntoIterator<Item = TlsVersion>) -> Self {
        self.versions = versions.into_iter().collect();
        self
    }

    /// Presents this certificate when one of these servers asks for one.
    #[must_use]
    pub fn with_certificate(mut self, certificate: ClientCertificate) -> Self {
        self.certificate = Some(Arc::new(certificate));
        self
    }
}

/// How the check of server certificates differs from the general one for some hosts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Relaxation {
    /// Any certificate is accepted. Whoever controls the network can read and change the traffic.
    AnyCertificate,
    /// The hosts have authorities of their own.
    OwnAuthorities,
}

/// Hosts whose certificates are checked in another way. Show each of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Relaxed {
    /// A host, or a rule as written.
    pub hosts: String,
    /// What is different.
    pub how: Relaxation,
}

/// Collects certificates except those with these fingerprints, and counts the unreadable ones.
fn without(
    mut certificates: Vec<CertificateDer<'static>>,
    except: &[[u8; 32]],
) -> (RootCertStore, usize) {
    certificates.retain(|certificate| {
        let fingerprint = digest(&SHA256, certificate);
        except.iter().all(|own| fingerprint.as_ref() != own)
    });
    let mut store = RootCertStore::empty();
    let (_, ignored) = store.add_parsable_certificates(certificates);
    (store, ignored)
}

/// How TLS is spoken. Connections are shared only between requests that use the same `Arc` of
/// these settings.
#[derive(Debug)]
pub struct TlsSettings {
    trust: Trust,
    versions: Vec<TlsVersion>,
    accepted: BTreeSet<String>,
    certificate: Option<Arc<ClientCertificate>>,
    hosts: Vec<Arc<HostTls>>,
}

impl TlsSettings {
    /// Accepts only valid certificates from these authorities.
    pub const fn new(trust: Trust) -> Self {
        Self {
            trust,
            versions: Vec::new(),
            accepted: BTreeSet::new(),
            certificate: None,
            hosts: Vec::new(),
        }
    }

    /// Uses other settings for some hosts. If several rules cover a host, only the first one that
    /// was added counts, so add the exact ones before the wide ones.
    #[must_use]
    pub fn with_host(mut self, host: HostTls) -> Self {
        self.hosts.push(Arc::new(host));
        self
    }

    /// Every host whose certificates are not checked in the general way.
    pub fn relaxed(&self) -> Vec<Relaxed> {
        let any = self.accepted.iter().map(|host| Relaxed {
            hosts: host.clone(),
            how: Relaxation::AnyCertificate,
        });
        let own = self.hosts.iter().filter(|host| host.trust.is_some());
        let own = own.map(|host| Relaxed {
            hosts: host.rule.text().to_owned(),
            how: Relaxation::OwnAuthorities,
        });
        any.chain(own).collect()
    }

    /// Accepts any certificate from this one host. Every problem is still recorded, and the
    /// connection details say that it was accepted by choice.
    ///
    /// The host is the name that the certificate is checked for: the TLS server name if one is
    /// sent, otherwise the host of the connection.
    #[must_use]
    pub fn accepting_invalid(mut self, host: &Host) -> Self {
        self.accepted.insert(host.to_string());
        self
    }

    /// Offers only these versions.
    #[must_use]
    pub fn with_versions(mut self, versions: impl IntoIterator<Item = TlsVersion>) -> Self {
        self.versions = versions.into_iter().collect();
        self
    }

    /// Presents this certificate when the server asks for one.
    #[must_use]
    pub fn with_certificate(mut self, certificate: ClientCertificate) -> Self {
        self.certificate = Some(Arc::new(certificate));
        self
    }

    /// The same settings without any client certificate, which names the user to a server.
    pub(crate) fn for_another_origin(self: Arc<Self>) -> Arc<Self> {
        let is_named = |host: &Arc<HostTls>| host.certificate.is_some();
        if self.certificate.is_none() && !self.hosts.iter().any(is_named) {
            return self;
        }
        let without = |host: &Arc<HostTls>| {
            Arc::new(HostTls {
                rule: host.rule.clone(),
                trust: host.trust.clone(),
                versions: host.versions.clone(),
                certificate: None,
            })
        };
        Arc::new(Self {
            trust: self.trust.clone(),
            versions: self.versions.clone(),
            accepted: self.accepted.clone(),
            certificate: None,
            hosts: self.hosts.iter().map(without).collect(),
        })
    }

    /// The same settings without accepted certificates, for a server that has to prove who it is.
    pub(crate) fn without_exceptions(self: Arc<Self>) -> Arc<Self> {
        if self.accepted.is_empty() {
            return self;
        }
        Arc::new(Self {
            trust: self.trust.clone(),
            versions: self.versions.clone(),
            accepted: BTreeSet::new(),
            certificate: self.certificate.clone(),
            hosts: self.hosts.clone(),
        })
    }

    /// What counts for a connection to this target whose certificate has to be for `name`.
    fn choose(&self, target: &Target, name: &Host) -> Chosen<'_> {
        let host = self.hosts.iter().find(|host| host.rule.covers(target));
        // SECURITY: the authorities of a host may not vouch for another name.
        let named = Target {
            host: name.clone(),
            ..target.clone()
        };
        let own_trust = host
            .filter(|host| host.rule.covers(&named))
            .and_then(|host| host.trust.as_ref());
        Chosen {
            trust: own_trust.unwrap_or(&self.trust),
            is_own_trust: own_trust.is_some(),
            versions: host
                .map(|host| host.versions.as_slice())
                .filter(|versions| !versions.is_empty())
                .unwrap_or(&self.versions),
            certificate: host
                .and_then(|host| host.certificate.as_ref())
                .or(self.certificate.as_ref()),
        }
    }

    /// Speaks TLS on a connection that the gate opened, exactly as [`crate::Client::send`] does.
    /// Use it only for what `send` cannot do: `WebSocket` connections, a person's own browsing,
    /// and asking which HTTP version a server speaks.
    ///
    /// The certificate is checked for the host that the gate approved for this connection, and
    /// only this name can be sent. Accepted certificates, versions and the client certificate come
    /// from these settings. `protocols` are offered in this order. If the server chooses none,
    /// [`TlsDetails::protocol`] is `None`. The limit is for the handshake alone.
    ///
    /// SECURITY: nobody looks at what the caller writes afterwards. The gate sees only encrypted
    /// bytes, so every host and path in them is the responsibility of the caller, who has to
    /// announce each request with [`Requests::begin`] and to keep its permit. For an HTTP message,
    /// use `send` instead: it reads the message as a server would. Never hand the stream to a
    /// tool, pack or model.
    ///
    /// # Errors
    ///
    /// Nothing but the handshake was sent. If the gate closed the connection, because of the stop
    /// switch or a narrower scope, this looks like a server that ended it. Ask the gate.
    pub async fn handshake(
        &self,
        stream: GateStream,
        sends_name: bool,
        protocols: &[&[u8]],
        limit: Duration,
        cancel: &CancellationToken,
    ) -> Result<Secured, Box<HandshakeFailed>> {
        let target = stream.target().clone();
        let requests = stream.requests();
        let attempt = tokio::select! {
            biased;
            () = cancel.cancelled() => Attempt {
                result: Err(ClientError::Cancelled),
                certificate: None,
            },
            attempt = self.secure(stream, &target, &target.host, sends_name, protocols, limit) => attempt,
        };
        let certificate = attempt.certificate;
        match attempt.result {
            Ok((stream, tls)) => Ok(Secured {
                stream,
                requests,
                tls,
                certificate,
            }),
            Err(error) => Err(Box::new(HandshakeFailed { error, certificate })),
        }
    }

    /// The only place where this crate starts TLS. The connection goes to `target`, and the
    /// certificate has to be for `host`.
    pub(crate) async fn secure<S: AsyncRead + AsyncWrite + Unpin>(
        &self,
        stream: S,
        target: &Target,
        host: &Host,
        sends_name: bool,
        protocols: &[&[u8]],
        limit: Duration,
    ) -> Attempt<S> {
        let handshake = match self.prepare(target, host, sends_name, protocols) {
            Ok(handshake) => handshake,
            Err(error) => {
                return Attempt {
                    result: Err(error.into()),
                    certificate: None,
                };
            }
        };
        let connector = TlsConnector::from(Arc::clone(&handshake.config));
        let connecting = connector.connect(handshake.name.clone(), stream);
        let result = match timeout_at(later(Instant::now(), limit), connecting).await {
            Ok(Ok(secured)) => {
                let details = TlsDetails {
                    client_certificate: handshake.identified.get(),
                    ..TlsDetails::of(&secured, sends_name && host.name().is_some())
                };
                Ok((secured, details))
            }
            Ok(Err(error)) => Err(handshake.problem(&error).into()),
            Err(_) => Err(ClientError::TimedOut(Step::Handshake)),
        };
        Attempt {
            result,
            certificate: handshake.report(),
        }
    }

    /// Prepares one handshake.
    ///
    /// Sessions are never resumed: a ticket would link two identities, and a resumed session skips
    /// the certificate.
    fn prepare(
        &self,
        target: &Target,
        host: &Host,
        sends_name: bool,
        protocols: &[&[u8]],
    ) -> Result<Handshake, TlsError> {
        let chosen = self.choose(target, host);
        let name = match (host.name(), host.ip()) {
            (_, Some(address)) => ServerName::IpAddress(address.into()),
            (name, None) => ServerName::try_from(name.unwrap_or_default().to_owned())
                .map_err(|_| TlsError::ServerName)?,
        };
        let provider = Arc::new(default_provider());
        let seen = Arc::new(Mutex::new(None));
        let verifier = Recorder {
            provider: Arc::clone(&provider),
            trust: Arc::clone(&chosen.trust.0),
            is_own_trust: chosen.is_own_trust,
            accepts_problems: self.accepted.contains(&host.to_string()),
            seen: Arc::clone(&seen),
        };
        let versions: Vec<&'static SupportedProtocolVersion> =
            [(TlsVersion::Tls13, &TLS13), (TlsVersion::Tls12, &TLS12)]
                .into_iter()
                .filter(|(version, _)| {
                    chosen.versions.is_empty() || chosen.versions.contains(version)
                })
                .map(|(_, version)| version)
                .collect();
        let identified = Arc::new(Identified::default());
        let mut config = ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&versions)
            .map_err(|_| TlsError::Handshake(HandshakeProblem::NothingInCommon))?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(verifier))
            .with_client_cert_resolver(Arc::new(Presenter {
                own: chosen.certificate.map(|own| Arc::clone(&own.0)),
                identified: Arc::clone(&identified),
            }));
        config.resumption = Resumption::disabled();
        config.enable_sni = sends_name;
        config.alpn_protocols = protocols.iter().map(|name| name.to_vec()).collect();
        Ok(Handshake {
            config: Arc::new(config),
            name,
            seen,
            identified,
        })
    }
}

/// The settings for one connection.
struct Chosen<'a> {
    trust: &'a Trust,
    is_own_trust: bool,
    versions: &'a [TlsVersion],
    certificate: Option<&'a Arc<ClientCertificate>>,
}

/// Whether the user identified with a certificate in a handshake.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ClientAuthentication {
    /// The server did not ask.
    #[default]
    NotAsked,
    /// The server asked, and there is no certificate that it can use.
    Missing,
    /// The certificate was presented.
    Presented,
}

/// What a handshake found out about the client certificate.
#[derive(Debug, Default)]
struct Identified(Mutex<ClientAuthentication>);

impl Identified {
    fn get(&self) -> ClientAuthentication {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set(&self, value: ClientAuthentication) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = value;
    }
}

/// Presents the certificate if there is one, and remembers that the server asked.
#[derive(Debug)]
struct Presenter {
    own: Option<Arc<CertifiedKey>>,
    identified: Arc<Identified>,
}

impl ResolvesClientCert for Presenter {
    fn resolve(
        &self,
        _authorities: &[&[u8]],
        schemes: &[SignatureScheme],
    ) -> Option<Arc<CertifiedKey>> {
        let usable = self.own.as_ref();
        let usable = usable.filter(|own| own.key.choose_scheme(schemes).is_some());
        self.identified.set(if usable.is_some() {
            ClientAuthentication::Presented
        } else {
            ClientAuthentication::Missing
        });
        usable.cloned()
    }

    fn has_certs(&self) -> bool {
        self.own.is_some()
    }
}

/// A connection of the gate that speaks TLS.
pub struct Secured {
    /// Reads and writes the content.
    pub stream: TlsStream<GateStream>,
    /// Announces requests on this connection.
    pub requests: Requests,
    /// How it was set up.
    pub tls: TlsDetails,
    /// The certificate of the server.
    pub certificate: Option<CertificateReport>,
}

impl fmt::Debug for Secured {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Secured")
            .field("tls", &self.tls)
            .field("certificate", &self.certificate)
            .finish_non_exhaustive()
    }
}

/// A failed handshake.
#[derive(Debug, Error)]
#[error("{error}")]
pub struct HandshakeFailed {
    /// Why it failed.
    #[source]
    pub error: ClientError,
    /// What the server presented, if it came that far.
    pub certificate: Option<CertificateReport>,
}

/// The end of a handshake, with what the server presented until then.
pub(crate) struct Attempt<S> {
    pub(crate) result: Result<(TlsStream<S>, TlsDetails), ClientError>,
    pub(crate) certificate: Option<CertificateReport>,
}

struct Handshake {
    config: Arc<ClientConfig>,
    name: ServerName<'static>,
    seen: Arc<Mutex<Option<CertificateReport>>>,
    identified: Arc<Identified>,
}

impl Handshake {
    /// What the server presented, if it came that far.
    fn report(&self) -> Option<CertificateReport> {
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Turns a failed handshake into a reason without any text from the server.
    fn problem(&self, error: &std::io::Error) -> TlsError {
        let refused = self
            .report()
            .is_some_and(|report| !report.problems.is_empty() && !report.accepted_by_choice);
        if refused {
            return TlsError::Certificate;
        }
        let inner = error
            .get_ref()
            .and_then(|inner| inner.downcast_ref::<rustls::Error>());
        TlsError::Handshake(match inner {
            None => HandshakeProblem::Closed,
            Some(rustls::Error::InvalidCertificate(_)) => HandshakeProblem::Signature,
            Some(rustls::Error::PeerIncompatible(_)) => HandshakeProblem::NothingInCommon,
            Some(rustls::Error::AlertReceived(_))
                if self.identified.get() == ClientAuthentication::Missing =>
            {
                HandshakeProblem::CertificateRequired
            }
            Some(rustls::Error::AlertReceived(alert)) => match alert {
                rustls::AlertDescription::ProtocolVersion
                | rustls::AlertDescription::HandshakeFailure
                | rustls::AlertDescription::InsufficientSecurity => {
                    HandshakeProblem::NothingInCommon
                }
                _ => HandshakeProblem::Refused,
            },
            Some(rustls::Error::InvalidMessage(_)) => HandshakeProblem::NotTls,
            Some(_) => HandshakeProblem::Protocol,
        })
    }
}

/// One reason why a certificate is not valid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CertificateProblem {
    /// Its time has passed.
    Expired,
    /// Its time has not come.
    NotYetValid,
    /// It is for other names.
    WrongName,
    /// No trusted authority signed it. A self-signed certificate is one example.
    UnknownIssuer,
    /// A signature in the chain is wrong.
    BadSignature,
    /// It may not be used for a server.
    WrongPurpose,
    /// It uses an algorithm that this client does not support, such as SHA-1.
    UnsupportedAlgorithm,
    /// It was revoked.
    Revoked,
    /// It cannot be read.
    Unreadable,
    /// It breaks another rule.
    Other,
}

/// The certificate chain of a server, with everything wrong about it.
#[derive(Clone, PartialEq, Eq)]
pub struct CertificateReport {
    /// The chain as sent, in DER form. The server's own certificate comes first.
    pub chain: Vec<Vec<u8>>,
    /// Every problem found. Empty for a valid certificate.
    pub problems: Vec<CertificateProblem>,
    /// Whether the connection went on only because the caller accepts any certificate from this
    /// host. Show this next to the result.
    pub accepted_by_choice: bool,
    /// Whether it was checked with authorities that count for this host only. Show this too.
    pub has_own_authorities: bool,
}

impl CertificateReport {
    /// What the server's own certificate says about itself. `None` if it cannot be read.
    pub fn facts(&self) -> Option<CertificateFacts> {
        CertificateFacts::read(self.chain.first()?)
    }
}

impl fmt::Debug for CertificateReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CertificateReport")
            .field("chain", &self.chain.len())
            .field("problems", &self.problems)
            .field("accepted_by_choice", &self.accepted_by_choice)
            .field("has_own_authorities", &self.has_own_authorities)
            .finish()
    }
}

/// How the TLS connection was set up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TlsDetails {
    /// Version, such as `TLSv1_3`.
    pub version: Option<String>,
    /// Cipher suite, such as `TLS13_AES_128_GCM_SHA256`.
    pub cipher: Option<String>,
    /// Key exchange group, such as `X25519MLKEM768`.
    pub key_exchange: Option<String>,
    /// Protocol the server agreed to, such as `h2`.
    pub protocol: Option<Vec<u8>>,
    /// Whether the handshake carried the server name.
    pub sent_name: bool,
    /// Whether the user identified with a certificate.
    pub client_certificate: ClientAuthentication,
}

impl TlsDetails {
    fn of<S>(stream: &TlsStream<S>, sent_name: bool) -> Self {
        let (_, session) = stream.get_ref();
        Self {
            version: session
                .protocol_version()
                .map(|version| format!("{version:?}")),
            cipher: session
                .negotiated_cipher_suite()
                .map(|suite| format!("{:?}", suite.suite())),
            key_exchange: session
                .negotiated_key_exchange_group()
                .map(|group| format!("{:?}", group.name())),
            protocol: session.alpn_protocol().map(<[u8]>::to_vec),
            sent_name,
            client_certificate: ClientAuthentication::NotAsked,
        }
    }
}

/// Checks a certificate completely, records the result and then decides.
#[derive(Debug)]
struct Recorder {
    provider: Arc<CryptoProvider>,
    trust: Arc<RootCertStore>,
    is_own_trust: bool,
    accepts_problems: bool,
    seen: Arc<Mutex<Option<CertificateReport>>>,
}

impl Recorder {
    fn find_problems(
        &self,
        own: &CertificateDer<'_>,
        others: &[CertificateDer<'_>],
        name: &ServerName<'_>,
        mut now: UnixTime,
    ) -> Vec<CertificateProblem> {
        let Ok(parsed) = ParsedCertificate::try_from(own) else {
            return vec![CertificateProblem::Unreadable];
        };
        let mut problems = Vec::new();
        // The library stops at the first problem. After a wrong time, the rest is checked for a
        // time at which that certificate was valid.
        while problems.len() < MAX_PROBLEMS {
            let algorithms = self.provider.signature_verification_algorithms.all;
            let Err(error) = verify_server_cert_signed_by_trust_anchor(
                &parsed,
                &self.trust,
                others,
                now,
                algorithms,
            ) else {
                break;
            };
            let (problem, valid_at) = classify(&error);
            if problems.contains(&problem) {
                break;
            }
            problems.push(problem);
            match valid_at {
                Some(time) => now = time,
                None => break,
            }
        }
        if verify_server_name(&parsed, name).is_err() {
            problems.push(CertificateProblem::WrongName);
        }
        problems
    }
}

/// Names the problem, and for a wrong time also a time without it.
fn classify(error: &rustls::Error) -> (CertificateProblem, Option<UnixTime>) {
    use CertificateProblem as Problem;
    let rustls::Error::InvalidCertificate(error) = error else {
        return (Problem::Other, None);
    };
    let problem = match error {
        CertificateError::ExpiredContext { not_after, .. } => {
            return (Problem::Expired, Some(*not_after));
        }
        CertificateError::NotValidYetContext { not_before, .. } => {
            return (Problem::NotYetValid, Some(*not_before));
        }
        CertificateError::Expired => Problem::Expired,
        CertificateError::NotValidYet => Problem::NotYetValid,
        CertificateError::UnknownIssuer => Problem::UnknownIssuer,
        CertificateError::BadSignature => Problem::BadSignature,
        CertificateError::InvalidPurpose | CertificateError::InvalidPurposeContext { .. } => {
            Problem::WrongPurpose
        }
        CertificateError::UnsupportedSignatureAlgorithmContext { .. }
        | CertificateError::UnsupportedSignatureAlgorithmForPublicKeyContext { .. } => {
            Problem::UnsupportedAlgorithm
        }
        CertificateError::Revoked => Problem::Revoked,
        CertificateError::BadEncoding => Problem::Unreadable,
        _ => Problem::Other,
    };
    (problem, None)
}

impl ServerCertVerifier for Recorder {
    fn verify_server_cert(
        &self,
        own: &CertificateDer<'_>,
        others: &[CertificateDer<'_>],
        name: &ServerName<'_>,
        _ocsp: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let problems = self.find_problems(own, others, name, now);
        let is_valid = problems.is_empty();
        let report = CertificateReport {
            chain: std::iter::once(own)
                .chain(others)
                .map(|certificate| certificate.to_vec())
                .collect(),
            problems,
            accepted_by_choice: !is_valid && self.accepts_problems,
            has_own_authorities: self.is_own_trust,
        };
        *self.seen.lock().unwrap_or_else(PoisonError::into_inner) = Some(report);
        if is_valid || self.accepts_problems {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(CertificateError::ApplicationVerificationFailure.into())
        }
    }

    // SECURITY: these two are never skipped. They prove that the server holds the key of the
    // certificate that was recorded, also when the certificate itself is accepted by choice.
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let algorithms = &self.provider.signature_verification_algorithms;
        verify_tls12_signature(message, certificate, signature, algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let algorithms = &self.provider.signature_verification_algorithms;
        verify_tls13_signature(message, certificate, signature, algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }

    fn root_hint_subjects(&self) -> Option<&[DistinguishedName]> {
        None
    }
}

#[cfg(test)]
mod tests {
    use aws_lc_rs::digest::{SHA256, digest};
    use rcgen::{CertificateParams, KeyPair};

    use super::without;

    #[test]
    fn an_own_authority_is_left_out() {
        let certificate = |name: &str| {
            let key = KeyPair::generate().unwrap();
            let params = CertificateParams::new(vec![name.to_owned()]).unwrap();
            params.self_signed(&key).unwrap().der().clone()
        };
        let (own, other) = (certificate("own.test"), certificate("other.test"));
        let fingerprint = digest(&SHA256, &own).as_ref().try_into().unwrap();
        let (store, _) = without(vec![own.clone(), other.clone()], &[fingerprint]);
        assert_eq!(store.len(), 1);
        let (store, _) = without(vec![own, other], &[]);
        assert_eq!(store.len(), 2);
    }
}
