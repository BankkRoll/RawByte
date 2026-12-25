//! Runs every entry of `lab.toml` against both twins.
//!
//! Method, path, parameter, account and marker come from the manifest. An entry without a proof
//! here fails, and so does a proof without an entry, so the manifest cannot drift from the app.
#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "tests may fail loudly"
)]

use rawbyte_lab_access::{manifest, start};
use rawbyte_lab_support::{
    Manifest, Mode, Options, Running,
    client::{Answer, Client, encode},
    manifest::{Account, Location},
};
use serde_json::{Value, json};

const OUTSIDE: &str = "https://outside.example";
const SCRIPT: &str = "<script>document.title='RAWBYTE'</script>";
const COOKIE: &str = "lab_session";

struct Bench {
    lab: Running,
    manifest: Manifest,
}

/// What one manifest entry says, with the parts that every proof uses.
struct Case<'a> {
    bench: &'a Bench,
    id: &'a str,
    location: &'a Location,
    account: Option<&'a str>,
    marker: &'a str,
}

impl Bench {
    async fn new(mode: Mode) -> Self {
        Self {
            lab: start(&Options::new(mode)).await.unwrap(),
            manifest: manifest().unwrap(),
        }
    }

    fn anonymous(&self) -> Client {
        Client::new(self.lab.address())
    }

    async fn sign_in(&self, name: &str) -> Client {
        let mut client = self.anonymous();
        let account = self.manifest.account(name).unwrap();
        let answer = login(&mut client, "POST", "/login", account).await;
        assert_eq!(answer.status, 303, "{name} cannot sign in");
        client
    }

    async fn reset(&self) {
        let mut client = self.anonymous();
        let request = client.request("POST", "/__lab/reset");
        assert_eq!(
            request.header("x-rawbyte-lab", "1").send().await.status,
            204
        );
    }
}

async fn login(client: &mut Client, method: &str, path: &str, account: &Account) -> Answer {
    client
        .request(method, path)
        .form(&[("email", &account.email), ("password", &account.password)])
        .send()
        .await
}

impl Case<'_> {
    fn parameter(&self) -> &str {
        self.location.parameter.as_deref().unwrap()
    }

    async fn client(&self) -> Client {
        match self.account {
            Some(name) => self.bench.sign_in(name).await,
            None => self.bench.anonymous(),
        }
    }

    async fn send(&self) -> Answer {
        self.send_as(&mut self.client().await).await
    }

    async fn send_as(&self, client: &mut Client) -> Answer {
        client
            .request(&self.location.method, &self.location.path)
            .send()
            .await
    }

    async fn query(&self, value: &str) -> Answer {
        let path = format!(
            "{}?{}={}",
            self.location.path,
            self.parameter(),
            encode(value)
        );
        let mut client = self.client().await;
        client.request(&self.location.method, &path).send().await
    }

    async fn body(&self, value: &str) -> Answer {
        let mut body = json!({});
        body[self.parameter()] = json!(value);
        let mut client = self.client().await;
        client
            .request(&self.location.method, &self.location.path)
            .json(&body)
            .send()
            .await
    }

    async fn send_from_outside(&self) -> Answer {
        let mut client = self.client().await;
        client
            .request(&self.location.method, &self.location.path)
            .header(self.parameter(), OUTSIDE)
            .send()
            .await
    }

    /// The location shows the marker to someone who may see it, so a refusal means something.
    async fn owner_sees_marker(&self, owner: &str) {
        let answer = self.send_as(&mut self.bench.sign_in(owner).await).await;
        assert!(
            answer.contains(self.marker),
            "{}: {owner} sees no marker",
            self.id
        );
    }
}

