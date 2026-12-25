use std::{sync::Arc, time::Duration};

use rawbyte_core::{
    Actor, ErrorCode, Risk, Timestamp,
    id::{ApprovalId, ClientId, ProjectId, RunId},
};
use serde_json::json;

use super::{ApprovalRequest, Approvals, Choice, Description, MAX_OPEN, Ticket};
use crate::{ActionHash, Caller, Redacted, grant::Grants, testing::redactor};

const LIFETIME: Duration = Duration::from_secs(60);

fn agent() -> Caller {
    Caller::new(Actor::Agent { run: RunId::new() }, ProjectId::new())
}

fn hash(text: &str) -> ActionHash {
    ActionHash::of_input("test.send", &json!(text))
}

fn try_ask(
    approvals: &Arc<Approvals>,
    caller: &Caller,
    hash: ActionHash,
) -> Result<Ticket, rawbyte_core::CommandError> {
    let request = ApprovalRequest {
        id: ApprovalId::new(),
        project: caller.project(),
        actor: caller.actor().clone(),
        run: caller.run(),
        action: Description {
            command: "test.send",
            sentence: Redacted::new(&redactor(), caller.project(), "Send.").unwrap(),
            undo_note: None,
            details: Vec::new(),
            targets: Vec::new(),
            identity: None,
            secret_kind: None,
            requests: 1,
            risk: Risk::Low,
        },
        reasons: Vec::new(),
        offers_run: caller.run().is_some(),
        asked: Timestamp::now(),
    };
    approvals.ask(request, caller.clone(), hash, LIFETIME)
}

fn ask(approvals: &Arc<Approvals>, caller: &Caller, hash: ActionHash) -> ApprovalId {
    try_ask(approvals, caller, hash).unwrap().keep()
}

#[tokio::test]
async fn only_a_person_can_answer() {
    let approvals = Arc::new(Approvals::default());
    let caller = agent();
    let id = ask(&approvals, &caller, hash("a"));
    for actor in [
        caller.actor().clone(),
        Actor::Script { name: "s".into() },
        Actor::Pack { name: "p".into() },
        Actor::McpClient {
            client: ClientId::new(),
        },
    ] {
        let error = approvals.answer(&actor, id, Choice::Once).unwrap_err();
        assert_eq!(error.code, ErrorCode::PermissionDenied, "{actor:?}");
    }
    let grants = Grants::default();
    let error = approvals
        .redeem(id, &caller, hash("a"), &grants)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::ApprovalRequired);
    approvals.answer(&Actor::User, id, Choice::Once).unwrap();
    assert!(approvals.open(caller.project()).is_empty());
    assert_eq!(
        approvals.redeem(id, &caller, hash("a"), &grants),
        Ok(Choice::Once)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_callers_cannot_share_one_approval() {
    for _ in 0..200 {
        let approvals = Arc::new(Approvals::default());
        let caller = agent();
        let id = ask(&approvals, &caller, hash("a"));
        approvals.answer(&Actor::User, id, Choice::Once).unwrap();
        let tasks: Vec<_> = (0..8)
            .map(|_| {
                let (approvals, caller) = (Arc::clone(&approvals), caller.clone());
                tokio::spawn(async move {
                    approvals
                        .redeem(id, &caller, hash("a"), &Grants::default())
                        .is_ok()
                })
            })
            .collect();
        let mut used = 0;
        for task in tasks {
            used += usize::from(task.await.unwrap());
        }
        assert_eq!(used, 1);
    }
}

#[tokio::test]
async fn a_changed_action_ends_the_approval() {
    let approvals = Arc::new(Approvals::default());
    let grants = Grants::default();
    let caller = agent();
    let id = ask(&approvals, &caller, hash("a"));
    approvals.answer(&Actor::User, id, Choice::ThisRun).unwrap();
    for changed in ["b", "a"] {
        let error = approvals
            .redeem(id, &caller, hash(changed), &grants)
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::ApprovalInvalid);
    }
    assert!(!grants.has_exact(caller.holder().as_ref(), hash("a")));
}

