//! A folder of Windows read in one go with everything its listing says of each
//! entry, the file number included - which the standard library does not give.

use std::cell::Cell;
use std::ffi::{c_void, OsString};
use std::fs::{File, OpenOptions};
use std::io::{Error, Result};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};

pub(crate) const SYSTEM: u32 = 0x4;
pub(crate) const DIRECTORY: u32 = 0x10;
pub(crate) const REPARSE_POINT: u32 = 0x400;
/// Its content is somewhere else: offline, fetched when opened, fetched when read.
pub(crate) const ELSEWHERE: u32 = 0x1000 | 0x4_0000 | 0x40_0000;
/// The right to list a folder, and the one to be told of a file.
pub(crate) const LIST: u32 = 1;
pub(crate) const ATTRIBUTES: u32 = 0x80;

#[link(name = "kernel32")]
extern "system" {
    pub(crate) fn GetFileInformationByHandleEx(
        file: *mut c_void,
        class: i32,
        info: *mut c_void,
        size: u32,
    ) -> i32;
    fn GetVolumeInformationByHandleW(
        file: *mut c_void,
        name: *mut u16,
        name_len: u32,
        serial: *mut u32,
        max_component: *mut u32,
        flags: *mut u32,
        fs_name: *mut u16,
        fs_name_len: u32,
    ) -> i32;
}

/// Opened for its facts alone: no right to read it is asked, and nothing kept in
/// the cloud is fetched.
pub(crate) fn opened(path: &Path, access: u32, flags: u32) -> Result<File> {
    const BACKUP_SEMANTICS: u32 = 0x0200_0000; // or no folder is opened
    OpenOptions::new()
        .access_mode(access)
        .custom_flags(BACKUP_SEMANTICS | flags)
        .open(path)
}

/// What the file system calls itself that the open file is on.
pub(crate) fn fs_name(file: &File) -> Option<String> {
    let mut name = [0u16; 64];
    let none = std::ptr::null_mut();
    // SAFETY: the handle is open, `name` is as long as said; what is not wanted may be
    // null.
    let ok = unsafe {
        GetVolumeInformationByHandleW(
            file.as_raw_handle(),
            none,
            0,
            none.cast(),
            none.cast(),
            none.cast(),
            name.as_mut_ptr(),
            name.len() as u32,
        )
    } != 0;
    let end = name.iter().position(|c| *c == 0)?;
    ok.then(|| String::from_utf16_lossy(&name[..end]))
}

/// The volume a walk is on.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Volume {
    pub(crate) serial: u64,
    /// A file can have several names there. FAT and exFAT know none.
    pub(crate) hard_links: bool,
}

impl Volume {
    /// The one `path` lies on; a volume that says nothing has no several names.
    pub(crate) fn of(path: &Path) -> Volume {
        const SUPPORTS_HARD_LINKS: u32 = 0x0040_0000;
        let Ok(file) = opened(path, ATTRIBUTES, 0) else {
            return Volume::default();
        };
        let (mut serial, mut flags) = (0u32, 0u32);
        let none = std::ptr::null_mut();
        // SAFETY: the handle is open; what is not wanted may be null.
        let ok = unsafe {
            GetVolumeInformationByHandleW(
                file.as_raw_handle(),
                none,
                0,
                &mut serial,
                none.cast(),
                &mut flags,
                none,
                0,
            )
        } != 0;
        Volume {
            serial: u64::from(serial),
            hard_links: ok && flags & SUPPORTS_HARD_LINKS != 0,
        }
    }
}

/// One entry, as the listing has it.
pub(crate) struct Entry {
    pub(crate) path: PathBuf,
    pub(crate) attributes: u32,
    /// What kind of reparse point it is, where it is one.
    pub(crate) tag: u32,
    pub(crate) length: i64,
    pub(crate) allocation: i64,
    /// 100 ns steps since 1601.
    pub(crate) created: i64,
    pub(crate) written: i64,
    pub(crate) changed: i64,
    pub(crate) number: u64,
}

impl Entry {
    pub(crate) fn is_dir(&self) -> bool {
        self.attributes & DIRECTORY != 0
    }
    pub(crate) fn is_reparse_point(&self) -> bool {
        self.attributes & REPARSE_POINT != 0
    }
    /// A symbolic link, a junction, a volume mounted in a folder: it stands for
    /// something elsewhere.
    pub(crate) fn is_link(&self) -> bool {
        const NAME_SURROGATE: u32 = 0x2000_0000;
        self.is_reparse_point() && self.tag & NAME_SURROGATE != 0
    }
}

