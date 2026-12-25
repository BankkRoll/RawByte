//! Commit message rules from CONTRIBUTING.md.

use crate::process::{Failure, capture};

const TYPES: &[&str] = &[
    "feat", "fix", "docs", "refactor", "test", "perf", "build", "ci", "chore",
];
const MAX_SUBJECT: usize = 72;

pub(crate) fn check_range(range: &str) -> Result<(), Failure> {
    if range.starts_with('-') {
        return Err(Failure::new("the range must not start with a dash"));
    }
    let log = capture(
        "git",
        &[
            "log",
            "--no-merges",
            "--format=%h%x1f%an <%ae>%x1f%B%x1e",
            range,
            "--",
        ],
    )?;
    let mut problems = Vec::new();
    for entry in log.split('\u{1e}').map(str::trim).filter(|e| !e.is_empty()) {
        let mut fields = entry.splitn(3, '\u{1f}');
        let (Some(hash), Some(author), Some(message)) =
            (fields.next(), fields.next(), fields.next())
        else {
            return Err(Failure::new("git returned an unexpected log format"));
        };
        problems.extend(
            check_message(message, author)
                .into_iter()
                .map(|problem| format!("{hash}: {problem}")),
        );
    }
    if problems.is_empty() {
        println!("ok       commit messages");
        Ok(())
    } else {
        Err(Failure::new(format!(
            "commit messages need changes:\n  - {}",
            problems.join("\n  - ")
        )))
    }
}

fn check_message(message: &str, author: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let mut lines = message.lines();
    let subject = lines.next().unwrap_or_default();
    if let Err(problem) = check_subject(subject) {
        problems.push(problem);
    }
    if lines.next().is_some_and(|line| !line.is_empty()) {
        problems.push("leave a blank line after the subject".to_owned());
    }
    if !message
        .lines()
        .any(|line| line.strip_prefix("Signed-off-by: ") == Some(author))
    {
        problems.push(format!("missing sign-off by {author}; use `git commit -s`"));
    }
    problems
}

fn check_subject(subject: &str) -> Result<(), String> {
    let shape = "write the subject as `type(area): summary`";
    let (prefix, summary) = subject.split_once(": ").ok_or(shape)?;
    let prefix = prefix.strip_suffix('!').unwrap_or(prefix);
    let kind = match prefix.split_once('(') {
        Some((kind, area)) => {
            let area = area.strip_suffix(')').ok_or(shape)?;
            if area.is_empty() || !area.chars().all(|c| c.is_ascii_lowercase() || c == '-') {
                return Err("use a lowercase area, such as `gate`".to_owned());
            }
            kind
        }
        None => prefix,
    };
    if !TYPES.contains(&kind) {
        return Err(format!("`{kind}` is not one of {}", TYPES.join(", ")));
    }
    if summary.trim().is_empty() {
        return Err(shape.to_owned());
    }
    if summary.ends_with('.') {
        return Err("remove the final period from the subject".to_owned());
    }
    if subject.chars().count() > MAX_SUBJECT {
        return Err(format!("keep the subject within {MAX_SUBJECT} characters"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{check_message, check_subject};

    const AUTHOR: &str = "Ada <ada@example.com>";

    #[test]
    fn accepts_the_documented_format() {
        let message =
            "feat(gate): pin checked addresses\n\nWhy.\n\nSigned-off-by: Ada <ada@example.com>";
        assert!(check_message(message, AUTHOR).is_empty());
        assert!(check_subject("docs: explain setup").is_ok());
        assert!(check_subject("feat(gate)!: change the scope format").is_ok());
    }

    #[test]
    fn rejects_bad_subjects() {
        for subject in [
            "",
            "update stuff",
            "feature(gate): x",
            "feat(Gate): x",
            "feat(): x",
            "feat(gate: x",
            "feat(gate): ends with a period.",
            "feat(gate): ",
        ] {
            assert!(check_subject(subject).is_err(), "accepted {subject:?}");
        }
        assert!(check_subject(&format!("feat: {}", "x".repeat(80))).is_err());
    }

    #[test]
    fn requires_sign_off_by_the_author() {
        let other = "fix: x\n\nSigned-off-by: Bob <bob@example.com>";
        assert_eq!(check_message(other, AUTHOR).len(), 1);
        assert_eq!(check_message("fix: x\nno blank line", AUTHOR).len(), 2);
    }
}
