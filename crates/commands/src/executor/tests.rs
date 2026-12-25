//! Tests of the whole path. Each control has a test that fails when the control is removed.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use rawbyte_core::{
    Actor, AgentMode, CommandError, ErrorCode, PermissionClass, RetrySafety, Risk, SentState,
    id::{ApprovalId, IdentityId},
};
use serde_json::json;
use tokio::sync::Notify;

use crate::{
    Action, Call, Caller, Definition, Effect, ErrorReply, Limits, OnAsk, Outlook, Preview, Reply,
    Response,
    activity::Verifier,
    approval::Choice,
    grant::{Plan, PlannedChange, RUN_LIFETIME},
    job::JobState,
    lock,
    testing::{Behavior, Probe, SECRET, World},
};

fn world(probe: &Probe) -> World {
    World::new(|registry, _| registry.register(probe.clone()).unwrap())
}

fn call(caller: &Caller, probe: &Probe, input: &str) -> Call {
    Call::new(caller.clone(), probe.definition.name, input)
}

fn done(result: Result<Response, CommandError>) -> Arc<Reply> {
    match result.unwrap() {
        Response::Done(reply) => reply,
        Response::Waiting(id) => panic!("it waits for {id}"),
    }
}

async fn waiting(world: &World, call: &Call) -> ApprovalId {
    let mut call = call.clone();
    call.on_ask = OnAsk::Return;
    match world.executor.call(call).await.unwrap() {
        Response::Waiting(id) => id,
        Response::Done(_) => panic!("it ran without a person"),
    }
}

/// Waits until a question is open.
async fn question(world: &World) -> ApprovalId {
    loop {
        if let Some(request) = world
            .executor
            .shared()
            .approvals
            .open(world.project)
            .first()
        {
            return request.id;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
}

fn answer(world: &World, id: ApprovalId, choice: Choice) {
    world
        .executor
        .shared()
        .approvals
        .answer(&Actor::User, id, choice)
        .unwrap();
}

fn approve_plan(world: &World, caller: &Caller, plan: Plan) {
    world
        .executor
        .shared()
        .grants
        .approve_plan(&Actor::User, caller.holder().unwrap(), plan, RUN_LIFETIME)
        .unwrap();
}

fn assert_chain(world: &World) {
    let mut verifier = Verifier::new(world.project, None);
    for entry in lock(&world.sink.entries).iter() {
        verifier.push(entry).unwrap();
    }
    assert!(verifier.finish().unwrap().unfinished.is_empty());
}

// -----------------------------------------------------------------------------
// Decisions
// -----------------------------------------------------------------------------

#[tokio::test]
async fn a_person_runs_a_command_and_it_is_recorded_before_and_after() {
    let probe = Probe::send();
    let world = world(&probe);
    let reply = done(
        world
            .executor
            .call(call(&world.person(), &probe, "{}"))
            .await,
    );
    assert!(reply.ok);
    assert_eq!(reply.data, json!({"run": 1}));
    assert_eq!(world.sink.phases(), ["started", "finished"]);
    let body = &world.sink.bodies()[1];
    assert_eq!(body["actor"]["kind"], "user");
    assert_eq!(body["targets"], json!(["in-target"]));
    assert_eq!(body["result"]["status"], "ok");
    assert_eq!(body["action"], json!(reply.action.to_string()));
    assert_chain(&world);
}

#[tokio::test]
async fn off_and_watch_never_reach_the_command() {
    let described = Arc::new(AtomicUsize::new(0));
    let mut probe = Probe::send();
    let count = Arc::clone(&described);
    probe.describe = Arc::new(move |_| {
        count.fetch_add(1, Ordering::SeqCst);
        Action::new(Effect::SendRead, Preview::new("Send.")).target("in")
    });
    let world = world(&probe);
    for mode in [AgentMode::Off, AgentMode::Watch] {
        world.set_mode(mode);
        let error = world
            .executor
            .call(call(&world.agent(), &probe, "{}"))
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::PermissionDenied);
    }
    assert_eq!(probe.runs(), 0);
    assert_eq!(described.load(Ordering::SeqCst), 0);
    assert_eq!(world.sink.phases(), ["refused", "refused"]);
}

#[tokio::test]
async fn out_of_scope_is_refused_for_everyone_and_every_target_counts() {
    let mut probe = Probe::send();
    probe.describe = Arc::new(|_| {
        Action::new(Effect::SendRead, Preview::new("Send."))
            .target("in-one")
            .target("out")
    });
    let world = world(&probe);
    world.set_mode(AgentMode::AutoInScope);
    let agent = world.agent();
    approve_plan(
        &world,
        &agent,
        Plan {
            requests: 10,
            ..Plan::default()
        },
    );
    for caller in [world.person(), agent] {
        let error = world
            .executor
            .call(call(&caller, &probe, "{}"))
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::OutOfScope);
        assert_eq!(error.sent, SentState::Nothing);
    }
    assert_eq!(probe.runs(), 0);
}

