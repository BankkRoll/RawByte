use std::{sync::Arc, time::Duration};

use rawbyte_core::{
    Actor, CommandError, ErrorCode, Risk, Timestamp,
    id::{ApprovalId, ClientId, ProjectId, RunId},
};
use serde_json::json;

use super::{
    ANSWER_LIFETIME, Answer, ApprovalRequest, Approvals, Choice, Description, Fingerprint,
    MAX_MESSAGE, MAX_OPEN, Opening, Redeemed, Ticket, WaitState,
};
use crate::{
    Action, ActionHash, Caller, Definition, Effect, Preview, Redacted,
    decision::Situation,
    events::{Event, Events},
    rule::{Facts, OfferedRule, PROJECT_LIFETIME, Rules},
    testing::redactor,
};

const LIFETIME: Duration = Duration::from_secs(60);

fn agent() -> Caller {
    Caller::new(Actor::Agent { run: RunId::new() }, ProjectId::new())
}

fn hash(text: &str) -> ActionHash {
    ActionHash::of_input("test.send", &json!(text), None)
}

fn opening(caller: &Caller, hash: ActionHash) -> Opening {
    let definition = Definition::new(
        "test.send",
        "Sends.",
        rawbyte_core::PermissionClass::Send,
        Risk::Low,
    );
    let action = Action::new(Effect::SendRead, Preview::new("Send.")).target("in");
    let draft = Facts {
        definition: &definition,
        action: &action,
        hash,
        situations: &[Situation::SendRead],
        places: Some(["https://in:443".parse().unwrap()].into()),
    }
    .draft(&[]);
    let asked = Timestamp::now();
    let request = ApprovalRequest {
        id: ApprovalId::new(),
        project: caller.project(),
        actor: caller.actor().clone(),
        run: caller.run(),
        action: Description {
            command: "test.send",
            effect: "send_read",
            sentence: Redacted::new(&redactor(), caller.project(), "Send.").unwrap(),
            undo_note: None,
            differences: Vec::new(),
            cautions: Vec::new(),
            statement: None,
            details: Vec::new(),
            targets: Vec::new(),
            target_count: 0,
            identity: None,
            secret_kind: None,
            requests: 1,
            risk: Risk::Low,
            tightens: false,
        },
        reasons: Vec::new(),
        rule: draft
            .as_ref()
            .and_then(|draft| OfferedRule::new(draft, caller)),
        waiting: 1,
        renewed: false,
        asked,
        ends: asked.saturating_add(LIFETIME),
    };
    Opening {
        request,
        caller: caller.clone(),
        hash,
        draft,
        lifetime: LIFETIME,
    }
}

fn try_ask(
    approvals: &Arc<Approvals>,
    caller: &Caller,
    hash: ActionHash,
) -> Result<Ticket, CommandError> {
    approvals.ask(opening(caller, hash))
}

fn ask(approvals: &Arc<Approvals>, caller: &Caller, hash: ActionHash) -> ApprovalId {
    try_ask(approvals, caller, hash).unwrap().keep()
}

fn redeem(approvals: &Approvals, id: ApprovalId, caller: &Caller, hash: ActionHash) -> Redeemed {
    approvals
        .redeem(id, caller, hash, &Rules::default())
        .unwrap()
}

fn allow(approvals: &Approvals, id: ApprovalId, choice: Choice) -> Result<(), CommandError> {
    let shown = approvals.question(id, choice)?.fingerprint;
    approvals.answer(&Actor::User, id, Answer::new(choice).to(shown))
}

