//! An encrypted file for secrets, for a Linux system without a secret service.
//!
//! [`Vault`] implements [`Keychain`], so code that uses a keychain works with it unchanged.
//!
//! SECURITY: nothing chooses the vault by itself. The user must decide to create it, and the
//! interface must show that it is in use: [`Vault::status`] gives what to show.
//!
//! # What the vault protects against
//!
//! Someone who reads or copies the file, now or from a backup, can only try passphrases, and each
//! try costs 256 MiB of memory. Someone who changes the file makes it unusable, but cannot change
//! an entry. The vault does not protect against a program that runs as the same user while it is
//! unlocked, and it does not notice when an older copy of the file is put back. The size of the
//! file shows roughly how much it holds.
//!
//! # The file
//!
//! | Bytes | Content |
//! | --- | --- |
//! | 16 | `RAWBYTE VAULT 1` and a line feed |
//! | 12 | Memory in KiB, passes and lanes of Argon2id, each as 4 bytes, little-endian |
//! | 32 | Salt of the passphrase |
//! | 32 | Salt of this version of the file |
//! | rest | All entries, encrypted with ChaCha20-Poly1305, and the tag of 16 bytes |
//!
//! Argon2id 1.3 makes a key of 32 bytes from the passphrase. HKDF-SHA256 with the second salt and
//! the label `rawbyte vault` makes the key for this version of the file from it, so the nonce is
//! always zero and no key is ever used twice. The first 60 bytes are authenticated too.
//!
//! An entry is the length of its name as one byte, the name, the length of its value as two bytes,
//! little-endian, and the value.
//!
//! # Example
//!
//! ```no_run
//! use rawbyte_keychain::{EntryName, Keychain};
//! use rawbyte_secrets::{AccessLog, Secret};
//! use rawbyte_vault::Vault;
//!
//! # fn example(passphrase: Secret, token: Secret, log: &dyn AccessLog) -> Result<(), Box<dyn std::error::Error>> {
//! let vault = Vault::create("/home/me/.local/share/rawbyte/vault".as_ref(), &passphrase, log)?;
//! vault.set(&EntryName::new("token")?, &token, log)?;
//! vault.lock();
//! # Ok(())
//! # }
//! ```

mod crypto;
mod entries;
mod error;
mod file;
#[cfg(test)]
mod tests;

use std::{
    fmt,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
};

use rawbyte_keychain::{EntryName, Keychain, KeychainError, MAX_VALUE_BYTES};
use rawbyte_secrets::{AccessLog, AccessReason, Label, Secret};
use zeroize::Zeroizing;

pub use crypto::{MAX_PASSPHRASE_BYTES, MIN_PASSPHRASE_CHARACTERS};
pub use error::VaultError;

use crypto::{Header, KeyBytes};
use entries::Entries;
use file::VaultFile;

/// What the interface shows about a vault in use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VaultStatus {
    /// The file that holds the secrets.
    pub path: PathBuf,
    /// Whether the passphrase was given.
    pub is_unlocked: bool,
}

/// Secrets in one encrypted file.
///
/// The key stays in memory while the vault is unlocked. The entries do not: each call reads and
/// decrypts the file. Several programs can use the same file, and a call waits while another one
/// writes.
pub struct Vault {
    file: VaultFile,
    unlocked: Mutex<Option<Unlocked>>,
}

struct Unlocked {
    /// Changes together with the passphrase.
    header: Header,
    key: KeyBytes,
}

impl fmt::Debug for Vault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Vault")
            .field("path", &self.file.path())
            .finish_non_exhaustive()
    }
}

impl Vault {
    /// Creates an empty vault and unlocks it. The folder must exist, and the file must not.
    ///
    /// The passphrase is used exactly as given, so apply Unicode normalization (NFC) first. Nobody
    /// can recover a lost one.
    pub fn create(
        path: &Path,
        passphrase: &Secret,
        log: &dyn AccessLog,
    ) -> Result<Self, VaultError> {
        let vault = Self::at(path);
        let unlocked = new_key(passphrase, log)?;
        let _lock = vault.file.lock()?;
        if vault.file.exists()? {
            return Err(VaultError::AlreadyExists);
        }
        vault.write(&unlocked, &Entries::default())?;
        *vault.state() = Some(unlocked);
        Ok(vault)
    }

    /// Opens an existing vault. It is locked until [`Vault::unlock`] is called.
    pub fn open(path: &Path) -> Result<Self, VaultError> {
        let vault = Self::at(path);
        if vault.file.exists()? {
            Ok(vault)
        } else {
            Err(VaultError::Missing)
        }
    }

    fn at(path: &Path) -> Self {
        Self {
            file: VaultFile::new(path),
            unlocked: Mutex::default(),
        }
    }

    /// Unlocks the vault. This takes about a second, because each try has to be expensive.
    pub fn unlock(&self, passphrase: &Secret, log: &dyn AccessLog) -> Result<(), VaultError> {
        let content = self.read_file()?;
        let unlocked = open_with(&content, passphrase, log)?;
        *self.state() = Some(unlocked);
        Ok(())
    }

    /// Wipes the key from memory. Every call fails with [`KeychainError::Locked`] afterwards.
    pub fn lock(&self) {
        *self.state() = None;
    }

