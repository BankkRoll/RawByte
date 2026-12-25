//! Why a keychain call failed.

use rawbyte_core::{CommandError, ErrorCode};
use thiserror::Error;

use crate::MAX_VALUE_BYTES;

/// Why a value could not be read, stored or removed.
///
/// SECURITY: no variant can hold text or bytes. The libraries below can put the stored value in
/// their errors, so only a number is ever taken from them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Error)]
#[non_exhaustive]
pub enum KeychainError {
    /// Nothing is stored under this name.
    #[error("the system keychain has no entry with this name")]
    Missing,
    /// The keychain is locked, and nobody unlocked it.
    #[error("the system keychain is locked")]
    Locked,
    /// The system or the user refused the access.
    #[error("the system keychain refused the access")]
    Denied,
    /// This system or session has no keychain service.
    #[error("this system has no keychain service that can be used")]
    Unavailable,
    /// The value is larger than [`MAX_VALUE_BYTES`].
    #[error("the value is larger than the {MAX_VALUE_BYTES} bytes that a keychain entry can hold")]
    TooLarge,
    /// The value is empty.
    #[error("an empty value cannot be stored")]
    Empty,
    /// Several entries match, so another program added one. None of them is used.
    #[error("the system keychain has more than one entry with this name")]
    Ambiguous,
    /// The system failed in another way.
    #[error("the system keychain failed{}", code_text(*.code))]
    Other {
        /// Error number of the system, when it gave one.
        code: Option<i32>,
    },
}

fn code_text(code: Option<i32>) -> String {
    code.map_or_else(String::new, |code| format!(" with code {code}"))
}

impl From<KeychainError> for CommandError {
    fn from(error: KeychainError) -> Self {
        let (code, next) = match error {
            KeychainError::Missing => (ErrorCode::NotFound, None),
            KeychainError::Locked => (
                ErrorCode::PermissionDenied,
                Some("Unlock the system keychain and try again."),
            ),
            KeychainError::Denied => (
                ErrorCode::PermissionDenied,
                Some("Allow Rawbyte to use its entry in the system keychain."),
            ),
            KeychainError::Unavailable => (
                ErrorCode::Internal,
                Some("Start the keychain service of this system, then try again."),
            ),
            KeychainError::TooLarge => (ErrorCode::TooLarge, None),
            KeychainError::Empty => (ErrorCode::InvalidInput, None),
            KeychainError::Ambiguous => (
                ErrorCode::Conflict,
                Some("Remove the extra Rawbyte entry in the system keychain."),
            ),
            KeychainError::Other { .. } => (ErrorCode::Internal, None),
        };
        let reply = Self::before_send(code, error.to_string());
        match next {
            Some(next) => reply.with_next(next),
            None => reply,
        }
    }
}

#[cfg(test)]
mod tests {
    use rawbyte_core::{CommandError, ErrorCode};

    use super::KeychainError;

    #[test]
    fn the_system_code_is_shown_when_there_is_one() {
        assert_eq!(
            KeychainError::Other { code: Some(-50) }.to_string(),
            "the system keychain failed with code -50"
        );
        assert_eq!(
            KeychainError::Other { code: None }.to_string(),
            "the system keychain failed"
        );
    }

    #[test]
    fn replies_say_what_to_do() {
        let reply = CommandError::from(KeychainError::Locked);
        assert_eq!(reply.code, ErrorCode::PermissionDenied);
        assert!(reply.next.unwrap().contains("Unlock"));
    }
}