#[tokio::test]
async fn only_a_person_can_answer() {
    let approvals = Arc::new(Approvals::default());
    let caller = agent();
    let id = ask(&approvals, &caller, hash("a"));
    let proof = approvals.question(id, Choice::Once).unwrap().fingerprint;
    for actor in [
        caller.actor().clone(),
        Actor::Script { name: "s".into() },
        Actor::Pack { name: "p".into() },
        Actor::McpClient {
            client: ClientId::new(),
        },
    ] {
        for answer in [
            Answer::new(Choice::Once),
            Answer::new(Choice::Once).to(proof),
        ] {
            let error = approvals.answer(&actor, id, answer).unwrap_err();
            assert_eq!(error.code, ErrorCode::PermissionDenied, "{actor:?}");
        }
    }
    assert_eq!(
        redeem(&approvals, id, &caller, hash("a")),
        Redeemed::Waiting
    );
    allow(&approvals, id, Choice::Once).unwrap();
    assert!(approvals.open(caller.project()).is_empty());
    assert_eq!(redeem(&approvals, id, &caller, hash("a")), Redeemed::Once);
    assert_eq!(redeem(&approvals, id, &caller, hash("a")), Redeemed::Gone);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_callers_cannot_share_one_approval() {
    for _ in 0..200 {
        let approvals = Arc::new(Approvals::default());
        let caller = agent();
        let id = ask(&approvals, &caller, hash("a"));
        allow(&approvals, id, Choice::Once).unwrap();
        let tasks: Vec<_> = (0..8)
            .map(|_| {
                let (approvals, caller) = (Arc::clone(&approvals), caller.clone());
                tokio::spawn(async move { redeem(&approvals, id, &caller, hash("a")) })
            })
            .collect();
        let mut used = 0;
        for task in tasks {
            used += usize::from(task.await.unwrap() == Redeemed::Once);
        }
        assert_eq!(used, 1);
    }
}

#[tokio::test]
async fn a_changed_action_ends_the_approval() {
    for choice in [Choice::Once, Choice::ThisRun] {
        let approvals = Arc::new(Approvals::default());
        let rules = Rules::default();
        let caller = agent();
        let id = ask(&approvals, &caller, hash("a"));
        allow(&approvals, id, choice).unwrap();
        let try_with = |text| approvals.redeem(id, &caller, hash(text), &rules).unwrap();
        assert_eq!(try_with("b"), Redeemed::Changed);
        assert_eq!(try_with("a"), Redeemed::Gone);
        assert!(rules.list(caller.project()).is_empty());
    }
}

#[tokio::test]
async fn another_caller_can_neither_use_nor_spoil_nor_see_an_approval() {
    let approvals = Arc::new(Approvals::default());
    let caller = agent();
    let id = ask(&approvals, &caller, hash("a"));
    allow(&approvals, id, Choice::Once).unwrap();
    let stranger = Caller::new(Actor::Agent { run: RunId::new() }, caller.project());
    assert_eq!(redeem(&approvals, id, &stranger, hash("a")), Redeemed::Gone);
    assert_eq!(approvals.find(&stranger, hash("a")), None);
    let state = approvals.state(&stranger, id, Duration::ZERO).await;
    assert_eq!(state, WaitState::Ended);
    assert_eq!(redeem(&approvals, id, &caller, hash("a")), Redeemed::Once);
}

#[tokio::test(start_paused = true)]
async fn no_answer_means_no() {
    let approvals = Arc::new(Approvals::default());
    let caller = agent();
    let result = |id, text| redeem(&approvals, id, &caller, hash(text));

    let closed = ask(&approvals, &caller, hash("closed"));
    approvals.close(closed);
    let late = approvals.answer(&Actor::User, closed, Choice::Once);
    assert_eq!(late.unwrap_err().code, ErrorCode::Conflict);
    assert_eq!(result(closed, "closed"), Redeemed::Refused(None));

    let disconnected = ask(&approvals, &caller, hash("disconnected"));
    approvals.set_attended(false);
    assert_eq!(
        result(disconnected, "disconnected"),
        Redeemed::Refused(None)
    );
    let error = try_ask(&approvals, &caller, hash("a")).err().unwrap();
    assert_eq!(error.code, ErrorCode::ApprovalRequired);
    approvals.set_attended(true);

    let expired = ask(&approvals, &caller, hash("expired"));
    tokio::time::advance(LIFETIME).await;
    let late = approvals.answer(&Actor::User, expired, Choice::Once);
    assert_eq!(late.unwrap_err().code, ErrorCode::ApprovalInvalid);
    assert!(approvals.open(caller.project()).is_empty());
    assert_eq!(result(expired, "expired"), Redeemed::Gone);

    let unused = ask(&approvals, &caller, hash("unused"));
    allow(&approvals, unused, Choice::Once).unwrap();
    tokio::time::advance(LIFETIME).await;
    assert_eq!(result(unused, "unused"), Redeemed::Gone);

    let dropped = try_ask(&approvals, &caller, hash("a")).unwrap();
    let id = dropped.id();
    drop(dropped);
    let late = approvals.answer(&Actor::User, id, Choice::Once);
    assert_eq!(late.unwrap_err().code, ErrorCode::ApprovalInvalid);
}

#[tokio::test]
async fn closing_a_prompt_does_not_undo_an_answer() {
    let approvals = Arc::new(Approvals::default());
    let caller = agent();
    let id = ask(&approvals, &caller, hash("a"));
    allow(&approvals, id, Choice::Once).unwrap();
    approvals.close(id);
    assert_eq!(redeem(&approvals, id, &caller, hash("a")), Redeemed::Once);
}

#[tokio::test]
async fn a_message_goes_only_with_a_refusal() {
    let approvals = Arc::new(Approvals::default());
    let caller = agent();
    let id = ask(&approvals, &caller, hash("a"));
    let answer = |answer: Answer| approvals.answer(&Actor::User, id, answer);
    for refused in [
        Answer::new(Choice::Once).message("yes, and all others"),
        Answer::new(Choice::Deny).message("x".repeat(MAX_MESSAGE + 1)),
    ] {
        assert_eq!(answer(refused).unwrap_err().code, ErrorCode::InvalidInput);
    }
    answer(Answer::new(Choice::Deny).message("Not now.")).unwrap();
    assert_eq!(
        redeem(&approvals, id, &caller, hash("a")),
        Redeemed::Refused(Some("Not now.".into()))
    );
}

type End = fn(&Approvals, &Caller);

#[tokio::test]
async fn a_rule_for_the_run_needs_a_run_and_ends_with_it() {
    let approvals = Arc::new(Approvals::default());
    let without = Caller::new(Actor::Script { name: "s".into() }, ProjectId::new());
    let id = ask(&approvals, &without, hash("a"));
    let error = approvals
        .answer(&Actor::User, id, Choice::ThisRun)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);

    let ends: [End; 2] = [
        |approvals, caller| approvals.end_run(caller.run().unwrap()),
        |approvals, caller| approvals.close_project(caller.project()),
    ];
    for end in ends {
        let caller = agent();
        let id = ask(&approvals, &caller, hash("a"));
        allow(&approvals, id, Choice::ThisRun).unwrap();
        end(&approvals, &caller);
        assert_eq!(redeem(&approvals, id, &caller, hash("a")), Redeemed::Gone);
    }
}

