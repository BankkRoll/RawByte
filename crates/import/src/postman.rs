//! Postman collections, version 2.
//!
//! SECURITY: a collection can hold scripts and name files of the person who opens it. Scripts are
//! kept as text in a note and never run. Files are named in a note and never opened.

use std::collections::HashMap;

use serde_json::{Map, Value};

use crate::{
    Entry, Found, ImportError, NOT_RUN, Reason, json,
    message::{Place, build, fit, has, is_method},
    take_list, take_object, take_text, text_of,
    wire::note,
};

const DEEPEST: usize = 32;
/// Bytes of one text after its variables were filled in. A short text can name a long value often.
const MOST_FILLED: usize = 1024 * 1024;
const FILE: &str = "It names a file on a computer. Rawbyte does not open it.";
const NOT_CLEAR: &str = "Its method, URL or a header cannot be written as an HTTP message.";

pub(crate) fn read(file: &[u8], found: &mut Found<'_>) -> Result<(), ImportError> {
    let mut collection = json(file)?;
    let schema = collection
        .get("info")
        .and_then(|info| info.get("schema"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    if !schema.contains("/v2.") {
        return Err(ImportError::Unreadable(Reason::NotPostman));
    }
    let variables = variables(take_list(&mut collection, "variable"));
    let items = take_list(&mut collection, "item");
    scripts(
        "collection",
        take_list(&mut collection, "event"),
        found,
        &mut Vec::new(),
    );
    for name in collection.keys().filter(|name| *name != "info") {
        found.leave_out(
            name,
            "It belongs to the whole collection and to no request.",
        );
    }
    folder(items, "", 0, &variables, found)
}

fn variables(list: Vec<Value>) -> HashMap<String, String> {
    list.into_iter()
        .filter_map(|variable| {
            let Value::Object(mut variable) = variable else {
                return None;
            };
            let value = text_of(&variable.remove("value")?);
            Some((take_text(&mut variable, "key")?, value))
        })
        .collect()
}

/// Fills in `{{name}}` once. A value is not looked at again, so it cannot grow without end.
fn fill(text: &str, variables: &HashMap<String, String>) -> Option<String> {
    let mut filled = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("{{") {
        filled.push_str(before);
        let known = after
            .split_once("}}")
            .and_then(|(name, after)| Some((variables.get(name.trim())?, after)));
        if let Some((value, after)) = known {
            filled.push_str(value);
            rest = after;
        } else {
            filled.push_str("{{");
            rest = after;
        }
        if filled.len() > MOST_FILLED {
            return None;
        }
    }
    filled.push_str(rest);
    Some(filled)
}

fn folder(
    items: Vec<Value>,
    path: &str,
    depth: usize,
    variables: &HashMap<String, String>,
    found: &mut Found<'_>,
) -> Result<(), ImportError> {
    if depth > DEEPEST {
        return Err(ImportError::Unreadable(Reason::TooDeep));
    }
    for item in items {
        let Value::Object(mut item) = item else {
            found.leave_out("item", "It is not an object.");
            continue;
        };
        let name = take_text(&mut item, "name").unwrap_or_default();
        let path = if path.is_empty() {
            name
        } else {
            format!("{path} / {name}")
        };
        if item.contains_key("item") {
            let inner = take_list(&mut item, "item");
            scripts(
                "folder",
                take_list(&mut item, "event"),
                found,
                &mut Vec::new(),
            );
            for name in item.keys() {
                found.leave_out(name, "It belongs to a folder and to no request.");
            }
            folder(inner, &path, depth.saturating_add(1), variables, found)?;
            continue;
        }
        let mut notes = Vec::new();
        note(&mut notes, &path);
        match one(item, variables, found, notes) {
            Some(entry) => found.entry(entry)?,
            None => found.leave_out("request", NOT_CLEAR),
        }
    }
    Ok(())
}

fn one(
    mut item: Map<String, Value>,
    variables: &HashMap<String, String>,
    found: &mut Found<'_>,
    mut notes: Vec<String>,
) -> Option<Entry> {
    scripts("request", take_list(&mut item, "event"), found, &mut notes);
    let mut request = match item.remove("request")? {
        Value::Object(request) => request,
        url @ Value::String(_) => Map::from_iter([("url".to_owned(), url)]),
        _ => return None,
    };
    let method = take_text(&mut request, "method").unwrap_or_else(|| "GET".to_owned());
    let method = fill(&method, variables).filter(|method| is_method(method))?;
    let url = match request.remove("url")? {
        Value::String(url) => url,
        Value::Object(mut url) => take_text(&mut url, "raw")?,
        _ => return None,
    };
    let url = fill(&url, variables)?;
    let place = place(&url)?;
    let mut headers = Vec::new();
    for header in take_list(&mut request, "header") {
        let Value::Object(mut header) = header else {
            continue;
        };
        let name = take_text(&mut header, "key").unwrap_or_default();
        let value = take_text(&mut header, "value").unwrap_or_default();
        if header.get("disabled") == Some(&Value::Bool(true)) {
            note(
                &mut notes,
                &format!("Header that was turned off: {name}: {value}"),
            );
        } else if !name.is_empty() {
            headers.push((fill(&name, variables)?, fill(&value, variables)?));
        }
    }
    if !has(&headers, "host") && !place.authority.is_empty() {
        headers.insert(0, ("Host".to_owned(), place.authority.clone()));
    }
    let body = body(
        take_object(&mut request, "body"),
        &mut headers,
        found,
        &mut notes,
    );
    let body = fill(&body, variables)?.into_bytes();
    if !body.is_empty() {
        fit(&mut headers, &body, false);
    }
    let sent = build(
        &format!("{method} {} HTTP/1.1", place.target),
        &headers,
        &body,
    )?;
    let mut entry = place.entry(sent);
    found.rest("request.", request, &mut notes);
    found.rest("", item, &mut notes);
    entry.notes = notes;
    Some(entry)
}

/// A URL often begins with a variable that the collection does not define, and may leave out the
/// scheme. The host is then unknown, but the request is still worth keeping.
fn place(url: &str) -> Option<Place> {
    let url = url.replace(' ', "%20");
    if let Some(place) = Place::parse(&url) {
        return Some(place);
    }
    let (authority, _) = url.split_once('/').unwrap_or((&url, ""));
    if authority.contains("://") || authority.is_empty() {
        return None;
    }
    let mut place = Place::parse(&format!("http://{url}"))?;
    place.scheme = None;
    place.port = None;
    if authority.contains("{{") {
        place.host = None;
    }
    Some(place)
}

fn body(
    mut body: Map<String, Value>,
    headers: &mut Vec<(String, String)>,
    found: &mut Found<'_>,
    notes: &mut Vec<String>,
) -> String {
    let mode = take_text(&mut body, "mode").unwrap_or_default();
    let mut typed = |name: &str| {
        if !has(headers, "content-type") {
            headers.push(("Content-Type".to_owned(), name.to_owned()));
        }
    };
    let text = match mode.as_str() {
        "raw" => take_text(&mut body, "raw").unwrap_or_default(),
        "urlencoded" => {
            typed("application/x-www-form-urlencoded");
            let pairs: Vec<String> = take_list(&mut body, "urlencoded")
                .into_iter()
                .filter_map(|pair| {
                    let Value::Object(mut pair) = pair else {
                        return None;
                    };
                    if pair.get("disabled") == Some(&Value::Bool(true)) {
                        return None;
                    }
                    let name = take_text(&mut pair, "key")?;
                    let value = take_text(&mut pair, "value").unwrap_or_default();
                    Some(format!("{}={}", escape(&name), escape(&value)))
                })
                .collect();
            pairs.join("&")
        }
        "graphql" => {
            typed("application/json");
            let mut graphql = take_object(&mut body, "graphql");
            let variables = take_text(&mut graphql, "variables").unwrap_or_default();
            let variables = serde_json::from_str(&variables).unwrap_or(Value::Null);
            graphql.insert("variables".to_owned(), variables);
            Value::Object(graphql).to_string()
        }
        _ => String::new(),
    };
    let names_file = mode == "file" || body.values().any(names_file);
    if names_file {
        found.leave_out("request.body", FILE);
        note(
            notes,
            &format!(
                "The body names a file, which was not opened: {}",
                Value::Object(body)
            ),
        );
    } else {
        found.rest("request.body.", body, notes);
    }
    text
}

fn names_file(value: &Value) -> bool {
    value
        .as_array()
        .into_iter()
        .flatten()
        .any(|part| part.get("src").is_some_and(|src| !src.is_null()))
}

/// Form encoding that leaves variables readable.
fn escape(text: &str) -> String {
    let mut escaped = String::new();
    for character in text.chars() {
        if character.is_ascii_alphanumeric() || "-_.*{}".contains(character) {
            escaped.push(character);
        } else if character == ' ' {
            escaped.push('+');
        } else {
            for byte in character.encode_utf8(&mut [0; 4]).bytes() {
                escaped.push('%');
                escaped.push_str(&data_encoding::HEXUPPER.encode(&[byte]));
            }
        }
    }
    escaped
}

fn scripts(owner: &str, events: Vec<Value>, found: &mut Found<'_>, notes: &mut Vec<String>) {
    for event in events {
        let Some(script) = event.get("script") else {
            continue;
        };
        let text = match script.get("exec") {
            Some(Value::Array(lines)) => {
                let lines: Vec<String> = lines.iter().map(text_of).collect();
                lines.join("\n")
            }
            Some(other) => text_of(other),
            None if script.get("src").is_some() => {
                found.leave_out("script", FILE);
                continue;
            }
            None => continue,
        };
        if text.trim().is_empty() {
            continue;
        }
        let when = event.get("listen").and_then(Value::as_str).unwrap_or("?");
        found.leave_out(
            &format!("script of a {owner}"),
            if owner == "request" {
                NOT_RUN
            } else {
                KEPT_NOWHERE
            },
        );
        note(
            notes,
            &format!("Script of the file ({when}), which never runs:\n{text}"),
        );
    }
}

const KEPT_NOWHERE: &str =
    "Rawbyte does not run scripts of an imported file, and this one belongs to no request.";
