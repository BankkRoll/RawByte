//! No request leaves the scope, whatever the message looks like.

use rawbyte_client::{
    ClientError, Exchange, Field, Http2Request, Message, Place, ServerName, Sink,
};
use rawbyte_core::actor::Actor;
use rawbyte_gate::{
    GateError, Host, LimitError, Limits, ProxyProtocol, ReducedChecks, RequiredHeader, TestKind,
    Upstream,
};

use crate::support::{
    Certificate, FAST, OK, Server, World, answer_each, get, get2, raw, scope, target, with_field,
};

fn refused_at(result: crate::support::Sent) -> Place {
    let failed = result.expect_err("a request left the scope");
    assert!(failed.exchange.sent.is_nothing());
    assert!(failed.is_unprocessed);
    match failed.error {
        ClientError::NotAllowed { place, .. } => place,
        other => panic!("{other}"),
    }
}

#[tokio::test]
async fn an_excluded_host_header_and_server_name_never_reach_the_server() {
    let certificate = Certificate::new(&["a.test", "b.test", "c.test"]);
    let server = Server::run(
        Some(certificate.server(b"http/1.1")),
        answer_each(OK.into()),
    )
    .await;
    let world = World::new(&["a.test", "b.test", "c.test"], &["b.test"]);
    let url = server.url("https", "a.test", "/");
    let tls = std::sync::Arc::new(certificate.trusted());

    let mut request = raw(&url, "GET / HTTP/1.1\r\nHost: b.test\r\n\r\n");
    request.options.tls = Some(tls.clone());
    assert_eq!(refused_at(world.send(&request).await), Place::Host);
    let mut request = get(&url);
    request.options.tls = Some(tls.clone());
    let name = |name: &str| ServerName::Other(Host::parse(name).unwrap());
    request.options.server_name = name("b.test");
    assert_eq!(refused_at(world.send(&request).await), Place::ServerName);
    assert_eq!(server.log.connections(), 0);
    assert_eq!(world.gate.used_requests(), 0);

    // The same mismatch is fine when every name is in scope.
    request.options.server_name = name("c.test");
    let (exchange, _) = world.send(&request).await.unwrap();
    let hosts: Vec<_> = exchange
        .decision
        .hosts
        .iter()
        .map(|t| t.host.to_string())
        .collect();
    assert_eq!(hosts, ["a.test", "c.test"]);
}

#[tokio::test]
async fn hidden_and_replaced_targets_contact_nobody() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.test"], &["a.test/admin"]);
    let url = server.url("http", "a.test", "/");
    let hidden = "GET / HTTP/1.1\r\nHost: b.test\r\n\r\n";
    for message in [
        "GET / HTTP/1.1\r\nHost: b.test\r\n\r\n".to_owned(),
        "GET http://b.test/ HTTP/1.1\r\nHost: a.test\r\n\r\n".to_owned(),
        "GET / HTTP/1.1\r\nHost: a.test\r\nHost: b.test\r\n\r\n".to_owned(),
        "GET / HTTP/1.1\r\nHost: a.test\r\nX-Forwarded-Host: b.test\r\n\r\n".to_owned(),
        "GET / HTTP/1.1\r\nHost: a.test\r\nX-Original-URL: /admin\r\n\r\n".to_owned(),
        "GET / HTTP/1.1\r\nHost: a.test\r\nX-Rewrite-URL: /x/../admin\r\n\r\n".to_owned(),
        "GET /admin HTTP/1.1\r\nHost: a.test\r\n\r\n".to_owned(),
        "GET /%61dmin HTTP/1.1\r\nHost: a.test\r\n\r\n".to_owned(),
        "GET //admin HTTP/1.1\r\nHost: a.test\r\n\r\n".to_owned(),
        format!("GET / HTTP/1.1\r\nHost: a.test\r\n\r\n{hidden}"),
        format!(
            "GET / HTTP/1.1\r\nHost: a.test\r\nContent-Length: {}\r\n\r\n{hidden}",
            hidden.len()
        ),
        format!(
            "POST / HTTP/1.1\r\nHost: a.test\r\nContent-Length: 3\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n{hidden}"
        ),
        "CONNECT b.test:443 HTTP/1.1\r\n\r\n".to_owned(),
    ] {
        refused_at(world.send(&raw(&url, message)).await);
    }
    assert_eq!(server.log.connections(), 0);
    assert_eq!(world.gate.used_requests(), 0);
}

