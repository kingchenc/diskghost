//! What the tests need that mount file systems and give files away. Only an
//! administrator can do that, so these tests - `as_root` is in the name of each -
//! run where they are asked for, by `DISKGHOST_TESTS_AS_ROOT`, and are passed over
//! everywhere else. Where they are asked for, nothing is passed over.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::careful::tests::{knows_exclusive, links, tmpdir};
use crate::{remember, remembered_drives, DriveState, Options, Progress, ScanTree};

const ASKED: &str = "DISKGHOST_TESTS_AS_ROOT";

pub(crate) fn asked() -> bool {
    let asked = std::env::var_os(ASKED).is_some();
    // SAFETY: only asks who runs this.
    let root = unsafe { libc::geteuid() } == 0;
    assert!(root || !asked, "{ASKED} is set, and this is not root");
    asked
}

/// A mount as long as the test needs it.
pub(crate) struct Mounted(PathBuf);

impl Mounted {
    pub(crate) fn new(args: &[&str], at: &Path) -> Mounted {
        run(Command::new("mount").args(args).arg(at));
        Mounted(at.to_path_buf())
    }
}

impl Drop for Mounted {
    fn drop(&mut self) {
        let done = Command::new("umount").arg(&self.0).output();
        let gone = done.is_ok_and(|o| o.status.success());
        // A test that failed says so itself.
        assert!(
            gone || std::thread::panicking(),
            "still in use: {:?}",
            self.0
        );
    }
}

fn run(command: &mut Command) {
    let done = command.output();
    let done = done.unwrap_or_else(|e| panic!("{command:?}: {e}"));
    let said = [done.stdout, done.stderr].concat();
    let said = String::from_utf8_lossy(&said).into_owned();
    assert!(done.status.success(), "{command:?}: {said}");
}

/// A drive taken off and put in at another place is known by itself, and one that is
/// there twice is taken for neither.
#[test]
fn as_root_a_drive_that_comes_back_elsewhere() {
    if !asked() {
        return;
    }
    let d = tmpdir("remembered");
    let (data, first, second) = (d.join("data"), d.join("first"), d.join("second"));
    let images = [d.join("image"), d.join("copy")];
    let file = std::fs::File::create(&images[0]).unwrap();
    file.set_len(64 << 20).unwrap();
    drop(file);
    run(Command::new("mkfs.ext4")
        .args(["-q", "-F", "-L", "My Disk"])
        .arg(&images[0]));
    // The names a mounted image is found by are the system's to make.
    let settled = || run(Command::new("udevadm").arg("settle"));
    let put_in = |image: &Path, at: &Path| {
        std::fs::create_dir_all(at).unwrap();
        let mounted = Mounted::new(&["-o", "loop", image.to_str().unwrap()], at);
        settled();
        mounted
    };
    let drive = || {
        let mut all = remembered_drives(&data);
        assert_eq!(all.len(), 1, "{all:?}");
        all.pop().unwrap()
    };
    let mounted = put_in(&images[0], &first);
    std::fs::write(first.join("a"), [1; 9_000]).unwrap();
    let progress = Progress::default();
    progress.record();
    ScanTree::build(&first, &Options::default(), &progress);
    let kept = remember(&progress, &data, None).unwrap();
    assert_eq!(kept[0].not, None, "{kept:?}");
    let known = drive();
    assert_eq!(
        (known.state, known.label.as_str()),
        (DriveState::Online, "My Disk")
    );
    assert_eq!((Path::new(&known.at), known.files), (first.as_path(), 1));
    drop(mounted);
    assert_eq!(drive().state, DriveState::Offline);
    assert_eq!(Path::new(&drive().at), first);

    let mounted = put_in(&images[0], &second);
    let back = drive();
    assert_eq!(
        (back.state, Path::new(&back.at)),
        (DriveState::Online, second.as_path())
    );
    assert_eq!(back.id, known.id);
    std::fs::copy(&images[0], &images[1]).unwrap();
    let copy = put_in(&images[1], &first);
    assert_eq!(drive().state, DriveState::TwoAlike);
    drop((copy, mounted));
    std::fs::remove_dir_all(&d).ok();
}

/// The tests that work with files, on file systems that can do less: FAT and exFAT
/// give a file one name alone, and NTFS as a program (FUSE) has it knows no rename
/// that replaces nothing.
#[test]
fn as_root_on_other_file_systems() {
    if !asked() {
        return;
    }
    let d = tmpdir("file-systems");
    for (kind, make, several_names, exclusive) in [
        ("vfat", &["mkfs.vfat"][..], false, true),
        ("exfat", &["mkfs.exfat"][..], false, true),
        ("ntfs-3g", &["mkntfs", "-F", "-Q"][..], true, false),
    ] {
        let (image, at) = (d.join("image"), d.join(kind));
        let file = std::fs::File::create(&image).unwrap();
        file.set_len(200 << 20).unwrap();
        drop(file);
        run(Command::new(make[0]).args(&make[1..]).arg(&image));
        std::fs::create_dir(&at).unwrap();
        let image_name = image.to_str().unwrap();
        let mounted = Mounted::new(&["-o", "loop", "-t", kind, image_name], &at);
        assert_eq!(links(&at), several_names, "{kind}");
        assert_eq!(knows_exclusive(&at), exclusive, "{kind}");
        let tests = ["careful::", "held::", "plan::", "volume::"];
        run(Command::new(std::env::current_exe().unwrap())
            .args(tests)
            .args(["--skip", "as_root"])
            .env("DISKGHOST_TEST_DIR", &at)
            .env_remove(ASKED));
        drop(mounted);
        std::fs::remove_file(&image).unwrap();
    }
    std::fs::remove_dir_all(&d).ok();
}
