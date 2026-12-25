//! Rate, concurrency, connection and request budgets, shared by every tool.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use serde::Serialize;
use thiserror::Error;

use crate::Host;

/// Hosts tracked at the same time. Idle hosts are forgotten first, then new ones are refused.
const MAX_TRACKED: usize = 10_000;

/// Limits that apply to target traffic. The defaults come from the agent run limits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Requests per second for each host.
    pub per_second: u32,
    /// Requests at the same time for each host.
    pub at_once: u32,
    /// Open connections for each host, including idle ones.
    pub connections: u32,
    /// Requests per second for all hosts together, if limited.
    pub total_per_second: Option<u32>,
    /// Requests at the same time for all hosts together, if limited.
    pub total_at_once: Option<u32>,
    /// Requests in total, if limited.
    pub budget: Option<u64>,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            per_second: 5,
            at_once: 4,
            connections: 16,
            total_per_second: None,
            total_at_once: None,
            budget: None,
        }
    }
}

impl Limits {
    /// Takes the lower value of each limit, so a program's rules can only tighten the user's.
    #[must_use]
    pub fn strictest(self, other: Self) -> Self {
        fn lower<T: Ord>(a: Option<T>, b: Option<T>) -> Option<T> {
            match (a, b) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            }
        }
        Self {
            per_second: self.per_second.min(other.per_second),
            at_once: self.at_once.min(other.at_once),
            connections: self.connections.min(other.connections),
            total_per_second: lower(self.total_per_second, other.total_per_second),
            total_at_once: lower(self.total_at_once, other.total_at_once),
            budget: lower(self.budget, other.budget),
        }
    }
}

/// Why a request must wait or stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Error)]
#[serde(rename_all = "snake_case")]
pub enum LimitError {
    /// Too many requests to this host, or in total, in the last second.
    #[error("the rate limit allows the next request in {} ms", .0.as_millis())]
    Rate(Duration),
    /// The rate limit is zero, so no request is ever allowed.
    #[error("the rate limit is zero")]
    NoRate,
    /// Too many requests to this host, or in total, are running.
    #[error("too many requests to this host are running")]
    Concurrency,
    /// Too many connections to this host are open.
    #[error("too many connections to this host are open")]
    Connections,
    /// Too many different hosts were contacted within a second.
    #[error("too many different hosts are in use")]
    Hosts,
    /// The total budget is used up.
    #[error("the request budget is used up")]
    Budget,
}

#[derive(Clone, Copy, Debug)]
struct Use {
    running: u32,
    connections: u32,
    next: Instant,
}

impl Use {
    const fn new(now: Instant) -> Self {
        Self {
            running: 0,
            connections: 0,
            next: now,
        }
    }

    const fn is_busy(&self) -> bool {
        self.running > 0 || self.connections > 0
    }

    fn check(&self, now: Instant, at_once: u32) -> Result<(), LimitError> {
        if self.running >= at_once {
            return Err(LimitError::Concurrency);
        }
        if self.next > now {
            return Err(LimitError::Rate(self.next.duration_since(now)));
        }
        Ok(())
    }

    fn take(&mut self, now: Instant, gap: Duration) {
        self.running = self.running.saturating_add(1);
        self.next = now.checked_add(gap).unwrap_or(now);
    }
}

#[derive(Debug)]
struct State {
    limits: Limits,
    used: u64,
    total: Use,
    hosts: HashMap<Host, Use>,
}

impl State {
    fn host(&mut self, host: &Host, now: Instant) -> Result<&mut Use, LimitError> {
        if !self.hosts.contains_key(host) && self.hosts.len() >= MAX_TRACKED {
            self.hosts
                .retain(|_, host| host.is_busy() || host.next > now);
            if self.hosts.len() >= MAX_TRACKED {
                return Err(LimitError::Hosts);
            }
        }
        Ok(self
            .hosts
            .entry(host.clone())
            .or_insert_with(|| Use::new(now)))
    }
}

/// Counts requests across every tool, so running tools in parallel cannot multiply the rate.
#[derive(Clone, Debug)]
pub(crate) struct Limiter(Arc<Mutex<State>>);

