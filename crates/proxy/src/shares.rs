//! What one site and one connection may use, so that neither of them can stop all others.
//!
//! Every connection has a small part of the memory for itself, and nobody can take that away. What
//! it needs beyond that comes from the part for everybody, of which one site gets at most two
//! thirds. Memory is paid for as bytes arrive, not when a length is announced.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError, Weak},
    time::Duration,
};

use rawbyte_gate::Host;
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore},
    time::timeout,
};

use crate::{Limits, Problem};

/// Most KiB that a connection has for itself in one pool.
const MOST_OWN: usize = 256;

/// Bytes that are paid for at once.
const STEP: usize = 4 * 1024;

/// Copies of a request that exist at once while it is read, checked, recorded and sent. Measured
/// with uploads of 60 MB.
const COPIES: u32 = 4;

/// How long an upload waits for memory that other sites use. Without an end, two uploads that need
/// more could wait for each other.
const PATIENCE: Duration = Duration::from_secs(60);

/// How many sites are known before unused ones are forgotten.
const REMEMBERED: usize = 1000;

fn permits(count: usize) -> u32 {
    u32::try_from(count.min(Semaphore::MAX_PERMITS)).unwrap_or(u32::MAX)
}

fn pool(kib: u32) -> Arc<Semaphore> {
    let count = usize::try_from(kib).unwrap_or(Semaphore::MAX_PERMITS);
    Arc::new(Semaphore::new(count))
}

/// Memory for one purpose, counted in KiB.
struct Memory {
    all: Arc<Semaphore>,
    /// Most that one site gets of it.
    for_site: u32,
    /// What a connection has for itself, in addition.
    for_connection: u32,
}

impl Memory {
    fn new(bytes: usize, connections: usize) -> Self {
        let total = bytes.div_ceil(1024);
        let connections = connections.max(1);
        let own = total
            .checked_div(connections.saturating_mul(4))
            .map_or(0, |own| own.min(MOST_OWN));
        let shared = permits(total.saturating_sub(own.saturating_mul(connections)));
        Self {
            all: pool(shared),
            for_site: shared.div_ceil(3).saturating_mul(2).clamp(1, shared.max(1)),
            for_connection: permits(own),
        }
    }
}

/// Everything that is shared between sites.
pub(crate) struct Shares {
    sites: Mutex<HashMap<String, Weak<Site>>>,
    bodies: Memory,
    messages: Memory,
    exchanges: Arc<Semaphore>,
    connections_for_site: usize,
    exchanges_for_site: usize,
}

/// What one site uses.
pub(crate) struct Site {
    connections: Arc<Semaphore>,
    exchanges: Arc<Semaphore>,
    /// One upload at a time grows beyond the part of its connection. Several could each hold a
    /// half and wait for ever.
    growing: Arc<Semaphore>,
    bodies: Arc<Semaphore>,
    messages: Arc<Semaphore>,
}

/// What one browser connection has for itself.
pub(crate) struct Share {
    bodies: Arc<Semaphore>,
    messages: Arc<Semaphore>,
}

/// A place for one request, from its site and from everybody.
pub(crate) struct Place {
    _of_site: OwnedSemaphorePermit,
    _of_all: OwnedSemaphorePermit,
    /// A site without a user is forgotten, and its count with it.
    _site: Arc<Site>,
}

/// A place for one connection of the browser to a site.
pub(crate) struct Line {
    _of_site: OwnedSemaphorePermit,
    _site: Arc<Site>,
}

/// The name that a site owner can multiply below. Without the public list of domain endings, some
/// sites below an ending such as `co.uk` share one entry, which only makes them share a limit.
fn site_of(host: &Host) -> String {
    let text = host.to_string();
    if host.ip().is_some() {
        return text;
    }
    let start = text.rmatch_indices('.').nth(1).map_or(0, |(at, _)| at);
    text.get(start..)
        .unwrap_or_default()
        .trim_start_matches('.')
        .to_owned()
}

