//! Measures a value as JSON without building the text.

use std::io;

use serde::Serialize;

struct Counter {
    written: usize,
    most: usize,
}

impl io::Write for Counter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.written = self.written.saturating_add(bytes.len());
        if self.written > self.most {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Size in bytes, or `None` when it is larger than `most` or cannot be written.
pub(crate) fn json_size(value: &impl Serialize, most: usize) -> Option<usize> {
    let mut counter = Counter { written: 0, most };
    serde_json::to_writer(&mut counter, value).ok()?;
    Some(counter.written)
}
