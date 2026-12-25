//! A throwaway certificate, created at each start so that no private key is ever stored.

use std::{net::Ipv6Addr, sync::Arc};

use rawbyte_lab_support::LabError;
use rcgen::{CertificateParams, KeyPair, PKCS_ECDSA_P256_SHA256, SanType};
use rustls::{
    ServerConfig,
    crypto::ring,
    pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer},
};
use time::{Duration, OffsetDateTime};
use wtransport::{
    Identity,
    tls::{self, Sha256DigestFmt},
};

/// Browsers accept a WebTransport certificate by its hash only when it is valid for less than two
/// weeks and its key uses the P-256 curve.
const VALID_DAYS: i64 = 12;

pub(crate) struct Certificate {
    pub(crate) pem: String,
    der: CertificateDer<'static>,
    key: Vec<u8>,
}

impl Certificate {
    pub(crate) fn generate() -> Result<Self, LabError> {
        let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).map_err(LabError::setup)?;
        let names = vec!["localhost".to_owned(), "127.0.0.1".to_owned()];
        let mut params = CertificateParams::new(names).map_err(LabError::setup)?;
        params
            .subject_alt_names
            .push(SanType::IpAddress(Ipv6Addr::LOCALHOST.into()));
        let now = OffsetDateTime::now_utc();
        params.not_before = now.checked_sub(Duration::DAY).unwrap_or(now);
        params.not_after = now.checked_add(Duration::days(VALID_DAYS)).unwrap_or(now);
        let certificate = params.self_signed(&key).map_err(LabError::setup)?;
        Ok(Self {
            pem: certificate.pem(),
            der: certificate.der().clone(),
            key: key.serialize_der(),
        })
    }

    pub(crate) fn server_config(&self, protocol: &[u8]) -> Result<Arc<ServerConfig>, LabError> {
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.key.clone()));
        #[expect(
            deprecated,
            reason = "loopback test data needs no post-quantum keys, and ring builds without \
                      extra tools on every system"
        )]
        let provider = Arc::new(ring::default_provider());
        let mut config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(LabError::setup)?
            .with_no_client_auth()
            .with_single_cert(vec![self.der.clone()], key)
            .map_err(LabError::setup)?;
        config.alpn_protocols = vec![protocol.to_vec()];
        Ok(Arc::new(config))
    }

    pub(crate) fn identity(&self) -> Result<Identity, LabError> {
        let certificate = tls::Certificate::from_der(self.der.to_vec()).map_err(LabError::setup)?;
        Ok(Identity::new(
            tls::CertificateChain::single(certificate),
            tls::PrivateKey::from_der_pkcs8(self.key.clone()),
        ))
    }

    /// The hash as pairs of hexadecimal digits with colons.
    pub(crate) fn sha256(&self) -> Result<String, LabError> {
        let certificate = tls::Certificate::from_der(self.der.to_vec()).map_err(LabError::setup)?;
        Ok(certificate.hash().fmt(Sha256DigestFmt::DottedHex))
    }
}
