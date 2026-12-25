//! Checks required tools before installing packages.

use crate::process::{Failure, capture, run};

struct Tool {
    program: &'static str,
    args: &'static [&'static str],
    minimum: (u32, u32),
    install: &'static str,
}

const TOOLS: &[Tool] = &[
    Tool {
        program: "cargo",
        args: &["--version"],
        minimum: (1, 100),
        install: "https://rustup.rs",
    },
    Tool {
        program: "node",
        args: &["--version"],
        minimum: (22, 19),
        install: "https://nodejs.org",
    },
    Tool {
        program: "pnpm",
        args: &["--version"],
        minimum: (10, 34),
        install: "https://pnpm.io/installation",
    },
];

/// Tools that only the security scans need: program, version command, task and home page.
const SCANNERS: &[(&str, &[&str], &str, &str)] = &[
    (
        "cargo-deny",
        &["--version"],
        "audit",
        "https://github.com/EmbarkStudios/cargo-deny",
    ),
    (
        "gitleaks",
        &["version"],
        "secrets",
        "https://github.com/gitleaks/gitleaks",
    ),
    (
        "actionlint",
        &["-version"],
        "workflows",
        "https://github.com/rhysd/actionlint",
    ),
    (
        "zizmor",
        &["--version"],
        "workflows",
        "https://github.com/zizmorcore/zizmor",
    ),
    (
        "syft",
        &["version"],
        "sbom",
        "https://github.com/anchore/syft",
    ),
];

pub(crate) fn setup() -> Result<(), Failure> {
    let mut missing = Vec::new();
    for tool in TOOLS {
        match capture(tool.program, tool.args) {
            Ok(text) => match parse_version(&text) {
                Some(version) if version >= tool.minimum => {
                    println!("ok       {} {}.{}", tool.program, version.0, version.1);
                }
                _ => missing.push(format!(
                    "{} must be {}.{} or later, found {}. Get it from {}",
                    tool.program,
                    tool.minimum.0,
                    tool.minimum.1,
                    text.trim(),
                    tool.install
                )),
            },
            Err(_) => missing.push(format!(
                "{} is not installed. Get it from {}",
                tool.program, tool.install
            )),
        }
    }
    if cfg!(target_os = "linux") {
        // Tailwind CSS 4 needs the Safari 16.4 feature set, which older WebKitGTK builds lack.
        match capture("pkg-config", &["--modversion", "webkit2gtk-4.1"]) {
            Ok(text) if parse_version(&text) >= Some((2, 50)) => {
                println!("ok       webkit2gtk-4.1 {}", text.trim());
            }
            _ => missing.push(
                "WebKitGTK 4.1 version 2.50 or later is missing. \
                 See https://v2.tauri.app/start/prerequisites/"
                    .to_owned(),
            ),
        }
    }
    for (program, args, task, address) in SCANNERS {
        if capture(program, args).is_err() {
            println!("optional {program} is missing; `cargo xtask {task}` needs it: {address}");
        }
    }
    if !missing.is_empty() {
        return Err(Failure::new(format!(
            "setup cannot continue:\n  - {}",
            missing.join("\n  - ")
        )));
    }
    run("cargo", &["fetch", "--locked"])?;
    run("pnpm", &["install", "--frozen-lockfile"])
}

/// Finds the first `major.minor` pair in tool output such as `v22.19.0` or `cargo 1.100.1 (...)`.
fn parse_version(text: &str) -> Option<(u32, u32)> {
    text.split_whitespace().find_map(|word| {
        let mut parts = word.trim_start_matches('v').split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next()?.parse().ok()?;
        Some((major, minor))
    })
}

#[cfg(test)]
mod tests {
    use super::parse_version;

    #[test]
    fn reads_versions_from_tool_output() {
        assert_eq!(parse_version("v22.23.4\n"), Some((22, 23)));
        assert_eq!(parse_version("cargo 1.100.1 (3acc79c0c)"), Some((1, 100)));
        assert_eq!(parse_version("10.34.10"), Some((10, 34)));
        assert_eq!(parse_version("not a version"), None);
    }
}
