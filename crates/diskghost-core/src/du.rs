//! What `du` would say of a folder, to the byte - without asking file by file.
//!
//! A scan answers "what takes the space" and is allowed to simplify: a file's
//! length stands for its space, and a file with two names counts twice. `du`
//! does neither, so a program that wants to stand in for `du` needs other
//! figures. [`du`] counts, for each path given:
//!
//!   * `allocated` - what the file system set aside, each file once however
//!     many names it has, and the folders' own space with it (`du -s`);
//!   * `apparent` - the lengths, each file once (`du -s --apparent-size`);
//!   * `length` - the lengths, each *name* counted (a sum over a listing).
//!
//! On Windows one directory is read in one go with everything that takes: name,
//! length, allocation and file id, so files are opened only where the listing
//! cannot be trusted: where it says so itself, and where it gives two names of one
//! file different figures. Allocation is rounded up to 1 KB per entry, as Git for
//! Windows' and Cygwin's `du` count their blocks.
//!
//! Links are never followed (the path given is). What makes the figures no
//! longer `du`'s is counted instead of hidden: `skipped`, `odd`, `links`,
//! `shared`. Of paths that lie in each other, what is in both is in the figure of
//! the one given first.

use std::collections::hash_map::Entry;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use serde::Serialize;

use crate::names::Id;

/// The figures of one path.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct DuPath {
    #[serde(serialize_with = "crate::shown::path")]
    pub path: PathBuf,
    /// Allocated bytes, each file once, folders included.
    pub allocated: u64,
    /// Lengths, each file once (on Unix with the folders' own, as `du` has it).
    pub apparent: u64,
    /// Lengths of the files by every name they are listed under.
    pub length: u64,
    /// Names of files.
    pub files: u64,
    /// Folders below the path.
    pub dirs: u64,
    /// Links and junctions below it - counted, never followed.
    pub links: u64,
    /// Those of `links` that stand for a file.
    pub file_links: u64,
    /// Entries of a kind not known here (sockets, devices, mounted volumes, a
    /// link only Cygwin knows as one):
    /// with one, no figure is sure to be `du`'s.
    pub odd: u64,
    /// Folders that could not be read.
    pub skipped: u64,
    /// The folders right below, in the order the file system lists them; only
    /// where asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub children: Option<Vec<DuChild>>,
}

/// A folder right below a path, everything in it counted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DuChild {
    #[serde(serialize_with = "crate::shown::path")]
    pub path: PathBuf,
    pub allocated: u64,
    pub apparent: u64,
}

/// What [`du`] found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct DuReport {
    pub paths: Vec<DuPath>,
    /// One file is in two of the parts told apart here, by two names or because
    /// one path lies in the other: it is counted in one of them - of two paths the
    /// one given first, of two children one by chance.
    pub shared: bool,
}

/// One entry of a folder, as its listing has it.
struct Item {
    path: PathBuf,
    kind: ItemKind,
    /// The length the listing says.
    length: u64,
    /// The length and the allocation as they are now.
    apparent: u64,
    allocated: u64,
    /// The file itself said so. A listing has the figures of the last time the file was
    /// closed by that very name, which can be long ago.
    sure: bool,
    /// Set where the file may be met again.
    id: Option<Id>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ItemKind {
    File,
    Dir,
    /// `file`: to a file, as far as the entry says - elsewhere than on Windows it does not.
    Link {
        file: bool,
    },
    Odd,
}

/// What a folder says: its entries, and its own space.
struct Listing {
    items: Vec<Item>,
    apparent: u64,
    allocated: u64,
}

/// The sums of one part told apart: a path, or a folder right below it.
#[derive(Default)]
struct Part {
    allocated: AtomicU64,
    apparent: AtomicU64,
}

/// What was counted of a file, by the first of its names. Small, as there can be
/// millions on Windows.
#[derive(Clone, Copy)]
struct Counted {
    apparent: u64,
    /// The allocation in KB, which it is rounded to. [`Counted::LARGE`]: 4 TB or more, and
    /// how much stands in [`Seen::large`].
    kilobytes: u32,
    /// The part it was counted in, and whether the figures are sure (the lowest bit).
    part: u32,
}

impl Counted {
    const LARGE: u32 = u32::MAX;

    fn new(item: &Item, part: u32) -> Counted {
        Counted {
            apparent: item.apparent,
            kilobytes: u32::try_from(item.allocated / 1024).unwrap_or(Self::LARGE),
            part: part << 1 | u32::from(item.sure),
        }
    }
    fn sure(self) -> bool {
        self.part & 1 != 0
    }
}

/// What a part has too much or too little.
struct Mend {
    part: u32,
    allocated: i64,
    apparent: i64,
}

/// Every file id seen, and what was counted of it - in pieces, so threads
/// rarely wait for each other.
struct Seen {
    pieces: Vec<Mutex<HashMap<Id, Counted>>>,
    /// The allocation of the few files that are too large for a [`Counted`].
    large: Mutex<HashMap<Id, u64>>,
    shared: AtomicU64,
    mends: Mutex<Vec<Mend>>,
}

impl Seen {
    fn new() -> Self {
        Self {
            pieces: (0..64).map(|_| Mutex::default()).collect(),
            large: Mutex::default(),
            shared: AtomicU64::new(0),
            mends: Mutex::default(),
        }
    }

