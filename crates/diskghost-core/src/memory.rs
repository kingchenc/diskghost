//! How the files of a drive are kept: every file with its length, its room on the
//! disk, its time, its number and, where it was ever read, its hashes.
//!
//! A drive has a folder with two files for that. `files` holds all of them, as one
//! piece; `more` holds what was learned since, a piece for each time, and is worked
//! into the first once it has grown to a quarter of it. So a scan of one folder, or
//! a search that read a hundred files, does not write a whole drive again. `files` has
//! a number of its own, and each piece in `more` is bound to it: stopped after `files`
//! was written anew, and before `more` was taken away, its pieces are none any more.
//!
//! A piece is sorted by folder and by name, its names front-coded, all of it one zstd
//! stream. An entry says what a file is now, or that it is gone; of several pieces
//! the later one is right. Pieces are read as streams, all at once, so what this needs
//! of memory does not hang on how many files a drive has.
//!
//! A folder's key is its path below the volume's root with a zero between the names:
//! no name has one, and what is below a folder lies together.

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{BufRead, BufReader, Error, ErrorKind, Read, Result, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::dupes::replace_with;
use crate::snapshot::{get_varint, put_varint};

const FILES: &str = "files";
const MORE: &str = "more";
/// Its number comes next, [`NUMBER`] bytes long, and what that is held against: with
/// another number all of `more` would belong to other `files`. No turned bit makes the
/// next one of it.
const FILES_MAGIC: &[u8; 8] = b"DGDRIVE4";
/// Of version 0.15.0: no number, and the pieces in `more` are bound to nothing.
const FILES_MAGIC_1: &[u8; 8] = b"DGDRIVE1";
const NUMBER: usize = 16;
const ZSTD_LEVEL: i32 = 3;
/// So many pieces are read side by side at most; one more, and they are worked in.
const PIECES_MOST: usize = 24;
/// No name and no path of any system is longer.
const LONGEST: u64 = 1 << 18;

pub(crate) type Hash = [u8; 32];

/// What is known of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Past {
    pub(crate) length: u64,
    /// Its room on the disk.
    pub(crate) disk: u64,
    /// Nanoseconds since 1970; 0 where nobody knows.
    pub(crate) modified: u64,
    /// Its number on its volume, where that has any.
    pub(crate) id: Option<u64>,
    /// It was met by several names.
    pub(crate) several: bool,
    /// BLAKE3 of its two ends, as a search for duplicates compares them, and of all.
    pub(crate) ends: Option<Hash>,
    pub(crate) whole: Option<Hash>,
}

impl Past {
    /// Whether both have one length and one time. That does not make them one file:
    /// another drive's can stand at the same path.
    pub(crate) fn looks_like(&self, other: &Past) -> bool {
        self.modified != 0 && (self.length, self.modified) == (other.length, other.modified)
    }

    /// With what is known of `other`, where that is the same file and was not written
    /// to in between. `now` asks the file itself for its number: some listings say
    /// none, or another one than the file does. In doubt it is not the same.
    pub(crate) fn with_all_of(self, other: &Past, now: impl FnOnce() -> Option<u64>) -> Past {
        if !self.looks_like(other) || other.id.is_none() {
            return self;
        }
        let same = self.id == other.id;
        // Nothing is lost where there is nothing to take over.
        if !same && (other.ends.is_none() || now() != other.id) {
            return self;
        }
        Past {
            id: other.id,
            several: self.several || other.several,
            ends: self.ends.or(other.ends),
            whole: self.whole.or(other.whole),
            ..self
        }
    }
}

// ------------------------------- names -------------------------------

/// A name as it is kept: its bytes; on Windows UTF-8, half a pair of surrogates
/// written as if it were a letter.
pub(crate) fn bytes_of(name: &OsStr, out: &mut Vec<u8>) {
    if let Some(text) = name.to_str() {
        out.extend_from_slice(text.as_bytes());
        return;
    }
    #[cfg(windows)]
    for c in char::decode_utf16(std::os::windows::ffi::OsStrExt::encode_wide(name)) {
        match c {
            Ok(c) => out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes()),
            Err(half) => {
                let n = half.unpaired_surrogate();
                out.extend([
                    0xE0 | (n >> 12) as u8,
                    0x80 | (n >> 6 & 0x3F) as u8,
                    0x80 | (n & 0x3F) as u8,
                ]);
            }
        }
    }
    #[cfg(not(windows))]
    out.extend_from_slice(name.as_encoded_bytes());
}

