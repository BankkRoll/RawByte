//! TLS for a caller that writes on the connection itself.

use std::{sync::Arc, time::Duration};

use rawbyte_client::{
    CertificateProblem, ClientError, HandshakeFailed, HandshakeProblem, Secured, Step, TlsError,
    TlsSettings,
};
use rawbyte_gate::{Host, TestKind};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_util::sync::CancellationToken;

use crate::support::{Certificate, OK, Peer, Server, World, answer_each, target};

const LONG: Duration = Duration::from_secs(20);

async fn shake(
    world: &World,
    server: &Server,
    host: &str,
    settings: &TlsSettings,
    protocols: &[&[u8]],
) -> Result<Secured, Box<HandshakeFailed>> {
    let target = target(&server.url("https", host, "/"));
    let stream = world.gate.connect(&target, TestKind::Manual).await.unwrap();
    let cancel = CancellationToken::new();
    settings
        .handshake(stream, true, protocols, LONG, &cancel)
        .await
}

#[tokio::test]
async fn the_agreed_version_is_known_and_the_stream_works() {
    let certificate = Certificate::new(&["a.test"]);
    let mut both = (*certificate.server(b"h2")).clone();
    both.alpn_protocols.push(b"http/1.1".to_vec());
    let server = Server::run(Some(Arc::new(both)), answer_each(OK.into())).await;
    let world = World::new(&["a.test"], &[]);
    let settings = certificate.trusted();
    let offers: [&[u8]; 2] = [b"h2", b"http/1.1"];
    let modern = shake(&world, &server, "a.test", &settings, &offers)
        .await
        .unwrap();
    assert_eq!(modern.tls.protocol.as_deref(), Some(&b"h2"[..]));
    assert_eq!(modern.tls.version.as_deref(), Some("TLSv1_3"));
    assert!(modern.tls.sent_name);
    assert!(modern.certificate.unwrap().problems.is_empty());

    let mut secured = shake(&world, &server, "a.test", &settings, &[])
        .await
        .unwrap();
    assert_eq!(secured.tls.protocol, None, "a choice was made up");
    let target = target(&server.url("https", "a.test", "/"));
    let mut headers = Vec::new();
    let _permit = secured.requests.begin(&target, "/", &mut headers).unwrap();
    let request = b"GET / HTTP/1.1\r\nHost: a.test\r\n\r\n";
    secured.stream.write_all(request).await.unwrap();
    let mut answer = vec![0; OK.len()];
    secured.stream.read_exact(&mut answer).await.unwrap();
    assert_eq!(answer, OK.as_bytes());

    // The server offered to resume this session. That would skip its certificate.
    let next = shake(&world, &server, "a.test", &settings, &[])
        .await
        .unwrap();
    let kind = next.stream.get_ref().1.handshake_kind();
    assert_ne!(kind, Some(rustls::HandshakeKind::Resumed));
    assert!(next.certificate.is_some());

    // The gate still holds the connection.
    world.set_scope(&["b.test"], &[]);
    secured.stream.read_u8().await.unwrap_err();
}

/// The name comes from the gate, so a certificate or an exception for another host is worth
/// nothing.
#[tokio::test]
async fn a_certificate_counts_only_for_the_approved_host() {
    let certificate = Certificate::new(&["b.test"]);
    let server = Server::run(Some(certificate.server(b"h2")), answer_each(OK.into())).await;
    let world = World::new(&["a.test"], &[]);
    let accepting = |host: &str| {
        let host = Host::parse(host).unwrap();
        certificate.trusted().accepting_invalid(&host)
    };
    for settings in [certificate.trusted(), accepting("b.test")] {
        let failed = shake(&world, &server, "a.test", &settings, &[b"h2"])
            .await
            .unwrap_err();
        let is_refused = matches!(failed.error, ClientError::Tls(TlsError::Certificate));
        assert!(is_refused, "{failed}");
        let report = failed.certificate.unwrap();
        assert_eq!(report.problems, [CertificateProblem::WrongName]);
        assert!(!report.accepted_by_choice);
    }
    let secured = shake(&world, &server, "a.test", &accepting("a.test"), &[b"h2"])
        .await
        .unwrap();
    assert!(secured.certificate.unwrap().accepted_by_choice);
}

#[tokio::test]
async fn stop_cancel_and_the_time_limit_end_a_handshake() {
    let server = Server::run(
        None,
        |mut peer: Peer| async move { peer.wait_for_close().await },
    )
    .await;
    let settings = Certificate::new(&["a.test"]).trusted();
    let target = target(&server.url("https", "a.test", "/"));
    let world = World::new(&["a.test"], &[]);
    let connect = || async { world.gate.connect(&target, TestKind::Manual).await.unwrap() };
    let cancel = CancellationToken::new();

    let short = Duration::from_millis(100);
    let shaking = settings.handshake(connect().await, true, &[], short, &cancel);
    let ended = tokio::time::timeout(LONG, shaking).await;
    let error = ended.expect("too late").unwrap_err().error;
    assert!(matches!(error, ClientError::TimedOut(Step::Handshake)));
    assert_eq!(world.gate.open_connections(), 0);

    let shaking = settings.handshake(connect().await, true, &[], LONG, &cancel);
    let (result, ()) = tokio::join!(shaking, async {
        tokio::time::sleep(short).await;
        cancel.cancel();
    });
    assert!(matches!(result.unwrap_err().error, ClientError::Cancelled));
    assert_eq!(world.gate.open_connections(), 0);

    let cancel = CancellationToken::new();
    let shaking = settings.handshake(connect().await, true, &[], LONG, &cancel);
    let (result, ()) = tokio::join!(shaking, async {
        tokio::time::sleep(short).await;
        drop(world.gate.stop());
    });
    let closed = TlsError::Handshake(HandshakeProblem::Closed);
    let error = result.unwrap_err().error;
    assert!(matches!(error, ClientError::Tls(error) if error == closed));
}
