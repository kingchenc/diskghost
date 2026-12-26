use super::*;
use crate::careful::tests::{links, tmpdir};
use crate::ignore::{IgnoreList, Ignored};
use crate::plan::{
    find_duplicates_everywhere, Alikes, DuplicatesEverywhere, Plan, PlanFile, PlanGroup,
    PlanOptions, Stays,
};
use crate::{find_duplicates_cached, Preview, Row, ScanTree, Sift, Which};

/// A folder with files, and one for what is remembered.
pub(super) struct Case {
    pub(crate) d: PathBuf,
    pub(crate) root: PathBuf,
    pub(crate) data: PathBuf,
}

impl Case {
    pub(crate) fn new(label: &str) -> Case {
        crate::volume::NAMED.set(true);
        let d = tmpdir(&format!("drives-{label}"));
        let d = PathBuf::from(readable(&std::fs::canonicalize(d).unwrap()));
        let (root, data) = (d.join("root"), d.join("data"));
        std::fs::create_dir_all(&root).unwrap();
        Case { d, root, data }
    }

    pub(crate) fn put(&self, name: &str, content: &[u8]) -> PathBuf {
        let path = self.root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, content).unwrap();
        path
    }

    pub(crate) fn scan(&self, root: &Path, opts: &Options) -> Vec<Kept> {
        self.scan_with(root, opts, None)
    }

    pub(crate) fn scan_with(
        &self,
        root: &Path,
        opts: &Options,
        hashes: Option<&HashCache>,
    ) -> Vec<Kept> {
        let progress = Progress::default();
        progress.record();
        ScanTree::build(root, opts, &progress);
        remember(&progress, &self.data, hashes).unwrap()
    }

    pub(crate) fn drive(&self) -> Drive {
        let mut all = remembered_drives(&self.data);
        assert_eq!(all.len(), 1, "{all:?}");
        all.pop().unwrap()
    }

    /// What is remembered: the paths below the root, with what is known.
    pub(crate) fn known(&self) -> Vec<(String, Past)> {
        let drive = self.drive();
        let mut memory = drive.memory().unwrap();
        let mut all = Vec::new();
        while let Some((folder, name, past)) = memory.next().unwrap() {
            let path = drive
                .shown_at()
                .join(path_of(folder))
                .join(memory::name_of(name));
            let below = as_shown(path);
            let below = below.strip_prefix(&self.root).unwrap();
            all.push((below.to_string_lossy().replace('\\', "/"), past));
        }
        assert_eq!(drive.files, all.len() as u64);
        all.sort_by(|a, b| a.0.cmp(&b.0));
        all
    }

    fn names(&self) -> Vec<String> {
        self.known().into_iter().map(|k| k.0).collect()
    }

    /// As if the drive had been taken off.
    pub(crate) fn take_off(&self) {
        self.about(|a| a.volume.id = Some("taken off".into()));
    }

    fn about(&self, change: impl FnOnce(&mut About)) {
        let dir = self.drive().dir;
        let mut about = About::read(&dir).unwrap().unwrap();
        change(&mut about);
        about.write(&dir).unwrap();
    }

    pub(crate) fn done(self) {
        crate::volume::NAMED.set(false);
        std::fs::remove_dir_all(&self.d).ok();
    }
}

#[test]
fn what_is_not_there_any_more_is_forgotten_and_nothing_else() {
    let c = Case::new("rules");
    for name in [
        "a",
        "b.tmp",
        "x/a",
        "x/b.tmp",
        "x/deep/a",
        "y/a",
        "y/node_modules/m",
    ] {
        c.put(name, &[1; 5_000]);
    }
    let all = [
        "a",
        "b.tmp",
        "x/a",
        "x/b.tmp",
        "x/deep/a",
        "y/a",
        "y/node_modules/m",
    ];
    let kept = c.scan(&c.root, &Options::default());
    assert_eq!((kept.len(), kept[0].not), (1, None));
    assert_eq!(c.names(), all);
    let drive = c.drive();
    assert_eq!(drive.state, DriveState::Online);
    assert_eq!(kept[0].drive, drive.id);
    assert_eq!(drive.folders.len(), 1);
    assert_eq!(Path::new(&drive.folders[0].path), c.root);

    // All of these are gone, and none of the walks looked where they were.
    for name in ["b.tmp", "x/b.tmp", "x/deep/a", "y/node_modules/m"] {
        std::fs::remove_file(c.root.join(name)).unwrap();
    }
    std::fs::remove_dir(c.root.join("y/node_modules")).unwrap();
    let excluding = |patterns: &[&str]| Options {
        exclude: patterns.iter().map(|p| p.to_string()).collect(),
        ..Options::default()
    };
    c.scan(&c.root, &excluding(&["*.tmp", "deep", "node_modules"]));
    assert_eq!(c.names(), all);
    let mut ignore = IgnoreList::default();
    for what in ["*.tmp", "deep", "node_modules"] {
        ignore.add(Ignored::of(what).unwrap());
    }
    let ignoring = Options {
        ignore,
        ..Options::default()
    };
    c.scan(&c.root, &ignoring);
    assert_eq!(c.names(), all);
    // One level: the files of the root are seen, what is below is not.
    let flat = Options {
        max_depth: Some(1),
        ..Options::default()
    };
    c.scan(&c.root, &flat);
    assert_eq!(
        c.names(),
        all[..1]
            .iter()
            .chain(&all[2..])
            .copied()
            .collect::<Vec<_>>()
    );
    // Another folder says nothing of this one.
    c.scan(&c.root.join("y"), &Options::default());
    assert_eq!(c.names(), ["a", "x/a", "x/b.tmp", "x/deep/a", "y/a"]);
    // Broken off, it says nothing of what is gone.
    let progress = Progress::default();
    progress.record();
    progress.cancel();
    ScanTree::build(&c.root, &Options::default(), &progress);
    remember(&progress, &c.data, None).unwrap();
    assert_eq!(c.names().len(), 5);
    c.scan(&c.root, &Options::default());
    assert_eq!(c.names(), ["a", "x/a", "y/a"]);
    // A folder that is gone takes with it what was in there.
    std::fs::remove_dir_all(c.root.join("x")).unwrap();
    c.scan(&c.root, &Options::default());
    assert_eq!(c.names(), ["a", "y/a"]);
    c.done();
}