#[tokio::test]
async fn a_command_cannot_do_more_than_it_declares() {
    let effects: [fn() -> Action; 4] = [
        || Action::new(Effect::DeleteForGood, Preview::new("Delete.")),
        || {
            Action::new(
                Effect::RevealSecret { kind: "token" },
                Preview::new("Show."),
            )
        },
        || Action::new(Effect::SendRead, Preview::new("Send to nobody.")),
        || {
            Action::new(Effect::SendRead, Preview::new("Send nothing."))
                .target("in")
                .requests(0)
        },
    ];
    for effect in effects {
        let mut probe = Probe::send();
        probe.describe = Arc::new(move |_| effect());
        let world = world(&probe);
        let error = world
            .executor
            .call(call(&world.person(), &probe, "{}"))
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::Internal);
        assert_eq!(probe.runs(), 0);
    }
}

#[tokio::test]
async fn denial_of_service_is_blocked_until_a_person_switches_it_on() {
    let mut probe = Probe::send();
    probe.describe = Arc::new(|_| {
        Action::new(Effect::SendRead, Preview::new("Flood."))
            .target("in")
            .denial_of_service(true)
    });
    let world = world(&probe);
    let error = world
        .executor
        .call(call(&world.person(), &probe, "{}"))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::PermissionDenied);
    world.policy.denial_of_service.store(true, Ordering::SeqCst);
    waiting(&world, &call(&world.agent(), &probe, "{}")).await;
    done(
        world
            .executor
            .call(call(&world.person(), &probe, "{}"))
            .await,
    );
}

