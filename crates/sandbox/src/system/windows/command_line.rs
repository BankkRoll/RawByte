//! One command line from a list of arguments.
//!
//! Windows passes a single text, and each program splits it again. This writes the form that
//! `CommandLineToArgvW` and the C runtime read back as the same list. Only program files are
//! started, so no shell reads the text.

use std::{ffi::OsStr, io, os::windows::ffi::OsStrExt, path::Path};

const QUOTE: u16 = b'"' as u16;
const BACKSLASH: u16 = b'\\' as u16;
/// The system's limit, with the zero at the end.
const LONGEST: usize = 32_767;

pub(super) fn build<S: AsRef<OsStr>>(program: &Path, arguments: &[S]) -> io::Result<Vec<u16>> {
    let mut line = Vec::new();
    // The first part follows a simpler rule. A path cannot contain a quotation mark.
    line.push(QUOTE);
    line.extend(program.as_os_str().encode_wide());
    line.push(QUOTE);
    for argument in arguments {
        line.push(b' '.into());
        quote(argument.as_ref(), &mut line);
    }
    if line.contains(&0) || line.len() >= LONGEST {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    line.push(0);
    Ok(line)
}

/// Backslashes count double only in front of a quotation mark.
fn quote(argument: &OsStr, line: &mut Vec<u16>) {
    line.push(QUOTE);
    let mut backslashes = 0_usize;
    for unit in argument.encode_wide() {
        match unit {
            BACKSLASH => backslashes = backslashes.saturating_add(1),
            QUOTE => {
                line.extend(std::iter::repeat_n(BACKSLASH, backslashes));
                line.push(BACKSLASH);
                backslashes = 0;
            }
            _ => backslashes = 0,
        }
        line.push(unit);
    }
    line.extend(std::iter::repeat_n(BACKSLASH, backslashes));
    line.push(QUOTE);
}

#[cfg(test)]
mod tests {
    use std::{ffi::OsString, path::Path};

    use proptest::prelude::*;

    use super::build;

    fn text(arguments: &[&str]) -> String {
        let line = build(Path::new(r"C:\a b\t.exe"), arguments).unwrap();
        String::from_utf16(line.strip_suffix(&[0]).unwrap()).unwrap()
    }

    /// The published rules of the C runtime, written a second time.
    fn split(line: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut current: Option<String> = None;
        let mut quoted = false;
        let mut backslashes = 0_usize;
        let mut chars = line.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\\' {
                backslashes = backslashes.saturating_add(1);
                current.get_or_insert_default();
                continue;
            }
            let word = if c == '"' || quoted || !c.is_ascii_whitespace() || backslashes > 0 {
                Some(current.get_or_insert_default())
            } else {
                None
            };
            if c == '"' {
                let word = word.unwrap();
                word.extend(std::iter::repeat_n('\\', backslashes / 2));
                if backslashes % 2 == 1 {
                    word.push('"');
                } else if quoted && chars.peek() == Some(&'"') {
                    chars.next();
                    word.push('"');
                } else {
                    quoted = !quoted;
                }
                backslashes = 0;
                continue;
            }
            if let Some(word) = word {
                word.extend(std::iter::repeat_n('\\', backslashes));
            }
            backslashes = 0;
            if !quoted && (c == ' ' || c == '\t') {
                out.extend(current.take());
            } else {
                current.get_or_insert_default().push(c);
            }
        }
        if let Some(word) = &mut current {
            word.extend(std::iter::repeat_n('\\', backslashes));
        }
        out.extend(current);
        out
    }

    #[test]
    fn known_forms() {
        assert_eq!(text(&[]), r#""C:\a b\t.exe""#);
        assert_eq!(
            text(&["", r"a\", r#"b"c"#]),
            r#""C:\a b\t.exe" "" "a\\" "b\"c""#
        );
        assert!(build(Path::new("t"), &["a\0b"]).is_err());
        assert!(build(Path::new("t"), &["a".repeat(40_000)]).is_err());
    }

    proptest! {
        #[test]
        fn arguments_survive(arguments in prop::collection::vec(r#"[a-z \\"&|%^\t]{0,12}"#, 0..6)) {
            let owned: Vec<OsString> = arguments.iter().map(OsString::from).collect();
            let line = build(Path::new(r"C:\t.exe"), &owned).unwrap();
            let line = String::from_utf16(line.strip_suffix(&[0]).unwrap()).unwrap();
            prop_assert_eq!(&split(&line)[1..], &arguments[..]);
        }
    }
}
