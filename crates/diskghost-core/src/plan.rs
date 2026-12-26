//! The clean-up plan: a file that says which copies of a file go and which stays.
//!
//! Making one changes nothing. It is written as it is found, the largest saving
//! first, one JSON object a line, so it can be read, searched and cut to pieces
//! while the search still runs:
//!
//! ```text
//! {"diskghost_plan":1,"id":"...","made":...,"volumes":[...],"roots":[...],...}
//! {"size":...,"hash":"...","saves":...,"keep":[{...}],"remove":[{...},...]}
//! {"end":true,"groups":...,"remove":...,"saves":...,"skipped":...}
//! ```
//!
//! A file is named by its volume and the path below that volume's root; the path
//! beside it is for people. Without the last line a plan is not whole, and nobody
//! carries it out.
//!
//! How the largest saving can come first although not everything is read yet: a
//! first walk counts lengths, a second one takes the paths of those that came more
//! than once. How much a length can save at most is known then, and lengths are
//! compared in that order. A group is written once no length that is left can save
//! more.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Seek, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::bounds::as_shown;
use crate::careful::{look, Facts, FileId, Seen, Why};
use crate::drives::{learn, remembered_drives, Drive, Unreadable};
use crate::dupes::{compare, thrown_away, without_thrown_away, Cand, Comparing};
use crate::ignore::{IgnoreList, Ignoring, LeftOut};
use crate::memory::{bytes_of, key_of, name_of, path_of, Hash, Past};
use crate::original::named_as_copies;
use crate::volume::{readable, Volume, Volumes};
use crate::walk::walk;
use crate::{format_timestamp, phase, HashCache, NotEntered, Options, Progress};

/// The form this program writes and reads.
const FORM: u32 = 1;

/// What stopped a plan from being made, read or carried out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanError(pub(crate) String);

impl PlanError {
    pub fn new(why: impl Into<String>) -> PlanError {
        PlanError(why.into())
    }
}

impl std::fmt::Display for PlanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for PlanError {}

pub(crate) fn failed(what: impl std::fmt::Display, why: impl std::fmt::Display) -> PlanError {
    PlanError(format!("{what}: {why}"))
}

/// Which of several copies stays.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Keep {
    /// The likely original: not one in the user's Downloads folder, nor one named as
    /// a copy of another; of what is left the one with the shortest path.
    #[default]
    Original,
    /// The one with the shortest path.
    Shortest,
    /// The one changed longest ago.
    Oldest,
    /// The one changed last.
    Newest,
}

/// How [`Keep`] puts the files of a group in order: the first of them stays.
pub(crate) type Rank = (u64, bool, bool, usize, String);

impl Keep {
    pub(crate) fn rank(self, downloaded: bool, copied: bool, time: u64, shown: String) -> Rank {
        let original = self == Keep::Original;
        let first = match self {
            Keep::Original | Keep::Shortest => 0,
            Keep::Oldest => time,
            Keep::Newest => u64::MAX - time,
        };
        let long = shown.chars().count();
        (
            first,
            original && downloaded,
            original && copied,
            long,
            shown,
        )
    }
}

/// What a plan is made of.
#[derive(Debug, Clone, Default)]
pub struct PlanOptions {
    /// Files smaller than this are left out, and empty ones.
    pub min_size: u64,
    pub keep: Keep,
    /// Every copy below the first of these folders that has any stays. Where none
    /// has one, `keep` says it.
    pub keep_in: Vec<PathBuf>,
    /// The user's Downloads folder, for [`Keep::Original`]. Asked of the system where
    /// it is not said.
    pub downloads: Option<PathBuf>,
    /// Copies go also where the file that stays is on another drive. They may be
    /// backups, so that is asked for by itself.
    pub across_drives: bool,
    /// What is searched. Links are never followed, whatever this says.
    pub walk: Options,
}

/// A file or a folder by its volume.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    /// Which of the plan's volumes.
    pub volume: u32,
    /// The path below that volume's root, its names separated by `/`.
    pub path: String,
    /// The same as the system has it, in base64, where that is no valid text:
    /// bytes, or units of 16 bits, the low byte first, on Windows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<String>,
    /// The whole path when the plan was made, for people.
    pub shown: String,
}

impl Place {
    pub(crate) fn new(volume: u32, below: &Path, shown: String) -> Place {
        let names: Vec<&OsStr> = below.components().map(|c| c.as_os_str()).collect();
        let own = names.join(OsStr::new("/"));
        Place {
            volume,
            path: own.to_string_lossy().into_owned(),
            bytes: own.to_str().is_none().then(|| base64(&units(&own))),
            shown,
        }
    }

    /// The path below the volume. Nothing where it is none: a plan is a file that
    /// anybody can have written, and must not lead out of its volume.
    pub(crate) fn below(&self) -> Option<PathBuf> {
        let own = match &self.bytes {
            Some(b) => of_units(unbase64(b)?)?,
            None => self.path.clone().into(),
        };
        let below = Path::new(&own);
        let normal = below.components().all(|c| match c {
            Component::Normal(name) => fits(name),
            _ => false,
        });
        // `a/./b` and `a//b` are read as `a/b`: then it is not what was written.
        let again = Place::new(self.volume, below, String::new());
        (normal && again.path == self.path && again.bytes == self.bytes)
            .then(|| below.components().collect())
    }
}

/// Whether a name can be one of a file: on Windows a `:` begins something else.
fn fits(name: &OsStr) -> bool {
    let bytes = name.as_encoded_bytes();
    !bytes
        .iter()
        .any(|b| *b == 0 || cfg!(windows) && b":\\/".contains(b))
}

#[cfg(unix)]
fn units(own: &OsStr) -> Vec<u8> {
    std::os::unix::ffi::OsStrExt::as_bytes(own).to_vec()
}
#[cfg(unix)]
fn of_units(bytes: Vec<u8>) -> Option<OsString> {
    Some(std::os::unix::ffi::OsStringExt::from_vec(bytes))
}
#[cfg(windows)]
fn units(own: &OsStr) -> Vec<u8> {
    let wide = std::os::windows::ffi::OsStrExt::encode_wide(own);
    wide.flat_map(u16::to_le_bytes).collect()
}
#[cfg(windows)]
fn of_units(bytes: Vec<u8>) -> Option<OsString> {
    let pairs = bytes.chunks_exact(2);
    let whole = pairs.remainder().is_empty();
    let wide: Vec<u16> = pairs.map(|p| u16::from_le_bytes([p[0], p[1]])).collect();
    whole.then(|| std::os::windows::ffi::OsStringExt::from_wide(&wide))
}
#[cfg(not(any(unix, windows)))]
fn units(own: &OsStr) -> Vec<u8> {
    own.to_string_lossy().into_owned().into_bytes()
}
#[cfg(not(any(unix, windows)))]
fn of_units(bytes: Vec<u8>) -> Option<OsString> {
    String::from_utf8(bytes).ok().map(OsString::from)
}

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for part in bytes.chunks(3) {
        let at = |i: usize| u32::from(part.get(i).copied().unwrap_or(0));
        let n = at(0) << 16 | at(1) << 8 | at(2);
        for i in 0..4 {
            let letter = LETTERS[(n >> (18 - 6 * i)) as usize & 63];
            out.push(if i > part.len() { '=' } else { letter.into() });
        }
    }
    out
}

