//! Which files belong to installed programs and games.
//!
//! Copies in there are on purpose - every game ships its own copy of a library,
//! some have a sound bank twice - and without one the program breaks. The lists
//! are in `programs.json`, for this and for the app's page.

use std::borrow::Cow;
use std::collections::HashSet;
use std::path::Path;
use std::sync::LazyLock;

use serde::Deserialize;

/// The lists as they are written: names of folders anywhere, endings of folders
/// that are one thing to the user, places from `/` on (`*`: any one name), and
/// the endings of files. Upper and lower case count in the places alone.
pub const PROGRAM_LISTS: &str = include_str!("programs.json");

#[derive(Deserialize)]
struct Written {
    folders: HashSet<String>,
    endings: HashSet<String>,
    places: Vec<String>,
    program: String,
    gamedata: String,
    more: String,
}

struct Lists {
    folders: HashSet<String>,
    endings: HashSet<String>,
    places: Vec<Vec<String>>,
    files: HashSet<String>,
}

static LISTS: LazyLock<Lists> = LazyLock::new(|| {
    let w: Written = serde_json::from_str(PROGRAM_LISTS).expect("programs.json is in order");
    let files = [&w.program, &w.gamedata, &w.more];
    let files = files.into_iter().flat_map(|l| l.split(' '));
    let names = |p: &String| p[1..].split('/').map(String::from).collect();
    Lists {
        places: w.places.iter().map(names).collect(),
        files: files.map(String::from).collect(),
        folders: w.folders,
        endings: w.endings,
    }
});

/// Whether the file at `path` is part of an installed program or a game, by a
/// folder above it or by its ending. The whole path is looked at.
pub fn is_program(path: &Path) -> bool {
    let path = shown(path);
    is_program_file(&path) || path.ancestors().skip(1).any(is_program_folder)
}

/// On a Mac what is in / is at this place too, and is meant as if it were there.
fn shown(path: &Path) -> Cow<'_, Path> {
    match path.strip_prefix("/System/Volumes/Data") {
        Ok(below) => Path::new("/").join(below).into(),
        Err(_) => path.into(),
    }
}

/// Whether the folder `path` is one of these itself; nothing is said of those
/// above it.
pub(crate) fn is_program_folder(path: &Path) -> bool {
    let named = path.file_name().is_some_and(|name| {
        let name = name.to_string_lossy().to_lowercase();
        LISTS.folders.contains(&name) || ending(&name).is_some_and(|e| LISTS.endings.contains(e))
    });
    named || is_place(path)
}

/// Whether the file `path` is one by its ending.
pub(crate) fn is_program_file(path: &Path) -> bool {
    path.file_name().is_some_and(|name| {
        let name = name.to_string_lossy().to_lowercase();
        ending(&name).is_some_and(|e| LISTS.files.contains(e))
    })
}

fn ending(name: &str) -> Option<&str> {
    name.rsplit_once('.').map(|(_, e)| e)
}

fn is_place(path: &Path) -> bool {
    let path = shown(path);
    let Ok(below) = path.strip_prefix("/") else {
        return false;
    };
    LISTS.places.iter().any(|place| {
        let mut names = below.components();
        let fits = place.iter().all(|want| {
            let name = names.next();
            name.is_some_and(|n| want == "*" || n.as_os_str() == want.as_str())
        });
        fits && names.next().is_none()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct Cases {
        theirs: Vec<String>,
        own: Vec<String>,
    }

    /// The same cases the page's test has.
    #[test]
    fn programs_and_games_are_told_from_the_users_own() {
        let cases: Cases = serde_json::from_str(include_str!("programs.test.json")).unwrap();
        // Elsewhere a `\` is a letter like any other.
        let here = |p: &&String| cfg!(windows) || !p.contains('\\');
        for p in cases.theirs.iter().filter(here) {
            assert!(is_program(Path::new(p)), "{p}");
        }
        for p in cases.own.iter().filter(here) {
            assert!(!is_program(Path::new(p)), "{p}");
        }
    }

    #[test]
    fn a_walk_leaves_them_out() {
        let d = crate::careful::tests::tmpdir("programs");
        let all = [
            "own/a.txt",
            "own/b.dll",
            "own/node_modules/c.txt",
            "My.app/d.txt",
            "steamapps/e",
        ];
        for f in all {
            std::fs::create_dir_all(d.join(f).parent().unwrap()).unwrap();
            std::fs::write(d.join(f), b"x").unwrap();
        }
        let files = |root: &Path, skip_programs| {
            let opts = crate::Options {
                skip_programs,
                ..Default::default()
            };
            let mut all: Vec<_> = crate::collect_files(root, &opts, &crate::Progress::default())
                .into_iter()
                .map(|f| f.path.file_name().unwrap().to_owned())
                .collect();
            all.sort();
            all
        };
        assert_eq!(files(&d, false).len(), 5);
        assert_eq!(files(&d, true), ["a.txt"]);
        // Somebody who points at such a folder means it.
        assert_eq!(files(&d.join("steamapps"), true), ["e"]);
        std::fs::remove_dir_all(&d).ok();
    }
}
