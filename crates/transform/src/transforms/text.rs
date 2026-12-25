//! Changes to plain bytes. Case and white space rules cover ASCII, so other bytes never change.

use super::{Builtin, Outcome, builtin, utf8};
use crate::{Accepts, Args, Definition, Group, ParamKind, Sink, TransformError};

const PLACEHOLDER: &[u8] = b"{input}";
const ANY_NUMBER: ParamKind = ParamKind::Integer {
    min: i64::MIN,
    max: i64::MAX,
};
const ANY_COUNT: ParamKind = ParamKind::Integer {
    min: 0,
    max: i64::MAX,
};

#[expect(
    clippy::too_many_lines,
    reason = "a flat table is easiest to read in one piece"
)]
pub(super) fn transforms() -> Vec<Builtin> {
    let define =
        |name: &'static str, summary: &'static str| Definition::new(name, Group::Text, summary);
    let sides = ParamKind::choice(&["both", "start", "end"]);
    vec![
        builtin(
            define("uppercase", "Make ASCII letters uppercase").alias("upper"),
            |_, input, output| output.put(&input.to_ascii_uppercase()),
        ),
        builtin(
            define("lowercase", "Make ASCII letters lowercase").alias("lower"),
            |_, input, output| output.put(&input.to_ascii_lowercase()),
        ),
        builtin(
            define("swap_case", "Swap uppercase and lowercase ASCII letters")
                .undone_by("swap_case"),
            swap_case,
        ),
        builtin(
            define("trim", "Remove ASCII white space").optional(
                "side",
                sides,
                "both",
                "Where to remove it",
            ),
            trim,
        ),
        builtin(
            define("slice", "Keep a range of bytes")
                .optional(
                    "start",
                    ANY_NUMBER,
                    0,
                    "First byte. Negative counts from the end",
                )
                .optional(
                    "end",
                    ANY_NUMBER,
                    i64::MAX,
                    "Byte after the last one. Negative counts from the end",
                ),
            slice,
        ),
        builtin(
            define("replace", "Replace every match of some text")
                .required("find", ParamKind::Text, "Text to find")
                .required("with", ParamKind::Text, "Text to put in its place"),
            replace,
        ),
        builtin(
            define("reverse", "Reverse the order of the bytes").undone_by("reverse"),
            |_, input, output| {
                input
                    .iter()
                    .rev()
                    .try_for_each(|&byte| output.put_byte(byte))
            },
        ),
        builtin(
            define("reverse_text", "Reverse the order of the characters")
                .accepts(Accepts::Text)
                .undone_by("reverse_text"),
            |_, input, output| {
                utf8(input)?.chars().rev().try_for_each(|character| {
                    output.put(character.encode_utf8(&mut [0; 4]).as_bytes())
                })
            },
        ),
        builtin(
            define("repeat", "Repeat the input").required("count", ANY_COUNT, "How many times"),
            repeat,
        ),
        builtin(
            define("pad", "Fill up to a length in bytes")
                .required("length", ANY_COUNT, "Length to reach")
                .optional("with", ParamKind::Text, " ", "Text to repeat")
                .optional(
                    "side",
                    ParamKind::choice(&["start", "end"]),
                    "end",
                    "Where to add it",
                ),
            pad,
        ),
        builtin(
            define("split", "Put each part on its own line")
                .required("separator", ParamKind::Text, "Text between the parts")
                .roughly_undone_by("join"),
            |args, input, output| put_joined(&parts(input, separator(args)?), b"\n", output),
        ),
        builtin(
            define("join", "Join lines into one")
                .required(
                    "separator",
                    ParamKind::Text,
                    "Text to put between the lines",
                )
                .roughly_undone_by("split"),
            |args, input, output| {
                let lines: Vec<&[u8]> = parts(input, b"\n")
                    .into_iter()
                    .map(|line| line.strip_suffix(b"\r").unwrap_or(line))
                    .collect();
                put_joined(&lines, args.bytes("separator")?, output)
            },
        ),
        builtin(
            define("part", "Keep one part between separators")
                .required("separator", ParamKind::Text, "Text between the parts")
                .required(
                    "index",
                    ANY_NUMBER,
                    "Part, counted from 0. Negative counts from the end",
                ),
            part,
        ),
        builtin(
            define("prefix", "Add text at the start").required(
                "text",
                ParamKind::Text,
                "Text to add",
            ),
            |args, input, output| {
                output.put(args.bytes("text")?)?;
                output.put(input)
            },
        ),
        builtin(
            define("suffix", "Add text at the end").required(
                "text",
                ParamKind::Text,
                "Text to add",
            ),
            |args, input, output| {
                output.put(input)?;
                output.put(args.bytes("text")?)
            },
        ),
        builtin(
            define("template", "Put the input into a text at every {input}").required(
                "text",
                ParamKind::Text,
                "Text that contains {input}",
            ),
            template,
        ),
    ]
}

