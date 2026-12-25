//! What a server certificate says about itself, for showing it to a person.
//!
//! SECURITY: every text comes from the server, and nothing in here decides whether a certificate
//! is accepted. That happens during the handshake, with another parser.

use std::net::IpAddr;

use rawbyte_core::Timestamp;
use x509_parser::{
    extensions::GeneralName,
    objects::{oid_registry, oid2abbrev},
    prelude::{FromDer as _, X509Certificate},
    time::ASN1Time,
    x509::{AttributeTypeAndValue, X509Name},
};

/// What a certificate says about itself. A value that cannot be read is `None`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CertificateFacts {
    /// Whom it is for, such as `C=US, O=Example`. Often empty, because only `names` counts.
    ///
    /// Characters that separate parts have a backslash in front of them. Control characters and
    /// others that nobody can see are written as in `\u{202e}`.
    pub subject: Option<String>,
    /// Who signed it, in the same form.
    pub issuer: Option<String>,
    /// Names and addresses of the servers it is for, escaped in the same way.
    pub names: Option<Vec<String>>,
    /// First moment at which it is valid.
    pub not_before: Option<Timestamp>,
    /// Last moment at which it is valid.
    pub not_after: Option<Timestamp>,
}

impl CertificateFacts {
    /// Reads a certificate in DER form. `None` if it is not one.
    pub(crate) fn read(der: &[u8]) -> Option<Self> {
        let (_, certificate) = X509Certificate::from_der(der).ok()?;
        Some(Self {
            subject: name(certificate.subject()),
            issuer: name(certificate.issuer()),
            names: names(&certificate),
            not_before: moment(certificate.validity().not_before),
            not_after: moment(certificate.validity().not_after),
        })
    }
}

fn moment(time: ASN1Time) -> Option<Timestamp> {
    time.timestamp()
        .checked_mul(1000)
        .map(Timestamp::from_millis)
}

/// Without escaping, a value that contains `, O=Example` would look like another part.
fn escaped(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '\'' => output.push(character),
            ',' | '+' | '=' | ';' | '<' | '>' => output.extend(['\\', character]),
            _ => output.extend(character.escape_debug()),
        }
    }
    output
}

fn name(name: &X509Name<'_>) -> Option<String> {
    let parts: Option<Vec<String>> = name
        .iter()
        .map(|part| {
            let values: Option<Vec<String>> = part.iter().map(attribute).collect();
            values.map(|values| values.join(" + "))
        })
        .collect();
    parts.map(|parts| parts.join(", "))
}

fn attribute(attribute: &AttributeTypeAndValue<'_>) -> Option<String> {
    let kind = oid2abbrev(attribute.attr_type(), oid_registry())
        .map_or_else(|_| attribute.attr_type().to_id_string(), ToOwned::to_owned);
    Some(format!("{kind}={}", escaped(attribute.as_str().ok()?)))
}

/// Every name that a server is checked against. `None` if one of them cannot be read, because a
/// list with a gap would be wrong.
fn names(certificate: &X509Certificate<'_>) -> Option<Vec<String>> {
    let Some(extension) = certificate.subject_alternative_name().ok()? else {
        return Some(Vec::new());
    };
    let mut names = Vec::new();
    for name in &extension.value.general_names {
        match name {
            GeneralName::DNSName(name) => names.push(escaped(name)),
            GeneralName::IPAddress(bytes) => names.push(address(bytes)?.to_string()),
            GeneralName::Invalid(..) => return None,
            _ => {}
        }
    }
    Some(names)
}

fn address(bytes: &[u8]) -> Option<IpAddr> {
    match bytes.len() {
        4 => <[u8; 4]>::try_from(bytes).ok().map(IpAddr::from),
        16 => <[u8; 16]>::try_from(bytes).ok().map(IpAddr::from),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use rawbyte_core::Timestamp;
    use rcgen::{CertificateParams, DnType, DnValue, KeyPair, date_time_ymd};

    use super::CertificateFacts;

    fn certificate(change: impl FnOnce(&mut CertificateParams)) -> Vec<u8> {
        let key = KeyPair::generate().unwrap();
        let names = vec!["a.test".to_owned(), "127.0.0.1".to_owned()];
        let mut params = CertificateParams::new(names).unwrap();
        change(&mut params);
        params.self_signed(&key).unwrap().der().to_vec()
    }

    #[test]
    fn a_certificate_is_described_in_words() {
        let der = certificate(|params| {
            let name = &mut params.distinguished_name;
            *name = rcgen::DistinguishedName::new();
            name.push(DnType::OrganizationName, "Example, Inc. O=Other");
            name.push(DnType::CommonName, "a\u{202e}\n\u{e9}'");
            params.not_before = date_time_ymd(2026, 1, 2);
            params.not_after = date_time_ymd(2027, 1, 2);
        });
        let facts = CertificateFacts::read(&der).unwrap();
        let expected = r"O=Example\, Inc. O\=Other, CN=a\u{202e}\né'";
        assert_eq!(facts.subject.as_deref(), Some(expected));
        assert_eq!(facts.issuer, facts.subject);
        assert_eq!(facts.names.unwrap(), ["a.test", "127.0.0.1"]);
        let at = |seconds: i64| Some(Timestamp::from_millis(seconds * 1000));
        assert_eq!(facts.not_before, at(1_767_312_000));
        assert_eq!(facts.not_after, at(1_798_848_000));
    }

    #[test]
    fn what_cannot_be_read_stays_unknown() {
        let odd = DnValue::BmpString("wide".try_into().unwrap());
        let der = certificate(|params| {
            params.distinguished_name.push(DnType::CommonName, odd);
            params.subject_alt_names.clear();
        });
        let facts = CertificateFacts::read(&der).unwrap();
        assert_eq!((facts.subject, facts.issuer), (None, None));
        assert_eq!(facts.names, Some(Vec::new()));
        assert!(facts.not_after.is_some());
        assert_eq!(CertificateFacts::read(b"no certificate"), None);
    }

    proptest! {
        #[test]
        fn damage_never_panics(at in 0_usize..400, value: u8, length in 0_usize..500) {
            let mut der = certificate(|_| ());
            if let Some(byte) = der.get_mut(at) {
                *byte = value;
            }
            der.truncate(length);
            let _ = CertificateFacts::read(&der);
        }
    }
}
