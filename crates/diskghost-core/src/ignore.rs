//! The user's own ignore list: files, folders and patterns that a search for
//! duplicates and a clean-up plan leave out.
//!
//! It is empty until somebody puts something on it, and is kept in the data folder,
//! for the command line and the app alike. Its rules are those of
//! [`Options::exclude`]: every entry becomes such a pattern. What it makes a search
//! leave out is counted ([`LeftOut`]), so that nothing is missed without a word.

use std::io::{Error, ErrorKind, Result};
use std::path::{is_separator, Component, Path, PathBuf, MAIN_SEPARATOR};

use globset::GlobSet;
use serde::{Deserialize, Serialize};

use crate::dupes::replace_file;
use crate::volume::readable;
use crate::{build_globset, is_excluded, validate_globs, Options};

/// The form of the file this program writes and reads.
const FORM: u32 = 1;

/// What an entry of the list is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IgnoredKind {
    /// One file, or a folder with everything below it.
    Path,
    /// A glob, as [`Options::exclude`] has them.
    Pattern,
}

/// One entry of the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ignored {
    pub kind: IgnoredKind,
    /// The whole path, or the pattern, as the user named it.
    pub what: String,
    /// The same by its own path, where a link or another name of a drive leads
    /// there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own: Option<String>,
}

fn refused(what: &str, why: &str) -> Error {
    Error::new(ErrorKind::InvalidInput, format!("{what}: {why}"))
}

/// A path as people write it, without what Windows puts before a long one.
fn plain(path: &Path) -> PathBuf {
    if cfg!(windows) {
        readable(path).into()
    } else {
        path.to_path_buf()
    }
}

/// Names compare as in the patterns.
fn same(a: &str, b: &str) -> bool {
    a == b || cfg!(windows) && a.to_lowercase() == b.to_lowercase()
}

/// A path as the glob that matches it and nothing else.
fn literal(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for c in path.chars() {
        // Not `globset::escape`: a `\` in a name needs it too, where it is no
        // separator.
        if "?*[]{}".contains(c) || c == '\\' && !is_separator(c) {
            out.extend(['[', c, ']']);
        } else {
            out.push(c);
        }
    }
    out
}

const WILD: [char; 4] = ['*', '?', '[', '{'];

/// `path` from the root of its drive on, as it is named and by its own path (where
/// it is there). None of its names is `..`.
fn whole(path: &Path) -> Result<(String, Option<String>)> {
    let text = |p: &Path| {
        let why = "its name is no valid text and cannot be kept";
        let text = p.to_str().map(String::from);
        text.ok_or_else(|| refused(&p.to_string_lossy(), why))
    };
    let named: PathBuf = plain(&std::path::absolute(path)?).components().collect();
    let own = std::fs::canonicalize(path).ok().map(|own| plain(&own));
    let own = own.as_deref().map(text).transpose()?;
    // Behind a link `..` is not the folder that was named before it.
    if named.components().any(|c| c == Component::ParentDir) {
        let own = own.ok_or_else(|| refused(&path.to_string_lossy(), "is not there"))?;
        return Ok((own, None));
    }
    let named = text(&named)?;
    Ok(match own {
        // The same, written as the disk has it.
        Some(own) if same(&own, &named) => (own, None),
        own => (named, own),
    })
}

