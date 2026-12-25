//! `CONNECT`: capture in scope, an untouched tunnel for everything else.

use rawbyte_client::CertificateProblem;
use rawbyte_gate::TestKind;
use rawbyte_proxy::{Outcome, OutsideReason, Part, Problem, Source};

use crate::support::{Certificate, OK, Plan, Server, World, soon};

const REQUEST: &str = "GET /x HTTP/1.1\r\nHost: HOST\r\n\r\n";

fn request(host: &str, port: u16) -> String {
    REQUEST.replace("HOST", &format!("{host}:{port}"))
}

#[tokio::test]
async fn https_in_scope_is_captured_with_our_certificate() {
    let certificate = Certificate::new("a.test");
    let server = Server::secure(&certificate, OK).await;
    let world = Plan::new(&["a.test"], &[])
        .trusting(&certificate)
        .start()
        .await;
    let port = server.port;
    let mut browser = world.secure("a.test", port, &[b"h2", b"http/1.1"]).await;
    // The server speaks only HTTP/1.1, so the browser is not offered more.
    assert_eq!(browser.protocol.as_deref(), Some(&b"http/1.1"[..]));
    let sent = request("a.test", port);
    for _ in 0..2 {
        browser.tab.write(&sent).await;
        browser.tab.expect(OK).await;
    }
    assert_eq!(server.log.text(), sent.repeat(2));
    let records = world.notes.finished(2).await;
    assert_eq!(records[1].text(Part::Received), sent);
    let connection = records[1].ending().connection.clone().unwrap();
    assert!(connection.tls.is_some());
    assert_eq!(connection.certificate.unwrap().problems, []);
}

#[tokio::test]
async fn a_bad_certificate_of_the_server_stays_visible() {
    // It is for another name, and nobody trusted signed it.
    let certificate = Certificate::new("other.test");
    let server = Server::secure(&certificate, OK).await;
    let world = World::new(&["a.test"], &[]).await;
    let mut browser = world.secure("a.test", server.port, &[]).await;
    browser.tab.write(request("a.test", server.port)).await;
    let answer = browser.tab.rest_text().await;
    assert!(answer.starts_with("HTTP/1.1 502"), "{answer}");
    assert!(answer.contains("certificate of the server is not valid"));
    assert_eq!(server.log.text(), "", "the request never left");
    let records = world.notes.finished(1).await;
    let ending = records[0].ending();
    assert_eq!(ending.outcome, Outcome::Failed);
    let report = ending.connection.clone().unwrap().certificate.unwrap();
    assert!(report.problems.contains(&CertificateProblem::WrongName));
    assert!(report.problems.contains(&CertificateProblem::UnknownIssuer));

    let mut plan = Plan::new(&["a.test"], &[]);
    plan.accepts = Some("a.test");
    let world = plan.start().await;
    let mut browser = world.secure("a.test", server.port, &[]).await;
    browser.tab.write(request("a.test", server.port)).await;
    browser.tab.expect(OK).await;
    let records = world.notes.finished(1).await;
    let connection = records[0].ending().connection.clone().unwrap();
    let report = connection.certificate.unwrap();
    assert!(report.accepted_by_choice);
    assert!(report.problems.contains(&CertificateProblem::WrongName));
}

#[tokio::test]
async fn everything_else_stays_encrypted_from_end_to_end() {
    for (name, reason, scope, exclude, passes) in [
        ("b.test", OutsideReason::NotIncluded, "a.test", None, false),
        (
            "x.b.test",
            OutsideReason::Excluded("x.b.test".into()),
            "*.b.test",
            Some("x.b.test"),
            false,
        ),
        ("a.test", OutsideReason::PassThrough, "a.test", None, true),
    ] {
        let certificate = Certificate::new(name);
        let server = Server::secure(&certificate, OK).await;
        let world = Plan::new(&[scope], exclude.as_slice())
            .change(|settings| {
                if passes {
                    settings.pass_through = vec![name.parse().unwrap()];
                }
            })
            .start()
            .await;
        let tab = world.tunnel(&format!("{name}:{}", server.port)).await;
        // The browser sees the certificate of the server itself.
        let trusted = certificate.certificate.der().clone();
        let mut browser = soon(tab.encrypt(name, trusted, &[])).await.unwrap();
        browser.tab.write(request(name, server.port)).await;
        browser.tab.expect(OK).await;
        assert_eq!(server.log.connections(), 1, "no connection of our own");
        drop(browser);
        let facts = world.notes.all_facts(1).await;
        assert_eq!(facts[0].host.to_string(), name);
        assert_eq!(facts[0].port, server.port);
        assert_eq!(facts[0].reason, reason);
        assert_eq!((&facts[0].method, facts[0].status), (&None, None));
        assert!(facts[0].sent > 200 && facts[0].received > 200);
        assert!(world.notes.records().is_empty());
        assert!(!format!("{facts:?}").contains("/x"));
    }
}

