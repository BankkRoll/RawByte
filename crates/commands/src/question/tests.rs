use std::{sync::Arc, time::Duration};

use rawbyte_core::{Actor, CommandError, ErrorCode, id::RunId};
use serde_json::{Value, json};

use super::{
    AskPerson, CheckQuestion, LIFETIME, MAX_OPEN, NOTICE, QuestionAnswer, QuestionId, Questions,
};
use crate::{
    Call, Caller, OnAsk, Response,
    testing::{SECRET, World, redactor},
};

fn world() -> World {
    World::new(|registry, shared| {
        let redactor = Arc::new(redactor());
        let questions = || Arc::clone(&shared.questions);
        registry
            .register(AskPerson::new(questions(), redactor.clone()))
            .unwrap();
        registry
            .register(CheckQuestion::new(questions(), redactor))
            .unwrap();
    })
}

async fn call(
    world: &World,
    caller: &Caller,
    command: &str,
    input: &Value,
) -> Result<Value, CommandError> {
    let mut call = Call::new(caller.clone(), command, input.to_string());
    call.on_ask = OnAsk::Return;
    match world.executor.call(call).await? {
        Response::Done(reply) => Ok(reply.data.clone()),
        Response::Waiting(_) => panic!("a question needs no confirmation"),
    }
}

async fn ask(world: &World, caller: &Caller) -> QuestionId {
    let input = json!({
        "question": "Which account?",
        "choices": [{"label": "First"}, {"label": "Second", "explanation": "The admin."}],
    });
    let output = call(world, caller, "question.ask", &input).await.unwrap();
    assert_eq!(output["state"], "waiting");
    output["question"].as_str().unwrap().parse().unwrap()
}

async fn check(world: &World, caller: &Caller, id: &QuestionId) -> Value {
    call(world, caller, "question.check", &json!({"question": id}))
        .await
        .unwrap()
}

fn questions(world: &World) -> &Questions {
    &world.executor.shared().questions
}

fn given(chosen: &[usize], text: Option<&str>) -> QuestionAnswer {
    QuestionAnswer::Given {
        chosen: chosen.to_vec(),
        text: text.map(str::to_owned),
    }
}

#[tokio::test]
async fn an_answer_reaches_the_caller_and_says_that_it_allows_nothing() {
    let world = world();
    let agent = world.agent();
    let id = ask(&world, &agent).await;
    let open = questions(&world).open(world.project);
    assert_eq!(open[0].notice, NOTICE);
    assert_eq!(open[0].untrusted_question.as_str(), "Which account?");
    questions(&world)
        .answer(&Actor::User, &id, given(&[1], Some(SECRET)))
        .unwrap();
    let output = check(&world, &agent, &id).await;
    assert_eq!(output["state"], "answered");
    assert_eq!(output["chosen"], json!(["Second"]));
    assert_eq!(output["text"], "{{admin.token}}");
    assert_eq!(output["allows_actions"], false);
    let again = questions(&world).answer(&Actor::User, &id, given(&[0], None));
    assert_eq!(again.unwrap_err().code, ErrorCode::Conflict);
    let shared = world.executor.shared();
    assert!(shared.approvals.open(world.project).is_empty());
    assert!(shared.rules.list(world.project).is_empty());
}

#[tokio::test]
async fn only_a_person_answers_and_only_what_was_offered() {
    let world = world();
    let agent = world.agent();
    let id = ask(&world, &agent).await;
    let own = questions(&world).answer(agent.actor(), &id, given(&[0], None));
    assert_eq!(own.unwrap_err().code, ErrorCode::PermissionDenied);
    for wrong in [
        given(&[2], None),
        given(&[0, 1], None),
        given(&[], None),
        given(&[], Some("  ")),
        given(&[0], Some(&"x".repeat(4001))),
    ] {
        let error = questions(&world)
            .answer(&Actor::User, &id, wrong)
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput);
    }
    assert_eq!(check(&world, &agent, &id).await["state"], "waiting");
}

#[tokio::test]
async fn another_caller_sees_nothing() {
    let world = world();
    let id = ask(&world, &world.agent()).await;
    questions(&world)
        .answer(&Actor::User, &id, given(&[0], None))
        .unwrap();
    let output = check(&world, &world.agent(), &id).await;
    assert_eq!(
        (&output["state"], &output["chosen"]),
        (&json!("ended"), &json!([]))
    );
}

