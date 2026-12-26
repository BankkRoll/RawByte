//! Bytes that stay in memory for a short time between two calls: a large input that arrives in
//! pieces, and the outputs of a run that are read in ranges.
//!
//! SECURITY: the outputs can come from a key, so nothing here is ever written to the disk, and
//! memory is cleared when an entry goes. An entry belongs to the caller that made it.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use rawbyte_commands::Caller;
use rawbyte_core::{Actor, CommandError, ErrorCode, id::ProjectId};
use rawbyte_transform::StepOutput;
use tokio::time::Instant;
use zeroize::Zeroizing;

/// Largest input of a run.
pub(crate) const MAX_INPUT: usize = 16 * 1024 * 1024;
/// How long an entry stays after its last use.
const LIFETIME: Duration = Duration::from_mins(10);
/// Time between two looks for old entries.
const SWEEP: Duration = Duration::from_mins(2);
/// Entries of one caller. The oldest goes when there are more.
const MOST_PER_CALLER: usize = 4;
/// Everything that is held for all callers together.
const MOST_BYTES: usize = 128 * 1024 * 1024;

#[derive(Clone)]
enum Content {
    Input(Arc<Zeroizing<Vec<u8>>>),
    Run(Arc<Vec<StepOutput>>, usize),
}

impl Content {
    fn size(&self) -> usize {
        match self {
            Self::Input(bytes) => bytes.len(),
            Self::Run(_, size) => *size,
        }
    }
}

struct Entry {
    actor: Actor,
    project: ProjectId,
    used: Instant,
    content: Content,
}

impl Entry {
    fn is_of(&self, caller: &Caller) -> bool {
        self.actor == *caller.actor() && self.project == caller.project()
    }
}

#[derive(Default)]
struct Shelf {
    /// The highest number that was given out.
    last: u64,
    entries: BTreeMap<u64, Entry>,
}

impl Shelf {
    fn drop_old(&mut self) {
        self.entries
            .retain(|_, entry| entry.used.elapsed() < LIFETIME);
    }

    fn oldest(&self, is_wanted: impl Fn(&Entry) -> bool) -> Option<u64> {
        self.entries
            .iter()
            .filter(|(_, entry)| is_wanted(entry))
            .min_by_key(|(_, entry)| entry.used)
            .map(|(id, _)| *id)
    }

    fn add(&mut self, caller: &Caller, content: Content) -> u64 {
        self.last = self.last.saturating_add(1);
        let entry = Entry {
            actor: caller.actor().clone(),
            project: caller.project(),
            used: Instant::now(),
            content,
        };
        self.entries.insert(self.last, entry);
        let own = |shelf: &Self| {
            let entries = shelf.entries.values();
            entries.filter(|entry| entry.is_of(caller)).count()
        };
        while own(self) > MOST_PER_CALLER {
            match self.oldest(|entry| entry.is_of(caller)) {
                Some(id) => self.entries.remove(&id),
                None => break,
            };
        }
        self.make_room();
        self.last
    }

    fn make_room(&mut self) {
        let held = |shelf: &Self| {
            let sizes = shelf.entries.values().map(|entry| entry.content.size());
            sizes.fold(0, usize::saturating_add)
        };
        while held(self) > MOST_BYTES {
            match self.oldest(|_| true) {
                Some(id) => self.entries.remove(&id),
                None => break,
            };
        }
    }

    fn find(&mut self, caller: &Caller, id: u64) -> Result<&mut Entry, CommandError> {
        self.drop_old();
        let entry = self.entries.get_mut(&id);
        let entry = entry.filter(|entry| entry.is_of(caller)).ok_or_else(gone)?;
        entry.used = Instant::now();
        Ok(entry)
    }
}

fn gone() -> CommandError {
    CommandError::before_send(ErrorCode::NotFound, "These bytes are no longer held.")
        .with_next("Run the transforms again.")
}

fn too_large() -> CommandError {
    CommandError::before_send(
        ErrorCode::TooLarge,
        format!("The content is larger than {MAX_INPUT} bytes."),
    )
}

/// Everything that is held.
#[derive(Default)]
pub(crate) struct Kept(Mutex<Shelf>);

impl Kept {
    fn shelf(&self) -> MutexGuard<'_, Shelf> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Adds a piece to an input, or starts one. `at` is the size that the caller knows, so that a
    /// piece that is sent twice is refused. Returns the entry and its new size.
    pub(crate) fn add_piece(
        &self,
        caller: &Caller,
        id: Option<u64>,
        at: u64,
        piece: Vec<u8>,
    ) -> Result<(u64, usize), CommandError> {
        let mut entries = self.shelf();
        let wrong_place = || {
            CommandError::before_send(
                ErrorCode::Conflict,
                "This piece does not follow the last one.",
            )
        };
        let Some(id) = id else {
            entries.drop_old();
            if at != 0 {
                return Err(wrong_place());
            }
            let size = piece.len();
            if size > MAX_INPUT {
                return Err(too_large());
            }
            let content = Content::Input(Arc::new(Zeroizing::new(piece)));
            return Ok((entries.add(caller, content), size));
        };
        let Content::Input(bytes) = &mut entries.find(caller, id)?.content else {
            return Err(gone());
        };
        if u64::try_from(bytes.len()) != Ok(at) {
            return Err(wrong_place());
        }
        if bytes.len().saturating_add(piece.len()) > MAX_INPUT {
            return Err(too_large());
        }
        let bytes = Arc::make_mut(bytes);
        bytes.extend_from_slice(&Zeroizing::new(piece));
        let size = bytes.len();
        entries.make_room();
        Ok((id, size))
    }

