//! Creating, opening, replacing and removing the authority.
//!
//! The certificate lies in a file and the key in the keychain, and no system can change both in
//! one step. So a new certificate is first written under another name, then the key is stored, and
//! then the certificate gets its final name. Whatever interrupts this, the next start can tell
//! what happened:
//!
//! | Key | Certificate | Unfinished one | Meaning |
//! | --- | --- | --- | --- |
//! | none | none | any | First use, or stopped before the key was stored: create |
//! | fits | fits | any | Normal: open |
//! | fits the unfinished one | any | fits | Stopped before the last step: finish it |
//! | anything else | | | Something was lost or changed: report it |

use std::{fmt, path::Path, sync::Arc, time::Duration};

use rawbyte_core::Timestamp;
use rawbyte_secrets::AccessLog;
use rcgen::Issuer;
use rustls::{
    crypto::{CryptoProvider, aws_lc_rs},
    pki_types::CertificateDer,
    sign::CertifiedKey,
};

use crate::{
    Fingerprint, IssueError, KeyStore, LeafName, OpenError,
    cache::Cache,
    certificate::{AuthorityCertificate, Leaf},
    folder::{self, Folder},
    key::PrivateKey,
};

/// How long to wait for another process. It may be waiting for a person who has to unlock the
/// keychain.
const PATIENCE: Duration = Duration::from_secs(30);

/// The certificate authority of this install.
///
/// It can be shared between threads. Opening, replacing and removing can wait for a person, so
/// call those from a blocking thread. Issuing never waits for anything outside this process.
pub struct Authority {
    issuer: Issuer<'static, PrivateKey>,
    certificate: AuthorityCertificate,
    pub(crate) provider: Arc<CryptoProvider>,
    cache: Cache,
}

/// The result of [`Authority::replace`].
#[derive(Debug)]
pub struct Replaced {
    /// The new authority, which nothing trusts yet.
    pub authority: Authority,
    /// The previous certificate file, for finding it in the places where the user trusted it. At
    /// most its first 16 KiB, which is far more than a certificate needs.
    ///
    /// SECURITY: this is the file as it was, and it may have been damaged or exchanged. Show the
    /// user what will be removed, and remove nothing that Rawbyte did not add.
    pub previous: Option<Vec<u8>>,
}

impl Authority {
    /// Opens the authority of this install, or creates it on first use.
    ///
    /// `folder` holds only public files. It must always go with the same entry in `keys`. When two
    /// processes call this at the same time, one creates the authority and both get the same one.
    ///
    /// An existing authority is never replaced here. See [`OpenError::needs_replacement`].
    pub fn open_or_create(
        folder: &Path,
        keys: &dyn KeyStore,
        log: &dyn AccessLog,
    ) -> Result<Self, OpenError> {
        Self::open_at(folder, keys, log, Timestamp::now(), PATIENCE)
    }

    /// The fingerprint of the certificate in this folder. It asks no keychain, so nobody has to
    /// unlock one for it.
    ///
    /// SECURITY: use it to leave this authority out of those that a server may use.
    pub fn fingerprint_in(folder: &Path) -> std::io::Result<Option<Fingerprint>> {
        Ok(folder::current(folder)?.map(|der| Fingerprint::of(&der)))
    }

    /// Opens the authority of this install like [`Authority::open_or_create`], but creates
    /// nothing. `None` means that there is neither a certificate nor a key.
    pub fn open(
        folder: &Path,
        keys: &dyn KeyStore,
        log: &dyn AccessLog,
    ) -> Result<Option<Self>, OpenError> {
        if !folder.exists() && keys.load().map_err(OpenError::KeyStore)?.is_none() {
            return Ok(None);
        }
        let folder = Folder::lock(folder, PATIENCE)?;
        Self::find(&folder, keys, log, Timestamp::now())
    }

    pub(crate) fn open_at(
        folder: &Path,
        keys: &dyn KeyStore,
        log: &dyn AccessLog,
        now: Timestamp,
        patience: Duration,
    ) -> Result<Self, OpenError> {
        let folder = Folder::lock(folder, patience)?;
        match Self::find(&folder, keys, log, now)? {
            Some(authority) => Ok(authority),
            None => Self::create(&folder, keys, log, now),
        }
    }

    fn find(
        folder: &Folder,
        keys: &dyn KeyStore,
        log: &dyn AccessLog,
        now: Timestamp,
    ) -> Result<Option<Self>, OpenError> {
        let current = folder.current()?;
        let Some(key) = PrivateKey::load(keys, log)? else {
            return match current {
                Some(_) => Err(OpenError::KeyMissing),
                None => Ok(None),
            };
        };
        let problem = match current.map(|der| AuthorityCertificate::read(der, &key)) {
            Some(Ok(certificate)) => {
                folder.discard_unfinished()?;
                return Self::new(certificate, key, now).map(Some);
            }
            Some(Err(problem)) => problem,
            None => OpenError::CertificateMissing,
        };
        // The key proves that this process, or an earlier one, was asked to create this one.
        match folder
            .unfinished()?
            .map(|der| AuthorityCertificate::read(der, &key))
        {
            Some(Ok(certificate)) => {
                folder.finish()?;
                Self::new(certificate, key, now).map(Some)
            }
            _ => Err(problem),
        }
    }

