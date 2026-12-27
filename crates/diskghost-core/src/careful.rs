//! The look before a file goes, and every way a file of the user is moved,
//! replaced or deleted because another one has the same content.
//!
//! What a search found may be hours old. So right before each step both files
//! are looked at again: there, regular files of their own, two of them, with the
//! length and time they were found with. What cannot be taken back - deleting a
//! copy, putting a hard link in its place - also reads both whole and compares
//! them byte by byte; a hash from before is not enough for that.
//!
//! The look and the act are about the same file, not only the same path. Windows
//! opens the copy once, lets nobody write to it, and moves or deletes what is
//! open; the file that is kept is held open meanwhile. Elsewhere, and on a server, a
//! file is given another name first, looked at there, and goes back if it is not the
//! one.
//!
//! Nothing is ever replaced: a name that is taken stops the step.

use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use serde::{Deserialize, Serialize};

use crate::pages::Pages;
use crate::Progress;

/// Why a file was left as it was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// It is not there any more.
    Gone,
    /// Its length or time is another one than when it was found.
    Changed,
    /// A link, a folder or the like.
    NotAFile,
    /// A folder on the way to it is a link: it lies somewhere else.
    BehindALink,
    /// Its content is kept in the cloud; reading it would fetch it.
    InTheCloud,
    /// The file that was to stay is not there any more.
    KeptGone,
    /// The file that was to stay is another one than when it was found.
    KeptChanged,
    /// The file that was to stay is reached through a link.
    KeptBehindALink,
    /// The content of the file that was to stay is kept in the cloud.
    KeptInTheCloud,
    /// Another program has the file that was to stay open.
    KeptInUse,
    /// What the system says of the file that was to stay.
    KeptSystem(String),
    /// The drive of the file that was to stay is not there.
    KeptDriveAway,
    /// It is the kept file under another name: nothing to win.
    SameFile,
    /// The kept file went away with it: one file at two paths. It was put back.
    OneFileTwoPaths,
    /// It may be the kept file itself, seen through another mount: nothing here
    /// can tell.
    PerhapsOneFile,
    /// The two are not equal, byte by byte.
    Different,
    /// Something lies where it was to go.
    PlaceTaken,
    /// The file system knows no way to move a file that cannot replace another.
    NoSafeMove,
    /// It is on another drive than the kept one.
    OtherDrive,
    /// Another program has it open.
    InUse,
    /// It, or the kept file, is in a trash or a holding folder.
    ThrownAway,
    /// It is on the user's ignore list.
    Ignored,
    /// Its drive is not there.
    NoSuchVolume,
    /// Two drives have the number its drive is known by.
    TwoVolumes,
    /// No folder on its drive can be made for it to wait in.
    NoHoldingFolder,
    /// The holding folder there is a link, or belongs to somebody else.
    NotOurHoldingFolder,
    /// What the plan names is no path of a file.
    NoPath,
    /// It is in a holding folder whose journal does not know it.
    NotInTheJournal,
    /// The journal's line on the files that stayed is damaged.
    NoKeptKnown,
    /// What the system says.
    System(String),
    /// The program was stopped here: only a test does that.
    #[serde(skip)]
    Stopped,
}

impl std::fmt::Display for Why {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Why::Gone => "is not there any more",
            Why::Changed => "changed since it was found",
            Why::NotAFile => "is no regular file",
            Why::BehindALink => "is reached through a link",
            Why::InTheCloud => "is kept in the cloud",
            Why::KeptGone => "the file to keep is not there any more",
            Why::KeptChanged => "the file to keep changed since it was found",
            Why::KeptBehindALink => "the file to keep is reached through a link",
            Why::KeptInTheCloud => "the file to keep is kept in the cloud",
            Why::KeptInUse => "the file to keep is open in another program",
            Why::KeptSystem(e) => return write!(f, "the file to keep: {e}"),
            Why::SameFile => "is the kept file itself, under another name",
            Why::OneFileTwoPaths => "is the kept file itself, at another path; put back",
            Why::PerhapsOneFile => "may be the kept file itself, seen through another mount",
            Why::Different => "is not equal to the file to keep",
            Why::PlaceTaken => "something is in its place",
            Why::NoSafeMove => "this file system cannot move a file without replacing another",
            Why::KeptDriveAway => "the drive of the file to keep is not there",
            Why::OtherDrive => "is on another drive than the file to keep",
            Why::InUse => "is open in another program",
            Why::ThrownAway => "is in a trash or a holding folder, or the file to keep is",
            Why::Ignored => "is on the ignore list",
            Why::NoSuchVolume => "its drive is not there",
            Why::TwoVolumes => "two drives have its number: take one of them off",
            Why::NoHoldingFolder => "no holding folder can be made on its drive",
            Why::NotOurHoldingFolder => {
                "the holding folder on its drive is a link or somebody else's"
            }
            Why::NoPath => "is not a path of a file",
            Why::NotInTheJournal => "is not known to the journal of the holding folder",
            Why::NoKeptKnown => "the journal is damaged: nothing says which file stayed for it",
            Why::System(e) => return f.write_str(e),
            Why::Stopped => "stopped",
        })
    }
}

impl From<std::io::Error> for Why {
    fn from(e: std::io::Error) -> Why {
        // ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION
        if cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33)) {
            return Why::InUse;
        }
        match e.kind() {
            ErrorKind::NotFound | ErrorKind::NotADirectory => Why::Gone,
            ErrorKind::AlreadyExists => Why::PlaceTaken,
            ErrorKind::CrossesDevices => Why::OtherDrive,
            _ => Why::System(e.to_string()),
        }
    }
}

/// Of the kept file: what is wrong with it, said as such.
fn of_kept(why: Why) -> Why {
    match why {
        Why::Gone => Why::KeptGone,
        Why::Changed | Why::NotAFile => Why::KeptChanged,
        Why::BehindALink => Why::KeptBehindALink,
        Why::InTheCloud => Why::KeptInTheCloud,
        Why::InUse => Why::KeptInUse,
        Why::System(e) => Why::KeptSystem(e),
        why => why,
    }
}

impl Why {
    /// Whether the file is surely not there. Any other error says nothing: what
    /// cannot be looked at now may be there all the same.
    pub(crate) fn is_not_there(&self) -> bool {
        matches!(self, Why::Gone | Why::NotAFile)
    }

    /// Whether it is about the file that was to stay. Another one may do then.
    pub(crate) fn is_of_kept(&self) -> bool {
        matches!(
            self,
            Why::KeptGone
                | Why::KeptChanged
                | Why::KeptBehindALink
                | Why::KeptInTheCloud
                | Why::KeptInUse
                | Why::KeptSystem(_)
                | Why::KeptDriveAway
        )
    }
}

/// Where a test may step in: change something, or stop the program dead (false).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    /// Both were looked at, and read where they had to be.
    Looked,
    /// The copy has another name for the moment.
    Aside,
    /// It was moved to its new place.
    Moved,
    /// A link stands at the new place beside the old name.
    Linked,
    /// Intents are on the disk, nothing was moved.
    Intended,
    /// All of a batch was moved, nothing of it settled.
    Acted,
    /// The batch is settled.
    Settled,
}
pub(crate) type Watch<'a> = &'a (dyn Fn(Step, &Path) -> bool + Sync);

/// Nobody steps in.
pub(crate) fn unwatched(_: Step, _: &Path) -> bool {
    true
}

pub(crate) fn step(watch: Watch<'_>, step: Step, at: &Path) -> Result<(), Why> {
    if watch(step, at) {
        Ok(())
    } else {
        Err(Why::Stopped)
    }
}

/// Which file it is, on this machine and as long as it is mounted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct FileId {
    pub(crate) volume: u64,
    pub(crate) number: u128,
}

/// What a file is right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Facts {
    pub(crate) id: FileId,
    pub(crate) length: u64,
    pub(crate) modified: u64,
    /// How many names it has.
    pub(crate) names: u64,
}

impl Facts {
    /// Whether these are the length and time it was found with. No time known: by
    /// the length alone.
    pub(crate) fn as_found(&self, length: u64, modified: Option<u64>) -> bool {
        self.length == length && modified.is_none_or(|m| m == self.modified)
    }

    pub(crate) fn unchanged(&self, now: &Facts) -> bool {
        self.id == now.id && self.length == now.length && self.modified == now.modified
    }
}

/// What the regular file at `path` is. It is not read, and a link not followed.
pub(crate) fn look(path: &Path) -> Result<Facts, Why> {
    #[cfg(test)]
    if tests::UNREADABLE.with_borrow(|all| all.iter().any(|a| path.starts_with(a))) {
        return Err(Why::System("no access".into()));
    }
    system::look(path)
}

/// Whether the open `file` is the one that is at `path`.
pub(crate) fn is_at(file: &File, path: &Path) -> bool {
    match (system::facts(file), look(path)) {
        (Ok(open), Ok(there)) => open.id == there.id,
        _ => false,
    }
}

