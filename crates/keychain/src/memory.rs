//! A keychain in memory, for tests.

use std::{
    collections::BTreeMap,
    fmt,
    sync::{Mutex, MutexGuard, PoisonError},
};

use rawbyte_secrets::{AccessLog, Secret};
use zeroize::Zeroizing;

use crate::{EntryName, Keychain, KeychainError, checked};

/// Keeps values in memory until it is dropped. For tests only: nothing survives a restart.
///
/// It has the same limits as [`crate::SystemKeychain`], and [`MemoryKeychain::fail_with`] shows how
/// code behaves when the keychain is locked, refuses or is missing.
#[derive(Default)]
pub struct MemoryKeychain(Mutex<State>);

#[derive(Default)]
struct State {
    entries: BTreeMap<EntryName, Zeroizing<Vec<u8>>>,
    failure: Option<KeychainError>,
}

impl MemoryKeychain {
    /// Creates an empty keychain.
    pub fn new() -> Self {
        Self::default()
    }

    /// Makes every following call fail with this error, or work again with `None`.
    pub fn fail_with(&self, failure: Option<KeychainError>) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .failure = failure;
    }

    fn state(&self) -> Result<MutexGuard<'_, State>, KeychainError> {
        let state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        match state.failure {
            Some(failure) => Err(failure),
            None => Ok(state),
        }
    }
}

impl Keychain for MemoryKeychain {
    fn get(&self, name: &EntryName) -> Result<Secret, KeychainError> {
        let state = self.state()?;
        let value = state.entries.get(name).ok_or(KeychainError::Missing)?;
        name.secret(value.clone())
    }

    fn set(
        &self,
        name: &EntryName,
        secret: &Secret,
        log: &dyn AccessLog,
    ) -> Result<(), KeychainError> {
        checked(secret, log, |value| {
            self.state()?
                .entries
                .insert(name.clone(), Zeroizing::new(value.to_vec()));
            Ok(())
        })
    }

    fn remove(&self, name: &EntryName) -> Result<(), KeychainError> {
        self.state()?
            .entries
            .remove(name)
            .map(drop)
            .ok_or(KeychainError::Missing)
    }

    fn names(&self) -> Result<Vec<EntryName>, KeychainError> {
        Ok(self.state()?.entries.keys().cloned().collect())
    }
}

impl fmt::Debug for MemoryKeychain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MemoryKeychain(..)")
    }
}
