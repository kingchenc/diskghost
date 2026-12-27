//! diskghost-core — fast parallel disk scanning and duplicate detection.
//!
//! The engine behind Diskghost:
//!   * [`scan`] / [`scan_with`] — total size, biggest sub-folders and files.
//!   * [`find_duplicates`] / [`find_duplicates_with`] — byte-identical files,
//!     found cheaply and correctly (group by size, collapse hard links, pre-hash
//!     the first block, then full-hash survivors with BLAKE3, all in parallel).
//!   * [`reclaim`] — act on duplicates: delete, send to trash, or replace with a
//!     hard link (dry-run by default at the call site).
//!
//!   * [`ScanTree`] — the whole tree from one walk, so a UI can drill into any
//!     sub-folder and back up without touching the disk again.
//!   * [`Snapshot`] / [`diff`] — persist a scan and compare a later one against
//!     it: what grew, what shrank, what is new, what is gone.
//!
//!   - [`ScanTree::find_names`] and [`Snapshot::find_names`] — files and folders
//!     by a part of their name, a glob or an ending.
//!
//!   - [`du`] — the figures `du` itself would say: allocated space, each file once
//!     however many names it has.
//!
//! [`Options`] controls the walk: exclude globs, max depth, follow-symlinks.
//! Everything is `serde`-serialisable so a CLI, a GUI or an agent can consume it.

#[cfg(all(test, target_os = "linux"))]
mod as_root;
mod bounds;
#[cfg(target_os = "macos")]
mod bulk;
mod careful;
mod disk;
mod drives;
mod du;
mod dupes;
mod find;
mod held;
mod ignore;
mod journal;
#[cfg(windows)]
mod listing;
mod memory;
#[cfg(windows)]
mod mft;
mod mounted;
mod mounts;
mod names;
#[cfg(windows)]
mod numbers;
mod original;
mod owner;
mod pages;
mod plan;
mod preview;
mod shown;
mod snapshot;
mod tree;
mod volume;
mod walk;

pub use bounds::{NotEntered, Reason};
pub use careful::{Seen, Why};
pub use disk::is_hard_disk;
pub use drives::{
    forget_drive, remember, remembered_drives, Drive, DriveState, Kept, NotKept, ReadFolder,
    Recorder, Unreadable,
};
pub use du::{du, DuChild, DuPath, DuReport};
pub use dupes::{HashCache, HASH_SAVE_INTERVAL, HELD_DIR, TRASH_DIRS};
pub use find::{find_everywhere, FindError, FindReport, FoundEverywhere, Hit, HitOn, Kind, Query};
pub use held::{
    apply_plan, data_dir, empty_held, held_files, held_left_out, held_plans, undo, undo_one,
    ApplyReport, EmptyReport, HeldFile, HeldLeftOut, HeldPlan, HeldState, HoldOptions, Left,
    UndoReport,
};
pub use ignore::{IgnoreList, Ignored, IgnoredKind, LeftOut};
pub use mounted::{mounted_drives, MountedDrive};
pub use mounts::{mounts, Mount};
pub use original::Originals;
pub use plan::{
    find_duplicates_everywhere, write_plan, Alike, AlikeFile, Alikes, DuplicatesEverywhere, Keep,
    Place, Plan, PlanEnd, PlanError, PlanFile, PlanGroup, PlanHead, PlanOptions, PlanSummary,
    Stays,
};
pub use preview::{
    Asked, Endings, FolderSet, On, OnVolume, Preview, Reclaimed, Row, Sift, Sifted, Sort, Which,
    Written,
};

pub use shown::{shown_is_ambiguous, Shown};
pub use snapshot::{
    diff, format_timestamp, DiffReport, DirDelta, FileDelta, Snapshot, SnapshotError,
    DIFF_FILE_LIMIT, SNAPSHOT_FORMAT,
};
pub use tree::ScanTree;
pub use volume::Volume;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

/// The example in the README is built and run with the tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;

/// Options controlling how the filesystem is walked (shared by scan + dupes).
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Maximum depth below the root (`None` = unlimited; `Some(1)` = root's children).
    pub max_depth: Option<usize>,
    /// Follow symbolic links / junctions (default `false` — avoids loops + surprises).
    pub follow_symlinks: bool,
    /// Glob patterns; a path is skipped if the glob matches the whole path, any
    /// path component below the walked root, or the file name (so
    /// `node_modules` and `*.tmp` both work).
    pub exclude: Vec<String>,
    /// The user's own list of what to leave out, by the same rules. What it left
    /// out is counted: see [`Progress::ignored`] and [`PlanSummary::ignored`].
    pub ignore: IgnoreList,
    /// Threads listing directories (`None` = twice the CPU cores, which keeps
    /// SSDs busy, or three where the root is on a hard disk). A duplicate search
    /// reads as many files at once on a hard disk (`None` = two) and takes all
    /// cores everywhere else.
    pub threads: Option<usize>,
    /// Read the NTFS Master File Table instead of listing directories: a
    /// whole drive in seconds. Needs administrator rights and a local NTFS
    /// volume, and does not follow links; otherwise the directory walk is
    /// used. See [`ScanTree::engine`] for which one ran.
    pub mft: bool,
    /// Do that by itself where it is likely to be faster: for a whole drive, and for a
    /// folder with a large part of its files. How many that has is known where it is
    /// remembered (see [`remember`] and [`data_dir`]); else a scan begins folder by
    /// folder, and changes over once that has taken longer than the table would. Without
    /// administrator rights nothing changes, and nothing is said of it.
    pub mft_where_it_pays: bool,
    /// Go into network drives (and FUSE ones, which may be) that are mounted
    /// below the root or reached by a followed link. By default such a folder is
    /// named as [`NotEntered`] and not read. A root on a network drive is read
    /// either way.
    pub network: bool,
    /// Stay on the file system of the root, as `du -x` does.
    pub one_file_system: bool,
    /// Leave the holding folders of clean-up plans out: they are named as
    /// [`NotEntered`], and [`held_left_out`] says how much is in them.
    pub hide_held: bool,
}

#[cfg(windows)]
impl Options {
    /// The same, read folder by folder.
    pub(crate) fn by_folders(&self) -> Options {
        Options {
            mft: false,
            mft_where_it_pays: false,
            ..self.clone()
        }
    }
}

/// Live progress + cancellation shared with a running scan / duplicate search.
/// Clone it (the inner counters are shared) to observe or cancel from another
/// thread while the operation runs.
#[derive(Clone, Default, Debug)]
pub struct Progress {
    files: Arc<AtomicU64>,
    bytes: Arc<AtomicU64>,
    cancel: Arc<AtomicBool>,
    /// Ends only the part of the operation that has it.
    enough: Option<Arc<AtomicBool>>,
    phase: Arc<AtomicU64>,
    total_files: Arc<AtomicU64>,
    total_bytes: Arc<AtomicU64>,
    not_entered: Arc<Mutex<Vec<NotEntered>>>,
    ignored: Arc<Mutex<Option<LeftOut>>>,
    recording: Arc<AtomicBool>,
    recorded: Arc<Mutex<Vec<Recorder>>>,
}

/// What a duplicate search is doing (see [`Progress::phase`]).
pub mod phase {
    /// Listing files (also the only phase of a scan).
    pub const WALK: u64 = 0;
    /// Reading the start and end of every same-size candidate.
    pub const SAMPLE: u64 = 1;
    /// Hashing whole files that still look alike.
    pub const HASH: u64 = 2;
    /// Comparing files and writing down the groups of a clean-up plan.
    pub const PLAN: u64 = 3;
    /// Moving files into a holding folder, back out of it, or deleting them there.
    pub const HELD: u64 = 4;
}

impl Progress {
    /// Files seen (or, past the walk, processed) so far.
    pub fn files(&self) -> u64 {
        self.files.load(Ordering::Relaxed)
    }
    /// Bytes seen (or, past the walk, read) so far.
    pub fn bytes(&self) -> u64 {
        self.bytes.load(Ordering::Relaxed)
    }
    /// The current [`phase`]; a scan stays in [`phase::WALK`].
    pub fn phase(&self) -> u64 {
        self.phase.load(Ordering::Relaxed)
    }
    /// Files the current phase will process (0 while walking: unknown).
    pub fn total_files(&self) -> u64 {
        self.total_files.load(Ordering::Relaxed)
    }
    /// Bytes the current phase will read (0 while walking: unknown).
    pub fn total_bytes(&self) -> u64 {
        self.total_bytes.load(Ordering::Relaxed)
    }
    /// The folders a duplicate search left out by intent (see
    /// [`Options::network`]), by path. A scan says them in its report.
    pub fn not_entered(&self) -> Vec<NotEntered> {
        self.not_entered
            .lock()
            .map_or_else(|_| Vec::new(), |n| n.clone())
    }
    /// What the ignore list made a duplicate search leave out
    /// ([`Options::ignore`]).
    pub fn ignored(&self) -> Option<LeftOut> {
        self.ignored.lock().ok()?.clone()
    }
    /// Write down what the walks of this operation list, for [`remember`].
    pub fn record(&self) {
        self.recording.store(true, Ordering::Relaxed);
    }
    /// What was written down since [`Progress::record`], each folder that was walked
    /// by itself.
    pub fn recorded(&self) -> Vec<Recorder> {
        let recorded = self.recorded.lock();
        recorded.map_or_else(|_| Vec::new(), |mut all| std::mem::take(&mut *all))
    }
    /// A recorder for a walk of `root`, where one is asked for. The walks within it
    /// have none of their own until it is given back.
    pub(crate) fn recorder(&self, root: &Path, opts: &Options) -> Option<Recorder> {
        let on = self.recording.swap(false, Ordering::Relaxed);
        on.then(|| Recorder::new(root, opts))
    }
    /// The walk it is for is done.
    pub(crate) fn give_back(&self, recorder: Option<Recorder>) {
        let Some(recorder) = recorder else { return };
        self.recording.store(true, Ordering::Relaxed);
        self.hand_in(recorder.ended(!self.cancelled()));
    }
    /// What another program wrote down for this operation ([`Recorder::load`]).
    pub fn hand_in(&self, recorder: Recorder) {
        if let Ok(mut all) = self.recorded.lock() {
            all.push(recorder);
        }
    }
    /// Set the counters from outside — for an operation that runs in another
    /// process and reports its progress back (the elevated MFT helper).
    pub fn set_counts(&self, files: u64, bytes: u64) {
        self.files.store(files, Ordering::Relaxed);
        self.bytes.store(bytes, Ordering::Relaxed);
    }
    /// Start a new phase: counters restart at 0 against the given totals.
    fn enter(&self, phase: u64, total_files: u64, total_bytes: u64) {
        self.files.store(0, Ordering::Relaxed);
        self.bytes.store(0, Ordering::Relaxed);
        self.total_files.store(total_files, Ordering::Relaxed);
        self.total_bytes.store(total_bytes, Ordering::Relaxed);
        self.phase.store(phase, Ordering::Relaxed);
    }
    /// Ask the running operation to stop as soon as possible.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
    /// Whether cancellation has been requested.
    pub fn cancelled(&self) -> bool {
        let set = |flag: &Arc<AtomicBool>| flag.load(Ordering::Relaxed);
        set(&self.cancel) || self.enough.as_ref().is_some_and(set)
    }
    /// The same operation, for a part of it that `enough` ends too.
    #[cfg(windows)]
    pub(crate) fn part(&self, enough: &Arc<AtomicBool>) -> Progress {
        Progress {
            enough: Some(enough.clone()),
            ..self.clone()
        }
    }
    /// The last walk is done anew: what it wrote down goes.
    #[cfg(windows)]
    pub(crate) fn forget_last(&self) {
        if self.recording.load(Ordering::Relaxed) {
            if let Ok(mut all) = self.recorded.lock() {
                all.pop();
            }
        }
    }
}

