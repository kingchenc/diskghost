use super::*;
use crate::careful::tests::{links, tmpdir};
use crate::ignore::Ignored;
use crate::plan::{write_plan, Place, PlanOptions};
use crate::volume::readable;
use crate::{apply_plan, held_files, held_plans, undo, undo_one, HeldFile, HoldOptions, Options};

/// What each group saves differs by more than a file system rounds up: 700 bytes
/// take 700 of them on NTFS and 4096 on ext4.
const FILES: [(&str, u8, usize); 12] = [
    ("a.jpg", 1, 9_000),
    ("copies/a.jpg", 1, 9_000),
    ("copies/deeper/a again.jpg", 1, 9_000),
    ("b.txt", 2, 30_000),
    ("copies/b.txt", 2, 30_000),
    ("copies/deeper/c.JPG", 3, 15_000),
    ("copies/c.JPG", 3, 15_000),
    ("other/d", 4, 700),
    ("copies/d", 4, 700),
    ("copies/node_modules/d", 4, 700),
    ("other/node_modules/x/d", 4, 700),
    ("alone", 5, 9_000),
];

struct Case {
    d: PathBuf,
    root: PathBuf,
    file: PathBuf,
}

impl Case {
    fn new(label: &str) -> Case {
        let case = Case::empty(label);
        for (name, byte, size) in FILES {
            case.put(name, &vec![byte; size]);
        }
        case.plan(&Options::default());
        case
    }

    fn empty(label: &str) -> Case {
        let d = tmpdir(&format!("preview-{label}"));
        let (root, file) = (d.join("root"), d.join("plan.jsonl"));
        std::fs::create_dir_all(&root).unwrap();
        // As a plan has it: the test's folder can be behind a link.
        let root = PathBuf::from(readable(&std::fs::canonicalize(root).unwrap()));
        Case { d, root, file }
    }

