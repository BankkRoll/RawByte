//! `rawbyte.json`: what a project is, which format it uses and what it is called.

use rawbyte_core::{Timestamp, id::ProjectId};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{
    disk::{Disk, read_small, replace},
    error::{Result, StoreError},
    place::{Layout, check_name},
    schema::FORMAT_VERSION,
};

const KIND: &str = "rawbyte-project";

/// Largest manifest that is read. A real one is a few hundred bytes.
const MAX_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Manifest {
    kind: String,
    pub(crate) format: u32,
    pub(crate) id: ProjectId,
    pub(crate) name: String,
    pub(crate) created: Timestamp,
    pub(crate) changed: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) archived: Option<Timestamp>,
    /// Name of the database copy to put back when a migration did not finish.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) migrating: Option<String>,
    /// Fields written by another version. They are kept as they are.
    #[serde(flatten)]
    other: Map<String, Value>,
}

impl Manifest {
    pub(crate) fn new(name: &str) -> Result<Self> {
        check_name(name)?;
        let now = Timestamp::now();
        Ok(Self {
            kind: KIND.to_owned(),
            format: FORMAT_VERSION,
            id: ProjectId::new(),
            name: name.to_owned(),
            created: now,
            changed: now,
            archived: None,
            migrating: None,
            other: Map::new(),
        })
    }

    /// Reads and checks a manifest without changing anything.
    pub(crate) fn read(layout: &Layout, disk: &dyn Disk) -> Result<Self> {
        Self::read_up_to(layout, disk, FORMAT_VERSION)
    }

    /// Reads a manifest whose format is not newer than `supported`.
    pub(crate) fn read_up_to(layout: &Layout, disk: &dyn Disk, supported: u32) -> Result<Self> {
        let path = layout.manifest();
        if !crate::place::expect(disk, &path, |kind| {
            matches!(kind, crate::disk::Kind::File { .. })
        })? {
            return Err(StoreError::NotAProject("`rawbyte.json` is missing"));
        }
        Self::parse(
            &read_small(disk, &path, "the manifest", MAX_BYTES)?,
            supported,
        )
    }

    fn parse(text: &[u8], supported: u32) -> Result<Self> {
        /// The two fields that every format keeps, so that a newer one is recognized even when
        /// everything else about it has changed.
        #[derive(Deserialize)]
        struct Version {
            kind: String,
            format: u32,
        }
        let not_readable = |_| StoreError::NotAProject("`rawbyte.json` cannot be read");
        let version: Version = serde_json::from_slice(text).map_err(not_readable)?;
        if version.kind != KIND {
            return Err(StoreError::NotAProject("`rawbyte.json` has another kind"));
        }
        if version.format > supported {
            return Err(StoreError::NewerFormat {
                found: version.format,
                supported,
            });
        }
        if version.format == 0 {
            return Err(StoreError::NotAProject("format 0 does not exist"));
        }
        let manifest: Self = serde_json::from_slice(text).map_err(not_readable)?;
        check_name(&manifest.name)?;
        Ok(manifest)
    }

    pub(crate) fn write(&self, layout: &Layout, disk: &dyn Disk) -> Result<()> {
        let mut text = serde_json::to_vec_pretty(self)
            .map_err(|error| StoreError::Damaged(format!("cannot write the manifest: {error}")))?;
        text.push(b'\n');
        let temporary = layout.temporary().join("rawbyte.json");
        if disk
            .kind(&temporary)
            .map_err(StoreError::io("inspect", &temporary))?
            .is_some()
        {
            disk.remove_file(&temporary)
                .map_err(StoreError::io("remove", &temporary))?;
        }
        replace(disk, &temporary, &layout.manifest(), &text)
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use serde_json::{Value, json};

    use super::Manifest;
    use crate::error::StoreError;

    fn sample() -> Value {
        json!({
            "kind": "rawbyte-project",
            "format": 1,
            "id": "prj_0197c0de0000700080000000000000ff",
            "name": "Client",
            "created": 1, "changed": 2,
        })
    }

    #[test]
    fn unknown_fields_survive() {
        let mut value = sample();
        value["scope"] = json!({"rules": [1, 2, {"deep": null}]});
        value["zz"] = json!("text");
        let manifest = Manifest::parse(value.to_string().as_bytes(), 1).unwrap();
        assert_eq!(serde_json::to_value(&manifest).unwrap(), value);
    }

    #[test]
    fn a_newer_format_is_named_even_when_its_fields_changed() {
        let text = json!({"kind": "rawbyte-project", "format": 9, "id": 5}).to_string();
        assert!(matches!(
            Manifest::parse(text.as_bytes(), 1),
            Err(StoreError::NewerFormat { found: 9, .. })
        ));
    }

    #[test]
    fn hostile_manifests_are_refused() {
        let with = |key: &str, new: Value| {
            let mut value = sample();
            value[key] = new;
            value.to_string()
        };
        let deep = format!("{}{}", "[".repeat(100_000), "]".repeat(100_000));
        for text in [
            String::new(),
            "null".into(),
            "[]".into(),
            deep,
            with("kind", json!("other")),
            with("format", json!(0)),
            with("format", json!(-1)),
            with("format", json!("1")),
            with("id", json!("../../x")),
            with("id", json!("exc_0197c0de0000700080000000000000ff")),
            with("name", json!("a\u{0}b")),
            with("name", json!("")),
            with("name", json!("x".repeat(5000))),
            sample()
                .to_string()
                .replacen('{', "{\"name\":\"twice\",", 1),
        ] {
            let shown = &text[..text.len().min(60)];
            assert!(Manifest::parse(text.as_bytes(), 1).is_err(), "{shown}");
        }
    }

    proptest! {
        #[test]
        fn parsing_never_panics(text in prop::collection::vec(any::<u8>(), 0..300)) {
            let _ = Manifest::parse(&text, 1);
        }
    }
}