fn unbase64(text: &str) -> Option<Vec<u8>> {
    let text = text.trim_end_matches('=');
    let (mut out, mut n, mut bits) = (Vec::with_capacity(text.len() * 3 / 4), 0u32, 0);
    for b in text.bytes() {
        n = n << 6 | LETTERS.iter().position(|l| *l == b)? as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((n >> bits) as u8);
        }
    }
    Some(out)
}

/// Why a copy stays that is not the one chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stays {
    /// It is another name of a file that stays (a hard link).
    SameFile,
    /// It is in a folder whose copies stay.
    KeepIn,
    /// It is on another drive than the one that stays: it may be a backup.
    OtherDrive,
    /// It was left switched off when the plan was looked at.
    Off,
    /// Its drive is not there: it can neither go nor be what another one goes for.
    Away,
}

/// One of the files of a group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanFile {
    #[serde(flatten)]
    pub place: Place,
    /// Its time when it was compared, in nanoseconds since 1970. Written as text:
    /// JavaScript has no whole numbers that long.
    #[serde(with = "as_text")]
    pub modified: u64,
    /// The space that comes free once it goes with all its names in the group:
    /// nothing where it has one elsewhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frees: Option<u64>,
    /// Files of a group with the same number are names of one file (hard links).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<Stays>,
}

impl PlanFile {
    /// The file as it was found, now that its volume is mounted at `root`.
    /// Nothing where what the plan says is no path of a file.
    pub fn seen(&self, root: &Path) -> Option<Seen> {
        let below = self.place.below()?;
        below.file_name()?;
        Some(Seen {
            path: root.join(below),
            modified: Some(self.modified).filter(|m| *m != 0),
        })
    }
}

pub(crate) mod as_text {
    use serde::{Deserialize, Deserializer, Serializer};

    pub(crate) fn serialize<S: Serializer>(n: &u64, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(n)
    }
    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
        let text = std::borrow::Cow::<str>::deserialize(d)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

/// Files with one content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanGroup {
    /// The length of each.
    pub size: u64,
    /// BLAKE3 of their content.
    pub hash: String,
    /// The space on the disk that comes free, at most: what several files share
    /// where the file system can do that (reflinks) is not seen.
    pub saves: u64,
    /// What stays: the first one was chosen, any further one says why it stays too.
    pub keep: Vec<PlanFile>,
    pub remove: Vec<PlanFile>,
}

/// A plan's first line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanHead {
    /// The form of the file.
    pub diskghost_plan: u32,
    /// Its own name, by which it is found again when it was carried out.
    pub id: String,
    /// When it was made, in seconds since 1970.
    pub made: u64,
    pub volumes: Vec<Volume>,
    /// What was searched.
    pub roots: Vec<Place>,
    pub min_size: u64,
    pub keep: Keep,
    #[serde(default)]
    pub keep_in: Vec<Place>,
    /// The user's Downloads folder, where some of it was searched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub downloads: Option<Place>,
    /// Copies go also where the file that stays is on another drive.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub across_drives: bool,
    #[serde(default)]
    pub exclude: Vec<String>,
}

/// A plan's last line.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanEnd {
    pub end: bool,
    pub groups: u64,
    /// How many files go.
    pub remove: u64,
    pub saves: u64,
    /// Folders and files that could not be read, and are not in it.
    pub skipped: u64,
}

/// What came of [`write_plan`].
#[derive(Debug, Clone, Serialize)]
pub struct PlanSummary {
    #[serde(serialize_with = "crate::shown::path")]
    pub file: PathBuf,
    pub id: String,
    pub groups: u64,
    /// How many files go.
    pub remove: u64,
    pub saves: u64,
    /// How many copies are on another drive than the file that stays: listed, and
    /// never removed.
    pub other_drive: u64,
    pub skipped: u64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub not_entered: Vec<NotEntered>,
    /// What the user's ignore list left out ([`Options::ignore`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ignored: Option<LeftOut>,
    /// It was broken off: the plan has no last line and is not carried out.
    pub cancelled: bool,
}

/// A plan being read.
pub struct Plan {
    pub head: PlanHead,
    lines: BufReader<File>,
    line: String,
    end: Option<PlanEnd>,
}

impl Plan {
    pub fn open(path: &Path) -> Result<Plan, PlanError> {
        let bad = |why: &dyn std::fmt::Display| failed(path.display(), why);
        let mut lines = BufReader::new(File::open(path).map_err(|e| bad(&e))?);
        // Any file can be named: a first line without an end is not read for ever.
        let (mut line, mut first) = (Vec::new(), true);
        while first {
            let part = lines.fill_buf().map_err(|e| bad(&e))?;
            let end = part.iter().position(|b| *b == b'\n');
            let n = end.map_or(part.len(), |i| i + 1);
            line.extend_from_slice(&part[..n]);
            first = end.is_none() && n > 0 && line.len() < 1 << 26;
            lines.consume(n);
        }
        #[derive(Deserialize)]
        struct Form {
            diskghost_plan: u32,
        }
        match serde_json::from_slice(&line) {
            Ok(Form {
                diskghost_plan: FORM,
            }) => {}
            Ok(Form { diskghost_plan: n }) => {
                return Err(bad(&format!("is of form {n}, this program knows {FORM}")))
            }
            Err(_) => return Err(bad(&"is no clean-up plan")),
        }
        let head: PlanHead = serde_json::from_slice(&line).map_err(|e| bad(&e))?;
        // It names a folder later on.
        let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'-';
        if head.id.is_empty() || head.id.len() > 64 || !head.id.bytes().all(plain) {
            return Err(bad(&"has no proper id"));
        }
        Ok(Plan {
            head,
            lines,
            line: String::new(),
            end: None,
        })
    }