pub(crate) fn name_of(bytes: &[u8]) -> OsString {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.into();
    }
    #[cfg(unix)]
    return std::os::unix::ffi::OsStringExt::from_vec(bytes.to_vec());
    #[cfg(windows)]
    {
        let (mut wide, mut rest) = (Vec::<u16>::new(), bytes);
        while !rest.is_empty() {
            let (good, bad) = match std::str::from_utf8(rest) {
                Ok(text) => (text, 0),
                Err(e) => (
                    std::str::from_utf8(&rest[..e.valid_up_to()]).unwrap_or_default(),
                    e.error_len().unwrap_or(rest.len() - e.valid_up_to()),
                ),
            };
            wide.extend(good.encode_utf16());
            rest = &rest[good.len()..];
            if let [0xED, b @ 0xA0..=0xBF, c @ 0x80..=0xBF, ..] = *rest {
                wide.push(0xD000 | u16::from(b & 0x3F) << 6 | u16::from(c & 0x3F));
                rest = &rest[3..];
            } else if bad > 0 {
                // From another system, where a name is bytes: no name here has them.
                wide.push(char::REPLACEMENT_CHARACTER as u16);
                rest = &rest[bad..];
            }
        }
        std::os::windows::ffi::OsStringExt::from_wide(&wide)
    }
    #[cfg(not(any(unix, windows)))]
    String::from_utf8_lossy(bytes).into_owned().into()
}

/// The key of the folder at `below`, a path below another. Nothing where it is none.
pub(crate) fn key_of(below: &Path) -> Option<Vec<u8>> {
    let mut key = Vec::with_capacity(below.as_os_str().len());
    for c in below.components() {
        let Component::Normal(name) = c else {
            return None;
        };
        if !key.is_empty() {
            key.push(0);
        }
        bytes_of(name, &mut key);
    }
    Some(key)
}

/// Its path below that other one.
pub(crate) fn path_of(key: &[u8]) -> PathBuf {
    let names = key.split(|b| *b == 0).filter(|n| !n.is_empty());
    names.map(name_of).collect()
}

/// Whether the folder `key` is `above` or below it.
pub(crate) fn is_within(key: &[u8], above: &[u8]) -> bool {
    above.is_empty()
        || key
            .strip_prefix(above)
            .is_some_and(|rest| rest.is_empty() || rest[0] == 0)
}

/// The key of what `below` names in the folder `above`.
pub(crate) fn joined(above: &[u8], below: &[u8]) -> Vec<u8> {
    match (above, below) {
        ([], all) | (all, []) => all.to_vec(),
        _ => [above, &[0], below].concat(),
    }
}

// ------------------------------- a piece -------------------------------

const END: u8 = 0;
const FOLDER: u8 = 1;
const GONE: u8 = 2;
const FILE: u8 = 0x80;
const HAS_ID: u8 = 1;
const SEVERAL: u8 = 2;
const HAS_ENDS: u8 = 4;
const HAS_WHOLE: u8 = 8;
/// The hash of the whole is that of the ends: a small file is all ends.
const WHOLE_IS_ENDS: u8 = 16;
/// Its room on the disk is its length in blocks of 4096.
const IN_BLOCKS: u8 = 32;

fn in_blocks(length: u64) -> u64 {
    length.div_ceil(4096).saturating_mul(4096)
}

/// Write down a file's facts.
pub(crate) fn put_facts(out: &mut Vec<u8>, p: &Past) {
    let blocks = p.disk == in_blocks(p.length);
    let same = p.whole.is_some() && p.whole == p.ends;
    let flags = [
        (p.id.is_some(), HAS_ID),
        (p.several, SEVERAL),
        (p.ends.is_some(), HAS_ENDS),
        (p.whole.is_some(), HAS_WHOLE),
        (same, WHOLE_IS_ENDS),
        (blocks, IN_BLOCKS),
    ];
    let flags = flags.iter().filter(|f| f.0).fold(FILE, |all, f| all | f.1);
    out.push(flags);
    put_varint(out, p.length);
    if !blocks {
        put_varint(out, p.disk);
    }
    out.extend_from_slice(&p.modified.to_le_bytes());
    if let Some(id) = p.id {
        put_varint(out, id);
    }
    if let Some(ends) = p.ends {
        out.extend_from_slice(&ends);
    }
    if let Some(whole) = p.whole.filter(|_| !same) {
        out.extend_from_slice(&whole);
    }
}

