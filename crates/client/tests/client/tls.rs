//! Certificates are checked completely, and an accepted problem stays visible.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use rawbyte_client::{
    CertificateProblem, ClientAuthentication, ClientCertificate, ClientError, Exchange, Failed,
    FollowEnd, HandshakeProblem, HostTls, Memory, Relaxation, ServerName, Sink, TlsError,
    TlsSettings, TlsVersion, Trust,
};
use rawbyte_gate::Host;
use rawbyte_secrets::{AccessLog, AccessReason, Label, Secret};
use rcgen::date_time_ymd;
use rustls::{
    RootCertStore, ServerConfig,
    crypto::aws_lc_rs,
    server::{ClientHello, ResolvesServerCert, WebPkiClientVerifier},
    sign::CertifiedKey,
};

use crate::support::{Certificate, OK, Server, World, answer_each, get, get2};

async fn serve(certificate: &Certificate) -> Server {
    Server::run(
        Some(certificate.server(b"http/1.1")),
        answer_each(OK.into()),
    )
    .await
}

async fn send(server: &Server, settings: TlsSettings) -> Result<Exchange, Box<Failed>> {
    let world = World::new(&["a.test"], &[]);
    let mut request = get(&server.url("https", "a.test", "/"));
    request.options.tls = Some(Arc::new(settings));
    world.send(&request).await.map(|(exchange, _)| exchange)
}

#[tokio::test]
async fn every_problem_of_a_certificate_is_found_and_refused() {
    use CertificateProblem as Problem;
    let other = Certificate::new(&["other.test"]);
    let old = |params: &mut rcgen::CertificateParams| {
        params.not_before = date_time_ymd(2020, 1, 1);
        params.not_after = date_time_ymd(2021, 1, 1);
    };
    let future = |params: &mut rcgen::CertificateParams| {
        params.not_before = date_time_ymd(2100, 1, 1);
        params.not_after = date_time_ymd(2101, 1, 1);
    };
    let old_and_wrong = Certificate::with(&["b.test"], old);
    let cases = [
        (
            Certificate::with(&["a.test"], old),
            true,
            vec![Problem::Expired],
        ),
        (
            Certificate::with(&["a.test"], future),
            true,
            vec![Problem::NotYetValid],
        ),
        (
            Certificate::new(&["b.test"]),
            true,
            vec![Problem::WrongName],
        ),
        (
            Certificate::new(&["a.test"]),
            false,
            vec![Problem::UnknownIssuer],
        ),
        (
            old_and_wrong,
            false,
            vec![Problem::Expired, Problem::UnknownIssuer, Problem::WrongName],
        ),
    ];
    for (certificate, is_trusted, expected) in cases {
        let server = serve(&certificate).await;
        let trust = if is_trusted {
            certificate.trust()
        } else {
            other.trust()
        };
        let failed = send(&server, TlsSettings::new(trust.clone()))
            .await
            .unwrap_err();
        assert!(
            matches!(failed.error, ClientError::Tls(TlsError::Certificate)),
            "{failed}"
        );
        assert!(failed.exchange.sent.is_nothing());
        let report = failed.exchange.connection.unwrap().certificate.unwrap();
        assert_eq!(report.problems, expected);
        assert_eq!(report.chain, [certificate.certificate.der().to_vec()]);
        assert!(!report.accepted_by_choice);
        assert!(!server.log.contains("GET"));

        // Accepting it for another host changes nothing.
        let wrong = Host::parse("b.test").unwrap();
        let settings = TlsSettings::new(trust.clone()).accepting_invalid(&wrong);
        send(&server, settings).await.unwrap_err();
        let host = Host::parse("a.test").unwrap();
        let settings = TlsSettings::new(trust).accepting_invalid(&host);
        let exchange = send(&server, settings).await.unwrap();
        let report = exchange.connection.unwrap().certificate.unwrap();
        assert_eq!(report.problems, expected);
        assert!(report.accepted_by_choice, "the choice is not visible");
    }
}

