//! Enforces the inward dependency rule.
//!
//! Every crate under `crates/` must be listed with the workspace crates it may use. An unlisted
//! crate fails the check, so adding one is always a reviewed decision. Network libraries, practice
//! labs and the license of the pack SDK have their own rules here too.

use std::{collections::BTreeMap, fs, path::Path};

use serde_json::Value;

use crate::process::{Failure, capture, report};

struct Layer {
    name: &'static str,
    may_use: &'static [&'static str],
}

const LAYERS: &[Layer] = &[
    Layer {
        name: "rawbyte-core",
        may_use: &[],
    },
    Layer {
        name: "rawbyte-secrets",
        may_use: &["rawbyte-core"],
    },
    Layer {
        name: "rawbyte-query",
        may_use: &["rawbyte-core"],
    },
    Layer {
        name: "rawbyte-transform",
        may_use: &["rawbyte-core", "rawbyte-secrets"],
    },
    Layer {
        name: "rawbyte-store",
        may_use: &["rawbyte-core", "rawbyte-query", "rawbyte-secrets"],
    },
    Layer {
        name: "rawbyte-gate",
        may_use: &["rawbyte-core", "rawbyte-secrets"],
    },
    Layer {
        name: "rawbyte-client",
        may_use: &["rawbyte-core", "rawbyte-secrets", "rawbyte-gate"],
    },
    Layer {
        name: "rawbyte-keychain",
        may_use: &["rawbyte-core", "rawbyte-secrets"],
    },
    Layer {
        name: "rawbyte-vault",
        may_use: &["rawbyte-core", "rawbyte-secrets", "rawbyte-keychain"],
    },
    Layer {
        name: "rawbyte-authority",
        may_use: &["rawbyte-core", "rawbyte-secrets"],
    },
    Layer {
        name: "rawbyte-proxy",
        may_use: &[
            "rawbyte-core",
            "rawbyte-secrets",
            "rawbyte-gate",
            "rawbyte-client",
            "rawbyte-authority",
        ],
    },
    // It must not know the gate: a run gets one way out from its caller, and nothing else.
    Layer {
        name: "rawbyte-sandbox",
        may_use: &["rawbyte-secrets"],
    },
    // Only the worker in the sandbox uses it, so it knows neither the store nor the gate.
    Layer {
        name: "rawbyte-import",
        may_use: &["rawbyte-core", "rawbyte-secrets", "rawbyte-transform"],
    },
    Layer {
        name: "rawbyte-pack",
        may_use: &["rawbyte-core"],
    },
    Layer {
        name: "rawbyte-protocol",
        may_use: &["rawbyte-core"],
    },
    Layer {
        name: "rawbyte-commands",
        may_use: &["rawbyte-core", "rawbyte-secrets"],
    },
];

/// Libraries that open connections or resolve names, or that offer safe calls to do so. Only the
/// gate may use them, also for tests, because a test must not reach the internet either.
const NETWORK: &[&str] = &[
    "async-io",
    "async-net",
    "async-std",
    "attohttpc",
    "curl",
    "dns-lookup",
    "h3-quinn",
    "hickory-client",
    "hickory-resolver",
    "hyper-util",
    "isahc",
    "minreq",
    "mio",
    "nix",
    "quinn",
    "reqwest",
    "rustix",
    "smol",
    "socket2",
    "surf",
    "tokio-tungstenite",
    "tungstenite",
    "ureq",
    "wtransport",
];

/// Reviewed uses of a network library outside the gate: package, library and reason.
const NETWORK_REVIEWED: &[(&str, &str, &str)] = &[
    (
        "rawbyte-lab-support",
        "hyper-util",
        "adapts the loopback connections that the labs already hold",
    ),
    (
        "rawbyte-lab-protocols",
        "hyper-util",
        "adapts the loopback connections that the labs already hold",
    ),
    (
        "rawbyte-lab-protocols",
        "tokio-tungstenite",
        "only the WebSocket handshake, on a connection that the lab already holds",
    ),
    (
        "rawbyte-lab-protocols",
        "quinn",
        "the HTTP/3 practice server opens its own loopback socket",
    ),
    (
        "rawbyte-lab-protocols",
        "h3-quinn",
        "the HTTP/3 practice server runs on quinn",
    ),
    (
        "rawbyte-lab-protocols",
        "wtransport",
        "the WebTransport practice server opens its own loopback socket",
    ),
];

