//! Enforces the inward dependency rule.
//!
//! Every crate under `crates/` must be listed with the workspace crates it may use. An unlisted
//! crate fails the check, so adding one is always a reviewed decision.

use serde_json::Value;

use crate::process::{Failure, capture};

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
        may_use: &["rawbyte-core"],
    },
    Layer {
        name: "rawbyte-commands",
        may_use: &["rawbyte-core", "rawbyte-secrets"],
    },
];

/// Dependencies that open connections or resolve names. Only the gate may use them.
const NETWORK: &[&str] = &[
    "curl",
    "hickory-client",
    "hickory-resolver",
    "hyper-util",
    "isahc",
    "quinn",
    "reqwest",
    "socket2",
    "tungstenite",
    "ureq",
];

/// Frameworks that must never reach a library crate.
const INTERFACE: &[&str] = &["tauri", "wry", "tao"];

struct Package {
    name: String,
    in_crates: bool,
    dependencies: Vec<String>,
}

pub(crate) fn check() -> Result<(), Failure> {
    let text = capture(
        "cargo",
        &["metadata", "--format-version", "1", "--no-deps", "--locked"],
    )?;
    let metadata: Value = serde_json::from_str(&text)
        .map_err(|error| Failure::new(format!("cannot read cargo metadata: {error}")))?;
    let problems = find_problems(&packages(&metadata));
    if problems.is_empty() {
        println!("ok       crate layers");
        Ok(())
    } else {
        Err(Failure::new(format!(
            "crate layers are broken:\n  - {}",
            problems.join("\n  - ")
        )))
    }
}

fn packages(metadata: &Value) -> Vec<Package> {
    let text = |value: &Value, key: &str| {
        value
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let list = |value: &Value, key: &str| {
        value
            .get(key)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    list(metadata, "packages")
        .iter()
        .map(|package| Package {
            name: text(package, "name"),
            in_crates: text(package, "manifest_path")
                .replace('\\', "/")
                .contains("/crates/"),
            dependencies: list(package, "dependencies")
                .iter()
                .filter(|dependency| dependency.get("kind").and_then(Value::as_str) != Some("dev"))
                .map(|dependency| text(dependency, "name"))
                .collect(),
        })
        .collect()
}

fn find_problems(packages: &[Package]) -> Vec<String> {
    let mut problems = Vec::new();
    for package in packages.iter().filter(|package| package.in_crates) {
        let Some(layer) = LAYERS.iter().find(|layer| layer.name == package.name) else {
            problems.push(format!(
                "{} is not listed in xtask/src/layers.rs",
                package.name
            ));
            continue;
        };
        for dependency in &package.dependencies {
            let name = dependency.as_str();
            if name.starts_with("rawbyte-") && !layer.may_use.contains(&name) {
                problems.push(format!("{} may not use {name}", package.name));
            }
            if NETWORK.contains(&name) && package.name != "rawbyte-gate" {
                problems.push(format!(
                    "{} may not use the network library {name}",
                    package.name
                ));
            }
            if INTERFACE.contains(&name) {
                problems.push(format!(
                    "{} may not use the interface library {name}",
                    package.name
                ));
            }
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::{Package, find_problems};

    fn package(name: &str, dependencies: &[&str]) -> Package {
        Package {
            name: name.to_owned(),
            in_crates: true,
            dependencies: dependencies.iter().map(|&d| d.to_owned()).collect(),
        }
    }

    #[test]
    fn accepts_inward_dependencies() {
        let packages = [
            package("rawbyte-core", &["serde"]),
            package("rawbyte-gate", &["rawbyte-core", "socket2"]),
        ];
        assert!(find_problems(&packages).is_empty());
    }

    #[test]
    fn rejects_deliberate_violations() {
        for (name, dependency) in [
            ("rawbyte-core", "rawbyte-gate"),
            ("rawbyte-core", "reqwest"),
            ("rawbyte-commands", "tauri"),
            ("rawbyte-secrets", "ureq"),
        ] {
            assert_eq!(
                find_problems(&[package(name, &[dependency])]).len(),
                1,
                "{name} -> {dependency} was accepted"
            );
        }
        assert_eq!(find_problems(&[package("rawbyte-unknown", &[])]).len(), 1);
    }
}
