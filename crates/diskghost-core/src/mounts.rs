//! What is mounted where, and which of it lies on another machine.
//!
//! All of it comes from the system's own table. A mounted folder itself is never
//! asked: where its server is gone, one look at it can hang for good.

#[cfg(any(target_os = "linux", test))]
use std::path::Path;
use std::path::PathBuf;

/// One file system, where it is mounted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mount {
    pub point: PathBuf,
    /// Its kind as the system names it (`ext4`, `apfs`, `nfs4`, `fuse.sshfs`).
    pub fs: String,
    /// What was mounted: `/dev/sda1`, `server:/share`, a name.
    pub source: String,
    /// The folder of the file system that is seen there: `/` for all of it,
    /// another one for a bind mount or a btrfs subvolume.
    pub part: String,
    /// The same for every mount of one file system.
    pub device: String,
    /// Reached over a network, or through a program (FUSE) that may do so. Of one
    /// that is mounted when it is first looked at (`autofs`): what will be.
    pub network: bool,
    /// Mounted when it is first looked at, or was so, and nothing says what: it
    /// may be a server. The same before the first look and after it.
    pub on_first_use: bool,
    /// The system itself does not show it to people (macOS).
    pub hidden: bool,
}

/// Every mount that can be seen, each mount point once. Empty where the system
/// says nothing (Windows has drive letters instead).
pub fn mounts() -> Vec<Mount> {
    system::mounts()
}

#[cfg(target_os = "linux")]
mod system {
    use std::path::Path;

    pub(super) fn mounts() -> Vec<super::Mount> {
        // Bytes, not text: one name in another encoding must not lose the rest.
        let table = std::fs::read("/proc/self/mountinfo");
        table.map_or_else(|_| Vec::new(), |t| super::parse(&t, &unit_of))
    }

    /// What systemd is to mount at `point`, in the words of its unit. It has one
    /// for each line of `/etc/fstab` too.
    fn unit_of(point: &Path) -> Option<String> {
        const PLACES: [&str; 9] = [
            "/etc/systemd/system",
            "/run/systemd/transient",
            "/run/systemd/system",
            "/run/systemd/generator.early",
            "/run/systemd/generator",
            "/usr/local/lib/systemd/system",
            "/usr/lib/systemd/system",
            "/lib/systemd/system",
            "/run/systemd/generator.late",
        ];
        let name = super::unit_name(point);
        PLACES.iter().find_map(|p| {
            let unit = std::fs::read(Path::new(p).join(&name)).ok()?;
            Some(String::from_utf8_lossy(&unit).into_owned())
        })
    }
}

#[cfg(target_os = "macos")]
mod system {
    use super::Mount;
    use std::ffi::{CStr, OsStr};
    use std::os::unix::ffi::OsStrExt;

