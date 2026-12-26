//! Drives that are remembered: their files are known when they are not there.
//!
//! What a walk lists is written down as it goes ([`Recorder`]) and then kept by
//! volume, whatever letter or folder that is mounted at ([`crate::memory`] says how).
//! So a drive is known again when it comes back as another one, and a search can go
//! over all of them, those on the shelf too.
//!
//! A file is forgotten only where its folder was listed, whole, and it was not in
//! there. What a walk left out - by a pattern, by the ignore list, by its depth, or
//! because it was broken off - says nothing of what is there.

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs::File;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::bounds::as_shown;
use crate::careful::Why;
use crate::dupes::{id_now, replace_file, replace_with};
use crate::ignore::Rules;
use crate::memory::{
    self, add, bytes_of, get_facts, is_within, joined, key_of, path_of, put_facts, Beside, Memory,
    Past, Writer,
};
use crate::plan::{failed, Place, PlanError};
use crate::snapshot::{get_varint, put_varint};
use crate::volume::{plain, readable, Volume, Volumes};
use crate::walk::{is_held, Batch};
use crate::{HashCache, Options, Progress};

/// The form of what is written.
const FORM: u32 = 1;
const ABOUT: &str = "drive.json";
/// That a drive is there is written down again only after so many seconds.
const SEEN_AGAIN: u64 = 600;

/// The folder below the program's data that holds them.
fn all_in(data: &Path) -> PathBuf {
    data.join("drives")
}

fn now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |d| d.as_secs())
}

/// A folder that was read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReadFolder {
    pub path: String,
    /// When, in seconds since 1970.
    pub read: u64,
}

/// Whether a drive that is remembered is there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DriveState {
    Online,
    Offline,
    /// Two drives with one number are there, copies of each other: which of them is
    /// meant nobody can say, so neither is taken for it.
    TwoAlike,
}

/// Why what is remembered of a drive cannot be read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Unreadable {
    /// It is damaged, or a part of it is gone: only a new scan of the drive helps.
    /// Otherwise it may be whole, and is only not to be had now.
    pub damaged: bool,
    pub why: String,
}

impl Unreadable {
    pub(crate) fn of(e: &std::io::Error) -> Unreadable {
        let damaged = is_damage(e);
        let why = if damaged {
            memory::damaged().to_string()
        } else {
            format!("what is remembered of the drive cannot be read now: {e}")
        };
        Unreadable { damaged, why }
    }
}

/// A drive that is remembered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Drive {
    /// Its name here, for [`forget_drive`].
    pub id: String,
    /// The name its user gave it, where it has one.
    pub label: String,
    pub fs: String,
    pub size: u64,
    pub state: DriveState,
    /// Where it is mounted; where it was last, for one that is not there.
    pub at: String,
    /// When it was seen last, in seconds since 1970.
    pub last_seen: u64,
    /// How many files are remembered, each name of one counted.
    pub files: u64,
    /// What of it was read.
    pub folders: Vec<ReadFolder>,
    /// Why what is remembered of it cannot be read, where that is so. Where even that
    /// is missing which drive it is, only `id` is known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unreadable: Option<Unreadable>,
    #[serde(skip)]
    pub(crate) volume: Volume,
    /// Where it is, where it is there.
    #[serde(skip)]
    pub(crate) root: Option<PathBuf>,
    #[serde(skip)]
    pub(crate) dir: PathBuf,
    #[serde(skip)]
    pub(crate) read: Vec<Folder>,
}

impl Drive {
    /// The folder its files are shown in.
    pub(crate) fn shown_at(&self) -> PathBuf {
        let there = self.root.as_deref().map(plain);
        there.unwrap_or_else(|| PathBuf::from(&self.at))
    }

    pub(crate) fn memory(&self) -> Result<Memory, Unreadable> {
        match &self.unreadable {
            Some(why) => Err(why.clone()),
            None => Memory::open(&self.dir).map_err(|e| Unreadable::of(&e)),
        }
    }

    /// It turned out to be `unreadable`; that in words.
    pub(crate) fn cannot_be_read(&mut self, unreadable: Unreadable) -> String {
        let said = failed(self.name(), &unreadable.why).to_string();
        self.unreadable = Some(unreadable);
        said
    }

    /// For people: its own name, and where it is or was; its number where nobody knows.
    pub fn name(&self) -> String {
        match (self.label.as_str(), self.at.as_str()) {
            ("", "") => format!("drive {}", self.id),
            ("", at) => at.into(),
            (label, at) => format!("{label} ({at})"),
        }
    }

