//! Where a walk does not go on although a folder is there: into a network drive
//! met on the way, or off the file system it was told to stay on.
//!
//! The mount table says what is a network drive, by its path alone. The folder
//! itself is not touched: where its server is gone, a look at it hangs, and no
//! cancel reaches a program that hangs in the system.

use std::collections::{HashMap, HashSet};
use std::fs::Metadata;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::Options;

/// Why a folder was not entered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// It lies on another machine, or behind a program that may ask one.
    Network,
    /// It lies on another file system, and the walk was to stay on one.
    OtherFileSystem,
    /// It is mounted when somebody first looks into it, and nothing says what: it
    /// can be a server. It is left out whether somebody looked before or not.
    FirstUse,
    /// A network drive that shows the same folders inside each other for ever.
    Loop,
    /// The same folder is measured at another place below the root: the data
    /// volume of a Mac shows its folders there and in `/`.
    ShownElsewhere,
    /// Copies a clean-up plan put aside wait in it, and the walk was to leave
    /// those out.
    Held,
}

impl std::fmt::Display for Reason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Reason::Network => "on a network",
            Reason::OtherFileSystem => "on another file system",
            Reason::FirstUse => "mounted when first used",
            Reason::Loop => "the same folders over and over",
            Reason::ShownElsewhere => "measured where it is shown first",
            Reason::Held => "a clean-up plan's holding folder",
        })
    }
}

/// A folder that is there and was not read, by intent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotEntered {
    #[serde(serialize_with = "crate::shown::path")]
    pub path: PathBuf,
    pub reason: Reason,
}

/// Where a link leads.
pub(crate) enum Leads {
    /// To nothing that can be read.
    Nowhere,
    /// To another machine, which was not asked. `folder`: it is one for sure.
    Network { folder: bool, why: Reason },
    /// To this file or folder, by its own path.
    To(PathBuf, Metadata),
}

/// The own path of what a link stands for, as far as that may be asked.
enum Target {
    At(PathBuf),
    /// Beyond `at` a network drive begins.
    Network {
        folder: bool,
        at: PathBuf,
    },
}

/// The bounds of one walk.
pub(crate) struct Bounds {
    /// The folders network drives are mounted on, or what may be one - spelled as
    /// the walk meets them, or by their own paths where links are followed.
    network: HashMap<PathBuf, Reason>,
    /// Network drives are entered: asked for, or the root is on one itself.
    enter: bool,
    /// The root itself is on a network drive.
    root_on_network: bool,
    /// The devices the walk is to stay on; empty: any.
    devices: Vec<u64>,
    /// Folders the walk meets at another place too, spelled as `network` is.
    again: HashSet<PathBuf>,
    firmlinks: Firmlinks,
}

impl Bounds {
    /// `real`: the root's own path.
    pub(crate) fn new(root: &Path, real: &Path, opts: &Options) -> Bounds {
        let (network, root_on_network) = system::network(root, real, opts.follow_symlinks);
        let firmlinks = Firmlinks::of_this_machine();
        Bounds {
            again: firmlinks.met_again(root, real, opts.follow_symlinks),
            firmlinks,
            network,
            enter: opts.network || root_on_network,
            root_on_network,
            devices: if opts.one_file_system {
                system::devices(root)
            } else {
                Vec::new()
            },
        }
    }

    /// Bounds with these folders for network drives.
    #[cfg(test)]
    pub(crate) fn with_network(network: &[&Path], enter: bool) -> Bounds {
        Bounds {
            network: network
                .iter()
                .map(|p| (p.to_path_buf(), Reason::Network))
                .collect(),
            enter,
            root_on_network: false,
            devices: Vec::new(),
            again: HashSet::new(),
            firmlinks: Firmlinks::default(),
        }
    }

    pub(crate) fn root_on_network(&self) -> bool {
        self.root_on_network
    }

    /// Whether the folder `at` is where a network drive begins.
    pub(crate) fn is_network(&self, at: &Path) -> bool {
        !self.network.is_empty() && self.network.contains_key(at)
    }

    /// Why the network drive at `at` is not entered.
    fn why(&self, at: &Path) -> Reason {
        self.network.get(at).copied().unwrap_or(Reason::Network)
    }

    /// Whether `at`, a path of its own, is on a network drive or below one.
    pub(crate) fn lies_on_network(&self, at: &Path) -> bool {
        !self.network.is_empty() && at.ancestors().any(|a| self.network.contains_key(a))
    }

