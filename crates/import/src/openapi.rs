//! Descriptions of an API: `OpenAPI` 3 and Swagger 2, as JSON or YAML.
//!
//! Each operation becomes one request with its path parameters still in braces.
//!
//! SECURITY: a description can refer to other files and addresses. Only references inside the
//! file are followed, and only one step.

use rawbyte_secrets::{AccessLog, AccessReason, Label};
use rawbyte_transform::{
    Access, Budget, Chain, Generated, Limits, Registry, Scopes, StepSpec, Value as Input,
};
use serde_json::{Map, Value};

use crate::{
    Entry, Found, ImportError, Reason, json,
    message::{Place, build, fit},
    take_list, take_object, take_text, text_of,
    wire::note,
};

const METHODS: [&str; 8] = [
    "get", "put", "post", "delete", "options", "head", "patch", "trace",
];
const OUTSIDE: &str = "It refers to another file or address. Rawbyte does not open it.";
const NOT_CLEAR: &str = "Its path or a parameter cannot be written as an HTTP message.";
const DESCRIPTION: &str = "It describes the API and no single request.";

/// A YAML file holds no secret that Rawbyte knows.
struct NoSecrets;

impl AccessLog for NoSecrets {
    fn record(&self, _: &Label, _: AccessReason) {}
}

pub(crate) fn read(file: &[u8], found: &mut Found<'_>) -> Result<(), ImportError> {
    let mut api = if file.trim_ascii_start().starts_with(b"{") {
        json(file)?
    } else {
        let Value::Object(api) = plain(Value::Object(json(&yaml(file)?)?)) else {
            return Err(ImportError::Unreadable(Reason::NotOpenApi));
        };
        api
    };
    if !(api.contains_key("openapi") || api.contains_key("swagger")) {
        return Err(ImportError::Unreadable(Reason::NotOpenApi));
    }
    let base = base(&api);
    let paths = take_object(&mut api, "paths");
    for name in api.keys() {
        if ![
            "openapi", "swagger", "info", "servers", "host", "basePath", "schemes",
        ]
        .contains(&name.as_str())
        {
            found.leave_out(name, DESCRIPTION);
        }
    }
    for (path, operations) in paths {
        let Value::Object(mut operations) = operations else {
            found.leave_out("path", NOT_CLEAR);
            continue;
        };
        if operations.remove("$ref").is_some() {
            found.leave_out("$ref", OUTSIDE);
        }
        let shared = take_list(&mut operations, "parameters");
        for method in METHODS {
            let operation = take_object(&mut operations, method);
            if operation.is_empty() {
                continue;
            }
            match one(&api, &base, &path, method, operation, &shared, found) {
                Some(entry) => found.entry(entry)?,
                None => found.leave_out("operation", NOT_CLEAR),
            }
        }
        for name in operations.keys() {
            found.leave_out(&format!("path.{name}"), DESCRIPTION);
        }
    }
    Ok(())
}

/// SECURITY: a few nested aliases can stand for billions of values. The converter counts each copy
/// before it makes one.
fn yaml(file: &[u8]) -> Result<Vec<u8>, ImportError> {
    let invalid = || ImportError::Unreadable(Reason::BrokenYaml);
    let limits = Limits::default();
    let chain = Chain::new(
        [StepSpec::new("yaml_to_json")],
        &Registry::standard(),
        &limits,
    )
    .map_err(|_| invalid())?;
    let generated = Generated::at(rawbyte_core::Timestamp::from_millis(0));
    let source = Scopes {
        generated: Some(&generated),
        ..Scopes::default()
    };
    let access = Access {
        reason: AccessReason::Transform,
        log: &NoSecrets,
    };
    let run = chain
        .run(&Input::text(file), &source, Budget::new(limits), access)
        .map_err(|_| invalid())?;
    if run.failure.is_some() {
        return Err(invalid());
    }
    let json = run.outputs.last().and_then(|output| output.visible());
    json.map(<[u8]>::to_vec).ok_or_else(invalid)
}

/// Turns `{"$map": [[name, value]]}` back into an object. The converter writes maps like that when a
/// name in them starts with `$`, as in `$ref`.
fn plain(value: Value) -> Value {
    match value {
        Value::Array(list) => Value::Array(list.into_iter().map(plain).collect()),
        Value::Object(mut fields) => {
            if fields.len() == 1
                && let Some(Value::Array(pairs)) = fields.remove("$map")
            {
                fields = pairs
                    .into_iter()
                    .filter_map(|pair| {
                        let Value::Array(pair) = pair else {
                            return None;
                        };
                        let [name, value] = <[Value; 2]>::try_from(pair).ok()?;
                        Some((text_of(&name), value))
                    })
                    .collect();
            }
            let fields = fields.into_iter().map(|(name, value)| (name, plain(value)));
            Value::Object(fields.collect())
        }
        other => other,
    }
}

