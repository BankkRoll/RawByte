//! What servers could understand from the bytes of a request.
//!
//! SECURITY: with TLS the gate sees only what this module tells it. Two servers can read the same
//! bytes as different requests, so nothing here picks one meaning. It collects every host and
//! every path that any reasonable server could find, and the client sends only when each host is
//! allowed with each path.
//!
//! 1. A request with one clear form (see [`clear`]) names its hosts and paths in its request line
//!    and headers. Its body is only searched for a request line, because some servers ignore a
//!    body and read it as the next request.
//! 2. Everything else is read as text. Each line, for every kind of line end, counts as a possible
//!    header and as a possible request line that starts at any position. Chunked bodies are also
//!    joined, in several ways, and read again.
//!
//! The cost grows linearly with the size of the message.
//!
//! HTTP/2 requests are written out as the HTTP/1.1 text that a gateway would pass on, and then go
//! through the same steps.

mod chunks;
mod clear;
mod lines;
mod names;
mod target;
mod upload;

use std::fmt;

use memchr::{memchr, memmem};
use rawbyte_gate::{Host, Scheme, Target};
use thiserror::Error;

use crate::{Http2Request, http2};
use chunks::{Overflow, join_strict, join_tolerant, without_size_lines};
use lines::{LineEnd, Lines, is_space, is_token_byte, is_wide_space, lines, trim};
use names::{Role, role};

pub(crate) use clear::{ClearRequest, clear_request};
pub use names::changes_receiver;
pub(crate) use target::authority as authority_of;
pub(crate) use upload::UploadScan;
pub use upload::upload_length;

/// Most hosts and paths in one message. Beyond this it cannot be judged.
const MAX_HOSTS: usize = 16;
const MAX_PATHS: usize = 64;
const MAX_REQUESTS: usize = 64;

/// Longest path. Longer ones exceed the limits of every common server.
const MAX_PATH_BYTES: usize = 256 * 1024;

/// Most bytes of all paths together, counted once for each host. Every pair is checked, and again
/// before each part of the message.
const MAX_PAIR_BYTES: usize = 4 * 1024 * 1024;

/// Most continuation lines of one header, and bytes in them if it names hosts.
const MAX_FOLDS: usize = 64;
const MAX_FOLDED_HOST: usize = 8 * 1024;

/// Where a host or path was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    /// The address that the connection goes to.
    Connection,
    /// The server name in the TLS handshake.
    ServerName,
    /// The first request line, or `:path` and `:scheme`.
    RequestLine,
    /// A `Host` header or `:authority`.
    Host,
    /// A header that replaces the host or path in some servers, such as `X-Original-URL`.
    ReplacingHeader,
    /// Something that reads as another request, in a body or after the first request.
    HiddenRequest,
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Connection => "the connection",
            Self::ServerName => "the TLS server name",
            Self::RequestLine => "the request line",
            Self::Host => "the host header",
            Self::ReplacingHeader => "a header that can replace the host or path",
            Self::HiddenRequest => "a further request inside the message",
        })
    }
}

/// Why it is impossible to say where a message could go. Nothing is sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum Unclear {
    /// There is nothing to send.
    #[error("the message is empty")]
    Empty,
    /// A host is not a valid name or address with an optional port.
    #[error("{0} names a host that servers could read differently")]
    Host(Place),
    /// A request target is neither a path, a full HTTP URL nor `*`. Some servers put such a target
    /// directly behind a host name, which makes it part of the host.
    #[error("{0} has a target that some servers would read as part of a host name")]
    Target(Place),
    /// A path is longer than any server accepts.
    #[error("{0} has a path that is too long to check")]
    TooLong(Place),
    /// More hosts, paths or requests than can be checked.
    #[error("the message can be read in too many ways to check them all")]
    TooMany,
    /// `CONNECT` turns the connection into a tunnel whose content cannot be checked.
    #[error("CONNECT is only possible alone, without a body or further requests")]
    Connect,
    /// The bytes switch the connection to HTTP/2, whose compressed headers this reading would miss.
    #[error(
        "the message contains the start of an HTTP/2 connection; send an HTTP/2 request instead"
    )]
    Http2Preface,
    /// An HTTP/2 pseudo-header that changes how the request is delivered.
    #[error("only the pseudo-headers :method, :scheme, :authority and :path are supported")]
    PseudoHeader,
    /// A body that is sent while it arrives has a head with more than one reading, or a line that
    /// a server could take for another request. A smaller body is checked as a whole, which can
    /// allow this.
    #[error("this body can only be checked as a whole, and it is sent while it arrives")]
    Upload,
}

