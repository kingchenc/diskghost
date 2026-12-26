//! Search by name: files and folders of a scan, or of a saved snapshot, whose
//! name holds a word, matches a glob or ends in something.
//!
//! A scan reads every name anyway, and a snapshot keeps every one of them — so
//! a search over a whole drive costs a scan, and a search over a snapshot
//! touches the disk only to read that one file. Names compare without regard
//! to upper and lower case, in every alphabet, on every system: a search is
//! for finding, not for telling two files apart.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use serde::{Deserialize, Serialize};

use crate::bounds::{as_shown, NotEntered};
use crate::drives::{remembered_drives, Drive, DriveState, Unreadable};
use crate::names::Shared;
use crate::snapshot::{key_of, path_of_key, Cursor};
use crate::{build_globset, is_excluded, Progress, ScanTree, Snapshot, SnapshotError};

/// What a search looks for.
#[derive(Debug, Clone, Default)]
pub struct Query {
    /// The name: a part of it, or — with `*`, `?`, `[…]` or `{…}` — a glob the
    /// whole name has to match. One with a separator in it is held against
    /// the path below the searched folder instead of the name alone.
    pub pattern: String,
    /// The name has to end in `pattern`, taken as it is written (`.log`).
    pub ending: bool,
    /// Only files, or only folders; both by default.
    pub only: Option<Kind>,
    /// Leave out what is smaller than this, in bytes.
    pub min_size: u64,
    /// Exclude globs, as for a scan ([`crate::Options::exclude`]).
    pub exclude: Vec<String>,
    /// How many hits to list, the largest first; the rest is only counted.
    pub top: usize,
}

impl Query {
    /// Whether the pattern can be searched for at all.
    pub fn check(&self) -> Result<(), FindError> {
        Matcher::new(self).map(|_| ())
    }
}

/// Whether a hit is a file or a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    File,
    Dir,
}

/// One file or folder that was found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hit {
    #[serde(serialize_with = "crate::shown::path")]
    pub path: PathBuf,
    pub kind: Kind,
    /// A file's size, or everything below a folder as the scan counts it: a file
    /// with several names once, where its first one is.
    pub size: u64,
    /// Files below a folder, counted the same way; not set for a file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_count: Option<u64>,
}

/// What a search found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindReport {
    /// The folder searched.
    #[serde(serialize_with = "crate::shown::path")]
    pub root: PathBuf,
    /// When the searched snapshot was taken (Unix seconds); not set where the
    /// disk itself was read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taken_at: Option<u64>,
    /// How many files and folders match — all of them, however many are listed.
    pub files: u64,
    pub dirs: u64,
    /// Size of all matching files together, one with several matching names once
    /// for each of them.
    pub file_bytes: u64,
    /// How much of `file_bytes` is there again: further names of files counted
    /// already. Written only where there are some.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub file_bytes_again: u64,
    /// The largest hits first.
    pub hits: Vec<Hit>,
    /// Hits that are counted above but not listed.
    pub not_listed: u64,
    /// Links, junctions, sockets and devices whose name matches, by path: they
    /// are no files or folders of the tree, so they are no hits. A snapshot does
    /// not know them; a search for files or folders alone, or for a size, leaves
    /// them out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[serde(serialize_with = "crate::shown::paths")]
    pub links: Vec<PathBuf>,
    /// `false` where only folders are known (a snapshot of format 1): files
    /// were not searched.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub files_searched: bool,
    /// `false` where some folder was never read, so more may match.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub complete: bool,
    /// Folders left out by intent, by path: network drives below the searched one
    /// ([`crate::Options::network`]). Nothing in them was searched. Written only
    /// where some are.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_entered: Vec<NotEntered>,
}

fn yes() -> bool {
    true
}

