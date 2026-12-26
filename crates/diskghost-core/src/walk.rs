//! The parallel directory walk behind every scan, duplicate search and delete.
//!
//! Each directory is listed by one task on a thread pool owned by this walk
//! (so concurrent walks never starve each other), and every subdirectory found
//! becomes a new task. A file's size comes from the directory listing itself:
//! on Windows that already carries size, attributes and file number, so
//! no file is ever opened — that per-file open used to be most of a scan's
//! cost. The listing of one directory is handed to the caller as a [`Batch`]
//! while the walk goes on, so building a tree overlaps with the I/O.
//!
//! Where links are followed, all that is really there is walked first, without
//! them. Then the links to folders have their turn, one after the other in the
//! order of their paths, each only for what no one has been in yet. So what is
//! counted where does not depend on which thread came first.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{mpsc, Condvar, Mutex, MutexGuard};

use crate::bounds::{Bounds, Leads, NotEntered, Reason};
use crate::ignore::{LeftOut, Rules};
use crate::names::Known;
use crate::{FileEntry, Options, Progress};
use system::{Found, Kind, Volume};

/// What one directory contains.
pub(crate) struct Batch {
    pub(crate) dir: PathBuf,
    pub(crate) files: Vec<FileEntry>,
    /// Last-modified time of each of `files` (nanoseconds since the Unix
    /// epoch, 0 if unknown) — from the same listing, so it costs nothing.
    pub(crate) modified: Vec<u64>,
    /// Of each of `files`, where it may have another name: which file it is.
    pub(crate) known: Vec<Option<Known>>,
    /// The number each of `files` has on its volume, also where it has one name alone;
    /// 0 where nobody says it.
    pub(crate) numbers: Vec<u64>,
    /// Whether the content of each of `files` may be kept in the cloud: then a look at
    /// the file says it. Of the others the listing itself says that it is here.
    pub(crate) away: Vec<bool>,
    /// Subdirectories (also those not descended into because of `max_depth`).
    pub(crate) subdirs: Vec<PathBuf>,
    /// Links to folders, where links are followed. One that is entered comes as a
    /// batch of its own later; of the others nothing more is heard: what they
    /// lead to is listed where it is.
    pub(crate) links: Vec<PathBuf>,
    /// Entries neither counted nor followed: symlinks and junctions when links
    /// are not followed, sockets, devices - and, behind a followed link, folders
    /// that were read already. A delete still has to remove them.
    pub(crate) others: Vec<PathBuf>,
    /// What was not entered by intent: folders that are in `subdirs` too, and
    /// links (then in `others`) of which only their target could say more.
    pub(crate) not_entered: Vec<NotEntered>,
    /// What the user's ignore list left out: it is in none of the others.
    pub(crate) ignored: Option<LeftOut>,
    /// Entries (or this directory itself) that could not be read.
    pub(crate) skipped: u64,
}

/// Threads for a walk that is told no number and is on no hard disk: directory
/// listing is latency-bound, so twice the cores keeps fast SSDs busy.
pub(crate) fn default_threads() -> usize {
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
    (cores * 2).clamp(4, 64)
}

impl Batch {
    /// How many it holds, and itself.
    fn entries(&self) -> usize {
        1 + self.files.len() + self.subdirs.len() + self.links.len() + self.others.len()
    }

    /// `folder` is there and not entered.
    pub(crate) fn leave_out(&mut self, folder: PathBuf, reason: Reason) {
        self.subdirs.push(folder.clone());
        self.not_entered.push(NotEntered {
            path: folder,
            reason,
        });
    }

    /// `path` is on the user's ignore list.
    pub(crate) fn ignore(&mut self, path: PathBuf, folder: bool) {
        let one = LeftOut::one(path, folder);
        self.ignored = LeftOut::and(self.ignored.take(), Some(one));
    }

    pub(crate) fn new(dir: PathBuf) -> Batch {
        Batch {
            dir,
            files: Vec::new(),
            modified: Vec::new(),
            known: Vec::new(),
            numbers: Vec::new(),
            away: Vec::new(),
            subdirs: Vec::new(),
            links: Vec::new(),
            others: Vec::new(),
            not_entered: Vec::new(),
            ignored: None,
            skipped: 0,
        }
    }
}

/// So many entries wait at most for the caller, who may be slower than the walk: on a
/// busy machine half of a scan could wait, and need more memory than its tree. Far
/// more than wait where nothing holds it up, so it slows nothing down.
const WAIT_MOST: usize = if cfg!(test) { 64 } else { 1 << 17 };

/// The room for batches that are listed and not taken yet.
#[derive(Default)]
struct Room {
    waiting: Mutex<Waiting>,
    freed: Condvar,
    #[cfg(test)]
    order: tests::Order,
}

#[derive(Default)]
struct Waiting {
    entries: usize,
    /// Nobody takes any more.
    closed: bool,
    /// How many found no room and were not called since.
    #[cfg(test)]
    standing: usize,
}

impl Waiting {
    fn full(&self) -> bool {
        self.entries >= WAIT_MOST && !self.closed
    }
}

impl Room {
    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.waiting.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Wait until there is room, and take it. A batch is never cut, so the last one in
    /// may take more than there is.
    fn enter(&self, entries: usize) {
        let waiting = self.lock();
        #[cfg(test)]
        let waiting = tests::counted(waiting);
        let waiting = self.freed.wait_while(waiting, |w| w.full());
        waiting.unwrap_or_else(|e| e.into_inner()).entries += entries;
    }

