//! The Secret Service of a Linux desktop, such as GNOME Keyring or `KWallet`.
//!
//! The library speaks D-Bus itself, so no C library is linked. Values are encrypted on the bus
//! with a key that both sides agree on for the session.

use std::{collections::HashMap, thread};

use secret_service::{
    EncryptionType, Error,
    blocking::{Collection, Item, SecretService},
};
use zeroize::Zeroizing;

use super::SERVICE;
use crate::KeychainError;

const CONTENT_TYPE: &str = "application/octet-stream";

pub(super) fn get(name: &str) -> Result<Zeroizing<Vec<u8>>, KeychainError> {
    run(|service| {
        with_item(service, name, |item| {
            item.get_secret().map(Zeroizing::new).map_err(translate)
        })
    })
}

pub(super) fn set(name: &str, value: &[u8]) -> Result<(), KeychainError> {
    run(|service| {
        let changed = with_item(service, name, |item| {
            item.set_secret(value, CONTENT_TYPE).map_err(translate)
        });
        if changed != Err(KeychainError::Missing) {
            return changed;
        }
        unlocked_collection(service)?
            .create_item(
                &format!("{SERVICE} {name}"),
                attributes(name),
                value,
                true,
                CONTENT_TYPE,
            )
            .map(drop)
            .map_err(translate)
    })
}

pub(super) fn remove(name: &str) -> Result<(), KeychainError> {
    run(|service| with_item(service, name, |item| item.delete().map_err(translate)))
}

/// Connects and makes one call on a thread of its own.
///
/// The library waits by entering an async runtime, which panics on a thread that already runs one.
/// A separate thread makes that mistake slow instead of fatal.
fn run<R: Send>(
    call: impl FnOnce(&SecretService<'_>) -> Result<R, KeychainError> + Send,
) -> Result<R, KeychainError> {
    thread::scope(|scope| {
        scope
            .spawn(|| call(&SecretService::connect(EncryptionType::Dh).map_err(translate)?))
            .join()
            .unwrap_or(Err(KeychainError::Other { code: None }))
    })
}

fn attributes(name: &str) -> HashMap<&str, &str> {
    HashMap::from([("application", SERVICE), ("entry", name)])
}

fn with_item<R>(
    service: &SecretService<'_>,
    name: &str,
    call: impl FnOnce(&Item<'_>) -> Result<R, KeychainError>,
) -> Result<R, KeychainError> {
    let found = service.search_items(attributes(name)).map_err(translate)?;
    let mut items = found.unlocked.iter().chain(&found.locked);
    let item = items.next().ok_or(KeychainError::Missing)?;
    if items.next().is_some() {
        return Err(KeychainError::Ambiguous);
    }
    if !found.locked.is_empty() {
        item.unlock().map_err(translate)?;
    }
    call(item)
}

fn unlocked_collection<'a>(
    service: &'a SecretService<'_>,
) -> Result<Collection<'a>, KeychainError> {
    let collection = service.get_default_collection().map_err(translate)?;
    if collection.is_locked().map_err(translate)? {
        collection.unlock().map_err(translate)?;
    }
    Ok(collection)
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "the error may hold details from the bus, so it ends here"
)]
fn translate(error: Error) -> KeychainError {
    match error {
        // Every prompt here asks to unlock, so a dismissed one leaves the keychain locked.
        Error::Locked | Error::Prompt => KeychainError::Locked,
        // No service, or a service without a default collection.
        Error::Unavailable | Error::NoResult => KeychainError::Unavailable,
        _ => KeychainError::Other { code: None },
    }
}

#[cfg(test)]
mod tests {
    use secret_service::Error;

    use super::translate;
    use crate::KeychainError;

    #[test]
    fn service_errors_keep_their_meaning() {
        for (error, expected) in [
            (Error::Locked, KeychainError::Locked),
            (Error::Prompt, KeychainError::Locked),
            (Error::Unavailable, KeychainError::Unavailable),
            (Error::NoResult, KeychainError::Unavailable),
            (
                Error::Crypto("details"),
                KeychainError::Other { code: None },
            ),
        ] {
            assert_eq!(translate(error), expected);
        }
    }
}
