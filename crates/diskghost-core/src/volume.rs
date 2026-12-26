//! Which volume a file lies on, known again when it is mounted somewhere else.
//!
//! A path is a poor name for a file on a drive that comes and goes: the letter or
//! the folder it is mounted on can be another one tomorrow, or another drive's. So
//! a file is named by its volume and the path below that volume's root.
//!
//! What a volume is known by is its own: on Windows its serial number, file system
//! and size together, on Linux the UUID of its file system with the folder of it
//! that is mounted, on macOS the UUID of the volume. What has none - a network
//! drive, a memory disk - is known by where it is mounted alone.

use std::path::{Component, Path, PathBuf, Prefix};

use serde::{Deserialize, Serialize};

use crate::careful::Why;

/// A volume, as a plan names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Volume {
    /// What it is known by; nothing where the system has no such thing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Its file system.
    pub fs: String,
    /// Its size in bytes.
    pub size: u64,
    /// Where it was mounted then.
    pub at: String,
}

impl Volume {
    /// The folder it is mounted on now, wherever that was before.
    pub fn locate(&self) -> Result<PathBuf, Why> {
        locate(self)
    }

    fn is(&self, other: &Volume) -> bool {
        // A volume of Windows has 32 bits to be known by: not enough alone.
        self.id.is_some()
            && self.id == other.id
            && self.fs == other.fs
            && (!cfg!(windows) || self.size == other.size)
    }
}

/// The name the user gave the volume mounted at `root`; empty where it has none.
pub(crate) fn label(root: &Path) -> String {
    system::label(root).unwrap_or_default()
}

/// The volumes met, each once, with the folder it is mounted on.
#[derive(Default)]
pub(crate) struct Volumes {
    pub(crate) all: Vec<(Volume, PathBuf)>,
    mounts: Option<system::Mounts>,
}

impl Volumes {
    /// The volume `folder` lies on, and the path of it below that volume's root.
    /// `folder`: a path of its own, no link in it.
    pub(crate) fn of(&mut self, folder: &Path) -> std::io::Result<(u32, PathBuf)> {
        #[cfg(test)]
        if let Some(root) = DRIVES.with_borrow(|all| {
            let all = all.iter().filter(|d| folder.starts_with(d));
            all.max_by_key(|d| d.components().count()).cloned()
        }) {
            let known = self.all.iter().position(|(_, at)| *at == root);
            let below = folder.strip_prefix(&root).unwrap_or(folder).to_path_buf();
            let nth = known.unwrap_or_else(|| {
                self.all.push((test_drive(&root), root));
                self.all.len() - 1
            });
            return Ok((nth as u32, below));
        }
        let mounts = self.mounts.get_or_insert_with(system::mounted);
        let own = system::own(folder)?;
        let root = system::root_of(mounts, &own)?;
        let below = own.strip_prefix(&root).unwrap_or(&own).to_path_buf();
        let known = self.all.iter().position(|(_, at)| *at == root);
        let nth = known.unwrap_or_else(|| {
            self.all.push((system::facts(mounts, &root), root));
            self.all.len() - 1
        });
        Ok((nth as u32, below))
    }
}

/// The path `below` a volume that is mounted at `root` now, as people write it: on a
/// Mac `/Users/...` for `/System/Volumes/Data/Users/...`. `shown` is what a plan or
/// a journal says. That is a file anybody can have written, so it only tells which
/// of the two it was.
pub(crate) fn path_now(root: &Path, below: &Path, shown: &str) -> PathBuf {
    if below.as_os_str().is_empty() {
        return plain(root);
    }
    let now = root.join(below);
    if now == Path::new(shown) {
        return now;
    }
    plain(&crate::bounds::as_shown(now))
}

