//! Items that Burp Suite saved as XML.
//!
//! SECURITY: such a file starts with a document type of its own. Only plain declarations of
//! elements are accepted in it. An entity, or anything that names another file, ends the import,
//! and no entity but the five of XML is ever replaced.

use data_encoding::BASE64;
use quick_xml::{Reader, events::Event};

use crate::{
    Entry, Found, ImportError, KEPT_AS_NOTE, Reason,
    message::is_scheme,
    wire::{Response, note},
};

const INVALID: ImportError = ImportError::Unreadable(Reason::BrokenXml);
const NOT_BURP: ImportError = ImportError::Unreadable(Reason::NotBurp);
/// Fields that repeat what the messages say.
const REPEATED: &[&str] = &[
    "url",
    "method",
    "path",
    "extension",
    "status",
    "responselength",
    "mimetype",
];

#[derive(Default)]
struct Field {
    name: String,
    ip: Option<String>,
    is_base64: bool,
    text: String,
}

pub(crate) fn read(file: &[u8], found: &mut Found<'_>) -> Result<(), ImportError> {
    let text = str::from_utf8(file).map_err(|_| ImportError::Unreadable(Reason::NotUtf8))?;
    let mut reader = Reader::from_str(text);
    let mut depth = 0_usize;
    let mut item: Option<Vec<Field>> = None;
    let mut field: Option<Field> = None;
    loop {
        let event = reader.read_event().map_err(|_| INVALID)?;
        match event {
            Event::DocType(declarations) => check_declarations(&declarations)?,
            Event::Start(tag) => {
                depth = depth.saturating_add(1);
                match (depth, tag.name().as_ref()) {
                    (1, "items") | (2, "item") => {
                        if depth == 2 {
                            item = Some(Vec::new());
                        }
                    }
                    (3, name) => {
                        let mut new = Field {
                            name: name.to_owned(),
                            ..Field::default()
                        };
                        for attribute in tag.attributes() {
                            let attribute = attribute.map_err(|_| INVALID)?;
                            match (attribute.key.as_ref(), attribute.value.as_ref()) {
                                ("base64", "true") => new.is_base64 = true,
                                ("ip", ip) => new.ip = Some(ip.to_owned()),
                                _ => {}
                            }
                        }
                        field = Some(new);
                    }
                    (1 | 2, _) => return Err(NOT_BURP),
                    _ => return Err(INVALID),
                }
            }
            Event::End(_) => {
                match depth {
                    3 => {
                        if let (Some(item), Some(field)) = (&mut item, field.take()) {
                            item.push(field);
                        }
                    }
                    2 => {
                        if let Some(fields) = item.take() {
                            match one(fields, found) {
                                Some(entry) => found.entry(entry)?,
                                None => found.leave_out(
                                    "item",
                                    "It has no request, or its request is not valid Base64.",
                                ),
                            }
                        }
                    }
                    _ => {}
                }
                depth = depth.saturating_sub(1);
            }
            Event::Text(text) => add(&mut field, &text),
            Event::CData(text) => add(&mut field, &text),
            Event::GeneralRef(name) => match resolve(&name) {
                Some(character) => add(&mut field, character.encode_utf8(&mut [0; 4])),
                None => {
                    return Err(ImportError::Unreadable(Reason::UsesEntity));
                }
            },
            Event::Eof if depth > 0 => return Err(INVALID),
            Event::Eof => return Ok(()),
            Event::Empty(_) | Event::Comment(_) | Event::Decl(_) | Event::PI(_) => {}
        }
    }
}

/// Burp declares its elements and attributes. Nothing else is allowed.
fn check_declarations(text: &str) -> Result<(), ImportError> {
    let text = text.to_ascii_uppercase();
    let is_plain = !["<!ENTITY", "SYSTEM", "PUBLIC", "%"]
        .iter()
        .any(|word| text.contains(word));
    if is_plain {
        Ok(())
    } else {
        Err(ImportError::Unreadable(Reason::DeclaresEntity))
    }
}

fn add(field: &mut Option<Field>, text: &str) {
    if let Some(field) = field {
        field.text.push_str(text);
    }
}

fn resolve(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => {
            let number = name.strip_prefix('#')?;
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16),
                None => number.parse(),
            };
            char::from_u32(code.ok()?).filter(|character| *character != '\0')
        }
    }
}

fn one(fields: Vec<Field>, found: &mut Found<'_>) -> Option<Entry> {
    let mut entry = Entry::default();
    for field in fields {
        let value = field.text.trim();
        match field.name.as_str() {
            "request" | "response" => {
                if field.text.is_empty() {
                    continue;
                }
                let bytes = if field.is_base64 {
                    BASE64.decode(value.as_bytes()).ok()
                } else {
                    let text = "The file holds a message as text, so single bytes can differ.";
                    note(&mut entry.notes, text);
                    Some(field.text.into_bytes())
                };
                if field.name == "request" {
                    entry.request = bytes?;
                } else if let Some(bytes) = bytes {
                    entry.response = Some(Response(bytes));
                } else {
                    let text = "The answer is not valid Base64 and was left out.";
                    note(&mut entry.notes, text);
                }
            }
            "protocol" => {
                let scheme = value.to_ascii_lowercase();
                entry.scheme = is_scheme(&scheme).then_some(scheme);
            }
            "host" => {
                entry.host = Some(value.to_owned()).filter(|host| !host.is_empty());
                if let Some(ip) = field.ip.filter(|ip| !ip.is_empty()) {
                    found.leave_out("ip", KEPT_AS_NOTE);
                    note(&mut entry.notes, &format!("ip: {ip}"));
                }
            }
            "port" => entry.port = value.parse().ok(),
            name if value.is_empty() || REPEATED.contains(&name) => {}
            name => {
                found.leave_out(name, KEPT_AS_NOTE);
                note(&mut entry.notes, &format!("{name}: {value}"));
            }
        }
    }
    (!entry.request.is_empty()).then_some(entry)
}
