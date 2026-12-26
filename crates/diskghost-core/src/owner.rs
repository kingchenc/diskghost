//! Whose a holding folder is.
//!
//! A journal says from where to where files are to be moved, and who runs this may
//! be allowed to do more than who wrote it. So a holding folder is used only where
//! it is a real folder of this user, whoever made it and however it was found.

use std::path::Path;

use crate::careful::Why;
use crate::HELD_DIR;

/// Whether `.diskghost-held/<plan>` may be used: both folders are real ones and
/// this user's.
pub(crate) fn trusted(dir: &Path) -> Result<(), Why> {
    let base = dir
        .parent()
        .filter(|b| b.file_name().is_some_and(|n| n == HELD_DIR));
    let base = base.ok_or(Why::NotOurHoldingFolder)?;
    for folder in [base, dir] {
        if !is_ours(folder)? {
            return Err(Why::NotOurHoldingFolder);
        }
    }
    Ok(())
}

/// Whether `dir` is a real folder, and this user's.
pub(crate) fn is_ours(dir: &Path) -> Result<bool, Why> {
    #[cfg(test)]
    if tests::FOREIGN.with_borrow(|all| all.iter().any(|a| dir.ends_with(a))) {
        return Ok(false);
    }
    let meta = std::fs::symlink_metadata(dir)?;
    let real = meta.is_dir() && !meta.file_type().is_symlink();
    Ok(real && system::is_ours(dir, &meta))
}

#[cfg(unix)]
mod system {
    use std::fs::Metadata;
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    use std::path::Path;

    pub(super) fn is_ours(dir: &Path, meta: &Metadata) -> bool {
        // SAFETY: only asks who runs this.
        meta.uid() == unsafe { libc::geteuid() } || own_uid(dir) == Some(meta.uid())
    }

    /// Whose a folder is that this user makes beside `dir`: FAT and some servers
    /// give every file to one user, whoever made it.
    fn own_uid(dir: &Path) -> Option<u32> {
        let probe = dir.with_file_name(format!(".diskghost-{}-whose", std::process::id()));
        let mut how = std::fs::DirBuilder::new();
        how.mode(0o700).create(&probe).ok()?;
        let uid = std::fs::symlink_metadata(&probe).map(|m| m.uid());
        let _ = std::fs::remove_dir(&probe);
        uid.ok()
    }
}

/// Anybody can make a folder in the root of a drive of Windows, and may then delete
/// what others put into it.
#[cfg(windows)]
mod system {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    type Sid = *mut c_void;

    #[link(name = "advapi32")]
    extern "system" {
        fn GetNamedSecurityInfoW(
            name: *const u16,
            kind: i32,
            what: u32,
            owner: *mut Sid,
            group: *mut Sid,
            access: *mut *mut c_void,
            audit: *mut *mut c_void,
            all: *mut *mut c_void,
        ) -> u32;
        fn CheckTokenMembership(token: *mut c_void, sid: Sid, is: *mut i32) -> i32;
        fn IsWellKnownSid(sid: Sid, which: i32) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(what: *mut c_void) -> *mut c_void;
    }

    /// Whether the folder is this user's, an administrator's or the system's - or
    /// nobody's, on a file system that knows no owners.
    pub(super) fn is_ours(dir: &Path, _meta: &std::fs::Metadata) -> bool {
        const FILE: i32 = 1;
        const OWNER: u32 = 1;
        const SYSTEM: i32 = 22;
        const ADMINISTRATORS: i32 = 26;
        let name: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
        let (mut owner, mut all) = (std::ptr::null_mut(), std::ptr::null_mut());
        let none: *mut *mut c_void = std::ptr::null_mut();
        // SAFETY: a text that ends with a zero; what is not wanted may be null.
        // `owner` points into `all`, which is given back after its last use.
        unsafe {
            if GetNamedSecurityInfoW(
                name.as_ptr(),
                FILE,
                OWNER,
                &mut owner,
                none,
                none,
                none,
                &mut all,
            ) != 0
            {
                return false;
            }
            let mut mine = 0;
            let ours = owner.is_null()
                || CheckTokenMembership(std::ptr::null_mut(), owner, &mut mine) != 0 && mine != 0
                || IsWellKnownSid(owner, SYSTEM) != 0
                || IsWellKnownSid(owner, ADMINISTRATORS) != 0;
            LocalFree(all);
            ours
        }
    }
}

#[cfg(not(any(unix, windows)))]
mod system {
    pub(super) fn is_ours(_dir: &std::path::Path, _meta: &std::fs::Metadata) -> bool {
        true
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::careful::tests::tmpdir;
    use std::cell::RefCell;

    thread_local! {
        /// Ends of paths that are somebody else's.
        pub(crate) static FOREIGN: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    }

    #[test]
    fn a_folder_of_somebody_else_is_not_ours() {
        let d = tmpdir("owner");
        assert_eq!(is_ours(&d), Ok(true));
        assert_eq!(is_ours(&d.join("nowhere")), Err(Why::Gone));
        // Windows' own folder is its installer's.
        #[cfg(windows)]
        {
            let windows = std::env::var_os("SystemRoot").unwrap();
            assert_eq!(is_ours(Path::new(&windows)), Ok(false));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::{chown, symlink};
            // Only an administrator can give a folder away, and FAT has no owners.
            let theirs = d.join("theirs");
            std::fs::create_dir(&theirs).unwrap();
            if chown(&theirs, Some(12_345), None).is_ok() {
                assert_eq!(is_ours(&theirs), Ok(false));
            }
            if symlink(&d, d.join("link")).is_ok() {
                assert_eq!(is_ours(&d.join("link")), Ok(false));
            }
        }
        let held = d.join(HELD_DIR).join("p");
        std::fs::create_dir_all(&held).unwrap();
        assert_eq!(trusted(&held), Ok(()));
        assert_eq!(trusted(&d), Err(Why::NotOurHoldingFolder));
        std::fs::remove_dir_all(&d).ok();
    }
}