    /// One of which nobody can say more than that it is remembered in `dir`.
    fn unknown(id: String, dir: PathBuf, unreadable: Unreadable) -> Drive {
        Drive {
            id,
            label: String::new(),
            fs: String::new(),
            size: 0,
            state: DriveState::Offline,
            at: String::new(),
            last_seen: 0,
            files: 0,
            folders: Vec::new(),
            unreadable: Some(unreadable),
            volume: Volume {
                id: None,
                fs: String::new(),
                size: 0,
                at: String::new(),
            },
            root: None,
            dir,
            read: Vec::new(),
        }
    }
}

/// A folder of a drive that was read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Folder {
    #[serde(flatten)]
    pub(crate) place: Place,
    pub(crate) read: u64,
    /// How many files it had. 0.15.0 did not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) files: Option<u64>,
}

/// What is written of a drive beside its files.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct About {
    diskghost_drive: u32,
    volume: Volume,
    label: String,
    last_seen: u64,
    files: u64,
    folders: Vec<Folder>,
    /// What was there beside the large file when this was written. 0.15.0 did not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    more: Option<Beside>,
}

impl About {
    /// Nothing where there is none.
    fn read(dir: &Path) -> std::io::Result<Option<About>> {
        let text = match std::fs::read(dir.join(ABOUT)) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            text => text?,
        };
        let about: About = serde_json::from_slice(&text)?;
        if about.diskghost_drive == FORM {
            Ok(Some(about))
        } else {
            Err(memory::damaged())
        }
    }

    /// The same, and whether the files it speaks of can be read. Files alone are an
    /// error: nobody knows of which drive they are.
    fn with_files(dir: &Path) -> std::io::Result<Option<(About, std::io::Result<()>)>> {
        match About::read(dir)? {
            Some(about) => {
                let files = memory::look(dir, about.files, about.more.as_ref());
                Ok(Some((about, files)))
            }
            None if memory::is_any(dir)? => Err(memory::damaged()),
            None => Ok(None),
        }
    }

    fn write(&self, dir: &Path) -> std::io::Result<()> {
        let mut text = serde_json::to_vec_pretty(self)?;
        text.push(b'\n');
        replace_file(&dir.join(ABOUT), &text)
    }

    /// It is there now, mounted at `root`. Whether that is worth writing down.
    fn seen(&mut self, root: &Path) -> bool {
        let (at, now) = (readable(root), now());
        let news = self.volume.at != at || now.abs_diff(self.last_seen) >= SEEN_AGAIN;
        (self.volume.at, self.last_seen) = (at, now);
        news
    }
}

/// The folder for a volume: named by what it is known by.
fn dir_of(data: &Path, volume: &Volume) -> Option<PathBuf> {
    let id = volume.id.as_ref()?;
    // Of Windows' 32 bits the size is a part; elsewhere a drive can be made larger.
    let size = if cfg!(windows) { volume.size } else { 0 };
    let name = blake3::hash(format!("{id}\n{}\n{size}", volume.fs).as_bytes());
    Some(all_in(data).join(&name.to_hex()[..16]))
}

/// The [`Drive::id`] a volume has where it is remembered.
pub(crate) fn id_of(volume: &Volume) -> Option<String> {
    let dir = dir_of(Path::new(""), volume)?;
    Some(dir.file_name()?.to_string_lossy().into_owned())
}

/// How many files the folder `at` had when it was read last, or those in it that were:
/// as far as that is remembered in `data`.
#[cfg(any(windows, test))]
pub(crate) fn files_known(data: &Path, at: &Path) -> Option<u64> {
    let own = std::fs::canonicalize(at).ok()?;
    let mut volumes = Volumes::default();
    let (nth, below) = volumes.of(&own).ok()?;
    let about = About::read(&dir_of(data, &volumes.all[nth as usize].0)?).ok()??;
    let own = key_of(&below)?;
    let key = |f: &Folder| f.place.below().and_then(|b| key_of(&b)).unwrap_or_default();
    let read = about.folders.iter().map(|f| (key(f), f.files));
    let read: Vec<_> = read.filter(|(key, _)| is_within(key, &own)).collect();
    // One that was read by itself can lie in another one.
    let outermost = |key: &Vec<u8>| !read.iter().any(|(k, _)| k != key && is_within(key, k));
    let files = read.iter().filter(|(key, _)| outermost(key));
    files.filter_map(|(_, files)| *files).reduce(|a, b| a + b)
}

/// Do `f` while no other program writes what is remembered.
fn alone<T>(data: &Path, f: impl FnOnce() -> std::io::Result<T>) -> std::io::Result<T> {
    std::fs::create_dir_all(all_in(data))?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(all_in(data).join("lock"))?;
    fs4::FileExt::lock(&lock)?;
    let done = f();
    let _ = fs4::FileExt::unlock(&lock);
    done
}

