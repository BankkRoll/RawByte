//! Reads the output of a program with a limit for size and rate.
//!
//! One thread for each stream reads as long as the limit allows. Nothing waits for the engine: up
//! to the limit, everything fits in memory, and beyond it the run ends.

use std::{
    io::{self, Read},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use tokio::sync::Notify;

const PIECE: usize = 64 * 1024;
const LONGEST_PAUSE: Duration = Duration::from_millis(20);

/// Where output came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    /// Standard output.
    Stdout,
    /// Standard error.
    Stderr,
}

/// A piece of output. The bytes are untrusted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chunk {
    /// Where it came from.
    pub source: Source,
    /// The bytes.
    pub bytes: Vec<u8>,
}

#[derive(Debug, Default)]
struct State {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    taken: u64,
    open: u8,
    closed: bool,
}

/// Output that nobody has taken yet.
#[derive(Debug)]
pub(crate) struct Output {
    state: Mutex<State>,
    changed: Notify,
    most: u64,
    full: AtomicBool,
    ended: AtomicBool,
    pace: Mutex<Pace>,
}

impl Output {
    pub(crate) fn new(most: u64, per_second: u64) -> Self {
        Self {
            state: Mutex::default(),
            changed: Notify::new(),
            most,
            full: AtomicBool::new(false),
            ended: AtomicBool::new(false),
            pace: Mutex::new(Pace::new(per_second)),
        }
    }

    /// Reads one stream on a thread of its own until it ends or the limit is reached.
    pub(crate) fn read(
        self: &Arc<Self>,
        source: Source,
        stream: impl Read + Send + 'static,
    ) -> io::Result<()> {
        let output = Arc::clone(self);
        let mut state = self.state();
        state.open = state.open.saturating_add(1);
        drop(state);
        std::thread::Builder::new()
            .name("sandbox output".to_owned())
            .spawn(move || output.pump(source, stream))
            .map(drop)
    }

