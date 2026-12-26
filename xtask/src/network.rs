//! Keeps the list of files that may touch sockets or resolve names.
//!
//! Clippy bans those types everywhere, but any file can switch a lint off for itself or hide code
//! from Clippy. This check reads every Rust file as tokens, so comments and strings do not count
//! and spacing cannot hide anything. It refuses:
//!
//! - the names of socket and lookup types outside the reviewed files
//! - every way to switch the ban off, by lint name or by a group that contains it
//! - code that Clippy would not see, such as `cfg(not(clippy))` or `include!`

use std::fs;

use proc_macro2::{Delimiter, Spacing, TokenStream, TokenTree};

use crate::{
    process::{Failure, report},
    repository::files,
};

/// Reviewed exceptions: file and reason. A change here needs a maintainer's review.
const ALLOWED: &[(&str, &str)] = &[
    (
        "crates/gate/src/connect.rs",
        "the gate opens every outgoing connection",
    ),
    (
        "crates/gate/tests/connections.rs",
        "the tests run loopback servers to see what really arrives",
    ),
    (
        "crates/proxy/src/listen.rs",
        "the proxy listens here, on 127.0.0.1 or ::1 and on nothing else",
    ),
    (
        "crates/sandbox/src/helper/check.rs",
        "before a tool runs, it tries to leave the sandbox and has to be refused",
    ),
    (
        "crates/sandbox/src/helper/forward.rs",
        "listens on the loopback of the sandbox and passes everything to the engine",
    ),
    (
        "crates/sandbox/tests/probe/network.rs",
        "the escape tests try each way out with it, and it is never shipped",
    ),
    (
        "labs/support/src/listen.rs",
        "the labs listen here, on loopback unless a flag with a warning allows more",
    ),
    (
        "labs/support/src/client.rs",
        "the lab tests connect here, and it refuses any address that is not loopback",
    ),
];

/// Files that may load code written by their own reviewed build script: file and reason.
const GENERATED: &[(&str, &str)] = &[(
    "labs/protocols/src/grpc.rs",
    "the gRPC service is generated from the method list in the lab's build script",
)];

/// Types and functions that open connections, accept them or resolve names.
const NAMES: &[&str] = &[
    "TcpListener",
    "TcpSocket",
    "TcpStream",
    "ToSocketAddrs",
    "UdpSocket",
    "lookup_host",
    "to_socket_addrs",
];
const LINTS: &[&str] = &["disallowed_methods", "disallowed_types"];
/// Lint groups that contain the two lints above.
const GROUPS: &[&str] = &["all", "style"];
const LEVELS: &[&str] = &["allow", "cfg_attr", "deny", "expect", "forbid", "warn"];

pub(crate) fn check() -> Result<(), Failure> {
    let files = files()?;
    let mut problems = Vec::new();
    for (file, _) in ALLOWED.iter().chain(GENERATED) {
        if !files.iter().any(|name| name == file) {
            problems.push(format!(
                "{file} is a reviewed exception but does not exist; remove it from the list"
            ));
        }
    }
    for name in files.iter().filter(|name| is_rust(name)) {
        let text = fs::read_to_string(name)
            .map_err(|error| Failure::new(format!("cannot read {name}: {error}")))?;
        problems.extend(find_problems(name, &text));
    }
    report("network access", &problems)
}

/// Whether the compiler could load a file with this name as Rust source.
pub(crate) fn is_rust(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("rs"))
}

fn find_problems(name: &str, text: &str) -> Vec<String> {
    let is_listed = |list: &[(&str, &str)]| list.iter().any(|(file, _)| *file == name);
    let Ok(tokens) = text.parse::<TokenStream>() else {
        return vec![format!("{name} cannot be read as Rust code")];
    };
    let mut scan = Scan {
        reviewed: is_listed(ALLOWED),
        generated: is_listed(GENERATED),
        found: Vec::new(),
    };
    scan.stream(tokens, false);
    scan.found
        .into_iter()
        .map(|(line, problem)| format!("{name}:{line} {problem}"))
        .collect()
}

struct Scan {
    reviewed: bool,
    generated: bool,
    found: Vec<(usize, String)>,
}

impl Scan {
    fn stream(&mut self, stream: TokenStream, in_attribute: bool) {
        let tokens: Vec<TokenTree> = stream.into_iter().collect();
        for (index, token) in tokens.iter().enumerate() {
            let rest = tokens.get(index..).unwrap_or_default();
            match token {
                TokenTree::Ident(_) => {
                    if let Some(problem) = self.ident(rest, in_attribute) {
                        self.add(token, problem);
                    }
                }
                TokenTree::Punct(_) => {
                    if is_punct(rest.first(), '$')
                        && matches!(rest.get(1), Some(TokenTree::Ident(_)))
                        && is_punct(rest.get(2), '!')
                        && matches!(rest.get(3), Some(TokenTree::Group(_)))
                    {
                        self.add(
                            token,
                            "calls a macro named by a macro argument, which can hide `include!`"
                                .to_owned(),
                        );
                    }
                }
                TokenTree::Group(group) => {
                    let attribute = group.delimiter() == Delimiter::Bracket
                        && starts_attribute(tokens.get(..index).unwrap_or_default());
                    if attribute {
                        self.attribute(token, &group.stream());
                    }
                    self.stream(group.stream(), in_attribute || attribute);
                }
                TokenTree::Literal(_) => {}
            }
        }
    }

