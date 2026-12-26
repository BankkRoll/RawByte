use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Barrier,
    thread,
    time::Duration,
};

use rawbyte_keychain::KeychainError;
use rawbyte_secrets::{AccessLog, AccessReason, Label, Secret};

use super::{Install, Keys, Quiet, in_days};
use crate::{Authority, KeyStore, KeyStoreError, OpenError, folder::Folder};

const CURRENT: &str = "authority.der";
const UNFINISHED: &str = "authority.new.der";

#[test]
fn the_same_authority_is_opened_again() {
    let install = Install::new();
    let first = install.open().unwrap();
    let second = install.open().unwrap();
    assert_eq!(first.fingerprint(), second.fingerprint());
    assert_eq!(first.name(), second.name());
}

#[test]
fn every_install_gets_its_own_authority() {
    let (first, second) = (Install::new(), Install::new());
    let (one, two) = (first.open().unwrap(), second.open().unwrap());
    assert_ne!(first.keys.value(), second.keys.value());
    assert_ne!(one.fingerprint(), two.fingerprint());
    assert_ne!(one.name(), two.name());
}

/// Checks that opening fails, changes nothing, and that an explicit replacement works.
fn is_reported_and_kept(install: &Install, expected: fn(&OpenError) -> bool) {
    let before = (
        fs::read(install.path().join(CURRENT)).ok(),
        install.keys.load().unwrap().is_some(),
    );
    for _ in 0..2 {
        let error = install.open().unwrap_err();
        assert!(expected(&error), "{error:?}");
        assert!(error.needs_replacement());
    }
    let after = (
        fs::read(install.path().join(CURRENT)).ok(),
        install.keys.load().unwrap().is_some(),
    );
    assert_eq!(before, after, "opening changed something");

    let replaced = Authority::replace(install.path(), &install.keys, &Quiet).unwrap();
    assert_eq!(replaced.previous, before.0);
    assert_eq!(
        install.open().unwrap().fingerprint(),
        replaced.authority.fingerprint()
    );
}

#[test]
fn looking_creates_nothing_and_finds_the_same_authority() {
    let install = Install::new();
    let folder = install.path().join("authority");
    let open = || Authority::open(&folder, &install.keys, &Quiet);
    assert!(open().unwrap().is_none());
    assert!(Authority::fingerprint_in(&folder).unwrap().is_none());
    assert!(!folder.exists());
    install.keys.keychain.fail_with(Some(KeychainError::Locked));
    assert!(matches!(open(), Err(OpenError::KeyStore(_))));
    install.keys.keychain.fail_with(None);
    let created = Authority::open_or_create(&folder, &install.keys, &Quiet).unwrap();
    let found = open().unwrap().unwrap();
    assert_eq!(found.fingerprint(), created.fingerprint());
    install.keys.keychain.fail_with(Some(KeychainError::Locked));
    let known = Authority::fingerprint_in(&folder).unwrap();
    assert_eq!(known, Some(created.fingerprint()));
    install.keys.keychain.fail_with(None);
    // The key alone is no first use either.
    std::fs::remove_dir_all(&folder).unwrap();
    assert!(matches!(open(), Err(OpenError::CertificateMissing)));
}

#[test]
fn a_missing_key_is_reported() {
    let install = Install::new();
    install.open().unwrap();
    install.keys.remove().unwrap();
    is_reported_and_kept(&install, |error| matches!(error, OpenError::KeyMissing));
}

#[test]
fn a_damaged_key_is_reported() {
    let install = Install::new();
    install.open().unwrap();
    install.keys.put(b"not a key");
    is_reported_and_kept(&install, |error| matches!(error, OpenError::KeyDamaged));
}

#[test]
fn a_missing_certificate_is_reported() {
    let install = Install::new();
    install.open().unwrap();
    fs::remove_file(install.path().join(CURRENT)).unwrap();
    is_reported_and_kept(&install, |error| {
        matches!(error, OpenError::CertificateMissing)
    });
}

#[test]
fn the_key_of_another_authority_is_reported() {
    let (install, other) = (Install::new(), Install::new());
    install.open().unwrap();
    other.open().unwrap();
    install.keys.put(&other.keys.value());
    is_reported_and_kept(&install, |error| matches!(error, OpenError::Mismatch));
}