#[tokio::test]
async fn auto_mode_spends_the_plan_and_then_asks() {
    let probe = Probe::send();
    let world = world(&probe);
    world.set_mode(AgentMode::AutoInScope);
    let agent = world.agent();
    waiting(&world, &call(&agent, &probe, "{}")).await;
    approve_plan(
        &world,
        &agent,
        Plan {
            requests: 3,
            ..Plan::default()
        },
    );
    done(
        world
            .executor
            .call(call(&agent, &probe, r#"{"count":2}"#))
            .await,
    );
    waiting(&world, &call(&agent, &probe, r#"{"count":2}"#)).await;
    done(
        world
            .executor
            .call(call(&agent, &probe, r#"{"count":1}"#))
            .await,
    );
    waiting(&world, &call(&agent, &probe, r#"{"count":1}"#)).await;
    assert_eq!(probe.runs(), 2);
    assert_eq!(world.sink.bodies()[0]["decision"], "allowed_by_plan");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_calls_cannot_overspend_a_plan() {
    let probe = Probe::send();
    let world = world(&probe);
    world.set_mode(AgentMode::AutoInScope);
    let agent = world.agent();
    approve_plan(
        &world,
        &agent,
        Plan {
            requests: 5,
            ..Plan::default()
        },
    );
    let calls: Vec<_> = (0..20)
        .map(|_| {
            let mut call = call(&agent, &probe, "{}");
            call.on_ask = OnAsk::Return;
            world.executor.start(call).unwrap()
        })
        .collect();
    for job in calls {
        job.result().await.unwrap();
    }
    assert_eq!(probe.runs(), 5);
}

#[tokio::test]
async fn a_plan_must_name_changes_and_identities_and_never_covers_high_risk() {
    let identity = IdentityId::new();
    let mut probe = Probe::send();
    probe.describe = Arc::new(move |input| {
        Action::new(Effect::SendChange, Preview::new("Change."))
            .target("in-target")
            .identity(identity)
            .risk(if input.count == Some(9) {
                Risk::High
            } else {
                Risk::Low
            })
    });
    let world = world(&probe);
    world.set_mode(AgentMode::AutoInScope);
    let agent = world.agent();
    let change = PlannedChange {
        command: "test.send".into(),
        target: "in-target".into(),
    };
    let normal = call(&agent, &probe, "{}");
    for (identities, changes) in [
        (vec![], vec![change.clone()]),
        (vec![identity], vec![]),
        (vec![IdentityId::new()], vec![change.clone()]),
    ] {
        approve_plan(
            &world,
            &agent,
            Plan {
                requests: 10,
                identities: identities.into_iter().collect(),
                changes: changes.into_iter().collect(),
            },
        );
        waiting(&world, &normal).await;
    }
    approve_plan(
        &world,
        &agent,
        Plan {
            requests: 10,
            identities: [identity].into(),
            changes: [change.clone()].into(),
        },
    );
    done(world.executor.call(normal.clone()).await);
    waiting(&world, &call(&agent, &probe, r#"{"count":9}"#)).await;

    // The caller's own identity needs no entry in the plan.
    approve_plan(
        &world,
        &agent,
        Plan {
            requests: 10,
            changes: [change].into(),
            ..Plan::default()
        },
    );
    let own = agent.clone().as_identity(identity);
    done(world.executor.call(call(&own, &probe, "{}")).await);
}

#[tokio::test]
async fn deleting_and_changing_controls_is_for_people() {
    for (class, effect) in [
        (PermissionClass::Destructive, Effect::DeleteForGood),
        (PermissionClass::Sensitive, Effect::ChangeControls),
    ] {
        let probe = Probe::new(
            Definition::new("test.control", "Works.", class, Risk::Low),
            move |_| Action::new(effect, Preview::new("Work.")),
        );
        let world = world(&probe);
        for mode in [AgentMode::Ask, AgentMode::AutoInScope] {
            world.set_mode(mode);
            let error = world
                .executor
                .call(call(&world.agent(), &probe, "{}"))
                .await
                .unwrap_err();
            assert_eq!(error.code, ErrorCode::PermissionDenied);
        }
        done(
            world
                .executor
                .call(call(&world.person(), &probe, "{}"))
                .await,
        );
        assert_eq!(probe.runs(), 1);
    }
}

#[tokio::test]
async fn revealing_a_secret_asks_and_names_its_type() {
    let probe = Probe::new(
        Definition::new(
            "test.reveal",
            "Shows a value.",
            PermissionClass::Sensitive,
            Risk::Low,
        ),
        |_| {
            Action::new(
                Effect::RevealSecret {
                    kind: "session cookie",
                },
                Preview::new("Show one value to the agent."),
            )
        },
    );
    let world = world(&probe);
    world.set_mode(AgentMode::AutoInScope);
    waiting(&world, &call(&world.agent(), &probe, "{}")).await;
    let open = world.executor.shared().approvals.open(world.project);
    assert_eq!(open[0].action.secret_kind, Some("session cookie"));
}

// -----------------------------------------------------------------------------
// Approvals
// -----------------------------------------------------------------------------

#[tokio::test]
async fn a_waiting_call_continues_after_the_answer() {
    for (choice, runs) in [(Choice::Once, 1), (Choice::Deny, 0)] {
        let probe = Probe::send();
        let world = world(&probe);
        let job = world
            .executor
            .start(call(&world.agent(), &probe, "{}"))
            .unwrap();
        let id = question(&world).await;
        assert!(matches!(job.state(), JobState::WaitingForPerson(open) if open == id));
        assert_eq!(probe.runs(), 0);
        answer(&world, id, choice);
        let result = job.result().await;
        assert_eq!(result.is_ok(), choice == Choice::Once);
        assert_eq!(probe.runs(), runs);
        let body = &world.sink.bodies()[0];
        if choice == Choice::Once {
            assert_eq!(body["decision"], "approved_once");
            assert_eq!(body["approval"], json!(id.to_string()));
        } else {
            assert_eq!(body["phase"], "refused");
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_approval_runs_one_of_many_concurrent_calls() {
    let probe = Probe::send();
    let world = world(&probe);
    let agent = world.agent();
    let mut call = call(&agent, &probe, "{}");
    let id = waiting(&world, &call).await;
    answer(&world, id, Choice::Once);
    call.approval = Some(id);
    let jobs: Vec<_> = (0..16)
        .map(|_| world.executor.start(call.clone()).unwrap())
        .collect();
    let mut succeeded = 0;
    for job in jobs {
        match job.result().await {
            Ok(_) => succeeded += 1,
            Err(error) => assert_eq!(error.code, ErrorCode::ApprovalInvalid),
        }
    }
    assert_eq!((succeeded, probe.runs()), (1, 1));
}

#[tokio::test]
async fn asking_again_for_the_same_action_does_not_open_a_second_question() {
    let probe = Probe::send();
    let world = world(&probe);
    let agent = world.agent();
    let first = waiting(&world, &call(&agent, &probe, "{}")).await;
    assert_eq!(waiting(&world, &call(&agent, &probe, "{}")).await, first);
    let other = waiting(&world, &call(&agent, &probe, r#"{"text":"b"}"#)).await;
    assert_ne!(other, first);
}

#[tokio::test]
async fn an_approval_does_not_fit_another_input() {
    let probe = Probe::send();
    let world = world(&probe);
    let agent = world.agent();
    let id = waiting(&world, &call(&agent, &probe, r#"{"text":"a"}"#)).await;
    answer(&world, id, Choice::Once);
    let mut changed = call(&agent, &probe, r#"{"text":"b"}"#);
    changed.approval = Some(id);
    let error = world.executor.call(changed).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::ApprovalInvalid);
    assert_eq!(probe.runs(), 0);
}

/// The draft changes while the person reads. The person approved the old bytes, so nothing is sent.
#[tokio::test]
async fn a_draft_that_changes_during_the_wait_is_not_sent() {
    let draft = Arc::new(Mutex::new("harmless".to_owned()));
    let mut probe = Probe::send();
    let stored = Arc::clone(&draft);
    probe.describe = Arc::new(move |_| {
        Action::new(Effect::SendRead, Preview::new("Send the draft."))
            .target("in")
            .body(lock(&stored).clone())
    });
    let world = world(&probe);
    let job = world
        .executor
        .start(call(&world.agent(), &probe, "{}"))
        .unwrap();
    let id = question(&world).await;
    "harmful".clone_into(&mut lock(&draft));
    answer(&world, id, Choice::Once);
    let error = job.result().await.unwrap_err();
    assert_eq!(error.code, ErrorCode::ApprovalInvalid);
    assert_eq!(probe.runs(), 0);
}

#[tokio::test]
async fn scope_mode_and_grants_are_checked_again_after_the_answer() {
    type Change = fn(&World);
    let changes: [(Change, ErrorCode); 3] = [
        (
            |world| world.policy.scope_open.store(false, Ordering::SeqCst),
            ErrorCode::OutOfScope,
        ),
        (
            |world| world.set_mode(AgentMode::Off),
            ErrorCode::PermissionDenied,
        ),
        (
            |world| world.policy.revoked.store(true, Ordering::SeqCst),
            ErrorCode::UnknownCommand,
        ),
    ];
    for (change, expected) in changes {
        let probe = Probe::send();
        let world = world(&probe);
        let job = world
            .executor
            .start(call(&world.agent(), &probe, "{}"))
            .unwrap();
        let id = question(&world).await;
        change(&world);
        answer(&world, id, Choice::Once);
        assert_eq!(job.result().await.unwrap_err().code, expected);
        assert_eq!(probe.runs(), 0);
    }
}

#[tokio::test]
async fn scope_that_closes_while_the_entry_is_stored_stops_the_action() {
    let probe = Probe::send();
    let world = world(&probe);
    let policy = Arc::clone(&world.policy);
    *lock(&world.sink.during_append) = Some(Box::new(move || {
        policy.scope_open.store(false, Ordering::SeqCst);
    }));
    let error = world
        .executor
        .call(call(&world.person(), &probe, "{}"))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::OutOfScope);
    assert_eq!(probe.runs(), 0);
    assert_eq!(world.sink.phases(), ["started", "finished"]);
}

#[tokio::test]
async fn a_run_approval_covers_only_the_same_action_until_the_run_ends() {
    let probe = Probe::send();
    let world = world(&probe);
    let agent = world.agent();
    let mut first = call(&agent, &probe, "{}");
    let id = waiting(&world, &first).await;
    answer(&world, id, Choice::ThisRun);
    first.approval = Some(id);
    done(world.executor.call(first).await);
    done(world.executor.call(call(&agent, &probe, "{}")).await);
    assert_eq!(world.sink.bodies()[2]["decision"], "approved_for_run");
    waiting(&world, &call(&agent, &probe, r#"{"text":"b"}"#)).await;
    waiting(&world, &call(&world.agent(), &probe, "{}")).await;
    world.executor.end_run(agent.run().unwrap());
    waiting(&world, &call(&agent, &probe, "{}")).await;
}

#[tokio::test(start_paused = true)]
async fn a_question_without_an_answer_expires() {
    let probe = Probe::send();
    let world = world(&probe);
    let error = world
        .executor
        .call(call(&world.agent(), &probe, "{}"))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::ApprovalInvalid);
    assert_eq!(probe.runs(), 0);
}

#[tokio::test]
async fn a_dropped_call_takes_its_question_with_it() {
    let probe = Probe::send();
    let world = world(&probe);
    let agent = world.agent();
    let id = {
        let waiting = world.executor.call(call(&agent, &probe, "{}"));
        tokio::select! {
            _ = waiting => panic!("nobody answered"),
            id = question(&world) => id,
        }
    };
    while !world.executor.shared().jobs.active(&agent).is_empty() {
        tokio::task::yield_now().await;
    }
    let approvals = &world.executor.shared().approvals;
    assert!(approvals.answer(&Actor::User, id, Choice::Once).is_err());
    assert_eq!(probe.runs(), 0);
}

#[tokio::test]
async fn the_question_shows_target_text_apart_and_without_secrets() {
    let probe = Probe::send();
    let world = world(&probe);
    let input = json!({"text": format!("{SECRET}\u{202e}")}).to_string();
    waiting(&world, &call(&world.agent(), &probe, &input)).await;
    let request = &world.executor.shared().approvals.open(world.project)[0];
    assert_eq!(request.action.sentence.as_str(), "Send one request.");
    let shown = serde_json::to_value(request).unwrap();
    assert_eq!(
        shown["action"]["details"][0]["untrusted_content"],
        "{{admin.token}}\\u{202e}"
    );
    assert!(!shown.to_string().contains(SECRET));
    assert!(
        request
            .action
            .undo_note
            .as_ref()
            .unwrap()
            .contains("cannot be undone")
    );
}

// -----------------------------------------------------------------------------
// Activity record
// -----------------------------------------------------------------------------

#[tokio::test]
async fn without_a_record_nothing_is_sent_revealed_or_destroyed() {
    for (class, effect) in [
        (PermissionClass::Send, Effect::SendRead),
        (PermissionClass::Sensitive, Effect::ChangeControls),
        (PermissionClass::Destructive, Effect::DeleteForGood),
    ] {
        let probe = Probe::new(
            Definition::new("test.act", "Acts.", class, Risk::Low),
            move |_| Action::new(effect, Preview::new("Act.")).target("in"),
        );
        let world = world(&probe);
        world.sink.failing.store(true, Ordering::SeqCst);
        let error = world
            .executor
            .call(call(&world.person(), &probe, "{}"))
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::Internal);
        assert_eq!((error.sent, probe.runs()), (SentState::Nothing, 0));

        world.sink.failing.store(false, Ordering::SeqCst);
        world.redactor.broken.store(true, Ordering::SeqCst);
        assert!(
            world
                .executor
                .call(call(&world.person(), &probe, "{}"))
                .await
                .is_err()
        );
        assert_eq!(probe.runs(), 0);
    }
}

#[tokio::test]
async fn a_failed_record_returns_the_plan_budget() {
    let probe = Probe::send();
    let world = world(&probe);
    world.set_mode(AgentMode::AutoInScope);
    let agent = world.agent();
    approve_plan(
        &world,
        &agent,
        Plan {
            requests: 1,
            ..Plan::default()
        },
    );
    world.sink.failing.store(true, Ordering::SeqCst);
    assert!(
        world
            .executor
            .call(call(&agent, &probe, "{}"))
            .await
            .is_err()
    );
    world.sink.failing.store(false, Ordering::SeqCst);
    done(world.executor.call(call(&agent, &probe, "{}")).await);
}

#[tokio::test]
async fn a_result_that_cannot_be_recorded_is_still_returned_with_a_warning() {
    let probe = Probe::send();
    let world = world(&probe);
    world.sink.accept.store(1, Ordering::SeqCst);
    let reply = done(
        world
            .executor
            .call(call(&world.person(), &probe, "{}"))
            .await,
    );
    assert_eq!(probe.runs(), 1);
    assert_eq!(reply.warnings.len(), 1);
    assert_eq!(world.sink.phases(), ["started"]);
}

#[tokio::test]
async fn no_secret_reaches_the_record_or_an_error() {
    let mut probe = Probe::send().behaves(Behavior::Fail(CommandError::before_send(
        ErrorCode::NotFound,
        format!("The server said {SECRET}."),
    )));
    probe.describe = Arc::new(|_| {
        Action::new(Effect::SendRead, Preview::new(format!("Send {SECRET}.")))
            .target(format!("in/{SECRET}"))
    });
    let world = world(&probe);
    let script = Caller::new(
        Actor::Script {
            name: SECRET.into(),
        },
        world.project,
    );
    let mut asked = call(&script, &probe, "{}");
    let id = waiting(&world, &asked).await;
    answer(&world, id, Choice::Once);
    asked.approval = Some(id);
    let error = world.executor.call(asked).await.unwrap_err();
    assert_eq!(error.reason, "The server said {{admin.token}}.");
    let stored = format!("{:?}", lock(&world.sink.entries));
    assert!(!stored.contains(SECRET));
    assert_eq!(stored.matches("{{admin.token}}").count(), 7, "{stored}");

    let bad = format!(r#"{{"{SECRET}":1}}"#);
    let error = world
        .executor
        .call(call(&script, &probe, &bad))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert!(!error.reason.contains(SECRET));
}

// -----------------------------------------------------------------------------
// Cancellation and time limits
// -----------------------------------------------------------------------------

fn quick() -> Limits {
    Limits {
        grace: Duration::from_millis(50),
        ..Limits::default()
    }
}

#[tokio::test]
async fn a_running_command_can_be_stopped_and_releases_what_it_holds() {
    for (behavior, forced, sent) in [
        (Behavior::UntilCancelled, false, SentState::Nothing),
        (Behavior::Hang, true, SentState::Unknown),
    ] {
        let probe = Probe::send().behaves(behavior);
        let world = World::with_limits(quick(), |registry, _| {
            registry.register(probe.clone()).unwrap();
        });
        let job = world
            .executor
            .start(call(&world.person(), &probe, "{}"))
            .unwrap();
        while probe.held.load(Ordering::SeqCst) == 0 {
            tokio::task::yield_now().await;
        }
        job.cancel();
        let error = job.result().await.unwrap_err();
        assert_eq!((error.code, error.sent), (ErrorCode::Cancelled, sent));
        assert_eq!(job.was_forced(), forced);
        assert_eq!(probe.held.load(Ordering::SeqCst), 0);
        assert_eq!(world.sink.phases(), ["started", "finished"]);
        assert_chain(&world);
    }
}

#[tokio::test]
async fn a_command_that_takes_too_long_is_stopped() {
    for behavior in [Behavior::UntilCancelled, Behavior::Hang] {
        let mut probe = Probe::send().behaves(behavior);
        probe.definition = probe.definition.timeout(Duration::from_millis(20));
        let world = World::with_limits(quick(), |registry, _| {
            registry.register(probe.clone()).unwrap();
        });
        let error = world
            .executor
            .call(call(&world.person(), &probe, "{}"))
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::TimedOut);
        assert_eq!(probe.held.load(Ordering::SeqCst), 0);
    }
}

#[tokio::test]
async fn cancelling_before_the_run_sends_nothing() {
    let probe = Probe::send();
    let world = world(&probe);

    // While a person is asked.
    let agent = world.agent();
    let job = world.executor.start(call(&agent, &probe, "{}")).unwrap();
    question(&world).await;
    job.cancel();
    assert_eq!(job.result().await.unwrap_err().code, ErrorCode::Cancelled);
    assert!(
        world
            .executor
            .shared()
            .approvals
            .open(world.project)
            .is_empty()
    );
    assert!(world.sink.phases().is_empty());

    // While the first entry is stored.
    let executor = world.executor.clone();
    let person = world.person();
    let owner = person.clone();
    *lock(&world.sink.during_append) = Some(Box::new(move || {
        for job in executor.shared().jobs.active(&owner) {
            job.cancel();
        }
    }));
    let error = world
        .executor
        .call(call(&person, &probe, "{}"))
        .await
        .unwrap_err();
    assert_eq!(
        (error.code, error.sent),
        (ErrorCode::Cancelled, SentState::Nothing)
    );
    assert_eq!(world.sink.phases(), ["started", "finished"]);
    assert_eq!(probe.runs(), 0);
    *lock(&world.sink.during_append) = None;
}

#[tokio::test(start_paused = true)]
async fn a_command_that_is_stuck_while_describing_can_be_stopped() {
    let mut probe = Probe::send();
    probe.stuck = true;
    let world = world(&probe);
    let start = || {
        world
            .executor
            .start(call(&world.person(), &probe, "{}"))
            .unwrap()
    };
    let job = start();
    tokio::task::yield_now().await;
    job.cancel();
    let error = job.result().await.unwrap_err();
    assert_eq!(
        (error.code, error.sent),
        (ErrorCode::Cancelled, SentState::Nothing)
    );
    let error = start().result().await.unwrap_err();
    assert_eq!(error.code, ErrorCode::TimedOut);
    assert_eq!(probe.runs(), 0);
}

#[tokio::test]
async fn cancelling_after_the_work_is_done_does_not_hide_the_result() {
    let probe = Probe::send();
    let world = world(&probe);
    let (executor, person, runs) = (
        world.executor.clone(),
        world.person(),
        Arc::clone(&probe.runs),
    );
    *lock(&world.sink.during_append) = Some(Box::new(move || {
        if runs.load(Ordering::SeqCst) == 1 {
            for job in executor.shared().jobs.active(&person) {
                job.cancel();
            }
        }
    }));
    let reply = world
        .executor
        .call(call(&world.person(), &probe, "{}"))
        .await;
    assert_eq!(done(reply).data["run"], 1);
    assert_eq!(world.sink.bodies()[1]["result"]["status"], "ok");
    *lock(&world.sink.during_append) = None;
}

#[tokio::test]
async fn dropping_a_call_cancels_it_but_its_end_is_recorded() {
    let probe = Probe::send().behaves(Behavior::UntilCancelled);
    let world = world(&probe);
    let person = world.person();
    let result = tokio::time::timeout(
        Duration::from_millis(50),
        world.executor.call(call(&person, &probe, "{}")),
    )
    .await;
    assert!(result.is_err());
    while !world.executor.shared().jobs.active(&person).is_empty() {
        tokio::task::yield_now().await;
    }
    assert_eq!(world.sink.phases(), ["started", "finished"]);
    assert_chain(&world);
}

#[tokio::test]
async fn a_panicking_command_is_recorded_and_not_called_safe() {
    let probe = Probe::send().behaves(Behavior::Panic);
    let world = world(&probe);
    let error = world
        .executor
        .call(call(&world.person(), &probe, "{}"))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Internal);
    assert_eq!(
        (error.sent, error.retry),
        (SentState::Unknown, RetrySafety::Unsafe)
    );
    assert_eq!(world.sink.phases(), ["started", "finished"]);
}

#[tokio::test]
async fn a_panic_while_describing_does_not_leave_callers_waiting() {
    let mut probe = Probe::send();
    probe.describe = Arc::new(|_| panic!("deliberate"));
    let world = world(&probe);
    let error = world
        .executor
        .call(call(&world.person(), &probe, "{}"))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Internal);
}

#[tokio::test]
async fn shutdown_stops_everything_and_refuses_new_calls() {
    let running = Probe::send().behaves(Behavior::UntilCancelled);
    let world = world(&running);
    let job = world
        .executor
        .start(call(&world.person(), &running, "{}"))
        .unwrap();
    let asking = world
        .executor
        .start(call(&world.agent(), &running, "{}"))
        .unwrap();
    question(&world).await;
    assert!(world.executor.shutdown(Duration::from_secs(5)).await);
    assert!(job.result().await.is_err());
    assert!(asking.result().await.is_err());
    let error = world
        .executor
        .start(call(&world.person(), &running, "{}"))
        .err()
        .unwrap();
    assert_eq!(error.code, ErrorCode::Stopped);
    assert_chain(&world);
}

// -----------------------------------------------------------------------------
// Operation IDs
// -----------------------------------------------------------------------------

fn named(caller: &Caller, probe: &Probe, input: &str, name: &str) -> Call {
    let mut call = call(caller, probe, input);
    call.operation = Some(name.parse().unwrap());
    call
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn repeating_a_call_returns_the_first_result_even_while_it_runs() {
    let ready = Arc::new(Notify::new());
    let probe = Probe::send().behaves(Behavior::WaitFor(Arc::clone(&ready)));
    let world = world(&probe);
    let person = world.person();
    let jobs: Vec<_> = (0..16)
        .map(|_| {
            let executor = world.executor.clone();
            let call = named(&person, &probe, "{}", "one");
            tokio::spawn(async move { executor.call(call).await })
        })
        .collect();
    tokio::time::sleep(Duration::from_millis(30)).await;
    ready.notify_one();
    let mut replies = Vec::new();
    for job in jobs {
        replies.push(done(job.await.unwrap()));
    }
    replies.push(done(
        world
            .executor
            .call(named(&person, &probe, "{}", "one"))
            .await,
    ));
    assert_eq!(probe.runs(), 1);
    assert!(replies.iter().all(|reply| reply == &replies[0]));
    assert_eq!(world.sink.bodies()[0]["operation"], "one");
}

#[tokio::test]
async fn an_operation_id_belongs_to_one_action_and_one_caller() {
    let probe = Probe::send();
    let world = world(&probe);
    let person = world.person();
    done(
        world
            .executor
            .call(named(&person, &probe, "{}", "one"))
            .await,
    );
    let error = world
        .executor
        .call(named(&person, &probe, r#"{"text":"b"}"#, "one"))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    done(
        world
            .executor
            .call(named(&person, &probe, "{}", "two"))
            .await,
    );
    assert_eq!(probe.runs(), 2);
    waiting(&world, &named(&world.agent(), &probe, "{}", "one")).await;
}

#[tokio::test]
async fn a_lost_connection_does_not_cancel_a_named_call() {
    let ready = Arc::new(Notify::new());
    let probe = Probe::send().behaves(Behavior::WaitFor(Arc::clone(&ready)));
    let world = world(&probe);
    let call = named(&world.person(), &probe, "{}", "one");
    let lost = tokio::time::timeout(Duration::from_millis(30), world.executor.call(call.clone()));
    assert!(lost.await.is_err());
    ready.notify_one();
    assert_eq!(done(world.executor.call(call).await).data["run"], 1);
    assert_eq!(probe.runs(), 1);
}

#[tokio::test]
async fn a_named_call_that_did_nothing_can_be_repeated_but_an_unclear_one_cannot() {
    let probe = Probe::send();
    let world = world(&probe);
    let mut call = named(&world.agent(), &probe, "{}", "one");
    let id = waiting(&world, &call).await;
    answer(&world, id, Choice::Once);
    call.approval = Some(id);
    done(world.executor.call(call).await);

    let failing = Probe::send().behaves(Behavior::Panic);
    let world = self::world(&failing);
    let call = named(&world.person(), &failing, "{}", "one");
    let first = world.executor.call(call.clone()).await;
    assert_eq!(world.executor.call(call).await, first);
    assert_eq!(failing.runs(), 1);
}

/// Forgetting an old name to make room could let its action happen twice.
#[tokio::test]
async fn a_full_list_of_operations_refuses_new_ones_and_keeps_the_old() {
    let probe = Probe::send();
    let world = world(&probe);
    let person = world.person();
    let send = |number: usize| {
        let call = named(&person, &probe, "{}", &number.to_string());
        let executor = world.executor.clone();
        async move { executor.call(call).await }
    };
    for number in 0..crate::operation::MAX_REMEMBERED {
        done(send(number).await);
    }
    let error = send(usize::MAX).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::LimitReached);
    let runs = probe.runs();
    assert_eq!(done(send(0).await).data["run"], 1);
    assert_eq!(probe.runs(), runs);
}

#[tokio::test(start_paused = true)]
async fn a_finished_operation_is_forgotten_after_a_while() {
    let probe = Probe::send();
    let world = world(&probe);
    let call = named(&world.person(), &probe, "{}", "one");
    done(world.executor.call(call.clone()).await);
    tokio::time::advance(crate::operation::RETENTION).await;
    done(world.executor.call(call).await);
    assert_eq!(probe.runs(), 2);
}

// -----------------------------------------------------------------------------
// Results and forecasts
// -----------------------------------------------------------------------------

#[tokio::test]
async fn a_forecast_shows_the_action_and_the_decision_without_running() {
    let probe = Probe::send();
    let world = world(&probe);
    let forecast = |caller: Caller| {
        let call = call(&caller, &probe, "{}");
        let executor = world.executor.clone();
        async move { executor.forecast(&call).await.unwrap() }
    };
    assert_eq!(forecast(world.person()).await.outlook, Outlook::Allow);
    let asked = forecast(world.agent()).await;
    assert!(matches!(asked.outlook, Outlook::Ask { .. }));
    assert_eq!(asked.action.command, "test.send");
    world.policy.scope_open.store(false, Ordering::SeqCst);
    assert!(matches!(
        forecast(world.person()).await.outlook,
        Outlook::Refuse { .. }
    ));
    assert_eq!(probe.runs(), 0);
    assert!(world.sink.phases().is_empty());
}

#[test]
fn an_error_says_that_it_is_one() {
    let error = CommandError::before_send(ErrorCode::NotFound, "There is no such job.");
    let json = serde_json::to_value(ErrorReply::from(error)).unwrap();
    assert_eq!(json["ok"], false);
    assert_eq!(json["code"], "not_found");
    assert_eq!(json["sent"], "nothing");
}
