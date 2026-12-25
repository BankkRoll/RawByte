//! Redirects and alternative services are new decisions.

use std::sync::Arc;

use rawbyte_client::{
    Alternative, AlternativeError, ClientError, FollowEnd, Followed, Memory, Message, NotFollowed,
    Request, Sink, TlsError,
};
use rawbyte_gate::Host;

use crate::support::{Certificate, OK, Server, World, answer_each, get, get2, raw};

async fn follow(world: &World, request: &Request, most: u8) -> Followed {
    let mut sinks = |_| -> Box<dyn Sink> { Box::new(Memory::new(100_000)) };
    world
        .client
        .send_following(request, &world.sender, most, &mut sinks)
        .await
}

async fn redirecting(status: u16, location: &str) -> Server {
    let answer =
        format!("HTTP/1.1 {status} Moved\r\nLocation: {location}\r\nContent-Length: 0\r\n\r\n");
    Server::answering(answer).await
}

fn with_secrets(url: &str) -> Request {
    raw(
        url,
        "GET / HTTP/1.1\r\nHost: a.test\r\nCookie: s3cret\r\nAuthorization: s3cret\r\nX-Api-Key: s3cret\r\nProxy-Authorization: s3cret\r\nReferer: http://a.test/?s3cret\r\nAccept: text/html\r\n\r\n",
    )
}

#[tokio::test]
async fn a_redirect_is_not_followed_unless_asked() {
    let end = Server::answering(OK).await;
    let start = redirecting(302, &end.url("http", "a.test", "/x")).await;
    let world = World::new(&["a.test"], &[]);
    let request = get(&start.url("http", "a.test", "/"));
    let (exchange, _) = world.send(&request).await.unwrap();
    assert_eq!(exchange.response().unwrap().status, Some(302));
    assert_eq!(end.log.connections(), 0);
    let followed = follow(&world, &request, 0).await;
    assert!(matches!(
        followed.end,
        FollowEnd::NotFollowed(NotFollowed::TooMany)
    ));
    assert_eq!(end.log.connections(), 0);
}

#[tokio::test]
async fn another_origin_never_sees_credentials() {
    let world = World::new(&["a.test", "b.test"], &[]);
    let end = Server::answering(OK).await;
    // Another port, another host, and a target without a scheme.
    for location in [
        end.url("http", "a.test", "/x"),
        end.url("http", "b.test", "/x"),
        format!("//b.test:{}/x", end.port),
    ] {
        let start = redirecting(307, &location).await;
        let request = with_secrets(&start.url("http", "a.test", "/"));
        let followed = follow(&world, &request, 5).await;
        assert!(
            matches!(followed.end, FollowEnd::Finished),
            "{:?}",
            followed.end
        );
        assert_eq!(followed.exchanges.len(), 2);
    }
    assert!(end.log.contains("GET /x HTTP/1.1\r\nHost: b.test"));
    assert!(end.log.contains("Accept: text/html"));
    assert!(!end.log.contains("s3cret"));

    // The same origin does get them.
    let server = Server::run(None, |mut peer| async move {
        peer.request().await;
        peer.write("HTTP/1.1 302 Found\r\nLocation: /x\r\nContent-Length: 0\r\n\r\n")
            .await;
        peer.request().await;
        peer.write(OK).await;
        peer.wait_for_close().await;
    })
    .await;
    let mut request = with_secrets(&server.url("http", "a.test", "/"));
    let host = format!("Host: a.test:{}", server.port);
    let Message::Http1(bytes) = &request.message else {
        unreachable!();
    };
    let text = String::from_utf8(bytes.wire_bytes().to_vec()).unwrap();
    request.message = Message::Http1(text.replace("Host: a.test", &host).as_str().into());
    follow(&world, &request, 5).await;
    let expected = text
        .replace("Host: a.test", &host)
        .replace("GET / ", "GET /x ");
    assert!(server.log.contains(expected));
}

#[tokio::test]
async fn a_redirect_from_https_to_http_loses_the_credentials() {
    let certificate = Certificate::new(&["a.test"]);
    let end = Server::answering(OK).await;
    let answer = format!(
        "HTTP/1.1 302 Found\r\nLocation: {}\r\nContent-Length: 0\r\n\r\n",
        end.url("http", "a.test", "/x")
    );
    let start = Server::run(
        Some(certificate.server(b"http/1.1")),
        answer_each(answer.into()),
    )
    .await;
    let mut request = with_secrets(&start.url("https", "a.test", "/"));
    request.options.tls = Some(Arc::new(certificate.trusted()));
    let world = World::new(&["a.test"], &[]);
    let followed = follow(&world, &request, 5).await;
    assert!(
        matches!(followed.end, FollowEnd::Finished),
        "{:?}",
        followed.end
    );
    assert!(end.log.contains("GET /x HTTP/1.1") && !end.log.contains("s3cret"));
    assert_eq!((start.log.connections(), end.log.connections()), (1, 1));

    // A program that allows only HTTPS does not allow this redirect.
    world.set_scope(&[&format!("https://a.test:{}", start.port)], &[]);
    let followed = follow(&world, &request, 5).await;
    assert!(matches!(followed.end, FollowEnd::Failed(_)));
    assert_eq!(end.log.connections(), 1);
}

