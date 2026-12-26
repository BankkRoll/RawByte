//! The same behavior from every keychain: the one in memory, and the real one on request.
#![allow(
    clippy::print_stdout,
    clippy::unwrap_used,
    reason = "test helpers may fail loudly, and the names allow a check from outside"
)]

use std::{cell::RefCell, sync::Arc, thread};

use rawbyte_keychain::{
    EntryName, Keychain, KeychainError, MAX_VALUE_BYTES, MemoryKeychain, SystemKeychain,
};
use rawbyte_secrets::{AccessLog, AccessReason, Label, Secret};

struct Quiet;

impl AccessLog for Quiet {
    fn record(&self, _: &Label, _: AccessReason) {}
}

#[derive(Default)]
struct Log(RefCell<Vec<AccessReason>>);

impl AccessLog for Log {
    fn record(&self, _: &Label, reason: AccessReason) {
        self.0.borrow_mut().push(reason);
    }
}

fn secret(value: impl Into<Vec<u8>>) -> Secret {
    Secret::new(Label::new("test", "value").unwrap(), value.into())
}

/// Removes the entry when the test ends, also when it fails.
struct Entry<'a> {
    keychain: &'a dyn Keychain,
    name: EntryName,
}

impl<'a> Entry<'a> {
    fn new(keychain: &'a dyn Keychain) -> Self {
        let name = format!("rawbyte-test-{}", uuid::Uuid::now_v7().simple());
        Self {
            keychain,
            name: EntryName::new(&name).unwrap(),
        }
    }
}

impl Drop for Entry<'_> {
    fn drop(&mut self) {
        let _ = self.keychain.remove(&self.name);
        println!("used and removed {}", self.name);
    }
}

fn behaves_like_a_keychain(keychain: &dyn Keychain) {
    let entry = Entry::new(keychain);
    let name = &entry.name;
    assert_eq!(keychain.get(name).unwrap_err(), KeychainError::Missing);
    assert_eq!(keychain.remove(name), Err(KeychainError::Missing));

    let every_byte: Vec<u8> = (0..=255).collect();
    keychain
        .set(name, &secret(every_byte.clone()), &Quiet)
        .unwrap();
    assert!(keychain.get(name).unwrap().matches(&every_byte));

    let largest = vec![0xA5; MAX_VALUE_BYTES];
    keychain
        .set(name, &secret(largest.clone()), &Quiet)
        .unwrap();
    for (value, error) in [
        (vec![1; MAX_VALUE_BYTES + 1], KeychainError::TooLarge),
        (Vec::new(), KeychainError::Empty),
    ] {
        assert_eq!(keychain.set(name, &secret(value), &Quiet), Err(error));
        assert!(
            keychain.get(name).unwrap().matches(&largest),
            "a refused value changed the entry"
        );
    }

    lists(keychain, name, true);
    keychain.remove(name).unwrap();
    assert_eq!(keychain.get(name).unwrap_err(), KeychainError::Missing);
    lists(keychain, name, false);
}

fn lists(keychain: &dyn Keychain, name: &EntryName, expected: bool) {
    match keychain.names() {
        Ok(names) => assert_eq!(names.contains(name), expected),
        // Windows would hand out the values of every program along with the names.
        Err(error) => assert!(
            cfg!(windows) && error == KeychainError::Unavailable,
            "{error}"
        ),
    }
}

#[test]
fn memory_behaves_like_a_keychain() {
    behaves_like_a_keychain(&MemoryKeychain::new());
}

#[test]
#[ignore = "writes one entry to the real keychain of this user and removes it"]
fn the_system_behaves_like_a_keychain() {
    behaves_like_a_keychain(&SystemKeychain::new());
}

#[test]
#[ignore = "writes entries to the real keychain of this user and removes them"]
fn the_system_can_be_used_from_many_threads() {
    let keychain = SystemKeychain::new();
    thread::scope(|scope| {
        for number in 0..8_u8 {
            scope.spawn(move || {
                let entry = Entry::new(&keychain);
                for round in 0..10 {
                    keychain
                        .set(&entry.name, &secret([number, round]), &Quiet)
                        .unwrap();
                    assert!(keychain.get(&entry.name).unwrap().matches(&[number, round]));
                }
            });
        }
    });
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "needs a session without a Secret Service"]
fn a_missing_service_is_reported() {
    let name = EntryName::new("rawbyte-test-missing-service").unwrap();
    assert_eq!(
        SystemKeychain::new().get(&name).unwrap_err(),
        KeychainError::Unavailable
    );
}

#[test]
fn storing_is_recorded_as_a_read_of_the_secret() {
    let keychain = MemoryKeychain::new();
    let log = Log::default();
    keychain
        .set(&EntryName::new("token").unwrap(), &secret("hunter2"), &log)
        .unwrap();
    assert_eq!(log.0.into_inner(), [AccessReason::Store]);
}

#[test]
fn a_locked_refusing_or_missing_keychain_is_told_apart() {
    let keychain = MemoryKeychain::new();
    let name = EntryName::new("token").unwrap();
    keychain.set(&name, &secret("hunter2"), &Quiet).unwrap();
    for failure in [
        KeychainError::Locked,
        KeychainError::Denied,
        KeychainError::Unavailable,
        KeychainError::Other { code: Some(5) },
    ] {
        keychain.fail_with(Some(failure));
        assert_eq!(keychain.get(&name).unwrap_err(), failure);
        assert_eq!(keychain.set(&name, &secret("x"), &Quiet), Err(failure));
        assert_eq!(keychain.remove(&name), Err(failure));
    }
    keychain.fail_with(None);
    assert!(keychain.get(&name).unwrap().matches(b"hunter2"));
}

#[test]
fn nothing_prints_the_value() {
    let keychain = Arc::new(MemoryKeychain::new());
    let name = EntryName::new("token").unwrap();
    keychain.set(&name, &secret("hunter2"), &Quiet).unwrap();
    let text = format!("{keychain:?} {:#?} {:?}", keychain, keychain.get(&name));
    for form in ["hunter2", "104, 117", "68756e74"] {
        assert!(!text.contains(form), "{text}");
    }
}