/// A single file with its size in bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    #[serde(serialize_with = "crate::shown::path")]
    pub path: PathBuf,
    /// Allocated size on disk — what the file actually occupies. This is what
    /// disk-usage scanning reports, so OneDrive/dehydrated placeholders and
    /// sparse files count their real footprint (often ~0), not their logical
    /// length. See [`on_disk_size`].
    pub size: u64,
    /// Logical (content) length from the file metadata. Used by duplicate
    /// detection, where byte-identical files must group by content size
    /// regardless of how they are allocated on disk.
    pub logical_size: u64,
    /// False for a further name of a file that counts under another one: a hard
    /// link, or a followed link to it. Its sizes are the file's, but no total has
    /// them a second time. Set in a scan's report; written only when false.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub counted: bool,
}

/// Aggregated size of a directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirSize {
    #[serde(serialize_with = "crate::shown::path")]
    pub path: PathBuf,
    pub size: u64,
    pub file_count: u64,
    /// False if part of the folder was never read (it lies at or below the
    /// depth limit, or the walk was cancelled): `size` and `file_count` are
    /// then lower bounds, and 0 when the folder itself was not read. Written
    /// only when false.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub complete: bool,
    /// Why the folder itself was not read, where that was intent: it is on a
    /// network drive, say. The folders above it are complete without it. Written
    /// only where set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_measured: Option<Reason>,
}

fn yes() -> bool {
    true
}

fn is_true(b: &bool) -> bool {
    *b
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// Bytes and file count of one file extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtStat {
    /// Lower-cased extension without the dot (`""` for files without one).
    pub ext: String,
    pub size: u64,
    pub count: u64,
}

/// Files whose size falls below `upper` (and at or above the previous
/// bucket's bound). The last bucket has no upper bound.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SizeBucket {
    pub upper: Option<u64>,
    pub size: u64,
    pub count: u64,
}

/// What a directory's files are made of: bytes per extension (largest first)
/// and how the files spread over size ranges.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileStats {
    pub extensions: Vec<ExtStat>,
    pub size_buckets: Vec<SizeBucket>,
}

/// Upper bounds of the [`SizeBucket`]s: 4 KB, 64 KB, 1 MB, 16 MB, 128 MB,
/// 1 GB, 4 GB, then everything bigger.
pub const SIZE_BUCKET_BOUNDS: [u64; 7] = [
    4 << 10,
    64 << 10,
    1 << 20,
    16 << 20,
    128 << 20,
    1 << 30,
    4 << 30,
];

/// Summary of a scan.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanReport {
    #[serde(serialize_with = "crate::shown::path")]
    pub root: PathBuf,
    /// The space of every file, each once however many names it has. The first
    /// name by path is the one that counts, and its folder has the file.
    pub total_size: u64,
    /// Files, each once.
    pub total_files: u64,
    pub total_dirs: u64,
    /// Further names of files that count under another name: listed and found,
    /// in no total. Written only where there are some.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub other_names: u64,
    /// Entries that could not be read (permissions, races) and were skipped.
    pub skipped: u64,
    /// Real sub-folders only, largest first.
    pub children: Vec<DirSize>,
    /// Bytes of files sitting directly in the scanned root (not in any sub-folder).
    pub root_files_size: u64,
    pub root_files_count: u64,
    /// Largest individual files, largest first.
    pub top_files: Vec<FileEntry>,
    /// Total bytes of the filesystem holding the scanned root (0 if unknown).
    pub disk_total: u64,
    /// Available bytes on that filesystem for non-privileged users (0 if unknown).
    pub disk_free: u64,
    /// True if the walk was cancelled via [`Progress::cancel`] — every number
    /// above then covers only the part of the tree seen before the stop.
    #[serde(default)]
    pub cancelled: bool,
    /// False if some folder below was never read (depth limit, or a
    /// cancelled walk): every number above is then a lower bound. Written
    /// only when false. Folders in `not_entered` do not make it false: they are
    /// no part of what was to be measured.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub complete: bool,
    /// Folders that are there and were left out by intent, by path: network
    /// drives (see [`Options::network`]) and, where asked for, other file
    /// systems. No number above has anything of them. Written only where some are.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_entered: Vec<NotEntered>,
}

/// A group of byte-identical files (hard links to the same physical file are
/// collapsed, so `wasted` reflects space that is actually reclaimable).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DupGroup {
    pub hash: String,
    pub size: u64,
    #[serde(serialize_with = "crate::shown::paths")]
    pub files: Vec<PathBuf>,
    /// The time of each of `files` when it was read, in nanoseconds since 1970 (0:
    /// not known), for [`reclaim`] to know a file that changed since. Written as
    /// text: JavaScript has no whole numbers that long.
    #[serde(serialize_with = "as_text")]
    pub modified: Vec<u64>,
    /// Bytes reclaimable if all but one copy is removed.
    pub wasted: u64,
}

fn as_text<S: serde::Serializer>(all: &[u64], s: S) -> Result<S::Ok, S::Error> {
    s.collect_seq(all.iter().map(u64::to_string))
}

impl DupGroup {
    /// The `i`th file, as it was found.
    pub fn seen(&self, i: usize) -> Seen {
        Seen {
            path: self.files[i].clone(),
            modified: self.modified.get(i).copied().filter(|m| *m != 0),
        }
    }
}

/// How to reclaim the space taken by redundant duplicate copies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReclaimAction {
    /// Permanently delete the redundant copies.
    Delete,
    /// Move the redundant copies to the OS trash / recycle bin.
    Trash,
    /// Delete the copy and recreate it as a hard link to the kept file.
    Hardlink,
}

/// Outcome of a [`reclaim`] call.
#[derive(Debug, Serialize)]
pub struct ReclaimReport {
    pub removed: usize,
    /// Bytes that came free: nothing for a copy that has further names.
    pub reclaimed: u64,
    /// The files left as they were, each with the reason.
    pub errors: Vec<String>,
    /// The same, for programs.
    pub left: Vec<LeftCopy>,
    pub dry_run: bool,
}

/// A copy that [`reclaim`] left as it was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LeftCopy {
    #[serde(serialize_with = "crate::shown::path")]
    pub path: PathBuf,
    /// The file that was to stay.
    #[serde(serialize_with = "crate::shown::path")]
    pub kept: PathBuf,
    pub reason: Why,
    /// The reason in words.
    pub why: String,
}

impl LeftCopy {
    /// Whether it was left because nothing proves that it is a copy: it may be the
    /// kept file itself, seen at a second place.
    pub fn in_doubt(&self) -> bool {
        self.reason == Why::PerhapsOneFile
    }
}

/// How to remove a path with [`remove_path`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoveMode {
    /// Permanently delete (files unlinked in parallel for speed).
    Delete,
    /// Move to the OS trash / recycle bin (reversible).
    Trash,
}

/// Outcome of a [`remove_path`] call.
#[derive(Debug, Serialize)]
pub struct RemoveReport {
    #[serde(serialize_with = "crate::shown::path")]
    pub root: PathBuf,
    /// Files removed (or, in a dry run, that would be removed). One that stayed
    /// is not among them.
    pub files: u64,
    /// Directories removed (or that would be).
    pub dirs: u64,
    /// The size of the files removed (or that would be). A file that keeps a name,
    /// here or elsewhere, counts nothing. What went to the trash takes its space
    /// until that is emptied.
    pub bytes: u64,
    pub errors: Vec<String>,
    pub dry_run: bool,
}

/// Exclude patterns as one matcher. On Windows names compare without regard
/// to case, like the filesystem does (`*.DLL` excludes `x.dll`).
pub(crate) fn build_globset(patterns: &[String]) -> globset::GlobSet {
    let mut builder = globset::GlobSetBuilder::new();
    for p in patterns {
        if let Ok(g) = globset::GlobBuilder::new(p)
            .case_insensitive(cfg!(windows))
            .build()
        {
            builder.add(g);
        }
    }
    builder
        .build()
        .unwrap_or_else(|_| globset::GlobSet::empty())
}

/// Return the exclude patterns that aren't valid globs, so a caller can warn
/// instead of silently ignoring a typo like `[bad`.
pub fn validate_globs(patterns: &[String]) -> Vec<String> {
    patterns
        .iter()
        .filter(|p| globset::Glob::new(p).is_err())
        .cloned()
        .collect()
}

/// True if `path` should be excluded: the glob matches the whole path, any
/// component below `root` (e.g. a `node_modules` dir), or the file name (e.g.
/// `*.tmp`). Components of `root` itself never count, so excluding `Users`
/// still allows a scan of `C:\Users\me`.
pub(crate) fn is_excluded(glob: &globset::GlobSet, root: &Path, path: &Path) -> bool {
    if glob.is_empty() {
        return false;
    }
    if glob.is_match(path) {
        return true;
    }
    path.strip_prefix(root)
        .unwrap_or(path)
        .components()
        .any(|c| glob.is_match(c.as_os_str()))
}

/// Bytes a file actually occupies on disk, as opposed to its logical length
/// ([`std::fs::Metadata::len`]). The two differ for sparse files, filesystem
/// compression, and — the case that matters most here — cloud placeholders
/// (OneDrive "online-only" files) that advertise their full cloud size in the
/// metadata but store ~0 bytes locally. A disk-usage tool must count the real
/// footprint, or a folder full of placeholders is reported wildly too large.
#[cfg(windows)]
pub(crate) fn on_disk_size(meta: &std::fs::Metadata, path: &Path) -> u64 {
    compressed_size(path).unwrap_or(meta.len())
}

/// [`on_disk_size`] of a file whose attributes and length are known, for a whole
/// drive of them: asked only where the attributes say that it can differ.
#[cfg(windows)]
pub(crate) fn size_by_attributes(attributes: u32, length: u64, path: &Path) -> u64 {
    // Only these attributes can make on-disk size diverge from the logical
    // length. For the overwhelmingly common normal file we skip the extra
    // syscall and use the length we already have, keeping the scan hot path
    // exactly as cheap as before.
    const SPARSE: u32 = 0x0000_0200;
    const REPARSE_POINT: u32 = 0x0000_0400;
    const COMPRESSED: u32 = 0x0000_0800;
    const OFFLINE: u32 = 0x0000_1000;
    const RECALL_ON_OPEN: u32 = 0x0004_0000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
    const WEIRD: u32 =
        SPARSE | REPARSE_POINT | COMPRESSED | OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS;

    if attributes & WEIRD != 0 {
        if let Some(actual) = compressed_size(path) {
            return actual;
        }
    }
    length
}