impl Shares {
    pub(crate) fn new(limits: &Limits) -> Self {
        let half = |count: usize| count.div_ceil(2);
        Self {
            sites: Mutex::default(),
            bodies: Memory::new(limits.memory_bytes, limits.connections),
            messages: Memory::new(limits.message_memory_bytes, limits.connections),
            exchanges: Arc::new(Semaphore::new(limits.exchanges)),
            connections_for_site: half(limits.connections),
            exchanges_for_site: half(limits.exchanges),
        }
    }

    pub(crate) fn connection(&self) -> Share {
        Share {
            bodies: pool(self.bodies.for_connection),
            messages: pool(self.messages.for_connection),
        }
    }

    pub(crate) fn site(&self, host: &Host) -> Arc<Site> {
        let name = site_of(host);
        let mut sites = self.sites.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(site) = sites.get(&name).and_then(Weak::upgrade) {
            return site;
        }
        if sites.len() >= REMEMBERED {
            sites.retain(|_, site| site.strong_count() > 0);
        }
        let site = Arc::new(Site {
            connections: Arc::new(Semaphore::new(self.connections_for_site)),
            exchanges: Arc::new(Semaphore::new(self.exchanges_for_site)),
            growing: Arc::new(Semaphore::new(1)),
            bodies: pool(self.bodies.for_site),
            messages: pool(self.messages.for_site),
        });
        sites.insert(name, Arc::downgrade(&site));
        site
    }

    /// A place for a connection to this site, if it does not use too many already.
    pub(crate) fn line(&self, host: &Host) -> Result<Line, Problem> {
        let site = self.site(host);
        let of_site = Arc::clone(&site.connections).try_acquire_owned();
        Ok(Line {
            _of_site: of_site.map_err(|_| Problem::Busy)?,
            _site: site,
        })
    }

    /// Waits for a place to send a request.
    pub(crate) async fn place(&self, host: &Host) -> Option<Place> {
        let site = self.site(host);
        let of_site = Arc::clone(&site.exchanges);
        Some(Place {
            _of_site: of_site.acquire_owned().await.ok()?,
            _of_all: Arc::clone(&self.exchanges).acquire_owned().await.ok()?,
            _site: site,
        })
    }

    /// The account of a request body.
    pub(crate) fn upload(&self, host: &Host, share: &Share) -> Account {
        let site = self.site(host);
        Account {
            own: Arc::clone(&share.bodies),
            of_site: Arc::clone(&site.bodies),
            all: Arc::clone(&self.bodies.all),
            growing: Arc::clone(&site.growing),
            most: self.bodies.for_site,
            copies: COPIES,
            paid: 0,
            held: Vec::new(),
            turn: None,
            _site: site,
        }
    }

    /// The account of an answer that is collected.
    pub(crate) fn answer(&self, host: &Host, share: &Share) -> Account {
        Account {
            copies: 1,
            ..self.upload(host, share)
        }
    }

    /// The account of a `WebSocket` message.
    pub(crate) fn message(&self, host: &Host, share: &Share) -> Account {
        let site = self.site(host);
        Account {
            own: Arc::clone(&share.messages),
            of_site: Arc::clone(&site.messages),
            all: Arc::clone(&self.messages.all),
            growing: Arc::clone(&site.growing),
            most: self.messages.for_site,
            copies: 1,
            paid: 0,
            held: Vec::new(),
            turn: None,
            _site: site,
        }
    }
}

/// The memory of one body or message. It is free again when this is dropped.
pub(crate) struct Account {
    own: Arc<Semaphore>,
    of_site: Arc<Semaphore>,
    all: Arc<Semaphore>,
    growing: Arc<Semaphore>,
    /// Most KiB that it can cost. A larger body costs no more, or it could never pass.
    most: u32,
    copies: u32,
    paid: u32,
    held: Vec<OwnedSemaphorePermit>,
    turn: Option<OwnedSemaphorePermit>,
    /// Keeps the limits of the site alive while something counts against them.
    _site: Arc<Site>,
}

