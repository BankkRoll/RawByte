//! An open project: the one writer, and any number of readers.

use std::{path::Path, sync::Arc, time::Duration};

use rawbyte_core::{
    Actor, Timestamp,
    id::{EvidenceId, ExchangeId, ProjectId, StreamId},
};
use rusqlite::{Connection, Transaction, params};

use crate::{
    activity::{self, ActivityEntry},
    bodies::{Bodies, BodyHash, Removal},
    database::{self, Access},
    disk::{Disk, Kind, ProjectLock, SystemDisk},
    error::{Result, StoreError},
    evidence,
    exchange::{
        self, Completion, Exchange, LabelKind, NewExchange, Side, actor_text, check_text, to_u64,
    },
    index::{self, IndexStatus},
    manifest::Manifest,
    message::{Message, StoredMessage},
    migrate,
    place::{Layout, check_name, create_free_folder, folder_name},
    schema::{self, MIGRATIONS, Migration},
    search::{Current, FirstLook},
    stream::{self, MAX_INLINE_BYTES, NewStream, NewStreamMessage, Stream, StreamMessage},
};

/// How many rows one cleanup transaction removes before others may continue.
const ROWS_TOGETHER: usize = 2000;

/// Chooses bodies without a message.
const UNUSED: &str = "NOT EXISTS (SELECT 1 FROM messages WHERE body = b.hash)
    AND NOT EXISTS (SELECT 1 FROM stream_messages WHERE body = b.hash)";

/// How many body files one cleanup step removes before others may continue.
const REMOVED_TOGETHER: usize = 64;

/// How many steps of the database pass between two checks for a cancelled search.
const STEPS_BETWEEN_CHECKS: i32 = 10_000;

/// An open project. It is the only writer, and holds the project's lock until it and everything it
/// handed out are dropped.
///
/// Every method that returns `Ok` after a change has made that change durable.
#[derive(Debug)]
pub struct Project {
    pub(crate) connection: Connection,
    pub(crate) bodies: Bodies,
    pub(crate) manifest: Manifest,
    migrations: &'static [Migration],
}

impl Project {
    /// Creates a project in a new folder inside `parent`.
    ///
    /// The folder name is made from `name` and is safe on every system. See
    /// [`Project::folder`] for the result.
    pub fn create(parent: &Path, name: &str) -> Result<Self> {
        Self::create_on(parent, name, &(Arc::new(SystemDisk) as Arc<dyn Disk>))
    }

    pub(crate) fn create_on(parent: &Path, name: &str, disk: &Arc<dyn Disk>) -> Result<Self> {
        let manifest = Manifest::new(name)?;
        let root = create_free_folder(&**disk, parent, &folder_name(name))?;
        let layout = Layout::existing(&root)?;
        let result = Self::fill(layout, disk, manifest);
        if result.is_err() {
            // The folder was created a moment ago and holds nothing of value.
            let _ = disk.remove_folder(&root);
        }
        result
    }

    fn fill(layout: Layout, disk: &Arc<dyn Disk>, manifest: Manifest) -> Result<Self> {
        let lock = ProjectLock::acquire(&layout.lock())?;
        for folder in layout.folders() {
            disk.create_folder(&folder)
                .map_err(StoreError::io("create", &folder))?;
        }
        let mut connection = database::open(&layout.database(), Access::Create)?;
        database::initialize(&mut connection, MIGRATIONS)?;
        // The manifest comes last, because a folder without one is not a project.
        manifest.write(&layout, &**disk)?;
        Ok(Self {
            connection,
            bodies: Bodies::new(layout, Arc::clone(disk), Some(lock)),
            manifest,
            migrations: MIGRATIONS,
        })
    }

    /// Opens a project, updating an older format after making a backup.
    ///
    /// Fails without changing anything when the project is newer, archived, in use or unsafe.
    pub fn open(folder: &Path) -> Result<Self> {
        Self::open_on(folder, Arc::new(SystemDisk), MIGRATIONS)
    }

    pub(crate) fn open_on(
        folder: &Path,
        disk: Arc<dyn Disk>,
        migrations: &'static [Migration],
    ) -> Result<Self> {
        let layout = Layout::existing(folder)?;
        let supported = migrate::newest(migrations);
        if Manifest::read_up_to(&layout, &*disk, supported)?
            .archived
            .is_some()
        {
            return Err(StoreError::Archived);
        }
        layout.check_links(&*disk)?;
        let lock = ProjectLock::acquire(&layout.lock())?;
        // Another engine may have changed it before the lock was taken.
        let manifest = Manifest::read_up_to(&layout, &*disk, supported)?;
        if manifest.archived.is_some() {
            return Err(StoreError::Archived);
        }
        prepare_folders(&layout, &*disk)?;
        Self::connect(Bodies::new(layout, disk, Some(lock)), manifest, migrations)
    }

