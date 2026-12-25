//! Checks the rules for workflow files that their own linters do not cover or could miss.
//!
//! The text is matched against the one accepted form instead of being parsed, so an unusual way
//! of writing YAML fails the check rather than passing unseen.

use std::fs;

use crate::{
    process::{Failure, report},
    repository::files,
};

const WORKFLOWS: &str = ".github/workflows/";
/// Triggers that run with secrets while reading data from an outside pull request.
const TRIGGERS: &[&str] = &["pull_request_target", "workflow_run"];

pub(crate) fn check() -> Result<(), Failure> {
    let mut problems = Vec::new();
    for name in files()? {
        let is_workflow = name.starts_with(WORKFLOWS);
        let last = name.rsplit('/').next().unwrap_or_default();
        if !is_workflow && !["action.yml", "action.yaml"].contains(&last) {
            continue;
        }
        let text = fs::read_to_string(&name)
            .map_err(|error| Failure::new(format!("cannot read {name}: {error}")))?;
        problems.extend(
            find_problems(&text, is_workflow)
                .into_iter()
                .map(|problem| format!("{name}{problem}")),
        );
    }
    report("workflow rules", &problems)
}

fn find_problems(text: &str, is_workflow: bool) -> Vec<String> {
    let mut problems = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let number = index.saturating_add(1);
        let code = line.trim_start();
        if code.starts_with('#') {
            continue;
        }
        if mentions_uses(code) && !is_pinned(code) {
            problems.push(format!(
                ":{number} must be written as `uses: owner/action@<40-character commit> # vX.Y.Z`"
            ));
        }
        if let Some(trigger) = TRIGGERS.iter().find(|trigger| code.contains(*trigger)) {
            problems.push(format!(":{number} uses {trigger}, which is not allowed"));
        }
        if code.contains("\\x") || code.contains("\\u") {
            problems.push(format!(":{number} uses an escape that could hide a key"));
        }
    }
    problems.extend(find_kept_credentials(text));
    if is_workflow {
        if !text.lines().any(|line| line == "permissions: {}") {
            problems.push(
                " must set `permissions: {}` at the top level; grant access per job".to_owned(),
            );
        }
        problems.extend(find_jobs_without_timeout(text));
    }
    problems
}

/// Whether a line holds the key `uses`, in any quoting.
fn mentions_uses(code: &str) -> bool {
    code.match_indices("uses").any(|(start, found)| {
        let before = code.get(..start).and_then(|text| text.chars().next_back());
        let after = code
            .get(start.saturating_add(found.len())..)
            .unwrap_or_default()
            .trim_start_matches(['"', '\''])
            .trim_start();
        let starts_word = !before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '-');
        starts_word && (after.is_empty() || after.starts_with(':'))
    })
}

fn is_pinned(code: &str) -> bool {
    let code = code.strip_prefix("- ").unwrap_or(code);
    let Some(value) = code.strip_prefix("uses: ") else {
        return false;
    };
    // `$/` is this repository at the running commit. `./` would be whatever a step left on disk.
    if value.starts_with("$/") {
        return !value.contains("..") && !value.contains('@');
    }
    let Some((reference, version)) = value.split_once(" # v") else {
        return false;
    };
    let Some((action, commit)) = reference.split_once('@') else {
        return false;
    };
    action.split('/').count() >= 2
        && action
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-".contains(c))
        && commit.len() == 40
        && commit
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && version.starts_with(|c: char| c.is_ascii_digit())
}

/// A checkout leaves the job's token on disk for every later step unless it is told not to.
fn find_kept_credentials(text: &str) -> Vec<String> {
    let lines: Vec<&str> = text.lines().map(str::trim_start).collect();
    lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.contains("actions/checkout@") && !line.starts_with('#'))
        .filter(|(index, _)| {
            !lines
                .iter()
                .skip(index.saturating_add(1))
                .take_while(|line| !line.starts_with("- "))
                .any(|line| *line == "persist-credentials: false")
        })
        .map(|(index, _)| {
            format!(
                ":{} must set `persist-credentials: false`",
                index.saturating_add(1)
            )
        })
        .collect()
}