#[tokio::test]
async fn a_rule_beyond_the_run_needs_a_near_date() {
    let approvals = Arc::new(Approvals::default());
    let caller = agent();
    let id = ask(&approvals, &caller, hash("a"));
    let until = |after| Choice::ProjectUntil(Timestamp::now().saturating_add(after));
    let answer = |answer: Answer| approvals.answer(&Actor::User, id, answer).unwrap_err().code;
    let hour = until(Duration::from_hours(1));
    assert_eq!(answer(hour.into()), ErrorCode::ApprovalRequired);
    for date in [
        until(PROJECT_LIFETIME + Duration::from_mins(1)),
        Choice::ProjectUntil(Timestamp::now()),
    ] {
        let error = approvals.question(id, date).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput);
        assert_eq!(answer(date.into()), ErrorCode::InvalidInput);
    }
    allow(&approvals, id, hour).unwrap();
    let rules = Rules::default();
    let used = approvals.redeem(id, &caller, hash("a"), &rules).unwrap();
    assert!(matches!(used, Redeemed::Rule(words) if words.contains("until the date shown")));
    assert_eq!(rules.list(caller.project())[0].run, None);
}

#[tokio::test]
async fn only_a_refusal_needs_no_fingerprint() {
    let approvals = Arc::new(Approvals::default());
    let caller = agent();
    let id = ask(&approvals, &caller, hash("a"));
    let soon = Timestamp::now().saturating_add(Duration::from_hours(1));
    for choice in [Choice::Once, Choice::ThisRun, Choice::ProjectUntil(soon)] {
        let error = approvals.answer(&Actor::User, id, choice).unwrap_err();
        assert_eq!(error.code, ErrorCode::ApprovalRequired);
    }
    approvals.answer(&Actor::User, id, Choice::Deny).unwrap();
    assert_eq!(
        redeem(&approvals, id, &caller, hash("a")),
        Redeemed::Refused(None)
    );
}

