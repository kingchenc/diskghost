//! Duplicate detection: files with byte-identical content.
//!
//! 1. The walk lists every file at least `min_size` bytes long; only sizes
//!    that occur more than once can hold duplicates.
//! 2. Every same-size candidate is opened once — in parallel, file by file
//!    — to learn its identity (so hard links to one physical file are never
//!    called duplicates) and to hash its first and last 16 KB. A file up to
//!    128 KB is read and hashed completely while it is open: opening it once more
//!    costs more than the rest of it.
//! 3. Only files whose size and both ends match another one are hashed in
//!    full with BLAKE3, again in parallel per file, each in small pieces (big files
//!    additionally use several threads each).
//!
//! On a hard disk few files are read at once, in the order of their paths, and
//! each from its start to its end: its head can only be in one place.
//!
//! A [`HashCache`] remembers identity and hashes by path, size and
//! modification time, so searching the same place again reads only files
//! that changed. It learns of each file as soon as that was read, and
//! [`HashCache::saving_while`] writes it down while the search runs: one that is
//! broken off, or dies with the program, leaves its work to the next.

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::io::{BufRead, BufReader, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Mutex;
use std::time::Duration;

use rayon::prelude::*;

use crate::bounds::NotEntered;
use crate::disk::with_threads;
use crate::ignore::{LeftOut, Rules};
use crate::memory::{Hash, Past};
use crate::names::{numbered, Id};
use crate::pages::Pages;
use crate::snapshot::{get_varint, put_varint};
use crate::walk::walk;
use crate::{phase, DupGroup, Options, Progress, Why};

/// Folders a duplicate search never enters (below its root): the recycle bin
/// and trash of each platform, and Windows' restore-point store. Files there
/// are copies of something that was just deleted, not duplicates to clean up.
pub const TRASH_DIRS: [&str; 6] = [
    "$Recycle.Bin",
    "RECYCLER",
    "System Volume Information",
    ".Trash",
    ".Trashes",
    ".Trash-*",
];

/// The folder a clean-up plan's copies wait in until it is emptied. No search
/// for duplicates goes into one: they are in there on purpose.
pub const HELD_DIR: &str = ".diskghost-held";

/// Whether `path` is one of [`TRASH_DIRS`], or a holding folder, or below one.
pub(crate) fn thrown_away(path: &Path) -> bool {
    path.components().any(|c| {
        let name = c.as_os_str().to_string_lossy();
        let is = |known: &str| match known.strip_suffix('*') {
            Some(start) => name.starts_with(start),
            None => name.eq_ignore_ascii_case(known),
        };
        TRASH_DIRS.iter().any(|d| is(d)) || is(HELD_DIR)
    })
}

/// `opts` for a search that stays out of those.
pub(crate) fn without_thrown_away(opts: &Options) -> Options {
    let own = opts.exclude.iter().cloned();
    let dirs = TRASH_DIRS.iter().chain([&HELD_DIR]);
    Options {
        exclude: own.chain(dirs.map(|d| d.to_string())).collect(),
        ..opts.clone()
    }
}

/// Bytes read from each end of a candidate for the quick comparison.
const SAMPLE: u64 = 16 * 1024;

/// Files up to this long are read whole when they are opened to look at their ends.
const WHOLE: u64 = 128 * 1024;

/// How much of a file is read when it is opened first.
fn first_read(size: u64) -> u64 {
    if size <= WHOLE {
        size
    } else {
        2 * SAMPLE
    }
}

/// Memory to read into, for as many files as are read at once: used again and again, and
/// gone with the search.
struct Buffers {
    /// How large each is.
    piece: usize,
    free: Mutex<Vec<Pages>>,
    /// For how many files more there are several threads each.
    by_threads: Mutex<usize>,
}

impl Buffers {
    fn new(on_hard_disk: bool) -> Buffers {
        let piece = if on_hard_disk {
            PIECE_ON_HARD_DISK
        } else {
            PIECE
        };
        Buffers {
            piece,
            free: Mutex::default(),
            by_threads: Mutex::new(if on_hard_disk { 0 } else { MOST_BY_THREADS }),
        }
    }

    /// The hash of the whole of `f`, by several threads where that pays.
    fn hash(&self, f: &mut std::fs::File, size: u64, progress: &Progress) -> Option<[u8; 32]> {
        let left = || self.by_threads.lock().unwrap_or_else(|e| e.into_inner());
        let take = || {
            let mut left = left();
            let any = *left > 0;
            *left -= usize::from(any);
            any
        };
        if size >= PARALLEL_HASH_MIN && take() {
            let hash = hash_by_threads(f, progress);
            *left() += 1;
            return hash;
        }
        self.with(|piece| full_hash(f, piece, progress))
    }

    fn with<T>(&self, job: impl FnOnce(&mut [u8]) -> T) -> T {
        let mut all = self.free.lock().unwrap_or_else(|e| e.into_inner());
        let free = all.pop();
        drop(all);
        let mut buffer = free.unwrap_or_else(|| Pages::new(self.piece));
        let done = job(&mut buffer);
        let mut all = self.free.lock().unwrap_or_else(|e| e.into_inner());
        all.push(buffer);
        done
    }
}

const CACHE_MAGIC: &[u8; 8] = b"DGHASH01";

/// How often a running search writes down what it has learned - what a crash
/// can cost at most (see [`HashCache::saving_while`]).
pub const HASH_SAVE_INTERVAL: Duration = Duration::from_secs(60);

/// A file half written this long ago is what a killed program left behind.
const LEFT_BEHIND: Duration = Duration::from_secs(60 * 60);

/// What is known about one file's content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Known {
    size: u64,
    /// Modification time (ns since the epoch); a cached entry only counts
    /// while size and time are unchanged.
    modified: u64,
    /// (volume, file index) on Windows, (device, inode) elsewhere, when it was
    /// read. It tells whether the file at that path is still this one, and never
    /// whether two are the same: a device gets a new number when it is mounted again.
    id: Id,
    /// BLAKE3 of the first and last [`SAMPLE`] bytes.
    sample: [u8; 32],
    /// BLAKE3 of the whole file, once computed.
    full: Option<[u8; 32]>,
}

/// Hashes of files seen by earlier duplicate searches, keyed by path. Share
/// one between searches (it is internally synchronised) and persist it with
/// [`HashCache::save`] / [`HashCache::load`].
#[derive(Default)]
pub struct HashCache {
    entries: Mutex<Entries>,
    /// The state of `entries` last written. Held for as long as a saving takes,
    /// so two never run at once; always taken before `entries`.
    saved: Mutex<u64>,
}

#[derive(Default)]
struct Entries {
    files: HashMap<PathBuf, Known>,
    /// Counts the changes made to `files` since it was loaded.
    state: u64,
}

impl HashCache {
    /// An empty cache.
    pub fn new() -> HashCache {
        HashCache::default()
    }

    /// Number of files the cache knows.
    pub fn len(&self) -> usize {
        self.entries.lock().map_or(0, |e| e.files.len())
    }