/// One host or path, and where it was found.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Found<T> {
    pub(crate) place: Place,
    pub(crate) value: T,
}

/// One request that a server could see.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Seen {
    /// The host it names, if it names one.
    pub(crate) host: Option<Host>,
    pub(crate) path: String,
    pub(crate) is_head: bool,
}

/// Everything that servers could understand from one message.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Reading {
    pub(crate) hosts: Vec<Found<Target>>,
    pub(crate) paths: Vec<Found<String>>,
    /// The first request, then every hidden one.
    pub(crate) requests: Vec<Seen>,
    /// Whether every server agrees where the message ends, so that another may follow.
    pub(crate) is_clear: bool,
}

/// Reads the bytes of an HTTP/1.1 message.
pub(crate) fn read_http1(
    message: &[u8],
    connection: &Target,
    server_name: Option<&Host>,
) -> Result<Reading, Unclear> {
    let mut scan = Scan::new(connection, server_name)?;
    scan.message(message)?;
    scan.finish()
}

/// Reads the head of an HTTP/1.1 message whose body follows later. [`UploadScan`] reads the body.
pub(crate) fn read_upload(
    head: &[u8],
    connection: &Target,
    server_name: Option<&Host>,
) -> Result<Reading, Unclear> {
    let mut scan = Scan::new(connection, server_name)?;
    let (clear, _) = clear::parse_head(head).ok_or(Unclear::Upload)?;
    let first = lines(head, LineEnd::CrLf).next();
    scan.clear(first.map_or(b"", |(_, line)| line), clear.fields)?;
    // The end of the body is not known here, so the connection carries nothing else afterwards.
    scan.reading.is_clear = false;
    scan.finish()
}

/// Reads an HTTP/2 request.
pub(crate) fn read_http2(
    request: &Http2Request,
    connection: &Target,
    server_name: Option<&Host>,
) -> Result<Reading, Unclear> {
    let mut scan = Scan::new(connection, server_name)?;
    // SECURITY: without TLS nobody has agreed on HTTP/2. A server that knows only HTTP/1.1 reads the
    // frames as text, and a length byte in front of a value can be a line end.
    scan.suspects_values = connection.scheme == Scheme::Http;
    let named = |name: &str| {
        let name = name.as_bytes().to_vec();
        request
            .fields
            .iter()
            .filter(move |field| field.name == name)
            .map(|field| field.value.as_slice())
    };
    for scheme in named(":scheme") {
        // Some gateways build a URL from this value, so anything else could name a host.
        let scheme = match scheme {
            b"http" => Scheme::Http,
            b"https" => Scheme::Https,
            _ => return Err(Unclear::Target(Place::RequestLine)),
        };
        scan.host(
            Place::RequestLine,
            Target {
                scheme,
                ..connection.clone()
            },
        )?;
    }

    let mut head = Vec::new();
    let mut names_length = false;
    let is_pseudo = |name: &[u8]| name.starts_with(b":");
    for field in request.fields.iter().chain(&request.trailers) {
        let name = match field.name.as_slice() {
            b":method" | b":scheme" | b":path" => continue,
            b":authority" => b"host",
            name if is_pseudo(name) => return Err(Unclear::PseudoHeader),
            name => name,
        };
        names_length |= role(name, false) == Some(Role::Framing);
        head.extend_from_slice(name);
        head.extend_from_slice(b": ");
        head.extend_from_slice(&field.value);
        head.extend_from_slice(b"\r\n");
    }
    if !names_length && !request.body.wire_bytes().is_empty() {
        let length = request.body.wire_bytes().len();
        head.extend_from_slice(format!("content-length: {length}\r\n").as_bytes());
    }
    head.extend_from_slice(b"\r\n");
    head.extend_from_slice(request.body.wire_bytes());

    // A repeated pseudo-header gives one text for each combination.
    let or_empty = |name| {
        let mut values: Vec<&[u8]> = named(name).collect();
        if values.is_empty() {
            values.push(b"");
        }
        values
    };
    let (methods, paths) = (or_empty(":method"), or_empty(":path"));
    if methods.len().saturating_mul(paths.len()) > MAX_FOLDS {
        return Err(Unclear::TooMany);
    }
    for method in &methods {
        if ends_with_connect(method) {
            return Err(Unclear::Connect);
        }
        for path in &paths {
            let text = [method, &b" "[..], path, b" HTTP/1.1\r\n", &head].concat();
            scan.message(&text)?;
        }
    }
    if scan.suspects_values {
        scan.frame_text(&http2::header_block(&request.fields))?;
    }
    let first_header = request
        .fields
        .iter()
        .position(|field| !is_pseudo(&field.name));
    let last_pseudo = request
        .fields
        .iter()
        .rposition(|field| is_pseudo(&field.name));
    let is_ordered = first_header
        .zip(last_pseudo)
        .is_none_or(|(header, pseudo)| pseudo < header);
    let is_single = methods.len() == 1
        && paths.len() == 1
        && named(":scheme").count() == 1
        && named(":authority").count() <= 1;
    scan.reading.is_clear &= is_ordered && is_single && request.trailers.is_empty();
    scan.finish()
}

