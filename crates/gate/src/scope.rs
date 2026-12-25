//! Scope rules and decisions.

use std::{fmt, net::IpAddr, str::FromStr};

use rawbyte_core::Timestamp;
use serde::Serialize;
use thiserror::Error;

use crate::{
    address::{SpecialRange, special_range},
    host::{Host, HostError},
    path::PathPrefix,
};

/// Longest accepted rule text.
const MAX_RULE: usize = 2048;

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
    const fn default_port(self) -> Option<u16> {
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

/// Why a scope rule was refused. Unclear rules are never guessed at.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum RuleError {
    /// The rule has no text.
    #[error("the rule is empty")]
    Empty,
    /// The rule is longer than any real one.
    #[error("the rule is too long")]
    TooLong,
    /// A character is not allowed in a rule.
    #[error("remove spaces, control characters, `@`, `\\`, `?` and `#`")]
    Character,
    /// The scheme is unknown.
    #[error("use http, https, ws, wss or tcp")]
    Scheme,
    /// The wildcard is somewhere other than the first label, or covers too much.
    #[error("use a wildcard only as the first part of a name, such as `*.example.com`")]
    Wildcard,
    /// The port or port range is wrong.
    #[error("use a port from 1 to 65535, or a range such as `8000-8100`")]
    Port,
    /// The address range is wrong.
    #[error("use a range such as `10.0.0.0/24` whose address is the start of the range")]
    Range,
    /// The path has more than one reading.
    #[error("use a plain path without encoding, dots or repeated slashes")]
    Path,
    /// The host is wrong.
    #[error(transparent)]
    Host(#[from] HostError),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum HostPattern {
    Exact(String),
    /// Any depth below the name, but not the name itself.
    Below(String),
    Range {
        first: IpAddr,
        last: IpAddr,
    },
}

impl HostPattern {
    fn matches(&self, host: &Host) -> bool {
        match (self, host) {
            (Self::Exact(name), Host::Domain(domain)) => name == domain,
            (Self::Below(name), Host::Domain(domain)) => domain
                .strip_suffix(name.as_str())
                .is_some_and(|rest| rest.len() > 1 && rest.ends_with('.')),
            (Self::Range { .. }, Host::Ip(address)) => self.contains(*address),
            _ => false,
        }
    }

    fn contains(&self, address: IpAddr) -> bool {
        match (self, address.to_canonical()) {
            (
                Self::Range {
                    first: IpAddr::V4(first),
                    last: IpAddr::V4(last),
                },
                IpAddr::V4(address),
            ) => (*first..=*last).contains(&address),
            (
                Self::Range {
                    first: IpAddr::V6(first),
                    last: IpAddr::V6(last),
                },
                IpAddr::V6(address),
            ) => (*first..=*last).contains(&address),
            _ => false,
        }
    }
}

/// One scope rule.
///
/// The text form is `[scheme://]host[:port][/path]`. Leaving out scheme and port allows any. With
/// a scheme but no port, only its standard port matches, as in a URL.
///
/// # Examples
///
/// ```
/// use rawbyte_gate::Rule;
///
/// for text in ["example.com", "*.example.com", "https://api.example.com/v2", "10.0.0.0/24:8080"] {
///     assert!(text.parse::<Rule>().is_ok());
/// }
/// assert!("*".parse::<Rule>().is_err());
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    text: String,
    scheme: Option<Scheme>,
    host: HostPattern,
    ports: Option<(u16, u16)>,
    path: Option<PathPrefix>,
}

impl Rule {
    /// The rule as written.
    pub fn text(&self) -> &str {
        &self.text
    }

    fn covers_port(&self, scheme: Scheme, port: u16) -> bool {
        self.scheme.is_none_or(|expected| expected == scheme)
            && self
                .ports
                .is_none_or(|(first, last)| (first..=last).contains(&port))
    }

    fn covers_target(&self, target: &Target) -> bool {
        self.host.matches(&target.host) && self.covers_port(target.scheme, target.port)
    }

