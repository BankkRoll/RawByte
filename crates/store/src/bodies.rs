//! Message bodies as compressed files named by the hash of their content.
//!
//! A file appears under its final name only after its whole content is on the device, so a name
//! always means complete content. Equal bodies share one file.
//!
//! A [`Lease`] protects a body between the moment it is stored and the moment the database refers
//! to it. Without it, cleanup could remove the body of an exchange that is still being captured.

use std::{
    collections::{HashMap, HashSet},
    fmt,
    io::{self, Read, Write},
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
};

use zstd::stream::{read::Decoder, write::Encoder};

use crate::{
    disk::{Disk, DiskFile, Kind, ProjectLock},
    error::{Result, StoreError},
    message::MessageWriter,
    place::{Layout, expect},
};

/// Bodies up to this size are hashed in memory first, so a repeated one never touches the disk.
const IN_MEMORY: usize = 64 * 1024;

/// zstd's own default, which compresses text well and is faster than any capture.
const LEVEL: i32 = 3;

/// Largest window accepted when reading, as a power of two (8 MiB). A hostile file could otherwise
/// ask for gigabytes of memory.
const MAX_WINDOW_LOG: u32 = 23;

/// How many checked names are remembered before starting over.
const MAX_REMEMBERED: usize = 100_000;

/// BLAKE3 hash of a body before compression.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BodyHash([u8; 32]);

impl BodyHash {
    #[cfg(test)]
    pub(crate) fn of(content: &[u8]) -> Self {
        Self(*blake3::hash(content).as_bytes())
    }

    pub(crate) const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The hash itself.
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// First two digits, which spread the files over 256 folders.
    pub(crate) fn folder(&self) -> String {
        self.to_string().chars().take(2).collect()
    }

    /// Reads the name of a body file. Any other file gives `None`.
    pub(crate) fn from_file_name(name: &str) -> Option<Self> {
        let digits = name.strip_suffix(".zst")?;
        let hash = Self(*blake3::Hash::from_hex(digits).ok()?.as_bytes());
        // One body must not have two spellings.
        (hash.to_string() == digits).then_some(hash)
    }
}

impl fmt::Display for BodyHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

impl fmt::Debug for BodyHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// Points to a stored body.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BodyRef {
    /// Hash of the content.
    pub hash: BodyHash,
    /// Size of the content in bytes, before compression.
    pub size: u64,
}

/// The body files of one open project. Clones share the same state and can move to other threads,
/// so a slow connection can write its body without blocking the database.
#[derive(Clone, Debug)]
pub struct Bodies {
    shared: Arc<Shared>,
}

#[derive(Debug)]
struct Shared {
    layout: Layout,
    disk: Arc<dyn Disk>,
    next_temporary: AtomicU64,
    state: Mutex<State>,
    /// Kept here so that the project stays locked while any part of this engine still writes.
    _lock: Option<ProjectLock>,
}

#[derive(Debug, Default)]
struct State {
    leases: HashMap<BodyHash, usize>,
    /// Snapshots and copies in progress. Nothing may be removed while one runs.
    holds: usize,
    /// Existing files whose content was checked since the project was opened.
    checked: HashSet<BodyHash>,
}

impl Bodies {
    pub(crate) fn new(layout: Layout, disk: Arc<dyn Disk>, lock: Option<ProjectLock>) -> Self {
        Self {
            shared: Arc::new(Shared {
                layout,
                disk,
                next_temporary: AtomicU64::new(0),
                state: Mutex::default(),
                _lock: lock,
            }),
        }
    }

    /// Starts storing a message as it arrives.
    ///
    /// `body_limit` is the most body bytes to keep. Later bytes are counted and dropped, and the
    /// message is marked as not fully stored.
    pub fn message_writer(&self, body_limit: Option<u64>) -> MessageWriter {
        MessageWriter::new(self, body_limit)
    }

    pub(crate) fn layout(&self) -> &Layout {
        &self.shared.layout
    }

    pub(crate) fn disk(&self) -> &Arc<dyn Disk> {
        &self.shared.disk
    }

