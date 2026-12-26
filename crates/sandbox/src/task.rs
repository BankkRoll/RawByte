//! What to run.

use std::{
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
    sync::Arc,
};

use crate::{Limits, StartError, Way, path::is_plain_name};

/// The program to start.
#[derive(Clone, Debug)]
pub struct Program(pub(crate) Place);

#[derive(Clone, Debug)]
pub(crate) enum Place {
    Copied(PathBuf),
    Folder { folder: PathBuf, program: PathBuf },
    Installed(PathBuf),
}

impl Program {
    /// One file that needs only the libraries of the system. The sandbox runs a copy.
    pub fn copied(program: impl Into<PathBuf>) -> Self {
        Self(Place::Copied(program.into()))
    }

    /// A folder with a program and everything that it needs. The sandbox runs a copy.
    ///
    /// `program` is the path inside the folder.
    pub fn folder(folder: impl Into<PathBuf>, program: impl Into<PathBuf>) -> Self {
        Self(Place::Folder {
            folder: folder.into(),
            program: program.into(),
        })
    }

    /// A program that belongs to the system, in a folder that only an administrator can change.
    /// It runs where it is.
    pub fn installed(program: impl Into<PathBuf>) -> Self {
        Self(Place::Installed(program.into()))
    }
}

/// One argument or value of a variable. It can name an input or the working folder, whose real
/// paths only the sandbox knows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Word(Vec<Piece>);

#[derive(Clone, Debug, PartialEq, Eq)]
enum Piece {
    Text(OsString),
    Input(String),
    Work,
}

impl Word {
    /// Plain text.
    pub fn text(text: impl Into<OsString>) -> Self {
        Self(vec![Piece::Text(text.into())])
    }

    /// The path of an input inside the sandbox.
    pub fn input(name: impl Into<String>) -> Self {
        Self(vec![Piece::Input(name.into())])
    }

    /// The path of the working folder inside the sandbox.
    pub fn working_folder() -> Self {
        Self(vec![Piece::Work])
    }

    /// Appends another word, as in `--list=` and an input.
    #[must_use]
    pub fn then(mut self, next: impl Into<Self>) -> Self {
        self.0.extend(next.into().0);
        self
    }

    pub(crate) fn resolve(&self, places: &Places<'_>) -> Result<OsString, StartError> {
        let mut out = OsString::new();
        for piece in &self.0 {
            match piece {
                Piece::Text(text) => out.push(text),
                Piece::Work => out.push(places.work),
                Piece::Input(name) if places.inputs.iter().any(|input| input.name == *name) => {
                    out.push(places.input_folder.join(name));
                }
                Piece::Input(_) => {
                    return Err(StartError::Invalid(
                        "an argument names an input that was not given",
                    ));
                }
            }
        }
        if out.as_encoded_bytes().contains(&0) {
            return Err(StartError::Invalid("an argument contains a zero byte"));
        }
        Ok(out)
    }
}

impl<T: Into<OsString>> From<T> for Word {
    fn from(text: T) -> Self {
        Self::text(text)
    }
}

/// Where things are, as the program sees them.
pub(crate) struct Places<'a> {
    pub(crate) inputs: &'a [Input],
    pub(crate) input_folder: &'a Path,
    pub(crate) work: &'a Path,
}

#[derive(Clone, Debug)]
pub(crate) struct Input {
    pub(crate) name: String,
    pub(crate) folder: PathBuf,
    pub(crate) path: PathBuf,
}

/// Everything about one run.
///
/// Without further calls the program gets no arguments, no inputs, no network, an empty standard
/// input and the default [`Limits`].
#[derive(Clone, Debug)]
#[must_use = "a task does nothing until it is started"]
pub struct Task {
    pub(crate) program: Program,
    pub(crate) arguments: Vec<Word>,
    pub(crate) variables: Vec<(String, Word)>,
    pub(crate) inputs: Vec<Input>,
    pub(crate) stdin: Vec<u8>,
    pub(crate) limits: Limits,
    pub(crate) way: Option<Arc<Way>>,
}

impl Task {
    /// Starts a description with this program.
    pub fn new(program: Program) -> Self {
        Self {
            program,
            arguments: Vec::new(),
            variables: Vec::new(),
            inputs: Vec::new(),
            stdin: Vec::new(),
            limits: Limits::default(),
            way: None,
        }
    }

    /// Adds one argument. It is never split or read by a shell.
    pub fn argument(mut self, argument: impl Into<Word>) -> Self {
        self.arguments.push(argument.into());
        self
    }

    /// Adds a variable to the fixed environment. It cannot replace one that the sandbox sets.
    pub fn variable(mut self, name: impl Into<String>, value: impl Into<Word>) -> Self {
        self.variables.push((name.into(), value.into()));
        self
    }