    /// Whether a network drive shows the same folders over and over at `path`.
    pub(crate) fn repeats(&self, root: &Path, path: &Path) -> bool {
        repeats(path.strip_prefix(root).unwrap_or(path))
    }

    /// Why not to go into a folder, if so. `path`: as the walk spells it below
    /// its root; `real`: its own path, where links are followed; `on_network`: it lies on a network drive; `device`: asked only
    /// where that matters.
    pub(crate) fn stops(
        &self,
        root: &Path,
        path: &Path,
        real: Option<&PathBuf>,
        on_network: bool,
        device: impl FnOnce() -> Option<u64>,
    ) -> Option<Reason> {
        let at = real.map_or(path, |r| r);
        if on_network && !self.enter {
            return Some(self.why(at));
        }
        if self.again.contains(at) {
            return Some(Reason::ShownElsewhere);
        }
        if self.other_device(device) {
            return Some(Reason::OtherFileSystem);
        }
        (on_network && self.repeats(root, path)).then_some(Reason::Loop)
    }

    /// Whether what `device` is asked of lies where the walk is not to go.
    pub(crate) fn other_device(&self, device: impl FnOnce() -> Option<u64>) -> bool {
        !self.devices.is_empty() && device().is_some_and(|d| !self.devices.contains(&d))
    }

    /// Where `link` leads: found out without asking a network drive that is not
    /// to be entered.
    pub(crate) fn follow(&self, link: &Path) -> Leads {
        let stop = |at: &Path| !self.enter && self.is_network(at);
        let to = match system::target(link, stop, self.enter) {
            Target::At(to) => self.firmlinks.as_shown(to),
            Target::Network { folder, at } => {
                let why = self.why(&at);
                return Leads::Network { folder, why };
            }
        };
        match std::fs::metadata(&to) {
            Ok(meta) => Leads::To(to, meta),
            Err(_) => Leads::Nowhere,
        }
    }
}

/// A Mac's start volume is two, shown as one: `/Users` and others are doors
/// (firmlinks) into the data volume, which is mounted at `/System/Volumes/Data`
/// too. So all that is behind them can be met twice.
#[derive(Default)]
struct Firmlinks(Vec<Firmlink>);

struct Firmlink {
    /// `/Users`
    shown: PathBuf,
    /// `/System/Volumes/Data/Users`
    data: PathBuf,
}

/// A path as a Mac shows it, not as it lies on the data volume. Everywhere else it is
/// the same.
pub(crate) fn as_shown(path: PathBuf) -> PathBuf {
    ALL.as_shown(path)
}

static ALL: std::sync::LazyLock<Firmlinks> = std::sync::LazyLock::new(Firmlinks::of_this_machine);

/// Where a Mac's data volume is shown: the folders another volume begins at although
/// nothing is mounted there.
pub(crate) fn doors() -> impl Iterator<Item = PathBuf> {
    ALL.0.iter().map(|f| f.shown.clone())
}

impl Firmlinks {
    #[cfg(not(target_os = "macos"))]
    fn of_this_machine() -> Firmlinks {
        Firmlinks::default()
    }

    /// What the system lists, and what lies on top of the data volume; each only
    /// where both ways lead to one folder.
    #[cfg(target_os = "macos")]
    fn of_this_machine() -> Firmlinks {
        use std::os::unix::fs::MetadataExt;
        let data = Path::new("/System/Volumes/Data");
        let list = std::fs::read_to_string("/usr/share/firmlinks").unwrap_or_default();
        let mut all = Firmlinks::listed(&list, data);
        for e in std::fs::read_dir(data).into_iter().flatten().flatten() {
            all.push(Path::new("/").join(e.file_name()), e.path());
        }
        let folder = |p: &Path| {
            let m = std::fs::symlink_metadata(p).ok()?;
            m.is_dir().then(|| (m.dev(), m.ino()))
        };
        all.0
            .retain(|f| folder(&f.shown).is_some_and(|id| folder(&f.data) == Some(id)));
        all
    }

    /// The system's own list: a line for each, the path it is shown at, a tab, the
    /// path on the data volume.
    #[cfg(any(target_os = "macos", all(unix, test)))]
    fn listed(list: &str, data: &Path) -> Firmlinks {
        let mut all = Firmlinks::default();
        for (shown, at) in list.lines().filter_map(|l| l.split_once('\t')) {
            all.push(PathBuf::from(shown), data.join(at.trim_start_matches('/')));
        }
        all
    }

