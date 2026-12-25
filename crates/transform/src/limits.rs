//! Limits that keep hostile or careless input from using up memory or time.

use std::fmt;

use crate::TransformError;

/// Nesting beyond this could exhaust the stack, whatever the configured limit says.
const DEEPEST: usize = 128;

/// Largest sizes and counts one operation may use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Bytes accepted by one transform.
    pub max_input: usize,
    /// Bytes produced by one transform or one resolved template.
    pub max_output: usize,
    /// Bytes kept for all steps of one chain.
    pub max_total: usize,
    /// How many times larger than its input decompressed data may become.
    pub max_ratio: usize,
    /// Output below this size is never refused because of its ratio, since small repetitive
    /// documents compress very well.
    pub ratio_floor: usize,
    /// Nesting depth of structured data. Values above 128 count as 128.
    pub max_depth: usize,
    /// Values in one structured document.
    pub max_items: usize,
    /// Steps in one chain.
    pub max_steps: usize,
    /// Variables in one template.
    pub max_variables: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_input: 64 << 20,
            max_output: 64 << 20,
            max_total: 256 << 20,
            max_ratio: 1000,
            ratio_floor: 1 << 20,
            max_depth: 64,
            max_items: 1_000_000,
            max_steps: 32,
            max_variables: 10_000,
        }
    }
}

/// Limits plus a way to stop early.
#[derive(Clone, Copy)]
pub struct Budget<'a> {
    limits: Limits,
    cancelled: Option<&'a dyn Fn() -> bool>,
}

impl fmt::Debug for Budget<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Budget")
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}

impl<'a> Budget<'a> {
    /// Applies limits without a way to cancel.
    pub const fn new(limits: Limits) -> Self {
        Self {
            limits,
            cancelled: None,
        }
    }

    /// Stops the work soon after `cancelled` starts returning `true`.
    #[must_use]
    pub const fn cancelled_by(mut self, cancelled: &'a dyn Fn() -> bool) -> Self {
        self.cancelled = Some(cancelled);
        self
    }

    /// The limits in force.
    pub const fn limits(&self) -> &Limits {
        &self.limits
    }

    /// Fails when the caller has cancelled.
    pub fn check_cancelled(&self) -> Result<(), TransformError> {
        if self.cancelled.is_some_and(|cancelled| cancelled()) {
            Err(TransformError::Cancelled)
        } else {
            Ok(())
        }
    }

    pub(crate) fn with_max_output(mut self, max_output: usize) -> Self {
        self.limits.max_output = self.limits.max_output.min(max_output);
        self
    }

    /// Fails when `depth` levels of nesting are not allowed.
    pub(crate) fn check_depth(&self, depth: usize) -> Result<(), TransformError> {
        let limit = self.limits.max_depth.min(DEEPEST);
        if depth > limit {
            Err(TransformError::TooDeep { limit })
        } else {
            Ok(())
        }
    }
}