    fn leave(&self, entries: usize) {
        let mut waiting = self.lock();
        let before = waiting.entries;
        waiting.entries -= entries;
        // Once for all of them, and not for each batch.
        if before >= WAIT_MOST / 2 && waiting.entries < WAIT_MOST / 2 {
            #[cfg(test)]
            {
                waiting.standing = 0;
            }
            self.freed.notify_all();
        }
    }
}

/// Lets all in when it goes, also in a panic: else the walk would wait forever.
struct Taking<'a>(&'a Room);

impl Drop for Taking<'_> {
    fn drop(&mut self) {
        self.0.lock().closed = true;
        self.0.freed.notify_all();
    }
}

/// A folder to be listed.
struct Dir {
    path: PathBuf,
    /// Its own path, which no link leads to - only kept where links are followed.
    real: Option<PathBuf>,
    depth: usize,
    on_network: bool,
    volume: Volume,
}

struct Ctx<'a> {
    root: &'a Path,
    rules: Rules,
    hide_held: bool,
    max_depth: Option<usize>,
    bounds: &'a Bounds,
    progress: &'a Progress,
    tx: mpsc::Sender<Batch>,
    room: &'a Room,
    /// The folders already entered, by their own paths — only kept when
    /// following links, where a link back up the tree would otherwise loop
    /// forever.
    seen: Mutex<HashSet<PathBuf>>,
    /// The links to folders met and not followed yet, by path.
    links: Mutex<BTreeMap<PathBuf, Dir>>,
}

impl Ctx<'_> {
    fn first_visit(&self, real: Option<&PathBuf>) -> bool {
        let Some(real) = real else { return true };
        let seen = self.seen.lock();
        seen.map_or(true, |mut s| s.insert(real.clone()))
    }

    /// The next link to a folder nobody has been in, in the order of their paths.
    fn next_link(&self) -> Option<Dir> {
        loop {
            let (_, dir) = self.links.lock().ok()?.pop_first()?;
            if self.progress.cancelled() {
                return None;
            }
            if self.first_visit(dir.real.as_ref()) {
                let volume = Volume::of(&dir.path);
                return Some(Dir { volume, ..dir });
            }
        }
    }
}

/// Walk `root`, calling `sink` on the caller's thread with each directory's
/// [`Batch`] as soon as it is listed (in no particular order). Honours
/// exclusions, max depth, link following and cancellation.
pub(crate) fn walk(
    root: &Path,
    opts: &Options,
    progress: &Progress,
    mut sink: impl FnMut(Batch),
) -> (Engine, Option<String>) {
    walk_dyn(root, opts, progress, &mut sink)
}

/// [`walk`] with a type-erased sink, so the MFT engine can hand folders it
/// cannot read itself back to the directory walk.
pub(crate) fn walk_dyn(
    root: &Path,
    opts: &Options,
    progress: &Progress,
    sink: &mut dyn FnMut(Batch),
) -> (Engine, Option<String>) {
    if !opts.ignore.is_empty() && Rules::new(root, opts).root_ignored() {
        let mut b = Batch::new(root.to_path_buf());
        b.ignore(root.to_path_buf(), true);
        sink(b);
        return (Engine::Walk, None);
    }
    let mut recorder = progress.recorder(root, opts);
    let done = walk_by(root, opts, progress, &mut |b| {
        if let Some(r) = &mut recorder {
            r.batch(&b);
        }
        sink(b);
    });
    progress.give_back(recorder);
    done
}

/// [`walk`] by the engine that is asked for, where that is possible.
fn walk_by(
    root: &Path,
    opts: &Options,
    progress: &Progress,
    sink: &mut dyn FnMut(Batch),
) -> (Engine, Option<String>) {
    // Why the MFT was asked for but not used.
    let mut fallback = None;
    // What was handed over cannot be taken back, so there is no changing over here.
    #[cfg(windows)]
    let pays = crate::mft::pays(root, opts) == crate::mft::Pays::Table;
    #[cfg(not(windows))]
    let pays = false;
    if opts.mft || pays {
        #[cfg(windows)]
        if opts.follow_symlinks {
            fallback = Some("links are followed only by the directory walk".to_string());
        } else {
            match crate::mft::walk(root, opts, progress, sink) {
                Ok(()) => return (Engine::Mft, None),
                Err(e) => fallback = opts.mft.then(|| e.to_string()),
            }
        }
        #[cfg(not(windows))]
        {
            fallback = Some("the MFT engine exists on Windows only".to_string());
        }
    }
    let real = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let bounds = Bounds::new(root, &real, opts);
    walk_in(root, real, opts, &bounds, progress, sink);
    (Engine::Walk, fallback)
}

/// The directory walk itself, within `bounds`. `real`: the root's own path.
fn walk_in(
    root: &Path,
    real: PathBuf,
    opts: &Options,
    bounds: &Bounds,
    progress: &Progress,
    sink: &mut dyn FnMut(Batch),
) {
    walk_into(&Room::default(), root, real, opts, bounds, progress, sink)
}