    /// Creates a new authority in place of the current one, whatever state that is in.
    ///
    /// IMPORTANT: only a person may decide this. Browsers and systems that trust the old authority
    /// refuse every intercepted connection until they trust the new one, and the old certificate
    /// should be removed from them.
    pub fn replace(
        folder: &Path,
        keys: &dyn KeyStore,
        log: &dyn AccessLog,
    ) -> Result<Replaced, OpenError> {
        let folder = Folder::lock(folder, PATIENCE)?;
        let previous = folder.current()?;
        let authority = Self::create(&folder, keys, log, Timestamp::now())?;
        Ok(Replaced {
            authority,
            previous,
        })
    }

    /// Removes the key and the certificate of this install. Succeeds when there are none.
    ///
    /// Remove the certificate from every place that trusts it first. Afterwards nothing here can
    /// tell which one it was.
    pub fn remove(folder: &Path, keys: &dyn KeyStore) -> Result<(), OpenError> {
        let folder = Folder::lock(folder, PATIENCE)?;
        // The key goes first. If this stops halfway, only a harmless public file is left.
        keys.remove().map_err(OpenError::KeyStore)?;
        folder.discard_unfinished()?;
        folder.remove_current()?;
        Ok(())
    }

    fn create(
        folder: &Folder,
        keys: &dyn KeyStore,
        log: &dyn AccessLog,
        now: Timestamp,
    ) -> Result<Self, OpenError> {
        let key = PrivateKey::generate().ok_or(OpenError::Cryptography)?;
        let der = AuthorityCertificate::create(&key, now)?;
        let certificate = AuthorityCertificate::read(der, &key)?;
        folder.begin(&certificate.der)?;
        // When this fails, the unfinished certificate stays. The keychain may have stored the key
        // in spite of the error, and then the next start can finish.
        key.save(keys, log)?;
        folder.finish()?;
        Self::new(certificate, key, now)
    }

    fn new(
        certificate: AuthorityCertificate,
        key: PrivateKey,
        now: Timestamp,
    ) -> Result<Self, OpenError> {
        if now >= certificate.validity.until {
            return Err(OpenError::Expired);
        }
        let issuer = Issuer::from_ca_cert_der(&certificate.der, key)
            .map_err(|_| OpenError::CertificateDamaged)?;
        Ok(Self {
            issuer,
            certificate,
            provider: Arc::new(aws_lc_rs::default_provider()),
            cache: Cache::default(),
        })
    }

    /// Name that a trust store shows, such as `Rawbyte Local Authority 3F2A91BC`.
    pub fn name(&self) -> &str {
        &self.certificate.name
    }

    /// SHA-256 of the certificate, for comparing it with an entry in a trust store.
    pub const fn fingerprint(&self) -> Fingerprint {
        self.certificate.fingerprint
    }

    /// When the authority stops being accepted. Ask the user to replace it before.
    pub const fn valid_until(&self) -> Timestamp {
        self.certificate.validity.until
    }

    /// The public certificate in DER form.
    ///
    /// SECURITY: install these bytes, not the file in the folder, which another program could
    /// exchange between the check and the installation.
    pub const fn certificate_der(&self) -> &CertificateDer<'static> {
        &self.certificate.der
    }

    /// The public certificate in PEM form.
    pub fn certificate_pem(&self) -> String {
        self.certificate.pem()
    }

    /// Gives a certificate for exactly this name, with its key, from the cache or a new one.
    ///
    /// A new one takes well under a millisecond, so an async task may call this. It lasts about a
    /// week, and each result can be used for at least a day.
    pub fn issue(&self, name: &LeafName) -> Result<Arc<CertifiedKey>, IssueError> {
        self.issue_at(name, Timestamp::now())
            .map(|leaf| Arc::clone(&leaf.certified))
    }

    pub(crate) fn issue_at(
        &self,
        name: &LeafName,
        now: Timestamp,
    ) -> Result<Arc<Leaf>, IssueError> {
        self.cache.get(name, now, || {
            Leaf::issue(name, &self.issuer, self.certificate.validity, now)
        })
    }

    #[cfg(test)]
    pub(crate) const fn cache(&self) -> &Cache {
        &self.cache
    }
}

impl fmt::Debug for Authority {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Authority")
            .field("name", &self.name())
            .field("fingerprint", &self.fingerprint())
            .finish_non_exhaustive()
    }
}