fn number(r: &mut impl BufRead) -> Result<u64> {
    get_varint(r).map_err(|_| damaged())
}

fn byte(r: &mut impl BufRead) -> Result<u8> {
    let mut b = [0];
    r.read_exact(&mut b)?;
    Ok(b[0])
}

/// What [`put_facts`] wrote; `flags` is its first byte.
pub(crate) fn get_facts(r: &mut impl BufRead, flags: u8) -> Result<Past> {
    let has = |f| flags & f != 0;
    let hash = |r: &mut dyn BufRead| {
        let mut hash = [0; 32];
        r.read_exact(&mut hash)?;
        Ok::<_, Error>(hash)
    };
    let length = number(r)?;
    let disk = if has(IN_BLOCKS) {
        in_blocks(length)
    } else {
        number(r)?
    };
    let mut time = [0; 8];
    r.read_exact(&mut time)?;
    let id = if has(HAS_ID) { Some(number(r)?) } else { None };
    let ends = if has(HAS_ENDS) { Some(hash(r)?) } else { None };
    let whole = match (has(HAS_WHOLE), has(WHOLE_IS_ENDS)) {
        (false, _) => None,
        (true, true) => ends,
        (true, false) => Some(hash(r)?),
    };
    Ok(Past {
        length,
        disk,
        modified: u64::from_le_bytes(time),
        id,
        several: has(SEVERAL),
        ends,
        whole,
    })
}

pub(crate) fn damaged() -> Error {
    Error::new(
        ErrorKind::InvalidData,
        "what is remembered of the drive is damaged",
    )
}

/// Writes a piece. What it is given has to come in order.
pub(crate) struct Writer<W: Write> {
    out: zstd::stream::write::Encoder<'static, W>,
    folder: Vec<u8>,
    name: Vec<u8>,
    begun: bool,
    line: Vec<u8>,
    /// How many entries it has.
    pub(crate) count: u64,
}

impl<W: Write> Writer<W> {
    pub(crate) fn new(out: W) -> Result<Writer<W>> {
        let mut out = zstd::stream::write::Encoder::new(out, ZSTD_LEVEL)?;
        out.include_checksum(true)?;
        Ok(Writer {
            out,
            folder: Vec::new(),
            name: Vec::new(),
            begun: false,
            line: Vec::new(),
            count: 0,
        })
    }

    /// `facts`: nothing for a file that is gone.
    pub(crate) fn put(&mut self, folder: &[u8], name: &[u8], facts: Option<&Past>) -> Result<()> {
        self.line.clear();
        if !self.begun || folder != self.folder {
            self.begun = true;
            self.line.push(FOLDER);
            coded(&mut self.line, &mut self.folder, folder);
            self.name.clear();
        }
        match facts {
            None => self.line.push(GONE),
            Some(facts) => put_facts(&mut self.line, facts),
        }
        coded(&mut self.line, &mut self.name, name);
        self.count += 1;
        self.out.write_all(&self.line)
    }

    pub(crate) fn finish(mut self) -> Result<W> {
        self.out.write_all(&[END])?;
        self.out.finish()
    }
}

/// `text` as what it shares with the one `before`, and the rest.
fn coded(out: &mut Vec<u8>, before: &mut Vec<u8>, text: &[u8]) {
    let shared = before.iter().zip(text).take_while(|(a, b)| a == b).count();
    put_varint(out, shared as u64);
    put_varint(out, (text.len() - shared) as u64);
    out.extend_from_slice(&text[shared..]);
    before.truncate(shared);
    before.extend_from_slice(&text[shared..]);
}

fn decoded(r: &mut impl BufRead, text: &mut Vec<u8>) -> Result<()> {
    let (shared, more) = (number(r)?, number(r)?);
    if shared > text.len() as u64 || more > LONGEST {
        return Err(damaged());
    }
    text.truncate(shared as usize);
    let from = text.len();
    text.resize(from + more as usize, 0);
    r.read_exact(&mut text[from..])
}

