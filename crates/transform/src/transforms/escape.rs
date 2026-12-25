//! Escapes for characters: HTML, Unicode, JSON strings and punycode.

use htmlize::Context;
use zeroize::Zeroizing;

use super::{Builtin, Outcome, builtin, utf8};
use crate::{Accepts, Args, Definition, Group, ParamKind, Sink, TransformError};

/// Longest label accepted for punycode. The algorithm takes quadratic time, and real host names
/// allow 63 characters.
const LONGEST_LABEL: usize = 1000;

pub(super) fn transforms() -> Vec<Builtin> {
    let define =
        |name: &'static str, summary: &'static str| Definition::new(name, Group::Encoding, summary);
    let style = "Escape style: \\u0041, \\u{41} or %u0041";
    let styles = ParamKind::choice(&["js", "braces", "percent"]);
    vec![
        builtin(
            define("html_encode", "Escape for HTML")
                .alias("html")
                .undone_by("html_decode")
                .optional(
                    "style",
                    ParamKind::choice(&["special", "decimal", "hex"]),
                    "special",
                    "Escape only & < > \" ', or write every character of a text as a number",
                ),
            html_encode,
        ),
        builtin(
            define(
                "html_decode",
                "Decode HTML character references as a browser does",
            )
            .roughly_undone_by("html_encode")
            .optional(
                "attribute",
                ParamKind::Switch,
                false,
                "Use the rules for attribute values",
            ),
            html_decode,
        ),
        builtin(
            define("unicode_escape", "Write characters as Unicode escapes")
                .alias("unicode")
                .accepts(Accepts::Text)
                .undone_by("unicode_unescape")
                .optional("style", styles.clone(), "js", style)
                .optional(
                    "all",
                    ParamKind::Switch,
                    false,
                    "Also escape printable ASCII",
                ),
            unicode_escape,
        ),
        builtin(
            define(
                "unicode_unescape",
                "Decode Unicode escapes and keep everything else",
            )
            .accepts(Accepts::Format)
            .roughly_undone_by("unicode_escape")
            .optional("style", styles, "js", style),
            unicode_unescape,
        ),
        builtin(
            define("json_escape", "Escape for the inside of a JSON string")
                .accepts(Accepts::Text)
                .undone_by("json_unescape"),
            json_escape,
        ),
        builtin(
            define("json_unescape", "Decode the inside of a JSON string")
                .accepts(Accepts::Format)
                .roughly_undone_by("json_escape"),
            json_unescape,
        ),
        builtin(
            define(
                "punycode_encode",
                "Write the labels of a host name in ASCII",
            )
            .alias("punycode")
            .accepts(Accepts::Text)
            .undone_by("punycode_decode"),
            punycode_encode,
        ),
        builtin(
            define("punycode_decode", "Decode the xn-- labels of a host name")
                .accepts(Accepts::Text)
                .roughly_undone_by("punycode_encode"),
            punycode_decode,
        ),
    ]
}

fn html_encode(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let style = args.text("style")?;
    if style == "special" {
        for &byte in input {
            match byte {
                b'&' => output.put(b"&amp;")?,
                b'<' => output.put(b"&lt;")?,
                b'>' => output.put(b"&gt;")?,
                b'"' => output.put(b"&quot;")?,
                b'\'' => output.put(b"&#39;")?,
                other => output.put_byte(other)?,
            }
        }
        return Ok(());
    }
    for character in utf8(input)?.chars() {
        let code = u32::from(character);
        // Browsers read the numbers of these control characters as other characters.
        if code == 0 || (0x80..=0x9f).contains(&code) {
            output.put(character.encode_utf8(&mut [0; 4]).as_bytes())?;
        } else if style == "hex" {
            output.put(format!("&#x{code:x};").as_bytes())?;
        } else {
            output.put(format!("&#{code};").as_bytes())?;
        }
    }
    Ok(())
}

fn html_decode(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let context = if args.switch("attribute")? {
        Context::Attribute
    } else {
        Context::General
    };
    output.put(&htmlize::unescape_bytes_in(input, context))
}

fn unicode_escape(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let style = args.text("style")?;
    let all = args.switch("all")?;
    let marker = if style == "percent" { '%' } else { '\\' };
    for character in utf8(input)?.chars() {
        // The marker itself is escaped, so that decoding never finds an escape that was data.
        if !all && character != marker && (character.is_ascii_graphic() || character == ' ') {
            output.put(character.encode_utf8(&mut [0; 4]).as_bytes())?;
        } else if style == "braces" {
            output.put(format!("\\u{{{:x}}}", u32::from(character)).as_bytes())?;
        } else {
            for unit in character.encode_utf16(&mut [0; 2]) {
                output.put(format!("{marker}u{unit:04x}").as_bytes())?;
            }
        }
    }
    Ok(())
}

