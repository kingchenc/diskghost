//! A clean-up plan to be looked at and chosen from, however large it is.
//!
//! The plan stays in its file: of each group only its place there is kept, and what
//! is shown is read when it is asked for. So a plan of a hundred thousand groups is
//! sorted, searched and sifted at once, and none of that searches the disk again.
//!
//! At first nothing is switched on. Files are switched on one by one, by group, by
//! folder or all together, and only what is on and shown goes: it is written to a
//! plan of its own ([`Preview::write`]) or dealt with there and then
//! ([`Preview::reclaim`]). The opened file is never changed.

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::fs::File;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::careful::Why;
use crate::drives::id_of;
use crate::held::left;
use crate::ignore::{IgnoreList, Ignoring};
use crate::original::named_as_copies;
use crate::plan::{
    failed, new_id, Keep, Place, Plan, PlanEnd, PlanError, PlanFile, PlanGroup, PlanHead, Stays,
    Writer,
};
use crate::volume::{label, path_now, readable, Volume};
use crate::{phase, reclaim_across, Left, Progress, ReclaimAction};

/// So many groups are read at once, where they lie close together.
const AT_ONCE: usize = 512;
/// So many groups that were looked at last are kept.
const REMEMBERED: usize = 128;

/// Which groups are shown, and in what order. Every part of it works on the plan as
/// it is: nothing is searched again.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Sift {
    /// Smaller files are left out.
    pub min_size: u64,
    /// Globs, by the rules of [`Options::exclude`](crate::Options::exclude).
    pub exclude: Vec<String>,
    /// So many folders deep, as [`Options::max_depth`](crate::Options::max_depth).
    pub max_depth: Option<usize>,
    /// The user's own list, as it is now.
    #[serde(skip)]
    pub ignore: IgnoreList,
    /// A part of the path of one of the files, large and small letters alike.
    pub text: String,
    /// One of the files has one of these endings.
    pub endings: Option<Endings>,
    /// Only groups whose files lie in the same folders as those of this one.
    pub folders_of: Option<u32>,
    /// Which file of a group stays, where that is not to be what the plan says. A
    /// folder whose files stay in the plan goes before it.
    pub keep: Option<Keep>,
    /// Whether copies on another drive than the file that stays can go, where that is
    /// not to be what the plan says.
    pub across_drives: Option<bool>,
    pub sort: Sort,
}

/// Endings of file names, without the dot and in small letters.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Endings {
    pub of: Vec<String>,
    /// Every other one than these.
    #[serde(default)]
    pub others: bool,
}

/// What comes first.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    /// The largest saving.
    #[default]
    Saves,
    /// The largest files.
    Size,
    /// The most files.
    Files,
}

/// What is shown after [`Preview::sift`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Sifted {
    pub groups: u64,
    pub files: u64,
    /// What comes free, at most, when all the plan proposes goes.
    pub saves: u64,
    /// How many [`Row`]s there are: one a group, one a file.
    pub rows: u64,
    /// How many groups the plan has.
    pub all: u64,
    /// How many files the ignore list left out, and the first of them.
    pub ignored: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ignored_like: Option<String>,
    /// How many files [`Sift::exclude`] and [`Sift::max_depth`] left out.
    pub excluded: u64,
    pub on: On,
    /// Another number once a drive has come, gone or got another letter: the paths
    /// that were shown are not those of now.
    pub drives: u64,
    /// The plan's volumes, as [`Row::File`] numbers them.
    pub volumes: Vec<OnVolume>,
}

/// A volume of a plan as it stands now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OnVolume {
    /// The [`Drive::id`](crate::Drive::id) it has where it is remembered.
    pub drive: Option<String>,
    /// Where it is mounted, or was.
    pub at: String,
    /// The name its user gave it, where it is there.
    pub label: String,
    pub away: bool,
}

/// What the user was shown and said yes to: [`Sifted::on`] and [`Sifted::drives`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct Asked {
    #[serde(flatten)]
    pub on: On,
    pub drives: u64,
}

/// What is switched on, of what is shown: that goes, and nothing else.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct On {
    pub groups: u64,
    pub files: u64,
    /// What comes free, at most.
    pub saves: u64,
}

/// One line of the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "row", rename_all = "snake_case")]
pub enum Row {
    Group {
        group: u32,
        size: u64,
        files: u32,
        saves: u64,
        /// How many of its files are on, and how many can be.
        on: u32,
        can: u32,
        on_saves: u64,
    },
    File {
        group: u32,
        /// Its number in the group.
        file: u32,
        path: String,
        kept: bool,
        on: bool,
        /// Why it cannot be switched on, or was not proposed.
        #[serde(skip_serializing_if = "Option::is_none")]
        stays: Option<Stays>,
        /// It cannot be switched on.
        locked: bool,
        /// Which of the plan's volumes it is on, and whether that is not there.
        volume: u32,
        away: bool,
        /// It has a name elsewhere, or takes no space: nothing comes free by it.
        frees_nothing: bool,
    },
}

/// What a click means, in numbers of the plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Which {
    /// Everything that is shown.
    All,
    Group {
        group: u32,
    },
    File {
        group: u32,
        file: u32,
    },
    /// The folder of that file with all below it; `up`: so many folders above.
    Folder {
        group: u32,
        file: u32,
        up: u32,
    },
}

/// Folders that have files in common.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FolderSet {
    pub dirs: Vec<String>,
    pub groups: u64,
    pub files: u64,
    pub saves: u64,
    /// One of the groups, for [`Sift::folders_of`].
    pub group: u32,
}

/// What came of [`Preview::write`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Written {
    #[serde(serialize_with = "crate::shown::path")]
    pub file: PathBuf,
    pub id: String,
    #[serde(flatten)]
    pub on: On,
}

/// What came of [`Preview::reclaim`].
#[derive(Debug, Clone, Default, Serialize)]
pub struct Reclaimed {
    pub removed: u64,
    pub bytes: u64,
    /// The copies left where they are.
    pub left: Vec<Left>,
    pub cancelled: bool,
}

/// Where a group is in the file.
struct Line {
    at: u64,
    len: u32,
    /// The number its first file has in the whole plan.
    first: u32,
}

