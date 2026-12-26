//! A folder of a Mac read with what the system says of each file in it, many by one call.
//! The standard library gives the names alone, and each file has to be asked for the rest.

use std::ffi::{c_int, OsStr};
use std::fs::{File, OpenOptions};
use std::io::{Error, Result};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

/// What [`std::fs::symlink_metadata`] would say of a file, as far as it is used here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Facts {
    pub(crate) device: u64,
    pub(crate) number: u64,
    /// How many names it has.
    pub(crate) names: u64,
    pub(crate) length: u64,
    pub(crate) allocated: u64,
    /// Nanoseconds since 1970, 0 where that is not known.
    pub(crate) modified: u64,
    pub(crate) in_cloud: bool,
}

const DATALESS: u32 = 0x4000_0000;

impl Facts {
    pub(crate) fn of(meta: &std::fs::Metadata) -> Facts {
        Facts {
            device: meta.dev(),
            number: meta.ino(),
            names: meta.nlink(),
            length: meta.len(),
            allocated: meta.blocks().saturating_mul(512),
            modified: crate::walk::modified_ns(meta),
            in_cloud: crate::walk::in_the_cloud(meta),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    File,
    Dir,
    Link,
    Other,
}

pub(crate) struct Entry {
    pub(crate) path: PathBuf,
    /// Nothing where the system did not say it.
    kind: Option<Kind>,
    /// Of a file alone, and nothing where the system could not say all of it.
    facts: Option<Facts>,
}

impl Entry {
    pub(crate) fn kind(&self) -> Option<Kind> {
        self.kind.or_else(|| {
            let kind = std::fs::symlink_metadata(&self.path).ok()?.file_type();
            Some(if kind.is_symlink() {
                Kind::Link
            } else if kind.is_dir() {
                Kind::Dir
            } else if kind.is_file() {
                Kind::File
            } else {
                Kind::Other
            })
        })
    }

    /// Of a file as the listing had it.
    pub(crate) fn listed(&self) -> Option<Facts> {
        self.facts
    }

    /// Of whatever it is, asked for where the listing did not say it.
    pub(crate) fn facts(&self) -> Option<Facts> {
        let ask = || Some(Facts::of(&std::fs::symlink_metadata(&self.path).ok()?));
        self.facts.or_else(ask)
    }
}

/// The entries of a folder, read as they are asked for.
pub(crate) struct Entries {
    dir: PathBuf,
    file: File,
    /// Of u64, so the entries lie aligned.
    buffer: Vec<u64>,
    /// Where in the buffer the next one begins, and how many are left in it.
    at: usize,
    left: usize,
    /// The last piece was read, or a call failed.
    done: bool,
}

const PIECE: usize = 64 * 1024;

const ERROR: u32 = 0x2000_0000;
const COMMON: u32 = libc::ATTR_CMN_NAME
    | libc::ATTR_CMN_DEVID
    | libc::ATTR_CMN_OBJTYPE
    | libc::ATTR_CMN_MODTIME
    | libc::ATTR_CMN_FLAGS
    | libc::ATTR_CMN_FILEID;
/// The length and what is set aside for all of it, as `stat` says them.
const OF_FILE: u32 =
    libc::ATTR_FILE_LINKCOUNT | libc::ATTR_FILE_ALLOCSIZE | libc::ATTR_FILE_DATALENGTH;

impl Entries {
    /// An error where the folder cannot be read, or its file system cannot be asked this
    /// way: then the ordinary one says which.
    pub(crate) fn open(dir: &Path) -> Result<Entries> {
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY)
            .open(dir)?;
        let mut all = Entries {
            dir: dir.to_path_buf(),
            file,
            buffer: vec![0; PIECE / 8],
            at: 0,
            left: 0,
            done: false,
        };
        all.more()?;
        Ok(all)
    }

    fn more(&mut self) -> Result<()> {
        // SAFETY: made of plain numbers.
        let mut ask: libc::attrlist = unsafe { std::mem::zeroed() };
        ask.bitmapcount = libc::ATTR_BIT_MAP_COUNT;
        ask.commonattr = libc::ATTR_CMN_RETURNED_ATTRS | ERROR | COMMON;
        ask.fileattr = OF_FILE;
        let n: c_int = loop {
            // SAFETY: an open folder, a list of what is asked, and a buffer as large as
            // said.
            let n = unsafe {
                libc::getattrlistbulk(
                    self.file.as_raw_fd(),
                    std::ptr::from_mut(&mut ask).cast(),
                    self.buffer.as_mut_ptr().cast(),
                    PIECE,
                    0,
                )
            };
            let failed = (n < 0).then(Error::last_os_error);
            match failed {
                Some(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Some(e) => {
                    self.done = true;
                    return Err(e);
                }
                None => break n,
            }
        };
        self.at = 0;
        self.left = n as usize;
        self.done = n == 0;
        Ok(())
    }
}

impl Iterator for Entries {
    type Item = Result<Entry>;

    fn next(&mut self) -> Option<Result<Entry>> {
        if self.left == 0 {
            if self.done {
                return None;
            }
            if let Err(e) = self.more() {
                return Some(Err(e));
            }
            if self.done {
                return None;
            }
        }
        // SAFETY: the same memory as bytes.
        let bytes: &[u8] =
            unsafe { std::slice::from_raw_parts(self.buffer.as_ptr().cast(), PIECE) };
        let read = bytes.get(self.at..).and_then(|b| entry(&self.dir, b));
        let Some((entry, length)) = read else {
            // Nothing after it can be found either.
            (self.left, self.done) = (0, true);
            return Some(Err(Error::other("a listing that cannot be read")));
        };
        self.at += length;
        self.left -= 1;
        Some(Ok(entry))
    }
}

/// The parts of an entry, in the order in which they lie.
struct Parts<'a>(&'a [u8]);

impl Parts<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (part, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*part)
    }
    fn u32(&mut self) -> Option<u32> {
        self.take().map(u32::from_ne_bytes)
    }
    fn i64(&mut self) -> Option<i64> {
        self.take().map(i64::from_ne_bytes)
    }
}

