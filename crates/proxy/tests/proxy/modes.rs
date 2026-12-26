//! Other ways in than an HTTP proxy, with the same rules.

use std::{io, time::Duration};

use rawbyte_core::id::ProjectId;
use rawbyte_gate::{Scheme, TestKind};
use rawbyte_lab_support::client::connect;
use rawbyte_proxy::{
    Mode, Outcome, OutsideReason, Part, Problem, Proxy, Settings, Source, StartError,
};

use crate::support::{
    Certificate, OK, Plan, Server, Tab, World, eventually, secret, short, soon, target,
};

fn socks(include: &[&str]) -> Plan {
    Plan::new(include, &[]).change(|settings| settings.mode = Mode::Socks5)
}

fn reverse(include: &[&str], url: &str) -> Plan {
    let mode = Mode::Reverse(target(url));
    Plan::new(include, &[]).change(|settings| settings.mode = mode)
}

fn transparent(include: &[&str], tls_port: u16) -> Plan {
    Plan::new(include, &[]).change(|settings| settings.mode = Mode::Transparent { tls_port })
}

/// A SOCKS5 request for a name.
fn wanted(host: &str, port: u16) -> Vec<u8> {
    let length = u8::try_from(host.len()).unwrap();
    [&[5, 1, 0, 3, length], host.as_bytes(), &port.to_be_bytes()].concat()
}

/// Asks for a connection, and returns the code of the answer.
async fn ask(tab: &mut Tab, host: &str, port: u16) -> u8 {
    tab.write([5, 1, 0]).await;
    assert_eq!(tab.exactly(2).await, [5, 0]);
    tab.write(wanted(host, port)).await;
    let answer = tab.exactly(10).await;
    assert_eq!(answer[0], 5);
    assert_eq!(answer[2..], [0, 1, 0, 0, 0, 0, 0, 0]);
    answer[1]
}

async fn refused_with(world: &World, problem: Problem) {
    eventually(|| world.notes.problems().contains(&problem).then_some(())).await;
}

#[tokio::test]
async fn traffic_in_scope_is_captured_behind_socks() {
    let certificate = Certificate::new("a.localhost");
    let plain = Server::answering(OK).await;
    let secured = Server::secure(&certificate, OK).await;
    let world = socks(&["a.localhost"]).trusting(&certificate).start().await;
    let mut tab = world.browser().await;
    assert_eq!(ask(&mut tab, "a.localhost", plain.port).await, 0);
    let sent = short("a.localhost", plain.port, "/x?y");
    for _ in 0..2 {
        tab.write(&sent).await;
        tab.expect(OK).await;
    }
    assert_eq!(plain.log.text(), sent.repeat(2));
    let records = world.notes.finished(2).await;
    assert_eq!(records[1].text(Part::Received), sent);

    let mut tab = world.browser().await;
    assert_eq!(ask(&mut tab, "a.localhost", secured.port).await, 0);
    let ours = world.authority.certificate_der().clone();
    let mut tab = soon(tab.encrypt("a.localhost", ours, &[b"http/1.1"]))
        .await
        .unwrap()
        .tab;
    tab.write(short("a.localhost", secured.port, "/s")).await;
    tab.expect(OK).await;
    let record = &world.notes.finished(3).await[2];
    assert_eq!(record.opening.path, "/s");
    assert_eq!(record.ending().outcome, Outcome::Complete);
}

#[tokio::test]
async fn browsing_outside_the_scope_is_only_a_fact_behind_socks() {
    let server = Server::answering(OK).await;
    let world = socks(&["a.localhost"]).start().await;
    let mut tab = world.browser().await;
    assert_eq!(ask(&mut tab, "b.localhost", server.port).await, 0);
    tab.write(short("b.localhost", server.port, "/hidden"))
        .await;
    tab.expect(OK).await;
    drop(tab);
    let facts = &world.notes.all_facts(1).await[0];
    assert_eq!(facts.reason, OutsideReason::NotIncluded);
    assert_eq!(facts.host.to_string(), "b.localhost");
    assert!(world.notes.records().is_empty());
}

#[tokio::test]
async fn a_tool_cannot_leave_the_scope_through_socks() {
    let server = Server::answering(OK).await;
    let world = socks(&["a.localhost"])
        .change(|settings| settings.source = Source::Tool(TestKind::Scan))
        .start()
        .await;
    let mut tab = world.browser().await;
    assert_eq!(ask(&mut tab, "b.localhost", server.port).await, 2);
    assert_eq!(tab.rest().await, b"");
    // An address is not covered by a rule for a name, whoever sends it.
    let mut tab = world.browser().await;
    assert_eq!(ask(&mut tab, "127.0.0.2", server.port).await, 2);
    assert_eq!(server.log.connections(), 0);
}

