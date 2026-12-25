use std::{fs, sync::Arc};

use data_encoding::{BASE64, HEXLOWER};
use rawbyte_core::CommandError;

use super::{Install, Quiet, name};
use crate::{Authority, OpenError};

/// The private number of a P-256 key in PKCS#8 form: 32 bytes after `04 20`.
fn private_number(pkcs8: &[u8]) -> Vec<u8> {
    let start = pkcs8
        .windows(2)
        .position(|window| window == [0x04, 0x20])
        .unwrap();
    pkcs8[start + 2..start + 34].to_vec()
}

fn assert_absent(number: &[u8], output: &[u8], what: &str) {
    // Half of the number is enough to find it at any position, also inside Base64.
    let part = &number[8..24];
    let mut forms = vec![
        part.to_vec(),
        HEXLOWER.encode(part).into_bytes(),
        format!("{part:?}")
            .trim_matches(['[', ']'])
            .as_bytes()
            .to_vec(),
        format!("{part:x?}")
            .trim_matches(['[', ']'])
            .as_bytes()
            .to_vec(),
    ];
    for skip in 0..3 {
        let encoded = BASE64.encode(&part[skip..skip + 12]);
        forms.push(encoded.into_bytes());
    }
    let lower = output.to_ascii_lowercase();
    for form in forms {
        let is_found = |text: &[u8]| text.windows(form.len()).any(|window| window == form);
        assert!(!is_found(output) && !is_found(&lower), "{what} has the key");
    }
}

#[test]
fn the_search_finds_every_form() {
    let number: Vec<u8> = (100..132).collect();
    for output in [
        number.clone(),
        HEXLOWER.encode(&number).into_bytes(),
        HEXLOWER.encode(&number).to_uppercase().into_bytes(),
        format!("{number:?}").into_bytes(),
        BASE64.encode(&number).into_bytes(),
        BASE64
            .encode(&[b"x", number.as_slice()].concat())
            .into_bytes(),
        BASE64
            .encode(&[b"xy", number.as_slice()].concat())
            .into_bytes(),
    ] {
        let found = std::panic::catch_unwind(|| assert_absent(&number, &output, "sample"));
        assert!(found.is_err(), "missed {output:?}");
    }
}

#[test]
fn the_private_key_is_in_no_output() {
    let install = Install::new();
    let authority = Arc::new(install.open().unwrap());
    let number = private_number(&install.keys.value());
    let leaf = authority.issue(&name("example.com")).unwrap();
    let config = authority.server_config(name("example.com"), &[]).unwrap();

    let mut outputs = vec![
        ("DER", authority.certificate_der().to_vec()),
        ("PEM", authority.certificate_pem().into_bytes()),
        (
            "debug",
            format!("{authority:?} {authority:#?}").into_bytes(),
        ),
        ("leaf", leaf.cert[0].to_vec()),
        ("leaf debug", format!("{leaf:?}").into_bytes()),
        ("settings debug", format!("{config:?}").into_bytes()),
        ("name", authority.name().as_bytes().to_vec()),
        (
            "fingerprint",
            format!("{0} {0:?}", authority.fingerprint()).into_bytes(),
        ),
    ];
    for entry in fs::read_dir(install.path()).unwrap() {
        outputs.push(("a file", fs::read(entry.unwrap().path()).unwrap()));
    }
    assert_eq!(
        outputs.len(),
        10,
        "the folder holds a certificate and a lock"
    );
    for (what, output) in outputs {
        assert_absent(&number, &output, what);
    }
}

#[test]
fn errors_about_a_damaged_key_do_not_show_it() {
    let install = Install::new();
    install.open().unwrap();
    let mut value = install.keys.value();
    let number = private_number(&value);
    value.truncate(value.len() - 1);
    install.keys.put(&value);
    let error = install.open().unwrap_err();
    assert!(matches!(error, OpenError::KeyDamaged));
    let text = format!("{error} {error:?} {:?}", CommandError::from(&error));
    assert_absent(&number, text.as_bytes(), "the error");
}

#[test]
fn a_replaced_key_is_gone() {
    let install = Install::new();
    install.open().unwrap();
    let old = private_number(&install.keys.value());
    let replaced = Authority::replace(install.path(), &install.keys, &Quiet).unwrap();
    assert_ne!(private_number(&install.keys.value()), old);
    assert_absent(&old, format!("{replaced:?}").as_bytes(), "the result");
}
