//! Whether a folder lies on a hard disk. One head serves all who read there: many
//! readers at once make it jump, and all of them wait. An SSD is the faster the
//! more of them there are.

use std::path::Path;

/// Folders listed at once on a hard disk.
const LISTERS: usize = 3;
/// Files read at once on a hard disk.
const READERS: usize = 2;

/// Whether the disk that holds `path` spins. Nothing where the system does not
/// say: a network drive, a memory disk, some USB cases and disk arrays.
pub fn is_hard_disk(path: &Path) -> Option<bool> {
    system::spins(path)
}

/// How many folders to list at once below `path`: as many as `asked`, else few on
/// a hard disk and many everywhere else.
pub(crate) fn listers(asked: Option<usize>, path: &Path) -> usize {
    asked.map_or_else(|| listers_on(is_hard_disk(path)), |n| n.max(1))
}

fn listers_on(spins: Option<bool>) -> usize {
    match spins {
        Some(true) => LISTERS,
        _ => crate::walk::default_threads(),
    }
}

/// How many files to read at once below `path`, where that has a limit: on a hard
/// disk, `asked` of them or few.
pub(crate) fn readers(asked: Option<usize>, path: &Path) -> Option<usize> {
    readers_on(is_hard_disk(path), asked)
}

fn readers_on(spins: Option<bool>, asked: Option<usize>) -> Option<usize> {
    (spins == Some(true)).then(|| asked.unwrap_or(READERS).max(1))
}

/// Run `job` with its parallel work on `threads` threads, or on all there are.
pub(crate) fn with_threads<T: Send>(threads: Option<usize>, job: impl FnOnce() -> T + Send) -> T {
    let pool = threads.and_then(|n| rayon::ThreadPoolBuilder::new().num_threads(n).build().ok());
    match pool {
        Some(pool) => pool.install(job),
        None => job(),
    }
}

#[cfg(windows)]
mod system {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetVolumePathNameW(path: *const u16, root: *mut u16, len: u32) -> i32;
        fn GetVolumeNameForVolumeMountPointW(root: *const u16, name: *mut u16, len: u32) -> i32;
        fn DeviceIoControl(
            device: *mut c_void,
            code: u32,
            input: *const c_void,
            input_len: u32,
            output: *mut c_void,
            output_len: u32,
            returned: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
    }

    /// STORAGE_PROPERTY_QUERY
    #[repr(C)]
    struct Query {
        property: u32,
        kind: u32,
        more: [u8; 4],
    }
    /// DEVICE_SEEK_PENALTY_DESCRIPTOR
    #[repr(C)]
    #[derive(Default)]
    struct SeekPenalty {
        version: u32,
        size: u32,
        incurs: u8,
    }
    const QUERY_PROPERTY: u32 = 0x002D_1400;
    const SEEK_PENALTY: u32 = 7;

    pub(super) fn spins(path: &Path) -> Option<bool> {
        // Its own path: a link or a mounted folder can lead to another disk.
        let real = std::fs::canonicalize(path).ok()?;
        let wide: Vec<u16> = real.as_os_str().encode_wide().chain([0]).collect();
        let mut root = vec![0u16; wide.len() + 2];
        let mut name = [0u16; 64];
        // SAFETY: texts that end with a zero, buffers as long as said.
        let named = unsafe {
            GetVolumePathNameW(wide.as_ptr(), root.as_mut_ptr(), root.len() as u32) != 0
                && GetVolumeNameForVolumeMountPointW(
                    root.as_ptr(),
                    name.as_mut_ptr(),
                    name.len() as u32,
                ) != 0
        };
        if !named {
            return None; // a network drive is no volume
        }
        let end = name.iter().position(|&c| c == 0)?;
        // With the separator at its end it would name the root folder.
        let volume = String::from_utf16(&name[..end]).ok()?;
        let device = std::fs::OpenOptions::new()
            .access_mode(0) // only asked about, which takes no rights
            .open(volume.trim_end_matches('\\'))
            .ok()?;
        let query = Query {
            property: SEEK_PENALTY,
            kind: 0,
            more: [0; 4],
        };
        let mut answer = SeekPenalty::default();
        let mut got = 0u32;
        // SAFETY: the handle is open; both structures are of the sizes said.
        let ok = unsafe {
            DeviceIoControl(
                device.as_raw_handle(),
                QUERY_PROPERTY,
                std::ptr::from_ref(&query).cast(),
                std::mem::size_of::<Query>() as u32,
                std::ptr::from_mut(&mut answer).cast(),
                std::mem::size_of::<SeekPenalty>() as u32,
                &mut got,
                std::ptr::null_mut(),
            )
        } != 0;
        (ok && got as usize > std::mem::offset_of!(SeekPenalty, incurs))
            .then_some(answer.incurs != 0)
    }
}