/// Actual allocated size via `GetCompressedFileSizeW`. Returns `None` on error
/// so the caller can fall back to the logical length.
#[cfg(windows)]
pub(crate) fn compressed_size(path: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCompressedFileSizeW(lp_file_name: *const u16, lp_file_size_high: *mut u32) -> u32;
        fn GetLastError() -> u32;
        fn SetLastError(dw_err_code: u32);
    }
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut high: u32 = 0;
    // Clear any stale error first: a legitimate low dword of 0xFFFFFFFF is only
    // distinguishable from failure by GetLastError, which the API does not
    // reset on success.
    // SAFETY: no preconditions.
    unsafe { SetLastError(0) };
    // SAFETY: `wide` is a valid NUL-terminated UTF-16 string kept alive for the
    // call, and `high` is a valid out-pointer to a u32.
    let low = unsafe { GetCompressedFileSizeW(wide.as_ptr(), &mut high) };
    if low == u32::MAX {
        // INVALID_FILE_SIZE is only an error when GetLastError != NO_ERROR;
        // otherwise it is a legitimate low dword equal to 0xFFFFFFFF.
        // SAFETY: no preconditions.
        if unsafe { GetLastError() } != 0 {
            return None;
        }
    }
    Some(((high as u64) << 32) | low as u64)
}

/// Bytes a file actually occupies on disk. On Unix `st_blocks` (512-byte units)
/// reflects the real allocation, so sparse files and holes count correctly.
#[cfg(unix)]
pub(crate) fn on_disk_size(meta: &std::fs::Metadata, _path: &Path) -> u64 {
    use std::os::unix::fs::MetadataExt;
    meta.blocks().saturating_mul(512)
}

/// Fallback for platforms without an allocation query: use the logical length.
#[cfg(not(any(windows, unix)))]
pub(crate) fn on_disk_size(meta: &std::fs::Metadata, _path: &Path) -> u64 {
    meta.len()
}

/// Walk `root` recursively and return every file with its size (default options),
/// under each of its names.
pub fn walk_files(root: &Path) -> Vec<FileEntry> {
    collect_files(root, &Options::default(), &Progress::default())
}

/// Every file below `root` (honouring `opts`), in no particular order.
fn collect_files(root: &Path, opts: &Options, progress: &Progress) -> Vec<FileEntry> {
    let mut files = Vec::new();
    let _ = walk::walk(root, opts, progress, |b| files.extend(b.files));
    files
}

/// Scan `root` with default options. See [`scan_with_progress`].
pub fn scan(root: &Path, top_n: usize) -> ScanReport {
    scan_with_progress(root, top_n, &Options::default(), &Progress::default())
}

/// Scan `root`: total size, the `top_n` biggest immediate sub-folders, the bytes of
/// files directly in the root, and the `top_n` biggest files. Reports live progress
/// and can be cancelled via [`Progress`]. Builds a [`ScanTree`] under the hood;
/// keep the tree instead if you want to drill into sub-folders afterwards.
pub fn scan_with_progress(
    root: &Path,
    top_n: usize,
    opts: &Options,
    progress: &Progress,
) -> ScanReport {
    ScanTree::build(root, opts, progress).root_report(top_n)
}

/// Total and available bytes of the filesystem that holds `path`. Returns
/// `(0, 0)` if the platform query fails (e.g. an unmounted or unreadable path),
/// so callers can treat 0 as "unknown" without handling an error.
pub fn disk_space(path: &Path) -> (u64, u64) {
    let total = fs4::total_space(path).unwrap_or(0);
    let free = fs4::available_space(path).unwrap_or(0);
    (total, free)
}

/// Find duplicate files under `root` with default options. See [`find_duplicates_with_progress`].
pub fn find_duplicates(root: &Path, min_size: u64) -> Vec<DupGroup> {
    find_duplicates_with_progress(root, min_size, &Options::default(), &Progress::default())
}

/// Find groups of byte-identical files under `root`, ignoring files smaller than
/// `min_size` bytes and zero-byte files. Reports live progress (see
/// [`Progress::phase`]) and can be cancelled (no groups are returned then).
///
/// Cheap and correct: group by size, open each candidate once (collapsing hard
/// links and hashing both ends), then BLAKE3 the whole of what still matches —
/// every step in parallel per file. See [`find_duplicates_cached`] to reuse
/// hashes between searches.
pub fn find_duplicates_with_progress(
    root: &Path,
    min_size: u64,
    opts: &Options,
    progress: &Progress,
) -> Vec<DupGroup> {
    dupes::find(root, min_size, opts, progress, None)
}

/// [`find_duplicates_with_progress`] that takes hashes from `cache` for files
/// whose size and modification time are unchanged and records what it learns
/// while it goes, so a repeated search only reads files that changed, and one
/// broken off is not lost. See [`HashCache::saving_while`] for a crash.
pub fn find_duplicates_cached(
    root: &Path,
    min_size: u64,
    opts: &Options,
    progress: &Progress,
    cache: &HashCache,
) -> Vec<DupGroup> {
    dupes::find(root, min_size, opts, progress, cache)
}

/// Reclaim the space of redundant duplicate copies: keep `keep`, act on every
/// file in `remove`, all of them `size` bytes long and found below `root`.
///
/// Before each one both files are looked at again. One that is gone, changed since
/// it was found, a link or behind one, or the kept file under another name is left
/// and named in the errors. Before a copy is deleted for good, or replaced by a
/// hard link, both are read whole and compared. When `dry_run` is true nothing is
/// read or changed - the report shows what *would* happen.
pub fn reclaim(
    root: &Path,
    keep: &Seen,
    remove: &[Seen],
    size: u64,
    action: ReclaimAction,
    dry_run: bool,
) -> ReclaimReport {
    reclaim_across(root, root, keep, remove, size, action, dry_run)
}

/// [`reclaim`] where the file that stays lies below another folder than the copies.
pub(crate) fn reclaim_across(
    kept_root: &Path,
    root: &Path,
    keep: &Seen,
    remove: &[Seen],
    size: u64,
    action: ReclaimAction,
    dry_run: bool,
) -> ReclaimReport {
    let mut report = ReclaimReport {
        removed: 0,
        reclaimed: 0,
        errors: Vec::new(),
        left: Vec::new(),
        dry_run,
    };
    for copy in remove.iter().filter(|c| c.path != keep.path) {
        match reclaim_one((kept_root, root), keep, copy, size, action, dry_run) {
            Ok(freed) => {
                report.removed += 1;
                report.reclaimed = report.reclaimed.saturating_add(freed);
            }
            Err(why) => {
                let text = format!("{}: {why}", copy.path.display());
                report.errors.push(text);
                report.left.push(LeftCopy {
                    path: copy.path.clone(),
                    kept: keep.path.clone(),
                    why: why.to_string(),
                    reason: why,
                });
            }
        }
    }
    report
}

/// The bytes that came free.
fn reclaim_one(
    (kept_root, root): (&Path, &Path),
    keep: &Seen,
    copy: &Seen,
    size: u64,
    action: ReclaimAction,
    dry_run: bool,
) -> Result<u64, Why> {
    let (kept, facts) = careful::look_at_both(kept_root, root, keep, copy, size)?;
    let freed = if facts.names > 1 { 0 } else { size };
    let both = ((&*keep.path, &kept), (&*copy.path, &facts));
    if dry_run {
        // Where nothing could tell that they are two, not even a dry run counts it.
        // Each way below asks for itself.
        return careful::proof(both.0, both.1).map(|_| freed);
    }
    let destroy = |end| careful::destroy(both.0, both.1, end, &careful::unwatched);
    match action {
        ReclaimAction::Delete => destroy(careful::End::Delete)?,
        ReclaimAction::Hardlink => destroy(careful::End::Link)?,
        ReclaimAction::Trash => {
            // Without the times from the search only the content can tell.
            if keep.modified.is_none() || copy.modified.is_none() {
                careful::compare(both.0, both.1)?;
            }
            let proof = careful::told_apart(both.0, both.1)?;
            to_the_trash((&keep.path, &kept), &copy.path, proof)?;
        }
    }
    Ok(freed)
}

/// The way into the trash. On a Mac it is not by Finder: before that moves a link, or
/// what the user has no right to, it asks for a password in a window and waits for it.
fn the_trash() -> trash::TrashContext {
    #[cfg(target_os = "macos")]
    {
        use trash::macos::{DeleteMethod, TrashContextExtMacos};
        let mut trash = trash::TrashContext::new();
        trash.set_delete_method(DeleteMethod::NsFileManager);
        trash
    }
    #[cfg(not(target_os = "macos"))]
    trash::TrashContext::new()
}

/// Why the file at `path` did not go to the trash, for the user.
#[cfg(not(target_os = "macos"))]
fn not_trashed(e: &trash::Error, _path: &Path) -> String {
    e.to_string()
}
#[cfg(target_os = "macos")]
fn not_trashed(e: &trash::Error, path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let (trash::Error::Unknown { description } | trash::Error::Os { description, .. }) = e else {
        return e.to_string();
    };
    if std::fs::symlink_metadata(path).is_err() {
        return e.to_string();
    }
    // To take a file away is a right to its folder.
    let folder = path
        .parent()
        .map(|p| std::ffi::CString::new(p.as_os_str().as_bytes()));
    let may = match folder {
        // SAFETY: a text that ends with a zero, kept for the call.
        Some(Ok(folder)) => unsafe { libc::access(folder.as_ptr(), libc::W_OK | libc::X_OK) == 0 },
        _ => true,
    };
    if !may {
        return "you have no permission to move it to the trash; it stays where it is".into();
    }
    // The system has its own words for it, in the user's language.
    let said = description.split_once("` failed: ").map(|(_, said)| said);
    format!("{} It stays where it is.", said.unwrap_or(description))
}

/// Put `copy` into the trash. If it was the kept file itself, at a second path that
/// no number told, both are gone then, and it is taken back. For that the system has to
/// name what it became there, which takes Windows as long as the rest: where their
/// numbers tell two files apart nobody asks.
fn to_the_trash(
    kept: (&Path, &careful::Facts),
    copy: &Path,
    proof: careful::Proof,
) -> Result<(), Why> {
    let item = match proof {
        careful::Proof::Numbers => the_trash().delete(copy).map(|()| None),
        careful::Proof::Name => the_trash().delete_with_info(copy),
    };
    let item = item.map_err(|e| Why::System(not_trashed(&e, copy)))?;
    #[cfg(test)]
    tests::TRASHED.with_borrow_mut(|all| all.extend(item.clone()));
    if careful::look_again(kept.0) == Err(Why::Gone) {
        return Err(out_of_the_trash(kept, item));
    }
    Ok(())
}