    fn connect(
        bodies: Bodies,
        mut manifest: Manifest,
        migrations: &'static [Migration],
    ) -> Result<Self> {
        let connection =
            migrate::open_current(bodies.layout(), &**bodies.disk(), &mut manifest, migrations)?;
        Ok(Self {
            connection,
            bodies,
            manifest,
            migrations,
        })
    }

    /// Stable identifier.
    pub const fn id(&self) -> ProjectId {
        self.manifest.id
    }

    /// Name shown to people.
    pub fn name(&self) -> &str {
        &self.manifest.name
    }

    /// Where the project is stored.
    pub fn folder(&self) -> &Path {
        self.bodies.layout().root()
    }

    /// Changes the name. The folder keeps its name, because other programs may refer to it.
    pub fn rename(&mut self, name: &str) -> Result<()> {
        check_name(name)?;
        let mut manifest = self.manifest.clone();
        name.clone_into(&mut manifest.name);
        manifest.changed = Timestamp::now();
        manifest.write(self.bodies.layout(), &**self.bodies.disk())?;
        self.manifest = manifest;
        Ok(())
    }

    /// The body files, for storing messages from any thread.
    pub fn bodies(&self) -> Bodies {
        self.bodies.clone()
    }

    /// Opens another connection for reading. It can move to another thread, and never waits for
    /// the writer.
    pub fn reader(&self) -> Result<Reader> {
        let mut connection = database::open(&self.bodies.layout().database(), Access::Read)?;
        let current = Current::default();
        let asked = current.clone();
        connection.progress_handler(STEPS_BETWEEN_CHECKS, Some(move || asked.is_cancelled()))?;
        Ok(Reader {
            connection,
            bodies: self.bodies.clone(),
            current,
            first_look: FirstLook::default(),
        })
    }

    /// Empties the write-ahead log and closes the project.
    pub fn close(self) -> Result<()> {
        self.bodies.disconnect();
        self.connection.close().map_err(|(_, error)| error.into())
    }