    #[cfg(any(target_os = "macos", all(unix, test)))]
    fn push(&mut self, shown: PathBuf, data: PathBuf) {
        if self.0.iter().all(|f| f.data != data) {
            self.0.push(Firmlink { shown, data });
        }
    }

    /// The folders of the data volume that a walk of `root` meets where they are
    /// shown too. Without that second place below the root they are read here.
    fn met_again(&self, root: &Path, real: &Path, follow: bool) -> HashSet<PathBuf> {
        let both = |f: &&Firmlink| f.shown.starts_with(real) && f.data != real;
        let spelled = |f: &Firmlink| {
            let below = f.data.strip_prefix(real).ok()?;
            Some(if follow {
                f.data.clone()
            } else {
                root.join(below)
            })
        };
        self.0.iter().filter(both).filter_map(spelled).collect()
    }

    /// A path into the data volume, as it is shown.
    fn as_shown(&self, at: PathBuf) -> PathBuf {
        let way = |f: &Firmlink| Some(f.shown.join(at.strip_prefix(&f.data).ok()?));
        self.0.iter().find_map(way).unwrap_or(at)
    }
}

/// Some network drives show a link to a folder as that folder, each time as a
/// new one: `subsystem/x/subsystem/x/...` without end. Two or more names in a row
/// that come three times one after the other are taken for that.
fn repeats(below: &Path) -> bool {
    let names: Vec<_> = below.components().collect();
    let n = names.len();
    (2..=n / 3).any(|len| {
        let last = &names[n - len..];
        names[n - 2 * len..n - len] == *last && names[n - 3 * len..n - 2 * len] == *last
    })
}

#[cfg(unix)]
pub(crate) use system::device;
#[cfg(unix)]
mod system {
    use super::{Reason, Target};
    use std::collections::{HashMap, VecDeque};
    use std::ffi::OsString;
    use std::fs::Metadata;
    use std::os::unix::fs::MetadataExt;
    use std::path::{Component, Path, PathBuf};

    pub(crate) fn device(meta: &Metadata) -> Option<u64> {
        Some(meta.dev())
    }

    /// The folders network drives are mounted on, and whether `real` lies on one.
    pub(super) fn network(
        root: &Path,
        real: &Path,
        follow: bool,
    ) -> (HashMap<PathBuf, Reason>, bool) {
        let mounts = crate::mounts::mounts();
        let own = real
            .ancestors()
            .find_map(|a| mounts.iter().find(|m| m.point == a));
        let away = |m: &&crate::mounts::Mount| m.network || m.on_first_use;
        let on_network = own.as_ref().is_some_and(away);
        let points = mounts.iter().filter(away);
        let spelled = |m: &crate::mounts::Mount| {
            let why = if m.network {
                Reason::Network
            } else {
                Reason::FirstUse
            };
            if follow {
                return Some((m.point.clone(), why));
            }
            let below = m.point.strip_prefix(real).ok()?;
            (!below.as_os_str().is_empty()).then(|| (root.join(below), why))
        };
        (points.filter_map(spelled).collect(), on_network)
    }

    pub(super) fn devices(root: &Path) -> Vec<u64> {
        let of = |p: &Path| std::fs::metadata(p).ok().map(|m| m.dev());
        let own = of(root);
        // The start volume of a Mac is two, shown as one.
        let mac: Vec<u64> = if cfg!(target_os = "macos") {
            let both = ["/", "/System/Volumes/Data"].map(Path::new);
            both.into_iter().filter_map(of).collect()
        } else {
            Vec::new()
        };
        match own {
            Some(d) if mac.contains(&d) => mac,
            own => own.into_iter().collect(),
        }
    }

    /// The path of its own `link` stands for, each step of it held against
    /// `stop` before it is looked at.
    pub(super) fn target(link: &Path, stop: impl Fn(&Path) -> bool, _enter: bool) -> Target {
        enum Step {
            Root,
            Up,
            Name(OsString),
        }
        let steps = |p: &Path| -> Vec<Step> {
            p.components()
                .filter_map(|c| match c {
                    Component::RootDir => Some(Step::Root),
                    Component::ParentDir => Some(Step::Up),
                    Component::Normal(n) => Some(Step::Name(n.into())),
                    _ => None,
                })
                .collect()
        };
        let mut todo: VecDeque<Step> = steps(link).into();
        let mut at = PathBuf::new();
        let mut links = 0;
        while let Some(step) = todo.pop_front() {
            match step {
                Step::Root => at = PathBuf::from("/"),
                Step::Up => {
                    at.pop();
                }
                Step::Name(name) => {
                    at.push(name);
                    if stop(&at) {
                        return Target::Network {
                            folder: todo.is_empty(),
                            at,
                        };
                    }
                    if let Ok(to) = std::fs::read_link(&at) {
                        links += 1;
                        if links > 40 {
                            return Target::At(link.to_path_buf()); // the system says no
                        }
                        at.pop();
                        for s in steps(&to).into_iter().rev() {
                            todo.push_front(s);
                        }
                    }
                }
            }
        }
        Target::At(at)
    }
}