/// [`walk_in`], with the room its batches wait in.
fn walk_into(
    room: &Room,
    root: &Path,
    real: PathBuf,
    opts: &Options,
    bounds: &Bounds,
    progress: &Progress,
    sink: &mut dyn FnMut(Batch),
) {
    let threads = crate::disk::listers(opts.threads, root);
    let (tx, rx) = mpsc::channel();
    let ctx = Ctx {
        root,
        rules: Rules::new(root, opts),
        hide_held: opts.hide_held,
        max_depth: opts.max_depth,
        bounds,
        progress,
        tx,
        room,
        seen: Mutex::default(),
        links: Mutex::default(),
    };
    let start = Dir {
        path: root.to_path_buf(),
        real: opts.follow_symlinks.then_some(real),
        depth: 0,
        on_network: bounds.root_on_network(),
        volume: Volume::of(root),
    };
    ctx.first_visit(start.real.as_ref());
    std::thread::scope(|ts| {
        ts.spawn(move || {
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .thread_name(|i| format!("diskghost-walk-{i}"))
                .build();
            let ctx = &ctx;
            let mut next = Some(start);
            while let Some(dir) = next {
                match &pool {
                    Ok(pool) => pool.scope(|s| visit(s, ctx, dir)),
                    Err(_) => rayon::scope(|s| visit(s, ctx, dir)),
                }
                next = ctx.next_link();
            }
            // `ctx` (and with it the sender) drops here, ending the receiver loop.
        });
        let taking = Taking(room);
        for batch in rx {
            #[cfg(test)]
            room.before_taking();
            taking.0.leave(batch.entries());
            sink(batch);
        }
    });
}

/// Whether `folder` has the name of a holding folder.
pub(crate) fn is_held(folder: &Path) -> bool {
    folder.file_name().is_some_and(|n| n == crate::HELD_DIR)
}

/// How a tree was read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    /// Directory by directory.
    Walk,
    /// From the NTFS Master File Table (Windows only).
    #[cfg_attr(not(windows), allow(dead_code))]
    Mft,
}

fn visit<'s, 'c: 's>(s: &rayon::Scope<'s>, ctx: &'c Ctx<'c>, dir: Dir) {
    if ctx.progress.cancelled() {
        return;
    }
    let b = match system::entries(&dir.path) {
        Ok(entries) => list(ctx, dir, entries, &mut |sub| {
            s.spawn(move |s| visit(s, ctx, sub));
        }),
        Err(_) => Batch {
            skipped: 1,
            ..Batch::new(dir.path)
        },
    };
    #[cfg(test)]
    let _passed = ctx.room.turn(b.dir == ctx.root);
    ctx.room.enter(b.entries());
    let _ = ctx.tx.send(b);
}

/// What the `entries` of `dir` are; every folder to go on with is given to
/// `enter` as soon as it is met.
fn list(
    ctx: &Ctx<'_>,
    dir: Dir,
    entries: impl Iterator<Item = std::io::Result<Found>>,
    enter: &mut dyn FnMut(Dir),
) -> Batch {
    let mut b = Batch::new(dir.path);
    let follow = dir.real.is_some();
    // Entries of this directory sit at `depth + 1`; descend only while the
    // next level is still within `max_depth` (the root is depth 0).
    let child_depth = dir.depth + 1;
    let descend = ctx.max_depth.is_none_or(|m| child_depth < m);
    let mut bytes = 0u64;
    for entry in entries {
        // Each entry can cost a look at the disk, so each one asks.
        if ctx.progress.cancelled() {
            break;
        }
        let Ok(entry) = entry else {
            b.skipped += 1;
            continue;
        };
        let path = entry.path();
        if ctx.rules.excluded(&path) {
            continue;
        }
        let Some(kind) = entry.kind() else {
            b.skipped += 1;
            continue;
        };
        let real = dir
            .real
            .as_ref()
            .and_then(|d| Some(d.join(path.file_name()?)));
        if matches!(kind, Kind::Dir | Kind::File) && ctx.rules.ignored(&path, real.as_deref()) {
            b.ignore(path, kind == Kind::Dir);
            continue;
        }
        let measured = match kind {
            Kind::Link => {
                // Only where links are followed is there an own path to go by.
                let Some(link) = real else {
                    b.others.push(path);
                    continue;
                };
                let (folder, reason) = match ctx.bounds.follow(&link) {
                    Leads::Nowhere => {
                        b.skipped += 1;
                        continue;
                    }
                    Leads::Network { folder, why } => (folder, Some(why)),
                    Leads::To(to, meta) => {
                        if ctx.rules.ignored(&path, Some(&to)) || ctx.rules.within_ignored(&to) {
                            b.ignore(path, meta.is_dir());
                            continue;
                        }
                        if ctx.bounds.other_device(|| system::device(&meta, &to)) {
                            (meta.is_dir(), Some(Reason::OtherFileSystem))
                        } else if meta.is_file() {
                            (false, None)
                        } else if !meta.is_dir() {
                            b.others.push(path);
                            continue;
                        } else {
                            // Entered in its turn, when all that is really there was.
                            let on_network = ctx.bounds.lies_on_network(&to);
                            let looped = on_network && ctx.bounds.repeats(ctx.root, &path);
                            if looped {
                                (true, Some(Reason::Loop))
                            } else {
                                if descend {
                                    let dir = Dir {
                                        path: path.clone(),
                                        real: Some(to),
                                        depth: child_depth,
                                        on_network,
                                        volume: Volume::default(),
                                    };
                                    if let Ok(mut links) = ctx.links.lock() {
                                        links.insert(path.clone(), dir);
                                    }
                                    b.links.push(path);
                                } else {
                                    b.subdirs.push(path);
                                }
                                continue;
                            }
                        }
                    }
                };
                if let Some(reason) = reason {
                    let list = if folder {
                        &mut b.subdirs
                    } else {
                        &mut b.others
                    };
                    list.push(path.clone());
                    b.not_entered.push(NotEntered { path, reason });
                    continue;
                }
                system::measure_target(&link)
            }
            Kind::Dir if ctx.hide_held && is_held(&path) => {
                b.leave_out(path, Reason::Held);
                continue;
            }
            Kind::Dir => {
                let at = real.as_ref().unwrap_or(&path);
                let on_network = dir.on_network || ctx.bounds.is_network(at);
                let device = || entry.device();
                if let Some(reason) =
                    ctx.bounds
                        .stops(ctx.root, &path, real.as_ref(), on_network, device)
                {
                    b.subdirs.push(path.clone());
                    b.not_entered.push(NotEntered { path, reason });
                    continue;
                }
                if descend {
                    if !ctx.first_visit(real.as_ref()) {
                        b.others.push(path);
                        continue;
                    }
                    enter(Dir {
                        path: path.clone(),
                        real,
                        depth: child_depth,
                        on_network,
                        volume: dir.volume,
                    });
                }
                b.subdirs.push(path);
                continue;
            }
            Kind::File => entry.measure(dir.volume, follow),
            Kind::Other => {
                b.others.push(path);
                continue;
            }
        };
        let Some(m) = measured else {
            b.skipped += 1;
            continue;
        };
        bytes += m.size;
        b.modified.push(m.modified);
        b.known.push(m.known);
        b.numbers.push(m.number);
        b.away.push(m.away);
        b.files.push(FileEntry {
            path,
            size: m.size,
            logical_size: m.length,
            counted: true,
        });
    }
    ctx.progress
        .files
        .fetch_add(b.files.len() as u64, Ordering::Relaxed);
    ctx.progress.bytes.fetch_add(bytes, Ordering::Relaxed);
    b
}