impl Ignored {
    /// What `text` names. With a separator in it, it is a path, or a pattern for
    /// whole ones where it has wildcards and nothing is there by that name; both
    /// begin in the current folder unless they say otherwise. Without one it is a
    /// pattern for names, wherever they are.
    pub fn of(text: &str) -> Result<Ignored> {
        if text.trim().is_empty() {
            return Err(refused("ignore list", "an empty entry"));
        }
        let drive = cfg!(windows) && text.contains(':');
        if !drive && !text.contains(is_separator) && text != "." && text != ".." {
            return Ignored::pattern(text.into(), None);
        }
        if !text.contains(WILD) || std::fs::symlink_metadata(text).is_ok() {
            return Ignored::path(Path::new(text));
        }
        if text.starts_with('*') {
            return Ignored::pattern(text.into(), None);
        }
        // Its beginning, up to the first folder that is not named outright.
        let sure = text.find(WILD).unwrap_or(text.len());
        let sure = text[..sure].rfind(is_separator).map_or(0, |end| end + 1);
        let (folder, rest) = text.split_at(sure);
        if rest.split(is_separator).any(|name| name == "..") {
            return Err(refused(text, "a pattern cannot go up by `..`"));
        }
        let (named, own) = whole(Path::new(if folder.is_empty() { "." } else { folder }))?;
        let with = |folder: String| {
            let folder = literal(folder.trim_end_matches(is_separator));
            format!("{folder}{MAIN_SEPARATOR}{rest}")
        };
        Ignored::pattern(with(named), own.map(with))
    }

    /// [`Ignored::of`] for a program whose current folder no user knows: what has a
    /// separator in it must say where it begins, by a drive, a share, a `/`, or by a
    /// `*` for anywhere. Nothing where it does not.
    pub fn of_whole(text: &str) -> Result<Option<Ignored>> {
        let bytes = text.as_bytes();
        let drive = cfg!(windows) && bytes.get(1) == Some(&b':') && bytes[0].is_ascii_alphabetic();
        if drive && bytes.len() == 2 {
            return Ignored::of(&format!("{text}{MAIN_SEPARATOR}")).map(Some);
        }
        let name = !text.contains(is_separator) && !(cfg!(windows) && text.contains(':'));
        let name = name && text != "." && text != "..";
        if name || text.starts_with('*') || Path::new(text).is_absolute() {
            return Ignored::of(text).map(Some);
        }
        Ok(None)
    }

    fn pattern(what: String, own: Option<String>) -> Result<Ignored> {
        if !validate_globs(std::slice::from_ref(&what)).is_empty() {
            return Err(refused(&what, "is not a valid pattern"));
        }
        Ok(Ignored {
            kind: IgnoredKind::Pattern,
            what,
            own,
        })
    }

    /// The file or folder `path`, whether it is there now or not.
    pub fn path(path: &Path) -> Result<Ignored> {
        let (what, own) = whole(path)?;
        Ok(Ignored {
            kind: IgnoredKind::Path,
            what,
            own,
        })
    }

    /// Whether something is there by that path now. Always for a pattern.
    pub fn is_there(&self) -> bool {
        self.kind == IgnoredKind::Pattern || std::fs::symlink_metadata(&self.what).is_ok()
    }

    fn is(&self, other: &Ignored) -> bool {
        self.kind == other.kind && same(&self.what, &other.what)
    }

    fn globs(&self) -> impl Iterator<Item = String> + '_ {
        let all = [Some(&self.what), self.own.as_ref()].into_iter().flatten();
        all.map(|text| match self.kind {
            IgnoredKind::Path => literal(text),
            IgnoredKind::Pattern => text.clone(),
        })
    }
}

/// The list. See the [module](self).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IgnoreList {
    entries: Vec<Ignored>,
}

#[derive(Serialize, Deserialize)]
struct Written {
    diskghost_ignore: u32,
    entries: Vec<Ignored>,
}

impl IgnoreList {
    /// The list's file in the data folder ([`data_dir`](crate::data_dir)).
    pub fn file(data: &Path) -> PathBuf {
        data.join("ignore.json")
    }

    /// The list kept in `data`: an empty one where there is none. One that cannot
    /// be read is an error, never an empty list: what is on it would be searched.
    pub fn load(data: &Path) -> Result<IgnoreList> {
        let file = IgnoreList::file(data);
        let bad = |why: String| {
            let text = format!("the ignore list {} {why}", file.display());
            Error::new(ErrorKind::InvalidData, text)
        };
        let text = match std::fs::read(&file) {
            Ok(text) => text,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(IgnoreList::default()),
            Err(e) => return Err(bad(format!("cannot be read: {e}"))),
        };
        let list: Written =
            serde_json::from_slice(&text).map_err(|e| bad(format!("is damaged: {e}")))?;
        if list.diskghost_ignore != FORM {
            return Err(bad("is of a newer version of this program".into()));
        }
        let list = IgnoreList {
            entries: list.entries,
        };
        let wrong = validate_globs(&list.globs(|_| true));
        if let Some(wrong) = wrong.first() {
            return Err(bad(format!("has a pattern that is none: {wrong}")));
        }
        Ok(list)
    }

