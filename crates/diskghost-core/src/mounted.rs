//! The drives of this machine, for the list at the left: what a person takes for
//! one, each once. In doubt a drive is listed.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Mutex};
use std::time::Duration;

use crate::disk_space;
use serde::Serialize;

/// A drive / mounted volume that can be scanned as a whole.
#[derive(Serialize)]
pub struct MountedDrive {
    /// Root path to scan (`C:\`, `/`, `/Volumes/Backup`).
    pub path: String,
    /// Volume label, if it has one.
    pub label: String,
    /// Filesystem (`NTFS`, …), if known.
    pub fs: String,
    /// `fixed`, `removable`, `network` or `other`.
    pub kind: String,
    /// Both 0 where it does not say: a network drive whose server is gone, a disk
    /// that could not be mounted when it was asked.
    pub total: u64,
    pub free: u64,
}

/// How long one drive may take to answer.
const PATIENCE: Duration = Duration::from_secs(3);

/// Every drive, in drive-letter / mount order. All of them are asked at once, and
/// one that does not answer is listed without its figures.
pub fn mounted_drives() -> Vec<MountedDrive> {
    let found = system::found();
    let answers: Vec<_> = found
        .into_iter()
        .map(|d| {
            let answer = ask(d.path.clone(), system::figures);
            (d, answer)
        })
        .collect();
    let until = std::time::Instant::now() + PATIENCE;
    let drives = answers.into_iter().filter_map(|(d, answer)| {
        let left = until.saturating_duration_since(std::time::Instant::now());
        let f = answer.and_then(|a| a.recv_timeout(left).ok());
        if f.as_ref().is_some_and(|f| !d.stays(f)) {
            return None;
        }
        let f = f.unwrap_or_default();
        Some(MountedDrive {
            label: f.label.unwrap_or(d.label),
            fs: f.fs.unwrap_or(d.fs),
            kind: d.kind.into(),
            path: d.path.to_string_lossy().into_owned(),
            total: f.total,
            free: f.free,
        })
    });
    drives.collect()
}

/// A drive as the system lists it, not asked yet.
#[derive(Debug, PartialEq, Eq)]
struct Found {
    path: PathBuf,
    label: String,
    fs: String,
    kind: &'static str,
}

impl Found {
    /// Mounted when somebody first looks into it. To be asked for its figures is
    /// that; where it has none then, it could not be mounted.
    fn waits(&self) -> bool {
        self.fs == "autofs"
    }

    /// Whether a drive that answers this is listed. One that holds nothing is an
    /// empty card reader.
    fn stays(&self, figures: &Figures) -> bool {
        figures.total > 0 || self.kind == "network" || self.waits()
    }
}

/// What only the drive itself can say.
#[derive(Default)]
struct Figures {
    total: u64,
    free: u64,
    label: Option<String>,
    fs: Option<String>,
}

/// Run `look` at `path` in a thread of its own: where the drive hangs, the thread
/// does and nobody else. Nothing where an earlier one still waits for it.
fn ask<T: Send + 'static>(path: PathBuf, look: fn(&Path) -> T) -> Option<mpsc::Receiver<T>> {
    static WAITING: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);
    let mut waiting = WAITING.lock().ok()?;
    if !waiting.get_or_insert_default().insert(path.clone()) {
        return None;
    }
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let answer = look(&path);
        if let Ok(mut w) = WAITING.lock() {
            w.get_or_insert_default().remove(&path);
        }
        let _ = tx.send(answer);
    });
    Some(rx)
}

