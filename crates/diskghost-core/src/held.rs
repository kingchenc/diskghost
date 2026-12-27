//! Carrying a plan out, taking it back, and emptying what it put aside.
//!
//! No copy is deleted when a plan is carried out: each moves into a holding folder
//! on its own volume, `.diskghost-held/<plan>/files/<path below the volume>`. That
//! copies nothing and frees nothing yet. [`undo`] moves them back; [`empty_held`]
//! reads every one of them and the file that stays, and deletes those that are
//! equal. Only that cannot be taken back.
//!
//! Before each step both files are looked at again (see `careful`), nothing is
//! ever replaced, and a journal in the holding folder says what is under way (see
//! `journal`), so that a run which is broken off is taken up by the next.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::careful::{
    behind_a_link, look, look_again, look_at_both, may_move, move_new, step, unwatched, Facts,
    FileId, Seen, Step, Watch, Why, Witness,
};
use crate::dupes::{replace_file, thrown_away};
use crate::ignore::{IgnoreList, Ignoring};
use crate::journal::{
    is_there, peek, peek_all, read_small, Elsewhere, GroupRecord, Held, MoveRecord, Record, State,
    Waiting, FILES,
};
use crate::owner::{is_ours, trusted};
use crate::plan::{failed, Place, Plan, PlanEnd, PlanError, PlanFile, PlanHead};
use crate::volume::{path_now, readable, Volume, Volumes};
use crate::{format_timestamp, phase, NotEntered, Progress, Reason, HELD_DIR};

/// So many files are written down before they are moved: one wait for the disk
/// for all of them.
const AT_ONCE: usize = if cfg!(test) { 2 } else { 256 };

/// Where things are kept between runs, and how to go about it.
#[derive(Debug, Clone, Default)]
pub struct HoldOptions {
    /// The folder that remembers where the holding folders are; see [`data_dir`].
    pub data: PathBuf,
    /// Put the holding folder in this one. Otherwise it is made in the topmost
    /// folder of the volume that can be written to.
    pub held_in: Option<PathBuf>,
    /// The user's ignore list as it is now: a copy that came onto it since the plan
    /// was made stays.
    pub ignore: IgnoreList,
    /// Look, and change nothing.
    pub dry_run: bool,
}

/// Where this program and the app keep what they remember: the folder the variable
/// `DISKGHOST_DATA` names, or the app's own.
pub fn data_dir() -> Option<PathBuf> {
    let var = |name: &str| {
        let value = std::env::var_os(name).filter(|v| !v.is_empty());
        value.map(PathBuf::from)
    };
    if let Some(own) = var("DISKGHOST_DATA") {
        return Some(own);
    }
    let base = if cfg!(windows) {
        var("APPDATA")?
    } else if cfg!(target_os = "macos") {
        var("HOME")?.join("Library/Application Support")
    } else {
        let set = var("XDG_DATA_HOME").filter(|p| p.is_absolute());
        set.or_else(|| Some(var("HOME")?.join(".local/share")))?
    };
    Some(base.join("org.diskghost.app"))
}

/// A file that was left as it was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Left {
    pub path: String,
    /// In words, for people.
    pub why: String,
    /// The same for programs.
    pub reason: Why,
    /// Where a file that the journal does not know was, by its place in the folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub was: Option<String>,
}

/// What came of [`apply_plan`].
#[derive(Debug, Clone, Default, Serialize)]
pub struct ApplyReport {
    pub plan: String,
    pub dry_run: bool,
    /// How many copies were moved into a holding folder, or would be.
    pub moved: u64,
    /// The space that comes free when it is emptied.
    pub bytes: u64,
    /// How many were in there already, from a run before.
    pub before: u64,
    /// The copies left where they are.
    pub left: Vec<Left>,
    /// The holding folders.
    pub held: Vec<String>,
    /// Those whose journal is damaged. What is in them and not known to it is in
    /// `left`, by its place there.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub damaged: Vec<String>,
    pub cancelled: bool,
}

/// What came of [`undo`].
#[derive(Debug, Clone, Default, Serialize)]
pub struct UndoReport {
    pub plan: String,
    /// How many files are at their old place again.
    pub returned: u64,
    /// What stays in the holding folder.
    pub left: Vec<Left>,
    /// The holding folders whose journal is damaged. What is in them and not known
    /// to it is in `left`, by its place there.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub damaged: Vec<String>,
    pub cancelled: bool,
}

/// What came of [`empty_held`].
#[derive(Debug, Clone, Default, Serialize)]
pub struct EmptyReport {
    pub plans: Vec<String>,
    pub dry_run: bool,
    /// How many files were deleted, or would be if they are still equal.
    pub deleted: u64,
    /// The space that came free, or would.
    pub bytes: u64,
    /// What stays in the holding folder.
    pub left: Vec<Left>,
    /// The holding folders whose journal is damaged. What is in them and not known
    /// to it is in `left`, by its place there: it is never deleted.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub damaged: Vec<String>,
    pub cancelled: bool,
}

/// Whether the holding folder of a plan can be reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HeldState {
    Here,
    /// Its drive is not there.
    DriveAway,
    /// Its drive is there, the folder is not, or nothing is left in it.
    Gone,
    /// It cannot be read now, or is somebody else's.
    Unreadable,
}

/// A plan that was carried out and neither undone nor emptied yet.
#[derive(Debug, Clone, Serialize)]
pub struct HeldPlan {
    pub plan: String,
    /// When it was carried out, in seconds since 1970.
    pub made: u64,
    pub folder: String,
    pub state: HeldState,
    /// How many files wait in it.
    pub files: u64,
    /// Their size on the disk.
    pub bytes: u64,
    /// Whether its journal is damaged.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub damaged: bool,
    /// What is in it and not known to the journal: it is not among `files`, and no
    /// command moves or deletes it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unknown: Vec<Left>,
}

fn now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |d| d.as_secs())
}

/// [`step`] for what is no single file.
fn go(watch: Watch<'_>, at: Step, dir: &Path) -> Result<(), PlanError> {
    step(watch, at, dir).map_err(stopped)
}
fn stopped(why: Why) -> PlanError {
    PlanError(why.to_string())
}

pub(crate) fn left(path: impl Into<String>, why: &Why) -> Left {
    Left {
        path: path.into(),
        why: why.to_string(),
        reason: why.clone(),
        was: None,
    }
}

