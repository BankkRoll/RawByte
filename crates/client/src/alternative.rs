//! Alternative services (`Alt-Svc`): recorded always, used only when the caller asks.

use memchr::memchr;
use rawbyte_gate::{Host, Scheme, Target};
use thiserror::Error;

use crate::{Message, Request, Response, ServerName, TlsSettings};

/// Most entries read from one response.
const MOST_ENTRIES: usize = 32;

/// Another address that the server offers for the same origin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alternative {
    /// Protocol, such as `h2` or `h3`.
    pub protocol: String,
    /// Host, or `None` for the same one.
    pub host: Option<Host>,
    /// Port.
    pub port: u16,
}

/// Why an alternative service cannot be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum AlternativeError {
    /// HTTP/3 needs UDP, which the gate does not open.
    #[error("this alternative needs HTTP/3, which is not supported yet")]
    NeedsUdp,
    /// The message is for another HTTP version.
    #[error("the alternative speaks another HTTP version than this message")]
    Version,
    /// Only a named HTTPS origin can prove that the alternative speaks for it.
    #[error("an alternative needs an HTTPS origin with a name")]
    Origin,
}

impl Response {
    /// The alternative services that this response names. Unreadable entries are left out.
    pub fn alternatives(&self) -> Vec<Alternative> {
        self.values("alt-svc")
            .flat_map(|value| value.split(|&byte| byte == b','))
            .filter_map(read_entry)
            .take(MOST_ENTRIES)
            .collect()
    }
}

/// Reads `h2="host:443"; ma=60`.
fn read_entry(entry: &[u8]) -> Option<Alternative> {
    let entry = str::from_utf8(entry.trim_ascii()).ok()?;
    let at = memchr(b'=', entry.as_bytes())?;
    let (protocol, rest) = entry.split_at_checked(at)?;
    let authority = rest.strip_prefix("=\"")?.split('"').next()?;
    let (host, port) = authority.rsplit_once(':')?;
    let is_plain = port.bytes().all(|byte| byte.is_ascii_digit());
    let port = port.parse().ok().filter(|&port| port > 0 && is_plain)?;
    let host = match host {
        "" => None,
        host => Some(Host::parse(host).ok()?),
    };
    Some(Alternative {
        protocol: protocol.to_owned(),
        host,
        port,
    })
}

impl Request {
    /// The same request through an alternative service.
    ///
    /// The alternative's host and port have to be in scope as well, and it has to present a valid
    /// certificate for the original host, also if the settings accept any from that host. The gate checks it like any other target when the
    /// request is sent.
    pub fn through(&self, alternative: &Alternative) -> Result<Self, AlternativeError> {
        if alternative.protocol.starts_with("h3") {
            return Err(AlternativeError::NeedsUdp);
        }
        let is_right = match self.message {
            Message::Http1(_) => alternative.protocol.eq_ignore_ascii_case("http%2F1.1"),
            Message::Http2(_) => alternative.protocol == "h2",
        };
        if !is_right {
            return Err(AlternativeError::Version);
        }
        let origin = match &self.options.server_name {
            ServerName::Target => self.target.host.clone(),
            ServerName::Other(host) => host.clone(),
            ServerName::Omit => return Err(AlternativeError::Origin),
        };
        if self.target.scheme != Scheme::Https || origin.name().is_none() {
            return Err(AlternativeError::Origin);
        }
        let mut request = self.clone();
        request.target = Target {
            scheme: Scheme::Https,
            host: alternative
                .host
                .clone()
                .unwrap_or_else(|| self.target.host.clone()),
            port: alternative.port,
        };
        request.options.server_name = ServerName::Other(origin);
        // SECURITY: any host in scope could be named here, and it would receive the session of the
        // origin and its client certificate.
        request.options.tls = request.options.tls.map(TlsSettings::without_exceptions);
        Ok(request)
    }
}

#[cfg(test)]
mod tests {
    use super::Alternative;
    use crate::{Field, Response};

    #[test]
    fn entries_are_read_and_damaged_ones_left_out() {
        let mut response = Response::new();
        response.headers = vec![
            Field::new("Alt-Svc", "h3=\":443\"; ma=60, h2=\"B.test:8443\""),
            Field::new("alt-svc", "clear"),
            Field::new(
                "alt-svc",
                "h2=\"b.test\", h2=\":0\", h2=\":+1\", h2=\"a@b.test:1\", x",
            ),
        ];
        let found = response.alternatives();
        let names: Vec<_> = found
            .iter()
            .map(
                |Alternative {
                     protocol,
                     host,
                     port,
                 }| {
                    (
                        protocol.as_str(),
                        host.as_ref().map(ToString::to_string),
                        *port,
                    )
                },
            )
            .collect();
        assert_eq!(
            names,
            [("h3", None, 443), ("h2", Some("b.test".to_owned()), 8443)]
        );
    }
}
