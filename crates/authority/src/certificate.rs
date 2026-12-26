//! The contents of the certificates.
//!
//! The limits come from the rules of the clients, for authorities that a user adds:
//!
//! - Apple: at most 825 days, `serverAuth` as extended key usage, and the name as subject
//!   alternative name (<https://support.apple.com/en-us/103769>). The newer limit of 398 days is
//!   only for authorities that come with the system (<https://support.apple.com/en-us/102028>).
//! - Chromium checks its lifetime limits only for authorities that it ships.
//! - Firefox and Java have no limit for the lifetime.

use std::{fmt, sync::Arc, time::Duration};

use aws_lc_rs::{
    digest::{SHA256, digest},
    rand,
    signature::{ECDSA_P256_SHA256_ASN1, UnparsedPublicKey},
};
use rawbyte_core::Timestamp;
use rcgen::{
    BasicConstraints, CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa,
    Issuer, KeyUsagePurpose, SanType, SerialNumber,
};
use rustls::{pki_types::CertificateDer, sign::CertifiedKey};
use time::OffsetDateTime;
use x509_parser::prelude::{FromDer as _, X509Certificate};

use crate::{IssueError, LeafName, OpenError, key::PrivateKey};

const DAY: Duration = Duration::from_hours(24);
/// How long an authority lasts. A stolen key is useless afterwards, and the user has to trust a
/// new one only every second year.
const AUTHORITY_LIFETIME: Duration = Duration::from_hours(24 * 730);
/// How long a leaf lasts from now on.
const LEAF_LIFETIME: Duration = Duration::from_hours(24 * 7);
/// How far the clock of a client may be behind, or ahead, of this computer.
const CLOCK_SKEW: Duration = DAY;

const ORGANIZATION: &str = "Rawbyte";
const PURPOSE: &str = "Security testing on one computer. Never share.";
const LEAF_SUBJECT: &str = "Intercepted by Rawbyte";

/// SHA-256 of a certificate in DER form, shown in the way that browsers and systems show it.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Fingerprint([u8; 32]);

impl Fingerprint {
    pub(crate) fn of(certificate: &[u8]) -> Self {
        let mut bytes = [0; 32];
        bytes.copy_from_slice(digest(&SHA256, certificate).as_ref());
        Self(bytes)
    }

    /// The hash itself.
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Display for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (position, byte) in self.0.iter().enumerate() {
            let separator = if position == 0 { "" } else { ":" };
            write!(f, "{separator}{byte:02X}")?;
        }
        Ok(())
    }
}

impl fmt::Debug for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// From the first to the last moment in which a certificate is valid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Validity {
    pub(crate) from: Timestamp,
    pub(crate) until: Timestamp,
}

impl Validity {
    fn around(now: Timestamp, lifetime: Duration) -> Self {
        Self {
            from: earlier(now, CLOCK_SKEW),
            until: now.saturating_add(lifetime),
        }
    }

    pub(crate) fn contains(self, now: Timestamp) -> bool {
        self.from <= now && now < self.until
    }

    fn apply(self, params: &mut CertificateParams) -> Option<()> {
        params.not_before = date(self.from)?;
        params.not_after = date(self.until)?;
        Some(())
    }
}

fn earlier(time: Timestamp, by: Duration) -> Timestamp {
    let by = i64::try_from(by.as_millis()).unwrap_or(i64::MAX);
    Timestamp::from_millis(time.as_millis().saturating_sub(by))
}

fn date(time: Timestamp) -> Option<OffsetDateTime> {
    OffsetDateTime::from_unix_timestamp(time.as_millis().div_euclid(1000)).ok()
}

/// Random, positive and never shorter than 16 bytes. A repeated serial number under one issuer
/// makes Firefox refuse the certificate.
fn serial() -> Option<SerialNumber> {
    let mut bytes = [0; 16];
    rand::fill(&mut bytes).ok()?;
    if let Some(first) = bytes.first_mut() {
        *first = (*first & 0x7F) | 0x40;
    }
    Some(SerialNumber::from_slice(&bytes))
}

/// `ecdsa-with-SHA256` as an algorithm identifier in DER.
const ECDSA_SHA256: [u8; 12] = [
    0x30, 0x0A, 0x06, 0x08, 0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x04, 0x03, 0x02,
];

/// Writes a certificate from its signed part and its signature.
fn frame(signed: &[u8], signature: &[u8]) -> Option<Vec<u8>> {
    // The zero says that the bit string uses all bits of its last byte.
    let signature = element(0x03, &[&[0], signature].concat())?;
    element(0x30, &[signed, &ECDSA_SHA256, &signature].concat())
}

/// Writes one DER element of up to 64 KiB.
fn element(tag: u8, content: &[u8]) -> Option<Vec<u8>> {
    let [high, low] = u16::try_from(content.len()).ok()?.to_be_bytes();
    let header: &[u8] = match (high, low) {
        (0, 0..=0x7F) => &[tag, low],
        (0, _) => &[tag, 0x81, low],
        _ => &[tag, 0x82, high, low],
    };
    Some([header, content].concat())
}

/// The public half of the authority, checked against its key.
pub(crate) struct AuthorityCertificate {
    pub(crate) der: CertificateDer<'static>,
    pub(crate) name: String,
    pub(crate) fingerprint: Fingerprint,
    pub(crate) validity: Validity,
}