/// One bit a file.
#[derive(Default)]
struct Bits(Vec<u64>);

impl Bits {
    fn new(n: u32) -> Bits {
        Bits(vec![0; (n as usize).div_ceil(64)])
    }
    fn has(&self, n: u32) -> bool {
        self.0[n as usize / 64] >> (n % 64) & 1 == 1
    }
    fn set(&mut self, n: u32, on: bool) {
        let bit = 1 << (n % 64);
        if on {
            self.0[n as usize / 64] |= bit;
        } else {
            self.0[n as usize / 64] &= !bit;
        }
    }
    fn clear(&mut self) {
        self.0.fill(0);
    }
    fn any(&self) -> bool {
        self.0.iter().any(|b| *b != 0)
    }
}

/// A group that is shown.
struct Shown {
    group: u32,
    files: u32,
    /// How many rows come before it.
    before: u64,
    size: u64,
    saves: u64,
    on: u32,
    on_saves: u64,
}

const NOT_SHOWN: u32 = u32::MAX;

/// See the [module](self).
pub struct Preview {
    pub head: PlanHead,
    /// Whether the plan has its last line. One without is what a search had found
    /// when it was broken off.
    pub whole: bool,
    lines: File,
    groups: Vec<Line>,
    files: u32,
    on: Bits,
    /// Files that are not at their place any more.
    gone: Bits,
    /// Those that a hard link replaced: they are there, and no copy.
    linked: Bits,
    /// Which file of a group stays, where that is not the plan's own choice.
    kept: HashMap<u32, u32>,
    /// Files in folders whose files are to stay, all of them: they are not proposed.
    stay: Bits,
    /// Where each volume of the plan is mounted now, when that was asked last.
    roots: Roots,
    /// How often one of them was found at another place.
    drives: u64,
    volumes: Vec<OnVolume>,
    rules: Rules,
    /// The user's Downloads folder, by its volume.
    downloads: Option<(u32, PathBuf)>,
    shown: Vec<Shown>,
    /// Where a group is in `shown`.
    nth: Vec<u32>,
    last: VecDeque<Arc<Looked>>,
}

/// [`Sift`], ready to be held against groups.
#[derive(Default)]
struct Rules {
    sift: Sift,
    ignore: Option<Ignoring>,
    exclude: Option<Ignoring>,
    /// The folders that were searched, where they are now and where they were.
    now: Vec<PathBuf>,
    then: Vec<PathBuf>,
    folders: Option<u64>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hidden {
    Gone,
    Ignored,
    Excluded,
}

/// What is known of folders that were met already.
type Folders = HashMap<PathBuf, Option<Hidden>>;

impl Rules {
    fn new(mut sift: Sift, head: &PlanHead, roots: &Roots) -> Rules {
        sift.text = sift.text.trim().to_lowercase();
        let ready = |list: &IgnoreList| (!list.is_empty()).then(|| Ignoring::new(list));
        Rules {
            ignore: ready(&sift.ignore),
            exclude: ready(&IgnoreList::of_patterns(&sift.exclude)),
            now: head.roots.iter().map(|r| now_at(roots, r)).collect(),
            then: head.roots.iter().map(|r| (&r.shown).into()).collect(),
            folders: None,
            sift,
        }
    }

    fn hides(&self, path: &Path, folders: &mut Folders) -> Option<Hidden> {
        if self.ignore.is_none() && self.exclude.is_none() && self.sift.max_depth.is_none() {
            return None;
        }
        let folder = path.parent().unwrap_or(path);
        let above = match folders.get(folder) {
            Some(known) => *known,
            None => {
                let hidden = self.by(|rules| rules.hides(&self.now, folder));
                let hidden = hidden.or_else(|| self.too_deep(folder).then_some(Hidden::Excluded));
                folders.insert(folder.to_path_buf(), hidden);
                hidden
            }
        };
        above.or_else(|| self.by(|rules| rules.names(path)))
    }

    /// Whether the ignore list has the path a file had when the plan was made: the
    /// list may be from that time too, and in doubt a file is left out.
    fn ignored_then(&self, path: &Path) -> bool {
        let ignore = self.ignore.as_ref();
        ignore.is_some_and(|rules| rules.hides(&self.then, path))
    }

    fn by(&self, hides: impl Fn(&Ignoring) -> bool) -> Option<Hidden> {
        let of = |rules: &Option<Ignoring>| rules.as_ref().is_some_and(&hides);
        if of(&self.ignore) {
            Some(Hidden::Ignored)
        } else {
            of(&self.exclude).then_some(Hidden::Excluded)
        }
    }

    /// Whether a walk that goes so deep does not list `folder`.
    fn too_deep(&self, folder: &Path) -> bool {
        let Some(most) = self.sift.max_depth else {
            return false;
        };
        let below = self.now.iter().filter_map(|r| folder.strip_prefix(r).ok());
        let depth = below.map(|b| b.components().count()).min();
        depth.is_some_and(|d| d > 0 && d >= most)
    }

    /// Whether a group is shown, once it is known what of it is.
    fn shows(&self, l: &Looked) -> bool {
        if l.size < self.sift.min_size || !l.has_copies() {
            return false;
        }
        let any = |fits: &dyn Fn(&str) -> bool| l.seen().any(|(_, f)| fits(&f.file.place.shown));
        let text = &self.sift.text;
        if !text.is_empty() && !any(&|p| p.to_lowercase().contains(text)) {
            return false;
        }
        if let Some(e) = &self.sift.endings {
            let fits = |p: &str| {
                let ending = Path::new(p).extension().unwrap_or_default();
                let ending = ending.to_string_lossy().to_lowercase();
                e.of.contains(&ending) != e.others
            };
            if !any(&fits) {
                return false;
            }
        }
        self.folders.is_none_or(|key| l.folders_key() == key)
    }
}

/// One file of a group as it stands now.
#[derive(Clone)]
struct Face {
    /// `shown` is the text of `now`.
    file: PlanFile,
    /// Where it is, or was, where its drive is not there.
    now: PathBuf,
    /// Files with one number are names of one file.
    copy: u32,
    hidden: Option<Hidden>,
    /// Its drive is not there.
    away: bool,
    /// It is another name of the file that stays, on another drive, or not there.
    locked: Option<Stays>,
    /// The plan proposes that it goes.
    proposed: bool,
    /// It is in a folder whose files are to stay.
    stay: bool,
    on: bool,
}

/// A group as it stands now.
#[derive(Clone)]
struct Looked {
    group: u32,
    /// The number its first file has in the whole plan.
    first: u32,
    size: u64,
    hash: String,
    files: Vec<Face>,
    /// How many of them the plan keeps.
    planned: usize,
    /// Which one stays; it means nothing where no file is shown.
    kept: usize,
    /// Copies on other drives can go too.
    across: bool,
}

fn folder_of(path: &str) -> &Path {
    let path = Path::new(path);
    path.parent().unwrap_or(path)
}

impl Looked {
    /// The files that are shown, with their numbers.
    fn seen(&self) -> impl Iterator<Item = (usize, &Face)> {
        let all = self.files.iter().enumerate();
        all.filter(|(_, f)| f.hidden.is_none())
    }