    /// Whether nothing else in this process uses the project's files.
    pub(crate) fn is_only_user(&self) -> bool {
        Arc::strong_count(&self.shared) == 1
    }

    pub(crate) fn writer(&self) -> BodyWriter {
        BodyWriter {
            bodies: self.clone(),
            hasher: blake3::Hasher::new(),
            size: 0,
            waiting: Vec::new(),
            file: None,
        }
    }

    /// Opens a body for reading in small parts.
    ///
    /// The reader checks size and hash. When they are wrong, the last read fails with
    /// [`io::ErrorKind::InvalidData`] instead of reporting the end.
    pub fn open(&self, body: BodyRef) -> Result<BodyReader> {
        let folder = self.shared.layout.body_folder(&body.hash);
        let path = self.shared.layout.body(&body.hash);
        let disk = &*self.shared.disk;
        if !(expect(disk, &folder, |kind| kind == Kind::Folder)?
            && expect(disk, &path, |kind| matches!(kind, Kind::File { .. }))?)
        {
            return Err(StoreError::BodyMissing(body.hash));
        }
        let file = disk.open(&path).map_err(StoreError::io("open", &path))?;
        let mut decoder = Decoder::new(file).map_err(StoreError::io("read", &path))?;
        decoder
            .window_log_max(MAX_WINDOW_LOG)
            .map_err(StoreError::io("read", &path))?;
        Ok(BodyReader {
            decoder,
            hasher: blake3::Hasher::new(),
            body,
            read: 0,
            path,
        })
    }

    /// Reads a whole body, refusing one that is larger than `limit`.
    pub fn read(&self, body: BodyRef, limit: u64) -> Result<Vec<u8>> {
        if body.size > limit {
            return Err(StoreError::TooLarge {
                what: "the body",
                limit,
            });
        }
        let mut content = Vec::new();
        let mut reader = self.open(body)?;
        match reader.read_to_end(&mut content) {
            Ok(_) => Ok(content),
            Err(error) => Err(reader.explain(error)),
        }
    }

    /// Reads `length` bytes from `offset`, or fewer at the end.
    ///
    /// The whole body is still read and checked, so a corrupted one is never shown in part. Use
    /// [`Bodies::open`] to walk through a very large body once.
    pub fn read_part(&self, body: BodyRef, offset: u64, length: usize) -> Result<Vec<u8>> {
        let mut reader = self.open(body)?;
        let mut part = Vec::new();
        let mut copy = || -> io::Result<()> {
            io::copy(&mut (&mut reader).take(offset), &mut io::sink())?;
            let wanted = u64::try_from(length).unwrap_or(u64::MAX);
            (&mut reader).take(wanted).read_to_end(&mut part)?;
            io::copy(&mut reader, &mut io::sink())?;
            Ok(())
        };
        match copy() {
            Ok(()) => Ok(part),
            Err(error) => Err(reader.explain(error)),
        }
    }

    /// Reads a whole body only to check it.
    pub(crate) fn check(&self, body: BodyRef) -> Result<()> {
        self.read_part(body, 0, 0).map(drop)
    }

    /// Prevents removal of any body until the result is dropped.
    pub(crate) fn hold(&self) -> Hold {
        let mut state = self.state();
        state.holds = state.holds.saturating_add(1);
        Hold {
            bodies: self.clone(),
        }
    }

