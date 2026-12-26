//! Turns what the client reports about an exchange into the form that a project stores.
//!
//! The proxy and every other part that sends through `rawbyte-client` use the same functions, so
//! that an exchange looks the same wherever it came from. There is no state and no I/O here.

use std::{borrow::Cow, time::Duration};

use rawbyte_client::{CertificateProblem, CertificateReport, ConnectionDetails, Field, Timings};
use rawbyte_gate::{Scheme, Target};
use rawbyte_proxy::Protocol;
use rawbyte_store::{Certificate, Context, TlsFacts};

/// Where an exchange went and over which protocol.
///
/// The caller adds what only it knows: source, identity, run and whether the target was in scope.
pub(crate) fn context(
    target: &Target,
    protocol: Protocol,
    details: Option<&ConnectionDetails>,
) -> Context {
    let is_secure = target.scheme == Scheme::Https;
    let scheme = match (protocol, is_secure) {
        (Protocol::WebSocket, true) => "wss",
        (Protocol::WebSocket, false) => "ws",
        (_, true) => "https",
        (_, false) => "http",
    };
    let protocol = match protocol {
        Protocol::Http2 => "http/2",
        Protocol::Http1 | Protocol::WebSocket => "http/1.1",
    };
    Context {
        scheme: Some(scheme.to_owned()),
        host: Some(target.host.to_string()),
        port: Some(target.port),
        protocol: Some(protocol.to_owned()),
        tls: details.and_then(tls_version),
        ip: details.and_then(|details| details.address),
        ..Context::default()
    }
}

/// The TLS version as a project stores it, such as `1.3`.
pub(crate) fn tls_version(details: &ConnectionDetails) -> Option<String> {
    let version = details.tls.as_ref()?.version.as_deref()?;
    Some(match version {
        "TLSv1_2" => "1.2".to_owned(),
        "TLSv1_3" => "1.3".to_owned(),
        other => other.to_owned(),
    })
}

/// How an exchange was carried. What is not known stays empty and never becomes a "no".
pub(crate) fn connection(
    details: Option<&ConnectionDetails>,
    timings: Option<&Timings>,
) -> rawbyte_store::ConnectionDetails {
    let tls = details.and_then(|details| {
        if details.tls.is_none() && details.certificate.is_none() {
            return None;
        }
        let agreed = details.tls.as_ref();
        Some(TlsFacts {
            cipher: agreed.and_then(|tls| tls.cipher.clone()),
            key_exchange: agreed.and_then(|tls| tls.key_exchange.clone()),
            protocol: agreed
                .and_then(|tls| tls.protocol.as_deref())
                .map(|name| String::from_utf8_lossy(name).into_owned()),
            sent_name: agreed.map(|tls| tls.sent_name),
            certificate: details.certificate.as_ref().map(certificate),
        })
    });
    rawbyte_store::ConnectionDetails {
        is_reused: details.map(|details| details.is_reused),
        timings: timings.map(|timings| rawbyte_store::Timings {
            connected: timings.connected.map(millis),
            secured: timings.secured.map(millis),
            first_sent: timings.first_sent.map(millis),
            last_sent: timings.last_sent.map(millis),
            first_received: timings.first_received.map(millis),
            finished: timings.finished.map(millis),
        }),
        tls,
        ..rawbyte_store::ConnectionDetails::default()
    }
}

fn millis(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}

fn certificate(report: &CertificateReport) -> Certificate {
    let facts = report.facts();
    let facts = facts.as_ref();
    Certificate {
        subject: facts.and_then(|facts| facts.subject.clone()),
        names: facts.and_then(|facts| facts.names.clone()),
        issuer: facts.and_then(|facts| facts.issuer.clone()),
        valid_from: facts.and_then(|facts| facts.not_before),
        valid_until: facts.and_then(|facts| facts.not_after),
        problems: Some(
            report
                .problems
                .iter()
                .map(|problem| problem_text(*problem).to_owned())
                .collect(),
        ),
        accepted_by_choice: Some(report.accepted_by_choice),
    }
}