/// What is in the holding folder `dir` and not known to its journal: where it is,
/// and where it came from by its place. `below`: only what came from there.
fn strangers(root: &Path, dir: &Path, all: Vec<(PathBuf, Why)>, below: Option<&Path>) -> Vec<Left> {
    let files = dir.join(FILES);
    let all = all.into_iter().filter_map(|(path, why)| {
        let from = path.strip_prefix(&files).ok();
        if below.is_some_and(|b| from.is_some_and(|f| !f.starts_with(b))) {
            return None;
        }
        let mut left = left(readable(&path), &why);
        if let (Some(from), Why::NotInTheJournal) = (from, &why) {
            let was = readable(&root.join(from));
            left.why += &format!("; by its place it was {was}");
            left.was = Some(was);
        }
        Some(left)
    });
    all.collect()
}

// ------------------------------- where they are -------------------------------

/// What the data folder says of a holding folder.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Note {
    plan: String,
    made: u64,
    volume: Volume,
    /// The folder of the plan, below the volume.
    place: Place,
    /// When its last file was deleted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    emptied: Option<u64>,
}

impl Note {
    fn file(&self, data: &Path) -> PathBuf {
        let own = format!("{:?}{:?}", self.volume.id, self.place);
        let own = blake3::hash(own.as_bytes()).to_hex();
        data.join("held")
            .join(format!("{}-{}.json", self.plan, &own[..8]))
    }

    fn write(&self, data: &Path) -> Result<(), PlanError> {
        let file = self.file(data);
        let bad = |e: std::io::Error| failed(file.display(), e);
        let text = serde_json::to_vec(self).map_err(|e| bad(e.into()))?;
        replace_file(&file, &text).map_err(bad)
    }

    /// The root of its volume, and the folder.
    fn locate(&self) -> Result<(PathBuf, PathBuf), Why> {
        let root = self.volume.locate()?;
        let below = self.place.below().ok_or(Why::NoPath)?;
        let dir = root.join(below);
        Ok((root, dir))
    }
}

fn notes(data: &Path) -> Vec<Note> {
    let all = std::fs::read_dir(data.join("held"));
    let mut all: Vec<Note> = all
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| serde_json::from_slice(&read_small(&e.path()).ok()?).ok())
        .collect();
    all.sort_by(|a, b| (a.made, &a.plan).cmp(&(b.made, &b.plan)));
    all
}

/// The note for a folder that is there.
fn note_of(dir: &Path, plan: &str, made: u64) -> std::io::Result<(Note, PathBuf)> {
    let mut volumes = Volumes::default();
    let (_, below) = volumes.of(dir)?;
    let (volume, root) = volumes.all.swap_remove(0);
    let note = Note {
        plan: plan.to_string(),
        made,
        volume,
        place: Place::new(0, &below, readable(dir)),
        emptied: None,
    };
    Ok((note, root))
}

/// The holding folders `which` names: the id of a plan, the plan's file, or a
/// holding folder itself; nothing: all there are.
fn named(which: Option<&str>, data: &Path) -> Result<Vec<Note>, PlanError> {
    let all = notes(data);
    let Some(which) = which else {
        return Ok(all);
    };
    let path = Path::new(which);
    let own = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if is_there(&own).map_err(|why| failed(which, why))? {
        let bad = |e: std::io::Error| failed(which, e);
        let (_, contents) = peek(&own).map_err(|why| failed(which, why))?;
        return Ok(vec![
            note_of(&own, &contents.plan, contents.made).map_err(bad)?.0,
        ]);
    }
    let (id, head) = if path.is_file() {
        let head = Plan::open(path)?.head;
        (head.id.clone(), Some(head))
    } else {
        (which.to_string(), None)
    };
    let mut found: Vec<Note> = all.into_iter().filter(|n| n.plan == id).collect();
    if let (true, Some(head)) = (found.is_empty(), head) {
        found = beside_roots(&head)?;
    }
    if found.is_empty() {
        return Err(failed(which, "nothing of this plan is held"));
    }
    Ok(found)
}

/// Where a plan's folder may be, when the data folder knows nothing of it: above
/// one of the folders that were searched. One that is somebody else's, or cannot be
/// read, is no answer: nobody knows then what is held.
fn beside_roots(head: &PlanHead) -> Result<Vec<Note>, PlanError> {
    let mut out = Vec::new();
    for at in &head.roots {
        let root = head.volumes.get(at.volume as usize).map(Volume::locate);
        let (Some(Ok(root)), Some(below)) = (root, at.below()) else {
            continue;
        };
        for above in root.join(below).ancestors() {
            let dir = above.join(HELD_DIR).join(&head.id);
            let bad = |why: Why| failed(readable(&dir), why);
            if is_there(&dir).map_err(bad)? {
                let (_, c) = peek(&dir).map_err(bad)?;
                let note = note_of(&dir, &c.plan, c.made);
                out.push(note.map_err(|e| bad(e.into()))?.0);
            }
        }
    }
    out.dedup_by(|a, b| a.place == b.place);
    Ok(out)
}

/// Every plan that is held.
pub fn held_plans(data: &Path) -> Vec<HeldPlan> {
    let all = notes(data).into_iter().filter(|n| n.emptied.is_none());
    all.map(|n| {
        let mut plan = HeldPlan {
            folder: n.place.shown.clone(),
            plan: n.plan.clone(),
            made: n.made,
            state: HeldState::DriveAway,
            files: 0,
            bytes: 0,
            damaged: false,
            unknown: Vec::new(),
        };
        if let Ok((root, dir)) = n.locate() {
            plan.folder = readable(&dir);
            plan.state = match (is_there(&dir), peek_all(&dir)) {
                (Ok(false), _) => HeldState::Gone,
                (Ok(true), Ok(all)) => {
                    (plan.files, plan.bytes) = sums(&all.files);
                    plan.damaged = all.damaged;
                    plan.unknown = strangers(&root, &dir, all.unknown, None);
                    HeldState::Here
                }
                _ => HeldState::Unreadable,
            };
        }
        plan
    })
    .collect()
}

/// A file that waits in a holding folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldFile {
    /// Its number in the folder's journal: the path can be of a name that is no
    /// valid text, and no file has that.
    pub n: u32,
    /// Where it was, and is brought back to.
    pub path: String,
    /// Its size on the disk.
    pub bytes: u64,
}