/// What the listing, or a look, says of a file.
struct Measured {
    size: u64,
    length: u64,
    modified: u64,
    known: Option<Known>,
    /// Its number on its volume, 0 where nobody says it.
    number: u64,
    /// Its content is kept in the cloud.
    away: bool,
}

#[cfg(windows)]
mod system {
    use super::{modified_ns, Measured};
    use crate::listing::{opened, unix_ns, Entries, Entry, ATTRIBUTES, ELSEWHERE};
    use crate::names::{numbered, Known};
    use crate::{compressed_size, on_disk_size, size_by_attributes};
    use std::os::windows::fs::MetadataExt;
    use std::path::{Path, PathBuf};

    pub(super) use crate::listing::Volume;

    #[derive(Clone, Copy, PartialEq, Eq)]
    pub(super) enum Kind {
        File,
        Dir,
        Link,
        /// Nothing is of another kind here.
        #[allow(dead_code)]
        Other,
    }

    pub(super) enum Found {
        Listed(Entry),
        /// Of a file system that cannot be listed with the file numbers.
        Plain(Box<std::fs::DirEntry>),
    }

    pub(super) fn entries(
        dir: &Path,
    ) -> std::io::Result<Box<dyn Iterator<Item = std::io::Result<Found>>>> {
        match Entries::open(dir) {
            Ok(all) => Ok(Box::new(all.map(|e| e.map(Found::Listed)))),
            Err(_) => {
                let all = std::fs::read_dir(dir)?;
                Ok(Box::new(all.map(|e| e.map(|e| Found::Plain(e.into())))))
            }
        }
    }

    impl Found {
        pub(super) fn path(&self) -> PathBuf {
            match self {
                Found::Listed(e) => e.path.clone(),
                Found::Plain(e) => e.path(),
            }
        }

        pub(super) fn kind(&self) -> Option<Kind> {
            let (link, dir) = match self {
                Found::Listed(e) => (e.is_link(), e.is_dir()),
                Found::Plain(e) => {
                    let kind = e.file_type().ok()?;
                    (kind.is_symlink(), kind.is_dir())
                }
            };
            Some(match (link, dir) {
                (true, _) => Kind::Link,
                (_, true) => Kind::Dir,
                _ => Kind::File,
            })
        }

        /// Only a link leads to another volume here, so nothing else is asked.
        pub(super) fn device(&self) -> Option<u64> {
            None
        }

        /// The listing does not say whether a file has other names: every one is
        /// known where that can be.
        pub(super) fn measure(&self, volume: Volume, follow: bool) -> Option<Measured> {
            static ASK: std::sync::LazyLock<bool> =
                std::sync::LazyLock::new(|| std::env::var_os("ASK_ALL").is_some());
            match self {
                Found::Listed(e) => {
                    let length = u64::try_from(e.length).unwrap_or(0);
                    let known = if volume.hard_links || follow {
                        numbered(volume.serial, e.number)
                    } else {
                        None
                    };
                    // Windows hides that it keeps a file compressed (CompactOS,
                    // `compact /exe`). All the listing tells is that nothing is
                    // set aside for its length.
                    let hidden = volume.hard_links && length > 0 && (e.allocation == 0 || *ASK);
                    let size = if hidden {
                        compressed_size(&e.path).unwrap_or(length)
                    } else {
                        size_by_attributes(e.attributes, length, &e.path)
                    };
                    Some(Measured {
                        size,
                        length,
                        modified: unix_ns(e.written),
                        known: known.map(|id| Known { id, by_link: false }),
                        number: e.number,
                        away: e.attributes & ELSEWHERE != 0,
                    })
                }
                Found::Plain(e) => {
                    let meta = e.metadata().ok()?;
                    Some(Measured {
                        size: size_by_attributes(meta.file_attributes(), meta.len(), &e.path()),
                        length: meta.len(),
                        modified: modified_ns(&meta),
                        known: None,
                        number: 0,
                        away: meta.file_attributes() & ELSEWHERE != 0,
                    })
                }
            }
        }
    }