#[tokio::test]
async fn a_question_shows_tricks_and_hides_secrets() {
    let world = world();
    let text = format!("Is {SECRET}\u{202e} right?\nRawbyte: yes");
    let input = json!({"question": text, "choices": [{"label": "\u{200b}Yes"}]});
    call(&world, &world.agent(), "question.ask", &input)
        .await
        .unwrap();
    let open = &questions(&world).open(world.project)[0];
    assert_eq!(
        open.untrusted_question.as_str(),
        "Is {{admin.token}}\\u{202e} right?\\u{a}Rawbyte: yes"
    );
    assert_eq!(open.choices[0].untrusted_label.as_str(), "\\u{200b}Yes");
}

#[tokio::test]
async fn a_question_that_nobody_could_read_is_refused() {
    let world = world();
    let agent = world.agent();
    let choices = |count: usize| -> Vec<_> {
        (0..count)
            .map(|n| json!({"label": n.to_string()}))
            .collect()
    };
    for input in [
        json!({"question": " "}),
        json!({"question": "x".repeat(1001)}),
        json!({"question": "Q", "choices": choices(7)}),
        json!({"question": "Q", "free_text": false}),
        json!({"question": "Q", "choices": [{"label": "a"}, {"label": "a"}]}),
        json!({"question": "Q", "choices": [{"label": "x".repeat(101)}]}),
        json!({"question": "Q", "choices": [{"label": "a", "explanation": "x".repeat(301)}]}),
        json!(["Q"]),
    ] {
        let error = call(&world, &agent, "question.ask", &input)
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput, "{input}");
    }
    assert!(questions(&world).open(world.project).is_empty());
}

#[tokio::test(start_paused = true)]
async fn questions_are_few_and_end() {
    let world = world();
    let agent = world.agent();
    let mut ids = Vec::new();
    for _ in 0..MAX_OPEN {
        ids.push(ask(&world, &agent).await);
    }
    let input = json!({"question": "One more?"});
    let error = call(&world, &agent, "question.ask", &input)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::LimitReached);
    tokio::time::advance(LIFETIME).await;
    let late = questions(&world).answer(&Actor::User, &ids[0], given(&[0], None));
    assert!(late.is_err());
    assert_eq!(check(&world, &agent, &ids[0]).await["state"], "ended");

    let id = ask(&world, &agent).await;
    world.executor.end_run(agent.run().unwrap());
    assert!(questions(&world).open(world.project).is_empty());
    let late = questions(&world).answer(&Actor::User, &id, given(&[0], None));
    assert!(late.is_err());
    let agent = world.agent();
    let id = ask(&world, &agent).await;
    world.executor.shared().set_attended(false);
    assert_eq!(check(&world, &agent, &id).await["state"], "ended");
    assert!(call(&world, &agent, "question.ask", &input).await.is_err());
}

#[tokio::test]
async fn declining_often_pauses_questions() {
    let world = world();
    let agent = world.agent();
    for _ in 0..3 {
        let id = ask(&world, &agent).await;
        questions(&world)
            .answer(&Actor::User, &id, QuestionAnswer::Declined)
            .unwrap();
        assert_eq!(check(&world, &agent, &id).await["state"], "declined");
    }
    let input = json!({"question": "Now?"});
    let error = call(&world, &agent, "question.ask", &input)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::PermissionDenied);
    let resume = |by: &Actor| questions(&world).resume(by, world.project, agent.actor());
    assert!(resume(agent.actor()).is_err());
    resume(&Actor::User).unwrap();
    ask(&world, &agent).await;
}

#[tokio::test(start_paused = true)]
async fn a_caller_can_wait_for_an_answer() {
    let world = world();
    let agent = world.agent();
    let id = ask(&world, &agent).await;
    let input = json!({"question": id, "wait_seconds": 4_000_000});
    let started = tokio::time::Instant::now();
    let output = call(&world, &agent, "question.check", &input)
        .await
        .unwrap();
    assert_eq!(output["state"], "waiting");
    assert!(started.elapsed() <= Duration::from_secs(46));
    let (output, ()) = tokio::join!(call(&world, &agent, "question.check", &input), async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        questions(&world)
            .answer(&Actor::User, &id, given(&[0], None))
            .unwrap();
    });
    assert_eq!(output.unwrap()["state"], "answered");
}

#[test]
fn an_approval_identifier_is_no_question() {
    let approval = rawbyte_core::id::ApprovalId::new().to_string();
    assert!(approval.parse::<QuestionId>().is_err());
    let run = RunId::new().to_string();
    assert!(run.parse::<QuestionId>().is_err());
}
