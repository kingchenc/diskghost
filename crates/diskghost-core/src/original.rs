//! Which of several copies is likely the original: a proposal, nothing more.
//!
//! No list of names or words is behind it. Where downloads go is asked of the
//! system, and a copy's name is known by the others of its group: `beach (1).jpg`
//! and `beach - Copy.jpg` are copies where a `beach.jpg` is there too, in whatever
//! language that was written.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::volume::readable;

/// The user's Downloads folder by its own path; nothing where the system names none.
pub(crate) fn downloads() -> Option<PathBuf> {
    std::fs::canonicalize(system::downloads()?).ok()
}

/// Of each of these file names, whether it is that of a copy: another one of them
/// with something added before the ending.
pub(crate) fn named_as_copies(names: &[String]) -> Vec<bool> {
    let names: Vec<String> = names.iter().map(|n| n.to_lowercase()).collect();
    let all: HashSet<&str> = names.iter().map(String::as_str).collect();
    if all.len() < 2 {
        return vec![false; names.len()];
    }
    let mut copies = HashSet::new();
    let mut other = String::new();
    for name in &all {
        // `a (1).tar.gz` has two endings that can be meant. A dot in front is a
        // hidden file's, and begins none.
        let mut endings: Vec<usize> = name.match_indices('.').map(|(i, _)| i).collect();
        endings.retain(|i| *i > 0);
        if endings.is_empty() {
            endings.push(name.len());
        }
        let is_copy = endings.into_iter().any(|end| {
            let before = name[..end].char_indices().skip(1);
            before.into_iter().any(|(added, _)| {
                other.clear();
                other.push_str(&name[..added]);
                other.push_str(&name[end..]);
                all.contains(other.as_str())
            })
        });
        if is_copy {
            copies.insert(*name);
        }
    }
    names.iter().map(|n| copies.contains(n.as_str())).collect()
}

/// Tells the likely original in groups of equal files that were found below one
/// folder: not one in the user's Downloads folder, nor one named as a copy of
/// another; of what is left the one with the shortest path.
pub struct Originals {
    root: PathBuf,
    /// The same by its own path.
    own: PathBuf,
    downloads: Option<PathBuf>,
}

impl Originals {
    pub fn below(root: &Path) -> Originals {
        Originals::with(root, downloads())
    }

    fn with(root: &Path, downloads: Option<PathBuf>) -> Originals {
        Originals {
            own: std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf()),
            root: root.to_path_buf(),
            downloads,
        }
    }

    /// Which of `files` it is; 0 where there are none.
    pub fn of(&self, files: &[PathBuf]) -> usize {
        let name = |f: &PathBuf| f.file_name().unwrap_or_default().to_string_lossy().into();
        let copies = named_as_copies(&files.iter().map(name).collect::<Vec<_>>());
        let rank = |i: &usize| {
            let own = files[*i].strip_prefix(&self.root).map(|b| self.own.join(b));
            let own = own.as_ref().unwrap_or(&files[*i]);
            let downloaded = self.downloads.as_ref().is_some_and(|d| own.starts_with(d));
            let shown = readable(&files[*i]);
            (downloaded, copies[*i], shown.chars().count(), shown)
        };
        (0..files.len()).min_by_key(rank).unwrap_or(0)
    }
}

#[cfg(windows)]
mod system {
    use std::ffi::{c_void, OsString};
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;

    #[repr(C)]
    struct Guid(u32, u16, u16, [u8; 8]);
    /// FOLDERID_Downloads.
    const DOWNLOADS: Guid = Guid(
        0x374D_E290,
        0x123F,
        0x4565,
        [0x91, 0x64, 0x39, 0xC4, 0x92, 0x5E, 0x46, 0x7B],
    );

    #[link(name = "shell32")]
    extern "system" {
        fn SHGetKnownFolderPath(
            folder: *const Guid,
            flags: u32,
            user: *mut c_void,
            path: *mut *mut u16,
        ) -> i32;
    }
    #[link(name = "ole32")]
    extern "system" {
        fn CoTaskMemFree(memory: *mut c_void);
    }