    /// Gives the program a read-only copy of one file.
    ///
    /// `folder` is a place that the caller trusts, such as the project. `path` lies inside it and
    /// may come from anywhere: a path that leaves the folder, a link, a file with a second name
    /// and a device are refused.
    pub fn input(
        mut self,
        name: impl Into<String>,
        folder: impl Into<PathBuf>,
        path: impl Into<PathBuf>,
    ) -> Self {
        self.inputs.push(Input {
            name: name.into(),
            folder: folder.into(),
            path: path.into(),
        });
        self
    }

    /// Bytes for standard input, which then ends.
    pub fn stdin(mut self, bytes: impl Into<Vec<u8>>) -> Self {
        self.stdin = bytes.into();
        self
    }

    /// Replaces the limits.
    pub const fn limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// Lets the program reach this one exit through a proxy address in its environment.
    pub fn way(mut self, way: Way) -> Self {
        self.way = Some(Arc::new(way));
        self
    }

    /// Checks everything that needs no access to files.
    pub(crate) fn check(&self) -> Result<(), StartError> {
        if let Some(name) = self.limits.problem() {
            return Err(StartError::Limits(name));
        }
        for (index, input) in self.inputs.iter().enumerate() {
            if !is_plain_name(OsStr::new(&input.name)) {
                return Err(StartError::Invalid(
                    "the name of an input is not a plain file name",
                ));
            }
            let is_same = |other: &Input| other.name.to_lowercase() == input.name.to_lowercase();
            if self
                .inputs
                .iter()
                .skip(index.saturating_add(1))
                .any(is_same)
            {
                return Err(StartError::Invalid("two inputs have the same name"));
            }
        }
        for (index, (name, _)) in self.variables.iter().enumerate() {
            let is_name = name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
            if name.is_empty()
                || !is_name
                || name.as_bytes().first().is_some_and(u8::is_ascii_digit)
            {
                return Err(StartError::Invalid("a variable has an unusual name"));
            }
            if is_reserved(name) {
                return Err(StartError::Invalid(
                    "a variable would replace one that the sandbox sets",
                ));
            }
            let mut rest = self.variables.iter().skip(index.saturating_add(1));
            if rest.any(|(other, _)| other.eq_ignore_ascii_case(name)) {
                return Err(StartError::Invalid("two variables have the same name"));
            }
        }
        Ok(())
    }
}

/// Variables that the sandbox sets, and those that make a loader run other code.
fn is_reserved(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    name.starts_with("LD_")
        || name.starts_with("DYLD_")
        || name.ends_with("_PROXY")
        || crate::system::VARIABLES.contains(&name.as_str())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{Input, Places, Program, Task, Word};
    use crate::StartError;

    fn task() -> Task {
        Task::new(Program::copied("tool"))
    }

    #[test]
    fn words_name_inputs_and_the_working_folder() {
        let inputs = [Input {
            name: "list".into(),
            folder: "x".into(),
            path: "y".into(),
        }];
        let places = Places {
            inputs: &inputs,
            input_folder: Path::new("in"),
            work: Path::new("work"),
        };
        let word = Word::text("--list=").then(Word::input("list"));
        let expected = format!("--list={}", Path::new("in").join("list").display());
        assert_eq!(word.resolve(&places).unwrap(), *expected);
        assert_eq!(Word::working_folder().resolve(&places).unwrap(), "work");
        assert!(Word::input("other").resolve(&places).is_err());
        assert!(Word::text("a\0b").resolve(&places).is_err());
    }

    #[test]
    fn unusual_names_are_refused() {
        for name in [
            "", "..", "a/b", "a\\b", "a:b", "NUL", "con.txt", "a.", "a ", "a\0",
        ] {
            let checked = task().input(name, "f", "p").check();
            assert!(matches!(checked, Err(StartError::Invalid(_))), "{name:?}");
        }
        assert!(
            task()
                .input("a", "f", "p")
                .input("A", "f", "p")
                .check()
                .is_err()
        );
        assert!(
            task()
                .input("a", "f", "p")
                .input("b", "f", "p")
                .check()
                .is_ok()
        );
    }

    #[test]
    fn the_sandbox_keeps_its_own_variables() {
        for name in [
            "PATH",
            "path",
            "HTTP_PROXY",
            "https_proxy",
            "NO_PROXY",
            "LD_PRELOAD",
            "DYLD_INSERT_LIBRARIES",
            "",
            "A=B",
            "A B",
            "1A",
            "A\0",
        ] {
            assert!(task().variable(name, "x").check().is_err(), "{name:?}");
        }
        assert!(
            task()
                .variable("A", "x")
                .variable("a", "x")
                .check()
                .is_err()
        );
        assert!(task().variable("SSL_CERT_FILE", "x").check().is_ok());
    }
}