/// A holding folder that is left out of a scan is there all the same.
#[test]
fn a_holding_folder_that_is_left_out_stays_known() {
    let c = Case::new("held");
    c.put("a", &[1; 5_000]);
    c.put(".diskghost-held/p/a", &[1; 5_000]);
    c.scan(&c.root, &Options::default());
    assert_eq!(c.names().len(), 2);
    let hiding = Options {
        hide_held: true,
        ..Options::default()
    };
    c.scan(&c.root, &hiding);
    assert_eq!(c.names().len(), 2);
    c.done();
}

#[test]
fn a_hash_is_kept_as_long_as_the_file_is_the_same() {
    let c = Case::new("hashes");
    c.put("large/one", &[1; 190_000]);
    c.put("large/two", &[1; 190_000]);
    c.put("other", &[2; 190_000]);
    c.put("small", &[3; 5_000]);
    let hashes = HashCache::new();
    let search = |root: &Path| {
        let progress = Progress::default();
        progress.record();
        find_duplicates_cached(root, 1, &Options::default(), &progress, &hashes);
        remember(&progress, &c.data, Some(&hashes)).unwrap();
    };
    search(&c.root);
    let hashed = || {
        let all = c.known().into_iter();
        all.map(|(name, p)| (name, p.ends.is_some(), p.whole.is_some()))
            .collect::<Vec<_>>()
    };
    let is = |name: &str, ends, whole| (name.to_string(), ends, whole);
    // Only what has the length of another one is read, and whole only where the ends
    // are those of another one.
    let want = [
        is("large/one", true, true),
        is("large/two", true, true),
        is("other", true, false),
        is("small", false, false),
    ];
    assert_eq!(hashed(), want);
    let whole = c.known()[0].1.whole;
    assert_eq!(whole, Some(*blake3::hash(&[1; 190_000]).as_bytes()));
    // A scan reads none, and forgets none.
    c.scan(&c.root, &Options::default());
    assert_eq!(hashed(), want);
    // Written to: another file, although its length is the same.
    let two = c.put("large/two", &[1; 190_000]);
    let file = File::options().write(true).open(two).unwrap();
    file.set_modified(UNIX_EPOCH + std::time::Duration::from_secs(5))
        .unwrap();
    drop(file);
    c.scan(&c.root, &Options::default());
    assert_eq!(hashed()[1], is("large/two", false, false));
    // Found by the path the search used, whatever way that was written.
    search(&c.root.join("large").join("..").join("large"));
    assert_eq!(hashed()[1], is("large/two", true, true));
    c.done();
}

#[test]
fn a_drive_is_known_again_and_can_be_forgotten() {
    let c = Case::new("again");
    c.put("a", &[1; 5_000]);
    assert!(remembered_drives(&c.data).is_empty());
    c.scan(&c.root, &Options::default());
    let id = c.drive().id;
    // It was somewhere else the last time.
    c.about(|a| {
        a.volume.at = "Q:\\".into();
        a.last_seen = 1_000;
    });
    let drive = c.drive();
    assert_eq!(drive.state, DriveState::Online);
    assert!(drive.at != "Q:\\" && drive.last_seen > 1_000);
    assert_eq!(c.names(), ["a"]);
    // That was written down.
    assert!(About::read(&drive.dir).unwrap().unwrap().last_seen > 1_000);

    c.about(|a| {
        a.volume.id = Some("taken off".into());
        a.last_seen = 1_000;
    });
    let drive = c.drive();
    assert_eq!((drive.state, drive.last_seen), (DriveState::Offline, 1_000));
    assert_eq!(drive.root, None);
    assert_eq!(c.known().len(), 1);

    assert!(!forget_drive(&c.data, "../root").unwrap());
    assert!(!forget_drive(&c.data, "").unwrap());
    let strange = drive.dir.join("not ours");
    std::fs::write(&strange, "x").unwrap();
    assert!(forget_drive(&c.data, &id).unwrap());
    assert!(strange.exists() && !drive.dir.join("files").exists());
    assert!(remembered_drives(&c.data).is_empty());
    assert!(!forget_drive(&c.data, &id).unwrap());
    // Read anew it is there again.
    c.scan(&c.root, &Options::default());
    assert_eq!(c.names(), ["a"]);
    c.done();
}

#[test]
fn what_cannot_be_read_is_learned_anew() {
    let c = Case::new("damaged");
    for i in 0..200 {
        c.put(&format!("{i}"), &[1; 100]);
    }
    c.scan(&c.root, &Options::default());
    let files = c.drive().dir.join("files");
    let whole = std::fs::read(&files).unwrap();
    for damage in [
        b"DGDRIVE1".to_vec(),
        b"DGDRIVE2".to_vec(),
        Vec::new(),
        whole[..whole.len() / 2].to_vec(),
        vec![0; 50],
    ] {
        std::fs::write(&files, damage).unwrap();
        c.scan(&c.root, &Options::default());
        assert_eq!(c.known().len(), 200);
    }
    // Without what is said about it nobody knows whose files these are.
    let dir = c.drive().dir;
    std::fs::remove_file(dir.join(ABOUT)).unwrap();
    std::fs::remove_file(c.root.join("7")).unwrap();
    c.scan(&c.root, &Options::default());
    assert_eq!(c.known().len(), 199);
    c.done();
}

