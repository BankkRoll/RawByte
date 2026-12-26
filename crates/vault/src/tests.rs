use std::{
    cell::Cell,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

use proptest::prelude::*;
use rawbyte_keychain::{EntryName, Keychain, KeychainError, MAX_VALUE_BYTES};
use rawbyte_secrets::{AccessLog, AccessReason, Label, Secret};

use crate::{Vault, VaultError, entries::Entries};

#[derive(Default)]
struct Log(Cell<usize>);

impl AccessLog for Log {
    fn record(&self, _: &Label, _: AccessReason) {
        self.0.update(|count| count.saturating_add(1));
    }
}

fn secret(value: &[u8]) -> Secret {
    Secret::new(Label::new("test", "value").unwrap(), value.to_vec())
}

fn name(text: &str) -> EntryName {
    EntryName::new(text).unwrap()
}

fn passphrase() -> Secret {
    secret(b"correct horse battery")
}

fn value(vault: &Vault, entry: &str) -> Result<Vec<u8>, KeychainError> {
    let secret = vault.get(&name(entry))?;
    Ok(secret.expose(AccessReason::Send, &Log::default(), <[u8]>::to_vec))
}

fn vault() -> (tempfile::TempDir, PathBuf, Vault) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("vault");
    let vault = Vault::create(&path, &passphrase(), &Log::default()).unwrap();
    (folder, path, vault)
}

fn reopened(path: &Path) -> Vault {
    let vault = Vault::open(path).unwrap();
    vault.unlock(&passphrase(), &Log::default()).unwrap();
    vault
}

#[test]
fn values_survive_a_restart() {
    let (_folder, path, vault) = vault();
    let log = Log::default();
    vault.set(&name("a"), &secret(b"first"), &log).unwrap();
    vault
        .set(&name("b"), &secret(&[7; MAX_VALUE_BYTES]), &log)
        .unwrap();
    vault.set(&name("a"), &secret(b"second"), &log).unwrap();
    assert_eq!(log.0.get(), 3, "every read of a secret is recorded");
    drop(vault);

    let vault = reopened(&path);
    assert_eq!(value(&vault, "a").unwrap(), b"second");
    assert_eq!(value(&vault, "b").unwrap(), [7; MAX_VALUE_BYTES]);
    assert_eq!(
        vault.get(&name("a")).unwrap().label().to_string(),
        "{{keychain.a}}"
    );
    vault.remove(&name("a")).unwrap();
    assert_eq!(vault.remove(&name("a")), Err(KeychainError::Missing));
    assert_eq!(value(&vault, "a"), Err(KeychainError::Missing));
}

#[test]
fn refuses_empty_and_large_values() {
    let (_folder, _, vault) = vault();
    let log = Log::default();
    assert_eq!(
        vault.set(&name("a"), &secret(b""), &log),
        Err(KeychainError::Empty)
    );
    assert_eq!(
        vault.set(&name("a"), &secret(&[1; MAX_VALUE_BYTES + 1]), &log),
        Err(KeychainError::TooLarge)
    );
}

#[test]
fn names_are_listed_without_reading_a_value() {
    let (_folder, _, vault) = vault();
    let log = Log::default();
    assert_eq!(vault.names().unwrap(), []);
    vault.set(&name("b"), &secret(b"two"), &log).unwrap();
    vault.set(&name("a"), &secret(b"one"), &log).unwrap();
    assert_eq!(vault.names().unwrap(), [name("a"), name("b")]);
    assert_eq!(value(&vault, "a").unwrap(), b"one", "listing keeps entries");
    vault.remove(&name("a")).unwrap();
    assert_eq!(vault.names().unwrap(), [name("b")]);
}

#[test]
fn a_locked_vault_gives_nothing() {
    let (_folder, path, vault) = vault();
    let log = Log::default();
    vault.set(&name("a"), &secret(b"one"), &log).unwrap();
    assert!(vault.status().is_unlocked);
    vault.lock();
    assert!(!vault.status().is_unlocked);
    assert_eq!(vault.status().path, path);
    assert_eq!(value(&vault, "a"), Err(KeychainError::Locked));
    assert_eq!(
        vault.set(&name("a"), &secret(b"x"), &log),
        Err(KeychainError::Locked)
    );
    assert_eq!(vault.remove(&name("a")), Err(KeychainError::Locked));
    assert_eq!(vault.names(), Err(KeychainError::Locked));
    assert!(matches!(
        vault.unlock(&secret(b"wrong horse battery"), &log),
        Err(VaultError::WrongPassphrase)
    ));
    assert_eq!(value(&vault, "a"), Err(KeychainError::Locked));
    vault.unlock(&passphrase(), &log).unwrap();
    assert_eq!(value(&vault, "a").unwrap(), b"one");
}