#[tokio::test]
async fn a_good_connection_reports_its_details() {
    let certificate = Certificate::new(&["a.test"]);
    let server = serve(&certificate).await;
    let exchange = send(&server, certificate.trusted()).await.unwrap();
    let connection = exchange.connection.unwrap();
    let report = connection.certificate.unwrap();
    assert!(report.problems.is_empty() && !report.accepted_by_choice);
    let facts = report.facts().unwrap();
    assert_eq!(facts.subject.as_deref(), Some("CN=a.test"));
    assert_eq!(facts.issuer, facts.subject);
    assert!(facts.not_after.is_some());
    let tls = connection.tls.unwrap();
    assert_eq!(tls.version.as_deref(), Some("TLSv1_3"));
    assert!(tls.cipher.unwrap().starts_with("TLS13_"));
    assert_eq!(tls.key_exchange.as_deref(), Some("X25519MLKEM768"));
    assert_eq!(tls.protocol.as_deref(), Some(&b"http/1.1"[..]));
    assert!(tls.sent_name);
    let timings = exchange.timings;
    assert!(timings.connected < timings.secured && timings.secured <= timings.first_sent);
    assert!(timings.first_sent <= timings.last_sent && timings.last_sent < timings.finished);

    let old = certificate.trusted().with_versions([TlsVersion::Tls12]);
    let exchange = send(&server, old).await.unwrap();
    let version = exchange.connection.unwrap().tls.unwrap().version;
    assert_eq!(version.as_deref(), Some("TLSv1_2"));
}

#[tokio::test]
async fn the_server_name_can_be_left_out() {
    let certificate = Certificate::new(&["a.test"]);
    let server = serve(&certificate).await;
    let world = World::new(&["a.test"], &[]);
    let mut request = get(&server.url("https", "a.test", "/"));
    request.options.tls = Some(Arc::new(certificate.trusted()));
    request.options.server_name = ServerName::Omit;
    let (exchange, _) = world.send(&request).await.unwrap();
    assert!(!exchange.connection.unwrap().tls.unwrap().sent_name);
}

#[tokio::test]
async fn the_http_version_must_be_agreed() {
    let certificate = Certificate::new(&["a.test"]);
    let tls = Arc::new(certificate.trusted());
    let http1 = serve(&certificate).await;
    let mut request = get2(&http1.url("https", "a.test", "/"));
    request.options.tls = Some(Arc::clone(&tls));
    let world = World::new(&["a.test"], &[]);
    let failed = world.send(&request).await.unwrap_err();
    assert!(matches!(failed.error, ClientError::Tls(_)), "{failed}");
    assert!(failed.exchange.sent.is_nothing());

    // A server without any preference speaks HTTP/1.1, and never gets HTTP/2.
    let mut silent = (*certificate.server(b"")).clone();
    silent.alpn_protocols.clear();
    let server = Server::run(Some(Arc::new(silent)), answer_each(OK.into())).await;
    let mut request = get2(&server.url("https", "a.test", "/"));
    request.options.tls = Some(Arc::clone(&tls));
    let failed = world.send(&request).await.unwrap_err();
    assert!(matches!(failed.error, ClientError::Tls(TlsError::Protocol)));
    let mut request = get(&server.url("https", "a.test", "/"));
    request.options.tls = Some(tls);
    world.send(&request).await.unwrap();
}

#[tokio::test]
async fn a_server_without_tls_or_without_common_versions_is_named() {
    let world = World::new(&["a.test"], &[]);
    let certificate = Certificate::new(&["a.test"]);
    let plain = Server::run(None, |mut peer| async move {
        peer.read().await;
        peer.write("HTTP/1.1 400 Bad Request\r\n\r\n").await;
    })
    .await;
    let mut request = get(&plain.url("https", "a.test", "/"));
    request.options.tls = Some(Arc::new(certificate.trusted()));
    let failed = world.send(&request).await.unwrap_err();
    let not_tls = TlsError::Handshake(HandshakeProblem::NotTls);
    assert!(
        matches!(&failed.error, ClientError::Tls(e) if *e == not_tls),
        "{failed}"
    );

    let provider = Arc::new(aws_lc_rs::default_provider());
    let new_only = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![certificate.certificate.der().clone()],
            certificate.private_key(),
        )
        .unwrap();
    let server = Server::run(Some(Arc::new(new_only)), answer_each(OK.into())).await;
    let settings = certificate.trusted().with_versions([TlsVersion::Tls12]);
    let failed = send(&server, settings).await.unwrap_err();
    let nothing = TlsError::Handshake(HandshakeProblem::NothingInCommon);
    assert!(
        matches!(&failed.error, ClientError::Tls(e) if *e == nothing),
        "{failed}"
    );
}

