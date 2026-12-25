//! Following redirects, each one as a new request.
//!
//! Nothing here decides whether a target is allowed: the new request goes through
//! [`Client::send`] like any other. This module makes sure that it carries no secret of the first
//! origin to another one.

use rawbyte_gate::{Scheme, Target};
use thiserror::Error;

use crate::{
    Client, Exchange, Failed, Field, Http2Request, Message, Payload, Request, Sender, ServerName,
    Sink, TlsSettings,
    reading::{ClearRequest, authority_of, clear_request},
};

/// Headers that another origin may see. An allow list, because any other name may carry a
/// credential.
const HARMLESS: &[&str] = &["accept", "accept-encoding", "accept-language", "user-agent"];

/// Headers about a body, dropped together with it.
const ABOUT_BODY: &[&str] = &[
    "content-encoding",
    "content-language",
    "content-length",
    "content-location",
    "content-type",
    "expect",
    "trailer",
    "transfer-encoding",
];

/// Why a redirect was not followed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum NotFollowed {
    /// The `Location` header is missing, repeated, or can be read in several ways.
    #[error("the redirect does not name one clear target")]
    Location,
    /// The request itself has several readings, so it cannot be rebuilt for another target.
    #[error("the request is too unusual to be repeated at another address")]
    Request,
    /// Another origin would receive the body or an action other than reading.
    #[error("the redirect would send the body or action to another origin")]
    OtherOrigin,
    /// The limit was reached.
    #[error("there were too many redirects")]
    TooMany,
}

/// How following ended.
#[derive(Debug)]
pub enum FollowEnd {
    /// The last response is not a redirect.
    Finished,
    /// The last response is a redirect that was not followed.
    NotFollowed(NotFollowed),
    /// A request failed, or the gate refused the next target.
    Failed(Box<Failed>),
}

/// Every exchange of a followed request.
#[derive(Debug)]
pub struct Followed {
    /// Complete exchanges in order.
    pub exchanges: Vec<Exchange>,
    /// How it ended.
    pub end: FollowEnd,
}

impl Client {
    /// Sends a request and follows up to `most` redirects.
    ///
    /// Each one is checked and counted as a new request. When the origin changes, only a few
    /// harmless headers go along: no cookies, credentials, client certificate or body. `sinks`
    /// creates a sink for each exchange.
    pub async fn send_following(
        &self,
        request: &Request,
        sender: &Sender,
        most: u8,
        sinks: &mut (dyn FnMut(usize) -> Box<dyn Sink> + Send),
    ) -> Followed {
        let mut exchanges = Vec::new();
        let mut request = request.clone();
        let end = loop {
            let mut sink = sinks(exchanges.len());
            let exchange = match self.send(&request, sender, sink.as_mut()).await {
                Ok(exchange) => exchange,
                Err(failed) => break FollowEnd::Failed(failed),
            };
            let next = next_request(&request, &exchange);
            exchanges.push(exchange);
            match next {
                Ok(None) => break FollowEnd::Finished,
                Ok(Some(_)) if exchanges.len() > usize::from(most) => {
                    break FollowEnd::NotFollowed(NotFollowed::TooMany);
                }
                Ok(Some(next)) => request = next,
                Err(reason) => break FollowEnd::NotFollowed(reason),
            }
        };
        Followed { exchanges, end }
    }
}