    /// Whether the cache knows no file.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// What it knows of the file at `path`, where that is still the one it was read
    /// from. Another one can stand there with the same length and time: another drive's.
    fn get(&self, path: &Path, size: u64, modified: u64) -> Option<(Known, Option<Id>)> {
        if modified == 0 {
            return None; // no reliable time: always look at the file
        }
        let known = *self.entries.lock().ok()?.files.get(path)?;
        if known.size != size || known.modified != modified {
            return None;
        }
        // By its own word: the listing can say an older time than it has.
        let now = Now::at(path)?;
        let id = now.numbered();
        let same = now.is_as(size, modified) && !now.in_cloud && is_file(known.id, id?);
        same.then_some((known, id))
    }

    /// Every file it knows, with the number its volume had and what it knows of it.
    pub(crate) fn each(&self, mut f: impl FnMut(&Path, u64, Past)) {
        if let Ok(e) = self.entries.lock() {
            for (path, k) in &e.files {
                let past = Past {
                    length: k.size,
                    modified: k.modified,
                    id: numbered(k.id.0, k.id.1).map(|id| id.1),
                    ends: Some(k.sample),
                    whole: k.full,
                    ..Past::default()
                };
                f(path, k.id.0, past);
            }
        }
    }

    /// Remember what was read of one file.
    fn learn(&self, path: &Path, known: Known) {
        if let Ok(mut e) = self.entries.lock() {
            if e.files.insert(path.to_path_buf(), known) != Some(known) {
                e.state += 1;
            }
        }
    }

    /// Forget every file below `root` but those in `there` - the others are
    /// gone or changed. Only for a search that has seen all of `root`; of what is
    /// in the folders it left out, or on the ignore list, it can say nothing.
    fn keep_only(
        &self,
        root: &Path,
        there: &HashSet<&Path>,
        left_out: &[NotEntered],
        rules: &Rules,
    ) {
        if let Ok(mut e) = self.entries.lock() {
            let before = e.files.len();
            e.files.retain(|p, _| {
                there.contains(p.as_path())
                    || !p.starts_with(root)
                    || left_out.iter().any(|n| p.starts_with(&n.path))
                    || rules.hides(p)
            });
            if e.files.len() != before {
                e.state += 1;
            }
        }
    }

    /// Read a cache written by [`HashCache::save`]. A missing, foreign or
    /// damaged file yields an empty cache: it only ever costs a re-read.
    pub fn load(path: &Path) -> HashCache {
        let cache = HashCache::new();
        if let Ok(map) = Self::read(path) {
            if let Ok(mut e) = cache.entries.lock() {
                e.files = map;
            }
        }
        cache
    }

    fn read(path: &Path) -> std::io::Result<HashMap<PathBuf, Known>> {
        let bad = || std::io::Error::new(std::io::ErrorKind::InvalidData, "bad hash cache");
        let bytes = std::fs::read(path)?;
        let body = bytes.strip_prefix(CACHE_MAGIC).ok_or_else(bad)?;
        let mut r = BufReader::new(zstd::stream::read::Decoder::with_buffer(body)?);
        let n = get_varint(&mut r).map_err(|_| bad())?;
        let mut map = HashMap::with_capacity(n.min(1 << 24) as usize);
        let mut name = Vec::new();
        for _ in 0..n {
            let mut num = || get_varint(&mut r).map_err(|_| bad());
            let len = num()? as usize;
            let (size, modified, id0, id1, has_full) = (num()?, num()?, num()?, num()?, num()?);
            if len > 1 << 16 {
                return Err(bad());
            }
            name.resize(len, 0);
            r.read_exact(&mut name)?;
            let mut sample = [0u8; 32];
            r.read_exact(&mut sample)?;
            let full = if has_full == 1 {
                let mut f = [0u8; 32];
                r.read_exact(&mut f)?;
                Some(f)
            } else {
                None
            };
            let path = PathBuf::from(String::from_utf8(name.clone()).map_err(|_| bad())?);
            map.insert(
                path,
                Known {
                    size,
                    modified,
                    id: (id0, id1),
                    sample,
                    full,
                },
            );
        }
        let _ = r.fill_buf();
        Ok(map)
    }

    /// Write the cache (zstd-compressed), replacing `path` in one step: at any
    /// moment, a crash or a power cut included, the file is the old one or the
    /// new one, whole.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        self.write(path, true).map(|_| ())
    }

    /// [`HashCache::save`], but only where something is new since the cache was
    /// loaded or last saved, or no file is there. Says whether it wrote.
    pub fn save_if_changed(&self, path: &Path) -> std::io::Result<bool> {
        self.write(path, false)
    }

    /// Run `job`, and save the cache to `path` each time `every` has passed and
    /// something is new. Ends with `job`. A saving that fails is tried again the
    /// next time; the one the caller makes afterwards says what is wrong.
    pub fn saving_while<T>(&self, path: &Path, every: Duration, job: impl FnOnce() -> T) -> T {
        let (running, ended) = mpsc::channel::<()>();
        std::thread::scope(|s| {
            s.spawn(move || {
                // `running` goes with the job, also where that panics.
                while ended.recv_timeout(every) == Err(RecvTimeoutError::Timeout) {
                    let _ = self.save_if_changed(path);
                }
            });
            let _running = running;
            job()
        })
    }

    fn write(&self, path: &Path, always: bool) -> std::io::Result<bool> {
        let poisoned = || std::io::Error::other("hash cache poisoned");
        let mut saved = self.saved.lock().map_err(|_| poisoned())?;
        let entries = self.entries.lock().map_err(|_| poisoned())?;
        let state = entries.state;
        if !always && state == *saved && path.exists() {
            return Ok(false);
        }
        let mut raw = Vec::with_capacity(entries.files.len() * 96);
        let named: Vec<(&str, &Known)> = entries
            .files
            .iter()
            .filter_map(|(p, k)| Some((p.to_str()?, k)))
            .collect();
        put_varint(&mut raw, named.len() as u64);
        for (p, k) in named {
            for v in [
                p.len() as u64,
                k.size,
                k.modified,
                k.id.0,
                k.id.1,
                u64::from(k.full.is_some()),
            ] {
                put_varint(&mut raw, v);
            }
            raw.extend_from_slice(p.as_bytes());
            raw.extend_from_slice(&k.sample);
            if let Some(f) = k.full {
                raw.extend_from_slice(&f);
            }
        }
        // The search goes on while this is compressed and written.
        drop(entries);
        let mut out = CACHE_MAGIC.to_vec();
        out.extend(zstd::bulk::compress(&raw, 3)?);
        replace_file(path, &out)?;
        *saved = state;
        Ok(true)
    }
}

/// Put `bytes` in the place of the file `path` in one step: written beside it
/// under a name no other saving uses, brought to the disk, then renamed.
pub(crate) fn replace_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    replace_with(path, |file| file.write_all(bytes))
}

/// [`replace_file`] with what `write` puts into it.
pub(crate) fn replace_with(
    path: &Path,
    write: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> std::io::Result<()> {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let name = path
        .file_name()
        .ok_or_else(|| std::io::Error::other("not a file name"))?;
    let dir = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    std::fs::create_dir_all(dir)?;
    sweep(dir, name);
    let mut own = name.to_os_string();
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    own.push(format!(".{}-{count}.tmp", std::process::id()));
    let tmp = dir.join(own);
    let done = (|| {
        let mut file = std::fs::File::create(&tmp)?;
        write(&mut file)?;
        // Without this the new name can be on the disk before what it names.
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, path)
    })();
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    done
}