#[allow(clippy::trivially_copy_pass_by_ref)] // the signature serde asks for
fn is_true(b: &bool) -> bool {
    *b
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// Why a search cannot run.
#[derive(Debug)]
pub enum FindError {
    /// The pattern is empty, or not a valid glob.
    Pattern(String),
    Snapshot(SnapshotError),
}

impl std::fmt::Display for FindError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FindError::Pattern(why) => write!(f, "{why}"),
            FindError::Snapshot(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for FindError {}

impl From<SnapshotError> for FindError {
    fn from(e: SnapshotError) -> Self {
        FindError::Snapshot(e)
    }
}

/// How one name (or path) is compared. Everything is held in lower case.
enum Test {
    Part(String),
    Ending(String),
    Glob(Vec<Glob>),
}

/// One step of a glob.
#[derive(Debug, Clone, PartialEq)]
enum Step {
    Is(char),
    /// `?`: any one letter of a name.
    Any,
    /// `[a-c]`, `[!x]`
    Of(bool, Vec<(char, char)>),
    /// `*`: anything within one name.
    Star,
    /// `**/`: any folders, or none.
    Folders,
    /// `**` at the end: anything below.
    Below,
}

/// A glob over letters. The one the excludes use counts bytes: its `?` is
/// half an `ä` and a quarter of an emoji.
#[derive(Debug, Clone, PartialEq)]
struct Glob(Vec<Step>);

/// Steps a glob may have (one bit each while matching), and how many globs
/// its braces may stand for.
const STEPS_MOST: usize = 127;
const GLOBS_MOST: usize = 256;

/// `a.{b,c{d,e}}` as the globs it stands for.
fn unbraced(text: &[char]) -> Result<Vec<Vec<char>>, String> {
    let Some(open) = text.iter().position(|&c| c == '{') else {
        if text.contains(&'}') {
            return Err("} without {".into());
        }
        return Ok(vec![text.to_vec()]);
    };
    let (mut depth, mut from, mut parts, mut close) = (0, open + 1, Vec::new(), None);
    for (i, &c) in text.iter().enumerate().skip(open) {
        match c {
            '{' => depth += 1,
            ',' if depth == 1 => {
                parts.push(&text[from..i]);
                from = i + 1;
            }
            '}' => {
                depth -= 1;
                if depth == 0 {
                    parts.push(&text[from..i]);
                    close = Some(i);
                    break;
                }
            }
            _ => {}
        }
    }
    let close = close.ok_or("{ without }")?;
    let mut out = Vec::new();
    for part in parts {
        let whole = [&text[..open], part, &text[close + 1..]].concat();
        out.extend(unbraced(&whole)?);
        if out.len() > GLOBS_MOST {
            return Err(format!("more than {GLOBS_MOST} names in its braces"));
        }
    }
    Ok(out)
}

impl Glob {
    fn new(text: &[char]) -> Result<Glob, String> {
        let mut steps = Vec::new();
        let mut i = 0;
        while i < text.len() {
            let step = match text[i] {
                '?' => Step::Any,
                '*' if text.get(i + 1) == Some(&'*') => {
                    while text.get(i + 1) == Some(&'*') {
                        i += 1;
                    }
                    match text.get(i + 1) {
                        Some('/') => {
                            i += 1;
                            Step::Folders
                        }
                        None => Step::Below,
                        // Between letters it is one star.
                        Some(_) => Step::Star,
                    }
                }
                '*' => Step::Star,
                '[' => {
                    let not = matches!(text.get(i + 1), Some('!' | '^'));
                    let from = i + 1 + usize::from(not);
                    // A bracket right after the opening one is a letter.
                    let len = text
                        .iter()
                        .skip(from + 1)
                        .position(|&c| c == ']')
                        .ok_or("[ without ]")?;
                    let set = &text[from..=from + len];
                    let mut ranges = Vec::new();
                    let mut j = 0;
                    while j < set.len() {
                        let to = if set.get(j + 1) == Some(&'-') && j + 2 < set.len() {
                            j += 2;
                            (set[j - 2], set[j])
                        } else {
                            (set[j], set[j])
                        };
                        if to.0 > to.1 {
                            return Err(format!("{}-{} is no range", to.0, to.1));
                        }
                        ranges.push(to);
                        j += 1;
                    }
                    i = from + len + 1;
                    Step::Of(!not, ranges)
                }
                c => Step::Is(c),
            };
            steps.push(step);
            i += 1;
        }
        if steps.len() > STEPS_MOST {
            return Err(format!("longer than {STEPS_MOST} letters"));
        }
        Ok(Glob(steps))
    }

    /// Follows every way through at once — bit `i`: the first `i` steps are
    /// done — so no pattern can take longer than letters times steps.
    fn matches(&self, text: &str) -> bool {
        let steps = &self.0;
        // What a step that may stand for nothing leads on to. `start`: at the
        // beginning of a name, where folders may end.
        let on = |mut at: u128, start: bool| {
            for (i, s) in steps.iter().enumerate() {
                let empty = match s {
                    Step::Star | Step::Below => true,
                    Step::Folders => start,
                    _ => false,
                };
                if empty && at >> i & 1 == 1 {
                    at |= 1 << (i + 1);
                }
            }
            at
        };
        let mut at = on(1, true);
        for c in text.chars() {
            let mut next = 0u128;
            for (i, s) in steps.iter().enumerate() {
                if at >> i & 1 == 0 {
                    continue;
                }
                match s {
                    Step::Is(l) if *l == c => next |= 1 << (i + 1),
                    Step::Any if c != '/' => next |= 1 << (i + 1),
                    Step::Of(wanted, ranges) if c != '/' => {
                        if ranges.iter().any(|(a, b)| (*a..=*b).contains(&c)) == *wanted {
                            next |= 1 << (i + 1);
                        }
                    }
                    Step::Star if c != '/' => next |= 1 << i,
                    Step::Folders | Step::Below => next |= 1 << i,
                    _ => {}
                }
            }
            if next == 0 {
                return false;
            }
            at = on(next, c == '/');
        }
        at >> steps.len() & 1 == 1
    }
}

/// In lower case, and Greek's two small sigmas as one: which of them a capital
/// becomes hangs on the letters after it, so a name would not match itself.
fn folded(text: &str) -> String {
    text.to_lowercase().replace('ς', "σ")
}

struct Matcher {
    test: Test,
    /// Compare the path below the searched folder, not the name alone.
    whole_path: bool,
}

impl Matcher {
    fn new(q: &Query) -> Result<Matcher, FindError> {
        let pattern = folded(&q.pattern.replace('\\', "/"));
        let pattern = pattern.trim_start_matches('/');
        if pattern.trim().is_empty() {
            return Err(FindError::Pattern("the name to find is empty".into()));
        }
        let whole_path = pattern.trim_end_matches('/').contains('/');
        // A separator at the end asks for nothing a name could hold.
        let pattern = pattern.trim_end_matches('/');
        let test = if q.ending {
            Test::Ending(pattern.to_string())
        } else if pattern.contains(['*', '?', '[', '{']) {
            // A path glob may begin at any folder, as `src/*.rs` is meant.
            let text = if whole_path && !pattern.starts_with("**/") {
                format!("**/{pattern}")
            } else {
                pattern.to_string()
            };
            let letters: Vec<char> = text.chars().collect();
            let globs = unbraced(&letters)
                .and_then(|all| all.iter().map(|one| Glob::new(one)).collect())
                .map_err(|e| FindError::Pattern(format!("invalid glob: {e}")))?;
            Test::Glob(globs)
        } else {
            Test::Part(pattern.to_string())
        };
        Ok(Matcher { test, whole_path })
    }

    /// `key`: the path below the searched folder, components joined by `/`.
    /// `lower` is scratch space, kept between calls.
    fn matches(&self, key: &[u8], lower: &mut String) -> bool {
        let text = if self.whole_path {
            key
        } else {
            &key[key.iter().rposition(|&b| b == b'/').map_or(0, |p| p + 1)..]
        };
        lower.clear();
        if text.is_ascii() {
            // Nearly every name: no decoding, no allocation.
            lower.extend(text.iter().map(|b| b.to_ascii_lowercase() as char));
        } else {
            lower.push_str(&folded(&String::from_utf8_lossy(text)));
        }
        match &self.test {
            Test::Part(p) => lower.contains(p.as_str()),
            Test::Ending(p) => lower.ends_with(p.as_str()),
            Test::Glob(all) => all.iter().any(|g| g.matches(lower)),
        }
    }
}

/// A listed hit while searching: the smallest one, and of those the last by
/// path, is let go of first.
type Listed = Reverse<(u64, Reverse<Vec<u8>>, bool, u64)>;

/// Running state of a search.
struct Search<'a> {
    q: &'a Query,
    /// The folder searched; the keys given are below it.
    root: &'a Path,
    /// What exclude globs are held against (the scanned root).
    scan_root: &'a Path,
    matcher: Matcher,
    exclude: globset::GlobSet,
    lower: String,
    files: u64,
    dirs: u64,
    bytes: u64,
    /// The files with several names that matched, and what the further ones add.
    shared: HashSet<u32>,
    bytes_again: u64,
    listed: BinaryHeap<Listed>,
}

impl<'a> Search<'a> {
    fn new(q: &'a Query, root: &'a Path, scan_root: &'a Path) -> Result<Search<'a>, FindError> {
        Ok(Search {
            q,
            root,
            scan_root,
            matcher: Matcher::new(q)?,
            exclude: build_globset(&q.exclude),
            lower: String::new(),
            files: 0,
            dirs: 0,
            bytes: 0,
            shared: HashSet::new(),
            bytes_again: 0,
            listed: BinaryHeap::new(),
        })
    }

    /// Whether the name is one searched for, and not excluded.
    fn wants(&mut self, key: &[u8]) -> bool {
        // Only a hit's path is put together: excludes are rare, names are not.
        self.matcher.matches(key, &mut self.lower)
            && (self.exclude.is_empty()
                || !is_excluded(&self.exclude, self.scan_root, &path_of_key(self.root, key)))
    }

    fn see(&mut self, key: &[u8], dir: bool, size: u64, files: u64, shared: Shared) {
        let wanted = match self.q.only {
            Some(Kind::File) => !dir,
            Some(Kind::Dir) => dir,
            None => true,
        };
        if !wanted || size < self.q.min_size || !self.wants(key) {
            return;
        }
        if dir {
            self.dirs += 1;
        } else {
            self.files += 1;
            self.bytes += size;
            if shared.file().is_some_and(|f| !self.shared.insert(f)) {
                self.bytes_again += size;
            }
        }
        if self.listed.len() >= self.q.top {
            match self.listed.peek() {
                Some(Reverse((least, last, ..)))
                    if (size, Reverse(key)) > (*least, Reverse(last.0.as_slice())) =>
                {
                    self.listed.pop();
                }
                _ => return,
            }
        }
        self.listed
            .push(Reverse((size, Reverse(key.to_vec()), dir, files)));
    }

    fn finish(self, taken_at: Option<u64>, files_searched: bool, complete: bool) -> FindReport {
        let not_listed = self.files + self.dirs - self.listed.len() as u64;
        // Largest first: the ascending order of the reversed entries.
        let hits = self
            .listed
            .into_sorted_vec()
            .into_iter()
            .map(|Reverse((size, Reverse(key), dir, files))| Hit {
                path: path_of_key(self.root, &key),
                kind: if dir { Kind::Dir } else { Kind::File },
                size,
                file_count: dir.then_some(files),
            })
            .collect();
        FindReport {
            root: self.root.to_path_buf(),
            taken_at,
            files: self.files,
            dirs: self.dirs,
            file_bytes: self.bytes,
            file_bytes_again: self.bytes_again,
            hits,
            not_listed,
            links: Vec::new(),
            files_searched,
            complete,
            not_entered: Vec::new(),
        }
    }
}

/// A file or folder of a drive that is remembered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HitOn {
    #[serde(flatten)]
    pub hit: Hit,
    /// The drive's [`Drive::id`].
    pub drive: String,
    /// The drive is not there: the path is the one it had when that was seen last.
    pub offline: bool,
}

/// What a search over all drives that are remembered found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FoundEverywhere {
    /// How many files and folders match, however many are listed.
    pub files: u64,
    pub dirs: u64,
    pub file_bytes: u64,
    #[serde(skip_serializing_if = "is_zero")]
    pub file_bytes_again: u64,
    /// The largest first.
    pub hits: Vec<HitOn>,
    pub not_listed: u64,
    /// The drives that were searched, with when each was seen last.
    pub drives: Vec<Drive>,
    /// Drives of which what is remembered cannot be read, and why.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unreadable: Vec<String>,
}