#[tokio::test]
async fn an_excluded_address_is_refused_whatever_name_leads_to_it() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.test"], &["127.0.0.1/admin"]);
    let url = server.url("http", "a.test", "/admin");
    let failed = world.send(&get(&url)).await.unwrap_err();
    assert!(matches!(failed.error, ClientError::NotAllowed { .. }));
    assert!(server.log.all().iter().all(Vec::is_empty));
}

#[tokio::test]
async fn http2_never_carries_an_excluded_name() {
    // One certificate for both names, so a browser would share the connection.
    let certificate = Certificate::new(&["a.test", "b.test"]);
    let server = Server::http2(&certificate).await;
    let world = World::new(&["a.test"], &[]);
    let tls = std::sync::Arc::new(certificate.trusted());
    let mut good = get2(&server.url("https", "a.test", "/"));
    good.options.tls = Some(tls);
    world.send(&good).await.unwrap();

    let other = format!("b.test:{}", server.port);
    for bad in [
        with_field(good.clone(), ":authority", &other),
        with_field(good.clone(), "host", &other),
        with_field(good.clone(), "x-forwarded-host", &other),
        with_field(good.clone(), ":path", "http://b.test/"),
        with_field(good.clone(), "x", &format!("y\r\nHost: {other}")),
        with_field(
            good.clone(),
            ":path",
            &format!("/ HTTP/1.1\r\nHost: {other}\r\n\r\n"),
        ),
        with_field(
            good.clone(),
            ":method",
            &format!("GET http://{other}/ HTTP/1.1\r\nX: "),
        ),
    ] {
        let failed = world.send(&bad).await.unwrap_err();
        assert!(failed.exchange.sent.is_nothing());
        let is_refusal = matches!(
            failed.error,
            ClientError::NotAllowed { .. } | ClientError::Unclear(_)
        );
        assert!(is_refusal, "{failed}");
    }
    // Every field is sent without compression, so the name would be visible.
    assert!(server.log.contains("a.test"));
    assert!(!server.log.contains("b.test"));
}

#[tokio::test]
async fn a_narrower_scope_stops_an_open_stream() {
    let certificate = Certificate::new(&["a.test", "b.test"]);
    let server = Server::run(Some(certificate.server(b"h2")), |mut peer| async move {
        // Never answers and gives no new window, so the body cannot finish.
        peer.wait_for_close().await;
    })
    .await;
    let world = World::new(&["a.test", "b.test"], &[]);
    let mut request = get2(&server.url("https", "a.test", "/"));
    let authority = format!("b.test:{}", server.port);
    request = with_field(request, ":authority", &authority);
    let Message::Http2(message) = &mut request.message else {
        unreachable!();
    };
    message.body = vec![b'x'; 200_000].into();
    request.options.tls = Some(certificate.trusted().into());

    let (result, before) = tokio::join!(world.send(&request), async {
        server.log.wait_for(65_535).await;
        let before = server.log.all()[0].len();
        // The gate closes a connection whose requests may be out of scope.
        world.set_scope(&["a.test"], &["b.test"]);
        before
    });
    let failed = result.unwrap_err();
    assert!(
        matches!(
            failed.error,
            ClientError::NotAllowed {
                place: Place::Host,
                ..
            }
        ),
        "{failed}"
    );
    assert!(!failed.exchange.sent.is_all() && !failed.exchange.sent.is_nothing());
    assert_eq!(
        server.log.all()[0].len(),
        before,
        "bytes arrived after the change"
    );
}