/// Remove what savings of `name` left in `dir` when their program was killed.
fn sweep(dir: &Path, name: &OsStr) {
    let ours = |found: &OsStr| {
        let rest = found
            .as_encoded_bytes()
            .strip_prefix(name.as_encoded_bytes())
            .and_then(|r| r.strip_prefix(b"."))
            .and_then(|r| r.strip_suffix(b".tmp"));
        rest.is_some_and(|r| {
            r.contains(&b'-') && r.iter().all(|c| c.is_ascii_digit() || *c == b'-')
        })
    };
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let age = || e.metadata().ok()?.modified().ok()?.elapsed().ok();
        if ours(&e.file_name()) && age().is_some_and(|a| a > LEFT_BEHIND) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// One same-size candidate.
pub(crate) struct Cand {
    pub(crate) path: PathBuf,
    pub(crate) size: u64,
    modified: u64,
    /// A followed link leads to it; removing that would free nothing.
    by_link: bool,
    /// Which file it is, as the walk or the file itself says it in this search.
    id: Option<Id>,
    known: Option<Known>,
    /// The time it had when its content was read, by its own word: whoever acts on it
    /// later knows it by that. A listing can say an older one of a file that is open,
    /// or has several names.
    seen: u64,
    /// It is on a drive that is not there: all that is known of it is `known`.
    away: bool,
    /// Its content may be in the cloud, by what the walk was told.
    perhaps_in_cloud: bool,
}

impl Cand {
    /// With what is remembered of the same file. `id`: which one it is, as
    /// [`id_now`] says it; nothing where its drive is not there.
    pub(crate) fn remembered(mut self, past: &Past, id: Option<Id>) -> Cand {
        self.away = id.is_none();
        self.known = past.ends.map(|sample| Known {
            size: self.size,
            modified: self.modified,
            id: id.unwrap_or((u64::MAX, 0)),
            sample,
            full: past.whole,
        });
        self
    }

    /// What is known of its content by now: the hash of its ends, and of all.
    pub(crate) fn hashes(&self) -> Option<(Hash, Option<Hash>)> {
        self.known.map(|k| (k.sample, k.full))
    }

    /// The number of the file that was read.
    pub(crate) fn read_as(&self) -> Option<u64> {
        let id = self.known?.id;
        Some(numbered(id.0, id.1)?.1)
    }

    /// Whether the whole of it is known, or can be read.
    fn can_be_whole(&self) -> bool {
        !self.away || self.known.is_some_and(|k| k.full.is_some())
    }

    pub(crate) fn new(
        path: PathBuf,
        size: u64,
        modified: u64,
        by_link: bool,
        id: Option<Id>,
    ) -> Cand {
        Cand {
            path,
            size,
            modified,
            by_link,
            id,
            known: None,
            seen: modified,
            away: false,
            perhaps_in_cloud: false,
        }
    }
}

/// What a file says of itself, asked by one call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Now {
    /// (volume, file index) / (device, inode).
    id: (u64, u64),
    length: u64,
    modified: u64,
    /// Its content is only in the cloud: reading it would fetch it.
    pub(crate) in_cloud: bool,
}

impl Now {
    /// Of an open file; nothing of a folder.
    #[cfg(windows)]
    fn of(file: &std::fs::File) -> Option<Now> {
        use crate::listing::{unix_ns, DIRECTORY, ELSEWHERE};
        let info = by_handle(file)?;
        let whole = |[low, high]: [u32; 2]| (u64::from(high) << 32) | u64::from(low);
        (info.attributes & DIRECTORY == 0).then(|| Now {
            id: info.id(),
            length: whole([info.size_low, info.size_high]),
            modified: unix_ns(whole(info.write) as i64),
            in_cloud: info.attributes & ELSEWHERE != 0,
        })
    }

    #[cfg(not(windows))]
    fn of(file: &std::fs::File) -> Option<Now> {
        Now::by(&file.metadata().ok()?)
    }

    #[cfg(not(windows))]
    fn by(meta: &std::fs::Metadata) -> Option<Now> {
        #[cfg(unix)]
        let id = {
            use std::os::unix::fs::MetadataExt;
            (meta.dev(), meta.ino())
        };
        #[cfg(not(unix))]
        let id = (u64::MAX, 0);
        (!meta.is_dir()).then(|| Now {
            id,
            length: meta.len(),
            modified: crate::walk::modified_ns(meta),
            in_cloud: crate::walk::in_the_cloud(meta),
        })
    }

    /// Of the file at `path`. It is not read, and not fetched from a cloud.
    pub(crate) fn at(path: &Path) -> Option<Now> {
        #[cfg(windows)]
        return Now::of(&crate::listing::opened(path, crate::listing::ATTRIBUTES, 0).ok()?);
        #[cfg(not(windows))]
        return Now::by(&std::fs::metadata(path).ok()?);
    }

    pub(crate) fn is_as(&self, length: u64, modified: u64) -> bool {
        self.length == length && self.modified == modified
    }

    pub(crate) fn numbered(&self) -> Option<Id> {
        numbered(self.id.0, self.id.1)
    }
}

#[cfg(windows)]
#[repr(C)]
#[derive(Default)]
struct ByHandleFileInformation {
    attributes: u32,
    creation: [u32; 2],
    access: [u32; 2],
    write: [u32; 2],
    volume_serial: u32,
    size_high: u32,
    size_low: u32,
    links: u32,
    index_high: u32,
    index_low: u32,
}

#[cfg(windows)]
impl ByHandleFileInformation {
    fn id(&self) -> (u64, u64) {
        let index = (u64::from(self.index_high) << 32) | u64::from(self.index_low);
        (u64::from(self.volume_serial), index)
    }
}

#[cfg(windows)]
fn by_handle(file: &std::fs::File) -> Option<ByHandleFileInformation> {
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetFileInformationByHandle(
            file: *mut std::ffi::c_void,
            info: *mut ByHandleFileInformation,
        ) -> i32;
    }
    let mut info = ByHandleFileInformation::default();
    // SAFETY: the handle is open, and `info` is the structure that is asked for.
    let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } != 0;
    ok.then_some(info)
}

/// Identity of an open file or folder: (volume, file index).
#[cfg(windows)]
pub(crate) fn file_id(file: &std::fs::File) -> Option<(u64, u64)> {
    Some(by_handle(file)?.id())
}

/// Whether the file that was read as `then` is the one that is `now` at its path. The
/// number of a volume stays the same on Windows; elsewhere it is another one with each
/// mount.
fn is_file(then: Id, now: Id) -> bool {
    then.1 == now.1 && (!cfg!(windows) || then.0 == now.0)
}

/// Which file is at `path` now. It is not read, and not fetched from a cloud.
pub(crate) fn id_now(path: &Path) -> Option<Id> {
    Now::at(path)?.numbered()
}

