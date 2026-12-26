//! Scope rules and decisions.

use std::{fmt, net::IpAddr, str::FromStr};

use rawbyte_core::Timestamp;
use serde::Serialize;
use thiserror::Error;

use crate::{
    address::{SpecialRange, carried_ipv4, special_range},
    host::{Host, HostError},
    hours::TestingHours,
    path::PathPrefix,
    policy::{RequiredHeader, TestKind},
    target::{Scheme, Target, parse_port},
};

/// Longest accepted rule text.
const MAX_RULE: usize = 2048;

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

/// A rule with a path cannot choose settings for a connection, which carries every path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
#[error("remove the path from this rule, because one connection carries every path")]
pub struct RuleHasPath;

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
        match (self, host.name(), host.ip()) {
            (Self::Exact(name), Some(domain), _) => name == domain,
            (Self::Below(name), Some(domain), _) => domain
                .strip_suffix(name.as_str())
                .is_some_and(|rest| rest.len() > 1 && rest.ends_with('.')),
            (Self::Range { .. }, _, Some(address)) => self.contains(address),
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

    /// Whether the rule is about a part of a server only.
    pub const fn has_path(&self) -> bool {
        self.path.is_some()
    }

    /// Whether a connection to this target is meant by the rule, read like an inclusion. This says
    /// nothing about the scope. It is for settings that a person writes for some hosts.
    pub fn covers(&self, target: &Target) -> bool {
        self.includes(target, None)
    }

    /// What this rule opens as an inclusion, in words for a person.
    ///
    /// The path itself is not repeated, because it can be long and stands in [`Rule::text`].
    ///
    /// # Examples
    ///
    /// ```
    /// use rawbyte_gate::Rule;
    ///
    /// let rule: Rule = "https://*.example.com".parse()?;
    /// assert_eq!(
    ///     rule.reach(),
    ///     "every name below example.com, but not example.com itself; https on port 443; every path"
    /// );
    /// # Ok::<(), rawbyte_gate::RuleError>(())
    /// ```
    pub fn reach(&self) -> String {
        let hosts = match &self.host {
            HostPattern::Exact(name) => format!("only {name}"),
            HostPattern::Below(name) => {
                format!("every name below {name}, but not {name} itself")
            }
            HostPattern::Range { first, last } if first == last => format!("only {first}"),
            HostPattern::Range { first, last } => format!("every address from {first} to {last}"),
        };
        let ports = match self.ports {
            None => "every port".to_owned(),
            Some((first, last)) if first == last => format!("port {first}"),
            Some((first, last)) => format!("ports {first} to {last}"),
        };
        let protocol = match (self.scheme, &self.path) {
            // The gate cannot see the paths of a raw connection.
            (Some(Scheme::Tcp), Some(_)) => {
                return "nothing, because raw connections have no path".to_owned();
            }
            (Some(Scheme::Tcp), None) => "raw connections",
            (Some(Scheme::Http), _) => "http",
            (Some(Scheme::Https), _) => "https",
            (None, Some(_)) => "http and https",
            (None, None) => "any protocol",
        };
        let paths = if self.path.is_some() {
            "only the path in the rule and below it"
        } else {
            "every path"
        };
        format!("{hosts}; {protocol} on {ports}; {paths}")
    }

    fn covers_port(&self, port: u16) -> bool {
        self.ports
            .is_none_or(|(first, last)| (first..=last).contains(&port))
    }

    fn covers_protocol(&self, target: &Target) -> bool {
        self.scheme.is_none_or(|expected| expected == target.scheme)
            && self.covers_port(target.port)
    }

    /// Whether this inclusion covers a target. Without a request path, a path rule is accepted for
    /// HTTP, because each request is checked later. It never covers a raw connection, whose
    /// requests the gate cannot see.
    fn includes(&self, target: &Target, path: Option<&str>) -> bool {
        self.host.matches(&target.host)
            && self.covers_protocol(target)
            && match (&self.path, path) {
                (Some(_), _) if target.scheme == Scheme::Tcp => false,
                (Some(prefix), Some(path)) => prefix.includes(path),
                _ => true,
            }
    }

    /// Whether this exclusion covers a target, or an address its name resolved to.
    ///
    /// SECURITY: the scheme is ignored. It is only what the caller says it will speak, and a tool
    /// could open a raw connection to an excluded HTTPS port. For the same reason a path exclusion
    /// covers raw connections as a whole.
    fn excludes(&self, target: &Target, address: Option<IpAddr>, path: Option<&str>) -> bool {
        let host = match address {
            None => {
                self.host.matches(&target.host)
                    || target.host.ip().is_some_and(|ip| self.reaches(ip))
            }
            Some(address) => self.reaches(address),
        };
        host && self.covers_port(target.port)
            && match (&self.path, path) {
                (None, _) => true,
                (Some(_), _) if target.scheme == Scheme::Tcp => true,
                (Some(prefix), Some(path)) => prefix.excludes(path),
                (Some(_), None) => false,
            }
    }

    /// Whether the address, or the IPv4 address it stands for, is in this rule's range.
    fn reaches(&self, address: IpAddr) -> bool {
        self.host.contains(address)
            || match address {
                IpAddr::V6(address) => {
                    carried_ipv4(address).is_some_and(|inside| self.host.contains(inside.into()))
                }
                IpAddr::V4(_) => false,
            }
    }

    /// Whether this rule names a special address on purpose: its whole range is of that kind.
    /// `0.0.0.0/0` contains this machine but does not name it.
    fn names_special(&self, target: &Target, address: IpAddr, range: SpecialRange) -> bool {
        let HostPattern::Range { first, last } = self.host else {
            return false;
        };
        self.host.contains(address)
            && self.covers_protocol(target)
            && special_range(first) == Some(range)
            && special_range(last) == Some(range)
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
            Some((scheme, rest)) => (Some(Scheme::parse(scheme).ok_or(RuleError::Scheme)?), rest),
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
        // A single label would open a whole top-level domain.
        return match Host::parse(base)?.name() {
            Some(name) if name.contains('.') => Ok((HostPattern::Below(name.to_owned()), rest)),
            _ => Err(RuleError::Wildcard),
        };
    }
    let host = Host::parse(host)?;
    let Some(address) = host.ip() else {
        return Ok((HostPattern::Exact(host.to_string()), rest));
    };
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
    let port = |text: &str| parse_port(text).ok_or(RuleError::Port);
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
    /// The program does not allow testing at this time.
    #[error("the program does not allow testing at this time")]
    OutsideHours,
    /// The program bans this kind of test.
    #[error("the program bans {kind}")]
    BannedKind {
        /// What the tool was doing.
        kind: TestKind,
    },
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
    hours: Option<TestingHours>,
    banned: Vec<TestKind>,
    headers: Vec<RequiredHeader>,
}

