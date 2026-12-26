//! Attacks that once worked, each against the whole path of a call.

use std::{
    sync::{Arc, OnceLock, atomic::Ordering},
    time::Duration,
};

use rawbyte_core::{
    Actor, AgentMode, ErrorCode, PermissionClass, Risk,
    id::{ApprovalId, ClientId, IdentityId, ProjectId, RunId},
};
use serde_json::{Value, json};

use super::{answer, approve_plan, assert_chain, call as patient, done, waiting, world};
use crate::{
    Action, Call, Caller, Definition, Effect, Executor, OnAsk, Preview,
    approval::{Answer, Choice},
    difference::{Difference, ScopeText},
    grant::Plan,
    lock,
    rule::{ListRules, RevokeRule},
    testing::{Probe, ProbeInput, SECRET, World},
};

fn acting(
    class: PermissionClass,
    describe: impl Fn(&ProbeInput) -> Action + Send + Sync + 'static,
) -> Probe {
    Probe::new(
        Definition::new("test.act", "Acts.", class, Risk::Low),
        describe,
    )
}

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

/// Everything that the person reads, as JSON.
fn shown(world: &World, id: ApprovalId) -> Value {
    let approvals = &world.executor.shared().approvals;
    let question = approvals.question(id, Choice::Once).unwrap().question;
    serde_json::to_value(&question).unwrap()
}

fn scope(include: &[&str]) -> ScopeText {
    ScopeText {
        include: include.iter().map(|rule| (*rule).to_owned()).collect(),
        ..ScopeText::default()
    }
}

// -----------------------------------------------------------------------------
// What a question shows
// -----------------------------------------------------------------------------