/// Search by name in all that is remembered of every drive, also of those that are
/// not there. No drive is read: a file that came since its last scan is not known.
pub fn find_everywhere(
    data: &Path,
    query: &Query,
    progress: &Progress,
) -> Result<FoundEverywhere, FindError> {
    query.check()?;
    let mut all = FoundEverywhere {
        files: 0,
        dirs: 0,
        file_bytes: 0,
        file_bytes_again: 0,
        hits: Vec::new(),
        not_listed: 0,
        drives: remembered_drives(data),
        unreadable: Vec::new(),
    };
    for drive in &mut all.drives {
        let found = match search_drive(drive, query, progress)? {
            Ok(found) => found,
            Err(why) => {
                all.unreadable.push(drive.cannot_be_read(why));
                continue;
            }
        };
        all.files += found.files;
        all.dirs += found.dirs;
        all.file_bytes += found.file_bytes;
        all.file_bytes_again += found.file_bytes_again;
        all.hits.extend(found.hits.into_iter().map(|hit| HitOn {
            hit: Hit {
                path: as_shown(hit.path),
                ..hit
            },
            drive: drive.id.clone(),
            offline: drive.state != DriveState::Online,
        }));
    }
    all.hits
        .sort_by(|a, b| (b.hit.size, &a.hit.path).cmp(&(a.hit.size, &b.hit.path)));
    all.hits.truncate(query.top);
    all.not_listed = all.files + all.dirs - all.hits.len() as u64;
    Ok(all)
}