impl AuthorityCertificate {
    /// Creates the certificate of a new authority.
    ///
    /// SECURITY: these limits make a stolen key less useful. It cannot sign another authority
    /// (path length zero), and clients that check the authority's own limits accept it only for
    /// TLS servers, not for programs or mail. Names cannot be limited, because the hosts that the
    /// user will test are not known yet.
    pub(crate) fn create(key: &PrivateKey, now: Timestamp) -> Result<Vec<u8>, OpenError> {
        // Several installs can be trusted on one computer. Clients look authorities up by name, so
        // each needs its own, and the user can see which one to remove.
        let mut id = [0; 4];
        rand::fill(&mut id).map_err(|_| OpenError::Cryptography)?;
        let id = data_encoding::HEXUPPER.encode(&id);

        let mut subject = DistinguishedName::new();
        subject.push(DnType::OrganizationName, ORGANIZATION);
        subject.push(DnType::OrganizationalUnitName, PURPOSE);
        subject.push(DnType::CommonName, format!("Rawbyte Local Authority {id}"));

        let mut params = CertificateParams::default();
        params.distinguished_name = subject;
        params.serial_number = Some(serial().ok_or(OpenError::Cryptography)?);
        params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
        params.key_usages = vec![KeyUsagePurpose::KeyCertSign];
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        Validity::around(now, AUTHORITY_LIFETIME)
            .apply(&mut params)
            .ok_or(OpenError::Cryptography)?;
        params
            .self_signed(key)
            .map(|certificate| certificate.der().to_vec())
            .map_err(|_| OpenError::Cryptography)
    }

    /// Reads a stored certificate and proves that `key` signed it and that nothing was changed.
    pub(crate) fn read(der: Vec<u8>, key: &PrivateKey) -> Result<Self, OpenError> {
        let damaged = OpenError::CertificateDamaged;
        let Ok((_, parsed)) = X509Certificate::from_der(&der) else {
            return Err(damaged);
        };
        if parsed.public_key().subject_public_key.data.as_ref() != key.public() {
            return Err(OpenError::Mismatch);
        }
        // The frame around the signed part is not protected by the signature, and the parser is
        // lenient about it. There is only one correct way to write it.
        let is_exact = frame(
            parsed.tbs_certificate.as_ref(),
            parsed.signature_value.data.as_ref(),
        )
        .is_some_and(|expected| expected == der);
        let is_signed = UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, key.public())
            .verify(
                parsed.tbs_certificate.as_ref(),
                parsed.signature_value.data.as_ref(),
            )
            .is_ok();
        let name = parsed
            .subject()
            .iter_common_name()
            .next()
            .and_then(|name| name.as_str().ok())
            .map(ToOwned::to_owned);
        let (true, true, true, Some(name)) = (is_exact, is_signed, parsed.is_ca(), name) else {
            return Err(damaged);
        };
        let millis = |seconds: i64| Timestamp::from_millis(seconds.saturating_mul(1000));
        let validity = Validity {
            from: millis(parsed.validity().not_before.timestamp()),
            until: millis(parsed.validity().not_after.timestamp()),
        };
        Ok(Self {
            name,
            fingerprint: Fingerprint::of(&der),
            validity,
            der: der.into(),
        })
    }

    pub(crate) fn pem(&self) -> String {
        let encoded = data_encoding::BASE64.encode(&self.der);
        let mut pem = String::from("-----BEGIN CERTIFICATE-----\n");
        let mut rest = encoded.as_str();
        while !rest.is_empty() {
            let (line, next) = rest.split_at_checked(64).unwrap_or((rest, ""));
            pem.push_str(line);
            pem.push('\n');
            rest = next;
        }
        pem.push_str("-----END CERTIFICATE-----\n");
        pem
    }
}

/// A certificate for one name, with its private key.
pub(crate) struct Leaf {
    pub(crate) certified: Arc<CertifiedKey>,
    /// When it may be handed out. It ends before the certificate does.
    pub(crate) usable: Validity,
}

impl Leaf {
    /// Creates a key and a certificate for one name. Takes well under a millisecond.
    pub(crate) fn issue(
        name: &LeafName,
        issuer: &Issuer<'_, PrivateKey>,
        authority: Validity,
        now: Timestamp,
    ) -> Result<Self, IssueError> {
        if !authority.contains(now) {
            return Err(IssueError::OutsideValidity);
        }
        let wanted = Validity::around(now, LEAF_LIFETIME);
        let validity = Validity {
            from: wanted.from.max(authority.from),
            until: wanted.until.min(authority.until),
        };
        // The last days of the authority are used completely. Otherwise every connection would
        // need a new leaf then.
        let usable_until = if validity.until == authority.until {
            validity.until
        } else {
            earlier(validity.until, CLOCK_SKEW)
        };

        let mut params = CertificateParams::default();
        // The subject holds no name from the client. Clients read only the alternative name.
        let mut subject = DistinguishedName::new();
        subject.push(DnType::CommonName, LEAF_SUBJECT);
        params.distinguished_name = subject;
        params.subject_alt_names = vec![match name.address() {
            Some(address) => SanType::IpAddress(address),
            None => SanType::DnsName(
                name.host()
                    .unwrap_or_default()
                    .try_into()
                    .map_err(|_| IssueError::Cryptography)?,
            ),
        }];
        params.serial_number = Some(serial().ok_or(IssueError::Cryptography)?);
        params.is_ca = IsCa::ExplicitNoCa;
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        params.use_authority_key_identifier_extension = true;
        validity
            .apply(&mut params)
            .ok_or(IssueError::Cryptography)?;

        let key = PrivateKey::generate().ok_or(IssueError::Cryptography)?;
        let certificate = params
            .signed_by(&key, issuer)
            .map_err(|_| IssueError::Cryptography)?;
        Ok(Self {
            certified: Arc::new(CertifiedKey::new(
                vec![certificate.der().clone()],
                key.for_handshakes().ok_or(IssueError::Cryptography)?,
            )),
            usable: Validity {
                from: validity.from,
                until: usable_until,
            },
        })
    }
}