    /// Where the next line begins.
    pub(crate) fn at(&mut self) -> Result<u64, PlanError> {
        let at = self.lines.stream_position();
        at.map_err(|e| failed("cannot read the plan", e))
    }

    /// The next group; nothing after the last one.
    pub fn next_group(&mut self) -> Result<Option<PlanGroup>, PlanError> {
        let group = self.next_line()?.map(serde_json::from_str);
        group
            .transpose()
            .map_err(|e| failed("cannot read the plan", e))
    }

    /// The line of the next group; nothing after the last one.
    pub(crate) fn next_line(&mut self) -> Result<Option<&str>, PlanError> {
        if self.end.is_some() {
            return Ok(None);
        }
        self.line.clear();
        let read = self.lines.read_line(&mut self.line);
        let bad = |e: &dyn std::fmt::Display| failed("cannot read the plan", e);
        if read.map_err(|e| bad(&e))? == 0 {
            return Ok(None);
        }
        // What is still being written, or was when the program was stopped.
        let Some(line) = self.line.strip_suffix('\n') else {
            return Ok(None);
        };
        if line.starts_with(r#"{"end""#) {
            self.end = Some(serde_json::from_str(line).map_err(|e| bad(&e))?);
            return Ok(None);
        }
        Ok(Some(line))
    }

    /// Its last line, once that was read: without it the plan is not whole.
    pub fn end(&self) -> Option<PlanEnd> {
        self.end.filter(|e| e.end)
    }
}

/// A folder with candidates in it.
struct Folder {
    path: PathBuf,
    volume: u32,
    below: PathBuf,
}

/// A file whose length came more than once.
struct Found {
    folder: u32,
    name: Box<OsStr>,
    /// Its size on the disk.
    disk: u64,
    /// What is remembered of it, where the search goes by that.
    past: Option<Box<Past>>,
}

/// One name of a file that was looked at.
struct Name {
    folder: u32,
    name: Box<OsStr>,
}

/// One file with all its names that were met.
struct Copy {
    names: Vec<Name>,
    facts: Facts,
    disk: u64,
}

impl Copy {
    /// What comes free with these names; a name elsewhere keeps the file.
    fn frees(&self) -> u64 {
        if self.names.len() as u64 >= self.facts.names {
            self.disk
        } else {
            0
        }
    }
}

struct Group {
    size: u64,
    hash: [u8; 32],
    copies: Vec<Copy>,
}

/// A group that waits for its turn.
struct Waiting {
    saves: u64,
    group: Group,
}
impl PartialEq for Waiting {
    fn eq(&self, other: &Waiting) -> bool {
        self.cmp(other).is_eq()
    }
}
impl Eq for Waiting {}
impl PartialOrd for Waiting {
    fn partial_cmp(&self, other: &Waiting) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Waiting {
    fn cmp(&self, other: &Waiting) -> std::cmp::Ordering {
        // Of equal ones the same first each time.
        (self.saves, &self.group.hash).cmp(&(other.saves, &other.group.hash))
    }
}

/// Search `roots` for files with one content and write to `file` which of them can
/// go. Nothing else is changed. `file` must not be there yet.
///
/// Broken off - by [`Progress::cancel`], or with the program - the file has no last
/// line. `cache` keeps hashes for the next search, as in
/// [`find_duplicates_cached`](crate::find_duplicates_cached).
pub fn write_plan(
    roots: &[PathBuf],
    file: &Path,
    opts: &PlanOptions,
    progress: &Progress,
    cache: Option<&HashCache>,
) -> Result<PlanSummary, PlanError> {
    write_watched(roots, file, opts, progress, cache, AT_ONCE, &|| {})
}

/// [`write_plan`] that compares so many files, and so many bytes, at once, and
/// calls `between` when what came of those is written.
fn write_watched(
    roots: &[PathBuf],
    file: &Path,
    opts: &PlanOptions,
    progress: &Progress,
    cache: Option<&HashCache>,
    at_once: (usize, u64),
    between: &dyn Fn(),
) -> Result<PlanSummary, PlanError> {
    let roots = own_roots(roots)?;
    let mut search = Search::new(&roots, opts)?;
    search.at_once = at_once;
    let mut out = Writer::new(file, 0)?;
    let own = std::fs::canonicalize(file).map_err(|e| failed(file.display(), e))?;
    let classes = search.walk(&roots, &own, progress);
    let threads = roots
        .iter()
        .find_map(|r| crate::disk::readers(search.walk.threads, r));
    search.finish(
        classes, &roots, file, &mut out, threads, progress, cache, between,
    )
}

/// A file that may be a copy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AlikeFile {
    pub path: String,
    /// Which one of the drives it is on, as they are numbered in the result.
    pub drive: u32,
    pub offline: bool,
}

/// Files that may have one content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Alike {
    /// The length of each.
    pub size: u64,
    pub files: Vec<AlikeFile>,
}

/// Groups of files that may have one content, those of the largest files first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Alikes {
    pub groups: u64,
    pub files: u64,
    /// The first of them.
    pub listed: Vec<Alike>,
}

/// So many of each kind are listed at most.
const ALIKE_LISTED: usize = 1000;

impl Alikes {
    fn add(&mut self, files: usize, group: impl FnOnce() -> Alike) {
        self.groups += 1;
        self.files += files as u64;
        self.listed.push(group());
        if self.listed.len() > 4 * ALIKE_LISTED {
            self.cut();
        }
    }

    fn cut(&mut self) {
        let first = |a: &Alike| Reverse(a.size.saturating_mul(a.files.len() as u64));
        self.listed
            .sort_by(|a, b| (first(a), &a.files[0].path).cmp(&(first(b), &b.files[0].path)));
        self.listed.truncate(ALIKE_LISTED);
    }
}

/// What a search for duplicates over all drives that are remembered found.
#[derive(Debug, Clone, Serialize)]
pub struct DuplicatesEverywhere {
    /// The groups whose files are proven to be equal are in this plan.
    #[serde(flatten)]
    pub plan: PlanSummary,
    /// Their lengths and their ends are equal; of one that is not there the rest was
    /// never read.
    pub likely: Alikes,
    /// Their lengths are equal, and nothing more is known of one that is not there.
    pub same_size: Alikes,
    pub drives: Vec<Drive>,
    /// Drives of which what is remembered cannot be read, and why.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unreadable: Vec<String>,
}

