//! Checks on the published files themselves.

use std::{collections::BTreeSet, fs, path::Path};

use crate::process::{Failure, capture, report};

/// The folder that Git ignores. Nothing published may refer to it, because the link would be dead.
const LOCAL_FOLDER: &str = "docs";
const MAY_NAME_LOCAL_FOLDER: &str = ".gitignore";
const REPOSITORY: &str = "github.com/bankkroll/rawbyte";
/// The public website, whose own pages live under a folder and address with the same name.
const SITE: &str = "apps/site/";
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
    let is_site = name.starts_with(SITE);
    let is_reference = |word: &str| names_local_folder(word) && !(is_site && is_public_page(word));
    let mut problems = Vec::new();
    if is_reference(name) {
        problems.push(format!("{name} is inside the local folder"));
    }
    for (index, line) in text.lines().enumerate() {
        if line.split(ends_path).any(is_reference) {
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

/// Whether the website means one of its own pages, by address, by built file or by source file.
/// The local folder holds Markdown files, so any other Markdown path is still refused.
fn is_public_page(word: &str) -> bool {
    let sources = format!("src/content/{LOCAL_FOLDER}/");
    !word.split('/').any(|part| part == "..")
        && (word.contains(&sources) || word.contains('*') || !word.contains(".md"))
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
    fn the_website_may_name_its_own_pages_only() {
        let page = format!("apps/site/src/content/{LOCAL_FOLDER}/start/status.md");
        let found = |name: &str, text: &str| {
            find_references(name, &text.replace("DIR", LOCAL_FOLDER)).len()
        };
        for text in [
            "[scope](/DIR/concepts/scope/)",
            "src/content/DIR/start/a.md",
            "DIR/index.html",
            "./DIR/**/*.md",
        ] {
            assert_eq!(found(&page, text), 0, "rejected {text}");
            assert_eq!(found("README.md", text), 1, "accepted {text}");
        }
        for text in [
            "DIR/todo.md",
            "DIR/team/a.md#b",
            "../DIR/x.md",
            "../DIR/",
            "../../DIR/x.md",
            "/DIR/../DIR/x.md",
        ] {
            assert_eq!(found(&page, text), 1, "accepted {text}");
        }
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
