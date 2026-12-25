//! Address ranges that need an explicit rule.

use std::{
    fmt,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
};

use serde::Serialize;

/// A range that a domain rule never opens. Only a rule naming the address itself can.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SpecialRange {
    /// This machine.
    Loopback,
    /// Private networks, including IPv6 unique local addresses.
    Private,
    /// Addresses valid only on the local link.
    LinkLocal,
    /// Shared address space used by carriers.
    CarrierNat,
    /// Cloud services that hand out credentials.
    CloudMetadata,
    /// One-to-many addresses.
    Multicast,
    /// Unspecified, broadcast, documentation, benchmarking and reserved addresses.
    Reserved,
}

impl fmt::Display for SpecialRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Loopback => "loopback",
            Self::Private => "private",
            Self::LinkLocal => "link-local",
            Self::CarrierNat => "carrier NAT",
            Self::CloudMetadata => "cloud metadata",
            Self::Multicast => "multicast",
            Self::Reserved => "reserved",
        })
    }
}

/// Finds the special range of an address, or `None` for an ordinary public address.
///
/// IPv6 forms that carry an IPv4 address are judged by the address inside, because that is where
/// the traffic ends up. See [`carried_ipv4`].
pub const fn special_range(address: IpAddr) -> Option<SpecialRange> {
    match address {
        IpAddr::V4(address) => special_v4(address),
        IpAddr::V6(address) => special_v6(address),
    }
}

const fn special_v4(address: Ipv4Addr) -> Option<SpecialRange> {
    match address.octets() {
        // Link-local metadata for most clouds, then Alibaba Cloud and the Azure platform address.
        [169, 254, 169, 254] | [100, 100, 100, 200] | [168, 63, 129, 16] => {
            Some(SpecialRange::CloudMetadata)
        }
        [127, ..] => Some(SpecialRange::Loopback),
        [10, ..] | [172, 16..=31, ..] | [192, 168, ..] => Some(SpecialRange::Private),
        [169, 254, ..] => Some(SpecialRange::LinkLocal),
        [100, 64..=127, ..] => Some(SpecialRange::CarrierNat),
        [224..=239, ..] => Some(SpecialRange::Multicast),
        [0 | 240..=255, ..]
        | [192, 0, 0 | 2, _]
        | [192, 88, 99, _]
        | [198, 18..=19, ..]
        | [198, 51, 100, _]
        | [203, 0, 113, _] => Some(SpecialRange::Reserved),
        _ => None,
    }
}

const fn special_v6(address: Ipv6Addr) -> Option<SpecialRange> {
    let segments = address.segments();
    if matches!(segments, [0, 0, 0, 0, 0, 0, 0, 1]) {
        return Some(SpecialRange::Loopback);
    }
    if let Some(inside) = carried_ipv4(address) {
        if let Some(range) = special_v4(inside) {
            return Some(range);
        }
        if matches!(segments, [0, 0, 0, 0, 0, ..] | [0x64 | 0x2002, ..]) {
            return None;
        }
    }
    match segments {
        [0xfd00, 0xec2, 0, 0, 0, 0, 0, 0x254] | [0xfd20, 0xce, 0, 0, 0, 0, 0, 0x254] => {
            Some(SpecialRange::CloudMetadata)
        }
        [0xfc00..=0xfdff, ..] => Some(SpecialRange::Private),
        [0xfe80..=0xfebf, ..] => Some(SpecialRange::LinkLocal),
        [0xff00..=0xffff, ..] => Some(SpecialRange::Multicast),
        // Outside 2000::/3 nothing is public. Inside it, these blocks are for Teredo and other
        // protocol use, and for documentation.
        [0x2001, 0..=0x1ff | 0xdb8, ..] | [0x3fff, 0..=0xfff, ..] => Some(SpecialRange::Reserved),
        [0x2000..=0x3fff, ..] => None,
        _ => Some(SpecialRange::Reserved),
    }
}

