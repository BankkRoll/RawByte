//! Good manifests, and all the ways in which one is refused.

use std::{fs, path::Path};

use proptest::prelude::*;
use serde_json::{Value, json};

use super::{FORMAT, MAX_BYTES, Manifest, ManifestError, Permission, Risk, Version};

fn good() -> Value {
    json!({
        "format": 1,
        "id": "rawbyte.web-basics",
        "version": "1.4.0",
        "name": "Web basics",
        "publisher": "Rawbyte",
        "license": "MIT OR Apache-2.0",
        "rawbyte": { "from": "1.0.0", "before": "2.0.0" },
        "permissions": [
            { "kind": "read_project" },
            { "kind": "send", "risk": "low" },
            { "kind": "run_tool", "tool": "nmap" }
        ],
        "checks": [{ "id": "WEB-C01", "kind": "template", "file": "checks/one.yaml" }],
        "tools": ["nmap"],
        "files": [
            { "path": "checks/one.yaml", "size": 12, "blake3": "a".repeat(64) },
            { "path": "LICENSE", "size": 1, "blake3": "0".repeat(64) }
        ]
    })
}

fn read(manifest: &Value) -> Result<Manifest, ManifestError> {
    Manifest::read(manifest.to_string().as_bytes())
}

/// The good manifest with one part replaced.
fn with(place: &str, value: Value) -> Value {
    let mut manifest = good();
    *manifest.pointer_mut(place).unwrap() = value;
    manifest
}

#[test]
fn a_good_manifest_is_read_and_written_unchanged() {
    let manifest = read(&good()).unwrap();
    assert_eq!(serde_json::to_value(&manifest).unwrap(), good());
    assert!(
        manifest
            .permissions
            .contains(&Permission::Send { risk: Risk::Low })
    );
    for (version, fits) in [
        (Version::new(0, 9, 9), false),
        (Version::new(1, 0, 0), true),
        (Version::new(1, 10, 0), true),
        (Version::new(2, 0, 0), false),
    ] {
        assert_eq!(manifest.rawbyte.fits(version), fits, "{version}");
    }

    // A pack that asks for nothing says nothing about it.
    let mut small = good();
    for name in ["permissions", "checks", "tools", "files"] {
        small.as_object_mut().unwrap().remove(name);
    }
    assert_eq!(read(&small).unwrap().permissions, []);
}

#[test]
fn unknown_permissions_and_fields_are_refused() {
    for permission in [
        json!({ "kind": "read_files" }),
        json!({ "kind": "read_project", "also": "everything" }),
        json!({ "kind": "send" }),
        json!({ "kind": "send", "risk": "none" }),
        json!({ "kind": "send", "risk": "low", "outside_scope": true }),
        json!({ "kind": "run_tool", "tool": "nmap", "path": "/bin/sh" }),
        json!({}),
        json!("read_project"),
        json!(null),
    ] {
        let manifest = with("/permissions/0", permission.clone());
        assert!(
            matches!(read(&manifest), Err(ManifestError::Invalid(_))),
            "{permission}"
        );
    }
    for place in ["", "/rawbyte", "/checks/0", "/files/0"] {
        let mut manifest = good();
        let part = manifest.pointer_mut(place).unwrap();
        part["unknown"] = json!(1);
        read(&manifest).unwrap_err();
    }
    read(&with("/checks/0/kind", json!("binary"))).unwrap_err();
    // The first of two would be shown, and the second one used.
    let twice = good()
        .to_string()
        .replacen('{', "{\"publisher\":\"Someone\",", 1);
    let error = Manifest::read(twice.as_bytes()).unwrap_err().to_string();
    assert!(error.contains("duplicate field"), "{error}");
}

#[test]
fn a_newer_format_is_named() {
    let mut manifest = with("/format", json!(FORMAT + 1));
    manifest["something_new"] = json!(true);
    assert!(matches!(
        read(&manifest),
        Err(ManifestError::OtherFormat(2))
    ));
    let large = vec![b' '; MAX_BYTES + 1];
    assert!(matches!(
        Manifest::read(&large),
        Err(ManifestError::TooLarge)
    ));
}