impl Account {
    /// KiB that are missing for this many bytes.
    fn missing(&self, bytes: usize) -> u32 {
        let kib = bytes.div_ceil(STEP).saturating_mul(STEP.div_ceil(1024));
        permits(kib)
            .saturating_mul(self.copies)
            .min(self.most)
            .saturating_sub(self.paid)
    }

    fn keep(&mut self, permits: impl IntoIterator<Item = OwnedSemaphorePermit>, count: u32) {
        for permit in permits {
            let same = |held: &&mut OwnedSemaphorePermit| {
                Arc::ptr_eq(held.semaphore(), permit.semaphore())
            };
            match self.held.iter_mut().find(same) {
                Some(held) => held.merge(permit),
                None => self.held.push(permit),
            }
        }
        self.paid = self.paid.saturating_add(count);
    }

    /// Pays for this many bytes in total if the memory is free now.
    pub(crate) fn try_reach(&mut self, bytes: usize) -> bool {
        let missing = self.missing(bytes);
        if missing == 0 {
            return true;
        }
        let take = |from: &Arc<Semaphore>| Arc::clone(from).try_acquire_many_owned(missing).ok();
        if let Some(own) = take(&self.own) {
            self.keep([own], missing);
            return true;
        }
        let Some((of_site, of_all)) = take(&self.of_site).zip(take(&self.all)) else {
            return false;
        };
        self.keep([of_site, of_all], missing);
        true
    }

    /// Pays for this many bytes in total, and waits for the memory if necessary.
    pub(crate) async fn reach(&mut self, bytes: usize) -> Result<(), Problem> {
        let missing = self.missing(bytes);
        if missing == 0 {
            return Ok(());
        }
        if let Ok(own) = Arc::clone(&self.own).try_acquire_many_owned(missing) {
            self.keep([own], missing);
            return Ok(());
        }
        let busy = |_| Problem::Busy;
        if self.turn.is_none() {
            let turn = Arc::clone(&self.growing).acquire_owned().await;
            self.turn = Some(turn.map_err(busy)?);
        }
        let of_site = Arc::clone(&self.of_site).acquire_many_owned(missing);
        let of_site = of_site.await.map_err(busy)?;
        let of_all = Arc::clone(&self.all).acquire_many_owned(missing);
        let of_all = timeout(PATIENCE, of_all).await;
        let of_all = of_all.map_err(|_| Problem::Busy)?.map_err(busy)?;
        self.keep([of_site, of_all], missing);
        Ok(())
    }

    /// Says that nothing more will arrive, so that the next upload of the site may grow.
    pub(crate) fn complete(&mut self) {
        self.turn = None;
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Duration};

    use rawbyte_gate::Host;
    use tokio::time::timeout;

    use super::{Shares, site_of};
    use crate::{Limits, Problem};

    const MIB: usize = 1024 * 1024;

    fn host(name: &str) -> Host {
        Host::parse(name).unwrap()
    }

    #[test]
    fn names_below_one_domain_are_one_site() {
        for (name, expected) in [
            ("example.com", "example.com"),
            ("a.b.example.com", "example.com"),
            ("localhost", "localhost"),
            ("192.0.2.7", "192.0.2.7"),
        ] {
            assert_eq!(site_of(&host(name)), expected);
        }
    }

    #[test]
    fn the_largest_request_fits_into_the_defaults() {
        let limits = Limits::default();
        let shares = Shares::new(&limits);
        let mut upload = shares.upload(&host("a.test"), &shares.connection());
        assert!(upload.try_reach(limits.request_bytes));
        let everything = upload.paid;
        assert_eq!(
            usize::try_from(everything).unwrap(),
            4 * limits.request_bytes / 1024
        );
    }

