use std::{
    sync::{
        Arc, Barrier,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

use rawbyte_core::Timestamp;

use super::{authority, in_days, name};
use crate::{
    IssueError,
    cache::{CAPACITY, Cache},
    certificate::{Leaf, Validity},
};

/// A leaf that costs almost nothing to make, for tests that need very many.
fn cheap(authority: &crate::Authority) -> impl Fn() -> Result<Leaf, IssueError> + Sync {
    let certified = authority.issue(&name("template.example")).unwrap();
    let usable = Validity {
        from: in_days(-1),
        until: in_days(1),
    };
    move || {
        Ok(Leaf {
            certified: Arc::clone(&certified),
            usable,
        })
    }
}

#[test]
fn a_leaf_is_used_again_until_a_day_before_it_expires() {
    let authority = authority();
    let host = name("example.com");
    let first = authority.issue_at(&host, in_days(0)).unwrap();
    let later = authority.issue_at(&host, in_days(5)).unwrap();
    assert!(Arc::ptr_eq(&first, &later));
    let renewed = authority.issue_at(&host, in_days(6)).unwrap();
    assert!(!Arc::ptr_eq(&first, &renewed));
    assert_eq!(authority.cache().sizes(), (1, 0));
}

#[test]
fn many_connections_to_one_host_cause_one_key() {
    let cache = Cache::default();
    let authority = authority();
    let make = cheap(&authority);
    let count = AtomicUsize::new(0);
    let start = Barrier::new(32);
    thread::scope(|scope| {
        for _ in 0..32 {
            scope.spawn(|| {
                start.wait();
                cache
                    .get(&name("example.com"), Timestamp::now(), || {
                        count.fetch_add(1, Ordering::SeqCst);
                        thread::sleep(Duration::from_millis(50));
                        make()
                    })
                    .unwrap();
            });
        }
    });
    assert_eq!(count.load(Ordering::SeqCst), 1);
    assert_eq!(cache.sizes(), (1, 0));
}

#[test]
fn a_flood_of_names_stays_within_the_limit_and_keeps_names_in_use() {
    let cache = Cache::default();
    let authority = authority();
    let make = cheap(&authority);
    let now = Timestamp::now();
    let busy = name("busy.example");
    let first = cache.get(&busy, now, &make).unwrap();
    thread::scope(|scope| {
        for thread in 0..4 {
            let (cache, make) = (&cache, &make);
            scope.spawn(move || {
                for number in 0..5_000 {
                    let random = name(&format!("n{number}.t{thread}.example"));
                    cache.get(&random, now, make).unwrap();
                    assert!(cache.sizes().0 <= CAPACITY);
                }
            });
        }
    });
    assert!(cache.sizes().0 <= CAPACITY);
    assert_eq!(cache.sizes().1, 0);

    for number in 0..5_000 {
        let random = name(&format!("m{number}.example"));
        cache.get(&random, now, &make).unwrap();
        if number == 0 {
            cache.get(&busy, now, &make).unwrap();
        }
        if number > 0 && number % 100 == 0 {
            let found = cache.get(&busy, now, || Err(IssueError::Cryptography));
            assert!(found.is_ok(), "a name in use was dropped");
        }
    }
    drop(first);
}

#[test]
fn a_slow_name_does_not_hold_up_another_one() {
    let cache = Cache::default();
    let authority = authority();
    let make = cheap(&authority);
    let (started, done) = (Barrier::new(2), Barrier::new(2));
    thread::scope(|scope| {
        scope.spawn(|| {
            cache.get(&name("slow.example"), Timestamp::now(), || {
                started.wait();
                done.wait();
                make()
            })
        });
        started.wait();
        // This would never return if the lock were held while a leaf is made.
        for number in 0..2 * CAPACITY {
            let other = name(&format!("n{number}.example"));
            cache.get(&other, Timestamp::now(), &make).unwrap();
        }
        assert_eq!(cache.sizes().1, 1, "the flood pushed out unfinished work");
        done.wait();
    });
}

#[test]
fn a_failure_is_not_remembered() {
    let cache = Cache::default();
    let authority = authority();
    let host = name("example.com");
    let failed = cache.get(&host, Timestamp::now(), || Err(IssueError::Cryptography));
    assert_eq!(failed.err(), Some(IssueError::Cryptography));
    assert_eq!(cache.sizes(), (0, 0));
    cache
        .get(&host, Timestamp::now(), cheap(&authority))
        .unwrap();
}

#[test]
fn many_threads_issue_real_certificates_together() {
    let authority = authority();
    thread::scope(|scope| {
        for thread in 0..8 {
            let authority = &authority;
            scope.spawn(move || {
                for number in 0..50 {
                    let host = name(&format!("n{}.example", (number + thread) % 20));
                    assert_eq!(authority.issue(&host).unwrap().cert.len(), 1);
                }
            });
        }
    });
    assert_eq!(authority.cache().sizes(), (20, 0));
}