#[test]
fn a_certificate_changed_anywhere_is_never_accepted() {
    let install = Install::new();
    install.open().unwrap();
    let path = install.path().join(CURRENT);
    let good = fs::read(&path).unwrap();
    for position in (0..good.len()).step_by(50) {
        let mut changed = good.clone();
        changed[position] ^= 1;
        fs::write(&path, &changed).unwrap();
        let error = install.open().unwrap_err();
        assert!(
            matches!(error, OpenError::CertificateDamaged | OpenError::Mismatch),
            "byte {position}: {error:?}"
        );
    }
    for changed in [
        Vec::new(),
        good[..good.len() - 1].to_vec(),
        [good.as_slice(), b"x"].concat(),
        vec![0x30; 1024 * 1024],
    ] {
        fs::write(&path, &changed).unwrap();
        assert!(matches!(
            install.open().unwrap_err(),
            OpenError::CertificateDamaged
        ));
    }
    fs::write(&path, b"damaged").unwrap();
    is_reported_and_kept(&install, |error| {
        matches!(error, OpenError::CertificateDamaged)
    });
}

#[test]
fn a_locked_or_refusing_keychain_never_leads_to_a_new_authority() {
    let install = Install::new();
    let authority = install.open().unwrap();
    for failure in [
        KeychainError::Locked,
        KeychainError::Denied,
        KeychainError::Unavailable,
    ] {
        install.keys.keychain.fail_with(Some(failure));
        let error = install.open().unwrap_err();
        assert!(!error.needs_replacement());
        let OpenError::KeyStore(cause) = error else {
            panic!("{error:?}");
        };
        assert_eq!(cause.downcast_ref::<KeychainError>(), Some(&failure));
    }
    install.keys.keychain.fail_with(None);
    assert_eq!(
        install.open().unwrap().fingerprint(),
        authority.fingerprint()
    );
}

#[test]
fn without_a_keychain_nothing_is_created() {
    let install = Install::new();
    install
        .keys
        .keychain
        .fail_with(Some(KeychainError::Unavailable));
    assert!(matches!(
        install.open().unwrap_err(),
        OpenError::KeyStore(_)
    ));
    assert!(!install.path().join(CURRENT).exists());
}

/// Fails, or loses the value, at one chosen step.
struct Unreliable<'a> {
    keys: &'a Keys,
    stores: bool,
    reports: bool,
}

impl KeyStore for Unreliable<'_> {
    fn load(&self) -> Result<Option<Secret>, KeyStoreError> {
        self.keys.load()
    }

    fn save(&self, key: &Secret, log: &dyn AccessLog) -> Result<(), KeyStoreError> {
        if self.stores {
            self.keys.save(key, log)?;
        }
        if self.reports {
            return Err(KeychainError::Other { code: None }.into());
        }
        Ok(())
    }

    fn remove(&self) -> Result<(), KeyStoreError> {
        self.keys.remove()
    }
}

#[test]
fn an_interrupted_creation_is_finished_or_started_again() {
    for stores in [true, false] {
        let install = Install::new();
        let keys = Unreliable {
            keys: &install.keys,
            stores,
            reports: true,
        };
        Authority::open_or_create(install.path(), &keys, &Quiet).unwrap_err();
        assert!(!install.path().join(CURRENT).exists());
        let unfinished = fs::read(install.path().join(UNFINISHED)).unwrap();

        let authority = install.open().unwrap();
        let is_same = authority.certificate_der().as_ref() == unfinished;
        assert_eq!(is_same, stores);
        assert!(!install.path().join(UNFINISHED).exists());
        assert_eq!(
            install.open().unwrap().fingerprint(),
            authority.fingerprint()
        );
    }
}

#[test]
fn a_keychain_that_loses_the_key_is_noticed() {
    let install = Install::new();
    let keys = Unreliable {
        keys: &install.keys,
        stores: false,
        reports: false,
    };
    let error = Authority::open_or_create(install.path(), &keys, &Quiet).unwrap_err();
    assert!(matches!(error, OpenError::NotStored), "{error:?}");
    assert!(!install.path().join(CURRENT).exists());
}

#[test]
fn an_interrupted_replacement_keeps_exactly_one_authority() {
    for stores in [true, false] {
        let install = Install::new();
        let old = install.open().unwrap();
        let keys = Unreliable {
            keys: &install.keys,
            stores,
            reports: true,
        };
        Authority::replace(install.path(), &keys, &Quiet).unwrap_err();
        let authority = install.open().unwrap();
        assert_eq!(authority.fingerprint() == old.fingerprint(), !stores);
        assert!(!install.path().join(UNFINISHED).exists());
    }
}