    /// Whether two files are left that are not one.
    fn has_copies(&self) -> bool {
        let mut copies = self.seen().map(|(_, f)| f.copy);
        copies.next().is_some_and(|c| copies.any(|o| o != c))
    }

    fn can(&self, i: usize) -> bool {
        let f = &self.files[i];
        i != self.kept && f.hidden.is_none() && f.locked.is_none()
    }

    /// What comes free when the files go of which `goes` says so: that of a file
    /// comes with the last of its names.
    fn frees(&self, goes: impl Fn(&Face) -> bool) -> u64 {
        let mut stays: HashSet<u32> = HashSet::new();
        let mut frees: HashMap<u32, u64> = HashMap::new();
        for (i, f) in self.files.iter().enumerate() {
            if self.can(i) && goes(f) {
                frees.insert(f.copy, f.file.frees.unwrap_or(self.size));
            } else if f.hidden != Some(Hidden::Gone) {
                stays.insert(f.copy);
            }
        }
        let free = frees.iter().filter(|(copy, _)| !stays.contains(copy));
        free.fold(0, |n, (_, f)| n.saturating_add(*f))
    }

    fn on(&self) -> impl Iterator<Item = (usize, &Face)> {
        self.seen().filter(|(i, f)| f.on && self.can(*i))
    }

    fn dirs(&self) -> BTreeSet<&Path> {
        let all = self.seen().map(|(_, f)| folder_of(&f.file.place.shown));
        all.collect()
    }

    fn folders_key(&self) -> u64 {
        let mut key = DefaultHasher::new();
        self.dirs().hash(&mut key);
        key.finish()
    }

    /// Set the file that stays, and what follows from it for the others.
    fn keeps(&mut self, kept: usize) {
        self.kept = kept;
        let planned = self.planned;
        let (copy, volume) = (self.files[kept].copy, self.files[kept].file.place.volume);
        let away = self.files[kept].away;
        for (i, f) in self.files.iter_mut().enumerate() {
            f.locked = if i == kept {
                None
            } else if away || f.away {
                // Nobody can look whether the other one is still there.
                Some(Stays::Away)
            } else if f.copy == copy {
                Some(Stays::SameFile)
            } else if f.file.place.volume != volume && !self.across {
                Some(Stays::OtherDrive)
            } else {
                None
            };
            let left = matches!(f.file.why, Some(Stays::KeepIn | Stays::Off));
            f.proposed = i != kept && f.locked.is_none() && !f.stay && !(i < planned && left);
        }
    }

    /// Switch files on or off; whether anything changed. One that is asked for by
    /// itself or with its folder may go, whatever was said of the folder before.
    fn turn(&mut self, which: &dyn Fn(&Face) -> bool, on: bool) -> bool {
        let mut changed = false;
        for i in 0..self.files.len() {
            if self.can(i) && which(&self.files[i]) && self.files[i].on != on {
                self.files[i].on = on;
                self.files[i].stay &= !on;
                changed = true;
            }
        }
        self.keeps(self.kept);
        changed
    }

    /// Let another file stay. Where that one was to go, the one that stayed goes in
    /// its place.
    fn keep(&mut self, kept: usize) -> bool {
        let new = &self.files[kept];
        if kept == self.kept || new.hidden.is_some() || new.away {
            return false;
        }
        let was = self.files[kept].on && self.can(kept);
        self.stays_instead(kept, was);
        true
    }

    /// `kept` stays now. `goes`: whether the one that stayed goes for it.
    fn stays_instead(&mut self, kept: usize, goes: bool) {
        let old = self.files[self.kept].copy;
        self.keeps(kept);
        for f in &mut self.files {
            if f.copy == old {
                f.on = goes && !f.stay;
            }
            f.on &= f.locked.is_none();
        }
        self.files[kept].on = false;
    }

    /// Let every file stay that is `inside` a folder; `best`: which of them stays
    /// for the group. The one that stayed outside goes only where one in there was
    /// to go. Whether another one stays for the group now; nothing where none of its
    /// files is in there.
    fn keep_all(
        &mut self,
        inside: &dyn Fn(&Face) -> bool,
        best: &dyn Fn(&Looked) -> Option<usize>,
    ) -> Option<bool> {
        let best = best(self)?;
        let was = self.on().any(|(_, f)| inside(f));
        for f in &mut self.files {
            if f.hidden.is_none() && inside(f) {
                (f.stay, f.on) = (true, false);
            }
        }
        let another = !inside(&self.files[self.kept]);
        if another {
            self.stays_instead(best, was);
        } else {
            self.keeps(self.kept);
        }
        Some(another)
    }