/// Take back the kept file by the `item` that the system named for it, and by no
/// other: what is to be said of it. Tried once, and nothing is replaced.
fn out_of_the_trash(kept: (&Path, &careful::Facts), item: Option<trash::TrashItem>) -> Why {
    let still_there = |how: &str| {
        let what = "was the kept file itself, at another path, and is still in the trash";
        Why::System(format!("{what}: {how}"))
    };
    let Some(item) = item else {
        return still_there("take it back from there");
    };
    match trash::os_limited::restore_all([item]) {
        Ok(()) => Why::OneFileTwoPaths,
        Err(trash::Error::RestoreCollision { .. }) => {
            still_there("something else is in its place now")
        }
        // It can be back all the same, where only the trash's note of it stayed.
        Err(_)
            if careful::look_again(kept.0)
                .is_ok_and(|now| now.as_found(kept.1.length, Some(kept.1.modified))) =>
        {
            Why::OneFileTwoPaths
        }
        Err(e) => still_there(&format!("it could not be put back ({e})")),
    }
}

/// The bytes that go with a name.
#[derive(Clone, Copy)]
enum Frees {
    /// These; none with a link.
    Own(u64),
    /// Those of a file that may have more names, with the last of them: its place in
    /// [`Listed::several`].
    WithTheLast(usize),
}

/// A file that may have more names than one.
struct Several {
    size: u64,
    /// Its names below the path that is removed, and the place of one in [`Listed::files`].
    here: u64,
    one: usize,
    /// How many names it still has, those elsewhere too.
    left: AtomicU64,
}

/// What is there to be removed.
#[derive(Default)]
struct Listed {
    files: Vec<(PathBuf, Frees)>,
    dirs: Vec<PathBuf>,
    several: Vec<Several>,
}

/// Files, directories and bytes.
type Figures = (u64, u64, u64);

impl Listed {
    /// Ask how many names the files have that may have several.
    fn count_names(&mut self) {
        let files = &self.files;
        self.several.par_iter_mut().for_each(|s| {
            *s.left.get_mut() = names_of(&files[s.one].0).unwrap_or(s.here);
        });
    }

    /// The figures if all of it goes.
    fn all(&self) -> Figures {
        let own = self.files.iter().map(|(_, frees)| match frees {
            Frees::Own(size) => *size,
            Frees::WithTheLast(_) => 0,
        });
        let last = |s: &&Several| s.left.load(Ordering::Relaxed) <= s.here;
        let shared = self.several.iter().filter(last).map(|s| s.size);
        let bytes = own.chain(shared).fold(0, u64::saturating_add);
        (self.files.len() as u64, self.dirs.len() as u64, bytes)
    }

    /// A name is gone: the bytes that went with it. Told once for each.
    fn gone(&self, frees: Frees) -> u64 {
        match frees {
            Frees::Own(size) => size,
            Frees::WithTheLast(n) => {
                let s = &self.several[n];
                match s.left.fetch_sub(1, Ordering::Relaxed) {
                    1 => s.size,
                    _ => 0,
                }
            }
        }
    }

    /// The figures of what is not there any more, after the trash answered with an
    /// error for `path`: a part may have gone before. `at` is where that is, by
    /// [`place_of`] from before the trash was asked. In doubt it is still there.
    fn no_longer_there(&self, path: &Path, at: &Path) -> Figures {
        let gone = |p: &Path| {
            let looked = std::fs::symlink_metadata(p);
            looked.is_err_and(|e| careful::Why::from(e) == careful::Why::Gone)
        };
        if gone(at) {
            // A drive that was pulled out took nothing to the trash.
            return match at.parent().is_some_and(Path::is_dir) {
                true => self.all(),
                false => (0, 0, 0),
            };
        }
        let gone = |p: &Path| match p.strip_prefix(path) {
            Ok(below) if !below.as_os_str().is_empty() => gone(&at.join(below)),
            _ => false,
        };
        let of = self.files.par_iter().filter(|(f, _)| gone(f));
        let (files, bytes) = of
            .map(|(_, frees)| (1, self.gone(*frees)))
            .reduce(|| (0, 0), |a, b| (a.0 + b.0, a.1.saturating_add(b.1)));
        let dirs = self.dirs.par_iter().filter(|d| gone(d)).count();
        (files, dirs as u64, bytes)
    }
}

/// Where `path` is, whatever the current directory is later: Windows takes the program
/// out of a folder that it is to move to the trash. A link is not followed.
///
/// To Windows `a.` and `a ` mean `a`, but not in the form that `canonicalize` gives:
/// there each name is taken as it is. So the names below are found in it as they were
/// listed, and the last one of `path` has to be the one it means before it is put there.
fn place_of(path: &Path) -> Option<PathBuf> {
    let path = std::path::absolute(path).ok()?;
    match (path.parent(), path.file_name()) {
        (Some(above), Some(name)) => Some(above.canonicalize().ok()?.join(name)),
        // A drive, or with a `..` at its end: a folder.
        _ => path.canonicalize().ok(),
    }
}

/// Delete a file or a link, never what a link leads to.
fn delete_entry(path: &Path) -> std::io::Result<()> {
    let Err(as_file) = std::fs::remove_file(path) else {
        return Ok(());
    };
    // A junction, or a link to a folder on Windows, goes only as a folder.
    let Err(as_folder) = std::fs::remove_dir(path) else {
        return Ok(());
    };
    // Each has its reason from the way it can go: a file in use is no folder.
    Err(if is_folder_entry(path) {
        as_folder
    } else {
        as_file
    })
}

/// Whether what is at `path` itself goes as a folder does.
fn is_folder_entry(path: &Path) -> bool {
    let Ok(m) = std::fs::symlink_metadata(path) else {
        return false;
    };
    #[cfg(windows)]
    {
        const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
        std::os::windows::fs::MetadataExt::file_attributes(&m) & FILE_ATTRIBUTE_DIRECTORY != 0
    }
    #[cfg(not(windows))]
    m.is_dir()
}

/// Remove a file or an entire directory tree — permanently, or to the OS trash.
///
/// Symlinks and junctions are never followed, so the operation can never escape
/// `path` and touch files outside the tree. When `dry_run` is true nothing is
/// changed; the report tells you how many files/dirs and how many bytes *would*
/// be removed. Otherwise it counts what really went: with an error that is less.
/// Permanent deletion unlinks files in parallel (rayon) for speed on
/// large trees, then removes the now-empty directories deepest-first. Trash moves
/// the whole path to the recycle bin in a single OS call (already fast, so it is
/// not parallelised). A network drive mounted below is never emptied: it stays,
/// and what holds it, and is said in the errors. Cancellation via [`Progress`] is honoured between files.
pub fn remove_path(
    path: &Path,
    mode: RemoveMode,
    dry_run: bool,
    progress: &Progress,
) -> RemoveReport {
    let mut listed = Listed::default();
    let mut errors: Vec<String> = Vec::new();
    let report = |(files, dirs, bytes): Figures, errors| RemoveReport {
        root: path.to_path_buf(),
        files,
        dirs,
        bytes,
        errors,
        dry_run,
    };

    let top = std::fs::symlink_metadata(path);
    let is_dir = top.as_ref().map(|m| m.is_dir()).unwrap_or(false);

    if is_dir {
        // Enumerate the tree once (never following links). The root goes into
        // `dirs` too, so the deepest-first removal below takes it down last.
        // The listing shares the caller's cancel flag but not its counters,
        // which count what is actually removed.
        let listing = Progress {
            cancel: progress.cancel.clone(),
            ..Progress::default()
        };
        listed.dirs.push(path.to_path_buf());
        let mut left_out = Vec::new();
        let mut places: HashMap<names::Id, usize> = HashMap::new();
        let _ = walk::walk(path, &Options::default(), &listing, |b| {
            for (f, known) in b.files.into_iter().zip(b.known) {
                let frees = match known {
                    None => Frees::Own(f.size),
                    Some(k) => {
                        let place = *places.entry(k.id).or_insert_with(|| {
                            listed.several.push(Several {
                                size: f.size,
                                here: 0,
                                one: listed.files.len(),
                                left: AtomicU64::new(0),
                            });
                            listed.several.len() - 1
                        });
                        listed.several[place].here += 1;
                        Frees::WithTheLast(place)
                    }
                };
                listed.files.push((f.path, frees));
            }
            listed.dirs.extend(b.subdirs);
            // Links and junctions are removed as entries, never followed.
            let links = b.others.into_iter().map(|link| (link, Frees::Own(0)));
            listed.files.extend(links);
            left_out.extend(b.not_entered);
        });
        listed.count_names();
        for n in &left_out {
            errors.push(format!("{}: {}, left alone", n.path.display(), n.reason));
        }
        let left_out: HashSet<PathBuf> = left_out.into_iter().map(|n| n.path).collect();
        listed.dirs.retain(|d| !left_out.contains(d));
        // In the bin it would be emptied with it.
        if mode == RemoveMode::Trash && !left_out.is_empty() && !dry_run {
            return report((0, 0, 0), errors);
        }
    } else {
        // A single file (or a symlink): remove just that entry.
        let bytes = match &top {
            Ok(m) if names_of(path).unwrap_or(1) < 2 => on_disk_size(m, path),
            _ => 0,
        };
        listed.files.push((path.to_path_buf(), Frees::Own(bytes)));
    }

    if dry_run {
        return report(listed.all(), errors);
    }

    let went = match mode {
        RemoveMode::Trash => {
            let at = place_of(path);
            let went = match the_trash().delete(path) {
                Ok(()) => listed.all(),
                Err(e) => {
                    errors.push(format!("{}: {}", path.display(), not_trashed(&e, path)));
                    at.map_or((0, 0, 0), |at| listed.no_longer_there(path, &at))
                }
            };
            progress.files.fetch_add(went.0, Ordering::Relaxed);
            went
        }
        RemoveMode::Delete => {
            // Unlink files in parallel, and links: the walk reports those as entries,
            // not directories, junctions too.
            let (files, bytes) = (AtomicU64::new(0), AtomicU64::new(0));
            let file_errors: Vec<String> = listed
                .files
                .par_iter()
                .filter_map(|(f, frees)| {
                    if progress.cancelled() {
                        return None;
                    }
                    match delete_entry(f) {
                        Ok(()) => {
                            progress.files.fetch_add(1, Ordering::Relaxed);
                            files.fetch_add(1, Ordering::Relaxed);
                            bytes.fetch_add(listed.gone(*frees), Ordering::Relaxed);
                            None
                        }
                        Err(e) => Some(format!("{}: {e}", f.display())),
                    }
                })
                .collect();
            errors.extend(file_errors);

            // Remove directories deepest-first. Within a single depth level no
            // dir contains another, so each level is removed in parallel; the
            // levels run deepest → shallowest so a dir is always empty when we
            // reach it.
            let mut dirs = std::mem::take(&mut listed.dirs);
            dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
            let mut stayed = 0;
            let mut i = 0;
            while i < dirs.len() {
                let depth = dirs[i].components().count();
                let mut j = i;
                while j < dirs.len() && dirs[j].components().count() == depth {
                    j += 1;
                }
                let level_errors: Vec<String> = dirs[i..j]
                    .par_iter()
                    .filter_map(|d| {
                        std::fs::remove_dir(d)
                            .err()
                            .map(|e| format!("{}: {e}", d.display()))
                    })
                    .collect();
                stayed += level_errors.len();
                errors.extend(level_errors);
                i = j;
            }
            let dirs = dirs.len() - stayed;
            (files.into_inner(), dirs as u64, bytes.into_inner())
        }
    };
    report(went, errors)
}

