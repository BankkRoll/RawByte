//! Turns a draft into the exact bytes that are sent.
//!
//! 1. Variables get their values.
//! 2. Corrections follow, each one only when it is switched on: line ends, the end of the head, the
//!    host, the length of the body.
//!
//! A raw draft skips both. Showing and sending use the same functions, so what a person saw is what
//! leaves, except for values that are generated anew, such as a random number.

use std::ops::Range;

use memchr::memchr;
use rawbyte_client::{Field, Http2Request, Message};
use rawbyte_core::{Actor, CommandError, ErrorCode, Timestamp};
use rawbyte_transform::{
    Authored, Budget, Generated, Limits, Origin, Registry, ResolveCause, ResolveError, Source as _,
    Template,
};
use schemars::JsonSchema;
use serde::Serialize;

use super::{
    draft::{Draft, HttpVersion, MAX_MESSAGE},
    parts::{field, head_end},
};

/// Most corrected line ends that are marked, and most variables that are listed. More of them
/// would only make the reply larger than a person could read.
const MAX_MARKS: usize = 1000;

/// Longest text of a variable in a reply, in characters.
const MAX_TEXT: usize = 200;

/// Room for values and corrections around the largest message.
const MAX_BUILT: usize = 2 * MAX_MESSAGE;

/// Why a place in the message was not typed by a person.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum MarkKind {
    /// The value of a variable.
    Value,
    /// A correction.
    Fix,
}

/// A place in the message that a person did not type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub(crate) struct Mark {
    /// First byte.
    pub(crate) offset: usize,
    /// Number of bytes.
    pub(crate) length: usize,
    /// Where it comes from.
    pub(crate) kind: MarkKind,
}

/// One correction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FixName {
    LineEnds,
    HeadEnd,
    Host,
    ContentLength,
}

/// A correction that applies to this message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub(crate) struct AppliedFix {
    /// Which one.
    pub(crate) id: FixName,
    /// What stood there, or null when it was missing.
    pub(crate) before: Option<String>,
    /// What stands there now.
    pub(crate) after: String,
}

/// Whether a variable can be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum VariableState {
    Ready,
    /// It has no value.
    Missing,
    /// It is not written correctly, or its value cannot be transformed.
    Broken,
}

/// A variable in the message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub(crate) struct UsedVariable {
    /// The text between the braces.
    pub(crate) text: String,
    /// Whether it can be used.
    pub(crate) state: VariableState,
    /// Where the value comes from, or why there is none.
    pub(crate) source: String,
}

/// Bytes that remember which of them were not typed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Marked {
    pub(crate) bytes: Vec<u8>,
    pub(crate) marks: Vec<Mark>,
}

/// What a draft becomes.
#[derive(Clone, Debug, Default)]
pub(crate) struct Built {
    /// `None` when a variable has no value.
    pub(crate) message: Option<Marked>,
    pub(crate) fixes: Vec<AppliedFix>,
    pub(crate) variables: Vec<UsedVariable>,
}

/// Fills in the variables and applies the corrections of a draft.
pub(crate) fn build(draft: &Draft, now: Timestamp) -> Result<Built, CommandError> {
    let typed = draft.check_size()?;
    if draft.is_raw {
        return Ok(Built {
            message: Some(Marked {
                bytes: typed,
                marks: Vec::new(),
            }),
            ..Built::default()
        });
    }
    let (mut message, variables) = fill(&typed, now)?;
    let mut fixes = Vec::new();
    if let Some(message) = &mut message {
        let switches = draft.fixes;
        let is_http1 = draft.protocol == HttpVersion::Http1;
        if switches.line_ends && is_http1 {
            fixes.extend(message.fix_line_ends());
        }
        if switches.head_end {
            fixes.extend(message.fix_head_end());
        }
        if switches.host {
            fixes.extend(message.fix_host(draft, is_http1));
        }
        if switches.content_length {
            fixes.extend(message.fix_length(is_http1));
        }
        message.marks.sort_by_key(|mark| mark.offset);
    }
    Ok(Built {
        message,
        fixes,
        variables,
    })
}

type Filled = (Option<Marked>, Vec<UsedVariable>);

/// Fills in the variables. Without a value for each of them there is no message.
fn fill(typed: &[u8], now: Timestamp) -> Result<Filled, CommandError> {
    let registry = Registry::standard();
    let limits = Limits {
        max_output: MAX_BUILT,
        ..Limits::default()
    };
    let template = match Template::parse(
        Authored::by(Actor::User, typed.to_vec()),
        &registry,
        &limits,
    ) {
        Ok(template) => template,
        Err(error) => {
            let broken = UsedVariable {
                text: inside(typed, &error.span),
                state: VariableState::Broken,
                source: error.problem.to_string(),
            };
            return Ok((None, vec![broken]));
        }
    };
    let values = Generated::at(now);
    let mut spans: Vec<_> = template.variables().map(|(_, span)| span).collect();
    spans.dedup();
    spans.truncate(MAX_MARKS);
    let variables = spans
        .iter()
        .map(|span| variable(typed, span, values, &registry, &limits))
        .collect();
    // NOTE: every value is generated here, so none is a secret and the shown form is the real one.
    let resolved = match template.resolve(&values, Budget::new(limits)) {
        Ok(resolved) => resolved,
        Err(ResolveError::Variable { .. }) => return Ok((None, variables)),
        Err(error @ ResolveError::Text(_)) => return Err(error.into()),
    };
    let mut message = Marked::default();
    for part in resolved.shown().parts() {
        if part.origin != Origin::Written {
            message.marks.push(Mark {
                offset: message.bytes.len(),
                length: part.bytes.len(),
                kind: MarkKind::Value,
            });
        }
        message.bytes.extend_from_slice(&part.bytes);
    }
    Ok((Some(message), variables))
}