    /// Of each file that is shown its number in the whole plan, whether it is on, and
    /// whether it is in a folder whose files stay.
    fn switches(&self) -> Vec<(u32, bool, bool)> {
        let shown = self.seen();
        shown
            .map(|(i, f)| (self.first + i as u32, f.on, f.stay))
            .collect()
    }
}

/// What a pass over many groups changes in one of them.
struct Change {
    group: u32,
    switches: Vec<(u32, bool, bool)>,
    kept: Option<u32>,
    saves: u64,
    on: u32,
    on_saves: u64,
}

impl Change {
    fn of(l: &Looked, kept: bool) -> Change {
        Change {
            group: l.group,
            switches: l.switches(),
            kept: kept.then_some(l.kept as u32),
            saves: l.frees(|f| f.proposed),
            on: l.on().count() as u32,
            on_saves: l.frees(|f| f.on),
        }
    }
}

/// `buffer` full from that place of the file on, whoever else reads it.
fn read_at(file: &File, buffer: &mut [u8], at: u64) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::FileExt::read_exact_at(file, buffer, at)
    }
    #[cfg(windows)]
    {
        let mut done = 0;
        while done < buffer.len() {
            let rest = &mut buffer[done..];
            match std::os::windows::fs::FileExt::seek_read(file, rest, at + done as u64)? {
                0 => return Err(std::io::ErrorKind::UnexpectedEof.into()),
                n => done += n,
            }
        }
        Ok(())
    }
}

fn changed(why: impl std::fmt::Display) -> PlanError {
    failed("the plan was changed since it was opened", why)
}

impl Preview {
    /// Open the plan in `file`. `broken_off`: take one without its last line too.
    pub fn open(file: &Path, broken_off: bool) -> Result<Preview, PlanError> {
        let bad = |why: &dyn std::fmt::Display| failed(file.display(), why);
        let mut plan = Plan::open(file)?;
        let (mut groups, mut files, mut remove) = (Vec::new(), 0u32, 0u64);
        loop {
            let mut part = Vec::new();
            while part.len() < AT_ONCE {
                let at = plan.at()?;
                let Some(line) = plan.next_line()? else {
                    break;
                };
                part.push((at, line.to_string()));
            }
            if part.is_empty() {
                break;
            }
            let counted = part.par_iter().map(|(at, line)| {
                let g = serde_json::from_str::<PlanGroup>(line).map_err(|e| bad(&e))?;
                let len = u32::try_from(line.len()).map_err(|e| bad(&e))?;
                Ok((*at, len, g.keep.len(), g.remove.len()))
            });
            for counted in counted.collect::<Vec<_>>() {
                let (at, len, kept, gone) = counted?;
                if kept == 0 {
                    return Err(bad(&"has a group in which nothing stays"));
                }
                groups.push(Line {
                    at,
                    len,
                    first: files,
                });
                let more = u32::try_from(kept + gone).ok();
                files = more
                    .and_then(|n| files.checked_add(n))
                    .ok_or_else(|| bad(&"has too many files"))?;
                remove += gone as u64;
            }
        }
        if u32::try_from(groups.len()).is_err() {
            return Err(bad(&"has too many groups"));
        }
        let whole = match plan.end() {
            Some(e) if (e.groups, e.remove) == (groups.len() as u64, remove) => true,
            Some(_) => return Err(bad(&"its groups are not those it was closed with")),
            None if broken_off => false,
            None => {
                let why = "is not whole: it is still being written, or that was broken off";
                return Err(bad(&why));
            }
        };
        Ok(Preview {
            volumes: Vec::new(),
            roots: roots_of(&plan.head),
            drives: 0,
            stay: Bits::new(files),
            head: plan.head.clone(),
            whole,
            lines: File::open(file).map_err(|e| bad(&e))?,
            nth: vec![NOT_SHOWN; groups.len()],
            groups,
            files,
            on: Bits::new(files),
            gone: Bits::new(files),
            linked: Bits::new(files),
            kept: HashMap::new(),
            rules: Rules::default(),
            downloads: plan
                .head
                .downloads
                .as_ref()
                .and_then(|p| Some((p.volume, p.below()?))),
            shown: Vec::new(),
            last: VecDeque::new(),
        })
    }

    // ------------------------------- reading it -------------------------------

    fn look(&self, group: u32, line: &[u8], folders: &mut Folders) -> Result<Looked, PlanError> {
        let plan: PlanGroup = serde_json::from_slice(line).map_err(changed)?;
        let first = self.groups[group as usize].first;
        let next = self.groups.get(group as usize + 1);
        let next = next.map_or(self.files, |l| l.first);
        let planned = plan.keep.len();
        let all = plan.keep.into_iter().chain(plan.remove).enumerate();
        let files: Vec<Face> = all
            .map(|(i, mut file)| {
                let n = first + i as u32;
                // What is shown, sifted and asked about is the file that goes.
                let now = now_at(&self.roots, &file.place);
                let text = now.to_string_lossy().into_owned();
                let then = std::mem::replace(&mut file.place.shown, text);
                let hidden = if self.gone.has(n) || self.linked.has(n) {
                    Some(Hidden::Gone)
                } else if then != file.place.shown && self.rules.ignored_then(Path::new(&then)) {
                    Some(Hidden::Ignored)
                } else {
                    self.rules.hides(&now, folders)
                };
                let root = self.roots.get(file.place.volume as usize);
                Face {
                    away: root.is_none_or(Option::is_none),
                    copy: file.copy.unwrap_or(u32::MAX - i as u32),
                    hidden,
                    locked: None,
                    proposed: false,
                    stay: self.stay.has(n),
                    on: self.on.has(n),
                    now,
                    file,
                }
            })
            .collect();
        if planned == 0 || files.len() as u32 != next - first {
            return Err(changed("a group has other files"));
        }
        let mut l = Looked {
            group,
            first,
            size: plan.size,
            hash: plan.hash,
            files,
            planned,
            kept: 0,
            across: self.across(),
        };
        let own = self.kept.get(&group).map(|k| *k as usize);
        let own = own.or((!self.another_rule()).then_some(0));
        let own = own.filter(|i| l.files[*i].hidden.is_none() && !l.files[*i].away);
        let kept = own.or_else(|| self.best(&l, &|_| true));
        let kept = kept.or_else(|| Some(l.seen().next()?.0));
        l.keeps(kept.unwrap_or(0));
        Ok(l)
    }

    fn across(&self) -> bool {
        let own = self.head.across_drives;
        self.rules.sift.across_drives.unwrap_or(own)
    }