/// `read` the open file, and what it said of itself then: nothing where it has another
/// length than `size`, or is only in the cloud. One that was written to meanwhile is
/// read once more; it was neither what it is now nor what it was.
fn steady<T>(
    file: &mut std::fs::File,
    size: u64,
    mut read: impl FnMut(&mut std::fs::File) -> Option<T>,
) -> Option<(T, Now)> {
    let mut before = Now::of(file)?;
    for _ in 0..2 {
        if before.length != size || before.in_cloud {
            return None;
        }
        let got = read(file)?;
        let after = Now::of(file)?;
        if after == before {
            return Some((got, after));
        }
        before = after;
        file.rewind().ok()?;
    }
    None
}

/// Open the file once: identity plus the hash of both ends (the whole file
/// when it is small enough), and the time it has.
fn sample(c: &Cand, buffers: &Buffers) -> Option<(Known, u64)> {
    let mut f = std::fs::File::open(&c.path).ok()?;
    let ((sample, full), now) = steady(&mut f, c.size, |f| {
        buffers.with(|buf| {
            const END: usize = SAMPLE as usize;
            let buf = &mut buf[..first_read(c.size) as usize];
            if c.size <= WHOLE {
                f.read_exact(buf).ok()?;
            } else {
                f.read_exact(&mut buf[..END]).ok()?;
                f.seek(SeekFrom::Start(c.size - SAMPLE)).ok()?;
                f.read_exact(&mut buf[END..]).ok()?;
            }
            let full = (c.size <= WHOLE).then(|| *blake3::hash(buf).as_bytes());
            let ends = match full {
                Some(all) if buf.len() <= 2 * END => all,
                _ => {
                    let mut h = blake3::Hasher::new();
                    h.update(&buf[..END]);
                    h.update(&buf[buf.len() - END..]);
                    *h.finalize().as_bytes()
                }
            };
            Some((ends, full))
        })
    })?;
    let known = Known {
        size: c.size,
        modified: c.modified,
        id: now.id,
        sample,
        full,
    };
    Some((known, now.modified))
}

/// All that is known of a file once the whole of it was read, and the time it has.
fn read_whole(c: &Cand, progress: &Progress, buffers: &Buffers) -> Option<(Known, u64)> {
    let mut f = std::fs::File::open(&c.path).ok()?;
    let (full, now) = steady(&mut f, c.size, |f| buffers.hash(f, c.size, progress))?;
    drop(f);
    let (known, seen) = match c.known {
        Some(k) if now.modified == c.seen && is_file(k.id, now.id) => (k, c.seen),
        // It is another one than the one whose ends were read.
        _ => sample(c, buffers)?,
    };
    let full = Some(full);
    (seen == now.modified).then_some((Known { full, ..known }, seen))
}

/// So much of a file is read and hashed at once. A small piece stays in the processor's
/// own memory between the two, which is faster than a file mapped into memory whole - and
/// a mapped one counts as memory that this program has in use.
const PIECE: usize = 256 * 1024;

/// On a hard disk the pieces are so big that a head going to and fro between two files
/// spends its time reading.
const PIECE_ON_HARD_DISK: usize = 8 << 20;

/// Files at least this big are hashed with several threads each, but on a hard disk.
const PARALLEL_HASH_MIN: u64 = 64 << 20;

/// So many at once: where there are more, each thread has a file of its own to do, and
/// the memory these take stays small.
const MOST_BY_THREADS: usize = 2;

/// So much of such a file is hashed at once, while as much is read.
const PIECE_BY_THREADS: usize = 4 << 20;

/// BLAKE3 of the whole file, read from its start to its end. Nothing where the search is
/// cancelled.
fn full_hash(f: &mut std::fs::File, piece: &mut [u8], progress: &Progress) -> Option<[u8; 32]> {
    let mut h = blake3::Hasher::new();
    loop {
        if progress.cancelled() {
            return None;
        }
        match fill(f, piece)? {
            0 => return Some(*h.finalize().as_bytes()),
            n => h.update(&piece[..n]),
        };
    }
}

/// [`full_hash`] by several threads: one reads on while the others hash.
fn hash_by_threads(f: &mut std::fs::File, progress: &Progress) -> Option<[u8; 32]> {
    let mut h = blake3::Hasher::new();
    let (mut now, mut next) = (Pages::new(PIECE_BY_THREADS), Pages::new(PIECE_BY_THREADS));
    let mut n = fill(f, &mut now)?;
    while n > 0 {
        if progress.cancelled() {
            return None;
        }
        let hash = || h.update_rayon(&now[..n]).count();
        let (read, _) = rayon::join(|| fill(f, &mut next), hash);
        n = read?;
        std::mem::swap(&mut now, &mut next);
    }
    Some(*h.finalize().as_bytes())
}

/// Read until `piece` is full or the file at its end: how much that is.
fn fill(f: &mut std::fs::File, piece: &mut [u8]) -> Option<usize> {
    let mut n = 0;
    while n < piece.len() {
        match f.read(&mut piece[n..]) {
            Ok(0) => break,
            Ok(more) => n += more,
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
    Some(n)
}

/// See the module docs. The `cache`, where there is one, is read, and learns each file as
/// it is read: a search broken off leaves everything it knew and what this one added. Only
/// one that ran to its end drops the files below `root` it no longer found.
pub(crate) fn find<'a>(
    root: &Path,
    min_size: u64,
    opts: &Options,
    progress: &Progress,
    cache: impl Into<Option<&'a HashCache>>,
) -> Vec<DupGroup> {
    find_watched(root, min_size, opts, progress, cache, &|_| {})
}

/// [`find`], telling `read` of every file it has read from the disk.
fn find_watched<'a>(
    root: &Path,
    min_size: u64,
    opts: &Options,
    progress: &Progress,
    cache: impl Into<Option<&'a HashCache>>,
    read: &(dyn Fn(&Path) + Sync),
) -> Vec<DupGroup> {
    let cache = cache.into();
    // 1. Every file big enough; duplicates group by *logical* (content) size.
    // Trash folders hold what was just reclaimed: never duplicates to act on.
    let opts = &without_thrown_away(opts);
    let mut cands: Vec<Cand> = Vec::new();
    let (mut left_out, mut ignored) = (Vec::new(), None);
    let _ = walk(root, opts, progress, |b| {
        left_out.extend(b.not_entered);
        ignored = LeftOut::and(ignored.take(), b.ignored);
        let files = b.files.into_iter().zip(b.modified);
        for (((f, modified), known), away) in files.zip(b.known).zip(b.away) {
            if f.logical_size >= min_size && f.logical_size > 0 {
                let by_link = known.is_some_and(|k| k.by_link);
                let id = known.map(|k| k.id);
                cands.push(Cand {
                    perhaps_in_cloud: away,
                    ..Cand::new(f.path, f.logical_size, modified, by_link, id)
                });
            }
        }
    });
    left_out.sort_by(|a, b| a.path.cmp(&b.path));
    if let Ok(mut n) = progress.not_entered.lock() {
        n.clone_from(&left_out);
    }
    if let Ok(mut i) = progress.ignored.lock() {
        *i = ignored;
    }
    if progress.cancelled() {
        return Vec::new();
    }
    let mut per_size: HashMap<u64, u32> = HashMap::new();
    for c in &cands {
        *per_size.entry(c.size).or_default() += 1;
    }
    cands.retain(|c| per_size[&c.size] > 1);
    cands.shrink_to_fit();
    drop(per_size);
    // What only the cloud has would be fetched to be read. The others are not asked: each
    // says it once more when it is opened.
    let in_cloud = |c: &Cand| crate::careful::look(&c.path) == Err(Why::InTheCloud);
    if cands.iter().any(|c| c.perhaps_in_cloud) {
        let here = |c: &Cand| !c.perhaps_in_cloud || !in_cloud(c);
        cands = cands.into_par_iter().filter(here).collect();
    }
    // Not as the walk's threads came by: the same each time, and on a hard disk
    // what is close by path is mostly close on the disk. A file's own names come
    // before links to it: the first stands for all of them.
    cands.sort_unstable_by(|a, b| (a.by_link, &a.path).cmp(&(b.by_link, &b.path)));
    let how = Comparing {
        threads: crate::disk::readers(opts.threads, root),
        cache,
        progress,
        phases: true,
        read,
    };
    let Some(alike) = compare(&mut cands, &how) else {
        return Vec::new();
    };
    if let Some(cache) = cache {
        let read = cands.iter().filter(|c| c.known.is_some());
        let there = read.map(|c| c.path.as_path()).collect();
        cache.keep_only(root, &there, &left_out, &Rules::new(root, opts));
    }

    let mut groups: Vec<DupGroup> = alike
        .into_iter()
        .map(|same| {
            let (files, modified): (Vec<_>, Vec<_>) = same
                .files
                .into_iter()
                .map(|(i, time)| (cands[i].path.clone(), time))
                .unzip();
            DupGroup {
                hash: blake3::Hash::from(same.hash).to_hex().to_string(),
                size: same.size,
                wasted: same.size.saturating_mul(files.len() as u64 - 1),
                files,
                modified,
            }
        })
        .collect();
    groups.sort_by(|a, b| b.wasted.cmp(&a.wasted).then_with(|| a.files.cmp(&b.files)));
    groups
}