/// One way to look at the bytes of a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    /// As they are.
    Raw,
    /// A body whose chunks were joined. Lines may start in the middle of a line of this text.
    JoinedBody,
    /// The whole message without the lines that look like chunk sizes, with the same effect.
    JoinedMessage,
}

struct Scan<'a> {
    connection: &'a Target,
    reading: Reading,
    prefixes: Vec<String>,
    /// Whether a value could stand alone on a line, as if it were a request.
    suspects_values: bool,
}

impl<'a> Scan<'a> {
    fn new(connection: &'a Target, server_name: Option<&Host>) -> Result<Self, Unclear> {
        let mut scan = Self {
            connection,
            reading: Reading {
                hosts: Vec::new(),
                paths: Vec::new(),
                requests: Vec::new(),
                is_clear: true,
            },
            prefixes: Vec::new(),
            suspects_values: false,
        };
        // A server that finds no usable host falls back to its default, or to the server name.
        scan.host(Place::Connection, connection.clone())?;
        if let Some(name) = server_name {
            scan.host(
                Place::ServerName,
                Target {
                    host: name.clone(),
                    ..connection.clone()
                },
            )?;
        }
        Ok(scan)
    }

    fn message(&mut self, message: &[u8]) -> Result<(), Unclear> {
        let mut start = 0;
        let mut first = &b""[..];
        for (at, line) in lines(message, LineEnd::Any) {
            if !trim(line, is_wide_space).is_empty() {
                (start, first) = (at, line);
                break;
            }
        }
        if first.is_empty() {
            return Err(Unclear::Empty);
        }
        let message = message.get(start..).unwrap_or_default();
        if start == 0
            && let Some(clear) = clear::parse(message)
        {
            let joined;
            let body = if clear.is_chunked {
                joined = join_strict(clear.body).unwrap_or_default();
                joined.as_slice()
            } else {
                clear.body
            };
            let is_suspect =
                |(_, value): &(&[u8], &[u8])| self.suspects_values && has_request_line(value);
            let hides_nothing = !has_request_line(clear.body)
                && (!clear.is_chunked || !has_request_line(body))
                && !clear.fields.iter().any(is_suspect);
            if hides_nothing {
                // SECURITY: a tunnel belongs to its other end, and an unfinished line to the next
                // message. Neither connection may carry another request.
                self.reading.is_clear &=
                    !ends_with_connect(first_word(first)) && !could_continue(body);
                return self.clear(first, clear.fields);
            }
        }
        self.reading.is_clear = false;
        self.unclear(message, first)
    }

    /// Reads a head with a single reading.
    fn clear(&mut self, first: &[u8], fields: Vec<(&[u8], &[u8])>) -> Result<(), Unclear> {
        self.first_line(first)?;
        for (name, value) in fields {
            let Some(role) = role(name, false) else {
                continue;
            };
            let host = self.header(role, value)?;
            if let Some(request) = self.reading.requests.last_mut()
                && request.host.is_none()
            {
                request.host = host;
            }
        }
        Ok(())
    }

    /// Reads a header block as a server does that knows only HTTP/1.1: the length bytes in it can
    /// be line ends and spaces.
    fn frame_text(&mut self, block: &[u8]) -> Result<(), Unclear> {
        const PLACE: Place = Place::HiddenRequest;
        for (_, line) in lines(block, LineEnd::Any) {
            let mut words = words(line, is_wide_space).map(|(_, word)| word);
            let method = words.next().unwrap_or_default();
            let Some(target) = words.next().filter(|_| lines::is_token(method)) else {
                continue;
            };
            if target::is_clear_start(target) {
                self.reading.is_clear = false;
                self.target(PLACE, target)?;
            } else if words.any(is_exact_version) {
                return Err(Unclear::Target(PLACE));
            }
        }
        Ok(())
    }