/// The entry `bytes` begins with, and how long it is. What of it is there it says itself.
fn entry(dir: &Path, bytes: &[u8]) -> Option<(Entry, usize)> {
    let length = Parts(bytes).u32()? as usize;
    let bytes = bytes.get(..length)?;
    let mut parts = Parts(bytes.get(4..)?);
    let common = parts.u32()?;
    let (_volume, _dir) = (parts.u32()?, parts.u32()?);
    let of_file = parts.u32()?;
    let _fork = parts.u32()?;
    let whole = common & COMMON == COMMON && common & ERROR == 0 && of_file == OF_FILE;
    if common & ERROR != 0 {
        parts.u32()?;
    }
    if common & libc::ATTR_CMN_NAME == 0 {
        return None;
    }
    // Where the name lies is counted from here.
    let here = bytes.len() - parts.0.len();
    let (offset, with_zero) = (parts.u32()? as i32, parts.u32()? as usize);
    let from = here.checked_add_signed(offset as isize)?;
    let name = bytes.get(from..from.checked_add(with_zero.checked_sub(1)?)?)?;
    let path = dir.join(OsStr::from_bytes(name));

    let device = match common & libc::ATTR_CMN_DEVID {
        0 => 0,
        // As the standard library widens it.
        _ => parts.u32()? as i32 as u64,
    };
    let kind = match common & libc::ATTR_CMN_OBJTYPE {
        0 => None,
        _ => Some(match parts.u32()? {
            1 => Kind::File,
            2 => Kind::Dir,
            5 => Kind::Link,
            _ => Kind::Other,
        }),
    };
    let entry = |facts| (Entry { path, kind, facts }, length);
    if !whole || kind != Some(Kind::File) {
        return Some(entry(None));
    }
    let (seconds, nanos) = (parts.i64()?, parts.i64()?);
    let flags = parts.u32()?;
    let number = parts.i64()? as u64;
    let names = u64::from(parts.u32()?);
    let allocated = u64::try_from(parts.i64()?).ok()?;
    let length_of_it = u64::try_from(parts.i64()?).ok()?;
    let modified = u64::try_from(seconds).map_or(0, |s| {
        s.saturating_mul(1_000_000_000).saturating_add(nanos as u64)
    });
    Some(entry(Some(Facts {
        device,
        number,
        names,
        length: length_of_it,
        allocated: allocated.div_ceil(512).saturating_mul(512),
        modified,
        in_cloud: flags & DATALESS != 0,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// Everything in a folder, by the listing and by asking for each entry alone.
    fn both(dir: &Path) -> [BTreeMap<PathBuf, (Kind, Facts)>; 2] {
        let mut all = BTreeMap::new();
        for e in Entries::open(dir).unwrap() {
            let e = e.unwrap();
            let kind = e.kind.unwrap();
            assert_eq!(e.facts.is_some(), kind == Kind::File, "{:?}", e.path);
            all.insert(e.path.clone(), (kind, e.facts().unwrap()));
        }
        let mut alone = BTreeMap::new();
        for e in std::fs::read_dir(dir).unwrap() {
            let path = e.unwrap().path();
            let facts = Facts::of(&std::fs::symlink_metadata(&path).unwrap());
            let unasked = Entry {
                path: path.clone(),
                kind: None,
                facts: None,
            };
            alone.insert(path, (unasked.kind().unwrap(), facts));
        }
        [all, alone]
    }

    #[test]
    fn a_folder_says_of_each_file_what_the_file_says_itself() {
        let d = std::env::temp_dir().join(format!("diskghost-bulk-{}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(d.join("folder")).unwrap();
        let put = |name: &str, content: &[u8]| std::fs::write(d.join(name), content).unwrap();
        put("empty", b"");
        put("one", b"1");
        put("large", &vec![7; 3_000_001]);
        for name in [
            "with space",
            "Umlaut äöü",
            "e\u{301} apart",
            "日本語",
            "👻",
            "new\nline",
            "-n",
            ".hidden",
            "a:b",
        ] {
            put(name, name.as_bytes());
        }
        put(&"n".repeat(255), b"longest");
        std::fs::hard_link(d.join("large"), d.join("again")).unwrap();
        for (link, to) in [
            ("to file", "one"),
            ("to folder", "folder"),
            ("to nothing", "no"),
        ] {
            std::os::unix::fs::symlink(to, d.join(link)).unwrap();
        }
        let _socket = std::os::unix::net::UnixListener::bind(d.join("socket")).ok();
        // A hole, a file from before 1970, one with a second fork, and one the file system
        // keeps compressed.
        let hole = File::create(d.join("hole")).unwrap();
        hole.set_len(50_000_000).unwrap();
        let old = File::create(d.join("old")).unwrap();
        old.set_modified(std::time::UNIX_EPOCH - std::time::Duration::from_secs(5))
            .unwrap();
        put("forked", b"data");
        std::fs::write(d.join("forked/..namedfork/rsrc"), vec![1; 70_000]).unwrap();
        std::fs::create_dir(d.join("plain")).unwrap();
        std::fs::write(d.join("plain/text"), "the same again. ".repeat(100_000)).unwrap();
        let done = std::process::Command::new("ditto")
            .arg("--hfsCompression")
            .args([d.join("plain"), d.join("packed")])
            .status();
        assert!(done.unwrap().success());
        for i in 0..2_000 {
            put(&format!("many {i} {}", "x".repeat(i % 60)), &vec![1; i]);
        }
        for dir in [d.clone(), d.join("folder"), d.join("packed")] {
            let [all, alone] = both(&dir);
            assert_eq!(all, alone);
        }
        let [all, _] = both(&d);
        assert!(all.len() > 2_000);
        assert_eq!(all[&d.join("again")].1.names, 2);
        assert_eq!(all[&d.join("old")].1.modified, 0);
        assert!(all[&d.join("hole")].1.allocated < 50_000_000);
        let [packed, _] = both(&d.join("packed"));
        let packed = packed[&d.join("packed/text")].1;
        assert_eq!(packed.length, 1_600_000);
        assert!(packed.allocated < 800_000, "{packed:?}");
        assert!(Entries::open(&d.join("one")).is_err());
        assert!(Entries::open(&d.join("not there")).is_err());
        std::fs::remove_dir_all(&d).ok();
    }

    /// The system's own folders: on its sealed volume, and through the links that join it
    /// with the one of the data.
    #[test]
    fn so_do_the_folders_of_the_system() {
        for dir in [
            "/",
            "/usr/bin",
            "/usr/lib",
            "/System/Library",
            "/Applications",
            "/Users",
        ] {
            let [mut all, mut alone] = both(Path::new(dir));
            // Something may come or go between the two.
            all.retain(|p, _| alone.contains_key(p));
            alone.retain(|p, _| all.contains_key(p));
            assert!(!all.is_empty(), "{dir}");
            for (path, (kind, facts)) in &all {
                assert_eq!((*kind, *facts), alone[path], "{path:?}");
            }
        }
    }

    #[test]
    fn a_damaged_listing_is_an_error_and_no_crash() {
        for bytes in [&[][..], &[1], &[0; 24], &[255; 64], &[64, 0, 0, 0, 0, 0]] {
            assert!(entry(Path::new("/"), bytes).is_none());
        }
        let mut good = Vec::new();
        for n in [36u32, COMMON, 0, 0, OF_FILE, 0, 1_000_000, 5, 0] {
            good.extend(n.to_ne_bytes());
        }
        assert!(entry(Path::new("/"), &good).is_none(), "a name far outside");
    }
}