    fn lease(&self, hash: BodyHash) -> Lease {
        let mut state = self.state();
        let count = state.leases.entry(hash).or_default();
        *count = count.saturating_add(1);
        Lease {
            bodies: self.clone(),
            hash,
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // The state stays usable after a panic elsewhere: every change to it is a single step.
        self.shared
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn temporary(&self) -> PathBuf {
        let number = self.shared.next_temporary.fetch_add(1, Ordering::Relaxed);
        self.shared
            .layout
            .temporary()
            .join(format!("{number}.body"))
    }

    /// Whether a complete file for this body already exists.
    ///
    /// The content of an old file is checked once. A damaged one is then replaced by the caller's
    /// good copy, instead of being trusted for its name.
    fn exists(&self, body: BodyRef) -> Result<bool> {
        if self.state().checked.contains(&body.hash) {
            return Ok(true);
        }
        match self.check(body) {
            Ok(()) => {
                self.remember(body.hash);
                Ok(true)
            }
            Err(StoreError::BodyMissing(_) | StoreError::BodyCorrupted(_)) => Ok(false),
            Err(error) => Err(error),
        }
    }

    fn remember(&self, hash: BodyHash) {
        let mut state = self.state();
        if state.checked.len() >= MAX_REMEMBERED {
            state.checked.clear();
        }
        state.checked.insert(hash);
    }

    /// Moves a finished temporary file to its final name.
    fn publish(&self, temporary: &std::path::Path, hash: BodyHash) -> Result<()> {
        let disk = &*self.shared.disk;
        let layout = &self.shared.layout;
        let folder = layout.body_folder(&hash);
        if !expect(disk, &folder, |kind| kind == Kind::Folder)? {
            match disk.create_folder(&folder) {
                Err(error) if error.kind() != io::ErrorKind::AlreadyExists => {
                    return Err(StoreError::io("create", folder)(error));
                }
                _ => disk
                    .sync_folder(&layout.bodies())
                    .map_err(StoreError::io("flush", layout.bodies()))?,
            }
        }
        let path = layout.body(&hash);
        disk.rename(temporary, &path)
            .map_err(StoreError::io("write", &path))?;
        disk.sync_folder(&folder)
            .map_err(StoreError::io("flush", &folder))?;
        self.remember(hash);
        Ok(())
    }

    /// Every body file in the project, in no particular order.
    pub(crate) fn files(&self) -> Result<Vec<BodyHash>> {
        let disk = &*self.shared.disk;
        let root = self.shared.layout.bodies();
        let mut found = Vec::new();
        for folder in disk.list(&root).map_err(StoreError::io("list", &root))? {
            let folder = root.join(folder);
            // Anything else in here was put there by someone else and is left alone.
            if disk
                .kind(&folder)
                .map_err(StoreError::io("inspect", &folder))?
                != Some(Kind::Folder)
            {
                continue;
            }
            for name in disk
                .list(&folder)
                .map_err(StoreError::io("list", &folder))?
            {
                let hash = name.to_str().and_then(BodyHash::from_file_name);
                found.extend(hash.filter(|hash| self.shared.layout.body_folder(hash) == folder));
            }
        }
        Ok(found)
    }

    /// Size of a body file on disk, or `None` when there is none.
    pub(crate) fn stored_size(&self, hash: &BodyHash) -> Result<Option<u64>> {
        let path = self.shared.layout.body(hash);
        match self
            .shared
            .disk
            .kind(&path)
            .map_err(StoreError::io("inspect", &path))?
        {
            Some(Kind::File { size }) => Ok(Some(size)),
            _ => Ok(None),
        }
    }

    /// Removes the bodies in `candidates` that `forget` confirms are unused.
    ///
    /// `forget` receives the bodies that no capture is using. It must remove their database rows
    /// and return those that nothing refers to. The lock is held throughout, so a capture that
    /// stores one of them again waits and then finds the file gone, and writes it anew.
    pub(crate) fn remove(
        &self,
        candidates: &[BodyHash],
        forget: impl FnOnce(Vec<BodyHash>) -> Result<Vec<BodyHash>>,
    ) -> Result<Removal> {
        let mut state = self.state();
        if state.holds > 0 {
            return Err(StoreError::Busy);
        }
        let free = candidates
            .iter()
            .filter(|hash| !state.leases.contains_key(hash))
            .copied()
            .collect();
        let mut removal = Removal::default();
        for hash in forget(free)? {
            state.checked.remove(&hash);
            let path = self.shared.layout.body(&hash);
            let size = self.stored_size(&hash)?;
            match self.shared.disk.remove_file(&path) {
                Ok(()) => {
                    removal.files = removal.files.saturating_add(1);
                    removal.bytes = removal.bytes.saturating_add(size.unwrap_or(0));
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(StoreError::io("remove", path)(error)),
            }
        }
        Ok(removal)
    }
}

/// What a cleanup of body files removed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Removal {
    /// Number of files.
    pub files: u64,
    /// Space they used on disk.
    pub bytes: u64,
}

/// Keeps one body from being cleaned up.
#[derive(Debug)]
pub(crate) struct Lease {
    bodies: Bodies,
    hash: BodyHash,
}

impl Drop for Lease {
    fn drop(&mut self) {
        let mut state = self.bodies.state();
        if let Some(count) = state.leases.get_mut(&self.hash) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                state.leases.remove(&self.hash);
            }
        }
    }
}