/// How many names the file at `path` has; a link's own, not of what it leads to.
#[cfg(unix)]
fn names_of(path: &Path) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    Some(std::fs::symlink_metadata(path).ok()?.nlink())
}
#[cfg(windows)]
fn names_of(path: &Path) -> Option<u64> {
    du::names_of(path)
}
#[cfg(not(any(unix, windows)))]
fn names_of(_path: &Path) -> Option<u64> {
    None
}

/// Format a byte count as a human-readable string, e.g. `1.5 GB`.
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{:.1} {}", size, UNITS[unit])
    }
}

/// Format a signed byte difference, e.g. `+1.5 GB`, `-300.0 MB`, or `0 B`.
pub fn human_delta(delta: i64) -> String {
    match delta {
        0 => "0 B".to_string(),
        d if d > 0 => format!("+{}", human_size(d.unsigned_abs())),
        d => format!("-{}", human_size(d.unsigned_abs())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn tmpdir(label: &str) -> PathBuf {
        let mut d = std::env::temp_dir();
        d.push(format!("diskghost-test-{}-{label}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn write(path: &Path, content: &[u8]) {
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p).unwrap();
        }
        let mut f = std::fs::File::create(path).unwrap();
        f.write_all(content).unwrap();
    }

    /// A file as a search finds it now.
    fn found(path: &Path) -> Seen {
        Seen {
            path: path.to_path_buf(),
            modified: Some(careful::look(path).unwrap().modified),
        }
    }

    #[test]
    fn scan_totals_and_children() {
        let d = tmpdir("scan");
        write(&d.join("a/1.bin"), &[0u8; 1000]);
        write(&d.join("a/2.bin"), &[0u8; 500]);
        write(&d.join("b/3.bin"), &[0u8; 200]);
        let r = scan(&d, 10);
        // Totals are on-disk (allocated) bytes, which round up to the block size
        // on filesystems like ext4, so assert a lower bound on the logical sum.
        assert!(r.total_size >= 1700, "total_size {} < 1700", r.total_size);
        assert_eq!(r.total_files, 3);
        assert_eq!(
            r.children[0].path.file_name().unwrap().to_str().unwrap(),
            "a"
        );
        assert!(
            r.children[0].size >= 1500,
            "children[0].size {} < 1500",
            r.children[0].size
        );
        // Logical sizes remain exact regardless of allocation.
        let logical: u64 = walk_files(&d).iter().map(|f| f.logical_size).sum();
        assert_eq!(logical, 1700);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn loose_root_files_are_not_folders() {
        let d = tmpdir("loose");
        write(&d.join("loose.bin"), &[0u8; 777]);
        write(&d.join("sub/inner.bin"), &[0u8; 300]);
        let r = scan(&d, 10);
        assert!(r
            .children
            .iter()
            .all(|c| c.path.file_name().unwrap() != "loose.bin"));
        assert_eq!(r.root_files_count, 1);
        assert!(
            r.root_files_size >= 777,
            "root_files_size {} < 777",
            r.root_files_size
        );
        assert_eq!(r.children.len(), 1);
        assert!(r.total_size >= 1077, "total_size {} < 1077", r.total_size);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn duplicates_detected() {
        let d = tmpdir("dupes");
        write(
            &d.join("x/dup1.bin"),
            b"hello world duplicate content that is long enough",
        );
        write(
            &d.join("y/dup2.bin"),
            b"hello world duplicate content that is long enough",
        );
        write(
            &d.join("z/unique.bin"),
            b"something else entirely here, also long enough!!",
        );
        let groups = find_duplicates(&d, 1);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].files.len(), 2);
        assert_eq!(groups[0].wasted, groups[0].size);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn hard_links_are_not_duplicates() {
        let d = tmpdir("hardlink");
        let a = d.join("a.bin");
        let b = d.join("b.bin");
        write(
            &a,
            b"identical bytes shared through a hard link, long enough",
        );
        if std::fs::hard_link(&a, &b).is_err() {
            std::fs::remove_dir_all(&d).ok();
            return;
        }
        let groups = find_duplicates(&d, 1);
        assert!(
            groups.is_empty(),
            "hard links must not be reported as duplicates, got {groups:?}"
        );
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn exclude_and_depth_options() {
        let d = tmpdir("opts");
        write(&d.join("keep.bin"), &[0u8; 100]);
        write(&d.join("junk.tmp"), &[0u8; 1000]);
        write(&d.join("nested/deep/deeper.bin"), &[0u8; 50]);

        // Exclude *.tmp by name.
        let opts = Options {
            exclude: vec!["*.tmp".into()],
            ..Default::default()
        };
        let r = scan_with_progress(&d, 20, &opts, &Progress::default());
        // junk.tmp is excluded, leaving keep.bin + deeper.bin. The file count is
        // the exact exclusion check; total_size is on-disk (block-rounded on some
        // filesystems) so it only gets a lower bound.
        assert_eq!(r.total_files, 2, "junk.tmp should be excluded");
        assert!(!r.top_files.iter().any(|f| f.path.ends_with("junk.tmp")));
        assert!(r.total_size >= 150, "total_size {}", r.total_size);

        // Depth 1: only the root's direct children are visited.
        let shallow = Options {
            max_depth: Some(1),
            ..Default::default()
        };
        let r2 = scan_with_progress(&d, 20, &shallow, &Progress::default());
        // deeper.bin (depth 3) must not be counted.
        assert!(!r2.top_files.iter().any(|f| f.path.ends_with("deeper.bin")));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn reclaim_dry_run_then_delete() {
        let d = tmpdir("reclaim");
        let keep = d.join("keep.bin");
        let dup1 = d.join("dup1.bin");
        let dup2 = d.join("dup2.bin");
        let body = b"reclaimable duplicate content, definitely long enough here";
        write(&keep, body);
        write(&dup1, body);
        write(&dup2, body);
        let size = body.len() as u64;
        let remove = [found(&dup1), found(&dup2)];
        let kept = found(&keep);

        // Dry run: nothing deleted, but reported.
        let dry = reclaim(&d, &kept, &remove, size, ReclaimAction::Delete, true);
        assert_eq!(dry.removed, 2);
        assert_eq!(dry.reclaimed, 2 * size);
        assert!(dry.errors.is_empty());
        assert!(dup1.exists() && dup2.exists() && keep.exists());

        // Real delete: dups gone, keep stays.
        let done = reclaim(&d, &kept, &remove, size, ReclaimAction::Delete, false);
        assert_eq!(done.removed, 2);
        assert_eq!(done.reclaimed, 2 * size);
        assert!(done.errors.is_empty());
        assert!(!dup1.exists() && !dup2.exists() && keep.exists());
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn progress_counts_and_cancel_stops() {
        let d = tmpdir("progress");
        write(&d.join("a/1.bin"), &[0u8; 10]);
        write(&d.join("a/2.bin"), &[0u8; 20]);

        let p = Progress::default();
        let r = scan_with_progress(&d, 10, &Options::default(), &p);
        assert_eq!(r.total_files, 2);
        assert_eq!(p.files(), 2);
        // Progress bytes are on-disk (block-rounded on some filesystems).
        assert!(p.bytes() >= 30, "progress bytes {}", p.bytes());

        // Pre-cancelled: the walk stops immediately and sees nothing.
        let c = Progress::default();
        c.cancel();
        let r2 = scan_with_progress(&d, 10, &Options::default(), &c);
        assert_eq!(r2.total_files, 0);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn reclaim_hardlink_dedups_without_loss() {
        let d = tmpdir("reclaimhl");
        let keep = d.join("keep.bin");
        let dup = d.join("dup.bin");
        let body = b"hardlink reclaim content, long enough to be a real file here";
        write(&keep, body);
        write(&dup, body);
        let rep = reclaim(
            &d,
            &found(&keep),
            &[found(&dup)],
            body.len() as u64,
            ReclaimAction::Hardlink,
            false,
        );
        // On filesystems without hard links this errors — but never loses data.
        if rep.errors.is_empty() {
            assert_eq!(rep.removed, 1);
            assert!(keep.exists() && dup.exists());
            assert!(
                find_duplicates(&d, 1).is_empty(),
                "should be hard-linked now"
            );
        } else {
            assert!(dup.exists(), "dup must survive a failed hardlink reclaim");
        }
        std::fs::remove_dir_all(&d).ok();
    }

    const ALL: [ReclaimAction; 3] = [
        ReclaimAction::Delete,
        ReclaimAction::Trash,
        ReclaimAction::Hardlink,
    ];

    /// The kept file and its copy, found, then `change`d: neither may be touched by
    /// any action, dry or not, and the copy is named with this reason.
    fn stays(label: &str, why: Why, change: impl Fn(&Path)) {
        for (n, action) in ALL.into_iter().enumerate() {
            let d = tmpdir(&format!("stays-{label}-{n}"));
            let (keep, dup) = (d.join("k.bin"), d.join("sub/d.bin"));
            write(&keep, &[5u8; 3000]);
            write(&dup, &[5u8; 3000]);
            let (kept, copy) = (found(&keep), found(&dup));
            change(&d);
            let before = (std::fs::read(&keep).ok(), std::fs::read(&dup).ok());
            for dry in [true, false] {
                let r = reclaim(&d, &kept, std::slice::from_ref(&copy), 3000, action, dry);
                assert_eq!((r.removed, r.reclaimed), (0, 0), "{label} {action:?}");
                assert_eq!(r.errors, [format!("{}: {why}", dup.display())]);
            }
            let after = (std::fs::read(&keep).ok(), std::fs::read(&dup).ok());
            assert!(before == after, "{label} {action:?}");
            let names = std::fs::read_dir(d.join("sub")).unwrap().flatten();
            let odd = names.filter(|e| e.path().extension().is_some_and(|x| x == "dghtmp"));
            assert_eq!(odd.count(), 0, "{label} {action:?}");
            std::fs::remove_dir_all(&d).ok();
        }
    }

    fn set_time(path: &Path, secs: u64) {
        let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs);
        let f = std::fs::File::options().write(true).open(path).unwrap();
        f.set_modified(at).unwrap();
    }

    #[test]
    fn a_copy_stays_when_something_changed_since_the_search() {
        stays("keptgone", Why::KeptGone, |d| {
            std::fs::remove_file(d.join("k.bin")).unwrap();
        });
        stays("keptcut", Why::KeptChanged, |d| {
            std::fs::write(d.join("k.bin"), [5u8; 2999]).unwrap();
        });
        stays("keptnew", Why::KeptChanged, |d| {
            std::fs::write(d.join("k.bin"), [6u8; 3000]).unwrap();
            set_time(&d.join("k.bin"), 1_000_000_000);
        });
        stays("copynew", Why::Changed, |d| {
            std::fs::write(d.join("sub/d.bin"), [6u8; 3000]).unwrap();
            set_time(&d.join("sub/d.bin"), 1_000_000_000);
        });
        stays("keptfolder", Why::KeptChanged, |d| {
            std::fs::remove_file(d.join("k.bin")).unwrap();
            std::fs::create_dir(d.join("k.bin")).unwrap();
        });
        // Gone already: nothing to do, and said.
        stays("copygone", Why::Gone, |d| {
            std::fs::remove_file(d.join("sub/d.bin")).unwrap();
        });
        stays("linked", Why::SameFile, |d| {
            std::fs::remove_file(d.join("sub/d.bin")).unwrap();
            std::fs::hard_link(d.join("k.bin"), d.join("sub/d.bin")).unwrap();
        });
    }

    #[cfg(unix)]
    #[test]
    fn a_copy_behind_a_link_stays() {
        stays("behind", Why::BehindALink, |d| {
            std::fs::rename(d.join("sub"), d.join("other")).unwrap();
            std::os::unix::fs::symlink("other", d.join("sub")).unwrap();
        });
        stays("islink", Why::NotAFile, |d| {
            std::fs::remove_file(d.join("sub/d.bin")).unwrap();
            std::os::unix::fs::symlink(d.join("k.bin"), d.join("sub/d.bin")).unwrap();
        });
    }

    /// Same length, same time, another content: only reading both can tell.
    #[test]
    fn what_cannot_be_taken_back_is_compared_whole() {
        for action in [ReclaimAction::Delete, ReclaimAction::Hardlink] {
            let d = tmpdir("wholecompare");
            let (keep, dup) = (d.join("k.bin"), d.join("d.bin"));
            write(&keep, &[5u8; 100_000]);
            let mut other = [5u8; 100_000];
            other[70_000] = 6;
            write(&dup, &other);
            for f in [&keep, &dup] {
                set_time(f, 1_000_000_000);
            }
            let r = reclaim(&d, &found(&keep), &[found(&dup)], 100_000, action, false);
            assert_eq!(r.removed, 0);
            assert!(r.errors[0].ends_with(&Why::Different.to_string()));
            assert!(std::fs::read(&dup).unwrap() == other, "{action:?}");
            std::fs::remove_dir_all(&d).ok();
        }
    }

    #[test]
    fn a_copy_with_more_names_frees_nothing() {
        let d = tmpdir("morenames");
        let (keep, dup) = (d.join("k.bin"), d.join("d.bin"));
        write(&keep, &[5u8; 3000]);
        write(&dup, &[5u8; 3000]);
        std::fs::hard_link(&dup, d.join("other.bin")).unwrap();
        let r = reclaim(
            &d,
            &found(&keep),
            &[found(&dup)],
            3000,
            ReclaimAction::Delete,
            false,
        );
        assert_eq!((r.removed, r.reclaimed, r.errors.len()), (1, 0, 0));
        assert!(!dup.exists() && d.join("other.bin").exists());
        std::fs::remove_dir_all(&d).ok();
    }

    thread_local! {
        /// What this test's thread put into the trash, as the system named it.
        pub(super) static TRASHED: std::cell::RefCell<Vec<trash::TrashItem>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }

    fn thrown_away(path: &Path) -> trash::TrashItem {
        let item = the_trash().delete_with_info(path).unwrap();
        item.expect("the system names it")
    }

    /// Windows keeps a note of what was taken back until the bin is emptied. That of
    /// a test's own file goes with it.
    fn no_note_left(item: &trash::TrashItem) {
        let place = Path::new(&item.id);
        let name = place.file_name().unwrap().to_string_lossy();
        if let Some(name) = name.strip_prefix("$R").filter(|_| cfg!(windows)) {
            assert!(!place.exists(), "{item:?}");
            std::fs::remove_file(place.with_file_name(format!("$I{name}"))).ok();
        }
    }

    /// A second path to all that is in the folder `to`.
    fn lead(link: &Path, to: &Path) {
        #[cfg(unix)]
        std::os::unix::fs::symlink(to, link).unwrap();
        #[cfg(windows)]
        {
            let made = std::process::Command::new("cmd")
                .args(["/d", "/c", "mklink", "/J"])
                .args([link, to])
                .output()
                .unwrap();
            assert!(made.status.success(), "{made:?}");
        }
    }

    #[test]
    fn one_file_at_two_paths_comes_back_from_the_trash() {
        for (n, (keep, copy)) in [("real", "link"), ("link", "real")].iter().enumerate() {
            let d = tmpdir(&format!("twopaths-{n}"));
            let real = d.join("real/f.bin");
            // Another one from the same place just before.
            write(&real, &[1; 2000]);
            let before = thrown_away(&real);
            write(&real, &[2; 3000]);
            set_time(&real, 1_000_000_000);
            lead(&d.join("link"), &d.join("real"));
            let (keep, copy) = (d.join(keep).join("f.bin"), d.join(copy).join("f.bin"));
            let kept = careful::look(&keep).unwrap();

            let said = to_the_trash((&keep, &kept), &copy, careful::Proof::Name);

            assert_eq!(said, Err(Why::OneFileTwoPaths));
            for path in [&keep, &copy] {
                assert!(std::fs::read(path).unwrap() == [2; 3000], "{path:?}");
                assert!(careful::look(path).unwrap().unchanged(&kept), "{path:?}");
            }
            // Finder puts a file of its own into a folder it takes something from.
            let all = std::fs::read_dir(d.join("real")).unwrap();
            let names = all.map(|e| e.unwrap().file_name());
            let names: Vec<_> = names.filter(|n| n != ".DS_Store").collect();
            assert_eq!(names, ["f.bin"]);
            let items = TRASHED.take();
            assert_eq!(items.len(), 1);
            assert_ne!(items[0], before);
            no_note_left(&items[0]);
            // The other one was not touched.
            let size = trash::os_limited::metadata(&before).unwrap().size;
            assert_eq!(size, trash::TrashItemSize::Bytes(2000));
            trash::os_limited::purge_all([&before]).unwrap();
            std::fs::remove_dir_all(&d).ok();
        }
    }

    /// Back from the trash without the item, as a user does it. No other file there has
    /// this `name`.
    fn taken_back_by_hand(name: &str, to: &Path) {
        #[cfg(target_os = "macos")]
        {
            let home = PathBuf::from(std::env::var_os("HOME").unwrap());
            std::fs::rename(home.join(".Trash").join(name), to).unwrap();
        }
        #[cfg(not(target_os = "macos"))]
        {
            let all = trash::os_limited::list().unwrap();
            let mine: Vec<_> = all.into_iter().filter(|i| i.name == name).collect();
            assert_eq!(mine.len(), 1, "{mine:?}");
            trash::os_limited::restore_all(mine.clone()).unwrap();
            no_note_left(&mine[0]);
            assert!(to.exists(), "{mine:?}");
        }
    }

    /// Where the numbers told two files apart, the item is not asked for. Should the
    /// kept file be gone all the same, it is said that it is in the trash.
    #[test]
    fn a_copy_told_by_its_number_goes_the_short_way() {
        let d = tmpdir("shortway");
        let name = format!("diskghost-{}-short.bin", std::process::id());
        let (keep, dup) = (d.join("k.bin"), d.join("real").join(&name));
        write(&keep, &[5; 3000]);
        write(&dup, &[5; 3000]);
        let kept = careful::look(&keep).unwrap();
        let go = |kept, copy| to_the_trash(kept, copy, careful::Proof::Numbers);

        assert_eq!(go((&keep, &kept), &dup), Ok(()));
        assert!(TRASHED.take().is_empty(), "nobody asked for it");
        assert!(keep.exists() && !dup.exists());
        taken_back_by_hand(&name, &dup);
        assert!(std::fs::read(&dup).unwrap() == [5; 3000]);

        lead(&d.join("link"), &d.join("real"));
        let keep = d.join("link").join(&name);
        let kept = careful::look(&keep).unwrap();
        let said = go((&keep, &kept), &dup).unwrap_err().to_string();
        assert!(said.contains("is still in the trash"), "{said}");
        taken_back_by_hand(&name, &dup);
        assert!(careful::look(&keep).unwrap().unchanged(&kept));
        std::fs::remove_dir_all(&d).ok();
    }

    /// Finder would ask for a password in a window for each of these, and wait for two
    /// minutes. Nothing here opens one.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_link_and_what_may_not_be_moved_are_answered_at_once() {
        use std::os::unix::fs::PermissionsExt;
        let d = tmpdir("atonce");
        let name = |what| format!("diskghost-{}-{what}", std::process::id());
        write(&d.join("real/f.bin"), &[1; 3000]);
        let start = std::time::Instant::now();
        let go = |path: &Path| {
            let progress = Progress::default();
            remove_path(path, RemoveMode::Trash, false, &progress).errors
        };

        for (what, to) in [("link", d.join("real")), ("broken", d.join("nowhere"))] {
            let link = d.join(name(what));
            lead(&link, &to);
            assert_eq!(go(&link), Vec::<String>::new(), "{what}");
            assert!(std::fs::symlink_metadata(&link).is_err(), "{what}");
            taken_back_by_hand(&name(what), &link);
            assert_eq!(std::fs::read_link(&link).unwrap(), to);
        }
        assert!(std::fs::read(d.join("real/f.bin")).unwrap() == [1; 3000]);

        let shut = d.join("shut").join(name("shut"));
        write(&shut, &[2; 3000]);
        let rights = |mode| {
            let rights = std::fs::Permissions::from_mode(mode);
            std::fs::set_permissions(d.join("shut"), rights).unwrap();
        };
        rights(0o555);
        let said = go(&shut);
        rights(0o755);
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(said[0].contains("no permission"), "{said:?}");
        assert!(said[0].contains("stays where it is"), "{said:?}");
        assert!(std::fs::read(&shut).unwrap() == [2; 3000]);

        let took = start.elapsed();
        assert!(took.as_secs() < 60, "somebody was asked: {took:?}");
        std::fs::remove_dir_all(&d).ok();
    }

    /// It is named, nothing is replaced, and it can be taken back by hand.
    #[test]
    fn what_cannot_come_back_is_said_to_be_in_the_trash() {
        let d = tmpdir("staysintrash");
        let path = d.join("sub/f.bin");
        write(&path, &[2; 3000]);
        let kept = careful::look(&path).unwrap();
        let said = |item| match out_of_the_trash((&path, &kept), item) {
            Why::System(said) => said,
            other => panic!("{other:?}"),
        };
        let still = "was the kept file itself, at another path, and is still in the trash: ";

        // The system did not say what it is there.
        assert_eq!(said(None), format!("{still}take it back from there"));

        let item = thrown_away(&path);
        write(&path, b"theirs");
        let taken = said(Some(item.clone()));
        assert_eq!(taken, format!("{still}something else is in its place now"));
        assert_eq!(std::fs::read(&path).unwrap(), b"theirs");

        // Its folder is a file by now.
        std::fs::remove_dir_all(d.join("sub")).unwrap();
        write(&d.join("sub"), b"theirs");
        let failed = said(Some(item.clone()));
        let how = failed.strip_prefix(still).unwrap();
        assert!(how.starts_with("it could not be put back ("), "{failed}");
        assert_eq!(std::fs::read(d.join("sub")).unwrap(), b"theirs");

        std::fs::remove_file(d.join("sub")).unwrap();
        trash::os_limited::restore_all([item.clone()]).unwrap();
        assert!(std::fs::read(&path).unwrap() == [2; 3000]);
        no_note_left(&item);
        std::fs::remove_dir_all(&d).ok();
    }

    /// A trash of the test's own, in which the note is gone: the file comes back, and
    /// an error with it.
    #[cfg(target_os = "linux")]
    #[test]
    fn what_is_back_is_not_said_to_be_in_the_trash() {
        let d = tmpdir("backwithanerror");
        let path = d.join("f.bin");
        write(&path, &[2; 3000]);
        let kept = careful::look(&path).unwrap();
        std::fs::create_dir_all(d.join("trash/files")).unwrap();
        std::fs::rename(&path, d.join("trash/files/f.bin")).unwrap();
        let item = trash::TrashItem {
            id: d.join("trash/info/f.bin.trashinfo").into(),
            name: "f.bin".into(),
            original_parent: d.clone(),
            time_deleted: 0,
        };
        assert!(trash::os_limited::metadata(&item).is_ok());
        let said = out_of_the_trash((&path, &kept), Some(item));
        assert_eq!(said, Why::OneFileTwoPaths);
        assert!(std::fs::read(&path).unwrap() == [2; 3000]);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_copy_goes_to_the_trash_and_is_whole_there() {
        let d = tmpdir("totrash");
        let (keep, dup) = (d.join("k.bin"), d.join("sub/d.bin"));
        write(&keep, &[5; 3000]);
        write(&dup, &[5; 3000]);
        let copies = [found(&dup)];
        // As on a server, where the item is kept.
        careful::tests::BY_NAME.set(true);
        let r = reclaim(
            &d,
            &found(&keep),
            &copies,
            3000,
            ReclaimAction::Trash,
            false,
        );
        careful::tests::BY_NAME.set(false);
        assert_eq!((r.removed, r.reclaimed, r.errors), (1, 3000, vec![]));
        assert!(keep.exists() && !dup.exists());
        let items = TRASHED.take();
        assert_eq!(items.len(), 1);
        trash::os_limited::restore_all(items.clone()).unwrap();
        assert!(std::fs::read(&dup).unwrap() == [5; 3000]);
        no_note_left(&items[0]);
        std::fs::remove_dir_all(&d).ok();
    }

    /// The times a search gives are those the files have, also where the hashes
    /// come from a cache.
    #[test]
    fn a_search_tells_the_times_reclaim_asks_for() {
        let d = tmpdir("times");
        write(&d.join("a.bin"), &[1u8; 50_000]);
        write(&d.join("b.bin"), &[1u8; 50_000]);
        let cache = HashCache::new();
        for _ in 0..2 {
            let g =
                &find_duplicates_cached(&d, 1, &Options::default(), &Progress::default(), &cache)
                    [0];
            assert_eq!(
                [g.seen(0), g.seen(1)],
                [found(&g.files[0]), found(&g.files[1])]
            );
            let r = reclaim(
                &d,
                &g.seen(0),
                &[g.seen(1)],
                g.size,
                ReclaimAction::Trash,
                true,
            );
            assert_eq!(r.removed, 1, "{:?}", r.errors);
        }
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn reclaim_skips_keep_listed_in_remove() {
        let d = tmpdir("reclaimkeep");
        let keep = d.join("k.bin");
        let dup = d.join("d.bin");
        write(&keep, b"content long enough to matter for this test case");
        write(&dup, b"content long enough to matter for this test case");
        let rep = reclaim(
            &d,
            &found(&keep),
            &[found(&keep), found(&dup)],
            48,
            ReclaimAction::Delete,
            false,
        );
        assert_eq!(rep.removed, 1);
        assert!(keep.exists());
        assert!(!dup.exists());
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn human_size_formats() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(1023), "1023 B");
        assert_eq!(human_size(1024), "1.0 KB");
        assert_eq!(human_size(1536), "1.5 KB");
    }

    #[test]
    fn human_delta_carries_the_sign() {
        assert_eq!(human_delta(0), "0 B");
        assert_eq!(human_delta(1536), "+1.5 KB");
        assert_eq!(human_delta(-1536), "-1.5 KB");
        assert_eq!(human_delta(-1), "-1 B");
    }

    #[test]
    fn cancelled_scan_is_flagged_in_the_report() {
        let d = tmpdir("scancancel");
        write(&d.join("a/1.bin"), &[0u8; 10]);
        let ok = scan(&d, 10);
        assert!(!ok.cancelled);
        let c = Progress::default();
        c.cancel();
        let r = scan_with_progress(&d, 10, &Options::default(), &c);
        assert!(r.cancelled);
        assert_eq!(r.total_files, 0);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn cancelled_duplicate_search_stops_early() {
        let d = tmpdir("dupecancel");
        let body = b"duplicate content that is long enough to matter here";
        write(&d.join("x/1.bin"), body);
        write(&d.join("y/2.bin"), body);
        assert_eq!(find_duplicates(&d, 1).len(), 1);

        // Pre-cancelled: the walk sees nothing, so no groups can form.
        let c = Progress::default();
        c.cancel();
        let groups = find_duplicates_with_progress(&d, 1, &Options::default(), &c);
        assert!(groups.is_empty());
        assert_eq!(c.files(), 0);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn remove_dry_run_counts_but_keeps_everything() {
        let d = tmpdir("rmdry");
        write(&d.join("a/1.bin"), &[0u8; 1000]);
        write(&d.join("a/b/2.bin"), &[0u8; 500]);
        write(&d.join("3.bin"), &[0u8; 200]);
        let rep = remove_path(&d, RemoveMode::Delete, true, &Progress::default());
        assert!(rep.dry_run);
        assert_eq!(rep.files, 3);
        // Freed bytes are on-disk (block-rounded on some filesystems).
        assert!(rep.bytes >= 1700, "freed bytes {}", rep.bytes);
        assert_eq!(rep.dirs, 3); // root + a + a/b
        assert!(rep.errors.is_empty());
        assert!(d.exists()); // nothing was touched
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn removing_a_name_frees_what_has_no_other() {
        let d = tmpdir("rmnames");
        write(&d.join("a/1.bin"), &[1u8; 300_000]);
        write(&d.join("b/own.bin"), &[1u8; 100_000]);
        std::fs::hard_link(d.join("a/1.bin"), d.join("a/2.bin")).unwrap();
        std::fs::hard_link(d.join("a/1.bin"), d.join("b/3.bin")).unwrap();
        let frees = |p: &str| {
            let p = d.join(p);
            remove_path(&p, RemoveMode::Delete, true, &Progress::default()).bytes
        };
        // Below 100 KB more: on-disk sizes round up to the file system's blocks.
        let about = |bytes: u64, size: u64| (size..size + 20_000).contains(&bytes);
        assert_eq!((frees("a/1.bin"), frees("a")), (0, 0));
        assert!(about(frees("b"), 100_000), "{}", frees("b"));
        assert!(about(frees("b/own.bin"), 100_000));
        assert!(about(frees(""), 400_000), "{}", frees(""));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn remove_delete_wipes_the_whole_tree() {
        let d = tmpdir("rmdel");
        write(&d.join("a/1.bin"), &[0u8; 1000]);
        write(&d.join("a/b/2.bin"), &[0u8; 500]);
        write(&d.join("3.bin"), &[0u8; 200]);
        let rep = remove_path(&d, RemoveMode::Delete, false, &Progress::default());
        assert!(!rep.dry_run);
        assert_eq!(rep.files, 3);
        assert!(rep.errors.is_empty(), "errors: {:?}", rep.errors);
        assert!(!d.exists(), "tree should be gone");
    }

    /// `file` and its folder cannot be removed until this is dropped. None where
    /// nothing is kept from the user, who is root.
    struct Kept {
        #[cfg(windows)]
        _open: std::fs::File,
        #[cfg(unix)]
        folder: PathBuf,
    }

    impl Kept {
        #[cfg(windows)]
        fn new(file: &Path) -> Option<Kept> {
            use std::os::windows::fs::OpenOptionsExt;
            let mut open = std::fs::OpenOptions::new();
            let _open = open.read(true).share_mode(1).open(file).unwrap();
            Some(Kept { _open })
        }
        #[cfg(unix)]
        fn new(file: &Path) -> Option<Kept> {
            use std::os::unix::fs::PermissionsExt;
            let folder = file.parent().unwrap().to_path_buf();
            std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o555)).unwrap();
            let kept = Kept { folder };
            let root = std::fs::write(kept.folder.join("new"), b"").is_ok();
            (!root).then_some(kept)
        }
    }

    #[cfg(unix)]
    impl Drop for Kept {
        fn drop(&mut self) {
            use std::os::unix::fs::PermissionsExt;
            let rights = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(&self.folder, rights).ok();
        }
    }

    fn figures(r: &RemoveReport) -> Figures {
        (r.files, r.dirs, r.bytes)
    }

    #[test]
    fn what_stays_is_not_said_to_be_removed() {
        let d = tmpdir("rmstays");
        write(&d.join("t/a/1.bin"), &[1; 100_000]);
        write(&d.join("t/shut/2.bin"), &[2; 300_000]);
        let go = |dry| remove_path(&d.join("t"), RemoveMode::Delete, dry, &Progress::default());
        let of_1 = on_disk_size(
            &std::fs::metadata(d.join("t/a/1.bin")).unwrap(),
            &d.join("t/a/1.bin"),
        );
        let Some(kept) = Kept::new(&d.join("t/shut/2.bin")) else {
            return;
        };
        let would = go(true);
        assert_eq!((would.files, would.dirs), (2, 3));
        assert!(would.bytes >= 400_000, "{would:?}");

        let r = go(false);
        assert_eq!(figures(&r), (1, 1, of_1), "{r:?}");
        // The file, its folder and the one above.
        assert_eq!(r.errors.len(), 3, "{r:?}");
        assert!(d.join("t/shut/2.bin").exists() && !d.join("t/a").exists());
        // Once more: there is nothing that can go.
        assert_eq!(figures(&go(false)), (0, 0, 0));

        drop(kept);
        let r = go(false);
        assert_eq!((r.files, r.dirs, r.errors.len()), (1, 2, 0), "{r:?}");
        assert!(r.bytes >= 300_000 && !d.join("t").exists());
        // Nothing there, nothing removed.
        let r = go(false);
        assert_eq!((figures(&r), r.errors.len()), ((0, 0, 0), 1), "{r:?}");
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_file_with_two_names_counts_when_its_last_one_went() {
        let d = tmpdir("rmlastname");
        let make = || {
            let link = |from: &str, to: &str| {
                std::fs::create_dir_all(d.join(to).parent().unwrap()).unwrap();
                std::fs::hard_link(d.join(from), d.join(to)).unwrap();
            };
            // Both names go; one stays; one is elsewhere.
            write(&d.join("t/a/both.bin"), &[1; 100_000]);
            link("t/a/both.bin", "t/b/both.bin");
            write(&d.join("t/a/stays.bin"), &[2; 400_000]);
            link("t/a/stays.bin", "t/shut/stays.bin");
            write(&d.join("t/a/else.bin"), &[3; 800_000]);
            link("t/a/else.bin", "else.bin");
        };
        let go = |dry| remove_path(&d.join("t"), RemoveMode::Delete, dry, &Progress::default());
        let about = |bytes: u64, size: u64| (size..size + 20_000).contains(&bytes);
        make();
        let Some(kept) = Kept::new(&d.join("t/shut/stays.bin")) else {
            return;
        };
        let would = go(true);
        assert_eq!((would.files, would.dirs), (5, 4));
        assert!(about(would.bytes, 500_000), "{would:?}");
        let r = go(false);
        assert_eq!((r.files, r.dirs), (4, 2), "{r:?}");
        assert!(about(r.bytes, 100_000), "{r:?}");
        // Its last name by now.
        drop(kept);
        let r = go(false);
        assert_eq!((r.files, r.dirs), (1, 2), "{r:?}");
        assert!(about(r.bytes, 400_000), "{r:?}");

        // All of it: as the dry run said.
        std::fs::remove_file(d.join("else.bin")).unwrap();
        make();
        let would = go(true);
        assert!(about(would.bytes, 500_000), "{would:?}");
        assert_eq!(figures(&go(false)), figures(&would));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn what_the_trash_refused_is_not_said_to_be_removed() {
        let d = tmpdir("rmrefused");
        let file = d.join(format!("shut/diskghost-{}-refused", std::process::id()));
        write(&file, &[1; 3000]);
        let Some(kept) = Kept::new(&file) else { return };
        let progress = Progress::default();
        let would = remove_path(&file, RemoveMode::Trash, true, &progress);
        assert!(would.files == 1 && would.bytes >= 3000, "{would:?}");
        let r = remove_path(&file, RemoveMode::Trash, false, &progress);
        assert_eq!((figures(&r), r.errors.len()), ((0, 0, 0), 1), "{r:?}");
        assert_eq!(progress.files(), 0);
        drop(kept);
        assert!(std::fs::read(&file).unwrap() == [1; 3000]);
        std::fs::remove_dir_all(&d).ok();
    }

    /// Not that of the second try, as a folder: "not a directory".
    #[test]
    fn a_file_that_stays_has_its_own_reason() {
        let d = tmpdir("rmreason");
        let file = d.join("t").join("shut").join("1.bin");
        write(&file, &[1; 1000]);
        let Some(kept) = Kept::new(&file) else { return };
        // ERROR_SHARING_VIOLATION, EACCES
        let reason = format!("(os error {})", if cfg!(windows) { 32 } else { 13 });
        for path in [&file, &d.join("t")] {
            let r = remove_path(path, RemoveMode::Delete, false, &Progress::default());
            let of_file = format!("{}: ", file.display());
            let said = r.errors.iter().find(|e| e.starts_with(&of_file)).unwrap();
            assert!(said.ends_with(&reason), "{said}");
            assert!(file.exists());
        }
        drop(kept);
        std::fs::remove_dir_all(&d).ok();
    }

    /// A junction goes as a folder does, so that way has the reason: as a file it is
    /// refused each time.
    #[cfg(windows)]
    #[test]
    fn a_junction_that_stays_has_the_reason_of_a_folder() {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_FLAG_BACKUP_SEMANTICS and FILE_FLAG_OPEN_REPARSE_POINT: the junction itself.
        const ITSELF: u32 = 0x0200_0000 | 0x0020_0000;
        let d = tmpdir("rmjunction");
        write(&d.join("real/1.bin"), &[1; 1000]);
        std::fs::create_dir(d.join("t")).unwrap();
        let link = d.join("t").join("link");
        lead(&link, &d.join("real"));
        let as_file = std::fs::remove_file(&link).unwrap_err();
        assert_eq!(as_file.raw_os_error(), Some(5));
        let mut open = std::fs::OpenOptions::new();
        let open = open.read(true).share_mode(1).custom_flags(ITSELF);
        let held = open.open(&link).unwrap();
        let go = || {
            remove_path(
                &d.join("t"),
                RemoveMode::Delete,
                false,
                &Progress::default(),
            )
        };
        let r = go();
        let of_link = format!("{}: ", link.display());
        let said = r.errors.iter().find(|e| e.starts_with(&of_link)).unwrap();
        assert!(said.ends_with("(os error 32)"), "{said}");
        assert_eq!(figures(&r), (0, 0, 0));

        drop(held);
        let r = go();
        assert_eq!((figures(&r), r.errors.len()), ((1, 1, 0), 0), "{r:?}");
        assert!(!d.join("t").exists() && d.join("real/1.bin").exists());
        std::fs::remove_dir_all(&d).ok();
    }

    /// An error of the trash can leave a part: what is not there any more went.
    #[test]
    fn after_an_error_of_the_trash_what_is_gone_counts() {
        let d = tmpdir("rmpart");
        let t = d.join("t");
        for f in ["a/1.bin", "a/2.bin", "b/3.bin", "b/4.bin"] {
            write(&t.join(f), &[1; 1000]);
        }
        let listed = || {
            let several = |left| Several {
                size: 500,
                here: 2,
                one: 2,
                left: AtomicU64::new(left),
            };
            Listed {
                files: vec![
                    (t.join("a/1.bin"), Frees::Own(20)),
                    (t.join("a/2.bin"), Frees::WithTheLast(0)),
                    (t.join("b/3.bin"), Frees::WithTheLast(0)),
                    (t.join("b/4.bin"), Frees::WithTheLast(1)),
                ],
                dirs: vec![t.clone(), t.join("a"), t.join("b")],
                several: vec![several(2), several(3)],
            }
        };
        let at = place_of(&t).unwrap();
        let gone = || listed().no_longer_there(&t, &at);
        assert_eq!(listed().all(), (4, 3, 520));
        assert_eq!(gone(), (0, 0, 0));
        std::fs::remove_dir_all(t.join("a")).unwrap();
        assert_eq!(gone(), (2, 1, 20));
        std::fs::remove_file(t.join("b/3.bin")).unwrap();
        assert_eq!(gone(), (3, 1, 520));
        std::fs::remove_dir_all(&t).unwrap();
        assert_eq!(gone(), (4, 3, 520));
        // With the drive it was on nothing went to the trash.
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(gone(), (0, 0, 0));
    }

    #[test]
    fn a_place_is_whole_and_a_link_is_not_followed() {
        let d = tmpdir("rmplace");
        std::fs::create_dir_all(d.join("real/sub")).unwrap();
        let real = d.join("real").canonicalize().unwrap();
        assert_eq!(place_of(&d.join("real")), Some(real.clone()));
        assert_eq!(place_of(&d.join("real/sub/..")), Some(real.clone()));
        let here = Path::new(".").canonicalize().unwrap();
        assert_eq!(place_of(Path::new(".")), Some(here.clone()));
        assert_eq!(place_of(Path::new("name")), Some(here.join("name")));
        lead(&d.join("link"), &d.join("real"));
        let link = real.with_file_name("link");
        assert_eq!(place_of(&d.join("link")), Some(link));
        assert_eq!(place_of(&d.join("nowhere/name")), None);
        std::fs::remove_dir_all(&d).ok();
    }

    /// `real.` and `real ` mean `real`, but a name can end so where it is given as it is.
    #[cfg(windows)]
    #[test]
    fn a_dot_or_a_blank_at_the_end_is_taken_as_windows_does() {
        let d = tmpdir("rmends");
        std::fs::create_dir_all(d.join("real/sub")).unwrap();
        lead(&d.join("link"), &d.join("real"));
        let whole = d.canonicalize().unwrap();
        for (typed, means) in [
            ("real.", "real"),
            ("real ", "real"),
            ("real. .", "real"),
            ("real.\\", "real"),
            ("real\\sub.", "real\\sub"),
            ("real.\\sub ", "real\\sub"),
            ("real\\sub\\..\\.", "real"),
            ("link.", "link"),
        ] {
            assert!(d.join(typed).exists(), "{typed:?}");
            assert_eq!(
                place_of(&d.join(typed)),
                Some(whole.join(means)),
                "{typed:?}"
            );
        }
        let odd = whole.join("odd.");
        std::fs::write(&odd, b"1").unwrap();
        assert_eq!(place_of(&odd), Some(odd.clone()));
        std::fs::remove_file(&odd).unwrap();
        std::fs::remove_dir_all(&d).ok();
    }

    /// What the trash refused is there, however the path was typed.
    #[cfg(windows)]
    #[test]
    fn a_refused_path_with_a_dot_at_its_end_is_still_there() {
        let d = tmpdir("rmenddot");
        let file = d.join(format!("t/diskghost-{}-dot", std::process::id()));
        write(&file, &[1; 3000]);
        let kept = Kept::new(&file).unwrap();
        for end in [".", " "] {
            for path in [&file, &d.join("t")] {
                let mut typed = path.clone().into_os_string();
                typed.push(end);
                let progress = Progress::default();
                let r = remove_path(Path::new(&typed), RemoveMode::Trash, false, &progress);
                assert_eq!((figures(&r), r.errors.len()), ((0, 0, 0), 1), "{r:?}");
                assert!(file.exists());
            }
        }
        drop(kept);
        std::fs::remove_dir_all(&d).ok();
    }

    /// Windows itself makes no such names, but other programs do.
    #[cfg(windows)]
    #[test]
    fn a_name_that_ends_with_a_dot_is_still_there() {
        let d = tmpdir("rmdot");
        std::fs::write(d.canonicalize().unwrap().join("a."), b"1").unwrap();
        assert!(!d.join("a.").exists());
        let listed = Listed {
            files: vec![(d.join("a."), Frees::Own(1))],
            dirs: vec![d.clone()],
            several: Vec::new(),
        };
        let at = place_of(&d).unwrap();
        assert_eq!(listed.no_longer_there(&d, &at), (0, 0, 0));
        std::fs::remove_file(at.join("a.")).unwrap();
        assert_eq!(listed.no_longer_there(&d, &at), (1, 0, 1));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn remove_single_file() {
        let d = tmpdir("rmfile");
        let f = d.join("only.bin");
        write(&f, &[0u8; 321]);
        let rep = remove_path(&f, RemoveMode::Delete, false, &Progress::default());
        assert_eq!(rep.files, 1);
        // Freed bytes are on-disk (block-rounded on some filesystems).
        assert!(rep.bytes >= 321, "freed bytes {}", rep.bytes);
        assert!(!f.exists());
        assert!(d.exists()); // parent left intact
        std::fs::remove_dir_all(&d).ok();
    }
}