/// A folder in the making: how long its key is, what lies in it.
struct Open {
    key: usize,
    size: u64,
    files: u64,
}

fn search_drive(
    drive: &Drive,
    query: &Query,
    progress: &Progress,
) -> Result<Result<FindReport, Unreadable>, FindError> {
    let root = drive.shown_at();
    let mut search = Search::new(query, &root, &root)?;
    let mut memory = match drive.memory() {
        Ok(memory) => memory,
        Err(why) => return Ok(Err(why)),
    };
    // The folders from the root down to the one that is read, and its key.
    let (mut open, mut at) = (Vec::<Open>::new(), Vec::new());
    let mut several: HashMap<u64, u32> = HashMap::new();
    let close = |search: &mut Search, open: &mut Vec<Open>, at: &[u8]| {
        let Some(done) = open.pop() else { return };
        search.see(
            &at[..done.key],
            true,
            done.size,
            done.files,
            Shared::default(),
        );
        if let Some(above) = open.last_mut() {
            above.size += done.size;
            above.files += done.files;
        }
    };
    loop {
        let next = match memory.next() {
            Ok(next) => next,
            Err(e) => return Ok(Err(Unreadable::of(&e))),
        };
        let Some((folder, name, past)) = next else {
            break;
        };
        if progress.cancelled() {
            break;
        }
        progress.files.fetch_add(1, Ordering::Relaxed);
        let mut key: Vec<u8> = folder.to_vec();
        key.iter_mut().filter(|b| **b == 0).for_each(|b| *b = b'/');
        if key != at {
            let within = |o: &Open| {
                key.len() >= o.key
                    && key[..o.key] == at[..o.key]
                    && key.get(o.key).is_none_or(|b| *b == b'/')
            };
            while open.last().is_some_and(|o| !within(o)) {
                close(&mut search, &mut open, &at);
            }
            let from = open.last().map_or(0, |o| o.key + 1);
            let ends = (from..key.len()).filter(|i| key[*i] == b'/');
            let ends = ends.chain((from < key.len()).then_some(key.len()));
            open.extend(ends.map(|key| Open {
                key,
                size: 0,
                files: 0,
            }));
            at.clone_from(&key);
        }
        if !key.is_empty() {
            key.push(b'/');
        }
        key.extend_from_slice(name);
        let mut shared = Shared::default();
        let mut again = false;
        if let Some(id) = past.id.filter(|_| past.several) {
            let next = several.len() as u32;
            let file = *several.entry(id).or_insert(next);
            again = file != next;
            shared = Shared::new(file, false, again);
        }
        search.see(&key, false, past.disk, 0, shared);
        if let Some(folder) = open.last_mut().filter(|_| !again) {
            folder.size += past.disk;
            folder.files += 1;
        }
    }
    while !open.is_empty() {
        close(&mut search, &mut open, &at);
    }
    Ok(Ok(search.finish(None, true, true)))
}