/// Search all drives that are remembered in `data` for files with one content, also
/// those that are not there. What is proven to be equal is written to `file` as
/// [`write_plan`] does it.
///
/// Which files there are is known from the last scan of each: a newer one is not
/// seen. Of drives that are there each file is looked at again, and read where another
/// one has its length. Of the others only what was read before is known: with the hash
/// of all of it a copy is proven, with that of its ends likely, and without any only
/// its length is the same.
pub fn find_duplicates_everywhere(
    data: &Path,
    file: &Path,
    opts: &PlanOptions,
    progress: &Progress,
    cache: Option<&HashCache>,
) -> Result<DuplicatesEverywhere, PlanError> {
    let mut drives = remembered_drives(data);
    let mut search = Search::of_drives(&drives, opts)?;
    let mut out = Writer::new(file, 0)?;
    let (classes, bad) = search.recall(&drives, progress);
    let bad = drives.iter_mut().zip(bad);
    let unreadable = bad.filter_map(|(d, bad)| bad.map(|bad| d.cannot_be_read(bad)));
    let unreadable = unreadable.collect();
    let there = drives.iter().filter_map(|d| d.root.as_deref());
    let threads = there
        .into_iter()
        .find_map(|r| crate::disk::readers(opts.walk.threads, r));
    let shown: Vec<PathBuf> = search
        .roots
        .iter()
        .map(|at| search.volumes.all[at.volume as usize].1.join(&at.below))
        .collect();
    let plan = search.finish(
        classes,
        &shown,
        file,
        &mut out,
        threads,
        progress,
        cache,
        &|| {},
    )?;
    let beside = search.beside.take().and_then(|b| b.into_inner().ok());
    let mut beside = beside.unwrap_or_default();
    let mut read: Vec<Vec<_>> = drives.iter().map(|_| Vec::new()).collect();
    for (folder, name, past) in beside.read {
        let folder = &search.folders[folder as usize];
        let (Some(key), mut own) = (key_of(&folder.below), Vec::new()) else {
            continue;
        };
        bytes_of(&name, &mut own);
        read[folder.volume as usize].push((key, own, past));
    }
    for (drive, read) in drives.iter().zip(&mut read) {
        read.sort_unstable_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
        learn(data, drive, read).map_err(|e| failed("cannot remember what was read", e))?;
    }
    beside.likely.cut();
    beside.same_size.cut();
    Ok(DuplicatesEverywhere {
        plan,
        likely: beside.likely,
        same_size: beside.same_size,
        drives,
        unreadable,
    })
}

/// Every file that is remembered of `drive`: its folder, its name, what is known.
fn each_of(
    drive: &Drive,
    progress: &Progress,
    mut f: impl FnMut(&[u8], &[u8], Past),
) -> Result<(), Unreadable> {
    let mut memory = drive.memory()?;
    let bad = |e| Unreadable::of(&e);
    while let Some((folder, name, past)) = memory.next().map_err(bad)? {
        if progress.cancelled() {
            break;
        }
        f(folder, name, past);
    }
    Ok(())
}

/// A name for a plan: when it was made, and something no other has.
pub(crate) fn new_id(secs: u64, nanos: u32) -> String {
    let when = format_timestamp(secs);
    let when: String = when.chars().filter(char::is_ascii_digit).collect();
    format!("{when}-{:07x}", nanos ^ std::process::id().rotate_left(12))
}

/// The folders by their own paths, none of them below another.
fn own_roots(roots: &[PathBuf]) -> Result<Vec<PathBuf>, PlanError> {
    let mut own = Vec::new();
    for r in roots {
        let real = std::fs::canonicalize(r).map_err(|e| failed(r.display(), e))?;
        if !real.is_dir() {
            return Err(failed(r.display(), "is no folder"));
        }
        if thrown_away(&real) {
            return Err(failed(r.display(), Why::ThrownAway));
        }
        own.push(real);
    }
    own.sort();
    own.dedup_by(|r, above| r.starts_with(above));
    Ok(own)
}

/// Where a folder lies.
struct At {
    volume: u32,
    below: PathBuf,
}

impl At {
    fn place(&self, shown: &Path) -> Place {
        Place::new(self.volume, &self.below, readable(shown))
    }
}

pub(crate) struct Writer<'a> {
    out: BufWriter<File>,
    file: &'a Path,
    end: PlanEnd,
    other_drive: u64,
}

impl Writer<'_> {
    /// A new plan; `file` must not be there yet.
    pub(crate) fn new(file: &Path, skipped: u64) -> Result<Writer<'_>, PlanError> {
        let out = File::create_new(file).map_err(|e| failed(file.display(), e))?;
        Ok(Writer {
            out: BufWriter::new(out),
            file,
            end: PlanEnd {
                end: true,
                skipped,
                ..PlanEnd::default()
            },
            other_drive: 0,
        })
    }

    /// Write the last line: the plan is whole.
    pub(crate) fn close(&mut self) -> Result<PlanEnd, PlanError> {
        let end = self.end;
        self.line(&end)?;
        self.sync()?;
        Ok(end)
    }

    fn sync(&mut self) -> Result<(), PlanError> {
        self.flush()?;
        let synced = self.out.get_ref().sync_all();
        synced.map_err(|e| failed(self.file.display(), e))
    }

    pub(crate) fn line(&mut self, what: &impl Serialize) -> Result<(), PlanError> {
        let done = serde_json::to_writer(&mut self.out, what).map_err(std::io::Error::from);
        let done = done.and_then(|()| self.out.write_all(b"\n"));
        done.map_err(|e| failed(self.file.display(), e))
    }

    fn flush(&mut self) -> Result<(), PlanError> {
        let done = self.out.flush();
        done.map_err(|e| failed(self.file.display(), e))
    }

    pub(crate) fn group(&mut self, group: &PlanGroup) -> Result<(), PlanError> {
        self.line(group)?;
        self.end.groups += 1;
        self.end.remove += group.remove.len() as u64;
        self.end.saves = self.end.saves.saturating_add(group.saves);
        let others = group
            .keep
            .iter()
            .filter(|f| f.why == Some(Stays::OtherDrive));
        self.other_drive += others.count() as u64;
        Ok(())
    }
}

/// How many files, and how many bytes, are compared at once.
const AT_ONCE: (usize, u64) = (8192, 4 << 30);

/// Of one length: how much it can save at most, the length, its files.
type Class = (u64, u64, Vec<Found>);