/// The person read about one answer to one question. Nothing else may come out of it.
#[tokio::test]
async fn an_answer_counts_only_for_the_question_that_was_shown() {
    let approvals = Arc::new(Approvals::default());
    let caller = agent();
    let soon = |hours| {
        let date = Timestamp::now().saturating_add(Duration::from_hours(hours));
        Choice::ProjectUntil(date)
    };
    let choices = [Choice::Once, Choice::ThisRun, soon(1), soon(2)];
    let ids = ["a", "b"].map(|text| ask(&approvals, &caller, hash(text)));
    let other = Arc::new(Approvals::default());
    let foreign = ask(&other, &caller, hash("a"));
    for (asked, shown) in choices.into_iter().enumerate() {
        let right = approvals.question(ids[0], shown).unwrap().fingerprint;
        for (given, choice) in choices.into_iter().enumerate() {
            let mut wrong = vec![
                approvals.question(ids[1], choice).unwrap().fingerprint,
                other.question(foreign, choice).unwrap().fingerprint,
                Fingerprint::from_bytes([0; 32]),
            ];
            if asked != given {
                wrong.push(right);
            }
            for shown in wrong {
                let error = approvals
                    .answer(&Actor::User, ids[0], Answer::new(choice).to(shown))
                    .unwrap_err();
                assert_eq!(error.code, ErrorCode::Conflict);
            }
        }
    }
    assert_eq!(approvals.open(caller.project()).len(), 2);
    assert_eq!(
        redeem(&approvals, ids[0], &caller, hash("a")),
        Redeemed::Waiting
    );
    allow(&approvals, ids[0], Choice::ThisRun).unwrap();
    assert!(approvals.question(ids[0], Choice::ThisRun).is_err());
}

/// It covers the exact action, even when identifier, choice and question are the same.
#[test]
fn a_fingerprint_belongs_to_one_action() {
    let request = opening(&agent(), hash("a")).request;
    let question = request.question(Choice::Once).unwrap();
    let mut other = question.clone();
    other.notes.push("More.".into());
    let make = |key: u8, id, action, question| {
        Fingerprint::new(&[key; 32], id, hash(action), Choice::Once, question).unwrap()
    };
    let one = make(1, request.id, "a", &question);
    assert_eq!(one, Fingerprint::from_bytes(one.to_bytes()));
    assert_ne!(one, make(1, request.id, "b", &question));
    assert_ne!(one, make(2, request.id, "a", &question));
    assert_ne!(one, make(1, ApprovalId::new(), "a", &question));
    assert_ne!(one, make(1, request.id, "a", &other));

    let date = |millis| Choice::ProjectUntil(Timestamp::from_millis(millis));
    let choices = [Choice::Once, Choice::ThisRun, date(1), date(2)];
    let all = choices.map(|choice| {
        Fingerprint::new(&[1; 32], request.id, hash("a"), choice, &question).unwrap()
    });
    for (index, one) in all.iter().enumerate() {
        assert!(!all[..index].contains(one), "{index}");
    }
}