#[derive(Debug)]
struct Always(Arc<CertifiedKey>);

impl ResolvesServerCert for Always {
    fn resolve(&self, _: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        Some(Arc::clone(&self.0))
    }
}

/// Anyone can copy a certificate. Without its key it proves nothing, whatever the caller accepts.
#[tokio::test]
async fn a_copied_certificate_is_never_accepted() {
    let certificate = Certificate::new(&["a.test"]);
    let other = Certificate::new(&["a.test"]);
    let key = aws_lc_rs::sign::any_ecdsa_type(&other.private_key()).unwrap();
    let copied = CertifiedKey::new(vec![certificate.certificate.der().clone()], key);
    let provider = Arc::new(aws_lc_rs::default_provider());
    let config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(Always(Arc::new(copied))));
    let server = Server::run(Some(Arc::new(config)), answer_each(OK.into())).await;
    for version in [TlsVersion::Tls12, TlsVersion::Tls13] {
        let host = Host::parse("a.test").unwrap();
        let settings = certificate.trusted().accepting_invalid(&host);
        let failed = send(&server, settings.with_versions([version]))
            .await
            .unwrap_err();
        let signature = TlsError::Handshake(HandshakeProblem::Signature);
        assert!(
            matches!(&failed.error, ClientError::Tls(e) if *e == signature),
            "{failed}"
        );
        assert!(failed.exchange.sent.is_nothing());
    }
}

struct Reads(AtomicUsize);

