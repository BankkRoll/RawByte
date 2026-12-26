//! The keychain of the operating system.

use rawbyte_secrets::{AccessLog, Secret};

use crate::{EntryName, Keychain, KeychainError, checked};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
mod missing;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux as native;
#[cfg(target_os = "macos")]
use macos as native;
#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
use missing as native;
#[cfg(windows)]
use windows as native;

/// Name that people see next to the entries in the keychain of their system.
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
const SERVICE: &str = "Rawbyte";

/// The keychain of the signed-in user.
///
/// | System | Store | Entry |
/// | --- | --- | --- |
/// | Windows | Credential Manager, a generic credential for this computer only | `Rawbyte/<name>` |
/// | macOS | The login keychain | Service `Rawbyte`, account `<name>` |
/// | Linux | Secret Service, the default collection | Attributes `application` and `entry` |
///
/// Entries stay on this computer: they do not follow a roaming Windows profile or iCloud.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemKeychain;

impl SystemKeychain {
    /// Opens nothing yet. The first call finds out whether the system has a keychain.
    pub const fn new() -> Self {
        Self
    }
}

impl Keychain for SystemKeychain {
    fn get(&self, name: &EntryName) -> Result<Secret, KeychainError> {
        name.secret(native::get(name.as_str())?)
    }

    fn set(
        &self,
        name: &EntryName,
        secret: &Secret,
        log: &dyn AccessLog,
    ) -> Result<(), KeychainError> {
        checked(secret, log, |value| native::set(name.as_str(), value))
    }

    fn remove(&self, name: &EntryName) -> Result<(), KeychainError> {
        native::remove(name.as_str())
    }

    fn names(&self) -> Result<Vec<EntryName>, KeychainError> {
        // A name that Rawbyte could not have written belongs to another program.
        Ok(native::names()?
            .iter()
            .filter_map(|name| EntryName::new(name).ok())
            .collect())
    }
}