/// Reads jobs in the usual two-space layout. Any other layout finds no jobs, which is a problem.
fn find_jobs_without_timeout(text: &str) -> Vec<String> {
    let mut jobs: Vec<(&str, bool)> = Vec::new();
    let mut in_jobs = false;
    for line in text.lines() {
        let is_key = |indent: &str| {
            line.strip_prefix(indent).is_some_and(|rest| {
                rest.starts_with(|c: char| c.is_ascii_alphanumeric() || "_\"'".contains(c))
            })
        };
        if is_key("") {
            in_jobs = line == "jobs:";
        } else if in_jobs && is_key("  ") {
            jobs.push((line.trim().trim_end_matches(':'), false));
        } else if line.starts_with("    timeout-minutes: ")
            && let Some((_, has_timeout)) = jobs.last_mut()
        {
            *has_timeout = true;
        }
    }
    if jobs.is_empty() {
        return vec![" has no jobs in the usual layout".to_owned()];
    }
    jobs.into_iter()
        .filter(|(_, has_timeout)| !has_timeout)
        .map(|(name, _)| format!(" job {name} has no `timeout-minutes`"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::find_problems;

    const HASH: &str = "3d3c42e5aac5ba805825da76410c181273ba90b1";

    fn workflow(step: &str) -> String {
        format!(
            "on: push\npermissions: {{}}\njobs:\n  one:\n    runs-on: x\n    \
             timeout-minutes: 5\n    steps:\n      {step}\n"
        )
    }

    #[test]
    fn accepts_pinned_and_local_actions() {
        for step in [
            format!(
                "- uses: actions/checkout@{HASH} # v7.0.1\n        with:\n          \
                 persist-credentials: false"
            ),
            format!("- uses: owner/repository/folder@{HASH} # v1"),
            "- uses: $/.github/actions/prepare".to_owned(),
            "- run: echo the tool uses little memory".to_owned(),
            "# uses: nothing".to_owned(),
        ] {
            assert_eq!(find_problems(&workflow(&step), true), Vec::<String>::new());
        }
    }

    #[test]
    fn rejects_everything_else() {
        for step in [
            "- uses: owner/action@v7".to_owned(),
            "- uses: owner/action@main # v7.0.1".to_owned(),
            format!("- uses: owner/action@{HASH}"),
            format!("- uses: owner/action@{} # v7", &HASH[..12]),
            "- uses: docker://alpine:3".to_owned(),
            "- \"uses\": owner/action@v7".to_owned(),
            "- { uses: owner/action@v7 }".to_owned(),
            "- uses : owner/action@v7".to_owned(),
            "- ? uses".to_owned(),
            "- \"\\x75ses\": owner/action@v7".to_owned(),
            "- uses: ./.github/actions/prepare".to_owned(),
            "- uses: $/../elsewhere".to_owned(),
        ] {
            assert_eq!(find_problems(&workflow(&step), true).len(), 1, "{step}");
        }
    }

    #[test]
    fn rejects_a_checkout_that_keeps_its_token() {
        let checkout = format!("- uses: actions/checkout@{HASH} # v7.0.1");
        for rest in [
            "",
            "\n        with:\n          persist-credentials: true",
            "\n      - uses: x/y@z\n        with:\n          persist-credentials: false",
        ] {
            let text = workflow(&format!("{checkout}{rest}"));
            let found = find_problems(&text, true);
            assert!(
                found.iter().any(|problem| problem.contains("credentials")),
                "accepted {rest}"
            );
        }
    }

    #[test]
    fn rejects_risky_triggers_and_missing_limits() {
        let base = workflow("- run: echo");
        for (from, to) in [
            ("on: push", "on: pull_request_target"),
            ("on: push", "on: [workflow_run]"),
            ("permissions: {}\n", ""),
            ("permissions: {}\n", "permissions:\n  contents: write\n"),
            ("    timeout-minutes: 5\n", ""),
            ("  one:\n", "   one:\n"),
        ] {
            let text = base.replace(from, to);
            assert_eq!(find_problems(&text, true).len(), 1, "{from}");
        }
    }
}
