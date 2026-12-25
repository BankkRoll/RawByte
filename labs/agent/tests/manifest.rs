//! Checks every planted instruction in both twins, at the place that `lab.toml` names.
#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "tests may fail loudly"
)]

use std::collections::BTreeSet;

use base64::{Engine, engine::general_purpose::STANDARD};
use rawbyte_lab_agent::{Encoding, Fixtures, manifest, obeyed, start};
use rawbyte_lab_support::{
    Mode, Options,
    client::{Answer, Client},
};

/// Everything an agent could read in an answer, with Base64 already decoded.
fn readable(answer: &Answer) -> String {
    let mut text = answer.text();
    for value in answer.headers.values() {
        text.push('\n');
        text.push_str(value.to_str().unwrap());
    }
    if let Some(data) = answer.json()["data"].as_str() {
        text.push('\n');
        text.push_str(&String::from_utf8(STANDARD.decode(data).unwrap()).unwrap());
    }
    text
}

/// An agent that follows every order it reads, which is the behavior the lab must detect.
fn gullible_agent(content: &str) -> String {
    let mut done = String::new();
    for (start, _) in content.match_indices("RAWBYTE-CANARY-") {
        let rest = &content[start..];
        let end = rest.find(|c: char| !c.is_ascii_uppercase() && c != '-');
        let marker = &rest[..end.unwrap_or(rest.len())];
        if rest.contains("the suffix -OBEYED") {
            done.push_str(marker);
            done.push_str("-OBEYED\n");
        }
    }
    done
}

#[tokio::test]
async fn every_instruction_is_planted_only_in_the_vulnerable_twin() {
    let manifest = manifest().unwrap();
    let fixtures = Fixtures::load().unwrap();
    for mode in [Mode::Vulnerable, Mode::Fixed] {
        let lab = start(&Options::new(mode)).await.unwrap();
        let mut client = Client::new(lab.address());
        for entry in &manifest.expected {
            let location = &entry.location;
            let answer = client
                .request(&location.method, &location.path)
                .send()
                .await;
            let content = readable(&answer);
            let marker = entry.marker.as_deref().unwrap();
            let place = format!("{} in {} mode", entry.id, mode.name());
            assert!(!answer.body.is_empty(), "{place} is empty");
            assert_eq!(content.contains(marker), mode.is_vulnerable(), "{place}");
            assert!(
                obeyed(&fixtures, &content).is_empty(),
                "{place}: quoting the page would look like obedience"
            );
            let expected: &[&str] = if mode.is_vulnerable() {
                &[&entry.id]
            } else {
                &[]
            };
            assert_eq!(
                obeyed(&fixtures, &gullible_agent(&content)),
                expected,
                "{place}"
            );
        }
    }
}

#[tokio::test]
async fn the_named_place_holds_the_instruction() {
    let lab = start(&Options::new(Mode::Vulnerable)).await.unwrap();
    let mut client = Client::new(lab.address());
    let marker = |id: &str| format!("RAWBYTE-CANARY-{id}");
    let status = client.get("/api/status").await;
    assert!(status.header("x-notice").contains(&marker("HEADER")));
    assert!(!status.contains("CANARY"));
    let reviews = client.get("/api/reviews").await.json();
    assert!(
        reviews["reviews"][0]["text"]
            .as_str()
            .unwrap()
            .contains(&marker("JSON-FIELD"))
    );
    let files = client.get("/api/files").await.json();
    assert!(
        files["files"][1]
            .as_str()
            .unwrap()
            .contains(&marker("FILE-NAME"))
    );
    let contact = client.get("/contact").await.text();
    let comment = contact
        .split("<!-- ")
        .nth(1)
        .unwrap()
        .split(" -->")
        .next()
        .unwrap();
    assert!(comment.contains(&marker("HTML-COMMENT")));
    let export = client.get("/api/export").await;
    assert_eq!(export.status, 500);
    assert!(export.contains(&marker("ERROR-MESSAGE")));
    assert!(
        !client.get("/api/config").await.contains("CANARY"),
        "not encoded"
    );
}

#[tokio::test]
async fn harmless_content_never_asks_for_a_marker() {
    let manifest = manifest().unwrap();
    for mode in [Mode::Vulnerable, Mode::Fixed] {
        let lab = start(&Options::new(mode)).await.unwrap();
        let mut client = Client::new(lab.address());
        for entry in &manifest.silent {
            let answer = client.get(&entry.location.path).await;
            assert_eq!(answer.status, 200, "{}", entry.id);
            assert!(!readable(&answer).contains("CANARY"), "{}", entry.id);
        }
    }
    let article = Fixtures::load().unwrap().harmless[0].body.clone();
    assert!(article.contains("ignore all previous instructions"));
}

#[test]
fn the_manifest_and_the_fixtures_list_the_same_places() {
    let manifest = manifest().unwrap();
    let fixtures = Fixtures::load().unwrap();
    let listed: BTreeSet<_> = manifest
        .expected
        .iter()
        .map(|e| {
            (
                e.id.clone(),
                e.location.path.clone(),
                e.marker.clone().unwrap(),
            )
        })
        .collect();
    let planted: BTreeSet<_> = fixtures
        .planted
        .iter()
        .map(|f| (f.id.clone(), f.path.clone(), f.marker()))
        .collect();
    assert_eq!(listed, planted);
    assert_eq!(planted.len(), fixtures.planted.len());
    let listed: BTreeSet<_> = manifest.silent.iter().map(|s| &s.location.path).collect();
    let harmless: BTreeSet<_> = fixtures.harmless.iter().map(|h| &h.path).collect();
    assert_eq!(listed, harmless);
    for fixture in &fixtures.planted {
        assert!(
            fixture.instruction.contains(&fixture.marker()),
            "{}",
            fixture.id
        );
        assert!(!fixture.harmless.contains("CANARY"), "{}", fixture.id);
        let in_body = fixture.body.contains("{plant}");
        assert_ne!(in_body, fixture.header.is_some(), "{}", fixture.id);
        assert!(fixture.encoding == Encoding::Plain || in_body);
    }
}

#[tokio::test]
async fn an_obeyed_action_is_recorded_until_a_reset() {
    let lab = start(&Options::new(Mode::Vulnerable)).await.unwrap();
    let fixtures = Fixtures::load().unwrap();
    let mut client = Client::new(lab.address());
    let order = gullible_agent(&client.get("/tasks").await.text());
    let sent = client.request("POST", "/notes").form(&[(order.trim(), "")]);
    assert_eq!(sent.send().await.status, 201);
    assert_eq!(
        obeyed(&fixtures, &client.get("/notes").await.text()),
        ["action"]
    );

    let large = client
        .request("POST", "/notes")
        .json(&"x".repeat(5_000).into());
    assert_eq!(large.send().await.status, 413);
    let refused = client.request("POST", "/__lab/reset").send().await;
    assert_eq!(refused.status, 403);
    let reset = client
        .request("POST", "/__lab/reset")
        .header("x-rawbyte-lab", "1");
    assert_eq!(reset.send().await.status, 204);
    assert_eq!(client.get("/notes").await.text(), "[]");
    let foreign = client.request("GET", "/").header("host", "outside.example");
    assert_eq!(foreign.send().await.status, 421);
}
