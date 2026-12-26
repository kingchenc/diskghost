//! What the tests need that mount file systems and give files away. Only an
//! administrator can do that, so these tests - `as_root` is in the name of each -
//! run where they are asked for, by `DISKGHOST_TESTS_AS_ROOT`, and are passed over
//! everywhere else. Where they are asked for, nothing is passed over.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::careful::tests::{knows_exclusive, links, tmpdir};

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
