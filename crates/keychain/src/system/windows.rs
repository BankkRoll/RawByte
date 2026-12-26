//! Windows Credential Manager.

use std::{
    collections::HashMap,
    sync::{Mutex, PoisonError},
};

use keyring_core::{Entry, Error, api::CredentialStoreApi as _};
use windows_native_keyring_store::Store;
use zeroize::Zeroizing;

use super::SERVICE;
use crate::KeychainError;

const ACCESS_DENIED: i32 = 5;
const SERVICE_DISABLED: i32 = 1058;
const SERVICE_NOT_ACTIVE: i32 = 1062;
const RPC_SERVER_UNAVAILABLE: i32 = 1722;

/// COMPAT: Credential Manager may answer calls from several threads out of order, so that a value
/// that was just written is reported as missing. One call at a time avoids this.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

pub(super) fn get(name: &str) -> Result<Zeroizing<Vec<u8>>, KeychainError> {
    run(name, |entry| entry.get_secret().map(Zeroizing::new))
}

pub(super) fn set(name: &str, value: &[u8]) -> Result<(), KeychainError> {
    run(name, |entry| entry.set_secret(value))
}

pub(super) fn remove(name: &str) -> Result<(), KeychainError> {
    run(name, Entry::delete_credential)
}

/// SECURITY: the system hands out the entries of every program with their values, so nothing asks
/// for them. The uninstaller removes the entries on Windows.
pub(super) const fn names() -> Result<Vec<String>, KeychainError> {
    Err(KeychainError::Unavailable)
}

fn run<R>(name: &str, call: impl FnOnce(&Entry) -> Result<R, Error>) -> Result<R, KeychainError> {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    entry(name)
        .and_then(|entry| call(&entry))
        .map_err(translate)
}

fn entry(name: &str) -> Result<Entry, Error> {
    let target = format!("{SERVICE}/{name}");
    // SECURITY: the default is `Enterprise`, which copies the value to every computer where the
    // user has a roaming profile.
    let options = HashMap::from([("target", target.as_str()), ("persistence", "Local")]);
    Store::new()?.build(SERVICE, name, Some(&options))
}

/// Takes only the kind and the number. An error can hold the stored value.
fn translate(error: Error) -> KeychainError {
    match error {
        Error::NoEntry => KeychainError::Missing,
        // The only case is a session without credentials, such as a network sign-in or a system
        // where a policy forbids stored credentials.
        Error::NoStorageAccess(_) => KeychainError::Unavailable,
        Error::TooLong(..) => KeychainError::TooLarge,
        Error::Ambiguous(_) => KeychainError::Ambiguous,
        Error::PlatformFailure(cause) => from_code(code(&cause.to_string())),
        _ => KeychainError::Other { code: None },
    }
}

const fn from_code(code: Option<i32>) -> KeychainError {
    match code {
        Some(ACCESS_DENIED) => KeychainError::Denied,
        Some(SERVICE_DISABLED | SERVICE_NOT_ACTIVE | RPC_SERVER_UNAVAILABLE) => {
            KeychainError::Unavailable
        }
        _ => KeychainError::Other { code },
    }
}

/// Reads the number from the text, because the library does not export its error type.
fn code(text: &str) -> Option<i32> {
    text.strip_prefix("Windows error code ")?.parse().ok()
}

#[cfg(test)]
mod tests {
    use keyring_core::Error;

    use super::{entry, remove, set, translate};
    use crate::KeychainError;

    #[test]
    #[ignore = "writes one entry to the real keychain of this user and removes it"]
    fn an_entry_never_leaves_this_computer() {
        let name = format!("rawbyte-test-{}", uuid::Uuid::now_v7().simple());
        set(&name, b"value").unwrap();
        let attributes = entry(&name).and_then(|entry| entry.get_attributes());
        remove(&name).unwrap();
        let attributes = attributes.unwrap();
        assert_eq!(attributes["persistence"], "Local");
        assert_eq!(attributes["target_name"], format!("Rawbyte/{name}"));
    }

    fn platform(text: &str) -> KeychainError {
        translate(Error::PlatformFailure(text.into()))
    }

    #[test]
    fn system_errors_keep_their_meaning() {
        assert_eq!(translate(Error::NoEntry), KeychainError::Missing);
        assert_eq!(
            translate(Error::NoStorageAccess("no session".into())),
            KeychainError::Unavailable
        );
        assert_eq!(platform("Windows error code 5"), KeychainError::Denied);
        assert_eq!(
            platform("Windows error code 1062"),
            KeychainError::Unavailable
        );
        assert_eq!(
            platform("Windows error code 87"),
            KeychainError::Other { code: Some(87) }
        );
        assert_eq!(
            platform("changed text"),
            KeychainError::Other { code: None }
        );
    }

    #[test]
    fn an_error_that_holds_the_value_loses_it() {
        for error in [
            Error::BadEncoding(b"hunter2".to_vec()),
            Error::BadDataFormat(b"hunter2".to_vec(), "hunter2".into()),
            Error::BadStoreFormat("hunter2".into()),
            Error::PlatformFailure("hunter2".into()),
        ] {
            let translated = translate(error);
            assert_eq!(translated, KeychainError::Other { code: None });
            assert!(!format!("{translated} {translated:?}").contains("hunter2"));
        }
    }
}