/// A drive of which something is damaged or gone is listed and says so, a search over
/// all drives too, and it can be forgotten or learned anew.
#[test]
fn a_damaged_drive_does_not_vanish() {
    let c = Case::new("vanish");
    c.put("a/one", &[1; 5_000]);
    c.put("b/two", &[2; 5_000]);
    c.scan(&c.root, &Options::default());
    let whole = c.drive();
    let (dir, id) = (whole.dir.clone(), whole.id.clone());
    assert_eq!(whole.unreadable, None);
    let damaged = |d: &Drive| d.unreadable.as_ref().is_some_and(|u| u.damaged);
    let (about, files) = (dir.join(ABOUT), dir.join("files"));
    let text = std::fs::read(&about).unwrap();
    let newer = String::from_utf8(text.clone()).unwrap();
    let newer = newer.replace("\"diskghost_drive\": 1", "\"diskghost_drive\": 2");
    let query = crate::Query {
        pattern: "o".into(),
        ..crate::Query::default()
    };
    let find = || crate::find_everywhere(&c.data, &query, &Progress::default()).unwrap();
    let dupes = || {
        let plan = c.d.join("plan");
        let _ = std::fs::remove_file(&plan);
        let opts = PlanOptions::default();
        find_duplicates_everywhere(&c.data, &plan, &opts, &Progress::default(), None).unwrap()
    };
    assert_eq!((find().files, find().unreadable.len()), (2, 0));

    // How it is damaged, and whether it is still known which drive it is.
    type Damage<'a> = (&'a dyn Fn(), bool);
    let damages: [Damage; 7] = [
        (&|| std::fs::write(&about, "").unwrap(), false),
        (
            &|| std::fs::write(&about, vec![0; text.len()]).unwrap(),
            false,
        ),
        (
            &|| std::fs::write(&about, &text[..text.len() / 2]).unwrap(),
            false,
        ),
        (&|| std::fs::write(&about, &newer).unwrap(), false),
        (&|| std::fs::remove_file(&about).unwrap(), false),
        (&|| std::fs::remove_file(&files).unwrap(), true),
        (&|| std::fs::write(&files, vec![0; 200]).unwrap(), true),
    ];
    for (nth, (damage, named)) in damages.into_iter().enumerate() {
        damage();
        let drive = c.drive();
        assert!(damaged(&drive) && drive.id == id, "{nth}: {drive:?}");
        assert_eq!((drive.at == whole.at, drive.files == 2), (named, named));
        assert_eq!(drive.name().contains(&id), !named, "{nth}");
        for said in [find().unreadable, dupes().unreadable] {
            assert_eq!(said.len(), 1, "{nth}: {said:?}");
            assert!(said[0].contains(&drive.name()) && said[0].contains("damaged"));
        }
        // Listing it has not put anything right, or worse.
        assert!(damaged(&c.drive()));
        // Only what is read now is known, and said to have been read.
        c.scan(&c.root.join("a"), &Options::default());
        let drive = c.drive();
        assert_eq!(
            (&drive.unreadable, drive.folders.len()),
            (&None, 1),
            "{nth}"
        );
        assert!(drive.folders[0].path.ends_with('a'), "{nth}: {drive:?}");
        assert_eq!(c.names(), ["a/one"], "{nth}");
        c.scan(&c.root, &Options::default());
        assert_eq!(c.names(), ["a/one", "b/two"], "{nth}");
        assert_eq!(c.drive().folders.len(), 1);

        damage();
        assert!(forget_drive(&c.data, &id).unwrap(), "{nth}");
        assert!(!dir.exists() && remembered_drives(&c.data).is_empty());
        c.scan(&c.root, &Options::default());
    }
    // A drive with no file at all has no files to miss, and a strange folder is none.
    for name in ["a", "b"] {
        std::fs::remove_dir_all(c.root.join(name)).unwrap();
    }
    forget_drive(&c.data, &id).unwrap();
    c.scan(&c.root, &Options::default());
    assert_eq!((c.drive().files, c.drive().unreadable), (0, None));
    std::fs::create_dir(c.data.join("drives/strange")).unwrap();
    c.drive();
    c.done();
}

