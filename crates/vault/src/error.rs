//! Why a vault call failed.

use std::io;

use rawbyte_core::{CommandError, ErrorCode};
use rawbyte_keychain::KeychainError;
use thiserror::Error;

/// Why a vault could not be used.
///
/// SECURITY: no variant can hold a secret or a path.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum VaultError {
    /// There is no vault at this place.
    #[error("there is no vault")]
    Missing,
    /// A vault or another file is already at this place.
    #[error("a file with this name already exists")]
    AlreadyExists,
    /// The vault needs its passphrase, or the passphrase was changed by another program.
    #[error("the vault is locked")]
    Locked,
    /// The passphrase does not open the vault. A changed file looks the same.
    #[error("the passphrase does not open the vault")]
    WrongPassphrase,
    /// A new passphrase cannot be used.
    #[error("the passphrase cannot be used: {0}")]
    InvalidPassphrase(&'static str),
    /// The file is not a vault, or was changed or shortened.
    #[error("the vault is damaged")]
    Damaged,
    /// The vault is full.
    #[error("the vault is full")]
    Full,
    /// The cryptography library or the system failed.
    #[error("the encryption failed: {0}")]
    Encryption(&'static str),
    /// The operating system refused a file action.
    #[error("the vault file could not be read or written: {0}")]
    Io(#[from] io::Error),
}

impl From<VaultError> for KeychainError {
    fn from(error: VaultError) -> Self {
        match error {
            VaultError::Locked | VaultError::WrongPassphrase => Self::Locked,
            VaultError::Missing => Self::Unavailable,
            VaultError::Io(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                Self::Denied
            }
            VaultError::Io(error) => Self::Other {
                code: error.raw_os_error(),
            },
            _ => Self::Other { code: None },
        }
    }
}

impl From<&VaultError> for CommandError {
    fn from(error: &VaultError) -> Self {
        let code = match error {
            VaultError::Missing => ErrorCode::NotFound,
            VaultError::AlreadyExists => ErrorCode::Conflict,
            VaultError::Locked | VaultError::WrongPassphrase => ErrorCode::PermissionDenied,
            VaultError::InvalidPassphrase(_) => ErrorCode::InvalidInput,
            VaultError::Full => ErrorCode::TooLarge,
            VaultError::Damaged | VaultError::Encryption(_) | VaultError::Io(_) => {
                ErrorCode::Internal
            }
        };
        Self::before_send(code, error.to_string())
    }
}
