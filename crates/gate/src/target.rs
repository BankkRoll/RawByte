//! Where a connection wants to go, and how a URL is turned into that.

use std::fmt;

use serde::Serialize;
use thiserror::Error;

use crate::host::{Host, HostError};

/// How a target is contacted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Scheme {
    /// Plain HTTP, including WebSocket upgrades.
    Http,
    /// HTTP over TLS, including secure WebSocket upgrades.
    Https,
    /// Any other TCP protocol.
    Tcp,
}

impl Scheme {
    /// Reads a URL scheme. WebSocket schemes count as the HTTP scheme they start with.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        match text.to_ascii_lowercase().as_str() {
            "http" | "ws" => Some(Self::Http),
            "https" | "wss" => Some(Self::Https),
            "tcp" => Some(Self::Tcp),
            _ => None,
        }
    }

    pub(crate) const fn default_port(self) -> Option<u16> {
        match self {
            Self::Http => Some(80),
            Self::Https => Some(443),
            Self::Tcp => None,
        }
    }
}

/// Where a connection wants to go, already normalized.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
pub struct Target {
    /// How it is contacted.
    pub scheme: Scheme,
    /// Normalized host.
    pub host: Host,
    /// Port.
    pub port: u16,
}

/// Why a URL was refused.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum UrlError {
    /// Clients disagree on what a URL with this content means.
    #[error("remove sign-in data, spaces, backslashes and control characters from the URL")]
    Unclear,
    /// The scheme is missing or unknown.
    #[error("start the URL with http, https, ws, wss or tcp")]
    Scheme,
    /// The port is missing or wrong.
    #[error("use a port from 1 to 65535")]
    Port,
    /// The host is wrong.
    #[error(transparent)]
    Host(#[from] HostError),
}

impl Target {
    /// Splits a URL into a target and the path to request, exactly as written.
    ///
    /// Anything that two clients could read as different hosts is refused: user information,
    /// backslashes, spaces, tabs and line breaks.
    ///
    /// # Examples
    ///
    /// ```
    /// use rawbyte_gate::Target;
    ///
    /// let (target, path) = Target::from_url("https://EXAMPLE.com/a?b=1").unwrap();
    /// assert_eq!(target.to_string(), "https://example.com:443");
    /// assert_eq!(path, "/a?b=1");
    /// assert!(Target::from_url("https://example.com@other.test/").is_err());
    /// ```
    pub fn from_url(url: &str) -> Result<(Self, String), UrlError> {
        let unclear = |c: char| c.is_whitespace() || c.is_control() || c == '\\';
        if url.contains(unclear) {
            return Err(UrlError::Unclear);
        }
        let (scheme, rest) = url.split_once("://").ok_or(UrlError::Scheme)?;
        let scheme = Scheme::parse(scheme).ok_or(UrlError::Scheme)?;
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let (authority, rest) = rest.split_at_checked(end).ok_or(HostError::Invalid)?;
        if authority.contains('@') {
            return Err(UrlError::Unclear);
        }
        let is_whole_address = authority.ends_with(']');
        let (host, port) = match authority.rsplit_once(':') {
            Some((host, port)) if !is_whole_address => (host, Some(port)),
            _ => (authority, None),
        };
        // Without brackets, the last part of an IPv6 address would be taken for a port.
        if host.contains(':') && !host.starts_with('[') {
            return Err(HostError::Invalid.into());
        }
        let port = match port {
            Some(port) => parse_port(port).ok_or(UrlError::Port)?,
            None => scheme.default_port().ok_or(UrlError::Port)?,
        };
        let path = rest.split('#').next().unwrap_or_default();
        let path = if path.starts_with('/') {
            path.to_owned()
        } else {
            format!("/{path}")
        };
        let target = Self {
            scheme,
            host: Host::parse(host)?,
            port,
        };
        Ok((target, path))
    }
}

/// Reads a port from 1 to 65535 without a sign.
pub(crate) fn parse_port(text: &str) -> Option<u16> {
    let is_plain = text.bytes().all(|b| b.is_ascii_digit());
    text.parse().ok().filter(|&port| port > 0 && is_plain)
}

impl fmt::Display for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let scheme = match self.scheme {
            Scheme::Http => "http",
            Scheme::Https => "https",
            Scheme::Tcp => "tcp",
        };
        write!(f, "{scheme}://{}:{}", self.host, self.port)
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{Target, UrlError};
    use crate::Host;

    #[test]
    fn urls_with_two_readings_are_refused() {
        for url in [
            "https://allowed.example@other.example/",
            "https://user:pass@other.example/",
            "https://allowed.example\\@other.example/",
            "https:\\\\allowed.example",
            "https://allowed.example\t.other.example/",
            "https://allowed.example\n/",
            " https://allowed.example/",
            "https:///allowed.example/",
            "https:allowed.example",
            "//allowed.example/",
            "javascript://allowed.example/",
            "https://allowed.example:/",
            "https://allowed.example:443:80/",
            "https://allowed.example:+443/",
            "https://::1:443/",
            "https://[::1]x:443/",
            "tcp://allowed.example",
            "https://",
            "https://?allowed.example",
        ] {
            assert!(Target::from_url(url).is_err(), "accepted {url:?}");
        }
    }

    #[test]
    fn sign_in_data_in_a_url_is_named_as_the_problem() {
        for url in ["https://a.test@b.test/", "https://user:pass@b.test/"] {
            assert_eq!(Target::from_url(url), Err(UrlError::Unclear));
        }
    }

    #[test]
    fn urls_keep_the_path_as_written() {
        for (url, target, path) in [
            ("HTTPS://A.test", "https://a.test:443", "/"),
            ("https://a.test?x=1#y", "https://a.test:443", "/?x=1"),
            ("ws://a.test:81//b/../%41", "http://a.test:81", "//b/../%41"),
            ("http://[::1]:8080/@", "http://[::1]:8080", "/@"),
            ("http://[::1]", "http://[::1]:80", "/"),
            ("https://2130706433/", "https://127.0.0.1:443", "/"),
        ] {
            let (parsed, rest) = Target::from_url(url).unwrap();
            assert_eq!((parsed.to_string().as_str(), rest.as_str()), (target, path));
        }
    }

    proptest! {
        #[test]
        fn accepted_urls_mean_the_same_to_a_browser(
            text in "https?:[/\\\\]{0,3}[a-z@:%.\\[\\]0-9\\\\/?#]{0,30}"
        ) {
            if let Ok((target, _)) = Target::from_url(&text) {
                let browser = url::Url::parse(&text).unwrap();
                prop_assert_eq!(Host::parse(browser.host_str().unwrap()), Ok(target.host));
                prop_assert_eq!(browser.port_or_known_default(), Some(target.port));
            }
        }
    }
}