#[test]
fn parts_that_contradict_each_other_are_refused() {
    let file = |path: &str| json!({ "path": path, "size": 1, "blake3": "b".repeat(64) });
    let one = "checks/one.yaml";
    for (place, value) in [
        ("/rawbyte/before", json!("1.0.0")),
        ("/files", json!([file(one), file("Checks/ONE.yaml")])),
        ("/files", json!([file(one), file("checks")])),
        ("/files", json!([file(one), file("rawbyte-pack.json")])),
        ("/files", json!([file("LICENSE")])),
        ("/tools", json!([])),
        ("/tools", json!(["nmap", "NMAP"])),
        (
            "/permissions",
            json!([{ "kind": "send", "risk": "low" }, { "kind": "send", "risk": "high" }]),
        ),
    ] {
        let manifest = with(place, value);
        assert!(
            matches!(read(&manifest), Err(ManifestError::Contradiction(_))),
            "{manifest}"
        );
    }
}

#[test]
fn texts_have_one_form() {
    let refused = |place: &str, texts: &[&str]| {
        for text in texts {
            assert!(
                read(&with(place, json!(text))).is_err(),
                "{place}: {text:?}"
            );
        }
    };
    refused(
        "/id",
        &[
            "", "web", "a.b.c", "A.b", "a.b ", "a..b", "-a.b", "a--b.c", "ä.b", ".b",
        ],
    );
    refused(
        "/version",
        &[
            "1",
            "1.2",
            "1.2.3.4",
            "01.2.3",
            "1.2.x",
            "1.2.3-beta",
            "+1.2.3",
            "1.2.99999999999",
        ],
    );
    refused(
        "/name",
        &[
            "",
            " a",
            "a\n",
            "a\u{202E}b",
            "a\u{200B}b",
            "a\u{7}",
            &"a".repeat(201),
        ],
    );
    refused(
        "/files/1/path",
        &[
            "",
            "/a",
            "../a",
            "a/../b",
            "a//b",
            "a/",
            ".",
            ".hidden",
            "a.",
            "a b",
            "a\\b",
            "C:a",
            "a:stream",
            "nul",
            "a/CON.txt",
            "com1",
            "LPT9.x",
            "é",
            "a\u{0}",
        ],
    );
    refused(
        "/files/1/blake3",
        &["", "a", &"A".repeat(64), &"g".repeat(64)],
    );
    refused("/tools/0", &["", "../nmap", "a b", "/bin/sh", "a\\b"]);
}

/// Authors use the schema in their editor, so it must say what this crate accepts.
#[test]
fn the_published_schema_is_current() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/sdk/pack.schema.json");
    let mut schema = schemars::schema_for!(Manifest).to_value();
    schema["$comment"] = json!("SPDX-License-Identifier: Apache-2.0");
    schema["properties"]["format"] = json!({
        "const": FORMAT,
        "description": schema["properties"]["format"]["description"],
    });
    if std::env::var_os("RAWBYTE_WRITE_TYPES").is_some() {
        fs::write(&path, format!("{schema:#}\n")).unwrap();
    }
    let published: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert!(
        published == schema,
        "pack.schema.json is stale. Run the tests with RAWBYTE_WRITE_TYPES=1 to write it again."
    );
}

proptest! {
    #[test]
    fn no_manifest_makes_the_reader_panic(bytes in proptest::collection::vec(any::<u8>(), 0..300)) {
        let _ = Manifest::read(&bytes);
    }

    #[test]
    fn every_accepted_path_stays_inside(path in "[a-zA-Z./\\\\:_-]{1,12}") {
        if read(&with("/files/1/path", json!(path))).is_ok() {
            let is_plain = Path::new(&path)
                .components()
                .all(|part| matches!(part, std::path::Component::Normal(_)));
            prop_assert!(is_plain);
        }
    }
}