#[test]
fn an_unfinished_certificate_of_someone_else_is_not_used() {
    let (install, other) = (Install::new(), Install::new());
    install.open().unwrap();
    let foreign = other.open().unwrap();
    fs::remove_file(install.path().join(CURRENT)).unwrap();
    fs::write(install.path().join(UNFINISHED), foreign.certificate_der()).unwrap();
    is_reported_and_kept(&install, |error| {
        matches!(error, OpenError::CertificateMissing)
    });
}

#[test]
fn an_expired_authority_is_reported_and_kept() {
    let install = Install::new();
    install.open_at(in_days(-731)).unwrap();
    is_reported_and_kept(&install, |error| matches!(error, OpenError::Expired));
}

#[test]
fn removal_leaves_nothing_and_can_be_repeated() {
    let install = Install::new();
    let old = install.open().unwrap();
    for _ in 0..2 {
        Authority::remove(install.path(), &install.keys).unwrap();
        assert!(install.keys.load().unwrap().is_none());
        assert!(!install.path().join(CURRENT).exists());
    }
    assert_ne!(install.open().unwrap().fingerprint(), old.fingerprint());
}

#[test]
fn a_folder_in_use_is_reported_after_a_while() {
    let install = Install::new();
    let held = Folder::lock(install.path(), Duration::ZERO).unwrap();
    assert!(matches!(
        install.open_at(in_days(0)).unwrap_err(),
        OpenError::Busy
    ));
    drop(held);
    install.open_at(in_days(0)).unwrap();
}

#[test]
fn a_huge_file_is_not_read_completely() {
    let install = Install::new();
    fs::write(install.path().join(CURRENT), vec![0x30; 1024 * 1024]).unwrap();
    let folder = Folder::lock(install.path(), Duration::ZERO).unwrap();
    assert_eq!(folder.current().unwrap().unwrap().len(), 16 * 1024);
}

#[test]
fn threads_that_start_at_once_get_one_authority() {
    for _ in 0..10 {
        let install = Install::new();
        let start = Barrier::new(8);
        let mut fingerprints: Vec<_> = thread::scope(|scope| {
            let threads: Vec<_> = (0..8)
                .map(|_| {
                    scope.spawn(|| {
                        start.wait();
                        install.open().unwrap().fingerprint()
                    })
                })
                .collect();
            threads
                .into_iter()
                .map(|thread| thread.join().unwrap())
                .collect()
        });
        fingerprints.dedup();
        assert_eq!(fingerprints.len(), 1);
    }
}

/// Shares a key between processes. Only this test may keep a key in a file.
struct TestFile(PathBuf);

impl KeyStore for TestFile {
    fn load(&self) -> Result<Option<Secret>, KeyStoreError> {
        let label = Label::new("test", "key").unwrap();
        // Gives another process time to come in between.
        let value = fs::read(&self.0).ok();
        thread::sleep(Duration::from_millis(30));
        Ok(value.map(|value| Secret::new(label, value)))
    }

    fn save(&self, key: &Secret, log: &dyn AccessLog) -> Result<(), KeyStoreError> {
        key.expose(AccessReason::Store, log, |value| fs::write(&self.0, value))?;
        Ok(())
    }

    fn remove(&self) -> Result<(), KeyStoreError> {
        Ok(fs::remove_file(&self.0)?)
    }
}

const SHARED: &str = "RAWBYTE_TEST_AUTHORITY_FOLDER";

fn open_shared(folder: &Path) -> String {
    let keys = TestFile(folder.join("test-key"));
    Authority::open_or_create(&folder.join("public"), &keys, &Quiet)
        .unwrap()
        .fingerprint()
        .to_string()
}

#[test]
#[ignore = "a helper process of the test below"]
fn open_in_a_process_of_its_own() {
    if let Some(folder) = env::var_os(SHARED) {
        println!("opened={}", open_shared(Path::new(&folder)));
    }
}

#[test]
fn processes_that_start_at_once_get_one_authority() {
    let folder = tempfile::tempdir().unwrap();
    let children: Vec<_> = (0..6)
        .map(|_| {
            Command::new(env::current_exe().unwrap())
                .args(["--ignored", "--exact", "--nocapture"])
                .arg("tests::opening::open_in_a_process_of_its_own")
                .env(SHARED, folder.path())
                .stdout(std::process::Stdio::piped())
                .spawn()
                .unwrap()
        })
        .collect();
    let opened: Vec<String> = children
        .into_iter()
        .map(|child| {
            let output = String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap();
            let (_, rest) = output.split_once("opened=").unwrap();
            rest.lines().next().unwrap().to_owned()
        })
        .collect();
    let expected = open_shared(folder.path());
    assert_eq!(opened, vec![expected; 6]);
}