    fn keep_by(&self) -> Keep {
        self.rules.sift.keep.unwrap_or(self.head.keep)
    }

    /// Whether another file may stay than the one the plan chose.
    fn another_rule(&self) -> bool {
        self.keep_by() != self.head.keep
    }

    /// Which file stays of those that are shown, there and `inside`, as the plan would
    /// have chosen it.
    fn best(&self, l: &Looked, inside: &dyn Fn(&Face) -> bool) -> Option<usize> {
        let keep = self.keep_by();
        let name = |f: &Face| {
            let name = f.now.file_name().unwrap_or_default();
            name.to_string_lossy().into_owned()
        };
        let mut copied = match keep {
            Keep::Original => named_as_copies(&l.files.iter().map(name).collect::<Vec<_>>()),
            _ => Vec::new(),
        };
        copied.resize(l.files.len(), false);
        let rank = |(i, f): &(usize, &Face)| {
            let tier = match f.file.why {
                Some(Stays::KeepIn) => 0,
                Some(Stays::OtherDrive) if !self.another_rule() && !l.across => 2,
                _ => 1,
            };
            let place = &f.file.place;
            let downloaded = self.downloads.as_ref().is_some_and(|(volume, folder)| {
                *volume == place.volume && place.below().is_some_and(|b| b.starts_with(folder))
            });
            let time = f.file.modified;
            (
                tier,
                keep.rank(downloaded, copied[*i], time, place.shown.clone()),
            )
        };
        let all = l.seen().filter(|(_, f)| inside(f) && !f.away);
        Some(all.min_by_key(rank)?.0)
    }

    fn read(&self, group: u32) -> Result<Vec<u8>, PlanError> {
        let line = &self.groups[group as usize];
        let mut bytes = vec![0; line.len as usize];
        read_at(&self.lines, &mut bytes, line.at).map_err(changed)?;
        Ok(bytes)
    }

    /// One group, as it stands now.
    fn looked(&mut self, group: u32) -> Result<Arc<Looked>, PlanError> {
        if let Some(known) = self.last.iter().find(|l| l.group == group) {
            return Ok(known.clone());
        }
        if group as usize >= self.groups.len() {
            return Err(PlanError::new("the plan has no such group"));
        }
        let looked = self.look(group, &self.read(group)?, &mut Folders::new())?;
        let looked = Arc::new(looked);
        if self.last.len() == REMEMBERED {
            self.last.pop_front();
        }
        self.last.push_back(looked.clone());
        Ok(looked)
    }

    /// What `f` makes of each of `groups`, side by side; those of which it makes
    /// something.
    fn pass<T: Send>(
        &self,
        mut groups: Vec<u32>,
        f: impl Fn(Looked) -> Option<T> + Sync,
    ) -> Result<Vec<T>, PlanError> {
        groups.sort_unstable();
        let parts = groups.par_chunks(AT_ONCE).map(|part| {
            let mut out = Vec::new();
            let mut folders = Folders::new();
            let line = |g: u32| &self.groups[g as usize];
            let (from, last) = (line(part[0]).at, line(part[part.len() - 1]));
            let span = last.at + u64::from(last.len) - from;
            let sum: u64 = part.iter().map(|g| u64::from(line(*g).len)).sum();
            // In one piece where most of it is wanted.
            let block = if span <= sum.saturating_mul(4) {
                let mut block = vec![0; span as usize];
                read_at(&self.lines, &mut block, from).map_err(changed)?;
                Some(block)
            } else {
                None
            };
            for &g in part {
                let at = (line(g).at - from) as usize;
                let looked = match &block {
                    Some(b) => self.look(g, &b[at..at + line(g).len as usize], &mut folders)?,
                    None => self.look(g, &self.read(g)?, &mut folders)?,
                };
                out.extend(f(looked));
            }
            Ok(out)
        });
        let parts: Vec<Result<Vec<T>, PlanError>> = parts.collect();
        let mut out = Vec::new();
        for part in parts {
            out.extend(part?);
        }
        Ok(out)
    }

    // ------------------------------- what is shown -------------------------------

    /// The folders that were searched, by where they are now.
    pub fn searched(&self) -> Vec<String> {
        let all = self.head.roots.iter().map(|r| now_at(&self.roots, r));
        all.map(|r| r.to_string_lossy().into_owned()).collect()
    }

    /// Show what `sift` lets through. What is switched on stays so, and counts again
    /// once it is shown again.
    pub fn sift(&mut self, sift: Sift) -> Result<Sifted, PlanError> {
        let of = sift.folders_of;
        self.last.clear();
        self.look_at_drives();
        self.rules = Rules::new(sift, &self.head, &self.roots);
        if let Some(group) = of {
            self.rules.folders = Some(self.looked(group)?.folders_key());
        }
        self.sift_again()
    }

    /// [`Preview::sift`] as it was asked for last.
    fn sift_again(&mut self) -> Result<Sifted, PlanError> {
        self.last.clear();
        let mut sum = Sifted {
            all: self.groups.len() as u64,
            drives: self.drives,
            volumes: self.volumes.clone(),
            ..Sifted::default()
        };
        struct Part {
            ignored: u64,
            like: Option<String>,
            excluded: u64,
            shown: Option<Shown>,
        }
        let parts = self.pass((0..self.groups.len() as u32).collect(), |l| {
            if l.size < self.rules.sift.min_size {
                return None;
            }
            let hidden = |by| l.files.iter().filter(move |f| f.hidden == Some(by));
            let ignored = hidden(Hidden::Ignored);
            Some(Part {
                ignored: ignored.clone().count() as u64,
                like: ignored.map(|f| &f.file.place.shown).min().cloned(),
                excluded: hidden(Hidden::Excluded).count() as u64,
                shown: self.rules.shows(&l).then(|| Shown {
                    group: l.group,
                    files: l.seen().count() as u32,
                    before: 0,
                    size: l.size,
                    saves: l.frees(|f| f.proposed),
                    on: l.on().count() as u32,
                    on_saves: l.frees(|f| f.on),
                }),
            })
        })?;
        self.shown.clear();
        for part in parts {
            sum.ignored += part.ignored;
            sum.excluded += part.excluded;
            sum.ignored_like = match (sum.ignored_like, part.like) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
            self.shown.extend(part.shown);
        }
        let first = |s: &Shown| match self.rules.sift.sort {
            Sort::Saves => (s.saves, s.size),
            Sort::Size => (s.size, s.saves),
            Sort::Files => (u64::from(s.files), s.saves),
        };
        self.shown
            .par_sort_by_key(|s| (std::cmp::Reverse(first(s)), s.group));
        self.nth.fill(NOT_SHOWN);
        for (nth, s) in self.shown.iter_mut().enumerate() {
            s.before = sum.rows;
            self.nth[s.group as usize] = nth as u32;
            sum.rows += 1 + u64::from(s.files);
            sum.files += u64::from(s.files);
            sum.saves = sum.saves.saturating_add(s.saves);
        }
        sum.groups = self.shown.len() as u64;
        sum.on = self.on();
        Ok(sum)
    }