/// The server gives new room only after the scope changed, so the next part is ready to leave.
#[tokio::test]
async fn a_narrower_scope_is_noticed_before_the_next_part() {
    let certificate = Certificate::new(&["a.test"]);
    let narrowed = std::sync::Arc::new(tokio::sync::Notify::new());
    let quiet = std::sync::Arc::new(tokio::sync::Notify::new());
    let (ready, is_quiet) = (narrowed.clone(), quiet.clone());
    let server = Server::run(Some(certificate.server(b"h2")), move |mut peer| {
        let (ready, is_quiet) = (ready.clone(), is_quiet.clone());
        async move {
            // The window is full once nothing more arrives.
            let pause = std::time::Duration::from_millis(200);
            while tokio::time::timeout(pause, peer.read()).await.is_ok() {}
            is_quiet.notify_one();
            ready.notified().await;
            for stream in [0, 1] {
                peer.write(crate::support::frame(
                    8,
                    0,
                    stream,
                    &100_000_u32.to_be_bytes(),
                ))
                .await;
            }
            peer.wait_for_close().await;
        }
    })
    .await;
    let world = World::new(&["a.test", "b.test"], &[]);
    let mut request = get2(&server.url("https", "a.test", "/"));
    request = with_field(request, "x-forwarded-host", "b.test");
    let Message::Http2(message) = &mut request.message else {
        unreachable!();
    };
    message.body = vec![b'x'; 100_000].into();
    request.options.tls = Some(certificate.trusted().into());
    let (result, before) = tokio::join!(world.send(&request), async {
        quiet.notified().await;
        let before = server.log.all()[0].len();
        assert!(before > 65_535);
        world.set_scope(&["a.test"], &[]);
        narrowed.notify_one();
        before
    });
    let failed = result.unwrap_err();
    assert!(
        matches!(
            failed.error,
            ClientError::NotAllowed {
                place: Place::ReplacingHeader,
                ..
            }
        ) || matches!(failed.error, ClientError::Gate(_)),
        "{failed}"
    );
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert_eq!(server.log.all()[0].len(), before);
}

#[tokio::test]
async fn an_open_connection_is_checked_again_for_each_request() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.test", "b.test"], &[]);
    let url = server.url("http", "a.test", "/");
    let request = raw(&url, "GET / HTTP/1.1\r\nHost: b.test\r\n\r\n");
    world.send(&request).await.unwrap();
    world.set_scope(&["a.test"], &[]);
    assert_eq!(refused_at(world.send(&request).await), Place::Host);
    world.set_scope(&["b.test"], &[]);
    assert_eq!(refused_at(world.send(&request).await), Place::Connection);
    assert_eq!(server.log.connections(), 1);
    assert_eq!(
        server.log.all()[0],
        b"GET / HTTP/1.1\r\nHost: b.test\r\n\r\n"
    );
}

#[tokio::test]
async fn hidden_requests_in_scope_are_sent_and_each_one_counts() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.test", "b.test"], &[]);
    let url = server.url("http", "a.test", "/");
    let message = "POST / HTTP/1.1\r\nHost: a.test\r\nContent-Length: 5\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\nGET /x HTTP/1.1\r\nHost: b.test\r\n\r\n";
    let mut request = raw(&url, message);
    request.options.timeouts.quiet = std::time::Duration::from_millis(100);
    let (exchange, _) = world.send(&request).await.unwrap();
    assert_eq!(world.gate.used_requests(), 2);
    let announced = &exchange.decision.announced;
    assert_eq!(announced.len(), 2);
    assert_eq!(
        (
            announced[1].host.to_string().as_str(),
            announced[1].path.as_str()
        ),
        ("b.test", "/x")
    );
    assert_eq!(server.log.all(), [message.as_bytes()]);
    assert_eq!(world.gate.open_connections(), 0, "the connection was kept");
}

