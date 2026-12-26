//! Texts of a manifest that have a fixed form.
//!
//! Each type can only be made by a check. The patterns in the schema are for editors, and say the
//! same as far as a pattern can.

use std::{borrow::Cow, fmt};

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};

macro_rules! text {
    ($(#[$note:meta])* $name:ident, $check:ident, $pattern:literal, $most:literal, $problem:literal) => {
        $(#[$note])*
        #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);

        impl $name {
            /// The text.
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = &'static str;

            fn try_from(text: String) -> Result<Self, Self::Error> {
                if text.len() <= $most && $check(&text) {
                    Ok(Self(text))
                } else {
                    Err($problem)
                }
            }
        }

        impl From<$name> for String {
            fn from(value: $name) -> Self {
                value.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl JsonSchema for $name {
            fn schema_name() -> Cow<'static, str> {
                stringify!($name).into()
            }

            fn json_schema(_: &mut SchemaGenerator) -> Schema {
                json_schema!({
                    "type": "string",
                    "description": $problem,
                    "pattern": $pattern,
                    "maxLength": $most,
                })
            }
        }
    };
}

text! {
    /// `publisher.pack`.
    PackId, is_id, r"^[a-z0-9]+(-[a-z0-9]+)*\.[a-z0-9]+(-[a-z0-9]+)*$", 100,
    "an ID is `publisher.pack`, with small letters, digits and single hyphens"
}
text! {
    /// A short text for people, in one line.
    Label, is_label, r"^\S(.*\S)?$", 200,
    "a text has 1 to 200 bytes in one line, without control characters or space around it"
}
text! {
    /// Name of a check or of an outside program.
    ToolName, is_name, r"^[A-Za-z0-9]+([._-][A-Za-z0-9]+)*$", 100,
    "a name has letters and digits, with single dots, hyphens or underscores between them"
}
text! {
    /// A path inside the pack.
    FilePath, is_path, r"^[A-Za-z0-9_-][A-Za-z0-9._-]*(/[A-Za-z0-9_-][A-Za-z0-9._-]*)*$", 200,
    "a path stays in the pack and works on every system: letters, digits, `-`, `_` and `.`, \
     with `/` between folders"
}
text! {
    /// A BLAKE3 checksum.
    Checksum, is_checksum, r"^[0-9a-f]{64}$", 64,
    "a checksum has 64 small hexadecimal digits"
}

impl ToolName {
    pub(crate) fn folded(&self) -> String {
        self.0.to_ascii_lowercase()
    }
}

impl FilePath {
    pub(crate) fn folded(&self) -> String {
        self.0.to_ascii_lowercase()
    }
}

/// Parts of letters and digits, with single separators between them.
fn is_parted(text: &str, separators: &[char]) -> bool {
    text.split(separators)
        .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_alphanumeric()))
}

fn is_id(text: &str) -> bool {
    let is_part =
        |part: &str| is_parted(part, &['-']) && !part.bytes().any(|byte| byte.is_ascii_uppercase());
    text.split_once('.')
        .is_some_and(|(publisher, pack)| is_part(publisher) && is_part(pack))
}

/// SECURITY: a person decides by this text. Characters that turn or hide text could make it look
/// like another one.
fn is_label(text: &str) -> bool {
    let is_hidden = |character: char| {
        character.is_control()
            || matches!(character,
                '\u{00AD}' | '\u{061C}' | '\u{180E}' | '\u{200B}'..='\u{200F}'
                | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{3164}'
                | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}' | '\u{FFF0}'..='\u{FFFB}'
                | '\u{E0000}'..='\u{E0FFF}')
    };
    !text.is_empty() && text.trim() == text && !text.chars().any(is_hidden)
}

fn is_name(text: &str) -> bool {
    is_parted(text, &['.', '-', '_'])
}

/// SECURITY: a pack is unpacked by these paths. No part can lead out of its folder, name a device
/// or mean another file on one of the systems.
fn is_path(text: &str) -> bool {
    text.split('/').all(|part| {
        let is_plain = part
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte));
        let stem = part.split('.').next().unwrap_or_default();
        is_plain && !stem.is_empty() && !part.ends_with('.') && !is_device(stem)
    })
}

/// Names that Windows opens as a device in every folder, also with an extension.
fn is_device(stem: &str) -> bool {
    let stem = stem.to_ascii_lowercase();
    if matches!(stem.as_str(), "con" | "prn" | "aux" | "nul") {
        return true;
    }
    stem.strip_prefix("com")
        .or_else(|| stem.strip_prefix("lpt"))
        .is_some_and(|number| number.len() == 1 && number.bytes().all(|byte| byte.is_ascii_digit()))
}

fn is_checksum(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Three numbers, as in `1.4.0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Version {
    major: u32,
    minor: u32,
    patch: u32,
}

impl Version {
    /// Joins the three numbers.
    pub const fn new(major: u32, minor: u32, patch: u32) -> Self {
        Self {
            major,
            minor,
            patch,
        }
    }
}

const VERSION: &str = "a version has three numbers, as in `1.4.0`";

impl TryFrom<String> for Version {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let number = |part: &str| {
            let is_usual = part.bytes().all(|byte| byte.is_ascii_digit())
                && (part == "0" || !part.starts_with('0'));
            part.parse().ok().filter(|_| is_usual).ok_or(VERSION)
        };
        let mut parts = text.split('.');
        let (Some(major), Some(minor), Some(patch), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(VERSION);
        };
        Ok(Self::new(number(major)?, number(minor)?, number(patch)?))
    }
}

impl From<Version> for String {
    fn from(version: Version) -> Self {
        version.to_string()
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

impl JsonSchema for Version {
    fn schema_name() -> Cow<'static, str> {
        "Version".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        const NUMBER: &str = "(0|[1-9][0-9]*)";
        json_schema!({
            "type": "string",
            "description": VERSION,
            "pattern": format!(r"^{NUMBER}\.{NUMBER}\.{NUMBER}$"),
        })
    }
}
