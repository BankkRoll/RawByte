//! The only place a transform may write its output.

use std::io::{self, Write};

use zeroize::Zeroizing;

use crate::{Budget, TransformError};

const FIRST_CAPACITY: usize = 256;

/// Collects output, enforces the size limits, and clears its memory when dropped.
///
/// The buffer grows with the data and never past the limit, so output that is too large fails
/// before the memory for it is requested.
pub struct Sink<'a> {
    buffer: Zeroizing<Vec<u8>>,
    limit: usize,
    /// Set when the limit comes from the expansion ratio and not from the output size.
    ratio: Option<usize>,
    budget: Budget<'a>,
    failure: Option<TransformError>,
}

impl<'a> Sink<'a> {
    pub(crate) fn new(budget: Budget<'a>) -> Self {
        Self {
            buffer: Zeroizing::new(Vec::new()),
            limit: budget.limits().max_output,
            ratio: None,
            budget,
            failure: None,
        }
    }

    /// The limits and cancel check that apply to this transform.
    pub const fn budget(&self) -> &Budget<'a> {
        &self.budget
    }

    /// Also applies the expansion limit. Every decompressor must call this before writing.
    pub fn limit_expansion(&mut self, input_len: usize) {
        let limits = self.budget.limits();
        let largest = input_len
            .saturating_mul(limits.max_ratio)
            .max(limits.ratio_floor);
        if largest < self.limit {
            self.limit = largest;
            self.ratio = Some(limits.max_ratio);
        }
    }

    /// Appends bytes.
    pub fn put(&mut self, bytes: &[u8]) -> Result<(), TransformError> {
        let needed = self.buffer.len().saturating_add(bytes.len());
        if needed > self.buffer.capacity() {
            self.grow(needed)?;
        }
        self.buffer.extend_from_slice(bytes);
        Ok(())
    }

    /// Appends one byte.
    pub fn put_byte(&mut self, byte: u8) -> Result<(), TransformError> {
        self.put(&[byte])
    }

    /// Moves to a larger buffer. `Vec` would do this itself, but it leaves the old copy behind in
    /// freed memory.
    fn grow(&mut self, needed: usize) -> Result<(), TransformError> {
        self.budget.check_cancelled()?;
        if needed > self.limit {
            return Err(match self.ratio {
                Some(ratio) => TransformError::ExpandsTooMuch { ratio },
                None => TransformError::OutputTooLarge { limit: self.limit },
            });
        }
        let capacity = self
            .buffer
            .capacity()
            .saturating_mul(2)
            .max(needed)
            .max(FIRST_CAPACITY)
            .min(self.limit);
        let mut larger = Zeroizing::new(Vec::with_capacity(capacity));
        larger.extend_from_slice(&self.buffer);
        self.buffer = larger;
        Ok(())
    }

    pub(crate) fn len(&self) -> usize {
        self.buffer.len()
    }

    pub(crate) fn into_bytes(self) -> Zeroizing<Vec<u8>> {
        self.buffer
    }

    /// The failure behind an error returned through [`Write`], or `fallback` when the error came
    /// from somewhere else.
    pub(crate) fn take_failure(&mut self, fallback: TransformError) -> TransformError {
        self.failure.take().unwrap_or(fallback)
    }

    #[cfg(test)]
    pub(crate) fn capacity(&self) -> usize {
        self.buffer.capacity()
    }
}

impl Write for Sink<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let result = self.budget.check_cancelled().and_then(|()| self.put(bytes));
        match result {
            Ok(()) => Ok(bytes.len()),
            Err(error) => {
                self.failure = Some(error);
                Err(io::Error::other("the output limit was reached"))
            }
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::Sink;
    use crate::{Budget, Limits, TransformError};

    fn limits(max_output: usize) -> Limits {
        Limits {
            max_output,
            ..Limits::default()
        }
    }

    #[test]
    fn never_reserves_more_than_the_limit() {
        let mut sink = Sink::new(Budget::new(limits(1000)));
        for _ in 0..1000 {
            sink.put_byte(1).unwrap();
        }
        assert_eq!(
            sink.put_byte(1),
            Err(TransformError::OutputTooLarge { limit: 1000 })
        );
        assert_eq!(sink.len(), 1000);
        assert!(sink.capacity() <= 1000, "{}", sink.capacity());
    }

    #[test]
    fn a_huge_write_fails_before_reserving() {
        let mut sink = Sink::new(Budget::new(limits(10)));
        assert!(sink.put(&[0; 4096]).is_err());
        assert_eq!(sink.capacity(), 0);
    }

    #[test]
    fn cancelling_stops_the_output() {
        let cancelled = Cell::new(false);
        let check = || cancelled.get();
        let mut sink = Sink::new(Budget::new(limits(1 << 20)).cancelled_by(&check));
        sink.put(&[0; 100]).unwrap();
        cancelled.set(true);
        assert_eq!(sink.put(&[0; 1000]), Err(TransformError::Cancelled));
    }
}
