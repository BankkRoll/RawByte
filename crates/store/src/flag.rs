//! A yes or no that survives a restart, for state that belongs to the installation and not to a
//! project.

use std::{
    io,
    path::{Path, PathBuf},
};

use crate::disk::{Disk, SystemDisk, read_small, replace};
use crate::error::StoreError;

/// One durable boolean in its own file.
#[derive(Clone, Debug)]
pub struct SavedFlag {
    path: PathBuf,
}

impl SavedFlag {
    /// Uses this file. Its folder must exist.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// Reads the value. `None` means that it was never saved. A damaged file is an error, so that
    /// a caller can choose the safe side.
    pub fn load(&self) -> io::Result<Option<bool>> {
        match read_small(&SystemDisk, &self.path, "the saved flag", 16) {
            Ok(text) => match text.as_slice() {
                b"true\n" => Ok(Some(true)),
                b"false\n" => Ok(Some(false)),
                _ => Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "the saved flag is damaged",
                )),
            },
            Err(StoreError::Io { source, .. }) if source.kind() == io::ErrorKind::NotFound => {
                Ok(None)
            }
            Err(error) => Err(to_io(error)),
        }
    }

    /// Saves the value. It is on the device when this returns.
    pub fn save(&self, value: bool) -> io::Result<()> {
        let temporary = self.temporary();
        match SystemDisk.remove_file(&temporary) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        let text: &[u8] = if value { b"true\n" } else { b"false\n" };
        replace(&SystemDisk, &temporary, &self.path, text).map_err(to_io)
    }

    fn temporary(&self) -> PathBuf {
        let mut name = self.path.file_name().unwrap_or_default().to_owned();
        name.push(".new");
        self.path
            .parent()
            .unwrap_or_else(|| Path::new(""))
            .join(name)
    }
}

fn to_io(error: StoreError) -> io::Error {
    match error {
        StoreError::Io { source, .. } => source,
        other => io::Error::new(io::ErrorKind::InvalidData, other),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::SavedFlag;

    #[test]
    fn remembers_the_last_value() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("stopped");
        let flag = SavedFlag::new(&path);
        assert_eq!(flag.load().unwrap(), None);
        for value in [true, false, true] {
            flag.save(value).unwrap();
            assert_eq!(SavedFlag::new(&path).load().unwrap(), Some(value));
        }
        fs::write(folder.path().join("stopped.new"), b"left by a crash").unwrap();
        flag.save(false).unwrap();
        assert_eq!(flag.load().unwrap(), Some(false));
    }

    #[test]
    fn damage_is_an_error() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("stopped");
        for content in [
            &b""[..],
            b"true",
            b"TRUE\n",
            b"truefalse and much more text\n",
        ] {
            fs::write(&path, content).unwrap();
            assert!(SavedFlag::new(&path).load().is_err());
        }
    }
}