    fn covers_address(&self, target: &Target, address: IpAddr) -> bool {
        self.host.contains(address) && self.covers_port(target.scheme, target.port)
    }
}

impl fmt::Display for Rule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

impl FromStr for Rule {
    type Err = RuleError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let text = text.trim();
        if text.is_empty() {
            return Err(RuleError::Empty);
        }
        if text.len() > MAX_RULE {
            return Err(RuleError::TooLong);
        }
        if text
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || "@\\?#".contains(c))
        {
            return Err(RuleError::Character);
        }
        let (scheme, rest) = match text.split_once("://") {
            Some((scheme, rest)) => (Some(parse_scheme(scheme)?), rest),
            None => (None, text),
        };
        let (host, rest) = parse_host(rest)?;
        let (ports, rest) = parse_ports(rest)?;
        let path = match rest {
            "" | "/" => None,
            path => Some(PathPrefix::parse(path).ok_or(RuleError::Path)?),
        };
        let standard = scheme.and_then(Scheme::default_port).map(|p| (p, p));
        Ok(Self {
            text: text.to_owned(),
            scheme,
            host,
            ports: ports.or(standard),
            path,
        })
    }
}

fn parse_scheme(text: &str) -> Result<Scheme, RuleError> {
    match text.to_ascii_lowercase().as_str() {
        "http" | "ws" => Ok(Scheme::Http),
        "https" | "wss" => Ok(Scheme::Https),
        "tcp" => Ok(Scheme::Tcp),
        _ => Err(RuleError::Scheme),
    }
}

fn parse_host(text: &str) -> Result<(HostPattern, &str), RuleError> {
    let end = if text.starts_with('[') {
        text.find(']').ok_or(HostError::Invalid)?.saturating_add(1)
    } else {
        text.find([':', '/']).unwrap_or(text.len())
    };
    let (host, rest) = text.split_at_checked(end).ok_or(HostError::Invalid)?;

    if host.contains('*') {
        let base = host.strip_prefix("*.").ok_or(RuleError::Wildcard)?;
        if base.contains('*') {
            return Err(RuleError::Wildcard);
        }
        return match Host::parse(base)? {
            // A single label would open a whole top-level domain.
            Host::Domain(name) if name.contains('.') => Ok((HostPattern::Below(name), rest)),
            _ => Err(RuleError::Wildcard),
        };
    }
    match Host::parse(host)? {
        Host::Domain(name) => Ok((HostPattern::Exact(name), rest)),
        Host::Ip(address) => {
            // After an address, `/24` is a range and not a path.
            let (prefix, rest) = match rest.strip_prefix('/') {
                Some(after) if after.starts_with(|c: char| c.is_ascii_digit()) => {
                    let end = after.find([':', '/']).unwrap_or(after.len());
                    let (bits, rest) = after.split_at_checked(end).ok_or(RuleError::Range)?;
                    (Some(bits.parse().map_err(|_| RuleError::Range)?), rest)
                }
                _ => (None, rest),
            };
            Ok((address_range(address, prefix)?, rest))
        }
    }
}

fn address_range(address: IpAddr, prefix: Option<u32>) -> Result<HostPattern, RuleError> {
    let last = match (address, prefix) {
        (_, None) => address,
        (IpAddr::V4(address), Some(prefix @ 0..=32)) => {
            let mask = u32::MAX.checked_shr(prefix).unwrap_or(0);
            let bits = u32::from(address);
            if bits & mask != 0 {
                return Err(RuleError::Range);
            }
            IpAddr::V4((bits | mask).into())
        }
        (IpAddr::V6(address), Some(prefix @ 0..=128)) => {
            let mask = u128::MAX.checked_shr(prefix).unwrap_or(0);
            let bits = u128::from(address);
            if bits & mask != 0 {
                return Err(RuleError::Range);
            }
            IpAddr::V6((bits | mask).into())
        }
        _ => return Err(RuleError::Range),
    };
    Ok(HostPattern::Range {
        first: address,
        last,
    })
}