#[tokio::test]
async fn failures_have_the_code_of_socks() {
    let world = socks(&["a.localhost"]).start().await;
    let unused = {
        let server = Server::answering(OK).await;
        server.port
    };
    while connect(([127, 0, 0, 1], unused).into()).await.is_ok() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let mut tab = world.browser().await;
    assert_eq!(ask(&mut tab, "b.localhost", unused).await, 5);
    let own = world.proxy.address().port();
    let mut tab = world.browser().await;
    assert_eq!(ask(&mut tab, "b.localhost", own).await, 2);
    refused_with(&world, Problem::OwnListener).await;
    let _ = world.gate.stop();
    let mut tab = world.browser().await;
    assert_eq!(ask(&mut tab, "a.localhost", 80).await, 1);
    refused_with(&world, Problem::Stopped).await;
}

#[tokio::test]
async fn socks_clients_sign_in_first() {
    let server = Server::answering(OK).await;
    let world = socks(&["a.localhost"])
        .change(|settings| settings.credential = Some(secret(b"n:p")))
        .start()
        .await;
    let mut tab = world.browser().await;
    tab.write([5, 1, 0]).await;
    assert_eq!(tab.rest().await, [5, 0xff]);
    for wrong in [
        &b"\x01\x01n\x01q"[..],
        b"\x01\x02np\x00",
        b"\x01\x00\x03n:p",
    ] {
        let mut tab = world.browser().await;
        tab.write([5, 2, 0, 2]).await;
        assert_eq!(tab.exactly(2).await, [5, 2]);
        tab.write(wrong).await;
        assert_eq!(tab.rest().await, [1, 1], "{wrong:?}");
    }
    assert!(world.notes.problems().iter().all(|p| *p == Problem::SignIn));
    // Everything at once, as some clients do it.
    let mut tab = world.browser().await;
    let request = wanted("a.localhost", server.port);
    let http = short("a.localhost", server.port, "/");
    tab.write(
        [
            &[5, 1, 2],
            &b"\x01\x01n\x01p"[..],
            &request,
            http.as_bytes(),
        ]
        .concat(),
    )
    .await;
    assert_eq!(tab.exactly(4).await, [5, 2, 1, 0]);
    assert_eq!(tab.exactly(10).await[1], 0);
    tab.expect(OK).await;
}

#[tokio::test]
async fn other_programs_get_nothing_from_a_socks_listener() {
    let world = socks(&["a.localhost"]).start().await;
    for bytes in [
        &b"GET / HTTP/1.1\r\nHost: a.localhost\r\n\r\n"[..],
        b"\x04\x01\x00\x50\x7f\x00\x00\x01\x00",
    ] {
        let mut tab = world.browser().await;
        tab.write(bytes).await;
        assert_eq!(tab.rest().await, b"");
    }
    assert_eq!(world.notes.problems(), [Problem::ClientProtocol; 2]);
    // One that says nothing more does not stay.
    let mut tab = world.browser().await;
    tab.write([5, 1]).await;
    assert_eq!(tab.rest().await, b"");
}

#[tokio::test]
async fn a_reverse_listener_speaks_for_its_target() {
    let certificate = Certificate::new("a.localhost");
    let server = Server::secure(&certificate, OK).await;
    let url = format!("https://a.localhost:{}", server.port);
    let world = reverse(&["a.localhost"], &url)
        .trusting(&certificate)
        .start()
        .await;
    let own = world.proxy.address();
    let sent = short("a.localhost", server.port, "/x");
    let mut tab = world.browser().await;
    for _ in 0..2 {
        tab.write(format!("GET /x HTTP/1.1\r\nHost: {own}\r\n\r\n"))
            .await;
        tab.expect(OK).await;
    }
    // Clients that insist on TLS get a certificate for the name that they use.
    let ours = world.authority.certificate_der().clone();
    for name in ["localhost", "127.0.0.1"] {
        let tab = world.browser().await;
        let mut secure = soon(tab.encrypt(name, ours.clone(), &[b"h2", b"http/1.1"]))
            .await
            .unwrap();
        assert_eq!(secure.protocol.as_deref(), Some(&b"http/1.1"[..]));
        let request = format!("GET /x HTTP/1.1\r\nHost: {name}:{}\r\n\r\n", own.port());
        secure.tab.write(request).await;
        secure.tab.expect(OK).await;
    }
    assert_eq!(server.log.text(), sent.repeat(4));
    let records = world.notes.finished(4).await;
    assert!(records.iter().all(|r| r.text(Part::Received) == sent));
}

