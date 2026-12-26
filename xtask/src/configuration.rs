//! Protects the settings that make the lints strict.
//!
//! A lint table in a manifest, a second Clippy file, compiler flags in a Cargo configuration or a
//! crate outside the workspace would each weaken the checks without touching any Rust file.

use std::{collections::BTreeSet, fs};

use serde_json::Value as Json;
use toml::{Table, Value};

use crate::{
    layers::metadata,
    network::is_rust,
    process::{Failure, report},
    repository::files,
};

const CLIPPY: &str = "clippy.toml";
const CARGO: &str = ".cargo/config.toml";
const ROOT: &str = "Cargo.toml";
/// The only crate that may use unsafe code: no safe library offers the isolation of the systems.
const UNSAFE_REVIEWED: &str = "crates/sandbox/Cargo.toml";

/// Bans that must stay in `clippy.toml`.
const BANNED_TYPES: &[&str] = &[
    "std::net::TcpStream",
    "std::net::TcpListener",
    "std::net::UdpSocket",
    "tokio::net::TcpStream",
    "tokio::net::TcpListener",
    "tokio::net::TcpSocket",
    "tokio::net::UdpSocket",
];
const BANNED_METHODS: &[&str] = &[
    "std::net::ToSocketAddrs::to_socket_addrs",
    "tokio::net::lookup_host",
];

pub(crate) fn check() -> Result<(), Failure> {
    let files = files()?;
    let mut problems = find_extra_files(&files);
    problems.extend(check_clippy(&read(CLIPPY)?));
    problems.extend(check_cargo_configuration(&read(CARGO)?));
    let root = read(ROOT)?;
    problems.extend(check_workspace(&root));
    for name in files.iter().filter(|name| is_named(name, ROOT)) {
        problems.extend(check_manifest(name, &read(name)?, &root));
    }
    let known: BTreeSet<&str> = files.iter().map(String::as_str).collect();
    problems.extend(check_members(&metadata()?, &known));
    report("lint settings", &problems)
}

fn read(name: &str) -> Result<Table, Failure> {
    let text = fs::read_to_string(name)
        .map_err(|error| Failure::new(format!("cannot read {name}: {error}")))?;
    text.parse()
        .map_err(|error| Failure::new(format!("cannot read {name}: {error}")))
}

fn is_named(path: &str, name: &str) -> bool {
    path.rsplit('/')
        .next()
        .is_some_and(|last| last.eq_ignore_ascii_case(name))
}

fn find_extra_files(files: &[String]) -> Vec<String> {
    files
        .iter()
        .filter(|name| {
            let is_clippy = is_named(name, CLIPPY) || is_named(name, ".clippy.toml");
            let folder = name.rsplit_once('/').map_or("", |(folder, _)| folder);
            let is_cargo = is_named(folder, ".cargo")
                && (is_named(name, "config") || is_named(name, "config.toml"));
            (is_clippy && *name != CLIPPY) || (is_cargo && *name != CARGO)
        })
        .map(|name| format!("{name} overrides the shared settings; use the one at the root"))
        .collect()
}

fn check_clippy(settings: &Table) -> Vec<String> {
    let mut problems = Vec::new();
    for (key, required) in [
        ("disallowed-types", BANNED_TYPES),
        ("disallowed-methods", BANNED_METHODS),
    ] {
        let paths: Vec<&str> = settings
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                entry
                    .as_str()
                    .or_else(|| entry.get("path").and_then(Value::as_str))
            })
            .collect();
        for path in required.iter().filter(|path| !paths.contains(path)) {
            problems.push(format!("{CLIPPY} no longer bans {path}"));
        }
    }
    problems
}

fn check_cargo_configuration(settings: &Table) -> Vec<String> {
    let mut problems = Vec::new();
    for key in settings.keys() {
        if !["alias", "registry", "resolver"].contains(&key.as_str()) {
            problems.push(format!(
                "{CARGO} sets [{key}], which can change what is compiled or checked"
            ));
        }
    }
    let text = |table: &str, key: &str| {
        settings
            .get(table)
            .and_then(|table| table.get(key))
            .and_then(Value::as_str)
    };
    let aliases = settings.get("alias").and_then(Value::as_table);
    if aliases.is_some_and(|aliases| aliases.keys().any(|name| name != "xtask")) {
        problems.push(format!(
            "{CARGO} adds an alias, which could replace a tool such as `cargo clippy`"
        ));
    }
    if text("registry", "global-min-publish-age") != Some("7 days")
        || text("resolver", "incompatible-publish-age") != Some("deny")
    {
        problems.push(format!(
            "{CARGO} no longer makes new crate versions wait seven days"
        ));
    }
    problems
}