#[cfg(windows)]
pub(crate) use system::{device_at, on_network};
#[cfg(windows)]
mod system {
    use super::{Reason, Target};
    use std::collections::{HashMap, VecDeque};
    use std::ffi::OsString;
    use std::os::windows::fs::OpenOptionsExt;
    use std::path::{Component, Path, PathBuf, Prefix};

    /// Whether `path` names another machine: `\\server\share`, or a letter that
    /// stands for one.
    pub(crate) fn on_network(path: &Path) -> bool {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetDriveTypeW(root: *const u16) -> u32;
        }
        const REMOTE: u32 = 4;
        let Some(Component::Prefix(p)) = path.components().next() else {
            return false;
        };
        match p.kind() {
            Prefix::UNC(..) | Prefix::VerbatimUNC(..) => true,
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
                let root = [u16::from(letter), u16::from(b':'), u16::from(b'\\'), 0];
                // SAFETY: a text that ends with a zero, kept for the call.
                unsafe { GetDriveTypeW(root.as_ptr()) == REMOTE }
            }
            _ => false,
        }
    }

    /// No network drive is mounted in a folder here: only a link leads to one.
    pub(super) fn network(
        root: &Path,
        real: &Path,
        _follow: bool,
    ) -> (HashMap<PathBuf, Reason>, bool) {
        (HashMap::new(), on_network(root) || on_network(real))
    }

    /// The number of the volume a path lies on.
    pub(crate) fn device_at(path: &Path) -> Option<u64> {
        const ATTRIBUTES: u32 = 0x80;
        const BACKUP_SEMANTICS: u32 = 0x0200_0000; // or no folder is opened
        let file = std::fs::OpenOptions::new()
            .access_mode(ATTRIBUTES)
            .custom_flags(BACKUP_SEMANTICS)
            .open(path)
            .ok()?;
        Some(crate::dupes::file_id(&file)?.0)
    }

    pub(super) fn devices(root: &Path) -> Vec<u64> {
        device_at(root).into_iter().collect()
    }

    /// The path of its own `link` stands for, one step after the other: a link on
    /// the way that names another machine ends it before that is looked at.
    pub(super) fn target(link: &Path, _stop: impl Fn(&Path) -> bool, enter: bool) -> Target {
        use std::os::windows::fs::FileTypeExt;
        // A volume without a letter has no such path: then the link names it.
        let own = |p: PathBuf| Target::At(std::fs::canonicalize(&p).unwrap_or(p));
        if enter {
            return own(link.to_path_buf());
        }
        enum Step {
            Up,
            Name(OsString),
        }
        // What a path begins with, and the steps after that.
        let split = |p: &Path| {
            let mut start = PathBuf::new();
            let mut steps = Vec::new();
            for c in p.components() {
                match c {
                    Component::Prefix(_) | Component::RootDir => start.push(c),
                    Component::ParentDir => steps.push(Step::Up),
                    Component::Normal(n) => steps.push(Step::Name(n.into())),
                    Component::CurDir => {}
                }
            }
            (start, steps)
        };
        let away = |at: PathBuf| {
            let folder =
                std::fs::symlink_metadata(link).is_ok_and(|m| m.file_type().is_symlink_dir());
            Target::Network { folder, at }
        };
        let (mut at, steps) = split(link);
        let mut todo: VecDeque<Step> = steps.into();
        let mut links = 0;
        while let Some(step) = todo.pop_front() {
            let name = match step {
                Step::Name(name) => name,
                Step::Up => {
                    at.pop();
                    continue;
                }
            };
            at.push(name);
            let Ok(to) = std::fs::read_link(&at) else {
                continue;
            };
            links += 1;
            if links > 63 {
                return Target::At(link.to_path_buf()); // the system says no
            }
            at.pop();
            let (start, steps) = split(&to);
            if !start.as_os_str().is_empty() {
                // Without a drive it is the root of this one.
                at = split(&at).0.join(start);
                if on_network(&at) {
                    return away(at);
                }
            }
            for s in steps.into_iter().rev() {
                todo.push_front(s);
            }
        }
        own(at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn paths_that_name_another_machine() {
        use super::system::on_network;
        for away in [
            r"\\server\share\x",
            r"\\?\UNC\server\share",
            r"\\wsl.localhost\Ubuntu",
        ] {
            assert!(on_network(Path::new(away)), "{away}");
        }
        for here in [r"C:\x", r"\\?\C:\x", r"relative\x", r"\\?\Volume{0-0}\x"] {
            assert!(!on_network(Path::new(here)), "{here}");
        }
    }

    /// Junctions, as anyone may make them; what they lead to is what Windows says.
    #[cfg(windows)]
    #[test]
    fn links_one_after_the_other() {
        let d = std::env::temp_dir().join(format!("diskghost-steps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("real/sub")).unwrap();
        let d = std::fs::canonicalize(&d).unwrap();
        let junction = |link: &str, to: &str| {
            let plain = |p: &str| d.join(p).to_string_lossy().replace(r"\\?\", "");
            let made = std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J", &plain(link), &plain(to)])
                .output()
                .unwrap();
            assert!(made.status.success(), "{made:?}");
        };
        junction("one", "real");
        junction("two", "one");
        junction("three", r"two\sub");
        let bounds = Bounds::with_network(&[], false);
        for (link, to) in [("one", "real"), ("two", "real"), ("three", r"real\sub")] {
            match bounds.follow(&d.join(link)) {
                Leads::To(at, m) => assert_eq!((at, m.is_dir()), (d.join(to), true)),
                _ => panic!("{link} leads nowhere"),
            }
        }
        // Round and round, and to nothing.
        std::fs::remove_dir(d.join("real/sub")).unwrap();
        assert!(matches!(bounds.follow(&d.join("three")), Leads::Nowhere));
        std::fs::remove_dir(d.join("one")).unwrap();
        junction("one", "two");
        assert!(matches!(bounds.follow(&d.join("two")), Leads::Nowhere));
        for link in ["one", "two", "three"] {
            std::fs::remove_dir(d.join(link)).unwrap();
        }
        std::fs::remove_dir_all(&d).ok();
    }

    #[cfg(unix)]
    #[test]
    fn a_mac_shows_its_data_volume_twice() {
        let data = Path::new("/System/Volumes/Data");
        let list =
            "/Users\tUsers\n/usr/local\tusr/local\n/System/Library/Caches\tSystem/Library/Caches\n";
        let links = Firmlinks::listed(list, data);
        let again = |root: &str, real: &str, follow| {
            let set = links.met_again(Path::new(root), Path::new(real), follow);
            let mut all: Vec<_> = set
                .iter()
                .map(|p| p.to_str().unwrap().to_string())
                .collect();
            all.sort();
            all
        };
        let (users, local, caches) = (
            "/System/Volumes/Data/Users",
            "/System/Volumes/Data/usr/local",
            "/System/Volumes/Data/System/Library/Caches",
        );
        assert_eq!(again("/", "/", false), [caches, users, local]);
        assert_eq!(again("/", "/", true), [caches, users, local]);
        // Here only the caches come at two places.
        assert_eq!(again("/System", "/System", false), [caches]);
        // Named by a link: spelled as the walk meets them, or by their own paths.
        assert_eq!(
            again("/sys", "/System", false),
            ["/sys/Volumes/Data/System/Library/Caches"]
        );
        assert_eq!(again("/sys", "/System", true), [caches]);
        for one_place in ["/Users", "/System/Volumes/Data", users] {
            assert_eq!(again(one_place, one_place, false), [""; 0], "{one_place}");
        }
        for (at, shown) in [
            ("/System/Volumes/Data/Users/me/x", "/Users/me/x"),
            ("/System/Volumes/Data/Users2", "/System/Volumes/Data/Users2"),
            ("/tmp/x", "/tmp/x"),
        ] {
            assert_eq!(links.as_shown(at.into()), Path::new(shown));
        }
    }

    #[test]
    fn folders_that_repeat_without_end() {
        for loops in [
            "a/b/a/b/a/b",
            "x/y/subsystem/net/subsystem/net/subsystem/net",
        ] {
            assert!(repeats(Path::new(loops)), "{loops}");
        }
        for fine in [
            "",
            "a",
            "a/a/a/a",
            "a/b/a/b/a",
            "a/b/a/b/a/b/c",
            "a/b/c/a/b/d/a/b/e",
        ] {
            assert!(!repeats(Path::new(fine)), "{fine}");
        }
    }
}