impl Scope {
    /// Creates a scope from confirmed rules.
    pub const fn new(include: Vec<Rule>, exclude: Vec<Rule>, expires: Option<Timestamp>) -> Self {
        Self {
            include,
            exclude,
            expires,
            hours: None,
            banned: Vec::new(),
            headers: Vec::new(),
        }
    }

    /// Allows testing only during these hours.
    #[must_use]
    pub fn with_hours(mut self, hours: TestingHours) -> Self {
        self.hours = Some(hours);
        self
    }

    /// Bans these kinds of test.
    #[must_use]
    pub fn with_banned(mut self, kinds: impl IntoIterator<Item = TestKind>) -> Self {
        self.banned.extend(kinds);
        self
    }

    /// Adds these headers to every request in scope.
    #[must_use]
    pub fn with_headers(mut self, headers: impl IntoIterator<Item = RequiredHeader>) -> Self {
        self.headers.extend(headers);
        self
    }

    pub(crate) fn headers(&self) -> &[RequiredHeader] {
        &self.headers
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
        self.check_address_for(target, address, None)
    }

    pub(crate) fn check_address_for(
        &self,
        target: &Target,
        address: IpAddr,
        path: Option<&str>,
    ) -> Result<(), Block> {
        let address = address.to_canonical();
        self.check_exclusions(target, Some(address), path)?;
        match special_range(address) {
            Some(range)
                if !self
                    .include
                    .iter()
                    .any(|rule| rule.names_special(target, address, range)) =>
            {
                Err(Block::SpecialAddress { address, range })
            }
            _ => Ok(()),
        }
    }