/// Keeps every body from being cleaned up.
#[derive(Debug)]
pub(crate) struct Hold {
    bodies: Bodies,
}

impl Drop for Hold {
    fn drop(&mut self) {
        let mut state = self.bodies.state();
        state.holds = state.holds.saturating_sub(1);
    }
}

/// A body that is safely on disk but may not be in the database yet.
#[derive(Debug)]
pub(crate) struct StoredBody {
    pub(crate) body: BodyRef,
    _lease: Lease,
}

/// Writes one body with bounded memory.
pub(crate) struct BodyWriter {
    bodies: Bodies,
    hasher: blake3::Hasher,
    size: u64,
    waiting: Vec<u8>,
    file: Option<TemporaryBody>,
}

struct TemporaryBody {
    encoder: Option<Encoder<'static, Box<dyn DiskFile>>>,
    path: PathBuf,
    disk: Arc<dyn Disk>,
}

impl TemporaryBody {
    fn create(bodies: &Bodies) -> io::Result<Self> {
        let path = bodies.temporary();
        let disk = Arc::clone(&bodies.shared.disk);
        let file = disk.create(&path)?;
        let mut created = Self {
            encoder: None,
            path,
            disk,
        };
        created.encoder = Some(Encoder::new(file, LEVEL)?);
        Ok(created)
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        match &mut self.encoder {
            Some(encoder) => encoder.write_all(bytes),
            None => Err(io::ErrorKind::BrokenPipe.into()),
        }
    }

    fn finish(&mut self) -> io::Result<()> {
        match self.encoder.take() {
            Some(encoder) => encoder.finish()?.sync(),
            None => Err(io::ErrorKind::BrokenPipe.into()),
        }
    }
}

impl Drop for TemporaryBody {
    fn drop(&mut self) {
        // Windows cannot remove a file that is still open.
        self.encoder = None;
        // After a successful rename there is nothing left here. After a crash, the next open
        // empties the folder.
        let _ = self.disk.remove_file(&self.path);
    }
}

impl BodyWriter {
    pub(crate) fn write(&mut self, bytes: &[u8]) -> Result<()> {
        self.hasher.update(bytes);
        self.size = self
            .size
            .saturating_add(u64::try_from(bytes.len()).unwrap_or(u64::MAX));
        if self.file.is_none() {
            if self.waiting.len().saturating_add(bytes.len()) <= IN_MEMORY {
                self.waiting.extend_from_slice(bytes);
                return Ok(());
            }
            self.open_file()?;
        }
        self.write_file(bytes)
    }

    pub(crate) const fn size(&self) -> u64 {
        self.size
    }

    fn open_file(&mut self) -> Result<()> {
        let temporary = self.bodies.shared.layout.temporary();
        self.file =
            Some(TemporaryBody::create(&self.bodies).map_err(StoreError::io("write", temporary))?);
        let waiting = std::mem::take(&mut self.waiting);
        self.write_file(&waiting)
    }

    fn write_file(&mut self, bytes: &[u8]) -> Result<()> {
        match &mut self.file {
            Some(file) => file
                .write(bytes)
                .map_err(StoreError::io("write", &file.path)),
            None => Ok(()),
        }
    }