#[cfg(target_os = "linux")]
mod system {
    use std::path::Path;

    pub(super) fn spins(path: &Path) -> Option<bool> {
        let real = std::fs::canonicalize(path).ok()?;
        let mounts = crate::mounts::mounts();
        let mut above = real.ancestors();
        let mount = above.find_map(|a| mounts.iter().find(|m| m.point == a))?;
        if mount.network {
            return None;
        }
        super::sysfs::spins(Path::new("/sys"), &mount.source, &mount.device)
    }
}

/// What the kernel says of its block devices, in `/sys`.
#[cfg(any(target_os = "linux", all(test, unix)))]
mod sysfs {
    use std::path::{Path, PathBuf};

    /// `source`: what was mounted; `number`: the device as `major:minor`.
    pub(super) fn spins(sys: &Path, source: &str, number: &str) -> Option<bool> {
        let by_number = || std::fs::canonicalize(sys.join("dev/block").join(number)).ok();
        // btrfs gives a number of its own that names no device: its source does.
        let by_name = || {
            let node = std::fs::canonicalize(source).ok()?;
            let name = node.strip_prefix("/dev").ok()?.to_str()?.replace('/', "!");
            std::fs::canonicalize(sys.join("class/block").join(name)).ok()
        };
        of(by_number().or_else(by_name)?, 0)
    }

    /// `device`: the folder of a disk, of a part of one, or of what is made of
    /// others (LVM, LUKS, RAID).
    fn of(device: PathBuf, depth: u32) -> Option<bool> {
        // A part lies in the folder of its disk, which alone is asked.
        let disk = if device.join("partition").exists() {
            device.parent()?.to_path_buf()
        } else {
            device
        };
        let below: Vec<PathBuf> = std::fs::read_dir(disk.join("slaves"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| std::fs::canonicalize(e.path()).ok())
            .collect();
        if !below.is_empty() && depth < 8 {
            // One hard disk among them sets the pace.
            let all: Vec<_> = below.into_iter().map(|d| of(d, depth + 1)).collect();
            return if all.contains(&Some(true)) {
                Some(true)
            } else {
                all.into_iter().collect::<Option<Vec<_>>>().map(|_| false)
            };
        }
        // A disk of a virtual machine says 1 where nothing is known of the real
        // one. That is no answer.
        let model = std::fs::read_to_string(disk.join("device/model")).unwrap_or_default();
        let name = disk.file_name()?.to_string_lossy().into_owned();
        let virtual_disk = ["vd", "xvd", "loop", "nbd", "rbd", "zram"]
            .iter()
            .any(|p| name.starts_with(p))
            || model.to_lowercase().contains("virtual")
            || ["QEMU", "VBOX"]
                .iter()
                .any(|maker| model.starts_with(maker));
        match std::fs::read_to_string(disk.join("queue/rotational")) {
            Ok(said) if said.trim() == "0" => Some(false),
            Ok(said) if said.trim() == "1" && !virtual_disk => Some(true),
            _ => None,
        }
    }
}

#[cfg(target_os = "macos")]
mod system {
    use std::ffi::{c_char, c_void, CString};
    use std::path::Path;