fn check_workspace(manifest: &Table) -> Vec<String> {
    let mut problems = Vec::new();
    let workspace = manifest.get("workspace");
    if workspace.and_then(|table| table.get("exclude")).is_some() {
        problems.push(format!("{ROOT} excludes folders from the workspace"));
    }
    let level = |group: &str, lint: &str| {
        let lint = workspace?.get("lints")?.get(group)?.get(lint)?;
        lint.as_str()
            .or_else(|| lint.get("level").and_then(Value::as_str))
    };
    for (group, lint, required) in [
        ("rust", "unsafe_code", "forbid"),
        ("clippy", "disallowed_types", "deny"),
        ("clippy", "disallowed_methods", "deny"),
    ] {
        if level(group, lint) != Some(required) {
            problems.push(format!(
                "{ROOT} must set the {group} lint {lint} to {required}"
            ));
        }
    }
    for (group, lint) in [("rust", "warnings"), ("clippy", "all"), ("clippy", "style")] {
        if level(group, lint) == Some("allow") {
            problems.push(format!("{ROOT} switches off the {group} group {lint}"));
        }
    }
    problems
}

/// The shared lints with what a crate needs that calls the operating system directly.
fn lints_for_unsafe(root: &Table) -> Option<Table> {
    let mut lints = root.get("workspace")?.get("lints")?.as_table()?.clone();
    for (group, lint) in [
        ("rust", "unsafe_code"),
        ("rust", "unsafe_op_in_unsafe_fn"),
        ("clippy", "undocumented_unsafe_blocks"),
    ] {
        let group = lints.get_mut(group)?.as_table_mut()?;
        group.insert(lint.to_owned(), Value::String("deny".to_owned()));
    }
    Some(lints)
}

fn check_manifest(name: &str, manifest: &Table, root: &Table) -> Vec<String> {
    let shared: Table = [("workspace".to_owned(), Value::Boolean(true))]
        .into_iter()
        .collect();
    let mut problems = Vec::new();
    if name == UNSAFE_REVIEWED {
        let lints = manifest.get("lints").and_then(Value::as_table);
        if lints.is_none() || lints != lints_for_unsafe(root).as_ref() {
            problems.push(format!(
                "{name} must repeat the shared lints, with only its three rules for unsafe code"
            ));
        }
    } else if manifest.contains_key("package")
        && manifest.get("lints").and_then(Value::as_table) != Some(&shared)
    {
        problems.push(format!(
            "{name} must contain `[lints] workspace = true` and no lints of its own"
        ));
    }
    if name != ROOT && manifest.contains_key("workspace") {
        problems.push(format!("{name} starts a second workspace"));
    }
    problems
}