type Source = Box<dyn BufRead + Send>;

struct Piece {
    from: BufReader<zstd::stream::read::Decoder<'static, Source>>,
    folder: Vec<u8>,
    name: Vec<u8>,
    /// Nothing: the file is gone.
    facts: Option<Past>,
    done: bool,
}

impl Piece {
    fn new(from: Source) -> Result<Piece> {
        let mut piece = Piece {
            from: BufReader::with_capacity(
                1 << 16,
                zstd::stream::read::Decoder::with_buffer(from)?,
            ),
            folder: Vec::new(),
            name: Vec::new(),
            facts: None,
            done: false,
        };
        piece.advance()?;
        Ok(piece)
    }

    fn advance(&mut self) -> Result<()> {
        if self.done {
            return Ok(());
        }
        let mut what = byte(&mut self.from)?;
        if what == FOLDER {
            decoded(&mut self.from, &mut self.folder)?;
            self.name.clear();
            what = byte(&mut self.from)?;
        }
        self.facts = match what {
            END => {
                // Only there its checksum is held against it.
                if self.from.read(&mut [0])? != 0 {
                    return Err(damaged());
                }
                self.done = true;
                return Ok(());
            }
            GONE => None,
            flags if flags & FILE != 0 => Some(get_facts(&mut self.from, flags)?),
            _ => return Err(damaged()),
        };
        decoded(&mut self.from, &mut self.name)
    }

    fn at(&self) -> (&[u8], &[u8]) {
        (&self.folder, &self.name)
    }
}

// ------------------------------- all of a drive -------------------------------

/// A file: the key of its folder, its name, and what is known of it.
pub(crate) type Remembered<'a> = (&'a [u8], &'a [u8], Past);

/// The files of a drive, one after the other.
pub(crate) struct Memory {
    /// The oldest first.
    pieces: Vec<Piece>,
    folder: Vec<u8>,
    name: Vec<u8>,
    /// Of all that was read: the number of the `files` it is worked into.
    number: blake3::Hasher,
}

impl Memory {
    /// What is kept in `dir`; nothing where nothing is.
    pub(crate) fn open(dir: &Path) -> Result<Memory> {
        // This one first: is it worked into the other in between, then that has all
        // of it, and another number.
        let more = there(std::fs::read(dir.join(MORE)))?.unwrap_or_default();
        let (mut pieces, mut number) = (Vec::new(), Vec::new());
        if let Some(mut files) = there(File::open(dir.join(FILES)))? {
            number = number_of(&mut files)?;
            pieces.push(Piece::new(Box::new(BufReader::with_capacity(
                1 << 18,
                files,
            )))?);
        }
        for part in parts(&more, &number).0 {
            pieces.push(Piece::new(Box::new(std::io::Cursor::new(part.to_vec())))?);
        }
        let mut all = blake3::Hasher::new();
        all.update(&number).update(&more);
        Ok(Memory {
            pieces,
            folder: Vec::new(),
            name: Vec::new(),
            number: all,
        })
    }

    /// The next file: its folder, its name, and what is known of it.
    pub(crate) fn next(&mut self) -> Result<Option<Remembered<'_>>> {
        loop {
            let open = self.pieces.iter().filter(|p| !p.done);
            let Some(first) = open.map(Piece::at).min() else {
                return Ok(None);
            };
            if self.folder != first.0 {
                self.folder.clear();
                self.folder.extend_from_slice(first.0);
            }
            self.name.clear();
            self.name.extend_from_slice(first.1);
            let mut last = None;
            for p in &mut self.pieces {
                if !p.done && p.name == self.name && p.folder == self.folder {
                    last = p.facts;
                    p.advance()?;
                }
            }
            if let Some(facts) = last {
                return Ok(Some((&self.folder, &self.name, facts)));
            }
        }
    }
}