    /// Reads every line of every form of the message.
    fn unclear(&mut self, message: &[u8], first: &[u8]) -> Result<(), Unclear> {
        self.first_line(first)?;
        if ends_with_connect(first_word(first)) {
            return Err(Unclear::Connect);
        }
        let first_request = self.reading.requests.len().saturating_sub(1);
        self.text(message, first_request, Form::Raw)?;

        let after_head = |end: &[u8]| {
            memmem::find(message, end)
                .and_then(|at| message.get(at.saturating_add(end.len())..))
                .unwrap_or_default()
        };
        let mut bodies = vec![after_head(b"\r\n\r\n")];
        for end in [&b"\n\n"[..], b"\n\r\n", b"\r\r"] {
            let body = after_head(end);
            if !bodies.contains(&body) {
                bodies.push(body);
            }
        }
        for body in bodies {
            for (end, overflow) in [
                (LineEnd::Lf, Overflow::Huge),
                (LineEnd::Lf, Overflow::Wraps),
                (LineEnd::CrLf, Overflow::Huge),
            ] {
                let joined = join_tolerant(body, end, overflow);
                if joined != body {
                    self.text(&joined, first_request, Form::JoinedBody)?;
                }
            }
        }
        for end in [LineEnd::Any, LineEnd::Lf, LineEnd::CrLf] {
            let joined = without_size_lines(message, end);
            if joined != message {
                self.text(&joined, first_request, Form::JoinedMessage)?;
            }
        }
        Ok(())
    }

    /// Reads one form of a message as text.
    fn text(&mut self, text: &[u8], first_request: usize, form: Form) -> Result<(), Unclear> {
        let is_joined = form != Form::Raw;
        if memmem::find(text, b"PRI * HTTP/2").is_some() {
            return Err(Unclear::Http2Preface);
        }
        let mut hidden = Vec::new();
        let mut split = lines(text, LineEnd::Any);
        let mut is_first = !is_joined;
        while let Some((start, line)) = split.next() {
            let (found, line_is_first) = (hidden.len(), std::mem::take(&mut is_first));
            self.request_line(line, is_space, line_is_first, &mut hidden)?;
            if line
                .iter()
                .any(|&byte| is_wide_space(byte) && !is_space(byte))
            {
                let mut again = Vec::new();
                self.request_line(line, is_wide_space, line_is_first, &mut again)?;
                if hidden.len() == found {
                    hidden.append(&mut again);
                }
            }
            if line_is_first && hidden.len() > found {
                // The first line was already read as the first request.
                hidden.truncate(found);
            }
            if let Some((name, value)) = split_header(line)
                && let Some(role) = role(name, is_joined)
            {
                let host = self.header_with_folds(role, value, split.clone())?;
                let request = match hidden.last_mut() {
                    Some(request) => Some(request),
                    None if is_joined => None,
                    None => self.reading.requests.get_mut(first_request),
                };
                if let Some(request) = request
                    && role == Role::Host
                    && request.host.is_none()
                {
                    request.host = host;
                }
                if role == Role::Url || role == Role::Prefix {
                    // A parser that only knows CRLF keeps a lone CR or LF inside the value.
                    let from = start.saturating_add(name.len()).saturating_add(1);
                    let rest = text.get(from..).unwrap_or_default();
                    let value = lines(rest, LineEnd::CrLf)
                        .next()
                        .map_or(rest, |line| line.1);
                    if value.len() <= MAX_PATH_BYTES {
                        self.header(role, value)?;
                    }
                }
            }
        }
        for end in [LineEnd::Lf, LineEnd::CrLf] {
            for (_, line) in lines(text, end) {
                if line.contains(&b'\r') || line.contains(&b'\n') {
                    self.wide_line(line)?;
                    self.wide_host(line, is_joined)?;
                }
            }
        }
        // The first request is part of a joined message, but not of a joined body.
        let known = match form {
            Form::JoinedMessage => first_request,
            Form::Raw | Form::JoinedBody => first_request.saturating_add(1),
        };
        self.add_hidden(known, hidden)
    }