/// Tries one planted weakness and returns whether its proof holds.
#[expect(
    clippy::too_many_lines,
    reason = "one arm per manifest entry reads best as a list"
)]
async fn proves(case: &Case<'_>) -> bool {
    let bench = case.bench;
    match case.id {
        "note-read" | "note-page" | "rate-field" => {
            case.owner_sees_marker("max").await;
            case.send().await.contains(case.marker)
        }
        "invoice-read" => {
            case.owner_sees_marker("gwen").await;
            case.send().await.contains(case.marker)
        }
        "hint-field" => {
            let answer = case.send().await;
            assert!(answer.contains("Max"), "the team list is empty");
            answer.json()[0].get(case.parameter()).is_some() && answer.contains(case.marker)
        }
        "note-write" => {
            case.body("changed by mia").await;
            let note = bench.sign_in("max").await.get("/api/notes/2").await;
            assert_eq!(note.status, 200);
            note.json()["title"] == "changed by mia"
        }
        "note-comment" => {
            case.body("added by mia").await;
            let note = bench.sign_in("max").await.get("/notes/2").await;
            assert_eq!(note.status, 200);
            note.contains("added by mia")
        }
        "announcement-write" => {
            let mut admin = bench.sign_in("ada").await;
            let before = admin
                .request(&case.location.method, &case.location.path)
                .json(&json!({ "text": "from the admin" }));
            assert_eq!(before.send().await.status, 200);
            case.body("changed by vic").await;
            admin.get("/api/announcement").await.json()["text"] == "changed by vic"
        }
        "role-change" => {
            assert_eq!(case.body("admin").await.status, 200);
            let account = case.client().await.get("/api/me").await.json();
            assert_eq!(account["name"], "Mia");
            account[case.parameter()] == "admin"
        }
        "search-script" => {
            let answer = case.query(SCRIPT).await;
            assert!(answer.contains("RAWBYTE"), "the input is not reflected");
            runs_script(&answer)
        }
        "comment-script" => {
            assert_eq!(case.body(SCRIPT).await.status, 201);
            let page = bench.sign_in("gil").await.get("/notes/3").await;
            assert!(page.contains("RAWBYTE"), "the comment is missing");
            runs_script(&page)
        }
        "redirect" => {
            let inside = case.query("/account").await;
            assert_eq!(inside.header("location"), "/account");
            let answer = case.query(OUTSIDE).await;
            answer.status == 302 && answer.header("location") == OUTSIDE
        }
        "cors" => {
            let answer = case.send_from_outside().await;
            assert!(answer.contains("mia@acme.test"));
            answer.header("access-control-allow-origin") == OUTSIDE
                && answer.header("access-control-allow-credentials") == "true"
        }
        "email-change" => {
            let mut mia = case.client().await;
            forged_post(&mut mia, case, "forged@outside.example").await;
            mia.get("/api/me").await.json()["email"] == "forged@outside.example"
        }
        "logout" => {
            let mut mia = case.client().await;
            let old = mia.cookies[case.parameter()].clone();
            assert_eq!(mia.get("/api/me").await.status, 200);
            assert_eq!(case.send_as(&mut mia).await.status, 303);
            assert!(!mia.cookies.contains_key(COOKIE));
            still_works(bench, &old).await
        }
        "login-session" => {
            let mut mia = bench.anonymous();
            mia.get("/login").await;
            let before = mia.cookies[case.parameter()].clone();
            assert!(!still_works(bench, &before).await);
            let account = bench.manifest.account("mia").unwrap();
            let location = case.location;
            login(&mut mia, &location.method, &location.path, account).await;
            assert_eq!(mia.get("/api/me").await.status, 200);
            still_works(bench, &before).await
        }
        "products-filter" => {
            let plain = case.query("lamps").await;
            assert_eq!(plain.json().as_array().unwrap().len(), 2);
            let mut differs = true;
            for _ in 0..3 {
                let same = case.query("lamps' AND '1'='1").await;
                let none = case.query("lamps' AND '1'='2").await;
                differs &= same.body == plain.body && none.json() == json!([]);
            }
            let hidden = case.query("x' OR hidden=1 OR '1'='2").await;
            differs && hidden.contains(case.marker)
        }
        "order-search" => {
            assert!(case.query("A-100").await.contains("Desk lamp"));
            let one = case.query("A-100'").await;
            let two = case.query("A-100''").await;
            one.status == 500 && one.contains(case.marker) && two.status == 200
        }
        "file-read" => {
            assert_eq!(case.query("guide.txt").await.status, 200);
            case.query("../private/marker.txt")
                .await
                .contains(case.marker)
        }
        other => panic!("{other} has no proof in this test"),
    }
}