    /// Change the list kept in `data`. Two that do it at once come one after the
    /// other.
    pub fn change<T>(data: &Path, how: impl FnOnce(&mut IgnoreList) -> Result<T>) -> Result<T> {
        std::fs::create_dir_all(data)?;
        let lock = std::fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(data.join("ignore.lock"))?;
        fs4::FileExt::lock(&lock)?;
        let done = (|| {
            let before = IgnoreList::load(data)?;
            let mut list = before.clone();
            let done = how(&mut list)?;
            if list != before {
                let mut text = serde_json::to_vec_pretty(&Written {
                    diskghost_ignore: FORM,
                    entries: list.entries,
                })?;
                text.push(b'\n');
                replace_file(&IgnoreList::file(data), &text)?;
            }
            Ok(done)
        })();
        let _ = fs4::FileExt::unlock(&lock);
        done
    }

    /// A list of patterns alone, as they are.
    pub(crate) fn of_patterns(patterns: &[String]) -> IgnoreList {
        let entry = |p: &String| Ignored {
            kind: IgnoredKind::Pattern,
            what: p.clone(),
            own: None,
        };
        IgnoreList {
            entries: patterns.iter().map(entry).collect(),
        }
    }

    pub fn entries(&self) -> &[Ignored] {
        &self.entries
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Put an entry on the list; false where it is there already.
    pub fn add(&mut self, new: Ignored) -> bool {
        let known = self.entries.iter().any(|e| e.is(&new));
        if !known {
            self.entries.push(new);
        }
        !known
    }

    /// Take the entry off that `text` names, as it stands on the list or as
    /// [`Ignored::of`] reads it; what it was.
    pub fn remove(&mut self, text: &str) -> Option<Ignored> {
        let read = Ignored::of(text).ok();
        let written = self.entries.iter().position(|e| same(&e.what, text));
        let nth = written.or_else(|| {
            let read = read?;
            self.entries.iter().position(|e| e.is(&read))
        })?;
        Some(self.entries.remove(nth))
    }

    fn globs(&self, which: impl Fn(&Ignored) -> bool) -> Vec<String> {
        let all = self.entries.iter().filter(|e| which(e));
        all.flat_map(Ignored::globs).collect()
    }
}

/// What the list made a search leave out. A folder is not looked into, so it counts
/// as one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LeftOut {
    pub folders: u64,
    pub files: u64,
    /// The first of them, by path.
    pub like: PathBuf,
}

impl LeftOut {
    pub(crate) fn one(path: PathBuf, folder: bool) -> LeftOut {
        LeftOut {
            folders: folder.into(),
            files: (!folder).into(),
            like: plain(&path),
        }
    }

    /// Both together.
    pub(crate) fn and(a: Option<LeftOut>, b: Option<LeftOut>) -> Option<LeftOut> {
        match (a, b) {
            (Some(a), Some(b)) => Some(LeftOut {
                folders: a.folders + b.folders,
                files: a.files + b.files,
                like: a.like.min(b.like),
            }),
            (a, b) => a.or(b),
        }
    }
}

/// The list, ready to be held against paths.
pub(crate) struct Ignoring {
    all: GlobSet,
    /// The files and folders alone.
    paths: GlobSet,
}

impl Ignoring {
    pub(crate) fn new(list: &IgnoreList) -> Ignoring {
        Ignoring {
            all: build_globset(&list.globs(|_| true)),
            paths: build_globset(&list.globs(|e| e.kind == IgnoredKind::Path)),
        }
    }