    /// Adds hidden requests that no other form of the message showed yet.
    fn add_hidden(&mut self, first_known: usize, hidden: Vec<Seen>) -> Result<(), Unclear> {
        let mut known: Vec<String> = self
            .reading
            .requests
            .iter()
            .skip(first_known)
            .map(|request| request.path.clone())
            .collect();
        for request in hidden {
            if let Some(at) = known.iter().position(|path| *path == request.path) {
                known.swap_remove(at);
                continue;
            }
            if self.reading.requests.len() >= MAX_REQUESTS {
                return Err(Unclear::TooMany);
            }
            self.reading.requests.push(request);
        }
        Ok(())
    }

    /// Reads the first line, whose start is certain.
    fn first_line(&mut self, line: &[u8]) -> Result<(), Unclear> {
        const PLACE: Place = Place::RequestLine;
        let mut words = words(line, is_space).map(|(_, word)| word);
        let method = words.next().unwrap_or_default();
        let second = words.next();
        let is_target = |word: &&[u8]| !is_version(word);
        let mut host = None;
        let path = if let Some(target) = second.filter(is_target) {
            if ends_with_connect(method) {
                let text = str::from_utf8(target).map_err(|_| Unclear::Connect)?;
                let (target, _) =
                    Target::from_url(&format!("tcp://{text}")).map_err(|_| Unclear::Host(PLACE))?;
                if text.contains(['/', '?', '#']) {
                    return Err(Unclear::Host(PLACE));
                }
                self.host(PLACE, target)?;
                self.path(PLACE, text.to_owned())?;
                text.to_owned()
            } else {
                let (named, path) = self.target(PLACE, target)?;
                host = named;
                path
            }
        } else if method.starts_with(b"/") || target::has_scheme(method) {
            self.target(PLACE, method)?.1
        } else if second.is_some() || has_unclear_target(line) {
            return Err(Unclear::Target(PLACE));
        } else {
            // Not a request. The gate treats this text as a path that cannot be read.
            let text = target::path_text(line);
            self.path(PLACE, text.clone())?;
            text
        };
        if self.reading.requests.len() >= MAX_REQUESTS {
            return Err(Unclear::TooMany);
        }
        self.reading.requests.push(Seen {
            host,
            path,
            is_head: method == b"HEAD",
        });
        Ok(())
    }

    /// Finds request lines that start anywhere in a line.
    ///
    /// With a version at the end, every earlier word is a possible target. Without one, as in
    /// HTTP/0.9, only a word that is clearly a path or URL counts, and only behind a method.
    fn request_line(
        &mut self,
        line: &[u8],
        is_space: fn(u8) -> bool,
        is_first: bool,
        hidden: &mut Vec<Seen>,
    ) -> Result<(), Unclear> {
        let place = if is_first {
            Place::RequestLine
        } else {
            Place::HiddenRequest
        };
        let mut targets: Vec<usize> = Vec::new();
        let mut before: &[u8] = b"";
        let mut is_unclear = false;
        for (index, (start, word)) in words(line, is_space).enumerate() {
            if is_version(word) && index > 0 {
                // A server that knows HTTP/0.9 takes the version itself as the target.
                let is_target = index == 1 && before == b"GET" && is_last_word(line, start, word);
                if !is_first && (is_unclear || is_target || targets.len() >= MAX_PATHS) {
                    return Err(Unclear::Target(place));
                }
                let mut first = None;
                for &from in &targets {
                    let whole = line.get(from..start).unwrap_or_default();
                    let (host, path) = self.target(place, trim(whole, is_space))?;
                    first.get_or_insert(Seen {
                        host,
                        path,
                        is_head: line
                            .get(..from)
                            .is_some_and(|start| trim(start, is_space).ends_with(b"HEAD")),
                    });
                }
                if first.is_none() && index > 1 && before == b"*" {
                    self.path(place, "*".to_owned())?;
                    first = Some(Seen {
                        host: None,
                        path: "*".to_owned(),
                        is_head: false,
                    });
                }
                if let Some(request) = first {
                    if hidden.len() >= MAX_REQUESTS {
                        return Err(Unclear::TooMany);
                    }
                    hidden.push(request);
                }
                targets.clear();
            } else if index > 0 && ends_with_connect(before) && !is_first {
                // Only a versioned line can be a CONNECT, and the version follows the target.
                is_unclear = true;
            } else if index > 0 && target::is_clear_start(word) {
                if targets.len() < MAX_PATHS {
                    targets.push(start);
                }
                let has_method = before.last().copied().is_some_and(is_token_byte);
                if is_first || has_method {
                    let (host, path) = self.target(place, word)?;
                    // Node and `aiohttp` answer any method without a version. Methods are in
                    // capitals, which tells them from a sentence with a path.
                    let has_method = before.last().is_some_and(u8::is_ascii_uppercase);
                    if !is_first && has_method && is_last_word(line, start, word) {
                        hidden.push(Seen {
                            host,
                            path,
                            is_head: before.ends_with(b"HEAD"),
                        });
                    }
                }
            } else if !is_first
                && word == b"*"
                && before.ends_with(b"OPTIONS")
                && is_last_word(line, start, word)
            {
                self.path(place, "*".to_owned())?;
                hidden.push(Seen {
                    host: None,
                    path: "*".to_owned(),
                    is_head: false,
                });
            } else if index > 0 {
                let could_extend_host = word.iter().any(|byte| b"@.:".contains(byte));
                is_unclear |= could_extend_host || targets.is_empty() && word != b"*";
                // Alone on a line, `GET word` is a whole request for some servers.
                let is_request = index == 1 && before == b"GET";
                if !is_first
                    && (is_request || could_extend_host && before.ends_with(b"GET"))
                    && is_last_word(line, start, word)
                {
                    return Err(Unclear::Target(place));
                }
            }
            before = word;
        }
        Ok(())
    }