/// The entries of a folder, read as they are asked for.
pub(crate) struct Entries {
    dir: OsString,
    file: File,
    /// Of u64, so the entries lie aligned.
    buffer: Vec<u64>,
    /// The kind of listing asked for; none yet where nothing was read.
    form: Option<&'static Form>,
    /// Where in the buffer the next one begins.
    at: Option<usize>,
    /// The last piece was read, or a call failed.
    done: bool,
}

const PIECE: usize = 64 * 1024;

/// One way Windows lists a folder: its numbers for the first piece and the next
/// ones, and where in an entry the parts lie that are not in the same place.
struct Form {
    first: i32,
    next: i32,
    tag: usize,
    number: usize,
    name: usize,
}
/// FILE_ID_EXTD_DIR_INFO
static PLAIN: Form = Form {
    first: 20,
    next: 19,
    tag: 68,
    number: 72,
    name: 88,
};
/// FILE_ID_BOTH_DIR_INFO: known everywhere, but with the short name (8.3) of each
/// entry, which NTFS has to look for: half as fast again.
static WITH_SHORT_NAMES: Form = Form {
    first: 11,
    next: 10,
    tag: 64,
    number: 96,
    name: 104,
};

thread_local! {
    /// The buffer of the folder read before: most folders are small, and making
    /// one anew for each took longer than reading them.
    static BUFFER: Cell<Option<Vec<u64>>> = const { Cell::new(None) };
}

impl Drop for Entries {
    fn drop(&mut self) {
        BUFFER.set(Some(std::mem::take(&mut self.buffer)));
    }
}

impl Entries {
    /// `file`: the open folder `dir`.
    pub(crate) fn of(dir: &Path, file: File) -> Entries {
        Entries {
            // With the separator a name needs before it.
            dir: dir.join("").into_os_string(),
            file,
            buffer: BUFFER.take().unwrap_or_else(|| vec![0; PIECE / 8]),
            form: None,
            at: None,
            done: false,
        }
    }

    /// The folder, its first piece read - or the error of a file system that
    /// cannot be listed this way.
    pub(crate) fn open(dir: &Path) -> Result<Entries> {
        let mut entries = Entries::of(dir, opened(dir, LIST, 0)?);
        entries.fill()?;
        Ok(entries)
    }

    pub(crate) fn file(&self) -> &File {
        &self.file
    }

    fn fill(&mut self) -> Result<()> {
        const NO_MORE_FILES: i32 = 18;
        let read = match self.form {
            Some(form) => self.piece(form.next),
            None => {
                let mut form = &PLAIN;
                let mut read = self.piece(form.first);
                // Not known to every file system; and one whose numbers need more
                // than 64 bits is asked for the short ones.
                let short = read.is_ok() && self.word(form.number + 8) == 0;
                let empty = matches!(&read, Err(e) if e.raw_os_error() == Some(NO_MORE_FILES));
                if !short && !empty {
                    form = &WITH_SHORT_NAMES;
                    read = self.piece(form.first);
                }
                self.form = Some(form);
                read
            }
        };
        match read {
            Ok(()) => {
                self.at = Some(0);
                Ok(())
            }
            Err(e) => {
                self.done = true;
                match e.raw_os_error() {
                    Some(NO_MORE_FILES) => Ok(()),
                    _ => Err(e),
                }
            }
        }
    }