/// The drives that are remembered: those that are there first, then by when they were
/// seen last. One of which nothing can be read is among them ([`Drive::unreadable`]).
pub fn remembered_drives(data: &Path) -> Vec<Drive> {
    let mut all = Vec::new();
    for entry in std::fs::read_dir(all_in(data))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
    {
        let dir = entry.path();
        let id = entry.file_name().to_string_lossy().into_owned();
        let mut found = About::with_files(&dir);
        if !matches!(found, Ok(None | Some((_, Ok(()))))) {
            // Or another program is just writing it: wait until it has.
            found = alone(data, || Ok(About::with_files(&dir))).unwrap_or(found);
        }
        let (mut about, files) = match found {
            Ok(Some(found)) => found,
            Ok(None) => continue,
            Err(e) => {
                all.push(Drive::unknown(id, dir, Unreadable::of(&e)));
                continue;
            }
        };
        let place = about.volume.locate();
        if let Ok(root) = &place {
            if about.seen(root) {
                // Of no harm where it fails: it is asked again the next time.
                let _ = alone(data, || match About::read(&dir)? {
                    Some(mut newest) => {
                        newest.seen(root);
                        newest.write(&dir)
                    }
                    None => Ok(()),
                });
            }
        }
        let state = match &place {
            Ok(_) => DriveState::Online,
            Err(Why::TwoVolumes) => DriveState::TwoAlike,
            Err(_) => DriveState::Offline,
        };
        let root = place.ok();
        let shown = root
            .as_deref()
            .map_or(PathBuf::from(&about.volume.at), plain);
        let folder = |f: &Folder| ReadFolder {
            path: match f.place.below() {
                Some(below) => as_shown(shown.join(below)).to_string_lossy().into_owned(),
                None => f.place.shown.clone(),
            },
            read: f.read,
        };
        all.push(Drive {
            id,
            label: about.label,
            fs: about.volume.fs.clone(),
            size: about.volume.size,
            state,
            at: about.volume.at.clone(),
            last_seen: about.last_seen,
            files: about.files,
            folders: about.folders.iter().map(folder).collect(),
            unreadable: files.err().map(|e| Unreadable::of(&e)),
            volume: about.volume,
            root,
            dir,
            read: about.folders,
        });
    }
    all.sort_by(|a, b| {
        let key = |d: &Drive| (d.state != DriveState::Online, u64::MAX - d.last_seen);
        (key(a), &a.at, &a.id).cmp(&(key(b), &b.at, &b.id))
    });
    all
}

/// Forget the drive of that [`Drive::id`]. Whether there was one.
pub fn forget_drive(data: &Path, id: &str) -> std::io::Result<bool> {
    if !remembered_drives(data).iter().any(|d| d.id == id) {
        return Ok(false);
    }
    let dir = all_in(data).join(id);
    alone(data, || {
        // This one first: what is stopped in between is damaged, and never older facts
        // that are taken for the newest.
        match std::fs::remove_file(dir.join(ABOUT)) {
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        memory::drop_all(&dir)?;
        // Not with all that is in it: what is not ours stays.
        let _ = std::fs::remove_dir(&dir);
        Ok(true)
    })
}

// ------------------------------- writing down -------------------------------

/// A folder that was listed.
#[derive(Debug)]
struct Listed {
    /// Its key below the folder that was walked.
    key: Vec<u8>,
    /// Nothing in it failed to be read.
    whole: bool,
    /// Its files by name: the name's length, the name, what [`put_facts`] writes.
    files: Vec<u8>,
}

/// Keep what the walks of an operation listed ([`Progress::record`]) in the program's
/// data folder, each drive by itself. `hashes`: what searches read of these files.
pub fn remember(
    progress: &Progress,
    data: &Path,
    hashes: Option<&HashCache>,
) -> Result<Vec<Kept>, PlanError> {
    let mut kept: Vec<Kept> = Vec::new();
    for recorder in progress.recorded() {
        for one in recorder.keep(data, hashes)? {
            if !kept.contains(&one) {
                kept.push(one);
            }
        }
    }
    Ok(kept)
}

/// What a walk listed.
#[derive(Debug)]
pub struct Recorder {
    root: PathBuf,
    opts: Options,
    /// The walk came to its end.
    whole: bool,
    read: u64,
    folders: Vec<Listed>,
    /// Folders that are there and were not listed.
    open: HashSet<Vec<u8>>,
    /// Links that were followed: what is behind them lies somewhere else.
    links: HashSet<Vec<u8>>,
}

/// What came of [`Recorder::keep`] on one drive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Kept {
    pub drive: String,
    /// The folder it is mounted on.
    pub at: String,
    /// Why nothing of it is remembered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not: Option<NotKept>,
}

/// Why a drive cannot be remembered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NotKept {
    /// It has nothing it is known by when it comes back: a network drive, a memory
    /// disk.
    NoNumber,
    /// Another drive with the same number is there.
    TwoAlike,
}