    fn put(&self, name: &str, content: &[u8]) {
        let path = self.root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    fn plan(&self, walk: &Options) {
        let _ = std::fs::remove_file(&self.file);
        let opts = PlanOptions {
            walk: walk.clone(),
            ..PlanOptions::default()
        };
        let roots = std::slice::from_ref(&self.root);
        write_plan(roots, &self.file, &opts, &Progress::default(), None).unwrap();
    }

    fn open(&self) -> Preview {
        let mut preview = Preview::open(&self.file, false).unwrap();
        preview.sift(Sift::default()).unwrap();
        preview
    }

    fn below(&self, path: &str) -> String {
        let below = Path::new(path).strip_prefix(&self.root).unwrap();
        below.to_string_lossy().replace('\\', "/")
    }

    /// Every file that is shown: its path, and `*` where it stays, `+` where it is on.
    fn files(&self, p: &mut Preview) -> Vec<String> {
        let rows = p.rows(0, usize::MAX).unwrap();
        let files = rows.iter().filter_map(|r| match r {
            Row::File { path, kept, on, .. } => {
                let mark = ["", "+", "*"][usize::from(*on) + 2 * usize::from(*kept)];
                Some(format!("{mark}{}", self.below(path)))
            }
            Row::Group { .. } => None,
        });
        files.collect()
    }

    /// The numbers of a file, by its path.
    fn find(&self, p: &mut Preview, name: &str) -> (u32, u32) {
        let rows = p.rows(0, usize::MAX).unwrap();
        let found = rows.iter().find_map(|r| match r {
            Row::File {
                path, group, file, ..
            } if self.below(path) == name => Some((*group, *file)),
            _ => None,
        });
        found.unwrap_or_else(|| panic!("{name} is not shown"))
    }

    fn click(&self, p: &mut Preview, name: &str, on: bool) -> On {
        let (group, file) = self.find(p, name);
        p.switch(Which::File { group, file }, on).unwrap()
    }

    fn done(self) {
        std::fs::remove_dir_all(&self.d).ok();
    }
}

/// The sums as the list itself has them, line by line.
fn summed(p: &mut Preview) -> On {
    let mut sum = On::default();
    for row in p.rows(0, usize::MAX).unwrap() {
        match row {
            Row::Group { on, on_saves, .. } if on > 0 => {
                sum.groups += 1;
                sum.saves += on_saves;
            }
            Row::File { on: true, .. } => sum.files += 1,
            _ => {}
        }
    }
    sum
}

fn text(what: &str) -> Sift {
    Sift {
        text: what.into(),
        ..Sift::default()
    }
}

#[test]
fn at_first_nothing_is_on_and_one_click_switches_all_on() {
    let c = Case::new("first");
    let mut p = Preview::open(&c.file, false).unwrap();
    let all = p.sift(Sift::default()).unwrap();
    assert_eq!((all.groups, all.files, all.all, all.rows), (4, 11, 4, 15));
    assert_eq!(all.on, On::default());
    assert!(p.write(&c.d.join("none.jsonl")).is_err());
    assert!(!c.d.join("none.jsonl").exists());
    let on = p.switch(Which::All, true).unwrap();
    assert_eq!((on.groups, on.files, on.saves), (4, 7, all.saves));
    assert_eq!(on, summed(&mut p));
    // The first to stay is the one the plan chose, in every group.
    let kept = c.files(&mut p);
    let kept: Vec<&String> = kept.iter().filter(|f| f.starts_with('*')).collect();
    assert_eq!(kept, ["*b.txt", "*a.jpg", "*copies/c.JPG", "*other/d"]);
    assert_eq!(p.switch(Which::All, false).unwrap(), On::default());
    assert_eq!(summed(&mut p), On::default());
    c.done();
}

#[test]
fn files_groups_and_folders_are_switched_and_the_sum_follows() {
    let c = Case::new("switch");
    let mut p = c.open();
    let on = c.click(&mut p, "copies/b.txt", true);
    assert_eq!((on.groups, on.files), (1, 1));
    assert!(on.saves >= 30_000, "{on:?}");
    // What stays is never on, however it is asked for.
    assert_eq!(c.click(&mut p, "b.txt", true), on);
    let (group, _) = c.find(&mut p, "a.jpg");
    assert_eq!(p.switch(Which::Group { group }, true).unwrap().files, 3);
    assert_eq!(c.click(&mut p, "copies/a.jpg", false).files, 2);
    let (group, file) = c.find(&mut p, "copies/deeper/a again.jpg");
    let folder = |up| Which::Folder { group, file, up };
    // The folder of that file, then the one above it, then the whole root.
    assert_eq!(p.switch(folder(0), true).unwrap().files, 3);
    assert_eq!(p.switch(folder(1), true).unwrap().files, 6);
    assert_eq!(p.switch(folder(2), true).unwrap().files, 7);
    let on = p.switch(folder(1), false).unwrap();
    assert_eq!((on, on.files), (summed(&mut p), 1));
    assert_eq!(p.path(group, file, Some(2)).unwrap(), c.root);
    assert!(p.path(group, file, Some(99)).is_err());
    assert!(p.path(group, 99, None).is_err());
    assert!(p.path(99, 0, None).is_err());
    c.done();
}

#[test]
fn another_file_stays_by_a_click() {
    let c = Case::new("keep");
    let mut p = c.open();
    let before = p.switch(Which::All, true).unwrap();
    let (group, file) = c.find(&mut p, "copies/a.jpg");
    // It was to go: the one that stayed goes in its place.
    assert_eq!(p.keep(Which::File { group, file }).unwrap(), before);
    let files = c.files(&mut p);
    for want in ["+a.jpg", "*copies/a.jpg", "+copies/deeper/a again.jpg"] {
        assert!(files.contains(&want.to_string()), "{files:?}");
    }
    p.switch(Which::All, false).unwrap();
    // It was not: nothing is switched on by that.
    let (group, file) = c.find(&mut p, "copies/b.txt");
    let on = p.keep(Which::File { group, file }).unwrap();
    assert_eq!((on, summed(&mut p)), (On::default(), On::default()));
    // A whole folder: of each group one file in there, where there is one.
    let (group, file) = c.find(&mut p, "copies/deeper/a again.jpg");
    let folder = Which::Folder { group, file, up: 0 };
    p.keep(folder).unwrap();
    let kept = c.files(&mut p);
    let mut kept: Vec<&String> = kept.iter().filter(|f| f.starts_with('*')).collect();
    kept.sort();
    let want = [
        "*copies/b.txt",
        "*copies/deeper/a again.jpg",
        "*copies/deeper/c.JPG",
        "*other/d",
    ];
    assert_eq!(kept, want);
    assert_eq!(p.switch(Which::All, true).unwrap(), before);
    assert!(p.keep(Which::All).is_err());
    c.done();
}

#[test]
fn any_part_of_the_list_is_read_alone() {
    let c = Case::new("rows");
    let mut p = c.open();
    let all = p.rows(0, usize::MAX).unwrap();
    assert_eq!(all.len(), 15);
    for from in 0..16 {
        for n in 0..5 {
            let to = (from + n).min(all.len());
            let want = &all[from.min(all.len())..to];
            assert_eq!(p.rows(from as u64, n).unwrap(), want, "{from} {n}");
        }
    }
    let sizes = |p: &mut Preview, sort| {
        let sift = Sift {
            sort,
            ..Sift::default()
        };
        p.sift(sift).unwrap();
        let rows = p.rows(0, usize::MAX).unwrap().into_iter();
        let groups = rows.filter_map(|r| match r {
            Row::Group { size, .. } => Some(size),
            Row::File { .. } => None,
        });
        groups.collect::<Vec<_>>()
    };
    assert_eq!(sizes(&mut p, Sort::Size), [30_000, 15_000, 9_000, 700]);
    assert_eq!(sizes(&mut p, Sort::Files), [700, 9_000, 30_000, 15_000]);
    // Other files than the shown ones are not to be had.
    p.sift(text("nothing has this")).unwrap();
    assert_eq!(p.rows(0, 10).unwrap(), []);
    c.done();
}

#[test]
fn groups_that_save_the_same_keep_the_order_of_the_plan() {
    let c = Case::new("same-saving");
    let head = Plan::open(&c.file).unwrap().head;
    let many = c.d.join("many.jsonl");
    let mut out = Writer::new(&many, 0).unwrap();
    out.line(&head).unwrap();
    let file = |name: String| PlanFile {
        place: Place::new(0, Path::new(&name), name.clone()),
        modified: 1,
        frees: Some(4_096),
        copy: None,
        why: None,
    };
    // More than are read at once, so that several threads bring them.
    let n = 3 * AT_ONCE as u32;
    for i in 0..n {
        out.group(&PlanGroup {
            size: 700,
            hash: format!("{i}"),
            saves: 4_096,
            keep: vec![file(format!("a{i}"))],
            remove: vec![file(format!("b{i}"))],
        })
        .unwrap();
    }
    out.close().unwrap();
    let mut p = Preview::open(&many, false).unwrap();
    for sort in [Sort::Saves, Sort::Size, Sort::Files, Sort::Saves] {
        let sift = Sift {
            sort,
            ..Sift::default()
        };
        p.sift(sift).unwrap();
        assert!(p.shown.iter().map(|s| s.group).eq(0..n), "{sort:?}");
    }
    c.done();
}

/// What a search with these options would have found is what the sift shows.
#[test]
fn a_sift_shows_what_a_new_search_would() {
    let c = Case::new("same");
    c.put("deep/1/2/3/a.jpg", &[1; 9_000]);
    c.put("deep/1/b.txt", &[2; 30_000]);
    c.plan(&Options::default());
    let whole = c.root.join("copies").join("*").display().to_string();
    let excludes: [&[&str]; 7] = [
        &[],
        &["node_modules"],
        &["*.jpg"],
        &["copies"],
        &["deeper", "d"],
        &[&whole],
        &["a.jpg", "other"],
    ];
    let mut p = c.open();
    let mut told = HashSet::new();
    for exclude in excludes {
        let exclude: Vec<String> = exclude.iter().map(|e| e.to_string()).collect();
        for max_depth in [None, Some(1), Some(2), Some(3), Some(4), Some(5)] {
            let sift = Sift {
                exclude: exclude.clone(),
                max_depth,
                ..Sift::default()
            };
            let sum = p.sift(sift).unwrap();
            let shown = c.files(&mut p);
            c.plan(&Options {
                exclude: exclude.clone(),
                max_depth,
                ..Options::default()
            });
            assert_eq!(shown, c.files(&mut c.open()), "{exclude:?} {max_depth:?}");
            assert_eq!(sum.excluded > 0, shown.len() < 13);
            told.insert(shown);
        }
    }
    // They did differ.
    assert!(told.len() > 10, "{}", told.len());
    c.done();
}

#[test]
fn the_ignore_list_counts_what_it_left_out_and_gives_it_back_at_once() {
    let c = Case::new("ignore");
    let mut p = c.open();
    let before = (c.files(&mut p), p.switch(Which::All, true).unwrap());
    let ignoring = |what: &[Ignored]| {
        let mut ignore = IgnoreList::default();
        for e in what {
            ignore.add(e.clone());
        }
        Sift {
            ignore,
            ..Sift::default()
        }
    };
    let copies = Ignored::path(&c.root.join("copies")).unwrap();
    let sum = p.sift(ignoring(&[copies])).unwrap();
    assert_eq!((sum.groups, sum.ignored), (1, 7));
    let like = c.root.join("copies").join("a.jpg").display().to_string();
    assert_eq!(sum.ignored_like, Some(like));
    // What is not shown does not go.
    assert_eq!((sum.on, sum.on.files), (summed(&mut p), 1));
    assert_eq!(c.files(&mut p), ["*other/d", "+other/node_modules/x/d"]);
    // The file that stayed is ignored: another one stays, and was to go before.
    let kept = Ignored::path(&c.root.join("a.jpg")).unwrap();
    let sum = p.sift(ignoring(&[kept])).unwrap();
    assert_eq!((sum.groups, sum.ignored, sum.on.files), (4, 1, 6));
    let files = c.files(&mut p);
    assert!(files.contains(&"*copies/a.jpg".into()), "{files:?}");
    let pattern = Ignored::of("*.txt").unwrap();
    assert_eq!(p.sift(ignoring(&[pattern])).unwrap().groups, 3);
    // Taken off: all is as it was, without a search.
    std::fs::remove_dir_all(&c.root).unwrap();
    let sum = p.sift(Sift::default()).unwrap();
    assert_eq!((sum.ignored, sum.on), (0, before.1));
    p.switch(Which::All, false).unwrap();
    assert_eq!(c.files(&mut p), before.0);
    c.done();
}

#[test]
fn text_endings_folders_and_sizes_choose_groups() {
    let c = Case::new("choose");
    let mut p = c.open();
    let groups = |p: &mut Preview, sift| p.sift(sift).unwrap().groups;
    assert_eq!(groups(&mut p, text(" AGAIN ")), 1);
    assert_eq!(c.files(&mut p).len(), 3);
    let endings = |of: &[&str], others| Sift {
        endings: Some(Endings {
            of: of.iter().map(|e| e.to_string()).collect(),
            others,
        }),
        ..Sift::default()
    };
    assert_eq!(groups(&mut p, endings(&["jpg", "png"], false)), 2);
    assert_eq!(groups(&mut p, endings(&["jpg", "txt"], true)), 1);
    let least = |min_size| Sift {
        min_size,
        ..Sift::default()
    };
    assert_eq!(groups(&mut p, least(9_000)), 3);
    assert_eq!(groups(&mut p, least(9_001)), 2);
    p.sift(Sift::default()).unwrap();
    let sets = p.folder_sets(100).unwrap();
    assert_eq!(sets.len(), 4);
    assert!(sets.windows(2).all(|s| s[0].saves >= s[1].saves));
    assert_eq!(sets[0].dirs.len(), 2);
    assert_eq!(p.folder_sets(1).unwrap(), sets[..1]);
    let one = Sift {
        folders_of: Some(sets[0].group),
        ..Sift::default()
    };
    assert_eq!(groups(&mut p, one), 1);
    assert_eq!(c.files(&mut p), ["*b.txt", "copies/b.txt"]);
    c.done();
}

#[test]
fn a_file_with_several_names_frees_its_space_with_the_last_of_them() {
    let c = Case::empty("names");
    if !links(&c.d) {
        return c.done();
    }
    let link = |old: &str, new: &str| {
        std::fs::hard_link(c.root.join(old), c.root.join(new)).unwrap();
    };
    c.put("a", &[1; 40_000]);
    link("a", "a too");
    c.put("copy one", &[1; 40_000]);
    link("copy one", "copy two");
    c.put("far", &[1; 40_000]);
    std::fs::hard_link(c.root.join("far"), c.d.join("elsewhere")).unwrap();
    c.plan(&Options::default());
    let mut p = c.open();
    let all = p.sift(Sift::default()).unwrap();
    assert!((40_000..80_000).contains(&all.saves), "{all:?}");
    assert_eq!(c.click(&mut p, "copy one", true).saves, 0);
    assert_eq!(c.click(&mut p, "copy two", true).saves, all.saves);
    // Its other name is in a folder nobody searched.
    assert_eq!(c.click(&mut p, "far", true).saves, all.saves);
    // The other name of the file that stays is no copy.
    let on = c.click(&mut p, "a too", true);
    assert_eq!(on.files, 3);
    let locked = |p: &mut Preview| {
        let rows = p.rows(0, 100).unwrap();
        let locked = rows.iter().filter_map(|r| match r {
            Row::File {
                path,
                stays,
                locked: true,
                ..
            } => Some((c.below(path), *stays)),
            _ => None,
        });
        locked.collect::<Vec<_>>()
    };
    let same = Some(Stays::SameFile);
    assert_eq!(locked(&mut p), [("a too".to_string(), same)]);
    // One of two names stays: the other is locked, and both of the first go.
    let (group, file) = c.find(&mut p, "copy one");
    let on = p.keep(Which::File { group, file }).unwrap();
    assert_eq!((on.files, on.saves), (3, all.saves));
    assert_eq!(locked(&mut p), [("copy two".to_string(), same)]);
    assert_eq!(on, summed(&mut p));
    c.done();
}

#[test]
fn another_rule_works_on_the_plan_at_once() {
    let c = Case::empty("rule");
    for (name, secs) in [
        ("got/b.jpg", 3),
        ("far/away/b.jpg", 2),
        ("far/b (1).jpg", 1),
    ] {
        c.put(name, &[1; 9_000]);
        let time = UNIX_EPOCH + std::time::Duration::from_secs(1_500_000_000 + secs);
        let file = File::options().write(true).open(c.root.join(name)).unwrap();
        file.set_modified(time).unwrap();
    }
    let opts = PlanOptions {
        downloads: Some(c.root.join("got")),
        ..PlanOptions::default()
    };
    let roots = std::slice::from_ref(&c.root);
    write_plan(roots, &c.file, &opts, &Progress::default(), None).unwrap();
    let mut p = c.open();
    let kept = |p: &mut Preview, keep: Option<Keep>, exclude: &[&str]| {
        let sift = Sift {
            keep,
            exclude: exclude.iter().map(|e| e.to_string()).collect(),
            ..Sift::default()
        };
        p.sift(sift).unwrap();
        let files = c.files(p);
        let kept = files.iter().find_map(|f| f.strip_prefix('*'));
        kept.unwrap().to_string()
    };
    assert_eq!(kept(&mut p, None, &[]), "far/away/b.jpg");
    assert_eq!(kept(&mut p, Some(Keep::Shortest), &[]), "got/b.jpg");
    assert_eq!(kept(&mut p, Some(Keep::Oldest), &[]), "far/b (1).jpg");
    assert_eq!(kept(&mut p, Some(Keep::Newest), &[]), "got/b.jpg");
    // The original left out: of the others the likelier one.
    assert_eq!(kept(&mut p, None, &["away"]), "far/b (1).jpg");
    // The plan that is written says by what it was chosen.
    assert_eq!(kept(&mut p, Some(Keep::Oldest), &[]), "far/b (1).jpg");
    p.switch(Which::All, true).unwrap();
    let out = c.d.join("out.jsonl");
    p.write(&out).unwrap();
    let mut plan = Plan::open(&out).unwrap();
    assert_eq!(plan.head.keep, Keep::Oldest);
    let group = plan.next_group().unwrap().unwrap();
    assert_eq!(c.below(&group.keep[0].place.shown), "far/b (1).jpg");
    assert_eq!(group.remove.len(), 2);
    // What the user chose stays chosen, whatever the rule is then.
    let (group, file) = c.find(&mut p, "far/away/b.jpg");
    p.keep(Which::File { group, file }).unwrap();
    assert_eq!(kept(&mut p, Some(Keep::Newest), &[]), "far/away/b.jpg");
    c.done();
}

/// A plan as somebody could have written it: two drives, and folders that stay.
#[test]
fn a_copy_on_another_drive_cannot_go() {
    let c = Case::new("drives");
    let own = Plan::open(&c.file).unwrap().head;
    let file = |volume, name: &str, why| PlanFile {
        place: Place::new(volume, Path::new(name), format!("{volume}:{name}")),
        modified: 1,
        frees: None,
        copy: None,
        why,
    };
    let mut volumes = own.volumes.clone();
    volumes.push(crate::volume::test_drive(&c.d));
    let head = PlanHead { volumes, ..own };
    let two = c.d.join("two.jsonl");
    let mut out = Writer::new(&two, 0).unwrap();
    out.line(&head).unwrap();
    out.group(&PlanGroup {
        size: 100,
        hash: "h".into(),
        saves: 100,
        keep: vec![
            file(0, "stays", None),
            file(0, "in", Some(Stays::KeepIn)),
            file(1, "backup", Some(Stays::OtherDrive)),
        ],
        remove: vec![file(0, "goes", None)],
    })
    .unwrap();
    out.close().unwrap();
    let mut p = Preview::open(&two, false).unwrap();
    let sum = p.sift(Sift::default()).unwrap();
    assert_eq!((sum.files, sum.saves), (4, 100));
    let mut turn = |file, on| {
        let which = Which::File { group: 0, file };
        p.switch(which, on).unwrap().files
    };
    // All: what the plan proposes. The folder's copy only by itself.
    assert_eq!(turn(2, true), 0);
    assert_eq!(turn(1, true), 1);
    assert_eq!(p.switch(Which::All, false).unwrap().files, 0);
    let on = p.switch(Which::All, true).unwrap();
    assert_eq!((on.files, on.saves), (1, 100));
    // The backup stays: then nothing on the first drive goes any more.
    let on = p.keep(Which::File { group: 0, file: 2 }).unwrap();
    assert_eq!(on, On::default());
    assert_eq!(p.switch(Which::All, true).unwrap(), On::default());
    c.done();
}

#[test]
fn only_what_is_on_is_written_and_the_opened_plan_stays_as_it_was() {
    let c = Case::new("write");
    let before = std::fs::read(&c.file).unwrap();
    let mut p = c.open();
    let (group, file) = c.find(&mut p, "copies/a.jpg");
    p.keep(Which::File { group, file }).unwrap();
    c.click(&mut p, "a.jpg", true);
    c.click(&mut p, "copies/b.txt", true);
    let new = c.d.join("mine.jsonl");
    let written = p.write(&new).unwrap();
    assert_eq!(written.on, p.on());
    assert_ne!(written.id, p.head.id);
    // Never into a file that is there, the opened one least of all.
    for there in [&new, &c.file] {
        assert!(p.write(there).is_err());
    }
    assert_eq!(std::fs::read(&c.file).unwrap(), before);
    let mut mine = Preview::open(&new, false).unwrap();
    let sum = mine.sift(Sift::default()).unwrap();
    assert_eq!((sum.groups, sum.on), (2, On::default()));
    // What was left off stays so, unless it is asked for by itself.
    assert_eq!(mine.switch(Which::All, true).unwrap(), written.on);
    assert!(c
        .files(&mut mine)
        .contains(&"copies/deeper/a again.jpg".into()));
    // And that alone is carried out.
    let opts = HoldOptions {
        data: c.d.join("data"),
        held_in: Some(c.d.clone()),
        ..HoldOptions::default()
    };
    let report = apply_plan(&new, &opts, &Progress::default()).unwrap();
    assert_eq!((report.moved, report.left.len()), (2, 0));
    let (gone, sum) = p.settle().unwrap();
    assert_eq!(gone.len(), 2);
    assert_eq!((sum.groups, sum.on), (3, On::default()));
    let files = c.files(&mut p);
    assert!(!files
        .iter()
        .any(|f| f.ends_with("b.txt") || f.ends_with("/b.txt")));
    // What is held is listed by its old place, and one of them brought back.
    let folder = held_plans(&opts.data).remove(0).folder;
    let held = held_files(Path::new(&folder)).unwrap();
    let paths: Vec<String> = held.iter().map(|h| c.below(&h.path)).collect();
    assert_eq!(paths, ["a.jpg", "copies/b.txt"]);
    let only = Path::new(&held[1].path);
    undo(Some(&folder), Some(only), &opts.data, &Progress::default()).unwrap();
    assert_eq!(held_files(Path::new(&folder)).unwrap(), held[..1]);
    let sum = p.look_for_returned().unwrap();
    assert_eq!((sum.groups, sum.on), (4, On::default()));
    assert!(c.files(&mut p).contains(&"copies/b.txt".into()));
    assert!(held_files(&c.d.join("nowhere")).is_err());
    c.done();
}

#[test]
fn copies_are_deleted_or_linked_after_a_look_at_each() {
    let c = Case::new("reclaim");
    let mut p = c.open();
    c.click(&mut p, "copies/a.jpg", true);
    c.click(&mut p, "copies/b.txt", true);
    std::fs::write(c.root.join("copies/b.txt"), "another by now").unwrap();
    let progress = Progress::default();
    let done = p.reclaim(ReclaimAction::Delete, &progress).unwrap();
    assert_eq!((done.removed, done.left.len()), (1, 1));
    assert!(done.left[0].path.ends_with("b.txt"), "{:?}", done.left);
    assert!(!c.root.join("copies/a.jpg").exists());
    assert_eq!(p.settle().unwrap().0, [c.root.join("copies/a.jpg")]);
    p.switch(Which::All, false).unwrap();
    if links(&c.d) {
        let (group, _) = c.find(&mut p, "copies/deeper/c.JPG");
        p.switch(Which::Group { group }, true).unwrap();
        let done = p.reclaim(ReclaimAction::Hardlink, &progress).unwrap();
        assert_eq!((done.removed, done.left.len()), (1, 0));
        // It is there, and no copy any more.
        let (gone, sum) = p.settle().unwrap();
        assert_eq!((gone.len(), sum.groups), (0, 3));
        assert_eq!(p.look_for_returned().unwrap().groups, 3);
    }
    c.click(&mut p, "copies/d", true);
    progress.cancel();
    let done = p.reclaim(ReclaimAction::Delete, &progress).unwrap();
    assert!(done.cancelled && done.removed == 0);
    c.done();
}

/// The case's plan as it was made while its drive was mounted `at` another place.
/// Nothing where the drive has no number to be found by.
fn moved(c: &Case, at: &str, id: Option<&str>) -> Option<Preview> {
    let mut plan = Plan::open(&c.file).unwrap();
    let mut head = plan.head.clone();
    head.volumes[0].id.as_ref()?;
    let there = |place: &mut Place| {
        let below = place.below().unwrap();
        place.shown = Path::new(at).join(below).to_string_lossy().into_owned();
    };
    head.volumes[0].at = at.into();
    head.volumes[0].id = id.map(String::from).or(head.volumes[0].id.take());
    head.roots.iter_mut().for_each(there);
    let file = c.d.join("moved.jsonl");
    let _ = std::fs::remove_file(&file);
    let mut out = Writer::new(&file, 0).unwrap();
    out.line(&head).unwrap();
    while let Some(mut g) = plan.next_group().unwrap() {
        let all = g.keep.iter_mut().chain(&mut g.remove);
        all.for_each(|f| there(&mut f.place));
        out.group(&g).unwrap();
    }
    out.close().unwrap();
    Some(Preview::open(&file, false).unwrap())
}

const ELSEWHERE: &str = if cfg!(windows) { "Q:\\" } else { "/was/here" };

#[test]
fn a_drive_that_is_mounted_elsewhere_now_is_shown_and_ignored_where_it_is() {
    let c = Case::new("moved");
    let before = c.files(&mut c.open());
    let ignoring = |path: &Path| {
        let mut ignore = IgnoreList::default();
        ignore.add(Ignored::path(path).unwrap());
        Sift {
            ignore,
            ..Sift::default()
        }
    };
    let Some(mut p) = moved(&c, ELSEWHERE, None) else {
        return c.done();
    };
    p.sift(Sift::default()).unwrap();
    // `files` takes the path of now off every row, and fails with another.
    assert_eq!(c.files(&mut p), before);
    assert_eq!(p.searched(), [c.root.display().to_string()]);
    let (group, file) = c.find(&mut p, "copies/a.jpg");
    let folder = c.root.join("copies");
    assert_eq!(p.path(group, file, Some(0)).unwrap(), folder);
    // What is ignored where it is now stays, however the rest goes. The trash takes
    // the same files as the two others; a test has nothing to throw into it.
    let there = || {
        let all = FILES.iter().filter(|f| f.0.starts_with("copies/"));
        all.filter(|f| c.root.join(f.0).exists()).count()
    };
    let d = "other/node_modules/x/d";
    for action in [ReclaimAction::Delete, ReclaimAction::Hardlink] {
        c.put(d, &[4; 700]);
        c.plan(&Options::default());
        let mut p = moved(&c, ELSEWHERE, None).unwrap();
        let sum = p.sift(ignoring(&folder)).unwrap();
        assert_eq!((sum.ignored, sum.groups), (7, 1), "{action:?}");
        assert_eq!(p.switch(Which::All, true).unwrap().files, 1);
        let done = p.reclaim(action, &Progress::default()).unwrap();
        assert_eq!(there(), 7, "{action:?}");
        if action == ReclaimAction::Delete {
            assert_eq!(done.removed, 1);
            // By the path an open scan knows it by.
            let gone = p.settle().unwrap().0;
            assert_eq!(gone.len(), 1);
            assert_eq!(c.below(&gone[0].to_string_lossy()), d);
        }
    }
    // The list can be from the time of the plan too: in doubt it is left out.
    c.put(d, &[4; 700]);
    c.plan(&Options::default());
    let mut p = moved(&c, ELSEWHERE, None).unwrap();
    let below = Plan::open(&c.file).unwrap().head.roots[0].below().unwrap();
    let then = Path::new(ELSEWHERE).join(below).join("copies");
    assert_eq!(p.sift(ignoring(&then)).unwrap().ignored, 7);
    // Written down again it has the paths of now.
    p.sift(Sift::default()).unwrap();
    p.switch(Which::All, true).unwrap();
    let new = c.d.join("now.jsonl");
    p.write(&new).unwrap();
    let text = std::fs::read_to_string(&new).unwrap();
    assert!(!text.contains(ELSEWHERE.trim_end_matches('\\')), "{text}");
    c.done();
}

#[test]
fn a_drive_that_is_not_there_is_shown_as_it_was_and_nothing_counts_as_gone() {
    let c = Case::new("away");
    let Some(mut p) = moved(&c, ELSEWHERE, Some("0000beef")) else {
        return c.done();
    };
    let sum = p.sift(Sift::default()).unwrap();
    let rows = p.rows(0, usize::MAX).unwrap();
    let there = |r: &Row| match r {
        Row::File { path, .. } => path.starts_with(ELSEWHERE),
        Row::Group { .. } => true,
    };
    assert!(rows.iter().all(there), "{rows:?}");
    // Nothing of it can go: nobody can look at it.
    let on = p.switch(Which::All, true).unwrap();
    assert_eq!((on, sum.saves), (On::default(), 0));
    let done = p.reclaim(ReclaimAction::Delete, &Progress::default());
    let done = done.unwrap();
    assert_eq!((done.removed, done.left.len()), (0, 0));
    let (gone, after) = p.settle().unwrap();
    assert_eq!((gone.len(), after.groups, after.on), (0, sum.groups, on));
    c.done();
}

/// Between the look and the yes: the same sum is no answer to other paths.
#[test]
fn a_yes_counts_only_while_every_drive_is_where_it_was() {
    let c = Case::new("yes");
    let mut p = c.open();
    p.switch(Which::All, true).unwrap();
    let shown = p.sift(Sift::default()).unwrap();
    let (on, drives) = (shown.on, shown.drives);
    let still = |p: &mut Preview, on, drives| {
        let asked = Asked { on, drives };
        p.is_still(Sift::default(), &asked).unwrap()
    };
    assert!(still(&mut p, on, drives));
    let less = On {
        files: on.files - 1,
        ..on
    };
    assert!(!still(&mut p, less, drives));
    // The page was drawn while the drive was away, or had another letter. Then also
    // a look the page knows nothing of does not make it a yes.
    for then in [None, Some(PathBuf::from(ELSEWHERE))] {
        let drives = p.drives;
        p.roots = vec![then.clone()];
        if then.is_some() {
            p.gone.set(0, true);
            p.look_for_returned().unwrap();
        }
        assert!(!still(&mut p, on, drives), "{then:?}");
        // Looked at again it is one.
        let shown = p.sift(Sift::default()).unwrap();
        assert!(still(&mut p, shown.on, shown.drives));
    }
    // As the page sends it.
    let text = r#"{"groups":1,"files":2,"saves":3,"drives":4}"#;
    let asked: Asked = serde_json::from_str(text).unwrap();
    assert_eq!((asked.on.files, asked.drives), (2, 4));
    c.done();
}

/// A name that is no valid text, different for each `n`.
fn odd(n: u8) -> std::ffi::OsString {
    #[cfg(windows)]
    {
        let name = [0xD800 + u16::from(n), u16::from(b'x')];
        std::os::windows::ffi::OsStringExt::from_wide(&name)
    }
    #[cfg(unix)]
    std::os::unix::ffi::OsStringExt::from_vec(vec![0xFF - n, b'x'])
}

#[test]
fn a_name_that_is_no_text_is_looked_at_and_brought_back_by_itself() {
    let c = Case::empty("odd");
    let copy = c.root.join("copies").join(odd(0));
    c.put("a", &[1; 9_000]);
    c.put("copies/plain", &[2; 9_000]);
    c.put("b", &[2; 9_000]);
    // Macs take no such name.
    if std::fs::write(&copy, [1; 9_000]).is_err() {
        return c.done();
    }
    c.plan(&Options::default());
    let mut p = c.open();
    let all = p.switch(Which::All, true).unwrap();
    assert_eq!(all.files, 2);
    // Changed since: it is left, and that is not gone.
    std::fs::write(&copy, "another").unwrap();
    let progress = Progress::default();
    let done = p.reclaim(ReclaimAction::Delete, &progress).unwrap();
    assert_eq!((done.removed, done.left.len()), (1, 1));
    let (gone, shown) = p.settle().unwrap();
    assert_eq!(gone, [c.root.join("copies").join("plain")]);
    assert_eq!((shown.groups, shown.on.files), (1, 1));
    // Set aside it is gone, by its own path, and comes back alone.
    std::fs::write(&copy, [1; 9_000]).unwrap();
    c.put("copies/plain", &[2; 9_000]);
    c.plan(&Options::default());
    let mut p = c.open();
    p.switch(Which::All, true).unwrap();
    let new = c.d.join("new.jsonl");
    p.write(&new).unwrap();
    let opts = HoldOptions {
        data: c.d.join("data"),
        held_in: Some(c.d.clone()),
        ..HoldOptions::default()
    };
    assert_eq!(apply_plan(&new, &opts, &progress).unwrap().moved, 2);
    let (gone, shown) = p.settle().unwrap();
    assert!(gone.contains(&copy), "{gone:?}");
    assert_eq!((gone.len(), shown.groups), (2, 0));
    let folder = held_plans(&opts.data).remove(0).folder;
    let held = held_files(Path::new(&folder)).unwrap();
    let it = held.iter().find(|h| !h.path.ends_with("plain")).unwrap();
    // Another file has that number by now: then it is not the one that was meant.
    let other = HeldFile {
        path: "other".into(),
        ..it.clone()
    };
    assert!(undo_one(&folder, &other, &opts.data, &progress).is_err());
    let back = undo_one(&folder, it, &opts.data, &progress).unwrap();
    assert_eq!((back.returned, back.left.len()), (1, 0));
    assert_eq!(std::fs::read(&copy).unwrap(), [1; 9_000]);
    assert_eq!(held_files(Path::new(&folder)).unwrap().len(), 1);
    assert_eq!(p.look_for_returned().unwrap().groups, 1);
    c.done();
}

/// They look the same, and a click on one means that one.
#[test]
fn folders_whose_names_are_no_text_are_told_apart() {
    let c = Case::empty("odd-folders");
    c.put("a", &[1; 9_000]);
    for n in [0, 1] {
        let folder = c.root.join(odd(n));
        if std::fs::create_dir(&folder).is_err() {
            return c.done();
        }
        std::fs::write(folder.join("copy"), [1; 9_000]).unwrap();
    }
    c.plan(&Options::default());
    let mut p = c.open();
    let rows = p.rows(0, 9).unwrap();
    let copies = rows.iter().filter_map(|r| match r {
        Row::File {
            path, group, file, ..
        } if path.ends_with("copy") => Some((path.clone(), *group, *file)),
        _ => None,
    });
    let copies: Vec<_> = copies.collect();
    assert_eq!((copies.len(), &copies[0].0), (2, &copies[1].0));
    for (_, group, file) in copies {
        let which = Which::Folder { group, file, up: 0 };
        assert_eq!(p.switch(which, true).unwrap().files, 1);
        assert_eq!(p.switch(which, false).unwrap().files, 0);
        // The ignore list keeps text: it says so, and takes no other for it.
        let folder = p.path(group, file, Some(0)).unwrap();
        assert!(folder.is_dir() && Ignored::path(&folder).is_err());
    }
    c.done();
}

/// A plan is a file: what it says for people may be another path than the one it
/// means.
#[test]
fn the_path_that_is_shown_is_the_one_that_goes() {
    let c = Case::new("forged");
    let text = std::fs::read_to_string(&c.file).unwrap();
    let shown = |name: &str| {
        let path = c.root.join("copies").join(name);
        serde_json::to_string(&path.display().to_string()).unwrap()
    };
    let (real, said) = (shown("b.txt"), shown("junk.tmp"));
    assert_eq!(text.matches(&real).count(), 1);
    std::fs::write(&c.file, text.replace(&real, &said)).unwrap();
    let files = c.files(&mut c.open());
    assert!(files.contains(&"copies/b.txt".into()), "{files:?}");
    c.done();
}

#[test]
fn a_folder_that_stays_stays_whole() {
    let c = Case::empty("stays");
    for name in ["c.bin", "X/aa.bin", "X/bbb.bin"] {
        c.put(name, &[1; 9_000]);
    }
    c.plan(&Options::default());
    let mut p = c.open();
    let sorted = |p: &mut Preview| {
        let mut files = c.files(p);
        files.sort();
        files
    };
    let (group, file) = c.find(&mut p, "X/aa.bin");
    let which = Which::Folder { group, file, up: 0 };
    p.switch(Which::All, true).unwrap();
    // One in there was to go: the file outside goes for it.
    let on = p.keep(which).unwrap();
    assert_eq!(sorted(&mut p), ["*X/aa.bin", "+c.bin", "X/bbb.bin"]);
    assert_eq!((on.files, on), (1, summed(&mut p)));
    // Nor is the other one in there proposed any more: all does not mean it.
    assert_eq!(p.switch(Which::All, true).unwrap(), on);
    let stays = |p: &mut Preview| {
        let rows = p.rows(0, 9).unwrap();
        let of = rows.into_iter().find_map(|r| match r {
            Row::File { path, stays, .. } if path.ends_with("bbb.bin") => Some(stays),
            _ => None,
        });
        of.unwrap()
    };
    assert_eq!(stays(&mut p), Some(Stays::KeepIn));
    // The file that stays is in there already, another one there is on.
    c.click(&mut p, "X/bbb.bin", true);
    assert_eq!(p.on().files, 2);
    assert_eq!(p.keep(which).unwrap().files, 1);
    assert_eq!(sorted(&mut p), ["*X/aa.bin", "+c.bin", "X/bbb.bin"]);
    // It is written down so.
    let new = c.d.join("new.jsonl");
    p.write(&new).unwrap();
    let mut mine = Preview::open(&new, false).unwrap();
    mine.sift(Sift::default()).unwrap();
    assert_eq!(stays(&mut mine), Some(Stays::KeepIn));
    assert_eq!(mine.switch(Which::All, true).unwrap().files, 1);
    // Nothing in there was to go: then nothing goes for it.
    p.switch(Which::All, false).unwrap();
    let (group, outside) = c.find(&mut p, "c.bin");
    p.keep(Which::File {
        group,
        file: outside,
    })
    .unwrap();
    assert_eq!(p.keep(which).unwrap(), On::default());
    assert_eq!(sorted(&mut p), ["*X/aa.bin", "X/bbb.bin", "c.bin"]);
    // Asked for with its folder it may go again.
    assert_eq!(p.switch(which, true).unwrap().files, 1);
    assert_eq!(sorted(&mut p), ["*X/aa.bin", "+X/bbb.bin", "c.bin"]);
    c.done();
}

/// What the app's page sends, as it writes it.
#[test]
fn the_pages_words_are_understood() {
    let sift: Sift = serde_json::from_str(
        r#"{"min_size":1048576,"exclude":["*.log"],"max_depth":null,"text":"a","sort":"files",
        "endings":{"of":["mp4"],"others":true},"folders_of":3}"#,
    )
    .unwrap();
    assert_eq!((sift.min_size, sift.max_depth), (1 << 20, None));
    assert_eq!((sift.sort, sift.folders_of), (Sort::Files, Some(3)));
    assert!(sift.endings.is_some_and(|e| e.others && e.of == ["mp4"]));
    let which = |text: &str| serde_json::from_str::<Which>(text).unwrap();
    let (group, file) = (1, 2);
    assert_eq!(which(r#""all""#), Which::All);
    assert_eq!(which(r#"{"group":{"group":1}}"#), Which::Group { group });
    assert_eq!(
        which(r#"{"file":{"group":1,"file":2}}"#),
        Which::File { group, file }
    );
    let folder = Which::Folder { group, file, up: 0 };
    assert_eq!(which(r#"{"folder":{"group":1,"file":2,"up":0}}"#), folder);
}

#[test]
fn what_is_not_whole_or_not_right_is_refused() {
    let c = Case::new("refused");
    let text = std::fs::read_to_string(&c.file).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let try_it = |lines: &[&str], broken_off| {
        let file = c.d.join("tried.jsonl");
        std::fs::write(&file, lines.join("\n") + "\n").unwrap();
        Preview::open(&file, broken_off).map(|p| (p.whole, p.groups.len()))
    };
    assert_eq!(try_it(&lines, false), Ok((true, 4)));
    // What a search had found when it was broken off.
    assert!(try_it(&lines[..3], false).is_err());
    assert_eq!(try_it(&lines[..3], true), Ok((false, 2)));
    // A line is missing, or is none.
    let missing = [&lines[..2], &lines[3..]].concat();
    assert!(try_it(&missing, true).is_err());
    let odd = [&lines[..2], &["{}"], &lines[2..]].concat();
    assert!(try_it(&odd, true).is_err());
    assert!(Preview::open(&c.d.join("nowhere"), false).is_err());
    // Changed after it was opened: that is said, and nothing is made up.
    let mut p = c.open();
    let spaces = " ".repeat(text.len());
    std::fs::write(&c.file, spaces).unwrap();
    assert!(p.sift(Sift::default()).is_err());
    std::fs::write(&c.file, "").unwrap();
    assert!(p.sift(Sift::default()).is_err());
    c.done();
}
