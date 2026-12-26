//! What a person should notice about a scope rule, read from its text.
//!
//! IMPORTANT: this only warns. The gate has its own strict parser, says what a rule opens and
//! decides alone what may be contacted.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use super::Caution;
use crate::text::has_odd_letters;

/// Services where anybody can get a name, so names below them have unrelated owners.
const SHARED_HOSTS: &[&str] = &[
    "amazonaws.com",
    "appspot.com",
    "azureedge.net",
    "azurewebsites.net",
    "blogspot.com",
    "cloudfront.net",
    "firebaseapp.com",
    "fly.dev",
    "github.io",
    "gitlab.io",
    "herokuapp.com",
    "myshopify.com",
    "netlify.app",
    "ngrok.io",
    "onrender.com",
    "pages.dev",
    "vercel.app",
    "web.app",
    "windows.net",
    "workers.dev",
];

/// Endings that only exist inside private networks.
const PRIVATE_ENDINGS: &[&str] = &[
    "localhost",
    "local",
    "internal",
    "intranet",
    "lan",
    "home",
    "corp",
    "home.arpa",
];

struct Parts<'a> {
    wildcard: bool,
    /// Name or address, without the wildcard.
    host: String,
    /// Length of an address range.
    prefix: Option<&'a str>,
}

fn split(rule: &str) -> Option<Parts<'_>> {
    let rule = rule.trim();
    let rest = rule.split_once("://").map_or(rule, |(_, rest)| rest);
    let (host, rest) = if let Some(inside) = rest.strip_prefix('[') {
        inside.split_once(']')?
    } else {
        rest.split_at_checked(rest.find([':', '/']).unwrap_or(rest.len()))?
    };
    let (wildcard, host) = match host.strip_prefix("*.") {
        Some(base) => (true, base),
        None => (host.contains('*'), host),
    };
    let host = host.trim_end_matches('.').to_lowercase();
    if host.is_empty() {
        return None;
    }
    let prefix = rest
        .strip_prefix('/')
        .filter(|after| after.starts_with(|c: char| c.is_ascii_digit()))
        .filter(|_| host.parse::<IpAddr>().is_ok())
        .and_then(|after| after.split([':', '/']).next());
    Some(Parts {
        wildcard,
        host,
        prefix,
    })
}

/// Everything about a new rule that a person should notice.
pub(super) fn cautions(rule: &str, existing: &[String]) -> Vec<Caution> {
    let Some(parts) = split(rule) else {
        return Vec::new();
    };
    let address = parts.host.parse::<IpAddr>().ok();
    let known: Vec<_> = existing
        .iter()
        .filter_map(|rule| Some(split(rule)?.host))
        .collect();
    let is_range = parts.prefix.is_some_and(|bits| {
        bits != match address {
            Some(IpAddr::V6(_)) => "128",
            _ => "32",
        }
    });
    let unrelated = !known.is_empty() && !known.iter().any(|other| related(&parts.host, other));
    let lookalike = has_odd_letters(&parts.host)
        || parts.host.split('.').any(|label| label.starts_with("xn--"))
        || (unrelated && known.iter().any(|other| imitates(&parts.host, other)));
    let shared = SHARED_HOSTS
        .iter()
        .any(|shared| parts.host == *shared || (parts.wildcard && is_below(&parts.host, shared)));
    [
        (parts.wildcard, Caution::Wildcard),
        (is_range, Caution::AddressRange),
        (
            address.map_or_else(
                || is_private_name(&parts.host),
                |address| reaches_private(address, parts.prefix),
            ),
            Caution::PrivateAddress,
        ),
        (shared, Caution::SharedHost),
        (unrelated, Caution::UnrelatedDomain),
        (lookalike, Caution::LookalikeName),
    ]
    .into_iter()
    .filter_map(|(applies, caution)| applies.then_some(caution))
    .collect()
}

fn is_below(name: &str, parent: &str) -> bool {
    name.strip_suffix(parent)
        .is_some_and(|rest| rest.ends_with('.'))
}

fn is_private_name(name: &str) -> bool {
    !name.contains('.')
        || PRIVATE_ENDINGS
            .iter()
            .any(|ending| name == *ending || is_below(name, ending))
}

/// Whether two hosts plausibly have the same owner: one is below the other, or they share a
/// domain. The public list of domain endings is not available here, so a short second part such as
/// `co.uk` counts as an ending. A wrong guess only adds or omits a warning.
fn related(one: &str, two: &str) -> bool {
    if one == two || is_below(one, two) || is_below(two, one) {
        return true;
    }
    if one.parse::<IpAddr>().is_ok() || two.parse::<IpAddr>().is_ok() {
        return false;
    }
    let shared: Vec<_> = one
        .rsplit('.')
        .zip(two.rsplit('.'))
        .take_while(|(left, right)| left == right)
        .map(|(label, _)| label)
        .collect();
    let base = shared.iter().rev().copied().collect::<Vec<_>>().join(".");
    // Two names below a service with many owners share nothing, also below a part of it such as
    // `s3.amazonaws.com`.
    if SHARED_HOSTS
        .iter()
        .any(|shared| base == *shared || is_below(&base, shared))
    {
        return false;
    }
    match shared.as_slice() {
        [] | [_] => false,
        [_, second] => second.len() > 3,
        _ => true,
    }
}

/// Whether two different names look the same at a glance.
fn imitates(one: &str, two: &str) -> bool {
    let shape = |name: &str| {
        name.replace("rn", "m")
            .replace("vv", "w")
            .replace('0', "o")
            .replace(['1', 'i'], "l")
            .replace('5', "s")
            .replace('-', "")
    };
    let domain = |name: &str| {
        let mut labels: Vec<_> = name.rsplit('.').take(2).collect();
        labels.reverse();
        labels.join(".")
    };
    let (one, two) = (domain(one), domain(two));
    one != two && shape(&one) == shape(&two)
}

/// Whether a range touches this computer or a private network. A range that is wider than such a
/// network also reaches it.
fn reaches_private(address: IpAddr, prefix: Option<&str>) -> bool {
    let bits = prefix.and_then(|bits| bits.parse::<u32>().ok());
    match address.to_canonical() {
        IpAddr::V4(address) => {
            let bits = bits.unwrap_or(32).min(32);
            [
                (Ipv4Addr::UNSPECIFIED, 8),
                (Ipv4Addr::new(10, 0, 0, 0), 8),
                (Ipv4Addr::new(100, 64, 0, 0), 10),
                (Ipv4Addr::LOCALHOST, 8),
                (Ipv4Addr::new(169, 254, 0, 0), 16),
                (Ipv4Addr::new(172, 16, 0, 0), 12),
                (Ipv4Addr::new(192, 168, 0, 0), 16),
            ]
            .into_iter()
            .any(|(network, length)| {
                let shift = 32_u32.saturating_sub(bits.min(length));
                u32::from(address).checked_shr(shift).unwrap_or(0)
                    == u32::from(network).checked_shr(shift).unwrap_or(0)
            })
        }
        IpAddr::V6(address) => {
            let bits = bits.unwrap_or(128).min(128);
            [
                (Ipv6Addr::LOCALHOST, 127),
                (Ipv6Addr::new(0xfc00, 0, 0, 0, 0, 0, 0, 0), 7),
                (Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 0), 10),
            ]
            .into_iter()
            .any(|(network, length)| {
                let shift = 128_u32.saturating_sub(bits.min(length));
                u128::from(address).checked_shr(shift).unwrap_or(0)
                    == u128::from(network).checked_shr(shift).unwrap_or(0)
            })
        }
    }
}
