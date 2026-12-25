//! JSON layout. Numbers, escapes, repeated keys and key order are kept exactly.

use super::{
    Builtin, Outcome, builtin,
    node::{Meter, check_json},
};
use crate::{Accepts, Args, Definition, Group, ParamKind, Sink};

pub(super) fn transforms() -> Vec<Builtin> {
    let define = |name: &'static str, summary: &'static str| {
        Definition::new(name, Group::StructuredData, summary).accepts(Accepts::Format)
    };
    vec![
        builtin(
            define("json_format", "Indent JSON without changing any value")
                .alias("json")
                .roughly_undone_by("json_minify")
                .optional(
                    "indent",
                    ParamKind::Integer { min: 0, max: 8 },
                    2,
                    "Spaces per level",
                ),
            |args, input, output| {
                let indent = args.count("indent")?;
                layout(input, Some(indent), output)
            },
        ),
        builtin(
            define(
                "json_minify",
                "Remove white space from JSON without changing any value",
            )
            .roughly_undone_by("json_format"),
            |_: &Args<'_>, input, output| layout(input, None, output),
        ),
    ]
}

/// Copies every token of valid JSON and replaces the white space between them.
fn layout(input: &[u8], indent: Option<usize>, output: &mut Sink<'_>) -> Outcome {
    check_json(input)?;
    let mut meter = Meter::new(*output.budget());
    let new_line = |depth: usize, output: &mut Sink<'_>| -> Outcome {
        if let Some(indent) = indent {
            output.put(b"\n")?;
            output.put(&vec![b' '; indent.saturating_mul(depth)])?;
        }
        Ok(())
    };
    let mut depth = 0_usize;
    let mut in_string = false;
    let mut escaped = false;
    // Set after an opening bracket, so that empty lists and objects stay on one line.
    let mut opened = false;
    for &byte in input {
        if in_string {
            output.put_byte(byte)?;
            in_string = escaped || byte != b'"';
            escaped = !escaped && byte == b'\\';
            continue;
        }
        if byte.is_ascii_whitespace() {
            continue;
        }
        let closes = matches!(byte, b'}' | b']');
        if closes {
            depth = depth.saturating_sub(1);
        }
        if opened != closes {
            new_line(depth, output)?;
        }
        opened = matches!(byte, b'{' | b'[');
        in_string = byte == b'"';
        output.put_byte(byte)?;
        match byte {
            b'{' | b'[' => {
                depth = depth.saturating_add(1);
                meter.item(depth)?;
            }
            b',' => {
                meter.item(depth)?;
                new_line(depth, output)?;
            }
            b':' if indent.is_some() => output.put(b" ")?,
            _ => {}
        }
    }
    Ok(())
}