/// Where a held file was, for people.
fn old_path(root: &Path, place: &Place) -> String {
    match place.below() {
        Some(below) => {
            let now = path_now(root, &below, &place.shown);
            now.to_string_lossy().into_owned()
        }
        None => place.shown.clone(),
    }
}

/// The files that wait in the holding folder `folder`, by their old places.
pub fn held_files(folder: &Path) -> Result<Vec<HeldFile>, PlanError> {
    let bad = |why: Why| failed(readable(folder), why);
    let dir = std::fs::canonicalize(folder).map_err(|e| bad(e.into()))?;
    let mut volumes = Volumes::default();
    volumes.of(&dir).map_err(|e| bad(e.into()))?;
    let root = volumes.all.swap_remove(0).1;
    let all = peek_all(&dir).map_err(bad)?;
    let waiting = all.files.into_iter().filter(|f| f.state != State::Lost);
    let mut files: Vec<HeldFile> = waiting
        .map(|f| HeldFile {
            n: f.n,
            path: old_path(&root, &f.place),
            bytes: f.disk,
        })
        .collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

/// What a walk left out of holding folders ([`Options::hide_held`](crate::Options)).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HeldLeftOut {
    #[serde(serialize_with = "crate::shown::paths")]
    pub folders: Vec<PathBuf>,
    /// The space they take on the disk.
    pub size: u64,
}

/// How much is in the holding folders among `left_out`; nothing where there is none.
pub fn held_left_out(left_out: &[NotEntered]) -> Option<HeldLeftOut> {
    let held = left_out.iter().filter(|n| n.reason == Reason::Held);
    let folders: Vec<PathBuf> = held.map(|n| n.path.clone()).collect();
    if folders.is_empty() {
        return None;
    }
    let sizes = crate::du(&folders, false, None).map(|r| r.paths);
    let size = sizes.map_or(0, |p| p.iter().map(|p| p.allocated).sum());
    Some(HeldLeftOut { folders, size })
}

/// How many files wait in a folder, or perhaps do where a run was broken off, and
/// their size.
fn sums(files: &[Waiting]) -> (u64, u64) {
    let waiting = files.iter().filter(|f| f.state != State::Lost);
    waiting.fold((0, 0), |(n, bytes), f| {
        (n + 1, bytes.saturating_add(f.disk))
    })
}

// ------------------------------- the folder itself -------------------------------

/// Make a folder that is for this user alone.
fn make_private(dir: &Path) -> std::io::Result<()> {
    #[cfg(test)]
    if tests::NOT_WRITABLE.with_borrow(|all| all.iter().any(|a| dir.parent() == Some(a))) {
        return Err(std::io::ErrorKind::PermissionDenied.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new().mode(0o700).create(dir)
    }
    #[cfg(not(unix))]
    std::fs::create_dir(dir)
}

/// The folder `.diskghost-held/<plan>` in `above`.
fn make_in(above: &Path, plan: &str) -> Result<PathBuf, Why> {
    let base = above.join(HELD_DIR);
    let dir = base.join(plan);
    for dir in [&base, &dir] {
        match make_private(dir) {
            Ok(()) => {}
            Err(_) if std::fs::symlink_metadata(dir).is_ok() => {
                // It was there before, and files are to be put into it.
                if !is_ours(dir)? {
                    return Err(Why::NotOurHoldingFolder);
                }
                // For this user alone again. A file system without such rights
                // leaves them as they are.
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(dir, PermissionsExt::from_mode(0o700));
                }
            }
            Err(_) => return Err(Why::NoHoldingFolder),
        }
    }
    Ok(dir)
}

/// [`make_in`] the first folder that can be written to, from `top` down to
/// `folder`.
fn make_topmost(top: &Path, folder: &Path, plan: &str) -> Result<PathBuf, Why> {
    let within = folder.ancestors().take_while(|a| a.starts_with(top));
    let mut above: Vec<&Path> = within.collect();
    above.reverse();
    let tries = above.into_iter().map(|a| make_in(a, plan));
    let mut made = Err(Why::NoHoldingFolder);
    for tried in tries {
        made = tried;
        if made != Err(Why::NoHoldingFolder) {
            break;
        }
    }
    made
}

/// The topmost folder a file of `folder` can be moved to without being copied:
/// a file system can have parts that are as good as volumes of their own.
fn top_of(root: &Path, folder: &Path) -> PathBuf {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let device = |p: &Path| std::fs::metadata(p).ok().map(|m| m.dev());
        let own = device(folder);
        let within = folder.ancestors().take_while(|a| a.starts_with(root));
        let same = within.take_while(|a| device(a) == own);
        same.last().unwrap_or(folder).to_path_buf()
    }
    #[cfg(not(unix))]
    {
        let _ = folder;
        root.to_path_buf()
    }
}

// ------------------------------- carrying it out -------------------------------

/// Carry out the plan in `file`: move every copy that is to go into a holding
/// folder on its own drive. Its space comes free when that is emptied.
///
/// A copy is left, and named, where it or the file that stays is gone or another
/// one than when the plan was made, where it is on the ignore list by now, and
/// where no holding folder can be made. Broken off, the same call goes on.
pub fn apply_plan(
    file: &Path,
    opts: &HoldOptions,
    progress: &Progress,
) -> Result<ApplyReport, PlanError> {
    apply_watched(file, opts, progress, &unwatched)
}

/// Read the whole plan: one that is not whole, or was cut, is not carried out.
fn checked(file: &Path) -> Result<PlanEnd, PlanError> {
    let mut plan = Plan::open(file)?;
    let (mut groups, mut remove) = (0, 0);
    while let Some(g) = plan.next_group()? {
        groups += 1;
        remove += g.remove.len() as u64;
    }
    match plan.end() {
        Some(e) if (e.groups, e.remove) == (groups, remove) => Ok(e),
        Some(_) => Err(failed(
            file.display(),
            "its groups are not those it was closed with",
        )),
        None => Err(failed(
            file.display(),
            "is not whole: it is still being written, or that was broken off",
        )),
    }
}

/// A copy that is to go.
struct Job {
    /// Which group of the plan.
    line: u64,
    group: Arc<Together>,
    volume: usize,
    copy: Seen,
    file: PlanFile,
}

/// What the copies of a group have in common.
struct Together {
    size: u64,
    hash: String,
    /// The files that stay: those on the same volume first, and where the plan goes
    /// over drives those on others that are there.
    keep: Vec<Stay>,
    /// The drive of one that stays is not there.
    away: bool,
}

