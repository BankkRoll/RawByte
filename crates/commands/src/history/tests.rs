use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use rawbyte_core::{
    Actor, ErrorCode,
    id::{ActionId, FindingId, ProjectId, RunId},
};
use tokio::sync::Notify;

use super::{
    Change, Direction, History, ItemChange, MAX_CHANGES, ReverseError, Reversible, Version,
};
use crate::{BoxFuture, Caller, ObjectId, lock};

/// One stored text whose version is a counter, as a database would do it.
struct Note {
    id: ObjectId,
    state: Mutex<(u64, String, Actor)>,
    failing: AtomicBool,
    slow: Mutex<Option<Arc<Notify>>>,
}

struct Edit {
    note: Arc<Note>,
    actor: Actor,
    before: String,
    after: String,
}

impl Note {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            id: FindingId::new().into(),
            state: Mutex::new((0, "start".to_owned(), Actor::User)),
            failing: AtomicBool::new(false),
            slow: Mutex::default(),
        })
    }

    fn text(&self) -> String {
        lock(&self.state).1.clone()
    }

    fn write(&self, text: &str, actor: &Actor) -> (Version, Version) {
        let mut state = lock(&self.state);
        let before = Version::new(state.0.to_string());
        *state = (state.0.saturating_add(1), text.to_owned(), actor.clone());
        (before, Version::new(state.0.to_string()))
    }

    fn edit(self: &Arc<Self>, history: &History, caller: &Caller, text: &str) -> ActionId {
        let old = self.text();
        let (before, after) = self.write(text, caller.actor());
        let action = ActionId::new();
        let change = Change::new(
            vec![ItemChange {
                item: self.id.clone(),
                before,
                after,
            }],
            Edit {
                note: Arc::clone(self),
                actor: caller.actor().clone(),
                before: old,
                after: text.to_owned(),
            },
        );
        history.push(caller, action, "note.edit", change);
        action
    }
}

impl Reversible for Edit {
    fn apply<'a>(
        &'a self,
        direction: Direction,
        expected: &'a [Version],
    ) -> BoxFuture<'a, Result<Vec<Version>, ReverseError>> {
        Box::pin(async move {
            let slow = lock(&self.note.slow).clone();
            if let Some(slow) = slow {
                slow.notified().await;
            }
            if self.note.failing.load(Ordering::SeqCst) {
                return Err(ReverseError::Failed);
            }
            let (current, by) = {
                let state = lock(&self.note.state);
                (state.0.to_string(), state.2.clone())
            };
            if expected[0].as_str() != current {
                return Err(ReverseError::Conflict {
                    item: self.note.id.clone(),
                    by: Some(by),
                });
            }
            let text = match direction {
                Direction::Undo => &self.before,
                Direction::Redo => &self.after,
            };
            Ok(vec![self.note.write(text, &self.actor).1])
        })
    }
}

fn person(project: ProjectId) -> Caller {
    Caller::new(Actor::User, project)
}

fn agent(project: ProjectId) -> Caller {
    Caller::new(Actor::Agent { run: RunId::new() }, project)
}

async fn step(
    history: &History,
    caller: &Caller,
    direction: Direction,
) -> Result<Vec<ObjectId>, rawbyte_core::CommandError> {
    let selected = history.select(caller, direction, None)?;
    history.apply(caller, direction, selected.action).await
}

#[tokio::test]
async fn several_changes_to_one_item_can_be_walked_back_and_forth() {
    let (history, note) = (History::default(), Note::new());
    let caller = person(ProjectId::new());
    for text in ["one", "two", "three"] {
        note.edit(&history, &caller, text);
    }
    for _ in 0..3 {
        for expected in ["two", "one", "start"] {
            step(&history, &caller, Direction::Undo).await.unwrap();
            assert_eq!(note.text(), expected);
        }
        let error = step(&history, &caller, Direction::Undo).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound);
        for expected in ["one", "two", "three"] {
            step(&history, &caller, Direction::Redo).await.unwrap();
            assert_eq!(note.text(), expected);
        }
        assert!(step(&history, &caller, Direction::Redo).await.is_err());
    }
}