impl ScanTree {
    /// Files and folders of this tree whose name matches `query`; no I/O. The
    /// scanned folder itself is never a hit.
    pub fn find_names(&self, query: &Query) -> Result<FindReport, FindError> {
        let mut search = Search::new(query, self.root(), self.root())?;
        let mut key = Vec::new();
        // (node, length of the key of its parent folder)
        let mut todo = vec![(0usize, 0usize)];
        while let Some((id, parent)) = todo.pop() {
            let node = &self.nodes[id];
            key.truncate(parent);
            if id != 0 {
                if !key.is_empty() {
                    key.push(b'/');
                }
                key.extend_from_slice(node.name.as_encoded_bytes());
                search.see(&key, true, node.size, node.file_count, Shared::default());
            }
            let own = key.len();
            for f in &node.files {
                if own > 0 {
                    key.push(b'/');
                }
                key.extend_from_slice(f.name.as_encoded_bytes());
                search.see(&key, false, f.size, 0, f.shared);
                key.truncate(own);
            }
            // The last one pushed is read next, so what stands before `own` in the
            // key is still this folder when a child of it has its turn.
            todo.extend(node.children.iter().map(|&c| (c, own)));
        }
        let mut links = Vec::new();
        if query.only.is_none() && query.min_size == 0 {
            for path in &self.others {
                let Some(key) = key_of(self.root(), path) else {
                    continue;
                };
                if search.wants(&key) {
                    links.push(path.clone());
                }
            }
            links.sort();
        }
        let mut found = search.finish(None, true, self.complete());
        found.links = links;
        found.not_entered = self.not_entered(self.root());
        Ok(found)
    }
}

impl Snapshot {
    /// Files and folders recorded below `at` (the scanned root or any folder
    /// in the snapshot) whose name matches `query`. Reads nothing but the
    /// snapshot, in one pass and without expanding it in memory.
    pub fn find_names(&self, at: &Path, query: &Query) -> Result<FindReport, FindError> {
        let missing = || FindError::Snapshot(SnapshotError::NotInSnapshot(at.into()));
        let below = key_of(&self.root, at).ok_or_else(missing)?;
        let mut search = Search::new(query, at, &self.root)?;
        let mut seen = below.is_empty();
        let mut c = Cursor::new(self)?;
        c.advance()?;
        while !c.done {
            if below.is_empty() {
                search.see(&c.key, c.dir, c.size, c.files, c.shared);
            } else if c.key.starts_with(&below) {
                match c.key.get(below.len()) {
                    None if c.dir => seen = true,
                    Some(b'/') => {
                        let key = &c.key[below.len() + 1..];
                        search.see(key, c.dir, c.size, c.files, c.shared);
                    }
                    _ => {}
                }
            }
            c.advance()?;
        }
        if !seen {
            return Err(missing());
        }
        let mut found = search.finish(Some(self.taken_at), self.has_files, self.complete);
        found.not_entered = self.not_entered()?;
        found.not_entered.retain(|n| n.path.starts_with(at));
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Options, Progress};

