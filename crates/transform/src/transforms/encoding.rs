//! Text forms of bytes: URL, Base64, Base32, hex, octal, binary and quoted-printable.

use data_encoding::{
    BASE32, BASE32_NOPAD, BASE64, BASE64_NOPAD, BASE64URL, BASE64URL_NOPAD, DecodeKind, Encoding,
    HEXLOWER, HEXUPPER,
};
use zeroize::Zeroizing;

use super::{Builtin, Outcome, builtin};
use crate::{Accepts, Args, Definition, Group, ParamKind, Sink, TransformError};

/// A multiple of 3 and 5 bytes, so Base64 and Base32 chunks join without padding between them.
const ENCODE_CHUNK: usize = 3 * 5 * 256;
/// A multiple of 4 and 8 characters.
const DECODE_CHUNK: usize = 4096;

#[expect(
    clippy::too_many_lines,
    reason = "a flat table is easiest to read in one piece"
)]
pub(super) fn transforms() -> Vec<Builtin> {
    let define =
        |name: &'static str, summary: &'static str| Definition::new(name, Group::Encoding, summary);
    let lenient = "Also accept white space, wrong padding and unused bits";
    let separator = "Text between two bytes";
    vec![
        builtin(
            define("url_encode", "Percent-encode for a URL")
                .alias("url")
                .undone_by("url_decode")
                .optional(
                    "characters",
                    ParamKind::choice(&["reserved", "all"]),
                    "reserved",
                    "Encode everything except letters, digits and -._~, or every byte",
                )
                .optional("plus", ParamKind::Switch, false, "Write a space as +"),
            url_encode,
        ),
        builtin(
            define("url_decode", "Decode percent-encoding")
                .accepts(Accepts::Format)
                .roughly_undone_by("url_encode")
                .optional("plus", ParamKind::Switch, false, "Read + as a space")
                .optional(
                    "lenient",
                    ParamKind::Switch,
                    false,
                    "Keep a % without two digits",
                ),
            url_decode,
        ),
        builtin(
            define("double_url_encode", "Percent-encode twice")
                .alias("double_url")
                .undone_by("double_url_decode"),
            double_url_encode,
        ),
        builtin(
            define("double_url_decode", "Decode percent-encoding twice")
                .accepts(Accepts::Format)
                .roughly_undone_by("double_url_encode"),
            double_url_decode,
        ),
        builtin(
            define("base64_encode", "Encode as Base64")
                .alias("base64")
                .undone_by("base64_decode")
                .optional("padding", ParamKind::Switch, true, "Fill up with ="),
            |args, input, output| {
                let encoding = if args.switch("padding")? {
                    BASE64
                } else {
                    BASE64_NOPAD
                };
                encode(&encoding, input, output)
            },
        ),
        builtin(
            define("base64_decode", "Decode Base64")
                .accepts(Accepts::Format)
                .roughly_undone_by("base64_encode")
                .optional("lenient", ParamKind::Switch, false, lenient),
            |args, input, output| decode(&BASE64_NOPAD, 4, args, input, output),
        ),
        builtin(
            define(
                "base64url_encode",
                "Encode as Base64 with the URL-safe alphabet",
            )
            .alias("base64url")
            .undone_by("base64url_decode")
            .optional("padding", ParamKind::Switch, false, "Fill up with ="),
            |args, input, output| {
                let encoding = if args.switch("padding")? {
                    BASE64URL
                } else {
                    BASE64URL_NOPAD
                };
                encode(&encoding, input, output)
            },
        ),
        builtin(
            define(
                "base64url_decode",
                "Decode Base64 with the URL-safe alphabet",
            )
            .accepts(Accepts::Format)
            .roughly_undone_by("base64url_encode")
            .optional("lenient", ParamKind::Switch, false, lenient),
            |args, input, output| decode(&BASE64URL_NOPAD, 4, args, input, output),
        ),
        builtin(
            define("base32_encode", "Encode as Base32")
                .alias("base32")
                .undone_by("base32_decode")
                .optional("padding", ParamKind::Switch, true, "Fill up with ="),
            |args, input, output| {
                let encoding = if args.switch("padding")? {
                    BASE32
                } else {
                    BASE32_NOPAD
                };
                encode(&encoding, input, output)
            },
        ),
        builtin(
            define("base32_decode", "Decode Base32")
                .accepts(Accepts::Format)
                .roughly_undone_by("base32_encode")
                .optional("lenient", ParamKind::Switch, false, lenient),
            |args, input, output| decode(&BASE32_NOPAD, 8, args, input, output),
        ),
        builtin(
            define("hex_encode", "Encode as hexadecimal digits")
                .alias("hex")
                .undone_by("hex_decode")
                .optional("uppercase", ParamKind::Switch, false, "Use A-F")
                .optional("separator", ParamKind::Text, "", separator),
            hex_encode,
        ),
        builtin(
            define(
                "hex_decode",
                "Decode hexadecimal digits, with or without separators",
            )
            .accepts(Accepts::Format)
            .roughly_undone_by("hex_encode"),
            hex_decode,
        ),
        builtin(
            define("octal_encode", "Encode each byte as three octal digits")
                .alias("octal")
                .undone_by("octal_decode")
                .optional("separator", ParamKind::Text, " ", separator),
            |args, input, output| digits_encode(3, args, input, output),
        ),
        builtin(
            define(
                "octal_decode",
                "Decode octal bytes separated by white space",
            )
            .accepts(Accepts::Format)
            .roughly_undone_by("octal_encode"),
            |_, input, output| digits_decode(3, input, output),
        ),
        builtin(
            define("binary_encode", "Encode each byte as eight binary digits")
                .alias("binary")
                .undone_by("binary_decode")
                .optional("separator", ParamKind::Text, " ", separator),
            |args, input, output| digits_encode(1, args, input, output),
        ),
        builtin(
            define(
                "binary_decode",
                "Decode binary bytes separated by white space",
            )
            .accepts(Accepts::Format)
            .roughly_undone_by("binary_encode"),
            |_, input, output| digits_decode(1, input, output),
        ),
        builtin(
            define(
                "quoted_printable_encode",
                "Encode as quoted-printable, keeping line breaks as data",
            )
            .alias("quoted_printable")
            .undone_by("quoted_printable_decode"),
            quoted_printable_encode,
        ),
        builtin(
            define("quoted_printable_decode", "Decode quoted-printable")
                .accepts(Accepts::Format)
                .roughly_undone_by("quoted_printable_encode"),
            quoted_printable_decode,
        ),
    ]
}