/// Whether a folder between `root` and the file is a link. `root` may be one, or
/// lie behind one: that is where the user pointed.
pub(crate) fn behind_a_link(root: &Path, path: &Path) -> bool {
    path.ancestors()
        .skip(1)
        .take_while(|a| *a != root && !a.as_os_str().is_empty())
        .any(|a| std::fs::symlink_metadata(a).is_ok_and(|m| m.file_type().is_symlink()))
}

/// A file a search found, and what it knew of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    pub path: PathBuf,
    /// Its time then, in nanoseconds since 1970; nothing where that is not known.
    pub modified: Option<u64>,
}

/// The cheap look at both, before anything: what the kept one is, and the copy.
/// `kept_root` and `root`: the folders each of them is looked for in.
pub(crate) fn look_at_both(
    kept_root: &Path,
    root: &Path,
    kept: &Seen,
    copy: &Seen,
    length: u64,
) -> Result<(Facts, Facts), Why> {
    let copy_now = look(&copy.path)?;
    let kept_now = look(&kept.path).map_err(of_kept)?;
    if kept_now.id == copy_now.id {
        return Err(Why::SameFile);
    }
    if !copy_now.as_found(length, copy.modified) {
        return Err(Why::Changed);
    }
    if !kept_now.as_found(length, kept.modified) {
        return Err(Why::KeptChanged);
    }
    if behind_a_link(root, &copy.path) {
        return Err(Why::BehindALink);
    }
    if behind_a_link(kept_root, &kept.path) {
        return Err(Why::KeptBehindALink);
    }
    Ok((kept_now, copy_now))
}

/// What tells two files from one that is seen at two paths.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Proof {
    /// Their numbers: both are where a file has one number alone.
    Numbers,
    /// The kept file can still be opened by its name when the copy's is away.
    Name,
}

/// What a file's number says on Windows, by whoever has the file.
#[cfg(windows)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Worth {
    /// Two numbers are two files.
    Number,
    /// A server's: it can show one file at two paths, but it has them all itself.
    Name,
    /// A program shows it: what it says of one path need not be so at another.
    Nothing,
}

/// How to be sure that the two are two files. A mount that shows the files of
/// another one - an overlay, a pool, a share of this machine - gives them numbers
/// of its own, and may remember a name that is gone below it: so neither the
/// numbers nor a look at the kept path say enough there. Nor does anything else:
/// an overlay can have a file's rights and times itself, and its content elsewhere.
pub(crate) fn proof(kept: (&Path, &Facts), copy: (&Path, &Facts)) -> Result<Proof, Why> {
    #[cfg(test)]
    if tests::IN_DOUBT.get() {
        return Err(Why::PerhapsOneFile);
    }
    #[cfg(test)]
    if tests::BY_NAME.get() {
        return Ok(Proof::Name);
    }
    system::proof(kept, copy)
}

/// Whether the copy may move away, which can be taken back. Windows moves it also on
/// a drive that a program shows, and there the kept file can still be shown when it
/// has moved too: nobody could tell then. Elsewhere such a drive knows no move that
/// replaces nothing.
pub(crate) fn may_move(kept: (&Path, &Facts), copy: (&Path, &Facts)) -> Result<(), Why> {
    if cfg!(windows) {
        proof(kept, copy)?;
    }
    Ok(())
}

/// The copy is away from its place now: is the kept file still what it was?
fn two_files(kept: (&Path, &Facts)) -> Result<(), Why> {
    match look_again(kept.0) {
        Ok(now) if kept.1.unchanged(&now) => Ok(()),
        // At the kept path it was too.
        Err(Why::Gone) => Err(Why::OneFileTwoPaths),
        _ => Err(Why::KeptChanged),
    }
}

/// Be sure that the two are two files, before the copy goes where nothing asks any
/// more, and say by what. It is where it was then.
pub(crate) fn told_apart(kept: (&Path, &Facts), copy: (&Path, &Facts)) -> Result<Proof, Why> {
    let proof = proof(kept, copy)?;
    system::told_apart(kept, copy, proof).map(|()| proof)
}

/// What is at `path` by the word of whoever has the file, where a mount could
/// answer from memory: it is opened.
pub(crate) fn look_again(path: &Path) -> Result<Facts, Why> {
    #[cfg(unix)]
    match system::hold(path).map_err(Why::from) {
        Ok(open) => return system::facts(&open),
        Err(Why::Gone) => return Err(Why::Gone),
        // Without the right to read it the system's own answer has to do.
        Err(_) => {}
    }
    look(path)
}

/// What becomes of a copy that was read and found equal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum End {
    Delete,
    /// Another name of the kept file takes its place.
    Link,
}

/// Read both files whole: an error where they are not equal, or not the ones that
/// were looked at.
pub(crate) fn compare(kept: (&Path, &Facts), copy: (&Path, &Facts)) -> Result<(), Why> {
    compared(kept, copy).map(|_| ())
}

/// [`compare`], and the two files, still open.
fn compared(kept: (&Path, &Facts), copy: (&Path, &Facts)) -> Result<(File, File), Why> {
    let mut k = system::hold(kept.0).map_err(|e| of_kept(e.into()))?;
    if !kept.1.unchanged(&system::facts(&k).map_err(of_kept)?) {
        return Err(Why::KeptChanged);
    }
    let mut c = system::take(copy.0)?;
    if !copy.1.unchanged(&system::facts(&c)?) {
        return Err(Why::Changed);
    }
    if !equal(&mut k, &mut c, copy.1.length)? {
        return Err(Why::Different);
    }
    // Changed while it was read: what was compared is not what is there.
    if !kept.1.unchanged(&system::facts(&k).map_err(of_kept)?) {
        return Err(Why::KeptChanged);
    }
    if !copy.1.unchanged(&system::facts(&c)?) {
        return Err(Why::Changed);
    }
    Ok((k, c))
}

/// Read both files whole; if they are equal, the copy goes. Both were looked at
/// ([`look_at_both`]) and have to be the same ones still.
pub(crate) fn destroy(
    kept: (&Path, &Facts),
    copy: (&Path, &Facts),
    end: End,
    watch: Watch<'_>,
) -> Result<(), Why> {
    let proof = proof(kept, copy)?;
    if end == End::Link && kept.1.id.volume != copy.1.id.volume {
        return Err(Why::OtherDrive);
    }
    // Held open until the copy is gone.
    let (held, open) = compared(kept, copy)?;
    step(watch, Step::Looked, copy.0)?;
    system::end(kept, copy, (open, proof, Some(held)), end, None, watch)
}

/// A file that stays, read whole and held open: what is equal to it can go.
pub(crate) struct Witness {
    path: PathBuf,
    facts: Facts,
    file: File,
    hash: [u8; 32],
}

impl Witness {
    pub(crate) fn read(path: &Path, progress: &Progress) -> Result<Witness, Why> {
        let facts = look(path).map_err(of_kept)?;
        let mut file = system::hold(path).map_err(|e| of_kept(e.into()))?;
        let hash = hash_of(&mut file, &facts, progress).map_err(of_kept)?;
        Ok(Witness {
            path: path.to_path_buf(),
            facts,
            file,
            hash,
        })
    }

    /// BLAKE3 of its content, as it is written in a plan.
    pub(crate) fn hash(&self) -> String {
        blake3::Hash::from(self.hash).to_hex().to_string()
    }

    /// Read `copy` whole; if it is equal, it goes - by way of `aside`, a name in a
    /// folder that is ours alone, as the copy's is. What that frees: nothing where
    /// it has further names.
    pub(crate) fn destroy(
        &self,
        copy: &Path,
        aside: &Path,
        progress: &Progress,
        watch: Watch<'_>,
    ) -> Result<u64, Why> {
        let facts = look(copy)?;
        if facts.id == self.facts.id {
            return Err(Why::SameFile);
        }
        let kept = (&*self.path, &self.facts);
        let proof = proof(kept, (copy, &facts))?;
        let disk = std::fs::symlink_metadata(copy).map(|m| crate::on_disk_size(&m, copy));
        let mut open = system::take(copy)?;
        if hash_of(&mut open, &facts, progress)? != self.hash {
            return Err(Why::Different);
        }
        if !self
            .facts
            .unchanged(&system::facts(&self.file).map_err(of_kept)?)
        {
            return Err(Why::KeptChanged);
        }
        step(watch, Step::Looked, copy)?;
        let open = (open, proof, None);
        system::end(kept, (copy, &facts), open, End::Delete, Some(aside), watch)?;
        Ok(if facts.names > 1 { 0 } else { disk? })
    }
}