    /// The allocation and the length that were counted of file `id`.
    fn figures(&self, id: Id, of: Counted) -> (u64, u64) {
        let allocated = match of.kilobytes {
            Counted::LARGE => lock(&self.large).get(&id).copied().unwrap_or_default(),
            kilobytes => u64::from(kilobytes) * 1024,
        };
        (allocated, of.apparent)
    }

    /// Whether the file is counted here: its first name. Where another name says
    /// something else of it than was counted, the file itself is asked.
    fn first(&self, item: &Item, part: u32) -> bool {
        let Some(id) = item.id else {
            return true;
        };
        let piece = &self.pieces[(id.1 % self.pieces.len() as u64) as usize];
        let was = match lock(piece).entry(id) {
            Entry::Vacant(v) => {
                let new = Counted::new(item, part);
                if new.kilobytes == Counted::LARGE {
                    lock(&self.large).insert(id, item.allocated);
                }
                v.insert(new);
                return true;
            }
            Entry::Occupied(o) => *o.get(),
        };
        if was.part >> 1 != part {
            self.shared.fetch_add(1, Relaxed);
        }
        let mut now = (item.allocated, item.apparent);
        if was.sure() || self.figures(id, was) == now {
            return false;
        }
        if !item.sure {
            let Some((apparent, allocated)) = ask(&item.path) else {
                return false;
            };
            now = (allocated, apparent);
        }
        // Another thread may have been here meanwhile.
        if let Some(counted) = lock(piece).get_mut(&id).filter(|c| !c.sure()) {
            let was = self.figures(id, *counted);
            lock(&self.mends).push(Mend {
                part: counted.part >> 1,
                allocated: now.0 as i64 - was.0 as i64,
                apparent: now.1 as i64 - was.1 as i64,
            });
            // What it is now is in the sums, and nobody asks for it again.
            counted.part |= 1;
        }
        false
    }
}

fn lock<T>(of: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    of.lock().unwrap_or_else(|e| e.into_inner())
}

struct Walk<'a> {
    seen: &'a Seen,
    /// The number of this path's own part; its children's come after it.
    first_part: u32,
    volume: u64,
    /// A file can be met again without having another name.
    every: bool,
    own: Part,
    /// Set once, as the path's own listing is there, before any child is read.
    children: OnceLock<Vec<(PathBuf, Part)>>,
    each: bool,
    length: AtomicU64,
    files: AtomicU64,
    dirs: AtomicU64,
    links: AtomicU64,
    file_links: AtomicU64,
    odd: AtomicU64,
    skipped: AtomicU64,
}

impl Walk<'_> {
    /// The part a number stands for: 0 is the path's own.
    fn part(&self, at: usize) -> &Part {
        match (at.checked_sub(1), self.children.get()) {
            (Some(n), Some(children)) => children.get(n).map_or(&self.own, |c| &c.1),
            _ => &self.own,
        }
    }

    fn visit<'s>(&'s self, s: &rayon::Scope<'s>, dir: &Path, part: usize, root: bool) {
        let Ok(listing) = list(dir, self.volume, self.every) else {
            self.skipped.fetch_add(1, Relaxed);
            return;
        };
        let into = self.part(part);
        let (mut allocated, mut apparent) = (listing.allocated, listing.apparent);
        let (mut length, mut files) = (0, 0);
        let mut below = Vec::new();
        for item in listing.items {
            match item.kind {
                ItemKind::Dir => {
                    below.push(item.path);
                    continue;
                }
                ItemKind::File => {
                    length += item.length;
                    files += 1;
                }
                ItemKind::Link { file } => {
                    self.links.fetch_add(1, Relaxed);
                    self.file_links.fetch_add(u64::from(file), Relaxed);
                }
                ItemKind::Odd => {
                    self.odd.fetch_add(1, Relaxed);
                    continue;
                }
            }
            let number = self.first_part + part as u32;
            if self.seen.first(&item, number) {
                allocated += item.allocated;
                apparent += item.apparent;
            }
        }
        into.allocated.fetch_add(allocated, Relaxed);
        into.apparent.fetch_add(apparent, Relaxed);
        self.length.fetch_add(length, Relaxed);
        self.files.fetch_add(files, Relaxed);
        self.dirs.fetch_add(below.len() as u64, Relaxed);
        let apart = root && self.each;
        if apart {
            let parts = below.iter().map(|p| (p.clone(), Part::default()));
            let _ = self.children.set(parts.collect());
        }
        for (n, sub) in below.into_iter().enumerate() {
            let part = if apart { n + 1 } else { part };
            s.spawn(move |s| self.visit(s, &sub, part, false));
        }
    }
}

