//! Names that certificates are issued for.

use std::{fmt, net::IpAddr, str::FromStr};

use rustls::pki_types::DnsName;
use thiserror::Error;

/// A host name or an IP address, in the one spelling that goes into a certificate.
///
/// SECURITY: the text usually comes from a client. Nothing in it can become a wildcard, a second
/// name or another kind of name, because only letters, digits, `-`, `_` and single dots pass.
///
/// ```
/// use rawbyte_authority::LeafName;
///
/// assert_eq!(LeafName::parse("Shop.Example.")?.to_string(), "shop.example");
/// assert_eq!(LeafName::parse("[::1]")?.to_string(), "::1");
/// assert!(LeafName::parse("*.example").is_err());
/// # Ok::<(), rawbyte_authority::NameError>(())
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LeafName(Kind);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Kind {
    Host(String),
    Address(IpAddr),
}

/// The text is not a name that a certificate can be issued for. It does not repeat the text, which
/// a client may have chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
#[error("this is not an IP address or a host name in ASCII form")]
pub struct NameError;

impl LeafName {
    /// Reads a host name or an IP address, without a port.
    ///
    /// - IPv6 may stand in brackets. A zone such as `%eth0` is refused.
    /// - A name outside ASCII must already be in its `xn--` form.
    /// - One final dot is dropped, and letters become lowercase.
    /// - A name whose last part is a number, such as `127.1` or `0x7f.1`, is refused, because
    ///   clients read it as an IPv4 address.
    pub fn parse(text: &str) -> Result<Self, NameError> {
        if let Some(inner) = text.strip_prefix('[') {
            let inner = inner.strip_suffix(']').ok_or(NameError)?;
            return match inner.parse() {
                Ok(address @ IpAddr::V6(_)) => Ok(address.into()),
                _ => Err(NameError),
            };
        }
        if let Ok(address) = text.parse::<IpAddr>() {
            return Ok(address.into());
        }
        // Checks the characters, the 253 and 63 byte limits, empty labels and numeric endings.
        let name = DnsName::try_from(text).map_err(|_| NameError)?;
        Ok(Self(Kind::Host(name.as_ref().to_ascii_lowercase())))
    }

    /// The host name, if this is not an address.
    pub fn host(&self) -> Option<&str> {
        match &self.0 {
            Kind::Host(name) => Some(name),
            Kind::Address(_) => None,
        }
    }

    /// The IP address, if this is one.
    pub const fn address(&self) -> Option<IpAddr> {
        match &self.0 {
            Kind::Host(_) => None,
            Kind::Address(address) => Some(*address),
        }
    }
}

impl From<IpAddr> for LeafName {
    fn from(address: IpAddr) -> Self {
        Self(Kind::Address(address))
    }
}

impl FromStr for LeafName {
    type Err = NameError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

impl fmt::Display for LeafName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Kind::Host(name) => f.write_str(name),
            Kind::Address(address) => address.fmt(f),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

    use proptest::prelude::*;

    use super::LeafName;

    fn longest() -> String {
        let label = "a".repeat(63);
        format!("{label}.{label}.{label}.{}", "a".repeat(61))
    }

    #[test]
    fn accepts_names_in_one_spelling() {
        for (text, expected) in [
            ("example.com", "example.com"),
            ("EXAMPLE.com.", "example.com"),
            ("localhost", "localhost"),
            ("xn--bcher-kva.example", "xn--bcher-kva.example"),
            ("_dmarc.a-b.example", "_dmarc.a-b.example"),
            ("1.example", "1.example"),
            ("127.0.0.1", "127.0.0.1"),
            ("2001:DB8:0::1", "2001:db8::1"),
            ("[::1]", "::1"),
            (&longest(), &longest()),
        ] {
            assert_eq!(LeafName::parse(text).unwrap().to_string(), expected);
        }
    }

    #[test]
    fn refuses_everything_else() {
        let long_label = format!("{}.example", "a".repeat(64));
        let long_name = format!("{}a", longest());
        let huge = "a.".repeat(100_000);
        for text in [
            "",
            ".",
            "..",
            "*",
            "*.example.com",
            "a.*.example",
            "a..b",
            ".a",
            "a.b..",
            "-a.example",
            "a-.example",
            "a b.example",
            " a.example",
            "a.example\n",
            "a.example\0.evil.example",
            "a.example,DNS:b.example",
            "a.example:443",
            "user@a.example",
            "https://a.example",
            "bücher.example",
            "a。example",
            "%61.example",
            "127.1",
            "0x7f.1",
            "a.0x7f",
            "256.1.1.1",
            "127.0.0.01",
            "2130706433",
            "[127.0.0.1]",
            "[::1",
            "::1]",
            "[]",
            "fe80::1%eth0",
            "[fe80::1%1]",
            &long_label,
            &long_name,
            &huge,
        ] {
            assert!(
                LeafName::parse(text).is_err(),
                "accepted {:?}",
                text.get(..40).unwrap_or(text)
            );
        }
    }

    proptest! {
        #[test]
        fn any_text_gives_a_safe_name_or_an_error(text in ".{0,300}") {
            if let Ok(name) = LeafName::parse(&text)
                && let Some(host) = name.host()
            {
                prop_assert!(host.len() <= 253);
                prop_assert!(host.split('.').all(|label| (1..=63).contains(&label.len())));
                let is_plain = host.bytes().all(|byte| {
                    byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-_.".contains(&byte)
                });
                prop_assert!(is_plain);
                prop_assert!(host.parse::<IpAddr>().is_err());
            }
        }

        #[test]
        fn text_close_to_a_name_never_gives_a_wildcard(text in r"[a-zA-Z0-9*._\-\[\]:%]{1,40}") {
            if let Ok(name) = LeafName::parse(&text) {
                prop_assert!(!name.to_string().contains(['*', '[', ']', '%']));
                prop_assert_eq!(LeafName::parse(&name.to_string()), Ok(name));
            }
        }

        #[test]
        fn every_ordinary_name_is_accepted(
            name in "[a-z]([a-z0-9-]{0,20}[a-z0-9])?(\\.[a-z]([a-z0-9-]{0,20}[a-z0-9])?){0,5}"
        ) {
            let parsed = LeafName::parse(&name).unwrap();
            prop_assert_eq!(parsed.host(), Some(name.as_str()));
        }

        #[test]
        fn every_address_round_trips(four in any::<u32>(), six in any::<u128>()) {
            for address in [IpAddr::V4(Ipv4Addr::from(four)), Ipv6Addr::from(six).into()] {
                prop_assert_eq!(
                    LeafName::parse(&address.to_string()).unwrap().address(),
                    Some(address)
                );
            }
        }
    }
}
