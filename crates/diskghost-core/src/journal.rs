//! The journal of a holding folder: what was moved into it from where.
//!
//! It lies in the folder itself, so that a drive takes it along, and says all that
//! is needed without the plan: of each group the files that stay, of each copy its
//! old place. One JSON object a line, only ever added to. Each has a sum of its own
//! content, and files and groups are named by numbers that are written down: so a
//! line that was damaged is known as such, and leaves the others what they are. What
//! lies in the folder and no line knows is named, never deleted.
//!
//! Before anything is moved, brought back or deleted the intent is written and
//! brought to the disk, some hundred at once; after it, what came of them. When a
//! run ends in between, the next one looks at both places of each file whose
//! intent has no outcome: the disk says what happened, not the journal.

use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[cfg(unix)]
use crate::careful;
use crate::careful::{is_at, look, Facts, Why};
use crate::owner::trusted;
use crate::plan::{failed, Place, PlanError, PlanFile};
use crate::volume::Volume;

/// Of a holding folder of one plan.
pub(crate) const JOURNAL: &str = "journal.jsonl";
const LOCK: &str = "lock";
pub(crate) const FILES: &str = "files";
/// Where a file has a name for a moment that no other file has.
const ASIDE: &str = "aside";
/// Room for the journal, taken while there is some: without it nothing could be
/// deleted, nor brought back, on a drive that is full.
const ROOM: &str = "room";
/// So much is taken, or less where that is too much. A line for 256 files in a row
/// takes some forty bytes.
const ROOM_SIZES: [usize; 4] = [256 << 10, 64 << 10, 16 << 10, 4 << 10];

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Record {
    /// The first line.
    Held {
        form: u32,
        plan: String,
        made: u64,
        /// The folder had files already: the journal that knew them is lost.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        again: bool,
    },
    Group(GroupRecord),
    /// A copy is to be moved here.
    Move(MoveRecord),
    /// They are here - also what could not be brought back or deleted.
    Here(#[serde(with = "runs")] Vec<u32>),
    /// They are to be brought back.
    Back(#[serde(with = "runs")] Vec<u32>),
    /// They are at their old place, again or still.
    Home(#[serde(with = "runs")] Vec<u32>),
    /// They are to be deleted.
    Drop(#[serde(with = "runs")] Vec<u32>),
    /// They are gone for good.
    Dropped(#[serde(with = "runs")] Vec<u32>),
    /// They are at neither place.
    Lost(#[serde(with = "runs")] Vec<u32>),
}

/// Whether `dir` is the holding folder of a plan and there is something of it: a
/// journal or, where that was lost, files. An error where that cannot be seen.
pub(crate) fn is_there(dir: &Path) -> Result<bool, Why> {
    match look(&dir.join(JOURNAL)) {
        Ok(_) => Ok(true),
        Err(why) if why.is_not_there() => {
            // Any other folder can have one called `files`.
            let ours = dir.parent().is_some_and(crate::walk::is_held);
            Ok(ours && !unknown(dir, |_| false, |_| false).is_empty())
        }
        Err(why) => Err(why),
    }
}

/// Numbers of files, written as text with its runs in short: `0-255,300`. A drive
/// that is full has little room for a journal.
mod runs {
    use serde::{de::Error, Deserialize, Deserializer, Serializer};
    use std::fmt::Write;

    pub(super) fn serialize<S: Serializer>(all: &[u32], s: S) -> Result<S::Ok, S::Error> {
        let mut out = String::new();
        let mut rest = all;
        while let Some(&first) = rest.first() {
            let next = |by: i64| {
                let run = rest.iter().zip(0i64..);
                run.take_while(|(n, i)| i64::from(**n) == i64::from(first) + i * by)
                    .count()
            };
            // Undo counts down.
            let n = next(1).max(next(-1));
            let comma = if out.is_empty() { "" } else { "," };
            let _ = match n {
                1 => write!(out, "{comma}{first}"),
                n => write!(out, "{comma}{first}-{}", rest[n - 1]),
            };
            rest = &rest[n..];
        }
        s.serialize_str(&out)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u32>, D::Error> {
        /// More than any line names: a journal can be damaged.
        const MOST: usize = 1 << 20;
        let text = std::borrow::Cow::<str>::deserialize(d)?;
        let number = |n: &str| n.parse::<u32>().map_err(D::Error::custom);
        let mut out = Vec::new();
        for run in text.split(',').filter(|r| !r.is_empty()) {
            let (from, to) = run.split_once('-').unwrap_or((run, run));
            let (from, to) = (number(from)?, number(to)?);
            if out.len() + from.abs_diff(to) as usize >= MOST {
                return Err(D::Error::custom("too many files"));
            }
            if from <= to {
                out.extend(from..=to);
            } else {
                out.extend((to..=from).rev());
            }
        }
        Ok(out)
    }
}

/// The files that stay while a group's copies are here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct GroupRecord {
    /// Its number, from 0 on.
    pub(crate) n: u32,
    pub(crate) size: u64,
    pub(crate) hash: String,
    pub(crate) keep: Vec<PlanFile>,
    /// The drives of those that stay on another one than this folder's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) elsewhere: Vec<Elsewhere>,
}

/// The drive of one of a group's files that stay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Elsewhere {
    /// Its number among them.
    pub(crate) file: u32,
    pub(crate) volume: Volume,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MoveRecord {
    /// The file's number, from 0 on: [`Held::intend`] gives it.
    pub(crate) n: u32,
    pub(crate) group: u32,
    /// The space that comes free with it.
    pub(crate) disk: u64,
    #[serde(flatten)]
    pub(crate) file: PlanFile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum State {
    /// Intents without an outcome.
    Moving,
    Returning,
    Dropping,
    /// It is here.
    Held,
    /// At its old place: never moved, or brought back.
    Home,
    Dropped,
    Lost,
    /// Its line in the journal is damaged: only its number is known.
    Missing,
}

/// What a line begins with: the sum of what comes after it.
const SUM: &[u8] = b"{\"sum\":\"";

fn sum(rest: &[u8]) -> String {
    blake3::hash(rest).to_hex()[..8].to_string()
}

/// Put `record` as a line at the end of `out`.
fn put_line(out: &mut Vec<u8>, record: &Record) -> serde_json::Result<()> {
    let text = serde_json::to_vec(record)?;
    let rest = &text[1..];
    out.extend_from_slice(SUM);
    out.extend_from_slice(sum(rest).as_bytes());
    out.extend_from_slice(b"\",");
    out.extend_from_slice(rest);
    out.push(b'\n');
    Ok(())
}

/// The record of a line; nothing where it is not as it was written.
fn read_line(line: &[u8]) -> Option<Record> {
    let line = line.strip_suffix(b"\n")?.strip_prefix(SUM)?;
    let (own, rest) = line.split_at_checked(8)?;
    let rest = rest.strip_prefix(b"\",")?;
    if own != sum(rest).as_bytes() {
        return None;
    }
    serde_json::from_slice(&[b"{", rest].concat()).ok()
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Entry {
    /// Where its record is in the journal.
    at: u64,
    pub(crate) state: State,
}

/// What a journal says.
#[derive(Default)]
pub(crate) struct Contents {
    pub(crate) plan: String,
    pub(crate) made: u64,
    pub(crate) files: Vec<Entry>,
    /// Where each one's record is; nothing where that is damaged.
    groups: Vec<Option<u64>>,
    /// Lines that are not as they were written.
    pub(crate) damaged: u64,
    /// The end of the last whole line.
    end: u64,
}

impl Contents {
    pub(crate) fn read(journal: &File) -> std::io::Result<Contents> {
        let mut c = Contents::default();
        let mut lines = BufReader::with_capacity(1 << 16, journal);
        lines.seek(SeekFrom::Start(0))?;
        let mut line = Vec::new();
        loop {
            line.clear();
            lines.read_until(b'\n', &mut line)?;
            if line.last() != Some(&b'\n') {
                return Ok(c);
            }
            match read_line(&line).filter(|r| r.fits(c.end)) {
                Some(record) => c.add(c.end, &record),
                None => c.damaged += 1,
            }
            c.end += line.len() as u64;
        }
    }

    fn add(&mut self, at: u64, record: &Record) {
        let (all, state) = match record {
            Record::Held {
                plan, made, again, ..
            } => {
                (self.plan, self.made) = (plan.clone(), *made);
                self.damaged += u64::from(*again);
                return;
            }
            Record::Group(g) => {
                self.know(None, Some(g.n));
                self.groups[g.n as usize] = Some(at);
                return;
            }
            Record::Move(m) => {
                self.know(Some(m.n), Some(m.group));
                let state = State::Moving;
                self.files[m.n as usize] = Entry { at, state };
                return;
            }
            Record::Here(all) => (all, State::Held),
            Record::Home(all) => (all, State::Home),
            Record::Back(all) => (all, State::Returning),
            Record::Drop(all) => (all, State::Dropping),
            Record::Dropped(all) => (all, State::Dropped),
            Record::Lost(all) => (all, State::Lost),
        };
        self.know(all.iter().max().copied(), None);
        for n in all {
            let file = &mut self.files[*n as usize];
            if file.state != State::Missing {
                file.state = state;
            }
        }
    }

    /// There are files and groups up to these numbers, whether their own lines can
    /// be read or not: none of them is given to another one.
    fn know(&mut self, file: Option<u32>, group: Option<u32>) {
        let missing = Entry {
            at: 0,
            state: State::Missing,
        };
        let files = file.map_or(0, |n| n as usize + 1);
        self.files.resize(files.max(self.files.len()), missing);
        let groups = group.map_or(0, |n| n as usize + 1);
        self.groups.resize(groups.max(self.groups.len()), None);
    }

    /// Whether the file `n` may be in the folder.
    fn waits(&self, n: u32) -> bool {
        let gone = [State::Home, State::Dropped, State::Missing];
        let file = self.files.get(n as usize);
        file.is_some_and(|f| !gone.contains(&f.state))
    }

    pub(crate) fn any(&self, state: State) -> bool {
        self.files.iter().any(|f| f.state == state)
    }
}

/// A line of the journal by its place.
fn record_at(mut journal: &File, at: u64) -> std::io::Result<Record> {
    journal.seek(SeekFrom::Start(at))?;
    let mut line = Vec::new();
    BufReader::with_capacity(2048, journal).read_until(b'\n', &mut line)?;
    read_line(&line).ok_or_else(|| std::io::ErrorKind::InvalidData.into())
}

impl Record {
    /// Whether its numbers can be true for a line that begins at `at`: each file
    /// and group before took one, of more bytes than this.
    fn fits(&self, at: u64) -> bool {
        const LEAST: u64 = 16;
        let most = match self {
            Record::Held { .. } => None,
            Record::Group(g) => Some(g.n),
            Record::Move(m) => Some(m.n.max(m.group)),
            Record::Here(all)
            | Record::Home(all)
            | Record::Back(all)
            | Record::Drop(all)
            | Record::Dropped(all)
            | Record::Lost(all) => all.iter().max().copied(),
        };
        most.is_none_or(|n| u64::from(n) * LEAST <= at)
    }
}

pub(crate) fn move_at(journal: &File, entry: &Entry) -> std::io::Result<MoveRecord> {
    match record_at(journal, entry.at)? {
        Record::Move(m) => Ok(m),
        _ => Err(std::io::ErrorKind::InvalidData.into()),
    }
}

/// The holding folder of one plan on one volume, while this program works in it.
pub(crate) struct Held {
    /// `.diskghost-held/<plan>`.
    pub(crate) dir: PathBuf,
    /// The root of the volume.
    pub(crate) root: PathBuf,
    pub(crate) contents: Contents,
    journal: File,
    /// What is to be written next.
    pending: Vec<u8>,
    /// What was written and may not be on the disk yet: the end of the journal.
    unsure: Vec<u8>,
    by_place: HashMap<u64, u32>,
    lock: Lock,
}

/// The locked file. A program that is started while it is held has the file open too
/// for a moment, and with it the lock: so it is not left to the closing to let go.
struct Lock(File);

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = fs4::FileExt::unlock(&self.0);
    }
}

impl Held {
    /// Take the folder `dir`, a new one or one from before, for this program alone.
    /// What a run before left open is settled.
    pub(crate) fn take(dir: &Path, root: &Path, plan: &str, made: u64) -> Result<Held, PlanError> {
        let trusted = || trusted(dir).map_err(|w| failed(crate::volume::readable(dir), w));
        trusted()?;
        let bad = |e: std::io::Error| failed(crate::volume::readable(dir), e);
        let open = |name: &str| {
            let mut how = OpenOptions::new();
            how.read(true).write(true).create(true).truncate(false);
            how.open(dir.join(name)).map_err(bad)
        };
        let busy = || {
            let why = "another diskghost is at work in it";
            failed(crate::volume::readable(dir), why)
        };
        let mut tries = 0;
        let lock = loop {
            let lock = open(LOCK)?;
            #[cfg(test)]
            if let Some(between) = tests::BEFORE_LOCKING.take() {
                between();
            }
            let lock = match fs4::FileExt::try_lock(&lock) {
                Ok(()) => Lock(lock),
                Err(fs4::TryLockError::WouldBlock) => return Err(busy()),
                Err(fs4::TryLockError::Error(e)) => return Err(bad(e)),
            };
            // A run that ended meanwhile took the file away: who comes next would
            // lock another one, and be let in beside this.
            if is_at(&lock.0, &dir.join(LOCK)) {
                break lock;
            }
            tries += 1;
            if tries > 100 {
                return Err(busy());
            }
        };
        // Nothing of it was read yet: it is still the same folder.
        trusted()?;
        let journal = open(JOURNAL)?;
        match std::fs::create_dir(dir.join(ASIDE)) {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(bad(e)),
            _ => {}
        }
        let contents = Contents::read(&journal).map_err(bad)?;
        // A line that was only half written is cut off: nothing was done on the
        // ground of it. A whole one that is damaged is left, and passed over.
        journal.set_len(contents.end).map_err(bad)?;
        let mut held = Held {
            dir: dir.to_path_buf(),
            root: root.to_path_buf(),
            contents,
            journal,
            pending: Vec::new(),
            unsure: Vec::new(),
            by_place: HashMap::new(),
            lock,
        };
        // A new one, or its first line is damaged.
        if held.contents.plan.is_empty() {
            let head = Record::Held {
                form: 1,
                plan: plan.to_string(),
                made,
                again: held.contents.end == 0 && !held.unknown().is_empty(),
            };
            held.write(&head)?;
            held.sync()?;
        } else if held.contents.plan != plan {
            return Err(failed(crate::volume::readable(dir), "is of another plan"));
        }
        held.settle()?;
        for n in 0..held.contents.files.len() {
            let state = held.contents.files[n].state;
            if state == State::Held || is_open(state) {
                let key = key(&held.record(n as u32)?.file.place);
                held.by_place.insert(key, n as u32);
            }
        }
        Ok(held)
    }

    fn bad(&self, e: impl std::fmt::Display) -> PlanError {
        failed(crate::volume::readable(&self.dir.join(JOURNAL)), e)
    }

    /// Put a line at the end; [`Held::sync`] or [`Held::flush`] writes it.
    pub(crate) fn write(&mut self, record: &Record) -> Result<(), PlanError> {
        let at = self.contents.end + self.pending.len() as u64;
        put_line(&mut self.pending, record).map_err(|e| self.bad(e))?;
        self.contents.add(at, record);
        Ok(())
    }

    /// Of all these files the same, if there are any.
    pub(crate) fn note(
        &mut self,
        files: Vec<u32>,
        what: impl Fn(Vec<u32>) -> Record,
    ) -> Result<(), PlanError> {
        if files.is_empty() {
            return Ok(());
        }
        self.write(&what(files))
    }

    pub(crate) fn flush(&mut self) -> Result<(), PlanError> {
        let (at, new) = (self.contents.end, self.pending.len() as u64);
        let mut done = self.put(at, &self.pending);
        if done.as_ref().is_err_and(is_full) {
            self.give_room();
            done = self.put(at, &self.pending);
        }
        done.map_err(|e| self.bad(e))?;
        self.contents.end += new;
        self.unsure.append(&mut self.pending);
        Ok(())
    }

    /// Written, and on the disk.
    pub(crate) fn sync(&mut self) -> Result<(), PlanError> {
        self.flush()?;
        if let Err(e) = self.journal.sync_data() {
            if !is_full(&e) {
                return Err(self.bad(e));
            }
            // What the system had taken may have found no place: once more.
            self.give_room();
            let at = self.contents.end - self.unsure.len() as u64;
            let again = self.put(at, &self.unsure);
            let again = again.and_then(|()| self.journal.sync_data());
            again.map_err(|e| self.bad(e))?;
        }
        self.unsure.clear();
        Ok(())
    }

    fn put(&self, at: u64, bytes: &[u8]) -> std::io::Result<()> {
        #[cfg(test)]
        if tests::FULL.get() && self.dir.join(ROOM).exists() {
            return Err(std::io::ErrorKind::StorageFull.into());
        }
        let mut journal = &self.journal;
        journal.seek(SeekFrom::Start(at))?;
        journal.write_all(bytes)
    }

    /// Take some room for what is to be written when there is none any more. Without
    /// it things go on all the same.
    pub(crate) fn take_room(&self) {
        let path = self.dir.join(ROOM);
        if std::fs::symlink_metadata(&path).is_ok() {
            return;
        }
        // Nothing a file system would keep in less.
        let mut fill = blake3::Hasher::new().finalize_xof();
        for size in ROOM_SIZES {
            let mut bytes = vec![0; size];
            fill.fill(&mut bytes);
            let file = File::create_new(&path);
            let done = file.and_then(|mut f| f.write_all(&bytes).and_then(|()| f.sync_all()));
            if done.is_ok() {
                return;
            }
            let _ = std::fs::remove_file(&path);
        }
    }

    fn give_room(&self) {
        let _ = std::fs::remove_file(self.dir.join(ROOM));
    }

    /// Say that a copy is to come here, and get its number.
    pub(crate) fn intend(&mut self, mut m: MoveRecord) -> Result<u32, PlanError> {
        let key = key(&m.file.place);
        // It was here before and is at its old place again, if the disk says so.
        if let Some(before) = self.by_place.get(&key).copied() {
            if self.record(before)?.file.place.path == m.file.place.path {
                self.write(&Record::Home(vec![before]))?;
            }
        }
        let mut n = self.contents.files.len() as u32;
        // A file whose line is damaged can lie at the place of this number.
        let old = self.places(&m.file).map(|p| p.0);
        let taken = |p: PathBuf| std::fs::symlink_metadata(p).is_ok();
        while taken(self.inside(n)) || old.as_ref().is_some_and(|o| taken(self.outside(o, n))) {
            n += 1;
        }
        m.n = n;
        self.write(&Record::Move(m))?;
        self.by_place.insert(key, n);
        Ok(n)
    }

    pub(crate) fn groups(&self) -> u32 {
        self.contents.groups.len() as u32
    }

    pub(crate) fn record(&mut self, n: u32) -> Result<MoveRecord, PlanError> {
        if !self.pending.is_empty() {
            self.flush()?;
        }
        let entry = self.contents.files[n as usize];
        move_at(&self.journal, &entry).map_err(|e| self.bad(e))
    }

    /// Nothing where its line is damaged.
    pub(crate) fn group(&self, nth: u32) -> Result<Option<GroupRecord>, PlanError> {
        let Some(Some(at)) = self.contents.groups.get(nth as usize) else {
            return Ok(None);
        };
        match record_at(&self.journal, *at) {
            Ok(Record::Group(g)) => Ok(Some(g)),
            Ok(_) => Err(self.bad("a group is missing")),
            Err(e) => Err(self.bad(e)),
        }
    }

    /// What is in the folder and not known to the journal.
    pub(crate) fn unknown(&self) -> Vec<(PathBuf, Why)> {
        unknown(
            &self.dir,
            |key| {
                let n = self.by_place.get(&key);
                n.is_some_and(|n| self.contents.waits(*n))
            },
            |n| self.contents.waits(n),
        )
    }

    /// The old place of a file, and the one it has here. Nothing where the journal
    /// names none: somebody wrote into it.
    pub(crate) fn places(&self, file: &PlanFile) -> Option<(PathBuf, PathBuf)> {
        let below = file.place.below()?;
        below.file_name()?;
        let here = self.dir.join(FILES).join(&below);
        Some((self.root.join(below), here))
    }

    /// Whether something the journal does not know lies where the file would come.
    /// Moved there it would be taken for this one.
    pub(crate) fn is_taken(&self, file: &PlanFile) -> bool {
        let known = self.by_place.get(&key(&file.place));
        let there = |new: PathBuf| std::fs::symlink_metadata(new).is_ok();
        !known.is_some_and(|n| self.contents.waits(*n))
            && self.places(file).is_some_and(|p| there(p.1))
    }

    /// Whether the file is here already, moved by a run before.
    pub(crate) fn has(&mut self, file: &PlanFile) -> bool {
        let Some(n) = self.by_place.get(&key(&file.place)).copied() else {
            return false;
        };
        let state = self.contents.files[n as usize].state;
        let there = |(old, new): (PathBuf, PathBuf)| {
            !look(&new).is_err_and(|w| w.is_not_there()) && look(&old).is_err()
        };
        (state == State::Held || is_open(state)) && self.places(file).is_some_and(there)
    }

    /// The files whose intent has no outcome, as they cannot be looked at, each
    /// with the reason.
    pub(crate) fn unsettled(&mut self) -> Result<Vec<(u32, PlanFile, Why)>, PlanError> {
        let mut out = Vec::new();
        for n in 0..self.contents.files.len() as u32 {
            if is_open(self.contents.files[n as usize].state) {
                let file = self.record(n)?.file;
                let new = self.places(&file).map_or(Err(Why::NoPath), |p| look(&p.1));
                out.push((n, file, new.err().unwrap_or(Why::InUse)));
            }
        }
        Ok(out)
    }

    /// Every intent without an outcome gets one, by what is on the disk.
    fn settle(&mut self) -> Result<(), PlanError> {
        let open = |s| is_open(s) || s == State::Lost;
        let all: Vec<u32> = (0..self.contents.files.len() as u32)
            .filter(|n| open(self.contents.files[*n as usize].state))
            .collect();
        self.outcome(&all)?;
        self.sync()
    }

    /// Look where these files are, and write it down. Of one that cannot be looked
    /// at nothing is written: its intent stays open, for the next run to ask.
    pub(crate) fn outcome(&mut self, files: &[u32]) -> Result<(), PlanError> {
        let (mut here, mut home, mut dropped, mut lost) =
            <(Vec<_>, Vec<_>, Vec<_>, Vec<_>)>::default();
        for &n in files {
            let before = self.contents.files[n as usize].state;
            let list = match self.whereabouts(n, before)? {
                State::Held => &mut here,
                State::Home => &mut home,
                State::Dropped => &mut dropped,
                // Nothing new.
                state if state == before => continue,
                _ => &mut lost,
            };
            list.push(n);
        }
        self.note(here, Record::Here)?;
        self.note(home, Record::Home)?;
        self.note(dropped, Record::Dropped)?;
        self.note(lost, Record::Lost)
    }

    fn whereabouts(&mut self, n: u32, was: State) -> Result<State, PlanError> {
        let m = self.record(n)?;
        let size = self.group(m.group)?.map(|g| g.size);
        let Some((old, new)) = self.places(&m.file) else {
            return Ok(State::Lost);
        };
        let time = Some(m.file.modified).filter(|t| *t != 0);
        let ours = |now: &Facts| now.as_found(size.unwrap_or(now.length), time);
        let aside = self.inside(n);
        let found = look(&aside);
        if let Ok(facts) = found {
            let at_home = look(&old);
            if at_home.as_ref().is_err_and(|w| !w.is_not_there()) {
                return Ok(was);
            }
            // Its old place has it already: this was the last of two names.
            if at_home.is_ok_and(|now| now.id == facts.id) {
                let gone = std::fs::remove_file(&aside).is_ok();
                return Ok(if gone { State::Home } else { was });
            }
            // Only this program puts files into the folder.
            let free = std::fs::symlink_metadata(&new).is_err();
            if !free || std::fs::rename(&aside, &new).is_err() {
                return Ok(was);
            }
        }
        let there = look(&new);
        for seen in [&found, &there] {
            if seen.as_ref().is_err_and(|w| !w.is_not_there()) {
                return Ok(was);
            }
        }
        if there.is_ok() {
            #[cfg(unix)]
            return Ok(finish(&old, &new, &self.outside(&old, n), was));
            #[cfg(not(unix))]
            return Ok(State::Held);
        }
        if was == State::Dropping {
            return Ok(State::Dropped);
        }
        Ok(match look(&old) {
            Ok(now) if ours(&now) => State::Home,
            Err(why) if !why.is_not_there() => was,
            _ => State::Lost,
        })
    }

    /// The name by which the file `n` goes for a moment where a step takes two, in
    /// this folder: by its number, so that it is never taken for another file's.
    pub(crate) fn inside(&self, n: u32) -> PathBuf {
        self.dir.join(ASIDE).join(n.to_string())
    }

    /// The same beside its old place.
    pub(crate) fn outside(&self, old: &Path, n: u32) -> PathBuf {
        old.with_file_name(format!(".diskghost-{}-{n}.tmp", self.contents.plan))
    }

    /// Take away what is no longer needed: folders that are empty, and with the
    /// last file the whole of it. Says whether that is so. `gone` is called then,
    /// while nobody else can be at work in the folder yet.
    pub(crate) fn close(mut self, gone: impl FnOnce()) -> Result<bool, PlanError> {
        self.sync()?;
        // Something the journal does not name keeps it all.
        let is_empty = |name: &str| {
            let folder = self.dir.join(name);
            prune(&folder);
            let left = std::fs::symlink_metadata(&folder);
            left.is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        };
        let away = [State::Home, State::Dropped, State::Missing];
        let done = |f: &Entry| away.contains(&f.state);
        if !self.contents.files.iter().all(done) || !is_empty(FILES) || !is_empty(ASIDE) {
            return Ok(false);
        }
        self.give_room();
        let dir = self.dir.clone();
        drop(self.journal);
        let journal = std::fs::remove_file(dir.join(JOURNAL));
        journal.map_err(|e| failed(crate::volume::readable(&dir), e))?;
        gone();
        // While it is locked: after that it may be another run's.
        let _ = std::fs::remove_file(dir.join(LOCK));
        drop(self.lock);
        // Only where they are empty: others may wait beside it.
        let _ = std::fs::remove_dir(&dir);
        if let Some(above) = dir.parent() {
            let _ = std::fs::remove_dir(above);
        }
        Ok(true)
    }
}

/// The file is at `new`, its place here. A move in two steps that was broken off
/// may have left more names of it, `outside` beside its old place: they go. Where
/// the file is then.
#[cfg(unix)]
fn finish(old: &Path, new: &Path, outside: &Path, was: State) -> State {
    let Ok(here) = look(new) else {
        return was;
    };
    let same = |p: &Path| look(p).is_ok_and(|now| now.id == here.id);
    if same(outside) {
        let _ = std::fs::remove_file(outside);
    } else if look(outside).is_ok() {
        // Somebody's file that had come to the old place in between.
        let _ = careful::put_back(outside, old);
    }
    if !same(old) {
        return State::Held;
    }
    // Both names are there: it goes on the way it went.
    let back = was == State::Returning || careful::drop_name(old, new, outside).is_err();
    if back && same(old) && std::fs::remove_file(new).is_ok() {
        return State::Home;
    }
    State::Held
}

/// Whether the drive has no room, or this user none on it.
fn is_full(e: &std::io::Error) -> bool {
    use std::io::ErrorKind::{QuotaExceeded, StorageFull};
    matches!(e.kind(), StorageFull | QuotaExceeded)
}

fn is_open(state: State) -> bool {
    matches!(state, State::Moving | State::Returning | State::Dropping)
}

/// Remove the folders below `dir` that are empty, and `dir` itself then. Never a
/// file: a folder that holds one stays.
fn prune(dir: &Path) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            prune(&e.path());
        }
    }
    let _ = std::fs::remove_dir(dir);
}

/// A number for a place, the same for the same one.
fn key(place: &Place) -> u64 {
    BuildHasherDefault::<DefaultHasher>::default().hash_one((&place.path, &place.bytes))
}

/// What is in the holding folder `dir` and neither at a place that is known, by its
/// [`key`], nor aside under a number that is. A folder that cannot be read is named
/// too, with the reason: nobody knows what is in it.
fn unknown(
    dir: &Path,
    place: impl Fn(u64) -> bool,
    number: impl Fn(u32) -> bool,
) -> Vec<(PathBuf, Why)> {
    let mut out = Vec::new();
    let files = dir.join(FILES);
    let mut folders = vec![files.clone(), dir.join(ASIDE)];
    while let Some(folder) = folders.pop() {
        let all = match std::fs::read_dir(&folder) {
            Ok(all) => all,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => {
                out.push((folder, e.into()));
                continue;
            }
        };
        for e in all {
            let e = match e {
                Ok(e) => e,
                Err(e) => {
                    out.push((folder.clone(), e.into()));
                    break;
                }
            };
            let path = e.path();
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                folders.push(path);
                continue;
            }
            let known = match path.strip_prefix(&files) {
                Ok(below) => place(key(&Place::new(0, below, String::new()))),
                Err(_) => {
                    let name = e.file_name();
                    let n = name.to_str().and_then(|n| n.parse().ok());
                    n.is_some_and(&number)
                }
            };
            if !known {
                out.push((path, Why::NotInTheJournal));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// Read a journal without taking the folder: somebody may be at work in it. One
/// that is lost says nothing.
pub(crate) fn peek(dir: &Path) -> Result<(Option<File>, Contents), Why> {
    trusted(dir)?;
    let journal = match File::open(dir.join(JOURNAL)) {
        Ok(journal) => Some(journal),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    let mut contents = Contents::default();
    if let Some(journal) = &journal {
        contents = Contents::read(journal)?;
    }
    if contents.plan.is_empty() {
        // Its first line is damaged. The folder has the plan's name.
        let name = dir.file_name().unwrap_or_default();
        contents.plan = name.to_string_lossy().into_owned();
        contents.made = crate::walk::modified_ns(&std::fs::metadata(dir)?) / 1_000_000_000;
    }
    Ok((journal, contents))
}

/// The same with the files that wait in the folder, and what is in it and not known
/// to the journal.
pub(crate) fn peek_all(dir: &Path) -> Result<Peeked, Why> {
    let read = || -> Result<_, Why> {
        let (journal, contents) = peek(dir)?;
        let (mut files, mut places) = (Vec::new(), HashSet::new());
        for (n, f) in (0..).zip(&contents.files) {
            let Some(journal) = journal.as_ref().filter(|_| contents.waits(n)) else {
                continue;
            };
            let m = move_at(journal, f)?;
            places.insert(key(&m.file.place));
            let group = contents.groups.get(m.group as usize);
            files.push(Waiting {
                n,
                state: f.state,
                place: m.file.place,
                disk: m.disk,
                has_group: group.is_some_and(Option::is_some),
            });
        }
        let unknown = unknown(dir, |key| places.contains(&key), |n| contents.waits(n));
        Ok(Peeked {
            // A journal that says nothing at all of what is there was lost.
            damaged: contents.damaged > 0 || contents.end == 0 && !unknown.is_empty(),
            files,
            unknown,
        })
    };
    let first = read()?;
    if first.unknown.is_empty() {
        return Ok(first);
    }
    // Another run can have moved them meanwhile, in or out: the journal had them
    // before that, or they are not there any more.
    let mut again = read()?;
    again
        .unknown
        .retain(|u| first.unknown.contains(u) && std::fs::symlink_metadata(&u.0).is_ok());
    Ok(again)
}

/// What [`peek_all`] sees.
pub(crate) struct Peeked {
    pub(crate) damaged: bool,
    pub(crate) files: Vec<Waiting>,
    pub(crate) unknown: Vec<(PathBuf, Why)>,
}

/// A file that waits in the folder, or perhaps does.
pub(crate) struct Waiting {
    /// Its number in the journal.
    pub(crate) n: u32,
    pub(crate) state: State,
    pub(crate) place: Place,
    /// The space it takes.
    pub(crate) disk: u64,
    /// Whether the journal says which files stayed for it.
    pub(crate) has_group: bool,
}

/// Not more than this is read of a small file of ours.
pub(crate) fn read_small(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?.take(1 << 20).read_to_end(&mut bytes)?;
    Ok(bytes)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::cell::RefCell;

    type Between = Box<dyn FnOnce()>;
    thread_local! {
        /// Nothing can be written as long as the room is taken.
        pub(crate) static FULL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// What happens between opening the lock's file and locking it.
        pub(super) static BEFORE_LOCKING: RefCell<Option<Between>> = const { RefCell::new(None) };
    }

    #[test]
    fn numbers_in_a_row_take_little() {
        for (all, text) in [
            (vec![], ""),
            (vec![7], "7"),
            (vec![0, 1, 2, 3], "0-3"),
            (vec![5, 4, 3], "5-3"),
            (vec![1, 2, 4, 9, 8, 0], "1-2,4,9-8,0"),
            (vec![3, 3], "3,3"),
            (vec![u32::MAX, u32::MAX - 1], "4294967295-4294967294"),
        ] {
            let line = serde_json::to_string(&Record::Here(all.clone())).unwrap();
            assert_eq!(line, format!("{{\"here\":\"{text}\"}}"));
            match serde_json::from_str(&line).unwrap() {
                Record::Here(back) => assert_eq!(back, all),
                other => panic!("{other:?}"),
            }
        }
        for bad in ["x", "1-", "0-4294967295", "-1", "1-2-3"] {
            let line = format!("{{\"here\":\"{bad}\"}}");
            assert!(serde_json::from_str::<Record>(&line).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_line_is_as_it_was_written_or_none() {
        let mut line = Vec::new();
        put_line(&mut line, &Record::Here(vec![0, 1, 2, 7])).unwrap();
        let text = String::from_utf8(line.clone()).unwrap();
        let json: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(json["here"], "0-2,7");
        assert!(matches!(read_line(&line), Some(Record::Here(all)) if all == [0, 1, 2, 7]));
        for nth in 0..line.len() {
            for flip in [1, 2, 0x20, 0x80] {
                let mut other = line.clone();
                other[nth] ^= flip;
                assert!(read_line(&other).is_none(), "byte {nth}");
            }
            assert!(read_line(&line[..nth]).is_none(), "cut at {nth}");
        }
        // A number that no journal of that length can have costs no memory.
        assert!(!Record::Home(vec![0, u32::MAX]).fits(1 << 20));
        assert!(Record::Home(vec![0, 40]).fits(1 << 20));
    }

    #[test]
    fn a_run_that_ends_lets_only_one_other_in() {
        let d = crate::careful::tests::tmpdir("lock");
        let dir = d.join(crate::HELD_DIR).join("p");
        std::fs::create_dir_all(&dir).unwrap();
        // So that the folder itself stays.
        std::fs::write(dir.join("mine"), b"x").unwrap();
        let take = {
            let (dir, d) = (dir.clone(), d.clone());
            move || Held::take(&dir, &d, "p", 1)
        };
        let first = take().unwrap();
        assert!(take().is_err());
        // The first ends when the second has the lock's file open already.
        let ended = Box::new(move || assert!(first.close(|| {}).unwrap()));
        BEFORE_LOCKING.set(Some(ended));
        let second = take().unwrap();
        let third = take().err().expect("a third was let in beside the second");
        assert!(third.to_string().contains("another diskghost"), "{third}");
        // What is done at the end is done before anybody else is let in.
        let again = take.clone();
        let asked = move || assert!(again().is_err());
        assert!(second.close(asked).unwrap());
        assert!(take().unwrap().close(|| {}).unwrap());
        assert!(!dir.join(LOCK).exists() && dir.join("mine").exists());
        std::fs::remove_dir_all(&d).ok();
    }

    /// A program that was started meanwhile has the file open for a moment.
    #[test]
    fn a_run_that_ended_holds_nothing() {
        let d = crate::careful::tests::tmpdir("lock-child");
        let dir = d.join(crate::HELD_DIR).join("p");
        std::fs::create_dir_all(&dir).unwrap();
        let held = Held::take(&dir, &d, "p", 1).unwrap();
        let childs = held.lock.0.try_clone().unwrap();
        assert!(Held::take(&dir, &d, "p", 1).is_err());
        drop(held);
        let again = Held::take(&dir, &d, "p", 1).expect("nobody is at work in it");
        drop((again, childs));
        std::fs::remove_dir_all(&d).ok();
    }
}