#[tokio::test]
async fn a_redirect_out_of_scope_contacts_nobody() {
    let excluded = Server::answering(OK).await;
    let world = World::new(&["a.test"], &["a.test/admin"]);
    for location in [
        excluded.url("http", "b.test", "/"),
        excluded.url("http", "127.0.0.2", "/"),
        excluded.url("http", "[::1]", "/"),
        excluded.url("http", "a.test", "/admin"),
        "http://169.254.169.254/latest/meta-data/".to_owned(),
    ] {
        let start = redirecting(302, &location).await;
        let used = world.gate.used_requests();
        let followed = follow(&world, &get(&start.url("http", "a.test", "/")), 5).await;
        let FollowEnd::Failed(failed) = followed.end else {
            panic!("{location} was followed");
        };
        assert!(
            matches!(failed.error, ClientError::NotAllowed { .. }),
            "{failed}"
        );
        assert_eq!(world.gate.used_requests(), used + 1);
    }
    assert_eq!(excluded.log.connections(), 0);
}

#[tokio::test]
async fn unclear_redirects_are_not_followed() {
    let world = World::new(&["a.test"], &[]);
    let end = Server::answering(OK).await;
    let port = end.port;
    for location in [
        format!("/\\a.test:{port}/"),
        format!("http://a.test:{port}\\@b.test/"),
        format!("http://b.test@a.test:{port}/"),
        format!("ftp://a.test:{port}/"),
        format!("/x\r\nLocation: http://a.test:{port}/"),
        "javascript:alert(1)".to_owned(),
    ] {
        let start = redirecting(302, &location).await;
        let followed = follow(&world, &get(&start.url("http", "a.test", "/")), 5).await;
        assert!(
            matches!(followed.end, FollowEnd::NotFollowed(NotFollowed::Location)),
            "{location:?}: {:?}",
            followed.end
        );
    }
    assert_eq!(end.log.connections(), 0);
}

#[tokio::test]
async fn the_budget_counts_every_redirect() {
    let world = World::new(&["a.test"], &[]);
    let server = redirecting(302, "/again").await;
    let request = get(&server.url("http", "a.test", "/"));
    let followed = follow(&world, &request, 4).await;
    assert!(matches!(
        followed.end,
        FollowEnd::NotFollowed(NotFollowed::TooMany)
    ));
    assert_eq!(followed.exchanges.len(), 5);
    let arrived = String::from_utf8(server.log.all().concat()).unwrap();
    assert_eq!(arrived.matches(" HTTP/1.1\r\n").count(), 5);
    assert_eq!(world.gate.used_requests(), 5);
}

#[tokio::test]
async fn a_body_stays_with_its_origin() {
    let world = World::new(&["a.test", "b.test"], &[]);
    let end = Server::answering(OK).await;
    let post = |server: &Server| {
        let host = format!("a.test:{}", server.port);
        let message = format!(
            "POST / HTTP/1.1\r\nHost: {host}\r\nContent-Type: text/plain\r\nContent-Length: 6\r\n\r\ns3cret"
        );
        raw(&server.url("http", "a.test", "/"), message)
    };
    let start = redirecting(307, &end.url("http", "b.test", "/")).await;
    let followed = follow(&world, &post(&start), 5).await;
    assert!(matches!(
        followed.end,
        FollowEnd::NotFollowed(NotFollowed::OtherOrigin)
    ));
    assert_eq!(end.log.connections(), 0);
    let start = redirecting(302, &end.url("http", "b.test", "/")).await;
    follow(&world, &post(&start), 5).await;
    let expected = format!("GET / HTTP/1.1\r\nHost: b.test:{}\r\n\r\n", end.port);
    assert_eq!(end.log.all(), [expected.as_bytes()]);

    // A message with a hidden request cannot be rebuilt.
    let start = redirecting(302, "/x").await;
    let twice = "GET / HTTP/1.1\r\nHost: a.test\r\n\r\n".repeat(2);
    let followed = follow(&world, &raw(&start.url("http", "a.test", "/"), twice), 5).await;
    assert!(matches!(
        followed.end,
        FollowEnd::NotFollowed(NotFollowed::Request)
    ));
}

