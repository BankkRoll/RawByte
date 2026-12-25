//! Tests that need several modules together.
#![allow(
    clippy::arithmetic_side_effects,
    reason = "every number in these tests is small"
)]

mod cache;
mod certificates;
mod handshakes;
mod opening;
mod openssl;
mod secrecy;

use std::{path::Path, sync::Arc, time::Duration};

use rawbyte_core::Timestamp;
use rawbyte_keychain::{EntryName, Keychain, KeychainError, MemoryKeychain};
use rawbyte_secrets::{AccessLog, AccessReason, Label, Secret};
use tempfile::TempDir;

use crate::{Authority, KeyStore, KeyStoreError, LeafName, OpenError};

struct Quiet;

impl AccessLog for Quiet {
    fn record(&self, _: &Label, _: AccessReason) {}
}

/// Connects the authority to a keychain, in the way that the application has to.
struct Keys {
    keychain: MemoryKeychain,
    name: EntryName,
}

impl Keys {
    fn new() -> Self {
        Self {
            keychain: MemoryKeychain::new(),
            name: EntryName::new("authority-key").unwrap(),
        }
    }

    /// The stored key in PKCS#8 form.
    fn value(&self) -> Vec<u8> {
        self.load()
            .unwrap()
            .unwrap()
            .expose(AccessReason::Transform, &Quiet, <[u8]>::to_vec)
    }

    fn put(&self, value: &[u8]) {
        let secret = Secret::new(Label::new("test", "key").unwrap(), value.to_vec());
        self.save(&secret, &Quiet).unwrap();
    }
}

impl KeyStore for Keys {
    fn load(&self) -> Result<Option<Secret>, KeyStoreError> {
        match self.keychain.get(&self.name) {
            Ok(secret) => Ok(Some(secret)),
            Err(KeychainError::Missing) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    fn save(&self, key: &Secret, log: &dyn AccessLog) -> Result<(), KeyStoreError> {
        Ok(self.keychain.set(&self.name, key, log)?)
    }

    fn remove(&self) -> Result<(), KeyStoreError> {
        match self.keychain.remove(&self.name) {
            Err(error) if error != KeychainError::Missing => Err(error.into()),
            _ => Ok(()),
        }
    }
}

struct Install {
    folder: TempDir,
    keys: Keys,
}

impl Install {
    fn new() -> Self {
        Self {
            folder: TempDir::new().unwrap(),
            keys: Keys::new(),
        }
    }

    fn path(&self) -> &Path {
        self.folder.path()
    }

    fn open(&self) -> Result<Authority, OpenError> {
        Authority::open_or_create(self.path(), &self.keys, &Quiet)
    }

    fn open_at(&self, now: Timestamp) -> Result<Authority, OpenError> {
        let patience = Duration::from_millis(100);
        Authority::open_at(self.path(), &self.keys, &Quiet, now, patience)
    }
}

fn authority() -> Arc<Authority> {
    Arc::new(Install::new().open().unwrap())
}

fn name(text: &str) -> LeafName {
    LeafName::parse(text).unwrap()
}

/// This many days from now, or before now.
fn in_days(days: i64) -> Timestamp {
    Timestamp::from_millis(Timestamp::now().as_millis() + days * 24 * 60 * 60 * 1000)
}