struct Search<'a> {
    opts: &'a PlanOptions,
    walk: Options,
    volumes: Volumes,
    folders: Vec<Folder>,
    roots: Vec<At>,
    keep_in: Vec<At>,
    /// With its own path.
    downloads: Option<(PathBuf, At)>,
    skipped: u64,
    not_entered: Vec<NotEntered>,
    ignored: Option<LeftOut>,
    at_once: (usize, u64),
    /// Of each volume, whether it is remembered and not there.
    away: Vec<bool>,
    /// What a search over all drives finds beside the groups of the plan.
    beside: Option<Mutex<Beside>>,
}

/// See [`Search::beside`].
#[derive(Default)]
struct Beside {
    likely: Alikes,
    same_size: Alikes,
    /// What was read of files that are remembered: the folder, the name.
    read: Vec<(u32, Box<OsStr>, Past)>,
}

impl<'a> Search<'a> {
    fn new(roots: &[PathBuf], opts: &'a PlanOptions) -> Result<Search<'a>, PlanError> {
        let mut volumes = Volumes::default();
        let mut at = |r: &PathBuf| {
            let (volume, below) = volumes.of(r).map_err(|e| failed(r.display(), e))?;
            Ok(At { volume, below })
        };
        let own = roots.iter().map(&mut at).collect::<Result<_, _>>()?;
        Search::with(volumes, roots, own, opts)
    }

    /// Over all that is remembered.
    fn of_drives(drives: &[Drive], opts: &'a PlanOptions) -> Result<Search<'a>, PlanError> {
        let mut volumes = Volumes::default();
        let (mut shown, mut roots) = (Vec::new(), Vec::new());
        for (nth, drive) in drives.iter().enumerate() {
            let root = drive.root.clone();
            let root = root.unwrap_or_else(|| PathBuf::from(&drive.at));
            volumes.all.push((drive.volume.clone(), root.clone()));
            for below in drive.read.iter().filter_map(|f| f.place.below()) {
                shown.push(root.join(&below));
                roots.push(At {
                    volume: nth as u32,
                    below,
                });
            }
        }
        let mut search = Search::with(volumes, &shown, roots, opts)?;
        search.away = drives.iter().map(|d| d.root.is_none()).collect();
        search.beside = Some(Mutex::default());
        Ok(search)
    }

    fn with(
        mut volumes: Volumes,
        own_roots: &[PathBuf],
        roots: Vec<At>,
        opts: &'a PlanOptions,
    ) -> Result<Search<'a>, PlanError> {
        let mut at = |folder: &Path, own: &Path| {
            let (volume, below) = volumes.of(own).map_err(|e| failed(folder.display(), e))?;
            Ok(At { volume, below })
        };
        let mut keep_in = Vec::new();
        for folder in &opts.keep_in {
            let own = std::fs::canonicalize(folder).map_err(|e| failed(folder.display(), e))?;
            if thrown_away(&own) {
                return Err(failed(folder.display(), Why::ThrownAway));
            }
            keep_in.push(at(folder, &own)?);
        }
        let downloads = match &opts.downloads {
            Some(folder) => std::fs::canonicalize(folder).ok(),
            None => crate::original::downloads(),
        };
        let downloads = downloads.and_then(|own| {
            let known = volumes.all.len();
            let (volume, below) = volumes.of(&own).ok()?;
            let near = |r: &PathBuf| r.starts_with(&own) || own.starts_with(r);
            if volume as usize == known && !own_roots.iter().any(near) {
                // Of a drive that is not searched.
                volumes.all.pop();
                return None;
            }
            Some((own, At { volume, below }))
        });
        Ok(Search {
            opts,
            walk: Options {
                follow_symlinks: false,
                ..without_thrown_away(&opts.walk)
            },
            volumes,
            folders: Vec::new(),
            roots,
            keep_in,
            downloads,
            skipped: 0,
            not_entered: Vec::new(),
            ignored: None,
            at_once: AT_ONCE,
            away: Vec::new(),
            beside: None,
        })
    }

    /// The files whose length comes more than once, the largest possible saving
    /// first. `not`: the plan itself.
    fn walk(&mut self, roots: &[PathBuf], not: &Path, progress: &Progress) -> Vec<Class> {
        let least = self.opts.min_size.max(1);
        let mut lengths: HashMap<u64, u32> = HashMap::new();
        for root in roots {
            let _ = walk(root, &self.walk, progress, |b| {
                self.skipped += b.skipped;
                self.not_entered.extend(b.not_entered);
                self.ignored = LeftOut::and(self.ignored.take(), b.ignored);
                for f in b.files.iter().filter(|f| f.logical_size >= least) {
                    *lengths.entry(f.logical_size).or_default() += 1;
                }
            });
        }
        // The second one says nothing new.
        progress.recording.store(false, Ordering::Relaxed);
        lengths.retain(|_, n| *n > 1);
        self.not_entered.sort_by(|a, b| a.path.cmp(&b.path));
        progress.enter(phase::WALK, progress.files(), progress.bytes());

        let mut classes: HashMap<u64, Vec<Found>> = HashMap::with_capacity(lengths.len());
        let opts = self.walk.clone();
        for (nth, root) in roots.iter().enumerate() {
            let _ = walk(root, &opts, progress, |b| {
                let mut folder = None;
                for f in b.files {
                    if !lengths.contains_key(&f.logical_size) || f.path == not {
                        continue;
                    }
                    let (Some(above), Some(name)) = (f.path.parent(), f.path.file_name()) else {
                        continue;
                    };
                    let folder = *folder.get_or_insert_with(|| self.folder(nth, root, above));
                    let Some(folder) = folder else {
                        self.skipped += 1;
                        continue;
                    };
                    let found = Found {
                        folder,
                        name: name.into(),
                        disk: f.size,
                        past: None,
                    };
                    classes.entry(f.logical_size).or_default().push(found);
                }
            });
        }
        Search::largest_first(classes)
    }

    /// The files of `drives` whose length comes more than once, by what is remembered
    /// of them. Those of which that cannot be read are named.
    fn recall(
        &mut self,
        drives: &[Drive],
        progress: &Progress,
    ) -> (Vec<Class>, Vec<Option<Unreadable>>) {
        let least = self.opts.min_size.max(1);
        let mut unreadable: Vec<Option<Unreadable>> = drives.iter().map(|_| None).collect();
        let mut lengths: HashMap<u64, u32> = HashMap::new();
        for (drive, bad) in drives.iter().zip(&mut unreadable) {
            let all = each_of(drive, progress, |_, _, past| {
                progress.files.fetch_add(1, Ordering::Relaxed);
                progress.bytes.fetch_add(past.disk, Ordering::Relaxed);
                if past.length >= least {
                    *lengths.entry(past.length).or_default() += 1;
                }
            });
            *bad = all.err();
        }
        lengths.retain(|_, n| *n > 1);
        progress.enter(phase::WALK, progress.files(), progress.bytes());

        let mut classes: HashMap<u64, Vec<Found>> = HashMap::with_capacity(lengths.len());
        let ignore = Ignoring::new(&self.opts.walk.ignore);
        let exclude = Ignoring::new(&IgnoreList::of_patterns(&self.opts.walk.exclude));
        let shown: Vec<PathBuf> = drives.iter().map(Drive::shown_at).collect();
        for (nth, drive) in drives.iter().enumerate() {
            let root = self.volumes.all[nth].1.clone();
            // The folder that is read: its key, its number once it has a candidate, and
            // whether nothing in it is searched.
            let (mut key, mut number, mut out) = (None::<Vec<u8>>, None, false);
            let all = each_of(drive, progress, |folder, name, past| {
                progress.files.fetch_add(1, Ordering::Relaxed);
                if !lengths.contains_key(&past.length) {
                    return;
                }
                let path = |below: &Path| as_shown(shown[nth].join(below));
                if key.as_deref() != Some(folder) {
                    let below = path_of(folder);
                    let own = path(&below);
                    let listed = ignore.hides(&shown, &own);
                    let above = own.parent().unwrap_or(&own);
                    // A folder in one that is on the list is a part of that.
                    if listed && !ignore.hides(&shown, above) {
                        self.ignored = LeftOut::and(
                            self.ignored.take(),
                            Some(LeftOut::one(own.clone(), true)),
                        );
                    }
                    out = listed || exclude.hides(&shown, &own) || thrown_away(&below);
                    (key, number) = (Some(folder.to_vec()), None);
                }
                if out {
                    return;
                }
                let name = name_of(name);
                let own = path(&path_of(folder).join(&name));
                if ignore.names(&own) {
                    let one = LeftOut::one(own, false);
                    self.ignored = LeftOut::and(self.ignored.take(), Some(one));
                    return;
                }
                if exclude.names(&own) {
                    return;
                }
                let folders = &mut self.folders;
                let folder = *number.get_or_insert_with(|| {
                    let below = path_of(folder);
                    folders.push(Folder {
                        path: root.join(&below),
                        volume: nth as u32,
                        below,
                    });
                    folders.len() as u32 - 1
                });
                classes.entry(past.length).or_default().push(Found {
                    folder,
                    name: name.into(),
                    disk: past.disk,
                    past: Some(Box::new(past)),
                });
            });
            unreadable[nth] = unreadable[nth].take().or(all.err());
        }
        (Search::largest_first(classes), unreadable)
    }

    /// The largest possible saving first.
    fn largest_first(classes: HashMap<u64, Vec<Found>>) -> Vec<Class> {
        let mut classes: Vec<Class> = classes
            .into_iter()
            .filter(|(_, files)| files.len() > 1)
            .map(|(length, files)| {
                let least = files.iter().map(|f| f.disk).min().unwrap_or(0);
                let all = files.iter().fold(0u64, |n, f| n.saturating_add(f.disk));
                (all - least, length, files)
            })
            .collect();
        classes.sort_unstable_by_key(|(most, length, _)| Reverse((*most, *length)));
        classes
    }

    /// Remember a folder with candidates; its number.
    fn folder(&mut self, nth: usize, root: &Path, path: &Path) -> Option<u32> {
        let (volume, below) = if cfg!(windows) {
            // Only a link leads to another volume here.
            let at = &self.roots[nth];
            (at.volume, at.below.join(path.strip_prefix(root).ok()?))
        } else {
            self.volumes.of(path).ok()?
        };
        self.folders.push(Folder {
            path: path.to_path_buf(),
            volume,
            below,
        });
        u32::try_from(self.folders.len() - 1).ok()
    }

    /// Compare the files of `classes` and write the plan. `roots`: what was searched,
    /// by its paths of now.
    #[allow(clippy::too_many_arguments)]
    fn finish(
        &mut self,
        classes: Vec<Class>,
        roots: &[PathBuf],
        file: &Path,
        out: &mut Writer<'_>,
        threads: Option<usize>,
        progress: &Progress,
        cache: Option<&HashCache>,
        between: &dyn Fn(),
    ) -> Result<PlanSummary, PlanError> {
        let made = SystemTime::now().duration_since(UNIX_EPOCH);
        let made = made.unwrap_or_default();
        out.end.skipped = self.skipped;
        let named = |(folder, at): (&PathBuf, &At)| at.place(folder);
        let head = PlanHead {
            diskghost_plan: FORM,
            id: new_id(made.as_secs(), made.subsec_nanos()),
            made: made.as_secs(),
            volumes: self.volumes.all.iter().map(|(v, _)| v.clone()).collect(),
            roots: roots.iter().zip(&self.roots).map(named).collect(),
            min_size: self.opts.min_size,
            keep: self.opts.keep,
            keep_in: self
                .opts
                .keep_in
                .iter()
                .zip(&self.keep_in)
                .map(named)
                .collect(),
            downloads: self.downloads.as_ref().map(|(own, at)| at.place(own)),
            across_drives: self.opts.across_drives,
            exclude: self.opts.walk.exclude.clone(),
        };
        out.line(&head)?;
        out.flush()?;
        if !progress.cancelled() {
            let how = Comparing {
                threads,
                cache,
                progress,
                phases: false,
                read: &|_| {},
            };
            self.compare(classes, &how, out, between)?;
        }
        if progress.cancelled() {
            out.sync()?;
        } else {
            out.close()?;
        }
        Ok(PlanSummary {
            file: file.to_path_buf(),
            id: head.id,
            groups: out.end.groups,
            remove: out.end.remove,
            saves: out.end.saves,
            other_drive: out.other_drive,
            skipped: self.skipped,
            not_entered: std::mem::take(&mut self.not_entered),
            ignored: self.ignored.take(),
            cancelled: progress.cancelled(),
        })
    }

    fn compare(
        &self,
        classes: Vec<Class>,
        how: &Comparing<'_>,
        out: &mut Writer<'_>,
        between: &dyn Fn(),
    ) -> Result<(), PlanError> {
        let progress = how.progress;
        let bytes_of = |c: &Class| c.1.saturating_mul(c.2.len() as u64);
        let files = classes.iter().map(|c| c.2.len() as u64).sum();
        let bytes = classes.iter().map(bytes_of).fold(0, u64::saturating_add);
        progress.enter(phase::PLAN, files, bytes);
        let (mut files, mut bytes) = (0, 0u64);
        let mut waiting = BinaryHeap::new();
        let mut classes = classes.into_iter().peekable();
        while classes.peek().is_some() {
            let (mut part, mut size) = (Vec::new(), 0u64);
            while let Some(c) = classes.next_if(|c| {
                part.is_empty()
                    || part.len() + c.2.len() <= self.at_once.0
                        && size.saturating_add(bytes_of(c)) <= self.at_once.1
            }) {
                size = size.saturating_add(bytes_of(&c));
                part.extend(c.2.into_iter().map(|f| (c.1, f)));
            }
            files += part.len() as u64;
            bytes = bytes.saturating_add(size);
            let Some(groups) = self.alike(part, how) else {
                return Ok(());
            };
            for group in groups {
                if let Some(planned) = self.planned(&group) {
                    waiting.push(Waiting {
                        saves: planned.saves,
                        group,
                    });
                }
            }
            progress.files.store(files, Ordering::Relaxed);
            progress.bytes.store(bytes, Ordering::Relaxed);
            // What no open length can beat.
            let open = classes.peek().map(|c| c.0);
            while let Some(next) = waiting.pop() {
                if open.is_some_and(|most| next.saves < most) {
                    waiting.push(next);
                    break;
                }
                if progress.cancelled() {
                    return Ok(());
                }
                if let Some(planned) = self.planned(&self.as_it_is_now(next.group)) {
                    out.group(&planned)?;
                }
            }
            out.flush()?;
            between();
        }
        Ok(())
    }

    fn is_away(&self, name: &Name) -> bool {
        let volume = self.folders[name.folder as usize].volume;
        self.away.get(volume as usize).copied().unwrap_or(false)
    }

    /// What is remembered of a file on a drive that is not there. `n`: a number no
    /// other one of the files has.
    fn facts_away(&self, name: &Name, past: &Past, n: usize) -> Facts {
        let volume = self.folders[name.folder as usize].volume;
        Facts {
            id: FileId {
                volume: u64::MAX - u64::from(volume),
                number: past.id.map_or((1 << 100) + n as u128, u128::from),
            },
            length: past.length,
            modified: past.modified,
            names: if past.several { u64::MAX } else { 1 },
        }
    }

    /// What was read of the files of one part, and those of them that may be copies
    /// although that is not proven.
    fn look_beside(&self, copies: &[Copy], cands: &[Cand], pasts: &[Option<Past>]) {
        let Some(mut beside) = self.beside.as_ref().and_then(|b| b.lock().ok()) else {
            return;
        };
        let mut lengths: HashMap<u64, Vec<usize>> = HashMap::new();
        for (i, (c, past)) in copies.iter().zip(pasts).enumerate() {
            let Some(past) = past else { continue };
            let known = cands[i].hashes();
            let is_away = self.is_away(&c.names[0]);
            if known.is_none() && !is_away {
                // It cannot be read.
                continue;
            }
            lengths.entry(c.facts.length).or_default().push(i);
            let (ends, whole) = known.map_or((None, None), |k| (Some(k.0), k.1));
            let id = if is_away { None } else { cands[i].read_as() };
            if !is_away && (id, ends, whole) != (past.id, past.ends, past.whole) {
                let now = Past {
                    id,
                    length: c.facts.length,
                    modified: c.facts.modified,
                    ends,
                    whole,
                    ..*past
                };
                let all = c.names.iter().map(|n| (n.folder, n.name.clone(), now));
                beside.read.extend(all);
            }
        }
        for (length, files) in lengths {
            let mut by_ends: HashMap<Hash, Vec<usize>> = HashMap::new();
            let mut open = false;
            for &i in &files {
                match cands[i].hashes() {
                    Some((ends, _)) => by_ends.entry(ends).or_default().push(i),
                    None => open = true,
                }
            }
            let group = |all: &[usize]| {
                let file = |i: &usize| {
                    let name = &copies[*i].names[0];
                    AlikeFile {
                        path: readable(&as_shown(self.path(name))),
                        drive: self.folders[name.folder as usize].volume,
                        offline: self.is_away(name),
                    }
                };
                let mut files: Vec<AlikeFile> = all.iter().map(file).collect();
                files.sort_by(|a, b| a.path.cmp(&b.path));
                Alike {
                    size: length,
                    files,
                }
            };
            for alike in by_ends.values().filter(|a| a.len() > 1) {
                let is_open = |i: &usize| cands[*i].hashes().is_some_and(|k| k.1.is_none());
                if alike.iter().any(is_open) {
                    beside.likely.add(alike.len(), || group(alike));
                }
            }
            if open && files.len() > 1 {
                beside.same_size.add(files.len(), || group(&files));
            }
        }
    }

    fn path(&self, name: &Name) -> PathBuf {
        self.folders[name.folder as usize].path.join(&*name.name)
    }

    /// The groups of one content among `files`, each with its length; nothing
    /// where that was cancelled.
    fn alike(&self, files: Vec<(u64, Found)>, how: &Comparing<'_>) -> Option<Vec<Group>> {
        // Which file each is. What only the cloud has is not read.
        let files = files.into_par_iter().enumerate();
        let looked = files.filter_map(|(n, (length, f))| {
            let name = Name {
                folder: f.folder,
                name: f.name,
            };
            let path = self.path(&name);
            let facts = match &f.past {
                Some(past) if self.is_away(&name) => self.facts_away(&name, past, n),
                _ => look(&path).ok().filter(|now| now.length == length)?,
            };
            Some((path, name, facts, f.disk, f.past.map(|p| *p)))
        });
        let mut looked: Vec<_> = looked.collect();
        looked.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        let mut by_id: HashMap<FileId, usize> = HashMap::new();
        let mut copies: Vec<(PathBuf, Copy, Option<Past>)> = Vec::new();
        for (path, name, facts, disk, past) in looked {
            let nth = *by_id.entry(facts.id).or_insert(copies.len());
            match copies.get_mut(nth) {
                None => {
                    let names = vec![name];
                    copies.push((path, Copy { names, facts, disk }, past));
                }
                // Met more often than it has names, it is one name seen at several
                // places (a bind mount): the first of them stands for all.
                Some((_, copy, _)) if (copy.names.len() as u64) < facts.names => {
                    copy.names.push(name);
                }
                Some(_) => {}
            }
        }
        let mut lengths: HashMap<u64, u32> = HashMap::new();
        for (_, c, _) in &copies {
            *lengths.entry(c.facts.length).or_default() += 1;
        }
        copies.retain(|(_, c, _)| lengths[&c.facts.length] > 1);
        let (mut paths, mut all, mut pasts) = (Vec::new(), Vec::new(), Vec::new());
        for (path, copy, past) in copies {
            paths.push(path);
            all.push(copy);
            pasts.push(past);
        }
        let copies = all;
        let mut cands: Vec<Cand> = paths
            .into_par_iter()
            .zip(&copies)
            .enumerate()
            // They are told apart already.
            .map(|(i, (path, c))| {
                let id = Some((0, i as u64 + 1));
                let now = Past {
                    length: c.facts.length,
                    modified: c.facts.modified,
                    ..Past::default()
                };
                let known = pasts[i].as_ref();
                if let Some(past) = known.filter(|_| self.is_away(&c.names[0])) {
                    let cand = Cand::new(path, c.facts.length, c.facts.modified, false, id);
                    return cand.remembered(past, None);
                }
                // The drive is the one that is remembered. The file is only where it
                // has the same number too: another one can have its length and time.
                let known = known.filter(|past| past.ends.is_some() && now.looks_like(past));
                let own = known.and_then(|past| {
                    let own = crate::dupes::Now::at(&path)?;
                    let same = own.is_as(now.length, now.modified) && !own.in_cloud;
                    let own = own.numbered()?;
                    (same && past.id == Some(own.1)).then_some((past, own))
                });
                let cand = Cand::new(path, c.facts.length, c.facts.modified, false, id);
                match own {
                    Some((past, own)) => cand.remembered(past, Some(own)),
                    None => cand,
                }
            })
            .collect();
        let same = compare(&mut cands, how);
        // Also of a search that was broken off: what it has read it has read.
        self.look_beside(&copies, &cands, &pasts);
        let same = same?;
        let mut copies: Vec<Option<Copy>> = copies.into_iter().map(Some).collect();
        let groups = same.into_iter().map(|same| {
            let mut take = |(i, time): (usize, u64)| {
                let mut copy = copies[i].take()?;
                copy.facts.modified = time;
                (time != 0 || self.is_away(&copy.names[0])).then_some(copy)
            };
            Group {
                size: same.size,
                hash: same.hash,
                copies: same.files.into_iter().filter_map(&mut take).collect(),
            }
        });
        Some(groups.collect())
    }

    /// The group without what changed since it was compared.
    fn as_it_is_now(&self, mut group: Group) -> Group {
        for c in &mut group.copies {
            let facts = c.facts;
            c.names.retain(|n| {
                self.is_away(n)
                    || look(&self.path(n)).is_ok_and(|now| {
                        now.id == facts.id && now.as_found(facts.length, Some(facts.modified))
                    })
            });
        }
        group.copies.retain(|c| !c.names.is_empty());
        group
    }

    /// What of a group stays and what goes; nothing where there is nothing to say.
    fn planned(&self, group: &Group) -> Option<PlanGroup> {
        if group.copies.len() < 2 {
            return None;
        }
        let folder = |n: &Name| &self.folders[n.folder as usize];
        let below = |at: &At, n: &Name| {
            let f = folder(n);
            f.volume == at.volume && f.below.starts_with(&at.below)
        };
        let every = || {
            let copies = group.copies.iter().enumerate();
            copies.flat_map(|(i, c)| c.names.iter().map(move |n| (i, n)))
        };
        let kept_in = self
            .keep_in
            .iter()
            .find(|at| every().any(|(_, n)| below(at, n) && !self.is_away(n)));
        // Only a file that is there is one another can go for.
        let some = every().any(|(_, n)| !self.is_away(n));
        let shown = |n: &Name| readable(&self.path(n));
        let name = |(_, n): (usize, &Name)| n.name.to_string_lossy().into_owned();
        let mut copied = match self.opts.keep {
            Keep::Original => named_as_copies(&every().map(name).collect::<Vec<_>>()),
            _ => Vec::new(),
        };
        copied.resize(every().count(), false);
        let rank = |&((i, n), copied): &((usize, &Name), bool)| {
            let downloaded = self.downloads.as_ref().is_some_and(|(_, at)| below(at, n));
            let time = group.copies[i].facts.modified;
            self.opts.keep.rank(downloaded, copied, time, shown(n))
        };
        let ((chosen, best), _) = every()
            .zip(copied)
            .filter(|((_, n), _)| !(some && self.is_away(n)))
            .filter(|((_, n), _)| kept_in.is_none_or(|at| below(at, n)))
            .min_by_key(rank)?;
        let in_there = |c: &Copy| kept_in.is_some_and(|at| c.names.iter().any(|n| below(at, n)));
        let file = |i: usize, n: &Name, why| {
            let (f, c) = (folder(n), &group.copies[i]);
            PlanFile {
                place: Place::new(f.volume, &f.below.join(&*n.name), shown(n)),
                modified: c.facts.modified,
                frees: (!self.is_away(n)).then(|| c.frees()),
                copy: (c.names.len() > 1).then_some(i as u32),
                why,
            }
        };
        let own = &group.copies[chosen];
        let mut keep = vec![file(chosen, best, (!some).then_some(Stays::Away))];
        let others = own.names.iter().filter(|n| !std::ptr::eq(*n, best));
        keep.extend(others.map(|n| file(chosen, n, Some(Stays::SameFile))));
        let (mut remove, mut saves) = (Vec::new(), 0u64);
        for (i, c) in group.copies.iter().enumerate() {
            if i == chosen {
                continue;
            }
            let why = if self.is_away(&c.names[0]) {
                Stays::Away
            } else if in_there(c) {
                Stays::KeepIn
            } else if !self.opts.across_drives
                && c.names
                    .iter()
                    .any(|n| folder(n).volume != folder(best).volume)
            {
                Stays::OtherDrive
            } else {
                saves = saves.saturating_add(c.frees());
                remove.extend(c.names.iter().map(|n| file(i, n, None)));
                continue;
            };
            keep.extend(c.names.iter().map(|n| file(i, n, Some(why))));
        }
        let elsewhere = |f: &PlanFile| matches!(f.why, Some(Stays::OtherDrive | Stays::Away));
        let elsewhere = keep.iter().any(elsewhere);
        (!remove.is_empty() || elsewhere).then(|| PlanGroup {
            size: group.size,
            hash: blake3::Hash::from(group.hash).to_hex().to_string(),
            saves,
            keep,
            remove,
        })
    }
}

#[cfg(test)]
#[path = "plan_tests.rs"]
mod tests;