    /// Reads a line that contains lone CR or LF characters, which a strict parser keeps as part of
    /// the target.
    fn wide_line(&mut self, line: &[u8]) -> Result<(), Unclear> {
        let mut targets: Vec<usize> = Vec::new();
        for (start, word) in words(line, |byte| matches!(byte, b' ' | b'\t')) {
            if is_version(word) {
                for from in targets.drain(..) {
                    let target = trim(line.get(from..start).unwrap_or_default(), is_space);
                    if target.len() <= MAX_PATH_BYTES {
                        let path = target::path_part(target);
                        self.path(Place::HiddenRequest, target::path_text(path))?;
                    }
                }
            } else if target::is_clear_start(word) && targets.len() < MAX_PATHS {
                targets.push(start);
            }
        }
        Ok(())
    }

    /// Reads a host whose value contains a lone CR or LF. A parser that does not end a line there
    /// skips it like a space, and takes what follows as the host.
    fn wide_host(&mut self, line: &[u8], is_joined: bool) -> Result<(), Unclear> {
        let Some((name, value)) = split_header(line) else {
            return Ok(());
        };
        let Some(role @ (Role::Host | Role::Hosts | Role::Forwarded)) = role(name, is_joined)
        else {
            return Ok(());
        };
        // A LF ends the line for nearly every parser, so it only matters before the host.
        let ends_at_lf = value
            .split(|&byte| byte == b'\n')
            .next()
            .is_some_and(|start| {
                start.len() < value.len() && !trim(start, is_wide_space).is_empty()
            });
        if !ends_at_lf {
            self.header(role, value)?;
        }
        Ok(())
    }

    /// Reads a header value together with the lines that continue it.
    fn header_with_folds(
        &mut self,
        role: Role,
        value: &[u8],
        next: Lines<'_>,
    ) -> Result<Option<Host>, Unclear> {
        let mut host = self.header(role, value)?;
        let mut whole = trim(value, is_wide_space).to_vec();
        for (index, (_, line)) in next.enumerate() {
            if !line
                .first()
                .is_some_and(|&byte| matches!(byte, b' ' | b'\t'))
            {
                break;
            }
            let most = match role {
                Role::Url | Role::Prefix => MAX_PATH_BYTES,
                Role::Host | Role::Hosts | Role::Forwarded | Role::Framing => MAX_FOLDED_HOST,
            };
            if index >= MAX_FOLDS || whole.len() > most {
                return Err(Unclear::TooMany);
            }
            let line = trim(line, is_wide_space);
            if line.is_empty() {
                continue;
            }
            // Read alone for parsers that keep only the last line, and joined for the others.
            let alone = self.header(role, line)?;
            host = host.or(alone);
            whole.push(b' ');
            whole.extend_from_slice(line);
            self.header(role, &whole)?;
        }
        Ok(host)
    }