impl std::fmt::Display for NotKept {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            NotKept::NoNumber => "it has nothing it could be known by again",
            NotKept::TwoAlike => "two drives with the same number are there",
        })
    }
}

impl Recorder {
    /// For a walk of `root` with `opts`.
    pub(crate) fn new(root: &Path, opts: &Options) -> Recorder {
        Recorder {
            root: root.to_path_buf(),
            opts: opts.clone(),
            whole: false,
            read: now(),
            folders: Vec::new(),
            open: HashSet::new(),
            links: HashSet::new(),
        }
    }

    pub(crate) fn ended(self, whole: bool) -> Recorder {
        Recorder { whole, ..self }
    }

    fn key(&self, path: &Path) -> Option<Vec<u8>> {
        key_of(path.strip_prefix(&self.root).ok()?)
    }

    pub(crate) fn batch(&mut self, b: &Batch) {
        let files = b.files.iter().zip(&b.modified).zip(&b.known).enumerate();
        let files = files.filter(|(_, (_, known))| known.is_none_or(|k| !k.by_link));
        let files = files.filter_map(|(nth, ((f, modified), _))| {
            let number = *b.numbers.get(nth)?;
            let past = Past {
                length: f.logical_size,
                disk: f.size,
                modified: *modified,
                id: crate::names::numbered(0, number).map(|id| id.1),
                ..Past::default()
            };
            Some((f.path.file_name()?, past))
        });
        let links = b
            .links
            .iter()
            .filter_map(|l| self.key(l))
            .collect::<Vec<_>>();
        self.folder(&b.dir, b.skipped == 0, b.subdirs.iter(), files.collect());
        self.links.extend(links);
    }