#[cfg(windows)]
mod system {
    use super::{disk_space, Figures, Found};
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetLogicalDrives() -> u32;
        fn GetDriveTypeW(root: *const u16) -> u32;
        fn QueryDosDeviceW(name: *const u16, target: *mut u16, len: u32) -> u32;
        fn GetVolumeInformationW(
            root: *const u16,
            name: *mut u16,
            name_len: u32,
            serial: *mut u32,
            max_component: *mut u32,
            flags: *mut u32,
            fs_name: *mut u16,
            fs_name_len: u32,
        ) -> i32;
    }

    fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
        s.encode_wide().chain(std::iter::once(0)).collect()
    }

    fn text(buf: &[u16]) -> String {
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..end])
    }

    pub(super) fn found() -> Vec<Found> {
        const REMOVABLE: u32 = 2;
        const FIXED: u32 = 3;
        const REMOTE: u32 = 4;
        const CDROM: u32 = 5;
        // SAFETY: takes nothing.
        let mask = unsafe { GetLogicalDrives() };
        let letters = (b'A'..=b'Z').filter(|l| mask & (1 << (l - b'A')) != 0);
        letters
            .filter_map(|letter| {
                let path = format!("{}:\\", letter as char);
                // SAFETY: a text that ends with a zero, kept for the call.
                let kind = match unsafe { GetDriveTypeW(wide(path.as_ref()).as_ptr()) } {
                    CDROM => return None,
                    FIXED => "fixed",
                    REMOVABLE => "removable",
                    REMOTE => "network",
                    _ => "other",
                };
                let name = wide(format!("{}:", letter as char).as_ref());
                let mut target = [0u16; 1024];
                // SAFETY: as above, and the buffer is as long as said.
                let known = unsafe {
                    QueryDosDeviceW(name.as_ptr(), target.as_mut_ptr(), target.len() as u32)
                } != 0;
                if known && is_a_folder_of(&text(&target), mask) {
                    return None;
                }
                Some(Found {
                    path: path.into(),
                    label: String::new(),
                    fs: String::new(),
                    kind,
                })
            })
            .collect()
    }

    /// Whether a letter stands for a folder of another drive that has a letter
    /// itself, as `subst` makes one: `\??\C:\folder`. A drive stands for a device
    /// (`\Device\HarddiskVolume3`).
    pub(super) fn is_a_folder_of(target: &str, letters: u32) -> bool {
        let Some(path) = target.strip_prefix(r"\??\") else {
            return false;
        };
        match path.as_bytes() {
            [letter, b':', ..] if letter.is_ascii_alphabetic() => {
                letters & (1 << (letter.to_ascii_uppercase() - b'A')) != 0
            }
            _ => false,
        }
    }

    pub(super) fn figures(path: &Path) -> Figures {
        let mut name = [0u16; 261];
        let mut fs = [0u16; 261];
        // SAFETY: the path ends with a zero, the buffers are as long as said, and
        // what is not wanted may be null.
        let ok = unsafe {
            GetVolumeInformationW(
                wide(path.as_os_str()).as_ptr(),
                name.as_mut_ptr(),
                name.len() as u32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                fs.as_mut_ptr(),
                fs.len() as u32,
            )
        } != 0;
        let (total, free) = disk_space(path);
        Figures {
            total,
            free,
            label: ok.then(|| text(&name)),
            fs: ok.then(|| text(&fs)),
        }
    }
}

#[cfg(not(windows))]
mod system {
    use super::{disk_space, Figures, Found};
    use std::path::Path;

    pub(super) fn found() -> Vec<Found> {
        let user = std::env::var("USER").unwrap_or_default();
        let mounts = crate::mounts();
        if mounts.is_empty() {
            return folders(&user);
        }
        let mut found = super::choose(&mounts, &user);
        // A container has single files mounted into it.
        found.retain(|f| f.kind == "network" || f.waits() || f.path.is_dir());
        found
    }

    /// Where the system has no table of its mounts: every folder where drives
    /// are usually mounted, unless it is known to be a plain one.
    fn folders(user: &str) -> Vec<Found> {
        let mut found = vec![super::root(String::new())];
        for parent in super::usual_places(user) {
            for e in std::fs::read_dir(&parent).into_iter().flatten().flatten() {
                // Symlinks: macOS links the boot volume back to `/`.
                let plain = !e.file_type().is_ok_and(|t| t.is_dir());
                if plain || e.file_name().to_string_lossy() == user {
                    continue;
                }
                let answer = super::ask(e.path(), is_mount_point);
                if answer.and_then(|a| a.recv_timeout(super::PATIENCE).ok()) != Some(false) {
                    found.push(super::named(e.path(), String::new(), "other"));
                }
            }
        }
        found
    }

    fn is_mount_point(path: &Path) -> bool {
        use std::os::unix::fs::MetadataExt;
        let device = |p: &Path| std::fs::metadata(p).map(|m| m.dev());
        match (device(path), path.parent().map(device)) {
            (Ok(own), Some(Ok(above))) => own != above,
            _ => true, // it does not say: listed
        }
    }