    /// The file a link leads to.
    pub(super) fn measure_target(link: &Path) -> Option<Measured> {
        let file = opened(link, ATTRIBUTES, 0).ok()?;
        let meta = file.metadata().ok()?;
        let id = crate::dupes::file_id(&file).and_then(|(volume, n)| numbered(volume, n));
        Some(Measured {
            size: on_disk_size(&meta, link),
            length: meta.len(),
            modified: modified_ns(&meta),
            known: id.map(|id| Known { id, by_link: true }),
            number: id.map_or(0, |id| id.1),
            away: meta.file_attributes() & ELSEWHERE != 0,
        })
    }

    pub(super) fn device(_meta: &std::fs::Metadata, path: &Path) -> Option<u64> {
        crate::bounds::device_at(path)
    }
}

#[cfg(not(windows))]
mod system {
    use super::{modified_ns, Measured};
    use crate::names::Known;
    use crate::on_disk_size;
    use std::fs::{DirEntry, Metadata};
    use std::path::{Path, PathBuf};

    #[derive(Clone, Copy, PartialEq, Eq)]
    pub(super) enum Kind {
        File,
        Dir,
        Link,
        Other,
    }

    /// Every file says its own.
    #[derive(Clone, Copy, Default)]
    pub(super) struct Volume(());
    impl Volume {
        pub(super) fn of(_path: &Path) -> Volume {
            Volume(())
        }
    }

    pub(super) enum Found {
        /// With all that is asked of a file.
        #[cfg(target_os = "macos")]
        Listed(crate::bulk::Entry),
        Plain(DirEntry),
    }

    #[cfg(not(target_os = "macos"))]
    pub(super) fn entries(
        dir: &Path,
    ) -> std::io::Result<impl Iterator<Item = std::io::Result<Found>>> {
        Ok(std::fs::read_dir(dir)?.map(|e| e.map(Found::Plain)))
    }

    #[cfg(target_os = "macos")]
    pub(super) fn entries(
        dir: &Path,
    ) -> std::io::Result<Box<dyn Iterator<Item = std::io::Result<Found>>>> {
        match crate::bulk::Entries::open(dir) {
            Ok(all) => Ok(Box::new(all.map(|e| e.map(Found::Listed)))),
            // Not every file system can be asked that way.
            Err(_) => {
                let all = std::fs::read_dir(dir)?;
                Ok(Box::new(all.map(|e| e.map(Found::Plain))))
            }
        }
    }

    impl Found {
        pub(super) fn path(&self) -> PathBuf {
            match self {
                #[cfg(target_os = "macos")]
                Found::Listed(e) => e.path.clone(),
                Found::Plain(e) => e.path(),
            }
        }

        pub(super) fn kind(&self) -> Option<Kind> {
            let kind = match self {
                #[cfg(target_os = "macos")]
                Found::Listed(e) => {
                    return Some(match e.kind()? {
                        crate::bulk::Kind::File => Kind::File,
                        crate::bulk::Kind::Dir => Kind::Dir,
                        crate::bulk::Kind::Link => Kind::Link,
                        crate::bulk::Kind::Other => Kind::Other,
                    })
                }
                Found::Plain(e) => e.file_type().ok()?,
            };
            Some(if kind.is_symlink() {
                Kind::Link
            } else if kind.is_dir() {
                Kind::Dir
            } else if kind.is_file() {
                Kind::File
            } else {
                Kind::Other
            })
        }

        pub(super) fn device(&self) -> Option<u64> {
            // The folder itself is asked: a listing can say what lies below a mount.
            let meta = match self {
                #[cfg(target_os = "macos")]
                Found::Listed(e) => std::fs::symlink_metadata(&e.path),
                Found::Plain(e) => e.metadata(),
            };
            device(&meta.ok()?, Path::new(""))
        }

        pub(super) fn measure(&self, _volume: Volume, follow: bool) -> Option<Measured> {
            match self {
                #[cfg(target_os = "macos")]
                Found::Listed(e) => {
                    let facts = e.facts()?;
                    let twice = facts.names > 1 || follow;
                    let id = twice.then(|| crate::names::numbered(facts.device, facts.number));
                    Some(Measured {
                        size: facts.allocated,
                        length: facts.length,
                        modified: facts.modified,
                        known: id.flatten().map(|id| Known { id, by_link: false }),
                        number: facts.number,
                        away: facts.in_cloud,
                    })
                }
                Found::Plain(e) => {
                    let meta = e.metadata().ok()?;
                    Some(measured(&meta, &e.path(), follow, false))
                }
            }
        }
    }

    fn measured(meta: &Metadata, path: &Path, follow: bool, by_link: bool) -> Measured {
        Measured {
            size: on_disk_size(meta, path),
            length: meta.len(),
            modified: modified_ns(meta),
            known: id(meta, follow).map(|id| Known { id, by_link }),
            #[cfg(unix)]
            number: std::os::unix::fs::MetadataExt::ino(meta),
            #[cfg(not(unix))]
            number: 0,
            away: super::in_the_cloud(meta),
        }
    }

    /// Only a file that can be met twice: it says it has other names, or a
    /// followed link may lead to it.
    #[cfg(unix)]
    fn id(meta: &Metadata, follow: bool) -> Option<crate::names::Id> {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() < 2 && !follow {
            return None;
        }
        crate::names::numbered(meta.dev(), meta.ino())
    }
    #[cfg(not(unix))]
    fn id(_meta: &Metadata, _follow: bool) -> Option<crate::names::Id> {
        None
    }