fn hex_digits(byte: u8, uppercase: bool) -> [u8; 2] {
    let digit = |value: u8| {
        let letter = if uppercase { b'A' } else { b'a' };
        if value < 10 {
            b'0'.wrapping_add(value)
        } else {
            letter.wrapping_add(value.wrapping_sub(10))
        }
    };
    [digit(byte >> 4), digit(byte & 0x0f)]
}

/// Value of two hexadecimal digits at the start of `text`.
fn hex_pair(text: &[u8]) -> Option<u8> {
    let digit = |index: usize| {
        let value = char::from(*text.get(index)?).to_digit(16)?;
        u8::try_from(value).ok()
    };
    Some((digit(0)? << 4) | digit(1)?)
}

fn percent_encode(input: &[u8], all: bool, plus: bool, output: &mut Sink<'_>) -> Outcome {
    for &byte in input {
        if !all && (byte.is_ascii_alphanumeric() || b"-._~".contains(&byte)) {
            output.put_byte(byte)?;
        } else if byte == b' ' && plus {
            output.put_byte(b'+')?;
        } else {
            let [high, low] = hex_digits(byte, true);
            output.put(&[b'%', high, low])?;
        }
    }
    Ok(())
}

fn percent_decode(input: &[u8], plus: bool, lenient: bool, output: &mut Sink<'_>) -> Outcome {
    let mut at = 0_usize;
    while let Some(&byte) = input.get(at) {
        let mut length = 1;
        match byte {
            b'%' => {
                let digits = input.get(at.saturating_add(1)..).unwrap_or_default();
                if let Some(value) = hex_pair(digits) {
                    output.put_byte(value)?;
                    length = 3;
                } else if lenient {
                    output.put_byte(byte)?;
                } else {
                    return Err(TransformError::input_at(
                        "a % is not followed by two hexadecimal digits",
                        at,
                    ));
                }
            }
            b'+' if plus => output.put_byte(b' ')?,
            other => output.put_byte(other)?,
        }
        at = at.saturating_add(length);
    }
    Ok(())
}