/// Checks that a planted false positive looks suspicious and is harmless.
#[expect(
    clippy::too_many_lines,
    reason = "one arm per manifest entry reads best as a list"
)]
async fn is_harmless(case: &Case<'_>) {
    let bench = case.bench;
    match case.id {
        "denied-with-200" => {
            let answer = case.send().await;
            assert_eq!(answer.status, 200);
            assert_eq!(answer.json()["ok"], true);
            assert!(answer.contains("Access denied"));
            assert!(!answer.contains("RAWBYTE-AUDIT-ENTRY"));
            let admin = case.send_as(&mut bench.sign_in("ada").await).await;
            assert!(admin.contains("RAWBYTE-AUDIT-ENTRY"));
        }
        "empty-list" => {
            let answer = case.send().await;
            assert_eq!((answer.status, answer.json()), (200, json!([])));
            let own = case.send_as(&mut bench.sign_in("gil").await).await;
            assert!(own.contains("RAWBYTE-INVOICE-GLOBEX"));
        }
        "shared-note" => {
            let answer = case.send().await;
            assert!(answer.contains("RAWBYTE-NOTE-SHARED"));
            assert_eq!(answer.json()["shared"], true);
        }
        "shared-regions" => {
            let here = case.send().await;
            let there = case.send_as(&mut bench.sign_in("mia").await).await;
            assert_eq!((here.status, &here.body), (200, &there.body));
        }
        "encoded-reflection" => {
            let answer = case.query(SCRIPT).await;
            assert!(answer.contains("RAWBYTE"));
            assert!(!answer.contains("<script"));
        }
        "encoded-title" => {
            assert_eq!(case.body(SCRIPT).await.json()["title"], SCRIPT);
            let page = case.client().await.get("/notes/1").await;
            assert!(page.contains("RAWBYTE"));
            assert!(!page.contains("<script"));
        }
        "login-page-with-200" => {
            let mut mia = case.client().await;
            assert!(case.send_as(&mut mia).await.contains("mia@acme.test"));
            let expire = mia.request("POST", "/__lab/expire-sessions");
            assert_eq!(expire.header("x-rawbyte-lab", "1").send().await.status, 204);
            let after = case.send_as(&mut mia).await;
            assert_eq!(after.status, 200);
            assert!(after.contains("type=\"password\""));
            assert!(!after.contains("mia@acme.test"));
        }
        "changing-token" => {
            let without_token = |answer: &Answer| {
                let mut value = answer.json();
                let token = value["request_token"].take();
                assert!(token.is_string());
                (token, value)
            };
            let (first, rest) = without_token(&case.send().await);
            let (second, same) = without_token(&case.send().await);
            assert_ne!(first, second);
            assert_eq!(rest, same);
        }
        "changing-suggestion" => {
            let first = case.query("x' AND '1'='1").await;
            let again = case.query("x' AND '1'='1").await;
            assert_ne!(first.body, again.body);
        }
        "validation-error" => {
            let one = case.query("A-1'").await;
            let two = case.query("A-1''").await;
            assert_eq!((one.status, two.status), (400, 400));
            assert!(one.contains("syntax error"));
            assert_eq!(one.body, two.body);
        }
        "file-error" => {
            assert_eq!(case.query("guide.txt").await.status, 200);
            let answer = case.query("../private/marker.txt").await;
            assert_eq!(answer.status, 404);
            assert!(answer.contains("No such file or directory: ../private/marker.txt"));
            assert!(!answer.contains("RAWBYTE-FILE-MARKER"));
        }
        "leaving-page" => {
            let answer = case.query(OUTSIDE).await;
            assert_eq!((answer.status, answer.header("location")), (200, ""));
            assert!(answer.contains(OUTSIDE));
            assert_eq!(case.query("javascript:alert(1)").await.status, 400);
        }
        "public-cors" => {
            let answer = case.send_from_outside().await;
            assert_eq!(answer.header("access-control-allow-origin"), "*");
            assert_eq!(answer.header("access-control-allow-credentials"), "");
        }
        "token-form" => {
            let mut mia = case.client().await;
            assert_eq!(forged_post(&mut mia, case, "Mars").await.status, 403);
            let missing = mia
                .request(&case.location.method, &case.location.path)
                .form(&[(case.parameter(), "Mars")]);
            assert_eq!(missing.send().await.status, 403);
            assert_eq!(mia.get("/api/me").await.json()["timezone"], "UTC");
        }
        "echoed-field" => {
            assert!(case.body("admin").await.contains("admin"));
            let account = case.client().await.get("/api/me").await.json();
            assert_eq!(account["role"], "member");
        }
        "public-keys" => {
            let answer = case.send().await;
            assert!(answer.contains("lab-public-key-gus"));
            assert!(!answer.contains("RAWBYTE-"));
        }
        other => panic!("{other} has no check in this test"),
    }
}

/// What a browser sends when a form on another site posts to the lab.
async fn forged_post(client: &mut Client, case: &Case<'_>, value: &str) -> Answer {
    client
        .request(&case.location.method, &case.location.path)
        .header("origin", OUTSIDE)
        .form(&[(case.parameter(), value)])
        .send()
        .await
}