    fn piece(&mut self, class: i32) -> Result<()> {
        // SAFETY: the handle is an open folder, the buffer is writable for the
        // size said.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                self.file.as_raw_handle(),
                class,
                self.buffer.as_mut_ptr().cast(),
                PIECE as u32,
            )
        };
        if ok == 0 {
            return Err(Error::last_os_error());
        }
        Ok(())
    }

    fn bytes(&self) -> &[u8] {
        // SAFETY: the buffer's own memory, every byte of it initialised.
        unsafe { std::slice::from_raw_parts(self.buffer.as_ptr().cast::<u8>(), PIECE) }
    }

    /// Eight bytes of the first entry.
    fn word(&self, from: usize) -> u64 {
        u64::from_le_bytes(self.bytes()[from..from + 8].try_into().unwrap_or_default())
    }

    /// The entry at `at`, unless it is `.` or `..`, and where the next one is.
    fn read(&self, at: usize) -> (Option<Entry>, Option<usize>) {
        // The same in both forms.
        const CREATED: usize = 8;
        const WRITTEN: usize = 24;
        const CHANGED: usize = 32;
        const LENGTH: usize = 40;
        const ALLOCATION: usize = 48;
        const ATTRIBUTES_AT: usize = 56;
        const NAME_LENGTH: usize = 60;
        let form = self.form.unwrap_or(&PLAIN);
        let entry = &self.bytes()[at..];
        let int =
            |from: usize| i64::from_le_bytes(entry[from..from + 8].try_into().unwrap_or_default());
        let word =
            |from: usize| u32::from_le_bytes(entry[from..from + 4].try_into().unwrap_or_default());
        let next = match word(0) as usize {
            0 => None,
            next => Some(at + next),
        };
        let name = &entry[form.name..form.name + word(NAME_LENGTH) as usize];
        if name == b".\0" || name == b".\0.\0" {
            return (None, next);
        }
        let mut path = OsString::with_capacity(self.dir.len() + name.len());
        path.push(&self.dir);
        // Nearly every name is plain: one letter, one byte.
        if name.chunks_exact(2).all(|c| c[1] == 0 && c[0] < 0x80) {
            let mut plain = [0u8; 256];
            for part in name.chunks(2 * plain.len()) {
                let n = part.len() / 2;
                for (to, c) in plain.iter_mut().zip(part.chunks_exact(2)) {
                    *to = c[0];
                }
                path.push(std::str::from_utf8(&plain[..n]).unwrap_or_default());
            }
        } else {
            let wide: Vec<u16> = name
                .chunks_exact(2)
                .map(|two| u16::from_le_bytes([two[0], two[1]]))
                .collect();
            path.push(OsString::from_wide(&wide));
        }
        let entry = Entry {
            path: path.into(),
            attributes: word(ATTRIBUTES_AT),
            tag: word(form.tag),
            length: int(LENGTH),
            allocation: int(ALLOCATION),
            created: int(CREATED),
            written: int(WRITTEN),
            changed: int(CHANGED),
            number: int(form.number) as u64,
        };
        (Some(entry), next)
    }
}

impl Iterator for Entries {
    type Item = Result<Entry>;

    fn next(&mut self) -> Option<Result<Entry>> {
        loop {
            if let Some(at) = self.at {
                let (entry, next) = self.read(at);
                self.at = next;
                if let Some(entry) = entry {
                    return Some(Ok(entry));
                }
            } else if self.done {
                return None;
            } else if let Err(e) = self.fill() {
                return Some(Err(e));
            }
        }
    }
}

/// 100 ns steps since 1601 as ns since 1970, 0 before that.
pub(crate) fn unix_ns(moment: i64) -> u64 {
    const TO_1970: i64 = 116_444_736_000_000_000;
    u64::try_from(moment - TO_1970).map_or(0, |t| t.saturating_mul(100))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_as_the_standard_library_lists_it() {
        let d = std::env::temp_dir().join(format!("diskghost-listing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("a folder")).unwrap();
        std::fs::write(d.join("größe ünd Ω 👻.txt"), [1u8; 77]).unwrap();
        // More than one piece holds.
        for i in 0..700 {
            std::fs::write(d.join(format!("{i:03}-{}.bin", "x".repeat(100))), [0u8; 3]).unwrap();
        }
        let mut own: Vec<_> = Entries::open(&d)
            .unwrap()
            .map(|e| {
                let e = e.unwrap();
                let file = !e.is_dir();
                let id = file.then(|| {
                    let open = opened(&e.path, ATTRIBUTES, 0).unwrap();
                    crate::dupes::file_id(&open).unwrap().1 == e.number
                });
                assert_ne!(id, Some(false), "{}", e.path.display());
                (
                    e.path.clone(),
                    e.is_dir(),
                    if file { e.length as u64 } else { 0 },
                    unix_ns(e.written),
                )
            })
            .collect();
        own.sort();
        let mut std: Vec<_> = std::fs::read_dir(&d)
            .unwrap()
            .map(|e| {
                let m = e.as_ref().unwrap().metadata().unwrap();
                (
                    e.unwrap().path(),
                    m.is_dir(),
                    m.len(),
                    crate::walk::modified_ns(&m),
                )
            })
            .collect();
        std.sort();
        assert_eq!(own.len(), 702);
        assert_eq!(own, std);
        assert!(Entries::open(&d.join("gone")).is_err());
        assert_eq!(Entries::open(&d.join("a folder")).unwrap().count(), 0);
        assert!(Volume::of(&d).serial != 0);
        // The form for file systems that know no other says the same.
        let mut short = Entries::of(&d, opened(&d, LIST, 0).unwrap());
        short.form = Some(&WITH_SHORT_NAMES);
        let known = |e: Result<Entry>| e.map(|e| (e.path, e.number, e.length, e.tag)).unwrap();
        let mut by_short: Vec<_> = short.map(known).collect();
        let mut by_plain: Vec<_> = Entries::open(&d).unwrap().map(known).collect();
        by_short.sort();
        by_plain.sort();
        assert_eq!(by_short, by_plain);
        std::fs::remove_dir_all(&d).ok();
    }
}