    /// Whether `path` is on the list, or below a folder that is.
    fn on_it(&self, path: &Path) -> bool {
        !self.paths.is_empty() && path.ancestors().any(|a| self.paths.is_match(a))
    }

    /// Whether `path` itself is on the list; not whether a folder above it is.
    pub(crate) fn names(&self, path: &Path) -> bool {
        self.all.is_match(path) || path.file_name().is_some_and(|n| self.all.is_match(n))
    }

    /// Whether a search of the one of `roots` that `path` is below would leave it
    /// out. Below none of them each of its names counts.
    pub(crate) fn hides(&self, roots: &[PathBuf], path: &Path) -> bool {
        if self.all.is_empty() {
            return false;
        }
        let above = roots.iter().filter(|r| path.starts_with(r));
        let root = above.max_by_key(|r| r.components().count());
        let mut below = path
            .ancestors()
            .take_while(|a| root.is_none_or(|r| *a != r.as_path()));
        let root = root.map_or(Path::new(""), |r| r);
        self.on_it(path) || below.any(|a| is_excluded(&self.all, root, a))
    }
}

/// What a walk of `root` leaves out because it was told to.
pub(crate) struct Rules {
    root: PathBuf,
    exclude: GlobSet,
    /// The root as people write it, where it is written otherwise and a pattern
    /// can tell.
    plain: Option<PathBuf>,
    ignoring: Ignoring,
    /// The root as it was named and by its own path, whole.
    roots: Vec<PathBuf>,
}

impl Rules {
    pub(crate) fn new(root: &Path, opts: &Options) -> Rules {
        let whole = |p: &String| p.contains(|c| is_separator(c) || c == ':');
        let written = plain(root);
        let mut roots = Vec::new();
        if !opts.ignore.is_empty() {
            let own = std::fs::canonicalize(root).ok();
            roots.extend(own.map(|own| plain(&own)));
            roots.extend(std::path::absolute(root).ok().map(|r| plain(&r)));
            roots.dedup();
        }
        Rules {
            root: root.to_path_buf(),
            exclude: build_globset(&opts.exclude),
            plain: (written != root && opts.exclude.iter().any(whole)).then_some(written),
            ignoring: Ignoring::new(&opts.ignore),
            roots,
        }
    }

    fn below<'a>(&self, path: &'a Path) -> &'a Path {
        path.strip_prefix(&self.root).unwrap_or(path)
    }

    /// Whether [`Options::exclude`] leaves `path` out.
    pub(crate) fn excluded(&self, path: &Path) -> bool {
        is_excluded(&self.exclude, &self.root, path)
            || self
                .plain
                .as_ref()
                .is_some_and(|plain| self.exclude.is_match(plain.join(self.below(path))))
    }

    /// Whether the ignore list has `path`, an entry of a folder that is searched.
    /// `real`: its own path, where a link led there.
    pub(crate) fn ignored(&self, path: &Path, real: Option<&Path>) -> bool {
        let all = &self.ignoring.all;
        if all.is_empty() {
            return false;
        }
        let below = self.below(path);
        self.roots
            .iter()
            .any(|root| is_excluded(all, root, &root.join(below)))
            || real.is_some_and(|real| all.is_match(plain(real)))
    }

    /// Whether what lies at `path`, the root or where a link leads, is on the list
    /// or in a folder that is.
    pub(crate) fn within_ignored(&self, path: &Path) -> bool {
        !self.ignoring.all.is_empty() && self.ignoring.on_it(&plain(path))
    }

    pub(crate) fn root_ignored(&self) -> bool {
        self.roots.iter().any(|root| self.ignoring.on_it(root))
    }

    /// Whether the walk leaves `path`, somewhere below the root, out by the list.
    pub(crate) fn hides(&self, path: &Path) -> bool {
        !self.ignoring.all.is_empty()
            && path.starts_with(&self.root)
            && self.roots.iter().any(|root| {
                let path = root.join(self.below(path));
                self.ignoring.hides(std::slice::from_ref(root), &path)
            })
    }
}

#[cfg(test)]
#[path = "ignore_tests.rs"]
mod tests;