/// Whether one of the paths lies in another, or is the same.
fn overlap(paths: &[PathBuf]) -> bool {
    if paths.len() < 2 {
        return false;
    }
    let own = |p: &PathBuf| std::fs::canonicalize(p).unwrap_or_else(|_| p.clone());
    let mut all: Vec<PathBuf> = paths.iter().map(own).collect();
    // Sorted, what lies in a path comes right after it.
    all.sort();
    all.windows(2).any(|two| two[1].starts_with(&two[0]))
}

/// Measure each of `paths` - a folder or a file - as `du` does. With `each`, the
/// folders right below are told apart. A file with several names counts once
/// over all of `paths`. Fails where a path is not there.
pub fn du(paths: &[PathBuf], each: bool, threads: Option<usize>) -> std::io::Result<DuReport> {
    let threads = threads.unwrap_or_else(crate::walk::default_threads).max(1);
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .thread_name(|i| format!("diskghost-du-{i}"))
        .build()
        .map_err(std::io::Error::other)?;
    let every = overlap(paths);
    let seen = Seen::new();
    let mut report = DuReport::default();
    let mut parts = 0u32;
    for path in paths {
        let (root, volume) = look(path, every)?;
        let walk = Walk {
            seen: &seen,
            first_part: parts,
            volume,
            every,
            own: Part::default(),
            children: OnceLock::new(),
            each,
            length: AtomicU64::new(0),
            files: AtomicU64::new(0),
            dirs: AtomicU64::new(0),
            links: AtomicU64::new(0),
            file_links: AtomicU64::new(0),
            odd: AtomicU64::new(0),
            skipped: AtomicU64::new(0),
        };
        if let Some(file) = root {
            walk.files.store(1, Relaxed);
            walk.length.store(file.length, Relaxed);
            if seen.first(&file, parts) {
                walk.own.allocated.store(file.allocated, Relaxed);
                walk.own.apparent.store(file.apparent, Relaxed);
            }
        } else {
            pool.scope(|s| walk.visit(s, path, 0, true));
        }
        let children = walk.children.into_inner().unwrap_or_default();
        parts += 1 + children.len() as u32;
        let children: Vec<DuChild> = children
            .into_iter()
            .map(|(path, part)| DuChild {
                path,
                allocated: part.allocated.into_inner(),
                apparent: part.apparent.into_inner(),
            })
            .collect();
        let below = |of: fn(&DuChild) -> u64| children.iter().map(of).sum::<u64>();
        report.paths.push(DuPath {
            path: path.clone(),
            allocated: walk.own.allocated.into_inner() + below(|c| c.allocated),
            apparent: walk.own.apparent.into_inner() + below(|c| c.apparent),
            length: walk.length.into_inner(),
            files: walk.files.into_inner(),
            dirs: walk.dirs.into_inner(),
            links: walk.links.into_inner(),
            file_links: walk.file_links.into_inner(),
            odd: walk.odd.into_inner(),
            skipped: walk.skipped.into_inner(),
            children: each.then_some(children),
        });
    }
    report.shared = seen.shared.into_inner() > 0;
    for m in seen.mends.into_inner().unwrap_or_else(|e| e.into_inner()) {
        report.mend(m);
    }
    Ok(report)
}

impl DuReport {
    /// The parts are numbered as they stand here: a path, then its children.
    fn mend(&mut self, m: Mend) {
        let mut at = m.part as usize;
        for path in &mut self.paths {
            let children = path.children.as_deref_mut().unwrap_or_default();
            if at > children.len() {
                at -= children.len() + 1;
                continue;
            }
            path.allocated = path.allocated.saturating_add_signed(m.allocated);
            path.apparent = path.apparent.saturating_add_signed(m.apparent);
            if let Some(child) = at.checked_sub(1).map(|n| &mut children[n]) {
                child.allocated = child.allocated.saturating_add_signed(m.allocated);
                child.apparent = child.apparent.saturating_add_signed(m.apparent);
            }
            return;
        }
    }
}

#[cfg(windows)]
pub(crate) use windows::names_of;
#[cfg(windows)]
use windows::{ask, list, look};
#[cfg(windows)]
mod windows {
    use super::{Item, ItemKind, Listing};
    use crate::listing::{
        opened, Entries, GetFileInformationByHandleEx, ATTRIBUTES, LIST, REPARSE_POINT, SYSTEM,
    };
    use crate::names::numbered;
    use std::fs::File;
    use std::io::{Error, ErrorKind, Read, Result};
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    /// Sparse, reparse point, compressed, offline, recalled on open or on read:
    /// the listing's allocation is not the file's.
    const ASKED: u32 = 0x200 | REPARSE_POINT | 0x800 | 0x1000 | 0x4_0000 | 0x40_0000;
    const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    /// `du` counts blocks of 1 KB, one begun is one.
    const BLOCK: u64 = 1024;
    /// A listing says what a file was as it was last closed: one touched since
    /// this long may be open and growing, and is asked itself.
    const LATELY: Duration = Duration::from_secs(2 * 24 * 60 * 60);