#[cfg(test)]
thread_local! {
    /// A test asks for drives that can be known again, also where the machine it runs
    /// on has none: a container's.
    pub(crate) static NAMED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Folders that are drives of their own, as far as a test is concerned.
    pub(crate) static DRIVES: std::cell::RefCell<Vec<PathBuf>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// The drive a test makes of a folder. It is there as long as the folder is.
#[cfg(test)]
pub(crate) fn test_drive(folder: &Path) -> Volume {
    Volume {
        id: Some(format!("{TEST_DRIVE}{}", folder.display())),
        fs: "test".into(),
        size: 1 << 40,
        at: readable(folder),
    }
}
#[cfg(test)]
const TEST_DRIVE: &str = "test drive ";

fn locate(volume: &Volume) -> Result<PathBuf, Why> {
    #[cfg(test)]
    if let Some(folder) = volume
        .id
        .as_deref()
        .and_then(|id| id.strip_prefix(TEST_DRIVE))
    {
        let there = Path::new(folder).is_dir();
        return there.then(|| folder.into()).ok_or(Why::NoSuchVolume);
    }
    let mounts = system::mounted();
    let there = spelled(&volume.at);
    if volume.id.is_none() {
        // Known by its place alone.
        let now = system::own(&there).and_then(|own| system::root_of(&mounts, &own))?;
        return if now == there {
            Ok(there)
        } else {
            Err(Why::NoSuchVolume)
        };
    }
    let all = system::everywhere(&mounts, volume);
    let (mut all, others): (Vec<_>, Vec<_>) =
        all.into_iter().partition(|(facts, _)| facts.is(volume));
    // One volume can be mounted at several places; two volumes with one number are
    // copies of each other, and which of them is meant nobody can say.
    let one = all.first().ok_or(Why::NoSuchVolume)?.0.clone();
    // One that says no number may be a copy too, where it is of the same size.
    let perhaps = |o: &Volume| o.id.is_none() && o.at != one.at && o.size == volume.size;
    if all.iter().any(|(facts, _)| facts.at != one.at) || others.iter().any(|(o, _)| perhaps(o)) {
        return Err(Why::TwoVolumes);
    }
    let same = all.iter().position(|(_, at)| *at == there).unwrap_or(0);
    Ok(all.swap_remove(same).1)
}

/// A path as people write it.
pub(crate) fn readable(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(windows) {
        if let Some(share) = text.strip_prefix(r"\\?\UNC\") {
            return format!(r"\\{share}");
        }
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            if rest.as_bytes().get(1) == Some(&b':') {
                return rest.into();
            }
        }
    }
    text.into_owned()
}

/// [`readable`] without a loss: also with names in it that are no valid text.
pub(crate) fn plain(path: &Path) -> PathBuf {
    if !cfg!(windows) {
        return path.to_path_buf();
    }
    let mut parts = path.components();
    let begins = match parts.next() {
        Some(Component::Prefix(p)) if path.to_str().is_none() => match p.kind() {
            Prefix::VerbatimDisk(letter) => format!("{}:", char::from(letter)),
            Prefix::VerbatimUNC(server, share) => {
                let name = |n: &std::ffi::OsStr| n.to_string_lossy().into_owned();
                format!(r"\\{}\{}", name(server), name(share))
            }
            _ => return path.to_path_buf(),
        },
        _ => return readable(path).into(),
    };
    let mut plain = std::ffi::OsString::from(begins);
    plain.push(parts.as_path());
    plain.into()
}

/// The other way round: a path the system takes as it is, whatever its names end
/// in and however long it is.
fn spelled(text: &str) -> PathBuf {
    if !cfg!(windows) || text.starts_with(r"\\?\") {
        text.into()
    } else if let Some(share) = text.strip_prefix(r"\\") {
        format!(r"\\?\UNC\{share}").into()
    } else {
        format!(r"\\?\{text}").into()
    }
}

#[cfg(windows)]
mod system {
    use super::{readable, Volume};
    use std::ffi::{c_void, OsString};
    use std::io::{Error, Result};
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::{Path, PathBuf};

    #[link(name = "kernel32")]
    extern "system" {
        fn GetVolumePathNameW(path: *const u16, root: *mut u16, room: u32) -> i32;
        fn GetVolumeInformationW(
            root: *const u16,
            label: *mut u16,
            label_room: u32,
            serial: *mut u32,
            longest_name: *mut u32,
            flags: *mut u32,
            fs: *mut u16,
            fs_room: u32,
        ) -> i32;
        fn FindFirstVolumeW(name: *mut u16, room: u32) -> *mut c_void;
        fn FindNextVolumeW(search: *mut c_void, name: *mut u16, room: u32) -> i32;
        fn FindVolumeClose(search: *mut c_void) -> i32;
        fn GetVolumePathNamesForVolumeNameW(
            volume: *const u16,
            names: *mut u16,
            room: u32,
            needed: *mut u32,
        ) -> i32;
    }