    fn ident(&self, rest: &[TokenTree], in_attribute: bool) -> Option<String> {
        let name = word(rest.first())?;
        let name = name.as_str();
        if NAMES.contains(&name) && !self.reviewed {
            return Some(format!(
                "uses {name} without being a reviewed exception; connect through rawbyte-gate"
            ));
        }
        match name {
            "clippy" => self.lint_name(rest),
            "include" if self.generated && loads_build_output(rest) => None,
            "include"
                if is_punct(rest.get(1), '!') || word(rest.get(1)).as_deref() == Some("as") =>
            {
                Some("uses `include!`, which can load code that no check reads".to_owned())
            }
            "include_proto" => {
                Some("uses `include_proto!`, which loads code that no check reads".to_owned())
            }
            "path" if in_attribute && is_punct(rest.get(1), '=') => {
                Some("sets a module path, which can load code that no check reads".to_owned())
            }
            _ => None,
        }
    }

    fn lint_name(&self, rest: &[TokenTree]) -> Option<String> {
        if !(is_punct(rest.get(1), ':') && is_punct(rest.get(2), ':')) {
            return Some("refers to `clippy` outside a lint name, which can hide code".to_owned());
        }
        let Some(lint) = word(rest.get(3)) else {
            return Some("builds a Clippy lint name from a macro argument".to_owned());
        };
        if GROUPS.contains(&lint.as_str()) {
            return Some(format!(
                "names clippy::{lint}, a group that contains the network ban; name single lints"
            ));
        }
        (LINTS.contains(&lint.as_str()) && !self.reviewed)
            .then(|| format!("names clippy::{lint} without being a reviewed exception"))
    }

    fn attribute(&mut self, at: &TokenTree, stream: &TokenStream) {
        let tokens: Vec<TokenTree> = stream.clone().into_iter().collect();
        let first = word(tokens.first());
        let sets_level = first.as_deref().is_some_and(|name| LEVELS.contains(&name));
        // `#[$meta]` is safe because its argument is written out, and checked, at the call.
        // `#[$meta:meta]` is the same thing in a macro pattern.
        let is_whole_argument =
            tokens.len() == 2 || (tokens.len() == 4 && is_punct(tokens.get(2), ':'));
        let is_built = is_punct(tokens.first(), '$') && !is_whole_argument;
        if is_built || (sets_level && contains(stream, &|token| is_punct(Some(token), '$'))) {
            self.add(
                at,
                "builds an attribute from macro arguments, which can switch lints off".to_owned(),
            );
        }
        if sets_level
            && !matches!(first.as_deref(), Some("deny" | "forbid"))
            && contains(stream, &|token| {
                word(Some(token)).as_deref() == Some("warnings")
            })
        {
            self.add(
                at,
                "lowers every warning at once; name single lints".to_owned(),
            );
        }
    }

    fn add(&mut self, at: &TokenTree, problem: String) {
        self.found.push((at.span().start().line, problem));
    }
}

/// Whether this is `include!(concat!(env!("OUT_DIR"), "/name"))`, which cannot leave the folder.
fn loads_build_output(rest: &[TokenTree]) -> bool {
    let [_, bang, TokenTree::Group(group), ..] = rest else {
        return false;
    };
    let text: String = group.stream().to_string().split_whitespace().collect();
    is_punct(Some(bang), '!')
        && text.starts_with("concat!(env!(\"OUT_DIR\"),\"/")
        && !text.contains("..")
        && !text.contains('\\')
}

fn starts_attribute(before: &[TokenTree]) -> bool {
    match before {
        [.., hash, bang] if is_punct(Some(bang), '!') => is_punct(Some(hash), '#'),
        [.., hash] => is_punct(Some(hash), '#'),
        [] => false,
    }
}

fn contains(stream: &TokenStream, matches: &dyn Fn(&TokenTree) -> bool) -> bool {
    stream.clone().into_iter().any(|token| {
        matches(&token)
            || matches!(&token, TokenTree::Group(group) if contains(&group.stream(), matches))
    })
}

/// The name of an identifier, without the raw prefix: `r#clippy` and `clippy` are the same.
fn word(token: Option<&TokenTree>) -> Option<String> {
    let Some(TokenTree::Ident(ident)) = token else {
        return None;
    };
    let text = ident.to_string();
    Some(text.strip_prefix("r#").unwrap_or(&text).to_owned())
}