    pub(super) fn figures(path: &Path) -> Figures {
        let (total, free) = disk_space(path);
        Figures {
            total,
            free,
            ..Figures::default()
        }
    }
}

#[cfg(any(not(windows), test))]
use choice::choose;
#[cfg(not(windows))]
use choice::{named, root, usual_places};
#[cfg(any(not(windows), test))]
mod choice {
    use super::Found;
    use crate::Mount;
    use std::path::{Path, PathBuf};

    /// File systems that hold no data of their own: memory, the system's own
    /// tables, a layer over another file system, a packed program.
    const NO_DRIVE: [&str; 24] = [
        "binfmt_misc",
        "bpf",
        "cgroup",
        "cgroup2",
        "configfs",
        "debugfs",
        "devfs",
        "devpts",
        "devtmpfs",
        "efivarfs",
        "fusectl",
        "hugetlbfs",
        "mqueue",
        "nsfs",
        "overlay",
        "proc",
        "pstore",
        "ramfs",
        "rootfs",
        "securityfs",
        "squashfs",
        "sysfs",
        "tmpfs",
        "tracefs",
    ];

    /// File systems on a disk: a drive wherever it is mounted.
    const DISK: [&str; 24] = [
        "apfs", "bcachefs", "btrfs", "exfat", "ext2", "ext3", "ext4", "f2fs", "fuseblk", "gfs2",
        "hfs", "hfsplus", "jfs", "msdos", "nilfs2", "ntfs", "ntfs3", "ocfs2", "reiserfs", "udf",
        "ufs", "vfat", "xfs", "zfs",
    ];

    /// The folders drives are mounted in for people to find them.
    pub(super) fn usual_places(user: &str) -> Vec<PathBuf> {
        let mut places: Vec<PathBuf> = ["/Volumes", "/media", "/run/media", "/mnt"]
            .map(PathBuf::from)
            .into();
        if !user.is_empty() {
            places.push(Path::new("/media").join(user));
            places.push(Path::new("/run/media").join(user));
        }
        places
    }

    pub(super) fn named(path: PathBuf, fs: String, kind: &'static str) -> Found {
        let label = path.file_name().unwrap_or_default();
        Found {
            label: label.to_string_lossy().into_owned(),
            path,
            fs,
            kind,
        }
    }

    pub(super) fn root(fs: String) -> Found {
        named("/".into(), fs, "fixed")
    }

    /// Whether the other mount shows what this one does as well: the same file
    /// system, and as much of it or more; or it lies below it.
    fn covers(this: &Mount, other: &Mount) -> bool {
        // Every ZFS data set calls itself whole; one pool holds them all.
        if this.fs == "zfs" && other.fs == "zfs" {
            let pool = |m: &Mount| m.source.split('/').next().map(str::to_string);
            return pool(this) == pool(other) && other.point.starts_with(&this.point);
        }
        this.device == other.device
            && (Path::new(&other.part).starts_with(&this.part)
                || other.point.starts_with(&this.point))
    }