/// Frameworks that must never reach a library crate.
const INTERFACE: &[&str] = &["tauri", "wry", "tao"];

const LAB: &str = "rawbyte-lab-";
const COPYLEFT: &str = "AGPL";
/// The pack SDK, which anyone may use under the Apache license.
const SDK: &str = "packages/sdk";
const SDK_LICENSE: &str = "Apache-2.0";

struct Dependency {
    name: String,
    is_dev: bool,
}

struct Package {
    name: String,
    /// Folder from the workspace root, such as `crates/core`.
    folder: String,
    license: String,
    dependencies: Vec<Dependency>,
}

pub(crate) fn check() -> Result<(), Failure> {
    let mut problems = find_problems(&packages(&metadata()?));
    problems.extend(check_npm_sdk()?);
    report("crate layers", &problems)
}

/// Describes the workspace members without their dependencies' own metadata.
pub(crate) fn metadata() -> Result<Value, Failure> {
    let text = capture(
        "cargo",
        &["metadata", "--format-version", "1", "--no-deps", "--locked"],
    )?;
    serde_json::from_str(&text)
        .map_err(|error| Failure::new(format!("cannot read cargo metadata: {error}")))
}

fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn list<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    value
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn packages(metadata: &Value) -> Vec<Package> {
    let root = text(metadata, "workspace_root").replace('\\', "/");
    list(metadata, "packages")
        .map(|package| {
            let manifest = text(package, "manifest_path").replace('\\', "/");
            let folder = manifest
                .strip_prefix(&root)
                .unwrap_or(&manifest)
                .trim_start_matches('/')
                .trim_end_matches("/Cargo.toml");
            Package {
                name: text(package, "name"),
                folder: folder.to_owned(),
                license: text(package, "license"),
                dependencies: list(package, "dependencies")
                    .map(|dependency| Dependency {
                        name: text(dependency, "name"),
                        is_dev: text(dependency, "kind") == "dev",
                    })
                    .collect(),
            }
        })
        .collect()
}

fn find_problems(packages: &[Package]) -> Vec<String> {
    let mut problems = Vec::new();
    for package in packages {
        check_license(package, packages, &mut problems);
        check_shared_rules(package, &mut problems);
        if package.folder.starts_with("crates/") {
            check_layer(package, &mut problems);
        }
    }
    problems
}

fn check_layer(package: &Package, problems: &mut Vec<String>) {
    let Some(layer) = LAYERS.iter().find(|layer| layer.name == package.name) else {
        problems.push(format!(
            "{} is not listed in xtask/src/layers.rs",
            package.name
        ));
        return;
    };
    for dependency in package.dependencies.iter().filter(|d| !d.is_dev) {
        let name = dependency.name.as_str();
        // Labs have their own rule, which applies everywhere.
        if name.starts_with("rawbyte-") && !name.starts_with(LAB) && !layer.may_use.contains(&name)
        {
            problems.push(format!("{} may not use {name}", package.name));
        }
        if INTERFACE.contains(&name) {
            problems.push(format!(
                "{} may not use the interface library {name}",
                package.name
            ));
        }
    }
}

fn check_shared_rules(package: &Package, problems: &mut Vec<String>) {
    for dependency in &package.dependencies {
        let name = dependency.name.as_str();
        let is_reviewed = package.name == "rawbyte-gate"
            || NETWORK_REVIEWED
                .iter()
                .any(|(user, library, _)| *user == package.name && *library == name);
        if NETWORK.contains(&name) && !is_reviewed {
            problems.push(format!(
                "{} may not use the network library {name}",
                package.name
            ));
        }
        if name.starts_with(LAB) && !dependency.is_dev && !package.folder.starts_with("labs/") {
            problems.push(format!(
                "{} may use the vulnerable lab {name} only in tests",
                package.name
            ));
        }
    }
}

