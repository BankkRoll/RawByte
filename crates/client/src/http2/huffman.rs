//! The fixed Huffman code of HTTP/2 header compression (RFC 7541, appendix B).

use std::sync::LazyLock;

/// Bits of the code for each byte, and for the end mark. The codes themselves follow from the
/// lengths: shorter ones come first, and equal lengths are in byte order.
#[rustfmt::skip]
const LENGTHS: [u8; 257] = [
    13, 23, 28, 28, 28, 28, 28, 28, 28, 24, 30, 28, 28, 30, 28, 28, 28, 28, 28, 28,
    28, 28, 30, 28, 28, 28, 28, 28, 28, 28, 28, 28, 6, 10, 10, 12, 13, 6, 8, 11,
    10, 10, 8, 11, 8, 6, 6, 6, 5, 5, 5, 6, 6, 6, 6, 6, 6, 6, 7, 8,
    15, 6, 12, 10, 13, 6, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7,
    7, 7, 7, 7, 7, 7, 7, 7, 8, 7, 8, 13, 19, 13, 14, 6, 15, 5, 6, 5,
    6, 5, 6, 6, 6, 5, 7, 7, 6, 6, 6, 5, 6, 7, 6, 5, 5, 6, 7, 7,
    7, 7, 7, 15, 11, 14, 13, 28, 20, 22, 20, 20, 22, 22, 22, 23, 22, 23, 23, 23,
    23, 23, 24, 23, 24, 24, 22, 23, 24, 23, 23, 23, 23, 21, 22, 23, 22, 23, 23, 24,
    22, 21, 20, 22, 22, 23, 23, 21, 23, 22, 22, 24, 21, 22, 23, 23, 21, 21, 22, 21,
    23, 22, 23, 23, 20, 22, 22, 22, 23, 22, 22, 23, 26, 26, 20, 19, 22, 23, 22, 25,
    26, 26, 26, 27, 27, 26, 24, 25, 19, 21, 26, 27, 27, 26, 27, 24, 21, 21, 26, 26,
    28, 27, 27, 27, 20, 24, 20, 21, 22, 21, 21, 23, 22, 22, 25, 25, 24, 24, 26, 23,
    26, 27, 26, 26, 27, 27, 27, 27, 27, 28, 27, 27, 27, 27, 27, 26, 30,
];

const END_MARK: u16 = 256;

/// All codes of one length.
struct Group {
    first_code: u32,
    symbols: Vec<u16>,
}

/// Groups by length, starting with zero bits.
static GROUPS: LazyLock<Vec<Group>> = LazyLock::new(|| {
    let mut next = 0_u32;
    (0..=30_u8)
        .map(|length| {
            next <<= 1;
            let symbols: Vec<u16> = (0_u16..)
                .zip(LENGTHS)
                .filter(|&(_, bits)| bits == length)
                .map(|(symbol, _)| symbol)
                .collect();
            let first_code = next;
            next = next.saturating_add(u32::try_from(symbols.len()).unwrap_or(0));
            Group {
                first_code,
                symbols,
            }
        })
        .collect()
});

/// Decodes a string. Returns `None` if it is damaged or its padding is wrong.
pub(super) fn decode(input: &[u8]) -> Option<Vec<u8>> {
    let mut output = Vec::with_capacity(input.len().saturating_mul(8) / 5);
    let mut code = 0_u32;
    let mut length = 0_usize;
    for byte in input {
        for shift in (0..8).rev() {
            code = (code << 1) | u32::from((byte >> shift) & 1);
            length = length.saturating_add(1);
            let group = GROUPS.get(length)?;
            let symbol = code
                .checked_sub(group.first_code)
                .and_then(|index| group.symbols.get(usize::try_from(index).ok()?));
            if let Some(&symbol) = symbol {
                if symbol == END_MARK {
                    return None;
                }
                output.push(u8::try_from(symbol).ok()?);
                (code, length) = (0, 0);
            }
        }
    }
    // Up to seven bits of the end mark, which are all ones, fill the last byte.
    let padding = (1_u32 << length.min(8)).wrapping_sub(1);
    (length < 8 && code == padding).then_some(output)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{GROUPS, LENGTHS, decode};

    fn encode(text: &[u8]) -> Vec<u8> {
        let mut bits = Vec::new();
        for &byte in text {
            let length = LENGTHS[usize::from(byte)];
            let group = &GROUPS[usize::from(length)];
            let index = group.symbols.iter().position(|&s| s == u16::from(byte));
            let index = u32::try_from(index.unwrap()).unwrap();
            let code = group.first_code.saturating_add(index);
            bits.extend((0..length).rev().map(|shift| (code >> shift) & 1));
        }
        bits.resize(bits.len().next_multiple_of(8), 1);
        let byte = |bits: &[u32]| bits.iter().fold(0, |byte, bit| (byte << 1) | bit);
        bits.chunks(8)
            .map(|bits| u8::try_from(byte(bits)).unwrap())
            .collect()
    }

    #[test]
    fn decodes_the_examples_of_the_specification() {
        for (code, text) in [
            (
                &[
                    0xf1, 0xe3, 0xc2, 0xe5, 0xf2, 0x3a, 0x6b, 0xa0, 0xab, 0x90, 0xf4, 0xff,
                ][..],
                "www.example.com",
            ),
            (&[0xa8, 0xeb, 0x10, 0x64, 0x9c, 0xbf], "no-cache"),
            (&[0x64, 0x02], "302"),
            (&[], ""),
        ] {
            assert_eq!(decode(code).unwrap(), text.as_bytes());
        }
    }

    #[test]
    fn refuses_wrong_padding_and_the_end_mark() {
        for code in [&[0x64, 0x02, 0xff][..], &[0xff; 4], &[0xff], &[0x00]] {
            assert_eq!(decode(code), None, "{code:x?}");
        }
    }

    proptest! {
        #[test]
        fn every_string_round_trips(text in prop::collection::vec(any::<u8>(), 0..60)) {
            prop_assert_eq!(decode(&encode(&text)), Some(text));
        }

        #[test]
        fn never_panics(code in prop::collection::vec(any::<u8>(), 0..60)) {
            let _ = decode(&code);
        }
    }
}