/// The text between the braces at this place.
fn inside(text: &[u8], span: &Range<usize>) -> String {
    let text = text.get(span.clone()).unwrap_or_default();
    let text = text.strip_prefix(b"{{").unwrap_or(text);
    let text = text.strip_suffix(b"}}").unwrap_or(text);
    let text = String::from_utf8_lossy(text);
    text.trim().chars().take(MAX_TEXT).collect()
}

fn variable(
    typed: &[u8],
    span: &Range<usize>,
    values: Generated,
    registry: &Registry,
    limits: &Limits,
) -> UsedVariable {
    let own = typed.get(span.clone()).unwrap_or_default().to_vec();
    let result = Template::parse(Authored::by(Actor::User, own), registry, limits)
        .map_err(|error| (VariableState::Broken, error.problem.to_string()))
        .and_then(|template| {
            let is_known = template
                .variables()
                .all(|(path, _)| matches!(values.find(path), Ok(Some(_))));
            template
                .resolve(&values, Budget::new(*limits))
                .map(|_| if is_known { "generated" } else { "default" })
                .map_err(|error| match error {
                    ResolveError::Variable {
                        cause: ResolveCause::Missing,
                        ..
                    } => (
                        VariableState::Missing,
                        "No variable has this name.".to_owned(),
                    ),
                    ResolveError::Variable { cause, .. } => {
                        (VariableState::Broken, cause.to_string())
                    }
                    ResolveError::Text(error) => (VariableState::Broken, error.to_string()),
                })
        });
    let (state, source) = match result {
        Ok(source) => (VariableState::Ready, source.to_owned()),
        Err(problem) => problem,
    };
    UsedVariable {
        text: inside(typed, span),
        state,
        source,
    }
}

impl Marked {
    /// Puts a correction in the place of some bytes.
    fn correct(&mut self, place: Range<usize>, new: &[u8]) {
        let end = place.end;
        let moved = |at: usize| {
            at.saturating_add(new.len())
                .saturating_sub(place.end.saturating_sub(place.start))
        };
        for mark in &mut self.marks {
            if mark.offset >= end {
                mark.offset = moved(mark.offset);
            } else if mark.offset.saturating_add(mark.length)
                >= end.max(place.start.saturating_add(1))
            {
                mark.length = moved(mark.length);
            }
        }
        self.marks.push(Mark {
            offset: place.start,
            length: new.len(),
            kind: MarkKind::Fix,
        });
        self.bytes.splice(place, new.iter().copied());
    }

    fn head_length(&self) -> usize {
        head_end(&self.bytes).map_or(self.bytes.len(), |end| end.gap.end)
    }

    /// Gives every lone LF of the head its CR. It is one pass, because a message can consist of
    /// nothing but line ends.
    fn fix_line_ends(&mut self) -> Option<AppliedFix> {
        let (head, body) = self.bytes.split_at_checked(self.head_length())?;
        let mut fixed = Vec::with_capacity(self.bytes.len());
        let mut lone = Vec::new();
        let mut before = 0;
        for (at, byte) in head.iter().enumerate() {
            if *byte == b'\n' && before != b'\r' {
                lone.push(at);
                fixed.push(b'\r');
            }
            fixed.push(*byte);
            before = *byte;
        }
        if lone.is_empty() {
            return None;
        }
        fixed.extend_from_slice(body);
        let added_before = |at: usize| lone.partition_point(|place| *place < at);
        for mark in &mut self.marks {
            let end = mark.offset.saturating_add(mark.length);
            let start = mark.offset.saturating_add(added_before(mark.offset));
            mark.length = end.saturating_add(added_before(end)).saturating_sub(start);
            mark.offset = start;
        }
        let places = lone.iter().enumerate().take(MAX_MARKS);
        self.marks.extend(places.map(|(index, at)| Mark {
            offset: at.saturating_add(index),
            length: 2,
            kind: MarkKind::Fix,
        }));
        self.bytes = fixed;
        Some(AppliedFix {
            id: FixName::LineEnds,
            before: Some(format!("{} LF", lone.len())),
            after: "CRLF".to_owned(),
        })
    }

