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
/// IPv6 forms that carry an IPv4 address (mapped, compatible, NAT64 and 6to4) are judged by the
/// IPv4 address inside, because that is where the traffic ends up.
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
    match address.segments() {
        [0, 0, 0, 0, 0, 0, 0, 1] => Some(SpecialRange::Loopback),
        [0, 0, 0, 0, 0, 0 | 0xffff, high, low] | [0x64, 0xff9b, 0, 0, 0, 0, high, low] => {
            special_v4(embedded(high, low))
        }
        [0x2002, high, low, ..] => special_v4(embedded(high, low)),
        [0xfd00, 0xec2, 0, 0, 0, 0, 0, 0x254] => Some(SpecialRange::CloudMetadata),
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
    fn looks_inside_addresses_that_carry_ipv4() {
        for text in [
            "::ffff:169.254.169.254",
            "::169.254.169.254",
            "64:ff9b::169.254.169.254",
            "2002:a9fe:a9fe::1",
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