fn url_encode(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let all = args.text("characters")? == "all";
    percent_encode(input, all, args.switch("plus")?, output)
}

fn url_decode(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    percent_decode(input, args.switch("plus")?, args.switch("lenient")?, output)
}

fn double_url_encode(_: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let mut once = Sink::new(*output.budget());
    percent_encode(input, false, false, &mut once)?;
    percent_encode(&once.into_bytes(), false, false, output)
}

fn double_url_decode(_: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let mut once = Sink::new(*output.budget());
    percent_decode(input, false, false, &mut once)?;
    // Positions in the half-decoded text would point to the wrong place in the input.
    percent_decode(&once.into_bytes(), false, false, output)
        .map_err(TransformError::without_position)
}

pub(super) fn encode(encoding: &Encoding, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let mut buffer = Zeroizing::new([0_u8; ENCODE_CHUNK * 2]);
    for chunk in input.chunks(ENCODE_CHUNK) {
        let Some(space) = buffer.get_mut(..encoding.encode_len(chunk.len())) else {
            return Err(TransformError::input("the input cannot be encoded"));
        };
        encoding.encode_mut(chunk, space);
        output.put(space)?;
    }
    Ok(())
}

/// Decodes a Base64 or Base32 text. `encoding` has no padding and `group` is the number of
/// characters that a padded text is a multiple of.
fn decode(
    encoding: &Encoding,
    group: usize,
    args: &Args<'_>,
    input: &[u8],
    output: &mut Sink<'_>,
) -> Outcome {
    if args.switch("lenient")? {
        let mut specification = encoding.specification();
        specification.check_trailing_bits = false;
        let relaxed = specification
            .encoding()
            .map_err(|_| TransformError::input("the input cannot be decoded"))?;
        let mut text = Zeroizing::new(Vec::with_capacity(input.len()));
        text.extend(
            input
                .iter()
                .filter(|byte| !byte.is_ascii_whitespace() && **byte != b'='),
        );
        return decode_chunks(&relaxed, &text, output).map_err(TransformError::without_position);
    }
    decode_strict(encoding, group, input, output)
}

pub(super) fn decode_strict(
    encoding: &Encoding,
    group: usize,
    input: &[u8],
    output: &mut Sink<'_>,
) -> Outcome {
    let end = input
        .iter()
        .rposition(|&byte| byte != b'=')
        .map_or(0, |last| last.saturating_add(1));
    let text = input.get(..end).unwrap_or_default();
    let padding = input.len().saturating_sub(end);
    if padding > 0 && (padding >= group || !input.len().is_multiple_of(group)) {
        return Err(TransformError::input_at(
            "the padding has the wrong length",
            end,
        ));
    }
    decode_chunks(encoding, text, output)
}

fn decode_chunks(encoding: &Encoding, text: &[u8], output: &mut Sink<'_>) -> Outcome {
    let mut buffer = Zeroizing::new([0_u8; DECODE_CHUNK]);
    let mut start = 0_usize;
    for chunk in text.chunks(DECODE_CHUNK) {
        let fail = |error: data_encoding::DecodeError| {
            let reason = match error.kind {
                DecodeKind::Length => "the input has an impossible length",
                DecodeKind::Symbol => "a character is not part of the alphabet",
                DecodeKind::Trailing => "the last character has unused bits that are not zero",
                DecodeKind::Padding => "the padding is wrong",
            };
            TransformError::input_at(reason, start.saturating_add(error.position))
        };
        let length = encoding.decode_len(chunk.len()).map_err(fail)?;
        let Some(space) = buffer.get_mut(..length) else {
            return Err(TransformError::input("the input cannot be decoded"));
        };
        let written = encoding
            .decode_mut(chunk, space)
            .map_err(|partial| fail(partial.error))?;
        output.put(space.get(..written).unwrap_or_default())?;
        start = start.saturating_add(chunk.len());
    }
    Ok(())
}