#[tokio::test]
async fn other_websites_cannot_reach_the_target_of_a_reverse_listener() {
    let server = Server::answering(OK).await;
    let url = format!("http://a.localhost:{}", server.port);
    let world = reverse(&["a.localhost"], &url).start().await;
    let own = world.proxy.address();
    for headers in [
        format!("Host: evil.test:{}", own.port()),
        format!("Host: {own}\r\nOrigin: https://evil.test"),
        format!("Host: {own}\r\nSec-Fetch-Site: cross-site"),
    ] {
        let mut tab = world.browser().await;
        tab.write(format!("GET / HTTP/1.1\r\n{headers}\r\n\r\n"))
            .await;
        let answer = tab.rest_text().await;
        assert!(answer.starts_with("HTTP/1.1 403"), "{answer}");
    }
    assert_eq!(world.notes.problems(), [Problem::ForeignPage; 3]);
    // It is no open proxy either.
    for line in ["GET http://b.localhost/", "CONNECT b.localhost:443"] {
        let mut tab = world.browser().await;
        tab.write(format!("{line} HTTP/1.1\r\nHost: {own}\r\n\r\n"))
            .await;
        let answer = tab.rest_text().await;
        assert!(answer.starts_with("HTTP/1.1 400"), "{answer}");
    }
    assert_eq!(server.log.connections(), 0);
}

#[tokio::test]
async fn a_reverse_listener_stays_in_scope_also_for_a_person() {
    let server = Server::answering(OK).await;
    let url = format!("http://a.localhost:{}", server.port);
    let plan = reverse(&["a.localhost"], &url);
    let world = Plan {
        scope: crate::support::scope(&["a.localhost", "127.0.0.1"], &["a.localhost/admin"]),
        ..plan
    }
    .start()
    .await;
    let own = world.proxy.address();
    for (path, status) in [("/", 200), ("/admin/x", 403)] {
        let mut tab = world.browser().await;
        tab.write(format!("GET {path} HTTP/1.1\r\nHost: {own}\r\n\r\n"))
            .await;
        let answer = tab.head().await;
        assert!(answer.contains(&format!(" {status} ")), "{path}: {answer}");
    }
    world.set_scope(&["b.localhost"], &[]);
    let mut tab = world.browser().await;
    tab.write(format!("GET / HTTP/1.1\r\nHost: {own}\r\n\r\n"))
        .await;
    assert!(tab.head().await.contains(" 403 "));
    assert_eq!(server.log.connections(), 1);
    assert!(world.notes.facts().is_empty());
}

#[tokio::test]
async fn a_reverse_listener_can_need_a_password() {
    let server = Server::answering(OK).await;
    let url = format!("http://a.localhost:{}", server.port);
    let world = reverse(&["a.localhost"], &url)
        .change(|settings| settings.credential = Some(secret(b"n:p")))
        .start()
        .await;
    let own = world.proxy.address();
    let mut tab = world.browser().await;
    tab.write(format!("GET / HTTP/1.1\r\nHost: {own}\r\n\r\n"))
        .await;
    assert!(tab.rest_text().await.starts_with("HTTP/1.1 407"));
    let mut tab = world.browser().await;
    tab.write(format!(
        "GET / HTTP/1.1\r\nHost: {own}\r\nProxy-Authorization: Basic bjpw\r\n\r\n"
    ))
    .await;
    tab.expect(OK).await;
    let sent = short("a.localhost", server.port, "/");
    assert_eq!(server.log.text(), sent, "the password stays here");
}