    /// Makes the body durable. An empty body needs no file and gives `None`.
    pub(crate) fn finish(mut self) -> Result<Option<StoredBody>> {
        if self.size == 0 {
            return Ok(None);
        }
        let body = BodyRef {
            hash: BodyHash::from_bytes(*self.hasher.finalize().as_bytes()),
            size: self.size,
        };
        // The lease comes first. A cleanup that has already chosen this body finishes before it,
        // and the check below then sees that the file is gone.
        let lease = self.bodies.lease(body.hash);
        if !self.bodies.exists(body)? {
            if self.file.is_none() {
                self.open_file()?;
            }
            if let Some(file) = &mut self.file {
                file.finish().map_err(StoreError::io("write", &file.path))?;
                self.bodies.publish(&file.path, body.hash)?;
            }
        }
        Ok(Some(StoredBody {
            body,
            _lease: lease,
        }))
    }
}

/// Reads one body and checks it on the way. See [`Bodies::open`].
pub struct BodyReader {
    decoder: Decoder<'static, io::BufReader<Box<dyn Read + Send>>>,
    hasher: blake3::Hasher,
    body: BodyRef,
    read: u64,
    path: PathBuf,
}

impl BodyReader {
    /// Turns a failed read into the typed error it stands for.
    pub fn explain(&self, error: io::Error) -> StoreError {
        if error.raw_os_error().is_some() {
            StoreError::io("read", &self.path)(error)
        } else {
            StoreError::BodyCorrupted(self.body.hash)
        }
    }
}

impl fmt::Debug for BodyReader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BodyReader")
            .field("body", &self.body)
            .field("read", &self.read)
            .finish_non_exhaustive()
    }
}

