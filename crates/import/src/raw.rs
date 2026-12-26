//! One HTTP/1 request as text or bytes, for example copied from another tool.

use crate::{
    Found, ImportError, Reason,
    message::{Place, is_method, split_port},
    wire::note,
};

/// Whether the first line is one of a request.
pub(crate) fn is_request(file: &[u8]) -> bool {
    first_line(file).is_some()
}

/// Method and target of the first line.
fn first_line(file: &[u8]) -> Option<(&str, &str)> {
    let line = file.split(|byte| *byte == b'\n').next()?;
    let line = str::from_utf8(line).ok()?.trim_end_matches('\r');
    let mut words = line.split(' ');
    let (method, target, version) = (words.next()?, words.next()?, words.next()?);
    let is_first = words.next().is_none()
        && is_method(method)
        && !target.is_empty()
        && version.starts_with("HTTP/");
    is_first.then_some((method, target))
}

pub(crate) fn read(file: &[u8], found: &mut Found<'_>) -> Result<(), ImportError> {
    let (_, target) = first_line(file).ok_or(ImportError::Unreadable(Reason::NoRequest))?;
    let mut notes = Vec::new();
    let (head, body) = split(file);
    let request = if head.contains("\r\n") {
        file.to_vec()
    } else {
        note(
            &mut notes,
            "The line endings of the head were changed to those of HTTP.",
        );
        let lines: Vec<&str> = head.lines().collect();
        let mut request = lines.join("\r\n").into_bytes();
        request.extend_from_slice(b"\r\n\r\n");
        request.extend_from_slice(body);
        request
    };
    let host = head
        .lines()
        .skip(1)
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("host"))
        .and_then(|(_, value)| split_port(value.trim()));
    let mut place = Place::parse(target).unwrap_or_default();
    if place.host.is_none()
        && let Some((host, port)) = host
    {
        place.host = Some(host.to_owned());
        place.port = port;
    }
    if place.scheme.is_none() {
        found.leave_out(
            "scheme",
            "A raw request does not say whether it was sent with TLS.",
        );
    }
    let mut entry = place.entry(request);
    entry.notes = notes;
    found.entry(entry)
}

/// Head without the empty line, and body. Bytes of the head that are no text are replaced, which
/// only concerns looking for the host.
fn split(file: &[u8]) -> (std::borrow::Cow<'_, str>, &[u8]) {
    let find = |end: &[u8]| {
        file.windows(end.len())
            .position(|window| window == end)
            .map(|start| (start, start.saturating_add(end.len())))
    };
    let end = match (find(b"\r\n\r\n"), find(b"\n\n")) {
        (Some(one), Some(other)) => Some(one.min(other)),
        (one, other) => one.or(other),
    };
    let (head, body) = end.unwrap_or((file.len(), file.len()));
    (
        String::from_utf8_lossy(file.get(..head).unwrap_or_default()),
        file.get(body..).unwrap_or_default(),
    )
}
