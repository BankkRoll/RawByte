//! HTTP archives of browsers and proxies.
//!
//! An archive holds fields and not bytes, so the messages are built again. The body of an answer is
//! stored without its encoding, and the headers that described it are changed to fit.

use data_encoding::BASE64;
use serde_json::{Map, Value};

use crate::{
    Entry, Found, ImportError, Reason, json,
    message::{Place, build, fit, has, is_method},
    take_list, take_object, take_text,
    wire::{Response, note},
};

const NOT_CLEAR: &str = "It cannot be written as an HTTP message without a second reading.";

pub(crate) fn read(file: &[u8], found: &mut Found<'_>) -> Result<(), ImportError> {
    let mut log = take_object(&mut json(file)?, "log");
    let Some(Value::Array(entries)) = log.remove("entries") else {
        return Err(ImportError::Unreadable(Reason::NotHar));
    };
    for name in log.keys().filter(|name| *name != "version") {
        found.leave_out(
            &format!("log.{name}"),
            "It describes the file and no request.",
        );
    }
    for entry in entries {
        match entry {
            Value::Object(fields) => {
                if let Some(entry) = one(fields, found) {
                    found.entry(entry)?;
                } else {
                    found.leave_out("entry", NOT_CLEAR);
                }
            }
            _ => found.leave_out("entry", "It is not an object."),
        }
    }
    Ok(())
}

fn one(mut fields: Map<String, Value>, found: &mut Found<'_>) -> Option<Entry> {
    let mut notes = Vec::new();
    let mut request = take_object(&mut fields, "request");
    let method = take_text(&mut request, "method").filter(|method| is_method(method))?;
    let url = take_text(&mut request, "url")?;
    let place = Place::parse(&url).filter(|place| place.host.is_some())?;
    if let Some(user) = &place.user {
        note(&mut notes, &format!("Sign-in in the URL: {user}"));
    }
    let version = take_text(&mut request, "httpVersion").unwrap_or_default();
    note_version(&version, &mut notes);
    let mut headers = headers(&mut request);
    if !has(&headers, "host") {
        headers.insert(0, ("Host".to_owned(), place.authority.clone()));
    }
    let mut post = take_object(&mut request, "postData");
    let body = body(&mut post)?;
    if !body.is_empty() || has(&headers, "content-length") {
        note_removed(fit(&mut headers, &body, false), "request", &mut notes);
    }
    // These repeat what the URL, the headers and the body say.
    for repeated in ["queryString", "cookies", "headersSize", "bodySize"] {
        request.remove(repeated);
    }
    if !body.is_empty() {
        post.remove("params");
        post.remove("mimeType");
    }
    let first = format!("{method} {} HTTP/1.1", place.target);
    let sent = build(&first, &headers, &body)?;

    let mut answer = take_object(&mut fields, "response");
    let response = response(&mut answer, &mut notes);
    let started = take_text(&mut fields, "startedDateTime");
    let mut entry = place.entry(sent);
    entry.started_ms = started
        .and_then(|time| time.parse::<jiff::Timestamp>().ok())
        .map(jiff::Timestamp::as_millisecond);
    entry.duration_ms = fields
        .remove("time")
        .and_then(|time| time.as_f64())
        .filter(|time| *time >= 0.0)
        .map(whole);
    entry.response = response.map(Response);
    // Parts of the time above, and what a browser had in its cache.
    for repeated in ["timings", "cache"] {
        if fields.remove(repeated).is_some() {
            found.leave_out(repeated, "Rawbyte keeps the whole time of a request only.");
        }
    }
    found.rest("request.postData.", post, &mut notes);
    found.rest("request.", request, &mut notes);
    found.rest("response.", answer, &mut notes);
    found.rest("", fields, &mut notes);
    entry.notes = notes;
    Some(entry)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "it is not negative, and a conversion from a decimal number stops at the largest value"
)]
fn whole(time: f64) -> u64 {
    time as u64
}

/// The answer, or nothing when the request failed or the answer is not clear.
fn response(answer: &mut Map<String, Value>, notes: &mut Vec<String>) -> Option<Vec<u8>> {
    let status = answer.get("status").and_then(Value::as_u64)?;
    if !(100..=999).contains(&status) {
        return None;
    }
    answer.remove("status");
    let text = take_text(answer, "statusText").unwrap_or_default();
    answer.remove("httpVersion");
    let mut headers = headers(answer);
    let mut content = take_object(answer, "content");
    let body = body(&mut content);
    if body.is_none() {
        note(
            notes,
            "The body of the answer is not valid Base64 and was left out.",
        );
    }
    let body = body.unwrap_or_default();
    if body.is_empty() {
        let is_expected = content.get("size").and_then(Value::as_i64) > Some(0);
        if is_expected {
            note(notes, "The file does not hold the body of the answer.");
        }
    } else {
        note_removed(fit(&mut headers, &body, true), "answer", notes);
    }
    for repeated in ["cookies", "headersSize", "bodySize", "redirectURL"] {
        answer.remove(repeated);
    }
    let first = format!("HTTP/1.1 {status} {text}");
    let message = build(&first, &headers, &body);
    if message.is_none() {
        note(
            notes,
            "The answer cannot be written as an HTTP message and was left out.",
        );
    }
    message
}

/// Headers in their order. Those of HTTP/2 that begin with a colon are part of the first line.
fn headers(fields: &mut Map<String, Value>) -> Vec<(String, String)> {
    take_list(fields, "headers")
        .into_iter()
        .filter_map(|header| {
            let Value::Object(mut header) = header else {
                return None;
            };
            Some((
                take_text(&mut header, "name")?,
                take_text(&mut header, "value").unwrap_or_default(),
            ))
        })
        .filter(|(name, _)| !name.starts_with(':'))
        .collect()
}

/// The text of a body as bytes. `None` when it is said to be Base64 and is not.
fn body(fields: &mut Map<String, Value>) -> Option<Vec<u8>> {
    let text = take_text(fields, "text").unwrap_or_default();
    match take_text(fields, "encoding").as_deref() {
        Some("base64") => BASE64.decode(text.as_bytes()).ok(),
        _ => Some(text.into_bytes()),
    }
}

fn note_version(version: &str, notes: &mut Vec<String>) {
    let is_first = version.is_empty() || version.to_ascii_lowercase().starts_with("http/1");
    if !is_first {
        note(
            notes,
            &format!("It was sent with {version} and is written here as HTTP/1.1."),
        );
    }
}

fn note_removed(removed: Vec<(String, String)>, message: &str, notes: &mut Vec<String>) {
    for (name, value) in removed {
        let text =
            format!("Header of the {message} that did not fit the stored body: {name}: {value}");
        note(notes, &text);
    }
}