    /// Takes hosts and paths from a header value, and returns the host of a `Host` header.
    fn header(&mut self, role: Role, value: &[u8]) -> Result<Option<Host>, Unclear> {
        const PLACE: Place = Place::ReplacingHeader;
        let value = trim(value, is_wide_space);
        if value.is_empty() {
            return Ok(None);
        }
        match role {
            Role::Framing => {}
            Role::Host => {
                let target =
                    target::authority(value, self.connection).ok_or(Unclear::Host(Place::Host))?;
                let host = target.host.clone();
                self.host(Place::Host, target)?;
                return Ok(Some(host));
            }
            Role::Hosts => {
                for part in value.split(|&byte| byte == b',') {
                    self.replacing_host(part)?;
                }
            }
            Role::Forwarded => {
                for part in value.split(|&byte| matches!(byte, b',' | b';')) {
                    let Some(at) = memchr(b'=', part) else {
                        continue;
                    };
                    let (name, host) = part.split_at_checked(at).unwrap_or_default();
                    if trim(name, is_wide_space).eq_ignore_ascii_case(b"host") {
                        let host = trim(host.get(1..).unwrap_or_default(), is_wide_space);
                        let host = host.strip_prefix(b"\"").unwrap_or(host);
                        self.replacing_host(host.strip_suffix(b"\"").unwrap_or(host))?;
                    }
                }
            }
            Role::Url if target::is_clear_start(value) => {
                self.target(PLACE, value)?;
            }
            Role::Url | Role::Prefix => {
                let text = target::path_text(value);
                let path = if text.starts_with('/') {
                    text
                } else {
                    format!("/{text}")
                };
                if role == Role::Prefix && !self.prefixes.contains(&path) {
                    if self.prefixes.len() >= MAX_HOSTS {
                        return Err(Unclear::TooMany);
                    }
                    self.prefixes.push(path.clone());
                }
                self.path(PLACE, path)?;
            }
        }
        Ok(None)
    }

    fn replacing_host(&mut self, value: &[u8]) -> Result<(), Unclear> {
        const PLACE: Place = Place::ReplacingHeader;
        let value = trim(value, is_wide_space);
        if value.is_empty() {
            return Ok(());
        }
        let target = target::authority(value, self.connection).ok_or(Unclear::Host(PLACE))?;
        self.host(PLACE, target)
    }

    /// Takes the host and path from a request target.
    fn target(&mut self, place: Place, word: &[u8]) -> Result<(Option<Host>, String), Unclear> {
        if word.len() > MAX_PATH_BYTES {
            return Err(Unclear::TooLong(place));
        }
        if word == b"*" {
            self.path(place, "*".to_owned())?;
            return Ok((None, "*".to_owned()));
        }
        if target::has_scheme(word) {
            let (target, path) = target::absolute(word).ok_or(Unclear::Target(place))?;
            let host = target.host.clone();
            self.host(place, target)?;
            self.path(place, path.clone())?;
            return Ok((Some(host), path));
        }
        if !word.starts_with(b"/") {
            return Err(Unclear::Target(place));
        }
        // `//host/path` is a path for most servers and a URL without a scheme for some.
        if let Some(target) = target::host_after_slashes(word, self.connection) {
            self.host(place, target)?;
        }
        let path = target::path_text(word);
        self.path(place, path.clone())?;
        Ok((None, path))
    }

    fn host(&mut self, place: Place, target: Target) -> Result<(), Unclear> {
        let hosts = &mut self.reading.hosts;
        if hosts.iter().any(|found| found.value == target) {
            return Ok(());
        }
        if hosts.len() >= MAX_HOSTS {
            return Err(Unclear::TooMany);
        }
        hosts.push(Found {
            place,
            value: target,
        });
        Ok(())
    }

    fn path(&mut self, place: Place, path: String) -> Result<(), Unclear> {
        let paths = &mut self.reading.paths;
        if paths.iter().any(|found| found.value == path) {
            return Ok(());
        }
        if paths.len() >= MAX_PATHS {
            return Err(Unclear::TooMany);
        }
        if path.len() > MAX_PATH_BYTES.saturating_mul(3) {
            return Err(Unclear::TooLong(place));
        }
        paths.push(Found { place, value: path });
        Ok(())
    }

    fn finish(mut self) -> Result<Reading, Unclear> {
        for prefix in std::mem::take(&mut self.prefixes) {
            for path in self.reading.paths.clone() {
                if path.value.starts_with('/') {
                    let joined = format!("{}{}", prefix.trim_end_matches('/'), path.value);
                    self.path(Place::ReplacingHeader, joined)?;
                }
            }
        }
        let paths = self.reading.paths.iter();
        let bytes: usize = paths.map(|path| path.value.len()).sum();
        if bytes.saturating_mul(self.reading.hosts.len()) > MAX_PAIR_BYTES {
            return Err(Unclear::TooMany);
        }
        Ok(self.reading)
    }
}