/// Builds the request that a redirect asks for. Returns `None` if the response is not one.
///
/// # Errors
///
/// Returns why it cannot be followed. The first response is always kept.
pub fn next_request(
    request: &Request,
    exchange: &Exchange,
) -> Result<Option<Request>, NotFollowed> {
    let Some(response) = exchange.response() else {
        return Ok(None);
    };
    let Some(status @ (301 | 302 | 303 | 307 | 308)) = response.status else {
        return Ok(None);
    };
    let mut locations = response.values("location");
    let location = match (locations.next(), locations.next()) {
        (Some(location), None) => str::from_utf8(location).map_err(|_| NotFollowed::Location)?,
        _ => return Err(NotFollowed::Location),
    };
    let old = Parts::of(&request.message).ok_or(NotFollowed::Request)?;
    let host = match old.host.as_deref() {
        Some(host) => authority_of(host, &request.target).ok_or(NotFollowed::Request)?,
        None => request.target.clone(),
    };
    let (target, path) = resolve(location, &host, &old.path).ok_or(NotFollowed::Location)?;
    let is_same_origin = target == host;

    let reads_only = matches!(old.method.as_slice(), b"GET" | b"HEAD");
    let becomes_get = !reads_only && (status == 303 || (status < 303 && old.method == b"POST"));
    let keeps_body = !becomes_get && !old.body.wire_bytes().is_empty();
    if !is_same_origin && (keeps_body || !(reads_only || becomes_get)) {
        return Err(NotFollowed::OtherOrigin);
    }
    let is_in = |field: &Field, names: &[&str]| names.iter().any(|name| field.is(name));
    let mut fields = old.fields;
    fields.retain(|field| {
        (is_same_origin || is_in(field, HARMLESS)) && (keeps_body || !is_in(field, ABOUT_BODY))
    });
    let new = Parts {
        method: if becomes_get {
            b"GET".to_vec()
        } else {
            old.method
        },
        path: path.into_bytes(),
        host: if is_same_origin {
            old.host
        } else {
            Some(written(&target).into_bytes())
        },
        fields,
        body: if keeps_body {
            old.body
        } else {
            Payload::default()
        },
        is_http2: old.is_http2,
    };
    let mut next = request.clone();
    if !is_same_origin {
        next.options.server_name = ServerName::Target;
        next.options.tls = next.options.tls.map(TlsSettings::for_another_origin);
        next.target = target;
    }
    next.message = new.into_message(next.target.scheme);
    Ok(Some(next))
}

/// A clear request, taken apart.
struct Parts {
    method: Vec<u8>,
    path: Vec<u8>,
    host: Option<Vec<u8>>,
    /// Every other header.
    fields: Vec<Field>,
    body: Payload,
    is_http2: bool,
}

impl Parts {
    fn of(message: &Message) -> Option<Self> {
        let (mut parts, hosts) = match message {
            Message::Http1(bytes) => {
                let ClearRequest {
                    method,
                    target,
                    fields,
                    body,
                } = clear_request(bytes.wire_bytes())?;
                let (hosts, fields): (Vec<Field>, _) =
                    fields.into_iter().partition(|field| field.is("host"));
                let parts = Self {
                    method,
                    path: target,
                    host: None,
                    fields,
                    body: body.into(),
                    is_http2: false,
                };
                (parts, hosts)
            }
            Message::Http2(request) if request.trailers.is_empty() => {
                let one = |name: &str| {
                    let mut found = request.fields.iter().filter(|f| f.name == name.as_bytes());
                    let value = found.next()?.value.clone();
                    found.next().is_none().then_some(value)
                };
                let is_host = |field: &&Field| field.name == b":authority" || field.is("host");
                let parts = Self {
                    method: one(":method")?,
                    path: one(":path")?,
                    host: None,
                    fields: request
                        .fields
                        .iter()
                        .filter(|field| !field.name.starts_with(b":") && !field.is("host"))
                        .cloned()
                        .collect(),
                    body: request.body.clone(),
                    is_http2: true,
                };
                (
                    parts,
                    request.fields.iter().filter(is_host).cloned().collect(),
                )
            }
            Message::Http2(_) => return None,
        };
        let mut hosts = hosts.into_iter();
        parts.host = hosts.next().map(|field| field.value);
        let is_usual = hosts.next().is_none() && parts.path.starts_with(b"/");
        is_usual.then_some(parts)
    }

