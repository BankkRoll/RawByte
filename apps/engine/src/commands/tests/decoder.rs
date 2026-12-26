//! The Decoder: keys, large inputs, whole outputs and saved chains.

use data_encoding::BASE64;
use rawbyte_commands::Caller;
use rawbyte_core::{Actor, ErrorCode, id::RunId};
use serde_json::{Value, json};

use super::{World, call};

/// Long enough that no hash or identifier contains it by accident.
const KEY: &str = "0f1e2d3c4b5a69788796a5b4c3d2e1f0";

fn read_back(output: &Value) -> Vec<u8> {
    let content = &output["untrusted_content"];
    let text = content["text"].as_str().unwrap();
    if content["encoding"] == "base64" {
        BASE64.decode(text.as_bytes()).unwrap()
    } else {
        text.as_bytes().to_vec()
    }
}

/// Every file below a folder that contains this text.
fn files_with(folder: &std::path::Path, text: &str) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![folder.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if let Ok(bytes) = std::fs::read(&path)
                && bytes
                    .windows(text.len())
                    .any(|window| window == text.as_bytes())
            {
                found.push(path);
            }
        }
    }
    found
}

#[tokio::test(flavor = "multi_thread")]
async fn a_key_works_for_one_run_and_is_written_nowhere() {
    let world = World::new().await;
    let executor = world.executor();
    let signed = json!({
        "input": { "text": "message" },
        "steps": [{ "transform": "hmac_sha256" }],
        "keys": [{ "step": 0, "name": "key", "value": KEY }],
    });
    let reply = call(&executor, world.person(), "transform.run", signed)
        .await
        .unwrap();
    let step = &reply["data"]["steps"][0];
    let signature = read_back(&step["output"]);
    assert!(!signature.is_empty());
    assert_ne!(
        signature, b"{{key.k0}}",
        "the person gets the real signature"
    );
    let read = json!({ "run": reply["data"]["run"], "step": 0, "offset": 0, "length": 1024 });
    let whole = call(&executor, world.person(), "transform.read", read)
        .await
        .unwrap();
    assert_eq!(read_back(&whole["data"]["output"]), signature);

    // Wrong uses, each of which carries the key.
    let step = json!({ "transform": "hmac_sha256", "params": {} });
    let hostile = [
        json!({ "keys": KEY }),
        json!({ "keys": [KEY] }),
        json!({ "keys": [{ "step": KEY, "name": "key", "value": "x" }] }),
        json!({ "keys": [{ "step": 0, "name": "key", "value": [KEY] }] }),
        json!({ "keys": [{ "step": 9, "name": "key", "value": KEY }] }),
        json!({ "keys": [{ "step": 0, "name": "other", "value": KEY }] }),
        json!({ "keys": [
            { "step": 0, "name": "key", "value": KEY },
            { "step": 0, "name": "key", "value": KEY },
        ] }),
        json!({ "steps": [{ "transform": "hmac_sha256", "params": { "key": KEY } }] }),
        json!({ "steps": [{ "transform": "hmac_sha256", "params": { "key": [KEY] } }] }),
        // The transform itself refuses this one.
        json!({
            "steps": [{ "transform": "hmac_sha256", "params": { "key_format": "base64" } }],
            "keys": [{ "step": 0, "name": "key", "value": format!("{KEY}!") }],
        }),
    ];
    for wrong in hostile {
        let mut input = json!({ "input": { "text": "message" }, "steps": [step] });
        for (name, value) in wrong.as_object().unwrap() {
            input[name] = value.clone();
        }
        let shown = match call(&executor, world.person(), "transform.run", input).await {
            Ok(reply) => {
                assert!(!reply["data"]["failure"].is_null(), "{wrong}");
                reply.to_string()
            }
            Err(error) => {
                assert_eq!(error.code, ErrorCode::InvalidInput, "{wrong}");
                serde_json::to_string(&error).unwrap()
            }
        };
        assert!(!shown.contains(KEY), "{shown}");
    }

    let saved = json!({ "name": "Sign", "steps": [
        { "transform": "hmac_sha256", "params": { "key": KEY }, "on": true },
    ] });
    let error = call(&executor, world.person(), "chain.save", saved)
        .await
        .unwrap_err();
    assert!(error.reason.contains("`key`"), "{}", error.reason);
    assert!(!error.reason.contains(KEY));

    let activity = call(&executor, world.person(), "activity.search", json!({}))
        .await
        .unwrap();
    assert!(!activity.to_string().contains(KEY));
    world
        .engine
        .current()
        .unwrap()
        .storage
        .close()
        .await
        .unwrap();
    world.engine.installation.storage.close().await.unwrap();
    let data = &world.engine.folders.data;
    let folder = data.parent().unwrap();
    assert_eq!(files_with(folder, KEY), Vec::<std::path::PathBuf>::new());
    assert!(
        !files_with(folder, "transform.run").is_empty(),
        "the search finds what the record holds"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn only_a_person_can_give_a_key_or_see_what_it_made() {
    use rawbyte_commands::Command as _;

    let world = World::new().await;
    let run = crate::commands::transform::Run::new(std::sync::Arc::clone(&world.engine));
    let agent = Caller::new(Actor::Agent { run: RunId::new() }, world.project);
    let input = json!({
        "input": { "text": "message" },
        "steps": [{ "transform": "hmac_sha256" }],
        "keys": [{ "step": 0, "name": "key", "value": KEY }],
    });
    let input = serde_json::from_value(input).unwrap();
    assert!(!format!("{input:?}").contains(KEY));
    let error = run.prepare(&input, &agent).await.err().unwrap();
    assert_eq!(error.code, ErrorCode::PermissionDenied);
    assert!(run.prepare(&input, &world.person()).await.is_ok());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_large_input_arrives_in_pieces_and_its_output_is_read_in_ranges() {
    let world = World::new().await;
    let executor = world.executor();
    let ask = |command, input| call(&executor, world.person(), command, input);
    let piece: Vec<u8> = (0..1_048_576_u32).map(|n| (n % 251) as u8).collect();
    let too_large = json!({ "text": "a".repeat(piece.len() + 1) });
    let direct = json!({ "input": too_large, "steps": [] });
    let error = ask("transform.run", direct).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::TooLarge);

    let mut held = Value::Null;
    for index in 0..3 {
        let part = json!({
            "held": held,
            "at": index * piece.len(),
            "piece": { "base64": BASE64.encode(&piece) },
        });
        held = ask("transform.hold", part).await.unwrap()["data"]["held"].clone();
    }
    let steps = json!([{ "transform": "hex_encode" }, { "transform": "hex_decode" }]);
    let run = json!({ "input": { "held": held }, "steps": steps });
    let reply = ask("transform.run", run).await.unwrap()["data"].clone();
    assert_eq!(reply["steps"][1]["size"], 3 * piece.len());
    assert_eq!(reply["steps"][1]["cut"], true);

    let expected: Vec<u8> = piece
        .iter()
        .copied()
        .cycle()
        .take(3 * piece.len())
        .collect();
    let mut whole = Vec::new();
    while whole.len() < expected.len() {
        let range = json!({
            "run": reply["run"], "step": 1, "offset": whole.len(), "length": 1_000_000,
        });
        let read = ask("transform.read", range).await.unwrap();
        let bytes = read_back(&read["data"]["output"]);
        assert!(!bytes.is_empty());
        whole.extend(bytes);
    }
    assert!(whole == expected);
    let beyond = json!({
        "run": reply["run"], "step": 1, "offset": u64::MAX, "length": 5,
    });
    let read = ask("transform.read", beyond).await.unwrap();
    assert!(read_back(&read["data"]["output"]).is_empty());
    let missing = json!({ "run": reply["run"], "step": 2, "offset": 0, "length": 1 });
    let error = ask("transform.read", missing).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);

    // Another project does not see it.
    let other = json!({ "run": reply["run"], "step": 1, "offset": 0, "length": 1 });
    let error = call(&executor, world.library(), "transform.read", other)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_saved_chain_keeps_its_versions_and_its_defaults() {
    let world = World::new().await;
    let executor = world.executor();
    let ask = |command, input| call(&executor, world.person(), command, input);
    let first = json!({ "name": "Token", "steps": [
        { "transform": "base64", "params": {}, "on": true },
        { "transform": "url", "params": {}, "on": false },
    ] });
    let saved = ask("chain.save", first).await.unwrap()["data"].clone();
    assert_eq!(saved["version"], 1);
    let id = saved["id"].clone();
    let steps = json!([{ "transform": "sha256", "params": {}, "on": true }]);
    let second = json!({ "id": id, "after": 1, "name": "Token 2", "steps": steps });
    let again = ask("chain.save", second.clone()).await.unwrap();
    assert_eq!(again["data"]["version"], 2);
    let error = ask("chain.save", second).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict, "a later version exists");

    let version = |number| json!({ "id": id, "version": number });
    let kept = ask("chain.get", version(1)).await.unwrap()["data"].clone();
    assert_eq!(kept["name"], "Token");
    assert_eq!(kept["steps"][0]["transform"], "base64_encode");
    assert_eq!(kept["steps"][1]["on"], false);
    let list = ask("transform.list", json!({})).await.unwrap();
    let transforms = list["data"]["transforms"].as_array().unwrap();
    let base64 = transforms
        .iter()
        .find(|transform| transform["name"] == "base64_encode")
        .unwrap();
    for param in base64["params"].as_array().unwrap() {
        let name = param["name"].as_str().unwrap();
        assert!(!param["default"].is_null());
        assert_eq!(kept["steps"][0]["params"][name], param["default"]);
    }
    let error = ask("chain.get", version(3)).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);

    let listed = ask("chain.list", json!({})).await.unwrap()["data"].clone();
    assert_eq!(listed["chains"].as_array().unwrap().len(), 1);
    assert_eq!(listed["chains"][0]["name"], "Token 2");
    let versions = ask("chain.versions", json!({ "id": id })).await.unwrap();
    assert_eq!(versions["data"]["versions"].as_array().unwrap().len(), 2);

    for (name, step) in [
        ("", json!({ "transform": "url", "params": {}, "on": true })),
        (
            "a\u{1b}[0m",
            json!({ "transform": "url", "params": {}, "on": true }),
        ),
        (
            "Name",
            json!({ "transform": "no_such", "params": {}, "on": true }),
        ),
        (
            "Name",
            json!({ "transform": "url", "params": { "x": 1 }, "on": true }),
        ),
    ] {
        let input = json!({ "name": name, "steps": [step] });
        let error = ask("chain.save", input).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput, "{name:?} {step}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chain_with_an_unknown_transform_can_be_read() {
    let world = World::new().await;
    let executor = world.executor();
    let open = world.engine.current().unwrap();
    let steps = r#"[{"transform":"from_a_later_release","params":{"a":1},"on":true}]"#;
    let save = |text: &'static str| {
        let open = std::sync::Arc::clone(&open);
        async move {
            open.storage
                .write(move |project, _| {
                    project.save_chain(None, None, "Later", text, 1, &Actor::User)
                })
                .await
                .unwrap()
                .0
        }
    };
    let id = save(steps).await;
    let input = json!({ "id": id, "version": 1 });
    let reply = call(&executor, world.person(), "chain.get", input)
        .await
        .unwrap();
    assert_eq!(
        reply["data"]["steps"][0]["transform"],
        "from_a_later_release"
    );
    let id = save("{").await;
    let input = json!({ "id": id, "version": 1 });
    let error = call(&executor, world.person(), "chain.get", input)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Internal);
}