/// A file that stays.
struct Stay {
    file: PlanFile,
    seen: Seen,
    /// Where its volume is mounted.
    root: PathBuf,
}

struct Applying<'a> {
    opts: &'a HoldOptions,
    head: PlanHead,
    roots: Vec<Result<PathBuf, Why>>,
    ignoring: Ignoring,
    /// The folders that were searched, as they were named then and where they are
    /// now.
    searched: Vec<PathBuf>,
    holds: Vec<Held>,
    /// The holding folder for each [`top_of`], or why there is none.
    by_top: HashMap<PathBuf, Result<usize, Why>>,
    /// Folders above which none can be made.
    without: HashSet<PathBuf>,
    /// The group each holding folder had last.
    last_group: HashMap<usize, (u64, u32)>,
    /// Of files with several names: how many are to go.
    names: HashMap<FileId, u64>,
    /// In a dry run: what is held already.
    already: HashSet<String>,
    report: ApplyReport,
    watch: Watch<'a>,
}

pub(crate) fn apply_watched(
    file: &Path,
    opts: &HoldOptions,
    progress: &Progress,
    watch: Watch<'_>,
) -> Result<ApplyReport, PlanError> {
    let whole = checked(file)?;
    let mut plan = Plan::open(file)?;
    progress.enter(phase::HELD, whole.remove, 0);
    let head = plan.head.clone();
    let roots: Vec<Result<PathBuf, Why>> = head.volumes.iter().map(Volume::locate).collect();
    let now = |at: &Place| {
        let root = roots.get(at.volume as usize)?.as_ref().ok()?;
        Some(PathBuf::from(readable(&root.join(at.below()?))))
    };
    let then = head.roots.iter().map(|at| PathBuf::from(&at.shown));
    let mut run = Applying {
        opts,
        ignoring: Ignoring::new(&opts.ignore),
        searched: then.chain(head.roots.iter().filter_map(now)).collect(),
        roots,
        report: ApplyReport {
            plan: head.id.clone(),
            dry_run: opts.dry_run,
            ..ApplyReport::default()
        },
        head,
        holds: Vec::new(),
        by_top: HashMap::new(),
        without: HashSet::new(),
        last_group: HashMap::new(),
        names: HashMap::new(),
        already: HashSet::new(),
        watch,
    };
    run.take_up()?;
    let (mut jobs, mut line) = (Vec::new(), 0);
    while let Some(g) = plan.next_group()? {
        if progress.cancelled() {
            run.report.cancelled = true;
            break;
        }
        line += 1;
        let mut together: HashMap<u32, Arc<Together>> = HashMap::new();
        for f in &g.remove {
            let group = together.entry(f.place.volume).or_insert_with(|| {
                let same = |k: &&PlanFile| k.place.volume == f.place.volume;
                let across = run.head.across_drives;
                let others = g.keep.iter().filter(|k| across && !same(k));
                let keep = g.keep.iter().filter(same).chain(others.clone());
                let keep = keep.filter_map(|k| {
                    let root = run.root(k.place.volume).ok()?.clone();
                    let (file, seen) = (k.clone(), k.seen(&root)?);
                    Some(Stay { file, seen, root })
                });
                Arc::new(Together {
                    size: g.size,
                    hash: g.hash.clone(),
                    keep: keep.filter(|k| !thrown_away(&k.seen.path)).collect(),
                    away: others.clone().any(|k| run.root(k.place.volume).is_err()),
                })
            });
            match run.job(line, f, group) {
                Ok(job) => jobs.push(job),
                Err(why) => run.leave(&f.place.shown, &why),
            }
            if jobs.len() >= AT_ONCE {
                run.batch(std::mem::take(&mut jobs), progress)?;
            }
        }
    }
    run.batch(jobs, progress)?;
    run.finish()
}

