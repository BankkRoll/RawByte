//! YAML 1.2 to JSON and back.

use std::collections::HashMap;

use saphyr_parser::{Event, Parser, ScalarStyle, Tag};

use super::{
    Builtin, Outcome, builtin,
    node::{Meter, Node, Reserved, put_json_text, read_json, write_json},
    utf8,
};
use crate::{Accepts, Definition, Group, Sink, TransformError};

const INVALID: TransformError = TransformError::input("the input is not valid YAML");

pub(super) fn transforms() -> Vec<Builtin> {
    let define = |name: &'static str, summary: &'static str| {
        Definition::new(name, Group::StructuredData, summary).accepts(Accepts::Format)
    };
    vec![
        builtin(
            define("yaml_to_json", "Convert one YAML document to JSON")
                .roughly_undone_by("json_to_yaml"),
            |_, input, output| {
                let text = utf8(input)?;
                let node = Reader {
                    parser: Parser::new_from_str(text),
                    anchors: HashMap::new(),
                    meter: Meter::new(*output.budget()),
                }
                .document()?;
                write_json(&node, output)
            },
        ),
        builtin(
            define(
                "json_to_yaml",
                "Convert JSON to YAML, with all text in quotes",
            )
            .roughly_undone_by("yaml_to_json"),
            |_, input, output| {
                let node = read_json(input, *output.budget(), Reserved::Ordinary)?;
                write(&node, 0, output)?;
                output.put(b"\n")
            },
        ),
    ]
}

struct Reader<'t, 'b> {
    parser: Parser<'t, saphyr_parser::StrInput<'t>>,
    /// Finished values that an alias may refer to.
    anchors: HashMap<usize, Node>,
    meter: Meter<'b>,
}

impl<'t> Reader<'t, '_> {
    fn event(&mut self) -> Result<Event<'t>, TransformError> {
        match self.parser.next_event() {
            Some(Ok((event, _))) => Ok(event),
            Some(Err(_)) | None => Err(INVALID),
        }
    }

    fn document(mut self) -> Result<Node, TransformError> {
        let mut document = None;
        loop {
            match self.event()? {
                Event::StreamEnd => return Ok(document.unwrap_or(Node::Null)),
                Event::DocumentStart(_) if document.is_some() => {
                    return Err(TransformError::input(
                        "the input holds more than one YAML document",
                    ));
                }
                Event::DocumentStart(_) => {
                    let first = self.event()?;
                    document = Some(self.value(first, 0)?);
                }
                _ => {}
            }
        }
    }

    fn value(&mut self, event: Event<'t>, depth: usize) -> Result<Node, TransformError> {
        self.meter.item(depth)?;
        let below = depth.saturating_add(1);
        let (node, anchor) = match event {
            Event::Alias(anchor) => {
                // An anchor that contains itself is not finished yet, so it is not found.
                let node = self.anchors.get(&anchor).ok_or(TransformError::input(
                    "an alias refers to a value that contains it",
                ))?;
                // SECURITY: a few nested aliases can stand for billions of values. Every copy
                // counts toward the limits before it is made.
                self.meter.copy(node, depth)?;
                return Ok(node.clone());
            }
            Event::Scalar(text, style, anchor, tag) => {
                (scalar(&text, style, tag.as_deref()), anchor)
            }
            Event::SequenceStart(anchor, _) => {
                let mut nodes = Vec::new();
                loop {
                    match self.event()? {
                        Event::SequenceEnd => break,
                        event => nodes.push(self.value(event, below)?),
                    }
                }
                (Node::List(nodes), anchor)
            }
            Event::MappingStart(anchor, _) => {
                let mut entries = Vec::new();
                loop {
                    let key = match self.event()? {
                        Event::MappingEnd => break,
                        event => key(self.value(event, below)?)?,
                    };
                    let event = self.event()?;
                    entries.push((key, self.value(event, below)?));
                }
                (Node::Map(entries), anchor)
            }
            _ => return Err(INVALID),
        };
        if anchor > 0 {
            self.meter.copy(&node, depth)?;
            self.anchors.insert(anchor, node.clone());
        }
        Ok(node)
    }
}