#[tokio::test]
async fn a_redirected_connection_finds_its_host_by_name() {
    let certificate = Certificate::new("a.localhost");
    let plain = Server::answering(OK).await;
    let secured = Server::secure(&certificate, OK).await;
    let world = transparent(&["a.localhost"], secured.port)
        .trusting(&certificate)
        .start()
        .await;
    let sent = short("a.localhost", plain.port, "/x");
    let mut tab = world.browser().await;
    tab.write(&sent).await;
    tab.expect(OK).await;
    assert_eq!(plain.log.text(), sent);

    let ours = world.authority.certificate_der().clone();
    let tab = world.browser().await;
    let mut tab = soon(tab.encrypt("a.localhost", ours, &[b"http/1.1"]))
        .await
        .unwrap()
        .tab;
    let sent = short("a.localhost", secured.port, "/s");
    tab.write(&sent).await;
    tab.expect(OK).await;
    assert_eq!(secured.log.text(), sent);
    assert_eq!(world.notes.finished(2).await[1].opening.path, "/s");

    // Outside the scope the browser meets the server itself.
    let theirs = certificate.certificate.der().clone();
    world.set_scope(&["b.localhost"], &[]);
    let tab = world.browser().await;
    let mut tab = soon(tab.encrypt("a.localhost", theirs, &[b"http/1.1"]))
        .await
        .unwrap()
        .tab;
    tab.write(&sent).await;
    tab.expect(OK).await;
    drop(tab);
    let facts = &world.notes.all_facts(1).await[0];
    assert_eq!(facts.host.to_string(), "a.localhost");
    assert_eq!(world.notes.records().len(), 2);
}

#[tokio::test]
async fn a_redirected_connection_without_a_name_goes_nowhere() {
    let server = Server::answering(OK).await;
    let world = transparent(&["a.localhost"], server.port).start().await;
    let ours = world.authority.certificate_der().clone();
    let tab = world.browser().await;
    let nameless = tab.encrypt_as("a.localhost", ours, &[], false);
    assert!(soon(nameless).await.is_err());
    let port = server.port;
    for bytes in [
        "GET / HTTP/1.1\r\n\r\n".to_owned(),
        format!("GET / HTTP/1.1\r\nHost: a.localhost:{port}\r\nHost: a.localhost:{port}\r\n\r\n"),
        format!("GET / HTTP/1.1\r\nHost: a.localhost:{port}/@b.localhost\r\n\r\n"),
        "NICK me\r\n".to_owned(),
    ] {
        let mut tab = world.browser().await;
        tab.write(&bytes).await;
        assert_eq!(tab.rest().await, b"", "{bytes:?}");
    }
    assert_eq!(world.notes.problems(), [Problem::ClientProtocol; 5]);
    assert_eq!(server.log.connections(), 0);
}

#[tokio::test]
async fn a_page_that_finds_a_transparent_listener_gets_nothing() {
    let world = transparent(&["a.localhost"], 443).start().await;
    let own = world.proxy.address().port();
    // The first one is in scope, so it gets an answer, which is a refusal.
    for (host, expected) in [("127.0.0.1", "HTTP/1.1 403"), ("evil.test", "")] {
        let mut tab = world.browser().await;
        tab.write(short(host, own, "/")).await;
        let answer = tab.rest_text().await;
        assert_eq!(answer.get(..12).unwrap_or_default(), expected, "{host}");
    }
    refused_with(&world, Problem::OwnListener).await;
}

#[tokio::test]
async fn a_listener_that_could_not_keep_its_promise_does_not_start() {
    let world = World::new(&[], &[]).await;
    let mut password = transparent(&[], 443).settings;
    password.credential = Some(secret(b"n:p"));
    let mut tcp = target("http://a.localhost");
    tcp.scheme = Scheme::Tcp;
    let mut other = Settings::new(Source::Person, ProjectId::new());
    other.mode = Mode::Reverse(tcp);
    for (settings, expected) in [
        (password, io::ErrorKind::Unsupported),
        (other, io::ErrorKind::InvalidInput),
    ] {
        let started = Proxy::start(world.parts(), settings).await;
        let StartError::Listen(error) = started.unwrap_err();
        assert_eq!(error.kind(), expected);
    }
}

#[tokio::test]
async fn a_stop_ends_connections_of_every_mode() {
    let server = Server::run(None, |mut peer| async move { peer.wait_for_close().await }).await;
    let url = format!("http://a.localhost:{}", server.port);
    let request = short("a.localhost", server.port, "/");
    for plan in [
        reverse(&["a.localhost"], &url),
        transparent(&["a.localhost"], 443),
    ] {
        let before = server.log.connections();
        let world = plan.start().await;
        let mut tab = world.browser().await;
        tab.write(&request).await;
        eventually(|| (server.log.connections() > before).then_some(())).await;
        let stopped = tokio::time::timeout(Duration::from_secs(10), world.proxy.stop());
        stopped.await.unwrap();
        assert!(!tab.rest_text().await.contains(" 200 "));
        let record = world.notes.finished(1).await.pop().unwrap();
        assert_ne!(record.ending().outcome, Outcome::Complete);
    }
}