/// How candidates are compared.
pub(crate) struct Comparing<'a> {
    /// So many files at once, on a hard disk.
    pub(crate) threads: Option<usize>,
    pub(crate) cache: Option<&'a HashCache>,
    pub(crate) progress: &'a Progress,
    /// Each of the two steps is one of the search's phases. Otherwise what is read
    /// is only added to the bytes.
    pub(crate) phases: bool,
    /// Told of every file that was read from the disk.
    pub(crate) read: &'a (dyn Fn(&Path) + Sync),
}

/// Files with one content: which of the candidates, each with its time when that
/// was found, in the order of their paths.
pub(crate) struct Same {
    pub(crate) size: u64,
    pub(crate) hash: [u8; 32],
    pub(crate) files: Vec<(usize, u64)>,
}

/// Which of `cands` have the same content; nothing where that was cancelled.
pub(crate) fn compare(cands: &mut [Cand], how: &Comparing<'_>) -> Option<Vec<Same>> {
    let (threads, progress, read) = (how.threads, how.progress, how.read);
    let enter = |phase, files, bytes| {
        if how.phases {
            progress.enter(phase, files, bytes);
        }
    };
    let count = |bytes| {
        let file = u64::from(how.phases);
        progress.files.fetch_add(file, Ordering::Relaxed);
        progress.bytes.fetch_add(bytes, Ordering::Relaxed);
    };
    let learn = |path: &Path, known| {
        if let Some(cache) = how.cache {
            cache.learn(path, known);
        }
    };

    // 2. Identity and both ends, file by file in parallel (cache first).
    let buffers = Buffers::new(threads.is_some());
    let sample_bytes = cands.iter().map(|c| first_read(c.size)).sum();
    enter(phase::SAMPLE, cands.len() as u64, sample_bytes);
    let look = |c: &mut Cand| {
        if progress.cancelled() || c.away {
            return;
        }
        if c.known.is_none() {
            let of_before = how.cache.and_then(|k| k.get(&c.path, c.size, c.modified));
            if let Some((known, id)) = of_before {
                c.known = Some(known);
                c.id = c.id.or(id);
            }
        }
        if c.known.is_none() {
            if let Some((known, seen)) = sample(c, &buffers) {
                learn(&c.path, known);
                read(&c.path);
                (c.known, c.seen) = (Some(known), seen);
                // The walk's word goes first: the file table counts files in its
                // own way, and the two are never held against each other.
                c.id = c.id.or(numbered(known.id.0, known.id.1));
            }
        } else if c.id.is_none() {
            c.id = id_now(&c.path);
        }
        count(first_read(c.size));
    };
    with_threads(threads, || cands.par_iter_mut().for_each(look));
    if progress.cancelled() {
        return None;
    }

    // Collapse hard links (one physical file reached by several paths), then
    // keep only files whose size and both ends match another file.
    let mut seen_ids: HashSet<(u64, Id)> = HashSet::new();
    let mut one_each: Vec<usize> = Vec::with_capacity(cands.len());
    for (i, c) in cands.iter().enumerate() {
        if c.known.is_some() && c.id.is_none_or(|id| seen_ids.insert((c.size, id))) {
            one_each.push(i);
        }
    }
    drop(seen_ids);
    // Those with the same ends stand side by side: a list for each would need more
    // memory than all the rest of what is known of them.
    let ends = |i: &usize| (cands[*i].size, cands[*i].known.map(|k| k.sample));
    one_each.sort_unstable_by_key(ends);
    // Of a drive that is not there not all can be read: one alone needs no reading.
    let whole = |v: &[usize]| v.iter().filter(|i| cands[**i].can_be_whole()).count();
    let mut alike: Vec<usize> = one_each
        .chunk_by(|a, b| ends(a) == ends(b))
        .filter(|v| v.len() > 1 && whole(v) > 1)
        .flatten()
        .copied()
        .collect();
    drop(one_each);
    alike.sort_unstable();
    // 3. Whole-file hashes for whatever still looks alike, in parallel.
    let need: Vec<usize> = alike
        .iter()
        .copied()
        .filter(|&i| !cands[i].away && cands[i].known.is_some_and(|k| k.full.is_none()))
        .collect();
    let need_bytes = need.iter().map(|&i| cands[i].size).sum();
    enter(phase::HASH, need.len() as u64, need_bytes);
    let hash = need.par_iter().map(|&i| {
        if progress.cancelled() {
            return (i, None);
        }
        let c = &cands[i];
        let got = read_whole(c, progress, &buffers);
        if let Some((known, _)) = got {
            learn(&c.path, known);
            read(&c.path);
        }
        count(c.size);
        (i, got)
    });
    let fulls: Vec<(usize, Option<(Known, u64)>)> = with_threads(threads, || hash.collect());
    for (i, got) in fulls {
        if let Some((known, seen)) = got {
            (cands[i].known, cands[i].seen) = (Some(known), seen);
        }
    }

    if progress.cancelled() {
        return None;
    }

    // Group by size and full hash.
    let mut by_full: HashMap<(u64, [u8; 32]), Vec<usize>> = HashMap::new();
    for i in alike {
        let c = &cands[i];
        if let Some(full) = c.known.and_then(|k| k.full) {
            by_full.entry((c.size, full)).or_default().push(i);
        }
    }
    by_full.retain(|_, files| files.len() > 1);
    // The time each had when it was read. Nothing is looked at once more here: whoever acts
    // on a copy looks at it right before, and by this time knows that it is still the one.
    let time = |i: usize| {
        let c = &cands[i];
        (i, if c.by_link { 0 } else { c.seen })
    };
    let same = by_full.into_iter().map(|((size, hash), files)| {
        let mut files: Vec<_> = files.into_iter().map(time).collect();
        // A stable order, so that "keep the first" is always the same one.
        files.sort_by(|a, b| cands[a.0].path.cmp(&cands[b.0].path));
        Same { size, hash, files }
    });
    Some(same.collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    fn tmpdir(label: &str) -> PathBuf {
        let mut d = std::env::temp_dir();
        d.push(format!("diskghost-dupes-{}-{label}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn write(path: &Path, content: &[u8]) {
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p).unwrap();
        }
        std::fs::write(path, content).unwrap();
    }

    #[test]
    fn same_ends_different_middle_is_not_a_duplicate() {
        // Big files that agree in their first and last 16 KB but differ in
        // the middle must survive the quick check and fail the full hash.
        let d = tmpdir("middle");
        let mut a = vec![7u8; 200_000];
        let b = a.clone();
        write(&d.join("a.bin"), &a);
        write(&d.join("b.bin"), &b); // true duplicate of a
        a[100_000] = 8;
        write(&d.join("c.bin"), &a); // same ends, other middle
        let cache = HashCache::new();
        let g = find(&d, 1, &Options::default(), &Progress::default(), &cache);
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].files, vec![d.join("a.bin"), d.join("b.bin")]);
        assert_eq!(g[0].wasted, 200_000);
        assert_eq!(cache.len(), 3);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_file_has_one_hash_however_it_is_read() {
        let d = tmpdir("gentle");
        // Longer than one piece of either way.
        let long: Vec<u8> = (0..70_000_000u32).map(|i| (i >> 7) as u8).collect();
        write(&d.join("long.bin"), &long);
        let p = Progress::default();
        let want = Some(*blake3::hash(&long).as_bytes());
        // By several threads, by one where others have them all, and on a hard disk.
        let ways = [(false, MOST_BY_THREADS), (false, 0), (true, 0)];
        let hash = |(on_hard_disk, more): (bool, usize)| {
            let mut f = std::fs::File::open(d.join("long.bin")).unwrap();
            let buffers = Buffers::new(on_hard_disk);
            *buffers.by_threads.lock().unwrap() = more;
            let hash = buffers.hash(&mut f, long.len() as u64, &p);
            assert_eq!(*buffers.by_threads.lock().unwrap(), more);
            hash
        };
        for way in ways {
            assert_eq!(hash(way), want, "{way:?}");
        }
        p.cancel();
        for way in ways {
            assert_eq!(hash(way), None, "{way:?}");
        }
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn the_recycle_bin_is_not_searched() {
        // A copy sent to the recycle bin must not reappear as a duplicate of
        // the file that was kept.
        let d = tmpdir("trash");
        write(&d.join("keep/a.bin"), &[3u8; 50_000]);
        write(
            &d.join("$Recycle.Bin/S-1-5-21/$RABC123.bin"),
            &[3u8; 50_000],
        );
        write(&d.join(".Trash-1000/files/a.bin"), &[3u8; 50_000]);
        // Nor is what a clean-up plan put aside.
        write(&d.join(".diskghost-held/1/files/a.bin"), &[3u8; 50_000]);
        let g = find(
            &d,
            1,
            &Options::default(),
            &Progress::default(),
            &HashCache::new(),
        );
        assert!(g.is_empty(), "{g:?}");
        // Searching inside the trash itself still works.
        write(
            &d.join("$Recycle.Bin/S-1-5-21/$RDEF456.bin"),
            &[3u8; 50_000],
        );
        let inside = find(
            &d.join("$Recycle.Bin"),
            1,
            &Options::default(),
            &Progress::default(),
            &HashCache::new(),
        );
        assert_eq!(inside.len(), 1);
        std::fs::remove_dir_all(&d).ok();
    }

    /// `n` pairs of big files, alike within each pair.
    fn pairs(d: &Path, n: u8) {
        for i in 0..n {
            write(&d.join(format!("a/{i}.bin")), &vec![i; 150_000]);
            write(&d.join(format!("b/{i}.bin")), &vec![i; 150_000]);
        }
    }

    /// A search told to stop after it read `reads` files, then a whole one:
    /// how many files each of the two read.
    fn broken_off_then_whole(d: &Path, cache: &HashCache, reads: usize) -> (usize, usize) {
        let (stop, count) = (Progress::default(), AtomicUsize::new(0));
        let g = find_watched(d, 1, &Options::default(), &stop, cache, &|_| {
            if count.fetch_add(1, Ordering::SeqCst) + 1 == reads {
                stop.cancel();
            }
        });
        assert!(g.is_empty(), "a search broken off has no result");
        let again = AtomicUsize::new(0);
        let p = Progress::default();
        let g = find_watched(d, 1, &Options::default(), &p, cache, &|_| {
            again.fetch_add(1, Ordering::SeqCst);
        });
        assert_eq!(g.len(), 6);
        (count.into_inner(), again.into_inner())
    }

    #[test]
    fn a_search_broken_off_keeps_what_it_read() {
        let d = tmpdir("brokenoff");
        pairs(&d, 6);
        // 12 files, each read at both ends and then as a whole: 24 reads. The
        // first one stops while it looks at the ends, the second while it
        // reads whole files.
        for reads in [5, 17] {
            let cache = HashCache::new();
            let (first, second) = broken_off_then_whole(&d, &cache, reads);
            assert!(first >= reads, "{first} of {reads}");
            assert_eq!(first + second, 24, "what was read is read again");
        }
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_search_broken_off_forgets_nothing() {
        let d = tmpdir("forgets");
        pairs(&d, 6);
        let cache = HashCache::new();
        let whole = find(&d, 1, &Options::default(), &Progress::default(), &cache);
        assert_eq!((whole.len(), cache.len()), (6, 12));
        // One more pair, and a search that stops at the first file it reads.
        write(&d.join("a/new.bin"), &[99; 150_000]);
        write(&d.join("b/new.bin"), &[99; 150_000]);
        let stop = Progress::default();
        find_watched(&d, 1, &Options::default(), &stop, &cache, &|_| {
            stop.cancel();
        });
        assert!(cache.len() > 12, "{} files known", cache.len());
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_running_search_is_written_down() {
        let d = tmpdir("written");
        pairs(&d, 6);
        let file = d.join("cache/hashes.bin");
        let cache = HashCache::new();
        // The search stands still after its 5th file until all five are on the
        // disk - as good as killed there.
        let count = AtomicUsize::new(0);
        let on_disk = || {
            (0..3000).any(|_| {
                std::thread::sleep(Duration::from_millis(10));
                HashCache::load(&file).len() >= 5
            })
        };
        let stop = Progress::default();
        cache.saving_while(&file, Duration::from_millis(20), || {
            find_watched(&d, 1, &Options::default(), &stop, &cache, &|_| {
                if count.fetch_add(1, Ordering::SeqCst) + 1 == 5 {
                    assert!(on_disk(), "nothing written while the search ran");
                    stop.cancel();
                }
            })
        });
        // What the file knows is not read again.
        let known = HashCache::load(&file);
        let again = AtomicUsize::new(0);
        let p = Progress::default();
        let g = find_watched(&d, 1, &Options::default(), &p, &known, &|_| {
            again.fetch_add(1, Ordering::SeqCst);
        });
        assert_eq!(g.len(), 6);
        assert!(again.into_inner() <= 24 - 5);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn nothing_new_is_not_written() {
        let d = tmpdir("nothingnew");
        pairs(&d, 2);
        let file = d.join("cache/hashes.bin");
        let search = |cache: &HashCache| {
            find(&d, 1, &Options::default(), &Progress::default(), cache);
        };
        let cache = HashCache::new();
        search(&cache);
        assert!(cache.save_if_changed(&file).unwrap());
        assert!(!cache.save_if_changed(&file).unwrap());
        search(&cache);
        assert!(!cache.save_if_changed(&file).unwrap(), "the same again");
        let loaded = HashCache::load(&file);
        search(&loaded);
        assert!(!loaded.save_if_changed(&file).unwrap(), "all of it known");
        // A file gone is news, and so is a cache that is not there.
        std::fs::remove_file(d.join("a/1.bin")).unwrap();
        search(&loaded);
        assert_eq!(loaded.len(), 3);
        assert!(loaded.save_if_changed(&file).unwrap());
        std::fs::remove_file(&file).unwrap();
        assert!(loaded.save_if_changed(&file).unwrap());
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn savings_at_once_leave_a_whole_file() {
        let d = tmpdir("atonce");
        pairs(&d, 6);
        let file = d.join("cache/hashes.bin");
        // Two caches, as two programs have them, and two threads on each.
        let caches = [HashCache::new(), HashCache::new()];
        for c in &caches {
            find(&d, 1, &Options::default(), &Progress::default(), c);
        }
        std::thread::scope(|s| {
            for c in caches.iter().chain(&caches) {
                s.spawn(|| {
                    for _ in 0..25 {
                        // Windows may refuse to replace a file another one is
                        // replacing: then the older whole one stays.
                        let _ = c.save(&file);
                    }
                });
            }
        });
        assert_eq!(HashCache::load(&file).len(), 12);
        let left = std::fs::read_dir(file.parent().unwrap()).unwrap().count();
        assert_eq!(left, 1, "a file half written was left behind");
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn what_a_killed_saving_left_is_swept() {
        let d = tmpdir("swept");
        let old = std::time::SystemTime::now() - 2 * LEFT_BEHIND;
        let make = |name: &str, old_one: bool| {
            let f = std::fs::File::create(d.join(name)).unwrap();
            if old_one {
                f.set_modified(old).unwrap();
            }
        };
        make("hashes.bin.4711-0.tmp", true);
        make("hashes.bin.4712-3.tmp", false); // another program, at it now
        make("hashes.bin.mine.tmp", true);
        make("other.bin.4711-0.tmp", true);
        HashCache::new().save(&d.join("hashes.bin")).unwrap();
        let mut names: Vec<_> = std::fs::read_dir(&d)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        let stay = [
            "hashes.bin",
            "hashes.bin.4712-3.tmp",
            "hashes.bin.mine.tmp",
            "other.bin.4711-0.tmp",
        ];
        assert_eq!(names, stay);
        std::fs::remove_dir_all(&d).ok();
    }

    /// The disk got another number since the search before.
    #[test]
    fn the_cache_says_nothing_about_which_file_it_is() {
        let d = tmpdir("othernumber");
        let search = |cache: &HashCache| {
            let g = find(&d, 1, &Options::default(), &Progress::default(), cache);
            g.into_iter().map(|g| g.files).collect::<Vec<_>>()
        };
        write(&d.join("a.bin"), &[1u8; 50_000]);
        write(&d.join("other.bin"), &[2u8; 50_000]);
        let cache = HashCache::new();
        assert!(search(&cache).is_empty());
        let renumber = |to: fn(Id) -> Id| {
            for k in cache.entries.lock().unwrap().files.values_mut() {
                k.id = to(k.id);
            }
        };
        renumber(|(volume, n)| (volume ^ 77, n));
        // A new name of a file the cache knows is no copy of it.
        std::fs::hard_link(d.join("a.bin"), d.join("b.bin")).unwrap();
        assert!(search(&cache).is_empty());
        // A copy is one, also where the cache has one number for both.
        write(&d.join("c.bin"), &[1u8; 50_000]);
        assert_eq!(search(&cache), [[d.join("a.bin"), d.join("c.bin")]]);
        renumber(|_| (1, 1));
        assert_eq!(search(&cache), [[d.join("a.bin"), d.join("c.bin")]]);
        std::fs::remove_dir_all(&d).ok();
    }

    /// Another drive at the same letter: its file has the path, the length and the time
    /// of the one that was read, and one of its bytes is bad.
    #[test]
    fn a_hash_counts_only_for_the_file_it_was_read_from() {
        let d = tmpdir("another");
        let good = vec![7u8; 200_000];
        write(&d.join("own.bin"), &good);
        write(&d.join("stick/own.bin"), &good);
        let time = std::fs::metadata(d.join("stick/own.bin")).unwrap();
        let time = time.modified().unwrap();
        let cache = HashCache::new();
        let search = || {
            let read = AtomicUsize::new(0);
            let p = Progress::default();
            let g = find_watched(&d, 1, &Options::default(), &p, &cache, &|_| {
                read.fetch_add(1, Ordering::Relaxed);
            });
            (g.len(), read.into_inner())
        };
        assert_eq!(search(), (1, 4));
        assert_eq!(search(), (1, 0));
        // Made while the first is there, so that it cannot get its number.
        let mut bad = good.clone();
        bad[100_000] = 8;
        write(&d.join("new"), &bad);
        let file = std::fs::File::options()
            .write(true)
            .open(d.join("new"))
            .unwrap();
        file.set_modified(time).unwrap();
        drop(file);
        std::fs::rename(d.join("new"), d.join("stick/own.bin")).unwrap();
        assert_eq!(search(), (0, 2), "both ends, then the whole");
        assert_eq!(search(), (0, 0));
        std::fs::remove_dir_all(&d).ok();
    }

    fn put_time(path: &Path, secs: u64) {
        let file = std::fs::File::options().write(true).open(path).unwrap();
        let time = std::time::UNIX_EPOCH + Duration::from_secs(secs);
        file.set_modified(time).unwrap();
    }

    /// What was neither the one nor the other is read once more, and not a third time.
    #[test]
    fn a_file_written_to_while_it_is_read_is_read_again() {
        let d = tmpdir("written-meanwhile");
        let path = d.join("a.bin");
        for (changes, want) in [(0, Some(1)), (1, Some(2)), (2, None)] {
            write(&path, &[1u8; 5_000]);
            let mut f = std::fs::File::open(&path).unwrap();
            let mut reads = 0;
            let got = steady(&mut f, 5_000, |f| {
                let mut all = Vec::new();
                f.read_to_end(&mut all).unwrap();
                assert_eq!(all.len(), 5_000, "from the start each time");
                reads += 1;
                if reads <= changes {
                    put_time(&path, 1_000_000_000 + reads);
                }
                Some(reads)
            });
            assert_eq!(got.map(|(n, _)| n), want, "{changes} changes");
        }
        // Another length than it was listed with: another file.
        let mut f = std::fs::File::open(&path).unwrap();
        assert!(steady(&mut f, 4_999, |_| Some(())).is_none());
        std::fs::remove_dir_all(&d).ok();
    }

    /// Between the reading of its ends and of the whole of it a file is written anew.
    #[test]
    fn a_file_changed_between_the_two_readings_counts_as_what_it_is_then() {
        for same in [true, false] {
            let d = tmpdir(if same {
                "between-same"
            } else {
                "between-other"
            });
            let (a, b) = (d.join("a.bin"), d.join("b.bin"));
            let mut content = vec![7u8; 2_000_000];
            write(&a, &content);
            write(&b, &content);
            content[1_000_000] = if same { 7 } else { 8 };
            let first = std::sync::Once::new();
            let p = Progress::default();
            let cache = HashCache::new();
            let g = find_watched(&d, 1, &Options::default(), &p, &cache, &|path| {
                if path == b {
                    first.call_once(|| {
                        write(&b, &content);
                        put_time(&b, 1_000_000_000);
                    });
                }
            });
            assert_eq!(g.len(), usize::from(same));
            if same {
                let own = Now::at(&b).unwrap().modified;
                assert_eq!(own, 1_000_000_000_000_000_000);
                assert_eq!(g[0].modified[1], own, "the time of what was hashed");
            }
            std::fs::remove_dir_all(&d).ok();
        }
    }

    /// Read whole at once or in two steps, a file is known by the same two hashes, and one
    /// that differs in its middle alone is another.
    #[test]
    fn a_file_is_known_by_the_same_hashes_whatever_its_length() {
        let d = tmpdir("lengths");
        let ends = 2 * SAMPLE;
        for size in [
            1,
            SAMPLE,
            ends - 1,
            ends,
            ends + 1,
            WHOLE - 1,
            WHOLE,
            WHOLE + 1,
            1 << 20,
        ] {
            let mut all: Vec<u8> = (0..size as u32).map(|i| (i / 7) as u8).collect();
            write(&d.join("1.bin"), &all);
            write(&d.join("2.bin"), &all);
            let half = all.len() / 2;
            all[half] ^= 1;
            write(&d.join("3.bin"), &all);
            all[half] ^= 1;
            let cache = HashCache::new();
            let read = AtomicUsize::new(0);
            let (opts, p) = (Options::default(), Progress::default());
            let g = find_watched(&d, 1, &opts, &p, &cache, &|_| {
                read.fetch_add(1, Ordering::Relaxed);
            });
            assert_eq!(g.len(), 1, "{size}");
            assert_eq!(g[0].files, [d.join("1.bin"), d.join("2.bin")], "{size}");
            assert_eq!(g[0].hash, blake3::hash(&all).to_hex().as_str(), "{size}");
            let known = cache.entries.lock().unwrap().files[&d.join("1.bin")];
            let (first, last) = all.split_at(all.len().saturating_sub(SAMPLE as usize));
            let both = [&all[..first.len().min(SAMPLE as usize)], last].concat();
            let want = if size <= ends { &all } else { &both };
            assert_eq!(known.sample, *blake3::hash(want).as_bytes(), "{size}");
            assert_eq!(known.full, Some(*blake3::hash(&all).as_bytes()), "{size}");
            let times = if size <= WHOLE { 1 } else { 2 };
            assert_eq!(read.into_inner(), 3 * times, "{size}");
        }
        std::fs::remove_dir_all(&d).ok();
    }

    /// The listing can still say the time a hash was learned with when the file itself
    /// says another one.
    #[test]
    fn a_hash_counts_only_for_the_time_the_file_itself_says() {
        let d = tmpdir("owntime");
        let path = d.join("a.bin");
        write(&path, &[1u8; 5_000]);
        let time = Now::at(&path).unwrap().modified;
        let c = Cand::new(path.clone(), 5_000, time, false, None);
        let cache = HashCache::new();
        cache.learn(&path, sample(&c, &Buffers::new(false)).unwrap().0);
        assert!(cache.get(&path, 5_000, time).is_some());
        put_time(&path, 1_000_000_000);
        assert!(cache.get(&path, 5_000, time).is_none());
        std::fs::remove_dir_all(&d).ok();
    }

    /// What is only in the cloud is not read: that would fetch it. Not by its own name,
    /// not through a link, and not where a hash of it is known from before.
    #[cfg(windows)]
    #[test]
    fn what_is_only_in_the_cloud_is_not_read() {
        let d = tmpdir("cloud");
        for name in ["in/a.bin", "in/b.bin", "in/c.bin", "away/a.bin"] {
            write(&d.join(name), &[1u8; 50_000]);
        }
        let cache = HashCache::new();
        let search = |links| {
            let opts = Options {
                follow_symlinks: links,
                ..Options::default()
            };
            let g = find(&d.join("in"), 1, &opts, &Progress::default(), &cache);
            g.into_iter().flat_map(|g| g.files).collect::<Vec<_>>()
        };
        let [a, b, c] = ["a", "b", "c"].map(|n| d.join(format!("in/{n}.bin")));
        assert_eq!(search(false), [a.clone(), b.clone(), c.clone()]);
        // As a file that was moved to other storage: any program may say so of one.
        for path in [&c, &d.join("away/a.bin")] {
            let mut attrib = std::process::Command::new("attrib");
            assert!(attrib.arg("+O").arg(path).status().unwrap().success());
        }
        assert_eq!(search(false), [a.clone(), b.clone()]);
        // Links need a right here that not everyone has.
        let link = d.join("in/link.bin");
        if std::os::windows::fs::symlink_file(d.join("away/a.bin"), &link).is_ok() {
            assert_eq!(search(true), [a, b]);
        }
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn cache_round_trip_and_reuse() {
        let d = tmpdir("cache");
        write(&d.join("x/1.bin"), &[1u8; 50_000]);
        write(&d.join("y/1.bin"), &[1u8; 50_000]);
        write(&d.join("small1"), b"hello");
        write(&d.join("small2"), b"hello");
        let cache = HashCache::new();
        let first = find(&d, 1, &Options::default(), &Progress::default(), &cache);
        assert_eq!(first.len(), 2);

        let file = d.join("cache/hashes.bin");
        cache.save(&file).unwrap();
        let back = HashCache::load(&file);
        assert_eq!(back.len(), 4);

        // With everything cached the second search reads no file content:
        // the hash phase has nothing to do and the result is the same.
        let p = Progress::default();
        let again = find(&d, 1, &Options::default(), &p, &back);
        assert_eq!(again, first);
        assert_eq!(p.phase(), phase::HASH);
        assert_eq!(p.total_files(), 0);

        // A changed file is looked at again.
        std::thread::sleep(std::time::Duration::from_millis(20));
        write(&d.join("y/1.bin"), &[2u8; 50_000]);
        let changed = find(&d, 1, &Options::default(), &Progress::default(), &back);
        assert_eq!(changed.len(), 1);

        // Damaged or foreign cache files just mean an empty cache.
        std::fs::write(&file, b"garbage").unwrap();
        assert!(HashCache::load(&file).is_empty());
        assert!(HashCache::load(&d.join("missing")).is_empty());
        std::fs::remove_dir_all(&d).ok();
    }
}