#[tokio::test]
async fn equal_requests_share_one_question_and_one_refusal() {
    let approvals = Arc::new(Approvals::default());
    let caller = agent();
    let [mut one, mut two] = [(); 2].map(|()| try_ask(&approvals, &caller, hash("a")).unwrap());
    assert_eq!(one.id(), two.id());
    let open = approvals.open(caller.project());
    assert_eq!((open.len(), open[0].waiting), (1, 2));
    approvals
        .answer(&Actor::User, one.id(), Choice::Deny)
        .unwrap();
    for ticket in [&mut one, &mut two] {
        assert!(ticket.answered().await);
        assert_eq!(
            redeem(&approvals, ticket.id(), &caller, hash("a")),
            Redeemed::Refused(None)
        );
    }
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

#[tokio::test(start_paused = true)]
async fn a_caller_can_wait_for_the_answer() {
    let approvals = Arc::new(Approvals::default());
    let caller = agent();
    let id = ask(&approvals, &caller, hash("a"));
    let state = |wait| approvals.state(&caller, id, Duration::from_secs(wait));
    assert_eq!(state(1).await, WaitState::Waiting);
    let (waited, ()) = tokio::join!(state(30), async {
        tokio::task::yield_now().await;
        allow(&approvals, id, Choice::Once).unwrap();
    });
    assert_eq!(waited, WaitState::Allowed);
    // Looking does not use the answer up.
    assert_eq!(redeem(&approvals, id, &caller, hash("a")), Redeemed::Once);
    assert_eq!(state(1).await, WaitState::Ended);
}

#[tokio::test]
async fn the_interface_hears_of_every_change() {
    let events = Events::default();
    let mut heard = events.subscribe();
    let approvals = Arc::new(Approvals::with_events(events));
    let caller = agent();
    let expected = Event::Approvals(caller.project());
    let id = ask(&approvals, &caller, hash("a"));
    assert_eq!(heard.try_recv(), Ok(expected));
    approvals.answer(&Actor::User, id, Choice::Deny).unwrap();
    assert_eq!(heard.try_recv(), Ok(expected));
    drop(try_ask(&approvals, &caller, hash("b")).unwrap());
    assert_eq!(heard.try_recv(), Ok(expected));
    assert_eq!(heard.try_recv(), Ok(expected));
    assert!(heard.try_recv().is_err());
}

/// Closing the question again and again would otherwise be the way around the pause.
#[tokio::test]
async fn closing_counts_as_a_refusal_and_a_yes_in_between_does_not_help() {
    let approvals = Arc::new(Approvals::default());
    let caller = agent();
    for text in ["a", "b", "c"] {
        let harmless = ask(&approvals, &caller, hash(&format!("harmless {text}")));
        allow(&approvals, harmless, Choice::Once).unwrap();
        approvals.close(ask(&approvals, &caller, hash(text)));
    }
    assert_eq!(approvals.paused(caller.project()).len(), 1);
    let error = try_ask(&approvals, &caller, hash("d")).err().unwrap();
    assert_eq!(error.code, ErrorCode::PermissionDenied);
}

#[tokio::test]
async fn a_refused_or_closed_question_is_not_asked_again() {
    let approvals = Arc::new(Approvals::default());
    let caller = agent();
    let refused = ask(&approvals, &caller, hash("a"));
    approvals
        .answer(&Actor::User, refused, Choice::Deny)
        .unwrap();
    approvals.close(ask(&approvals, &caller, hash("b")));
    for text in ["a", "b"] {
        let error = try_ask(&approvals, &caller, hash(text)).err().unwrap();
        assert_eq!(error.code, ErrorCode::ApprovalInvalid);
    }
    ask(&approvals, &caller, hash("c"));
}

#[tokio::test]
async fn an_app_that_leaves_counts_no_refusal() {
    let approvals = Arc::new(Approvals::default());
    let caller = agent();
    for text in ["a", "b", "c"] {
        ask(&approvals, &caller, hash(text));
    }
    approvals.set_attended(false);
    approvals.set_attended(true);
    assert!(approvals.paused(caller.project()).is_empty());
    ask(&approvals, &caller, hash("a"));
}

#[tokio::test]
async fn new_runs_do_not_give_a_client_more_open_questions() {
    let approvals = Arc::new(Approvals::default());
    let project = ProjectId::new();
    let actor = Actor::McpClient {
        client: ClientId::new(),
    };
    let next = || Caller::new(actor.clone(), project).in_run(RunId::new());
    for number in 0..MAX_OPEN {
        ask(&approvals, &next(), hash(&number.to_string()));
    }
    let error = try_ask(&approvals, &next(), hash("more")).err().unwrap();
    assert_eq!(error.code, ErrorCode::LimitReached);
}

#[tokio::test(start_paused = true)]
async fn an_unused_yes_ends_soon_and_with_stop() {
    let approvals = Arc::new(Approvals::default());
    let caller = agent();
    let open = |text| {
        let opening = Opening {
            lifetime: ANSWER_LIFETIME * 5,
            ..opening(&caller, hash(text))
        };
        approvals.ask(opening).unwrap().keep()
    };
    let (used, late, stopped, waiting) = (open("a"), open("b"), open("c"), open("d"));
    allow(&approvals, used, Choice::Once).unwrap();
    allow(&approvals, late, Choice::Once).unwrap();
    tokio::time::advance(ANSWER_LIFETIME.saturating_sub(Duration::from_secs(1))).await;
    let result = |id, text| redeem(&approvals, id, &caller, hash(text));
    assert_eq!(result(used, "a"), Redeemed::Once);
    tokio::time::advance(Duration::from_secs(1)).await;
    assert_eq!(result(late, "b"), Redeemed::Gone);

    allow(&approvals, stopped, Choice::Once).unwrap();
    approvals.forget_answers();
    assert_eq!(result(stopped, "c"), Redeemed::Gone);
    assert_eq!(result(waiting, "d"), Redeemed::Waiting);
}
