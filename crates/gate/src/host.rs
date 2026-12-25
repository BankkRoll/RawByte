//! One normal form for host names and addresses.

use std::{
    fmt,
    net::{IpAddr, Ipv6Addr},
};

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Why a host was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum HostError {
    /// The host is empty or has an empty part.
    #[error("the host has an empty part")]
    Empty,
    /// The host is longer than DNS allows.
    #[error("the host is too long")]
    TooLong,
    /// IPv6 zone identifiers name a local interface and are not supported.
    #[error("IPv6 zone identifiers are not supported")]
    Zone,
    /// The text is not a host.
    #[error("this is not a valid host")]
    Invalid,
}

/// A normalized host.
///
/// Two spellings that reach the same place compare as equal: letter case, a trailing dot, percent
/// encoding, international names, number forms of IPv4 and IPv4 inside IPv6 are all resolved here,
/// once, so that no later check has to think about them.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Host {
    /// A lowercase ASCII name without a trailing dot.
    Domain(String),
    /// An address. IPv4-mapped IPv6 is stored as IPv4.
    Ip(IpAddr),
}

impl Host {
    /// Normalizes a host as it appears in a URL, `Host` header or `CONNECT` request.
    ///
    /// # Examples
    ///
    /// ```
    /// use rawbyte_gate::Host;
    ///
    /// assert_eq!(Host::parse("EXAMPLE.com."), Host::parse("example.com"));
    /// assert_eq!(Host::parse("0x7f.1"), Host::parse("127.0.0.1"));
    /// ```
    pub fn parse(text: &str) -> Result<Self, HostError> {
        if text.contains('[') || text.contains(']') {
            let inner = text
                .strip_prefix('[')
                .and_then(|rest| rest.strip_suffix(']'))
                .ok_or(HostError::Invalid)?;
            return Self::parse_v6(inner);
        }
        if text.contains(':') {
            return Self::parse_v6(text);
        }
        let name = text.strip_suffix('.').unwrap_or(text);
        if name.is_empty() {
            return Err(HostError::Empty);
        }
        match url::Host::parse(name).map_err(|_| HostError::Invalid)? {
            url::Host::Ipv4(address) => Ok(Self::Ip(IpAddr::V4(address))),
            url::Host::Ipv6(address) => Ok(Self::from_ip(IpAddr::V6(address))),
            url::Host::Domain(domain) => Self::check_domain(domain),
        }
    }

    /// Normalizes an address, turning IPv4-mapped IPv6 into IPv4.
    pub const fn from_ip(address: IpAddr) -> Self {
        Self::Ip(address.to_canonical())
    }

    fn parse_v6(text: &str) -> Result<Self, HostError> {
        if text.contains('%') {
            return Err(HostError::Zone);
        }
        let address: Ipv6Addr = text.parse().map_err(|_| HostError::Invalid)?;
        Ok(Self::from_ip(IpAddr::V6(address)))
    }

    fn check_domain(domain: String) -> Result<Self, HostError> {
        if domain.len() > 253 {
            return Err(HostError::TooLong);
        }
        for label in domain.split('.') {
            if label.is_empty() {
                return Err(HostError::Empty);
            }
            if label.len() > 63 {
                return Err(HostError::TooLong);
            }
            let allowed =
                |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_".contains(&b);
            if !label.bytes().all(allowed) {
                return Err(HostError::Invalid);
            }
        }
        Ok(Self::Domain(domain))
    }
}

impl fmt::Display for Host {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Domain(name) => f.write_str(name),
            Self::Ip(IpAddr::V4(address)) => write!(f, "{address}"),
            Self::Ip(IpAddr::V6(address)) => write!(f, "[{address}]"),
        }
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{Host, HostError};

    fn host(text: &str) -> Host {
        Host::parse(text).unwrap_or_else(|error| panic!("{text:?}: {error}"))
    }

    #[test]
    fn spellings_of_one_name_are_equal() {
        for text in [
            "example.com",
            "EXAMPLE.com",
            "example.com.",
            "ex%61mple.com",
            "ｅxample.com",
        ] {
            assert_eq!(host(text), Host::Domain("example.com".into()), "{text}");
        }
        assert_eq!(host("bücher.example"), host("xn--bcher-kva.example"));
    }

    #[test]
    fn spellings_of_one_address_are_equal() {
        for text in [
            "127.0.0.1",
            "127.1",
            "2130706433",
            "0x7f000001",
            "0x7f.0.0.1",
            "0177.0.0.1",
            "127.0.0.1.",
            "[::ffff:127.0.0.1]",
            "::ffff:7f00:1",
        ] {
            assert_eq!(host(text), Host::Ip([127, 0, 0, 1].into()), "{text}");
        }
    }

    #[test]
    fn rejects_unclear_hosts() {
        for text in [
            "",
            ".",
            "..",
            "a..b",
            ".example.com",
            "example.com..",
            "exa mple.com",
            "example.com/x",
            "user@example.com",
            "example.com\\x",
            "exam\tple.com",
            "example.com\r\n",
            "*.example.com",
            "1.2.3.4.5",
            "256.1.1.1",
            "[::1",
            "::1]",
            "[example.com]",
            "example.com%00",
            "a:b",
            "example.com:80",
        ] {
            assert!(Host::parse(text).is_err(), "accepted {text:?}");
        }
        assert_eq!(Host::parse("[fe80::1%eth0]"), Err(HostError::Zone));
        assert_eq!(Host::parse(&"a".repeat(64)), Err(HostError::TooLong));
    }

    proptest! {
        #[test]
        fn parsing_never_panics_and_is_stable(text in "\\PC{0,60}") {
            if let Ok(first) = Host::parse(&text) {
                prop_assert_eq!(Host::parse(&first.to_string()), Ok(first));
            }
        }

        #[test]
        fn number_forms_match_the_dotted_form(value: u32) {
            let dotted = std::net::Ipv4Addr::from(value).to_string();
            prop_assert_eq!(host(&value.to_string()), host(&dotted));
            prop_assert_eq!(host(&format!("{value:#x}")), host(&dotted));
            prop_assert_eq!(host(&format!("[::ffff:{dotted}]")), host(&dotted));
        }
    }
}