    /// Asked of the system each time.
    pub(super) struct Mounts;
    pub(super) fn mounted() -> Mounts {
        Mounts
    }

    pub(super) fn own(path: &Path) -> Result<PathBuf> {
        Ok(path.to_path_buf())
    }

    fn wide(path: &Path) -> Vec<u16> {
        path.as_os_str().encode_wide().chain([0]).collect()
    }

    fn text(from: &[u16]) -> OsString {
        let end = from.iter().position(|c| *c == 0).unwrap_or(from.len());
        OsString::from_wide(&from[..end])
    }

    pub(super) fn root_of(_: &Mounts, path: &Path) -> Result<PathBuf> {
        let path = wide(path);
        // It is a part of the path, and one that ends in a separator.
        let mut root = vec![0u16; path.len() + 2];
        // SAFETY: a text that ends with a zero, and a buffer as large as said.
        let ok = unsafe { GetVolumePathNameW(path.as_ptr(), root.as_mut_ptr(), root.len() as u32) };
        if ok == 0 {
            return Err(Error::last_os_error());
        }
        Ok(text(&root).into())
    }

    pub(super) fn label(root: &Path) -> Option<String> {
        about(&wide(root)).map(|a| a.2)
    }

    /// The serial number and the file system of what is mounted at `root`.
    fn numbers(root: &[u16]) -> Option<(u32, String)> {
        about(root).map(|a| (a.0, a.1))
    }

    /// The same, and its label.
    fn about(root: &[u16]) -> Option<(u32, String, String)> {
        let (mut serial, mut fs, mut label) = (0, [0u16; 261], [0u16; 261]);
        let none = std::ptr::null_mut::<u32>();
        // SAFETY: a text that ends with a zero, buffers as large as said, and null for
        // what is not wanted.
        let ok = unsafe {
            GetVolumeInformationW(
                root.as_ptr(),
                label.as_mut_ptr(),
                label.len() as u32,
                &mut serial,
                none,
                none,
                fs.as_mut_ptr(),
                fs.len() as u32,
            )
        } != 0;
        let text = |from: &[u16]| text(from).to_string_lossy().into_owned();
        ok.then(|| (serial, text(&fs), text(&label)))
    }

    pub(super) fn facts(_: &Mounts, root: &Path) -> Volume {
        let (serial, fs) = numbers(&wide(root)).unwrap_or_default();
        // A server's volume is known by the server and the share.
        let known = serial != 0 && !crate::bounds::on_network(root);
        Volume {
            id: known.then(|| format!("{serial:08x}")),
            fs,
            size: fs4::total_space(root).unwrap_or(0),
            at: readable(root),
        }
    }

    /// Every volume of this machine that has the number asked for, at each letter
    /// and folder it has. Its `at` is the volume's own name, the same for all.
    pub(super) fn everywhere(_: &Mounts, asked: &Volume) -> Vec<(Volume, PathBuf)> {
        const INVALID: *mut c_void = -1isize as *mut c_void;
        let mut out = Vec::new();
        let mut name = [0u16; 64];
        // SAFETY: the buffer is as large as said; the search is closed below.
        let search = unsafe { FindFirstVolumeW(name.as_mut_ptr(), name.len() as u32) };
        if search == INVALID {
            return out;
        }
        loop {
            let found = numbers(&name);
            if found.is_some_and(|(n, _)| asked.id == Some(format!("{n:08x}"))) {
                for root in places(&name) {
                    let facts = facts(&Mounts, &root);
                    let at = text(&name).to_string_lossy().into_owned();
                    out.push((Volume { at, ..facts }, root));
                }
            }
            // SAFETY: as above; the search is open.
            if unsafe { FindNextVolumeW(search, name.as_mut_ptr(), name.len() as u32) } == 0 {
                break;
            }
        }
        // SAFETY: opened above, closed once.
        unsafe { FindVolumeClose(search) };
        out
    }