    pub(crate) fn input(
        &self,
        caller: &Caller,
        id: u64,
    ) -> Result<Arc<Zeroizing<Vec<u8>>>, CommandError> {
        match &self.shelf().find(caller, id)?.content {
            Content::Input(bytes) => Ok(Arc::clone(bytes)),
            Content::Run(..) => Err(gone()),
        }
    }

    /// Holds the outputs of a run. Returns nothing when they are too large to hold.
    pub(crate) fn add_run(&self, caller: &Caller, outputs: Vec<StepOutput>) -> Option<u64> {
        let size = outputs
            .iter()
            .fold(0, |sum: usize, output| sum.saturating_add(output.size()));
        if size > MOST_BYTES {
            return None;
        }
        let mut entries = self.shelf();
        entries.drop_old();
        Some(entries.add(caller, Content::Run(Arc::new(outputs), size)))
    }

    pub(crate) fn run(
        &self,
        caller: &Caller,
        id: u64,
    ) -> Result<Arc<Vec<StepOutput>>, CommandError> {
        match &self.shelf().find(caller, id)?.content {
            Content::Run(outputs, _) => Ok(Arc::clone(outputs)),
            Content::Input(_) => Err(gone()),
        }
    }

    /// Clears everything of a project.
    pub(crate) fn close_project(&self, project: ProjectId) {
        self.shelf()
            .entries
            .retain(|_, entry| entry.project != project);
    }

    /// Clears old entries until the engine ends. Without it, the last ones would stay for as long
    /// as nobody uses the Decoder.
    pub(crate) async fn expire(&self) {
        loop {
            tokio::time::sleep(SWEEP).await;
            self.shelf().drop_old();
        }
    }
}

#[cfg(test)]
mod tests {
    use rawbyte_commands::Caller;
    use rawbyte_core::{
        Actor, ErrorCode,
        id::{ProjectId, RunId},
    };

    use super::{Kept, LIFETIME, MAX_INPUT, MOST_PER_CALLER};

    fn person() -> Caller {
        Caller::new(Actor::User, ProjectId::new())
    }

    #[test]
    fn pieces_form_one_input_and_no_piece_counts_twice() {
        let (kept, caller) = (Kept::default(), person());
        let (id, size) = kept.add_piece(&caller, None, 0, b"ab".to_vec()).unwrap();
        assert_eq!(size, 2);
        kept.add_piece(&caller, Some(id), 2, b"cd".to_vec())
            .unwrap();
        let twice = kept.add_piece(&caller, Some(id), 2, b"cd".to_vec());
        assert_eq!(twice.unwrap_err().code, ErrorCode::Conflict);
        assert_eq!(***kept.input(&caller, id).unwrap(), *b"abcd");

        let much = vec![0; MAX_INPUT - 3];
        let error = kept.add_piece(&caller, Some(id), 4, much).unwrap_err();
        assert_eq!(error.code, ErrorCode::TooLarge);
        assert_eq!(kept.input(&caller, id).unwrap().len(), 4);
    }

    #[test]
    fn only_the_same_caller_in_the_same_project_reads_it() {
        let (kept, caller) = (Kept::default(), person());
        let (id, _) = kept.add_piece(&caller, None, 0, b"ab".to_vec()).unwrap();
        let agent = Caller::new(Actor::Agent { run: RunId::new() }, caller.project());
        for other in [person(), agent] {
            let error = kept.input(&other, id).unwrap_err();
            assert_eq!(error.code, ErrorCode::NotFound);
        }
        kept.close_project(caller.project());
        assert!(kept.input(&caller, id).is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn nothing_stays_for_long() {
        let (kept, caller) = (Kept::default(), person());
        let first = kept.add_run(&caller, Vec::new()).unwrap();
        for _ in 0..MOST_PER_CALLER {
            kept.add_run(&caller, Vec::new()).unwrap();
        }
        assert!(kept.run(&caller, first).is_err(), "the oldest one goes");
        assert_eq!(kept.shelf().entries.len(), MOST_PER_CALLER);

        let expiring = tokio::time::timeout(LIFETIME * 2, kept.expire());
        assert!(expiring.await.is_err());
        assert!(kept.shelf().entries.is_empty());
    }
}