#[test]
fn the_vault_is_never_made_or_replaced_by_accident() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("vault");
    let log = Log::default();
    assert!(matches!(Vault::open(&path), Err(VaultError::Missing)));
    let vault = Vault::create(&path, &passphrase(), &log).unwrap();
    assert!(matches!(
        Vault::create(&path, &passphrase(), &log),
        Err(VaultError::AlreadyExists)
    ));
    fs::remove_file(&path).unwrap();
    assert_eq!(
        vault.set(&name("a"), &secret(b"x"), &log),
        Err(KeychainError::Unavailable)
    );
    assert!(!path.exists());
}

#[test]
fn weak_or_invalid_passphrases_are_refused() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("vault");
    for text in [
        &b""[..],
        b"eleven char",
        b"\xff\xfe\xfd\xfc\xff\xfe\xfd\xfc\xff\xfe\xfd\xfc",
        &[b'a'; 1025],
    ] {
        assert!(matches!(
            Vault::create(&path, &secret(text), &Log::default()),
            Err(VaultError::InvalidPassphrase(_))
        ));
    }
    assert!(!path.exists());
}

#[test]
fn a_new_passphrase_replaces_the_old_one() {
    let (_folder, path, vault) = vault();
    let log = Log::default();
    vault.set(&name("a"), &secret(b"one"), &log).unwrap();
    let other = reopened(&path);
    let new = secret(b"another long passphrase");
    assert!(matches!(
        vault.change_passphrase(&new, &new, &log),
        Err(VaultError::WrongPassphrase)
    ));
    vault.change_passphrase(&passphrase(), &new, &log).unwrap();
    assert_eq!(value(&vault, "a").unwrap(), b"one");
    assert_eq!(
        value(&other, "a"),
        Err(KeychainError::Locked),
        "its key is old"
    );
    assert!(!other.status().is_unlocked);
    assert!(matches!(
        other.unlock(&passphrase(), &log),
        Err(VaultError::WrongPassphrase)
    ));
    other.unlock(&new, &log).unwrap();
    assert_eq!(value(&other, "a").unwrap(), b"one");
}

#[test]
fn every_changed_byte_and_every_shorter_file_is_refused() {
    let (_folder, path, vault) = vault();
    vault
        .set(&name("a"), &secret(b"one"), &Log::default())
        .unwrap();
    let good = fs::read(&path).unwrap();
    for place in 0..good.len() {
        let mut changed = good.clone();
        changed[place] ^= 1;
        fs::write(&path, &changed).unwrap();
        // A change of the header looks like another passphrase, which locks the vault.
        assert!(value(&vault, "a").is_err(), "byte {place}");
        fs::write(&path, &good).unwrap();
        if !vault.status().is_unlocked {
            assert!(place < 60, "byte {place} is not in the header");
            vault.unlock(&passphrase(), &Log::default()).unwrap();
        }
    }
    for size in 0..good.len() {
        fs::write(&path, &good[..size]).unwrap();
        assert!(value(&vault, "a").is_err(), "{size} bytes");
        assert!(vault.unlock(&passphrase(), &Log::default()).is_err());
    }
    fs::write(&path, [&good[..], b"x"].concat()).unwrap();
    assert!(value(&vault, "a").is_err());
}

#[test]
fn a_changed_header_cannot_unlock() {
    let (_folder, path, _) = vault();
    let good = fs::read(&path).unwrap();
    // Every parameter byte, with the right passphrase: either refused limits or another key.
    for place in 16..60 {
        let mut changed = good.clone();
        changed[place] ^= 1;
        fs::write(&path, &changed).unwrap();
        let vault = Vault::open(&path).unwrap();
        assert!(vault.unlock(&passphrase(), &Log::default()).is_err());
    }
}

#[test]
fn nothing_readable_is_on_the_disk() {
    let (folder, _, vault) = vault();
    vault
        .set(
            &name("needle-name"),
            &secret(b"needle-value"),
            &Log::default(),
        )
        .unwrap();
    for entry in fs::read_dir(folder.path()).unwrap() {
        let content = fs::read(entry.unwrap().path()).unwrap();
        assert!(!content.windows(6).any(|part| part == b"needle"));
    }
}

