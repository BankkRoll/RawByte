//! A second opinion from OpenSSL, which shares no code with the libraries used here.

use std::{fs, path::Path, process::Command};

use rcgen::{
    BasicConstraints, CertificateParams, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    KeyUsagePurpose, PKCS_ECDSA_P256_SHA256,
};

use super::{Install, authority, name};

fn openssl(folder: &Path, arguments: &[&str]) -> (bool, String) {
    let output = Command::new("openssl")
        .args(arguments)
        .current_dir(folder)
        .output()
        .unwrap();
    let text = [output.stdout, output.stderr].concat();
    (
        output.status.success(),
        String::from_utf8_lossy(&text).into_owned(),
    )
}

#[test]
#[ignore = "needs the openssl program"]
fn openssl_agrees_about_every_certificate() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    let authority = authority();
    fs::write(folder.join("ca.pem"), authority.certificate_pem()).unwrap();

    let (_, text) = openssl(
        folder,
        &[
            "x509",
            "-in",
            "ca.pem",
            "-noout",
            "-text",
            "-fingerprint",
            "-sha256",
        ],
    );
    for expected in [
        "CA:TRUE, pathlen:0",
        "Certificate Sign\n",
        "TLS Web Server Authentication\n",
        authority.name(),
        &authority.fingerprint().to_string(),
    ] {
        assert!(
            text.replace('\r', "").contains(expected),
            "{expected}: {text}"
        );
    }

    for (host, option) in [
        ("example.com", "-verify_hostname"),
        ("192.0.2.1", "-verify_ip"),
        ("2001:db8::1", "-verify_ip"),
    ] {
        let leaf = authority.issue(&name(host)).unwrap();
        fs::write(folder.join("leaf.der"), &leaf.cert[0]).unwrap();
        let verify = |purpose: &str, asked: &str| {
            openssl(
                folder,
                &[
                    "verify",
                    "-x509_strict",
                    "-no-CApath",
                    "-no-CAstore",
                    "-CAfile",
                    "ca.pem",
                    "-purpose",
                    purpose,
                    option,
                    asked,
                    "leaf.der",
                ],
            )
        };
        let (accepted, text) = verify("sslserver", host);
        assert!(accepted, "{host}: {text}");
        let wrong = if option == "-verify_ip" {
            "192.0.2.9"
        } else {
            "example.org"
        };
        assert!(!verify("sslserver", wrong).0, "{host} passed as {wrong}");
    }
}

/// What someone with a stolen key would make: certificates for other uses, and another authority.
#[test]
#[ignore = "needs the openssl program"]
fn a_stolen_key_is_only_good_for_server_certificates() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    let install = Install::new();
    let authority = install.open().unwrap();
    fs::write(folder.join("ca.pem"), authority.certificate_pem()).unwrap();
    let stolen = KeyPair::try_from(install.keys.value()).unwrap();
    let issuer = Issuer::from_ca_cert_der(authority.certificate_der(), stolen).unwrap();

    let new_key = || KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
    let template = |usage: ExtendedKeyUsagePurpose| {
        let mut params = CertificateParams::new(vec!["example.com".to_owned()]).unwrap();
        params.not_before = time::OffsetDateTime::now_utc() - time::Duration::HOUR;
        params.not_after = time::OffsetDateTime::now_utc() + time::Duration::DAY;
        params.use_authority_key_identifier_extension = true;
        params.is_ca = IsCa::ExplicitNoCa;
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.extended_key_usages = vec![usage];
        params
    };
    let verify = |purpose: &str| {
        openssl(
            folder,
            &[
                "verify",
                "-no-CApath",
                "-no-CAstore",
                "-CAfile",
                "ca.pem",
                "-untrusted",
                "middle.pem",
                "-purpose",
                purpose,
                "leaf.pem",
            ],
        )
    };
    let write = |file: &str, text: String| fs::write(folder.join(file), text).unwrap();
    write("middle.pem", authority.certificate_pem());
    for (usage, purpose, is_accepted) in [
        (ExtendedKeyUsagePurpose::ServerAuth, "sslserver", true),
        (ExtendedKeyUsagePurpose::ClientAuth, "sslclient", false),
        (ExtendedKeyUsagePurpose::EmailProtection, "smimesign", false),
    ] {
        let leaf = template(usage).signed_by(&new_key(), &issuer).unwrap();
        write("leaf.pem", leaf.pem());
        let (accepted, text) = verify(purpose);
        assert_eq!(accepted, is_accepted, "{purpose}: {text}");
    }

    let mut middle = template(ExtendedKeyUsagePurpose::ServerAuth);
    middle.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    middle.key_usages = vec![KeyUsagePurpose::KeyCertSign];
    let middle_key = new_key();
    write(
        "middle.pem",
        middle.signed_by(&middle_key, &issuer).unwrap().pem(),
    );
    let middle = Issuer::new(middle, middle_key);
    let leaf = template(ExtendedKeyUsagePurpose::ServerAuth)
        .signed_by(&new_key(), &middle)
        .unwrap();
    write("leaf.pem", leaf.pem());
    let (accepted, text) = verify("sslserver");
    assert!(!accepted && text.contains("path length"), "{text}");
}