    fn tmpdir(label: &str) -> PathBuf {
        let mut d = std::env::temp_dir();
        d.push(format!("diskghost-find-{}-{label}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn write(path: &Path, bytes: usize) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        // Not zeroes: a file system may store those in no blocks at all.
        std::fs::write(path, vec![7u8; bytes]).unwrap();
    }

    fn tree(d: &Path) -> ScanTree {
        ScanTree::build(d, &Options::default(), &Progress::default())
    }

    fn query(pattern: &str) -> Query {
        Query {
            pattern: pattern.into(),
            top: 100,
            ..Query::default()
        }
    }

    /// The hits' paths below `d`, sorted, `/` between folders and after one.
    fn names(d: &Path, r: &FindReport) -> Vec<String> {
        let mut v: Vec<_> = r
            .hits
            .iter()
            .map(|h| {
                let rel = h.path.strip_prefix(d).unwrap().to_string_lossy();
                let end = if h.kind == Kind::Dir { "/" } else { "" };
                format!("{}{end}", rel.replace('\\', "/"))
            })
            .collect();
        v.sort();
        v
    }

    /// Searches the tree and its snapshot, which have to agree.
    fn both(d: &Path, q: &Query) -> FindReport {
        let t = tree(d);
        let live = t.find_names(q).unwrap();
        let mut kept = Snapshot::capture(&t).find_names(d, q).unwrap();
        assert!(kept.taken_at.take().unwrap() > 1_600_000_000);
        assert_eq!(live, kept, "{:?}", q.pattern);
        live
    }

    /// Other programs read these three: a change of what they mean is one for them.
    #[test]
    fn what_a_search_says_of_files_with_several_names() {
        let d = tmpdir("several");
        write(&d.join("a/film.mkv"), 300_000);
        write(&d.join("b/own.mkv"), 100_000);
        std::fs::hard_link(d.join("a/film.mkv"), d.join("b/film-again.mkv")).unwrap();
        let t = tree(&d);
        let size = |p: &str| {
            let r = t.root_report(9);
            let of = |f: &&crate::FileEntry| f.path == d.join(p);
            r.top_files.iter().find(of).unwrap().size
        };
        let (film, own) = (size("a/film.mkv"), size("b/own.mkv"));
        // Every name is found, each with the file's size, and all are summed.
        let r = both(&d, &query("*.mkv"));
        assert_eq!((r.files, r.file_bytes), (3, 2 * film + own));
        assert_eq!(r.file_bytes_again, film);
        assert_eq!(r.hits.iter().filter(|h| h.size == film).count(), 2);
        // A further name alone is there for the first time.
        let r = both(&d, &query("again"));
        assert_eq!((r.files, r.file_bytes, r.file_bytes_again), (1, film, 0));
        assert!(serde_json::to_value(&r)
            .unwrap()
            .get("file_bytes_again")
            .is_none());
        // A folder has what the scan says it has.
        let r = both(&d, &query("b"));
        let scan = t.report(&d.join("b"), 1).unwrap();
        let hit = r.hits.iter().find(|h| h.kind == Kind::Dir).unwrap();
        assert_eq!((hit.size, hit.file_count), (own, Some(1)));
        assert_eq!(
            (hit.size, hit.file_count),
            (scan.total_size, Some(scan.total_files))
        );
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_part_a_glob_an_ending_and_a_path() {
        let d = tmpdir("kinds");
        for f in [
            "Report 2026.PDF",
            "old/report.pdf",
            "old/reports/notes.txt",
            "old/pdf-tools/run.sh",
            "src/a/main.rs",
            "src/main.rs",
            "src/main.rs.bak",
            ".hidden/.env",
        ] {
            write(&d.join(f), 10);
        }
        let found = |q: &Query| names(&d, &both(&d, q));
        assert_eq!(
            found(&query("report")),
            ["Report 2026.PDF", "old/report.pdf", "old/reports/"]
        );
        // The case of neither side counts.
        assert_eq!(found(&query("REPORT")), found(&query("report")));
        assert_eq!(
            found(&query("*.pdf")),
            ["Report 2026.PDF", "old/report.pdf"]
        );
        // A glob is held against the whole name, a part is not.
        assert_eq!(found(&query("main.r?")), ["src/a/main.rs", "src/main.rs"]);
        assert_eq!(found(&query("*.{sh,txt}")).len(), 2);
        assert_eq!(found(&query(".env")), [".hidden/.env"]);
        let ending = Query {
            ending: true,
            ..query(".rs")
        };
        assert_eq!(found(&ending), ["src/a/main.rs", "src/main.rs"]);
        // A pattern with a separator asks for the path; either separator does.
        assert_eq!(
            found(&query("src/main")),
            ["src/main.rs", "src/main.rs.bak"]
        );
        assert_eq!(found(&query("src\\*.rs")), ["src/main.rs"]);
        assert_eq!(
            found(&query("src/**/*.rs")),
            ["src/a/main.rs", "src/main.rs"]
        );
        assert_eq!(found(&query("reports/")), ["old/reports/"]);
        // Only files, only folders; nothing found is no error.
        let only = |kind, pattern: &str| {
            found(&Query {
                only: Some(kind),
                ..query(pattern)
            })
        };
        assert_eq!(only(Kind::Dir, "pdf"), ["old/pdf-tools/"]);
        assert_eq!(only(Kind::File, "report").len(), 2);
        assert!(found(&query("nowhere")).is_empty());
        // The searched folder itself is never a hit.
        assert!(found(&query("diskghost-find")).is_empty());
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn hits_are_bounded_the_rest_is_counted() {
        let d = tmpdir("bounds");
        for i in 0..50 {
            write(&d.join(format!("logs/{i:02}.log")), 5_000 * (i + 1));
        }
        write(&d.join("logs/a/same.log"), 5_000);
        write(&d.join("other/big.bin"), 900_000);
        let q = Query {
            top: 3,
            ..query(".log")
        };
        let r = both(&d, &q);
        assert_eq!((r.files, r.dirs, r.not_listed), (51, 0, 48));
        assert_eq!(names(&d, &r), ["logs/47.log", "logs/48.log", "logs/49.log"]);
        assert_eq!(r.hits[0].path, d.join("logs").join("49.log"));
        assert!(r.file_bytes >= r.hits.iter().map(|h| h.size).sum::<u64>());
        // The same size: by path, the same ones each time.
        let all = both(&d, &query(".log"));
        assert_eq!(all.not_listed, 0);
        assert_eq!(all.hits[49].path, d.join("logs").join("00.log"));
        assert_eq!(all.hits[50].path, d.join("logs").join("a").join("same.log"));
        // Nothing listed at all is still counted.
        assert_eq!(
            both(
                &d,
                &Query {
                    top: 0,
                    ..query("log")
                }
            )
            .not_listed,
            52
        );
        // By size; a folder by everything below it.
        let large = Query {
            min_size: 240_000,
            ..query("o")
        };
        assert_eq!(
            names(&d, &both(&d, &large)),
            [
                "logs/",
                "logs/47.log",
                "logs/48.log",
                "logs/49.log",
                "other/"
            ]
        );
        let folder = both(&d, &query("logs"));
        assert_eq!(folder.hits[0].file_count, Some(51));
        assert_eq!(folder.hits[0].size, both(&d, &query(".log")).file_bytes);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn names_of_other_alphabets_and_long_paths() {
        let d = tmpdir("alphabets");
        for f in [
            "Übung/ÄRGER.txt",
            "ΣΟΦΙΑ.doc",
            "ΟΔΟΣ.txt",
            "Отчёт.docx",
            "写真/猫.jpg",
            "🦊.png",
        ] {
            write(&d.join(f), 10);
        }
        let found = |p: &str| names(&d, &both(&d, &query(p)));
        assert_eq!(found("übung"), ["Übung/"]);
        assert_eq!(found("ärger"), ["Übung/ÄRGER.txt"]);
        assert_eq!(found("Ä*.TXT"), ["Übung/ÄRGER.txt"]);
        assert_eq!(found("отчёт"), ["Отчёт.docx"]);
        assert_eq!(found("猫"), ["写真/猫.jpg"]);
        assert_eq!(found("?.png"), ["🦊.png"]);
        assert_eq!(found("φια").len(), 1);
        // A sigma at the end of a word is written another way.
        for p in ["ΟΔΟΣ", "οδος", "οδοσ", "ΟΔΟΣ.*", "*Σ.txt"] {
            assert_eq!(found(p), ["ΟΔΟΣ.txt"], "{p}");
        }

        // Deeper than MAX_PATH: 12 folders of 40 letters.
        let mut deep = if cfg!(windows) {
            PathBuf::from(format!(r"\\?\{}", d.display()))
        } else {
            d.clone()
        };
        for i in 0..12 {
            deep.push(format!("{i:02}{}", "x".repeat(38)));
        }
        write(&deep.join("needle.bin"), 10);
        let r = both(&d, &query("needle"));
        assert_eq!(r.files, 1);
        assert!(r.hits[0].path.as_os_str().len() > 480);
        std::fs::remove_dir_all(if cfg!(windows) {
            PathBuf::from(format!(r"\\?\{}", d.display()))
        } else {
            d
        })
        .ok();
    }

    #[test]
    fn excludes_and_a_folder_of_a_snapshot() {
        let d = tmpdir("exclude");
        write(&d.join("app/node_modules/lib/index.js"), 10);
        write(&d.join("app/index.js"), 10);
        write(&d.join("app2/index.js"), 10);
        let q = Query {
            exclude: vec!["node_modules".into()],
            ..query("index")
        };
        let snap = Snapshot::capture(&tree(&d));
        // A snapshot holds what was scanned: the same globs leave it out here.
        let r = snap.find_names(&d, &q).unwrap();
        assert_eq!(names(&d, &r), ["app/index.js", "app2/index.js"]);
        let live = ScanTree::build(
            &d,
            &Options {
                exclude: q.exclude.clone(),
                ..Options::default()
            },
            &Progress::default(),
        );
        assert_eq!(live.find_names(&q).unwrap().hits, r.hits);
        // Below one folder: not the one whose name begins alike.
        let r = snap.find_names(&d.join("app"), &query("index")).unwrap();
        assert_eq!(r.root, d.join("app"));
        assert_eq!(
            names(&d, &r),
            ["app/index.js", "app/node_modules/lib/index.js"]
        );
        // A path pattern is held against what lies below that folder.
        let r = snap.find_names(&d.join("app"), &query("app/")).unwrap();
        assert!(r.hits.is_empty());
        for at in [d.join("nope"), d.join("app/index.js"), PathBuf::from("/x")] {
            assert!(matches!(
                snap.find_names(&at, &query("index")),
                Err(FindError::Snapshot(SnapshotError::NotInSnapshot(_)))
            ));
        }
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn an_old_snapshot_knows_folders_only_and_a_partial_scan_says_so() {
        let d = tmpdir("old");
        write(&d.join("target/debug/x.bin"), 10);
        let file = d.join("old.json");
        let json = serde_json::json!({
            "format": 1, "taken_at": 1_600_000_000u64, "root": d,
            "total_size": 10, "total_files": 1, "total_dirs": 2,
            "dirs": [
                {"path": d.join("target"), "size": 10, "file_count": 1},
                {"path": d.join("target/debug"), "size": 10, "file_count": 1},
            ],
        });
        std::fs::write(&file, serde_json::to_vec(&json).unwrap()).unwrap();
        let old = Snapshot::load(&file).unwrap();
        let r = old.find_names(&d, &query("e")).unwrap();
        assert!(!r.files_searched);
        assert_eq!(r.taken_at, Some(1_600_000_000));
        assert_eq!(names(&d, &r), ["target/", "target/debug/"]);

        let shallow = ScanTree::build(
            &d,
            &Options {
                max_depth: Some(1),
                ..Options::default()
            },
            &Progress::default(),
        );
        let r = shallow.find_names(&query("target")).unwrap();
        assert!(!r.complete && r.dirs == 1);
        let text = serde_json::to_string(&both(&d, &query("x.bin"))).unwrap();
        assert!(!text.contains("complete") && !text.contains("files_searched"));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn globs_count_letters_and_never_run_away() {
        let is = |glob: &str, name: &str| {
            let q = query(glob);
            Matcher::new(&q)
                .unwrap()
                .matches(name.as_bytes(), &mut String::new())
        };
        for (glob, yes, no) in [
            ("?.txt", "ä.txt", "ab.txt"),
            ("[ä-ü]*", "ö1", "a1"),
            ("[!a-c]?", "Dx", "bx"),
            ("[]x]*", "]y", "ay"),
            ("[a-]*", "-y", "by"),
            ("x**y", "xaby", "xa/by"),
            ("{a,b{1,2}}*.log", "B2.LOG", "b3.log"),
            ("{,old-}notes?", "old-notes1", "new-notes1"),
            ("a/*.rs", "x/a/b.rs", "x/a/c/b.rs"),
            ("a/**/b*", "a/b1", "ab/b1"),
            ("a/**/b*", "x/a/1/2/b", "a/1b"),
            ("a/**", "a/1/2", "b/1"),
        ] {
            assert!(is(glob, yes), "{glob} should match {yes}");
            assert!(!is(glob, no), "{glob} should not match {no}");
        }
        // The pattern that ties a backtracking matcher up for years.
        let started = std::time::Instant::now();
        assert!(!is(&"*a".repeat(50), &format!("{}b", "a".repeat(5_000))));
        assert!(started.elapsed().as_secs() < 5);
        let many = format!("x{}", "{a,b}".repeat(9));
        for bad in ["[z-a]*", "a}*", &"*b".repeat(70), &many] {
            assert!(Matcher::new(&query(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_pattern_that_asks_for_nothing_is_an_error() {
        let d = tmpdir("pattern");
        write(&d.join("a"), 1);
        let t = tree(&d);
        for p in ["", "  ", "/", "[a", "a{b"] {
            assert!(
                matches!(t.find_names(&query(p)), Err(FindError::Pattern(_))),
                "{p:?}"
            );
        }
        // As an ending those signs are only letters.
        write(&d.join("x[a"), 1);
        let ending = Query {
            ending: true,
            ..query("[a")
        };
        assert_eq!(tree(&d).find_names(&ending).unwrap().files, 1);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_link_that_matches_is_said_beside_the_hits() {
        let d = tmpdir("links");
        write(&d.join("real/needle.txt"), 1);
        let link = d.join("needle-link");
        #[cfg(unix)]
        std::os::unix::fs::symlink(d.join("real"), &link).unwrap();
        #[cfg(windows)]
        assert!(std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&link)
            .arg(d.join("real"))
            .output()
            .unwrap()
            .status
            .success());
        let r = tree(&d).find_names(&query("needle")).unwrap();
        assert_eq!((r.files, r.dirs, r.links), (1, 0, vec![link.clone()]));
        for q in [
            query("other"),
            Query {
                only: Some(Kind::Dir),
                ..query("needle")
            },
            Query {
                exclude: vec!["*-link".into()],
                ..query("needle")
            },
        ] {
            assert!(tree(&d).find_names(&q).unwrap().links.is_empty());
        }
        std::fs::remove_dir(&link)
            .or_else(|_| std::fs::remove_file(&link))
            .unwrap();
        std::fs::remove_dir_all(&d).ok();
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_without_rights_is_a_hit_itself() {
        use std::os::unix::fs::PermissionsExt;
        let d = tmpdir("rights");
        write(&d.join("secret/key.pem"), 1);
        write(&d.join("open/key.pem"), 1);
        let shut = d.join("secret");
        std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o000)).unwrap();
        let readable = std::fs::read_dir(&shut).is_ok(); // root reads everything
        let r = tree(&d).find_names(&query("key.pem")).unwrap();
        let folder = tree(&d).find_names(&query("secret")).unwrap();
        std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(r.files, if readable { 2 } else { 1 });
        assert_eq!(folder.dirs, 1);
        std::fs::remove_dir_all(&d).ok();
    }

    #[cfg(windows)]
    #[test]
    fn a_folder_without_rights_is_a_hit_itself() {
        let d = tmpdir("rights");
        write(&d.join("secret/key.pem"), 1);
        write(&d.join("open/key.pem"), 1);
        let shut = d.join("secret");
        let user = std::env::var("USERNAME").unwrap();
        let icacls = |args: &[&str]| {
            std::process::Command::new("icacls")
                .arg(&shut)
                .args(args)
                .output()
                .unwrap()
        };
        icacls(&["/deny", &format!("{user}:(RD)")]);
        let readable = std::fs::read_dir(&shut).is_ok();
        let r = tree(&d).find_names(&query("key.pem")).unwrap();
        let folder = tree(&d).find_names(&query("secret")).unwrap();
        icacls(&["/remove:d", &user]);
        assert_eq!(r.files, if readable { 2 } else { 1 });
        assert_eq!(folder.dirs, 1);
        std::fs::remove_dir_all(&d).ok();
    }
}