/// What was learned since the large file was written lies beside it. Without a part of
/// that the older facts would stand again: that is said. A piece that was being added
/// when the program was stopped is no damage, nor is anything that lies there newly.
#[test]
fn what_was_learned_last_does_not_vanish() {
    let c = Case::new("last");
    for i in 0..400 {
        c.put(&format!("{i}"), &[1; 100]);
    }
    c.scan(&c.root, &Options::default());
    let (dir, id) = (c.drive().dir, c.drive().id);
    let (about, more) = (dir.join(ABOUT), dir.join("more"));
    // A drive with two pieces beside its large file: the first one says that "new" came
    // and "7" is gone, the second that "newer" came. What was there after the first, and
    // after both.
    let begin = || {
        for name in ["new", "newer"] {
            let _ = std::fs::remove_file(c.root.join(name));
        }
        c.put("7", &[1; 100]);
        forget_drive(&c.data, &id).unwrap();
        c.scan(&c.root, &Options::default());
        c.put("new", &[1; 100]);
        std::fs::remove_file(c.root.join("7")).unwrap();
        c.scan(&c.root, &Options::default());
        let read = |file| std::fs::read(file).unwrap();
        let one = (read(&more), read(&about));
        c.put("newer", &[1; 100]);
        c.scan(&c.root, &Options::default());
        let two = read(&more);
        assert!(two.len() > one.0.len() && c.known().len() == 401);
        (one, two)
    };
    let damaged = || c.drive().unreadable.is_some_and(|u| u.damaged);
    let query = crate::Query {
        pattern: "new".into(),
        ..crate::Query::default()
    };
    let find = || {
        let found = crate::find_everywhere(&c.data, &query, &Progress::default()).unwrap();
        (found.files, found.unreadable.len())
    };
    type Left = fn(&[u8], &[u8]) -> Option<Vec<u8>>;
    let left: [Left; 5] = [
        |_, two| Some(vec![0; two.len()]),
        |_, _| Some(Vec::new()),
        |_, two| Some(two[..two.len() / 2].to_vec()),
        |one, _| Some(one.to_vec()),
        |_, _| None,
    ];
    for (nth, left) in left.into_iter().enumerate() {
        let ((one, _), two) = begin();
        assert_eq!(find(), (2, 0), "{nth}");
        match left(&one, &two) {
            Some(left) => std::fs::write(&more, left).unwrap(),
            None => std::fs::remove_file(&more).unwrap(),
        }
        assert!(damaged(), "{nth}");
        assert_eq!(find(), (0, 1), "{nth}");
        c.scan(&c.root, &Options::default());
        assert!(!damaged() && c.known().len() == 401, "{nth}");
        assert_eq!(find(), (2, 0), "{nth}");
    }

    // Another number of the large file is no newer one: any bit of its beginning.
    begin();
    let files = dir.join("files");
    let whole = std::fs::read(&files).unwrap();
    for bit in 0..32 * 8 {
        let mut other = whole.clone();
        other[bit / 8] ^= 1 << (bit % 8);
        std::fs::write(&files, other).unwrap();
        assert!(damaged(), "{bit}");
    }
    assert_eq!(find(), (0, 1));
    c.scan(&c.root, &Options::default());
    assert!(!damaged() && c.known().len() == 401);
    assert_eq!(find(), (2, 0));

    // Stopped after the second piece, and before that was written down; or while it
    // was being added.
    let ((_, said), two) = begin();
    std::fs::write(&about, &said).unwrap();
    assert!(!damaged());
    assert_eq!(find(), (2, 0));
    std::fs::write(&more, &two[..two.len() - 1]).unwrap();
    assert!(!damaged());
    assert_eq!(find(), (1, 0));
    // The next scan says what lies there, also where it finds nothing new: from then on
    // the second piece is missed too.
    let ((one, said), two) = begin();
    std::fs::write(&about, &said).unwrap();
    c.scan(&c.root, &Options::default());
    assert_eq!(std::fs::read(&more).unwrap(), two);
    std::fs::write(&more, &one).unwrap();
    assert!(damaged());
    assert_eq!(find(), (0, 1));
    // What a search has read is written down the same way.
    begin();
    let (plan, opts) = (c.d.join("plan"), PlanOptions::default());
    let progress = Progress::default();
    let bytes = || About::read(&dir).unwrap().unwrap().more.unwrap();
    let before = bytes();
    for name in ["1", "2"] {
        c.put(name, &[3; 2_000_000]);
    }
    c.scan(&c.root, &Options::default());
    let scanned = bytes();
    find_duplicates_everywhere(&c.data, &plan, &opts, &progress, None).unwrap();
    assert!(before != scanned && scanned != bytes());
    assert_eq!(bytes(), memory::beside(&dir).unwrap());
    begin();
    // What 0.15.0 wrote does not say it, and is taken as it is.
    c.about(|a| a.more = None);
    std::fs::remove_file(&more).unwrap();
    assert!(!damaged());
    c.scan(&c.root, &Options::default());
    assert_eq!(c.known().len(), 401);
    assert!(About::read(&dir).unwrap().unwrap().more.is_some());
    c.done();
}

/// How large a folder is, is known from the last time it was read.
#[test]
fn how_many_files_a_folder_had_is_known() {
    let c = Case::new("known");
    for i in 0..30 {
        c.put(&format!("{}/{i}", ["a", "a/b", "c"][i % 3]), &[1; 100]);
    }
    let known = |at: &str| files_known(&c.data, &c.root.join(at));
    let scan = |at: &str| {
        c.scan(&c.root.join(at), &Options::default());
    };
    assert_eq!(known(""), None);
    scan("a/b");
    assert_eq!((known("a/b"), known("c")), (Some(10), None));
    // Of the one above so many are known at least.
    assert_eq!(known("a"), Some(10));
    scan("c");
    assert_eq!(known(""), Some(20));
    scan("a");
    std::fs::remove_file(c.root.join("a/0")).unwrap();
    scan("a");
    assert_eq!(known("a"), Some(19));
    // One that was read by itself once more is not counted twice.
    scan("a/b");
    assert_eq!((known("a"), known("")), (Some(19), Some(29)));
    scan("");
    assert_eq!((known(""), known("a")), (Some(29), None));
    // What 0.15.0 wrote does not say it.
    c.about(|a| a.folders.iter_mut().for_each(|f| f.files = None));
    assert_eq!(known(""), None);
    c.done();
}

/// Stopped after the files were written, and before what is said of them: the number
/// of files is right again after the next scan, also where that finds nothing new.
#[test]
fn the_number_of_files_is_counted() {
    let c = Case::new("counted");
    for i in 0..400 {
        c.put(&format!("{i}"), &[1; 100]);
    }
    c.scan(&c.root, &Options::default());
    let about = c.drive().dir.join(ABOUT);
    let before = std::fs::read(&about).unwrap();
    for i in 400..800 {
        c.put(&format!("{i}"), &[1; 100]);
    }
    c.scan(&c.root, &Options::default());
    assert_eq!(c.drive().files, 800);
    std::fs::write(&about, before).unwrap();
    assert_eq!((c.drive().files, c.drive().unreadable), (400, None));
    c.scan(&c.root, &Options::default());
    assert_eq!(c.known().len(), 800);
    // One of them gone and one new, once more with an older word.
    std::fs::remove_file(c.root.join("3")).unwrap();
    c.about(|a| a.files = 5);
    c.scan(&c.root, &Options::default());
    assert_eq!(c.known().len(), 799);
    c.done();
}