    type Ref = *const c_void;
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFStringCreateWithCString(allocator: Ref, text: *const c_char, encoding: u32) -> Ref;
        fn CFDictionaryGetValue(dictionary: Ref, key: Ref) -> Ref;
        fn CFGetTypeID(object: Ref) -> usize;
        fn CFDictionaryGetTypeID() -> usize;
        fn CFEqual(one: Ref, other: Ref) -> u8;
        fn CFRelease(object: Ref);
    }
    #[link(name = "IOKit", kind = "framework")]
    extern "C" {
        fn IOBSDNameMatching(port: u32, options: u32, name: *const c_char) -> Ref;
        fn IOServiceGetMatchingService(port: u32, matching: Ref) -> u32;
        fn IORegistryEntrySearchCFProperty(
            entry: u32,
            plane: *const c_char,
            key: Ref,
            allocator: Ref,
            options: u32,
        ) -> Ref;
        fn IOObjectRelease(object: u32) -> i32;
    }
    const UTF8: u32 = 0x0800_0100;
    /// Go on at what the entry hangs on, up to the disk itself.
    const RECURSIVELY_UP: u32 = 1 | 2;

    struct Text(Ref);
    impl Text {
        fn new(text: &str) -> Option<Text> {
            let text = CString::new(text).ok()?;
            // SAFETY: a text that ends with a zero, copied by the call.
            let made = unsafe { CFStringCreateWithCString(std::ptr::null(), text.as_ptr(), UTF8) };
            (!made.is_null()).then_some(Text(made))
        }
    }
    impl Drop for Text {
        fn drop(&mut self) {
            // SAFETY: made by `new`, released once.
            unsafe { CFRelease(self.0) }
        }
    }

