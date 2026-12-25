//! Checks on the published files themselves.

use std::{collections::BTreeSet, fs, path::Path};

use crate::process::{Failure, capture, report};

/// The folder that Git ignores. Nothing published may refer to it, because the link would be dead.
const LOCAL_FOLDER: &str = "docs";
const MAY_NAME_LOCAL_FOLDER: &str = ".gitignore";
const REPOSITORY: &str = "github.com/bankkroll/rawbyte";
const HOOKS: &str = ".githooks/";

/// Every published file: tracked, or new and not ignored. Paths use `/` and start at the root.
pub(crate) fn files() -> Result<Vec<String>, Failure> {
    let list = capture(
        "git",
        &[
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ],
    )?;
    let names: BTreeSet<&str> = list.split('\0').filter(|name| !name.is_empty()).collect();
    Ok(names
        .into_iter()
        .filter(|name| Path::new(name).is_file())
        .map(str::to_owned)
        .collect())
}

pub(crate) fn check() -> Result<(), Failure> {
    let mut problems = Vec::new();
    for name in files()? {
        let bytes = fs::read(&name)
            .map_err(|error| Failure::new(format!("cannot read {name}: {error}")))?;
        problems.extend(find_references(&name, &String::from_utf8_lossy(&bytes)));
    }
    let hooks = capture("git", &["ls-files", "--stage", "--", HOOKS])?;
    problems.extend(find_plain_hooks(&hooks));
    report("published files", &problems)
}

fn find_references(name: &str, text: &str) -> Vec<String> {
    if name == MAY_NAME_LOCAL_FOLDER {
        return Vec::new();
    }
    let mut problems = Vec::new();
    if names_local_folder(name) {
        problems.push(format!("{name} is inside the local folder"));
    }
    for (index, line) in text.lines().enumerate() {
        if line.split(ends_path).any(names_local_folder) {
            problems.push(format!(
                "{name}:{} refers to the local {LOCAL_FOLDER} folder, which is not published",
                index.saturating_add(1)
            ));
        }
    }
    problems
}

fn ends_path(character: char) -> bool {
    character.is_whitespace() || "\"'`()[]{}<>,;=|*".contains(character)
}

fn names_local_folder(word: &str) -> bool {
    let word = word.to_ascii_lowercase().replace('\\', "/");
    // Another site may have a folder with this name. This repository's own pages may not.
    if word.contains("://") && !word.contains(REPOSITORY) {
        return false;
    }
    let mut parts = word.split('/').peekable();
    while let Some(part) = parts.next() {
        if part.trim_start_matches(':') == LOCAL_FOLDER && parts.peek().is_some() {
            return true;
        }
    }
    false
}

/// Git skips a hook without the executable bit on Linux and macOS, so the check would do nothing.
fn find_plain_hooks(stage: &str) -> Vec<String> {
    stage
        .lines()
        .filter(|line| !line.starts_with("100755 "))
        .filter_map(|line| line.split_once('\t'))
        .map(|(_, name)| format!("{name} is not executable; run `git add --chmod=+x {name}`"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{LOCAL_FOLDER, find_plain_hooks, find_references};

    fn problems(template: &str) -> usize {
        find_references("README.md", &template.replace("DIR", LOCAL_FOLDER)).len()
    }

    #[test]
    fn rejects_references_to_the_local_folder() {
        for text in [
            "See DIR/todo.md",
            "[rules](DIR/rules.md)",
            "[rules](./DIR/rules.md#names)",
            "`..\\DIR\\rules.md`",
            "/DIR/",
            "path=\"DIR/x\"",
            "https://github.com/BankkRoll/RawByte/blob/main/DIR/x.md",
            "//! See DIR/x",
        ] {
            assert_eq!(problems(text), 1, "accepted {text}");
        }
        assert_eq!(
            find_references(&format!("{LOCAL_FOLDER}/x.md"), "").len(),
            1
        );
    }

    #[test]
    fn accepts_other_uses_of_the_word() {
        for text in [
            "DIR: explain setup",
            "https://DIR.github.com/en/actions",
            "https://example.com/DIR/start",
            "my-DIR/x and DIRs/x",
        ] {
            assert_eq!(problems(text), 0, "rejected {text}");
        }
        assert!(find_references(".gitignore", &format!("/{LOCAL_FOLDER}/")).is_empty());
    }

    #[test]
    fn hooks_must_be_executable() {
        assert!(find_plain_hooks("100755 abc 0\t.githooks/commit-msg\n").is_empty());
        assert_eq!(
            find_plain_hooks("100644 abc 0\t.githooks/commit-msg\n").len(),
            1
        );
    }
}