/// Code under a permissive license must not pull in AGPL code from this repository, or its users
/// would be bound by the AGPL without knowing it.
fn check_license(package: &Package, packages: &[Package], problems: &mut Vec<String>) {
    if package.folder == SDK || package.folder.starts_with(&format!("{SDK}/")) {
        if package.license != SDK_LICENSE {
            problems.push(format!(
                "{} is part of the SDK and must use {SDK_LICENSE}",
                package.name
            ));
        }
    } else if package.license.is_empty() {
        problems.push(format!("{} states no license", package.name));
    }
    if package.license.contains(COPYLEFT) {
        return;
    }
    for dependency in &package.dependencies {
        let is_copyleft = packages
            .iter()
            .any(|other| other.name == dependency.name && other.license.contains(COPYLEFT));
        if is_copyleft {
            problems.push(format!(
                "{} is {} and may not use {}, which is {COPYLEFT}",
                package.name, package.license, dependency.name
            ));
        }
    }
}

/// Applies the same license rule to the npm side of the SDK, once it has a manifest.
fn check_npm_sdk() -> Result<Vec<String>, Failure> {
    let mut manifests = Vec::new();
    for parent in ["apps", "packages"] {
        let Ok(folders) = fs::read_dir(parent) else {
            continue;
        };
        for folder in folders {
            let folder = folder
                .map_err(|error| Failure::new(format!("cannot read {parent}: {error}")))?
                .path();
            if let Some(manifest) = read_package(&folder.join("package.json"))? {
                manifests.push(manifest);
            }
        }
    }
    let sdk = read_package(&Path::new(SDK).join("package.json"))?;
    Ok(sdk.map_or_else(Vec::new, |sdk| find_npm_problems(&sdk, &manifests)))
}

fn read_package(path: &Path) -> Result<Option<Value>, Failure> {
    if !path.is_file() {
        return Ok(None);
    }
    let text = fs::read_to_string(path)
        .map_err(|error| Failure::new(format!("cannot read {}: {error}", path.display())))?;
    serde_json::from_str(&text)
        .map(Some)
        .map_err(|error| Failure::new(format!("cannot read {}: {error}", path.display())))
}