const fn problem_text(problem: CertificateProblem) -> &'static str {
    match problem {
        CertificateProblem::Expired => "it has expired",
        CertificateProblem::NotYetValid => "it is not valid yet",
        CertificateProblem::WrongName => "it is for other names",
        CertificateProblem::UnknownIssuer => "no trusted authority signed it",
        CertificateProblem::BadSignature => "a signature in the chain is wrong",
        CertificateProblem::WrongPurpose => "it may not be used for a server",
        CertificateProblem::UnsupportedAlgorithm => "it uses an unsupported algorithm",
        CertificateProblem::Revoked => "it was revoked",
        CertificateProblem::Unreadable => "it cannot be read",
        CertificateProblem::Other => "it breaks another rule",
    }
}

/// The head of an HTTP/2 request as text, with its empty line.
pub(crate) fn request_head(fields: &[Field]) -> Vec<u8> {
    let mut lines = Lines::new(fields);
    lines.start_with(":method");
    lines.head.push(b' ');
    lines.start_with(":path");
    lines.head.extend_from_slice(b" HTTP/2\r\n");
    lines.finish()
}

/// The head of an HTTP/2 response as text, with its empty line.
pub(crate) fn response_head(fields: &[Field]) -> Vec<u8> {
    let mut lines = Lines::new(fields);
    lines.head.extend_from_slice(b"HTTP/2 ");
    lines.start_with(":status");
    lines.head.extend_from_slice(b"\r\n");
    lines.finish()
}

struct Lines<'a> {
    fields: &'a [Field],
    /// Fields that the first line shows exactly.
    shown: Vec<usize>,
    head: Vec<u8>,
}

impl<'a> Lines<'a> {
    const fn new(fields: &'a [Field]) -> Self {
        Self {
            fields,
            shown: Vec::new(),
            head: Vec::new(),
        }
    }

    fn start_with(&mut self, name: &str) {
        let found = self.fields.iter().enumerate().find(|(_, f)| f.is(name));
        let Some((position, field)) = found.filter(|(_, field)| !field.value.is_empty()) else {
            self.head.push(b'-');
            return;
        };
        if field.value.iter().all(u8::is_ascii_graphic) {
            self.shown.push(position);
        }
        // A space would move the parts of the first line, so the exact value has its own line.
        let value = field.value.iter().map(|byte| match byte {
            byte if byte.is_ascii_graphic() || !byte.is_ascii() => *byte,
            _ => b'_',
        });
        self.head.extend(value);
    }

    fn finish(mut self) -> Vec<u8> {
        for (position, field) in self.fields.iter().enumerate() {
            if self.shown.contains(&position) {
                continue;
            }
            self.head.extend_from_slice(&one_line(&field.name));
            self.head.extend_from_slice(b": ");
            self.head.extend_from_slice(&one_line(&field.value));
            self.head.extend_from_slice(b"\r\n");
        }
        self.head.extend_from_slice(b"\r\n");
        self.head
    }
}