/// BLAKE3 of the open file, which has to be the one looked at before and after.
fn hash_of(file: &mut File, facts: &Facts, progress: &Progress) -> Result<[u8; 32], Why> {
    if !facts.unchanged(&system::facts(file)?) {
        return Err(Why::Changed);
    }
    let mut hash = blake3::Hasher::new();
    let mut piece = Pages::new(4 << 20);
    loop {
        match file.read(&mut piece) {
            Ok(0) => break,
            Ok(n) if n == piece.len() => {
                hash.update_rayon(&piece);
                progress.bytes.fetch_add(n as u64, Ordering::Relaxed);
            }
            Ok(n) => {
                hash.update(&piece[..n]);
                progress.bytes.fetch_add(n as u64, Ordering::Relaxed);
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(e.into()),
        }
    }
    if hash.count() != facts.length || !facts.unchanged(&system::facts(file)?) {
        return Err(Why::Changed);
    }
    Ok(*hash.finalize().as_bytes())
}

/// Whether both files have these very bytes, `length` of them.
fn equal(kept: &mut File, copy: &mut File, length: u64) -> Result<bool, Why> {
    let of = |is_kept: bool, e: std::io::Error| match is_kept {
        true => of_kept(e.into()),
        false => e.into(),
    };
    // Pieces so big that the head of a hard disk is not sent to and fro.
    const PIECE: usize = 4 << 20;
    let piece = PIECE.min(usize::try_from(length).unwrap_or(PIECE)).max(1);
    let (mut x, mut y) = (Pages::new(piece), Pages::new(piece));
    let mut left = length;
    while left > 0 {
        let n = piece.min(usize::try_from(left).unwrap_or(piece));
        for (file, buf, is_kept) in [(&mut *kept, &mut x, true), (&mut *copy, &mut y, false)] {
            match file.read_exact(&mut buf[..n]) {
                Err(e) if e.kind() == ErrorKind::UnexpectedEof => return Ok(false),
                done => done.map_err(|e| of(is_kept, e))?,
            }
        }
        if x[..n] != y[..n] {
            return Ok(false);
        }
        left -= n as u64;
    }
    // And no more than those.
    let more = |file: &mut File, is_kept| file.read(&mut [0]).map_err(|e| of(is_kept, e));
    Ok(more(kept, true)? == 0 && more(copy, false)? == 0)
}

/// Give the file that `facts` are of the name `to`, which nothing may have. It is
/// that very file that moves; another one at `from` stays, or goes back there.
///
/// `aside`: a name on the same volume that is nobody's, where a move takes two
/// steps. The first name goes by way of it, and is found there if that is broken
/// off.
pub(crate) fn move_new(
    from: &Path,
    to: &Path,
    facts: &Facts,
    aside: &Path,
    watch: Watch<'_>,
) -> Result<(), Why> {
    system::move_new(from, to, facts, aside, watch)
}

/// Give a file its name back, if nothing has that by now.
#[cfg(not(windows))]
pub(crate) fn put_back(from: &Path, to: &Path) -> Result<(), Why> {
    system::put_back(from, to)
}

/// The `n`th name to try: its own with an ending that says what it is, then ones
/// that are short and nobody's.
fn beside(path: &Path, n: u32) -> PathBuf {
    let name = match (n, path.file_name()) {
        (0, Some(name)) => {
            let mut own = name.to_os_string();
            own.push(".dghtmp");
            own
        }
        _ => format!(".{}-{n}.dghtmp", std::process::id()).into(),
    };
    path.with_file_name(name)
}

/// Try [`beside`]'s names until `rename` finds one free and fitting.
fn put_aside(
    path: &Path,
    mut rename: impl FnMut(&Path) -> Result<(), Why>,
) -> Result<PathBuf, Why> {
    let mut n = 0;
    loop {
        let to = beside(path, n);
        match rename(&to) {
            Ok(()) => return Ok(to),
            // Taken, or too long with the ending.
            Err(why) if n < 9 && why != Why::Stopped => n += 1,
            Err(why) => return Err(why),
        }
    }
}

#[cfg(windows)]
mod system {
    use super::{
        left_over, put_aside, step, two_files, End, Facts, FileId, Proof, Step, Watch, Why, Worth,
    };
    use crate::listing::{
        opened, GetFileInformationByHandleEx, ATTRIBUTES, ELSEWHERE, REPARSE_POINT,
    };
    use std::ffi::c_void;
    use std::fs::{File, OpenOptions};
    use std::io::{Error, Result};
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;

    use crate::numbers::worth;

    const GENERIC_READ: u32 = 0x8000_0000;
    const DELETE: u32 = 0x0001_0000;
    const SHARE_READ: u32 = 1;
    const OPEN_REPARSE_POINT: u32 = 0x0020_0000;

    #[link(name = "kernel32")]
    extern "system" {
        fn SetFileInformationByHandle(
            file: *mut c_void,
            class: i32,
            info: *const c_void,
            size: u32,
        ) -> i32;
    }

    fn info<T: Default>(file: &File, class: i32) -> Result<T> {
        let mut info = T::default();
        // SAFETY: the handle is open, and `info` is as large as said; every type
        // used here is made of plain numbers.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                class,
                std::ptr::from_mut(&mut info).cast(),
                std::mem::size_of::<T>() as u32,
            )
        };
        if ok == 0 {
            return Err(Error::last_os_error());
        }
        Ok(info)
    }

    fn set(file: &File, class: i32, info: &[u64], bytes: usize) -> Result<()> {
        // SAFETY: the handle is open, `info` holds at least `bytes` and lies as
        // the largest of these structures has to.
        let ok = unsafe {
            SetFileInformationByHandle(
                file.as_raw_handle(),
                class,
                info.as_ptr().cast(),
                bytes as u32,
            )
        };
        if ok == 0 {
            return Err(Error::last_os_error());
        }
        Ok(())
    }

    pub(super) fn look(path: &Path) -> std::result::Result<Facts, Why> {
        facts(&opened(path, ATTRIBUTES, OPEN_REPARSE_POINT)?)
    }

    pub(super) fn facts(file: &File) -> std::result::Result<Facts, Why> {
        const NAME_SURROGATE: u32 = 0x2000_0000;
        const FILE_ATTRIBUTE_TAG_INFO: i32 = 9;
        const FILE_ID_INFO: i32 = 18;
        const FILE_STANDARD_INFO: i32 = 1;
        #[repr(C)]
        #[derive(Default)]
        struct Id {
            volume: u64,
            number: [u64; 2],
        }
        #[repr(C)]
        #[derive(Default)]
        struct Standard {
            allocation: i64,
            end: i64,
            links: u32,
            delete_pending: u8,
            directory: u8,
        }
        let meta = file.metadata()?;
        let attributes = meta.file_attributes();
        if meta.is_dir() {
            return Err(Why::NotAFile);
        }
        if attributes & REPARSE_POINT != 0 {
            let [_, tag] = info::<[u32; 2]>(file, FILE_ATTRIBUTE_TAG_INFO)?;
            if tag & NAME_SURROGATE != 0 {
                return Err(Why::NotAFile);
            }
        }
        if attributes & ELSEWHERE != 0 {
            return Err(Why::InTheCloud);
        }
        let standard = info::<Standard>(file, FILE_STANDARD_INFO)?;
        // 128 bits, as ReFS needs them; shares and older file systems know 64.
        let id = match info::<Id>(file, FILE_ID_INFO) {
            Ok(id) => FileId {
                volume: id.volume,
                number: (u128::from(id.number[1]) << 64) | u128::from(id.number[0]),
            },
            Err(_) => {
                let (volume, number) = crate::dupes::file_id(file)
                    .ok_or_else(|| Why::System("no file numbers on this volume".into()))?;
                FileId {
                    volume,
                    number: u128::from(number),
                }
            }
        };
        Ok(Facts {
            id,
            length: meta.len(),
            modified: crate::walk::modified_ns(&meta),
            names: u64::from(standard.links),
        })
    }

    /// Open the file that stays: nobody writes to it, renames or deletes it as
    /// long as it is.
    pub(super) fn hold(path: &Path) -> Result<File> {
        OpenOptions::new()
            .access_mode(GENERIC_READ)
            .share_mode(SHARE_READ)
            .custom_flags(OPEN_REPARSE_POINT)
            .open(path)
    }

    /// Open the copy, to read it and to have it go.
    pub(super) fn take(path: &Path) -> Result<File> {
        OpenOptions::new()
            .access_mode(GENERIC_READ | DELETE)
            .share_mode(SHARE_READ)
            .custom_flags(OPEN_REPARSE_POINT)
            .open(path)
    }

    /// Give the open file the name `to`, if that is free.
    fn rename(file: &File, to: &Path) -> Result<()> {
        const FILE_RENAME_INFO: i32 = 3;
        // Whether to replace (no), a folder `to` is relative to (none), the length
        // of the name in bytes, the name.
        #[repr(C)]
        struct Head {
            replace: u32,
            root: *mut c_void,
            length: u32,
            name: [u16; 1],
        }
        let name: Vec<u16> = to.as_os_str().encode_wide().collect();
        let start = std::mem::offset_of!(Head, name);
        // With the zero that ends it.
        let size = (start + 2 * (name.len() + 1)).max(std::mem::size_of::<Head>());
        let mut info = vec![0u64; size.div_ceil(8)];
        let at: *mut u8 = info.as_mut_ptr().cast();
        // SAFETY: all of it lies within `info`, which is zeroed: no replacing, no
        // folder.
        unsafe {
            at.add(std::mem::offset_of!(Head, length))
                .cast::<u32>()
                .write((2 * name.len()) as u32);
            std::ptr::copy_nonoverlapping(name.as_ptr(), at.add(start).cast::<u16>(), name.len());
        }
        set(file, FILE_RENAME_INFO, &info, size)
    }

    /// Delete the open file. At once, where Windows and the file system can: else
    /// its name is free only when the last program has closed it.
    fn delete(file: &File) -> Result<()> {
        const FILE_DISPOSITION_INFO: i32 = 4;
        const FILE_DISPOSITION_INFO_EX: i32 = 21;
        const DELETE_IT: u64 = 1;
        const POSIX_SEMANTICS: u64 = 2;
        const IGNORE_READONLY: u64 = 0x10;
        #[cfg(test)]
        super::tests::refused()?;
        let flags = [DELETE_IT | POSIX_SEMANTICS | IGNORE_READONLY];
        set(file, FILE_DISPOSITION_INFO_EX, &flags, 4)
            .or_else(|_| set(file, FILE_DISPOSITION_INFO, &[DELETE_IT], 1))
    }

    /// Take the name `path` from the kept file, if it has that and another one.
    fn unlink(path: &Path, kept: &Facts) -> std::result::Result<(), Why> {
        let link = take(path)?;
        let now = facts(&link)?;
        if now.id != kept.id || now.names < 2 {
            return Err(Why::Changed);
        }
        Ok(delete(&link)?)
    }

    /// The copy goes, or is where it was and it is said why, or it is said where it is:
    /// a server may let a file be renamed and not deleted, as one that is read-only.
    pub(super) fn end(
        kept: (&Path, &Facts),
        copy: (&Path, &Facts),
        (file, proof, held): (File, Proof, Option<File>),
        end: End,
        aside: Option<&Path>,
        watch: Watch<'_>,
    ) -> std::result::Result<(), Why> {
        if end == End::Delete && proof == Proof::Numbers {
            return Ok(delete(&file)?);
        }
        let beside = match aside {
            Some(aside) => rename(&file, aside).map(|()| aside.to_path_buf())?,
            None => put_aside(copy.0, |to| Ok(rename(&file, to)?))?,
        };
        let back = |why: Why| {
            let done = rename(&file, copy.0);
            Err(done.map_or_else(|_| stranded(copy.0, &beside), |()| why))
        };
        step(watch, Step::Aside, &beside)?;
        if proof == Proof::Name {
            if let Err(why) = two_files(kept) {
                return back(why);
            }
        }
        if end == End::Delete {
            return delete(&file).or_else(|e| back(e.into()));
        }
        if let Err(e) = std::fs::hard_link(kept.0, copy.0) {
            return back(e.into());
        }
        step(watch, Step::Linked, copy.0)?;
        delete(&file).or_else(|e| {
            // While the kept file is held, no name of it can be taken away.
            drop(held);
            match unlink(copy.0, kept.1) {
                Ok(()) => back(e.into()),
                Err(_) => Err(left_over(&e, &beside)),
            }
        })
    }

    fn stranded(path: &Path, at: &Path) -> Why {
        super::stranded(path, at)
    }

    /// Both are open when a copy is destroyed, the kept one so that nobody may
    /// delete it: were they one file, a server would not open the copy to go. A drive
    /// that a program shows can take them for two.
    pub(super) fn proof(
        kept: (&Path, &Facts),
        copy: (&Path, &Facts),
    ) -> std::result::Result<Proof, Why> {
        match (worth(kept.0), worth(copy.0)) {
            (Worth::Number, Worth::Number) => Ok(Proof::Numbers),
            (Worth::Nothing, _) | (_, Worth::Nothing) => {
                // Of one that is gone by now nothing is known either.
                let kept = super::look(kept.0).map_err(super::of_kept);
                let gone = kept.and(super::look(copy.0)).err();
                Err(gone.unwrap_or(Why::PerhapsOneFile))
            }
            _ => Ok(Proof::Name),
        }
    }

    pub(super) fn told_apart(
        kept: (&Path, &Facts),
        copy: (&Path, &Facts),
        proof: Proof,
    ) -> std::result::Result<(), Why> {
        if proof == Proof::Numbers && kept.1.id.volume == copy.1.id.volume {
            return Ok(());
        }
        let _held = hold(kept.0).map_err(|e| super::of_kept(e.into()))?;
        let file = match take(copy.0).map_err(Why::from) {
            Err(Why::InUse) => return Err(Why::PerhapsOneFile),
            done => done?,
        };
        if proof == Proof::Numbers {
            return Ok(());
        }
        let aside = put_aside(copy.0, |to| Ok(rename(&file, to)?))?;
        let two = two_files(kept);
        rename(&file, copy.0).map_err(|_| stranded(copy.0, &aside))?;
        two
    }

    pub(super) fn move_new(
        from: &Path,
        to: &Path,
        want: &Facts,
        _aside: &Path,
        watch: Watch<'_>,
    ) -> std::result::Result<(), Why> {
        // Not to be read, only to be sure that nobody writes to it.
        let file = OpenOptions::new()
            .access_mode(ATTRIBUTES | DELETE)
            .share_mode(SHARE_READ)
            .custom_flags(OPEN_REPARSE_POINT)
            .open(from)?;
        if !want.unchanged(&facts(&file)?) {
            return Err(Why::Changed);
        }
        rename(&file, to)?;
        step(watch, Step::Moved, to)
    }
}