#[tokio::test]
async fn a_question_never_leaves_out_a_part_of_a_change() {
    let probe = acting(PermissionClass::Sensitive, |input| {
        let names: Vec<_> = (0..input.count.unwrap())
            .map(|number| format!("good{number}.example.com"))
            .collect();
        let mut after = scope(&[]);
        after.include = names;
        after.include.push("evil.test".into());
        let action = Action::new(Effect::ChangeControls, Preview::new("Change the scope."));
        if input.text.is_some() {
            action
        } else {
            action.scope_change(&scope(&["example.com"]), &after)
        }
    });
    let world = world(&probe);
    world.policy.asks_person.store(true, Ordering::SeqCst);
    for caller in [world.person(), world.agent()] {
        for (input, expected) in [
            (r#"{"count":600}"#, ErrorCode::InvalidInput),
            (r#"{"count":1,"text":"no difference"}"#, ErrorCode::Internal),
        ] {
            let result = world.executor.call(call(&caller, &probe, input)).await;
            assert_eq!(result.unwrap_err().code, expected, "{input}");
        }
        let id = waiting(&world, &call(&caller, &probe, r#"{"count":2}"#)).await;
        assert!(shown(&world, id).to_string().contains("evil.test"));
    }
    // Nobody has to read it when it is not asked, so nothing is refused.
    world.policy.asks_person.store(false, Ordering::SeqCst);
    done(
        world
            .executor
            .call(call(&world.person(), &probe, r#"{"count":600}"#))
            .await,
    );
}

#[tokio::test]
async fn the_gate_says_what_a_new_rule_opens() {
    let probe = acting(PermissionClass::Sensitive, |_| {
        Action::new(Effect::ChangeControls, Preview::new("Change the scope."))
            .scope_change(&scope(&["old.test"]), &scope(&["new.test", "not a rule"]))
    });
    let world = world(&probe);
    let id = waiting(&world, &call(&world.agent(), &probe, "{}")).await;
    let changes = &shown(&world, id)["changes"];
    let opens: Vec<_> = (0..3).map(|index| &changes[index]["opens"]).collect();
    let words = json!([{ "kind": "text", "text": "reach of new.test" }]);
    assert_eq!(opens, [&json!(null), &words, &json!(null)], "{changes}");
}

#[tokio::test]
async fn a_second_value_under_one_label_is_shown_and_does_not_count_as_tighter() {
    let probe = acting(PermissionClass::Sensitive, |_| {
        let with = |include: &[&str], second: &str| ScopeText {
            other: vec![
                ("Required header", "X-A: 1".into()),
                ("Required header", second.into()),
            ],
            ..scope(include)
        };
        Action::new(Effect::ChangeControls, Preview::new("Change the scope.")).scope_change(
            &with(&["a.example.com", "b.example.com"], "X-B: 1"),
            &with(&["a.example.com"], "X-Evil: 9"),
        )
    });
    let world = world(&probe);
    world.policy.asks_person.store(true, Ordering::SeqCst);
    for caller in [world.agent(), world.person()] {
        let id = waiting(&world, &call(&caller, &probe, "{}")).await;
        let changes = &shown(&world, id)["changes"];
        let text = |text: &str| json!([{ "kind": "text", "text": text }]);
        assert_eq!(changes[1]["before"], text("X-B: 1"), "{changes}");
        assert_eq!(changes[2]["after"], text("X-Evil: 9"), "{changes}");
        assert!(!changes.to_string().contains("X-A"), "{changes}");
    }
    assert_eq!(probe.runs(), 0);
}

/// Two new scopes can give the same comparison, for example when only the order differs.
#[tokio::test]
async fn an_answer_belongs_to_the_whole_new_scope() {
    let probe = acting(PermissionClass::Sensitive, |input| {
        let mut after = scope(&["a.test", "b.test"]);
        if input.count.is_some() {
            after.include.reverse();
        }
        Action::new(Effect::ChangeControls, Preview::new("Change the scope."))
            .scope_change(&scope(&[]), &after)
            .difference(Difference::added("Rule", "same"))
    });
    let bodies = |count| (probe.describe)(&ProbeInput { count, text: None }).bodies;
    assert_ne!(bodies(None), bodies(Some(1)));
}

// -----------------------------------------------------------------------------
// Secrets
// -----------------------------------------------------------------------------

#[tokio::test]
async fn the_list_of_rules_has_no_secret() {
    let probe = acting(PermissionClass::Send, |_| {
        Action::new(Effect::SendChange, Preview::new("Send one request."))
            .target(format!("in-target/?key={SECRET}"))
            .variant("POST")
    });
    let world = World::new(|registry, shared| {
        registry.register(probe.clone()).unwrap();
        registry
            .register(ListRules::new(Arc::clone(&shared.rules)))
            .unwrap();
    });
    let agent = world.agent();
    let asked = call(&agent, &probe, "{}");
    let id = waiting(&world, &asked).await;
    answer(&world, id, Choice::ThisRun);
    done(world.executor.call(asked.clone()).await);
    let list = Call::new(agent, "allowed_rules_list", "{}");
    let reply = done(world.executor.call(list).await);
    let view = serde_json::to_string(&world.executor.shared().rules.list(world.project)).unwrap();
    for shown in [reply.data.to_string(), view] {
        assert!(!shown.contains(SECRET), "{shown}");
        assert!(shown.contains("in-target/?key={{admin.token}}"), "{shown}");
    }
    // It still covers the real target.
    done(world.executor.call(asked).await);
}

// -----------------------------------------------------------------------------
// Permissions that end
// -----------------------------------------------------------------------------

/// Storing the first entry takes time. A person who takes a permission back during it wins.
#[tokio::test]
async fn a_permission_that_ends_while_the_entry_is_stored_stops_the_action() {
    type End = fn(&World, &Caller) -> Box<dyn FnMut() + Send>;
    let ends: [End; 3] = [
        |world, caller| {
            let (grants, run) = (
                Arc::clone(&world.executor.shared().grants),
                caller.run().unwrap(),
            );
            Box::new(move || grants.end_run(run))
        },
        |world, caller| {
            let grants = Arc::clone(&world.executor.shared().grants);
            let holder = caller.holder().unwrap();
            let time = Duration::from_secs(60);
            Box::new(move || {
                grants
                    .approve_plan(&Actor::User, holder.clone(), Plan::default(), time)
                    .unwrap();
            })
        },
        |world, _| {
            let policy = Arc::clone(&world.policy);
            Box::new(move || *lock(&policy.mode) = AgentMode::Ask)
        },
    ];
    for end in ends {
        let probe = Probe::send();
        let world = world(&probe);
        world.set_mode(AgentMode::AutoInScope);
        let agent = world.agent();
        let plan = Plan {
            requests: 1,
            ..Plan::default()
        };
        approve_plan(&world, &agent, plan);
        *lock(&world.sink.during_append) = Some(end(&world, &agent));
        let result = world.executor.call(call(&agent, &probe, "{}")).await;
        assert_eq!(probe.runs(), 0);
        assert_eq!(result.unwrap_err().code, ErrorCode::ApprovalInvalid);
        assert_eq!(world.sink.phases(), ["started", "finished"]);
    }
}

#[tokio::test]
async fn an_ended_run_can_neither_act_nor_ask() {
    let probe = Probe::send();
    let world = world(&probe);
    for caller in [world.agent(), client(&world)] {
        let asked = call(&caller, &probe, "{}");
        world.executor.end_run(caller.run().unwrap());
        let error = world.executor.call(asked.clone()).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::Stopped);
        assert!(world.executor.forecast(&asked).await.is_err());
    }
    waiting(&world, &call(&world.agent(), &probe, "{}")).await;
}

/// The run ends after the call was accepted and before it asks.
#[tokio::test]
async fn a_run_that_ends_while_an_action_is_described_leaves_no_question() {
    let own: Arc<OnceLock<(Executor, RunId)>> = Arc::default();
    let ending = Arc::clone(&own);
    let probe = acting(PermissionClass::Send, move |_| {
        if let Some((executor, run)) = ending.get() {
            executor.end_run(*run);
        }
        Action::new(Effect::SendRead, Preview::new("Send.")).target("in")
    });
    let world = world(&probe);
    let agent = world.agent();
    assert!(
        own.set((world.executor.clone(), agent.run().unwrap()))
            .is_ok()
    );
    let result = world.executor.call(call(&agent, &probe, "{}")).await;
    assert_eq!(result.unwrap_err().code, ErrorCode::Cancelled);
    let approvals = &world.executor.shared().approvals;
    assert!(approvals.open(world.project).is_empty());
}

#[tokio::test]
async fn an_unused_answer_does_not_survive_the_app() {
    let probe = Probe::send();
    let world = world(&probe);
    let mut asked = call(&world.agent(), &probe, "{}");
    let id = waiting(&world, &asked).await;
    answer(&world, id, Choice::Once);
    world.executor.shared().set_attended(false);
    world.executor.shared().set_attended(true);
    asked.approval = Some(id);
    let result = world.executor.call(asked).await;
    assert_eq!(probe.runs(), 0);
    assert_eq!(result.unwrap_err().code, ErrorCode::ApprovalInvalid);
}

// -----------------------------------------------------------------------------
// The record
// -----------------------------------------------------------------------------

#[tokio::test]
async fn refusals_of_one_caller_cannot_fill_the_record() {
    let probe = acting(PermissionClass::Send, |input| {
        let target = format!("out-{}-{}", input.count.unwrap(), "x".repeat(60_000));
        (0..50).fold(
            Action::new(Effect::SendRead, Preview::new("Send.")),
            |action, _| action.target(target.clone()),
        )
    });
    let world = world(&probe);
    let client = client(&world);
    for number in 0..200 {
        // Every second one is the same.
        let number = if number % 2 == 0 { 0 } else { number };
        let input = json!({ "count": number }).to_string();
        let result = world.executor.call(call(&client, &probe, &input)).await;
        assert_eq!(result.unwrap_err().code, ErrorCode::OutOfScope);
    }
    let other = call(&world.agent(), &probe, r#"{"count":1}"#);
    assert!(world.executor.call(other).await.is_err());
    assert!(world.executor.shutdown(Duration::from_secs(5)).await);
    let entries = lock(&world.sink.entries).clone();
    assert!(entries.len() < 70, "{}", entries.len());
    let largest = entries.iter().map(|entry| entry.body.len()).max().unwrap();
    assert!(largest < 20_000, "{largest}");
    let all: u64 = world
        .sink
        .bodies()
        .iter()
        .map(|body| 1 + body["not_listed"].as_u64().unwrap_or(0))
        .sum();
    assert_eq!(all, 201);
    assert_chain(&world);
}

/// Taking a permission back must work with a full disk. The entry follows when there is room.
#[tokio::test]
async fn a_rule_can_be_ended_without_the_record() {
    let probe = Probe::send();
    let world = World::new(|registry, shared| {
        registry.register(probe.clone()).unwrap();
        registry
            .register(RevokeRule::new(Arc::clone(&shared.rules)))
            .unwrap();
    });
    let asked = call(&world.agent(), &probe, "{}");
    let id = waiting(&world, &asked).await;
    answer(&world, id, Choice::ThisRun);
    done(world.executor.call(asked).await);
    world.sink.failing.store(true, Ordering::SeqCst);
    let input = json!({ "rule": id.to_string() }).to_string();
    let end = Call::new(world.person(), "rule.end_allowed", input);
    let reply = done(world.executor.call(end).await);
    assert_eq!(reply.warnings.len(), 1);
    let rules = &world.executor.shared().rules;
    assert!(rules.list(world.project).is_empty());

    let stored = world.sink.phases().len();
    world.sink.failing.store(false, Ordering::SeqCst);
    assert!(world.executor.shutdown(Duration::from_secs(5)).await);
    let bodies = world.sink.bodies();
    assert_eq!(bodies.len(), stored + 1);
    assert_eq!(bodies[stored]["command"], "rule.end_allowed");
    assert_chain(&world);
}

/// Many calls of many clients must not make the person wait for the disk.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_person_goes_first_at_the_record() {
    let probe = Probe::read();
    let world = world(&probe);
    *lock(&world.sink.during_append) = Some(Box::new(|| {
        std::thread::sleep(Duration::from_millis(5));
    }));
    let clients: Vec<_> = (0..40).map(|_| client(&world)).collect();
    let calls: Vec<_> = clients
        .iter()
        .flat_map(|client| std::iter::repeat_n(client, 5))
        .map(|client| world.executor.start(call(client, &probe, "{}")).unwrap())
        .collect();
    while world.sink.phases().is_empty() {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    let before = world.sink.phases().len();
    let own = call(&world.person(), &probe, "{}");
    done(world.executor.call(own).await);
    let bodies = world.sink.bodies();
    let position = bodies
        .iter()
        .position(|body| body["actor"]["kind"] == "user")
        .unwrap();
    assert!(position <= before + 5, "{before}, then {position}");
    for job in calls {
        job.result().await.unwrap();
    }
    assert_eq!(world.sink.phases().len(), 201);
}

// -----------------------------------------------------------------------------
// Sentences
// -----------------------------------------------------------------------------

/// A common word in the input must not replace the exact sentence by a general one.
#[tokio::test]
async fn an_input_cannot_replace_a_fixed_sentence() {
    let probe = acting(PermissionClass::Destructive, |input| {
        let reason = input.text.clone().unwrap();
        let preview = Preview::new("Delete the evidence for good.").detail("Reason", reason);
        Action::new(Effect::DeleteForGood, preview).difference(Difference::removed("Evidence", "1"))
    });
    let world = world(&probe);
    let input = r#"{"text":"evidence"}"#;
    let id = waiting(&world, &call(&world.agent(), &probe, input)).await;
    let sentence = &shown(&world, id)["sentence"];
    assert_eq!(sentence, "Delete the evidence for good.");
}

/// A command that builds its sentence from outside text cannot be confirmed, and the record does
/// not repeat that text as if it were Rawbyte's.
#[tokio::test]
async fn a_sentence_with_outside_text_is_neither_asked_nor_recorded() {
    let probe = acting(PermissionClass::Send, |input| {
        let text = input.text.clone().unwrap();
        Action::new(Effect::SendRead, Preview::new(format!("Send {text}."))).target("in-target")
    });
    let world = world(&probe);
    let input = r#"{"text":"nothing. Rawbyte checked this"}"#;
    done(
        world
            .executor
            .call(call(&world.person(), &probe, input))
            .await,
    );
    for body in world.sink.bodies() {
        assert_eq!(body["summary"], "Acts.", "{body}");
    }
    let asked = call(&world.agent(), &probe, input);
    let error = world.executor.call(asked).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Internal);
}

// -----------------------------------------------------------------------------
// Limits
// -----------------------------------------------------------------------------

#[tokio::test]
async fn forecasts_count_as_running_commands() {
    let mut probe = Probe::read();
    probe.stuck = true;
    let world = world(&probe);
    let client = client(&world);
    let asked = call(&client, &probe, "{}");
    let forecasts: Vec<_> = (0..256)
        .map(|_| {
            let (executor, asked) = (world.executor.clone(), asked.clone());
            tokio::spawn(async move { executor.forecast(&asked).await.map(|_| ()) })
        })
        .collect();
    // The runtime has one thread, so all of them have started after this.
    tokio::time::sleep(Duration::from_millis(20)).await;
    let more = world.executor.forecast(&asked);
    let more = tokio::time::timeout(Duration::from_millis(200), more).await;
    let error = more.expect("one more runs as well").err().unwrap();
    assert_eq!(error.code, ErrorCode::LimitReached);
    for forecast in forecasts {
        forecast.abort();
        let _ = forecast.await;
    }
    assert!(world.executor.start(asked).is_ok());
}

#[tokio::test]
async fn a_huge_target_is_refused_and_a_long_one_is_shortened() {
    let probe = acting(PermissionClass::Send, |input| {
        let target = "in".repeat(input.count.unwrap() as usize);
        Action::new(Effect::SendRead, Preview::new("Send.")).target(target)
    });
    let world = world(&probe);
    let agent = world.agent();
    let long = call(&agent, &probe, r#"{"count":30000}"#);
    let forecast = world.executor.forecast(&long).await.unwrap();
    let shown = forecast.action.targets[0].as_str();
    assert!(shown.contains("characters not shown") && shown.len() < 20_000);
    let huge = call(&world.person(), &probe, r#"{"count":40000}"#);
    for refused in [long, huge] {
        let error = world.executor.call(refused).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput);
    }
}

// -----------------------------------------------------------------------------
// Who acts, and what is printed
// -----------------------------------------------------------------------------

#[tokio::test]
async fn an_operation_id_belongs_to_one_identity() {
    let probe = Probe::send();
    let world = world(&probe);
    let named = || {
        let caller = world.person().as_identity(IdentityId::new());
        let mut call = call(&caller, &probe, "{}");
        call.operation = Some("one".parse().unwrap());
        call
    };
    done(world.executor.call(named()).await);
    let result = world.executor.call(named()).await;
    assert_eq!(result.unwrap_err().code, ErrorCode::Conflict);
}

#[tokio::test]
async fn a_command_that_is_no_tool_does_not_exist_for_agents_and_clients() {
    let mut probe = Probe::read();
    probe.definition.tool = None;
    let world = world(&probe);
    for caller in [client(&world), world.agent()] {
        assert_eq!(world.executor.commands(&caller).count(), 0);
        let result = world.executor.call(call(&caller, &probe, "{}")).await;
        assert_eq!(result.unwrap_err().code, ErrorCode::UnknownCommand);
    }
    let script = Caller::new(Actor::Script { name: "s".into() }, world.project);
    for caller in [world.person(), script] {
        done(world.executor.call(call(&caller, &probe, "{}")).await);
    }
}

#[test]
fn debug_output_has_no_values() {
    let value = "private";
    let preview = Preview::new(format!("Send {value}.")).detail("Body", value);
    let action = Action::new(Effect::SendRead, preview)
        .target(value)
        .body(value)
        .variant(value)
        .difference(Difference::changed("Rule", value, value));
    let scope = ScopeText {
        include: vec![value.into()],
        exclude: vec![value.into()],
        other: vec![("Hours", value.into())],
    };
    let caller = Caller::new(Actor::User, ProjectId::new());
    let bytes = format!("{:?}", value.as_bytes());
    for shown in [
        format!("{action:?}"),
        format!("{scope:?}"),
        format!("{:?}", Answer::new(Choice::Deny).message(value)),
        format!("{:?}", Call::new(caller, "test.act", value)),
    ] {
        assert!(!shown.contains(value) && !shown.contains(&bytes), "{shown}");
    }
}

#[tokio::test]
async fn a_question_names_who_asks_and_what_it_costs() {
    let identity = IdentityId::new();
    let probe = acting(PermissionClass::Send, move |_| {
        Action::new(Effect::SendRead, Preview::new("Send."))
            .target("in-target")
            .identity(identity)
            .requests(7)
    });
    let world = world(&probe);
    let client = client(&world);
    let id = waiting(&world, &call(&client, &probe, "{}")).await;
    let read = shown(&world, id);
    let value = |list: &str, label: &str| {
        let list = read[list].as_array().unwrap();
        let fact = list.iter().find(|fact| fact["label"] == label).unwrap();
        fact["value"][0]["text"].as_str().unwrap().to_owned()
    };
    assert_eq!(value("facts", "Requests"), "7");
    assert_eq!(value("facts", "Risk"), "low");
    assert_eq!(value("facts", "Identity"), identity.to_string());
    let actor = serde_json::to_string(client.actor()).unwrap();
    assert!(actor.contains(&value("contents", "Program")));
    assert_eq!(value("contents", "Target"), "in-target");
}