    /// A folder was listed: whether all of it could be read, the folders in it, and
    /// its files.
    pub(crate) fn folder<'a>(
        &mut self,
        dir: &Path,
        whole: bool,
        folders: impl Iterator<Item = &'a PathBuf>,
        files: Vec<(&OsStr, Past)>,
    ) {
        let Some(key) = self.key(dir) else { return };
        let behind = |l: &Vec<u8>| is_within(&key, l);
        if !self.links.is_empty() && self.links.iter().any(behind) {
            return;
        }
        // The folder above names it, before this comes or after.
        let mut turn = |key: Vec<u8>| {
            if !self.open.remove(&key) {
                self.open.insert(key);
            }
        };
        if !key.is_empty() {
            turn(key.clone());
        }
        for name in folders.filter_map(|f| f.file_name()) {
            let mut own = Vec::new();
            bytes_of(name, &mut own);
            turn(joined(&key, &own));
        }
        let mut named: Vec<(Vec<u8>, Past)> = Vec::with_capacity(files.len());
        for (name, past) in files {
            let mut own = Vec::new();
            bytes_of(name, &mut own);
            named.push((own, past));
        }
        named.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        let mut out = Vec::new();
        for (name, past) in &named {
            put_varint(&mut out, name.len() as u64);
            out.extend_from_slice(name);
            put_facts(&mut out, past);
        }
        out.shrink_to_fit();
        self.folders.push(Listed {
            key,
            whole,
            files: out,
        });
    }

    /// Write to `file` what was listed, for [`Recorder::load`] in another program.
    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        replace_with(file, |file| {
            let out = std::io::BufWriter::with_capacity(1 << 18, file);
            let mut out = zstd::stream::write::Encoder::new(out, 3)?;
            out.include_checksum(true)?;
            let mut line = Vec::new();
            line.push(self.whole.into());
            put_varint(&mut line, self.read);
            put_varint(&mut line, self.folders.len() as u64);
            for f in &self.folders {
                put_text(&mut line, &f.key);
                line.push(f.whole.into());
                put_text(&mut line, &f.files);
                out.write_all(&line)?;
                line.clear();
            }
            put_varint(&mut line, self.open.len() as u64);
            for o in &self.open {
                put_text(&mut line, o);
            }
            out.write_all(&line)?;
            out.finish()?.flush()
        })
    }

    /// What another program listed of `root` with `opts`.
    pub fn load(file: &Path, root: &Path, opts: &Options) -> std::io::Result<Recorder> {
        let bad = || std::io::Error::from(std::io::ErrorKind::InvalidData);
        let mut r = BufReader::new(zstd::stream::read::Decoder::new(File::open(file)?)?);
        let mut whole = [0];
        r.read_exact(&mut whole)?;
        let mut own = Recorder::new(root, opts).ended(whole[0] == 1);
        own.read = get_varint(&mut r).map_err(|_| bad())?;
        for _ in 0..get_varint(&mut r).map_err(|_| bad())? {
            let key = get_text(&mut r)?;
            let mut whole = [0];
            r.read_exact(&mut whole)?;
            own.folders.push(Listed {
                key,
                whole: whole[0] == 1,
                files: get_text(&mut r)?,
            });
        }
        for _ in 0..get_varint(&mut r).map_err(|_| bad())? {
            own.open.insert(get_text(&mut r)?);
        }
        // Read to its end the checksum is held against it.
        match r.read(&mut [0])? {
            0 => Ok(own),
            _ => Err(bad()),
        }
    }

    /// See [`remember`].
    pub fn keep(self, data: &Path, hashes: Option<&HashCache>) -> Result<Vec<Kept>, PlanError> {
        let bad = |e: std::io::Error| failed("cannot remember what was read", e);
        let own = std::fs::canonicalize(&self.root).map_err(bad)?;
        let mut parts = self.parts(&own).map_err(bad)?;
        if let Some(hashes) = hashes {
            for part in &mut parts {
                part.take_hashes(hashes, &own);
            }
        }
        let rules = Rules::new(&self.root, &self.opts);
        if rules.root_ignored() {
            return Ok(Vec::new());
        }
        let mut kept = Vec::new();
        for part in parts {
            let volume = &part.volume;
            let not = match (&volume.id, volume.locate()) {
                (None, _) => Some(NotKept::NoNumber),
                (_, Err(Why::TwoVolumes)) => Some(NotKept::TwoAlike),
                _ => None,
            };
            let dir = dir_of(data, volume);
            if let (None, Some(dir)) = (not, &dir) {
                let write = || part.write(dir, &rules, self.opts.hide_held);
                alone(data, write).map_err(bad)?;
            }
            kept.push(Kept {
                drive: dir.map_or_else(String::new, |d| {
                    d.file_name().unwrap_or_default().to_string_lossy().into()
                }),
                at: volume.at.clone(),
                not,
            });
        }
        Ok(kept)
    }

    /// What was listed, by the volume it lies on.
    fn parts(&self, own: &Path) -> std::io::Result<Vec<Part<'_>>> {
        let mut volumes = Volumes::default();
        // Where another volume can begin. Asked only of those something was listed
        // of: one that hangs would hold this up.
        let mut points: HashMap<PathBuf, Option<(usize, usize)>> = HashMap::new();
        points.insert(own.to_path_buf(), None);
        if cfg!(unix) {
            let below = |p: &PathBuf| p.starts_with(own);
            let mounts = crate::mounts().into_iter().map(|m| m.point);
            points.extend(mounts.filter(below).map(|p| (p, None)));
            points.extend(crate::bounds::doors().filter(below).map(|p| (p, None)));
        }
        let mut parts: Vec<Part> = Vec::new();
        for (nth, f) in self.folders.iter().enumerate() {
            let point = if points.len() > 1 {
                let at = own.join(path_of(&f.key));
                let point = at.ancestors().find(|a| points.contains_key(*a));
                point.map(Path::to_path_buf)
            } else {
                None
            };
            let point = point.unwrap_or_else(|| own.to_path_buf());
            let (part, way) = match points.get(&point) {
                Some(Some(known)) => *known,
                _ => {
                    let (volume, below) = volumes.of(&point)?;
                    let (volume, below) = (volume as usize, key_of(&below).unwrap_or_default());
                    if parts.len() == volume {
                        let (facts, root) = &volumes.all[volume];
                        parts.push(Part::new(facts.clone(), root.clone(), self));
                    }
                    let walked = key_of(point.strip_prefix(own).unwrap_or(Path::new("")));
                    parts[volume].ways.push(Way {
                        volume: below,
                        walked: walked.unwrap_or_default(),
                    });
                    let known = (volume, parts[volume].ways.len() - 1);
                    points.insert(point, Some(known));
                    known
                }
            };
            let part = &mut parts[part];
            let way = &part.ways[way];
            let rest = f.key.strip_prefix(way.walked.as_slice()).unwrap_or(&f.key);
            let rest = rest.strip_prefix(&[0]).unwrap_or(rest);
            part.folders.push((joined(&way.volume, rest), nth));
        }
        for part in &mut parts {
            part.folders.sort_unstable();
            part.mark_several();
        }
        Ok(parts)
    }
}

fn put_text(out: &mut Vec<u8>, text: &[u8]) {
    put_varint(out, text.len() as u64);
    out.extend_from_slice(text);
}

fn get_text(r: &mut impl BufRead) -> std::io::Result<Vec<u8>> {
    let long = get_varint(r).map_err(|_| std::io::ErrorKind::InvalidData)?;
    let mut text = Vec::new();
    let read = r.take(long).read_to_end(&mut text)?;
    if read as u64 == long {
        Ok(text)
    } else {
        Err(std::io::ErrorKind::UnexpectedEof.into())
    }
}

/// The key of a folder on its volume, and below what was walked.
struct Way {
    volume: Vec<u8>,
    walked: Vec<u8>,
}