    fn pump(&self, source: Source, mut stream: impl Read) {
        let mut buffer = vec![0; PIECE];
        loop {
            match stream.read(&mut buffer) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Ok(0) | Err(_) => break,
                Ok(length) => {
                    let piece = buffer.get(..length).unwrap_or_default();
                    if !self.add(source, piece) {
                        break;
                    }
                    self.wait_for_pace(length);
                }
            }
        }
        // The stream closes before anyone hears that it ended, so a program that still writes
        // gets an error instead of waiting.
        drop(stream);
        let mut state = self.state();
        state.open = state.open.saturating_sub(1);
        drop(state);
        self.changed.notify_waiters();
    }

    /// Keeps what fits. Returns `false` if it was too much.
    fn add(&self, source: Source, piece: &[u8]) -> bool {
        let mut state = self.state();
        if state.closed {
            return false;
        }
        let left = usize::try_from(self.most.saturating_sub(state.taken)).unwrap_or(usize::MAX);
        let kept = piece.get(..left).unwrap_or(piece);
        state.taken = state.taken.saturating_add(kept.len() as u64);
        match source {
            Source::Stdout => state.stdout.extend_from_slice(kept),
            Source::Stderr => state.stderr.extend_from_slice(kept),
        }
        drop(state);
        self.changed.notify_waiters();
        let fits = kept.len() == piece.len();
        if !fits {
            self.full.store(true, Ordering::Release);
        }
        fits
    }

    fn wait_for_pace(&self, length: usize) {
        let ready = lock(&self.pace).take(length, Instant::now());
        // Once the program is gone, only what the pipe still holds is left.
        while !self.ended.load(Ordering::Acquire) {
            let left = ready.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            std::thread::sleep(left.min(LONGEST_PAUSE));
        }
    }

    pub(crate) fn is_full(&self) -> bool {
        self.full.load(Ordering::Acquire)
    }

    /// Says that every process is gone, and waits a moment for the rest of the output.
    pub(crate) fn finish(&self, patience: Duration) {
        self.ended.store(true, Ordering::Release);
        let end = Instant::now().checked_add(patience);
        while self.state().open > 0 && end.is_some_and(|end| Instant::now() < end) {
            std::thread::sleep(Duration::from_millis(1));
        }
        self.state().closed = true;
        self.changed.notify_waiters();
    }

    /// Everything that nobody has taken.
    pub(crate) fn take_all(&self) -> (Vec<u8>, Vec<u8>) {
        let mut state = self.state();
        (
            std::mem::take(&mut state.stdout),
            std::mem::take(&mut state.stderr),
        )
    }

    /// Waits for the next piece. `None` once both streams have ended.
    pub(crate) async fn next(&self) -> Option<Chunk> {
        loop {
            let changed = self.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            {
                let mut state = self.state();
                for source in [Source::Stdout, Source::Stderr] {
                    let bytes = match source {
                        Source::Stdout => std::mem::take(&mut state.stdout),
                        Source::Stderr => std::mem::take(&mut state.stderr),
                    };
                    if !bytes.is_empty() {
                        return Some(Chunk { source, bytes });
                    }
                }
                if state.closed || state.open == 0 {
                    return None;
                }
            }
            changed.await;
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Spreads bytes over time. One second's worth may come at once.
#[derive(Debug)]
struct Pace {
    per_second: u64,
    paid_until: Option<Instant>,
}

impl Pace {
    const fn new(per_second: u64) -> Self {
        Self {
            per_second,
            paid_until: None,
        }
    }

    /// Counts these bytes and says when the next read may happen.
    fn take(&mut self, bytes: usize, now: Instant) -> Instant {
        let nanos = (bytes as u128)
            .saturating_mul(1_000_000_000)
            .checked_div(u128::from(self.per_second))
            .unwrap_or_default();
        let cost = Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX));
        let from = self.paid_until.map_or(now, |until| until.max(now));
        let until = from.checked_add(cost).unwrap_or(from);
        self.paid_until = Some(until);
        until.checked_sub(Duration::from_secs(1)).unwrap_or(now)
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::{self, Read},
        sync::Arc,
        time::{Duration, Instant},
    };

    use super::{Output, Pace, Source};

    /// Never ends, as a hostile program would.
    struct Endless;

    impl Read for Endless {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            buffer.fill(b'x');
            Ok(buffer.len())
        }
    }

    #[test]
    fn output_stops_exactly_at_the_limit() {
        let output = Arc::new(Output::new(100_000, u64::MAX));
        output.read(Source::Stdout, Endless).unwrap();
        output.read(Source::Stderr, Endless).unwrap();
        output.finish(Duration::from_secs(5));
        assert!(output.is_full());
        let (stdout, stderr) = output.take_all();
        assert_eq!(stdout.len() + stderr.len(), 100_000);
    }

    #[test]
    fn output_of_exactly_the_limit_is_fine() {
        let output = Arc::new(Output::new(5, u64::MAX));
        output.read(Source::Stdout, &b"12345"[..]).unwrap();
        output.finish(Duration::from_secs(5));
        assert!(!output.is_full());
        assert_eq!(output.take_all().0, b"12345");
    }

    #[test]
    fn the_rate_allows_one_second_at_once() {
        let mut pace = Pace::new(1_000);
        let now = Instant::now();
        assert!(pace.take(1_000, now) <= now);
        assert_eq!(pace.take(500, now), now + Duration::from_millis(500));
    }

    #[tokio::test]
    async fn pieces_arrive_while_the_program_runs() {
        let output = Arc::new(Output::new(1_000, u64::MAX));
        let (reader, mut writer) = io::pipe().unwrap();
        output.read(Source::Stdout, reader).unwrap();
        io::Write::write_all(&mut writer, b"one").unwrap();
        assert_eq!(output.next().await.unwrap().bytes, b"one");
        drop(writer);
        assert_eq!(output.next().await, None);
    }
}
