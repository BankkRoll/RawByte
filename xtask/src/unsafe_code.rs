//! Reports how much unsafe code each dependency contains.
//!
//! This is information for a reviewer, not a limit: low-level crates need unsafe code. The
//! workspace itself forbids it through lints.

use std::{fs, io, path::Path};

use proc_macro2::{TokenStream, TokenTree};
use serde_json::Value;

use crate::{
    network::is_rust,
    process::{Failure, capture},
};

#[derive(Default)]
struct Count {
    keywords: usize,
    files: usize,
    unreadable: usize,
}

pub(crate) fn print_report() -> Result<(), Failure> {
    let text = capture("cargo", &["metadata", "--format-version", "1", "--locked"])?;
    let metadata: Value = serde_json::from_str(&text)
        .map_err(|error| Failure::new(format!("cannot read cargo metadata: {error}")))?;
    let mut rows = Vec::new();
    let mut without = 0_usize;
    let packages = metadata.get("packages").and_then(Value::as_array);
    for package in packages.into_iter().flatten() {
        let field = |key: &str| package.get(key).and_then(Value::as_str);
        // Only workspace crates have no source.
        if field("source").is_none() {
            continue;
        }
        let (Some(name), Some(version), Some(folder)) = (
            field("name"),
            field("version"),
            field("manifest_path").and_then(|path| Path::new(path).parent()),
        ) else {
            return Err(Failure::new("cargo metadata has an incomplete package"));
        };
        let mut count = Count::default();
        count_folder(folder, &mut count)
            .map_err(|error| Failure::new(format!("cannot read {}: {error}", folder.display())))?;
        if count.keywords == 0 && count.unreadable == 0 {
            without = without.saturating_add(1);
        } else {
            rows.push((count, format!("{name} {version}")));
        }
    }
    rows.sort_by(|(a, a_name), (b, b_name)| {
        b.keywords.cmp(&a.keywords).then_with(|| a_name.cmp(b_name))
    });
    println!("| Dependency | `unsafe` keywords | Files | Unreadable files |");
    println!("| --- | ---: | ---: | ---: |");
    for (count, name) in &rows {
        println!(
            "| {name} | {} | {} | {} |",
            count.keywords, count.files, count.unreadable
        );
    }
    println!();
    println!(
        "{} dependencies contain unsafe code or files that cannot be read, and {without} do not.",
        rows.len()
    );
    Ok(())
}

/// Counts the code that a build can include. The tests, examples and benchmarks of a dependency
/// are never compiled here.
fn count_folder(folder: &Path, count: &mut Count) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if entry.file_type()?.is_dir() {
            if !["tests", "examples", "benches", "target"].contains(&name.as_ref()) {
                count_folder(&entry.path(), count)?;
            }
        } else if is_rust(&name) {
            count.files = count.files.saturating_add(1);
            let bytes = fs::read(entry.path())?;
            match String::from_utf8_lossy(&bytes).parse::<TokenStream>() {
                Ok(tokens) => {
                    count.keywords = count.keywords.saturating_add(count_unsafe(tokens));
                }
                Err(_) => count.unreadable = count.unreadable.saturating_add(1),
            }
        }
    }
    Ok(())
}

fn count_unsafe(tokens: TokenStream) -> usize {
    tokens
        .into_iter()
        .map(|token| match token {
            TokenTree::Ident(ident) => usize::from(ident == "unsafe"),
            TokenTree::Group(group) => count_unsafe(group.stream()),
            TokenTree::Punct(_) | TokenTree::Literal(_) => 0,
        })
        .fold(0, usize::saturating_add)
}

#[cfg(test)]
mod tests {
    use super::count_unsafe;

    #[test]
    fn counts_keywords_but_not_text() {
        let code = "#![forbid(unsafe_code)]\n// unsafe\nunsafe fn a() { unsafe { b() } }\n\
                    const C: &str = \"unsafe\";";
        assert_eq!(count_unsafe(code.parse().expect("valid tokens")), 2);
    }
}