    #[tokio::test]
    async fn a_site_is_counted_for_as_long_as_it_is_used() {
        let limits = Limits {
            connections: 4,
            exchanges: 4,
            ..Limits::default()
        };
        let shares = Shares::new(&limits);
        let evil = |number: usize| host(&format!("x{number}.evil.test"));
        let lines: Vec<_> = (0..2).map(|number| shares.line(&evil(number))).collect();
        assert!(lines.iter().all(Result::is_ok));
        assert!(matches!(shares.line(&evil(2)), Err(Problem::Busy)));
        assert!(shares.line(&host("good.test")).is_ok());
        drop(lines);
        assert!(shares.line(&evil(2)).is_ok());

        let places = (shares.place(&evil(0)).await, shares.place(&evil(1)).await);
        let soon = Duration::from_millis(50);
        assert!(timeout(soon, shares.place(&evil(2))).await.is_err());
        assert!(
            timeout(soon, shares.place(&host("good.test")))
                .await
                .is_ok()
        );
        drop(places);
        assert!(timeout(soon, shares.place(&evil(2))).await.is_ok());
    }

    #[test]
    fn a_site_leaves_memory_for_others() {
        let shares = Shares::new(&Limits::default());
        let connections: Vec<_> = (0..100).map(|_| shares.connection()).collect();
        let mut greedy = Vec::new();
        for (number, share) in connections.iter().enumerate() {
            let mut upload = shares.upload(&host(&format!("x{number}.evil.test")), share);
            let mut size = 0;
            while size < 64 * MIB && upload.try_reach(size + MIB) {
                size += MIB;
            }
            greedy.push(upload);
        }
        // Each connection has room for a small body, and other sites for a large one.
        let mut small = shares.upload(&host("evil.test"), &shares.connection());
        assert!(small.try_reach(60 * 1024));
        let mut large = shares.upload(&host("good.test"), &shares.connection());
        assert!(large.try_reach(30 * MIB));
        drop(greedy);
        let mut large = shares.upload(&host("evil.test"), &shares.connection());
        assert!(large.try_reach(32 * MIB), "the memory came back");
    }

    #[tokio::test(start_paused = true)]
    async fn large_uploads_of_a_site_take_turns() {
        let shares = Arc::new(Shares::new(&Limits::default()));
        let mut uploads = tokio::task::JoinSet::new();
        for _ in 0..12 {
            let shares = Arc::clone(&shares);
            uploads.spawn(async move {
                let mut upload = shares.upload(&host("a.test"), &shares.connection());
                for size in 1..=60 {
                    upload.reach(size * MIB).await?;
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
                upload.complete();
                tokio::time::sleep(Duration::from_millis(50)).await;
                Ok::<_, Problem>(())
            });
        }
        let all = timeout(Duration::from_secs(600), uploads.join_all()).await;
        for result in all.expect("two uploads wait for each other") {
            assert_eq!(result, Ok(()));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn sites_that_wait_for_each_other_do_not_wait_for_ever() {
        let shares = Shares::new(&Limits::default());
        let mut first = shares.upload(&host("a.test"), &shares.connection());
        let mut second = shares.upload(&host("b.test"), &shares.connection());
        first.reach(48 * MIB).await.unwrap();
        second.reach(48 * MIB).await.unwrap();
        let one = async move { first.reach(60 * MIB).await };
        let other = async {
            tokio::time::sleep(Duration::from_secs(5)).await;
            second.reach(60 * MIB).await
        };
        let both = timeout(Duration::from_secs(120), async { tokio::join!(one, other) });
        assert_eq!(both.await.unwrap(), (Err(Problem::Busy), Ok(())));
    }

    #[test]
    fn messages_and_bodies_do_not_share() {
        let shares = Shares::new(&Limits::default());
        let share = shares.connection();
        let mut messages = Vec::new();
        for number in 0..100 {
            let site = host(&format!("site{number}.test"));
            let mut message = shares.message(&site, &share);
            message.try_reach(4 * MIB);
            messages.push(message);
        }
        let mut upload = shares.upload(&host("a.test"), &share);
        assert!(upload.try_reach(MIB));
    }
}
