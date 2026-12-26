//! Why a storage action failed.

use std::{io, path::PathBuf};

use rawbyte_core::{CommandError, ErrorCode, Timestamp};
use thiserror::Error;

use crate::bodies::BodyHash;

/// Shorthand for results in this crate.
pub type Result<T, E = StoreError> = std::result::Result<T, E>;

/// A failed storage action.
///
/// Messages name files and limits. They never contain captured bytes.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum StoreError {
    /// The operating system refused a file action.
    #[error("cannot {action} `{}`: {source}", path.display())]
    Io {
        /// What was attempted, as a verb.
        action: &'static str,
        /// The file or folder.
        path: PathBuf,
        /// The system's reason.
        source: io::Error,
    },
    /// SQLite refused an action.
    #[error("the project database failed: {0}")]
    Database(#[from] rusqlite::Error),
    /// The folder does not hold a project.
    #[error("this folder is not a Rawbyte project: {0}")]
    NotAProject(&'static str),
    /// The project was written by a newer version. Nothing was changed.
    #[error("this project uses format {found}, but this version supports up to {supported}")]
    NewerFormat {
        /// Format of the project.
        found: u32,
        /// Newest format this version can open.
        supported: u32,
    },
    /// The project's own files contradict each other.
    #[error("the project is damaged: {0}")]
    Damaged(String),
    /// Another engine has the project open.
    #[error("the project is open in another engine")]
    InUse,
    /// A reader, body writer or snapshot of this engine still uses the project.
    #[error("the project is still being used by this engine")]
    Busy,
    /// The project is archived and must be unarchived before it can be opened.
    #[error("the project is archived")]
    Archived,
    /// The project's files cannot be written.
    #[error("`{}` is read-only", .0.display())]
    ReadOnly(PathBuf),
    /// A link or special file is where a plain file or folder belongs.
    #[error("`{}` is a link or special file, which a project may not contain", .0.display())]
    UnsafeLink(PathBuf),
    /// A name cannot be used.
    #[error("the name cannot be used: {0}")]
    InvalidName(&'static str),
    /// A value is longer than the format allows.
    #[error("{what} is larger than the limit of {limit} bytes")]
    TooLarge {
        /// What was too large.
        what: &'static str,
        /// The limit.
        limit: u64,
    },
    /// The body file is not there.
    #[error("the body {0} is missing")]
    BodyMissing(BodyHash),
    /// The body file does not hold the content its name promises.
    #[error("the body {0} is corrupted")]
    BodyCorrupted(BodyHash),
    /// No object has this identifier.
    #[error("{0} does not exist")]
    NotFound(String),
    /// The object existed and was removed.
    #[error("{id} was removed: {reason}")]
    Removed {
        /// Identifier of the removed object.
        id: String,
        /// When it was removed.
        when: Timestamp,
        /// Why it was removed.
        reason: String,
    },
    /// Someone else stored a later state first.
    #[error("someone else changed {0} first")]
    OutOfDate(&'static str),
    /// The value was already stored, and stored messages never change.
    #[error("{0} is already stored and cannot be replaced")]
    AlreadyStored(&'static str),
    /// Only a person may do this.
    #[error("only a person may delete a project for good")]
    PersonOnly,
    /// The search was stopped by its owner.
    #[error("the search was cancelled")]
    Interrupted,
    /// The page marker does not belong to this search.
    #[error("the page marker does not belong to this search")]
    InvalidCursor,
    /// The search asks for something stored projects cannot answer.
    #[error("{0}")]
    UnsupportedQuery(String),
    /// A migration failed. The project is as it was before. If even putting it back failed, the
    /// next open does so before anything else.
    #[error("the project could not be updated from format {from}: {cause}")]
    MigrationFailed {
        /// Format before the attempt.
        from: u32,
        /// What went wrong.
        cause: Box<StoreError>,
    },
}

impl StoreError {
    pub(crate) fn io(
        action: &'static str,
        path: impl Into<PathBuf>,
    ) -> impl FnOnce(io::Error) -> Self {
        let path = path.into();
        move |source| Self::Io {
            action,
            path,
            source,
        }
    }

    /// Whether the disk has no space left. Capture should pause and tell the user.
    pub fn is_storage_full(&self) -> bool {
        match self {
            Self::Io { source, .. } => matches!(
                source.kind(),
                io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded
            ),
            Self::Database(error) => {
                error.sqlite_error_code() == Some(rusqlite::ErrorCode::DiskFull)
            }
            Self::MigrationFailed { cause, .. } => cause.is_storage_full(),
            _ => false,
        }
    }
}

impl From<&StoreError> for CommandError {
    fn from(error: &StoreError) -> Self {
        let code = match error {
            StoreError::NotFound(_) | StoreError::Removed { .. } => ErrorCode::NotFound,
            StoreError::InUse
            | StoreError::Busy
            | StoreError::Archived
            | StoreError::OutOfDate(_)
            | StoreError::AlreadyStored(_) => ErrorCode::Conflict,
            StoreError::InvalidName(_)
            | StoreError::InvalidCursor
            | StoreError::UnsupportedQuery(_)
            | StoreError::NotAProject(_)
            | StoreError::NewerFormat { .. } => ErrorCode::InvalidInput,
            StoreError::TooLarge { .. } => ErrorCode::TooLarge,
            StoreError::PersonOnly => ErrorCode::PermissionDenied,
            StoreError::Interrupted => ErrorCode::Cancelled,
            _ => ErrorCode::Internal,
        };
        let reason = match error {
            // Local paths and SQLite text belong in the log, not in a reply that an agent reads.
            StoreError::Io { .. } | StoreError::Database(_) if error.is_storage_full() => {
                "The disk is full. Nothing was saved.".to_owned()
            }
            StoreError::Io { .. } => "A project file could not be read or written.".to_owned(),
            StoreError::Database(_) => "The project database failed.".to_owned(),
            StoreError::ReadOnly(_) => "The project is read-only.".to_owned(),
            StoreError::UnsafeLink(_) => {
                "The project contains a link or special file, so it was not opened.".to_owned()
            }
            StoreError::MigrationFailed { from, .. } => {
                format!("The project could not be updated from format {from}.")
            }
            other => {
                let mut text = other.to_string();
                if let Some(first) = text.get(..1).map(str::to_uppercase) {
                    text.replace_range(..1, &first);
                }
                text.push('.');
                text
            }
        };
        Self::before_send(code, reason)
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use rawbyte_core::{CommandError, ErrorCode};

    use super::StoreError;

    #[test]
    fn replies_do_not_show_local_paths() {
        let error = StoreError::io("open", "C:/Users/someone/secret-client")(io::Error::other("x"));
        let reply = CommandError::from(&error);
        assert_eq!(reply.code, ErrorCode::Internal);
        assert!(!reply.reason.contains("someone"));
        assert!(error.to_string().contains("someone"), "the log needs it");
    }

    #[test]
    fn a_full_disk_is_named() {
        let error = StoreError::io("write", "x")(io::ErrorKind::StorageFull.into());
        assert!(error.is_storage_full());
        assert!(CommandError::from(&error).reason.contains("full"));
    }
}