    /// What is switched on now.
    pub fn on(&self) -> On {
        let mut on = On::default();
        for s in self.shown.iter().filter(|s| s.on > 0) {
            on.groups += 1;
            on.files += u64::from(s.on);
            on.saves = on.saves.saturating_add(s.on_saves);
        }
        on
    }

    /// `n` lines of the list from line `from` on: also from the middle of a group.
    pub fn rows(&mut self, from: u64, n: usize) -> Result<Vec<Row>, PlanError> {
        let mut out = Vec::new();
        let mut nth = self.shown.partition_point(|s| s.before <= from);
        nth = nth.saturating_sub(1);
        let mut skip = from - self.shown.get(nth).map_or(from, |s| s.before);
        while out.len() < n && nth < self.shown.len() {
            let l = self.looked(self.shown[nth].group)?;
            let s = &self.shown[nth];
            if skip == 0 {
                out.push(Row::Group {
                    group: s.group,
                    size: s.size,
                    files: s.files,
                    saves: s.saves,
                    on: s.on,
                    can: (0..l.files.len()).filter(|i| l.can(*i)).count() as u32,
                    on_saves: s.on_saves,
                });
            }
            let files = l.seen().skip(skip.saturating_sub(1) as usize);
            for (i, f) in files.take(n - out.len()) {
                let kept = i == l.kept && !f.away;
                let left = if f.stay {
                    Some(Stays::KeepIn)
                } else {
                    f.file.why.filter(|_| !f.proposed)
                };
                let left = left.filter(|_| !kept).or(f.away.then_some(Stays::Away));
                out.push(Row::File {
                    group: s.group,
                    file: i as u32,
                    path: f.file.place.shown.clone(),
                    kept,
                    on: f.on && l.can(i),
                    stays: f.locked.or(left),
                    locked: f.locked.is_some() || f.away,
                    volume: f.file.place.volume,
                    away: f.away,
                    frees_nothing: f.file.frees == Some(0),
                });
            }
            skip = 0;
            nth += 1;
        }
        Ok(out)
    }

    /// Which folders have files in common, those that save the most first.
    pub fn folder_sets(&self, most: usize) -> Result<Vec<FolderSet>, PlanError> {
        let one = |l: Looked| {
            let shown = &self.shown[self.nth[l.group as usize] as usize];
            let dirs = l.dirs().into_iter();
            let set = FolderSet {
                dirs: dirs.map(|d| d.to_string_lossy().into_owned()).collect(),
                groups: 1,
                files: shown.files.into(),
                saves: shown.saves,
                group: l.group,
            };
            Some((l.folders_key(), set))
        };
        let mut sets: HashMap<u64, FolderSet> = HashMap::new();
        for (key, set) in self.pass(self.shown_groups(|_| true), one)? {
            match sets.get_mut(&key) {
                Some(known) => {
                    known.groups += 1;
                    known.files += set.files;
                    known.saves = known.saves.saturating_add(set.saves);
                }
                None => {
                    sets.insert(key, set);
                }
            }
        }
        let mut sets: Vec<FolderSet> = sets.into_values().collect();
        sets.sort_by(|a, b| (b.saves, &a.dirs).cmp(&(a.saves, &b.dirs)));
        sets.truncate(most);
        Ok(sets)
    }

    fn shown_groups(&self, which: impl Fn(&Shown) -> bool) -> Vec<u32> {
        let all = self.shown.iter().filter(|s| which(s));
        all.map(|s| s.group).collect()
    }

    // ------------------------------- choosing -------------------------------

    /// The path a click names: a file, or a folder above it.
    pub fn path(&mut self, group: u32, file: u32, up: Option<u32>) -> Result<PathBuf, PlanError> {
        let l = self.looked(group)?;
        let file = l.files.get(file as usize);
        let file = file.ok_or_else(|| PlanError::new("the group has no such file"))?;
        let path = match up {
            None => Some(&*file.now),
            Some(up) => file.now.ancestors().nth(up as usize + 1),
        };
        let path = path.ok_or_else(|| PlanError::new("there is no folder so far above"))?;
        Ok(path.to_path_buf())
    }

    /// Switch files on, so that they go, or off. All together and a group: what the
    /// plan proposes; a folder and a file: whatever can go at all. Nothing is ever
    /// on that stays, or is not shown.
    pub fn switch(&mut self, which: Which, on: bool) -> Result<On, PlanError> {
        if which == Which::All && !on {
            self.on.clear();
            self.last.clear();
            for s in &mut self.shown {
                (s.on, s.on_saves) = (0, 0);
            }
            return Ok(self.on());
        }
        let changes = match which {
            Which::All => self.pass(self.shown_groups(|_| true), |mut l| {
                let changed = l.turn(&|f| f.proposed, on);
                changed.then(|| Change::of(&l, false))
            })?,
            Which::Folder { group, file, up } => {
                let folder = self.path(group, file, Some(up))?;
                let below = |f: &Face| f.now.starts_with(&folder);
                self.pass(self.shown_groups(|_| true), |mut l| {
                    l.turn(&below, on).then(|| Change::of(&l, false))
                })?
            }
            Which::Group { group } | Which::File { group, .. } => {
                let mut l = Looked::clone(&*self.looked(group)?);
                if let Which::File { file, .. } = which {
                    let own = l.files.get(file as usize).map(|f| f.file.place.clone());
                    l.turn(&|f| own.as_ref() == Some(&f.file.place), on);
                } else {
                    let proposed = l.files.iter().any(|f| f.proposed && f.hidden.is_none());
                    l.turn(&|f| !on || !proposed || f.proposed, on);
                }
                vec![Change::of(&l, false)]
            }
        };
        Ok(self.take(changes))
    }