fn there<T>(what: Result<T>) -> Result<Option<T>> {
    match what {
        Ok(what) => Ok(Some(what)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// What stands behind the number of `files`.
fn check_of(number: &[u8]) -> [u8; 8] {
    mark(number, FILES_MAGIC)
}

/// The number of `files`, which is read from its beginning; empty where it has none.
fn number_of(files: &mut File) -> Result<Vec<u8>> {
    let mut magic = [0; 8];
    files.read_exact(&mut magic)?;
    match &magic {
        FILES_MAGIC => {
            let (mut number, mut check) = (vec![0; NUMBER], [0; 8]);
            files.read_exact(&mut number)?;
            files.read_exact(&mut check)?;
            let whole = check == check_of(&number);
            whole.then_some(number).ok_or_else(damaged)
        }
        FILES_MAGIC_1 => Ok(Vec::new()),
        _ => Err(damaged()),
    }
}

/// How much there was in `more`, and which `files` that belonged to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Beside {
    files: String,
    bytes: u64,
}

pub(crate) fn beside(dir: &Path) -> Result<Beside> {
    // This one first, as `Memory::open` does it.
    let more = there(std::fs::read(dir.join(MORE)))?.unwrap_or_default();
    let number = match there(File::open(dir.join(FILES)))? {
        Some(mut files) => number_of(&mut files)?,
        None => Vec::new(),
    };
    Ok(Beside {
        files: number.iter().map(|b| format!("{b:02x}")).collect(),
        bytes: parts(&more, &number).1 as u64,
    })
}

/// Whether the files of a drive that has so many can be read from `dir`, as far as
/// that is seen from the beginning of `files`, and `more` has all it had `last`. More
/// is right: a piece came to it, and the program was stopped before that was written
/// down. So are other `files`: what was in `more` is worked into them.
pub(crate) fn look(dir: &Path, count: u64, last: Option<&Beside>) -> Result<()> {
    if count > 0 && !dir.join(FILES).try_exists()? {
        return Err(damaged());
    }
    let now = beside(dir)?;
    if last.is_some_and(|last| last.files == now.files && last.bytes > now.bytes) {
        return Err(damaged());
    }
    Ok(())
}

/// Whether anything is kept in `dir`, readable or not.
pub(crate) fn is_any(dir: &Path) -> Result<bool> {
    Ok(dir.join(FILES).try_exists()? || dir.join(MORE).try_exists()?)
}

/// What a piece in `more` is told by: it is whole, and belongs to the `files` with
/// that number.
fn mark(number: &[u8], piece: &[u8]) -> [u8; 8] {
    let hash = blake3::Hasher::new()
        .update(number)
        .update(piece)
        .finalize();
    let mut mark = [0; 8];
    mark.copy_from_slice(&hash.as_bytes()[..8]);
    mark
}

/// The pieces in `more` that belong to the `files` with that number, and how much of
/// it they are. What was being written when the program was stopped is none.
fn parts<'a>(more: &'a [u8], number: &[u8]) -> (Vec<&'a [u8]>, usize) {
    let (mut all, mut at) = (Vec::new(), 0);
    while let Some(head) = more.get(at..at + 12) {
        let long = u32::from_le_bytes([head[0], head[1], head[2], head[3]]) as usize;
        let Some(part) = more.get(at + 12..at + 12 + long) else {
            break;
        };
        if mark(number, part) != head[4..] {
            break;
        }
        all.push(part);
        at += 12 + long;
    }
    (all, at)
}

/// Add the piece to what is kept in `dir`. How many files that is now, where all of
/// them were written anew for it. Only one may do that at a time.
pub(crate) fn add(dir: &Path, piece: &[u8]) -> Result<Option<u64>> {
    let long = u32::try_from(piece.len()).ok();
    let (mut files, mut number) = (None, Vec::new());
    if let Some(mut file) = there(File::open(dir.join(FILES)))? {
        files = Some(file.metadata()?.len());
        number = number_of(&mut file)?;
    }
    let more = there(std::fs::read(dir.join(MORE)))?.unwrap_or_default();
    let (all, good) = parts(&more, &number);
    let small = files.is_some_and(|files| (good + piece.len()) as u64 <= files / 4);
    let (Some(long), true, true) = (long, small, all.len() < PIECES_MOST) else {
        return work_in(dir, piece).map(Some);
    };
    let mut file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(MORE))?;
    file.set_len(good as u64)?;
    file.seek(SeekFrom::End(0))?;
    let bytes = [&long.to_le_bytes()[..], &mark(&number, piece), piece].concat();
    file.write_all(&bytes)?;
    file.sync_all()?;
    Ok(None)
}