/// The address in front of every path.
fn base(api: &Map<String, Value>) -> String {
    let text = |name: &str| api.get(name).and_then(Value::as_str);
    let server = api.get("servers").and_then(|servers| servers.get(0));
    let base = if let Some(server) = server {
        let mut url = server
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let variables = server.get("variables").and_then(Value::as_object);
        for (name, variable) in variables.into_iter().flatten().take(20) {
            if let Some(value) = variable.get("default").and_then(Value::as_str)
                && value.len() < 1000
            {
                url = url.replacen(&format!("{{{name}}}"), value, 1);
            }
        }
        url
    } else if let Some(host) = text("host") {
        let scheme = api
            .get("schemes")
            .and_then(|schemes| schemes.get(0))
            .and_then(Value::as_str)
            .unwrap_or("https");
        format!("{scheme}://{host}{}", text("basePath").unwrap_or_default())
    } else {
        text("basePath").unwrap_or_default().to_owned()
    };
    base.trim_end_matches('/').to_owned()
}

fn one(
    api: &Map<String, Value>,
    base: &str,
    path: &str,
    method: &str,
    mut operation: Map<String, Value>,
    shared: &[Value],
    found: &mut Found<'_>,
) -> Option<Entry> {
    let mut notes = Vec::new();
    for name in ["operationId", "summary"] {
        if let Some(text) = take_text(&mut operation, name) {
            note(&mut notes, &text);
        }
    }
    let mut query = Vec::new();
    let mut headers = Vec::new();
    let own = take_list(&mut operation, "parameters");
    for parameter in shared.iter().chain(&own) {
        let Some(parameter) = resolve(api, parameter) else {
            found.leave_out("$ref", OUTSIDE);
            continue;
        };
        let text = |name: &str| parameter.get(name).and_then(Value::as_str);
        let Some(name) = text("name") else {
            found.leave_out("parameter", "It has no name.");
            continue;
        };
        let value = parameter
            .get("example")
            .or_else(|| parameter.get("schema")?.get("default"))
            .map_or_else(|| format!("{{{name}}}"), text_of);
        match text("in") {
            Some("query") => query.push(format!("{name}={value}")),
            Some("header") => headers.push((name.to_owned(), value)),
            Some("path") => {}
            _ => note(&mut notes, &format!("Parameter: {parameter}")),
        }
    }
    let mut url = format!("{base}{path}").replace(' ', "%20");
    if !query.is_empty() {
        url.push(if url.contains('?') { '&' } else { '?' });
        url.push_str(&query.join("&").replace(' ', "%20"));
    }
    let place = Place::parse(&url)?;
    if !place.authority.is_empty() {
        headers.insert(0, ("Host".to_owned(), place.authority.clone()));
    }
    let body = example(&operation, &mut headers);
    if !body.is_empty() {
        fit(&mut headers, &body, false);
    }
    let first = format!("{} {} HTTP/1.1", method.to_ascii_uppercase(), place.target);
    let mut entry = place.entry(build(&first, &headers, &body)?);
    // What the server may answer is no part of a request.
    if operation.remove("responses").is_some() {
        found.leave_out("responses", DESCRIPTION);
    }
    found.rest("", operation, &mut notes);
    entry.notes = notes;
    Some(entry)
}

/// The example of a JSON body, when there is one.
fn example(operation: &Map<String, Value>, headers: &mut Vec<(String, String)>) -> Vec<u8> {
    const JSON: &str = "application/json";
    let example = operation
        .get("requestBody")
        .and_then(|body| body.get("content")?.get(JSON)?.get("example"));
    example.map_or_else(Vec::new, |example| {
        headers.push(("Content-Type".to_owned(), JSON.to_owned()));
        example.to_string().into_bytes()
    })
}

/// Follows a reference inside the file, one step.
fn resolve<'a>(api: &'a Map<String, Value>, value: &'a Value) -> Option<&'a Value> {
    let Some(reference) = value.get("$ref") else {
        return Some(value);
    };
    let mut parts = reference.as_str()?.strip_prefix("#/")?.split('/');
    let first = api.get(parts.next()?)?;
    let target = parts.try_fold(first, |value, part| {
        value.get(part.replace("~1", "/").replace("~0", "~"))
    })?;
    target.get("$ref").is_none().then_some(target)
}