type Ports = Option<(u16, u16)>;

fn parse_ports(text: &str) -> Result<(Ports, &str), RuleError> {
    let Some(text) = text.strip_prefix(':') else {
        return Ok((None, text));
    };
    let end = text.find('/').unwrap_or(text.len());
    let (ports, rest) = text.split_at_checked(end).ok_or(RuleError::Port)?;
    let port = |text: &str| match text.parse::<u16>() {
        Ok(port) if port > 0 && text.bytes().all(|b| b.is_ascii_digit()) => Ok(port),
        _ => Err(RuleError::Port),
    };
    let (first, last) = match ports.split_once('-') {
        Some((first, last)) => (port(first)?, port(last)?),
        None => (port(ports)?, port(ports)?),
    };
    if first > last {
        return Err(RuleError::Port);
    }
    Ok((Some((first, last)), rest))
}

/// Why traffic was blocked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Error)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum Block {
    /// An exclusion matched. Exclusions always win.
    #[error("excluded by the rule `{rule}`")]
    Excluded {
        /// The rule as written.
        rule: String,
    },
    /// No rule includes the target.
    #[error("no scope rule includes this target")]
    NotIncluded,
    /// The scope has passed its end date.
    #[error("the scope has expired")]
    Expired,
    /// The address is special and no rule names it.
    #[error("{address} is a {range} address, which needs its own scope rule")]
    SpecialAddress {
        /// Resolved address.
        address: IpAddr,
        /// Which range it is in.
        range: SpecialRange,
    },
}

/// The result of a scope check, with the rule that decided it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum Decision {
    /// Allowed by this rule.
    Allowed {
        /// The rule as written.
        rule: String,
    },
    /// Blocked.
    Blocked(Block),
}

impl Decision {
    /// Turns a block into an error.
    pub fn into_result(self) -> Result<(), Block> {
        match self {
            Self::Allowed { .. } => Ok(()),
            Self::Blocked(block) => Err(block),
        }
    }
}

/// Everything a person has confirmed may be tested. An empty scope allows nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scope {
    include: Vec<Rule>,
    exclude: Vec<Rule>,
    expires: Option<Timestamp>,
}

impl Scope {
    /// Creates a scope from confirmed rules.
    pub const fn new(include: Vec<Rule>, exclude: Vec<Rule>, expires: Option<Timestamp>) -> Self {
        Self {
            include,
            exclude,
            expires,
        }
    }

    /// Checks whether a connection may be opened.
    ///
    /// Rules with a path cannot be judged yet, because one connection carries many requests. An
    /// inclusion with a path allows the connection, and [`Scope::check_request`] must then run for
    /// every request on it.
    pub fn check_connection(&self, target: &Target, now: Timestamp) -> Decision {
        self.decide(target, None, now)
    }

    /// Checks one request, including its path. Run it again for every redirect.
    pub fn check_request(&self, target: &Target, path: &str, now: Timestamp) -> Decision {
        self.decide(target, Some(path), now)
    }

    /// Checks an address that a name resolved to.
    ///
    /// An excluded address is blocked even when its name is included. A special address needs a
    /// rule that names the address, so a domain rule can never open the user's own network.
    pub fn check_address(&self, target: &Target, address: IpAddr) -> Result<(), Block> {
        let address = address.to_canonical();
        if let Some(rule) = self
            .exclude
            .iter()
            .find(|rule| rule.path.is_none() && rule.covers_address(target, address))
        {
            return Err(Block::Excluded {
                rule: rule.text.clone(),
            });
        }
        match special_range(address) {
            Some(range)
                if !self
                    .include
                    .iter()
                    .any(|rule| rule.covers_address(target, address)) =>
            {
                Err(Block::SpecialAddress { address, range })
            }
            _ => Ok(()),
        }
    }