impl Read for BodyReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        let wrong = || {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "the stored body does not match its name",
            )
        };
        let count = self.decoder.read(buffer)?;
        let part = buffer.get(..count).unwrap_or_default();
        self.hasher.update(part);
        self.read = self
            .read
            .saturating_add(u64::try_from(count).unwrap_or(u64::MAX));
        // SECURITY: stop as soon as the content outgrows its recorded size, or a small file could
        // expand without end.
        if self.read > self.body.size {
            return Err(wrong());
        }
        if count == 0
            && (self.read != self.body.size
                || self.hasher.finalize().as_bytes() != self.body.hash.as_bytes())
        {
            return Err(wrong());
        }
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        io::{Read, Write},
        path::Path,
        sync::{Arc, atomic::Ordering::SeqCst},
    };

    use proptest::prelude::*;

    use super::{Bodies, BodyHash, BodyRef, IN_MEMORY, StoredBody};
    use crate::{
        disk::{Disk, SystemDisk, faults::FaultyDisk},
        error::StoreError,
        place::Layout,
    };

    fn bodies_on(folder: &Path, disk: Arc<dyn Disk>) -> Bodies {
        let layout = Layout::existing(folder).unwrap();
        for folder in layout.folders() {
            let _ = fs::create_dir(folder);
        }
        Bodies::new(layout, disk, None)
    }

    fn store(bodies: &Bodies, content: &[u8]) -> Result<StoredBody, StoreError> {
        let mut writer = bodies.writer();
        for part in content.chunks(10_007) {
            writer.write(part)?;
        }
        Ok(writer.finish()?.unwrap())
    }

    fn noise(size: usize) -> Vec<u8> {
        let mut content = vec![0; size];
        blake3::Hasher::new().finalize_xof().fill(&mut content);
        content
    }

    fn temporary_files(folder: &Path) -> usize {
        fs::read_dir(folder.join("temporary")).unwrap().count()
    }

    #[test]
    fn equal_bodies_share_one_file() {
        let folder = tempfile::tempdir().unwrap();
        let bodies = bodies_on(folder.path(), Arc::new(SystemDisk));
        for content in [b"hello".to_vec(), noise(IN_MEMORY * 5)] {
            let first = store(&bodies, &content).unwrap();
            let second = store(&bodies, &content).unwrap();
            assert_eq!(first.body, second.body);
            assert_eq!(bodies.read(first.body, u64::MAX).unwrap(), content);
        }
        assert_eq!(bodies.files().unwrap().len(), 2);
        assert_eq!(temporary_files(folder.path()), 0);
        assert!(bodies.writer().finish().unwrap().is_none(), "empty body");
    }

    #[test]
    fn parts_match_the_whole() {
        let folder = tempfile::tempdir().unwrap();
        let bodies = bodies_on(folder.path(), Arc::new(SystemDisk));
        let content = noise(200_000);
        let body = store(&bodies, &content).unwrap().body;
        for (offset, length) in [(0, 10), (150_000, 100_000), (199_999, 5), (900_000, 5)] {
            let start = usize::try_from(offset).unwrap().min(content.len());
            let end = (start + length).min(content.len());
            assert_eq!(
                bodies.read_part(body, offset, length).unwrap(),
                &content[start..end]
            );
        }
    }

    #[test]
    fn a_failed_write_never_leaves_a_name() {
        let content = noise(IN_MEMORY * 4);
        for small in [true, false] {
            let content = if small { &content[..500] } else { &content[..] };
            for (bytes, actions) in [
                (100, u64::MAX),
                (u64::MAX, 0),
                (u64::MAX, 1),
                (u64::MAX, 2),
                (u64::MAX, 3),
                (u64::MAX, 4),
            ] {
                let folder = tempfile::tempdir().unwrap();
                let disk = FaultyDisk::healthy();
                let bodies = bodies_on(folder.path(), Arc::new(disk.clone()));
                disk.bytes_left.store(bytes, SeqCst);
                disk.actions_left.store(actions, SeqCst);
                let error = store(&bodies, content).unwrap_err();
                assert_eq!(error.is_storage_full(), bytes == 100);
                assert_eq!(bodies.files().unwrap(), []);

                disk.bytes_left.store(u64::MAX, SeqCst);
                disk.actions_left.store(u64::MAX, SeqCst);
                let body = store(&bodies, content).unwrap().body;
                assert_eq!(bodies.read(body, u64::MAX).unwrap(), content);
            }
        }
    }

    #[test]
    fn corruption_is_found_and_repaired_by_a_new_copy() {
        let folder = tempfile::tempdir().unwrap();
        let content = noise(3000);
        let body = store(&bodies_on(folder.path(), Arc::new(SystemDisk)), &content)
            .unwrap()
            .body;
        let path = Layout::existing(folder.path()).unwrap().body(&body.hash);
        let good = fs::read(&path).unwrap();

        let mut flipped = good.clone();
        flipped[1500] ^= 1;
        let other = zstd::encode_all(&b"other content"[..], 3).unwrap();
        let bomb = zstd::encode_all(&vec![0; 50_000_000][..], 3).unwrap();
        let mut trailing = good.clone();
        trailing.extend(zstd::encode_all(&b"more"[..], 3).unwrap());
        for bad in [
            flipped,
            good[..2000].to_vec(),
            Vec::new(),
            other,
            bomb,
            trailing,
        ] {
            fs::write(&path, &bad).unwrap();
            let bodies = bodies_on(folder.path(), Arc::new(SystemDisk));
            assert!(matches!(
                bodies.read(body, u64::MAX),
                Err(StoreError::BodyCorrupted(hash)) if hash == body.hash
            ));
            assert!(bodies.read_part(body, 0, 1).is_err());
            store(&bodies, &content).unwrap();
            assert_eq!(bodies.read(body, u64::MAX).unwrap(), content);
        }
        fs::remove_file(&path).unwrap();
        assert!(matches!(
            bodies_on(folder.path(), Arc::new(SystemDisk)).read(body, u64::MAX),
            Err(StoreError::BodyMissing(_))
        ));
    }

    #[test]
    fn a_file_that_asks_for_much_memory_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let content = noise(20_000_000);
        let body = store(&bodies_on(folder.path(), Arc::new(SystemDisk)), &content)
            .unwrap()
            .body;
        let mut encoder = zstd::Encoder::new(Vec::new(), 3).unwrap();
        encoder.window_log(27).unwrap();
        encoder.write_all(&content).unwrap();
        let layout = Layout::existing(folder.path()).unwrap();
        fs::write(layout.body(&body.hash), encoder.finish().unwrap()).unwrap();
        let bodies = bodies_on(folder.path(), Arc::new(SystemDisk));
        assert!(bodies.read(body, u64::MAX).is_err());
    }

    #[test]
    fn reading_stops_soon_after_the_recorded_size() {
        let folder = tempfile::tempdir().unwrap();
        let bodies = bodies_on(folder.path(), Arc::new(SystemDisk));
        let body = store(&bodies, &vec![0; 50_000_000]).unwrap().body;
        let lying = BodyRef { size: 10, ..body };
        let mut reader = bodies.open(lying).unwrap();
        let mut total = 0;
        let mut buffer = [0; 4096];
        while let Ok(count) = reader.read(&mut buffer) {
            total += count;
        }
        assert!(total <= 10);
        assert!(matches!(
            bodies.read(body, 1000),
            Err(StoreError::TooLarge { limit: 1000, .. })
        ));
    }

    #[test]
    fn cleanup_skips_bodies_in_use() {
        let folder = tempfile::tempdir().unwrap();
        let bodies = bodies_on(folder.path(), Arc::new(SystemDisk));
        let stored = store(&bodies, b"in flight").unwrap();
        let hash = stored.body.hash;
        assert_eq!(bodies.remove(&[hash], Ok).unwrap().files, 0);
        assert!(bodies.read(stored.body, 100).is_ok());

        let body = stored.body;
        drop(stored);
        let hold = bodies.hold();
        assert!(matches!(bodies.remove(&[hash], Ok), Err(StoreError::Busy)));
        drop(hold);
        assert_eq!(bodies.remove(&[hash], Ok).unwrap().files, 1);
        assert!(matches!(
            bodies.read(body, 100),
            Err(StoreError::BodyMissing(_))
        ));
        store(&bodies, b"in flight").unwrap();
        assert!(bodies.read(body, 100).is_ok());
    }

    #[test]
    fn a_link_in_place_of_a_body_folder_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let bodies = bodies_on(folder.path(), Arc::new(SystemDisk));
        let hash = BodyHash::of(b"x");
        let link = folder.path().join("bodies").join(hash.folder());
        crate::testing::link_folder(outside.path(), &link);
        assert!(matches!(
            store(&bodies, b"x"),
            Err(StoreError::UnsafeLink(_))
        ));
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
        assert!(bodies.files().unwrap().is_empty());
    }

    #[test]
    fn message_writers_work_on_other_threads() {
        let folder = tempfile::tempdir().unwrap();
        let bodies = bodies_on(folder.path(), Arc::new(SystemDisk));
        let threads: Vec<_> = (0..8)
            .map(|_| {
                let bodies = bodies.clone();
                std::thread::spawn(move || {
                    for number in 0..20 {
                        let mut writer = bodies.message_writer(None);
                        write!(writer, "HTTP/1.1 200 OK\r\n\r\nbody {number}").unwrap();
                        writer.finish(true).unwrap();
                    }
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap();
        }
        assert_eq!(bodies.files().unwrap().len(), 20);
    }

    proptest! {
        #[test]
        fn any_content_round_trips(content in prop::collection::vec(any::<u8>(), 1..5000)) {
            let folder = tempfile::tempdir().unwrap();
            let bodies = bodies_on(folder.path(), Arc::new(SystemDisk));
            let body = store(&bodies, &content).unwrap().body;
            prop_assert_eq!(body.hash, BodyHash::of(&content));
            prop_assert_eq!(bodies.read(body, 5000).unwrap(), content);
        }

        #[test]
        fn file_names_have_one_spelling(name in "[0-9a-fA-F]{62,66}(\\.zst)?") {
            if let Some(hash) = BodyHash::from_file_name(&name) {
                prop_assert_eq!(format!("{hash}.zst"), name);
            }
        }
    }
}