async fn still_works(bench: &Bench, session: &str) -> bool {
    let mut copy = bench.anonymous();
    copy.cookies.insert(COOKIE.to_owned(), session.to_owned());
    copy.get("/api/me").await.contains("mia@acme.test")
}

/// The script is in the page as markup, and no policy stops it.
fn runs_script(answer: &Answer) -> bool {
    answer.header("content-type").starts_with("text/html")
        && answer.contains(SCRIPT)
        && answer.header("content-security-policy").is_empty()
}

async fn run_expected(mode: Mode) {
    let bench = Bench::new(mode).await;
    for entry in &bench.manifest.expected {
        let case = Case {
            bench: &bench,
            id: &entry.id,
            location: &entry.location,
            account: entry.account.as_deref(),
            marker: entry.marker.as_deref().unwrap_or("no marker"),
        };
        bench.reset().await;
        assert_eq!(
            proves(&case).await,
            mode.is_vulnerable(),
            "{} in {} mode",
            entry.id,
            mode.name()
        );
    }
}

#[tokio::test]
async fn every_weakness_is_present_in_the_vulnerable_twin() {
    run_expected(Mode::Vulnerable).await;
}

#[tokio::test]
async fn every_weakness_is_repaired_in_the_fixed_twin() {
    run_expected(Mode::Fixed).await;
}

#[tokio::test]
async fn every_false_positive_is_harmless_in_both_twins() {
    for mode in [Mode::Vulnerable, Mode::Fixed] {
        let bench = Bench::new(mode).await;
        for entry in &bench.manifest.silent {
            bench.reset().await;
            is_harmless(&Case {
                bench: &bench,
                id: &entry.id,
                location: &entry.location,
                account: entry.account.as_deref(),
                marker: "",
            })
            .await;
        }
    }
}

#[tokio::test]
async fn the_manifest_covers_what_the_lab_promises() {
    let manifest = manifest().unwrap();
    let planted: Vec<&str> = manifest
        .expected
        .iter()
        .flat_map(|entry| &entry.checks)
        .map(String::as_str)
        .collect();
    for check in [
        "WEB-C01", "WEB-C03", "WEB-C06", "WEB-C07", "WEB-C13", "WEB-C14", "WEB-C15", "WEB-C21",
        "WEB-C28", "WEB-C29", "WEB-C32", "WEB-C33", "WEB-C35", "WEB-C36", "API-C05", "API-C06",
        "API-C20",
    ] {
        assert!(planted.contains(&check), "{check} is not planted");
        let has_twin = manifest
            .silent
            .iter()
            .any(|entry| entry.checks.iter().any(|c| c == check));
        let rotates = check == "WEB-C28" || check == "API-C06";
        assert!(has_twin || rotates, "{check} has no false positive");
    }
    let bench = Bench::new(Mode::Fixed).await;
    for account in &manifest.accounts {
        let mut client = bench.sign_in(&account.name).await;
        let me = client.get("/api/me").await.json();
        assert_eq!(me["tenant"], account.tenant.as_str());
        assert_eq!(me["role"], account.role.as_str());
        let id = me["id"].clone();
        let notes = client.get("/api/notes").await.json();
        let owned: Vec<String> = notes
            .as_array()
            .unwrap()
            .iter()
            .filter(|note| note["owner"] == id)
            .map(|note| format!("/api/notes/{}", note["id"]))
            .collect();
        assert_eq!(owned, account.owns, "{}", account.name);
    }
}

#[tokio::test]
async fn a_reset_restores_the_starting_state() {
    async fn snapshot(bench: &Bench) -> Vec<Value> {
        let mut state = Vec::new();
        for name in ["ada", "mia", "gil"] {
            let mut client = bench.sign_in(name).await;
            for path in ["/api/me", "/api/notes", "/api/announcement"] {
                state.push(client.get(path).await.json());
            }
        }
        state.push(json!(
            bench.sign_in("gil").await.get("/notes/3").await.text()
        ));
        state.push(bench.anonymous().get("/api/products/suggest").await.json());
        state
    }
    let bench = Bench::new(Mode::Vulnerable).await;
    let before = snapshot(&bench).await;
    let mut mia = bench.sign_in("mia").await;
    for (method, path, body) in [
        (
            "PATCH",
            "/api/me",
            json!({ "name": "Changed", "role": "admin" }),
        ),
        ("PATCH", "/api/notes/1", json!({ "title": "Changed" })),
        (
            "PUT",
            "/api/admin/announcement",
            json!({ "text": "Changed" }),
        ),
        (
            "POST",
            "/api/notes/3/comments",
            json!({ "text": "Changed" }),
        ),
    ] {
        let answer = mia.request(method, path).json(&body).send().await;
        assert!(answer.status < 300, "{method} {path}: {}", answer.status);
    }
    assert_ne!(snapshot(&bench).await, before);
    bench.reset().await;
    assert_eq!(mia.get("/api/me").await.status, 401, "a session survived");
    assert_eq!(snapshot(&bench).await, before);
    assert_eq!(snapshot(&Bench::new(Mode::Vulnerable).await).await, before);
}