    fn fix_head_end(&mut self) -> Option<AppliedFix> {
        if head_end(&self.bytes).is_some() {
            return None;
        }
        let end = self.bytes.len();
        let missing: &[u8] = if self.bytes.ends_with(b"\n") {
            b"\r\n"
        } else {
            b"\r\n\r\n"
        };
        self.correct(end..end, missing);
        Some(AppliedFix {
            id: FixName::HeadEnd,
            before: None,
            after: "an empty line".to_owned(),
        })
    }

    /// Lines of the head with the place where each one starts, without line ends.
    fn lines(&self) -> impl Iterator<Item = (usize, &[u8])> {
        let head = head_end(&self.bytes).map_or(self.bytes.len(), |end| end.gap.start);
        let mut at = 0_usize;
        self.bytes
            .get(..head)
            .unwrap_or_default()
            .split(|byte| *byte == b'\n')
            .map(move |line| {
                let start = at;
                at = at.saturating_add(line.len()).saturating_add(1);
                (start, line.strip_suffix(b"\r").unwrap_or(line))
            })
    }

    /// Place and value of every header with this name.
    fn values(&self, name: &str) -> Vec<(usize, &[u8])> {
        self.lines()
            .filter_map(|(start, line)| {
                let (found, value) = field(line)?;
                let place = line.len().saturating_sub(value.len());
                found
                    .trim_ascii()
                    .eq_ignore_ascii_case(name.as_bytes())
                    .then(|| (start.saturating_add(place), value))
            })
            .collect()
    }

    fn fix_host(&mut self, draft: &Draft, is_http1: bool) -> Option<AppliedFix> {
        let name = if is_http1 { "Host" } else { ":authority" };
        if !self.values(name).is_empty() {
            return None;
        }
        let target = draft.target().ok()?;
        let after = authority(&target);
        let at = if is_http1 {
            // Without a first line there is nothing that the header could belong to.
            memchr(b'\n', &self.bytes)?.saturating_add(1)
        } else {
            0
        };
        self.correct(at..at, format!("{name}: {after}\r\n").as_bytes());
        Some(AppliedFix {
            id: FixName::Host,
            before: None,
            after,
        })
    }

    fn fix_length(&mut self, is_http1: bool) -> Option<AppliedFix> {
        let gap = head_end(&self.bytes)?.gap;
        if !self.values("transfer-encoding").is_empty() {
            return None;
        }
        let size = self.bytes.len().saturating_sub(gap.end).to_string();
        let known = self.values("content-length");
        let (place, before) = match known.as_slice() {
            [] if size == "0" => return None,
            [] => (gap.start..gap.start, None),
            [(at, value)] if value.trim_ascii() != size.as_bytes() => {
                let end = at.saturating_add(value.len());
                let before = String::from_utf8_lossy(value);
                (*at..end, Some(before.chars().take(MAX_TEXT).collect()))
            }
            // SECURITY: two lengths are a test of how servers disagree. Nobody can say which one
            // would be the mistake.
            _ => return None,
        };
        if before.is_some() {
            self.correct(place, size.as_bytes());
        } else {
            let name = if is_http1 {
                "Content-Length"
            } else {
                "content-length"
            };
            self.correct(place, format!("\r\n{name}: {size}").as_bytes());
        }
        Some(AppliedFix {
            id: FixName::ContentLength,
            before,
            after: size,
        })
    }
}

/// The host as a `Host` header names it, with the port only when it is not the usual one.
fn authority(target: &rawbyte_gate::Target) -> String {
    let usual = match target.scheme {
        rawbyte_gate::Scheme::Http => 80,
        _ => 443,
    };
    if target.port == usual {
        target.host.to_string()
    } else {
        format!("{}:{}", target.host, target.port)
    }
}

/// A URL for showing.
pub(crate) fn url(target: &rawbyte_gate::Target, path: &str) -> String {
    let scheme = match target.scheme {
        rawbyte_gate::Scheme::Http => "http",
        _ => "https",
    };
    let path = if path.starts_with('/') { path } else { "/" };
    format!("{scheme}://{}{path}", authority(target))
}

/// The message in the form of its protocol.
pub(crate) fn wire(bytes: Vec<u8>, protocol: HttpVersion) -> Result<Message, CommandError> {
    if protocol == HttpVersion::Http1 {
        return Ok(Message::Http1(bytes.into()));
    }
    let refused = |reason: String| CommandError::before_send(ErrorCode::InvalidInput, reason);
    let end = head_end(&bytes).ok_or_else(|| {
        refused("The fields of an HTTP/2 request must end with an empty line.".to_owned())
    })?;
    let head = bytes.get(..end.gap.start).unwrap_or_default();
    let fields = head
        .split(|byte| *byte == b'\n')
        .enumerate()
        .map(|(index, line)| {
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            field(line)
                .map(|(name, value)| Field::new(name, value))
                .ok_or_else(|| {
                    let number = index.saturating_add(1);
                    refused(format!("Line {number} is no field: it has no colon."))
                })
        })
        .collect::<Result<_, _>>()?;
    let body = bytes.get(end.gap.end..).unwrap_or_default().to_vec();
    Ok(Message::Http2(Http2Request {
        fields,
        body: body.into(),
        trailers: Vec::new(),
    }))
}
