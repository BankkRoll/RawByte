//! The real engine process, attacked and used over its real channel.

#[cfg(test)]
mod support;

use std::{sync::Arc, time::Duration};

use rawbyte_core::ErrorCode;
use rawbyte_protocol::{
    PROTOCOL,
    client::{ConnectError, Connection, Engine, Identity, Notice, State},
    credential::{Credential, Nonce, Side, Tag},
    frame::{self, MAX_HANDSHAKE, MAX_MESSAGE},
    handshake::{Answer, ClientKind, Means, Opening, Proof, Refusal},
    message::{Cancel, ClientMessage, EngineMessage, Event, MAX_CALLS, Topic},
    start::{Report, Start},
    transport::{Listener, connect},
};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
    runtime::{Handle, Runtime},
    sync::mpsc,
    time::timeout,
};

use support::{
    App, Home, PROGRAM, Process, SOON, kill, opening, read_address, ready, receive_answer, start,
    start_with, status_of, until,
};

// -----------------------------------------------------------------------------
// Use
// -----------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn a_project_is_created_opened_and_kept() {
    let home = Home::new();
    let mut process = Process::new(&home).await;
    let mut app = process.connect().await;
    let id = app.project("Client A").await;
    let opened = Event::Changed {
        topic: Topic::Projects,
    };
    let status = app
        .call("project.status", Some(id), json!({}))
        .await
        .unwrap();
    assert_eq!(status["data"]["name"], "Client A");
    let (traffic, wrong) = (
        json!({ "query": "status:200" }),
        json!({ "query": "status:" }),
    );
    app.call("traffic.search", Some(id), traffic).await.unwrap();
    let error = app
        .call("traffic.search", Some(id), wrong)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert!(app.events.contains(&opened), "{:?}", app.events);
    app.call("engine.quit", None, json!({})).await.unwrap();
    assert!(process.ends().await);
    assert_eq!(read_address(&home.data()), None);
    // Its files are free.
    let folder = home.projects().join("Client A");
    rawbyte_store::Project::open(&folder)
        .unwrap()
        .close()
        .unwrap();

    let process = Process::new(&home).await;
    let mut app = process.connect().await;
    app.call("project.open", None, json!({ "id": id }))
        .await
        .unwrap();
    let status = app.call("engine.status", None, json!({})).await.unwrap();
    assert_eq!(status["data"]["project"]["name"], "Client A");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_for_another_project_is_refused() {
    let home = Home::new();
    let process = Process::new(&home).await;
    let mut app = process.connect().await;
    let first = app.project("First").await;
    let status = |project| ("project.status", project, json!({}));
    let (command, project, input) = status(None);
    let error = app.call(command, project, input).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    let error = app
        .call("project.list", Some(first), json!({}))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);

    let second = app
        .call("project.create", None, json!({ "name": "Second" }))
        .await
        .unwrap()["data"]["id"]
        .clone();
    let error = app
        .call("project.open", None, json!({ "id": second }))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    app.call("project.close", None, json!({ "id": first }))
        .await
        .unwrap();
    app.call("project.open", None, json!({ "id": second }))
        .await
        .unwrap();
    let (command, project, input) = status(Some(first));
    let error = app.call(command, project, input).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_locked_project_is_not_opened() {
    let home = Home::new();
    let process = Process::new(&home).await;
    let mut app = process.connect().await;
    let id = app.project("Shared").await;
    app.call("project.close", None, json!({ "id": id }))
        .await
        .unwrap();
    let held = rawbyte_store::Project::open(&home.projects().join("Shared")).unwrap();
    let open = json!({ "id": id });
    let error = app
        .call("project.open", None, open.clone())
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    held.close().unwrap();
    app.call("project.open", None, open).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_command_line_has_only_harmless_options() {
    let version = Command::new(PROGRAM)
        .arg("--version")
        .output()
        .await
        .unwrap();
    assert!(version.status.success());
    for argument in ["--data", "--credential=1", "serve"] {
        let output = Command::new(PROGRAM)
            .args([argument, "x"])
            .output()
            .await
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_damaged_project_is_refused_and_harms_nothing_else() {
    let home = Home::new();
    let process = Process::new(&home).await;
    let mut app = process.connect().await;
    let id = app.project("Broken").await;
    let named = json!({ "id": id });
    app.call("project.close", None, named.clone())
        .await
        .unwrap();
    let database = home.projects().join("Broken").join("project.db");
    std::fs::write(database, vec![0x5a; 64 * 1024]).unwrap();
    app.call("project.open", None, named).await.unwrap_err();
    app.project("Healthy").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_project_deleted_while_open_can_be_left() {
    let home = Home::new();
    let process = Process::new(&home).await;
    let mut app = process.connect().await;
    let id = app.project("Gone").await;
    let folder = home.projects().join("Gone");
    for entry in std::fs::read_dir(&folder).unwrap() {
        let path = entry.unwrap().path();
        // Windows refuses to delete the files that the engine holds open.
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir_all(&path);
    }
    let _ = app
        .call("traffic.search", Some(id), json!({ "query": "" }))
        .await;
    let _ = app.call("project.close", None, json!({ "id": id })).await;
    let status = app.call("engine.status", None, json!({})).await.unwrap();
    assert_eq!(status["data"]["project"], Value::Null, "{status}");
    app.project("Next").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stop_during_shutdown_is_kept_when_it_was_confirmed() {
    for _ in 0..5 {
        let home = Home::new();
        let mut process = Process::new(&home).await;
        let mut app = process.connect().await;
        let quit = app.message("engine.quit", None, &json!({}));
        let stop = app.message("traffic.stop", None, &json!({}));
        let number = stop.id;
        app.send(&ClientMessage::Call(quit)).await;
        // The engine may be gone already. The stop is then not confirmed.
        let stop = ClientMessage::Call(stop);
        let _ = frame::send(&mut app.write, &stop, MAX_MESSAGE).await;
        let mut is_confirmed = false;
        while let Ok(message) = frame::receive(&mut app.read, MAX_MESSAGE).await {
            if matches!(message, EngineMessage::Reply(reply) if reply.id == number) {
                is_confirmed = true;
            }
        }
        assert!(process.ends().await);
        let process = Process::new(&home).await;
        let mut app = process.connect().await;
        let status = app.call("engine.status", None, json!({})).await.unwrap();
        assert!(!is_confirmed || status["data"]["stopped"] == true);
    }
}

// -----------------------------------------------------------------------------
// Who is connected
// -----------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn a_credential_works_once() {
    let home = Home::new();
    let process = Process::new(&home).await;
    let guess = Credential::generate().unwrap();
    let refused = App::open(&process.address, Some(&guess)).await.err();
    assert_eq!(refused, Some(Refusal::NotAllowed));

    // A wrong guess does not lock the app out.
    let app = process.connect().await;
    let replayed = App::open(&process.address, Some(&process.credential)).await;
    assert_eq!(replayed.err(), Some(Refusal::NotAllowed));

    // The same app after a broken connection. The old one ends.
    let mut second = App::open(&process.address, Some(&app.next)).await.unwrap();
    second.call("engine.status", None, json!({})).await.unwrap();
    let mut old = app;
    let end = timeout(SOON, frame::read(&mut old.read, MAX_MESSAGE))
        .await
        .unwrap();
    assert!(end.is_err());
    let replayed = App::open(&process.address, Some(&old.next)).await;
    assert_eq!(replayed.err(), Some(Refusal::NotAllowed));
}

#[tokio::test(flavor = "multi_thread")]
async fn two_clients_with_one_credential_cannot_both_enter() {
    let home = Home::new();
    let process = Process::new(&home).await;
    let tries: Vec<_> = (0..8)
        .map(|_| {
            let address = process.address.clone();
            let credential = process.credential.duplicate();
            tokio::spawn(async move { App::open(&address, Some(&credential)).await.is_ok() })
        })
        .collect();
    let mut entered = 0;
    for one in tries {
        entered += usize::from(one.await.unwrap());
    }
    assert_eq!(entered, 1);
}

/// Both hold a valid proof for the same credential when the first one enters.
#[tokio::test(flavor = "multi_thread")]
async fn a_proof_made_before_the_credential_was_used_is_worthless() {
    let home = Home::new();
    let process = Process::new(&home).await;
    let mut waiting = Vec::new();
    for _ in 0..2 {
        let (mut read, mut write) = connect(&process.address).await.unwrap().split();
        let opening = opening(ClientKind::App, Means::Credential);
        frame::send(&mut write, &opening, MAX_HANDSHAKE)
            .await
            .unwrap();
        let Answer::Challenge(challenge) = receive_answer(&mut read).await else {
            panic!("no challenge");
        };
        let tag = Tag::new(
            &process.credential,
            Side::Client,
            &opening.nonce,
            &challenge.nonce,
        );
        waiting.push((read, write, Proof { tag: Some(tag) }));
    }
    let mut answers = Vec::new();
    for (read, write, proof) in &mut waiting {
        frame::send(write, proof, MAX_HANDSHAKE).await.unwrap();
        answers.push(receive_answer(read).await);
    }
    assert!(matches!(answers[0], Answer::Welcome(_)));
    assert!(matches!(
        &answers[1],
        Answer::Refused(refused) if refused.reason == Refusal::NotAllowed
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_credential_only_the_same_program_may_take_over() {
    let home = Home::new();
    let process = Process::new(&home).await;
    // Nobody has proven anything yet, so there is no known program.
    let early = App::open(&process.address, None).await;
    assert_eq!(early.err(), Some(Refusal::NotAllowed));
    let app = process.connect().await;
    let second = App::open(&process.address, None).await;
    assert_eq!(second.err(), Some(Refusal::InUse));
    drop(app);
    let mut taken = None;
    for _ in 0..100 {
        if let Ok(app) = App::open(&process.address, None).await {
            taken = Some(app);
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let mut app = taken.expect("the same program was refused");
    app.call("engine.status", None, json!({})).await.unwrap();
}

/// PowerShell stands for any other program of the same user.
#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn another_program_cannot_take_over() {
    let home = Home::new();
    let process = Process::new(&home).await;
    drop(process.connect().await);
    let name = process.address.rsplit('\\').next().unwrap();
    let opening = serde_json::to_string(&opening(ClientKind::App, Means::Program)).unwrap();
    let script = format!(
        "$pipe = New-Object IO.Pipes.NamedPipeClientStream('.', '{name}', 'InOut'); \
         $pipe.Connect(5000); $reader = New-Object IO.BinaryReader($pipe); \
         function Send($text) {{ $bytes = [Text.Encoding]::UTF8.GetBytes($text); \
         $pipe.Write([BitConverter]::GetBytes([uint32]$bytes.Length), 0, 4); \
         $pipe.Write($bytes, 0, $bytes.Length) }}; \
         function Receive {{ [Text.Encoding]::UTF8.GetString($reader.ReadBytes($reader.ReadUInt32())) }}; \
         Send '{opening}'; Receive; Send '{{\"tag\":null}}'; Receive"
    );
    let output = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .await
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("challenge"), "{text}");
    assert!(text.contains("not_allowed"), "{text}");
    assert!(!text.contains("welcome"), "{text}");
}

#[tokio::test(flavor = "multi_thread")]
async fn other_clients_and_versions_hear_a_clear_refusal() {
    let home = Home::new();
    let process = Process::new(&home).await;
    let refusal = |opening: Opening| {
        let address = process.address.clone();
        async move {
            let (mut read, mut write) = connect(&address).await.unwrap().split();
            frame::send(&mut write, &opening, MAX_HANDSHAKE)
                .await
                .unwrap();
            match receive_answer(&mut read).await {
                Answer::Refused(refused) => refused,
                other => panic!("{other:?}"),
            }
        }
    };
    for client in [ClientKind::CommandLine, ClientKind::Mcp] {
        let refused = refusal(opening(client, Means::Credential)).await;
        assert_eq!(refused.reason, Refusal::NotAllowed);
    }
    let newer = Opening {
        protocol: PROTOCOL + 1,
        ..opening(ClientKind::App, Means::Credential)
    };
    let refused = refusal(newer).await;
    assert_eq!(
        (refused.reason, refused.protocol),
        (Refusal::Version, PROTOCOL)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_cannot_claim_an_actor() {
    let home = Home::new();
    let process = Process::new(&home).await;
    let mut app = process.connect().await;
    let claim = json!({ "call": {
        "id": 1, "command": "traffic.stop", "input": {}, "actor": { "kind": "user" }
    } });
    frame::send(&mut app.write, &claim, MAX_MESSAGE)
        .await
        .unwrap();
    let end = timeout(SOON, frame::read(&mut app.read, MAX_MESSAGE))
        .await
        .unwrap();
    assert!(end.is_err(), "the connection stays open");
    let mut app = App::open(&process.address, Some(&app.next)).await.unwrap();
    let status = app.call("engine.status", None, json!({})).await.unwrap();
    assert_eq!(status["data"]["stopped"], false);
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_works_before_the_proof() {
    let home = Home::new();
    let process = Process::new(&home).await;
    let call = json!({ "call": { "id": 1, "command": "traffic.stop", "input": {} } });
    let (mut read, mut write) = connect(&process.address).await.unwrap().split();
    frame::send(&mut write, &call, MAX_HANDSHAKE).await.unwrap();
    assert!(matches!(
        receive_answer(&mut read).await,
        Answer::Refused(refused) if refused.reason == Refusal::Protocol
    ));
    // The call in place of the proof.
    let (mut read, mut write) = connect(&process.address).await.unwrap().split();
    let first = opening(ClientKind::App, Means::Credential);
    frame::send(&mut write, &first, MAX_HANDSHAKE)
        .await
        .unwrap();
    assert!(matches!(
        receive_answer(&mut read).await,
        Answer::Challenge(_)
    ));
    frame::send(&mut write, &call, MAX_HANDSHAKE).await.unwrap();
    assert!(matches!(
        receive_answer(&mut read).await,
        Answer::Refused(_)
    ));
    // No proof at all.
    let (mut read, mut write) = connect(&process.address).await.unwrap().split();
    frame::send(&mut write, &first, MAX_HANDSHAKE)
        .await
        .unwrap();
    assert!(matches!(
        receive_answer(&mut read).await,
        Answer::Challenge(_)
    ));
    frame::send(&mut write, &Proof { tag: None }, MAX_HANDSHAKE)
        .await
        .unwrap();
    assert!(matches!(
        receive_answer(&mut read).await,
        Answer::Refused(_)
    ));

    let mut app = process.connect().await;
    let status = app.call("engine.status", None, json!({})).await.unwrap();
    assert_eq!(status["data"]["stopped"], false);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_imitated_engine_learns_nothing() {
    let home = Home::new();
    std::fs::create_dir_all(home.data()).unwrap();
    let listener = Listener::bind(&home.data()).unwrap();
    let address = listener.address().to_owned();
    let imitation = tokio::spawn(async move {
        let mut proofs = 0;
        // The second client leaves before it says anything, because this is another program.
        for _ in 0..2 {
            let (mut read, mut write) = listener.accept().await.unwrap().split();
            if frame::receive::<Opening>(&mut read, MAX_HANDSHAKE)
                .await
                .is_err()
            {
                continue;
            }
            let challenge = json!({ "challenge": {
                "nonce": Nonce::generate().unwrap(), "tag": Nonce::generate().unwrap()
            } });
            frame::send(&mut write, &challenge, MAX_HANDSHAKE)
                .await
                .unwrap();
            proofs += usize::from(frame::read(&mut read, MAX_HANDSHAKE).await.is_ok());
        }
        proofs
    });
    let known = Identity::Credential(Credential::generate().unwrap());
    let result = Connection::open(&address, &known, drop).await;
    assert!(matches!(result, Err(ConnectError::Imposter)));
    let result = Connection::open(&address, &Identity::Program(PROGRAM.into()), drop).await;
    assert!(matches!(result, Err(ConnectError::Imposter)));
    assert_eq!(timeout(SOON, imitation).await.unwrap().unwrap(), 0);
}

// -----------------------------------------------------------------------------
// Hostile traffic on the channel
// -----------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn broken_frames_end_only_their_own_connection() {
    let home = Home::new();
    let process = Process::new(&home).await;
    let mut app = process.connect().await;
    let endless = vec![b' '; 1024 * 1024];
    let too_long = u32::MAX.to_le_bytes();
    let half = [&100_u32.to_le_bytes()[..], b"{"].concat();
    for bytes in [
        &endless[..],
        &too_long,
        &half,
        b"\x02",
        b"\x02\0\0\0{}",
        b"",
    ] {
        let (mut read, mut write) = connect(&process.address).await.unwrap().split();
        // The engine may close the connection before everything is written.
        let _ = timeout(Duration::from_secs(1), write.write_all(bytes)).await;
        drop(write);
        let mut rest = Vec::new();
        // It ends by itself, at the latest when the time for the handshake is over.
        let _ = timeout(SOON, read.read_to_end(&mut rest)).await.unwrap();
        app.call("engine.status", None, json!({})).await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn broken_frames_after_the_proof_do_not_harm_the_engine() {
    let home = Home::new();
    let process = Process::new(&home).await;
    let mut app = process.connect().await;
    let deep = format!(
        "{{\"call\":{{\"id\":1,\"command\":\"a.b\",\"input\":{}",
        "[".repeat(100_000)
    );
    let size = u32::try_from(deep.len()).unwrap().to_le_bytes();
    for bytes in [
        &u32::MAX.to_le_bytes()[..],
        &[&size[..], deep.as_bytes()].concat(),
        b"\x04\0\0\0null",
    ] {
        app.write.write_all(bytes).await.unwrap();
        while frame::read(&mut app.read, MAX_MESSAGE).await.is_ok() {}
        app = App::open(&process.address, Some(&app.next)).await.unwrap();
        app.call("engine.status", None, json!({})).await.unwrap();
    }
}

/// The handshake has five seconds, so a connection that ends sooner was over the limit.
#[tokio::test(flavor = "multi_thread")]
async fn only_a_few_strangers_may_wait_at_once() {
    let home = Home::new();
    let process = Process::new(&home).await;
    let mut strangers = Vec::new();
    for _ in 0..40 {
        strangers.push(connect(&process.address).await.unwrap().split());
    }
    let mut closed = 0;
    for (read, _) in &mut strangers {
        let mut byte = [0];
        let end = timeout(Duration::from_millis(50), read.read(&mut byte)).await;
        closed += usize::from(end.is_ok());
    }
    assert_eq!(closed, 24);
}

#[tokio::test(flavor = "multi_thread")]
async fn thousands_of_strangers_do_not_disturb_the_app() {
    let home = Home::new();
    let process = Process::new(&home).await;
    let mut app = process.connect().await;
    let address = process.address.clone();
    let flood = tokio::spawn(async move {
        let mut open = Vec::new();
        for number in 0..3000 {
            if let Ok(Ok(stream)) = timeout(SOON, connect(&address)).await
                && number % 10 == 0
            {
                open.push(stream);
            }
        }
        open
    });
    let mut slowest = Duration::ZERO;
    while !flood.is_finished() {
        let start = std::time::Instant::now();
        app.call("engine.status", None, json!({})).await.unwrap();
        slowest = slowest.max(start.elapsed());
    }
    let open = flood.await.unwrap();
    assert!(slowest < Duration::from_secs(5), "{slowest:?}");
    drop(app);
    drop(open);
    until(|| read_address(&home.data()).is_some()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_that_never_reads_is_held_back_and_replaced() {
    let home = Home::new();
    let process = Process::new(&home).await;
    let mut app = process.connect().await;
    let input = json!({});
    let mut sent = 0;
    // Each answer has many kilobytes. When neither side takes more, the engine has stopped
    // reading, so nothing piles up in it.
    let blocked = loop {
        let call = app.message("transform.list", None, &input);
        let message = ClientMessage::Call(call);
        let write = frame::send(&mut app.write, &message, MAX_MESSAGE);
        match timeout(Duration::from_secs(2), write).await {
            Err(_) => break true,
            Ok(Err(_)) => break false,
            Ok(Ok(())) => sent += 1,
        }
        assert!(sent < 100_000, "the engine takes calls without a limit");
    };
    assert!(blocked, "the engine closed the connection instead");

    let mut second = App::open(&process.address, Some(&app.next)).await.unwrap();
    second.call("traffic.stop", None, json!({})).await.unwrap();
    let jobs = second.call("job.list", None, json!({})).await.unwrap();
    assert!(jobs["data"]["jobs"].as_array().unwrap().len() <= MAX_CALLS);
}

#[tokio::test(flavor = "multi_thread")]
async fn stop_finds_a_place_among_too_many_calls() {
    let home = Home::new();
    let process = Process::new(&home).await;
    let mut app = process.connect().await;
    let slow = json!({
        "input": { "text": "x".repeat(900_000) },
        "steps": vec![json!({ "transform": "url_encode" }); 12]
    });
    for _ in 0..MAX_CALLS {
        let call = app.message("transform.run", None, &slow);
        app.send(&ClientMessage::Call(call)).await;
    }
    let stop = app.message("traffic.stop", None, &json!({}));
    let stop_id = stop.id;
    app.send(&ClientMessage::Call(stop)).await;
    let mut refused = 0;
    let mut stopped = false;
    for _ in 0..=MAX_CALLS {
        let (id, result) = app.answer().await;
        if id == stop_id {
            stopped = result.is_ok();
        } else if result.is_err_and(|error| error.code == ErrorCode::LimitReached) {
            refused += 1;
        }
    }
    assert!(stopped);
    assert!(
        refused > 0,
        "the machine was too fast for this test to mean anything"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_can_be_cancelled_and_its_number_used_again() {
    let home = Home::new();
    let process = Process::new(&home).await;
    let mut app = process.connect().await;
    let slow = json!({
        "input": { "text": "x".repeat(900_000) },
        "steps": vec![json!({ "transform": "base64_encode" }); 12]
    });
    let call = app.message("transform.run", None, &slow);
    let id = call.id;
    app.send(&ClientMessage::Call(call.clone())).await;
    app.send(&ClientMessage::Call(call.clone())).await;
    app.send(&ClientMessage::Cancel(Cancel { id })).await;
    app.send(&ClientMessage::Cancel(Cancel { id: 999 })).await;
    let mut codes = Vec::new();
    for _ in 0..2 {
        codes.push(app.answer().await.1.unwrap_err().code);
    }
    assert!(codes.contains(&ErrorCode::Conflict), "{codes:?}");
    assert!(codes.contains(&ErrorCode::Cancelled), "{codes:?}");
    app.call("engine.status", None, json!({})).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_repeated_operation_runs_once() {
    let home = Home::new();
    let process = Process::new(&home).await;
    let mut app = process.connect().await;
    let mut call = app.message("project.create", None, &json!({ "name": "Once" }));
    call.operation = Some("create-1".to_owned());
    app.send(&ClientMessage::Call(call.clone())).await;
    let first = app.answer().await.1.unwrap();
    app = App::open(&process.address, Some(&app.next)).await.unwrap();
    app.send(&ClientMessage::Call(call)).await;
    let second = app.answer().await.1.unwrap();
    assert_eq!(first["data"], second["data"]);
    let list = app.call("project.list", None, json!({})).await.unwrap();
    assert_eq!(list["data"]["projects"].as_array().unwrap().len(), 1);
}

// -----------------------------------------------------------------------------
// Life cycle
// -----------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn only_one_of_many_engines_runs() {
    let home = Arc::new(Home::new());
    let starts: Vec<_> = (0..6)
        .map(|_| {
            let home = Arc::clone(&home);
            tokio::spawn(async move { start(&home, Duration::from_secs(60)).await })
        })
        .collect();
    let mut ready = Vec::new();
    let mut running = Vec::new();
    for started in starts {
        let (mut child, report, _) = started.await.unwrap();
        match report {
            Report::Ready { address } => ready.push((child, address)),
            Report::Running { address } => {
                timeout(SOON, child.wait()).await.unwrap().unwrap();
                running.push(address);
            }
            Report::Failed { reason } => panic!("{reason}"),
        }
    }
    assert_eq!(ready.len(), 1);
    assert_eq!(running, vec![ready[0].1.clone(); 5]);
}

#[tokio::test(flavor = "multi_thread")]
async fn it_ends_when_nobody_needs_it() {
    let home = Home::new();
    let mut process = Process::with_linger(&home, Duration::from_millis(300)).await;
    let app = process.connect().await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(
        process.child.try_wait().unwrap().is_none(),
        "the app is there"
    );
    drop(app);
    assert!(process.ends().await);
    assert_eq!(read_address(&home.data()), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn it_ends_when_the_app_dies_during_the_start() {
    let home = Home::new();
    let mut child = Command::new(PROGRAM)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    drop(child.stdin.take());
    timeout(SOON, child.wait()).await.unwrap().unwrap();

    let mut child = Command::new(PROGRAM)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let start = Start {
        protocol: PROTOCOL,
        credential: Credential::generate().unwrap(),
        data: home.data(),
        projects: home.projects(),
        linger_ms: 60_000,
    };
    let mut input = child.stdin.take().unwrap();
    frame::send(&mut input, &start, 65_536).await.unwrap();
    drop(input);
    timeout(Duration::from_secs(15), child.wait())
        .await
        .expect("an engine without an app stays")
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_crash_loses_no_decision() {
    let home = Home::new();
    let mut process = Process::new(&home).await;
    let mut app = process.connect().await;
    let id = app.project("Crash").await;
    let scope = json!({ "include": ["app.example"] });
    app.call("scope.set", Some(id), scope).await.unwrap();
    app.call("traffic.stop", Some(id), json!({})).await.unwrap();
    process.child.kill().await.unwrap();

    let process = Process::new(&home).await;
    let mut app = process.connect().await;
    let status = app.call("engine.status", None, json!({})).await.unwrap();
    assert_eq!(status["data"]["stopped"], true);
    app.call("project.open", None, json!({ "id": id }))
        .await
        .unwrap();
    let scope = app.call("scope.show", Some(id), json!({})).await.unwrap();
    assert_eq!(scope["data"]["scope"]["include"], json!(["app.example"]));
    let search = json!({ "command": "scope.set" });
    let activity = app.call("activity.search", Some(id), search).await.unwrap();
    assert_eq!(activity["data"]["entries"].as_array().unwrap().len(), 2);
    let record = loop {
        let status = app
            .call("project.status", Some(id), json!({}))
            .await
            .unwrap();
        let record = status["data"]["record"].clone();
        if record["state"] != "checking" {
            break record;
        }
    };
    assert_eq!(record["state"], "intact");
}

#[tokio::test(flavor = "multi_thread")]
async fn it_refuses_to_run_without_a_part() {
    let failed = |home: Home| async move {
        let (mut child, report, _) = start(&home, SOON).await;
        assert!(
            !timeout(SOON, child.wait())
                .await
                .unwrap()
                .unwrap()
                .success()
        );
        match report {
            Report::Failed { reason } => reason,
            other => panic!("{other:?}"),
        }
    };
    // The record of the installation is damaged.
    let home = Home::new();
    let mut process = Process::new(&home).await;
    process
        .connect()
        .await
        .call("engine.quit", None, json!({}))
        .await
        .unwrap();
    process.ends().await;
    let folder = home.data().join("installation").join("Installation");
    let database = std::fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.extension().is_some_and(|end| end == "db"))
        .unwrap();
    std::fs::write(database, vec![7; 8192]).unwrap();
    assert!(failed(home).await.contains("activity record"));

    // A file in place of the data folder.
    let home = Home::new();
    std::fs::write(home.data(), "").unwrap();
    assert!(failed(home).await.contains("data folder"));

    // Another version, and a path that depends on where the process runs.
    let home = Home::new();
    for (protocol, data) in [(PROTOCOL + 1, home.data()), (PROTOCOL, "data".into())] {
        let start = Start {
            protocol,
            credential: Credential::generate().unwrap(),
            data,
            projects: home.projects(),
            linger_ms: 0,
        };
        let (_child, report) = start_with(&start).await;
        assert!(matches!(report, Ok(Report::Failed { .. })));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unreadable_stop_switch_counts_as_stopped() {
    let home = Home::new();
    std::fs::create_dir_all(home.data()).unwrap();
    std::fs::write(home.data().join("stopped"), "maybe").unwrap();
    let process = Process::new(&home).await;
    let status = process
        .connect()
        .await
        .call("engine.status", None, json!({}))
        .await
        .unwrap();
    assert_eq!(status["data"]["stopped"], true);
    assert_eq!(status["data"]["stop_state_unreadable"], true);
}

// -----------------------------------------------------------------------------
// The client that the app uses
// -----------------------------------------------------------------------------

fn supervise(runtime: &Handle, home: &Home) -> (Engine, mpsc::UnboundedReceiver<Notice>) {
    let (notices, received) = mpsc::unbounded_channel();
    let engine = Engine::start(runtime, home.launch(SOON), move |notice| {
        let _ = notices.send(notice);
    });
    (engine, received)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_client_starts_a_new_engine_after_a_crash() {
    let home = Home::new();
    let (engine, mut notices) = supervise(&Handle::current(), &home);
    ready(&engine).await;
    status_of(&engine).await.unwrap();
    let address = read_address(&home.data()).unwrap();
    let process = connect(&address).await.unwrap().peer().unwrap().process;
    kill(process);
    let mut state = engine.state();
    timeout(SOON, state.wait_for(|state| *state != State::Ready))
        .await
        .unwrap()
        .unwrap();
    assert!(status_of(&engine).await.is_err() || *engine.state().borrow() == State::Ready);
    ready(&engine).await;
    status_of(&engine).await.unwrap();
    engine.quit().await.unwrap();
    until(|| *engine.state().borrow() == State::Closed).await;
    assert_eq!(read_address(&home.data()), None);
    let mut seen = Vec::new();
    while let Ok(notice) = notices.try_recv() {
        seen.push(notice);
    }
    assert!(seen.contains(&Notice::State(State::Ready)));
    assert!(seen.contains(&Notice::Event(Event::Closing {})), "{seen:?}");
}

#[test]
fn a_new_app_takes_over_after_a_crash() {
    let home = Home::new();
    let first = Runtime::new().unwrap();
    let (engine, _notices) = supervise(first.handle(), &home);
    first.block_on(ready(&engine));
    let address = read_address(&home.data()).unwrap();
    // Dropping the runtime closes the connection without a word, as a crash does.
    drop(first);
    drop(engine);

    let second = Runtime::new().unwrap();
    let (engine, _notices) = supervise(second.handle(), &home);
    second.block_on(async {
        ready(&engine).await;
        status_of(&engine).await.unwrap();
        assert_eq!(
            read_address(&home.data()).unwrap(),
            address,
            "a second engine"
        );
        engine.quit().await.unwrap();
    });
}

#[tokio::test(flavor = "multi_thread")]
async fn the_client_explains_an_engine_that_refuses() {
    let home = Home::new();
    std::fs::write(home.data(), "").unwrap();
    let (engine, _notices) = supervise(&Handle::current(), &home);
    let mut state = engine.state();
    let failed = timeout(
        SOON,
        state.wait_for(|state| matches!(state, State::Failed(_))),
    )
    .await
    .unwrap()
    .unwrap()
    .clone();
    assert!(matches!(failed, State::Failed(reason) if reason.contains("data folder")));
    std::fs::remove_file(home.data()).unwrap();
    engine.retry();
    ready(&engine).await;
    engine.quit().await.unwrap();
}