/// Every manifest must be a workspace member, and every target must be a file that the checks read.
fn check_members(metadata: &Json, files: &BTreeSet<&str>) -> Vec<String> {
    let text = |value: &Json, key: &str| {
        value
            .get(key)
            .and_then(Json::as_str)
            .unwrap_or_default()
            .replace('\\', "/")
    };
    let root = format!("{}/", text(metadata, "workspace_root"));
    let relative = |path: &str| path.strip_prefix(&root).unwrap_or(path).to_owned();
    let mut problems = Vec::new();
    let mut members = BTreeSet::from([ROOT.to_owned()]);
    let packages = metadata.get("packages").and_then(Json::as_array);
    for package in packages.into_iter().flatten() {
        members.insert(relative(&text(package, "manifest_path")));
        let targets = package.get("targets").and_then(Json::as_array);
        for target in targets.into_iter().flatten() {
            let source = relative(&text(target, "src_path"));
            if !is_rust(&source) || !files.contains(source.as_str()) {
                problems.push(format!("{source} is compiled but not checked"));
            }
        }
    }
    for name in files.iter().filter(|name| is_named(name, ROOT)) {
        if !members.contains(*name) {
            problems.push(format!("{name} is not part of the workspace"));
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use serde_json::json;
    use toml::Table;

    use super::{
        UNSAFE_REVIEWED, check_cargo_configuration, check_clippy, check_manifest, check_members,
        check_workspace, find_extra_files,
    };

    fn parse(text: &str) -> Table {
        text.parse().expect("valid TOML")
    }

    fn root() -> Table {
        parse(include_str!("../../Cargo.toml"))
    }

    #[test]
    fn the_real_settings_pass() {
        assert!(check_clippy(&parse(include_str!("../../clippy.toml"))).is_empty());
        let cargo = parse(include_str!("../../.cargo/config.toml"));
        assert!(check_cargo_configuration(&cargo).is_empty());
        assert!(check_workspace(&parse(include_str!("../../Cargo.toml"))).is_empty());
    }

    #[test]
    fn rejects_a_removed_ban() {
        let real = include_str!("../../clippy.toml");
        let weaker = real.replace("\"std::net::UdpSocket\"", "\"std::net::Other\"");
        assert_eq!(check_clippy(&parse(&weaker)).len(), 1);
        assert_eq!(check_clippy(&parse("")).len(), 9);
    }

    #[test]
    fn rejects_extra_configuration_files() {
        for name in [
            ".clippy.toml",
            "crates/store/clippy.toml",
            "crates/store/.clippy.toml",
            ".cargo/config",
            "crates/store/.cargo/config.toml",
        ] {
            assert_eq!(find_extra_files(&[name.to_owned()]).len(), 1, "{name}");
        }
        let allowed = ["clippy.toml", ".cargo/config.toml", "src/config.toml"];
        assert!(find_extra_files(&allowed.map(str::to_owned)).is_empty());
    }

    #[test]
    fn rejects_flags_aliases_and_a_shorter_wait() {
        let real = include_str!("../../.cargo/config.toml");
        for extra in [
            "[build]\nrustflags = [\"--cap-lints=allow\"]",
            "[target.'cfg(all())']\nrustflags = [\"-A\", \"clippy::style\"]",
            "[env]\nCLIPPY_CONF_DIR = \"elsewhere\"",
        ] {
            let settings = parse(&format!("{real}\n{extra}\n"));
            assert_eq!(check_cargo_configuration(&settings).len(), 1, "{extra}");
        }
        let alias = parse(&real.replace("[alias]", "[alias]\nclippy = \"check\""));
        assert_eq!(check_cargo_configuration(&alias).len(), 1);
        let shorter = parse(&real.replace("7 days", "0 days"));
        assert_eq!(check_cargo_configuration(&shorter).len(), 1);
    }

    #[test]
    fn rejects_weaker_workspace_lints() {
        let real = include_str!("../../Cargo.toml");
        for (from, to) in [
            (
                "disallowed_types = \"deny\"",
                "disallowed_types = \"allow\"",
            ),
            ("disallowed_methods = \"deny\"", ""),
            ("unsafe_code = \"forbid\"", "unsafe_code = \"deny\""),
            (
                "dbg_macro = \"deny\"",
                "style = { level = \"allow\", priority = 1 }",
            ),
            ("resolver = \"3\"", "exclude = [\"crates/hidden\"]"),
        ] {
            assert!(real.contains(from), "{from}");
            let manifest = parse(&real.replace(from, to));
            assert_eq!(check_workspace(&manifest).len(), 1, "{to}");
        }
    }

    #[test]
    fn rejects_lint_tables_and_second_workspaces() {
        let file = "crates/store/Cargo.toml";
        let package = "[package]\nname = \"x\"\n";
        let ok = format!("{package}[lints]\nworkspace = true\n");
        assert!(check_manifest(file, &parse(&ok), &root()).is_empty());
        for lints in [
            "",
            "[lints]\nworkspace = false",
            "[lints.clippy]\ndisallowed_types = \"allow\"",
        ] {
            let manifest = parse(&format!("{package}{lints}\n"));
            assert_eq!(check_manifest(file, &manifest, &root()).len(), 1, "{lints}");
        }
        let second = parse(&format!("{ok}[workspace]\n"));
        assert_eq!(check_manifest(file, &second, &root()).len(), 1);
    }

    #[test]
    fn only_the_reviewed_crate_may_use_unsafe_code() {
        let real = include_str!("../../crates/sandbox/Cargo.toml");
        let check = |name, text: &str| check_manifest(name, &parse(text), &root()).len();
        assert_eq!(check(UNSAFE_REVIEWED, real), 0);
        assert_eq!(check("crates/store/Cargo.toml", real), 1);
        for (from, to) in [
            ("unsafe_code = \"deny\"", "unsafe_code = \"allow\""),
            ("undocumented_unsafe_blocks = \"deny\"", ""),
            ("disallowed_types = \"deny\"", ""),
            ("unwrap_used = \"deny\"", "unwrap_used = \"warn\""),
        ] {
            assert!(real.contains(from), "{from}");
            assert_eq!(check(UNSAFE_REVIEWED, &real.replace(from, to)), 1, "{to}");
        }
    }

    #[test]
    fn rejects_crates_and_targets_that_no_check_reads() {
        let metadata = |source: &str| {
            json!({
                "workspace_root": "C:\\work",
                "packages": [{
                    "manifest_path": "C:\\work\\crates\\a\\Cargo.toml",
                    "targets": [{ "src_path": source }],
                }],
            })
        };
        let files = BTreeSet::from([
            "Cargo.toml",
            "crates/a/Cargo.toml",
            "crates/a/src/lib.rs",
            "crates/a/src/lib.txt",
        ]);
        let good = metadata("C:\\work\\crates\\a\\src\\lib.rs");
        assert!(check_members(&good, &files).is_empty());
        for source in ["C:\\work\\crates\\a\\src\\lib.txt", "C:\\other\\lib.rs"] {
            assert_eq!(
                check_members(&metadata(source), &files).len(),
                1,
                "{source}"
            );
        }
        let mut hidden = files;
        hidden.insert("fuzz/Cargo.toml");
        assert_eq!(check_members(&good, &hidden).len(), 1);
    }
}