    /// What to show while this vault is used instead of a keychain.
    pub fn status(&self) -> VaultStatus {
        VaultStatus {
            path: self.file.path().to_owned(),
            is_unlocked: self.state().is_some(),
        }
    }

    /// Replaces the passphrase. The vault is unlocked afterwards.
    ///
    /// An old copy of the file still opens with the old passphrase. When that one was stolen,
    /// replace the secrets themselves too.
    pub fn change_passphrase(
        &self,
        current: &Secret,
        new: &Secret,
        log: &dyn AccessLog,
    ) -> Result<(), VaultError> {
        let mut state = self.state();
        let _lock = self.file.lock()?;
        let content = self.file.read()?;
        let old = open_with(&content, current, log)?;
        let entries = decrypt(&content, &old)?;
        let unlocked = new_key(new, log)?;
        self.write(&unlocked, &entries)?;
        *state = Some(unlocked);
        Ok(())
    }

    fn state(&self) -> MutexGuard<'_, Option<Unlocked>> {
        self.unlocked.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn read_file(&self) -> Result<Vec<u8>, VaultError> {
        let _lock = self.file.lock()?;
        self.file.read()
    }

    /// Decrypts the entries for one call.
    fn with_entries<R>(
        &self,
        use_entries: impl FnOnce(&Unlocked, Entries) -> Result<R, VaultError>,
    ) -> Result<R, VaultError> {
        let mut state = self.state();
        let Some(unlocked) = &*state else {
            return Err(VaultError::Locked);
        };
        // The lock of the file covers reading and writing, so no entry of another program is lost.
        let _lock = self.file.lock()?;
        let content = self.file.read()?;
        if Header::read(&content)?.0 != unlocked.header {
            // Another program changed the passphrase.
            *state = None;
            return Err(VaultError::Locked);
        }
        use_entries(unlocked, decrypt(&content, unlocked)?)
    }

    fn write(&self, unlocked: &Unlocked, entries: &Entries) -> Result<(), VaultError> {
        let header = unlocked.header.to_bytes();
        let sealed = crypto::seal(&unlocked.key, &header, &entries.to_bytes())?;
        self.file.replace(&[&header[..], &sealed].concat())
    }
}

fn new_key(passphrase: &Secret, log: &dyn AccessLog) -> Result<Unlocked, VaultError> {
    let header = Header::new()?;
    let key = passphrase.expose(AccessReason::Transform, log, |text| {
        crypto::check_new(text)?;
        header.derive(text)
    })?;
    Ok(Unlocked { header, key })
}

fn open_with(
    content: &[u8],
    passphrase: &Secret,
    log: &dyn AccessLog,
) -> Result<Unlocked, VaultError> {
    let (header, sealed) = Header::read(content)?;
    let key = passphrase.expose(AccessReason::Transform, log, |text| {
        if text.len() > MAX_PASSPHRASE_BYTES {
            return Err(VaultError::WrongPassphrase);
        }
        header.derive(text)
    })?;
    match crypto::unseal(&key, &header.to_bytes(), sealed)? {
        Some(_) => Ok(Unlocked { header, key }),
        None => Err(VaultError::WrongPassphrase),
    }
}

fn decrypt(content: &[u8], unlocked: &Unlocked) -> Result<Entries, VaultError> {
    let (header, sealed) = Header::read(content)?;
    let plain =
        crypto::unseal(&unlocked.key, &header.to_bytes(), sealed)?.ok_or(VaultError::Damaged)?;
    Entries::read(&plain)
}

impl Keychain for Vault {
    fn get(&self, name: &EntryName) -> Result<Secret, KeychainError> {
        let value = self.with_entries(|_, mut entries| Ok(entries.take(name)))?;
        let mut value: Zeroizing<Vec<u8>> = value.ok_or(KeychainError::Missing)?;
        let label = Label::new("keychain", name.as_str())
            .map_err(|_| KeychainError::Other { code: None })?;
        Ok(Secret::new(label, std::mem::take(&mut *value)))
    }

    fn set(
        &self,
        name: &EntryName,
        secret: &Secret,
        log: &dyn AccessLog,
    ) -> Result<(), KeychainError> {
        secret.expose(AccessReason::Store, log, |value| {
            if value.is_empty() {
                return Err(KeychainError::Empty);
            }
            if value.len() > MAX_VALUE_BYTES {
                return Err(KeychainError::TooLarge);
            }
            self.with_entries(|unlocked, mut entries| {
                entries.insert(name, value);
                self.write(unlocked, &entries)
            })
            .map_err(KeychainError::from)
        })
    }

    fn remove(&self, name: &EntryName) -> Result<(), KeychainError> {
        let was_there = self.with_entries(|unlocked, mut entries| {
            let was_there = entries.take(name).is_some();
            if was_there {
                self.write(unlocked, &entries)?;
            }
            Ok(was_there)
        })?;
        if was_there {
            Ok(())
        } else {
            Err(KeychainError::Missing)
        }
    }

    fn names(&self) -> Result<Vec<EntryName>, KeychainError> {
        Ok(self.with_entries(|_, entries| Ok(entries.names()))?)
    }
}