impl Applying<'_> {
    fn root(&self, volume: u32) -> Result<&PathBuf, Why> {
        match self.roots.get(volume as usize) {
            Some(Ok(root)) => Ok(root),
            Some(Err(why)) => Err(why.clone()),
            None => Err(Why::NoSuchVolume),
        }
    }

    fn leave(&mut self, path: &str, why: &Why) {
        self.report.left.push(left(path, why));
    }

    /// The folders a run before began.
    fn take_up(&mut self) -> Result<(), PlanError> {
        let mut all = notes(&self.opts.data);
        all.retain(|n| n.plan == self.head.id);
        let mut unknown = false;
        if all.is_empty() {
            // The data folder may be another one, or lost.
            all = beside_roots(&self.head)?;
            unknown = true;
        }
        for note in all.iter().filter(|n| n.emptied.is_none()) {
            let Ok((root, dir)) = note.locate() else {
                continue;
            };
            // One that cannot be read may hold what this plan moved.
            if !is_there(&dir).map_err(|why| failed(readable(&dir), why))? {
                continue;
            }
            if self.opts.dry_run {
                let all = peek_all(&dir).map_err(|why| failed(readable(&dir), why))?;
                let held = all.files.into_iter().filter(|f| f.state == State::Held);
                self.already.extend(held.map(|f| f.place.path));
                if all.damaged {
                    self.report.damaged.push(readable(&dir));
                }
                let unknown = strangers(&root, &dir, all.unknown, None);
                self.report.left.extend(unknown);
            } else {
                let held = Held::take(&dir, &root, &self.head.id, note.made)?;
                if unknown {
                    note.write(&self.opts.data)?;
                }
                held.take_room();
                self.by_top
                    .insert(top_of(&root, &dir), Ok(self.holds.len()));
                self.holds.push(held);
            }
        }
        Ok(())
    }

    /// What can be said of a copy without looking at it.
    fn job(&self, line: u64, f: &PlanFile, group: &Arc<Together>) -> Result<Job, Why> {
        let root = self.root(f.place.volume)?;
        let copy = f.seen(root).ok_or(Why::NoPath)?;
        if thrown_away(&copy.path) {
            return Err(Why::ThrownAway);
        }
        let named = [f.place.shown.clone(), readable(&copy.path)];
        let hides = |path: &String| self.ignoring.hides(&self.searched, Path::new(path));
        if named.iter().any(hides) {
            return Err(Why::Ignored);
        }
        Ok(Job {
            line,
            group: group.clone(),
            volume: f.place.volume as usize,
            copy,
            file: f.clone(),
        })
    }

    /// The first of the files that stay which is as it was found, with the copy.
    fn witness(&self, job: &Job) -> Result<(usize, Facts, Facts), Why> {
        let root = self.root(job.volume as u32)?;
        let mut first = None;
        for (nth, kept) in job.group.keep.iter().enumerate() {
            match look_at_both(&kept.root, root, &kept.seen, &job.copy, job.group.size) {
                Ok((facts, copy)) => {
                    may_move((&kept.seen.path, &facts), (&job.copy.path, &copy))?;
                    return Ok((nth, facts, copy));
                }
                Err(why) if why.is_of_kept() => {
                    first.get_or_insert(why);
                }
                Err(why) => return Err(why),
            }
        }
        // None on this drive: one on another may be there to have two of it.
        Err(first.unwrap_or(match job.group.away {
            true => Why::KeptDriveAway,
            false => Why::OtherDrive,
        }))
    }

    fn batch(&mut self, jobs: Vec<Job>, progress: &Progress) -> Result<(), PlanError> {
        let looked: Vec<_> = jobs.par_iter().map(|j| self.witness(j)).collect();
        progress
            .files
            .fetch_add(jobs.len() as u64, Ordering::Relaxed);
        let mut going = Vec::new();
        for (job, looked) in jobs.into_iter().zip(looked) {
            let facts = match looked {
                Ok((_, _, facts)) => facts,
                Err(Why::Gone) if self.is_held(&job.file) => {
                    self.report.before += 1;
                    continue;
                }
                Err(why) => {
                    self.leave(&job.file.place.shown, &why);
                    continue;
                }
            };
            let disk = std::fs::symlink_metadata(&job.copy.path);
            let disk = disk.map_or(0, |m| crate::on_disk_size(&m, &job.copy.path));
            let disk = self.frees(&facts, disk);
            if self.opts.dry_run {
                self.count(disk);
                continue;
            }
            let hold = match self.hold_for(&job)? {
                Ok(hold) => hold,
                Err(why) => {
                    self.leave(&job.file.place.shown, &why);
                    continue;
                }
            };
            if self.holds[hold].is_taken(&job.file) {
                self.leave(&job.file.place.shown, &Why::PlaceTaken);
                continue;
            }
            let group = self.group_in(hold, &job)?;
            let n = self.holds[hold].intend(MoveRecord {
                n: 0,
                group,
                disk,
                file: job.file.clone(),
            })?;
            going.push((job, hold, n, disk));
        }
        if going.is_empty() {
            return Ok(());
        }
        let used: HashSet<usize> = going.iter().map(|g| g.1).collect();
        for &hold in &used {
            self.holds[hold].sync()?;
            go(self.watch, Step::Intended, &self.holds[hold].dir)?;
        }
        let mut here: HashMap<usize, Vec<u32>> = HashMap::new();
        let mut unsure: HashMap<usize, Vec<u32>> = HashMap::new();
        for (job, hold, n, disk) in going {
            match self.move_one(&job, hold, n) {
                Ok(()) => {
                    self.count(disk);
                    here.entry(hold).or_default().push(n);
                }
                Err(Why::Stopped) => return Err(stopped(Why::Stopped)),
                Err(why) => {
                    self.leave(&job.file.place.shown, &why);
                    unsure.entry(hold).or_default().push(n);
                }
            }
        }
        for hold in used {
            go(self.watch, Step::Acted, &self.holds[hold].dir)?;
            let held = &mut self.holds[hold];
            held.note(here.remove(&hold).unwrap_or_default(), Record::Here)?;
            held.outcome(&unsure.remove(&hold).unwrap_or_default())?;
            held.flush()?;
            go(self.watch, Step::Settled, &self.holds[hold].dir)?;
        }
        Ok(())
    }

    fn is_held(&mut self, file: &PlanFile) -> bool {
        self.already.contains(&file.place.path) || self.holds.iter_mut().any(|h| h.has(file))
    }

    /// What a copy frees: a file's space comes with the last of its names.
    fn frees(&mut self, facts: &Facts, disk: u64) -> u64 {
        if facts.names < 2 {
            return disk;
        }
        let n = self.names.entry(facts.id).or_default();
        *n += 1;
        if *n == facts.names {
            disk
        } else {
            0
        }
    }

    fn count(&mut self, disk: u64) {
        self.report.moved += 1;
        self.report.bytes = self.report.bytes.saturating_add(disk);
    }

    /// Both are looked at right before, the copy moves, and the file that stays has
    /// to be there still.
    fn move_one(&self, job: &Job, hold: usize, n: u32) -> Result<(), Why> {
        let (nth, kept, facts) = self.witness(job)?;
        let held = &self.holds[hold];
        let (old, new) = held.places(&job.file).ok_or(Why::NoPath)?;
        if let Some(folder) = new.parent() {
            std::fs::create_dir_all(folder)?;
        }
        move_new(&old, &new, &facts, &held.outside(&old, n), self.watch)?;
        let why = match look_again(&job.group.keep[nth].seen.path) {
            Ok(now) if kept.unchanged(&now) => return Ok(()),
            // It went away with the copy: one file, seen at two paths.
            Err(Why::Gone) => Why::OneFileTwoPaths,
            _ => Why::KeptChanged,
        };
        move_new(&new, &old, &facts, &held.inside(n), self.watch)?;
        Err(why)
    }

    /// The number of the job's group in that holding folder.
    fn group_in(&mut self, hold: usize, job: &Job) -> Result<u32, PlanError> {
        if let Some((line, nth)) = self.last_group.get(&hold) {
            if *line == job.line {
                return Ok(*nth);
            }
        }
        let keep = job.group.keep.iter();
        let others = keep.clone().enumerate();
        let others = others.filter(|(_, k)| k.file.place.volume as usize != job.volume);
        let elsewhere = others.map(|(n, k)| Elsewhere {
            file: n as u32,
            volume: self.head.volumes[k.file.place.volume as usize].clone(),
        });
        let elsewhere = elsewhere.collect();
        let held = &mut self.holds[hold];
        let nth = held.groups();
        held.write(&Record::Group(GroupRecord {
            n: nth,
            size: job.group.size,
            hash: job.group.hash.clone(),
            keep: keep.map(|k| k.file.clone()).collect(),
            elsewhere,
        }))?;
        self.last_group.insert(hold, (job.line, nth));
        Ok(nth)
    }

    /// The holding folder for a copy; one for each drive.
    fn hold_for(&mut self, job: &Job) -> Result<Result<usize, Why>, PlanError> {
        let root = match self.root(job.volume as u32) {
            Ok(root) => root.clone(),
            Err(why) => return Ok(Err(why)),
        };
        let folder = job.copy.path.parent().unwrap_or(&root).to_path_buf();
        let top = top_of(&root, &folder);
        if let Some(known) = self.by_top.get(&top) {
            return Ok(known.clone());
        }
        if self.without.contains(&folder) {
            return Ok(Err(Why::NoHoldingFolder));
        }
        let plan = &self.head.id;
        let made = match &self.opts.held_in {
            Some(at) => {
                let own = std::fs::canonicalize(at).map_err(|e| failed(at.display(), e))?;
                let mut volumes = Volumes::default();
                let place = volumes.of(&own).map_err(|e| failed(at.display(), e))?;
                let own = volumes.all[0].1.join(place.1);
                if volumes.all[0].1 == root && top_of(&root, &own) == top {
                    make_in(&own, plan)
                } else {
                    Err(Why::OtherDrive)
                }
            }
            None => make_topmost(&top, &folder, plan),
        };
        let dir = match made {
            Ok(dir) => dir,
            Err(why) => {
                // Another folder of this drive may be one that can be written to.
                if why == Why::NoHoldingFolder && self.opts.held_in.is_none() {
                    self.without.insert(folder);
                } else {
                    self.by_top.insert(top, Err(why.clone()));
                }
                return Ok(Err(why));
            }
        };
        let made = now();
        let bad = |e: std::io::Error| failed(readable(&dir), e);
        let held = Held::take(&dir, &root, plan, made)?;
        // Noted before anything is in it, and while no other run can end in it and
        // take the note away.
        let note = note_of(&dir, plan, made).map_err(bad);
        if let Err(e) = note.and_then(|(note, _)| note.write(&self.opts.data)) {
            let _ = held.close(|| {});
            return Err(e);
        }
        held.take_room();
        self.holds.push(held);
        self.by_top.insert(top, Ok(self.holds.len() - 1));
        Ok(Ok(self.holds.len() - 1))
    }

    fn finish(mut self) -> Result<ApplyReport, PlanError> {
        for held in std::mem::take(&mut self.holds) {
            let dir = held.dir.clone();
            if held.contents.damaged > 0 {
                self.report.damaged.push(readable(&dir));
            }
            let unknown = strangers(&held.root, &dir, held.unknown(), None);
            self.report.left.extend(unknown);
            // Where nothing came into it, it goes.
            let gone = || forget(&dir, &self.head.id, &self.opts.data, false);
            if !held.close(gone)? {
                self.report.held.push(readable(&dir));
            }
        }
        Ok(self.report)
    }
}