    /// The letters and folders a volume is mounted at.
    fn places(volume: &[u16]) -> Vec<PathBuf> {
        let mut names = vec![0u16; 1024];
        loop {
            let mut needed = 0;
            // SAFETY: a text that ends with a zero, a buffer as large as said.
            let ok = unsafe {
                GetVolumePathNamesForVolumeNameW(
                    volume.as_ptr(),
                    names.as_mut_ptr(),
                    names.len() as u32,
                    &mut needed,
                )
            };
            if ok != 0 {
                let all = names.split(|c| *c == 0).take_while(|n| !n.is_empty());
                return all
                    .map(|n| super::spelled(&String::from_utf16_lossy(n)))
                    .collect();
            }
            if (needed as usize) <= names.len() {
                return Vec::new();
            }
            names.resize(needed as usize, 0);
        }
    }
}

#[cfg(not(windows))]
mod system {
    use super::Volume;
    use crate::mounts::{mounts, Mount};
    use std::io::Result;
    use std::path::{Path, PathBuf};

    pub(super) type Mounts = Vec<Mount>;
    pub(super) fn mounted() -> Mounts {
        mounts()
    }

    /// Where the folder lies on its own volume: a Mac shows those of its data
    /// volume in `/` too.
    #[cfg(target_os = "macos")]
    pub(super) fn own(path: &Path) -> Result<PathBuf> {
        use std::os::fd::AsRawFd;
        use std::os::unix::ffi::OsStringExt;
        let open = std::fs::File::open(path)?;
        let mut own = vec![0u8; libc::PATH_MAX as usize];
        // SAFETY: the file is open, and the buffer has the size this call fills.
        let failed = unsafe {
            libc::fcntl(
                open.as_raw_fd(),
                libc::F_GETPATH_NOFIRMLINK,
                own.as_mut_ptr(),
            )
        };
        if failed == -1 {
            return Err(std::io::Error::last_os_error());
        }
        own.truncate(own.iter().position(|b| *b == 0).unwrap_or(0));
        Ok(std::ffi::OsString::from_vec(own).into())
    }
    #[cfg(not(target_os = "macos"))]
    pub(super) fn own(path: &Path) -> Result<PathBuf> {
        Ok(path.to_path_buf())
    }

    pub(super) fn root_of(mounts: &Mounts, path: &Path) -> Result<PathBuf> {
        let root = path
            .ancestors()
            .find(|a| mounts.iter().any(|m| m.point == *a));
        Ok(root.unwrap_or(Path::new("/")).to_path_buf())
    }

    pub(super) fn facts(mounts: &Mounts, root: &Path) -> Volume {
        let mount = mounts.iter().find(|m| m.point == root);
        Volume {
            id: mount.filter(|m| !m.network).and_then(known_by),
            fs: mount.map(|m| m.fs.clone()).unwrap_or_default(),
            size: fs4::total_space(root).unwrap_or(0),
            at: root.to_string_lossy().into_owned(),
        }
    }

    /// The label of a Linux file system, and otherwise the name of the folder it is
    /// mounted on, as a Mac and most desktops name that after it.
    pub(super) fn label(root: &Path) -> Option<String> {
        #[cfg(target_os = "linux")]
        if let Some(label) = written_on(root) {
            return Some(label);
        }
        let own = Path::new("/System/Volumes/Data");
        let name = root.file_name().filter(|_| root != own)?;
        Some(name.to_string_lossy().into_owned())
    }

    #[cfg(target_os = "linux")]
    fn written_on(root: &Path) -> Option<String> {
        let mounts = mounts();
        let mount = mounts.iter().find(|m| m.point == root)?;
        let device = std::fs::canonicalize(&mount.source).ok()?;
        let all = std::fs::read_dir("/dev/disk/by-label").ok()?;
        let label = all
            .flatten()
            .find(|l| std::fs::canonicalize(l.path()).is_ok_and(|d| d == device))?;
        Some(unescaped(&label.file_name().to_string_lossy()))
    }