    /// Runs a change in one transaction. After an error nothing of it remains.
    pub(crate) fn change<T>(
        &mut self,
        change: impl FnOnce(&Transaction<'_>) -> Result<T>,
    ) -> Result<T> {
        let transaction = self
            .connection
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let result = change(&transaction)?;
        transaction.commit()?;
        Ok(result)
    }

    // Capture

    /// Stores an exchange.
    pub fn add_exchange(&mut self, exchange: &NewExchange, actor: &Actor) -> Result<ExchangeId> {
        let id = ExchangeId::new();
        let actor = actor_text(actor)?;
        self.change(|transaction| exchange::insert(transaction, id, exchange, &actor))?;
        Ok(id)
    }

    /// Stores several exchanges together, which is much faster than one by one. Either all of them
    /// are stored or none.
    pub fn add_exchanges(
        &mut self,
        exchanges: &[NewExchange],
        actor: &Actor,
    ) -> Result<Vec<ExchangeId>> {
        let actor = actor_text(actor)?;
        self.change(|transaction| {
            exchanges
                .iter()
                .map(|exchange| {
                    let id = ExchangeId::new();
                    exchange::insert(transaction, id, exchange, &actor)?;
                    Ok(id)
                })
                .collect()
        })
    }

    /// Adds the response to an exchange that was stored without one. It can be set only once.
    pub fn set_response(
        &mut self,
        id: ExchangeId,
        response: &StoredMessage,
        duration: Option<Duration>,
        actor: &Actor,
    ) -> Result<()> {
        let actor = actor_text(actor)?;
        self.change(|transaction| {
            let seq = exchange::find(transaction, id)?;
            exchange::insert_response(transaction, seq, response, duration, &actor)
        })
    }

    /// Adds what became known after an exchange was stored: its response, how it was carried, and
    /// the versions that were changed on the way. Either all of it is stored or nothing. Each
    /// message can be set only once.
    pub fn complete_exchange(
        &mut self,
        id: ExchangeId,
        completion: &Completion,
        actor: &Actor,
    ) -> Result<()> {
        let actor = actor_text(actor)?;
        self.change(|transaction| {
            let seq = exchange::find(transaction, id)?;
            exchange::complete(transaction, seq, completion, &actor)
        })
    }

    /// Stores a new stream.
    pub fn add_stream(&mut self, stream: &NewStream, actor: &Actor) -> Result<StreamId> {
        let actor = actor_text(actor)?;
        self.change(|transaction| stream::insert(transaction, stream, &actor))
    }

    /// Adds one message to the end of a stream and returns its position.
    pub fn add_stream_message(
        &mut self,
        stream: StreamId,
        message: &NewStreamMessage<'_>,
        actor: &Actor,
    ) -> Result<u64> {
        let kept = message
            .limit
            .and_then(|limit| usize::try_from(limit).ok())
            .and_then(|limit| message.bytes.get(..limit))
            .unwrap_or(message.bytes);
        // The stored body protects its file until the database refers to it.
        let stored = if kept.len() > MAX_INLINE_BYTES {
            let mut writer = self.bodies.writer();
            writer.write(kept)?;
            writer.finish()?
        } else {
            None
        };
        let actor = actor_text(actor)?;
        self.change(|transaction| {
            stream::insert_message(transaction, stream, message, kept, stored.as_ref(), &actor)
        })
    }

    /// Marks a stream as closed.
    pub fn close_stream(&mut self, stream: StreamId, actor: &Actor) -> Result<()> {
        let actor = actor_text(actor)?;
        self.change(|transaction| stream::close(transaction, stream, &actor))
    }

    // Review

    /// Adds a label. Adding the same one again changes nothing.
    pub fn add_label(
        &mut self,
        id: ExchangeId,
        kind: LabelKind,
        value: &str,
        actor: &Actor,
    ) -> Result<()> {
        check_text("the label", value)?;
        let actor = actor_text(actor)?;
        self.change(|transaction| {
            let seq = exchange::find(transaction, id)?;
            let now = Timestamp::now().as_millis();
            let added = transaction
                .prepare_cached(
                    "INSERT INTO labels (exchange, field, value, created, changed, actor)
                     VALUES (?1, ?2, ?3, ?4, ?4, ?5)
                     ON CONFLICT (exchange, field, value) DO NOTHING",
                )?
                .execute(params![seq, kind.name(), value, now, actor])?;
            if added > 0 {
                exchange::touch(transaction, seq, now, &actor)?;
                exchange::queue(transaction, seq)?;
            }
            Ok(())
        })
    }

    /// Removes a label. Removing one that is not there changes nothing.
    pub fn remove_label(
        &mut self,
        id: ExchangeId,
        kind: LabelKind,
        value: &str,
        actor: &Actor,
    ) -> Result<()> {
        let actor = actor_text(actor)?;
        self.change(|transaction| {
            let seq = exchange::find(transaction, id)?;
            let removed = transaction
                .prepare_cached(
                    "DELETE FROM labels WHERE exchange = ?1 AND field = ?2 AND value = ?3",
                )?
                .execute(params![seq, kind.name(), value])?;
            if removed > 0 {
                exchange::touch(transaction, seq, Timestamp::now().as_millis(), &actor)?;
                exchange::queue(transaction, seq)?;
            }
            Ok(())
        })
    }

    /// Sets or clears the color mark.
    pub fn set_color(&mut self, id: ExchangeId, color: Option<&str>, actor: &Actor) -> Result<()> {
        check_text("the color", color.unwrap_or_default())?;
        let actor = actor_text(actor)?;
        self.change(|transaction| {
            let seq = exchange::find(transaction, id)?;
            transaction
                .prepare_cached("UPDATE exchanges SET color = ?2 WHERE seq = ?1")?
                .execute(params![seq, color])?;
            exchange::touch(transaction, seq, Timestamp::now().as_millis(), &actor)
        })
    }

    /// Pins an exchange as evidence. While it is pinned, no cleanup can remove it.
    pub fn pin_evidence(
        &mut self,
        id: ExchangeId,
        note: &str,
        actor: &Actor,
    ) -> Result<EvidenceId> {
        check_text("the note", note)?;
        let actor = actor_text(actor)?;
        self.change(|transaction| {
            let seq = exchange::find(transaction, id)?;
            evidence::insert(transaction, seq, note, &actor)
        })
    }

    /// Unpins evidence. The exchange itself stays.
    pub fn unpin_evidence(&mut self, id: EvidenceId) -> Result<()> {
        self.change(|transaction| evidence::remove(transaction, id))
    }

    // Activity

    /// Adds an entry to the activity record. It must follow the last one.
    pub fn append_activity(&mut self, entry: &ActivityEntry) -> Result<()> {
        self.change(|transaction| activity::append(transaction, entry))
    }

    // Index

    /// Indexes up to `limit` waiting exchanges and returns what is left.
    ///
    /// Capture never waits for this. The engine calls it with a small limit whenever it is idle.
    pub fn index_some(&mut self, limit: u32) -> Result<IndexStatus> {
        index::run(&mut self.connection, &self.bodies, limit)?;
        index::status(&self.connection)
    }

    /// Discards the search index and queues every exchange again. Search keeps giving complete
    /// results meanwhile, only slower.
    pub fn rebuild_index(&mut self) -> Result<IndexStatus> {
        self.change(index::clear)?;
        index::status(&self.connection)
    }

    // Body files

    /// Removes bodies that nothing refers to, and returns the space that was freed.
    ///
    /// Bodies of a running capture are kept. Fails with [`StoreError::Busy`] while a snapshot or
    /// copy is being made.
    pub fn remove_unused_bodies(&mut self) -> Result<Removal> {
        let mut total = self.remove_small_bodies()?;
        total.add(self.remove_unused_files()?);
        Ok(total)
    }

    /// Removes small bodies that nothing refers to. A capture carries their content with it and a
    /// snapshot has its own, so neither has to be asked.
    pub(crate) fn remove_small_bodies(&mut self) -> Result<Removal> {
        let unused: Vec<(i64, i64)> = self
            .connection
            .prepare(&format!(
                "SELECT id, length(content) FROM bodies b WHERE content IS NOT NULL AND {UNUSED}"
            ))?
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut total = Removal::default();
        for part in unused.chunks(ROWS_TOGETHER) {
            self.change(|transaction| {
                let mut remove = transaction.prepare_cached("DELETE FROM bodies WHERE id = ?1")?;
                for (id, size) in part {
                    remove.execute([id])?;
                    total.add(Removal {
                        bodies: 1,
                        bytes: to_u64(*size),
                    });
                }
                Ok(())
            })?;
        }
        Ok(total)
    }

    pub(crate) fn remove_unused_files(&mut self) -> Result<Removal> {
        let mut candidates = self.unused_files()?;
        let known = {
            let mut statement = self
                .connection
                .prepare("SELECT 1 FROM bodies WHERE hash = ?1")?;
            let mut strays = Vec::new();
            for hash in self.bodies.files()? {
                if !statement.exists([hash.as_bytes()])? {
                    strays.push(hash);
                }
            }
            strays
        };
        candidates.extend(known);
        let mut total = Removal::default();
        for part in candidates.chunks(REMOVED_TOGETHER) {
            let bodies = self.bodies.clone();
            let removal = bodies.remove(part, |free| {
                // Opened only here, where no new snapshot can be in progress. One that was
                // finished a moment ago may refer to bodies that the project no longer uses.
                let snapshots = self.open_snapshots()?;
                self.change(|transaction| forget_unused(transaction, &snapshots, free))
            })?;
            total.add(removal);
        }
        Ok(total)
    }

    fn unused_files(&self) -> Result<Vec<BodyHash>> {
        let mut statement = self.connection.prepare(&format!(
            "SELECT hash FROM bodies b WHERE content IS NULL AND {UNUSED}"
        ))?;
        let hashes = statement.query_map([], |row| Ok(BodyHash::from_bytes(row.get(0)?)))?;
        Ok(hashes.collect::<rusqlite::Result<_>>()?)
    }

    /// Checks that a database file has the layout of its format, which may be an older one.
    pub(crate) fn check_layout(&self, connection: &Connection) -> Result<()> {
        let version = database::version(connection)?;
        let done: Vec<Migration> = self
            .migrations
            .iter()
            .take_while(|migration| migration.from < version)
            .copied()
            .collect();
        schema::check(connection, &done)
    }

    /// Puts a prepared file from the temporary folder in place of the database, and opens it.
    pub(crate) fn swap_database(self, prepared: &Path) -> Result<Self> {
        let Self {
            connection,
            bodies,
            manifest,
            migrations,
        } = self;
        bodies.disconnect();
        migrate::swap(bodies.layout(), &**bodies.disk(), connection, prepared)?;
        Self::connect(bodies, manifest, migrations)
    }
}

/// Removes the rows of bodies that neither the project nor a snapshot refers to.
fn forget_unused(
    transaction: &Transaction<'_>,
    snapshots: &[Connection],
    candidates: Vec<BodyHash>,
) -> Result<Vec<BodyHash>> {
    const USED: &str = "SELECT 1 WHERE EXISTS (SELECT 1 FROM messages WHERE body = ?1)
        OR EXISTS (SELECT 1 FROM stream_messages WHERE body = ?1)";
    let mut unused = Vec::new();
    for hash in candidates {
        let mut is_used = transaction
            .prepare_cached(USED)?
            .exists([hash.as_bytes()])?;
        if !is_used {
            transaction
                .prepare_cached("DELETE FROM bodies WHERE hash = ?1")?
                .execute([hash.as_bytes()])?;
        }
        for snapshot in snapshots {
            is_used = is_used || snapshot.prepare_cached(USED)?.exists([hash.as_bytes()])?;
        }
        if !is_used {
            unused.push(hash);
        }
    }
    Ok(unused)
}

/// Creates missing folders and empties the one for temporary files, which holds only leftovers of
/// a crash.
fn prepare_folders(layout: &Layout, disk: &dyn Disk) -> Result<()> {
    for folder in layout.folders() {
        if disk
            .kind(&folder)
            .map_err(StoreError::io("inspect", &folder))?
            .is_none()
        {
            // Some copy programs and archives leave out empty folders.
            disk.create_folder(&folder)
                .map_err(StoreError::io("create", &folder))?;
            disk.sync_folder(layout.root())
                .map_err(StoreError::io("flush", layout.root()))?;
        }
    }
    let temporary = layout.temporary();
    for name in disk
        .list(&temporary)
        .map_err(StoreError::io("list", &temporary))?
    {
        let path = temporary.join(name);
        let removed = match disk.kind(&path).map_err(StoreError::io("inspect", &path))? {
            Some(Kind::Folder) => disk.remove_folder(&path),
            Some(_) => disk.remove_file(&path),
            None => Ok(()),
        };
        removed.map_err(StoreError::io("remove", path))?;
    }
    Ok(())
}

/// A read-only view of a project for one thread.
///
/// Each call sees the latest committed state. Reading never blocks capture.
#[derive(Debug)]
pub struct Reader {
    pub(crate) connection: Connection,
    pub(crate) bodies: Bodies,
    pub(crate) current: Current,
    pub(crate) first_look: FirstLook,
}

impl Reader {
    /// The body files, for reading message bodies.
    pub fn bodies(&self) -> &Bodies {
        &self.bodies
    }