#[tokio::test]
async fn another_actors_work_is_never_overwritten() {
    let (history, note, other) = (History::default(), Note::new(), Note::new());
    let project = ProjectId::new();
    let (user, bot) = (person(project), agent(project));
    other.edit(&history, &bot, "older");
    let action = note.edit(&history, &bot, "by the agent");
    note.edit(&history, &user, "by the person");

    let error = step(&history, &bot, Direction::Undo).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert!(error.reason.contains("A person changed"), "{error}");
    assert_eq!(note.text(), "by the person");

    // The next undo reaches the older change instead of failing for ever.
    step(&history, &bot, Direction::Undo).await.unwrap();
    assert_eq!(other.text(), "start");

    // After the person's change is gone, the named one works again.
    step(&history, &user, Direction::Undo).await.unwrap();
    history.apply(&user, Direction::Undo, action).await.unwrap();
    assert_eq!(note.text(), "start");
}

#[tokio::test]
async fn redo_conflicts_too() {
    let (history, note) = (History::default(), Note::new());
    let caller = person(ProjectId::new());
    note.edit(&history, &caller, "one");
    step(&history, &caller, Direction::Undo).await.unwrap();
    note.write("outside", &Actor::Script { name: "s".into() });
    let error = step(&history, &caller, Direction::Redo).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert!(error.reason.contains("A script"));
    assert_eq!(note.text(), "outside");
}

#[tokio::test]
async fn an_agent_cannot_undo_what_others_did() {
    let (history, note) = (History::default(), Note::new());
    let project = ProjectId::new();
    let (user, bot) = (person(project), agent(project));
    let by_user = note.edit(&history, &user, "by the person");
    let missing = history
        .apply(&bot, Direction::Undo, ActionId::new())
        .await
        .unwrap_err();
    assert_eq!(missing.code, ErrorCode::NotFound);
    for caller in [&bot, &agent(project), &person(ProjectId::new())] {
        assert_eq!(
            history.apply(caller, Direction::Undo, by_user).await,
            Err(missing.clone())
        );
    }
    let by_bot = note.edit(&history, &bot, "by the agent");
    history.apply(&user, Direction::Undo, by_bot).await.unwrap();
    assert_eq!(note.text(), "by the person");
    // The person undid it, so the person can bring it back and the agent cannot.
    assert!(step(&history, &bot, Direction::Redo).await.is_err());
    step(&history, &user, Direction::Redo).await.unwrap();
    assert_eq!(note.text(), "by the agent");
}

#[tokio::test]
async fn a_new_change_ends_redo() {
    let (history, note) = (History::default(), Note::new());
    let caller = person(ProjectId::new());
    note.edit(&history, &caller, "one");
    step(&history, &caller, Direction::Undo).await.unwrap();
    note.edit(&history, &caller, "two");
    let error = step(&history, &caller, Direction::Redo).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
}

#[tokio::test]
async fn a_failed_or_dropped_undo_can_be_tried_again() {
    let (history, note) = (History::default(), Note::new());
    let caller = person(ProjectId::new());
    let action = note.edit(&history, &caller, "one");

    note.failing.store(true, Ordering::SeqCst);
    let error = step(&history, &caller, Direction::Undo).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Internal);
    note.failing.store(false, Ordering::SeqCst);

    *lock(&note.slow) = Some(Arc::new(Notify::new()));
    {
        let mut running = Box::pin(history.apply(&caller, Direction::Undo, action));
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(10), &mut running)
                .await
                .is_err()
        );
        let second = history.apply(&caller, Direction::Undo, action).await;
        assert_eq!(second.unwrap_err().code, ErrorCode::Conflict);
    }
    *lock(&note.slow) = None;
    step(&history, &caller, Direction::Undo).await.unwrap();
    assert_eq!(note.text(), "start");
}

#[tokio::test]
async fn history_is_bounded_per_actor_and_ends_with_the_project() {
    let (history, note) = (History::default(), Note::new());
    let project = ProjectId::new();
    let (user, bot) = (person(project), agent(project));
    note.edit(&history, &user, "by the person");
    for _ in 0..=MAX_CHANGES {
        note.edit(&history, &bot, "again");
    }
    let count = |caller: &Caller| {
        lock(&history.0)[&project]
            .entries
            .iter()
            .filter(|entry| &entry.actor == caller.actor())
            .count()
    };
    assert_eq!(count(&bot), MAX_CHANGES);
    assert_eq!(count(&user), 1);
    history.close_project(project);
    assert!(step(&history, &user, Direction::Undo).await.is_err());
}