/// A holding folder is gone: so is its note, or it says since when.
fn forget(dir: &Path, plan: &str, data: &Path, emptied: bool) {
    let shown = readable(dir);
    for note in notes(data) {
        if note.plan == plan && note.locate().is_ok_and(|(_, d)| readable(&d) == shown) {
            if emptied {
                let emptied = Some(now());
                let _ = Note { emptied, ..note }.write(data);
            } else {
                let _ = std::fs::remove_file(note.file(data));
            }
        }
    }
}

// ------------------------------- taking it back -------------------------------

/// Bring the files of a plan back to where they were: all of them, or those at or
/// below `only`. `which`: the plan's id, its file or its holding folder; nothing
/// where only one is held.
///
/// Something that lies at an old place by now is never replaced: that file stays
/// held, and is named. Folders that are gone are made again.
pub fn undo(
    which: Option<&str>,
    only: Option<&Path>,
    data: &Path,
    progress: &Progress,
) -> Result<UndoReport, PlanError> {
    undo_watched(which, only.map(Only::Below), data, progress, &unwatched)
}

/// [`undo`] for one file of the holding folder `folder`, as [`held_files`] has it.
pub fn undo_one(
    folder: &str,
    file: &HeldFile,
    data: &Path,
    progress: &Progress,
) -> Result<UndoReport, PlanError> {
    let only = Some(Only::File(file));
    undo_watched(Some(folder), only, data, progress, &unwatched)
}