    #[repr(C)]
    #[derive(Default)]
    struct Standard {
        allocation: i64,
        end: i64,
        links: u32,
        delete_pending: u8,
        directory: u8,
    }
    const FILE_STANDARD_INFO: i32 = 1;

    fn blocks(bytes: i64) -> u64 {
        u64::try_from(bytes).unwrap_or(0).div_ceil(BLOCK) * BLOCK
    }

    fn standard(file: &File) -> Result<Standard> {
        let mut info = Standard::default();
        // SAFETY: the handle is open, and `info` is a FILE_STANDARD_INFO of the
        // size said.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FILE_STANDARD_INFO,
                std::ptr::from_mut(&mut info).cast(),
                std::mem::size_of::<Standard>() as u32,
            )
        };
        if ok == 0 {
            return Err(Error::last_os_error());
        }
        Ok(info)
    }

    /// The length and the allocation the file at `path` has now.
    pub(super) fn ask(path: &Path) -> Option<(u64, u64)> {
        let now = standard(&opened(path, ATTRIBUTES, OPEN_REPARSE_POINT).ok()?).ok()?;
        Some((u64::try_from(now.end).unwrap_or(0), blocks(now.allocation)))
    }

    /// How many names the file at `path` has.
    pub(crate) fn names_of(path: &Path) -> Option<u64> {
        let info = standard(&opened(path, ATTRIBUTES, OPEN_REPARSE_POINT).ok()?).ok()?;
        Some(u64::from(info.links))
    }

    /// The path given: a file with its figures, or nothing for a folder - and
    /// the volume it lies on.
    pub(super) fn look(path: &Path, _every: bool) -> Result<(Option<Item>, u64)> {
        let file = opened(path, ATTRIBUTES, 0)?;
        let id = crate::dupes::file_id(&file)
            .ok_or_else(|| Error::new(ErrorKind::Unsupported, "no file ids on this volume"))?;
        let info = standard(&file)?;
        if info.directory != 0 {
            return Ok((None, id.0));
        }
        let length = u64::try_from(info.end).unwrap_or(0);
        let item = Item {
            path: path.to_path_buf(),
            kind: ItemKind::File,
            length,
            apparent: length,
            allocated: blocks(info.allocation),
            sure: true,
            id: numbered(id.0, id.1).filter(|_| info.links > 1),
        };
        Ok((Some(item), id.0))
    }

    /// 100 ns steps since 1601, as Windows writes moments.
    fn moment(at: SystemTime) -> i64 {
        const TO_1970: u128 = 116_444_736_000_000_000;
        let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
        i64::try_from(since.as_nanos() / 100 + TO_1970).unwrap_or(i64::MAX)
    }

    /// What a reparse point is, by its tag.
    fn reparse_kind(tag: u32, path: &Path, dir: bool) -> ItemKind {
        const SYMLINK: u32 = 0xA000_000C;
        const MOUNT_POINT: u32 = 0xA000_0003;
        const COMPRESSED: u32 = 0x8000_0017;
        const DEDUPLICATED: u32 = 0x8000_0013;
        const CLOUD: u32 = 0x9000_001A;
        let link = ItemKind::Link { file: !dir };
        match tag {
            SYMLINK => link,
            // A junction names a folder; a mounted volume is no link.
            MOUNT_POINT => match std::fs::read_link(path) {
                Ok(to) if !to.as_os_str().to_string_lossy().contains("Volume{") => link,
                _ => ItemKind::Odd,
            },
            COMPRESSED | DEDUPLICATED => ItemKind::File,
            t if t & 0xFFFF_0FFF == CLOUD => {
                if dir {
                    ItemKind::Dir
                } else {
                    ItemKind::File
                }
            }
            _ => ItemKind::Odd,
        }
    }

    /// A link as Cygwin and Git for Windows write it without a reparse point: a
    /// small system file that begins with this word. Only `du` sees a link in it.
    fn is_msys_link(path: &Path) -> bool {
        const COOKIE: &[u8] = b"!<symlink>";
        let mut head = [0u8; COOKIE.len()];
        File::open(path)
            .and_then(|mut f| f.read_exact(&mut head))
            .is_ok_and(|()| head == COOKIE)
    }

    /// Everything a folder says of itself and its entries.
    pub(super) fn list(dir: &Path, volume: u64, _every: bool) -> Result<Listing> {
        let entries = Entries::of(dir, opened(dir, LIST, 0)?);
        let own = standard(entries.file())?;
        let mut out = Listing {
            items: Vec::new(),
            apparent: 0,
            allocated: blocks(own.allocation),
        };
        let lately = moment(SystemTime::now() - LATELY);
        for entry in entries {
            let e = entry?;
            let kind = if e.is_reparse_point() {
                reparse_kind(e.tag, &e.path, e.is_dir())
            } else if e.is_dir() {
                ItemKind::Dir
            } else if e.attributes & SYSTEM != 0 && e.length <= 4096 && is_msys_link(&e.path) {
                ItemKind::Odd
            } else {
                ItemKind::File
            };
            let length = u64::try_from(e.length).unwrap_or(0);
            let mut item = Item {
                path: e.path,
                kind,
                length,
                apparent: length,
                allocated: blocks(e.allocation),
                sure: false,
                id: None,
            };
            if kind == ItemKind::File {
                item.id = numbered(volume, e.number);
                let touched = e.created.max(e.written).max(e.changed);
                if e.attributes & ASKED != 0
                    || e.length == 0
                    || e.allocation == 0
                    || touched > lately
                {
                    if let Some(now) = ask(&item.path) {
                        (item.apparent, item.allocated) = now;
                        item.sure = true;
                    }
                }
            }
            out.items.push(item);
        }
        Ok(out)
    }
}