    /// `My\x20Disk` as `My Disk`.
    #[cfg(any(target_os = "linux", test))]
    pub(super) fn unescaped(text: &str) -> String {
        let (mut out, mut rest) = (Vec::new(), text.as_bytes());
        while let Some((b, after)) = rest.split_first() {
            let code = after.strip_prefix(b"x").and_then(|a| a.get(..2));
            let code = code.and_then(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok());
            match code.filter(|_| *b == b'\\') {
                Some(byte) => {
                    out.push(byte);
                    rest = &after[3..];
                }
                None => {
                    out.push(*b);
                    rest = after;
                }
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    fn known_by(mount: &Mount) -> Option<String> {
        let own = id(mount);
        #[cfg(test)]
        let own = own.or_else(|| {
            let named = format!("{}:{}", mount.device, mount.point.display());
            super::NAMED.get().then_some(named)
        });
        own
    }

    /// The UUID of the file system, and the folder of it that is seen: a bind
    /// mount or a subvolume shows a part.
    #[cfg(target_os = "linux")]
    fn id(mount: &Mount) -> Option<String> {
        // The system has one name for a UUID: of two copies it leads to one, and the
        // other one can only say it itself.
        let uuid = by_name(mount).or_else(|| by_itself(mount))?;
        Some(format!("{uuid}:{}", mount.part))
    }

    #[cfg(target_os = "linux")]
    fn by_name(mount: &Mount) -> Option<String> {
        let device = std::fs::canonicalize(&mount.source).ok()?;
        let all = std::fs::read_dir("/dev/disk/by-uuid").ok()?;
        let uuid = all
            .flatten()
            .find(|l| std::fs::canonicalize(l.path()).is_ok_and(|d| d == device))?;
        Some(uuid.file_name().to_string_lossy().into_owned())
    }

    /// What a mounted file system says of itself; a newer kernel and some of them do.
    #[cfg(target_os = "linux")]
    fn by_itself(mount: &Mount) -> Option<String> {
        use std::os::fd::AsRawFd;
        #[repr(C)]
        struct Uuid {
            length: u8,
            bytes: [u8; 16],
        }
        /// FS_IOC_GETFSUUID: `_IOR(0x15, 0, struct fsuuid2)`.
        const GET_UUID: u32 = 2 << 30 | 17 << 16 | 0x15 << 8;
        if !on_a_disk(mount) {
            return None;
        }
        let open = std::fs::File::open(&mount.point).ok()?;
        let mut uuid = Uuid {
            length: 0,
            bytes: [0; 16],
        };
        // SAFETY: the folder is open, and the answer has the room this call fills.
        let failed = unsafe {
            libc::ioctl(
                open.as_raw_fd(),
                GET_UUID as _,
                std::ptr::from_mut(&mut uuid),
            )
        } != 0;
        if failed || uuid.length != 16 || uuid.bytes == [0; 16] {
            return None;
        }
        let text = |b: &[u8]| b.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let b = &uuid.bytes;
        let parts = [&b[..4], &b[4..6], &b[6..8], &b[8..10], &b[10..]];
        Some(parts.map(text).join("-"))
    }

    #[cfg(target_os = "linux")]
    fn on_a_disk(mount: &Mount) -> bool {
        !mount.network && mount.source.starts_with("/dev/")
    }

    #[cfg(target_os = "macos")]
    fn id(mount: &Mount) -> Option<String> {
        use std::os::unix::ffi::OsStrExt;
        #[repr(C)]
        struct Answer {
            length: u32,
            uuid: [u8; 16],
        }
        let point = std::ffi::CString::new(mount.point.as_os_str().as_bytes()).ok()?;
        // SAFETY: made of plain numbers.
        let mut ask: libc::attrlist = unsafe { std::mem::zeroed() };
        ask.bitmapcount = libc::ATTR_BIT_MAP_COUNT;
        ask.volattr = libc::ATTR_VOL_INFO | libc::ATTR_VOL_UUID;
        let mut answer = Answer {
            length: 0,
            uuid: [0; 16],
        };
        let room = std::mem::size_of::<Answer>();
        // SAFETY: a text that ends with a zero, a list of what is asked, and a
        // buffer as large as said.
        let failed = unsafe {
            libc::getattrlist(
                point.as_ptr(),
                std::ptr::from_mut(&mut ask).cast(),
                std::ptr::from_mut(&mut answer).cast(),
                room,
                0,
            )
        } != 0;
        let whole = !failed && answer.length as usize == room && answer.uuid != [0; 16];
        whole.then(|| answer.uuid.iter().map(|b| format!("{b:02x}")).collect())
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    fn id(_mount: &Mount) -> Option<String> {
        None
    }

    /// Every mount that is this volume; its `at` is the device, one for all of them.
    pub(super) fn everywhere(mounts: &Mounts, asked: &Volume) -> Vec<(Volume, PathBuf)> {
        let alike = mounts.iter().filter(|m| m.fs == asked.fs && !m.network);
        // Only what lies on a disk can be a copy of one: not a container's layers.
        #[cfg(target_os = "linux")]
        let alike = alike.filter(|m| on_a_disk(m));
        alike
            .map(|m| {
                let at = m.device.clone();
                let facts = facts(mounts, &m.point);
                (Volume { at, ..facts }, m.point.clone())
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_found_again_by_its_volume() {
        let d = crate::careful::tests::tmpdir("volume");
        let mut met = Volumes::default();
        let (nth, below) = met.of(&d).unwrap();
        assert_eq!(met.of(&d).unwrap(), (nth, below.clone()));
        assert_eq!(met.all.len(), 1);
        let (volume, root) = &met.all[0];
        assert!(volume.size > 0 && !volume.at.is_empty(), "{volume:?}");
        assert!(root.join(&below).is_dir(), "{root:?} {below:?}");
        assert!(below.is_relative());
        // The start disk of Windows and of a Mac has something to be known by.
        if cfg!(any(windows, target_os = "macos")) {
            assert!(volume.id.is_some(), "{volume:?}");
        }
        assert_eq!(locate(volume).unwrap(), *root);
        // Its letter is another one by now: found all the same.
        if volume.id.is_some() {
            let elsewhere = Volume {
                at: "Q:\\gone".into(),
                ..volume.clone()
            };
            assert_eq!(locate(&elsewhere).unwrap(), *root);
        }
        let other = Volume {
            id: Some("another".into()),
            ..volume.clone()
        };
        assert_eq!(locate(&other), Err(Why::NoSuchVolume));
        std::fs::remove_dir_all(&d).ok();
    }

    /// `/Users` and what else a Mac shows in `/` lie on its data volume.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_mac_shows_two_volumes_as_one() {
        let mut met = Volumes::default();
        let (users, below) = met.of(Path::new("/Users")).unwrap();
        assert_eq!(below, Path::new("Users"));
        assert_eq!(
            met.all[users as usize].1,
            Path::new("/System/Volumes/Data"),
            "{:?}",
            met.all
        );
        let (system, _) = met.of(Path::new("/usr/bin")).unwrap();
        assert_ne!(users, system);
        assert_ne!(met.all[0].0.id, met.all[1].0.id);
    }

    #[cfg(unix)]
    #[test]
    fn a_label_is_read_as_it_was_written() {
        assert_eq!(system::unescaped(r"My\x20Disk"), "My Disk");
        assert_eq!(system::unescaped(r"\xc3\xa4\x5c"), "ä\\");
        for text in ["plain", r"\x", r"a\xzz", ""] {
            assert_eq!(system::unescaped(text), text);
        }
    }

    #[cfg(windows)]
    #[test]
    fn paths_as_people_write_them() {
        for (own, text) in [
            (r"\\?\C:\a b\c.", r"C:\a b\c."),
            (r"\\?\UNC\server\share\x", r"\\server\share\x"),
        ] {
            assert_eq!(readable(Path::new(own)), text);
            assert_eq!(spelled(text), Path::new(own));
        }
        let volume = r"\\?\Volume{0}\x";
        assert_eq!(readable(Path::new(volume)), volume);
    }
}