/// What is to be brought back, where that is not all.
#[derive(Clone, Copy)]
pub(crate) enum Only<'a> {
    /// What was at this path, or below it.
    Below(&'a Path),
    File(&'a HeldFile),
}

pub(crate) fn undo_watched(
    which: Option<&str>,
    only: Option<Only<'_>>,
    data: &Path,
    progress: &Progress,
    watch: Watch<'_>,
) -> Result<UndoReport, PlanError> {
    let mut found = named(which, data)?;
    let emptied = found.iter().filter_map(|n| n.emptied).max();
    found.retain(|n| n.emptied.is_none());
    let mut ids: Vec<&str> = found.iter().map(|n| n.plan.as_str()).collect();
    ids.sort_unstable();
    ids.dedup();
    let plan = match (ids[..].first(), emptied) {
        (Some(_), _) if ids.len() > 1 => {
            let all = ids.join(", ");
            return Err(PlanError(format!(
                "several plans are held, name one: {all}"
            )));
        }
        (Some(id), _) => id.to_string(),
        (None, Some(when)) if which.is_some() => {
            let when = format_timestamp(when);
            let why = format!("was emptied on {when}: its files are gone for good");
            return Err(failed(which.unwrap_or_default(), why));
        }
        _ => {
            return Err(PlanError(
                "no plan is held: there is nothing to undo".into(),
            ))
        }
    };
    let one = match only {
        Some(Only::File(file)) => Some(file),
        _ => None,
    };
    let only = match only {
        Some(Only::Below(path)) => Some(own_place(path)?),
        _ => None,
    };
    let mut report = UndoReport {
        plan,
        ..UndoReport::default()
    };
    let (mut met, mut unreached) = (0, 0);
    for note in found {
        let there = note.locate().and_then(|(root, dir)| {
            let there = is_there(&dir)?;
            if there {
                trusted(&dir)?;
            }
            there.then_some((root, dir)).ok_or(Why::Gone)
        });
        let (root, dir) = match there {
            Ok(there) => there,
            Err(why) => {
                report.left.push(left(note.place.shown, &why));
                unreached += 1;
                continue;
            }
        };
        let mut held = Held::take(&dir, &root, &note.plan, note.made)?;
        let wanted = |held: &mut Held, n: u32| -> Result<bool, PlanError> {
            if let Some(file) = one {
                // The same number, and still the same file.
                if n != file.n {
                    return Ok(false);
                }
                let place = held.record(n)?.file.place;
                return Ok(old_path(&held.root, &place) == file.path);
            }
            let Some((own_root, below)) = &only else {
                return Ok(true);
            };
            let place = held.record(n)?.file.place.below();
            Ok(*own_root == held.root && place.is_some_and(|p| p.starts_with(below)))
        };
        // The last one first.
        let mut all = Vec::new();
        for n in (0..held.contents.files.len() as u32).rev() {
            let state = held.contents.files[n as usize].state;
            if matches!(state, State::Held | State::Lost) && wanted(&mut held, n)? {
                all.push((n, state));
            }
        }
        met += all.len();
        progress.enter(phase::HELD, all.len() as u64, 0);
        for (n, _) in all.iter().filter(|(_, s)| *s == State::Lost) {
            let shown = held.record(*n)?.file.place.shown;
            report.left.push(left(shown, &Why::Gone));
        }
        for (n, file, why) in held.unsettled()? {
            if wanted(&mut held, n)? {
                met += 1;
                report.left.push(left(file.place.shown, &why));
            }
        }
        all.retain(|(_, s)| *s == State::Held);
        for part in all.chunks(AT_ONCE) {
            if progress.cancelled() {
                report.cancelled = true;
                break;
            }
            let part: Vec<u32> = part.iter().map(|(n, _)| *n).collect();
            bring_back(&mut held, &part, &mut report, watch)?;
            let done = part.len() as u64;
            progress.files.fetch_add(done, Ordering::Relaxed);
        }
        let below = only
            .as_ref()
            .map(|(own, below)| (*own == held.root, &**below));
        if one.is_none() && below.is_none_or(|b| b.0) {
            let unknown = strangers(&root, &dir, held.unknown(), below.map(|b| b.1));
            met += unknown.len();
            report.left.extend(unknown);
        }
        if held.contents.damaged > 0 {
            report.damaged.push(readable(&dir));
        }
        let emptied = held.contents.any(State::Dropped);
        held.close(|| forget(&dir, &note.plan, data, emptied))?;
    }
    if met == 0 && unreached == 0 && (only.is_some() || one.is_some()) {
        return Err(PlanError("no file from there is held".into()));
    }
    Ok(report)
}

/// The volume a path lies on, and the path below; the file itself is gone.
fn own_place(path: &Path) -> Result<(PathBuf, PathBuf), PlanError> {
    let bad = |e: std::io::Error| failed(path.display(), e);
    let whole = std::path::absolute(path).map_err(bad)?;
    let there = whole.ancestors().find_map(|a| {
        let own = std::fs::canonicalize(a).ok()?;
        Some((own, whole.strip_prefix(a).ok()?.to_path_buf()))
    });
    let (own, rest) = there.ok_or_else(|| failed(path.display(), Why::Gone))?;
    // A file at its place counts as the place, not as a folder to ask.
    let (folder, rest) = if own.is_dir() {
        (own, rest)
    } else {
        let name = own.file_name().unwrap_or_default().into();
        (own.parent().unwrap_or(&own).to_path_buf(), name)
    };
    let mut volumes = Volumes::default();
    let (_, below) = volumes.of(&folder).map_err(bad)?;
    let below = if rest.as_os_str().is_empty() {
        below
    } else {
        below.join(rest)
    };
    Ok((volumes.all.swap_remove(0).1, below))
}

fn bring_back(
    held: &mut Held,
    files: &[u32],
    report: &mut UndoReport,
    watch: Watch<'_>,
) -> Result<(), PlanError> {
    held.write(&Record::Back(files.to_vec()))?;
    held.sync()?;
    go(watch, Step::Intended, &held.dir)?;
    let (mut home, mut unsure) = (Vec::new(), Vec::new());
    for &n in files {
        let file = held.record(n)?.file;
        match back(held, n, &file, watch) {
            Ok(()) => home.push(n),
            Err(Why::Stopped) => return Err(stopped(Why::Stopped)),
            Err(why) => {
                unsure.push(n);
                // The journal can be behind the disk: it may be back already.
                let there = held.places(&file).is_some_and(|(old, new)| {
                    let time = Some(file.modified).filter(|t| *t != 0);
                    let back = look(&old).is_ok_and(|now| now.as_found(now.length, time));
                    back && look(&new) == Err(Why::Gone)
                });
                if !there {
                    report.left.push(left(file.place.shown, &why));
                }
            }
        }
    }
    go(watch, Step::Acted, &held.dir)?;
    report.returned += home.len() as u64;
    held.note(home, Record::Home)?;
    held.outcome(&unsure)?;
    held.flush()?;
    go(watch, Step::Settled, &held.dir)
}

fn back(held: &Held, n: u32, file: &PlanFile, watch: Watch<'_>) -> Result<(), Why> {
    let (old, new) = held.places(file).ok_or(Why::NoPath)?;
    let facts = look(&new)?;
    if std::fs::symlink_metadata(&old).is_ok() {
        return Err(Why::PlaceTaken);
    }
    if behind_a_link(&held.root, &old) {
        return Err(Why::BehindALink);
    }
    if let Some(folder) = old.parent() {
        std::fs::create_dir_all(folder)?;
    }
    move_new(&new, &old, &facts, &held.inside(n), watch)
}

// ------------------------------- emptying it -------------------------------

/// Delete what is held for good: of the plan `which` names, or of all.
///
/// The file that stays is read whole once a group, then every held copy; only one
/// that is equal is deleted. What is not, or has no file left that is equal to it,
/// stays held and is named. A dry run counts by the journal, and reads none of them.
pub fn empty_held(
    which: Option<&str>,
    data: &Path,
    dry_run: bool,
    progress: &Progress,
) -> Result<EmptyReport, PlanError> {
    empty_watched(which, data, dry_run, progress, &unwatched)
}

pub(crate) fn empty_watched(
    which: Option<&str>,
    data: &Path,
    dry_run: bool,
    progress: &Progress,
    watch: Watch<'_>,
) -> Result<EmptyReport, PlanError> {
    let mut report = EmptyReport {
        dry_run,
        ..EmptyReport::default()
    };
    for note in named(which, data)?.iter().filter(|n| n.emptied.is_none()) {
        let there = note.locate();
        let (root, dir) = match there {
            Ok(there) => there,
            Err(why) => {
                report.left.push(left(note.place.shown.clone(), &why));
                continue;
            }
        };
        let there = is_there(&dir).and_then(|there| match there {
            true => peek_all(&dir),
            false => Err(Why::Gone),
        });
        let mut all = match there {
            Ok(all) => all,
            Err(why) => {
                // Somebody deleted it, if it is surely not there.
                if why == Why::Gone && !dry_run {
                    let _ = std::fs::remove_file(note.file(data));
                }
                report.left.push(left(readable(&dir), &why));
                continue;
            }
        };
        report.plans.push(note.plan.clone());
        if all.damaged {
            report.damaged.push(readable(&dir));
        }
        if dry_run {
            // What would stay, as far as the journal tells.
            all.files.retain(|f| {
                let why = match f {
                    f if f.state == State::Lost => Why::Gone,
                    f if !f.has_group => Why::NoKeptKnown,
                    _ => return true,
                };
                report.left.push(left(f.place.shown.clone(), &why));
                false
            });
            let unknown = strangers(&root, &dir, all.unknown, None);
            report.left.extend(unknown);
            let (files, bytes) = sums(&all.files);
            report.deleted += files;
            report.bytes = report.bytes.saturating_add(bytes);
            continue;
        }
        progress.enter(phase::HELD, sums(&all.files).0, 0);
        let mut held = Held::take(&dir, &root, &note.plan, note.made)?;
        delete(&mut held, &mut report, progress, watch)?;
        let unknown = strangers(&root, &dir, held.unknown(), None);
        report.left.extend(unknown);
        held.close(|| forget(&dir, &note.plan, data, true))?;
    }
    Ok(report)
}

fn delete(
    held: &mut Held,
    report: &mut EmptyReport,
    progress: &Progress,
    watch: Watch<'_>,
) -> Result<(), PlanError> {
    let of = |held: &Held, state| -> Vec<u32> {
        let all = held.contents.files.iter().enumerate();
        let all = all.filter(|(_, f)| f.state == state);
        all.map(|(n, _)| n as u32).collect()
    };
    // Nobody knows where these are: they are named once more, and forgotten.
    let lost = of(held, State::Lost);
    for n in &lost {
        let shown = held.record(*n)?.file.place.shown;
        report.left.push(left(shown, &Why::Gone));
    }
    held.note(lost, Record::Dropped)?;
    for (_, file, why) in held.unsettled()? {
        report.left.push(left(file.place.shown, &why));
    }
    let all = of(held, State::Held);
    let mut witness: Option<(u32, Result<Witness, Why>)> = None;
    // Where the drives of files that stay elsewhere are: asked once.
    let mut drives: Vec<(Volume, Result<PathBuf, Why>)> = Vec::new();
    for part in all.chunks(AT_ONCE) {
        if progress.cancelled() {
            report.cancelled = true;
            break;
        }
        held.write(&Record::Drop(part.to_vec()))?;
        held.sync()?;
        go(watch, Step::Intended, &held.dir)?;
        let (mut dropped, mut unsure) = (Vec::new(), Vec::new());
        for &n in part {
            let m = held.record(n)?;
            if witness.as_ref().is_none_or(|w| w.0 != m.group) {
                let kept = match held.group(m.group)? {
                    Some(group) => still_there(&held.root, &group, &mut drives, progress),
                    None => Err(Why::NoKeptKnown),
                };
                witness = Some((m.group, kept));
            }
            let kept = witness.as_ref().map(|w| &w.1);
            let done = match (kept, held.places(&m.file)) {
                (Some(Ok(kept)), Some((_, new))) => {
                    kept.destroy(&new, &held.inside(n), progress, watch)
                }
                (Some(Err(why)), _) => Err(why.clone()),
                _ => Err(Why::NoPath),
            };
            match done {
                Ok(freed) => {
                    report.deleted += 1;
                    report.bytes = report.bytes.saturating_add(freed);
                    dropped.push(n);
                }
                Err(Why::Stopped) => return Err(stopped(Why::Stopped)),
                Err(why) => {
                    report.left.push(left(m.file.place.shown, &why));
                    unsure.push(n);
                }
            }
            progress.files.fetch_add(1, Ordering::Relaxed);
        }
        go(watch, Step::Acted, &held.dir)?;
        held.note(dropped, Record::Dropped)?;
        held.outcome(&unsure)?;
        held.flush()?;
        go(watch, Step::Settled, &held.dir)?;
    }
    held.sync()
}

/// The first of the files that stayed whose content is still the group's. Where all
/// have another one by now, the first that can be read: the copy may have it too.
fn still_there(
    root: &Path,
    group: &GroupRecord,
    drives: &mut Vec<(Volume, Result<PathBuf, Why>)>,
    progress: &Progress,
) -> Result<Witness, Why> {
    let (mut first, mut other) = (None, None);
    for (nth, kept) in group.keep.iter().enumerate() {
        let elsewhere = group.elsewhere.iter().find(|e| e.file as usize == nth);
        let root = match elsewhere.map(|e| &e.volume) {
            None => root,
            Some(volume) => {
                if !drives.iter().any(|(v, _)| v == volume) {
                    let there = volume.locate().map_err(|_| Why::KeptDriveAway);
                    drives.push((volume.clone(), there));
                }
                let known = drives.iter().find(|(v, _)| v == volume);
                match known.map(|k| &k.1) {
                    Some(Ok(root)) => root,
                    _ => {
                        first = first.or(Some(Why::KeptDriveAway));
                        continue;
                    }
                }
            }
        };
        let read = match kept.seen(root) {
            Some(k) if behind_a_link(root, &k.path) => Err(Why::KeptBehindALink),
            Some(k) => Witness::read(&k.path, progress),
            None => Err(Why::NoPath),
        };
        match read {
            Ok(w) if w.hash() == group.hash => return Ok(w),
            Ok(w) => other = other.or(Some(w)),
            Err(why) => first = first.or(Some(why)),
        }
    }
    other.ok_or(first.unwrap_or(Why::KeptGone))
}

#[cfg(test)]
#[path = "held_tests.rs"]
mod tests;