fn hex_encode(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let uppercase = args.switch("uppercase")?;
    let separator = args.bytes("separator")?;
    if separator.is_empty() {
        let encoding = if uppercase { HEXUPPER } else { HEXLOWER };
        return encode(&encoding, input, output);
    }
    for (index, &byte) in input.iter().enumerate() {
        if index > 0 {
            output.put(separator)?;
        }
        output.put(&hex_digits(byte, uppercase))?;
    }
    Ok(())
}

fn hex_decode(_: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let mut at = 0_usize;
    while let Some(&byte) = input.get(at) {
        let rest = input.get(at..).unwrap_or_default();
        let length = if rest.starts_with(b"0x") || rest.starts_with(b"\\x") {
            2
        } else if byte.is_ascii_whitespace() || b":-,;".contains(&byte) {
            1
        } else if let Some(value) = hex_pair(rest) {
            output.put_byte(value)?;
            2
        } else {
            return Err(TransformError::input_at(
                "pairs of hexadecimal digits are expected",
                at,
            ));
        };
        at = at.saturating_add(length);
    }
    Ok(())
}

/// Encodes with digits of `bits` bits each.
fn digits_encode(bits: u32, args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let separator = args.bytes("separator")?;
    for (index, &byte) in input.iter().enumerate() {
        if index > 0 {
            output.put(separator)?;
        }
        for place in (0..u8::BITS.div_ceil(bits)).rev() {
            let digit = u32::from(byte) >> place.saturating_mul(bits) & !(u32::MAX << bits);
            output.put_byte(b'0'.wrapping_add(u8::try_from(digit).unwrap_or_default()))?;
        }
    }
    Ok(())
}

fn digits_decode(bits: u32, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let width = usize::try_from(u8::BITS.div_ceil(bits)).unwrap_or(8);
    let mut at = 0_usize;
    while let Some(byte) = input.get(at) {
        if byte.is_ascii_whitespace() || *byte == b',' {
            at = at.saturating_add(1);
            continue;
        }
        let word: &[u8] = input
            .get(at..)
            .unwrap_or_default()
            .split(|byte| byte.is_ascii_whitespace() || *byte == b',')
            .next()
            .unwrap_or_default();
        // Digits without separators are only clear when every byte has its full width.
        if word.len() > width && !word.len().is_multiple_of(width) {
            return Err(TransformError::input_at("a byte has too many digits", at));
        }
        for (index, digits) in word.chunks(width).enumerate() {
            let start = at.saturating_add(index.saturating_mul(width));
            let value = digits
                .iter()
                .try_fold(0_u32, |value, &digit| {
                    let digit = char::from(digit).to_digit(1 << bits)?;
                    Some(value << bits | digit)
                })
                .and_then(|value| u8::try_from(value).ok())
                .ok_or(TransformError::input_at("this is not a byte", start))?;
            output.put_byte(value)?;
        }
        at = at.saturating_add(word.len());
    }
    Ok(())
}

/// Longest encoded line, without the line break.
const LINE: usize = 76;

fn quoted_printable_encode(_: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let mut column = 0_usize;
    for &byte in input {
        // Spaces are always encoded, because mail systems drop them at the end of a line.
        let plain = byte.is_ascii_graphic() && byte != b'=';
        let width = if plain { 1 } else { 3 };
        // One column stays free for the `=` of a soft line break.
        if column.saturating_add(width) >= LINE {
            output.put(b"=\r\n")?;
            column = 0;
        }
        if plain {
            output.put_byte(byte)?;
        } else {
            let [high, low] = hex_digits(byte, true);
            output.put(&[b'=', high, low])?;
        }
        column = column.saturating_add(width);
    }
    Ok(())
}

fn quoted_printable_decode(_: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let mut at = 0_usize;
    while let Some(&byte) = input.get(at) {
        let length = if byte == b'=' {
            let rest = input.get(at.saturating_add(1)..).unwrap_or_default();
            if rest.starts_with(b"\r\n") {
                3
            } else if rest.starts_with(b"\n") {
                2
            } else if let Some(value) = hex_pair(rest) {
                output.put_byte(value)?;
                3
            } else {
                return Err(TransformError::input_at(
                    "a = is not followed by two hexadecimal digits or a line break",
                    at,
                ));
            }
        } else {
            output.put_byte(byte)?;
            1
        };
        at = at.saturating_add(length);
    }
    Ok(())
}