impl AccessLog for Reads {
    fn record(&self, _: &Label, reason: AccessReason) {
        assert_eq!(reason, AccessReason::Send);
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

/// A server that refuses everyone without the certificate `own`.
fn asking_for(certificate: &Certificate, own: &Certificate) -> Arc<ServerConfig> {
    let provider = Arc::new(aws_lc_rs::default_provider());
    let mut trusted = RootCertStore::empty();
    trusted.add(own.certificate.der().clone()).unwrap();
    let verifier =
        WebPkiClientVerifier::builder_with_provider(Arc::new(trusted), Arc::clone(&provider))
            .build()
            .unwrap();
    let config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_client_cert_verifier(verifier)
        .with_single_cert(
            vec![certificate.certificate.der().clone()],
            certificate.private_key(),
        )
        .unwrap();
    Arc::new(config)
}

fn client_key(own: &Certificate) -> Secret {
    let label = Label::new("alex", "client-key").unwrap();
    Secret::new(label, own.key.serialize_pem().into_bytes())
}

#[tokio::test]
async fn a_client_certificate_comes_from_a_secret() {
    let certificate = Certificate::new(&["a.test"]);
    let own = Certificate::new(&["alex"]);
    let config = asking_for(&certificate, &own);
    let server = Server::run(Some(config), answer_each(OK.into())).await;
    send(&server, certificate.trusted()).await.unwrap_err();

    let key = client_key(&own);
    let reads = Reads(AtomicUsize::new(0));
    let pem = own.certificate.pem();
    let client = ClientCertificate::from_pem(pem.as_bytes(), &key, &reads).unwrap();
    assert_eq!(reads.0.load(Ordering::SeqCst), 1);
    assert_eq!(format!("{client:?}"), "ClientCertificate(..)");
    let settings = certificate.trusted().with_certificate(client);
    send(&server, settings).await.unwrap();

    let label = Label::new("alex", "client-key").unwrap();
    let damaged = Secret::new(label, b"no key".to_vec());
    for (chain, key) in [(pem.as_bytes(), &damaged), (b"", &key)] {
        let error = ClientCertificate::from_pem(chain, key, &reads).unwrap_err();
        assert_eq!(error, TlsError::ClientCertificate);
    }
}

#[test]
fn the_system_has_trusted_authorities() {
    let (trust, _) = Trust::system(&[]);
    assert!(!format!("{trust:?}").contains("(0 roots)"));
    assert!(matches!(
        Trust::only([&b"no certificate"[..]]),
        Err(TlsError::Trust)
    ));
}

#[tokio::test]
async fn a_redirect_never_presents_the_client_certificate_elsewhere() {
    let certificate = Certificate::new(&["a.test", "b.test"]);
    let own = Certificate::new(&["alex"]);
    let config = asking_for(&certificate, &own);
    let end = Server::run(Some(config), answer_each(OK.into())).await;
    let answer = format!(
        "HTTP/1.1 302 Found\r\nLocation: {}\r\nContent-Length: 0\r\n\r\n",
        end.url("https", "b.test", "/")
    );
    let start = Server::run(
        Some(certificate.server(b"http/1.1")),
        answer_each(answer.into()),
    )
    .await;
    let world = World::new(&["a.test", "b.test"], &[]);
    let pem = own.certificate.pem();
    let reads = Reads(AtomicUsize::new(0));
    let client = ClientCertificate::from_pem(pem.as_bytes(), &client_key(&own), &reads).unwrap();
    let mut request = get(&start.url("https", "a.test", "/"));
    for tls in [
        certificate.trusted().with_certificate(client),
        certificate
            .trusted()
            .with_host(for_hosts("b.test").with_certificate(identity(&own))),
    ] {
        request.options.tls = Some(Arc::new(tls));
        let mut sinks = |_| -> Box<dyn Sink> { Box::new(Memory::new(100_000)) };
        let followed = world
            .client
            .send_following(&request, &world.sender, 5, &mut sinks)
            .await;
        assert_eq!(followed.exchanges.len(), 1);
        assert!(matches!(followed.end, FollowEnd::Failed(_)));
        assert!(!end.log.contains("GET"));
    }
}

fn identity(own: &Certificate) -> ClientCertificate {
    let reads = Reads(AtomicUsize::new(0));
    let pem = own.certificate.pem();
    ClientCertificate::from_pem(pem.as_bytes(), &client_key(own), &reads).unwrap()
}

fn for_hosts(rule: &str) -> HostTls {
    HostTls::new(rule.parse().unwrap()).unwrap()
}

/// Sends to this name and returns the result with how the user identified.
async fn identified(
    server: &Server,
    host: &str,
    settings: TlsSettings,
) -> Result<ClientAuthentication, ClientError> {
    let world = World::new(&["a.test", "x.a.test", "b.test"], &[]);
    let mut request = get(&server.url("https", host, "/"));
    request.options.tls = Some(Arc::new(settings));
    match world.send(&request).await {
        Ok((exchange, _)) => Ok(exchange.connection.unwrap().tls.unwrap().client_certificate),
        Err(failed) => Err(failed.error),
    }
}

#[tokio::test]
async fn a_client_certificate_goes_only_to_its_hosts() {
    let certificate = Certificate::new(&["a.test", "x.a.test", "b.test"]);
    let (own, other) = (Certificate::new(&["alex"]), Certificate::new(&["sam"]));
    let server = Server::run(Some(asking_for(&certificate, &own)), answer_each(OK.into())).await;
    let port = server.port;
    for (rule, host, is_presented) in [
        ("a.test".to_owned(), "a.test", true),
        ("a.test".to_owned(), "x.a.test", false),
        ("a.test".to_owned(), "b.test", false),
        ("*.a.test".to_owned(), "x.a.test", true),
        ("*.a.test".to_owned(), "a.test", false),
        (format!("https://a.test:{port}"), "a.test", true),
        ("https://a.test".to_owned(), "a.test", false),
    ] {
        for version in [TlsVersion::Tls12, TlsVersion::Tls13] {
            let settings = certificate
                .trusted()
                .with_versions([version])
                .with_host(for_hosts(&rule).with_certificate(identity(&own)));
            let result = identified(&server, host, settings).await;
            if is_presented {
                assert_eq!(
                    result.unwrap(),
                    ClientAuthentication::Presented,
                    "{rule} {host}"
                );
            } else {
                let error = result.unwrap_err();
                // The alert can be lost when the system resets the connection.
                let expected = TlsError::Handshake(HandshakeProblem::CertificateRequired);
                let is_named = matches!(&error, ClientError::Tls(e) if *e == expected);
                let is_lost = matches!(error, ClientError::Connection(_));
                assert!(is_named || is_lost, "{rule} {host}: {error}");
                assert!(version == TlsVersion::Tls13 || is_named, "{error}");
            }
        }
    }

    // The first rule that covers a host decides, also with a certificate that is refused.
    let settings = certificate
        .trusted()
        .with_host(for_hosts("a.test").with_certificate(identity(&other)))
        .with_host(for_hosts("a.test").with_certificate(identity(&own)));
    identified(&server, "a.test", settings).await.unwrap_err();

    // Nobody is identified to a server that does not ask.
    let quiet = serve(&certificate).await;
    let settings = certificate
        .trusted()
        .with_host(for_hosts("a.test").with_certificate(identity(&own)));
    let result = identified(&quiet, "a.test", settings).await.unwrap();
    assert_eq!(result, ClientAuthentication::NotAsked);
}

#[tokio::test]
async fn own_authorities_count_only_for_their_hosts() {
    let certificate = Certificate::new(&["a.test", "b.test"]);
    let elsewhere = Certificate::new(&["other.test"]);
    let server = serve(&certificate).await;
    let settings = || {
        let trust = elsewhere.trust();
        let trust = trust.and([certificate.certificate.der().as_ref()]).unwrap();
        elsewhere
            .trusted()
            .with_host(for_hosts("a.test").with_trust(trust))
    };
    let relaxed = settings().relaxed();
    assert_eq!(relaxed.len(), 1);
    assert_eq!(relaxed[0].hosts, "a.test");
    assert_eq!(relaxed[0].how, Relaxation::OwnAuthorities);

    let exchange = send(&server, settings()).await.unwrap();
    let report = exchange.connection.unwrap().certificate.unwrap();
    assert!(report.problems.is_empty() && report.has_own_authorities);
    let refused = identified(&server, "b.test", settings()).await.unwrap_err();
    assert!(matches!(refused, ClientError::Tls(TlsError::Certificate)));

    // Its authorities do not vouch for another name on a connection to this host.
    let world = World::new(&["a.test", "b.test"], &[]);
    let mut request = get(&server.url("https", "a.test", "/"));
    request.options.tls = Some(Arc::new(settings()));
    request.options.server_name = ServerName::Other(Host::parse("b.test").unwrap());
    let failed = world.send(&request).await.unwrap_err();
    let is_refused = matches!(failed.error, ClientError::Tls(TlsError::Certificate));
    assert!(is_refused, "{failed}");
    assert!(certificate.trust().and([&b"nothing"[..]]).is_err());
}

#[tokio::test]
async fn versions_can_differ_for_each_host() {
    let certificate = Certificate::new(&["a.test", "b.test"]);
    let server = serve(&certificate).await;
    let world = World::new(&["a.test", "b.test"], &[]);
    let tls = Arc::new(
        certificate
            .trusted()
            .with_versions([TlsVersion::Tls13])
            .with_host(for_hosts("a.test").with_versions([TlsVersion::Tls12])),
    );
    for (host, expected) in [("a.test", "TLSv1_2"), ("b.test", "TLSv1_3")] {
        let mut request = get(&server.url("https", host, "/"));
        request.options.tls = Some(Arc::clone(&tls));
        let (exchange, _) = world.send(&request).await.unwrap();
        let version = exchange.connection.unwrap().tls.unwrap().version;
        assert_eq!(version.as_deref(), Some(expected), "{host}");
    }
}

#[test]
fn settings_for_a_host_are_complete_or_refused() {
    assert!(HostTls::new("a.test/admin".parse().unwrap()).is_err());
    let (own, other) = (Certificate::new(&["alex"]), Certificate::new(&["sam"]));
    let reads = Reads(AtomicUsize::new(0));
    let pem = own.certificate.pem();
    let error = ClientCertificate::from_pem(pem.as_bytes(), &client_key(&other), &reads);
    assert_eq!(error.unwrap_err(), TlsError::ClientCertificate);
    let host = Host::parse("a.test").unwrap();
    let settings = own
        .trusted()
        .accepting_invalid(&host)
        .with_host(for_hosts("b.test").with_certificate(identity(&own)));
    let relaxed = settings.relaxed();
    assert_eq!(relaxed.len(), 1, "a client certificate relaxes nothing");
    assert_eq!(relaxed[0].how, Relaxation::AnyCertificate);
    let text = format!("{settings:?}");
    assert!(text.contains("ClientCertificate(..)") && !text.contains("PRIVATE"));
}
