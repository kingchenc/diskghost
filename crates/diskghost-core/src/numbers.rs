//! Whether two file numbers are two files on Windows: that is up to whoever has them.
//!
//! The file systems of Windows give each file a number of its own, whatever path leads
//! to it. A drive that another program shows - storage in the cloud, a pool of folders -
//! numbers what it shows as it likes, and one file at two paths can have two numbers
//! there. It is a fixed drive to Windows all the same, and may call itself NTFS. So
//! neither of these is asked, but something only the driver of Windows itself answers.

use std::ffi::c_void;
use std::fs::File;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use crate::careful::Worth;
use crate::listing::{fs_name, opened, GetFileInformationByHandleEx, ATTRIBUTES};

#[link(name = "kernel32")]
extern "system" {
    fn DeviceIoControl(
        file: *mut c_void,
        code: u32,
        input: *const c_void,
        input_size: u32,
        output: *mut c_void,
        output_size: u32,
        written: *mut u32,
        overlapped: *mut c_void,
    ) -> i32;
    fn GetFinalPathNameByHandleW(file: *mut c_void, path: *mut u16, len: u32, flags: u32) -> u32;
}

/// What the number of the file at `path` is worth. What cannot be asked, or answers
/// oddly, is worth nothing.
pub(crate) fn worth(path: &Path) -> Worth {
    const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const NTFS_VOLUME_DATA: u32 = 0x0009_0064;
    const REFS_VOLUME_DATA: u32 = 0x0009_02D8;
    let Ok(file) = opened(path, ATTRIBUTES, OPEN_REPARSE_POINT) else {
        return Worth::Nothing;
    };
    // First, as a server hands the questions below on to its own disk.
    match protocol(&file) {
        Some(SMB) => return Worth::Name,
        Some(_) => return Worth::Nothing,
        None => {}
    }
    // Only the driver of that file system answers.
    if asked(&file, NTFS_VOLUME_DATA).is_some() || asked(&file, REFS_VOLUME_DATA).is_some() {
        return Worth::Number;
    }
    // FAT and exFAT have no such question: there it has to be a part of a disk.
    match fs_name(&file).as_deref() {
        Some("FAT" | "FAT32" | "exFAT") if on_a_disk(&file) => Worth::Number,
        _ => Worth::Nothing,
    }
}

const SMB: u32 = 0x0002_0000;

/// How the file is reached, if it is over a network.
fn protocol(file: &File) -> Option<u32> {
    const FILE_REMOTE_PROTOCOL_INFO: i32 = 13;
    let mut about = [0u32; 29];
    // SAFETY: the handle is open, and `about` is as large as said.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FILE_REMOTE_PROTOCOL_INFO,
            about.as_mut_ptr().cast(),
            std::mem::size_of_val(&about) as u32,
        )
    };
    (ok != 0).then_some(about[1])
}

/// The first number of the answer.
fn asked(file: &File, code: u32) -> Option<u32> {
    let mut answer = [0u32; 128];
    let mut written = 0;
    // SAFETY: the handle is open, and `answer` is as large as said.
    let ok = unsafe {
        DeviceIoControl(
            file.as_raw_handle(),
            code,
            std::ptr::null(),
            0,
            answer.as_mut_ptr().cast(),
            std::mem::size_of_val(&answer) as u32,
            &mut written,
            std::ptr::null_mut(),
        )
    };
    (ok != 0 && written >= 4).then_some(answer[0])
}

/// Whether its volume is what Windows itself made of a disk, and says on which.
fn on_a_disk(file: &File) -> bool {
    const VOLUME_DISK_EXTENTS: u32 = 0x0056_0000;
    let Some(volume) = device(file).as_deref().and_then(part_of_a_disk) else {
        return false;
    };
    let volume = std::fs::OpenOptions::new()
        .access_mode(0)
        .open(format!(r"\\?\GLOBALROOT{volume}"));
    volume.is_ok_and(|v| asked(&v, VOLUME_DISK_EXTENTS).is_some_and(|disks| disks > 0))
}

/// The device of a path, where it is one of those Windows names by itself.
fn part_of_a_disk(path: &str) -> Option<String> {
    const VOLUME: &str = r"\Device\HarddiskVolume";
    let number = path.strip_prefix(VOLUME)?.split('\\').next()?;
    let is_one = !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
    is_one.then(|| format!("{VOLUME}{number}"))
}

/// The path of the file by the device it is on.
fn device(file: &File) -> Option<String> {
    const BY_DEVICE: u32 = 2;
    let mut path = vec![0u16; 33_000];
    // SAFETY: the handle is open, and `path` is as long as said.
    let n = unsafe {
        GetFinalPathNameByHandleW(
            file.as_raw_handle(),
            path.as_mut_ptr(),
            path.len() as u32,
            BY_DEVICE,
        )
    };
    let path = path.get(..n as usize).filter(|p| !p.is_empty())?;
    Some(String::from_utf16_lossy(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_part_of_a_disk_is_one() {
        let of = |path| part_of_a_disk(path);
        let third = Some(r"\Device\HarddiskVolume3".to_string());
        assert_eq!(of(r"\Device\HarddiskVolume3\a\b"), third);
        assert_eq!(of(r"\Device\HarddiskVolume3"), third);
        for path in [
            r"\Device\HarddiskVolume\a",
            r"\Device\HarddiskVolumeShadowCopy1\a",
            r"\Device\HarddiskVolume3x\a",
            r"\Device\Volume{5c525759-e7bc-43c1-b075-ddceede23516}\a",
            r"\Device\Mup\server\share\a",
            r"\Device\ImDisk0\a",
            "",
        ] {
            assert_eq!(of(path), None, "{path}");
        }
    }

    #[test]
    fn a_file_here_has_a_number_of_its_own() {
        let me = std::env::current_exe().unwrap();
        let file = opened(&me, ATTRIBUTES, 0).unwrap();
        assert_eq!(worth(&me), Worth::Number, "{:?}", device(&file));
        assert!(on_a_disk(&file), "{:?}", device(&file));
        assert_eq!(worth(&me.with_file_name("not there")), Worth::Nothing);
    }
}