    pub(super) fn downloads() -> Option<PathBuf> {
        let mut path = std::ptr::null_mut();
        // SAFETY: the folder's name and a place for the answer; no user means the
        // one this runs as.
        let done = unsafe { SHGetKnownFolderPath(&DOWNLOADS, 0, std::ptr::null_mut(), &mut path) };
        let mut wide = Vec::new();
        if done == 0 && !path.is_null() {
            // SAFETY: the answer is a text that ends with a zero.
            unsafe {
                let mut at = path;
                while *at != 0 {
                    wide.push(*at);
                    at = at.add(1);
                }
            }
        }
        // SAFETY: the answer is ours to free, also where it is null.
        unsafe { CoTaskMemFree(path.cast()) };
        (!wide.is_empty()).then(|| OsString::from_wide(&wide).into())
    }
}

#[cfg(target_os = "macos")]
mod system {
    use std::ffi::{c_char, CStr, OsStr};
    use std::os::unix::ffi::OsStrExt;
    use std::path::PathBuf;

    // <sysdir.h>, a part of every Mac's own library.
    extern "C" {
        fn sysdir_start_search_path_enumeration(folder: u32, domains: u32) -> u32;
        fn sysdir_get_next_search_path_enumeration(state: u32, path: *mut c_char) -> u32;
    }
    const DOWNLOADS: u32 = 15;
    const USER: u32 = 1;