#[tokio::test]
async fn limits_of_the_gate_apply_to_every_request() {
    let server = Server::answering(OK).await;
    let limits = Limits {
        budget: Some(3),
        ..FAST
    };
    let world = World::with(scope(&["a.test", "127.0.0.1"], &[]), limits);
    let request = get(&server.url("http", "a.test", "/"));
    for _ in 0..3 {
        world.send(&request).await.unwrap();
    }
    let failed = world.send(&request).await.unwrap_err();
    assert!(matches!(
        failed.error,
        ClientError::Gate(GateError::Limit(LimitError::Budget))
    ));
    assert!(failed.exchange.sent.is_nothing());
    let received = server.log.all().concat();
    let count = String::from_utf8(received)
        .unwrap()
        .matches("GET / ")
        .count();
    assert_eq!(count, 3);
}

#[tokio::test]
async fn a_rate_limit_makes_requests_wait_or_fail() {
    let server = Server::answering(OK).await;
    let limits = Limits {
        per_second: 5,
        ..FAST
    };
    let world = World::with(scope(&["a.test", "127.0.0.1"], &[]), limits);
    let mut request = get(&server.url("http", "a.test", "/"));
    let start = std::time::Instant::now();
    for _ in 0..8 {
        world.send(&request).await.unwrap();
    }
    assert!(start.elapsed() > std::time::Duration::from_millis(500));
    request.options.timeouts.turn = std::time::Duration::ZERO;
    let mut results = Vec::new();
    for _ in 0..8 {
        results.push(world.send(&request).await);
    }
    let limited = results.into_iter().find_map(Result::err).unwrap();
    assert!(matches!(
        limited.error,
        ClientError::Gate(GateError::Limit(LimitError::Rate(_)))
    ));
}

#[tokio::test]
async fn required_headers_are_added_and_reported() {
    let certificate = Certificate::new(&["a.test"]);
    let http1 = Server::answering(OK).await;
    let http2 = Server::http2(&certificate).await;
    let required = RequiredHeader::new("X-Program", "alex").unwrap();
    let rules = scope(&["a.test", "127.0.0.1"], &[]).with_headers([required]);
    let world = World::with(rules, FAST);
    let (exchange, _) = world
        .send(&get(&http1.url("http", "a.test", "/")))
        .await
        .unwrap();
    assert_eq!(exchange.decision.added_headers, [b"X-Program"]);
    let Some(Message::Http1(sent)) = exchange.message else {
        panic!("no message");
    };
    assert_eq!(http1.log.all(), [sent.wire_bytes()]);
    assert!(http1.log.contains("GET / HTTP/1.1\r\nX-Program: alex\r\n"));

    let mut request = get2(&http2.url("https", "a.test", "/"));
    request.options.tls = Some(certificate.trusted().into());
    world.send(&request).await.unwrap();
    assert!(http2.log.contains("\x09x-program\x04alex"));

    // The client cannot add it to a hidden request, and nothing leaves without it.
    let message = "GET / HTTP/1.1\r\nHost: a.test\r\n\r\nGET /x HTTP/1.1\r\nHost: a.test\r\n\r\n";
    let before = http1.log.all();
    let failed = world
        .send(&raw(&http1.url("http", "a.test", "/"), message))
        .await
        .unwrap_err();
    assert!(matches!(failed.error, ClientError::RequiredHeader));
    assert_eq!(http1.log.all().concat(), before.concat());
}

#[tokio::test]
async fn a_banned_kind_of_test_is_refused() {
    let server = Server::answering(OK).await;
    let rules = scope(&["a.test", "127.0.0.1"], &[]).with_banned([TestKind::Fuzz]);
    let world = World::with(rules, FAST);
    let request = get(&server.url("http", "a.test", "/"));
    world.send(&request).await.unwrap();
    let mut fuzzer = world.sender.clone();
    fuzzer.kind = TestKind::Fuzz;
    refused_at(world.send_as(&request, &fuzzer).await);
    assert_eq!(server.log.connections(), 1);
}

#[tokio::test]
async fn a_protected_port_is_never_reached() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.test"], &[]);
    let request = get(&server.url("http", "a.test", "/"));
    world.send(&request).await.unwrap();
    world.control.protect_port(server.port);
    let failed = world.send(&request).await.unwrap_err();
    assert!(failed.exchange.sent.is_nothing(), "{failed}");
    assert_eq!(server.log.connections(), 1);
}