    /// The drives among what is mounted: `/`, then the others by their place.
    pub(super) fn choose(mounts: &[Mount], user: &str) -> Vec<Found> {
        let top = Path::new("/");
        let places = usual_places(user);
        // At any depth: a server's folders are often mounted side by side in one.
        let usual = |m: &Mount| places.iter().any(|p| m.point.starts_with(p));
        // Where drives are mounted when first looked at, one that is there says more
        // than the folder they come into.
        let waits = |m: &Mount| {
            let more = |o: &Mount| o.point != m.point && o.point.starts_with(&m.point);
            m.fs != "autofs" || !mounts.iter().any(more)
        };
        // What the start of the machine needs, not a person.
        let boot = |m: &Mount| ["/boot", "/efi"].iter().any(|b| m.point.starts_with(b));
        let mut all: Vec<&Mount> = mounts
            .iter()
            .filter(|m| m.point != top && !NO_DRIVE.contains(&m.fs.as_str()))
            .filter(|m| waits(m))
            .filter(|m| {
                usual(m) || (DISK.contains(&m.fs.as_str()) && !m.network && !m.hidden && !boot(m))
            })
            .collect();
        all.sort_by(|a, b| a.point.cmp(&b.point));
        let start = mounts.iter().find(|m| m.point == top);
        let mut found = vec![root(start.map(|m| m.fs.clone()).unwrap_or_default())];
        for (i, m) in all.iter().enumerate() {
            let shown_before = |(j, other): (usize, &&Mount)| {
                // Of two that show the same, the first.
                i != j && covers(other, m) && (j < i || !covers(m, other))
            };
            if start.is_some_and(|s| covers(s, m)) || all.iter().enumerate().any(shown_before) {
                continue;
            }
            let kind = if m.network {
                "network"
            } else if m.point.starts_with("/media") || m.point.starts_with("/run/media") {
                "removable"
            } else {
                "other"
            };
            found.push(named(m.point.clone(), m.fs.clone(), kind));
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Mount;

    /// `point fs device part`, a network mount marked by `net`.
    fn table(lines: &str) -> Vec<Mount> {
        let mounts = lines.lines().filter(|l| !l.trim().is_empty()).map(|line| {
            let w: Vec<&str> = line.split_whitespace().collect();
            Mount {
                point: w[0].into(),
                fs: w[1].into(),
                source: w[2].into(),
                device: w[2].into(),
                part: w[3].into(),
                network: w.get(4) == Some(&"net"),
                on_first_use: false,
                hidden: w.get(4) == Some(&"hidden"),
            }
        });
        mounts.collect()
    }

    fn chosen(lines: &str) -> Vec<String> {
        let shown = |f: Found| format!("{} {}", f.path.display(), f.kind);
        choose(&table(lines), "ann")
            .into_iter()
            .map(shown)
            .collect()
    }

    #[test]
    fn disks_are_drives_wherever_they_are_mounted() {
        let found = chosen(
            "/           ext4        8:1  /
             /proc       proc        0:1  /
             /home       xfs         8:2  /
             /boot/efi   vfat        8:3  /
             /mnt/ram    tmpfs       0:9  /
             /mnt/nas    nfs4        0:5  /  net
             /mnt/own    newfs       9:9  /
             /srv/nas    nfs4        0:6  /  net
             /snap/x/1   squashfs    7:1  /
             /media/ann  tmpfs       0:8  /
             /media/ann/STICK vfat   8:33 /
             /run/user/1/gvfs fuse.gvfsd-fuse 0:7 / net",
        );
        // A plain folder below /mnt is in no table, a memory disk is no drive;
        // what is not known, but in the usual place, is in doubt and listed.
        assert_eq!(
            found,
            [
                "/ fixed",
                "/home other",
                "/media/ann/STICK removable",
                "/mnt/nas network",
                "/mnt/own other"
            ]
        );
    }

    #[test]
    fn a_drive_that_waits_or_lies_deeper_is_not_lost() {
        let found = chosen(
            "/                 ext4    8:1  /
             /boot             autofs  0:39 /
             /home/ann/auto    autofs  0:38 /
             /mnt/nas          autofs  0:40 / net
             /mnt/disk         autofs  0:47 /
             /media/ann/usb    autofs  0:48 /
             /mnt/auto         autofs  0:41 /
             /mnt/auto/films   nfs4    0:42 / net
             /mnt/nas2/photos  nfs4    0:43 / net
             /mnt/nas2/music   nfs4    0:44 / net
             /media/ann/a/b    cifs    0:45 / net
             /mnt/root/proc    proc    0:46 /
             /mnt/deep/er/disk newfs   9:9  /",
        );
        assert_eq!(
            found,
            [
                "/ fixed",
                "/media/ann/a/b network",
                "/media/ann/usb removable",
                "/mnt/auto/films network",
                "/mnt/deep/er/disk other",
                "/mnt/disk other",
                "/mnt/nas network",
                "/mnt/nas2/music network",
                "/mnt/nas2/photos network"
            ]
        );
    }

    #[test]
    fn a_disk_that_waits_is_listed_without_figures() {
        let found = |fs: &str, kind| Found {
            path: "/mnt/disk".into(),
            label: "disk".into(),
            fs: fs.into(),
            kind,
        };
        let holds = |total| Figures {
            total,
            ..Figures::default()
        };
        assert!(found("autofs", "other").stays(&holds(0)));
        assert!(found("nfs4", "network").stays(&holds(0)));
        assert!(found("vfat", "removable").stays(&holds(1)));
        assert!(!found("vfat", "removable").stays(&holds(0)));
    }

    #[test]
    fn one_file_system_is_one_drive() {
        // btrfs: the root, the home and a snapshot of one disk; two subvolumes of
        // another, of which nothing shows the whole; a third disk that is there
        // whole and in part.
        let found = chosen(
            "/            btrfs 0:20 /@
             /home        btrfs 0:20 /@home
             /mnt/a       btrfs 0:30 /@a
             /mnt/a/deep  btrfs 0:30 /@deep
             /mnt/b       btrfs 0:30 /@b
             /mnt/part    ext4  8:9  /some/folder
             /srv/whole   ext4  8:9  /
             /srv/again   ext4  8:9  /
             /mnt/bound   btrfs 0:20 /@/etc",
        );
        assert_eq!(
            found,
            [
                "/ fixed",
                "/mnt/a other",
                "/mnt/b other",
                "/srv/again other"
            ]
        );
    }

    #[test]
    fn a_container_and_a_pool() {
        let found = chosen(
            "/                overlay 0:50 /
             /etc/hosts       ext4    8:1  /var/lib/c/hosts
             /data            ext4    8:1  /srv/data",
        );
        assert_eq!(found, ["/ fixed", "/data other", "/etc/hosts other"]);
        let mut pool = table(
            "/tank     zfs 0:61 /
             /tank/a   zfs 0:62 /
             /else     zfs 0:63 /
             /         ext4 8:1 /",
        );
        for (m, source) in pool.iter_mut().zip(["tank", "tank/a", "tank/b"]) {
            m.source = source.into();
        }
        let found = choose(&pool, "").into_iter().map(|f| f.path);
        let paths: Vec<_> = found.collect();
        assert_eq!(paths, ["/", "/else", "/tank"].map(PathBuf::from));
    }

    #[test]
    fn a_mac_has_its_start_volume_and_what_is_in_volumes() {
        let found = chosen(
            "/                     apfs /dev/disk3s1s1 /
             /dev                  devfs devfs /  hidden
             /System/Volumes/Data  apfs /dev/disk3s5 / hidden
             /System/Volumes/VM    apfs /dev/disk3s6 / hidden
             /Volumes/Backup       apfs /dev/disk5s1 /
             /Volumes/share        smbfs //ann@server/share / net",
        );
        assert_eq!(
            found,
            ["/ fixed", "/Volumes/Backup other", "/Volumes/share network"]
        );
    }

    #[test]
    fn a_drive_that_hangs_holds_nobody_up() {
        let hung = PathBuf::from("/a/drive/that/hangs");
        let first = ask(hung.clone(), |_| {
            std::thread::sleep(Duration::from_secs(20))
        })
        .unwrap();
        assert!(first.recv_timeout(Duration::from_millis(50)).is_err());
        assert!(ask(hung, |_| ()).is_none(), "one thread waits, not two");
        let other = ask(PathBuf::from("/another"), |_| 7).unwrap();
        assert_eq!(other.recv_timeout(PATIENCE), Ok(7));
    }

    #[cfg(windows)]
    #[test]
    fn a_folder_with_a_letter_is_no_drive() {
        let c_and_d = 0b1100;
        let folder = |target| system::is_a_folder_of(target, c_and_d);
        assert!(folder(r"\??\C:\Users\me\project"));
        assert!(folder(r"\??\d:\"));
        for drive in [
            r"\Device\HarddiskVolume3",
            r"\Device\LanmanRedirector\;Z:0000000000012345\server\share",
            r"\??\UNC\server\share\folder",
            r"\??\X:\gone",
            r"\??\Volume{11111111-2222-3333-4444-555555555555}",
            "",
        ] {
            assert!(!folder(drive), "{drive}");
        }
    }

    #[test]
    fn this_machine_has_a_drive() {
        let all = mounted_drives();
        println!("{}", serde_json::to_string(&all).unwrap());
        let start = if cfg!(windows) { ":\\" } else { "/" };
        assert!(all.iter().any(|d| d.path.ends_with(start) && d.total > 0));
    }
}