#[tokio::test]
async fn another_name_in_the_handshake_is_not_intercepted() {
    let certificate = Certificate::new("b.test");
    let server = Server::secure(&certificate, OK).await;
    let world = World::new(&["a.test"], &[]).await;
    let tab = world.tunnel(&format!("a.test:{}", server.port)).await;
    let trusted = certificate.certificate.der().clone();
    let mut browser = soon(tab.encrypt("b.test", trusted, &[])).await.unwrap();
    browser.tab.write(request("b.test", server.port)).await;
    browser.tab.expect(OK).await;
    drop(browser);
    let facts = world.notes.all_facts(1).await;
    assert_eq!(facts[0].reason, OutsideReason::OtherName);
    assert!(world.notes.records().is_empty());
}

#[tokio::test]
async fn plain_http_in_a_tunnel_is_captured_and_other_protocols_pass() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.test"], &[]).await;
    let mut tab = world.tunnel(&format!("a.test:{}", server.port)).await;
    tab.write(request("a.test", server.port)).await;
    tab.expect(OK).await;
    assert_eq!(world.notes.finished(1).await[0].opening.path, "/x");

    // Here the server speaks first.
    let greeting = Server::run(None, |mut peer| async move {
        peer.write("220 hello\r\n").await;
        peer.wait_for_close().await;
    })
    .await;
    let mut tab = world.tunnel(&format!("a.test:{}", greeting.port)).await;
    tab.expect("220 hello\r\n").await;
    drop(tab);
    let facts = world.notes.all_facts(1).await;
    assert_eq!(facts[0].reason, OutsideReason::UnknownProtocol);
}

#[tokio::test]
async fn a_client_that_does_not_trust_us_is_explained() {
    let certificate = Certificate::new("a.test");
    let server = Server::secure(&certificate, OK).await;
    let world = World::new(&["a.test"], &[]).await;
    let address = format!("a.test:{}", server.port);
    let stranger = Certificate::new("x.test").certificate.der().clone();
    let tab = world.tunnel(&address).await;
    assert!(tab.encrypt("a.test", stranger, &[]).await.is_err());
    crate::support::eventually(|| {
        world
            .notes
            .problems()
            .contains(&Problem::Untrusted)
            .then_some(())
    })
    .await;

    // A program that pins closes without a word.
    let mut tab = world.tunnel(&address).await;
    tab.write([0x16, 3, 1, 0, 200, 1, 0, 0, 196]).await;
    drop(tab);
    let trusted = world.authority.certificate_der().clone();
    let tab = world.tunnel(&address).await;
    assert!(tab.encrypt("a.test", trusted, &[b"spdy/1"]).await.is_err());
    crate::support::eventually(|| {
        world
            .notes
            .problems()
            .contains(&Problem::ClientProtocol)
            .then_some(())
    })
    .await;
}

#[tokio::test]
async fn a_host_that_leaves_the_scope_gets_a_tunnel() {
    let certificate = Certificate::new("a.test");
    let server = Server::secure(&certificate, OK).await;
    let world = Plan::new(&["a.test"], &[])
        .trusting(&certificate)
        .start()
        .await;
    let mut browser = world.secure("a.test", server.port, &[]).await;
    browser.tab.write(request("a.test", server.port)).await;
    browser.tab.expect(OK).await;
    world.set_scope(&["b.test"], &[]);
    browser.tab.write(request("a.test", server.port)).await;
    // Without an answer, a browser sends it again on a new connection.
    assert_eq!(browser.tab.rest_text().await, "");
    assert_eq!(world.notes.records().len(), 1);
    let tab = world.tunnel(&format!("a.test:{}", server.port)).await;
    let trusted = certificate.certificate.der().clone();
    soon(tab.encrypt("a.test", trusted, &[])).await.unwrap();
}

#[tokio::test]
async fn a_tool_reaches_nothing_outside_the_scope() {
    let certificate = Certificate::new("b.test");
    let server = Server::secure(&certificate, OK).await;
    let world = Plan::new(&["a.test"], &[])
        .change(|settings| {
            settings.source = Source::Tool(TestKind::Crawl);
            settings.pass_through = vec!["a.test:9".parse().unwrap()];
        })
        .start()
        .await;
    for address in [format!("b.test:{}", server.port), "a.test:9".into()] {
        let mut tab = world.browser().await;
        tab.write(format!("CONNECT {address} HTTP/1.1\r\n\r\n"))
            .await;
        assert!(tab.rest_text().await.starts_with("HTTP/1.1 403"));
    }
    let mut tab = world.browser().await;
    tab.write(crate::support::get("b.test", server.port, "/"))
        .await;
    assert!(tab.rest_text().await.starts_with("HTTP/1.1 403"));
    // A name that differs in the handshake is not passed on either.
    let tab = world.tunnel(&format!("a.test:{}", server.port)).await;
    let trusted = certificate.certificate.der().clone();
    assert!(soon(tab.encrypt("b.test", trusted, &[])).await.is_err());
    assert_eq!(server.log.connections(), 0);
    assert!(world.notes.facts().is_empty());
}