    /// Reads an exchange. An exchange that was cleaned up gives [`StoreError::Removed`] with the
    /// reason.
    pub fn exchange(&self, id: ExchangeId) -> Result<Exchange> {
        exchange::load(&self.connection, exchange::find(&self.connection, id)?)
    }

    /// Reads one side of an exchange with its exact bytes. `None` means that it was not stored.
    pub fn message(&self, id: ExchangeId, side: Side) -> Result<Option<Message>> {
        exchange::load_message(
            &self.connection,
            exchange::find(&self.connection, id)?,
            side,
        )
    }

    /// Reads the labels of an exchange as kind and value, in the order they were added. The kind
    /// is a [`LabelKind`] name or `graphql.operation`.
    pub fn labels(&self, id: ExchangeId) -> Result<Vec<(String, String)>> {
        exchange::load_labels(&self.connection, exchange::find(&self.connection, id)?)
    }

    /// Decodes the body of a message for display, producing at most `limit` bytes.
    pub fn decoded_body(&self, message: &Message, limit: u64) -> Result<crate::Decoded> {
        index::decoded(&self.connection, &self.bodies, message, limit)
    }

    /// Streams that an exchange opened.
    pub fn streams(&self, id: ExchangeId) -> Result<Vec<StreamId>> {
        stream::of_exchange(&self.connection, exchange::find(&self.connection, id)?)
    }

