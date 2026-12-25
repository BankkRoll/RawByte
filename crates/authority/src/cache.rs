//! Leaves that were issued before.
//!
//! A client can ask for any number of names, so the cache has to stay small and fast under a flood
//! of random ones:
//!
//! - It has two halves. A new or used leaf goes to the young half. When that is full, it becomes
//!   the old half, and the previous old half is dropped at once. This needs constant time for each
//!   name, keeps names that are in use, and never holds more than [`CAPACITY`] leaves.
//! - Keys are created, and dropped halves are freed, without holding the lock.
//! - Names that are being made are kept apart, so a flood cannot push one out and cause the same
//!   work twice. There are never more of them than threads that ask.

use std::{
    collections::HashMap,
    mem,
    sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError},
};

use rawbyte_core::Timestamp;

use crate::{IssueError, LeafName, certificate::Leaf};

/// Most leaves in the cache. Each needs about three kilobytes.
pub(crate) const CAPACITY: usize = 1024;
const HALF: usize = CAPACITY / 2;

type Leaves = HashMap<LeafName, Arc<Leaf>>;
type Outcome = Result<Arc<Leaf>, IssueError>;

#[derive(Default)]
pub(crate) struct Cache(Mutex<State>);

#[derive(Default)]
struct State {
    young: Leaves,
    old: Leaves,
    making: HashMap<LeafName, Arc<OnceLock<Outcome>>>,
}

impl State {
    /// Adds a leaf and returns what has to be dropped after the lock is released.
    fn insert(&mut self, name: LeafName, leaf: Arc<Leaf>) -> Option<Leaves> {
        let retired = (self.young.len() >= HALF && !self.young.contains_key(&name))
            .then(|| mem::replace(&mut self.old, mem::take(&mut self.young)));
        self.old.remove(&name);
        self.young.insert(name, leaf);
        retired
    }
}

impl Cache {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Finds a leaf that is usable now, or makes one. Threads that ask for the same name at the
    /// same time wait for one of them to make it. A failure is not remembered.
    pub(crate) fn get(
        &self,
        name: &LeafName,
        now: Timestamp,
        make: impl FnOnce() -> Result<Leaf, IssueError>,
    ) -> Outcome {
        let turn = match self.find(name, now) {
            Ok(leaf) => return Ok(leaf),
            Err(turn) => turn,
        };
        let outcome = turn.get_or_init(|| make().map(Arc::new)).clone();
        let retired = {
            let mut state = self.state();
            let is_first = state
                .making
                .get(name)
                .is_some_and(|current| Arc::ptr_eq(current, &turn));
            if is_first {
                state.making.remove(name);
            }
            match &outcome {
                Ok(leaf) if is_first => state.insert(name.clone(), Arc::clone(leaf)),
                _ => None,
            }
        };
        drop(retired);
        outcome
    }

    fn find(&self, name: &LeafName, now: Timestamp) -> Result<Arc<Leaf>, Arc<OnceLock<Outcome>>> {
        let mut state = self.state();
        if let Some(leaf) = state.young.get(name)
            && leaf.usable.contains(now)
        {
            return Ok(Arc::clone(leaf));
        }
        if let Some(leaf) = state.old.remove(name)
            && leaf.usable.contains(now)
        {
            let retired = state.insert(name.clone(), Arc::clone(&leaf));
            drop(state);
            drop(retired);
            return Ok(leaf);
        }
        Err(Arc::clone(state.making.entry(name.clone()).or_default()))
    }

    #[cfg(test)]
    pub(crate) fn sizes(&self) -> (usize, usize) {
        let state = self.state();
        (
            state.young.len().saturating_add(state.old.len()),
            state.making.len(),
        )
    }
}