#[tokio::test]
async fn settings_that_do_not_fit_are_refused() {
    let world = World::new(&["a.test"], &[]);
    let bytes = "GET / HTTP/1.1\r\n\r\n";
    let mut with_name = raw("http://a.test/", bytes);
    with_name.options.server_name = ServerName::Omit;
    let mut address_name = raw("https://a.test/", bytes);
    address_name.options.tls = Some(Certificate::new(&["a.test"]).trusted().into());
    address_name.options.server_name = ServerName::Other(Host::parse("127.0.0.1").unwrap());
    let mut tcp = raw("http://a.test/", bytes);
    tcp.target = target("tcp://a.test:80/");
    for request in [with_name, address_name, tcp, raw("https://a.test/", bytes)] {
        let failed = world.send(&request).await.unwrap_err();
        assert!(matches!(failed.error, ClientError::Settings(_)), "{failed}");
    }
    let mut large = raw("http://a.test/", vec![b'x'; 100]);
    large.options.most_request_bytes = 99;
    let failed = world.send(&large).await.unwrap_err();
    assert!(matches!(failed.error, ClientError::TooLarge));
    assert_eq!(failed.exchange.sent.total, 100);
}

#[tokio::test]
async fn no_text_shows_secrets() {
    let server = Server::answering(
        "HTTP/1.1 200 OK\r\nSet-Cookie: s3cret\r\nContent-Length: 6\r\n\r\ns3crets3cret",
    )
    .await;
    let world = World::new(&["a.test"], &[]);
    let message = "POST /?token=s3cret HTTP/1.1\r\nHost: a.test\r\nCookie: s3cret\r\nContent-Length: 6\r\n\r\ns3cret";
    let url = server.url("http", "a.test", "/");
    let request = raw(&url, message);
    let (exchange, memory) = world.send(&request).await.unwrap();
    let http2 = Message::Http2(Http2Request {
        fields: vec![Field::new("cookie", "s3cret")],
        body: "s3cret".into(),
        trailers: vec![Field::new("x", "s3cret")],
    });
    let mut texts = vec![format!(
        "{request:?} {exchange:?} {memory:?} {http2:?} {world:?}",
        world = world.client
    )];
    world
        .control
        .set_scope(&Actor::User, scope(&["c.test"], &[]))
        .unwrap();
    for message in [
        message.to_owned(),
        message.replace("a.test", "s3cret@b.test"),
        message.replace("a.test", "a.test:s3cret"),
        message.replace("/?token", "http://user:s3cret@a.test/?token"),
    ] {
        let failed = world.send(&raw(&url, message)).await.unwrap_err();
        let command = failed.error.to_command_error(&failed.exchange.sent);
        texts.push(format!("{failed} {failed:?} {command} {command:?}"));
    }
    for text in texts {
        assert!(
            !text.contains("s3cret") && !text.contains("115, 51"),
            "{text}"
        );
    }
}

/// A proxy that looks up names itself hides the address, so nobody can say what a second name
/// would reach through it.
#[tokio::test]
async fn a_proxy_with_reduced_checks_carries_no_second_name() {
    let server = Server::answering(OK).await;
    let proxy = Server::run(None, |mut peer| async move {
        peer.request().await;
        peer.write("HTTP/1.1 200 OK\r\n\r\n").await;
        peer.request().await;
        peer.write(OK).await;
        peer.wait_for_close().await;
    })
    .await;
    let world = World::new(&["a.test", "b.test"], &[]);
    let accepted = ReducedChecks::accept(&Actor::User).unwrap();
    let host = Host::parse("127.0.0.1").unwrap();
    let upstream =
        Upstream::new(ProxyProtocol::Http, host, proxy.port).with_reduced_checks(accepted);
    let control = &world.control;
    control.set_upstream(&Actor::User, Some(upstream)).unwrap();
    let url = server.url("http", "a.test", "/");
    let (exchange, _) = world.send(&get(&url)).await.unwrap();
    assert!(exchange.decision.has_reduced_checks);
    assert_eq!(exchange.connection.unwrap().address, None);
    assert!(
        proxy
            .log
            .contains(format!("CONNECT a.test:{}", server.port))
    );

    for header in ["Host: b.test", "X-Forwarded-Host: b.test"] {
        let other = raw(&url, format!("GET /other HTTP/1.1\r\n{header}\r\n\r\n"));
        let failed = world.send(&other).await.unwrap_err();
        let error = &failed.error;
        assert!(
            matches!(error, ClientError::Gate(GateError::WrongConnection)),
            "{error}"
        );
        assert!(failed.exchange.sent.is_nothing());
    }
    assert!(!proxy.log.contains("/other"));
}