    pub(super) fn downloads() -> Option<PathBuf> {
        let mut path = [0 as c_char; libc::PATH_MAX as usize];
        // SAFETY: plain numbers, and a buffer of the size this call fills at most.
        let found = unsafe {
            let state = sysdir_start_search_path_enumeration(DOWNLOADS, USER);
            state != 0 && sysdir_get_next_search_path_enumeration(state, path.as_mut_ptr()) != 0
        };
        // SAFETY: a text that ends with a zero, the empty one where nothing was said.
        let path = unsafe { CStr::from_ptr(path.as_ptr()) }.to_bytes();
        let home = || std::env::var_os("HOME").filter(|h| !h.is_empty());
        match path.strip_prefix(b"~/") {
            _ if !found => None,
            Some(below) => Some(PathBuf::from(home()?).join(OsStr::from_bytes(below))),
            None => Some(OsStr::from_bytes(path).into()),
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    use std::path::{Path, PathBuf};

    pub(super) fn downloads() -> Option<PathBuf> {
        let var = |name: &str| {
            let value = std::env::var_os(name).map(PathBuf::from);
            value.filter(|p| p.is_absolute())
        };
        let home = var("HOME")?;
        let config = var("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"));
        let text = std::fs::read_to_string(config.join("user-dirs.dirs")).ok()?;
        named_in(&text, &home)
    }

    /// Where the file that names a user's folders has the downloads. The home
    /// folder itself means that there is no such folder.
    pub(super) fn named_in(text: &str, home: &Path) -> Option<PathBuf> {
        let mut named = text.lines().filter_map(|line| {
            let value = line.trim().strip_prefix("XDG_DOWNLOAD_DIR=")?.trim();
            let value = value.strip_prefix('"')?.strip_suffix('"')?;
            let (below, value) = match value.strip_prefix("$HOME") {
                Some(rest) => (true, rest),
                None => (false, value),
            };
            let mut path = String::new();
            let mut letters = value.chars();
            while let Some(c) = letters.next() {
                path.push(if c == '\\' { letters.next()? } else { c });
            }
            if !path.is_empty() && !path.starts_with('/') {
                return None;
            }
            Some(if below {
                home.join(path.trim_start_matches('/'))
            } else {
                path.into()
            })
        });
        named.next_back().filter(|p| p != home)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copies(names: &[&str]) -> Vec<bool> {
        let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
        named_as_copies(&names)
    }

    #[test]
    fn a_copy_is_known_by_the_name_it_was_made_of() {
        for copy in [
            "beach (1).jpg",
            "beach - Copy.jpg",
            "beach - Kopie (2).jpg",
            "Beach のコピー.JPG",
            "beach2.jpg",
        ] {
            assert_eq!(copies(&[copy, "beach.jpg"]), [true, false], "{copy}");
        }
        for other in ["sea.jpg", "beach.png", "beach (1).png", "beach", "each.jpg"] {
            assert_eq!(copies(&[other, "beach.jpg"]), [false, false], "{other}");
        }
        // Without the name it was made of nothing says that it is one.
        assert_eq!(copies(&["beach (1).jpg", "b.txt"]), [false, false]);
        assert_eq!(copies(&["beach (1).jpg", "beach (2).jpg"]), [false, false]);
        assert_eq!(copies(&["beach.jpg", "beach.jpg"]), [false, false]);
        // Of a copy of a copy both are.
        assert_eq!(
            copies(&["a (1) (1).txt", "a (1).txt", "a.txt"]),
            [true, true, false]
        );
        // More than one ending, none, and a hidden file.
        assert_eq!(copies(&["a (1).tar.gz", "a.tar.gz"]), [true, false]);
        assert_eq!(copies(&["a.tar (1).gz", "a.tar.gz"]), [true, false]);
        assert_eq!(copies(&["LICENSE copy", "LICENSE"]), [true, false]);
        assert_eq!(copies(&[".profile-old", ".profile"]), [true, false]);
        assert_eq!(copies(&["x.gitignore", ".gitignore"]), [false, false]);
        assert_eq!(copies(&["ä1.txt", "ä.txt"]), [true, false]);
        assert_eq!(copies(&[]), [false; 0]);
    }

    #[test]
    fn the_likely_original_by_each_rule_in_its_order() {
        let d = crate::careful::tests::tmpdir("original");
        std::fs::create_dir_all(d.join("got")).unwrap();
        let got = std::fs::canonicalize(d.join("got")).unwrap();
        let which = Originals::with(&d, Some(got));
        let of = |names: &[&str]| {
            let files: Vec<PathBuf> = names.iter().map(|n| d.join(n)).collect();
            names[which.of(&files)].to_string()
        };
        // Not what was downloaded, however short its path is.
        let far = "photos/2024/summer/beach.jpg";
        assert_eq!(of(&["got/b.jpg", far]), far);
        // That goes before the name.
        assert_eq!(of(&["got/b.jpg", "photos/b (1).jpg"]), "photos/b (1).jpg");
        // The name goes before the length of the path.
        assert_eq!(of(&["b 2.jpg", "x/y/z/b.jpg", "x/y/b.jpg"]), "x/y/b.jpg");
        // All of them downloaded: the other rules hold among them.
        assert_eq!(of(&["got/b (1).jpg", "got/old/b.jpg"]), "got/old/b.jpg");
        assert_eq!(of(&["b", "a"]), "a");
        std::fs::remove_dir_all(&d).ok();
    }

    /// Every Windows and every Mac has such a folder, whatever its name is.
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn the_system_says_where_downloads_go() {
        let said = system::downloads().unwrap();
        assert!(said.is_absolute(), "{said:?}");
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    #[test]
    fn the_file_of_the_users_folders_is_read() {
        let named = |text: &str| system::named_in(text, Path::new("/home/me"));
        let is = |text: &str, path: &str| assert_eq!(named(text), Some(path.into()), "{text}");
        is(
            "XDG_DOWNLOAD_DIR=\"$HOME/Downloads\"\n",
            "/home/me/Downloads",
        );
        is(
            "# a word\nXDG_MUSIC_DIR=\"$HOME/m\"\nXDG_DOWNLOAD_DIR=\"/big/T\\\"l\"\n",
            "/big/T\"l",
        );
        for none in [
            "",
            "XDG_DOWNLOAD_DIR=\"$HOME/\"",
            "XDG_DOWNLOAD_DIR=\"$HOME\"",
            "XDG_DOWNLOAD_DIR=\"near\"",
            "#XDG_DOWNLOAD_DIR=\"$HOME/x\"",
        ] {
            assert_eq!(named(none), None, "{none}");
        }
    }
}