fn find_npm_problems(sdk: &Value, manifests: &[Value]) -> Vec<String> {
    let licenses: BTreeMap<String, String> = manifests
        .iter()
        .map(|manifest| (text(manifest, "name"), text(manifest, "license")))
        .collect();
    let mut problems = Vec::new();
    if text(sdk, "license") != SDK_LICENSE {
        problems.push(format!("{SDK}/package.json must use {SDK_LICENSE}"));
    }
    for group in [
        "dependencies",
        "devDependencies",
        "optionalDependencies",
        "peerDependencies",
    ] {
        let entries = sdk.get(group).and_then(Value::as_object);
        for (name, version) in entries.into_iter().flatten() {
            // `"alias": "workspace:name@*"` installs `name`.
            let version = version.as_str().unwrap_or_default();
            let target = version
                .strip_prefix("workspace:")
                .and_then(|rest| rest.rsplit_once('@'))
                .map_or(name.as_str(), |(target, _)| target);
            let license = licenses.get(target).map(String::as_str);
            if license.is_some_and(|license| license != SDK_LICENSE) {
                problems.push(format!(
                    "{SDK}/package.json may not use {target}, which is not {SDK_LICENSE}"
                ));
            }
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Dependency, Package, find_npm_problems, find_problems, packages};

    fn package(name: &str, folder: &str, dependencies: &[&str]) -> Package {
        Package {
            name: name.to_owned(),
            folder: folder.to_owned(),
            license: "AGPL-3.0-or-later".to_owned(),
            dependencies: dependencies
                .iter()
                .map(|&name| Dependency {
                    name: name.trim_start_matches("dev:").to_owned(),
                    is_dev: name.starts_with("dev:"),
                })
                .collect(),
        }
    }

    #[test]
    fn accepts_inward_dependencies() {
        let packages = [
            package(
                "rawbyte-core",
                "crates/core",
                &["serde", "dev:rawbyte-lab-access"],
            ),
            package("rawbyte-gate", "crates/gate", &["rawbyte-core", "socket2"]),
            package(
                "rawbyte-lab-protocols",
                "labs/protocols",
                &["rawbyte-lab-support", "quinn"],
            ),
        ];
        assert_eq!(find_problems(&packages), Vec::<String>::new());
    }

    #[test]
    fn rejects_deliberate_violations() {
        for (name, folder, dependency) in [
            ("rawbyte-core", "crates/core", "rawbyte-gate"),
            ("rawbyte-core", "crates/core", "reqwest"),
            ("rawbyte-core", "crates/core", "dev:reqwest"),
            ("rawbyte-commands", "crates/commands", "tauri"),
            ("rawbyte-secrets", "crates/secrets", "ureq"),
            ("rawbyte-store", "crates/store", "rawbyte-lab-access"),
            ("rawbyte-desktop", "apps/desktop/src-tauri", "reqwest"),
            (
                "rawbyte-desktop",
                "apps/desktop/src-tauri",
                "rawbyte-lab-access",
            ),
            ("rawbyte-lab-access", "labs/access", "quinn"),
            ("xtask", "xtask", "ureq"),
        ] {
            assert_eq!(
                find_problems(&[package(name, folder, &[dependency])]).len(),
                1,
                "{name} -> {dependency} was accepted"
            );
        }
        let unlisted = package("rawbyte-unknown", "crates/unknown", &[]);
        assert_eq!(find_problems(&[unlisted]).len(), 1);
    }

    #[test]
    fn the_sdk_stays_free_of_agpl_code() {
        let sdk = |license: &str, dependencies: &[&str]| Package {
            license: license.to_owned(),
            ..package("rawbyte-sdk", "packages/sdk", dependencies)
        };
        let core = || package("rawbyte-core", "crates/core", &[]);
        let count = |sdk: Package| find_problems(&[sdk, core()]).len();
        assert_eq!(count(sdk("Apache-2.0", &["serde"])), 0);
        assert_eq!(count(sdk("Apache-2.0", &["rawbyte-core"])), 1);
        assert_eq!(count(sdk("Apache-2.0", &["dev:rawbyte-core"])), 1);
        assert_eq!(count(sdk("AGPL-3.0-or-later", &[])), 1);
        assert_eq!(count(sdk("", &[])), 1);
    }

    #[test]
    fn the_npm_sdk_follows_the_same_rule() {
        let others = [
            json!({ "name": "@rawbyte/ui", "license": "AGPL-3.0-or-later" }),
            json!({ "name": "@rawbyte/format", "license": "Apache-2.0" }),
        ];
        let count = |sdk| find_npm_problems(&sdk, &others).len();
        let good = json!({
            "license": "Apache-2.0",
            "dependencies": { "@rawbyte/format": "workspace:*", "zod": "4.0.0" },
        });
        assert_eq!(count(good), 0);
        assert_eq!(count(json!({ "license": "MIT" })), 1);
        for group in ["dependencies", "devDependencies", "peerDependencies"] {
            let direct = json!({ "@rawbyte/ui": "workspace:*" });
            assert_eq!(count(json!({ "license": "Apache-2.0", group: direct })), 1);
            let alias = json!({ "ui": "workspace:@rawbyte/ui@*" });
            assert_eq!(count(json!({ "license": "Apache-2.0", group: alias })), 1);
        }
    }

    #[test]
    fn reads_folders_from_cargo_metadata() {
        let found = packages(&json!({
            "workspace_root": "C:\\work",
            "packages": [{
                "name": "a",
                "license": "MIT",
                "manifest_path": "C:\\work\\crates\\a\\Cargo.toml",
                "dependencies": [{ "name": "b", "kind": "dev" }, { "name": "c", "kind": null }],
            }],
        }));
        let [package] = found.as_slice() else {
            panic!("expected one package");
        };
        assert_eq!(package.folder, "crates/a");
        let kinds: Vec<bool> = package.dependencies.iter().map(|d| d.is_dev).collect();
        assert_eq!(kinds, [true, false]);
    }
}