/// What cannot be read now, and is not damaged, is said with its own reason, and a
/// scan does not throw it away. A folder in the place of a file cannot be read by
/// anybody, on any system.
#[test]
fn what_is_only_not_to_be_had_is_not_called_damaged() {
    let c = Case::new("held-back");
    c.put("a", &[1; 5_000]);
    c.scan(&c.root, &Options::default());
    let whole = c.drive();
    for (file, named) in [(ABOUT, false), ("files", true), ("more", true)] {
        let (at, aside) = (whole.dir.join(file), c.d.join("aside"));
        let is_there = at.exists();
        if is_there {
            std::fs::rename(&at, &aside).unwrap();
        }
        std::fs::create_dir(&at).unwrap();
        let reason = std::fs::read(&at).unwrap_err().to_string();

        let query = crate::Query {
            pattern: "a".into(),
            ..crate::Query::default()
        };
        let found = crate::find_everywhere(&c.data, &query, &Progress::default()).unwrap();
        let (plan, opts) = (c.d.join("plan"), PlanOptions::default());
        let progress = Progress::default();
        let dupes = find_duplicates_everywhere(&c.data, &plan, &opts, &progress, None).unwrap();
        std::fs::remove_file(&plan).unwrap();
        for (drives, said) in [
            (&found.drives, &found.unreadable),
            (&dupes.drives, &dupes.unreadable),
        ] {
            let bad = drives[0].unreadable.as_ref().unwrap();
            assert!(!bad.damaged && bad.why.contains(&reason), "{file}: {bad:?}");
            assert!(!bad.why.contains("damaged"), "{bad:?}");
            assert_eq!(said, &[format!("{}: {}", drives[0].name(), bad.why)]);
        }
        let listed = c.drive();
        assert!(
            listed.unreadable.as_ref().is_some_and(|u| !u.damaged),
            "{file}"
        );
        assert_eq!(listed.id, whole.id);
        let known = |d: &Drive| (d.at.clone(), d.state, d.files, d.folders.clone());
        assert_eq!(known(&listed) == known(&whole), named, "{file}: {listed:?}");

        // A scan says it too, and leaves all as it is.
        let progress = Progress::default();
        progress.record();
        ScanTree::build(&c.root, &Options::default(), &progress);
        let failed = remember(&progress, &c.data, None).unwrap_err().to_string();
        assert!(failed.contains(&reason), "{failed}");
        std::fs::remove_dir(&at).unwrap();
        if is_there {
            std::fs::rename(&aside, &at).unwrap();
        }
        assert_eq!((c.drive().unreadable, c.names()), (None, vec!["a".into()]));
    }
    c.done();
}

#[test]
fn nothing_new_writes_nothing() {
    let c = Case::new("lean");
    for i in 0..3_000 {
        c.put(&format!("{}/{i}", i % 7), format!("{i}").as_bytes());
    }
    c.scan(&c.root, &Options::default());
    let dir = c.drive().dir;
    let first = std::fs::metadata(dir.join("files")).unwrap();
    assert!(first.len() < 3_000 * 40, "{}", first.len());
    c.scan(&c.root, &Options::default());
    assert!(!dir.join("more").exists());
    // A single new file is put beside the large one.
    c.put("0/new", b"new");
    c.scan(&c.root.join("0"), &Options::default());
    let more = std::fs::metadata(dir.join("more")).unwrap().len();
    assert!(more < 300, "{more}");
    let now = std::fs::metadata(dir.join("files")).unwrap();
    assert_eq!(first.modified().unwrap(), now.modified().unwrap());
    assert_eq!(c.known().len(), 3_001);
    c.done();
}

#[test]
fn a_file_with_several_names_is_known_as_one() {
    let c = Case::new("names");
    let one = c.put("x/one", &[1; 5_000]);
    if links(&c.d) {
        std::fs::hard_link(&one, c.root.join("two")).unwrap();
        c.put("alone", &[1; 5_000]);
        c.scan(&c.root, &Options::default());
        let all = c.known();
        assert_eq!(all.len(), 3);
        assert!(!all[0].1.several && all[1].1.several && all[2].1.several);
        assert!(all[1].1.id.is_some() && all[1].1.id == all[2].1.id);
        // Seen by one of its names alone it stays the same file.
        c.scan(&c.root.join("x"), &Options::default());
        assert_eq!(c.known(), all);
    }
    c.done();
}

fn query(pattern: &str) -> crate::Query {
    crate::Query {
        pattern: pattern.into(),
        top: 100,
        ..crate::Query::default()
    }
}