    fn decide(&self, target: &Target, path: Option<&str>, now: Timestamp) -> Decision {
        if self.expires.is_some_and(|expires| now >= expires) {
            return Decision::Blocked(Block::Expired);
        }
        let excluded = self.exclude.iter().find(|rule| {
            rule.covers_target(target)
                && match (&rule.path, path) {
                    (None, _) => true,
                    (Some(prefix), Some(path)) => prefix.excludes(path),
                    (Some(_), None) => false,
                }
        });
        if let Some(rule) = excluded {
            return Decision::Blocked(Block::Excluded {
                rule: rule.text.clone(),
            });
        }
        let included = self.include.iter().find(|rule| {
            rule.covers_target(target)
                && match (&rule.path, path) {
                    (Some(prefix), Some(path)) => prefix.includes(path),
                    _ => true,
                }
        });
        included.map_or(Decision::Blocked(Block::NotIncluded), |rule| {
            Decision::Allowed {
                rule: rule.text.clone(),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use rawbyte_core::Timestamp;

    use super::{Block, Decision, Rule, RuleError, Scheme, Scope, Target};
    use crate::{Host, address::SpecialRange};

    const NOW: Timestamp = Timestamp::from_millis(1_000);

    fn scope(include: &[&str], exclude: &[&str]) -> Scope {
        let rules = |list: &[&str]| list.iter().map(|r| r.parse().unwrap()).collect();
        Scope::new(rules(include), rules(exclude), None)
    }

    fn https(host: &str) -> Target {
        Target {
            scheme: Scheme::Https,
            host: Host::parse(host).unwrap(),
            port: 443,
        }
    }

    fn allows(scope: &Scope, target: &Target) -> bool {
        matches!(
            scope.check_connection(target, NOW),
            Decision::Allowed { .. }
        )
    }

    #[test]
    fn an_empty_scope_allows_nothing() {
        assert!(!allows(&Scope::default(), &https("example.com")));
    }

    #[test]
    fn exclusions_win_and_name_their_rule() {
        let scope = scope(&["*.example.com"], &["admin.example.com"]);
        assert!(allows(&scope, &https("api.example.com")));
        assert_eq!(
            scope.check_connection(&https("ADMIN.example.com."), NOW),
            Decision::Blocked(Block::Excluded {
                rule: "admin.example.com".into()
            })
        );
    }

    #[test]
    fn wildcards_cover_every_depth_but_not_the_parent_or_lookalikes() {
        let scope = scope(&["*.example.com"], &[]);
        assert!(allows(&scope, &https("a.example.com")));
        assert!(allows(&scope, &https("a.b.example.com")));
        for host in [
            "example.com",
            "notexample.com",
            "example.com.other.test",
            "a.example.com.other.test",
            "xexample.com",
        ] {
            assert!(!allows(&scope, &https(host)), "{host}");
        }
    }

    #[test]
    fn scheme_and_port_limit_a_rule() {
        let scope = scope(&["https://a.test", "b.test:8000-8010", "c.test"], &[]);
        let target = |scheme, host: &str, port| Target {
            scheme,
            host: Host::parse(host).unwrap(),
            port,
        };
        assert!(allows(&scope, &target(Scheme::Https, "a.test", 443)));
        assert!(!allows(&scope, &target(Scheme::Https, "a.test", 8443)));
        assert!(!allows(&scope, &target(Scheme::Http, "a.test", 443)));
        assert!(allows(&scope, &target(Scheme::Http, "b.test", 8010)));
        assert!(!allows(&scope, &target(Scheme::Http, "b.test", 8011)));
        assert!(allows(&scope, &target(Scheme::Tcp, "c.test", 1)));
    }

    #[test]
    fn paths_are_checked_for_each_request() {
        let scope = scope(&["a.test/api"], &["a.test/api/admin"]);
        let target = https("a.test");
        assert!(allows(&scope, &target));
        let check = |path| scope.check_request(&target, path, NOW).into_result();
        assert_eq!(check("/api/users"), Ok(()));
        assert_eq!(check("/other"), Err(Block::NotIncluded));
        assert_eq!(check("/api/../other"), Err(Block::NotIncluded));
        assert!(matches!(check("/api/%61dmin"), Err(Block::Excluded { .. })));
    }

    #[test]
    fn a_domain_rule_never_opens_a_special_address() {
        let named = scope(&["a.test"], &[]);
        let target = https("a.test");
        assert_eq!(
            named.check_address(&target, [10, 0, 0, 5].into()),
            Err(Block::SpecialAddress {
                address: [10, 0, 0, 5].into(),
                range: SpecialRange::Private
            })
        );
        assert_eq!(named.check_address(&target, [8, 8, 8, 8].into()), Ok(()));
        let both = scope(&["a.test", "10.0.0.0/24"], &["10.0.0.9"]);
        assert_eq!(both.check_address(&target, [10, 0, 0, 5].into()), Ok(()));
        assert!(both.check_address(&target, [10, 0, 0, 9].into()).is_err());
        assert!(both.check_address(&target, [10, 0, 1, 5].into()).is_err());
    }

    #[test]
    fn an_expired_scope_allows_nothing() {
        let rule = "a.test".parse().unwrap();
        let scope = Scope::new(vec![rule], vec![], Some(NOW));
        assert_eq!(
            scope.check_connection(&https("a.test"), NOW),
            Decision::Blocked(Block::Expired)
        );
        assert!(matches!(
            scope.check_connection(&https("a.test"), Timestamp::from_millis(999)),
            Decision::Allowed { .. }
        ));
    }

    #[test]
    fn unclear_rules_are_refused() {
        for (text, error) in [
            ("", RuleError::Empty),
            ("*", RuleError::Wildcard),
            ("*.com", RuleError::Wildcard),
            ("a.*.com", RuleError::Wildcard),
            ("*.*.example.com", RuleError::Wildcard),
            ("ex*mple.com", RuleError::Wildcard),
            ("ftp://a.test", RuleError::Scheme),
            ("user@a.test", RuleError::Character),
            ("a.test b.test", RuleError::Character),
            ("a.test\\b", RuleError::Character),
            ("a.test:0", RuleError::Port),
            ("a.test:70000", RuleError::Port),
            ("a.test:90-80", RuleError::Port),
            ("a.test:+80", RuleError::Port),
            ("a.test:", RuleError::Port),
            ("10.0.0.1/8", RuleError::Range),
            ("10.0.0.0/33", RuleError::Range),
            ("a.test/x/../y", RuleError::Path),
        ] {
            assert_eq!(text.parse::<Rule>(), Err(error), "{text:?}");
        }
    }

    #[test]
    fn ranges_work_for_both_address_families() {
        let scope = scope(
            &["192.0.2.0/30:443", "[2001:db8::]/32", "0.0.0.0/0:22"],
            &[],
        );
        assert!(allows(&scope, &https("192.0.2.3")));
        assert!(!allows(&scope, &https("192.0.2.4")));
        assert!(allows(&scope, &https("[2001:db8:ffff::1]")));
        assert!(!allows(&scope, &https("[2001:db9::1]")));
    }

    proptest! {
        #[test]
        fn parsing_never_panics(text in "\\PC{0,80}") {
            let _ = text.parse::<Rule>();
        }

        #[test]
        fn only_real_subdomains_match(host in "[a-z0-9.-]{1,40}") {
            let scope = scope(&["*.example.com"], &[]);
            if let Ok(parsed) = Host::parse(&host) {
                let target = Target { scheme: Scheme::Https, host: parsed.clone(), port: 443 };
                prop_assert_eq!(allows(&scope, &target), parsed.to_string().ends_with(".example.com"));
            }
        }

        #[test]
        fn an_excluded_host_is_never_allowed(label in "[a-z][a-z0-9]{0,10}", upper: bool, dot: bool) {
            let name = format!("{label}.example.com");
            let scope = scope(&["*.example.com", "example.com"], &[&name]);
            let mut host = if upper { name.to_uppercase() } else { name };
            if dot { host.push('.'); }
            prop_assert!(!allows(&scope, &https(&host)));
        }
    }
}
