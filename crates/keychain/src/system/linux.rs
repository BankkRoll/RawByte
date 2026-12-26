//! The Secret Service of a Linux desktop, such as GNOME Keyring or `KWallet`.
//!
//! The library speaks D-Bus itself, so no C library is linked. Values are encrypted on the bus
//! with a key that both sides agree on for the session.

use std::{collections::HashMap, thread};

use secret_service::{Collection, EncryptionType, Error, Item, SecretService};
use tokio::runtime::Builder;
use zbus::fdo;
use zeroize::Zeroizing;

use super::SERVICE;
use crate::KeychainError;

const CONTENT_TYPE: &str = "application/octet-stream";

pub(super) fn get(name: &str) -> Result<Zeroizing<Vec<u8>>, KeychainError> {
    run(async |service| {
        let item = unlocked_item(service, name).await?;
        item.get_secret()
            .await
            .map(Zeroizing::new)
            .map_err(translate)
    })
}

pub(super) fn set(name: &str, value: &[u8]) -> Result<(), KeychainError> {
    run(async |service| match unlocked_item(service, name).await {
        Ok(item) => item
            .set_secret(value, CONTENT_TYPE)
            .await
            .map_err(translate),
        Err(KeychainError::Missing) => unlocked_collection(service)
            .await?
            .create_item(
                &format!("{SERVICE} {name}"),
                attributes(name),
                value,
                true,
                CONTENT_TYPE,
            )
            .await
            .map(drop)
            .map_err(translate),
        Err(error) => Err(error),
    })
}

pub(super) fn remove(name: &str) -> Result<(), KeychainError> {
    run(async |service| {
        let item = unlocked_item(service, name).await?;
        item.delete().await.map_err(translate)
    })
}

/// Names of all entries. Attributes can be read while a collection is locked.
pub(super) fn names() -> Result<Vec<String>, KeychainError> {
    run(async |service| {
        let found = service
            .search_items(HashMap::from([("application", SERVICE)]))
            .await
            .map_err(translate)?;
        let mut names = Vec::new();
        for item in found.unlocked.iter().chain(&found.locked) {
            let mut attributes = item.get_attributes().await.map_err(translate)?;
            let is_ours = attributes
                .get("application")
                .is_some_and(|name| name == SERVICE);
            if is_ours && let Some(name) = attributes.remove("entry") {
                names.push(name);
            }
        }
        // The same name can be in several collections.
        names.sort_unstable();
        names.dedup();
        Ok(names)
    })
}

/// Connects and makes one call on a thread of its own.
///
/// The library is asynchronous and needs a Tokio runtime. Entering one panics on a thread that
/// already runs one, so a separate thread makes that mistake slow instead of fatal.
fn run<R: Send>(
    call: impl AsyncFnOnce(&SecretService<'_>) -> Result<R, KeychainError> + Send,
) -> Result<R, KeychainError> {
    let work = || {
        let runtime = Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| KeychainError::Other { code: None })?;
        runtime.block_on(async {
            let service = SecretService::connect(EncryptionType::Dh)
                .await
                .map_err(translate)?;
            call(&service).await
        })
    };
    thread::scope(|scope| {
        scope
            .spawn(work)
            .join()
            .unwrap_or(Err(KeychainError::Other { code: None }))
    })
}

fn attributes(name: &str) -> HashMap<&str, &str> {
    HashMap::from([("application", SERVICE), ("entry", name)])
}

async fn unlocked_item<'a>(
    service: &'a SecretService<'_>,
    name: &str,
) -> Result<Item<'a>, KeychainError> {
    let found = service
        .search_items(attributes(name))
        .await
        .map_err(translate)?;
    let is_locked = !found.locked.is_empty();
    let mut items = found.unlocked.into_iter().chain(found.locked);
    let item = items.next().ok_or(KeychainError::Missing)?;
    if items.next().is_some() {
        return Err(KeychainError::Ambiguous);
    }
    if is_locked {
        item.unlock().await.map_err(translate)?;
    }
    Ok(item)
}

async fn unlocked_collection<'a>(
    service: &'a SecretService<'_>,
) -> Result<Collection<'a>, KeychainError> {
    let collection = service.get_default_collection().await.map_err(translate)?;
    if collection.is_locked().await.map_err(translate)? {
        collection.unlock().await.map_err(translate)?;
    }
    Ok(collection)
}

/// Takes only the kind. An error can hold details from the bus.
fn translate(error: Error) -> KeychainError {
    match error {
        // Every prompt here asks to unlock, so a dismissed one leaves the keychain locked.
        Error::Locked | Error::Prompt => KeychainError::Locked,
        // No service, or a service without a default collection.
        Error::Unavailable | Error::NoResult => KeychainError::Unavailable,
        Error::Zbus(error) => translate_bus(error),
        Error::ZbusFdo(error) => translate_reply(&error),
        _ => KeychainError::Other { code: None },
    }
}

fn translate_bus(error: zbus::Error) -> KeychainError {
    match error {
        zbus::Error::Connection(..) | zbus::Error::InputOutput(_) => KeychainError::Unavailable,
        zbus::Error::FDO(reply) => translate_reply(&reply),
        _ => KeychainError::Other { code: None },
    }
}

const fn translate_reply(reply: &fdo::Error) -> KeychainError {
    match reply {
        // The bus works, but no program on it offers the service.
        fdo::Error::ServiceUnknown(_) | fdo::Error::NameHasNoOwner(_) => KeychainError::Unavailable,
        fdo::Error::AccessDenied(_) => KeychainError::Denied,
        _ => KeychainError::Other { code: None },
    }
}

#[cfg(test)]
mod tests {
    use secret_service::Error;
    use zbus::fdo;

    use super::translate;
    use crate::KeychainError;

    fn reply(error: fdo::Error) -> Error {
        Error::Zbus(zbus::Error::FDO(Box::new(error)))
    }

    #[test]
    fn service_errors_keep_their_meaning() {
        for (error, expected) in [
            (Error::Locked, KeychainError::Locked),
            (Error::Prompt, KeychainError::Locked),
            (Error::Unavailable, KeychainError::Unavailable),
            (Error::NoResult, KeychainError::Unavailable),
            (
                reply(fdo::Error::ServiceUnknown("details".into())),
                KeychainError::Unavailable,
            ),
            (
                reply(fdo::Error::AccessDenied("details".into())),
                KeychainError::Denied,
            ),
            (
                reply(fdo::Error::Failed("details".into())),
                KeychainError::Other { code: None },
            ),
            (
                Error::Crypto("details"),
                KeychainError::Other { code: None },
            ),
        ] {
            assert_eq!(translate(error), expected);
        }
    }
}