/// JSON allows only text as a key.
fn key(node: Node) -> Result<Node, TransformError> {
    Ok(Node::Text(match node {
        Node::Text(text) | Node::Decimal(text) => text,
        Node::Integer(value) => value.to_string(),
        Node::Float(value) => value.to_string(),
        Node::Bool(value) => value.to_string(),
        Node::Null => "null".to_owned(),
        _ => {
            return Err(TransformError::input(
                "a list or map is used as a key, which JSON does not allow",
            ));
        }
    }))
}

/// Finds the type of a scalar with the YAML 1.2 core schema.
fn scalar(text: &str, style: ScalarStyle, tag: Option<&Tag>) -> Node {
    let is_text = tag.is_some_and(|tag| tag.is_yaml_core_schema() && tag.suffix == "str");
    if style != ScalarStyle::Plain || is_text {
        return Node::Text(text.to_owned());
    }
    match text {
        "" | "~" | "null" | "Null" | "NULL" => return Node::Null,
        "true" | "True" | "TRUE" => return Node::Bool(true),
        "false" | "False" | "FALSE" => return Node::Bool(false),
        ".nan" | ".NaN" | ".NAN" => return Node::Float(f64::NAN),
        _ => {}
    }
    let (negative, unsigned) = match text.strip_prefix(['-', '+']) {
        Some(rest) => (text.starts_with('-'), rest),
        None => (false, text),
    };
    if matches!(unsigned, ".inf" | ".Inf" | ".INF") {
        return Node::Float(if negative {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        });
    }
    let radix = |prefix: &str, radix: u32| {
        text.strip_prefix(prefix)
            .filter(|digits| digits.chars().all(|digit| digit.is_digit(radix)))
            .and_then(|digits| i128::from_str_radix(digits, radix).ok())
    };
    if let Some(value) = radix("0x", 16).or_else(|| radix("0o", 8)) {
        return Node::Integer(value);
    }
    let numeric = unsigned.contains(|c: char| c.is_ascii_digit())
        && !unsigned.starts_with(['e', 'E'])
        && unsigned
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | 'e' | 'E' | '+' | '-'));
    if numeric {
        if let Ok(value) = text.parse() {
            return Node::Integer(value);
        }
        if let Ok(value) = text.parse::<f64>()
            && value.is_finite()
        {
            return Node::Float(value);
        }
    }
    Node::Text(text.to_owned())
}

/// Writes a value in block style, starting on the current line.
fn write(node: &Node, depth: usize, output: &mut Sink<'_>) -> Outcome {
    let new_line = |output: &mut Sink<'_>| -> Outcome {
        output.put(b"\n")?;
        output.put(&vec![b' '; depth.saturating_mul(2)])
    };
    match node {
        Node::List(nodes) if !nodes.is_empty() => {
            for (index, node) in nodes.iter().enumerate() {
                if index > 0 {
                    new_line(output)?;
                }
                output.put(b"- ")?;
                write(node, depth.saturating_add(1), output)?;
            }
            Ok(())
        }
        Node::Map(entries) if !entries.is_empty() => {
            for (index, (key, value)) in entries.iter().enumerate() {
                if index > 0 {
                    new_line(output)?;
                }
                write(key, depth, output)?;
                output.put(b":")?;
                let nested = match value {
                    Node::List(nodes) => !nodes.is_empty(),
                    Node::Map(entries) => !entries.is_empty(),
                    _ => false,
                };
                if nested {
                    output.put(b"\n")?;
                    output.put(&vec![b' '; depth.saturating_add(1).saturating_mul(2)])?;
                } else {
                    output.put(b" ")?;
                }
                write(value, depth.saturating_add(1), output)?;
            }
            Ok(())
        }
        // A JSON string is also a valid YAML string in double quotes. The quotes keep text such as
        // `no` or `1.0` from being read as another type.
        Node::Text(text) => put_json_text(text, output),
        other => write_json(other, output),
    }
}
