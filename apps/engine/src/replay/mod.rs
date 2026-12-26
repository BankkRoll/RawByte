//! Requests that a person writes: what a draft means, the exact bytes it becomes, and sending it.
//!
//! - `draft`: everything that decides what is sent, as it is stored
//! - `parts`: a tolerant reading of a message for lists and comparisons, never for sending
//! - `message`: variables and corrections, the same code for showing and for sending
//! - `record`: puts a request and its answer into the project
//! - `send`: one send with its redirects, and what becomes of it

pub(crate) mod draft;
pub(crate) mod message;
pub(crate) mod parts;
pub(crate) mod record;
pub(crate) mod send;
#[cfg(test)]
mod tests;