/// What was listed of one volume.
struct Part<'a> {
    volume: Volume,
    root: PathBuf,
    from: &'a Recorder,
    ways: Vec<Way>,
    /// The keys on the volume, sorted, with their numbers in the recorder.
    folders: Vec<(Vec<u8>, usize)>,
    /// The numbers of files that were met by several names.
    several: HashSet<u64>,
    /// What searches read, by folder and name: a file can be known by more than one
    /// path, and as it was before.
    hashes: HashMap<Vec<u8>, HashMap<Vec<u8>, Vec<Past>>>,
}

/// What a walk says of a file it did not list.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Silent {
    /// It was not where it looked, or could not look: nothing.
    Unknown,
    /// Its folder is gone.
    Gone,
    /// Its folder was listed, whole.
    NotThere,
}

impl<'a> Part<'a> {
    fn new(volume: Volume, root: PathBuf, from: &'a Recorder) -> Part<'a> {
        Part {
            volume,
            root,
            from,
            ways: Vec::new(),
            folders: Vec::new(),
            several: HashSet::new(),
            hashes: HashMap::new(),
        }
    }

    /// The number the file at that place has by its own word now.
    fn number(&self, folder: &[u8], name: &[u8]) -> Option<u64> {
        let (_, path) = self.walked(&joined(folder, name))?;
        Some(id_now(&path)?.1)
    }

    fn files(&self, nth: usize) -> Files<'_> {
        Files {
            rest: &self.from.folders[self.folders[nth].1].files,
        }
    }

    fn mark_several(&mut self) {
        let all = (0..self.folders.len()).flat_map(|n| self.files(n));
        let mut ids: Vec<u64> = all.filter_map(|(_, p)| p.id).collect();
        ids.sort_unstable();
        let twice = ids.windows(2).filter(|w| w[0] == w[1]).map(|w| w[0]);
        self.several = twice.collect();
    }

    /// The hashes that are known by the paths these files have now.
    /// `root`: the own path of what was walked.
    fn take_hashes(&mut self, hashes: &HashCache, root: &Path) {
        let roots = [plain(root), plain(&self.from.root)];
        hashes.each(|path, volume, past| {
            // Another drive had this letter then. Elsewhere a volume has no number that
            // lasts, and the file's own has to do.
            if cfg!(windows) && self.volume.id != Some(format!("{volume:08x}")) {
                return;
            }
            let path = plain(path);
            let below = |root: &PathBuf| {
                let below = path.strip_prefix(root).ok()?;
                Some((key_of(below.parent()?)?, below.file_name()?))
            };
            let Some((walked, name)) = roots.iter().find_map(below) else {
                return;
            };
            let ways = self.ways.iter().filter(|w| is_within(&walked, &w.walked));
            let Some(way) = ways.max_by_key(|w| w.walked.len()) else {
                return;
            };
            let rest = &walked[way.walked.len()..];
            let folder = joined(&way.volume, rest.strip_prefix(&[0]).unwrap_or(rest));
            let mut own = Vec::new();
            bytes_of(name, &mut own);
            let folder = self.hashes.entry(folder).or_default();
            folder.entry(own).or_default().push(past);
        });
    }

    /// A file as it was listed, with all that is known of it.
    fn facts(&self, folder: &[u8], name: &[u8], p: Past) -> Past {
        let own = Past {
            several: p.id.is_some_and(|id| self.several.contains(&id)),
            ..p
        };
        let read = self.hashes.get(folder).and_then(|f| f.get(name));
        let read = read.into_iter().flatten();
        read.fold(own, |own, read| {
            own.with_all_of(read, || self.number(folder, name))
        })
    }

    /// The path as it was walked.
    fn walked(&self, key: &[u8]) -> Option<(Vec<u8>, PathBuf)> {
        let ways = self.ways.iter().filter(|w| is_within(key, &w.volume));
        let way = ways.max_by_key(|w| w.volume.len())?;
        let rest = &key[way.volume.len()..];
        let rest = rest.strip_prefix(&[0]).unwrap_or(rest);
        let key = joined(&way.walked, rest);
        let path = self.from.root.join(path_of(&key));
        Some((key, path))
    }

    /// Whether the walk leaves this out where it meets it.
    fn hides(&self, rules: &Rules, hide_held: bool, path: &Path) -> bool {
        rules.excluded(path) || rules.hides(path) || hide_held && is_held(path)
    }

