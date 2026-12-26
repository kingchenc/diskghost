//! Paths in JSON.
//!
//! JSON holds text, and a name need not be any: on Unix it is bytes, on Windows it can
//! have half of a pair of surrogates. Serde fails there, and with it a whole report. Here
//! what is no text in a name is shown as `�`, as on the screen. That is for reports. What
//! is read again to find a file by has to keep its name as it is.

use std::path::{Path, PathBuf};

use serde::{Serialize, Serializer};

/// A path as it is shown.
#[derive(Debug, Clone, Copy)]
pub struct Shown<'a>(pub &'a Path);

impl Serialize for Shown<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.0.to_string_lossy())
    }
}

pub(crate) fn path<S: Serializer>(path: &Path, s: S) -> Result<S::Ok, S::Error> {
    Shown(path).serialize(s)
}

pub(crate) fn paths<S: Serializer>(paths: &[PathBuf], s: S) -> Result<S::Ok, S::Error> {
    s.collect_seq(paths.iter().map(|p| Shown(p)))
}

/// Whether `path`, which came back as it was shown, may mean another file than the one
/// of that name: one beside it, or beside a folder on the way, is shown the same.
pub fn shown_is_ambiguous(path: &Path) -> bool {
    path.ancestors().any(|at| {
        let (Some(name), Some(dir)) = (at.file_name(), at.parent()) else {
            return false;
        };
        let shown = name.to_string_lossy();
        shown.contains(char::REPLACEMENT_CHARACTER)
            && std::fs::read_dir(dir).map_or(true, |all| {
                all.flatten()
                    .any(|e| e.file_name() != name && e.file_name().to_string_lossy() == shown)
            })
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::ffi::OsString;

    /// A name that is no text.
    #[cfg(windows)]
    pub(crate) fn no_text() -> OsString {
        std::os::windows::ffi::OsStringExt::from_wide(&[0x61, 0xD800, 0x62])
    }
    #[cfg(unix)]
    pub(crate) fn no_text() -> OsString {
        std::os::unix::ffi::OsStringExt::from_vec(vec![0x61, 0xFF, 0x62])
    }

    #[test]
    fn what_is_no_text_is_shown_and_the_rest_is_as_ever() {
        #[derive(Serialize)]
        struct One {
            #[serde(serialize_with = "path")]
            path: PathBuf,
            #[serde(serialize_with = "paths")]
            paths: Vec<PathBuf>,
        }
        let one = |p: PathBuf| One {
            path: p.clone(),
            paths: vec![p, PathBuf::from("x/\"y\\\n漢字 🦀\u{FFFD}")],
        };
        let odd = Path::new("d").join(no_text()).join("e");
        assert!(serde_json::to_string(&odd).is_err());
        let json = serde_json::to_value(one(odd.clone())).unwrap();
        assert_eq!(json["path"], *odd.to_string_lossy());
        assert_eq!(json["paths"][0], json["path"]);
        assert!(json["path"].as_str().unwrap().contains("a\u{FFFD}b"));
        // The same bytes as serde itself writes.
        let plain = one("Ä/b".into());
        let of = |p: &PathBuf| serde_json::to_string(p).unwrap();
        let by_serde = format!(
            r#"{{"path":{},"paths":[{},{}]}}"#,
            of(&plain.path),
            of(&plain.paths[0]),
            of(&plain.paths[1])
        );
        assert_eq!(serde_json::to_string(&plain).unwrap(), by_serde);
    }

    /// The page and an assistant know a folder of a scan by what they were shown.
    #[test]
    fn a_folder_of_a_scan_is_found_as_it_was_shown() {
        use crate::{Options, Progress, ScanTree, Snapshot};
        let d = std::env::temp_dir().join(format!("diskghost-shown-as-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let odd = d.join(no_text());
        if std::fs::create_dir_all(odd.join("in")).is_err() {
            eprintln!("not run: this file system takes no such name");
            return;
        }
        let literal = d.join("a\u{FFFD}b");
        let scan = |d: &Path| ScanTree::build(d, &Options::default(), &Progress::default());
        let tree = scan(&d);
        assert_eq!(tree.folders_shown_as(&d), [&*d]);
        assert_eq!(tree.folders_shown_as(&literal), [&*odd]);
        assert_eq!(tree.folders_shown_as(&literal.join("in")), [odd.join("in")]);
        assert!(tree.folders_shown_as(&literal.join("no")).is_empty());
        assert!(tree.folders_shown_as(&d.join("no")).is_empty());
        // Below a root that is no text itself.
        let own = scan(&odd);
        assert_eq!(own.folders_shown_as(&literal.join("in")), [odd.join("in")]);
        assert_eq!(own.folders_shown_as(&literal), [&*odd]);

        std::fs::create_dir_all(literal.join("in")).unwrap();
        let tree = scan(&d);
        let mut both = tree.folders_shown_as(&literal);
        both.sort();
        let mut want = [odd.clone(), literal.clone()];
        want.sort();
        assert_eq!(both, want);
        assert_eq!(tree.folders_shown_as(&literal.join("in")).len(), 2);
        // Each has a history of its own.
        assert_ne!(Snapshot::root_key(&odd), Snapshot::root_key(&literal));
        let text = blake3::hash("Ä/b".as_bytes()).to_hex();
        assert_eq!(Snapshot::root_key(Path::new("Ä/b")), text[..16]);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_shown_name_that_two_have_is_ambiguous() {
        let d = std::env::temp_dir().join(format!("diskghost-shown-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let literal = d.join("a\u{FFFD}b");
        std::fs::create_dir_all(literal.join("in")).unwrap();
        assert!(!shown_is_ambiguous(&d));
        assert!(!shown_is_ambiguous(&literal.join("in")));
        // Not every file system takes such a name.
        if std::fs::create_dir(d.join(no_text())).is_ok() {
            assert!(shown_is_ambiguous(&literal));
            assert!(shown_is_ambiguous(&literal.join("in")));
            assert!(!shown_is_ambiguous(&d));
        }
        std::fs::remove_dir_all(&d).unwrap();
        assert!(shown_is_ambiguous(&literal), "nobody can tell");
    }
}