#[tokio::test]
async fn an_output_that_a_key_made_is_a_label_for_everyone_but_a_person() {
    use rawbyte_secrets::{AccessReason, Label, Secret};
    use rawbyte_transform::{
        Access, Budget, Chain, Limits, Path, Registry, StepSpec, Value, Variables,
    };

    let path: Path = "key.k0".parse().unwrap();
    let mut keys = Variables::new();
    let label = Label::new("key", "k0").unwrap();
    keys.set_secret(path.clone(), Secret::new(label, KEY.into()));
    let step = StepSpec::new("hmac_sha256").with("key", path);
    let limits = Limits::default();
    let chain = Chain::new([step], &Registry::standard(), &limits).unwrap();
    let access = Access {
        reason: AccessReason::Transform,
        log: &super::Quiet,
    };
    let input = Value::text(b"message".as_slice());
    let run = chain
        .run(&input, &keys, Budget::new(limits), access)
        .unwrap();
    let project = rawbyte_core::id::ProjectId::new();
    let agent = Caller::new(Actor::Agent { run: RunId::new() }, project);
    let seen = |caller: &Caller| {
        crate::commands::transform::with_output(&run.outputs[0], caller, <[u8]>::to_vec)
    };
    assert_eq!(seen(&agent), b"{{key.k0}}");
    assert_eq!(seen(&Caller::new(Actor::User, project)).len(), 64);
}