    fn silent(&self, folder: &[u8], rules: &Rules, hide_held: bool) -> Silent {
        let Some((walked, _)) = self.walked(folder).filter(|_| self.from.whole) else {
            return Silent::Unknown;
        };
        let listed = |key: &[u8]| {
            let nth = self
                .folders
                .binary_search_by(|(k, _)| k.as_slice().cmp(key));
            nth.ok().map(|n| &self.from.folders[self.folders[n].1])
        };
        if let Some(own) = listed(folder) {
            return if own.whole {
                Silent::NotThere
            } else {
                Silent::Unknown
            };
        }
        // The nearest one above that was listed: what does it say of the next?
        let mut below = folder;
        while let Some(end) = below.iter().rposition(|b| *b == 0).or(Some(0)) {
            let above = &below[..end];
            if let Some(own) = listed(above) {
                let Some(long) = walked.len().checked_sub(folder.len() - below.len()) else {
                    break;
                };
                let next = &walked[..long];
                let path = self.from.root.join(path_of(next));
                let there = self.from.open.contains(next);
                let left_out = there || !own.whole || self.hides(rules, hide_held, &path);
                return if left_out {
                    Silent::Unknown
                } else {
                    Silent::Gone
                };
            }
            if above.is_empty() {
                break;
            }
            below = above;
        }
        Silent::Unknown
    }

    /// Hold what was listed against what is kept in `dir`, and write down what is
    /// other.
    fn write(&self, dir: &Path, rules: &Rules, hide_held: bool) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let mut about = match About::with_files(dir) {
            Ok(Some((about, Ok(())))) => Some(about),
            Ok(None) => None,
            // What is only not to be had now is not thrown away.
            Ok(Some((_, Err(e)))) | Err(e) if !is_damage(&e) => return Err(e),
            _ => None,
        };
        // What it says was read is only true with the files, and theirs it is that
        // nobody knows without it.
        if about.is_none() {
            memory::drop_all(dir)?;
        }
        let news = match self.news(dir, rules, hide_held) {
            Err(e) if is_damage(&e) => {
                memory::drop_all(dir)?;
                about = None;
                self.news(dir, rules, hide_held)?
            }
            news => news?,
        };
        if news.any {
            add(dir, &news.piece)?;
        }
        let mut about = about.unwrap_or(About {
            diskghost_drive: FORM,
            volume: self.volume.clone(),
            label: String::new(),
            last_seen: 0,
            files: 0,
            folders: Vec::new(),
            more: None,
        });
        // Counted, and not reckoned from what was written here before: stopped after the
        // files and before this, that was another number.
        about.files = news.old + news.new - news.gone;
        if news.any || about.more.is_none() {
            about.more = Some(memory::beside(dir)?);
        }
        about.volume = self.volume.clone();
        about.label = crate::volume::label(&self.root);
        about.last_seen = now();
        // Of more than one way to a drive nobody knows which file came by which.
        let files = (self.ways.len() == 1).then_some(news.listed);
        for way in &self.ways {
            self.was_read(&mut about.folders, way, files);
        }
        about.write(dir)
    }

    /// A folder was read: those below it are a part of it.
    fn was_read(&self, folders: &mut Vec<Folder>, way: &Way, files: Option<u64>) {
        let key = |f: &Folder| f.place.below().and_then(|b| key_of(&b)).unwrap_or_default();
        if self.from.whole {
            folders.retain(|f| !is_within(&key(f), &way.volume));
        } else if folders.iter().any(|f| is_within(&way.volume, &key(f))) {
            return;
        }
        let below = path_of(&way.volume);
        let shown = readable(&as_shown(self.root.join(&below)));
        folders.push(Folder {
            place: Place::new(0, &below, shown),
            read: self.from.read,
            files,
        });
        folders.sort_by(|a, b| a.place.path.cmp(&b.place.path));
    }

    fn news(&self, dir: &Path, rules: &Rules, hide_held: bool) -> std::io::Result<News> {
        let mut old = Memory::open(dir)?;
        let mut news = News::new()?;
        let listed = std::cell::Cell::new(0);
        let new = (0..self.folders.len()).flat_map(|nth| {
            let folder = self.folders[nth].0.as_slice();
            let all = self.files(nth);
            all.map(move |(name, p)| (folder, name, self.facts(folder, name, p)))
        });
        let mut new = new.inspect(|_| listed.set(listed.get() + 1));
        let mut next = new.next();
        let mut last: Option<(Vec<u8>, Silent)> = None;
        while let Some((folder, name, was)) = old.next()? {
            news.old += 1;
            while let Some((f, n, p)) = next.filter(|(f, n, _)| (*f, *n) < (folder, name)) {
                news.put(f, n, &p)?;
                next = new.next();
            }
            if let Some((_, _, p)) = next.filter(|(f, n, _)| (*f, *n) == (folder, name)) {
                let p = p.with_all_of(&was, || self.number(folder, name));
                if p != was {
                    news.changed(folder, name, &p)?;
                }
                next = new.next();
                continue;
            }
            if last.as_ref().is_none_or(|(f, _)| f != folder) {
                last = Some((folder.to_vec(), self.silent(folder, rules, hide_held)));
            }
            let gone = match last.as_ref().map(|l| l.1) {
                Some(Silent::Gone) => true,
                Some(Silent::NotThere) => {
                    let path = self.walked(&joined(folder, name)).map(|w| w.1);
                    path.is_some_and(|p| !self.hides(rules, hide_held, &p))
                }
                _ => false,
            };
            if gone {
                news.gone(folder, name)?;
            }
        }
        while let Some((f, n, p)) = next {
            news.put(f, n, &p)?;
            next = new.next();
        }
        news.listed = listed.get();
        news.finish()
    }
}