#[tokio::test]
async fn a_preview_says_what_a_send_would_do_and_contacts_nobody() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.test", "c.test"], &["a.test/admin"]);
    let program = RequiredHeader::new("X-Bug-Bounty", "alex").unwrap();
    let allowed = scope(&["a.test", "c.test", "127.0.0.1"], &["a.test/admin"]);
    world
        .control
        .set_scope(&Actor::User, allowed.with_headers([program]))
        .unwrap();
    let url = server.url("http", "a.test", "/");
    let hidden = "GET / HTTP/1.1\r\nHost: b.test\r\n\r\n";
    let messages = [
        (
            "GET /admin HTTP/1.1\r\nHost: a.test\r\n\r\n".to_owned(),
            Some("a.test"),
            1,
        ),
        (
            format!("GET / HTTP/1.1\r\nHost: a.test\r\n\r\n{hidden}"),
            Some("b.test"),
            2,
        ),
        ("GET / HTTP/1.1\r\nHost: c.test\r\n\r\n".to_owned(), None, 1),
    ];
    for (message, refused, requests) in messages {
        let request = raw(&url, message.as_str());
        let preview = world.client.preview(&request, &world.sender).await.unwrap();
        assert_eq!(preview.requests, requests, "{message}");
        assert_eq!(preview.added_headers, [b"X-Bug-Bounty"], "{message}");
        let bad = preview.hosts.iter().find(|host| host.refusal.is_some());
        let bad = bad.map(|host| host.target.host.to_string());
        assert_eq!(bad.as_deref(), refused, "{message}");
        assert_eq!(server.log.connections(), 0);
        assert_eq!(world.send(&request).await.is_err(), refused.is_some());
    }
    assert_eq!(server.log.connections(), 1);
    let _ = world.gate.stop();
    let request = raw(&url, "GET / HTTP/1.1\r\nHost: a.test\r\n\r\n");
    let preview = world.client.preview(&request, &world.sender).await;
    let hosts = preview.unwrap().hosts;
    assert!(hosts.iter().all(|host| host.refusal.is_some()));
}

/// Someone who has to keep a record first.
struct Keeper {
    message: Option<Message>,
    is_full: bool,
}

impl Sink for Keeper {
    fn sending(&mut self, exchange: &Exchange) -> std::io::Result<()> {
        assert!(exchange.sent.is_nothing());
        self.message.clone_from(&exchange.message);
        if self.is_full {
            return Err(std::io::ErrorKind::StorageFull.into());
        }
        Ok(())
    }

    fn raw(&mut self, _: &[u8]) -> std::io::Result<()> {
        Ok(())
    }

    fn body(&mut self, _: usize, _: &[u8]) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn what_cannot_be_recorded_is_not_sent() {
    let server = Server::answering(OK).await;
    let world = World::new(&["a.test"], &[]);
    let request = get(&server.url("http", "a.test", "/"));
    for is_full in [true, false] {
        let mut keeper = Keeper {
            message: None,
            is_full,
        };
        let result = world
            .client
            .send(&request, &world.sender, &mut keeper)
            .await;
        assert!(keeper.message.is_some());
        if is_full {
            let failed = result.unwrap_err();
            assert!(matches!(failed.error, ClientError::Sink(_)));
            assert!(failed.exchange.sent.is_nothing());
            assert!(!server.log.contains("GET"));
        } else {
            assert_eq!(result.unwrap().message, keeper.message);
            assert!(server.log.contains("GET"));
        }
    }
}