#[test]
fn names_are_found_on_a_drive_that_is_not_there() {
    let c = Case::new("find");
    for (name, size) in [
        ("letters/a.txt", 5_000),
        ("letters/old/b.txt", 9_000),
        ("letters/old/c.bin", 20_000),
        ("lettersize", 700_000),
        ("x/letters", 100_000),
    ] {
        c.put(name, &vec![7; size]);
    }
    c.scan(&c.root, &Options::default());
    c.take_off();
    let found = |q: &crate::Query| {
        let all = crate::find_everywhere(&c.data, q, &Progress::default()).unwrap();
        assert!(all.unreadable.is_empty() && all.drives.len() == 1);
        assert!(all
            .hits
            .iter()
            .all(|h| h.offline && h.drive == all.drives[0].id));
        let below = |h: &crate::HitOn| {
            let below = h.hit.path.strip_prefix(&c.root).unwrap();
            let below = below.to_string_lossy().replace('\\', "/");
            (below, h.hit.file_count)
        };
        (
            all.files,
            all.dirs,
            all.hits.iter().map(below).collect::<Vec<_>>(),
        )
    };
    let is = |name: &str, files| (name.to_string(), files);
    let (files, dirs, hits) = found(&query("letters"));
    assert_eq!((files, dirs), (2, 1));
    let want = [
        is("lettersize", None),
        is("x/letters", None),
        is("letters", Some(3)),
    ];
    assert_eq!(hits, want);
    assert_eq!(found(&query("*.txt")).2.len(), 2);
    assert_eq!(found(&query("old")).2, [is("letters/old", Some(2))]);
    assert_eq!(found(&query("letters/old/*")).2.len(), 2);
    let one = crate::Query {
        top: 1,
        exclude: vec!["x".into()],
        ..query("letters")
    };
    let all = crate::find_everywhere(&c.data, &one, &Progress::default()).unwrap();
    assert_eq!((all.files, all.hits.len(), all.not_listed), (1, 1, 1));
    assert!(crate::find_everywhere(&c.data, &query(""), &Progress::default()).is_err());
    // What cannot be read is said, and is no empty drive.
    std::fs::write(c.drive().dir.join("files"), b"nothing").unwrap();
    let all = crate::find_everywhere(&c.data, &one, &Progress::default()).unwrap();
    assert_eq!(all.unreadable.len(), 1);
    c.done();
}

/// A search over all drives, with what of the plan is of interest: of each group which
/// files stay, why, and which go.
struct Search {
    found: DuplicatesEverywhere,
    file: PathBuf,
    groups: Vec<PlanGroup>,
}

fn everywhere(c: &Case, opts: &PlanOptions) -> Search {
    let file = c.d.join("plan.jsonl");
    let _ = std::fs::remove_file(&file);
    let progress = Progress::default();
    let found = find_duplicates_everywhere(&c.data, &file, opts, &progress, None).unwrap();
    let mut plan = Plan::open(&file).unwrap();
    let mut groups = Vec::new();
    while let Some(g) = plan.next_group().unwrap() {
        groups.push(g);
    }
    assert!(plan.end().is_some());
    Search {
        found,
        file,
        groups,
    }
}

impl Search {
    fn names(files: &[PlanFile]) -> Vec<(String, Option<Stays>)> {
        let name = |f: &PlanFile| f.place.path.rsplit('/').next().unwrap().to_string();
        files.iter().map(|f| (name(f), f.why)).collect()
    }
    fn alike(all: &Alikes) -> Vec<Vec<String>> {
        assert_eq!(all.groups, all.listed.len() as u64);
        let name = |f: &crate::AlikeFile| {
            let name = Path::new(&f.path).file_name().unwrap().to_string_lossy();
            format!("{name}{}", if f.offline { " offline" } else { "" })
        };
        let all = all.listed.iter();
        all.map(|a| a.files.iter().map(name).collect()).collect()
    }
}