#[test]
fn each_version_of_the_file_uses_another_key() {
    let (_folder, path, vault) = vault();
    let log = Log::default();
    vault.set(&name("a"), &secret(b"same"), &log).unwrap();
    let first = fs::read(&path).unwrap();
    vault.set(&name("a"), &secret(b"same"), &log).unwrap();
    let second = fs::read(&path).unwrap();
    assert_eq!(first[..60], second[..60]);
    assert_ne!(first[60..92], second[60..92]);
    assert_ne!(first[92..], second[92..]);
}

#[test]
fn programs_do_not_lose_each_others_entries() {
    let (_folder, path, _) = vault();
    std::thread::scope(|scope| {
        for writer in 0..4 {
            let path = &path;
            scope.spawn(move || {
                let vault = reopened(path);
                for number in 0..10 {
                    let entry = name(&format!("w{writer}-{number}"));
                    vault.set(&entry, &secret(b"x"), &Log::default()).unwrap();
                }
            });
        }
    });
    let vault = reopened(&path);
    for writer in 0..4 {
        for number in 0..10 {
            assert_eq!(value(&vault, &format!("w{writer}-{number}")).unwrap(), b"x");
        }
    }
}

#[test]
fn a_folder_in_its_place_is_refused() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("vault");
    fs::create_dir(&path).unwrap();
    assert!(matches!(Vault::open(&path), Err(VaultError::Io(_))));
    assert!(Vault::create(&path, &passphrase(), &Log::default()).is_err());
}

#[cfg(unix)]
#[test]
fn only_the_user_can_read_the_file_and_links_are_refused() {
    use std::os::unix::fs::{MetadataExt, symlink};

    let (folder, path, vault) = vault();
    vault
        .set(&name("a"), &secret(b"x"), &Log::default())
        .unwrap();
    for file in [path.clone(), folder.path().join("vault.lock")] {
        assert_eq!(fs::metadata(file).unwrap().mode() & 0o777, 0o600);
    }
    let link = folder.path().join("link");
    symlink(&path, &link).unwrap();
    assert!(Vault::open(&link).is_err());
}

const HELPER: &str = "RAWBYTE_VAULT_KILL_TEST";

/// Not a test of its own: the process that `survives_being_killed` ends.
#[test]
#[ignore = "started by another test"]
fn writes_until_it_is_killed() {
    let Ok(path) = std::env::var(HELPER) else {
        return;
    };
    let vault = reopened(Path::new(&path));
    for number in 0..u64::MAX {
        let content = secret(&number.to_le_bytes().repeat(200));
        vault
            .set(&name("counter"), &content, &Log::default())
            .unwrap();
    }
}

#[test]
fn survives_being_killed() {
    let (folder, path, vault) = vault();
    vault
        .set(&name("counter"), &secret(&[0; 1600]), &Log::default())
        .unwrap();
    for round in 0..12 {
        let mut process = Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "tests::writes_until_it_is_killed"])
            .env(HELPER, &path)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        // It writes from the first change of the file on.
        let before = fs::read(&path).unwrap();
        while fs::read(&path).is_ok_and(|now| now == before) {
            assert!(process.try_wait().unwrap().is_none(), "the writer ended");
            std::thread::sleep(Duration::from_millis(1));
        }
        std::thread::sleep(Duration::from_micros(round * 700));
        process.kill().unwrap();
        process.wait().unwrap();
        let content = value(&reopened(&path), "counter").unwrap();
        assert!(content.chunks(8).all(|part| part == &content[..8]));
    }
    vault
        .set(&name("last"), &secret(b"x"), &Log::default())
        .unwrap();
    assert!(!folder.path().join("vault.new").exists());
}

proptest! {
    #[test]
    fn entries_round_trip(
        values in prop::collection::btree_map("[a-z][a-z0-9_-]{0,63}", prop::collection::vec(any::<u8>(), 1..300), 0..12)
    ) {
        let mut entries = Entries::default();
        for (key, value) in &values {
            entries.insert(&name(key), value);
        }
        let mut read = Entries::read(&entries.to_bytes()).unwrap();
        for (key, value) in &values {
            let read = read.take(&name(key)).unwrap();
            prop_assert_eq!(&*read, value);
        }
    }

    #[test]
    fn reading_entries_never_panics(bytes in prop::collection::vec(any::<u8>(), 0..300)) {
        let _ = Entries::read(&bytes);
    }
}
