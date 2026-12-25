//! Names of variables.

use std::{fmt, str::FromStr};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use thiserror::Error;

const LONGEST: usize = 256;

/// A dotted variable name such as `login.response.json.id`.
///
/// Every part has at least one character, and only letters, digits, `_` and `-` are allowed.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Path(String);

/// A variable name is not valid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
#[error("a variable name has parts of letters, digits, `_` and `-`, joined by dots")]
pub struct PathError;

impl Path {
    /// The parts between the dots, from left to right.
    pub fn segments(&self) -> impl Iterator<Item = &str> {
        self.0.split('.')
    }

    /// The whole name.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) const fn is_name_byte(byte: u8) -> bool {
        byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
    }
}

impl FromStr for Path {
    type Err = PathError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let valid = text.len() <= LONGEST
            && text
                .split('.')
                .all(|part| !part.is_empty() && part.bytes().all(Self::is_name_byte));
        if valid {
            Ok(Self(text.to_owned()))
        } else {
            Err(PathError)
        }
    }
}

impl fmt::Display for Path {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for Path {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Path {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(de::Error::custom)
    }
}