/// Two drives are one here: what is remembered of a folder is made another drive's,
/// that is taken off.
#[test]
fn copies_on_a_drive_that_is_not_there_are_found_and_named() {
    let c = Case::new("everywhere");
    let mut ends = vec![5; 190_000];
    c.put("shelf/proven", &[1; 190_000]);
    c.put("shelf/proven too", &[1; 190_000]);
    c.put("shelf/small", &[2; 20_000]);
    c.put("shelf/likely", &ends);
    ends[95_000] = 6;
    c.put("shelf/like it", &ends);
    c.put("shelf/unread", &[9; 170_000]);
    let hashes = HashCache::new();
    let shelf = c.root.join("shelf");
    // Of the ends alone, as where the search was broken off before it read the rest.
    let progress = Progress::default();
    progress.record();
    find_duplicates_cached(&shelf, 1, &Options::default(), &progress, &hashes);
    remember(&progress, &c.data, Some(&hashes)).unwrap();
    let drive = c.drive();
    let mut read = Vec::new();
    for (name, past) in c.known() {
        let folder = key_of(&drive.read[0].place.below().unwrap()).unwrap();
        let ends = match name.as_str() {
            "shelf/small" => Some(*blake3::hash(&[2; 20_000]).as_bytes()),
            _ => past.ends,
        };
        let whole = if name.contains("like") {
            None
        } else {
            past.whole
        };
        let whole = whole.or(ends.filter(|_| name == "shelf/small"));
        let name = name.rsplit('/').next().unwrap().as_bytes().to_vec();
        read.push((
            folder,
            name,
            Past {
                ends,
                whole,
                ..past
            },
        ));
    }
    let mut out = Writer::new(Vec::new()).unwrap();
    for (folder, name, past) in &read {
        out.put(folder, name, Some(past)).unwrap();
    }
    memory::drop_all(&drive.dir).unwrap();
    add(&drive.dir, &out.finish().unwrap()).unwrap();
    c.take_off();
    std::fs::rename(&drive.dir, drive.dir.with_file_name("shelf")).unwrap();

    // The other one is there.
    c.put("here/mine", &[1; 190_000]);
    c.put("here/mine again", &[1; 190_000]);
    c.put("here/small one", &[2; 20_000]);
    c.put("here/perhaps", &ends);
    c.put("here/as long", &[8; 170_000]);
    c.put("here/alone", &[8; 71_234]);
    c.scan(&c.root.join("here"), &Options::default());
    assert_eq!(remembered_drives(&c.data).len(), 2);

    let s = everywhere(&c, &PlanOptions::default());
    let away = Some(Stays::Away);
    let file = |name: &str, why| (name.to_string(), why);
    assert_eq!(s.groups.len(), 2, "{:?}", s.groups);
    let g = &s.groups[0];
    assert_eq!(
        Search::names(&g.keep),
        [
            file("mine", None),
            file("proven", away),
            file("proven too", away)
        ]
    );
    assert_eq!(Search::names(&g.remove), [file("mine again", None)]);
    assert!(g.saves >= 190_000 && s.found.plan.saves == g.saves);
    // Equal, and nothing of it to win: the other one is not there.
    let g = &s.groups[1];
    assert_eq!(
        Search::names(&g.keep),
        [file("small one", None), file("small", away)]
    );
    assert!(g.remove.is_empty() && g.saves == 0);
    assert_eq!(
        Search::alike(&s.found.likely),
        [["perhaps", "like it offline", "likely offline"]]
    );
    assert_eq!(
        Search::alike(&s.found.same_size),
        [["as long", "unread offline"]]
    );
    assert_eq!(s.found.drives.len(), 2);

    // What was read is known the next time, also when this one is not there.
    let here = remembered_drives(&c.data)[0].clone();
    assert_eq!(here.state, DriveState::Online);
    let mut memory = here.memory().unwrap();
    let mut whole = 0;
    while let Some((_, name, past)) = memory.next().unwrap() {
        assert_eq!(past.ends.is_some(), name != b"alone", "{name:?}");
        whole += u32::from(past.whole.is_some());
    }
    assert_eq!(whole, 3);

    // In the preview nothing of it can go, nor can another file go for it.
    let mut p = Preview::open(&s.file, false).unwrap();
    let sum = p.sift(Sift::default()).unwrap();
    assert_eq!(
        (sum.groups, sum.files, sum.saves),
        (2, 6, s.found.plan.saves)
    );
    let volumes: Vec<_> = sum
        .volumes
        .iter()
        .map(|v| (v.drive.clone(), v.away))
        .collect();
    let here_id = remembered_drives(&c.data)[0].id.clone();
    assert_eq!(volumes[0], (Some(here_id), false));
    assert!(volumes[1].1);
    let rows = p.rows(0, 100).unwrap();
    let mut away = Vec::new();
    for row in &rows {
        if let Row::File {
            group,
            file,
            away: true,
            locked,
            stays,
            kept,
            on,
            ..
        } = row
        {
            assert!(*locked && !*kept && !*on && *stays == Some(Stays::Away));
            away.push((*group, *file));
        }
    }
    assert_eq!(away.len(), 3);
    let on = p.switch(Which::All, true).unwrap();
    assert_eq!((on.files, on.saves), (1, s.found.plan.saves));
    for (group, file) in away {
        assert_eq!(p.keep(Which::File { group, file }).unwrap(), on);
        assert_eq!(p.switch(Which::File { group, file }, true).unwrap(), on);
    }

    // Both drives on the shelf: the copies are shown, and nothing can go.
    let dir = here.dir;
    let mut about = About::read(&dir).unwrap().unwrap();
    about.volume.id = Some("taken off too".into());
    about.write(&dir).unwrap();
    let s = everywhere(&c, &PlanOptions::default());
    assert_eq!(s.groups.len(), 2);
    for g in &s.groups {
        assert!(g.remove.is_empty() && g.saves == 0);
        assert!(g.keep.iter().all(|f| f.why == Some(Stays::Away)));
    }
    let mut p = Preview::open(&s.file, false).unwrap();
    assert_eq!(p.sift(Sift::default()).unwrap().saves, 0);
    assert_eq!(p.switch(Which::All, true).unwrap().files, 0);
    c.done();
}

/// The same length and time at the same path make no file the one that was read.
#[test]
fn what_was_read_of_another_file_proves_nothing() {
    let c = Case::new("another");
    let own = c.put("own/p.jpg", &[7; 200_000]);
    let stick = c.put("stick/p.jpg", &[7; 200_000]);
    let time = std::fs::metadata(&stick).unwrap().modified().unwrap();
    std::fs::File::options()
        .write(true)
        .open(&own)
        .unwrap()
        .set_modified(time)
        .unwrap();
    let hashes = HashCache::new();
    let progress = Progress::default();
    progress.record();
    find_duplicates_cached(&c.root, 1, &Options::default(), &progress, &hashes);
    remember(&progress, &c.data, Some(&hashes)).unwrap();
    let whole = |c: &Case| {
        let all = c.known().into_iter();
        all.map(|(_, p)| p.whole.is_some()).collect::<Vec<_>>()
    };
    assert_eq!(whole(&c), [true, true]);
    let before = c.known();
    let mut bad = vec![7; 200_000];
    bad[100_000] = 8;
    let other = c.put("other", &bad);
    let file = File::options().write(true).open(&other).unwrap();
    file.set_modified(time).unwrap();
    drop(file);
    std::fs::rename(&other, &stick).unwrap();
    // By the memory alone, before it was scanned again.
    let s = everywhere(&c, &PlanOptions::default());
    assert!(s.groups.is_empty(), "{:?}", s.groups);
    let after = c.known();
    assert_eq!(after[0], before[0]);
    assert_ne!(after[1].1.id, before[1].1.id);
    assert_eq!(after[1].1.whole, Some(*blake3::hash(&bad).as_bytes()));
    // A scan with the hashes of the file that was there takes none of them over, also
    // where nothing is remembered yet.
    forget_drive(&c.data, &c.drive().id).unwrap();
    c.scan_with(&c.root, &Options::default(), Some(&hashes));
    assert_eq!(whole(&c), [true, false]);
    c.done();
}

