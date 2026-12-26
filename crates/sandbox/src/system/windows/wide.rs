//! Text for Windows functions.

use std::{ffi::OsStr, io, os::windows::ffi::OsStrExt};

/// Ends the text with a zero. Text that contains one would be cut, so it is refused.
pub(super) fn wide(text: impl AsRef<OsStr>) -> io::Result<Vec<u16>> {
    let mut wide: Vec<u16> = text.as_ref().encode_wide().collect();
    if wide.contains(&0) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    wide.push(0);
    Ok(wide)
}
