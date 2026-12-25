//! XML layout, SAML messages, and CSV.

use data_encoding::{BASE64, BASE64_NOPAD};
use flate2::Compression;
use quick_xml::{Reader, Writer, events::Event};

use super::{
    Builtin, Outcome, builtin, compression, encoding,
    node::{Meter, Node, Reserved, put_json_text, read_json},
    utf8,
};
use crate::{Accepts, Args, Definition, Group, ParamKind, Sink, TransformError};

pub(super) fn transforms() -> Vec<Builtin> {
    let define = |name: &'static str, summary: &'static str| {
        Definition::new(name, Group::StructuredData, summary).accepts(Accepts::Format)
    };
    let delimiter = |definition: Definition| {
        definition.optional(
            "delimiter",
            ParamKind::Text,
            ",",
            "One byte between two cells",
        )
    };
    vec![
        builtin(
            define(
                "xml_format",
                "Indent XML. This breaks a signature inside it",
            )
            .alias("xml")
            .roughly_undone_by("xml_minify")
            .optional(
                "indent",
                ParamKind::Integer { min: 0, max: 8 },
                2,
                "Spaces per level",
            ),
            |args, input, output| layout_xml(input, Some(args.count("indent")?), output),
        ),
        builtin(
            define(
                "xml_minify",
                "Remove white space between XML tags. This breaks a signature inside it",
            )
            .roughly_undone_by("xml_format"),
            |_, input, output| layout_xml(input, None, output),
        ),
        builtin(
            Definition::new(
                "saml_redirect_encode",
                Group::StructuredData,
                "Deflate and Base64, as in a SAML redirect. URL-encode the result for a query",
            )
            .undone_by("saml_redirect_decode"),
            |_, input, output| {
                let mut compressed = Sink::new(*output.budget());
                compression::deflate(Compression::default(), input, &mut compressed)?;
                encoding::encode(&BASE64, &compressed.into_bytes(), output)
            },
        ),
        builtin(
            define(
                "saml_redirect_decode",
                "Base64 and inflate a SAML redirect message. URL-decode it first",
            )
            .roughly_undone_by("saml_redirect_encode"),
            |_, input, output| {
                let mut compressed = Sink::new(*output.budget());
                encoding::decode_strict(&BASE64_NOPAD, 4, input, &mut compressed)?;
                compression::inflate(false, &compressed.into_bytes(), output)
                    .map_err(TransformError::without_position)
            },
        ),
        builtin(
            delimiter(define("csv_to_json", "Convert CSV to JSON"))
                .roughly_undone_by("json_to_csv")
                .optional(
                    "header",
                    ParamKind::Switch,
                    false,
                    "Use the first row as names and write objects",
                ),
            csv_to_json,
        ),
        builtin(
            delimiter(define("json_to_csv", "Convert a JSON list of rows to CSV"))
                .roughly_undone_by("csv_to_json"),
            json_to_csv,
        ),
    ]
}

/// Entities and document types are copied and never expanded or loaded.
fn layout_xml(input: &[u8], indent: Option<usize>, output: &mut Sink<'_>) -> Outcome {
    let budget = *output.budget();
    let mut meter = Meter::new(budget);
    let mut reader = Reader::from_reader(input);
    let mut writer = match indent {
        Some(indent) => Writer::new_with_indent(&mut *output, b' ', indent),
        None => Writer::new(&mut *output),
    };
    let mut depth = 0_usize;
    let mut elements = 0_usize;
    let mut after_text = false;
    let mut space = None;
    let result = loop {
        let event = reader.read_event().map_err(|_| {
            let position = usize::try_from(reader.error_position()).unwrap_or(usize::MAX);
            TransformError::input_at("the input is not well-formed XML", position)
        })?;
        meter.item(depth)?;
        let mut is_text = false;
        match &event {
            Event::Start(_) => {
                depth = depth.saturating_add(1);
                elements = elements.saturating_add(1);
            }
            Event::Empty(_) => elements = elements.saturating_add(1),
            Event::End(_) => depth = depth.saturating_sub(1),
            // An entity such as `&amp;` splits text, and spaces next to it are part of the text.
            Event::GeneralRef(_) | Event::CData(_) => is_text = true,
            Event::Text(text) => {
                is_text = !text.bytes().all(|byte| byte.is_ascii_whitespace());
                if !is_text && !after_text {
                    space = Some(event);
                    continue;
                }
            }
            Event::Eof if depth > 0 => {
                return Err(TransformError::input("an XML element is never closed"));
            }
            Event::Eof if elements == 0 => {
                return Err(TransformError::input("the input has no XML element"));
            }
            Event::Eof => break Ok(()),
            _ => {}
        }
        if let Some(space) = space.take()
            && is_text
            && let Err(error) = writer.write_event(space)
        {
            break Err(error);
        }
        after_text = is_text;
        if let Err(error) = writer.write_event(event) {
            break Err(error);
        }
    };
    drop(writer);
    result.map_err(|_| output.take_failure(TransformError::input("the XML cannot be written")))
}

