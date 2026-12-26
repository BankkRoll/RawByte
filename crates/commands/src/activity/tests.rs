use std::{
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

use rawbyte_core::{
    Actor, PermissionClass, Risk, Timestamp,
    id::{ActionId, ProjectId, RunId},
};

use super::{
    ChainError, Entry, EntryHash, Head, MAX_MISSED, Phase, REFUSAL_WINDOW, Record, Recorder,
    Verdict, Verified, Verifier,
};
use crate::{
    Redacted, lock,
    testing::{MemorySink, redactor},
};

fn record(project: ProjectId, phase: Phase, action: ActionId) -> Record {
    Record {
        phase,
        action,
        time: Timestamp::now(),
        actor: Actor::User,
        project,
        run: None,
        job: RunId::new(),
        operation: None,
        command: "test.send",
        class: PermissionClass::Send,
        risk: Risk::Low,
        effect: Some("send_read"),
        targets: Vec::new(),
        target_count: 0,
        identity: None,
        summary: Redacted::new(&redactor(), project, "Send.").unwrap(),
        decision: Verdict::Allowed,
        approval: None,
        rule: None,
        result: None,
        not_listed: 0,
    }
}

fn recorder(sink: &Arc<MemorySink>) -> Recorder {
    Recorder::new(Arc::<MemorySink>::clone(sink), Duration::from_secs(5))
}

async fn chain(length: usize) -> (ProjectId, Vec<Entry>) {
    let sink = Arc::new(MemorySink::default());
    let recorder = recorder(&sink);
    let project = ProjectId::new();
    for _ in 0..length {
        recorder
            .write(record(project, Phase::Completed, ActionId::new()))
            .await
            .unwrap();
    }
    let entries = crate::lock(&sink.entries).clone();
    (project, entries)
}

fn verify(
    project: ProjectId,
    entries: &[Entry],
    trusted: Option<Head>,
) -> Result<Verified, ChainError> {
    let mut verifier = Verifier::new(project, trusted);
    for entry in entries {
        verifier.push(entry)?;
    }
    verifier.finish()
}

fn head(entry: &Entry) -> Head {
    Head {
        sequence: entry.sequence,
        hash: entry.hash,
    }
}

#[tokio::test]
async fn an_untouched_chain_is_valid() {
    let (project, entries) = chain(5).await;
    let last = head(&entries[4]);
    assert_eq!(entries[0].sequence, 1);
    assert_eq!(verify(project, &entries, Some(last)).unwrap().head, last);
    // A trusted head may be older than the record, for example after a crash.
    assert!(verify(project, &entries, Some(head(&entries[2]))).is_ok());
    assert!(verify(project, &[], None).is_ok());
}

#[tokio::test]
async fn every_edit_is_found() {
    let (project, entries) = chain(3).await;
    let edits: [fn(&mut Entry); 8] = [
        |entry| entry.body = entry.body.replace("test.send", "test.read"),
        |entry| entry.body.push(' '),
        |entry| entry.command.push('x'),
        |entry| entry.action = ActionId::new(),
        |entry| entry.time = Timestamp::from_millis(1),
        |entry| entry.project = ProjectId::new(),
        |entry| entry.previous = EntryHash::from_bytes([0; 32]),
        |entry| entry.hash = EntryHash::from_bytes([0; 32]),
    ];
    for (number, edit) in edits.iter().enumerate() {
        for position in 0..entries.len() {
            let mut damaged = entries.clone();
            edit(&mut damaged[position]);
            assert!(
                verify(project, &damaged, None).is_err(),
                "edit {number} of entry {position} was missed"
            );
        }
    }
}

#[tokio::test]
async fn removed_repeated_and_moved_entries_are_found() {
    let (project, entries) = chain(4).await;
    let without = |position: usize| {
        let mut left = entries.clone();
        left.remove(position);
        left
    };
    for position in 0..3 {
        assert!(matches!(
            verify(project, &without(position), None),
            Err(ChainError::Gap { .. })
        ));
    }
    let mut repeated = entries.clone();
    repeated.insert(1, entries[1].clone());
    assert!(verify(project, &repeated, None).is_err());

    let mut swapped = entries.clone();
    swapped.swap(1, 2);
    assert!(verify(project, &swapped, None).is_err());
    // Correcting the numbers does not help.
    swapped[1].sequence = 2;
    swapped[2].sequence = 3;
    assert!(matches!(
        verify(project, &swapped, None),
        Err(ChainError::Unlinked { .. })
    ));
}

#[tokio::test]
async fn a_missing_tail_is_found_only_with_a_trusted_head() {
    let (project, entries) = chain(4).await;
    let trusted = head(&entries[3]);
    assert!(verify(project, &entries[..3], None).is_ok());
    assert_eq!(
        verify(project, &entries[..3], Some(trusted)),
        Err(ChainError::MissingHead { sequence: 4 })
    );
    assert_eq!(
        verify(project, &[], Some(trusted)),
        Err(ChainError::MissingHead { sequence: 4 })
    );
}

#[tokio::test]
async fn a_rebuilt_chain_is_found_with_a_trusted_head() {
    let (project, entries) = chain(3).await;
    let sink = Arc::new(MemorySink::default());
    let forged = recorder(&sink);
    for _ in 0..4 {
        forged
            .write(record(project, Phase::Completed, ActionId::new()))
            .await
            .unwrap();
    }
    let forged = crate::lock(&sink.entries).clone();
    assert!(verify(project, &forged, None).is_ok());
    assert_eq!(
        verify(project, &forged, Some(head(&entries[2]))),
        Err(ChainError::MissingHead { sequence: 3 })
    );
}

#[tokio::test]
async fn entries_of_another_project_do_not_fit() {
    let (_, entries) = chain(2).await;
    assert!(verify(ProjectId::new(), &entries, None).is_err());
}

#[tokio::test]
async fn an_action_without_an_end_is_reported() {
    let sink = Arc::new(MemorySink::default());
    let recorder = recorder(&sink);
    let project = ProjectId::new();
    let (ended, open) = (ActionId::new(), ActionId::new());
    for (phase, action) in [
        (Phase::Started, ended),
        (Phase::Started, open),
        (Phase::Finished, ended),
    ] {
        recorder
            .write(record(project, phase, action))
            .await
            .unwrap();
    }
    let entries = crate::lock(&sink.entries).clone();
    let verified = verify(project, &entries, None).unwrap();
    assert_eq!(verified.unfinished, [open].into());
}

#[tokio::test]
async fn the_chain_continues_after_a_restart_and_a_failure() {
    let sink = Arc::new(MemorySink::default());
    let project = ProjectId::new();
    let write = |recorder: Recorder| async move {
        recorder
            .write(record(project, Phase::Completed, ActionId::new()))
            .await
    };
    write(recorder(&sink)).await.unwrap();
    write(recorder(&sink)).await.unwrap();

    let same = recorder(&sink);
    let entry = || record(project, Phase::Completed, ActionId::new());
    same.write(entry()).await.unwrap();
    sink.failing.store(true, Ordering::SeqCst);
    assert!(same.write(entry()).await.is_err());
    sink.failing.store(false, Ordering::SeqCst);
    same.write(entry()).await.unwrap();

    // The missed entry is there as well.
    let entries = crate::lock(&sink.entries).clone();
    assert_eq!(entries.len(), 5);
    assert!(verify(project, &entries, None).is_ok());
}

#[tokio::test]
async fn a_panicking_store_fails_the_write_and_nothing_else() {
    let sink = Arc::new(MemorySink::default());
    let recorder = recorder(&sink);
    let project = ProjectId::new();
    let entry = || record(project, Phase::Completed, ActionId::new());
    recorder.write(entry()).await.unwrap();
    *crate::lock(&sink.during_append) = Some(Box::new(|| panic!("deliberate")));
    assert!(recorder.write(entry()).await.is_err());
    *crate::lock(&sink.during_append) = None;
    recorder.write(entry()).await.unwrap();
    assert!(verify(project, &crate::lock(&sink.entries), None).is_ok());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_writes_and_dropped_writers_leave_one_valid_chain() {
    let sink = Arc::new(MemorySink::default());
    let recorder = Arc::new(recorder(&sink));
    let project = ProjectId::new();
    let tasks: Vec<_> = (0..100)
        .map(|number| {
            let recorder = Arc::clone(&recorder);
            tokio::spawn(async move {
                let write = recorder.write(record(project, Phase::Completed, ActionId::new()));
                if number % 3 == 0 {
                    let _ = tokio::time::timeout(Duration::ZERO, write).await;
                } else {
                    write.await.unwrap();
                }
            })
        })
        .collect();
    for task in tasks {
        task.await.unwrap();
    }
    recorder
        .write(record(project, Phase::Completed, ActionId::new()))
        .await
        .unwrap();
    assert!(verify(project, &crate::lock(&sink.entries), None).is_ok());
}

#[tokio::test]
async fn a_store_that_hangs_counts_as_failed() {
    let sink = Arc::new(MemorySink::default());
    *crate::lock(&sink.during_append) =
        Some(Box::new(|| std::thread::sleep(Duration::from_millis(300))));
    let recorder = Recorder::new(Arc::<MemorySink>::clone(&sink), Duration::from_millis(20));
    let entry = record(ProjectId::new(), Phase::Started, ActionId::new());
    assert!(recorder.write(entry).await.is_err());
}

/// A client that fails a lot must not cost the person an entry.
#[tokio::test]
async fn missed_entries_are_bounded_counted_and_stored_first() {
    let sink = Arc::new(MemorySink::default());
    let recorder = recorder(&sink);
    let project = ProjectId::new();
    let of = |actor: Actor, phase| Record {
        actor,
        ..record(project, phase, ActionId::new())
    };
    let agent = Actor::Agent { run: RunId::new() };
    sink.failing.store(true, Ordering::SeqCst);
    for _ in 0..MAX_MISSED + 5 {
        let missed = of(agent.clone(), Phase::Completed);
        assert!(recorder.write(missed).await.is_err());
    }
    let own = of(Actor::User, Phase::Completed);
    let own_action = own.action;
    assert!(recorder.write(own).await.is_err());
    // Its action does not happen, so there is nothing to note.
    let started = of(Actor::User, Phase::Started);
    assert!(recorder.write(started).await.is_err());
    assert!(!recorder.flush().await);

    sink.failing.store(false, Ordering::SeqCst);
    let last = of(Actor::User, Phase::Completed);
    let last_action = last.action;
    recorder.write(last).await.unwrap();
    let entries = lock(&sink.entries).clone();
    assert_eq!(entries.len(), MAX_MISSED + 2);
    assert_eq!(entries[MAX_MISSED].action, own_action);
    assert_eq!(entries[MAX_MISSED + 1].action, last_action);
    assert_eq!(sink.bodies()[MAX_MISSED - 1]["not_listed"], 5);
    let mut verifier = Verifier::new(project, None);
    for entry in &entries {
        verifier.push(entry).unwrap();
    }
}

#[tokio::test(start_paused = true)]
async fn counted_refusals_get_their_entry_when_the_time_is_over() {
    let sink = Arc::new(MemorySink::default());
    let recorder = Arc::new(recorder(&sink));
    let refused = Record {
        actor: Actor::Agent { run: RunId::new() },
        ..record(ProjectId::new(), Phase::Refused, ActionId::new())
    };
    for _ in 0..10 {
        recorder.refuse(refused.clone()).await;
    }
    assert_eq!(sink.phases().len(), 1);
    tokio::time::sleep(REFUSAL_WINDOW + Duration::from_secs(1)).await;
    while sink.phases().len() < 2 {
        tokio::task::yield_now().await;
    }
    assert_eq!(sink.bodies()[1]["not_listed"], 8);
    recorder.refuse(refused).await;
    assert_eq!(sink.phases().len(), 3);
}