#[cfg(not(windows))]
use portable::{ask, list, look};
#[cfg(not(windows))]
mod portable {
    use super::{Id, Item, ItemKind, Listing};
    use std::fs::{DirEntry, Metadata};
    use std::io::{ErrorKind, Result};
    use std::path::{Path, PathBuf};

    #[cfg(unix)]
    fn figures(meta: &Metadata, every: bool) -> (u64, Option<Id>) {
        use std::os::unix::fs::MetadataExt;
        let id = (every || meta.nlink() > 1).then(|| (meta.dev(), meta.ino()));
        (meta.blocks() * 512, id)
    }
    #[cfg(not(unix))]
    fn figures(meta: &Metadata, _every: bool) -> (u64, Option<Id>) {
        (meta.len(), None)
    }

    fn item(path: PathBuf, meta: &Metadata, every: bool) -> Item {
        let (allocated, id) = figures(meta, every);
        let kind = if meta.is_dir() {
            ItemKind::Dir
        } else if meta.is_file() {
            ItemKind::File
        } else if meta.is_symlink() {
            ItemKind::Link { file: true }
        } else {
            ItemKind::Odd
        };
        Item {
            path,
            kind,
            length: meta.len(),
            apparent: meta.len(),
            allocated,
            sure: true,
            id,
        }
    }

    /// Not needed: each file has said its figures itself.
    pub(super) fn ask(_path: &Path) -> Option<(u64, u64)> {
        None
    }

    pub(super) fn look(path: &Path, every: bool) -> Result<(Option<Item>, u64)> {
        let meta = std::fs::metadata(path)?;
        let file = !meta.is_dir();
        Ok((file.then(|| item(path.to_path_buf(), &meta, every)), 0))
    }

    /// An entry with its figures, or nothing where it is gone since the folder
    /// was read: what was beside it still counts.
    pub(super) fn entry(e: &DirEntry, every: bool) -> Result<Option<Item>> {
        asked(e.path(), e.metadata(), every)
    }

