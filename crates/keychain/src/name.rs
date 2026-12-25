//! Names of keychain entries.

use std::{fmt, mem, str::FromStr};

use rawbyte_secrets::{Label, Secret};
use thiserror::Error;
use zeroize::Zeroizing;

use crate::KeychainError;

const MAX_LENGTH: usize = 64;

/// Name of one entry, such as `authority-key`.
///
/// Only lowercase letters, digits, `-` and `_`, starting with a letter, up to 64 characters.
/// Windows ignores case in names, so two names that differ only by case would be one entry there.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntryName(String);

/// The text is not a valid entry name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
#[error("use 1 to 64 lowercase letters, digits, `-` and `_`, starting with a letter")]
pub struct EntryNameError;

impl EntryName {
    /// Checks a name.
    pub fn new(name: &str) -> Result<Self, EntryNameError> {
        let valid = name.len() <= MAX_LENGTH
            && name.starts_with(|first: char| first.is_ascii_lowercase())
            && name.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_'
            });
        valid.then(|| Self(name.to_owned())).ok_or(EntryNameError)
    }

    /// The name as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Wraps a value that was read from this entry, without another copy of it.
    pub(crate) fn secret(&self, mut value: Zeroizing<Vec<u8>>) -> Result<Secret, KeychainError> {
        let label =
            Label::new("keychain", &self.0).map_err(|_| KeychainError::Other { code: None })?;
        Ok(Secret::new(label, mem::take(&mut *value)))
    }
}

impl fmt::Display for EntryName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for EntryName {
    type Err = EntryNameError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::new(text)
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::EntryName;

    #[test]
    fn refuses_names_that_some_system_reads_differently() {
        let long = "a".repeat(65);
        for name in [
            "", "Key", "kEy", "1key", "-key", "a b", "a/b", "a\\b", "a.b", "a\0b", "a*", "ä", &long,
        ] {
            assert!(EntryName::new(name).is_err(), "accepted {name:?}");
        }
        assert!(EntryName::new(&"a".repeat(64)).is_ok());
    }

    proptest! {
        #[test]
        fn every_valid_name_makes_a_label(name in "[a-z][a-z0-9_-]{0,63}") {
            let entry = EntryName::new(&name).unwrap();
            let secret = entry.secret(b"value".to_vec().into()).unwrap();
            prop_assert_eq!(secret.label().to_string(), format!("{{{{keychain.{name}}}}}"));
        }

        #[test]
        fn any_text_is_either_refused_or_kept_exactly(name in ".{0,80}") {
            if let Ok(entry) = EntryName::new(&name) {
                prop_assert_eq!(entry.as_str(), name);
            }
        }
    }
}