    /// Let another file of its group stay; with a folder, all that are in there.
    /// Where one of those was to go, the one that stayed goes instead.
    pub fn keep(&mut self, which: Which) -> Result<On, PlanError> {
        let changes = match which {
            Which::File { group, file } => {
                let mut l = Looked::clone(&*self.looked(group)?);
                let there = (file as usize) < l.files.len();
                let done = there && l.keep(file as usize);
                done.then(|| Change::of(&l, true)).into_iter().collect()
            }
            Which::Folder { group, file, up } => {
                let folder = self.path(group, file, Some(up))?;
                let below = |f: &Face| f.now.starts_with(&folder);
                let best = |l: &Looked| self.best(l, &below);
                self.pass(self.shown_groups(|_| true), |mut l| {
                    let another = l.keep_all(&below, &best)?;
                    Some(Change::of(&l, another))
                })?
            }
            Which::All | Which::Group { .. } => {
                return Err(PlanError::new("only a file or a folder can be kept"))
            }
        };
        Ok(self.take(changes))
    }

    /// Write down what changed. The order of the groups stays, also where one saves
    /// another sum now: nothing jumps away under a click.
    fn take(&mut self, changes: Vec<Change>) -> On {
        for c in changes {
            for (n, on, stay) in c.switches {
                self.on.set(n, on);
                self.stay.set(n, stay);
            }
            if let Some(kept) = c.kept {
                self.kept.insert(c.group, kept);
            }
            if let Some(s) = self.shown.get_mut(self.nth[c.group as usize] as usize) {
                (s.saves, s.on, s.on_saves) = (c.saves, c.on, c.on_saves);
            }
        }
        self.last.clear();
        self.on()
    }

    // ------------------------------- what is on goes -------------------------------

    /// Write what is switched on to a plan of its own, the largest saving first.
    /// `file` must not be there yet.
    pub fn write(&mut self, file: &Path) -> Result<Written, PlanError> {
        let mut groups: Vec<(u64, u32)> = Vec::new();
        groups.extend(
            self.shown
                .iter()
                .filter(|s| s.on > 0)
                .map(|s| (s.on_saves, s.group)),
        );
        if groups.is_empty() {
            return Err(PlanError::new("nothing is switched on"));
        }
        groups.sort_unstable_by_key(|(saves, g)| (std::cmp::Reverse(*saves), *g));
        let made = SystemTime::now().duration_since(UNIX_EPOCH);
        let made = made.unwrap_or_default();
        let head = PlanHead {
            id: new_id(made.as_secs(), made.subsec_nanos()),
            made: made.as_secs(),
            min_size: self.rules.sift.min_size.max(self.head.min_size),
            exclude: self.rules.sift.exclude.clone(),
            keep: self.keep_by(),
            across_drives: self.across(),
            ..self.head_now()
        };
        let mut out = Writer::new(file, 0)?;
        let done = (|| {
            out.line(&head)?;
            for (saves, group) in groups {
                let l = self.looked(group)?;
                out.group(&chosen(&l, saves))?;
            }
            out.close()
        })();
        match done {
            Ok(end) => Ok(Written {
                file: file.to_path_buf(),
                id: head.id,
                on: end.into(),
            }),
            // Half a plan is of no use to anybody.
            Err(e) => {
                drop(out);
                let _ = std::fs::remove_file(file);
                Err(e)
            }
        }
    }

    /// Delete what is switched on, put it into the trash, or replace it by hard
    /// links, each file only after the look that [`reclaim`](crate::reclaim) has.
    pub fn reclaim(
        &mut self,
        action: ReclaimAction,
        progress: &Progress,
    ) -> Result<Reclaimed, PlanError> {
        let mut report = Reclaimed::default();
        let groups = self.shown_groups(|s| s.on > 0);
        progress.enter(phase::HELD, self.on().files, 0);
        let roots: Vec<_> = self.head.volumes.iter().map(Volume::locate).collect();
        let same = |(now, shown): (&Result<PathBuf, Why>, &Option<PathBuf>)| {
            now.as_ref().ok() == shown.as_ref()
        };
        if !roots.iter().zip(&self.roots).all(same) {
            let why = "a drive has come, gone or got another letter: look at the plan again";
            return Err(PlanError::new(why));
        }
        for group in groups {
            let l = self.looked(group)?;
            let root = |f: &Face| match roots.get(f.file.place.volume as usize) {
                Some(Ok(root)) => Ok(root),
                Some(Err(why)) => Err(why.clone()),
                None => Err(Why::NoSuchVolume),
            };
            let kept = &l.files[l.kept];
            let kept = root(kept)
                .map_err(|_| Why::KeptDriveAway)
                .and_then(|root| Ok((root, kept.file.seen(root).ok_or(Why::NoPath)?)));
            for (i, f) in l.on() {
                if progress.cancelled() {
                    report.cancelled = true;
                    return Ok(report);
                }
                let mut leave = |why: &Why| {
                    report.left.push(left(f.file.place.shown.clone(), why));
                };
                let both = kept.clone().and_then(|kept| {
                    let root = root(f)?;
                    Ok((kept, root, f.file.seen(root).ok_or(Why::NoPath)?))
                });
                match both {
                    Ok(((kept_root, kept), root, copy)) => {
                        let copies = [copy];
                        let done =
                            reclaim_across(kept_root, root, &kept, &copies, l.size, action, false);
                        done.left.iter().for_each(|l| leave(&l.reason));
                        if done.removed > 0 {
                            report.removed += 1;
                            report.bytes = report.bytes.saturating_add(done.reclaimed);
                            if action == ReclaimAction::Hardlink {
                                self.linked.set(l.first + i as u32, true);
                            }
                        }
                    }
                    Err(why) => leave(&why),
                }
                progress.files.fetch_add(1, Ordering::Relaxed);
            }
        }
        Ok(report)
    }