/// Words of a line with their start position.
fn words(line: &[u8], is_space: fn(u8) -> bool) -> impl Iterator<Item = (usize, &[u8])> {
    let mut at = 0_usize;
    line.split(move |&byte| is_space(byte))
        .filter_map(move |word| {
            let start = at;
            at = at.saturating_add(word.len()).saturating_add(1);
            (!word.is_empty()).then_some((start, word))
        })
}

fn first_word(line: &[u8]) -> &[u8] {
    words(line, is_space).next().map_or(b"", |(_, word)| word)
}

fn is_last_word(line: &[u8], start: usize, word: &[u8]) -> bool {
    let after = start.saturating_add(word.len());
    trim(line.get(after..).unwrap_or_default(), is_wide_space).is_empty()
}

/// The part of a version after its slash, if a word is `HTTP/` with a digit, in any letter case.
/// Node's parser also takes requests of two related protocols.
fn version_number(word: &[u8]) -> Option<&[u8]> {
    let (name, number) = word.split_at_checked(memchr(b'/', word)?)?;
    let number = number.get(1..)?;
    let is_known = [&b"http"[..], b"rtsp", b"ice"]
        .iter()
        .any(|known| name.eq_ignore_ascii_case(known));
    (is_known && number.first().is_some_and(u8::is_ascii_digit)).then_some(number)
}

fn is_version(word: &[u8]) -> bool {
    version_number(word).is_some()
}

fn ends_with_connect(word: &[u8]) -> bool {
    let word = trim(word, is_wide_space);
    word.len()
        .checked_sub(7)
        .and_then(|at| word.get(at..))
        .is_some_and(|end| end.eq_ignore_ascii_case(b"connect"))
}

fn split_header(line: &[u8]) -> Option<(&[u8], &[u8])> {
    let (name, value) = line.split_at_checked(memchr(b':', line)?)?;
    Some((name, value.get(1..)?))
}

/// Whether a word is a version with nothing but numbers. A word such as `HTTP/1.1"` in an uploaded
/// log is not one, but `HTTP/1.10` and `HTTP/01.1` are for some servers.
fn is_exact_version(word: &[u8]) -> bool {
    version_number(word)
        .is_some_and(|number| number.iter().all(|&b| b.is_ascii_digit() || b == b'.'))
}

/// Whether a line that a strict server cannot take apart is a request for one that splits it at any
/// space, but without a clear path.
fn has_unclear_target(line: &[u8]) -> bool {
    let words: Vec<&[u8]> = words(line, is_wide_space).map(|(_, word)| word).collect();
    let [method, target, rest @ ..] = words.as_slice() else {
        return false;
    };
    let is_request =
        rest.iter().any(|word| is_version(word)) || (rest.is_empty() && *method == b"GET");
    is_request && !target::is_clear_start(target)
}

/// Whether a body is the unfinished start of a request line, so that a server that ignores the body
/// joins it with the next message.
fn could_continue(body: &[u8]) -> bool {
    let is_end = |byte: &u8| matches!(byte, b'\r' | b'\n');
    let start = body.iter().take_while(|byte| is_wide_space(**byte)).count();
    let line = body.get(start..).unwrap_or_default();
    let method = line
        .iter()
        .take_while(|byte| !is_wide_space(**byte))
        .count();
    method < line.len()
        && !line.iter().any(is_end)
        && line.get(..method).is_some_and(lines::is_token)
}

/// Whether a server that ignores where the body ends could find a request in it.
fn has_request_line(body: &[u8]) -> bool {
    let has_version = |line: &[u8]| {
        words(line, is_wide_space)
            .skip(1)
            .any(|(_, word)| is_exact_version(word))
    };
    let versioned = lines(body, LineEnd::Any).any(|(_, line)| has_version(line));
    // At the very start, a line without a version counts too.
    let first = lines(body, LineEnd::Any).find(|(_, line)| !trim(line, is_wide_space).is_empty());
    versioned
        || first.is_some_and(|(_, line)| {
            let mut words = words(line, is_wide_space).map(|(_, word)| word);
            let method = words.next().unwrap_or_default();
            let target = words.next();
            // `GET word` and nothing more is an HTTP/0.9 request for some servers.
            let is_short = target.is_some() && method == b"GET" && words.next().is_none();
            is_short || lines::is_token(method) && target.is_some_and(target::is_clear_start)
        })
        || memmem::find(body, b"PRI * HTTP/2").is_some()
}

#[cfg(test)]
mod tests;
