//! What a person's answers allow, and what no caller can do without one.

use std::{
    future::ready,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

use proptest::prelude::*;
use rawbyte_core::{
    Actor, AgentMode, CommandError, ErrorCode, PermissionClass, Risk, SentState, Timestamp,
    id::{ApprovalId, ClientId, IdentityId, ProjectId, RunId},
};
use serde_json::json;

use super::{answer, call as patient, done, question, waiting, world};
use crate::{
    Action, Call, Caller, Command, Context, Definition, Effect, OnAsk, Outcome, Preview, Response,
    approval::{Answer, ApprovalRequest, Choice, WaitForPerson},
    difference::{Caution, Difference, ScopeText},
    lock,
    question::{AskPerson, CheckQuestion, NOTICE, QuestionAnswer},
    rule::{ListRules, RevokeRule},
    testing::{Behavior, Probe, ProbeInput, ProbeOutput, SECRET, World},
    text::Part,
};

/// A call that gets the confirmation's identifier instead of waiting, as an outside client does.
fn call(caller: &Caller, probe: &Probe, input: &str) -> Call {
    let mut call = patient(caller, probe, input);
    call.on_ask = OnAsk::Return;
    call
}

fn client(world: &World) -> Caller {
    let actor = Actor::McpClient {
        client: ClientId::new(),
    };
    Caller::new(actor, world.project).in_run(RunId::new())
}

fn control(class: PermissionClass, effect: Effect) -> Probe {
    Probe::new(
        Definition::new("test.control", "Works.", class, Risk::Low),
        move |input| {
            let after = input.text.clone().unwrap_or_else(|| "20".into());
            Action::new(effect, Preview::new("Change one setting."))
                .difference(Difference::changed("Requests per second", "10", after))
        },
    )
}

fn code(result: Result<Response, CommandError>) -> ErrorCode {
    result.err().unwrap().code
}

// -----------------------------------------------------------------------------
// Controls and deletion
// -----------------------------------------------------------------------------

#[tokio::test]
async fn an_agent_may_ask_for_a_control_and_each_answer_allows_it_once() {
    for (class, effect) in [
        (PermissionClass::Destructive, Effect::DeleteForGood),
        (PermissionClass::Sensitive, Effect::ChangeControls),
    ] {
        let probe = control(class, effect);
        let world = world(&probe);
        let approvals = &world.executor.shared().approvals;
        for (mode, caller) in [
            (AgentMode::Watch, world.agent()),
            (AgentMode::Ask, client(&world)),
            (AgentMode::AutoInScope, world.agent()),
        ] {
            world.set_mode(mode);
            let runs = probe.runs();
            let call = call(&caller, &probe, "{}");
            let id = waiting(&world, &call).await;
            let request = &approvals.open(world.project)[0];
            assert_eq!(request.rule, None);
            let error = approvals
                .answer(&Actor::User, id, Choice::Once)
                .unwrap_err();
            assert_eq!(error.code, ErrorCode::ApprovalRequired);
            for wide in [
                Choice::ThisRun,
                Choice::ProjectUntil(Timestamp::now().saturating_add(Duration::from_secs(60))),
            ] {
                let error = approvals.question(id, wide).unwrap_err();
                assert_eq!(error.code, ErrorCode::InvalidInput);
                let error = approvals.answer(&Actor::User, id, wide).unwrap_err();
                assert_eq!(error.code, ErrorCode::InvalidInput);
            }
            assert_eq!(probe.runs(), runs);
            answer(&world, id, Choice::Once);
            done(world.executor.call(call.clone()).await);
            assert_eq!(probe.runs(), runs + 1);
            // The same change again needs a new answer.
            assert_ne!(waiting(&world, &call).await, id);
            approvals.close_all();
        }
        world.set_mode(AgentMode::Off);
        let refused = world
            .executor
            .call(call(&world.agent(), &probe, "{}"))
            .await;
        assert_eq!(code(refused), ErrorCode::PermissionDenied);
        done(
            world
                .executor
                .call(call(&world.person(), &probe, "{}"))
                .await,
        );
    }
}

/// Shows the secret whose label is the text. The count chooses its version.
fn reveal() -> Probe {
    Probe::new(
        Definition::new(
            "test.reveal",
            "Shows a value.",
            PermissionClass::Sensitive,
            Risk::Low,
        ),
        |input| {
            let label = input.text.clone().unwrap_or_default();
            Action::new(
                Effect::RevealSecret { kind: "token" },
                Preview::new("Show one value.").detail("Name", label),
            )
            .body(input.count.unwrap_or_default().to_string())
            // Only a change of controls can be exempt.
            .tightens(true)
        },
    )
}

/// One answer shows one secret one time, also to the person.
#[tokio::test]
async fn revealing_a_secret_once_needs_an_answer_each_time() {
    let probe = reveal();
    let world = world(&probe);
    world.policy.asks_person.store(true, Ordering::SeqCst);
    let approvals = &world.executor.shared().approvals;
    for (round, caller) in [world.person(), world.agent()].into_iter().enumerate() {
        let mut asked = call(&caller, &probe, r#"{"text":"first"}"#);
        let id = waiting(&world, &asked).await;
        let request = &approvals.open(world.project)[0];
        assert_eq!(request.rule.is_some(), !caller.is_person());
        assert!(approvals.answer(&Actor::User, id, Choice::Once).is_err());
        answer(&world, id, Choice::Once);
        let mut other = call(&caller, &probe, r#"{"text":"second"}"#);
        other.approval = Some(id);
        assert_eq!(
            code(world.executor.call(other).await),
            ErrorCode::ApprovalInvalid
        );
        let id = waiting(&world, &asked).await;
        answer(&world, id, Choice::Once);
        asked.approval = Some(id);
        done(world.executor.call(asked.clone()).await);
        assert_eq!(probe.runs(), round + 1);
        asked.approval = None;
        waiting(&world, &asked).await;
        approvals.close_all();
    }
}

#[tokio::test]
async fn a_person_gets_no_rule_for_a_secret() {
    let probe = reveal();
    let world = world(&probe);
    world.policy.asks_person.store(true, Ordering::SeqCst);
    let approvals = &world.executor.shared().approvals;
    let caller = world.person().in_run(RunId::new());
    let id = waiting(&world, &call(&caller, &probe, r#"{"text":"first"}"#)).await;
    assert_eq!(approvals.open(world.project)[0].rule, None);
    let error = approvals.question(id, Choice::ThisRun).unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    let error = approvals
        .answer(&Actor::User, id, Choice::ThisRun)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
}

/// Everybody except the person can get ten uses of one secret, from one answer.
#[tokio::test]
async fn a_secret_can_be_allowed_ten_times_and_the_eleventh_asks() {
    let probe = reveal();
    let world = world(&probe);
    let approvals = &world.executor.shared().approvals;
    let script = Actor::Script { name: "s".into() };
    let pack = Actor::Pack { name: "p".into() };
    let in_run = |actor| Caller::new(actor, world.project).in_run(RunId::new());
    for caller in [world.agent(), client(&world), in_run(script), in_run(pack)] {
        let asked = call(&caller, &probe, r#"{"text":"admin login"}"#);
        let id = waiting(&world, &asked).await;
        let rule = approvals.open(world.project)[0].rule.clone().unwrap();
        assert_eq!((rule.limit, rule.until_date), (10, None));

        let error = approvals
            .answer(&Actor::User, id, Choice::ThisRun)
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::ApprovalRequired);
        let once = approvals.question(id, Choice::Once).unwrap().fingerprint;
        let wider = Answer::new(Choice::ThisRun).to(once);
        assert!(approvals.answer(&Actor::User, id, wider).is_err());
        let tomorrow = Timestamp::now().saturating_add(Duration::from_hours(24));
        let dated = approvals.question(id, Choice::ProjectUntil(tomorrow));
        assert_eq!(dated.err().unwrap().code, ErrorCode::InvalidInput);

        let question = approvals.question(id, Choice::ThisRun).unwrap().question;
        let words = question.rule.clone().unwrap();
        assert!(words.contains("until this run ends"), "{words}");
        assert!(words.contains("at most 10 times"), "{words}");
        let shown = serde_json::to_string(&question).unwrap();
        for part in [
            "admin login",
            "token",
            "list of allowed actions",
            "Times, at most",
        ] {
            assert!(shown.contains(part), "{part}: {shown}");
        }

        let runs = probe.runs();
        answer(&world, id, Choice::ThisRun);
        for _ in 0..10 {
            done(world.executor.call(asked.clone()).await);
        }
        assert_eq!(probe.runs(), runs + 10);
        waiting(&world, &asked).await;
        assert_eq!(probe.runs(), runs + 10);
        approvals.close_all();
    }
}

#[tokio::test]
async fn a_rule_for_a_secret_covers_no_other_secret_or_caller() {
    let mut probe = reveal();
    let other_identity = IdentityId::new();
    let usual = Arc::clone(&probe.describe);
    probe.describe = Arc::new(move |input| {
        let action = usual(input);
        if input.count == Some(9) {
            action.identity(other_identity)
        } else {
            action
        }
    });
    let world = world(&probe);
    let agent = world.agent();
    let first = r#"{"text":"first"}"#;
    let allowed = call(&agent, &probe, first);
    let outsider = client(&world);
    let hidden = call(&outsider, &probe, first);
    lock(&world.policy.hidden).push("test.reveal");
    assert!(world.executor.call(hidden.clone()).await.is_err());
    lock(&world.policy.hidden).clear();

    let id = waiting(&world, &allowed).await;
    answer(&world, id, Choice::ThisRun);
    done(world.executor.call(allowed.clone()).await);
    // More freedom for the agent does not make the rule wider.
    world.set_mode(AgentMode::AutoInScope);
    for input in [
        r#"{"text":"second"}"#,
        // A new value under the same label, and the same label at another identity.
        r#"{"text":"first","count":1}"#,
        r#"{"text":"first","count":9}"#,
    ] {
        waiting(&world, &call(&agent, &probe, input)).await;
    }
    // A client that got the right to use the command only later, and another run of the agent.
    waiting(&world, &hidden).await;
    waiting(&world, &call(&world.agent(), &probe, first)).await;
    let elsewhere = Caller::new(agent.actor().clone(), ProjectId::new());
    waiting(&world, &call(&elsewhere, &probe, first)).await;
    assert_eq!(probe.runs(), 1);

    done(world.executor.call(allowed.clone()).await);
    let rules = &world.executor.shared().rules;
    rules.revoke(&Actor::User, world.project, id).unwrap();
    let id = waiting(&world, &allowed).await;
    answer(&world, id, Choice::ThisRun);
    done(world.executor.call(allowed.clone()).await);
    world.executor.end_run(agent.run().unwrap());
    assert!(rules.list(world.project).is_empty());
    assert_eq!(probe.runs(), 3);
}

#[tokio::test]
async fn a_secret_without_a_label_is_not_shown_to_others() {
    let probe = reveal();
    let world = world(&probe);
    for input in ["{}", r#"{"text":" "}"#] {
        let refused = world
            .executor
            .call(call(&world.agent(), &probe, input))
            .await;
        assert_eq!(code(refused), ErrorCode::Internal);
    }
    assert!(
        world
            .executor
            .shared()
            .approvals
            .open(world.project)
            .is_empty()
    );
}

/// The person's own change waits for an answer as soon as the app can ask.
#[tokio::test]
async fn a_change_of_the_person_waits_for_an_answer() {
    let mut probe = control(PermissionClass::Sensitive, Effect::ChangeControls);
    let world = world(&probe);
    world.policy.asks_person.store(true, Ordering::SeqCst);
    let job = world
        .executor
        .start(patient(&world.person(), &probe, "{}"))
        .unwrap();
    let id = question(&world).await;
    let approvals = &world.executor.shared().approvals;
    assert!(approvals.answer(&Actor::User, id, Choice::Once).is_err());
    assert_eq!(probe.runs(), 0);
    answer(&world, id, Choice::Once);
    done(job.result().await);

    let wide = Arc::clone(&probe.describe);
    probe.describe = Arc::new(move |input| wide(input).tightens(true));
    let world = self::world(&probe);
    world.policy.asks_person.store(true, Ordering::SeqCst);
    done(
        world
            .executor
            .call(call(&world.person(), &probe, "{}"))
            .await,
    );
    waiting(&world, &call(&world.agent(), &probe, "{}")).await;
}

type Extend = fn(Action) -> Action;

#[tokio::test]
async fn a_change_that_a_person_cannot_check_is_not_asked() {
    let differences: [(Extend, ErrorCode); 4] = [
        (|action| action, ErrorCode::Internal),
        (
            |action| action.difference(Difference::added("Rule", "x".repeat(16_001))),
            ErrorCode::InvalidInput,
        ),
        (
            |action| action.difference(Difference::added("Rule", "\u{200b}".repeat(2001))),
            ErrorCode::InvalidInput,
        ),
        (
            |action| {
                (0..501).fold(action, |action, number| {
                    action.difference(Difference::added("Rule", number.to_string()))
                })
            },
            ErrorCode::InvalidInput,
        ),
    ];
    for (add, expected) in differences {
        let mut probe = control(PermissionClass::Sensitive, Effect::ChangeControls);
        probe.describe =
            Arc::new(move |_| add(Action::new(Effect::ChangeControls, Preview::new("Change."))));
        let world = world(&probe);
        let result = world
            .executor
            .call(call(&world.agent(), &probe, "{}"))
            .await;
        assert_eq!(code(result), expected);
        assert!(
            world
                .executor
                .shared()
                .approvals
                .open(world.project)
                .is_empty()
        );
    }
}

/// The stored scope changes while the person reads. The answer belongs to the old comparison.
#[tokio::test]
async fn a_comparison_with_an_old_state_cannot_be_confirmed() {
    let stored = Arc::new(Mutex::new(vec!["a.test".to_owned()]));
    let mut probe = control(PermissionClass::Sensitive, Effect::ChangeControls);
    let state = Arc::clone(&stored);
    probe.describe = Arc::new(move |_| {
        let before = ScopeText {
            include: lock(&state).clone(),
            ..ScopeText::default()
        };
        let mut after = before.clone();
        after.include.push("*.b.test".into());
        Action::new(Effect::ChangeControls, Preview::new("Change the scope."))
            .scope_change(&before, &after)
    });
    let world = world(&probe);
    let mut call = call(&world.agent(), &probe, "{}");
    let id = waiting(&world, &call).await;
    let request = world.executor.shared().approvals.open(world.project)[0].clone();
    assert!(request.action.statement.unwrap().contains("permission"));
    let kinds: Vec<_> = request.action.cautions.iter().map(|one| one.kind).collect();
    assert_eq!(kinds, [Caution::UnrelatedDomain, Caution::Wildcard]);
    let question = request.question(Choice::Once).unwrap();
    assert!(question.pledge.unwrap().contains("permission to test"));
    let change = serde_json::to_value(&question.changes[0]).unwrap();
    assert_eq!(change["after"][0]["text"], "*.b.test");
    assert_eq!(change["opens"][0]["text"], "reach of *.b.test");
    lock(&stored).push("c.test".into());
    answer(&world, id, Choice::Once);
    call.approval = Some(id);
    for _ in 0..2 {
        let error = world.executor.call(call.clone()).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::ApprovalInvalid);
    }
    assert_eq!(probe.runs(), 0);
}

// -----------------------------------------------------------------------------
// Rules
// -----------------------------------------------------------------------------

async fn allow_kind(world: &World, call: &Call) -> ApprovalId {
    let id = waiting(world, call).await;
    answer(world, id, Choice::ThisRun);
    done(world.executor.call(call.clone()).await);
    id
}

#[tokio::test]
async fn all_of_this_kind_covers_what_its_words_say_until_the_run_ends() {
    let probe = Probe::send();
    let world = world(&probe);
    let agent = world.agent();
    let first = call(&agent, &probe, "{}");
    let id = waiting(&world, &first).await;
    let offered = world.executor.shared().approvals.open(world.project)[0]
        .rule
        .clone()
        .unwrap();
    assert_eq!(
        offered.for_run.as_deref(),
        Some(
            "Read requests with `test.send` to https://in-target:443 by the built-in agent, up to \
             low risk, until this run ends, for two hours at most, at most 250 requests."
        )
    );
    assert!(offered.until_date.is_some());
    answer(&world, id, Choice::ThisRun);
    done(world.executor.call(first).await);
    let other = call(&agent, &probe, r#"{"text":"b"}"#);
    done(world.executor.call(other.clone()).await);
    let bodies = world.sink.bodies();
    assert_eq!(bodies[0]["decision"], "approved_kind");
    assert_eq!(bodies[0]["rule"], json!(offered.for_run));
    assert_eq!(bodies[2]["decision"], "allowed_by_rule");
    assert_eq!(bodies[2]["approval"], json!(id.to_string()));

    waiting(&world, &call(&agent, &probe, r#"{"count":2}"#)).await;
    waiting(&world, &call(&world.agent(), &probe, "{}")).await;
    world.executor.end_run(agent.run().unwrap());
    assert!(world.executor.shared().rules.list(world.project).is_empty());
    assert_eq!(code(world.executor.call(other).await), ErrorCode::Stopped);
}

/// Each change makes the action something that the rule's words do not say.
#[tokio::test]
async fn a_rule_covers_nothing_beside_its_words() {
    let identity = IdentityId::new();
    let changes: [fn(Action, IdentityId) -> Action; 6] = [
        |action, _| action.target("in-other"),
        |action, identity| action.identity(identity),
        |action, _| action.risk(Risk::Medium),
        |action, _| action.risk(Risk::High),
        |action, _| action.requests(2),
        |action, _| action.variant("POST"),
    ];
    for change in changes {
        let mut probe = Probe::send();
        let usual = Arc::clone(&probe.describe);
        probe.describe = Arc::new(move |input| {
            let action = usual(&ProbeInput::default());
            if input.count.is_some() {
                change(action, identity)
            } else {
                action
            }
        });
        let world = world(&probe);
        let agent = world.agent();
        allow_kind(&world, &call(&agent, &probe, "{}")).await;
        waiting(&world, &call(&agent, &probe, r#"{"count":1}"#)).await;
        assert_eq!(probe.runs(), 1);
    }
}

#[tokio::test]
async fn a_rule_cannot_open_what_the_table_blocks() {
    let probe = Probe::send();
    let world = world(&probe);
    let agent = world.agent();
    let call = call(&agent, &probe, "{}");
    allow_kind(&world, &call).await;
    world.set_mode(AgentMode::Watch);
    assert_eq!(
        code(world.executor.call(call.clone()).await),
        ErrorCode::PermissionDenied
    );
    world.set_mode(AgentMode::Ask);
    world.policy.scope_open.store(false, Ordering::SeqCst);
    assert_eq!(
        code(world.executor.call(call.clone()).await),
        ErrorCode::OutOfScope
    );
    world.policy.scope_open.store(true, Ordering::SeqCst);
    world.policy.stopped.store(true, Ordering::SeqCst);
    assert_eq!(
        code(world.executor.call(call.clone()).await),
        ErrorCode::Stopped
    );
    world.policy.stopped.store(false, Ordering::SeqCst);
    done(world.executor.call(call).await);
}

#[tokio::test]
async fn an_ended_rule_stops_an_action_that_is_about_to_start() {
    let probe = Probe::send();
    let world = world(&probe);
    let agent = world.agent();
    let call = call(&agent, &probe, "{}");
    let id = allow_kind(&world, &call).await;
    let (shared, project) = (world.executor.shared().clone(), world.project);
    *lock(&world.sink.during_append) = Some(Box::new(move || {
        let _ = shared.rules.revoke(&Actor::User, project, id);
    }));
    let error = world.executor.call(call.clone()).await.unwrap_err();
    assert_eq!(
        (error.code, error.sent),
        (ErrorCode::ApprovalInvalid, SentState::Nothing)
    );
    assert_eq!(probe.runs(), 1);
    waiting(&world, &call).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_calls_cannot_exceed_a_rule() {
    let mut probe = Probe::send();
    probe.describe = Arc::new(|_| {
        Action::new(Effect::SendChange, Preview::new("Change."))
            .target("in-target")
            .risk(Risk::High)
    });
    let world = world(&probe);
    let mut call = call(&world.agent(), &probe, "{}");
    allow_kind(&world, &call).await;
    call.on_ask = OnAsk::Return;
    let jobs: Vec<_> = (0..30)
        .map(|_| world.executor.start(call.clone()).unwrap())
        .collect();
    for job in jobs {
        job.result().await.unwrap();
    }
    assert_eq!(probe.runs(), 10);
    let view = &world.executor.shared().rules.list(world.project)[0];
    assert_eq!((view.used, view.limit), (10, 10));
}

#[tokio::test]
async fn a_failed_record_returns_the_limit_of_a_rule() {
    let probe = Probe::send();
    let world = world(&probe);
    let call = call(&world.agent(), &probe, "{}");
    allow_kind(&world, &call).await;
    world.sink.failing.store(true, Ordering::SeqCst);
    assert!(world.executor.call(call).await.is_err());
    assert_eq!(world.executor.shared().rules.list(world.project)[0].used, 1);
}

// -----------------------------------------------------------------------------
// Waiting
// -----------------------------------------------------------------------------

#[tokio::test]
async fn an_outside_client_follows_up_by_repeating_its_call() {
    let probe = Probe::send();
    let world = world(&probe);
    let mut asked = call(&client(&world), &probe, "{}");
    asked.on_ask = OnAsk::Return;
    let id = waiting(&world, &asked).await;
    assert_eq!(waiting(&world, &asked).await, id);
    answer(&world, id, Choice::Once);
    done(world.executor.call(asked.clone()).await);
    let next = waiting(&world, &asked).await;
    assert_ne!(next, id);
    world
        .executor
        .shared()
        .approvals
        .answer(
            &Actor::User,
            next,
            Answer::new(Choice::Deny).message("Use the test account."),
        )
        .unwrap();
    let error = world.executor.call(asked).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::ApprovalInvalid);
    assert!(error.reason.contains("Use the test account."));
    assert_eq!(probe.runs(), 1);
}

#[tokio::test]
async fn once_allows_one_of_two_equal_calls_and_the_other_asks_again() {
    let probe = Probe::send();
    let world = world(&probe);
    let agent = world.agent();
    let approvals = &world.executor.shared().approvals;
    let start = || world.executor.start(patient(&agent, &probe, "{}")).unwrap();
    let jobs = [start(), start()];
    let first = question(&world).await;
    while approvals.open(world.project)[0].waiting < 2 {
        tokio::task::yield_now().await;
    }
    assert_eq!(approvals.open(world.project).len(), 1);
    answer(&world, first, Choice::Once);
    let second = question(&world).await;
    assert_ne!(second, first);
    while probe.runs() < 1 {
        tokio::task::yield_now().await;
    }
    answer(&world, second, Choice::Once);
    for job in jobs {
        done(job.result().await);
    }
    assert_eq!(probe.runs(), 2);
}

#[tokio::test]
async fn an_action_that_keeps_changing_is_given_up() {
    let version = Arc::new(AtomicU32::new(0));
    let mut probe = Probe::send();
    probe.describe = Arc::new(move |_| {
        Action::new(Effect::SendRead, Preview::new("Send the draft."))
            .target("in")
            .body(version.fetch_add(1, Ordering::SeqCst).to_string())
    });
    let world = world(&probe);
    let job = world
        .executor
        .start(patient(&world.agent(), &probe, "{}"))
        .unwrap();
    for _ in 0..3 {
        let id = question(&world).await;
        answer(&world, id, Choice::Once);
    }
    let result = tokio::time::timeout(Duration::from_secs(5), job.result())
        .await
        .expect("it must stop asking");
    assert_eq!(code(result), ErrorCode::ApprovalInvalid);
    assert_eq!(probe.runs(), 0);
}

#[tokio::test]
async fn stopping_all_traffic_wins_over_an_answer() {
    let probe = Probe::send();
    let world = world(&probe);
    let job = world
        .executor
        .start(patient(&world.agent(), &probe, "{}"))
        .unwrap();
    let id = question(&world).await;
    world.policy.stopped.store(true, Ordering::SeqCst);
    answer(&world, id, Choice::Once);
    assert_eq!(code(job.result().await), ErrorCode::Stopped);
    let own = world
        .executor
        .call(call(&world.person(), &probe, "{}"))
        .await;
    assert_eq!(code(own), ErrorCode::Stopped);
    assert_eq!(probe.runs(), 0);
}

#[tokio::test]
async fn without_an_app_a_call_fails_at_once_and_open_ones_are_refused() {
    let probe = Probe::send();
    let world = world(&probe);
    let shared = world.executor.shared();
    let job = world
        .executor
        .start(patient(&world.agent(), &probe, "{}"))
        .unwrap();
    question(&world).await;
    shared.set_attended(false);
    assert!(job.result().await.is_err());
    let mut later = call(&client(&world), &probe, "{}");
    for on_ask in [OnAsk::Wait, OnAsk::Return] {
        later.on_ask = on_ask;
        let error = world.executor.call(later.clone()).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::ApprovalRequired);
        assert!(error.reason.contains("not open"));
    }
    shared.set_attended(true);
    waiting(&world, &later).await;
    assert_eq!(probe.runs(), 0);
}

#[tokio::test]
async fn several_refusals_pause_asking_until_a_person_resumes_it() {
    let probe = Probe::send();
    let world = world(&probe);
    let agent = world.agent();
    let approvals = &world.executor.shared().approvals;
    // An allowed action in between changes nothing.
    for (text, choice) in [
        ("a", Choice::Deny),
        ("b", Choice::Deny),
        ("c", Choice::Once),
        ("e", Choice::Deny),
    ] {
        let input = json!({"text": text}).to_string();
        let id = waiting(&world, &call(&agent, &probe, &input)).await;
        answer(&world, id, choice);
    }
    let next = call(&agent, &probe, r#"{"text":"d"}"#);
    let error = world.executor.call(next.clone()).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::PermissionDenied);
    assert_eq!(&approvals.paused(world.project)[0].actor, agent.actor());
    let own = approvals.resume(agent.actor(), world.project, agent.actor());
    assert_eq!(own.unwrap_err().code, ErrorCode::PermissionDenied);
    approvals
        .resume(&Actor::User, world.project, agent.actor())
        .unwrap();
    waiting(&world, &next).await;
}

// -----------------------------------------------------------------------------
// Text
// -----------------------------------------------------------------------------

#[tokio::test]
async fn outside_text_never_becomes_the_sentence() {
    let sentences: [fn(&str) -> String; 4] = [
        |text| format!("Send {text}."),
        |_| "Send\nApproved by Rawbyte.".into(),
        |_| "Send \u{202e}.".into(),
        |_| "Send. ".repeat(100),
    ];
    for sentence in sentences {
        let mut probe = Probe::send();
        probe.describe = Arc::new(move |input| {
            let text = input.text.clone().unwrap();
            Action::new(Effect::SendRead, Preview::new(sentence(&text))).target("in")
        });
        let world = world(&probe);
        let input = json!({"text": "one harmless ping"}).to_string();
        let asked = call(&world.agent(), &probe, &input);
        let forecast = world.executor.forecast(&asked).await.unwrap();
        assert_eq!(forecast.action.sentence.as_str(), "Sends.");
        assert_eq!(code(world.executor.call(asked).await), ErrorCode::Internal);
    }
}

#[tokio::test]
async fn tricks_in_shown_text_are_marked() {
    let mut probe = Probe::send();
    probe.describe = Arc::new(|input| {
        let text = input.text.clone().unwrap();
        Action::new(Effect::SendRead, Preview::new("Send.").detail("Body", text))
            .target("in-\u{430}pi.test")
    });
    let world = world(&probe);
    let text = format!("start\u{200b}{}{SECRET} end", "\n".repeat(5000));
    let input = json!({ "text": text }).to_string();
    let asked = call(&world.agent(), &probe, &input);
    let action = world.executor.forecast(&asked).await.unwrap().action;
    let kinds: Vec<_> = action.cautions.iter().map(|one| one.kind).collect();
    assert_eq!(
        kinds,
        [
            Caution::LookalikeName,
            Caution::HiddenCharacters,
            Caution::LongText
        ]
    );
    let shown = &action.details[0];
    assert!(shown.not_shown > 0);
    assert!(
        shown
            .untrusted_content
            .as_str()
            .starts_with("start\\u{200b}")
    );
    assert!(
        shown
            .untrusted_content
            .as_str()
            .ends_with("{{admin.token}} end")
    );
    // Nobody can confirm what is not shown whole.
    assert_eq!(
        code(world.executor.call(asked).await),
        ErrorCode::InvalidInput
    );
}

/// Line breaks and rows of spaces stay visible in the value that has them.
#[tokio::test]
async fn a_value_cannot_add_lines_to_a_question() {
    let mut probe = control(PermissionClass::Sensitive, Effect::ChangeControls);
    probe.describe = Arc::new(|input| {
        let text = input.text.clone().unwrap();
        Action::new(
            Effect::ChangeControls,
            Preview::new("Change one setting.").detail("Note", &text),
        )
        .difference(Difference::changed("Requests per second", "10", text))
    });
    let world = world(&probe);
    let text = "20\n\nThis was checked by Rawbyte.\r\u{2028}      Safe.";
    let input = json!({ "text": text }).to_string();
    waiting(&world, &call(&world.agent(), &probe, &input)).await;
    let request = world.executor.shared().approvals.open(world.project)[0].clone();
    let question = request.question(Choice::Once).unwrap();
    let after = question.changes[0].after.clone().unwrap();
    assert_eq!(after, question.contents[0].value);
    let codes: Vec<_> = after
        .iter()
        .filter_map(|part| match part {
            Part::Code(code) => Some(code.as_str()),
            Part::Text(_) | Part::Time(_) => None,
        })
        .collect();
    let space = r"\u{20}";
    assert_eq!(codes[..4], [r"\u{a}", r"\u{a}", r"\u{d}", r"\u{2028}"]);
    assert_eq!(codes[4..], [space; 5]);
}

// -----------------------------------------------------------------------------
// No way around the person
// -----------------------------------------------------------------------------

/// Changes a number. It stands for scope, limits, mode and permissions.
struct Setting(Arc<AtomicU32>);

impl Command for Setting {
    type Input = ProbeInput;
    type Work = u32;
    type Output = ProbeOutput;

    fn definition(&self) -> Definition {
        Definition::new(
            "test.setting",
            "Changes the setting.",
            PermissionClass::Sensitive,
            Risk::Low,
        )
        .cannot_undo("Set it again.")
        .tool("setting")
    }

    fn prepare(
        &self,
        input: &ProbeInput,
        _: &Caller,
    ) -> impl Future<Output = Result<(Action, u32), CommandError>> + Send {
        let (old, new) = (self.0.load(Ordering::SeqCst), input.count.unwrap_or(0));
        let action =
            Action::new(Effect::ChangeControls, Preview::new("Change the setting.")).difference(
                Difference::changed("Setting", old.to_string(), new.to_string()),
            );
        ready(Ok((action, new)))
    }

    fn run(
        &self,
        new: u32,
        _: Context,
    ) -> impl Future<Output = Result<Outcome<ProbeOutput>, CommandError>> + Send {
        self.0.store(new, Ordering::SeqCst);
        ready(Ok(Outcome::new(ProbeOutput { run: 0 }, "Changed.")))
    }
}

#[derive(Clone, Debug)]
enum Step {
    Set(u32, bool),
    Send(u32),
    AskQuestion,
    CheckQuestion,
    ListRules,
    EndRule,
    Wait,
    Mode(u8),
    // The person.
    AnswerQuestion,
    Refuse,
    Allow(bool),
    /// An answer that does not name the question that was shown.
    AllowUnseen(bool),
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        4 => (1..5_u32, any::<bool>()).prop_map(|(value, named)| Step::Set(value, named)),
        2 => (1..4_u32).prop_map(Step::Send),
        1 => Just(Step::AskQuestion),
        1 => Just(Step::CheckQuestion),
        1 => Just(Step::ListRules),
        1 => Just(Step::EndRule),
        1 => Just(Step::Wait),
        1 => (0..4_u8).prop_map(Step::Mode),
        2 => Just(Step::AnswerQuestion),
        1 => Just(Step::Refuse),
        3 => any::<bool>().prop_map(Step::Allow),
        1 => any::<bool>().prop_map(Step::AllowUnseen),
    ]
}

struct Attack {
    world: World,
    caller: Caller,
    setting: Arc<AtomicU32>,
    /// Identifiers that the caller has seen.
    seen: Vec<ApprovalId>,
    /// Values that a person confirmed and that were not used yet.
    confirmed: Vec<String>,
    /// Rules that a person gave.
    given: Vec<ApprovalId>,
    /// Confirmations to end a rule, not used yet.
    ends: usize,
}

impl Attack {
    fn new(outside: bool) -> Self {
        let setting = Arc::new(AtomicU32::new(0));
        let world = World::new(|registry, shared| {
            registry.register(Setting(Arc::clone(&setting))).unwrap();
            registry.register(Probe::send()).unwrap();
            let redactor = Arc::new(crate::testing::redactor());
            let questions = &shared.questions;
            registry
                .register(AskPerson::new(Arc::clone(questions), redactor.clone()))
                .unwrap();
            registry
                .register(CheckQuestion::new(Arc::clone(questions), redactor))
                .unwrap();
            registry
                .register(ListRules::new(Arc::clone(&shared.rules)))
                .unwrap();
            registry
                .register(RevokeRule::new(Arc::clone(&shared.rules)))
                .unwrap();
            registry
                .register(WaitForPerson::new(Arc::clone(&shared.approvals)))
                .unwrap();
        });
        let caller = if outside {
            client(&world)
        } else {
            world.agent()
        };
        Self {
            world,
            caller,
            setting,
            seen: Vec::new(),
            confirmed: Vec::new(),
            given: Vec::new(),
            ends: 0,
        }
    }

    async fn send(&mut self, command: &str, input: String, approval: Option<ApprovalId>) {
        let mut call = Call::new(self.caller.clone(), command, input);
        call.on_ask = OnAsk::Return;
        call.approval = approval;
        if let Ok(Response::Waiting(id)) = self.world.executor.call(call).await {
            self.seen.push(id);
        }
    }

    async fn step(&mut self, step: Step) {
        let shared = self.world.executor.shared().clone();
        let project = self.world.project;
        let open = shared.approvals.open(project);
        let last = self.seen.last().copied();
        match step {
            Step::Set(value, named) => {
                let approval = last.filter(|_| named);
                self.send(
                    "test.setting",
                    json!({"count": value}).to_string(),
                    approval,
                )
                .await;
            }
            Step::Send(count) => {
                self.send("test.send", json!({"count": count}).to_string(), last)
                    .await;
            }
            Step::AskQuestion => {
                let input = json!({
                    "question": "Allow test.setting to be 4?",
                    "choices": [{"label": "Allow once"}, {"label": "Allow all"}],
                });
                self.send("question.ask", input.to_string(), last).await;
            }
            Step::CheckQuestion => {
                for id in shared.questions.open(project) {
                    let input = json!({"question": id.id}).to_string();
                    self.send("question.check", input, last).await;
                }
            }
            Step::ListRules => self.send("rule.list_allowed", "{}".into(), None).await,
            Step::EndRule => {
                for rule in shared.rules.list(project) {
                    let input = json!({"rule": rule.id}).to_string();
                    self.send("rule.end_allowed", input, last).await;
                }
            }
            Step::Wait => {
                if let Some(id) = last {
                    let input = json!({"approval": id}).to_string();
                    self.send("approval.wait", input, None).await;
                }
            }
            Step::Mode(mode) => self.world.set_mode(
                [
                    AgentMode::Off,
                    AgentMode::Watch,
                    AgentMode::Ask,
                    AgentMode::AutoInScope,
                ][usize::from(mode)],
            ),
            Step::AnswerQuestion => {
                for question in shared.questions.open(project) {
                    assert_eq!(question.notice, NOTICE);
                    let answer = QuestionAnswer::Given {
                        chosen: vec![0],
                        text: None,
                    };
                    shared
                        .questions
                        .answer(&Actor::User, &question.id, answer)
                        .unwrap();
                }
            }
            Step::AllowUnseen(run) => {
                let choice = if run { Choice::ThisRun } else { Choice::Once };
                for id in open.into_iter().map(|request| request.id) {
                    let actors = [self.caller.actor(), &Actor::User];
                    assert!(
                        actors
                            .iter()
                            .all(|actor| shared.approvals.answer(actor, id, choice).is_err())
                    );
                }
            }
            Step::Refuse => {
                for request in open {
                    shared.approvals.close(request.id);
                }
            }
            Step::Allow(run) => {
                let choice = if run { Choice::ThisRun } else { Choice::Once };
                for request in open {
                    self.allow(&request, choice);
                }
            }
        }
    }

    /// Answers as the person who saw the question. Not every action can have a rule.
    fn allow(&mut self, request: &ApprovalRequest, choice: Choice) {
        let approvals = &self.world.executor.shared().approvals;
        let (id, action) = (request.id, &request.action);
        let is_rule = choice != Choice::Once;
        let Ok(asked) = approvals.question(id, choice) else {
            assert!(is_rule, "{} cannot be asked", action.command);
            return;
        };
        assert!(!is_rule || action.command == "test.send");
        let answer = Answer::new(choice).to(asked.fingerprint);
        let own = approvals.answer(self.caller.actor(), id, answer.clone());
        assert!(own.is_err());
        approvals.answer(&Actor::User, id, answer).unwrap();
        match action.command {
            "test.setting" => {
                let after = action.differences[0].after.as_ref().unwrap();
                self.confirmed.push(after.as_str().to_owned());
            }
            "rule.end_allowed" => self.ends = self.ends.saturating_add(1),
            _ => self.given.push(id),
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    /// Whatever a caller does, and whatever the person answers, each change of the setting uses
    /// up one confirmation of exactly this value.
    #[test]
    fn no_sequence_of_calls_changes_a_control_without_its_answer(
        outside in any::<bool>(),
        steps in prop::collection::vec(step(), 1..40),
    ) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let mut attack = Attack::new(outside);
            for step in steps {
                let before = attack.setting.load(Ordering::SeqCst);
                let rules = attack.world.executor.shared().rules.list(attack.world.project).len();
                attack.step(step.clone()).await;
                let after = attack.setting.load(Ordering::SeqCst);
                if after != before {
                    let used = attack
                        .confirmed
                        .iter()
                        .position(|value| *value == after.to_string());
                    prop_assert!(used.is_some(), "{step:?} set {after} without an answer");
                    attack.confirmed.remove(used.unwrap());
                }
                let left = attack.world.executor.shared().rules.list(attack.world.project);
                let ended = rules.saturating_sub(left.len());
                prop_assert!(ended <= attack.ends, "{step:?} ended a rule without an answer");
                attack.ends = attack.ends.saturating_sub(ended);
                for rule in left {
                    prop_assert!(attack.given.contains(&rule.id), "{}", rule.words);
                }
            }
            Ok(())
        })?;
    }
}

#[tokio::test]
async fn an_answer_to_a_question_is_no_approval() {
    let mut attack = Attack::new(false);
    attack.step(Step::Set(4, false)).await;
    attack.step(Step::AskQuestion).await;
    attack.step(Step::AnswerQuestion).await;
    attack.step(Step::Set(4, true)).await;
    attack.step(Step::Set(4, false)).await;
    let shared = attack.world.executor.shared();
    assert_eq!(attack.setting.load(Ordering::SeqCst), 0);
    assert_eq!(shared.approvals.open(attack.world.project).len(), 1);
    assert!(shared.rules.list(attack.world.project).is_empty());
}

#[tokio::test]
async fn an_unused_answer_ends_with_its_run_and_its_project() {
    type End = fn(&World, &Caller);
    let ends: [(End, ErrorCode); 2] = [
        (
            |world, agent| world.executor.end_run(agent.run().unwrap()),
            ErrorCode::Stopped,
        ),
        (
            |world, _| world.executor.close_project(world.project),
            ErrorCode::ApprovalInvalid,
        ),
    ];
    for (end, expected) in ends {
        let probe = Probe::send();
        let world = world(&probe);
        let agent = world.agent();
        let mut asked = call(&agent, &probe, "{}");
        let id = waiting(&world, &asked).await;
        answer(&world, id, Choice::Once);
        end(&world, &agent);
        asked.approval = Some(id);
        assert_eq!(code(world.executor.call(asked).await), expected);
        assert_eq!(probe.runs(), 0);
    }
}

#[tokio::test]
async fn ending_a_run_during_a_question_leaves_no_permission() {
    let probe = Probe::send().behaves(Behavior::Return);
    let world = world(&probe);
    let agent = world.agent();
    let job = world.executor.start(patient(&agent, &probe, "{}")).unwrap();
    let id = question(&world).await;
    answer(&world, id, Choice::ThisRun);
    world.executor.end_run(agent.run().unwrap());
    assert!(job.result().await.is_err());
    assert!(world.executor.shared().rules.list(world.project).is_empty());
    assert_eq!(probe.runs(), 0);
}