    /// Checks the end date. A clock that cannot be read counts as expired.
    pub(crate) fn check_expiry(&self, now: Timestamp) -> Result<(), Block> {
        let unknown = now.as_millis() <= 0;
        if self
            .expires
            .is_some_and(|expires| unknown || now >= expires)
        {
            return Err(Block::Expired);
        }
        Ok(())
    }

    pub(crate) fn check_hours(&self, now: Timestamp) -> Result<(), Block> {
        let closed = |hours: &TestingHours| now.as_millis() <= 0 || !hours.is_open(now);
        if self.hours.as_ref().is_some_and(closed) {
            return Err(Block::OutsideHours);
        }
        Ok(())
    }

    pub(crate) fn check_exclusions(
        &self,
        target: &Target,
        address: Option<IpAddr>,
        path: Option<&str>,
    ) -> Result<(), Block> {
        let rule = self
            .exclude
            .iter()
            .find(|rule| rule.excludes(target, address, path));
        rule.map_or(Ok(()), |rule| {
            Err(Block::Excluded {
                rule: rule.text.clone(),
            })
        })
    }

    /// Returns the text of the rule that includes the target.
    pub(crate) fn check_inclusions(
        &self,
        target: &Target,
        path: Option<&str>,
    ) -> Result<&str, Block> {
        self.include
            .iter()
            .find(|rule| rule.includes(target, path))
            .map(Rule::text)
            .ok_or(Block::NotIncluded)
    }

    pub(crate) fn check_kind(&self, kind: TestKind) -> Result<(), Block> {
        if self.banned.contains(&kind) {
            return Err(Block::BannedKind { kind });
        }
        Ok(())
    }

    /// Runs every check that needs no name lookup.
    pub(crate) fn check(
        &self,
        target: &Target,
        path: Option<&str>,
        kind: TestKind,
        now: Timestamp,
    ) -> Result<(), Block> {
        self.decide(target, path, now).into_result()?;
        self.check_kind(kind)
    }

    /// The earliest time at which something allowed now could become blocked without a new scope.
    pub(crate) fn next_check(&self, now: Timestamp) -> Option<Timestamp> {
        let expires = self.expires.filter(|&expires| expires > now);
        let hours = self.hours.is_some().then(|| TestingHours::next_check(now));
        expires.into_iter().chain(hours).min()
    }