/// The files [`Recorder::folder`] wrote down.
struct Files<'a> {
    rest: &'a [u8],
}

impl<'a> Iterator for Files<'a> {
    type Item = (&'a [u8], Past);
    fn next(&mut self) -> Option<(&'a [u8], Past)> {
        if self.rest.is_empty() {
            return None;
        }
        let long = get_varint(&mut self.rest).ok()? as usize;
        let (name, rest) = self.rest.split_at_checked(long)?;
        self.rest = rest;
        let (flags, rest) = self.rest.split_first()?;
        self.rest = rest;
        Some((name, get_facts(&mut self.rest, *flags).ok()?))
    }
}

/// Whether what is kept cannot be read: then it is learned anew. A disk that does not
/// answer is something else.
fn is_damage(e: &std::io::Error) -> bool {
    use std::io::ErrorKind::{InvalidData, Other, UnexpectedEof};
    matches!(e.kind(), InvalidData | UnexpectedEof | Other)
}

/// A piece in the making.
struct News {
    out: Writer<Vec<u8>>,
    piece: Vec<u8>,
    any: bool,
    /// How many files were known before; how many of them are gone, and how many new.
    old: u64,
    new: u64,
    gone: u64,
    /// How many were listed now.
    listed: u64,
}

impl News {
    fn new() -> std::io::Result<News> {
        Ok(News {
            out: Writer::new(Vec::new())?,
            piece: Vec::new(),
            any: false,
            old: 0,
            new: 0,
            gone: 0,
            listed: 0,
        })
    }
    fn put(&mut self, folder: &[u8], name: &[u8], p: &Past) -> std::io::Result<()> {
        self.new += 1;
        self.out.put(folder, name, Some(p))
    }
    fn changed(&mut self, folder: &[u8], name: &[u8], p: &Past) -> std::io::Result<()> {
        self.out.put(folder, name, Some(p))
    }
    fn gone(&mut self, folder: &[u8], name: &[u8]) -> std::io::Result<()> {
        self.gone += 1;
        self.out.put(folder, name, None)
    }
    fn finish(mut self) -> std::io::Result<News> {
        self.any = self.out.count > 0;
        let done = std::mem::replace(&mut self.out, Writer::new(Vec::new())?);
        self.piece = done.finish()?;
        Ok(self)
    }
}

/// Keep the hashes a search has read of files of `drive`: by folder and name, sorted,
/// each with the number of the file it was read from. Only where what is remembered
/// has that length and time.
pub(crate) fn learn(
    data: &Path,
    drive: &Drive,
    read: &[(Vec<u8>, Vec<u8>, Past)],
) -> std::io::Result<()> {
    if read.is_empty() {
        return Ok(());
    }
    alone(data, || {
        let mut about = match About::with_files(&drive.dir) {
            Ok(Some((about, Ok(())))) => about,
            Ok(Some((_, Err(e)))) | Err(e) if !is_damage(&e) => return Err(e),
            // Forgotten in between, or damaged: a search has said that.
            _ => return Ok(()),
        };
        let mut old = Memory::open(&drive.dir)?;
        let mut news = News::new()?;
        let mut read = read.iter().peekable();
        while let Some((folder, name, was)) = old.next()? {
            let at = (folder, name);
            while read
                .next_if(|(f, n, _)| (f.as_slice(), n.as_slice()) < at)
                .is_some()
            {}
            if let Some((_, _, p)) = read.next_if(|(f, n, _)| (f.as_slice(), n.as_slice()) == at) {
                let now = if was.looks_like(p) && p.id.is_some() {
                    Past {
                        id: p.id,
                        ends: p.ends,
                        whole: p.whole,
                        ..was
                    }
                } else {
                    was
                };
                if now != was {
                    news.changed(folder, name, &now)?;
                }
            }
            if read.peek().is_none() {
                break;
            }
        }
        drop(old);
        let news = news.finish()?;
        if news.any {
            add(&drive.dir, &news.piece)?;
            about.more = Some(memory::beside(&drive.dir)?);
            about.write(&drive.dir)?;
        }
        Ok(())
    })
}

#[cfg(test)]
#[path = "drives_tests.rs"]
pub(crate) mod tests;
