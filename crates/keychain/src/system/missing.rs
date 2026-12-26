//! Systems without a supported keychain.

use zeroize::Zeroizing;

use crate::KeychainError;

pub(super) fn get(_name: &str) -> Result<Zeroizing<Vec<u8>>, KeychainError> {
    Err(KeychainError::Unavailable)
}

pub(super) fn set(_name: &str, _value: &[u8]) -> Result<(), KeychainError> {
    Err(KeychainError::Unavailable)
}

pub(super) fn remove(_name: &str) -> Result<(), KeychainError> {
    Err(KeychainError::Unavailable)
}

pub(super) const fn names() -> Result<Vec<String>, KeychainError> {
    Err(KeychainError::Unavailable)
}