fn delimiter(args: &Args<'_>) -> Result<u8, TransformError> {
    match args.bytes("delimiter")? {
        [byte] if !b"\"\r\n".contains(byte) => Ok(*byte),
        _ => Err(TransformError::parameter(
            "delimiter",
            "must be one byte and not a quote or line break",
        )),
    }
}

fn csv_to_json(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    let has_header = args.switch("header")?;
    let mut meter = Meter::new(*output.budget());
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(delimiter(args)?)
        .from_reader(input);
    let mut names: Option<Vec<String>> = None;
    let mut row = csv::ByteRecord::new();
    let mut first = true;
    output.put(b"[")?;
    while reader
        .read_byte_record(&mut row)
        .map_err(|_| TransformError::input("the input is not valid CSV"))?
    {
        meter.item(1)?;
        let cells = row
            .iter()
            .map(|cell| utf8(cell).map_err(|_| TransformError::input("a cell is not valid UTF-8")))
            .collect::<Result<Vec<&str>, _>>()?;
        if has_header && names.is_none() {
            names = Some(cells.into_iter().map(str::to_owned).collect());
            continue;
        }
        if !std::mem::take(&mut first) {
            output.put(b",")?;
        }
        if let Some(names) = &names
            && names.len() != cells.len()
        {
            return Err(TransformError::input(
                "a row has a different number of cells than the header",
            ));
        }
        output.put(if has_header { b"{" } else { b"[" })?;
        for (index, cell) in cells.into_iter().enumerate() {
            meter.item(2)?;
            if index > 0 {
                output.put(b",")?;
            }
            if let Some(name) = names.as_ref().and_then(|names| names.get(index)) {
                put_json_text(name, output)?;
                output.put(b":")?;
            }
            put_json_text(cell, output)?;
        }
        output.put(if has_header { b"}" } else { b"]" })?;
    }
    output.put(b"]")
}

fn json_to_csv(args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
    const ROWS: TransformError =
        TransformError::input("a list of lists, or a list of objects, is expected");
    let delimiter = delimiter(args)?;
    let Node::List(rows) = read_json(input, *output.budget(), Reserved::Ordinary)? else {
        return Err(ROWS);
    };
    let mut writer = csv::WriterBuilder::new()
        .flexible(true)
        .delimiter(delimiter)
        .from_writer(&mut *output);
    let mut names: Option<Vec<&Node>> = None;
    let mut result = Ok(());
    for (index, row) in rows.iter().enumerate() {
        let cells: Result<_, TransformError> = match row {
            Node::List(cells) if names.is_none() => cells.iter().map(cell).collect(),
            Node::Map(entries) if index == 0 || names.is_some() => {
                let header =
                    names.get_or_insert_with(|| entries.iter().map(|(key, _)| key).collect());
                if index == 0 {
                    let header: Result<Vec<_>, _> = header.iter().copied().map(cell).collect();
                    result = writer.write_record(header?);
                }
                if !entries
                    .iter()
                    .map(|(key, _)| key)
                    .eq(header.iter().copied())
                {
                    return Err(TransformError::input(
                        "every object needs the same names in the same order",
                    ));
                }
                entries.iter().map(|(_, value)| cell(value)).collect()
            }
            _ => return Err(ROWS),
        };
        let cells: Vec<String> = cells?;
        result = result.and_then(|()| writer.write_record(&cells));
        if result.is_err() {
            break;
        }
    }
    let flushed = writer.flush().is_ok();
    // `into_inner` would flush again, and dropping the writer ends its hold on the output.
    drop(writer);
    if result.is_ok() && flushed {
        Ok(())
    } else {
        Err(output.take_failure(TransformError::input("the rows cannot be written as CSV")))
    }
}

fn cell(node: &Node) -> Result<String, TransformError> {
    Ok(match node {
        Node::Text(text) | Node::Decimal(text) => text.clone(),
        Node::Integer(value) => value.to_string(),
        Node::Bool(value) => value.to_string(),
        Node::Null => String::new(),
        _ => {
            return Err(TransformError::input(
                "a cell holds a list or object, which CSV does not allow",
            ));
        }
    })
}