/// SECURITY: HTTP/2 carries any byte in a value. A line break written as it is could forge a header
/// or the end of the head in the record.
fn one_line(bytes: &[u8]) -> Cow<'_, [u8]> {
    if !bytes.iter().any(|byte| matches!(byte, b'\r' | b'\n' | 0)) {
        return Cow::Borrowed(bytes);
    }
    let mut safe = Vec::with_capacity(bytes.len());
    for byte in bytes {
        match byte {
            b'\r' => safe.extend_from_slice(br"\r"),
            b'\n' => safe.extend_from_slice(br"\n"),
            0 => safe.extend_from_slice(br"\0"),
            other => safe.push(*other),
        }
    }
    Cow::Owned(safe)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use rawbyte_client::{
        CertificateProblem, CertificateReport, ClientAuthentication, ConnectionDetails, Field,
        Timings, TlsDetails,
    };
    use rawbyte_gate::Target;
    use rawbyte_proxy::Protocol;
    use rawbyte_store::Head;

    use super::{connection, context, request_head, response_head};

    fn details() -> ConnectionDetails {
        ConnectionDetails {
            number: 1,
            address: Some("127.0.0.1".parse().unwrap()),
            is_reused: true,
            tls: Some(TlsDetails {
                version: Some("TLSv1_3".into()),
                cipher: Some("TLS13_AES_128_GCM_SHA256".into()),
                key_exchange: None,
                protocol: Some(b"h2".to_vec()),
                sent_name: false,
                client_certificate: ClientAuthentication::NotAsked,
            }),
            certificate: Some(CertificateReport {
                chain: vec![b"not a certificate".to_vec()],
                problems: vec![CertificateProblem::Expired],
                accepted_by_choice: true,
                has_own_authorities: false,
            }),
        }
    }

    #[test]
    fn what_is_known_is_stored_and_the_rest_stays_unknown() {
        let (target, _) = Target::from_url("https://App.Example/a").unwrap();
        let known = context(&target, Protocol::WebSocket, Some(&details()));
        assert_eq!(known.scheme.as_deref(), Some("wss"));
        assert_eq!(known.host.as_deref(), Some("app.example"));
        assert_eq!((known.port, known.tls.as_deref()), (Some(443), Some("1.3")));
        assert_eq!(known.in_scope, None);

        let timings = Timings {
            first_sent: Some(Duration::from_millis(4)),
            ..Timings::default()
        };
        let stored = connection(Some(&details()), Some(&timings));
        assert_eq!(stored.timings.unwrap().first_sent, Some(4));
        assert_eq!(stored.timings.unwrap().connected, None);
        let tls = stored.tls.unwrap();
        assert_eq!(tls.protocol.as_deref(), Some("h2"));
        assert_eq!(tls.sent_name, Some(false));
        let certificate = tls.certificate.unwrap();
        assert_eq!(certificate.problems.unwrap(), ["it has expired"]);
        assert_eq!(certificate.accepted_by_choice, Some(true));
        assert_eq!(certificate.subject, None);

        let plain = ConnectionDetails {
            tls: None,
            certificate: None,
            ..details()
        };
        assert_eq!(connection(Some(&plain), None).tls, None);
        assert_eq!(
            connection(None, None),
            rawbyte_store::ConnectionDetails::default()
        );
        // Without a report nobody checked, and that is not the same as "no problems".
        let unchecked = ConnectionDetails {
            certificate: None,
            ..details()
        };
        assert_eq!(
            connection(Some(&unchecked), None).tls.unwrap().certificate,
            None
        );
    }

    #[test]
    fn a_head_of_http2_reads_like_one_of_http1() {
        let fields = [
            Field::new(":method", "GET"),
            Field::new(":scheme", "https"),
            Field::new(":authority", "app.example"),
            Field::new(":path", "/a?b=1"),
            Field::new("cookie", "a=1"),
            Field::new("cookie", "b=2"),
        ];
        let expected = "GET /a?b=1 HTTP/2\r\n:scheme: https\r\n:authority: app.example\r\n\
                        cookie: a=1\r\ncookie: b=2\r\n\r\n";
        let head = request_head(&fields);
        assert_eq!(String::from_utf8(head.clone()).unwrap(), expected);
        assert_eq!(
            Head::new(&head).header(":authority").as_deref(),
            Some(&b"app.example"[..])
        );
        let answer = response_head(&[Field::new(":status", "204"), Field::new("a", "")]);
        assert_eq!(answer, b"HTTP/2 204\r\na: \r\n\r\n");
    }

    #[test]
    fn a_hostile_value_cannot_forge_a_line() {
        let head = request_head(&[
            Field::new(":method", "GET /admin HTTP/1.1\r\nx: y\r\n\r\n"),
            Field::new("a\r\n\r\nb", "c\r\n\r\nHTTP/2 200\0"),
        ]);
        let text = String::from_utf8(head).unwrap();
        assert_eq!(text.matches("\r\n\r\n").count(), 1);
        assert!(text.ends_with("\r\n\r\n"));
        assert_eq!(text.lines().count(), 4, "{text}");
        assert!(text.starts_with("GET_/admin_HTTP/1.1__x:_y____ - HTTP/2\r\n"));
        assert!(text.contains(":method: GET /admin HTTP/1.1\\r\\nx: y"));
        assert_eq!(request_head(&[]), b"- - HTTP/2\r\n\r\n");
    }
}