impl Limiter {
    pub(crate) fn new(limits: Limits) -> Self {
        Self(Arc::new(Mutex::new(State {
            limits,
            used: 0,
            total: Use::new(Instant::now()),
            hosts: HashMap::new(),
        })))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Replaces the limits. What was already used still counts.
    pub(crate) fn set(&self, limits: Limits) {
        self.state().limits = limits;
    }

    pub(crate) fn used(&self) -> u64 {
        self.state().used
    }

    /// Whether a request could start now, without reserving it.
    pub(crate) fn check(&self, host: &Host, now: Instant) -> Result<(), LimitError> {
        let state = self.state();
        check(&state, &[host], now)?;
        let open = state.hosts.get(host).map_or(0, |host| host.connections);
        if open >= state.limits.connections {
            return Err(LimitError::Connections);
        }
        Ok(())
    }

    /// Reserves one request that counts for each of `hosts`. The slot is released when the permit
    /// is dropped.
    ///
    /// Requests are spaced evenly instead of sent in a burst each second, which is easier on the
    /// target and never exceeds the program's limit in any one-second window.
    pub(crate) fn reserve(&self, hosts: &[&Host], now: Instant) -> Result<Permit, LimitError> {
        let mut state = self.state();
        let gaps = check(&state, hosts, now)?;
        for host in hosts {
            state.host(host, now)?;
        }
        for host in hosts {
            state.host(host, now)?.take(now, gaps.host);
        }
        state.total.take(now, gaps.total);
        state.used = state.used.saturating_add(1);
        Ok(Permit {
            limiter: self.clone(),
            hosts: hosts.iter().map(|&host| host.clone()).collect(),
        })
    }

    /// Reserves an open connection until the slot is dropped.
    pub(crate) fn open(&self, host: &Host, now: Instant) -> Result<ConnectionSlot, LimitError> {
        let mut state = self.state();
        let most = state.limits.connections;
        let entry = state.host(host, now)?;
        if entry.connections >= most {
            return Err(LimitError::Connections);
        }
        entry.connections = entry.connections.saturating_add(1);
        Ok(ConnectionSlot {
            limiter: self.clone(),
            host: host.clone(),
        })
    }
}

struct Gaps {
    host: Duration,
    total: Duration,
}

fn check(state: &State, hosts: &[&Host], now: Instant) -> Result<Gaps, LimitError> {
    let limits = state.limits;
    if limits.budget.is_some_and(|budget| state.used >= budget) {
        return Err(LimitError::Budget);
    }
    let gaps = Gaps {
        host: gap(limits.per_second)?,
        total: limits.total_per_second.map_or(Ok(Duration::ZERO), gap)?,
    };
    state
        .total
        .check(now, limits.total_at_once.unwrap_or(u32::MAX))?;
    for host in hosts {
        match state.hosts.get(*host) {
            Some(host) => host.check(now, limits.at_once)?,
            None => Use::new(now).check(now, limits.at_once)?,
        }
    }
    Ok(gaps)
}

/// Rounded up, because three gaps of 333.3 ms rounded down would let a fourth request into the
/// same second.
fn gap(per_second: u32) -> Result<Duration, LimitError> {
    const SECOND: u64 = 1_000_000_000;
    if per_second == 0 {
        return Err(LimitError::NoRate);
    }
    Ok(Duration::from_nanos(SECOND.div_ceil(per_second.into())))
}

/// A reserved request slot.
#[derive(Debug)]
pub(crate) struct Permit {
    limiter: Limiter,
    hosts: Vec<Host>,
}

impl Permit {
    /// Gives the slot back. The request stays counted.
    pub(crate) fn release(&mut self) {
        let hosts = std::mem::take(&mut self.hosts);
        if hosts.is_empty() {
            return;
        }
        let mut state = self.limiter.state();
        state.total.running = state.total.running.saturating_sub(1);
        for host in &hosts {
            if let Some(host) = state.hosts.get_mut(host) {
                host.running = host.running.saturating_sub(1);
            }
        }
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        self.release();
    }
}

/// A reserved open connection.
#[derive(Debug)]
pub(crate) struct ConnectionSlot {
    limiter: Limiter,
    host: Host,
}

impl Drop for ConnectionSlot {
    fn drop(&mut self) {
        if let Some(host) = self.limiter.state().hosts.get_mut(&self.host) {
            host.connections = host.connections.saturating_sub(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{LimitError, Limiter, Limits, MAX_TRACKED};
    use crate::Host;

    fn host(name: &str) -> Host {
        Host::parse(name).unwrap()
    }

    #[test]
    fn spaces_requests_evenly() {
        let limiter = Limiter::new(Limits::default());
        let start = Instant::now();
        drop(limiter.reserve(&[&host("a.test")], start).unwrap());
        assert_eq!(
            limiter.reserve(&[&host("a.test")], start).unwrap_err(),
            LimitError::Rate(Duration::from_millis(200))
        );
        assert!(limiter.reserve(&[&host("b.test")], start).is_ok());
        let later = start + Duration::from_millis(200);
        assert!(limiter.reserve(&[&host("a.test")], later).is_ok());
    }

    #[test]
    fn never_exceeds_the_rate_in_any_second() {
        let limiter = Limiter::new(Limits::default());
        let start = Instant::now();
        let sent: Vec<u64> = (0..3000)
            .filter(|&ms| {
                limiter
                    .reserve(&[&host("a.test")], start + Duration::from_millis(ms))
                    .is_ok()
            })
            .collect();
        for first in &sent {
            let window = sent.iter().filter(|t| (*first..first + 1000).contains(t));
            assert!(window.count() <= 5);
        }
    }

    #[test]
    fn releases_a_slot_when_the_permit_is_dropped() {
        let limiter = Limiter::new(Limits {
            per_second: 1000,
            at_once: 2,
            ..Limits::default()
        });
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let first = limiter.reserve(&[&host("a.test")], at(0)).unwrap();
        let _second = limiter.reserve(&[&host("a.test")], at(1)).unwrap();
        assert_eq!(
            limiter.reserve(&[&host("a.test")], at(2)).unwrap_err(),
            LimitError::Concurrency
        );
        drop(first);
        assert!(limiter.reserve(&[&host("a.test")], at(3)).is_ok());
    }

    #[test]
    fn a_budget_counts_every_host() {
        let limiter = Limiter::new(Limits {
            budget: Some(2),
            ..Limits::default()
        });
        let now = Instant::now();
        drop(limiter.reserve(&[&host("a.test")], now).unwrap());
        drop(limiter.reserve(&[&host("b.test")], now).unwrap());
        assert_eq!(
            limiter.reserve(&[&host("c.test")], now).unwrap_err(),
            LimitError::Budget
        );
    }

    #[test]
    fn many_hosts_cannot_use_up_memory() {
        let limiter = Limiter::new(Limits::default());
        let now = Instant::now();
        let permits: Vec<_> = (0..MAX_TRACKED + 50)
            .filter_map(|n| limiter.reserve(&[&host(&format!("h{n}.test"))], now).ok())
            .collect();
        assert_eq!(permits.len(), MAX_TRACKED);
        assert_eq!(limiter.state().hosts.len(), MAX_TRACKED);
        drop(permits);
        let later = now + Duration::from_secs(1);
        assert!(limiter.reserve(&[&host("new.test")], later).is_ok());
    }

    #[test]
    fn a_zero_rate_blocks_instead_of_dividing_by_zero() {
        let limiter = Limiter::new(Limits {
            per_second: 0,
            ..Limits::default()
        });
        assert_eq!(
            limiter
                .reserve(&[&host("a.test")], Instant::now())
                .unwrap_err(),
            LimitError::NoRate
        );
    }

    #[test]
    fn a_rate_that_does_not_divide_a_second_is_not_exceeded() {
        for per_second in [3, 6, 7, 9, 11] {
            let limiter = Limiter::new(Limits {
                per_second,
                ..Limits::default()
            });
            let start = Instant::now();
            let mut at = start;
            for _ in 0..per_second {
                while let Err(LimitError::Rate(wait)) = limiter.reserve(&[&host("a.test")], at) {
                    at += wait;
                }
            }
            let next = limiter.reserve(
                &[&host("a.test")],
                start + Duration::from_nanos(999_999_999),
            );
            assert!(next.is_err(), "{per_second}");
        }
    }

    #[test]
    fn total_limits_cover_every_host() {
        let limiter = Limiter::new(Limits {
            total_per_second: Some(2),
            total_at_once: Some(1),
            ..Limits::default()
        });
        let now = Instant::now();
        let first = limiter.reserve(&[&host("a.test")], now).unwrap();
        let later = now + Duration::from_secs(1);
        assert_eq!(
            limiter.reserve(&[&host("b.test")], later).unwrap_err(),
            LimitError::Concurrency
        );
        drop(first);
        assert!(matches!(
            limiter.reserve(&[&host("b.test")], now),
            Err(LimitError::Rate(_))
        ));
        assert!(limiter.reserve(&[&host("b.test")], later).is_ok());
    }

    #[test]
    fn a_request_for_two_hosts_is_reserved_for_both_or_neither() {
        let limiter = Limiter::new(Limits::default());
        let now = Instant::now();
        let (a, b) = (host("a.test"), host("b.test"));
        drop(limiter.reserve(&[&b], now).unwrap());
        assert!(limiter.reserve(&[&a, &b], now).is_err());
        assert!(
            limiter.reserve(&[&a], now).is_ok(),
            "a refusal used the slot"
        );
        assert_eq!(limiter.used(), 2);
    }

    #[test]
    fn open_connections_are_limited_even_when_idle() {
        let limiter = Limiter::new(Limits {
            connections: 1,
            ..Limits::default()
        });
        let now = Instant::now();
        let slot = limiter.open(&host("a.test"), now).unwrap();
        assert_eq!(
            limiter.open(&host("a.test"), now).unwrap_err(),
            LimitError::Connections
        );
        assert!(limiter.open(&host("b.test"), now).is_ok());
        drop(slot);
        assert!(limiter.open(&host("a.test"), now).is_ok());
    }

    #[test]
    fn a_program_can_only_tighten_the_limits() {
        let mine = Limits {
            budget: Some(10),
            ..Limits::default()
        };
        let program = Limits {
            per_second: 50,
            at_once: 1,
            total_per_second: Some(3),
            ..Limits::default()
        };
        assert_eq!(
            mine.strictest(program),
            Limits {
                per_second: 5,
                at_once: 1,
                total_per_second: Some(3),
                budget: Some(10),
                ..Limits::default()
            }
        );
    }
}
