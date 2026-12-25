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
//! cannot be trusted. Allocation is rounded up to 1 KB per entry, as Git for
//! Windows' and Cygwin's `du` count their blocks.
//!
//! Links are never followed (the path given is). What makes the figures no
//! longer `du`'s is counted instead of hidden: `skipped`, `odd`, `links`,
//! `shared`.

use std::collections::hash_map::Entry;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use serde::Serialize;

/// The figures of one path.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct DuPath {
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
    pub path: PathBuf,
    pub allocated: u64,
    pub apparent: u64,
}

/// What [`du`] found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct DuReport {
    pub paths: Vec<DuPath>,
    /// One file has names in two of the parts told apart here (two paths, or
    /// two children): it is counted in one of them, which one is by chance.
    pub shared: bool,
}

/// A file's identity: the volume and its number there.
type Id = (u64, u64);

/// One entry of a folder, as its listing has it.
struct Item {
    path: PathBuf,
    kind: ItemKind,
    /// The length the listing says.
    length: u64,
    /// The length and the allocation as they are now.
    apparent: u64,
    allocated: u64,
    /// Set where the file may have another name.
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

/// Every file id seen, and the part it was counted in - in pieces, so threads
/// rarely wait for each other.
struct Seen {
    pieces: Vec<Mutex<HashMap<Id, u32>>>,
    shared: AtomicU64,
}

impl Seen {
    fn new() -> Self {
        Self {
            pieces: (0..64).map(|_| Mutex::default()).collect(),
            shared: AtomicU64::new(0),
        }
    }
    /// Whether the file is counted here: its first name.
    fn first(&self, id: Id, part: u32) -> bool {
        let piece = &self.pieces[(id.1 % self.pieces.len() as u64) as usize];
        let mut map = piece.lock().unwrap_or_else(|e| e.into_inner());
        match map.entry(id) {
            Entry::Vacant(v) => {
                v.insert(part);
                true
            }
            Entry::Occupied(o) => {
                if *o.get() != part {
                    self.shared.fetch_add(1, Relaxed);
                }
                false
            }
        }
    }
}

struct Walk<'a> {
    seen: &'a Seen,
    /// The number of this path's own part; its children's come after it.
    first_part: u32,
    volume: u64,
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
        let Ok(listing) = list(dir, self.volume) else {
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
            if item.id.map_or(true, |id| self.seen.first(id, number)) {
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
    let seen = Seen::new();
    let mut report = DuReport::default();
    let mut parts = 0u32;
    for path in paths {
        let (root, volume) = look(path)?;
        let walk = Walk {
            seen: &seen,
            first_part: parts,
            volume,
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
            if file.id.map_or(true, |id| seen.first(id, parts)) {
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
    Ok(report)
}

#[cfg(windows)]
use windows::{list, look};
#[cfg(windows)]
mod windows {
    use super::{Id, Item, ItemKind, Listing};
    use std::ffi::{c_void, OsString};
    use std::fs::{File, OpenOptions};
    use std::io::{Error, ErrorKind, Read, Result};
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    const SYSTEM: u32 = 0x4;
    const DIRECTORY: u32 = 0x10;
    const REPARSE_POINT: u32 = 0x400;
    /// Sparse, reparse point, compressed, offline, recalled on open or on read:
    /// the listing's allocation is not the file's.
    const ASKED: u32 = 0x200 | REPARSE_POINT | 0x800 | 0x1000 | 0x4_0000 | 0x40_0000;
    const BACKUP_SEMANTICS: u32 = 0x0200_0000;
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
    const FILE_ID_BOTH_DIRECTORY_INFO: i32 = 10;
    const NO_MORE_FILES: i32 = 18;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetFileInformationByHandleEx(
            file: *mut c_void,
            class: i32,
            info: *mut c_void,
            size: u32,
        ) -> i32;
    }

    fn blocks(bytes: i64) -> u64 {
        u64::try_from(bytes).unwrap_or(0).div_ceil(BLOCK) * BLOCK
    }

    /// Volumes and shares that number no files say 0, or all ones: that names no
    /// file, and taken for one all of them would count as a single file.
    pub(super) fn numbered(volume: u64, number: u64) -> Option<Id> {
        (number != 0 && number != u64::MAX).then_some((volume, number))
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

    /// Opened for its facts alone: no right to read it is asked, a link is
    /// itself, and nothing kept in the cloud is fetched.
    fn opened(path: &Path, access: u32, flags: u32) -> Result<File> {
        OpenOptions::new()
            .access_mode(access)
            .custom_flags(BACKUP_SEMANTICS | flags)
            .open(path)
    }
    const LIST: u32 = 1;
    const ATTRIBUTES: u32 = 0x80;

    /// The path given: a file with its figures, or nothing for a folder - and
    /// the volume it lies on.
    pub(super) fn look(path: &Path) -> Result<(Option<Item>, u64)> {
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
    pub(super) fn list(dir: &Path, volume: u64) -> Result<Listing> {
        // Offsets in FILE_ID_BOTH_DIR_INFO.
        const CREATED: usize = 8;
        const WRITTEN: usize = 24;
        const CHANGED: usize = 32;
        const END: usize = 40;
        const ALLOCATION: usize = 48;
        const ATTRIBUTES_AT: usize = 56;
        const NAME_LENGTH: usize = 60;
        const TAG: usize = 64;
        const ID: usize = 96;
        const NAME: usize = 104;

        let handle = opened(dir, LIST, 0)?;
        let own = standard(&handle)?;
        let mut out = Listing {
            items: Vec::new(),
            apparent: 0,
            allocated: blocks(own.allocation),
        };
        let lately = moment(SystemTime::now() - LATELY);
        // Of u64, so the entries lie aligned.
        let mut buffer = vec![0u64; 8 * 1024];
        let bytes = buffer.len() * 8;
        loop {
            // SAFETY: the handle is an open folder, the buffer is writable for
            // the size said.
            let ok = unsafe {
                GetFileInformationByHandleEx(
                    handle.as_raw_handle(),
                    FILE_ID_BOTH_DIRECTORY_INFO,
                    buffer.as_mut_ptr().cast(),
                    bytes as u32,
                )
            };
            if ok == 0 {
                let error = Error::last_os_error();
                if error.raw_os_error() == Some(NO_MORE_FILES) {
                    return Ok(out);
                }
                return Err(error);
            }
            // SAFETY: the buffer's own memory, every byte of it initialised.
            let raw = unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), bytes) };
            let mut at = 0;
            loop {
                let entry = &raw[at..];
                let int = |from: usize| {
                    i64::from_le_bytes(entry[from..from + 8].try_into().unwrap_or_default())
                };
                let word = |from: usize| {
                    u32::from_le_bytes(entry[from..from + 4].try_into().unwrap_or_default())
                };
                let name: Vec<u16> = entry[NAME..NAME + word(NAME_LENGTH) as usize]
                    .chunks_exact(2)
                    .map(|two| u16::from_le_bytes([two[0], two[1]]))
                    .collect();
                if name != [u16::from(b'.')] && name != [u16::from(b'.'); 2] {
                    let path = dir.join(OsString::from_wide(&name));
                    let attributes = word(ATTRIBUTES_AT);
                    let is_dir = attributes & DIRECTORY != 0;
                    let kind = if attributes & REPARSE_POINT != 0 {
                        reparse_kind(word(TAG), &path, is_dir)
                    } else if is_dir {
                        ItemKind::Dir
                    } else if attributes & SYSTEM != 0 && int(END) <= 4096 && is_msys_link(&path) {
                        ItemKind::Odd
                    } else {
                        ItemKind::File
                    };
                    let length = u64::try_from(int(END)).unwrap_or(0);
                    let mut item = Item {
                        path,
                        kind,
                        length,
                        apparent: length,
                        allocated: blocks(int(ALLOCATION)),
                        id: None,
                    };
                    if kind == ItemKind::File {
                        item.id = numbered(volume, int(ID) as u64);
                        let touched = int(CREATED).max(int(WRITTEN)).max(int(CHANGED));
                        if attributes & ASKED != 0
                            || int(END) == 0
                            || int(ALLOCATION) == 0
                            || touched > lately
                        {
                            let asked = opened(&item.path, ATTRIBUTES, OPEN_REPARSE_POINT)
                                .and_then(|f| standard(&f));
                            if let Ok(now) = asked {
                                item.apparent = u64::try_from(now.end).unwrap_or(0);
                                item.allocated = blocks(now.allocation);
                            }
                        }
                    }
                    out.items.push(item);
                }
                match word(0) as usize {
                    0 => break,
                    next => at += next,
                }
            }
        }
    }
}

#[cfg(not(windows))]
use portable::{list, look};
#[cfg(not(windows))]
mod portable {
    use super::{Id, Item, ItemKind, Listing};
    use std::fs::{DirEntry, Metadata};
    use std::io::{ErrorKind, Result};
    use std::path::{Path, PathBuf};

    #[cfg(unix)]
    fn figures(meta: &Metadata) -> (u64, Option<Id>) {
        use std::os::unix::fs::MetadataExt;
        let id = (meta.nlink() > 1).then(|| (meta.dev(), meta.ino()));
        (meta.blocks() * 512, id)
    }
    #[cfg(not(unix))]
    fn figures(meta: &Metadata) -> (u64, Option<Id>) {
        (meta.len(), None)
    }

    fn item(path: PathBuf, meta: &Metadata) -> Item {
        let (allocated, id) = figures(meta);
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
            id,
        }
    }

    pub(super) fn look(path: &Path) -> Result<(Option<Item>, u64)> {
        let meta = std::fs::metadata(path)?;
        Ok(((!meta.is_dir()).then(|| item(path.to_path_buf(), &meta)), 0))
    }

    /// An entry with its figures, or nothing where it is gone since the folder
    /// was read: what was beside it still counts.
    pub(super) fn entry(e: &DirEntry) -> Result<Option<Item>> {
        match e.metadata() {
            Ok(meta) => Ok(Some(item(e.path(), &meta))),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub(super) fn list(dir: &Path, _volume: u64) -> Result<Listing> {
        let own = std::fs::metadata(dir)?;
        let mut items = Vec::new();
        for e in std::fs::read_dir(dir)? {
            items.extend(entry(&e?)?);
        }
        Ok(Listing {
            items,
            apparent: own.len(),
            allocated: figures(&own).0,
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

    #[cfg(windows)]
    #[test]
    fn a_volume_that_numbers_no_files_names_none() {
        use super::windows::numbered;
        assert_eq!(numbered(7, 42), Some((7, 42)));
        assert_eq!((numbered(7, 0), numbered(7, u64::MAX)), (None, None));
    }

    #[cfg(not(windows))]
    #[test]
    fn a_file_gone_since_the_folder_was_read_is_passed_over() {
        let d = tmpdir("vanished");
        write(&d.join("gone.tmp"), 10);
        let read = std::fs::read_dir(&d).unwrap().next().unwrap().unwrap();
        assert!(super::portable::entry(&read).unwrap().is_some());
        std::fs::remove_file(d.join("gone.tmp")).unwrap();
        assert!(super::portable::entry(&read).unwrap().is_none());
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