    fn decide(&self, target: &Target, path: Option<&str>, now: Timestamp) -> Decision {
        let checked = self
            .check_expiry(now)
            .and_then(|()| self.check_hours(now))
            .and_then(|()| self.check_exclusions(target, None, path))
            .and_then(|()| self.check_inclusions(target, path));
        match checked {
            Ok(rule) => Decision::Allowed {
                rule: rule.to_owned(),
            },
            Err(block) => Decision::Blocked(block),
        }
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use rawbyte_core::Timestamp;

    use super::{Block, Decision, Rule, RuleError, Scheme, Scope, Target};
    use crate::{Day, Host, TestKind, TestingHours, Window, address::SpecialRange};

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
    fn a_wide_range_does_not_name_the_special_addresses_inside_it() {
        let wide = scope(&["0.0.0.0/0", "[::]/0", "169.254.0.0/16"], &[]);
        let target = https("a.test");
        for address in ["127.0.0.1", "10.0.0.5", "169.254.169.254", "::1", "fd00::1"] {
            assert!(
                wide.check_address(&target, address.parse().unwrap())
                    .is_err(),
                "{address}"
            );
        }
        let named = scope(&["169.254.169.254", "10.0.0.0/8"], &[]);
        for address in ["169.254.169.254", "10.9.9.9"] {
            assert_eq!(
                named.check_address(&target, address.parse().unwrap()),
                Ok(())
            );
        }
    }

    #[test]
    fn an_excluded_address_is_blocked_inside_ipv6() {
        let scope = scope(&["a.test", "[64:ff9b::]/96"], &["8.8.8.8"]);
        for address in ["64:ff9b::8.8.8.8", "2002:808:808::1", "::ffff:8.8.8.8"] {
            assert!(
                scope
                    .check_address(&https("a.test"), address.parse().unwrap())
                    .is_err(),
                "{address}"
            );
        }
        assert!(!allows(&scope, &https("[64:ff9b::8.8.8.8]")));
        assert!(allows(&scope, &https("[64:ff9b::8.8.4.4]")));
    }

    #[test]
    fn naming_another_protocol_does_not_avoid_an_exclusion() {
        let scope = scope(
            &["a.test", "b.test/api"],
            &["https://a.test", "a.test:81/x"],
        );
        let target = |scheme, host, port| Target {
            scheme,
            host: Host::parse(host).unwrap(),
            port,
        };
        for scheme in [Scheme::Http, Scheme::Https, Scheme::Tcp] {
            assert!(!allows(&scope, &target(scheme, "a.test", 443)));
        }
        assert!(allows(&scope, &target(Scheme::Tcp, "a.test", 22)));
        // The gate cannot see paths inside a raw connection, so a path rule cannot be kept.
        assert!(!allows(&scope, &target(Scheme::Tcp, "a.test", 81)));
        assert!(!allows(&scope, &target(Scheme::Tcp, "b.test", 80)));
        assert!(allows(&scope, &target(Scheme::Http, "a.test", 81)));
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
    fn a_clock_that_cannot_be_read_counts_as_expired() {
        let rule = "a.test".parse().unwrap();
        let scope = Scope::new(vec![rule], vec![], Some(NOW));
        assert_eq!(
            scope.check_connection(&https("a.test"), Timestamp::from_millis(0)),
            Decision::Blocked(Block::Expired)
        );
    }

    #[test]
    fn hours_and_banned_kinds_block() {
        let window = Window::new(Day::Friday, (9, 0), (17, 0)).unwrap();
        let hours = TestingHours::new("UTC", vec![window]).unwrap();
        let scope = scope(&["a.test"], &[])
            .with_hours(hours)
            .with_banned([TestKind::Load, TestKind::BruteForce]);
        // January 2, 1970 was a Friday.
        let hour = |hour: i64| Timestamp::from_millis((24 + hour) * 3_600_000);
        let check = |kind, hour| scope.check(&https("a.test"), None, kind, hour);
        assert_eq!(check(TestKind::Scan, hour(10)), Ok(()));
        assert_eq!(check(TestKind::Scan, hour(18)), Err(Block::OutsideHours));
        assert_eq!(
            check(TestKind::Load, hour(10)),
            Err(Block::BannedKind {
                kind: TestKind::Load
            })
        );
        assert_eq!(
            scope.next_check(hour(10)),
            Some(hour(10).saturating_add(std::time::Duration::from_secs(60)))
        );
    }

    #[test]
    fn a_path_rule_on_an_address_also_covers_names_that_resolve_to_it() {
        let scope = scope(&["a.test"], &["8.8.8.8/admin"]);
        let check =
            |path| scope.check_address_for(&https("a.test"), [8, 8, 8, 8].into(), Some(path));
        assert!(check("/admin").is_err());
        assert_eq!(check("/public"), Ok(()));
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
    fn a_rule_describes_what_it_opens() {
        for (rule, expected) in [
            (
                "*.example.com",
                "every name below example.com, but not example.com itself; any protocol on every port; every path",
            ),
            (
                "https://API.example.com./v2",
                "only api.example.com; https on port 443; only the path in the rule and below it",
            ),
            (
                "ws://example.com",
                "only example.com; http on port 80; every path",
            ),
            (
                "10.0.0.0/24:8000-8100",
                "every address from 10.0.0.0 to 10.0.0.255; any protocol on ports 8000 to 8100; every path",
            ),
            ("[::1]:22", "only ::1; any protocol on port 22; every path"),
            (
                "example.com/a",
                "only example.com; http and https on every port; only the path in the rule and below it",
            ),
            (
                "tcp://db.example.com",
                "only db.example.com; raw connections on every port; every path",
            ),
            (
                "tcp://db.example.com/x",
                "nothing, because raw connections have no path",
            ),
        ] {
            assert_eq!(rule.parse::<Rule>().unwrap().reach(), expected, "{rule}");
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