#[tokio::test]
async fn http2_redirects_follow_the_same_rules() {
    let certificate = Certificate::new(&["a.test", "b.test"]);
    let end = Server::http2(&certificate).await;
    let location = end.url("https", "b.test", "/x");
    let start = Server::run(Some(certificate.server(b"h2")), move |mut peer| {
        let location = location.clone();
        async move {
            let stream = peer.http2_request().await.unwrap();
            // Entry 46 of the static table is `location`.
            let length = u8::try_from(location.len()).unwrap();
            let status = [0x08, 3, b'3', b'0', b'7'];
            let block = [&status[..], &[0x0f, 31, length], location.as_bytes()].concat();
            peer.write(crate::support::frame(4, 0, 0, b"")).await;
            peer.write(crate::support::frame(1, 5, stream, &block))
                .await;
            peer.wait_for_close().await;
        }
    })
    .await;
    let world = World::new(&["a.test", "b.test"], &[]);
    let mut request = get2(&start.url("https", "a.test", "/"));
    request = crate::support::with_field(request, "cookie", "s3cret");
    request.options.tls = Some(Arc::new(certificate.trusted()));
    let followed = follow(&world, &request, 5).await;
    assert!(
        matches!(followed.end, FollowEnd::Finished),
        "{:?}",
        followed.end
    );
    assert!(end.log.contains(format!("b.test:{}", end.port)));
    assert!(end.log.contains("/x") && !end.log.contains("s3cret"));
}

/// HTTP/3 would need a UDP socket, which this crate has no way to open.
#[tokio::test]
async fn an_alternative_service_is_only_recorded() {
    let certificate = Certificate::new(&["a.test"]);
    let other = Server::run(
        Some(certificate.server(b"http/1.1")),
        answer_each(OK.into()),
    )
    .await;
    let answer = format!(
        "HTTP/1.1 200 OK\r\nAlt-Svc: http%2F1.1=\":{port}\", http%2F1.1=\"b.test:{port}\", h3=\":{port}\"\r\nContent-Length: 0\r\n\r\n",
        port = other.port
    );
    let server = Server::run(
        Some(certificate.server(b"http/1.1")),
        answer_each(answer.into()),
    )
    .await;
    let world = World::new(&["a.test"], &[]);
    let mut request = raw(
        &server.url("https", "a.test", "/"),
        "GET / HTTP/1.1\r\nHost: a.test\r\n\r\n",
    );
    request.options.tls = Some(Arc::new(certificate.trusted()));
    let (exchange, _) = world.send(&request).await.unwrap();
    world.send(&request).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert_eq!(other.log.connections(), 0);

    let found = exchange.response().unwrap().alternatives();
    assert_eq!(found.len(), 3);
    assert_eq!(
        request.through(&found[2]).unwrap_err(),
        AlternativeError::NeedsUdp
    );
    let excluded = request.through(&found[1]).unwrap();
    let failed = world.send(&excluded).await.unwrap_err();
    assert!(matches!(failed.error, ClientError::NotAllowed { .. }));
    assert_eq!(other.log.connections(), 0);
    let (exchange, _) = world
        .send(&request.through(&found[0]).unwrap())
        .await
        .unwrap();
    assert_eq!(exchange.target.port, other.port);
    assert_eq!(other.log.connections(), 1);

    // The alternative has to prove that it speaks for the original host.
    let stranger = Certificate::new(&["c.test"]);
    let server = Server::run(Some(stranger.server(b"http/1.1")), answer_each(OK.into())).await;
    let alternative = Alternative {
        protocol: "http%2F1.1".to_owned(),
        host: Some(Host::parse("c.test").unwrap()),
        port: server.port,
    };
    let world = World::new(&["a.test", "c.test"], &[]);
    let mut request = request.through(&alternative).unwrap();
    request.options.tls = Some(Arc::new(stranger.trusted()));
    let failed = world.send(&request).await.unwrap_err();
    assert!(matches!(
        failed.error,
        ClientError::Tls(TlsError::Certificate)
    ));
}

/// Accepting any certificate from an origin says nothing about a server that the origin only names.
#[tokio::test]
async fn an_accepted_certificate_does_not_reach_an_alternative() {
    let stranger = Certificate::new(&["c.test"]);
    let server = Server::run(Some(stranger.server(b"http/1.1")), answer_each(OK.into())).await;
    let origin = Certificate::new(&["a.test"]);
    let mut request = with_secrets("https://a.test/");
    let accepted = Host::parse("a.test").unwrap();
    request.options.tls = Some(Arc::new(origin.trusted().accepting_invalid(&accepted)));
    let alternative = Alternative {
        protocol: "http%2F1.1".to_owned(),
        host: Some(Host::parse("c.test").unwrap()),
        port: server.port,
    };
    let world = World::new(&["a.test", "c.test"], &[]);
    let result = world.send(&request.through(&alternative).unwrap()).await;
    assert!(!server.log.contains("s3cret"));
    let error = result.unwrap_err().error;
    assert!(matches!(error, ClientError::Tls(TlsError::Certificate)));
}