/// A listing that says no numbers, as of some file systems, or others than the files
/// do: then the file is asked.
#[test]
fn a_file_is_asked_where_its_listing_does_not_say_which_it_is() {
    let past = |id| Past {
        length: 5,
        modified: 7,
        id,
        ..Past::default()
    };
    let read = Past {
        ends: Some([1; 32]),
        ..past(Some(3))
    };
    let never = || panic!("asked");
    assert_eq!(past(Some(3)).with_all_of(&read, never), read);
    for listed in [None, Some(9)] {
        assert_eq!(past(listed).with_all_of(&read, || Some(3)), read);
        for now in [None, Some(4)] {
            assert_eq!(past(listed).with_all_of(&read, || now), past(listed));
        }
    }
    // Without a number of its own nothing proves which file was read.
    let nobody = Past { id: None, ..read };
    assert_eq!(past(None).with_all_of(&nobody, never), past(None));
    let later = Past {
        modified: 8,
        ..read
    };
    assert_eq!(past(Some(3)).with_all_of(&later, never), past(Some(3)));
}

#[test]
fn a_search_over_all_drives_goes_by_what_is_there_now() {
    let c = Case::new("now");
    for name in [
        "a", "b", "gone", "written", "x/listed", "x/c.tmp", ".Trash/a",
    ] {
        c.put(name, &[1; 50_000]);
    }
    c.scan(&c.root, &Options::default());
    std::fs::remove_file(c.root.join("gone")).unwrap();
    c.put("written", &[2; 50_000]);
    c.put("not scanned", &[1; 50_000]);
    let mut ignore = IgnoreList::default();
    ignore.add(Ignored::path(&c.root.join("x").join("listed")).unwrap());
    let opts = PlanOptions {
        walk: Options {
            exclude: vec!["*.tmp".into()],
            ignore,
            ..Options::default()
        },
        ..PlanOptions::default()
    };
    let s = everywhere(&c, &opts);
    assert_eq!(s.groups.len(), 1);
    assert_eq!(Search::names(&s.groups[0].keep), [("a".to_string(), None)]);
    assert_eq!(
        Search::names(&s.groups[0].remove),
        [("b".to_string(), None)]
    );
    assert_eq!(s.found.plan.ignored.unwrap().files, 1);
    assert_eq!((s.found.likely.groups, s.found.same_size.groups), (0, 0));
    // Too small for it.
    let large = PlanOptions {
        min_size: 50_001,
        ..PlanOptions::default()
    };
    assert!(everywhere(&c, &large).groups.is_empty());
    c.done();
}

/// The files a recorder has written down: the folder, the name, what is known.
#[cfg(windows)]
pub(crate) fn written(r: &Recorder) -> Vec<(String, String, Past)> {
    let text = |t: &[u8]| String::from_utf8_lossy(t).replace('\0', "/");
    let mut all = Vec::new();
    for f in &r.folders {
        let files = Files { rest: &f.files };
        all.extend(files.map(|(name, p)| (text(&f.key), text(name), p)));
    }
    all.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    all
}

/// What a walk in another program listed, as the app has it from its helper.
#[test]
fn what_was_listed_can_be_handed_over() {
    let c = Case::new("handed");
    c.put("a", &[1; 5_000]);
    c.put("x/b", &[1; 6_000]);
    c.put("x/y/c", &[1; 6_000]);
    let opts = Options {
        max_depth: Some(2),
        ..Options::default()
    };
    let progress = Progress::default();
    progress.record();
    ScanTree::build(&c.root, &opts, &progress);
    let mut all = progress.recorded();
    assert_eq!(all.len(), 1);
    assert!(progress.recorded().is_empty());
    let one = all.pop().unwrap();
    let file = c.d.join("handed");
    one.save(&file).unwrap();
    let back = Recorder::load(&file, &c.root, &opts).unwrap();
    assert_eq!(
        (back.whole, back.read, &back.open),
        (true, one.read, &one.open)
    );
    assert_eq!(back.open.len(), 1);
    back.keep(&c.data, None).unwrap();
    assert_eq!(c.names(), ["a", "x/b"]);
    let whole = std::fs::read(&file).unwrap();
    std::fs::write(&file, &whole[..whole.len() - 3]).unwrap();
    assert!(Recorder::load(&file, &c.root, &opts).is_err());
    c.done();
}

/// What a followed link leads to lies somewhere else, and is not remembered as if it
/// were here.
#[cfg(unix)]
#[test]
fn what_is_behind_a_link_is_not_remembered_there() {
    let c = Case::new("links");
    c.put("a", &[1; 5_000]);
    std::fs::create_dir_all(c.d.join("elsewhere/deep")).unwrap();
    std::fs::write(c.d.join("elsewhere/deep/b"), [2; 5_000]).unwrap();
    std::os::unix::fs::symlink(c.d.join("elsewhere"), c.root.join("link")).unwrap();
    std::os::unix::fs::symlink(c.d.join("elsewhere/deep/b"), c.root.join("b")).unwrap();
    let follow = Options {
        follow_symlinks: true,
        ..Options::default()
    };
    c.scan(&c.root, &follow);
    assert_eq!(c.names(), ["a"]);
    c.done();
}

#[test]
fn a_file_whose_name_is_no_text_is_remembered_by_it() {
    #[cfg(windows)]
    let odd: std::ffi::OsString =
        std::os::windows::ffi::OsStringExt::from_wide(&[0x61, 0xD800, 0x62]);
    #[cfg(unix)]
    let odd: std::ffi::OsString = std::os::unix::ffi::OsStringExt::from_vec(vec![0x61, 0xFF]);
    let c = Case::new("odd");
    let path = c.root.join(&odd);
    // A Mac takes no such name.
    if std::fs::write(&path, [1; 5_000]).is_ok() {
        c.scan(&c.root, &Options::default());
        let drive = c.drive();
        let mut memory = drive.memory().unwrap();
        let (_, name, _) = memory.next().unwrap().unwrap();
        assert_eq!(memory::name_of(name), odd);
    }
    c.done();
}
