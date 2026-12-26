//! Keeps secrets in the keychain of the operating system, and nowhere else.
//!
//! - [`Keychain`] is the interface: get, set and remove one value by [`EntryName`].
//! - [`SystemKeychain`] uses Windows Credential Manager, the macOS login keychain or the Linux
//!   Secret Service.
//! - [`MemoryKeychain`] is for tests of code that uses a keychain.
//!
//! SECURITY: there is no fallback. When the system has no keychain, every call fails with
//! [`KeychainError::Unavailable`], and nothing is written to a file.
//!
//! # What the keychain protects against
//!
//! Other users of the computer, and someone who reads the disk while the user is signed out. It
//! does not protect against a program that runs as the same user: Windows and Linux give such a
//! program the value without asking, and macOS asks the user first.
//!
//! # Example
//!
//! ```
//! use rawbyte_keychain::{EntryName, Keychain, KeychainError, MemoryKeychain};
//!
//! let keychain = MemoryKeychain::new();
//! let name = EntryName::new("authority-key")?;
//! assert_eq!(keychain.get(&name).unwrap_err(), KeychainError::Missing);
//! # Ok::<(), rawbyte_keychain::EntryNameError>(())
//! ```

mod error;
mod memory;
mod name;
mod system;

pub use error::KeychainError;
pub use memory::MemoryKeychain;
pub use name::{EntryName, EntryNameError};
pub use system::SystemKeychain;

use rawbyte_secrets::{AccessLog, AccessReason, Secret};

/// Largest value in bytes, on every system.
///
/// Windows sets it: a credential holds at most `CRED_MAX_CREDENTIAL_BLOB_SIZE`, which is 5 * 512
/// bytes (<https://learn.microsoft.com/en-us/windows/win32/api/wincred/ns-wincred-credentialw>).
/// The other systems accept more, but a value that works on one computer only is a trap.
pub const MAX_VALUE_BYTES: usize = 5 * 512;

/// Stores secrets by name.
///
/// IMPORTANT: every call can take as long as a person needs, because the system may ask to unlock
/// the keychain or to allow the access. There is no timeout, since the system offers no way to
/// withdraw the question. Never call it from an async task or from the thread that draws the
/// interface. Use a blocking thread, such as `tokio::task::spawn_blocking`.
pub trait Keychain: Send + Sync {
    /// Reads a value.
    ///
    /// The label of the result is `{{keychain.<name>}}`.
    fn get(&self, name: &EntryName) -> Result<Secret, KeychainError>;

    /// Creates or replaces a value, and records the read of `secret` in `log`.
    ///
    /// Refuses an empty value and one that is larger than [`MAX_VALUE_BYTES`].
    fn set(
        &self,
        name: &EntryName,
        secret: &Secret,
        log: &dyn AccessLog,
    ) -> Result<(), KeychainError>;

    /// Removes a value. Fails with [`KeychainError::Missing`] when there is none.
    fn remove(&self, name: &EntryName) -> Result<(), KeychainError>;

    /// Lists the names of all entries of Rawbyte, without reading a value.
    ///
    /// Fails when the keychain cannot be searched, so an empty list means that nothing is there.
    /// Windows always answers [`KeychainError::Unavailable`]: Credential Manager can only list the
    /// entries of every program together with their values, and nobody here should read those.
    fn names(&self) -> Result<Vec<EntryName>, KeychainError>;
}

/// Gives a value to `store` after the checks that are the same everywhere.
fn checked<R>(
    secret: &Secret,
    log: &dyn AccessLog,
    store: impl FnOnce(&[u8]) -> Result<R, KeychainError>,
) -> Result<R, KeychainError> {
    secret.expose(AccessReason::Store, log, |value| {
        if value.is_empty() {
            Err(KeychainError::Empty)
        } else if value.len() > MAX_VALUE_BYTES {
            Err(KeychainError::TooLarge)
        } else {
            store(value)
        }
    })
}
