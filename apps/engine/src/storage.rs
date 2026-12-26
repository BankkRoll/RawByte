//! One open project on its own threads.
//!
//! The database has one writer, which stays on one thread and takes work from a bounded queue.
//! Between two pieces of work it updates the search index in small steps. Reading happens on a
//! few separate connections, so a long search never delays capture.

use std::{
    sync::{Arc, Mutex, PoisonError},
    thread,
};

use rawbyte_core::{CommandError, ErrorCode, id::ProjectId};
use rawbyte_store::{Project, Reader, StoreError};
use thiserror::Error;
use tokio::sync::{
    Semaphore,
    mpsc::{self, error::TryRecvError},
    oneshot,
};

use crate::log::Log;

/// Changes that wait for the writer. More callers than this wait in turn.
const QUEUE: usize = 64;
const READERS: usize = 4;
const READERS_U32: u32 = 4;
/// Exchanges indexed before the writer looks for other work again.
const INDEX_STEP: u32 = 50;

#[derive(Debug, Error)]
pub(crate) enum StorageError {
    /// The project was closed, or its thread ended after a bug.
    #[error("the project is closed")]
    Closed,
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl From<&StorageError> for CommandError {
    fn from(error: &StorageError) -> Self {
        match error {
            StorageError::Closed => {
                Self::before_send(ErrorCode::Conflict, "The project was closed.")
            }
            StorageError::Store(error) => explain(error),
        }
    }
}

/// Turns a storage failure into a reply that also says what a person can do about it.
pub(crate) fn explain(error: &StoreError) -> CommandError {
    let reply = CommandError::from(error);
    match next_step(error) {
        Some(next) => reply.with_next(next),
        None => reply,
    }
}

fn next_step(error: &StoreError) -> Option<&'static str> {
    if error.is_storage_full() {
        return Some("Free some space on the disk and try again.");
    }
    Some(match error {
        StoreError::InUse => "Close the other Rawbyte that uses it, and then try again.",
        StoreError::Busy => "Wait a moment and try again.",
        StoreError::Archived => "Unarchive the project first.",
        StoreError::NewerFormat { .. } => "Update Rawbyte. The project was not changed.",
        StoreError::InvalidName(_) => "Choose another name.",
        StoreError::ReadOnly(_) => "Allow Rawbyte to write to the projects folder.",
        StoreError::UnsafeLink(_) => "Put the real file or folder in the place of the link.",
        StoreError::Io { .. } => {
            "Check that the disk is connected and that Rawbyte may use the projects folder."
        }
        StoreError::Database(_)
        | StoreError::Damaged(_)
        | StoreError::NotAProject(_)
        | StoreError::MigrationFailed { .. } => {
            "Keep its folder, and use a copy or a backup of the project if there is one."
        }
        _ => return None,
    })
}

type Opened = Result<(ProjectId, Vec<Reader>), StoreError>;
type Work = Box<dyn FnOnce(&mut Project, &Reader) + Send>;

enum Message {
    Work(Work),
    Close(oneshot::Sender<Result<(), StoreError>>),
}

pub(crate) struct Storage {
    id: ProjectId,
    queue: mpsc::Sender<Message>,
    readers: Arc<Mutex<Vec<Reader>>>,
    free: Arc<Semaphore>,
}

impl Storage {
    /// Opens a project on a new thread. It blocks until the project is open.
    pub(crate) fn start(
        open: impl FnOnce() -> Result<Project, StoreError> + Send + 'static,
        log: Arc<Log>,
    ) -> Result<Self, StorageError> {
        let (queue, waiting) = mpsc::channel(QUEUE);
        let (opened, result) = oneshot::channel::<Opened>();
        thread::Builder::new()
            .name("storage".to_owned())
            .spawn(move || {
                let connect = || {
                    let project = open()?;
                    let own = project.reader()?;
                    let readers = (0..READERS)
                        .map(|_| project.reader())
                        .collect::<Result<Vec<_>, _>>()?;
                    Ok((project, own, readers))
                };
                match connect() {
                    Err(error) => {
                        let _ = opened.send(Err(error));
                    }
                    Ok((project, own, readers)) => {
                        if opened.send(Ok((project.id(), readers))).is_ok() {
                            serve(project, own, waiting, &log);
                        }
                    }
                }
            })
            .map_err(|_| StorageError::Closed)?;
        let (id, readers) = result.blocking_recv().map_err(|_| StorageError::Closed)??;
        Ok(Self {
            id,
            queue,
            readers: Arc::new(Mutex::new(readers)),
            free: Arc::new(Semaphore::new(READERS)),
        })
    }