/// The IPv4 address that an IPv6 address stands for, if it uses a known translation or tunnel
/// form: mapped, compatible, translated, NAT64, 6to4 and ISATAP.
///
/// NOTE: a network may also use a private NAT64 prefix. It cannot be recognized from the address.
pub const fn carried_ipv4(address: Ipv6Addr) -> Option<Ipv4Addr> {
    match address.segments() {
        [0, 0, 0, 0, 0, 0 | 0xffff, high, low]
        | [0, 0, 0, 0, 0xffff, 0, high, low]
        | [0x64, 0xff9b, 0, 0, 0, 0, high, low]
        | [0x2002, high, low, ..]
        | [_, _, _, _, 0 | 0x200, 0x5efe, high, low] => Some(embedded(high, low)),
        _ => None,
    }
}

const fn embedded(high: u16, low: u16) -> Ipv4Addr {
    let [a, b] = high.to_be_bytes();
    let [c, d] = low.to_be_bytes();
    Ipv4Addr::new(a, b, c, d)
}

#[cfg(test)]
mod tests {
    use super::{SpecialRange, special_range};

    #[test]
    fn classifies_ranges_at_their_edges() {
        use SpecialRange as R;
        for (text, expected) in [
            ("127.0.0.1", Some(R::Loopback)),
            ("::1", Some(R::Loopback)),
            ("10.255.255.255", Some(R::Private)),
            ("172.15.255.255", None),
            ("172.16.0.0", Some(R::Private)),
            ("172.31.255.255", Some(R::Private)),
            ("172.32.0.0", None),
            ("192.168.0.1", Some(R::Private)),
            ("100.63.255.255", None),
            ("100.64.0.0", Some(R::CarrierNat)),
            ("169.254.1.1", Some(R::LinkLocal)),
            ("169.254.169.254", Some(R::CloudMetadata)),
            ("168.63.129.16", Some(R::CloudMetadata)),
            ("fd00:ec2::254", Some(R::CloudMetadata)),
            ("fd20:ce::254", Some(R::CloudMetadata)),
            ("fe80::5efe:8.8.8.8", Some(R::LinkLocal)),
            ("fd12::1", Some(R::Private)),
            ("fe80::1", Some(R::LinkLocal)),
            ("ff02::1", Some(R::Multicast)),
            ("0.0.0.0", Some(R::Reserved)),
            ("::", Some(R::Reserved)),
            ("255.255.255.255", Some(R::Reserved)),
            ("8.8.8.8", None),
            ("2606:4700:4700::1111", None),
        ] {
            assert_eq!(special_range(text.parse().unwrap()), expected, "{text}");
        }
    }

    #[test]
    fn covers_the_special_purpose_registries() {
        for text in [
            "192.0.0.8",
            "192.0.0.192",
            "192.0.2.1",
            "192.88.99.1",
            "198.19.255.255",
            "198.51.100.1",
            "203.0.113.1",
            "240.0.0.1",
            "64:ff9b:1::1",
            "100::1",
            "100:0:0:1::1",
            "2001::1",
            "2001:2::1",
            "2001:20::1",
            "2001:1ff::1",
            "2001:db8::1",
            "3fff:fff::1",
            "5f00::1",
            "fec0::1",
            "::ffff:0:7f00:1",
        ] {
            assert!(special_range(text.parse().unwrap()).is_some(), "{text}");
        }
        for text in [
            "2001:200::1",
            "3fff:1000::1",
            "2620:4f:8000::1",
            "192.0.1.1",
        ] {
            assert_eq!(special_range(text.parse().unwrap()), None, "{text}");
        }
    }

    #[test]
    fn looks_inside_addresses_that_carry_ipv4() {
        for text in [
            "::ffff:169.254.169.254",
            "::169.254.169.254",
            "64:ff9b::169.254.169.254",
            "2002:a9fe:a9fe::1",
            "2a00:1:2:3:0:5efe:169.254.169.254",
            "2a00:1:2:3:200:5efe:169.254.169.254",
        ] {
            assert_eq!(
                special_range(text.parse().unwrap()),
                Some(SpecialRange::CloudMetadata),
                "{text}"
            );
        }
        assert_eq!(special_range("64:ff9b::8.8.8.8".parse().unwrap()), None);
    }
}