/// Write all that is kept, and `piece`, as one.
fn work_in(dir: &Path, piece: &[u8]) -> Result<u64> {
    let mut all = Memory::open(dir)?;
    all.pieces
        .push(Piece::new(Box::new(std::io::Cursor::new(piece.to_vec())))?);
    let number = all.number.update(piece).finalize();
    let number = &number.as_bytes()[..NUMBER];
    let mut count = 0;
    replace_with(&dir.join(FILES), |file| {
        file.write_all(FILES_MAGIC)?;
        file.write_all(number)?;
        file.write_all(&check_of(number))?;
        let mut out = Writer::new(std::io::BufWriter::with_capacity(1 << 18, file))?;
        while let Some((folder, name, facts)) = all.next()? {
            out.put(folder, name, Some(&facts))?;
        }
        count = out.count;
        out.finish()?.flush()
    })?;
    there(std::fs::remove_file(dir.join(MORE)))?;
    Ok(count)
}

/// Forget all of it: what cannot be read is of no use, and is learned anew.
pub(crate) fn drop_all(dir: &Path) -> Result<()> {
    for file in [MORE, FILES] {
        there(std::fs::remove_file(dir.join(file)))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::careful::tests::tmpdir;
    use std::collections::BTreeMap;

    fn past(n: u64) -> Past {
        let hash = |on: bool| on.then(|| *blake3::hash(&n.to_le_bytes()).as_bytes());
        let other = |on: bool| on.then(|| *blake3::hash(b"other").as_bytes());
        Past {
            length: n * 1_000,
            disk: if n % 2 == 0 { in_blocks(n * 1_000) } else { n },
            modified: 1_700_000_000_000_000_000 + n,
            id: (n % 3 == 0).then_some(n << 40),
            several: n % 5 == 0,
            ends: hash(n % 4 > 0),
            whole: if n % 4 == 2 {
                hash(true)
            } else {
                other(n % 4 == 3)
            },
        }
    }

    type All = BTreeMap<(Vec<u8>, Vec<u8>), Past>;

    fn piece(all: &[(&str, &str, Option<Past>)]) -> Vec<u8> {
        let mut all: Vec<_> = all
            .iter()
            .map(|(f, n, p)| (f.replace('/', "\0").into_bytes(), n.as_bytes(), p))
            .collect();
        all.sort_by(|a, b| (&a.0, a.1).cmp(&(&b.0, b.1)));
        let mut out = Writer::new(Vec::new()).unwrap();
        for (folder, name, facts) in all {
            out.put(&folder, name, facts.as_ref()).unwrap();
        }
        out.finish().unwrap()
    }

    fn read(dir: &Path) -> All {
        let mut memory = Memory::open(dir).unwrap();
        let mut all = All::new();
        let mut last = None;
        while let Some((f, n, p)) = memory.next().unwrap() {
            let at = (f.to_vec(), n.to_vec());
            assert!(last.as_ref().is_none_or(|l| *l < at), "{at:?}");
            last = Some(at.clone());
            all.insert(at, p);
        }
        all
    }

    fn at(folder: &str, name: &str) -> (Vec<u8>, Vec<u8>) {
        (folder.replace('/', "\0").into_bytes(), name.into())
    }

    #[test]
    fn what_was_written_is_read_and_the_last_word_counts() {
        let d = tmpdir("memory");
        assert!(read(&d).is_empty());
        let names: Vec<String> = (0..400).map(|i| format!("file {i}")).collect();
        let mut first: Vec<_> = names
            .iter()
            .enumerate()
            .map(|(i, n)| {
                (
                    ["", "a", "a/b", "a b", "ä"][i % 5],
                    n.as_str(),
                    Some(past(i as u64)),
                )
            })
            .collect();
        assert_eq!(add(&d, &piece(&first)).unwrap(), Some(400));
        let all = read(&d);
        assert_eq!(all.len(), 400);
        for (f, n, p) in &first {
            assert_eq!(all.get(&at(f, n)), p.as_ref());
        }
        // A little more is put beside it.
        let big = std::fs::read(d.join(FILES)).unwrap();
        let small = [
            ("a", "file 1", None),
            ("a", "file 6", Some(past(1_000))),
            ("new", "file", Some(past(7))),
        ];
        assert_eq!(add(&d, &piece(&small)).unwrap(), None);
        assert_eq!(std::fs::read(d.join(FILES)).unwrap(), big);
        let later = [("a", "file 1", Some(past(9))), ("new", "file", None)];
        assert_eq!(add(&d, &piece(&later)).unwrap(), None);
        let all = read(&d);
        assert_eq!(all.len(), 400);
        assert_eq!(all[&at("a", "file 1")], past(9));
        assert_eq!(all[&at("a", "file 6")], past(1_000));
        assert!(!all.contains_key(&at("new", "file")));
        // Much is worked in, and says the same.
        first.retain(|f| f.1.len() < 7);
        for f in &mut first {
            f.2 = None;
        }
        let long: Vec<String> = (0..300).map(|i| format!("{i} is new")).collect();
        let new = long.iter().zip(10..);
        first.extend(new.map(|(n, i)| ("z", n.as_str(), Some(past(i)))));
        let count = add(&d, &piece(&first)).unwrap();
        assert!(!d.join(MORE).exists());
        let all = read(&d);
        assert_eq!(count, Some(all.len() as u64));
        assert_eq!(all.len(), 400 - 10 + 300);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn pieces_do_not_grow_without_end() {
        let d = tmpdir("memory-many");
        let names: Vec<String> = (0..3_000).map(|i| format!("{:x}", i * 7_919)).collect();
        let all: Vec<_> = names
            .iter()
            .map(|n| ("f", n.as_str(), Some(past(3))))
            .collect();
        add(&d, &piece(&all)).unwrap();
        let worked = (0..60).filter(|i| {
            let one = [("f", "one", Some(past(*i)))];
            add(&d, &piece(&one)).unwrap().is_some()
        });
        assert_eq!(worked.count(), 2);
        let all = read(&d);
        assert_eq!((all.len(), all[&at("f", "one")]), (3_001, past(59)));
        std::fs::remove_dir_all(&d).ok();
    }

    /// Cut off anywhere, or with a wrong byte: what was whole before counts, and the
    /// next one is written after that.
    #[test]
    fn a_piece_that_was_being_written_is_none() {
        let d = tmpdir("memory-torn");
        let names: Vec<String> = (0..500).map(|i| format!("{:x}", i * 7_919)).collect();
        let all: Vec<_> = names
            .iter()
            .map(|n| ("f", n.as_str(), Some(past(3))))
            .collect();
        add(&d, &piece(&all)).unwrap();
        add(&d, &piece(&[("g", "whole", Some(past(1)))])).unwrap();
        let whole = std::fs::read(d.join(MORE)).unwrap();
        add(&d, &piece(&[("g", "torn", Some(past(2)))])).unwrap();
        let both = std::fs::read(d.join(MORE)).unwrap();
        let mut wrong = both.clone();
        *wrong.last_mut().unwrap() ^= 1;
        let cut = (whole.len()..both.len()).map(|n| both[..n].to_vec());
        for more in cut.chain([wrong]) {
            std::fs::write(d.join(MORE), &more).unwrap();
            let all = read(&d);
            assert_eq!(all.len(), 501, "{}", more.len());
            assert!(all.contains_key(&at("g", "whole")));
        }
        add(&d, &piece(&[("g", "next", Some(past(2)))])).unwrap();
        assert_eq!(read(&d).len(), 502);
        // The large one damaged is an error, never a part of it.
        std::fs::remove_file(d.join(MORE)).unwrap();
        let mut files = std::fs::read(d.join(FILES)).unwrap();
        files.truncate(files.len() / 2);
        std::fs::write(d.join(FILES), &files).unwrap();
        let mut memory = Memory::open(&d);
        let failed = loop {
            match &mut memory {
                Err(_) => break true,
                Ok(m) => match m.next() {
                    Err(_) => break true,
                    Ok(None) => break false,
                    Ok(Some(_)) => {}
                },
            }
        };
        assert!(failed);
        drop(memory);
        drop_all(&d).unwrap();
        assert!(read(&d).is_empty());
        std::fs::remove_dir_all(&d).ok();
    }

    /// Worked in, and stopped before the older pieces were taken away: the newest word
    /// counts, and what comes next is written over them.
    #[test]
    fn older_pieces_that_were_left_say_nothing() {
        let d = tmpdir("memory-left");
        let names: Vec<String> = (0..500).map(|i| format!("{:x}", i * 7_919)).collect();
        let first: Vec<_> = names
            .iter()
            .map(|n| ("f", n.as_str(), Some(past(3))))
            .collect();
        let first = piece(&first);
        // What this version writes, and what 0.15.0 did: pieces bound to nothing.
        for old in [false, true] {
            drop_all(&d).unwrap();
            if old {
                std::fs::write(d.join(FILES), [&FILES_MAGIC_1[..], &first].concat()).unwrap();
            } else {
                add(&d, &first).unwrap();
            }
            let gone = piece(&[("g", "gone", Some(past(4)))]);
            assert_eq!(add(&d, &gone).unwrap(), None);
            let older = piece(&[("g", "back", None), ("g", "other", Some(past(1)))]);
            assert_eq!(add(&d, &older).unwrap(), None);
            let known = read(&d);
            assert_eq!((known.len(), known[&at("g", "other")]), (502, past(1)));
            let left = std::fs::read(d.join(MORE)).unwrap();
            assert_eq!(parts(&left, &[]).0.len(), if old { 2 } else { 0 });

            let newest = [
                ("g", "back", Some(past(5))),
                ("g", "gone", None),
                ("g", "other", Some(past(2))),
            ];
            assert_eq!(work_in(&d, &piece(&newest)).unwrap(), 502);
            std::fs::write(d.join(MORE), &left).unwrap();
            let known = read(&d);
            assert_eq!(known.len(), 502);
            assert_eq!(known[&at("g", "back")], past(5));
            assert_eq!(known[&at("g", "other")], past(2));

            let next = piece(&[("g", "next", Some(past(6)))]);
            assert_eq!(add(&d, &next).unwrap(), None);
            let more = std::fs::read(d.join(MORE)).unwrap();
            assert_eq!(more.len(), 12 + next.len());
            assert_eq!(read(&d).len(), 503);
        }
        std::fs::remove_dir_all(&d).ok();
    }

    /// What was kept on a system where a name is any bytes, read on Windows.
    #[cfg(windows)]
    #[test]
    fn bytes_that_are_no_name_here_are_shown_as_such() {
        let all: [&[u8]; 9] = [
            b"caf\xE9",
            b"caf\xE9 menu",
            b"\xE9",
            b"\xFF\xFEx\xC3",
            b"\xE2\x82 euro",
            b"a\xED\xA0",
            b"\xF0\x9F\xA6",
            b"\xF5\x80\x80\x80b",
            "Ä\u{FFFD}漢🦀".as_bytes(),
        ];
        for bytes in all {
            let want = String::from_utf8_lossy(bytes);
            assert_eq!(name_of(bytes), *want, "{bytes:?}");
        }
        let half: OsString = std::os::windows::ffi::OsStringExt::from_wide(&[0xFFFD, 0xDFFF, 0x62]);
        assert_eq!(name_of(b"\xE9\xED\xBF\xBFb"), half);
    }

    #[test]
    fn keys_and_names_come_back_as_they_were() {
        #[cfg(windows)]
        let odd: OsString =
            std::os::windows::ffi::OsStringExt::from_wide(&[0x61, 0xD800, 0xE4, 0xDC00, 0x62]);
        #[cfg(unix)]
        let odd: OsString = std::os::unix::ffi::OsStringExt::from_vec(vec![0x61, 0xFF, 0x62]);
        for path in [
            PathBuf::new(),
            "one".into(),
            ["ünï", "two words", "3"].iter().collect(),
            [OsStr::new("a"), &odd, OsStr::new("c")].iter().collect(),
        ] {
            assert_eq!(path_of(&key_of(&path).unwrap()), path);
        }
        assert_eq!(key_of(Path::new("../a")), None);
        let (a, ab, a_b) = (b"a".as_slice(), b"ab".as_slice(), b"a\0b".as_slice());
        assert!(is_within(a_b, a) && is_within(a, a) && is_within(ab, b""));
        assert!(!is_within(ab, a) && !is_within(a, a_b));
        assert_eq!(joined(a, b"b"), a_b);
        assert_eq!((joined(b"", a), joined(a, b"")), (a.to_vec(), a.to_vec()));
        // What is below a folder lies together.
        assert!(a < a_b && a_b < b"a b".as_slice() && b"a b".as_slice() < ab);
    }
}