    pub(super) fn mounts() -> Vec<Mount> {
        // NOWAIT: what the system knows, no server is asked.
        // SAFETY: without a buffer it only counts.
        let count = unsafe { libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT) };
        // Some more, for what is mounted between the two calls.
        let room = usize::try_from(count).unwrap_or(0) + 8;
        let mut table: Vec<libc::statfs> = Vec::with_capacity(room);
        let bytes = room * std::mem::size_of::<libc::statfs>();
        // SAFETY: the buffer is as large as said; the call says how many entries
        // it has filled.
        unsafe {
            let got = libc::getfsstat(table.as_mut_ptr(), bytes as libc::c_int, libc::MNT_NOWAIT);
            table.set_len(usize::try_from(got).unwrap_or(0).min(room));
        }
        let mut out: Vec<Mount> = Vec::new();
        for m in &table {
            // SAFETY: the system ends each of these with a zero.
            let text = |from: &[libc::c_char]| unsafe { CStr::from_ptr(from.as_ptr()) }.to_bytes();
            let point = OsStr::from_bytes(text(&m.f_mntonname)).into();
            let source = String::from_utf8_lossy(text(&m.f_mntfromname)).into_owned();
            // One mounted over another hides it.
            out.retain(|o| o.point != point);
            out.push(Mount {
                point,
                fs: String::from_utf8_lossy(text(&m.f_fstypename)).into_owned(),
                device: source.clone(),
                source,
                part: "/".into(),
                network: m.f_flags & libc::MNT_LOCAL as u32 == 0,
                on_first_use: false,
                hidden: m.f_flags & libc::MNT_DONTBROWSE as u32 != 0,
            });
        }
        out
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
mod system {
    pub(super) fn mounts() -> Vec<super::Mount> {
        Vec::new()
    }
}

/// File systems of another machine: servers, and the folders a host lends to
/// the machine that runs in it (`9p`, `virtiofs`, `vboxsf` ...).
#[cfg(any(target_os = "linux", test))]
const NETWORK: [&str; 25] = [
    "9p",
    "afs",
    "auristorfs",
    "beegfs",
    "ceph",
    "cifs",
    "coda",
    "davfs",
    "fhgfs",
    "fuse",
    "glusterfs",
    "gpfs",
    "lustre",
    "ncp",
    "ncpfs",
    "nfs",
    "nfs4",
    "orangefs",
    "prl_fs",
    "pvfs2",
    "smb3",
    "smbfs",
    "vboxsf",
    "virtiofs",
    "vmhgfs",
];

/// FUSE programs that only show what is on a disk of this machine. Every other
/// one (`sshfs`, `rclone`, `gvfsd-fuse` ...) may ask a network, wait, or show a
/// tree without end.
#[cfg(any(target_os = "linux", test))]
const LOCAL_FUSE: [&str; 21] = [
    "apfs-fuse",
    "archivemount",
    "bindfs",
    "cryfs",
    "dislocker",
    "encfs",
    "exfat",
    "exfat-fuse",
    "ext4fuse",
    "fuse-ext2",
    "fuse-overlayfs",
    "fuseiso",
    "gocryptfs",
    "mergerfs",
    "mhddfs",
    "ntfs-3g",
    "securefs",
    "squashfuse",
    "unionfs",
    "unionfs-fuse",
    "veracrypt",
];

/// File systems of this machine: on a disk, in memory, or over another one.
#[cfg(any(target_os = "linux", test))]
const LOCAL: [&str; 28] = [
    "bcachefs", "btrfs", "exfat", "ext2", "ext3", "ext4", "f2fs", "fuseblk", "gfs2", "hfs",
    "hfsplus", "iso9660", "jfs", "msdos", "nilfs2", "ntfs", "ntfs3", "ocfs2", "overlay", "ramfs",
    "reiserfs", "squashfs", "tmpfs", "udf", "ufs", "vfat", "xfs", "zfs",
];

#[cfg(any(target_os = "linux", test))]
fn is_network(fs: &str) -> bool {
    match fs.strip_prefix("fuse.") {
        Some(program) => !LOCAL_FUSE.contains(&program),
        None => NETWORK.contains(&fs),
    }
}

/// Whether what a systemd unit is to mount lies on a network, where it says so.
#[cfg(any(target_os = "linux", test))]
fn unit_network(unit: &str) -> Option<bool> {
    let said = |key: &str| {
        let lines = unit.lines().filter_map(|l| l.trim().strip_prefix(key));
        let values = lines.filter_map(|l| l.trim_start().strip_prefix('='));
        values.map(str::trim).rfind(|v| !v.is_empty())
    };
    let what = said("What").unwrap_or_default();
    let disk = ["/dev/", "UUID=", "LABEL=", "PARTUUID=", "PARTLABEL="];
    let on_disk = disk.iter().any(|d| what.starts_with(d)) && what != "/dev/fuse";
    if let Some(fs) = said("Type") {
        // A program is named with `fuse.` before it or without.
        let program = fs.strip_prefix("fuse.").unwrap_or(fs);
        if LOCAL.contains(&fs) || LOCAL_FUSE.contains(&program) {
            return Some(false);
        }
        if is_network(fs) {
            return Some(true);
        }
    }
    // Any other name says nothing (`sshfs`, `rclone`: what they mount is known only
    // when it is there). Then `server:/share`, `//server/share` and `ann@server:`,
    // or a disk.
    let user = what
        .split_once('@')
        .is_some_and(|(_, host)| host.contains(':'));
    if on_disk {
        Some(false)
    } else if what.starts_with("//") || what.contains(":/") || user {
        Some(true)
    } else {
        None
    }
}

/// The name systemd gives the unit that mounts at `point`: `/mnt/my disk` is
/// `mnt-my\\x20disk.mount`.
#[cfg(any(target_os = "linux", test))]
fn unit_name(point: &Path) -> String {
    let path = point.as_os_str().as_encoded_bytes();
    let path = path.strip_prefix(b"/").unwrap_or(path);
    let mut name = String::new();
    for (i, &b) in path.iter().enumerate() {
        match b {
            b'/' => name.push('-'),
            b'.' if i == 0 => name.push_str("\\x2e"),
            b if b.is_ascii_alphanumeric() || b":_.".contains(&b) => name.push(b as char),
            b => name.push_str(&format!("\\x{b:02x}")),
        }
    }
    if name.is_empty() {
        name.push('-');
    }
    name + ".mount"
}

/// The lines of `/proc/self/mountinfo`:
/// `id parent major:minor part point options [tags] - fs source options`.
/// `unit_of`: the systemd unit that mounts at a folder.
#[cfg(any(target_os = "linux", test))]
fn parse(table: &[u8], unit_of: &dyn Fn(&Path) -> Option<String>) -> Vec<Mount> {
    use std::collections::{HashMap, HashSet};
    let field = |f: Option<&[u8]>| f.map(unescaped);
    let text = |b: Vec<u8>| String::from_utf8_lossy(&b).into_owned();
    let mut all = Vec::new();
    for line in table.split(|&b| b == b'\n') {
        let mut words = line.split(|&b| b == b' ');
        let (id, parent) = (words.next(), words.next());
        let (device, part, point) = (
            field(words.next()),
            field(words.next()),
            field(words.next()),
        );
        // Any number of tags, up to a dash.
        let mut words = words.skip_while(|w| *w != b"-").skip(1);
        let (fs, source) = (field(words.next()), field(words.next()));
        let (Some(id), Some(parent), Some(device), Some(part), Some(point), Some(fs)) =
            (id, parent, device, part, point, fs)
        else {
            continue;
        };
        let fs = text(fs);
        let mount = Mount {
            point: path_of(point),
            network: is_network(&fs),
            on_first_use: false,
            fs,
            source: source.map(text).unwrap_or_default(),
            part: text(part),
            device: text(device),
            hidden: false,
        };
        all.push((id, parent, mount));
    }
    // Two mounts on one parent, one's folder above the other's: the lower one can
    // not be reached, nor what hangs on it.
    let points: HashSet<(&[u8], &Path)> = all
        .iter()
        .map(|(_, parent, m)| (*parent, m.point.as_path()))
        .collect();
    let by_id: HashMap<&[u8], usize> = all.iter().enumerate().map(|(i, m)| (m.0, i)).collect();
    let buried = |mut at: usize| {
        for _ in 0..all.len() {
            let (id, parent, m) = &all[at];
            let mut above = m.point.ancestors().skip(1);
            if above.any(|p| points.contains(&(*parent, p))) {
                return true;
            }
            match by_id.get(parent) {
                Some(&up) if id != parent => at = up,
                _ => break,
            }
        }
        false
    };
    // One mounted on the very point of another hides that one alone.
    let seen: Vec<bool> = (0..all.len())
        .map(|i| !points.contains(&(all[i].0, all[i].2.point.as_path())) && !buried(i))
        .collect();
    // What comes when first looked at has to be known before, and is the same
    // after: or a scan would give another figure once somebody looked in.
    let first_use: Vec<bool> = all
        .iter()
        .map(|(_, parent, m)| {
            let below = by_id.get(parent).map(|&i| &all[i].2);
            m.fs == "autofs" || below.is_some_and(|b| b.fs == "autofs" && b.point == m.point)
        })
        .collect();
    drop((points, by_id));
    for ((.., m), first_use) in all.iter_mut().zip(first_use) {
        if first_use {
            // Its word holds also when the table knows more: it was the only one
            // there before.
            match unit_of(&m.point).as_deref().and_then(unit_network) {
                Some(network) => m.network = network,
                None => m.on_first_use = !m.network,
            }
        }
    }
    let mounts = all.into_iter().zip(seen).filter(|(_, seen)| *seen);
    mounts.map(|((.., m), _)| m).collect()
}

/// The table writes a space, a tab, a line's end and a backslash as `\\040`.
#[cfg(any(target_os = "linux", test))]
fn unescaped(field: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(field.len());
    let mut rest = field;
    while let [first, after @ ..] = rest {
        match after {
            [a @ b'0'..=b'3', b @ b'0'..=b'7', c @ b'0'..=b'7', after @ ..] if *first == b'\\' => {
                out.push((a - b'0') * 64 + (b - b'0') * 8 + (c - b'0'));
                rest = after;
            }
            _ => {
                out.push(*first);
                rest = after;
            }
        }
    }
    out
}

#[cfg(target_os = "linux")]
fn path_of(bytes: Vec<u8>) -> PathBuf {
    use std::os::unix::ffi::OsStringExt;
    std::ffi::OsString::from_vec(bytes).into()
}
#[cfg(all(test, not(target_os = "linux")))]
fn path_of(bytes: Vec<u8>) -> PathBuf {
    String::from_utf8_lossy(&bytes).into_owned().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn points(table: &str) -> Vec<String> {
        let shown = |m: Mount| m.point.to_string_lossy().into_owned();
        parse(table.as_bytes(), &|_| None)
            .into_iter()
            .map(shown)
            .collect()
    }

    #[test]
    fn a_line_with_all_it_says() {
        let table = b"36 35 98:0 /sub\\040dir /mnt/my\\040disk rw,noatime shared:1 master:2 - ext4 /dev/sda1 rw\n\
                      a line of another kind\n\
                      40 35 0:52 / /mnt/nas rw - nfs4 server:/share rw,vers=4.2\n";
        let all = parse(table, &|_| None);
        assert_eq!(all.len(), 2);
        let own = Mount {
            point: "/mnt/my disk".into(),
            fs: "ext4".into(),
            source: "/dev/sda1".into(),
            part: "/sub dir".into(),
            device: "98:0".into(),
            network: false,
            on_first_use: false,
            hidden: false,
        };
        assert_eq!(all[0], own);
        assert!(all[1].network && all[1].source == "server:/share");
    }

    #[test]
    fn what_lies_on_another_machine() {
        for fs in [
            "nfs4",
            "cifs",
            "9p",
            "fuse",
            "fuse.sshfs",
            "fuse.gvfsd-fuse",
        ] {
            assert!(is_network(fs), "{fs}");
        }
        for fs in [
            "ext4",
            "btrfs",
            "fuseblk",
            "fuse.mergerfs",
            "fuse.ntfs-3g",
            "tmpfs",
            "zfs",
        ] {
            assert!(!is_network(fs), "{fs}");
        }
    }

    #[test]
    fn what_is_mounted_over_is_not_there() {
        // The table names the root after what hangs on it, as it does where the
        // root was moved into place.
        let table = "\
            30 20 8:2 / /home rw - ext4 /dev/sda2 rw\n\
            20 1 8:1 / / rw - ext4 /dev/sda1 rw\n\
            40 20 0:40 / /boot/efi rw - autofs systemd-1 rw\n\
            41 40 8:3 / /boot/efi rw - vfat /dev/sda3 rw\n\
            50 20 0:50 / /mnt/a/deep rw - nfs4 server:/a rw\n\
            51 50 0:51 / /mnt/a/deep/er rw - nfs4 server:/b rw\n\
            52 20 8:4 / /mnt/a rw - ext4 /dev/sda4 rw\n";
        assert_eq!(points(table), ["/home", "/", "/boot/efi", "/mnt/a"]);
        let efi = &parse(table.as_bytes(), &|_| None)[2];
        assert_eq!((efi.fs.as_str(), efi.network), ("vfat", false));
    }

    #[test]
    fn what_is_mounted_when_first_looked_at() {
        let root = "20 1 8:1 / / rw - ext4 /dev/sda1 rw\n";
        let waits = "40 20 0:40 / /mnt/my\\040disk rw - autofs systemd-1 rw\n";
        let disk = "41 40 8:3 / /mnt/my\\040disk rw - ext4 /dev/sda3 rw\n";
        let nas = "41 40 0:50 / /mnt/my\\040disk rw - nfs4 server:/a rw\n";
        let unit = |text: &'static str| {
            move |point: &Path| {
                assert_eq!(unit_name(point), "mnt-my\\x20disk.mount");
                (!text.is_empty()).then(|| text.to_string())
            }
        };
        // (network, not known), before the first look and after it
        let both = |over: &str, text: &'static str| {
            [format!("{root}{waits}"), format!("{root}{waits}{over}")].map(|table| {
                let all = parse(table.as_bytes(), &unit(text));
                assert_eq!(all.len(), 2, "{all:?}");
                (all[1].network, all[1].on_first_use)
            })
        };
        let local = "[Mount]\nWhat=/dev/disk/by-uuid/1-2\nWhere=/mnt/my disk\nType=ext4\n";
        assert_eq!(both(disk, local), [(false, false); 2]);
        assert_eq!(
            both(disk, "[Mount]\nWhat=UUID=1-2\nType=auto\n"),
            [(false, false); 2]
        );
        assert_eq!(
            both(nas, "[Mount]\nWhat=server:/a\nType=nfs4\n"),
            [(true, false); 2]
        );
        assert_eq!(
            both(nas, "[Mount]\nWhat = //server/a\n"),
            [(true, false); 2]
        );
        // A program that mounts, by its own name: nobody knows it as a disk's.
        let helper = "41 40 0:50 / /mnt/my\\040disk rw - fuse.sshfs remote:/data rw\n";
        let rclone = "41 40 0:50 / /mnt/my\\040disk rw - fuse.rclone remote: rw\n";
        for (over, unit, before) in [
            (
                helper,
                "[Mount]\nWhat=remote:/data\nType=sshfs\n",
                (true, false),
            ),
            (
                helper,
                "[Mount]\nWhat=remote:/data\nType=fuse.sshfs\n",
                (true, false),
            ),
            (
                helper,
                "[Mount]\nWhat=ann@remote:\nType=sshfs\n",
                (true, false),
            ),
            (
                rclone,
                "[Mount]\nWhat=remote:\nType=rclone\n",
                (false, true),
            ),
        ] {
            assert_eq!(both(over, unit), [before, (true, false)], "{unit}");
        }
        // What is on a disk is known by that, or by a kind that only shows one.
        let odd = "41 40 8:3 / /mnt/my\\040disk rw - fuse.newfs /dev/sda3 rw\n";
        for unit in [
            "[Mount]\nWhat=/dev/sda3\nType=newfs\n",
            "[Mount]\nWhat=/disks/a:/disks/b\nType=mergerfs\n",
            "[Mount]\nWhat=/disks/a\nType=fuse.bindfs\n",
            "[Mount]\nWhat=/dev/sda3\nType=ntfs-3g\n",
            "[Mount]\nWhat=tmpfs\nType=tmpfs\n",
        ] {
            assert_eq!(both(odd, unit), [(false, false); 2], "{unit}");
        }
        // Nothing says what comes: a disk stays unknown when it is there.
        assert_eq!(both(disk, ""), [(false, true); 2]);
        assert_eq!(both(nas, ""), [(false, true), (true, false)]);
    }

    #[test]
    fn the_names_of_units() {
        for (point, unit) in [
            ("/", "-.mount"),
            ("/mnt/nas", "mnt-nas.mount"),
            ("/mnt/a-b_c.d", "mnt-a\\x2db_c.d.mount"),
            ("/.snap", "\\x2esnap.mount"),
            ("/größe", "gr\\xc3\\xb6\\xc3\\x9fe.mount"),
        ] {
            assert_eq!(unit_name(Path::new(point)), unit);
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn this_machine_has_a_root() {
        let all = mounts();
        assert!(all.iter().any(|m| m.point == Path::new("/")), "{all:?}");
    }
}