    fn asked(path: PathBuf, said: Result<Metadata>, every: bool) -> Result<Option<Item>> {
        match said {
            Ok(meta) => Ok(Some(item(path, &meta, every))),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub(super) fn list(dir: &Path, _volume: u64, every: bool) -> Result<Listing> {
        let own = std::fs::metadata(dir)?;
        let mut items = Vec::new();
        #[cfg(target_os = "macos")]
        if let Ok(all) = crate::bulk::Entries::open(dir) {
            for e in all {
                let e = e?;
                let Some(facts) = e.listed() else {
                    items.extend(asked(
                        e.path.clone(),
                        std::fs::symlink_metadata(&e.path),
                        every,
                    )?);
                    continue;
                };
                let id = (every || facts.names > 1).then_some((facts.device, facts.number));
                items.push(Item {
                    path: e.path,
                    kind: ItemKind::File,
                    length: facts.length,
                    apparent: facts.length,
                    allocated: facts.allocated,
                    sure: true,
                    id,
                });
            }
            return Ok(Listing {
                items,
                apparent: own.len(),
                allocated: figures(&own, false).0,
            });
        }
        for e in std::fs::read_dir(dir)? {
            items.extend(entry(&e?, every)?);
        }
        Ok(Listing {
            items,
            apparent: own.len(),
            allocated: figures(&own, false).0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("diskghost-du-{tag}-{}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn write(p: &Path, bytes: usize) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, vec![7u8; bytes]).unwrap();
    }
    fn one(p: &Path, each: bool) -> DuPath {
        du(&[p.to_path_buf()], each, Some(4))
            .unwrap()
            .paths
            .remove(0)
    }

    #[test]
    fn a_file_with_two_names_counts_once_and_its_lengths_twice() {
        let d = tmpdir("links");
        write(&d.join("a/big.bin"), 1_000_000);
        std::fs::hard_link(d.join("a/big.bin"), d.join("a/again.bin")).unwrap();
        write(&d.join("small.txt"), 1);
        let r = one(&d, false);
        assert_eq!((r.length, r.files, r.dirs), (2_000_001, 3, 1));
        // Unix has the folders' own lengths in it.
        assert!(r.apparent == 1_000_001 || cfg!(unix), "{}", r.apparent);
        assert!(
            (1_000_000..1_200_000).contains(&r.allocated),
            "{}",
            r.allocated
        );
        assert_eq!((r.skipped, r.odd, r.links), (0, 0, 0));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_file_with_a_name_in_two_parts_is_said() {
        let d = tmpdir("shared");
        write(&d.join("a/big.bin"), 300_000);
        write(&d.join("b/own.bin"), 100_000);
        std::fs::hard_link(d.join("a/big.bin"), d.join("b/again.bin")).unwrap();
        // One figure for all: nothing is told apart.
        let whole = du(std::slice::from_ref(&d), false, None).unwrap();
        assert!(!whole.shared);
        let each = du(std::slice::from_ref(&d), true, None).unwrap();
        assert!(each.shared);
        assert_eq!(each.paths[0].allocated, whole.paths[0].allocated);
        let two = du(&[d.join("a"), d.join("b")], false, None).unwrap();
        assert!(two.shared);
        assert!(two.paths[0].allocated + two.paths[1].allocated < 500_000);
        let apart = du(&[d.join("b/own.bin"), d.join("a")], true, None).unwrap();
        assert!(!apart.shared);
        assert_eq!((apart.paths[0].files, apart.paths[0].length), (1, 100_000));
        std::fs::remove_dir_all(&d).ok();
    }

    /// Every size alike, also of 4 TB and more, which are kept apart: the first name says
    /// one thing, the second what is so.
    #[test]
    fn a_file_of_any_size_is_put_right() {
        const KB: u64 = 1024;
        const TB: u64 = 1 << 40;
        let edge = u64::from(u32::MAX) * KB;
        let sizes = [
            0,
            10 * KB,
            3 * TB,
            edge - KB,
            edge,
            edge + KB,
            5 * TB,
            9 * TB,
        ];
        for (n, (first, then)) in sizes
            .iter()
            .flat_map(|a| sizes.iter().map(move |b| (*a, *b)))
            .enumerate()
        {
            let seen = Seen::new();
            let item = |allocated: u64, sure: bool| Item {
                path: PathBuf::from("no such file"),
                kind: ItemKind::File,
                length: allocated + 7,
                apparent: allocated + 7,
                allocated,
                sure,
                id: Some((1, n as u64)),
            };
            assert!(seen.first(&item(first, false), 3));
            // One that is not sure either, and cannot be asked, changes nothing.
            assert!(!seen.first(&item(then, false), 3));
            assert!(lock(&seen.mends).is_empty());
            assert!(!seen.first(&item(then, true), 4));
            // What is sure is not asked for again.
            assert!(!seen.first(&item(first, true), 4));
            let mends = lock(&seen.mends);
            let sum = |of: fn(&Mend) -> i64| mends.iter().map(of).sum::<i64>();
            let want = then as i64 - first as i64;
            assert_eq!(
                (sum(|m| m.allocated), sum(|m| m.apparent)),
                (want, want),
                "{first} then {then}"
            );
            assert_eq!(mends.len(), usize::from(first != then));
            assert!(mends.iter().all(|m| m.part == 3), "where it was counted");
        }
    }

    /// All times of the file, by this name of it, far back: then its listing is believed.
    #[cfg(windows)]
    fn long_ago(path: &Path) {
        use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
        #[link(name = "kernel32")]
        extern "system" {
            fn SetFileInformationByHandle(
                file: *mut std::ffi::c_void,
                class: i32,
                info: *const std::ffi::c_void,
                size: u32,
            ) -> i32;
        }
        const FILE_BASIC_INFO: i32 = 0;
        const ACCESS: u32 = 0x100 | 0x80; // write and read attributes
                                          // The four times, in 100 ns since 1601, and the attributes: a normal file.
        let info = [132_223_104_000_000_000_u64; 4];
        let info = [info[0], info[1], info[2], info[3], 0x80];
        let file = std::fs::OpenOptions::new().access_mode(ACCESS).open(path);
        let file = file.unwrap();
        // SAFETY: an open handle, and a FILE_BASIC_INFO of the size said.
        let done = unsafe {
            SetFileInformationByHandle(
                file.as_raw_handle(),
                FILE_BASIC_INFO,
                info.as_ptr().cast(),
                std::mem::size_of_val(&info) as u32,
            )
        };
        assert_ne!(done, 0, "{}", std::io::Error::last_os_error());
    }

    /// A folder has the figures of a file from when it was last closed by its name there.
    #[cfg(windows)]
    #[test]
    fn a_file_whose_names_say_different_things_is_asked() {
        // By its name in `a` one is packed, and one grown; the names in `b` know nothing
        // of it. What is right is found by asking for the file alone.
        let make = |label: &str| {
            let d = tmpdir(label);
            for (name, len) in [("packed.bin", 1 << 20), ("grown.bin", 10_000)] {
                write(&d.join("a").join(name), len);
                std::fs::create_dir_all(d.join("b")).unwrap();
                std::fs::hard_link(d.join("a").join(name), d.join("b").join(name)).unwrap();
                long_ago(&d.join("b").join(name));
            }
            let packed = d.join("a/packed.bin");
            let done = std::process::Command::new("compact")
                .args(["/c", "/exe:xpress4k"])
                .arg(&packed)
                .output()
                .unwrap();
            assert!(done.status.success(), "{done:?}");
            let grown = d.join("a/grown.bin");
            use std::io::Write as _;
            let mut file = std::fs::OpenOptions::new().append(true).open(&grown);
            file.as_mut().unwrap().write_all(&[7; 400_000]).unwrap();
            drop(file);
            long_ago(&grown);
            d
        };
        let sums = |r: &DuReport| {
            let of = |p: &DuPath| (p.allocated, p.apparent);
            r.paths.iter().map(of).collect::<Vec<_>>()
        };
        let d = make("stale");
        // Before anything opens the files by their names in `b`.
        let one_way = sums(&du(&[d.join("a"), d.join("b")], false, None).unwrap());
        let other_way = sums(&du(&[d.join("b"), d.join("a")], true, None).unwrap());
        let whole = du(std::slice::from_ref(&d), true, None).unwrap();
        let again = sums(&du(std::slice::from_ref(&d), false, Some(1)).unwrap());
        let folder = |path: &Path| {
            let empty = d.join("empty");
            std::fs::create_dir_all(&empty).unwrap();
            let none = one(&empty, false);
            let file = |name: &str| one(&path.join(name), false);
            let (packed, grown) = (file("packed.bin"), file("grown.bin"));
            assert!(packed.allocated < 1 << 19 && packed.apparent == 1 << 20);
            assert!(grown.allocated >= 410_000 && grown.apparent == 410_000);
            (
                none.allocated + packed.allocated + grown.allocated,
                none.apparent + packed.apparent + grown.apparent,
            )
        };
        let (want, none) = (folder(&d.join("a")), one(&d.join("empty"), false));
        let none = (none.allocated, none.apparent);
        assert_eq!(one_way, [want, none]);
        assert_eq!(other_way, [want, none]);
        assert_eq!(again, [(want.0 + 2 * none.0, want.1 + 2 * none.1)]);
        assert_eq!(sums(&whole), again);
        // The folders below add up to it, whichever of them has the files.
        let below = whole.paths[0].children.as_ref().unwrap();
        let mut below: Vec<_> = below.iter().map(|c| (c.allocated, c.apparent)).collect();
        below.sort_unstable();
        let sum = below.iter().fold(none, |s, c| (s.0 + c.0, s.1 + c.1));
        assert_eq!(sum, again[0]);
        std::fs::remove_dir_all(&d).ok();
    }

    /// Every system alike: what lies in two of the paths is in the figure of the
    /// one given first, and `shared` says so.
    #[test]
    fn a_path_and_one_inside_it() {
        let d = tmpdir("inside");
        write(&d.join("own.bin"), 200_000);
        write(&d.join("in/deep/big.bin"), 300_000);
        let inside = d.join("in");
        let outer = one(&d, false);
        let inner = one(&inside, false);
        // Room for the folders' own space, which each path has.
        let about = |figure: u64, bytes: u64| (bytes..bytes + 60_000).contains(&figure);
        let both = |paths: &[&Path]| {
            let paths: Vec<PathBuf> = paths.iter().map(|p| p.to_path_buf()).collect();
            let r = du(&paths, false, None).unwrap();
            assert!(r.shared, "{paths:?}");
            // What is there, and how much of it by name, is said of each path.
            for (p, path) in r.paths.iter().zip(&paths) {
                let alone = if path.ends_with("in") { &inner } else { &outer };
                assert_eq!((p.files, p.length), (alone.files, alone.length));
            }
            (r.paths[0].allocated, r.paths[1].allocated)
        };
        let (first, second) = both(&[&d, &inside]);
        assert_eq!(first, outer.allocated);
        assert!(about(second, 0), "{second}");
        let (first, second) = both(&[&inside, &d]);
        assert_eq!(first, inner.allocated);
        assert!(about(second, 200_000), "{second}");
        // The same path twice, and one spelled in another way.
        let (first, second) = both(&[&d, &d]);
        assert!(first == outer.allocated && about(second, 0), "{second}");
        let (_, second) = both(&[&d, &d.join("in/../in")]);
        assert!(about(second, 0), "{second}");
        // Side by side nothing is shared.
        let apart = du(&[inside, d.join("own.bin")], false, None).unwrap();
        assert!(!apart.shared && about(apart.paths[1].allocated, 200_000));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn each_folder_right_below_with_all_it_holds() {
        let d = tmpdir("each");
        write(&d.join("x/deep/one.bin"), 200_000);
        write(&d.join("y/two.bin"), 100_000);
        write(&d.join("three.bin"), 50_000);
        let r = one(&d, true);
        let children = r.children.clone().unwrap();
        assert_eq!(children.len(), 2);
        let x = children.iter().find(|c| c.path.ends_with("x")).unwrap();
        assert!((200_000..230_000).contains(&x.allocated), "{}", x.allocated);
        let below: u64 = children.iter().map(|c| c.allocated).sum();
        assert!(r.allocated >= below + 50_000);
        assert_eq!(one(&d, false).children, None);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_path_that_is_not_there_is_an_error() {
        let d = tmpdir("gone");
        assert!(du(&[d.clone(), d.join("nowhere")], false, None).is_err());
        std::fs::remove_dir_all(&d).ok();
    }

    /// The figure itself, from the `du` of Git for Windows or the system's -
    /// where there is one.
    #[test]
    fn what_du_says() {
        let git = r"C:\Program Files\Git\usr\bin\du.exe";
        let program = if cfg!(windows) { git } else { "du" };
        let d = tmpdir("real");
        for n in 0..300 {
            write(
                &d.join(format!("many/a-file-with-a-long-name-{n}.txt")),
                n * 37,
            );
        }
        write(&d.join("ünder/größe.bin"), 123_457);
        std::fs::create_dir_all(d.join("empty")).unwrap();
        std::fs::hard_link(d.join("ünder/größe.bin"), d.join("many/link.bin")).unwrap();
        let Ok(out) = std::process::Command::new(program)
            .args(["-s", "-k"])
            .arg(&d)
            .output()
        else {
            return;
        };
        let said = String::from_utf8_lossy(&out.stdout);
        let kb: u64 = said.split_whitespace().next().unwrap().parse().unwrap();
        assert_eq!(one(&d, false).allocated.div_ceil(1024), kb);
        std::fs::remove_dir_all(&d).ok();
    }

    #[cfg(not(windows))]
    #[test]
    fn a_file_gone_since_the_folder_was_read_is_passed_over() {
        let d = tmpdir("vanished");
        write(&d.join("gone.tmp"), 10);
        let read = std::fs::read_dir(&d).unwrap().next().unwrap().unwrap();
        assert!(super::portable::entry(&read, false).unwrap().is_some());
        std::fs::remove_file(d.join("gone.tmp")).unwrap();
        assert!(super::portable::entry(&read, false).unwrap().is_none());
        std::fs::remove_dir_all(&d).ok();
    }

    #[cfg(windows)]
    #[test]
    fn a_junction_is_a_link_and_not_followed_unless_it_is_the_path() {
        let d = tmpdir("junction");
        write(&d.join("real/big.bin"), 400_000);
        std::fs::create_dir_all(d.join("asked")).unwrap();
        let link = d.join("asked").join("junction");
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&link)
            .arg(d.join("real"))
            .output()
            .unwrap();
        assert!(made.status.success());
        let r = one(&d.join("asked"), false);
        assert_eq!((r.links, r.file_links, r.files, r.length), (1, 0, 0, 0));
        assert_eq!(one(&link, false).length, 400_000);
        std::fs::remove_dir(&link).unwrap();
        std::fs::remove_dir_all(&d).ok();
    }

    #[cfg(windows)]
    #[test]
    fn a_link_only_cygwin_knows_is_odd() {
        let d = tmpdir("cookie");
        std::fs::write(d.join("fd"), b"!<symlink>/proc/self/fd").unwrap();
        std::fs::write(d.join("desktop.ini"), b"[.ShellClassInfo]").unwrap();
        for name in ["fd", "desktop.ini"] {
            let done = std::process::Command::new("attrib")
                .arg("+s")
                .arg(d.join(name))
                .status()
                .unwrap();
            assert!(done.success());
        }
        let r = one(&d, false);
        assert_eq!((r.odd, r.files), (1, 1));
        std::fs::remove_dir_all(&d).ok();
    }

    #[cfg(windows)]
    #[test]
    fn a_file_still_open_counts_as_long_as_it_is_now() {
        use std::io::Write as _;
        let d = tmpdir("open");
        let mut file = std::fs::File::create(d.join("growing.log")).unwrap();
        file.write_all(&vec![1u8; 700_000]).unwrap();
        let r = one(&d, false);
        assert!(r.allocated >= 700_000 && r.apparent == 700_000, "{r:?}");
        drop(file);
        std::fs::remove_dir_all(&d).ok();
    }
}