    pub(super) fn spins(path: &Path) -> Option<bool> {
        let real = std::fs::canonicalize(path).ok()?;
        let mounts = crate::mounts::mounts();
        let mut above = real.ancestors();
        let mount = above.find_map(|a| mounts.iter().find(|m| m.point == a))?;
        let name = CString::new(mount.source.strip_prefix("/dev/")?).ok()?;
        let characteristics = Text::new("Device Characteristics")?;
        let (medium, spinning, solid) = (
            Text::new("Medium Type")?,
            Text::new("Rotational")?,
            Text::new("Solid State")?,
        );
        // SAFETY: every reference is checked before it is used and released once;
        // the matching one is taken by the call it is given to. What a dictionary
        // answers belongs to it.
        unsafe {
            let matching = IOBSDNameMatching(0, 0, name.as_ptr());
            if matching.is_null() {
                return None;
            }
            let entry = IOServiceGetMatchingService(0, matching);
            if entry == 0 {
                return None;
            }
            let found = IORegistryEntrySearchCFProperty(
                entry,
                c"IOService".as_ptr(),
                characteristics.0,
                std::ptr::null(),
                RECURSIVELY_UP,
            );
            IOObjectRelease(entry);
            if found.is_null() {
                return None;
            }
            let mut answer = None;
            if CFGetTypeID(found) == CFDictionaryGetTypeID() {
                let kind = CFDictionaryGetValue(found, medium.0);
                if !kind.is_null() {
                    if CFEqual(kind, spinning.0) != 0 {
                        answer = Some(true);
                    } else if CFEqual(kind, solid.0) != 0 {
                        answer = Some(false);
                    }
                }
            }
            CFRelease(found);
            answer
        }
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod system {
    pub(super) fn spins(_path: &std::path::Path) -> Option<bool> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hard_disk_is_read_gently_unless_told_otherwise() {
        let many = crate::walk::default_threads();
        assert_eq!(listers_on(Some(true)), LISTERS);
        assert_eq!(listers_on(Some(false)), many);
        assert_eq!(listers_on(None), many, "not known is as ever");
        assert_eq!(listers(Some(16), Path::new("/")), 16);
        assert_eq!(readers_on(Some(true), None), Some(READERS));
        assert_eq!(readers_on(Some(true), Some(16)), Some(16));
        assert_eq!(readers_on(Some(false), None), None);
        assert_eq!(readers_on(None, Some(16)), None);
        assert_eq!(with_threads(Some(2), rayon::current_num_threads), 2);
    }

    #[test]
    fn this_disk_can_be_asked() {
        // What it says is the machine's own; that it says it is the test.
        let said = is_hard_disk(&std::env::temp_dir());
        println!("the disk with the temporary folder: {said:?}");
        assert_eq!(is_hard_disk(Path::new("/no/such/folder")), None);
    }

    #[cfg(unix)]
    #[test]
    fn what_the_kernel_says_of_disks_and_what_is_made_of_them() {
        use std::os::unix::fs::symlink;
        let sys = std::env::temp_dir().join(format!("diskghost-sys-{}", std::process::id()));
        std::fs::remove_dir_all(&sys).ok();
        for dir in ["class/block", "dev/block"] {
            std::fs::create_dir_all(sys.join(dir)).unwrap();
        }
        let device = |name: &str, number: &str, inside: &str, files: &[(&str, &str)]| {
            let at = sys.join("devices").join(inside).join(name);
            std::fs::create_dir_all(&at).unwrap();
            for (file, text) in files {
                std::fs::create_dir_all(at.join(file).parent().unwrap()).unwrap();
                std::fs::write(at.join(file), text).unwrap();
            }
            symlink(&at, sys.join("class/block").join(name)).unwrap();
            symlink(&at, sys.join("dev/block").join(number)).unwrap();
        };
        let made_of = |name: &str, number: &str, parts: &[&str]| {
            // Such a device says 0 whatever is below it.
            device(name, number, "virtual", &[("queue/rotational", "0\n")]);
            let slaves = sys.join("devices/virtual").join(name).join("slaves");
            std::fs::create_dir_all(&slaves).unwrap();
            for p in parts {
                symlink(sys.join("class/block").join(p), slaves.join(p)).unwrap();
            }
        };
        device("sda", "8:0", "", &[("queue/rotational", "1\n")]);
        device("sda1", "8:1", "sda", &[("partition", "1\n")]);
        device("nvme0n1", "259:0", "", &[("queue/rotational", "0\n")]);
        device("nvme0n1p2", "259:2", "nvme0n1", &[("partition", "2\n")]);
        device("vda", "253:0", "", &[("queue/rotational", "1\n")]);
        let lent = [
            ("queue/rotational", "1\n"),
            ("device/model", "Virtual Disk\n"),
        ];
        device("sdd", "8:48", "", &lent);
        let vbox = [
            ("queue/rotational", "1\n"),
            ("device/model", "VBOX HARDDISK   \n"),
        ];
        device("sde", "8:64", "", &vbox);
        made_of("dm-0", "252:0", &["sda1"]);
        made_of("dm-1", "252:1", &["nvme0n1p2"]);
        made_of("dm-2", "252:2", &["dm-0"]);
        made_of("md0", "9:0", &["nvme0n1p2", "sda1"]);
        made_of("md1", "9:1", &["nvme0n1p2", "vda"]);
        for (number, spins) in [
            ("8:0", Some(true)),
            ("8:1", Some(true)),
            ("259:0", Some(false)),
            ("259:2", Some(false)),
            ("253:0", None),
            ("8:48", None),
            ("8:64", None),
            ("252:0", Some(true)),
            ("252:1", Some(false)),
            ("252:2", Some(true)),
            ("9:0", Some(true)),
            ("9:1", None),
            ("0:42", None),
        ] {
            assert_eq!(sysfs::spins(&sys, "none", number), spins, "{number}");
        }
        std::fs::remove_dir_all(&sys).ok();
    }
}