    /// Look which of the files that are switched on are gone from their places by
    /// now: they are shown no more. Their paths, and what is shown then.
    pub fn settle(&mut self) -> Result<(Vec<PathBuf>, Sifted), PlanError> {
        self.look_at_drives();
        let gone = self.pass(self.shown_groups(|s| s.on > 0), |l| {
            let on = l.on().filter(|(_, f)| self.is_gone(f));
            let gone = on.map(|(i, f)| (l.first + i as u32, f.now.clone()));
            Some(gone.collect::<Vec<(u32, PathBuf)>>())
        })?;
        let mut paths = Vec::new();
        for (n, path) in gone.into_iter().flatten() {
            self.gone.set(n, true);
            self.on.set(n, false);
            paths.push(path);
        }
        Ok((paths, self.sift_again()?))
    }

    /// Show those again that were gone and are back at their places.
    pub fn look_for_returned(&mut self) -> Result<Sifted, PlanError> {
        if self.gone.any() {
            self.look_at_drives();
            let gone = |l: &Looked, i: usize| self.gone.has(l.first + i as u32);
            let some = |g: &u32| {
                let next = self.groups.get(*g as usize + 1);
                let next = next.map_or(self.files, |l| l.first);
                (self.groups[*g as usize].first..next).any(|n| self.gone.has(n))
            };
            let groups = (0..self.groups.len() as u32).filter(some).collect();
            let back = self.pass(groups, |l| {
                let all = l.files.iter().enumerate();
                let back = all.filter(|(i, f)| gone(&l, *i) && self.is_back(f));
                Some(back.map(|(i, _)| l.first + i as u32).collect::<Vec<_>>())
            })?;
            for n in back.into_iter().flatten() {
                self.gone.set(n, false);
            }
        }
        self.sift_again()
    }

    /// The plan's first line as it would be written today.
    fn head_now(&self) -> PlanHead {
        let mut head = self.head.clone();
        let folders = head.roots.iter_mut().chain(&mut head.keep_in);
        for place in folders.chain(&mut head.downloads) {
            let now = now_at(&self.roots, place);
            place.shown = now.to_string_lossy().into_owned();
        }
        for (volume, root) in head.volumes.iter_mut().zip(&self.roots) {
            if let Some(root) = root {
                volume.at = readable(root);
            }
        }
        head
    }

    /// The path the system has a file by, whatever its name is; nothing where its
    /// drive is not there.
    fn own_path(&self, f: &Face) -> Option<PathBuf> {
        let place = &f.file.place;
        let root = self.roots.get(place.volume as usize)?.as_ref()?;
        Some(root.join(place.below()?))
    }

    /// Ask where the drives are.
    fn look_at_drives(&mut self) {
        let now = roots_of(&self.head);
        if now != self.roots {
            self.roots = now;
            self.drives += 1;
        } else if !self.volumes.is_empty() {
            return;
        }
        let volumes = self.head.volumes.iter().zip(&self.roots);
        let one = |(v, root): (&Volume, &Option<PathBuf>)| OnVolume {
            drive: id_of(v),
            at: root.as_deref().map_or_else(|| v.at.clone(), readable),
            label: root.as_deref().map(label).unwrap_or_default(),
            away: root.is_none(),
        };
        self.volumes = volumes.map(one).collect();
    }

    /// Show what `sift` lets through, and say whether that is still what the user
    /// said yes to: as much is on, and every drive is where it was when that was
    /// shown.
    pub fn is_still(&mut self, sift: Sift, asked: &Asked) -> Result<bool, PlanError> {
        let now = self.sift(sift)?;
        Ok(now.on == asked.on && now.drives == asked.drives)
    }

    /// Whether a file is surely not at its place. Of one whose drive is not there
    /// nobody knows.
    fn is_gone(&self, f: &Face) -> bool {
        let none = |e: std::io::Error| e.kind() == std::io::ErrorKind::NotFound;
        let own = self.own_path(f).map(std::fs::symlink_metadata);
        own.is_some_and(|look| look.is_err_and(none))
    }

    fn is_back(&self, f: &Face) -> bool {
        let own = self.own_path(f).map(std::fs::symlink_metadata);
        own.is_some_and(|look| look.is_ok())
    }
}

/// Where each volume of a plan is mounted; nothing for one that is not there.
type Roots = Vec<Option<PathBuf>>;

fn roots_of(head: &PlanHead) -> Roots {
    let all = head.volumes.iter();
    all.map(|v| v.locate().ok()).collect()
}

/// Where a file or folder is now: its drive can have another letter. The path the
/// plan was made with, where the drive is not there.
fn now_at(roots: &Roots, place: &Place) -> PathBuf {
    let root = roots.get(place.volume as usize).and_then(Option::as_ref);
    let now = root.and_then(|root| Some(path_now(root, &place.below()?, &place.shown)));
    now.unwrap_or_else(|| PathBuf::from(&place.shown))
}

/// A group as it goes into a plan: what is on goes, everything else that is shown
/// stays.
fn chosen(l: &Looked, saves: u64) -> PlanGroup {
    let (mut keep, mut remove) = (Vec::new(), Vec::new());
    for (i, f) in l.seen() {
        let mut file = f.file.clone();
        if i == l.kept {
            file.why = None;
            keep.insert(0, file);
        } else if f.on && l.can(i) {
            file.why = None;
            remove.push(file);
        } else {
            let own = file.why.filter(|why| *why == Stays::KeepIn);
            let own = own.or(f.stay.then_some(Stays::KeepIn));
            file.why = f.locked.or(own).or(Some(Stays::Off));
            keep.push(file);
        }
    }
    PlanGroup {
        size: l.size,
        hash: l.hash.clone(),
        saves,
        keep,
        remove,
    }
}

impl From<PlanEnd> for On {
    fn from(end: PlanEnd) -> On {
        On {
            groups: end.groups,
            files: end.remove,
            saves: end.saves,
        }
    }
}

#[cfg(test)]
#[path = "preview_tests.rs"]
mod tests;