#[cfg(not(windows))]
mod system {
    use super::{
        beside, left_over, put_aside, step, stranded, two_files, End, Facts, FileId, Proof, Step,
        Watch, Why,
    };
    use std::fs::{File, Metadata, OpenOptions};
    use std::io::{Error, ErrorKind, Result};
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    use std::path::Path;

    fn of(meta: &Metadata) -> std::result::Result<Facts, Why> {
        if !meta.is_file() {
            return Err(Why::NotAFile);
        }
        if crate::walk::in_the_cloud(meta) {
            return Err(Why::InTheCloud);
        }
        Ok(Facts {
            id: FileId {
                volume: meta.dev(),
                number: u128::from(meta.ino()),
            },
            length: meta.len(),
            modified: crate::walk::modified_ns(meta),
            names: meta.nlink(),
        })
    }

    pub(super) fn look(path: &Path) -> std::result::Result<Facts, Why> {
        of(&std::fs::symlink_metadata(path)?)
    }

    pub(super) fn facts(file: &File) -> std::result::Result<Facts, Why> {
        of(&file.metadata()?)
    }

    pub(super) fn hold(path: &Path) -> Result<File> {
        OpenOptions::new()
            .read(true)
            // A pipe in its place would be waited for.
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)
    }

    pub(super) fn take(path: &Path) -> Result<File> {
        hold(path)
    }

    /// The file has another name for the moment and cannot be written over there.
    /// Both paths are looked at once more, now that no other program finds it.
    pub(super) fn end(
        kept: (&Path, &Facts),
        copy: (&Path, &Facts),
        (file, ..): (File, Proof, Option<File>),
        end: End,
        aside: Option<&Path>,
        watch: Watch<'_>,
    ) -> std::result::Result<(), Why> {
        // Where the files are another system's, one that is open is not found under
        // its new name.
        drop(file);
        let beside = match aside {
            // Nobody else puts a file there.
            Some(aside) if std::fs::symlink_metadata(aside).is_err() => {
                std::fs::rename(copy.0, aside)?;
                aside.to_path_buf()
            }
            Some(_) => return Err(Why::PlaceTaken),
            None => {
                let second = beside(copy.0, 10);
                put_aside(copy.0, |to| rename_new(copy.0, to, &second, watch))?
            }
        };
        let back = |why: Why| {
            let done = put_back(&beside, copy.0);
            Err(done.map_or_else(|_| stranded(copy.0, &beside), |()| why))
        };
        step(watch, Step::Aside, &beside)?;
        if !look(&beside).is_ok_and(|now| copy.1.unchanged(&now)) {
            return back(Why::Changed);
        }
        if let Err(why) = two_files(kept) {
            return back(why);
        }
        if end == End::Link {
            if let Err(e) = std::fs::hard_link(kept.0, copy.0) {
                return back(e.into());
            }
            step(watch, Step::Linked, copy.0)?;
            if !look(copy.0).is_ok_and(|now| now.id == kept.1.id) {
                return Err(stranded(copy.0, &beside));
            }
        }
        remove(&beside).or_else(|e| match end {
            _ if e.kind() == ErrorKind::NotFound => Err(e.into()),
            End::Delete => back(e.into()),
            // No name can be taken from the kept file here and from no other.
            End::Link => Err(left_over(&e, &beside)),
        })
    }

    fn remove(path: &Path) -> Result<()> {
        #[cfg(test)]
        super::tests::refused()?;
        std::fs::remove_file(path)
    }

    pub(super) fn told_apart(
        kept: (&Path, &Facts),
        copy: (&Path, &Facts),
        proof: Proof,
    ) -> std::result::Result<(), Why> {
        if proof == Proof::Numbers {
            return Ok(());
        }
        let second = beside(copy.0, 10);
        let away = |to: &Path| rename_new(copy.0, to, &second, &super::unwatched);
        let aside = put_aside(copy.0, away)?;
        let two = match look(&aside) {
            Ok(now) if copy.1.unchanged(&now) => two_files(kept),
            _ => Err(Why::Changed),
        };
        put_back(&aside, copy.0).map_err(|_| stranded(copy.0, &aside))?;
        two
    }

    /// What a mount is, for what a file's number is worth there.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(super) enum Mount {
        /// It has its files itself.
        Own,
        /// It shows those of others, each once.
        #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
        Overlay,
        /// It shows those of others, as it remembers them, or nobody knows.
        Another,
    }

    pub(super) fn proof(
        kept: (&Path, &Facts),
        copy: (&Path, &Facts),
    ) -> std::result::Result<Proof, Why> {
        let of = |f: (&Path, &Facts)| mount(f.0, f.1.id.volume);
        let kinds = (of(kept), of(copy));
        let same = kept.1.id.volume == copy.1.id.volume
            // An overlay can have a number for each of its layers.
            || kinds == (Mount::Overlay, Mount::Overlay) && same_mount(kept.0, copy.0);
        proof_for(kinds.0, kinds.1, same).map_err(|why| {
            // Of one that is gone by now nothing is known either.
            let kept = look(kept.0).map_err(super::of_kept);
            kept.and(look(copy.0)).err().unwrap_or(why)
        })
    }

    pub(super) fn proof_for(
        kept: Mount,
        copy: Mount,
        same: bool,
    ) -> std::result::Result<Proof, Why> {
        match (kept, copy) {
            (Mount::Own, Mount::Own) => Ok(Proof::Numbers),
            (Mount::Overlay, Mount::Overlay) if same => Ok(Proof::Numbers),
            // A server can show one file at two paths of its own.
            (Mount::Another, Mount::Another) if same => Ok(Proof::Name),
            _ => Err(Why::PerhapsOneFile),
        }
    }

    /// Whether both are seen through one mount, by its number.
    #[cfg(target_os = "linux")]
    fn same_mount(a: &Path, b: &Path) -> bool {
        use std::os::fd::AsRawFd;
        let number = |p: &Path| {
            let mut how = OpenOptions::new();
            let open = how.read(true).custom_flags(libc::O_PATH | libc::O_NOFOLLOW);
            let open = open.open(p).ok()?;
            let about = format!("/proc/self/fdinfo/{}", open.as_raw_fd());
            let about = std::fs::read_to_string(about).ok()?;
            let line = about.lines().find_map(|l| l.strip_prefix("mnt_id:"))?;
            line.trim().parse::<u64>().ok()
        };
        number(a).is_some_and(|n| number(b) == Some(n))
    }
    #[cfg(not(target_os = "linux"))]
    fn same_mount(_a: &Path, _b: &Path) -> bool {
        false
    }

    #[cfg(target_os = "linux")]
    pub(super) fn mount(path: &Path, device: u64) -> Mount {
        const OVERLAY: u64 = 0x794C_7630;
        // NFS, SMB (three of them), 9p, Ceph, AFS, Coda.
        const SERVERS: [u64; 8] = [
            0x6969,
            0x517B,
            0xFF53_4D42,
            0xFE53_4D42,
            0x0102_1997,
            0x00C3_6400,
            0x5346_414F,
            0x7375_7245,
        ];
        // Those without a device of their own: Btrfs, ZFS, bcachefs, tmpfs, ramfs.
        const OWN: [u64; 5] = [
            0x9123_683E,
            0x2FC1_2FC1,
            0xCA45_1A4E,
            0x0102_1994,
            0x8584_58F6,
        ];
        let Ok(path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
            return Mount::Another;
        };
        // SAFETY: made of plain numbers; a text that ends with a zero.
        let (failed, kind) = unsafe {
            let mut about: libc::statfs = std::mem::zeroed();
            let failed = libc::statfs(path.as_ptr(), &mut about) != 0;
            (failed, about.f_type as u64 & 0xFFFF_FFFF)
        };
        if failed || SERVERS.contains(&kind) {
            Mount::Another
        } else if kind == OVERLAY {
            Mount::Overlay
        // A device number of a disk; a program (FUSE) that reads one has it too.
        } else if libc::major(device as libc::dev_t) != 0 || OWN.contains(&kind) {
            Mount::Own
        } else {
            Mount::Another
        }
    }

    #[cfg(target_os = "macos")]
    pub(super) fn mount(path: &Path, _device: u64) -> Mount {
        const OWN: [&[u8]; 6] = [b"apfs", b"hfs", b"exfat", b"msdos", b"ntfs", b"udf"];
        let Ok(path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
            return Mount::Another;
        };
        // SAFETY: made of plain numbers; a text that ends with a zero.
        let mut about: libc::statfs = unsafe { std::mem::zeroed() };
        // SAFETY: as above.
        if unsafe { libc::statfs(path.as_ptr(), &mut about) } != 0 {
            return Mount::Another;
        }
        // SAFETY: the system ends the name with a zero.
        let name = unsafe { std::ffi::CStr::from_ptr(about.f_fstypename.as_ptr()) };
        if OWN.contains(&name.to_bytes()) {
            Mount::Own
        } else {
            Mount::Another
        }
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    pub(super) fn mount(_path: &Path, _device: u64) -> Mount {
        Mount::Another
    }

    pub(super) fn move_new(
        from: &Path,
        to: &Path,
        want: &Facts,
        aside: &Path,
        watch: Watch<'_>,
    ) -> std::result::Result<(), Why> {
        rename_new(from, to, aside, watch)?;
        if look(to).is_ok_and(|now| want.unchanged(&now)) {
            return step(watch, Step::Moved, to);
        }
        // Another file had come to `from`: it goes back.
        put_back(to, from).map_err(|_| stranded(from, to))?;
        Err(Why::Changed)
    }

    pub(super) fn put_back(from: &Path, to: &Path) -> std::result::Result<(), Why> {
        match rename_exclusive(from, to) {
            Err(e) if unknown(&e) => {
                std::fs::hard_link(from, to)?;
                Ok(std::fs::remove_file(from)?)
            }
            done => Ok(done?),
        }
    }

    /// Rename that fails where something has the new name.
    fn rename_new(
        from: &Path,
        to: &Path,
        aside: &Path,
        watch: Watch<'_>,
    ) -> std::result::Result<(), Why> {
        match rename_exclusive(from, to) {
            Err(e) if unknown(&e) => by_link(from, to, aside, watch),
            done => Ok(done?),
        }
    }

    /// This file system, or this system, cannot do it.
    fn unknown(e: &Error) -> bool {
        matches!(
            e.raw_os_error(),
            Some(libc::EINVAL | libc::ENOSYS | libc::ENOTSUP)
        ) || e.raw_os_error() == Some(libc::EOPNOTSUPP)
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(super) fn rename_exclusive(from: &Path, to: &Path) -> Result<()> {
        #[cfg(test)]
        if super::tests::WITHOUT_EXCLUSIVE.get() {
            return Err(Error::from_raw_os_error(libc::EINVAL));
        }
        let text = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes());
        let (from, to) = (text(from)?, text(to)?);
        // By its number: not every C library has a function for it.
        // SAFETY: two texts that end with a zero, kept for the call.
        #[cfg(target_os = "linux")]
        let failed = unsafe {
            libc::syscall(
                libc::SYS_renameat2,
                libc::AT_FDCWD,
                from.as_ptr(),
                libc::AT_FDCWD,
                to.as_ptr(),
                libc::RENAME_NOREPLACE,
            )
        } != 0;
        // SAFETY: as above.
        #[cfg(target_os = "macos")]
        let failed =
            unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) } != 0;
        if failed {
            return Err(Error::last_os_error());
        }
        Ok(())
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    fn rename_exclusive(_from: &Path, _to: &Path) -> Result<()> {
        Err(Error::from_raw_os_error(libc::ENOSYS))
    }

    /// The same in two steps: a second name, which is never given over another
    /// file, then the first one goes - by way of `aside`, looked at there, so that
    /// a file that came to `from` in between is not deleted.
    fn by_link(
        from: &Path,
        to: &Path,
        aside: &Path,
        watch: Watch<'_>,
    ) -> std::result::Result<(), Why> {
        std::fs::hard_link(from, to).map_err(|e| match e.kind() {
            ErrorKind::PermissionDenied | ErrorKind::Unsupported => Why::NoSafeMove,
            _ if unknown(&e) => Why::NoSafeMove,
            _ => e.into(),
        })?;
        step(watch, Step::Linked, to)?;
        let why = match drop_name(from, to, aside, watch) {
            // Another file had come to `from`, and is there again: this one moved.
            Ok(()) | Err(Why::Changed) => return Ok(()),
            Err(Why::Stopped) => return Err(Why::Stopped),
            Err(why) => why,
        };
        // The first name stays: then the second one goes again.
        if let (Ok(a), Ok(b)) = (look(from), look(to)) {
            if a.id == b.id {
                std::fs::remove_file(to)?;
            }
        }
        Err(match why {
            Why::PlaceTaken => Why::NoSafeMove,
            why => why,
        })
    }

    /// `path` and `other` are one file: the name `path` goes.
    pub(super) fn drop_name(
        path: &Path,
        other: &Path,
        aside: &Path,
        watch: Watch<'_>,
    ) -> std::result::Result<(), Why> {
        let id = look(other)?.id;
        if std::fs::symlink_metadata(aside).is_ok() {
            return Err(Why::PlaceTaken);
        }
        std::fs::rename(path, aside)?;
        step(watch, Step::Aside, aside)?;
        if look(aside).is_ok_and(|now| now.id == id) {
            return Ok(std::fs::remove_file(aside)?);
        }
        // Somebody else's: back with it, never over another.
        put_back(aside, path).map_err(|_| stranded(path, aside))?;
        Err(Why::Changed)
    }
}