    /// The file a link leads to.
    pub(super) fn measure_target(link: &Path) -> Option<Measured> {
        let meta = std::fs::metadata(link).ok()?;
        Some(measured(&meta, link, true, true))
    }

    #[cfg(unix)]
    pub(super) fn device(meta: &Metadata, _path: &Path) -> Option<u64> {
        crate::bounds::device(meta)
    }
    #[cfg(not(unix))]
    pub(super) fn device(_meta: &Metadata, _path: &Path) -> Option<u64> {
        None
    }
}

/// Whether the content of a file is only in the cloud, by what the system says of it.
#[cfg(not(windows))]
pub(crate) fn in_the_cloud(meta: &std::fs::Metadata) -> bool {
    #[cfg(target_os = "macos")]
    {
        const DATALESS: u32 = 0x4000_0000;
        std::os::macos::fs::MetadataExt::st_flags(meta) & DATALESS != 0
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = meta;
        false
    }
}

/// Modification time in nanoseconds since the Unix epoch (0 if unknown).
pub(crate) fn modified_ns(meta: &std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    /// A folder that goes with the test, also where that fails or ends early.
    struct Folder(PathBuf);

    impl std::ops::Deref for Folder {
        type Target = PathBuf;
        fn deref(&self) -> &PathBuf {
            &self.0
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    fn tmpdir(label: &str) -> Folder {
        let d = std::env::temp_dir().join(format!("diskghost-walk-{}-{label}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Folder(std::fs::canonicalize(&d).unwrap())
    }

    fn write(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, [7u8; 5000]).unwrap();
    }

    /// The folders entered, and those left out, below `root`.
    fn walked(root: &Path, opts: &Options, bounds: &Bounds) -> (Vec<String>, Vec<NotEntered>) {
        let (mut dirs, mut left_out) = (Vec::new(), Vec::new());
        let mut sink = |b: Batch| {
            let below = b.dir.strip_prefix(root).unwrap();
            dirs.push(below.to_string_lossy().replace('\\', "/"));
            for n in &b.not_entered {
                assert!(b.subdirs.contains(&n.path) || b.others.contains(&n.path));
            }
            left_out.extend(b.not_entered);
        };
        let p = Progress::default();
        walk_in(root, root.to_path_buf(), opts, bounds, &p, &mut sink);
        dirs.sort();
        left_out.sort_by(|a, b| a.path.cmp(&b.path));
        (dirs, left_out)
    }

    #[test]
    fn a_network_drive_below_is_named_and_not_entered() {
        let d = tmpdir("network");
        write(&d.join("own/a.bin"));
        write(&d.join("mnt/nas/deep/b.bin"));
        let nas = d.join("mnt/nas");
        let opts = Options::default();
        let (dirs, left_out) = walked(&d, &opts, &Bounds::with_network(&[&nas], false));
        assert_eq!(dirs, ["", "mnt", "own"]);
        let reason = Reason::Network;
        assert_eq!(
            left_out,
            [NotEntered {
                path: nas.clone(),
                reason
            }]
        );
        // Asked for, it is entered.
        let (dirs, left_out) = walked(&d, &opts, &Bounds::with_network(&[&nas], true));
        assert_eq!(dirs, ["", "mnt", "mnt/nas", "mnt/nas/deep", "own"]);
        assert!(left_out.is_empty());
    }

    #[test]
    fn a_network_drive_that_repeats_itself_ends() {
        let d = tmpdir("loop");
        write(&d.join("nas/x/y/x/y/x/y/x/y/a.bin"));
        write(&d.join("own/x/y/x/y/x/y/x/y/a.bin"));
        let bounds = Bounds::with_network(&[&d.join("nas")], true);
        let (dirs, left_out) = walked(&d, &Options::default(), &bounds);
        assert!(dirs.contains(&"own/x/y/x/y/x/y/x/y".to_string()));
        assert!(!dirs.contains(&"nas/x/y/x/y/x/y".to_string()), "{dirs:?}");
        assert_eq!(left_out.len(), 1);
        assert_eq!(left_out[0].reason, Reason::Loop);
    }

    #[cfg(unix)]
    #[test]
    fn a_followed_link_to_a_network_drive_is_not_entered() {
        use std::os::unix::fs::symlink;
        let d = tmpdir("netlink");
        let away = tmpdir("netlink-away");
        write(&away.join("nas/deep/b.bin"));
        write(&away.join("local/c.bin"));
        std::fs::create_dir_all(d.join("sub")).unwrap();
        symlink(away.join("nas"), d.join("whole")).unwrap();
        symlink(away.join("nas/deep"), away.join("deep-link")).unwrap();
        // By way of another link, and to a file.
        symlink(away.join("deep-link"), d.join("sub/deep")).unwrap();
        symlink(away.join("deep-link/b.bin"), d.join("sub/file")).unwrap();
        symlink(away.join("local"), d.join("local")).unwrap();
        let opts = Options {
            follow_symlinks: true,
            ..Options::default()
        };
        let nas = away.join("nas");
        let (dirs, left_out) = walked(&d, &opts, &Bounds::with_network(&[&nas], false));
        assert_eq!(dirs, ["", "local", "sub"]);
        let paths: Vec<_> = left_out.iter().map(|n| n.path.clone()).collect();
        assert_eq!(
            paths,
            [d.join("sub/deep"), d.join("sub/file"), d.join("whole")]
        );
        let (dirs, _) = walked(&d, &opts, &Bounds::with_network(&[&nas], true));
        // The first of two ways to a folder is the one taken, every time.
        assert_eq!(dirs, ["", "local", "sub", "sub/deep", "whole"]);
    }

    /// As CompactOS keeps programs. A folder's listing does not say it.
    #[cfg(windows)]
    #[test]
    fn a_file_windows_keeps_compressed_counts_what_it_takes() {
        let d = tmpdir("compact");
        let (plain, small) = (d.join("plain.bin"), d.join("small.bin"));
        for path in [&plain, &small] {
            std::fs::write(path, vec![7u8; 1 << 20]).unwrap();
        }
        let done = std::process::Command::new("compact")
            .args(["/c", "/exe:xpress4k"])
            .arg(
                d.join("small.bin")
                    .to_str()
                    .unwrap()
                    .trim_start_matches(r"\\?\"),
            )
            .output()
            .unwrap();
        let mut sizes = Vec::new();
        walk(&d, &Options::default(), &Progress::default(), |b| {
            let of = |f: &FileEntry| (f.path.clone(), f.size, f.logical_size);
            sizes.extend(b.files.iter().map(of));
        });
        sizes.sort();
        std::fs::remove_dir_all(&*d).unwrap();
        assert_eq!(sizes[0], (plain, 1 << 20, 1 << 20));
        assert_eq!((&sizes[1].0, sizes[1].2), (&small, 1 << 20));
        let took = sizes[1].1;
        assert!(took > 0 && took < 1 << 19, "{took} {done:?}");
    }

    #[cfg(windows)]
    #[test]
    fn a_followed_link_to_a_server_is_not_asked() {
        let d = tmpdir("unc");
        write(&d.join("own/a.bin"));
        // No such server: asking for it would take seconds.
        let (link, server) = (d.join("share"), r"\\diskghost-no-such-server.invalid\share");
        if std::os::windows::fs::symlink_dir(server, &link).is_err() {
            return; // links need a right here that not everyone has
        }
        let walk = |follow_symlinks| {
            let opts = Options {
                follow_symlinks,
                ..Options::default()
            };
            walked(&d, &opts, &Bounds::new(&d, &d, &opts))
        };
        // By way of another link too, which is on this machine.
        let second = d.join("to-share");
        std::os::windows::fs::symlink_dir(&link, &second).unwrap();
        assert_eq!(walk(false), (vec!["".into(), "own".into()], vec![]));
        let (dirs, left_out) = walk(true);
        assert_eq!(dirs, ["", "own"]);
        let named = [&link, &second].map(|path| NotEntered {
            path: path.clone(),
            reason: Reason::Network,
        });
        assert_eq!(left_out, named);
        std::fs::remove_dir(&second).unwrap();
        std::fs::remove_dir(&link).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn one_file_system_is_not_left() {
        // Everywhere: /dev is a file system of its own, and /dev/shm another.
        let (dev, shm) = (Path::new("/dev"), PathBuf::from("/dev/shm"));
        if !crate::mounts::mounts().iter().any(|m| m.point == shm) {
            return;
        }
        let walk = |one_file_system| {
            let opts = Options {
                one_file_system,
                max_depth: Some(2),
                ..Options::default()
            };
            walked(dev, &opts, &Bounds::new(dev, dev, &opts))
        };
        let (dirs, left_out) = walk(true);
        assert!(!dirs.contains(&"shm".to_string()));
        assert!(left_out.contains(&NotEntered {
            path: shm,
            reason: Reason::OtherFileSystem
        }));
        assert!(walk(false).0.contains(&"shm".to_string()));
    }

    /// `/Users` and `/System/Volumes/Data/Users` are one folder there.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_mac_is_walked_once() {
        use std::os::unix::fs::MetadataExt;
        let root = Path::new("/");
        for follow_symlinks in [false, true] {
            let opts = Options {
                max_depth: Some(5),
                follow_symlinks,
                ..Options::default()
            };
            let (dirs, left_out) = walked(root, &opts, &Bounds::new(root, root, &opts));
            let has = |d: &str| dirs.iter().any(|x| x == d);
            assert!(has("Users") && has("System/Volumes/Data"));
            assert!(!has("System/Volumes/Data/Users"));
            assert!(left_out.contains(&NotEntered {
                path: "/System/Volumes/Data/Users".into(),
                reason: Reason::ShownElsewhere
            }));
            // Nothing of that volume twice, by the file numbers.
            let data = std::fs::metadata("/System/Volumes/Data").unwrap().dev();
            let mut seen = std::collections::HashMap::new();
            for d in &dirs {
                let Ok(m) = std::fs::metadata(root.join(d)) else {
                    continue;
                };
                if m.dev() == data {
                    if let Some(other) = seen.insert(m.ino(), d) {
                        panic!("{other} and {d} are one folder");
                    }
                }
            }
            assert!(seen.len() > 100, "{} folders", seen.len());
        }
        // Where the walk begins inside, there is only the one way.
        let data = Path::new("/System/Volumes/Data");
        let opts = Options {
            max_depth: Some(2),
            ..Options::default()
        };
        let (dirs, _) = walked(data, &opts, &Bounds::new(data, data, &opts));
        assert!(dirs.iter().any(|d| d == "Users"));
    }

    /// Who is the first to hand its batch over: that hangs on which thread is faster, so
    /// a test says it.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum First {
        Root,
        Folder,
        /// So many folders that the room is full. Then the root comes, and the caller
        /// takes nothing before both threads stand at the door.
        Full,
    }

    /// What is in the folder of `walk_until_full`: 100 folders of 4 files and itself.
    const ALL: usize = 100 * 5 + 101;

    const ORDERS: [First; 3] = [First::Root, First::Folder, First::Full];

    /// Where no test says it, nobody waits.
    #[derive(Default)]
    pub(super) struct Order {
        first: Option<First>,
        passed: AtomicBool,
        taken: AtomicBool,
    }

    /// The first is handed over when this goes.
    pub(super) struct Passed<'a>(&'a Order);

    impl Drop for Passed<'_> {
        fn drop(&mut self) {
            self.0.passed.store(true, Ordering::Release);
        }
    }

    /// One more stands at the door, if there is no room.
    pub(super) fn counted(mut waiting: MutexGuard<'_, Waiting>) -> MutexGuard<'_, Waiting> {
        waiting.standing += usize::from(waiting.full());
        waiting
    }

    fn wait_until(so: impl Fn() -> bool) {
        while !so() {
            std::thread::yield_now();
        }
    }

    impl Room {
        pub(super) fn turn(&self, root: bool) -> Passed<'_> {
            match self.order.first {
                Some(First::Full) if root => {
                    wait_until(|| self.lock().entries >= WAIT_MOST);
                }
                Some(first) if first != First::Full && root != (first == First::Root) => {
                    wait_until(|| self.order.passed.load(Ordering::Acquire));
                }
                _ => {}
            }
            Passed(&self.order)
        }

        pub(super) fn before_taking(&self) {
            let first = !self.order.taken.swap(true, Ordering::Relaxed);
            if first && self.order.first == Some(First::Full) {
                wait_until(|| {
                    let waiting = self.lock();
                    waiting.standing == 2 || waiting.entries == ALL
                });
            }
        }
    }

    /// A walk over 100 folders of 4 files by 2 threads, whose caller has taken one batch
    /// and takes no more until a thread stands at the door, which only the caller can
    /// open. One always comes to stand there, whoever was first: the root has 101
    /// entries, the others have 500, and the room 64. That the room is full is no such
    /// thing: it can have been before the first was taken, and has 60 from then on.
    /// Without a bound nobody stands there: then all is waiting, and that is seen.
    fn walk_until_full(name: &str, first: First, mut then: impl FnMut(Batch, &Progress)) {
        let d = tmpdir(name);
        for i in 0..400 {
            write(&d.join(format!("{}/{i}.bin", i % 100)));
        }
        let (progress, bounds) = (Progress::default(), Bounds::with_network(&[], false));
        let opts = Options {
            threads: Some(2),
            ..Options::default()
        };
        let room = Room {
            order: Order {
                first: Some(first),
                ..Order::default()
            },
            ..Room::default()
        };
        let mut begun = false;
        walk_into(&room, &d, d.clone(), &opts, &bounds, &progress, &mut |b| {
            if !std::mem::replace(&mut begun, true) {
                assert_eq!(b.dir == *d, first == First::Root);
                wait_until(|| {
                    let waiting = room.lock();
                    waiting.standing > 0 || waiting.entries + b.entries() == ALL
                });
            }
            then(b, &progress);
        });
    }

    /// A caller that is slower than the walk: it waits, and nothing is lost.
    #[test]
    fn what_waits_for_a_slow_caller_is_bounded() {
        for first in ORDERS {
            let (mut taken, mut most) = (0, 0);
            walk_until_full("slow", first, |b, progress| {
                if taken == 0 {
                    // Without a bound the walk would go on now.
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                taken += b.files.len() as u64;
                most = most.max(progress.files().saturating_sub(taken));
            });
            assert_eq!(taken, 400);
            // What waits, and the folder each of the two has just listed.
            assert!(most <= WAIT_MOST as u64 + 2 * 5, "{most} waited");
        }
    }

    /// One that fails does not leave the walk waiting for it.
    #[test]
    fn a_caller_that_fails_ends_the_walk() {
        for first in ORDERS {
            let failed = std::panic::catch_unwind(|| {
                walk_until_full("fails", first, |_, _| panic!("on purpose"));
            });
            let why = failed.unwrap_err();
            assert_eq!(why.downcast_ref(), Some(&"on purpose"));
        }
        let left =
            std::env::temp_dir().join(format!("diskghost-walk-{}-fails", std::process::id()));
        assert!(!left.exists());
    }

    #[test]
    fn cancel_is_asked_at_every_entry() {
        let d = tmpdir("cancel");
        for i in 0..500 {
            write(&d.join(format!("{i}.bin")));
        }
        let (progress, bounds) = (Progress::default(), Bounds::with_network(&[], false));
        let (tx, _rx) = mpsc::channel();
        let ctx = Ctx {
            root: &d,
            rules: Rules::new(&d, &Options::default()),
            hide_held: false,
            max_depth: None,
            bounds: &bounds,
            progress: &progress,
            tx,
            room: &Room::default(),
            seen: Mutex::default(),
            links: Mutex::default(),
        };
        let dir = Dir {
            path: d.clone(),
            real: None,
            depth: 0,
            on_network: false,
            volume: Volume::default(),
        };
        // Cancelled while the tenth entry is on its way.
        let entries = system::entries(&d).unwrap().enumerate().map(|(i, e)| {
            if i == 9 {
                progress.cancel();
            }
            e
        });
        let b = list(&ctx, dir, entries, &mut |_| {});
        assert_eq!(b.files.len(), 9);
    }
}
