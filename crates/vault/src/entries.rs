//! The decrypted content of a vault. It is wiped when dropped.

use std::collections::BTreeMap;

use rawbyte_keychain::{EntryName, MAX_VALUE_BYTES};
use zeroize::Zeroizing;

use crate::VaultError;

#[derive(Default)]
pub(crate) struct Entries(BTreeMap<EntryName, Zeroizing<Vec<u8>>>);

impl Entries {
    pub(crate) fn insert(&mut self, name: &EntryName, value: &[u8]) {
        self.0.insert(name.clone(), Zeroizing::new(value.to_vec()));
    }

    pub(crate) fn take(&mut self, name: &EntryName) -> Option<Zeroizing<Vec<u8>>> {
        self.0.remove(name)
    }

    pub(crate) fn names(&self) -> Vec<EntryName> {
        self.0.keys().cloned().collect()
    }

    pub(crate) fn to_bytes(&self) -> Zeroizing<Vec<u8>> {
        // Growing would leave copies behind that nobody wipes.
        let size = self.0.iter().fold(0_usize, |size, (name, value)| {
            size.saturating_add(name.as_str().len())
                .saturating_add(value.len())
                .saturating_add(3)
        });
        let mut bytes = Zeroizing::new(Vec::with_capacity(size));
        for (name, value) in &self.0 {
            // Both limits are checked before anything gets here.
            bytes.push(u8::try_from(name.as_str().len()).unwrap_or(u8::MAX));
            bytes.extend_from_slice(name.as_str().as_bytes());
            bytes.extend_from_slice(&u16::try_from(value.len()).unwrap_or(u16::MAX).to_le_bytes());
            bytes.extend_from_slice(value);
        }
        bytes
    }

    pub(crate) fn read(bytes: &[u8]) -> Result<Self, VaultError> {
        let mut entries = Self::default();
        let mut rest = bytes;
        while !rest.is_empty() {
            let entry = read_one(&mut rest).ok_or(VaultError::Damaged)?;
            if entries.0.insert(entry.0, entry.1).is_some() {
                return Err(VaultError::Damaged);
            }
        }
        Ok(entries)
    }
}

fn read_one(rest: &mut &[u8]) -> Option<(EntryName, Zeroizing<Vec<u8>>)> {
    let size = usize::from(*rest.split_off_first()?);
    let name = std::str::from_utf8(rest.split_off(..size)?).ok()?;
    let name = EntryName::new(name).ok()?;
    let size = u16::from_le_bytes(rest.split_off(..2)?.try_into().ok()?);
    let value = rest.split_off(..usize::from(size))?;
    (!value.is_empty() && value.len() <= MAX_VALUE_BYTES)
        .then(|| (name, Zeroizing::new(value.to_vec())))
}