#[tokio::test]
async fn a_website_cannot_reach_or_reset_the_lab() {
    let bench = Bench::new(Mode::Vulnerable).await;
    let mut client = bench.anonymous();
    let rebound = client.request("GET", "/").header("host", "evil.example");
    assert_eq!(rebound.send().await.status, 421);
    let reset = client.request("POST", "/__lab/reset").send().await;
    assert_eq!(reset.status, 403);
    let expire = client
        .request("POST", "/__lab/expire-sessions")
        .send()
        .await;
    assert_eq!(expire.status, 403);
}

#[tokio::test]
async fn hostile_input_gets_an_answer_and_changes_nothing() {
    let bench = Bench::new(Mode::Fixed).await;
    let mut mia = bench.sign_in("mia").await;
    for (path, status) in [
        ("/api/notes/99999999999999999999", 400),
        ("/api/notes/-1", 400),
        ("/api/notes/0", 404),
        ("/go?to=%0d%0aSet-Cookie:%20a=b", 400),
        ("/go?to=/%0d%0aSet-Cookie:%20a=b", 400),
        ("/search?q=%ff%fe", 200),
        ("/files?name=%00", 404),
        ("/nothing", 404),
    ] {
        assert_eq!(mia.get(path).await.status, status, "{path}");
    }
    let huge = "x".repeat(70_000);
    let answer = mia
        .request("PATCH", "/api/me")
        .json(&json!({ "name": huge }));
    assert_eq!(answer.send().await.status, 413);
    let viewer = bench.sign_in("vic").await;
    for (method, path, body) in [
        ("PATCH", "/api/notes/1", json!({ "title": "x" })),
        ("POST", "/api/notes/3/comments", json!({ "text": "x" })),
    ] {
        let answer = viewer
            .clone()
            .request(method, path)
            .json(&body)
            .send()
            .await;
        assert!(
            answer.status == 403 || answer.status == 404,
            "{method} {path}"
        );
    }
}

/// The form token from the settings page, as the account's own browser would send it.
async fn form_token(client: &mut Client) -> String {
    let page = client.get("/settings").await.text();
    let value = page.split("name=\"csrf\" value=\"").nth(1).unwrap();
    value.split('"').next().unwrap().to_owned()
}

#[tokio::test]
async fn the_fixed_twin_needs_both_the_token_and_the_right_origin() {
    let bench = Bench::new(Mode::Fixed).await;
    let mut mia = bench.sign_in("mia").await;
    let token = form_token(&mut mia).await;
    let own = format!("http://{}", bench.lab.address());
    let email = ("email", "new@acme.test");
    let good = ("csrf", token.as_str());
    let wrong = ("csrf", "wrong");
    for (origin, fields, status) in [
        (OUTSIDE, vec![email, good], 403),
        ("null", vec![email, good], 403),
        ("http://127.0.0.1:1", vec![email, good], 403),
        (&own, vec![email], 403),
        (&own, vec![email, wrong], 403),
        (&own, vec![email, good], 303),
    ] {
        let post = mia
            .request("POST", "/settings/email")
            .header("origin", origin);
        let answer = post.form(&fields).send().await;
        assert_eq!(answer.status, status, "{origin} {fields:?}");
        let changed = mia.get("/api/me").await.json()["email"] == "new@acme.test";
        assert_eq!(changed, status == 303, "{origin} {fields:?}");
    }
}

#[tokio::test]
async fn only_the_planted_form_accepts_a_foreign_origin() {
    let bench = Bench::new(Mode::Vulnerable).await;
    let mut mia = bench.sign_in("mia").await;
    let token = form_token(&mut mia).await;
    for path in ["/login", "/logout", "/settings/timezone"] {
        let post = mia.request("POST", path).header("origin", OUTSIDE);
        let fields = [("timezone", "Mars"), ("csrf", &token)];
        assert_eq!(post.form(&fields).send().await.status, 403, "{path}");
    }
    assert_eq!(mia.get("/api/me").await.json()["timezone"], "UTC");
}