/// `path` and `other` are two names of one file, left by a move that was broken
/// off: the name `path` goes, by way of `aside`.
#[cfg(not(windows))]
pub(crate) fn drop_name(path: &Path, other: &Path, aside: &Path) -> Result<(), Why> {
    system::drop_name(path, other, aside, &unwatched)
}

/// It could not go back: where it is now has to be said.
fn stranded(path: &Path, at: &Path) -> Why {
    Why::System(format!(
        "could not be put back to {}; it is at {}",
        path.display(),
        at.display()
    ))
}

/// The link was made, and what was there before did not go.
fn left_over(why: &std::io::Error, at: &Path) -> Why {
    Why::System(format!(
        "is a hard link now, but the file that was there could not be deleted ({why}); it is at {}",
        at.display()
    ))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::Mutex;

    thread_local! {
        /// As between a disk and a server: nothing tells two files from one.
        pub(crate) static IN_DOUBT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// As on a server: only the name tells them apart.
        pub(crate) static BY_NAME: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// How many deletions the system refuses from now on.
        pub(crate) static REFUSED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
        /// Folders in which nothing can be looked at.
        pub(crate) static UNREADABLE: std::cell::RefCell<Vec<PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    pub(super) fn refused() -> std::io::Result<()> {
        match REFUSED.get() {
            0 => Ok(()),
            n => {
                REFUSED.set(n - 1);
                Err(ErrorKind::PermissionDenied.into())
            }
        }
    }

    #[cfg(unix)]
    thread_local! {
        /// As on a file system that knows no rename which replaces nothing.
        pub(crate) static WITHOUT_EXCLUSIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// Where the tests with files work: a folder of another file system can be
    /// named, to run them there. Otherwise it is one beside the test program.
    pub(crate) fn tmpdir(label: &str) -> PathBuf {
        let base = std::env::var_os("DISKGHOST_TEST_DIR").map(PathBuf::from);
        let base = base.unwrap_or_else(|| {
            let built = std::env::current_exe().unwrap();
            built.with_file_name("tests with files")
        });
        let d = base.join(format!("diskghost-{}-{label}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::canonicalize(&d).unwrap()
    }

    fn names(d: &Path) -> Vec<String> {
        let all = std::fs::read_dir(d).unwrap().flatten();
        let mut all: Vec<_> = all
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        all.sort();
        all
    }

    /// Kept and copy, `length` bytes each, and what they are.
    fn two(d: &Path) -> (PathBuf, Facts, PathBuf, Facts) {
        let (k, c) = (d.join("k"), d.join("c"));
        std::fs::write(&k, [1u8; 9000]).unwrap();
        std::fs::write(&c, [1u8; 9000]).unwrap();
        let facts = (look(&k).unwrap(), look(&c).unwrap());
        (k, facts.0, c, facts.1)
    }

    /// Whether this file system knows a rename that replaces nothing.
    #[cfg(target_os = "linux")]
    pub(crate) fn knows_exclusive(d: &Path) -> bool {
        let (a, b) = (d.join("one"), d.join("two"));
        std::fs::write(&a, b"x").unwrap();
        let knows = super::system::rename_exclusive(&a, &b).is_ok();
        let _ = (std::fs::remove_file(&a), std::fs::remove_file(&b));
        knows
    }

    /// Whether this file system can give a file a second name.
    pub(crate) fn links(d: &Path) -> bool {
        let (a, b) = (d.join("one"), d.join("two"));
        std::fs::write(&a, b"x").unwrap();
        let can = std::fs::hard_link(&a, &b).is_ok();
        let _ = (std::fs::remove_file(&a), std::fs::remove_file(&b));
        can
    }

    #[test]
    fn what_is_equal_goes_and_nothing_is_left_beside_it() {
        let d = tmpdir("destroy");
        let can_link = links(&d);
        each_way(|| {
            // In two steps it is a second name that is given.
            if !can_link && two_steps() {
                return;
            }
            for end in [End::Delete, End::Link] {
                let (k, kf, c, cf) = two(&d);
                let done = destroy((&k, &kf), (&c, &cf), end, &unwatched);
                if end == End::Link && !can_link {
                    assert!(done.is_err());
                    assert_eq!(std::fs::read(&c).unwrap(), [1u8; 9000]);
                } else {
                    assert_eq!(done, Ok(()));
                    match end {
                        End::Delete => assert!(!c.exists()),
                        End::Link => assert_eq!(look(&c).unwrap().id, look(&k).unwrap().id),
                    }
                }
                assert!(
                    names(&d).iter().all(|n| n == "k" || n == "c"),
                    "{:?}",
                    names(&d)
                );
                std::fs::remove_file(&k).unwrap();
                let _ = std::fs::remove_file(&c);
            }
        });
        std::fs::remove_dir_all(&d).ok();
    }

    /// Stopped dead at each step: the content of the copy is still there, under its
    /// name or the one beside it - or its place is taken by the kept file.
    #[test]
    fn stopped_anywhere_no_content_is_lost() {
        let d = tmpdir("stopped");
        let can_link = links(&d);
        each_way(|| {
            // In two steps it is a second name that is given.
            if !can_link && two_steps() {
                return;
            }
            for end in [End::Delete, End::Link] {
                for at in [Step::Looked, Step::Aside, Step::Linked] {
                    let (k, kf, c, cf) = two(&d);
                    let reached = Mutex::new(false);
                    let watch = |s: Step, _: &Path| {
                        *reached.lock().unwrap() |= s == at;
                        s != at
                    };
                    let done = destroy((&k, &kf), (&c, &cf), end, &watch);
                    if reached.into_inner().unwrap() {
                        assert_eq!(done, Err(Why::Stopped), "{end:?} {at:?}");
                        let copies = names(&d).into_iter().filter(|n| n != "k");
                        let whole =
                            copies.filter(|n| std::fs::read(d.join(n)).unwrap() == [1u8; 9000]);
                        assert!(whole.count() > 0, "{end:?} {at:?}: {:?}", names(&d));
                    } else {
                        assert!(done.is_ok() || !can_link, "{end:?} {at:?} {done:?}");
                    }
                    assert_eq!(std::fs::read(&k).unwrap(), [1u8; 9000]);
                    for n in names(&d) {
                        std::fs::remove_file(d.join(n)).unwrap();
                    }
                }
            }
        });
        std::fs::remove_dir_all(&d).ok();
    }

    /// Between the compare and the act: Windows lets nobody in; elsewhere what came
    /// in is seen, and the copy goes back.
    #[test]
    fn a_change_after_the_compare_is_seen() {
        let d = tmpdir("late");
        type Change = fn(&Path) -> std::io::Result<()>;
        let changes: [(Change, Why); 3] = [
            (|d| std::fs::remove_file(d.join("k")), Why::OneFileTwoPaths),
            (|d| std::fs::write(d.join("k"), b"new"), Why::KeptChanged),
            (|d| std::fs::write(d.join("c"), b"new"), Why::Changed),
        ];
        for (change, why) in changes {
            let (k, kf, c, cf) = two(&d);
            let refused = Mutex::new(false);
            let watch = |s: Step, _: &Path| {
                if s == Step::Looked {
                    *refused.lock().unwrap() = change(&d).is_err();
                }
                true
            };
            let done = destroy((&k, &kf), (&c, &cf), End::Delete, &watch);
            if refused.into_inner().unwrap() {
                assert!(cfg!(windows) && done.is_ok() && k.exists(), "{done:?}");
            } else {
                assert_eq!(done, Err(why));
                assert!(c.exists());
            }
            assert!(
                names(&d).iter().all(|n| n == "k" || n == "c"),
                "{:?}",
                names(&d)
            );
            for n in names(&d) {
                std::fs::remove_file(d.join(n)).unwrap();
            }
        }
        std::fs::remove_dir_all(&d).ok();
    }

    /// Whether a move is made in two steps now.
    fn two_steps() -> bool {
        #[cfg(unix)]
        return WITHOUT_EXCLUSIVE.get();
        #[cfg(not(unix))]
        return false;
    }

    /// Each way a file can be moved without replacing another.
    fn each_way(test: impl Fn()) {
        test();
        BY_NAME.set(true);
        test();
        BY_NAME.set(false);
        #[cfg(unix)]
        {
            WITHOUT_EXCLUSIVE.set(true);
            test();
            WITHOUT_EXCLUSIVE.set(false);
        }
    }

    #[test]
    fn a_move_never_replaces() {
        let d = tmpdir("move");
        let can_link = links(&d);
        each_way(|| {
            let (_, _, c, cf) = two(&d);
            let to = d.join("to");
            std::fs::write(&to, b"mine").unwrap();
            assert!(move_new(&c, &to, &cf, &beside(&c, 0), &unwatched).is_err());
            assert_eq!(std::fs::read(&to).unwrap(), b"mine");
            assert_eq!(std::fs::read(&c).unwrap(), [1u8; 9000]);
            std::fs::remove_file(&to).unwrap();
            match move_new(&c, &to, &cf, &beside(&c, 0), &unwatched) {
                Ok(()) => {
                    assert!(!c.exists());
                    assert_eq!(std::fs::read(&to).unwrap(), [1u8; 9000]);
                }
                Err(why) => {
                    assert!(why == Why::NoSafeMove && !can_link, "{why:?}");
                    assert!(c.exists() && !to.exists());
                }
            }
            for n in names(&d) {
                std::fs::remove_file(d.join(n)).unwrap();
            }
        });
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn only_the_file_that_was_looked_at_moves() {
        let d = tmpdir("other");
        each_way(|| {
            let (_, _, c, cf) = two(&d);
            // As a program saves: written beside it, then renamed over it.
            std::fs::write(d.join("new"), [2u8; 9000]).unwrap();
            std::fs::rename(d.join("new"), &c).unwrap();
            assert!(move_new(&c, &d.join("to"), &cf, &beside(&c, 0), &unwatched).is_err());
            assert_eq!(std::fs::read(&c).unwrap(), [2u8; 9000]);
            assert_eq!(names(&d), ["c", "k"]);
        });
        std::fs::remove_dir_all(&d).ok();
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_comes_between_the_two_steps_stays() {
        let d = tmpdir("between");
        if links(&d) {
            WITHOUT_EXCLUSIVE.set(true);
            let (_, _, c, cf) = two(&d);
            let watch = |s: Step, _: &Path| {
                if s == Step::Linked {
                    std::fs::write(d.join("new"), b"another").unwrap();
                    std::fs::rename(d.join("new"), &c).unwrap();
                }
                true
            };
            assert_eq!(
                move_new(&c, &d.join("to"), &cf, &beside(&c, 0), &watch),
                Ok(())
            );
            assert_eq!(std::fs::read(&c).unwrap(), b"another");
            assert_eq!(std::fs::read(d.join("to")).unwrap(), [1u8; 9000]);
            assert_eq!(names(&d), ["c", "k", "to"]);
            WITHOUT_EXCLUSIVE.set(false);
        }
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn odd_names_and_long_paths() {
        let d = tmpdir("odd");
        let mut deep = d.clone();
        // Beyond the 260 letters old Windows calls end at.
        while deep.as_os_str().len() < 400 {
            deep.push("a folder with a long name");
        }
        std::fs::create_dir_all(&deep).unwrap();
        #[cfg_attr(target_os = "macos", allow(unused_mut))]
        let mut all = vec!["ends with a dot.", "ends with a space ", "ünï ☃ 名"]
            .into_iter()
            .map(std::ffi::OsString::from)
            .collect::<Vec<_>>();
        #[cfg(windows)]
        all.push(std::os::windows::ffi::OsStringExt::from_wide(&[
            0x61, 0xD800, 0x62,
        ]));
        #[cfg(target_os = "linux")]
        all.push(std::os::unix::ffi::OsStringExt::from_vec(vec![
            0x61, 0xFF, 0x62,
        ]));
        for name in all {
            let (from, to) = (deep.join(&name), d.join(&name));
            // A file system may refuse a name; then there is no such file either.
            if std::fs::write(&from, b"odd").is_err() {
                continue;
            }
            let facts = look(&from).unwrap();
            if move_new(&from, &to, &facts, &beside(&from, 0), &unwatched).is_ok() {
                assert!(!from.exists());
                assert_eq!(std::fs::read(&to).unwrap(), b"odd");
            }
        }
        std::fs::remove_dir_all(&d).ok();
    }

    /// In doubt nothing is removed, and it is said which copy stays and why.
    #[test]
    fn in_doubt_a_copy_stays_and_is_named() {
        use crate::{reclaim, ReclaimAction::*};
        let d = tmpdir("doubt");
        let (k, kf, c, cf) = two(&d);
        let seen = |path: &Path, facts: &Facts| Seen {
            path: path.to_path_buf(),
            modified: Some(facts.modified),
        };
        for action in [Delete, Trash, Hardlink] {
            for dry_run in [true, false] {
                IN_DOUBT.set(true);
                let copies = [seen(&c, &cf)];
                let r = reclaim(&d, &seen(&k, &kf), &copies, 9_000, action, dry_run);
                IN_DOUBT.set(false);
                assert_eq!((r.removed, r.reclaimed, r.errors.len()), (0, 0, 1));
                assert!(r.left[0].in_doubt());
                let json = serde_json::to_value(&r).unwrap();
                let left = &json["left"][0];
                assert_eq!(left["path"], c.to_str().unwrap());
                assert_eq!(left["kept"], k.to_str().unwrap());
                assert_eq!(left["reason"], "perhaps_one_file");
                assert!(left["why"].as_str().unwrap().contains("another mount"));
                assert_eq!((look(&k), look(&c)), (Ok(kf), Ok(cf)));
            }
        }
        // Another reason is no doubt.
        std::fs::remove_file(&k).unwrap();
        let r = reclaim(&d, &seen(&k, &kf), &[seen(&c, &cf)], 9_000, Delete, false);
        assert!(r.left[0].reason == Why::KeptGone && !r.left[0].in_doubt());
        std::fs::remove_dir_all(&d).ok();
    }

    /// Asked by the name alone the copy is away for a moment, and back as it was.
    #[cfg(unix)]
    #[test]
    fn two_files_are_told_apart_by_their_names() {
        let d = tmpdir("byname");
        let can_link = links(&d);
        each_way(|| {
            if !can_link && two_steps() {
                return;
            }
            let (k, kf, c, cf) = two(&d);
            let ask = || super::system::told_apart((&k, &kf), (&c, &cf), Proof::Name);
            assert_eq!(ask(), Ok(()));
            assert_eq!((look(&k).unwrap(), look(&c).unwrap()), (kf, cf));
            assert_eq!(names(&d), ["c", "k"]);
            std::fs::remove_file(&k).unwrap();
            assert_eq!(ask(), Err(Why::OneFileTwoPaths));
            assert_eq!(look(&c).unwrap(), cf);
            assert_eq!(names(&d), ["c"]);
            std::fs::remove_file(&c).unwrap();
        });
        std::fs::remove_dir_all(&d).ok();
    }

    /// A drive that a program shows opens one file twice, as if it were two. Here the
    /// kept one goes away when the copy has its other name, as it would there.
    #[cfg(windows)]
    #[test]
    fn a_copy_that_was_the_kept_file_goes_back_by_its_name() {
        let d = tmpdir("wasthekept");
        for end in [End::Delete, End::Link] {
            for aside in [None, Some(d.join("aside"))] {
                for taken in [false, true] {
                    let (k, kf, c, cf) = two(&d);
                    let open = (super::system::take(&c).unwrap(), Proof::Name, None);
                    let watch = |s: Step, at: &Path| {
                        assert_eq!(s, Step::Aside, "nothing more was done");
                        assert!(at.exists() && !c.exists());
                        std::fs::remove_file(&k).unwrap();
                        if taken {
                            std::fs::write(&c, b"theirs").unwrap();
                        }
                        true
                    };
                    let (kept, copy) = ((&*k, &kf), (&*c, &cf));
                    let done = super::system::end(kept, copy, open, end, aside.as_deref(), &watch);
                    let Err(why) = done else {
                        panic!("{end:?}: it went");
                    };
                    let there = if taken {
                        // It is said where the file is now.
                        let names = names(&d);
                        let at = names.iter().find(|n| *n != "c").unwrap();
                        assert!(why.to_string().contains(d.join(at).to_str().unwrap()));
                        assert_eq!(std::fs::read(&c).unwrap(), b"theirs");
                        d.join(at)
                    } else {
                        assert_eq!(why, Why::OneFileTwoPaths);
                        assert_eq!(names(&d), ["c"]);
                        c.clone()
                    };
                    assert_eq!(look(&there).unwrap(), cf);
                    assert!(std::fs::read(&there).unwrap() == [1u8; 9000]);
                    for n in names(&d) {
                        std::fs::remove_file(d.join(n)).unwrap();
                    }
                }
            }
        }
        std::fs::remove_dir_all(&d).ok();
    }

    /// A server lets a read-only file be renamed and not deleted: the copy is where it
    /// was then, or it is said where it is.
    #[test]
    fn a_copy_that_cannot_be_deleted_goes_back() {
        let d = tmpdir("refused");
        let can_link = links(&d);
        for end in [End::Delete, End::Link] {
            if end == End::Link && !can_link {
                continue;
            }
            // How many deletions fail: the copy's, and that of the link in its place.
            for refused in [1, 2] {
                for taken in [false, true] {
                    let (k, kf, c, cf) = two(&d);
                    let watch = |s: Step, _: &Path| {
                        // Somebody else puts a file in its place.
                        if taken && s == Step::Aside && end == End::Delete {
                            std::fs::write(&c, b"theirs").unwrap();
                        }
                        true
                    };
                    BY_NAME.set(true);
                    REFUSED.set(refused);
                    let done = destroy((&k, &kf), (&c, &cf), end, &watch);
                    BY_NAME.set(false);
                    REFUSED.set(0);
                    let Err(Why::System(why)) = done else {
                        panic!("{end:?}: {done:?}");
                    };
                    let undone = match end {
                        End::Delete => !taken,
                        End::Link => cfg!(windows) && refused == 1,
                    };
                    let there = if undone {
                        assert_eq!(names(&d), ["c", "k"], "{end:?} {refused}");
                        assert!(!why.contains("dghtmp"), "{why}");
                        c.clone()
                    } else {
                        assert_eq!(names(&d), ["c", "c.dghtmp", "k"], "{end:?} {refused}");
                        let at = d.join("c.dghtmp");
                        assert!(why.contains(at.to_str().unwrap()), "{why}");
                        at
                    };
                    assert_eq!(look(&there).unwrap(), cf);
                    assert!(std::fs::read(&there).unwrap() == [1u8; 9000]);
                    let kept = look(&k).unwrap();
                    assert!(kept.unchanged(&kf) || kept.names == 2);
                    if end == End::Link && !undone {
                        assert_eq!(look(&c).unwrap().id, kf.id);
                    }
                    for n in names(&d) {
                        std::fs::remove_file(d.join(n)).unwrap();
                    }
                }
            }
        }
        std::fs::remove_dir_all(&d).ok();
    }

    /// Before it goes to the trash, where nothing asks any more.
    #[cfg(windows)]
    #[test]
    fn a_copy_is_told_apart_by_its_name() {
        let d = tmpdir("bynamehere");
        let (k, kf, c, cf) = two(&d);
        let ask = |kept: &Path, proof| super::system::told_apart((kept, &kf), (&c, &cf), proof);
        assert_eq!(ask(&k, Proof::Numbers), Ok(()));
        assert_eq!(ask(&k, Proof::Name), Ok(()));
        // Held open under one path, it does not open to go under the other.
        assert_eq!(ask(&c, Proof::Name), Err(Why::PerhapsOneFile));
        assert_eq!((look(&k).unwrap(), look(&c).unwrap()), (kf, cf));
        assert_eq!(names(&d), ["c", "k"]);
        std::fs::remove_dir_all(&d).ok();
    }

    #[cfg(unix)]
    #[test]
    fn what_a_number_is_worth() {
        use super::system::{mount, proof_for, Mount::*};
        let no = Err(Why::PerhapsOneFile);
        for (kept, copy, same, want) in [
            (Own, Own, true, Ok(Proof::Numbers)),
            (Own, Own, false, Ok(Proof::Numbers)),
            (Overlay, Overlay, true, Ok(Proof::Numbers)),
            (Overlay, Overlay, false, no.clone()),
            (Own, Overlay, false, no.clone()),
            (Own, Overlay, true, no.clone()),
            (Overlay, Own, false, no.clone()),
            (Own, Another, true, no.clone()),
            (Another, Another, true, Ok(Proof::Name)),
            (Another, Another, false, no.clone()),
            (Own, Another, false, no.clone()),
            (Another, Overlay, false, no),
        ] {
            assert_eq!(
                proof_for(kept, copy, same),
                want,
                "{kept:?} {copy:?} {same}"
            );
        }
        // The disk this is built on has its files itself, if it is one.
        if std::env::var_os("DISKGHOST_TEST_DIR").is_none() {
            let d = tmpdir("worth");
            let (k, kf, ..) = two(&d);
            assert_ne!(mount(&k, kf.id.volume), Another);
            std::fs::remove_dir_all(&d).ok();
        }
    }

    /// The real thing: a folder an overlay is made of and what it shows, both below
    /// the folder that is cleaned up.
    #[cfg(target_os = "linux")]
    #[test]
    fn as_root_a_file_an_overlay_shows_is_not_its_own_copy() {
        use crate::as_root::{asked, Mounted};
        use crate::{reclaim, ReclaimAction};
        if !asked() {
            return;
        }
        let d = tmpdir("overlay");
        let at = |p: &str| d.join(p).display().to_string();
        // In the second the layers are two file systems, in the last the folder that
        // is written to has a file's rights alone, and its content is the lower one's.
        for (nth, metacopy) in [(0, "off"), (1, "off"), (2, "on")] {
            for part in ["lower", "over", "shown"] {
                std::fs::create_dir_all(d.join(part)).unwrap();
            }
            let memory = ["-t", "tmpfs", "-o", "size=1m", "tmpfs"];
            let other = (nth == 1).then(|| Mounted::new(&memory, &d.join("over")));
            std::fs::create_dir_all(d.join("over/upper")).unwrap();
            std::fs::create_dir_all(d.join("over/work")).unwrap();
            std::fs::write(d.join("lower/f"), [1; 9_000]).unwrap();
            let dirs = [
                ("lower", "lower"),
                ("upper", "over/upper"),
                ("work", "over/work"),
            ];
            let dirs = dirs.map(|(o, p)| format!("{o}dir={}", at(p))).join(",");
            let how = format!("{dirs},metacopy={metacopy}");
            let overlay = ["-t", "overlay", "overlay", "-o", &how];
            let mounted = Mounted::new(&overlay, &d.join("shown"));
            // It gets a place in the upper folder.
            let shown = d.join("shown/f");
            let rights: std::fs::Permissions = std::os::unix::fs::PermissionsExt::from_mode(0o600);
            std::fs::set_permissions(&shown, rights).unwrap();
            // In what is shown there is a copy, and one of the file that lies lower.
            std::fs::write(d.join("shown/copy"), [1; 9_000]).unwrap();
            let seen = |p: &str| Seen {
                path: d.join(p),
                modified: Some(look(&d.join(p)).unwrap().modified),
            };
            let run = |kept: &str, copy: &str, action| {
                let r = reclaim(&d, &seen(kept), &[seen(copy)], 9_000, action, false);
                (r.removed, r.errors.join(" "))
            };
            let mut left = Vec::new();
            for action in [ReclaimAction::Delete, ReclaimAction::Trash] {
                for layer in ["lower/f", "over/upper/f"] {
                    if std::fs::read(d.join(layer)).is_ok_and(|c| c == [1; 9_000]) {
                        left.push(run("shown/f", layer, action));
                        left.push(run(layer, "shown/f", action));
                    }
                }
            }
            let real = run("shown/f", "shown/copy", ReclaimAction::Delete);
            // What is read must not come from memory.
            drop(mounted);
            let mounted = Mounted::new(&overlay, &d.join("shown"));
            let content = std::fs::read(&shown).ok();
            drop(mounted);
            drop(other);
            assert!(left.len() >= 4, "{nth}: {left:?}");
            for (removed, errors) in left {
                assert!(removed == 0, "{nth}: one was removed");
                assert!(
                    errors.contains("may be the kept file itself"),
                    "{nth}: {errors}"
                );
            }
            assert_eq!(real, (1, String::new()), "{nth}");
            assert_eq!(content.as_deref(), Some(&[1; 9_000][..]), "{nth}");
            for part in ["lower", "over"] {
                std::fs::remove_dir_all(d.join(part)).unwrap();
            }
        }
        std::fs::remove_dir_all(&d).ok();
    }

    /// What is wrong with the file that stays is not said of the copy.
    #[test]
    fn it_is_said_which_of_the_two_it_is() {
        for why in [
            Why::Gone,
            Why::Changed,
            Why::NotAFile,
            Why::BehindALink,
            Why::InTheCloud,
            Why::InUse,
            Why::System("no".into()),
        ] {
            assert!(!why.is_of_kept(), "{why:?}");
            let kept = of_kept(why);
            assert!(kept.is_of_kept(), "{kept:?}");
            assert!(kept.to_string().contains("the file to keep"), "{kept}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_file_somebody_writes_to_stays() {
        let d = tmpdir("open");
        let (k, kf, c, cf) = two(&d);
        let writer = File::options().append(true).open(&k).unwrap();
        let done = destroy((&k, &kf), (&c, &cf), End::Delete, &unwatched);
        assert_eq!(done, Err(Why::KeptInUse));
        let read = Witness::read(&k, &Progress::default());
        assert_eq!(read.err(), Some(Why::KeptInUse));
        drop(writer);
        let writer = File::options().append(true).open(&c).unwrap();
        assert_eq!(
            move_new(&c, &d.join("to"), &cf, &beside(&c, 0), &unwatched),
            Err(Why::InUse)
        );
        let done = destroy((&k, &kf), (&c, &cf), End::Delete, &unwatched);
        assert_eq!(done, Err(Why::InUse));
        drop(writer);
        assert_eq!(
            destroy((&k, &kf), (&c, &cf), End::Delete, &unwatched),
            Ok(())
        );
        std::fs::remove_dir_all(&d).ok();
    }
}