/// Reads one escape after its marker. Returns its value and length without the marker.
fn read_escape(text: &[u8], braces: bool) -> Option<(u32, usize)> {
    let digits = text.strip_prefix(b"u")?;
    let (digits, length) = match digits.strip_prefix(b"{") {
        Some(inside) if braces => {
            let end = inside.iter().take(7).position(|&byte| byte == b'}')?;
            (inside.get(..end)?, end.checked_add(3)?)
        }
        _ => (digits.get(..4)?, 5),
    };
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let value = u32::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()?;
    Some((value, length))
}

fn unicode_unescape(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let percent = args.text("style")? == "percent";
    let marker = if percent { b'%' } else { b'\\' };
    let mut at = 0_usize;
    while let Some(&byte) = input.get(at) {
        let after = at.saturating_add(1);
        let escape = (byte == marker)
            .then(|| read_escape(input.get(after..).unwrap_or_default(), !percent))
            .flatten();
        let Some((mut value, length)) = escape else {
            output.put_byte(byte)?;
            at = after;
            continue;
        };
        let mut next = after.saturating_add(length);
        if (0xd800..0xdc00).contains(&value)
            && input.get(next) == Some(&marker)
            && let Some((low @ 0xdc00..=0xdfff, length)) = read_escape(
                input.get(next.saturating_add(1)..).unwrap_or_default(),
                false,
            )
        {
            value = 0x1_0000_u32.saturating_add((value & 0x3ff) << 10 | (low & 0x3ff));
            next = next.saturating_add(1).saturating_add(length);
        }
        let character = char::from_u32(value).ok_or(TransformError::input_at(
            "the escape is not a Unicode character",
            at,
        ))?;
        output.put(character.encode_utf8(&mut [0; 4]).as_bytes())?;
        at = next;
    }
    Ok(())
}

fn json_escape(_: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let mut quoted = Sink::new(*output.budget());
    if serde_json::to_writer(&mut quoted, utf8(input)?).is_err() {
        return Err(quoted.take_failure(TransformError::input("the text cannot be escaped")));
    }
    let quoted = quoted.into_bytes();
    let inside = quoted
        .strip_prefix(b"\"")
        .and_then(|text| text.strip_suffix(b"\""));
    output.put(inside.unwrap_or_default())
}

fn json_unescape(_: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let mut quoted = Zeroizing::new(Vec::with_capacity(input.len().saturating_add(2)));
    quoted.push(b'"');
    quoted.extend_from_slice(input);
    quoted.push(b'"');
    let text: Zeroizing<String> = serde_json::from_slice(&quoted)
        .map(Zeroizing::new)
        .map_err(|_| TransformError::input("this cannot be the inside of a JSON string"))?;
    output.put(text.as_bytes())
}

fn has_punycode_prefix(label: &str) -> bool {
    label
        .get(..4)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("xn--"))
}

fn each_label(
    input: &[u8],
    output: &mut Sink<'_>,
    convert: impl Fn(&str, &mut Sink<'_>) -> Outcome,
) -> Outcome {
    for (index, label) in utf8(input)?.split('.').enumerate() {
        if index > 0 {
            output.put_byte(b'.')?;
        }
        if label.len() > LONGEST_LABEL {
            return Err(TransformError::input(
                "a label of the host name is too long",
            ));
        }
        convert(label, output)?;
    }
    Ok(())
}

fn punycode_encode(_: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    each_label(input, output, |label, output| {
        if has_punycode_prefix(label) {
            return Err(TransformError::input("a label is already encoded"));
        }
        if label.is_ascii() {
            return output.put(label.as_bytes());
        }
        let encoded = idna::punycode::encode_str(label)
            .ok_or(TransformError::input("a label cannot be encoded"))?;
        output.put(b"xn--")?;
        output.put(encoded.as_bytes())
    })
}

fn punycode_decode(_: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    each_label(input, output, |label, output| {
        let encoded = label.get(4..).filter(|_| has_punycode_prefix(label));
        let Some(encoded) = encoded else {
            return output.put(label.as_bytes());
        };
        let decoded = idna::punycode::decode_to_string(encoded)
            .ok_or(TransformError::input("an xn-- label is not valid punycode"))?;
        output.put(decoded.as_bytes())
    })
}
