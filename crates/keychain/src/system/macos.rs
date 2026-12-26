//! The macOS login keychain.

use security_framework::{
    base::Error,
    item::{ItemClass, ItemSearchOptions, Limit, SearchResult},
    passwords::{PasswordOptions, delete_generic_password, generic_password, set_generic_password},
};
use zeroize::Zeroizing;

use super::SERVICE;
use crate::KeychainError;

// Names from Apple's SecBase.h.
const USER_CANCELED: i32 = -128;
const WRITE_PERMISSION: i32 = -61;
const NOT_AVAILABLE: i32 = -25291;
const READ_ONLY: i32 = -25292;
const AUTH_FAILED: i32 = -25293;
const NO_SUCH_KEYCHAIN: i32 = -25294;
const ITEM_NOT_FOUND: i32 = -25300;
const NO_DEFAULT_KEYCHAIN: i32 = -25307;
const INTERACTION_NOT_ALLOWED: i32 = -25308;
const MISSING_ENTITLEMENT: i32 = -34018;

pub(super) fn get(name: &str) -> Result<Zeroizing<Vec<u8>>, KeychainError> {
    generic_password(PasswordOptions::new_generic_password(SERVICE, name))
        .map(Zeroizing::new)
        .map_err(translate)
}

pub(super) fn set(name: &str, value: &[u8]) -> Result<(), KeychainError> {
    set_generic_password(SERVICE, name, value).map_err(translate)
}

pub(super) fn remove(name: &str) -> Result<(), KeychainError> {
    delete_generic_password(SERVICE, name).map_err(translate)
}

/// Names of all entries. It asks only for attributes, so macOS has nothing to unlock or allow.
pub(super) fn names() -> Result<Vec<String>, KeychainError> {
    let found = ItemSearchOptions::new()
        .class(ItemClass::generic_password())
        .service(SERVICE)
        .load_attributes(true)
        .limit(Limit::All)
        .search();
    match found.map_err(translate) {
        Ok(items) => Ok(items.iter().filter_map(name_of).collect()),
        Err(KeychainError::Missing) => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

fn name_of(item: &SearchResult) -> Option<String> {
    let mut attributes = item.simplify_dict()?;
    // Values of `kSecAttrService` and `kSecAttrAccount`.
    let is_ours = attributes.get("svce").is_some_and(|name| name == SERVICE);
    is_ours.then(|| attributes.remove("acct")).flatten()
}

fn translate(error: Error) -> KeychainError {
    match error.code() {
        ITEM_NOT_FOUND => KeychainError::Missing,
        INTERACTION_NOT_ALLOWED => KeychainError::Locked,
        USER_CANCELED | AUTH_FAILED | WRITE_PERMISSION | READ_ONLY | MISSING_ENTITLEMENT => {
            KeychainError::Denied
        }
        NOT_AVAILABLE | NO_SUCH_KEYCHAIN | NO_DEFAULT_KEYCHAIN => KeychainError::Unavailable,
        code => KeychainError::Other { code: Some(code) },
    }
}

#[cfg(test)]
mod tests {
    use security_framework::base::Error;

    use super::translate;
    use crate::KeychainError;

    #[test]
    fn system_errors_keep_their_meaning() {
        for (code, expected) in [
            (-25300, KeychainError::Missing),
            (-25308, KeychainError::Locked),
            (-128, KeychainError::Denied),
            (-25307, KeychainError::Unavailable),
            (-50, KeychainError::Other { code: Some(-50) }),
        ] {
            assert_eq!(translate(Error::from_code(code)), expected);
        }
    }
}