#[tokio::test]
async fn another_caller_can_neither_use_nor_spoil_an_approval() {
    let approvals = Arc::new(Approvals::default());
    let grants = Grants::default();
    let caller = agent();
    let id = ask(&approvals, &caller, hash("a"));
    approvals.answer(&Actor::User, id, Choice::Once).unwrap();
    let stranger = Caller::new(Actor::Agent { run: RunId::new() }, caller.project());
    let refused = approvals.redeem(id, &stranger, hash("a"), &grants);
    let missing = approvals.redeem(ApprovalId::new(), &stranger, hash("a"), &grants);
    assert_eq!(refused, missing);
    assert!(approvals.redeem(id, &caller, hash("a"), &grants).is_ok());
}

#[tokio::test(start_paused = true)]
async fn no_answer_means_no() {
    let approvals = Arc::new(Approvals::default());
    let grants = Grants::default();
    let caller = agent();
    let refused = |id| {
        approvals
            .redeem(id, &caller, hash("a"), &grants)
            .unwrap_err()
            .code
    };

    let denied = ask(&approvals, &caller, hash("a"));
    approvals
        .answer(&Actor::User, denied, Choice::Deny)
        .unwrap();
    assert_eq!(refused(denied), ErrorCode::ApprovalInvalid);

    let closed = ask(&approvals, &caller, hash("a"));
    approvals.close(closed);
    let late = approvals.answer(&Actor::User, closed, Choice::Once);
    assert_eq!(late.unwrap_err().code, ErrorCode::Conflict);
    assert_eq!(refused(closed), ErrorCode::ApprovalInvalid);

    let disconnected = ask(&approvals, &caller, hash("a"));
    approvals.close_all();
    assert_eq!(refused(disconnected), ErrorCode::ApprovalInvalid);

    let expired = ask(&approvals, &caller, hash("a"));
    tokio::time::advance(LIFETIME).await;
    assert!(
        approvals
            .answer(&Actor::User, expired, Choice::Once)
            .is_err()
    );
    assert!(approvals.open(caller.project()).is_empty());
    assert_eq!(refused(expired), ErrorCode::ApprovalInvalid);

    let unused = ask(&approvals, &caller, hash("a"));
    approvals
        .answer(&Actor::User, unused, Choice::Once)
        .unwrap();
    tokio::time::advance(LIFETIME).await;
    assert_eq!(refused(unused), ErrorCode::ApprovalInvalid);

    let dropped = try_ask(&approvals, &caller, hash("a")).unwrap();
    let id = dropped.id();
    drop(dropped);
    assert!(approvals.answer(&Actor::User, id, Choice::Once).is_err());
}

#[tokio::test]
async fn closing_a_prompt_does_not_undo_an_answer() {
    let approvals = Arc::new(Approvals::default());
    let caller = agent();
    let id = ask(&approvals, &caller, hash("a"));
    approvals.answer(&Actor::User, id, Choice::Once).unwrap();
    approvals.close(id);
    assert!(
        approvals
            .redeem(id, &caller, hash("a"), &Grants::default())
            .is_ok()
    );
}

#[tokio::test]
async fn a_run_approval_needs_a_run_and_ends_with_it() {
    let approvals = Arc::new(Approvals::default());
    let grants = Grants::default();
    let without = Caller::new(Actor::Script { name: "s".into() }, ProjectId::new());
    let id = ask(&approvals, &without, hash("a"));
    let error = approvals
        .answer(&Actor::User, id, Choice::ThisRun)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);

    let caller = agent();
    let id = ask(&approvals, &caller, hash("a"));
    approvals.answer(&Actor::User, id, Choice::ThisRun).unwrap();
    approvals.end_run(caller.run().unwrap());
    assert!(approvals.redeem(id, &caller, hash("a"), &grants).is_err());

    let id = ask(&approvals, &caller, hash("a"));
    approvals.answer(&Actor::User, id, Choice::ThisRun).unwrap();
    approvals.close_project(caller.project());
    assert!(approvals.redeem(id, &caller, hash("a"), &grants).is_err());
}

#[tokio::test]
async fn one_caller_cannot_flood_a_person() {
    let approvals = Arc::new(Approvals::default());
    let caller = agent();
    for number in 0..MAX_OPEN {
        ask(&approvals, &caller, hash(&number.to_string()));
    }
    let error = try_ask(&approvals, &caller, hash("one more"))
        .err()
        .unwrap();
    assert_eq!(error.code, ErrorCode::LimitReached);
    ask(&approvals, &agent(), hash("a"));
}