    pub(crate) const fn id(&self) -> ProjectId {
        self.id
    }

    /// Runs a change on the writer's thread. The reader sees everything that is already saved, so
    /// a check and the change after it are one step for every other caller.
    ///
    /// Work that has started finishes even when the caller stops waiting.
    pub(crate) async fn write<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Project, &Reader) -> Result<T, StoreError> + Send + 'static,
    ) -> Result<T, StorageError> {
        let (done, result) = oneshot::channel();
        self.queue
            .send(Message::Work(boxed(work, done)))
            .await
            .map_err(|_| StorageError::Closed)?;
        Ok(result.await.map_err(|_| StorageError::Closed)??)
    }

    /// Like [`Storage::write`] for a thread that may block.
    pub(crate) fn write_blocking<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Project, &Reader) -> Result<T, StoreError> + Send + 'static,
    ) -> Result<T, StorageError> {
        let (done, result) = oneshot::channel();
        self.queue
            .blocking_send(Message::Work(boxed(work, done)))
            .map_err(|_| StorageError::Closed)?;
        Ok(result.blocking_recv().map_err(|_| StorageError::Closed)??)
    }

    /// Reads on a separate connection.
    pub(crate) async fn read<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Reader) -> Result<T, StoreError> + Send + 'static,
    ) -> Result<T, StorageError> {
        let permit = Arc::clone(&self.free)
            .acquire_owned()
            .await
            .map_err(|_| StorageError::Closed)?;
        let readers = Arc::clone(&self.readers);
        let task = tokio::task::spawn_blocking(move || {
            let lock = || readers.lock().unwrap_or_else(PoisonError::into_inner);
            let reader = lock().pop().ok_or(StorageError::Closed)?;
            let result = work(&reader);
            lock().push(reader);
            // Held until the connection is back, also when nobody waits for the result any more.
            drop(permit);
            Ok(result?)
        });
        task.await.map_err(|_| StorageError::Closed)?
    }

    /// Waits for everything that runs, then closes the project's files. Later calls fail.
    pub(crate) async fn close(&self) -> Result<(), StorageError> {
        if let Ok(all) = self.free.acquire_many(READERS_U32).await {
            all.forget();
        }
        self.free.close();
        self.readers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        let (done, result) = oneshot::channel();
        self.queue
            .send(Message::Close(done))
            .await
            .map_err(|_| StorageError::Closed)?;
        Ok(result.await.map_err(|_| StorageError::Closed)??)
    }
}

fn boxed<T: Send + 'static>(
    work: impl FnOnce(&mut Project, &Reader) -> Result<T, StoreError> + Send + 'static,
    done: oneshot::Sender<Result<T, StoreError>>,
) -> Work {
    Box::new(move |project, reader| {
        // The caller may have stopped waiting. The change stays, and its result has no reader.
        let _ = done.send(work(project, reader));
    })
}

fn serve(mut project: Project, own: Reader, mut queue: mpsc::Receiver<Message>, log: &Log) {
    let mut is_behind = true;
    loop {
        let message = if is_behind {
            match queue.try_recv() {
                Ok(message) => Some(message),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => return,
            }
        } else {
            match queue.blocking_recv() {
                Some(message) => Some(message),
                None => return,
            }
        };
        match message {
            Some(Message::Work(work)) => {
                work(&mut project, &own);
                is_behind = true;
            }
            Some(Message::Close(done)) => {
                drop(own);
                let _ = done.send(project.close());
                return;
            }
            // A failure is tried again after the next change. Search stays complete without the
            // index and only gets slower.
            None => {
                is_behind = project
                    .index_some(INDEX_STEP)
                    .inspect_err(|error| log.write("indexing failed", error))
                    .is_ok_and(|status| !status.is_current());
            }
        }
    }
}