/// Splits at every match, from left to right. `separator` is not empty.
fn parts<'i>(input: &'i [u8], separator: &[u8]) -> Vec<&'i [u8]> {
    let mut parts = Vec::new();
    let mut start = 0_usize;
    let mut at = 0_usize;
    while let Some(rest) = input.get(at..).filter(|rest| !rest.is_empty()) {
        if rest.starts_with(separator) {
            parts.push(input.get(start..at).unwrap_or_default());
            at = at.saturating_add(separator.len());
            start = at;
        } else {
            at = at.saturating_add(1);
        }
    }
    parts.push(input.get(start..).unwrap_or_default());
    parts
}

fn separator<'a>(args: &'a Args<'_>) -> Result<&'a [u8], TransformError> {
    match args.bytes("separator")? {
        b"" => Err(TransformError::parameter("separator", "must not be empty")),
        separator => Ok(separator),
    }
}

fn put_joined(parts: &[&[u8]], separator: &[u8], output: &mut Sink<'_>) -> Outcome {
    for (index, part) in parts.iter().enumerate() {
        if index > 0 {
            output.put(separator)?;
        }
        output.put(part)?;
    }
    Ok(())
}

fn swap_case(_: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    input.iter().try_for_each(|&byte| {
        output.put_byte(if byte.is_ascii_alphabetic() {
            byte ^ 0x20
        } else {
            byte
        })
    })
}

fn trim(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    output.put(match args.text("side")? {
        "start" => input.trim_ascii_start(),
        "end" => input.trim_ascii_end(),
        _ => input.trim_ascii(),
    })
}

/// Turns a position that may count from the end into an index of at most `length`.
fn index(position: i64, length: usize) -> usize {
    let distance = usize::try_from(position.unsigned_abs()).unwrap_or(usize::MAX);
    if position < 0 {
        length.saturating_sub(distance)
    } else {
        distance.min(length)
    }
}

fn slice(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let start = index(args.integer("start")?, input.len());
    let end = index(args.integer("end")?, input.len());
    output.put(input.get(start..end).unwrap_or_default())
}

fn replace(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let find = args.bytes("find")?;
    if find.is_empty() {
        return Err(TransformError::parameter("find", "must not be empty"));
    }
    put_joined(&parts(input, find), args.bytes("with")?, output)
}

fn repeat(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    // Repeating nothing would only waste time, and no limit would stop it.
    if input.is_empty() {
        return Ok(());
    }
    (0..args.count("count")?).try_for_each(|_| output.put(input))
}

fn pad(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let with = args.bytes("with")?;
    if with.is_empty() {
        return Err(TransformError::parameter("with", "must not be empty"));
    }
    let missing = args.count("length")?.saturating_sub(input.len());
    let at_start = args.text("side")? == "start";
    if !at_start {
        output.put(input)?;
    }
    with.iter()
        .cycle()
        .take(missing)
        .try_for_each(|&byte| output.put_byte(byte))?;
    if at_start {
        output.put(input)?;
    }
    Ok(())
}

fn part(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let parts = parts(input, separator(args)?);
    let position = args.integer("index")?;
    let distance = usize::try_from(position.unsigned_abs()).unwrap_or(usize::MAX);
    let found = if position < 0 {
        parts.len().checked_sub(distance)
    } else {
        Some(distance)
    }
    .and_then(|index| parts.get(index));
    output.put(found.ok_or(TransformError::input("the input has no such part"))?)
}

fn template(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let pieces = parts(args.bytes("text")?, PLACEHOLDER);
    if pieces.len() < 2 {
        return Err(TransformError::parameter("text", "must contain {input}"));
    }
    put_joined(&pieces, input, output)
}