    /// Reads a stream without its messages.
    pub fn stream(&self, id: StreamId) -> Result<Stream> {
        stream::load(&self.connection, id)
    }

    /// Reads up to `limit` stream messages after a position. Start with 0.
    pub fn stream_messages(
        &self,
        id: StreamId,
        after: u64,
        limit: u32,
    ) -> Result<Vec<StreamMessage>> {
        stream::load_messages(&self.connection, id, after, limit)
    }

    /// Reads pinned evidence of an exchange.
    pub fn evidence(&self, id: ExchangeId) -> Result<Vec<crate::Evidence>> {
        evidence::load(&self.connection, exchange::find(&self.connection, id)?)
    }

    /// Sequence number and hash of the last activity entry of a project.
    ///
    /// A duplicated project also holds the finished record of its original.
    pub fn activity_head(&self, project: ProjectId) -> Result<Option<(u64, [u8; 32])>> {
        activity::head(&self.connection, project)
    }

    /// Reads up to `limit` activity entries after a sequence number. Start with 0.
    pub fn activity(
        &self,
        project: ProjectId,
        after: u64,
        limit: u32,
    ) -> Result<Vec<ActivityEntry>> {
        activity::load(&self.connection, project, after, limit)
    }

    /// How far the search index is behind.
    pub fn index_status(&self) -> Result<IndexStatus> {
        index::status(&self.connection)
    }
}
