use std::{net::IpAddr, time::Duration};

use rawbyte_core::Timestamp;
use x509_parser::prelude::{FromDer as _, GeneralName, X509Certificate};

use super::{Install, Quiet, authority, in_days, name};
use crate::{IssueError, OpenError, certificate::AuthorityCertificate, key::PrivateKey};

const DAY: i64 = 24 * 60 * 60;

fn days(certificate: &X509Certificate<'_>) -> i64 {
    let validity = certificate.validity();
    (validity.not_after.timestamp() - validity.not_before.timestamp()) / DAY
}

#[test]
fn the_authority_is_limited_to_what_it_needs() {
    let authority = authority();
    let (_, certificate) = X509Certificate::from_der(authority.certificate_der()).unwrap();
    let basic = certificate.basic_constraints().unwrap().unwrap();
    assert!(basic.critical && basic.value.ca);
    assert_eq!(basic.value.path_len_constraint, Some(0));

    let usage = certificate.key_usage().unwrap().unwrap();
    assert!(usage.critical);
    assert_eq!(usage.value.flags, 1 << 5, "only signing certificates");

    let extended = certificate.extended_key_usage().unwrap().unwrap().value;
    assert!(extended.server_auth && extended.other.is_empty());
    assert!(!extended.any && !extended.client_auth && !extended.code_signing);
    assert!(!extended.email_protection && !extended.time_stamping && !extended.ocsp_signing);

    assert_eq!(days(&certificate), 731);
    assert_eq!(certificate.raw_serial().len(), 16);
    assert!(authority.name().starts_with("Rawbyte Local Authority "));
    assert_eq!(certificate.subject(), certificate.issuer());
}

#[test]
fn no_changed_bit_is_accepted() {
    let install = Install::new();
    let good = install.open().unwrap().certificate_der().to_vec();
    let key = PrivateKey::load(&install.keys, &Quiet).unwrap().unwrap();
    assert!(AuthorityCertificate::read(good.clone(), &key).is_ok());
    for bit in 0..good.len() * 8 {
        let mut changed = good.clone();
        changed[bit / 8] ^= 1 << (bit % 8);
        assert!(
            AuthorityCertificate::read(changed, &key).is_err(),
            "bit {bit} of {}",
            good.len() * 8
        );
    }
}

#[test]
fn a_certificate_that_is_no_authority_is_refused() {
    let install = Install::new();
    install.open().unwrap();
    let key = PrivateKey::load(&install.keys, &Quiet).unwrap().unwrap();
    let ordinary = rcgen::CertificateParams::new(vec!["example.com".to_owned()])
        .unwrap()
        .self_signed(&key)
        .unwrap();
    let error = AuthorityCertificate::read(ordinary.der().to_vec(), &key).err();
    assert!(matches!(error, Some(OpenError::CertificateDamaged)));
}

#[test]
fn a_leaf_names_exactly_what_was_asked_for() {
    let authority = authority();
    let mut serials = Vec::new();
    for text in [
        "example.com",
        "xn--bcher-kva.example",
        "192.0.2.1",
        "2001:db8::1",
    ] {
        let issued = authority.issue(&name(text)).unwrap();
        let (_, leaf) = X509Certificate::from_der(&issued.cert[0]).unwrap();
        let names = leaf.subject_alternative_name().unwrap().unwrap();
        let expected = match text.parse::<IpAddr>() {
            Ok(IpAddr::V4(address)) => address.octets().to_vec(),
            Ok(IpAddr::V6(address)) => address.octets().to_vec(),
            Err(_) => text.as_bytes().to_vec(),
        };
        let [only] = names.value.general_names.as_slice() else {
            panic!("more than one name");
        };
        match only {
            GeneralName::DNSName(host) => assert_eq!(host.as_bytes(), expected),
            GeneralName::IPAddress(address) => assert_eq!(*address, expected),
            other => panic!("{other:?}"),
        }
        assert!(!leaf.subject().to_string().contains(text));
        serials.push(leaf.raw_serial().to_vec());

        assert!(!leaf.is_ca());
        assert_eq!(leaf.key_usage().unwrap().unwrap().value.flags, 1);
        let extended = leaf.extended_key_usage().unwrap().unwrap().value;
        assert!(extended.server_auth && !extended.client_auth && !extended.any);
        assert_eq!(days(&leaf), 8);
    }
    serials.sort();
    serials.dedup();
    assert_eq!(serials.len(), 4, "a serial number was used twice");
}

#[test]
fn a_leaf_allows_for_a_clock_that_is_a_day_wrong() {
    let authority = authority();
    let now = Timestamp::now();
    let leaf = authority.issue_at(&name("example.com"), now).unwrap();
    let (_, certificate) = X509Certificate::from_der(&leaf.certified.cert[0]).unwrap();
    let last_use = leaf.usable.until.as_millis() / 1000;
    let validity = certificate.validity();
    assert!(validity.not_before.timestamp() <= now.as_millis() / 1000 - DAY);
    assert!(validity.not_after.timestamp() >= last_use + DAY - 1);
}

#[test]
fn a_leaf_never_outlives_the_authority() {
    let install = Install::new();
    let authority = install.open_at(in_days(-727)).unwrap();
    let leaf = authority
        .issue_at(&name("example.com"), Timestamp::now())
        .unwrap();
    let (_, certificate) = X509Certificate::from_der(&leaf.certified.cert[0]).unwrap();
    assert_eq!(
        certificate.validity().not_after.timestamp(),
        authority.valid_until().as_millis() / 1000
    );
    assert_eq!(leaf.usable.until, authority.valid_until());
}

#[test]
fn nothing_is_issued_outside_the_lifetime_of_the_authority() {
    let authority = authority();
    let end = authority.valid_until();
    for now in [
        in_days(-2),
        end,
        end.saturating_add(Duration::from_secs(1)),
        Timestamp::from_millis(i64::MIN),
        Timestamp::from_millis(i64::MAX),
    ] {
        let result = authority.issue_at(&name("example.com"), now);
        assert_eq!(result.err(), Some(IssueError::OutsideValidity));
    }
}

#[test]
fn the_exported_forms_are_the_same_certificate() {
    use rustls::pki_types::{CertificateDer, pem::PemObject as _};
    let authority = authority();
    let pem = authority.certificate_pem();
    assert!(pem.lines().all(|line| line.len() <= 64));
    assert_eq!(
        &CertificateDer::from_pem_slice(pem.as_bytes()).unwrap(),
        authority.certificate_der()
    );
    let text = authority.fingerprint().to_string();
    assert_eq!(text.len(), 95);
    assert!(text.starts_with(&format!("{:02X}:", authority.fingerprint().as_bytes()[0])));
}