/// Whether a token is this character. A `!` counts only alone, so `!=` is not a macro call.
fn is_punct(token: Option<&TokenTree>, expected: char) -> bool {
    matches!(token, Some(TokenTree::Punct(punct))
        if punct.as_char() == expected
            && (expected != '!' || punct.spacing() == Spacing::Alone))
}

#[cfg(test)]
mod tests {
    use super::find_problems;

    const FILE: &str = "crates/store/src/lib.rs";
    const REVIEWED: &str = "crates/gate/src/connect.rs";

    #[test]
    fn rejects_every_known_way_around_the_ban() {
        for code in [
            "#![allow(clippy::disallowed_types)]",
            "#[expect(clippy::disallowed_methods, reason = \"x\")] fn f() {}",
            "#[allow(clippy :: /* gap */ disallowed_types)] fn f() {}",
            "#[allow(r#clippy::r#disallowed_types)] fn f() {}",
            "#[cfg_attr(all(), allow(clippy::disallowed_types))] fn f() {}",
            "#![allow(clippy::all)]",
            "#![allow(clippy::style)]",
            "#![allow(warnings)]",
            "#[cfg_attr(all(), allow(warnings))] fn f() {}",
            "macro_rules! m { ($l:ident) => { #[allow(clippy::$l)] fn f() {} } }",
            "macro_rules! m { ($a:ident, $b:ident) => { #[allow($a::$b)] fn f() {} } }",
            "macro_rules! m { ($($t:tt),*) => { #[$($t)*] fn f() {} } }",
            "macro_rules! m { ($a:ident $b:tt) => { #[$a $b] fn f() {} } }",
            "m!(clippy, disallowed_types);",
            "#[cfg(not(clippy))] fn f() {}",
            "fn f() -> bool { cfg!(clippy) }",
            "include!(\"code.txt\");",
            "tonic::include_proto!(\"service\");",
            "use std::include as load; load!(\"code.txt\");",
            "macro_rules! m { ($n:ident) => { $n!(\"code.txt\"); } } ",
            "#[path = \"code.txt\"] mod code;",
            "#[cfg_attr(all(), path = \"code.txt\")] mod code;",
            "use std::net::TcpStream;",
            "use std::net::{self, TcpListener as L};",
            "type S = tokio::net::r#UdpSocket;",
            "#[cfg(windows)] fn f() { std::net::ToSocketAddrs::to_socket_addrs(\"a:1\"); }",
            "async fn f() { tokio::net::lookup_host(\"a:1\").await; }",
            "fn broken( {",
        ] {
            assert!(!find_problems(FILE, code).is_empty(), "accepted {code}");
        }
    }

    #[test]
    fn accepts_ordinary_code() {
        for code in [
            "fn main() {}",
            "// TcpStream and clippy::all\nfn f() {}",
            "/// Not a `TcpStream`.\nfn f() -> &'static str { \"clippy::all include!\" }",
            "#[expect(clippy::new_without_default, reason = \"x\")] fn f() {}",
            "#![deny(warnings)]",
            "macro_rules! m { ($(#[$meta:meta])* $t:expr) => { $(#[$meta])* #[doc = $t] fn f() {} } }",
            "fn f(include: Vec<u8>, path: u8) -> bool { let path = 1; include != path }",
            "const A: &str = include_str!(\"a.txt\");",
            "use std::net::{IpAddr, SocketAddr};",
        ] {
            assert_eq!(find_problems(FILE, code), Vec::<String>::new(), "{code}");
        }
    }

    #[test]
    fn reviewed_files_may_use_sockets_but_not_lint_groups() {
        let code = "#![expect(clippy::disallowed_types)]\nuse std::net::TcpStream;";
        assert!(find_problems(REVIEWED, code).is_empty());
        assert!(!find_problems("crates/gate/src/scope.rs", code).is_empty());
        assert!(!find_problems(REVIEWED, "#![allow(clippy::style)]").is_empty());
        assert!(!find_problems(REVIEWED, "include!(\"x\");").is_empty());
    }

    #[test]
    fn listed_files_may_load_only_what_their_build_script_wrote() {
        let file = "labs/protocols/src/grpc.rs";
        let output = "include!(concat!(env!(\"OUT_DIR\"), \"/service.rs\"));";
        assert!(find_problems(file, output).is_empty());
        assert!(!find_problems(FILE, output).is_empty());
        for code in [
            "include!(\"code.txt\");",
            "include!(concat!(env!(\"OUT_DIR\"), \"/../../code.txt\"));",
            "include!(concat!(env!(\"HOME\"), \"/code.txt\"));",
            "use std::include as load;",
            "use std::net::TcpStream;",
            "#![allow(clippy::all)]",
        ] {
            assert!(!find_problems(file, code).is_empty(), "accepted {code}");
        }
    }

    #[test]
    fn names_the_line() {
        let found = find_problems(FILE, "fn f() {}\n\nuse std::net::TcpStream;");
        assert!(
            found
                .iter()
                .any(|problem| problem.starts_with("crates/store/src/lib.rs:3 "))
        );
    }
}
