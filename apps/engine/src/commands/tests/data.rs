//! Finding and removing what Rawbyte keeps, in temporary folders and a keychain in memory.

use std::fs;

use rawbyte_commands::{Call, Caller, Effect, approval::Choice};
use rawbyte_core::{
    Actor, ErrorCode,
    id::{ClientId, RunId},
};
use rawbyte_keychain::{Keychain as _, KeychainError};
use rawbyte_store::Project;
use serde_json::{Value, json};
use tokio::task::block_in_place;

use super::{World, ask, call, question_in};

async fn find(world: &World) -> Value {
    call(&world.executor(), world.library(), "data.find", json!({}))
        .await
        .unwrap()["data"]
        .take()
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_chosen_kinds_go() {
    let world = World::new().await;
    let engine = &world.engine;
    let projects = &engine.folders.projects;
    Project::create(projects, "Second")
        .unwrap()
        .close()
        .unwrap();
    fs::write(projects.join("notes.txt"), "mine").unwrap();
    let settings = engine
        .folders
        .settings()
        .join(format!("{}.json", world.project));
    fs::write(&settings, "{}").unwrap();
    let authority = engine.folders.leftovers().authority;
    fs::create_dir(&authority).unwrap();

    let before = find(&world).await;
    assert_eq!(
        before,
        json!({
            "has_settings": true, "secrets": 1, "has_authority": true, "projects": 2,
            "projects_folder": projects.display().to_string(), "projects_folder_is_link": false,
        })
    );

    let executor = world.executor();
    let remove = |kinds: Value| {
        call(
            &executor,
            world.library(),
            "data.remove",
            json!({ "kinds": kinds }),
        )
    };
    let reply = remove(json!(["secrets"])).await.unwrap();
    assert_eq!(reply["data"]["left"]["secrets"], 0);
    assert_eq!(reply["data"]["left"]["has_authority"], true);
    assert_eq!(reply["data"]["left"]["projects"], 2);
    assert_eq!(reply["data"]["settings_on_exit"], false);
    assert!(engine.current().is_some());

    let reply = remove(json!(["projects", "authority", "settings"]))
        .await
        .unwrap();
    let data = &reply["data"];
    assert_eq!(data["left"]["projects"], 0);
    assert_eq!(data["left"]["has_authority"], false);
    assert_eq!(data["left"]["has_settings"], true);
    assert_eq!(data["settings_on_exit"], true);
    assert_eq!(data["has_failed"], false);
    assert!(engine.current().is_none(), "the open project was closed");
    assert!(!settings.exists());
    assert!(!authority.exists());
    assert!(projects.join("notes.txt").exists());
    // The app goes on working until it closes.
    let list = call(&executor, world.library(), "project.list", json!({}));
    assert_eq!(list.await.unwrap()["data"]["projects"], json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failure_is_reported_and_does_not_stop_the_rest() {
    let world = World::new().await;
    let executor = world.executor();
    let input = json!({ "kinds": ["authority", "projects"] });
    // What cannot be counted is neither zero nor removed.
    world.keychain.fail_with(Some(KeychainError::Locked));
    for (command, input) in [("data.find", json!({})), ("data.remove", input.clone())] {
        let error = call(&executor, world.library(), command, input)
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::Internal);
    }
    assert!(world.engine.current().is_some());

    // The keychain is locked in the middle of the work.
    let kinds = [
        super::super::data::DataKind::Authority,
        super::super::data::DataKind::Projects,
    ];
    world.engine.close_project(world.project).await.unwrap();
    let failures = block_in_place(|| world.engine.remove_leftovers(&kinds.into()));
    assert_eq!(failures, 1);
    world.keychain.fail_with(None);
    let left = find(&world).await;
    assert_eq!(left["projects"], 0);
    assert_eq!(left["has_authority"], true);
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_goes_while_work_runs_or_without_a_known_kind() {
    let world = World::new().await;
    let executor = world.executor();
    for kinds in [json!([]), json!(["everything"]), json!(["../x"])] {
        let input = json!({ "kinds": kinds });
        let error = call(&executor, world.library(), "data.remove", input)
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput);
    }
    let (_asking, _, _) = block_in_place(|| ask(&world.engine, world.project, Effect::ChangeLocal));
    let input = json!({ "kinds": ["secrets", "projects"] });
    let error = call(&executor, world.library(), "data.remove", input)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert!(world.engine.current().is_some());
    assert_eq!(world.keychain.names().unwrap().len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_a_person_can_remove_and_only_after_a_question() {
    let world = World::new().await;
    let engine = &world.engine;
    let project = engine.installation.id();
    let executor = world.executor();
    let input = json!({ "kinds": ["projects"] }).to_string();
    for actor in [
        Actor::Agent { run: RunId::new() },
        Actor::McpClient {
            client: ClientId::new(),
        },
    ] {
        for command in ["data.find", "data.remove"] {
            let caller = Caller::new(actor.clone(), project);
            executor
                .call(Call::new(caller, command, input.clone()))
                .await
                .unwrap_err();
        }
    }

    let job = executor
        .start(Call::new(world.library(), "data.remove", input))
        .unwrap();
    let approvals = &engine.shared.approvals;
    let id = question_in(engine, project).await;
    let question = approvals.question(id, Choice::Once).unwrap().question;
    let text = format!("{:?}", question.changes);
    let folder = engine.folders.projects.display().to_string();
    let last = folder.rsplit(['/', '\\']).next().unwrap();
    assert!(text.contains("1 in") && text.contains(last), "{text}");
    assert_eq!(question.rule, None);
    approvals.question(id, Choice::ThisRun).unwrap_err();
    // Without the fingerprint of the question, an answer that allows does not count.
    let answer = json!({ "id": id, "choice": "once" });
    let answer = Call::new(world.library(), "approval.answer", answer.to_string());
    // Not through the helper, which would say yes to the removal.
    executor.call(answer).await.unwrap_err();
    job.cancel();
    job.result().await.unwrap_err();
    assert_eq!(find(&world).await["projects"], 1);
}