    fn into_message(self, scheme: Scheme) -> Message {
        if self.is_http2 {
            let scheme = if scheme == Scheme::Http {
                "http"
            } else {
                "https"
            };
            let mut fields = vec![
                Field::new(":method", self.method),
                Field::new(":scheme", scheme),
            ];
            fields.extend(self.host.map(|host| Field::new(":authority", host)));
            fields.push(Field::new(":path", self.path));
            fields.extend(self.fields);
            return Message::Http2(Http2Request {
                fields,
                body: self.body,
                trailers: Vec::new(),
            });
        }
        let mut bytes = [&self.method[..], b" ", &self.path, b" HTTP/1.1\r\n"].concat();
        let host = self.host.map(|host| Field::new("Host", host));
        for field in host.iter().chain(&self.fields) {
            for part in [&field.name[..], b": ", &field.value, b"\r\n"] {
                bytes.extend_from_slice(part);
            }
        }
        bytes.extend_from_slice(b"\r\n");
        bytes.extend_from_slice(self.body.wire_bytes());
        Message::Http1(bytes.into())
    }
}

/// A host header for a target, without its standard port.
fn written(target: &Target) -> String {
    match (target.scheme, target.port) {
        (Scheme::Http, 80) | (Scheme::Https, 443) => target.host.to_string(),
        (_, port) => format!("{}:{port}", target.host),
    }
}

/// Finds the target of a `Location`. Anything that two clients could read differently is refused.
fn resolve(location: &str, base: &Target, path: &[u8]) -> Option<(Target, String)> {
    let is_unclear = |c: char| c.is_whitespace() || c.is_control() || c == '\\';
    if location.is_empty() || location.contains(is_unclear) {
        return None;
    }
    let scheme = if base.scheme == Scheme::Http {
        "http"
    } else {
        "https"
    };
    let whole = if location.starts_with("//") {
        Some(format!("{scheme}:{location}"))
    } else {
        location.contains("://").then(|| location.to_owned())
    };
    let before = location.split(['/', '?', '#']).next().unwrap_or_default();
    if let Some(whole) = whole.filter(|_| before.ends_with(':') || location.starts_with("//")) {
        let (target, path) = Target::from_url(&whole).ok()?;
        return (target.scheme != Scheme::Tcp).then_some((target, path));
    }
    if before.contains(':') {
        // Another scheme, such as `mailto:`.
        return None;
    }
    let location = location.split('#').next().unwrap_or_default();
    let path = str::from_utf8(path).ok()?.split('?').next()?;
    let resolved = if location.starts_with('/') {
        location.to_owned()
    } else if location.is_empty() || location.starts_with('?') {
        format!("{path}{location}")
    } else {
        let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
        format!("{folder}/{location}")
    };
    Some((base.clone(), resolved))
}

#[cfg(test)]
mod tests {
    use rawbyte_gate::Target;

    use super::resolve;

    #[test]
    fn locations_are_resolved_or_refused() {
        let base = Target::from_url("https://a.test:8443/").unwrap().0;
        let read = |location: &str| {
            resolve(location, &base, b"/x/y?z=/q").map(|(target, path)| format!("{target}{path}"))
        };
        for (location, expected) in [
            (
                "/new?a=http://b.test/",
                "https://a.test:8443/new?a=http://b.test/",
            ),
            ("new", "https://a.test:8443/x/new"),
            ("../new#top", "https://a.test:8443/x/../new"),
            ("?q", "https://a.test:8443/x/y?q"),
            ("http://b.test", "http://b.test:80/"),
            ("HTTPS://B.test:1/x", "https://b.test:1/x"),
            ("//b.test/x", "https://b.test:443/x"),
            (
                "go?to=http://b.test/",
                "https://a.test:8443/x/go?to=http://b.test/",
            ),
        ] {
            assert_eq!(read(location).as_deref(), Some(expected), "{location}");
        }
        for location in [
            "",
            " /x",
            "/\\b.test",
            "/x\ty",
            "http:/b.test/",
            "http:b.test",
            "https://a.test@b.test/",
            "https:///b.test",
            "javascript:alert(1)",
            "mailto:a@b.test",
            "tcp://b.test:22/",
            "ftp://b.test/",
            "data:text/html,x",
        ] {
            assert_eq!(read(location), None, "{location:?}");
        }
    }
}
