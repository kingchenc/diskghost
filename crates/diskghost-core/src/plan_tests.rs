use super::*;
use crate::careful::tests::tmpdir;
use std::sync::Mutex;

fn put(d: &Path, name: &str, content: &[u8]) -> PathBuf {
    let path = d.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, content).unwrap();
    path
}

fn at(path: &Path, secs: u64) {
    let time = UNIX_EPOCH + std::time::Duration::from_secs(1_500_000_000 + secs);
    let file = File::options().write(true).open(path).unwrap();
    file.set_modified(time).unwrap();
}

fn plan(root: &Path, file: &Path, opts: &PlanOptions) -> PlanSummary {
    let roots = [root.to_path_buf()];
    write_plan(&roots, file, opts, &Progress::default(), None).unwrap()
}

fn read(file: &Path) -> (PlanHead, Vec<PlanGroup>, Option<PlanEnd>) {
    let mut plan = Plan::open(file).unwrap();
    let mut groups = Vec::new();
    while let Some(g) = plan.next_group().unwrap() {
        groups.push(g);
    }
    (plan.head.clone(), groups, plan.end())
}

/// The paths of files below `root`, with `/`.
fn below(root: &Path, files: &[PlanFile]) -> Vec<String> {
    let own = |f: &PlanFile| {
        let shown = f.place.shown.strip_prefix(&readable(root)).unwrap();
        shown[1..].replace('\\', "/")
    };
    files.iter().map(own).collect()
}

#[test]
fn the_largest_saving_comes_first_and_every_line_says_all() {
    let d = tmpdir("plan-first");
    let root = d.join("root");
    put(&root, "small/a", &[1; 5_000]);
    put(&root, "small/b", &[1; 5_000]);
    put(&root, "large/one", &[2; 90_000]);
    put(&root, "large/one more", &[2; 90_000]);
    for i in 0..4 {
        put(&root, &format!("many/{i}"), &[3; 40_000]);
    }
    // As long as another, and nobody's copy.
    put(&root, "alone", &[4; 40_000]);
    let file = d.join("plan.jsonl");
    let sum = plan(&root, &file, &PlanOptions::default());
    let (head, groups, end) = read(&file);
    let sizes: Vec<u64> = groups.iter().map(|g| g.size).collect();
    assert_eq!(sizes, [40_000, 90_000, 5_000]);
    assert!(groups.windows(2).all(|g| g[0].saves >= g[1].saves));
    assert!(groups[0].saves >= 120_000, "{}", groups[0].saves);
    assert_eq!(below(&root, &groups[1].keep), ["large/one"]);
    assert_eq!(below(&root, &groups[1].remove), ["large/one more"]);
    assert_eq!(
        groups[1].hash,
        blake3::hash(&[2; 90_000]).to_hex().to_string()
    );
    let saves = groups.iter().map(|g| g.saves).sum();
    let want = PlanEnd {
        end: true,
        groups: 3,
        remove: 5,
        saves,
        skipped: 0,
    };
    assert_eq!(end, Some(want));
    assert_eq!((sum.groups, sum.remove, sum.saves), (3, 5, saves));
    assert_eq!(head.id, sum.id);
    // Every file is found again by its volume, with the time it has.
    let volume = head.volumes[0].locate().unwrap();
    for f in groups.iter().flat_map(|g| g.keep.iter().chain(&g.remove)) {
        let seen = f.seen(&volume).unwrap();
        let facts = look(&seen.path).unwrap();
        assert_eq!(seen.modified, Some(facts.modified));
        // On a Mac the volume shows it at another path.
        assert_eq!(look(Path::new(&f.place.shown)).unwrap(), facts);
    }
    // One JSON object a line, and nothing else.
    let text = std::fs::read_to_string(&file).unwrap();
    assert_eq!(text.lines().count(), 5);
    for line in text.lines() {
        assert!(serde_json::from_str::<serde_json::Value>(line)
            .unwrap()
            .is_object());
    }
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn what_stays_is_chosen_by_the_rule() {
    let d = tmpdir("plan-rule");
    let root = d.join("root");
    for (name, time) in [
        ("x/old name", 1_000),
        ("x/y", 3_000),
        ("backup/of y", 5_000),
        ("backup/z", 4_000),
    ] {
        at(&put(&root, name, &[7; 9_000]), time);
    }
    let kept = |keep, keep_in: &[&str]| {
        let file = d.join("plan.jsonl");
        let opts = PlanOptions {
            keep,
            keep_in: keep_in.iter().map(|k| root.join(k)).collect(),
            ..Default::default()
        };
        plan(&root, &file, &opts);
        let (_, mut groups, _) = read(&file);
        std::fs::remove_file(&file).unwrap();
        let g = groups.pop();
        assert!(groups.is_empty());
        g.map(|g| (below(&root, &g.keep), below(&root, &g.remove), g.keep))
    };
    let first = |keep| kept(keep, &[]).unwrap().0;
    assert_eq!(first(Keep::Shortest), ["x/y"]);
    assert_eq!(first(Keep::Oldest), ["x/old name"]);
    assert_eq!(first(Keep::Newest), ["backup/of y"]);
    // All copies of the first folder that has any stay.
    std::fs::create_dir_all(root.join("empty")).unwrap();
    let (keep, remove, files) = kept(Keep::Shortest, &["empty", "backup", "x"]).unwrap();
    assert_eq!(keep, ["backup/z", "backup/of y"]);
    assert_eq!(files[0].why, None);
    assert_eq!(files[1].why, Some(Stays::KeepIn));
    assert_eq!(remove.len(), 2);
    // None there: the rule holds. All there: nothing goes, and there is no group.
    assert_eq!(kept(Keep::Oldest, &["empty"]).unwrap().0, ["x/old name"]);
    assert!(kept(Keep::Oldest, &["."]).is_none());
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn a_file_with_several_names_is_one_copy() {
    let d = tmpdir("plan-names");
    let root = d.join("root");
    let a = put(&root, "a", &[1; 9_000]);
    if std::fs::hard_link(&a, root.join("a, another name")).is_ok() {
        let b = put(&root, "copy", &[1; 9_000]);
        std::fs::hard_link(b, root.join("copy, another name")).unwrap();
        let c = put(&root, "outside too", &[1; 9_000]);
        std::fs::hard_link(c, d.join("elsewhere")).unwrap();
        let file = d.join("plan.jsonl");
        plan(&root, &file, &PlanOptions::default());
        let (_, groups, _) = read(&file);
        assert_eq!(groups.len(), 1);
        let g = &groups[0];
        assert_eq!(below(&root, &g.keep), ["a", "a, another name"]);
        assert_eq!(g.keep[1].why, Some(Stays::SameFile));
        assert_eq!(
            below(&root, &g.remove),
            ["copy", "copy, another name", "outside too"]
        );
        // The copy counts once; one that keeps a name elsewhere frees nothing.
        assert!((9_000..18_000).contains(&g.saves), "{}", g.saves);
        // A file and its own names alone are nothing to clean up.
        std::fs::remove_file(root.join("copy")).unwrap();
        std::fs::remove_file(root.join("copy, another name")).unwrap();
        std::fs::remove_file(root.join("outside too")).unwrap();
        let file = d.join("none.jsonl");
        assert_eq!(plan(&root, &file, &PlanOptions::default()).groups, 0);
    }
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn what_was_thrown_away_is_left_alone() {
    let d = tmpdir("plan-thrown");
    let root = d.join("root");
    put(&root, "mine", &[1; 9_000]);
    for thrown in [
        ".diskghost-held/1/files/mine",
        ".Trash-1000/files/mine",
        "$Recycle.Bin/mine",
    ] {
        put(&root, thrown, &[1; 9_000]);
    }
    let file = d.join("plan.jsonl");
    assert_eq!(plan(&root, &file, &PlanOptions::default()).groups, 0);
    let refused = |root: &str, keep_in: &[&str]| {
        let opts = PlanOptions {
            keep_in: keep_in.iter().map(|k| d.join(k)).collect(),
            ..Default::default()
        };
        let file = d.join("no.jsonl");
        let e = write_plan(&[d.join(root)], &file, &opts, &Progress::default(), None);
        assert!(!file.exists(), "a plan was begun");
        e.unwrap_err().to_string()
    };
    assert!(refused("root/mine", &[]).contains("no folder"));
    assert!(refused("root/.diskghost-held/1", &[]).contains("holding"));
    assert!(refused("root/$Recycle.Bin", &[]).contains("trash"));
    assert!(refused("root", &["root/.Trash-1000/files"]).contains("trash"));
    assert!(refused("nowhere", &[]).contains("nowhere"));
    std::fs::remove_dir_all(&d).ok();
}

/// No name makes a file one that is hidden: what is equal is in the plan.
#[test]
fn files_of_programs_are_files_like_others() {
    let d = tmpdir("plan-programs");
    let root = d.join("root");
    for f in ["Program Files/App/lib.dll", "node_modules/a/x", "mine"] {
        put(&root, f, &[1; 9_000]);
    }
    put(&root, "Program Files/App/second.dll", &[1; 9_000]);
    let opts = PlanOptions::default();
    assert_eq!(plan(&root, &d.join("all.jsonl"), &opts).remove, 3);
    let within = plan(&root.join("Program Files"), &d.join("in.jsonl"), &opts);
    assert_eq!(within.remove, 1);
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn it_is_read_while_it_is_written_and_never_over_another() {
    let d = tmpdir("plan-while");
    let root = d.join("root");
    for i in 1..=5u8 {
        for copy in ["a", "b"] {
            put(
                &root,
                &format!("{copy}{i}"),
                &vec![i; 10_000 * usize::from(i)],
            );
        }
    }
    let file = d.join("plan.jsonl");
    let (roots, opts) = ([root.clone()], PlanOptions::default());
    // One length after the other: after each the plan is looked at.
    let seen = Mutex::new(Vec::new());
    let progress = Progress::default();
    let between = || {
        let (_, groups, end) = read(&file);
        assert!(end.is_none(), "the end is said too early");
        assert!(groups.windows(2).all(|g| g[0].saves >= g[1].saves));
        seen.lock().unwrap().push(groups.len());
        // A group that waits changes before its turn: it is not in the plan.
        if groups.len() == 2 {
            let (one, two) = (root.join("a1"), root.join("a2"));
            std::fs::write(one, b"shorter").unwrap();
            std::fs::remove_file(two).unwrap();
        }
    };
    write_watched(&roots, &file, &opts, &progress, None, (1, 0), &between).unwrap();
    assert_eq!(*seen.lock().unwrap(), [1, 2, 3, 3, 3]);
    assert_eq!(read(&file).1.len(), 3);
    let before = std::fs::read(&file).unwrap();
    let again = write_plan(&roots, &file, &opts, &progress, None);
    assert!(again.unwrap_err().to_string().contains("plan.jsonl"));
    assert_eq!(std::fs::read(&file).unwrap(), before);
    // Broken off: what was found is there, and no end.
    let (file, stop) = (d.join("broken.jsonl"), Progress::default());
    let sum = write_watched(&roots, &file, &opts, &stop, None, (1, 0), &|| stop.cancel());
    assert!(sum.unwrap().cancelled);
    let (_, groups, end) = read(&file);
    assert!(groups.len() == 1 && end.is_none(), "{}", groups.len());
    std::fs::remove_dir_all(&d).ok();
}

/// Between the two walks and the comparing nothing is taken for granted: what
/// changed after it was compared is dropped when its turn comes.
#[test]
fn what_changed_after_the_compare_is_not_written() {
    let d = tmpdir("plan-late");
    let (a, b, c) = (
        put(&d, "root/a", &[1; 9_000]),
        put(&d, "root/b", &[1; 9_000]),
        put(&d, "root/c", &[1; 9_000]),
    );
    let (roots, opts) = ([d.join("root")], PlanOptions::default());
    let mut search = Search::new(&roots, &opts).unwrap();
    let progress = Progress::default();
    let mut classes = search.walk(&roots, Path::new(""), &progress);
    let (_, length, files) = classes.pop().unwrap();
    let how = Comparing {
        threads: None,
        cache: None,
        progress: &progress,
        phases: false,
        read: &|_| {},
    };
    let files = files.into_iter().map(|f| (length, f)).collect();
    let mut groups = search.alike(files, &how).unwrap();
    let group = groups.pop().unwrap();
    assert_eq!(search.planned(&group).unwrap().remove.len(), 2);
    at(&a, 1_000);
    let group = search.as_it_is_now(group);
    let now = search.planned(&group).unwrap();
    assert_eq!((now.keep.len(), now.remove.len()), (1, 1));
    std::fs::remove_file(&b).unwrap();
    assert!(search.planned(&search.as_it_is_now(group)).is_none());
    assert!(c.exists());
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn the_likely_original_stays_by_itself() {
    let d = tmpdir("plan-original");
    let root = d.join("root");
    for (byte, names) in [
        &["got/beach (1).jpg", "photos/2024/summer/beach.jpg"][..],
        &["in/a.jpg", "in/a - Kopie.jpg", "z/z/a.jpg"],
        &["deep/x.txt", "got/y.txt"],
        &["got/only.zip", "got/only (1).zip"],
    ]
    .iter()
    .enumerate()
    {
        for name in *names {
            put(&root, name, &vec![byte as u8 + 1; 9_000 - 1_000 * byte]);
        }
    }
    let kept = |opts: PlanOptions| {
        let file = d.join("plan.jsonl");
        plan(&root, &file, &opts);
        let (head, groups, _) = read(&file);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(head.keep, opts.keep);
        let there = head.downloads.map(|p| p.below().unwrap());
        assert!(there.is_none_or(|p| p.ends_with("got")));
        let mut first: Vec<_> = groups
            .iter()
            .map(|g| (g.size, below(&root, &g.keep)))
            .collect();
        first.sort_by_key(|(size, _)| std::cmp::Reverse(*size));
        first
            .into_iter()
            .map(|(_, k)| k[0].clone())
            .collect::<Vec<_>>()
    };
    let got = Some(root.join("got"));
    let opts = PlanOptions {
        downloads: got.clone(),
        ..Default::default()
    };
    let want = [
        "photos/2024/summer/beach.jpg",
        "in/a.jpg",
        "deep/x.txt",
        "got/only.zip",
    ];
    assert_eq!(kept(opts.clone()), want);
    // Another rule does not ask for any of it, and a folder named by the user goes
    // before it.
    let shortest = PlanOptions {
        keep: Keep::Shortest,
        ..opts.clone()
    };
    assert_eq!(
        kept(shortest),
        ["got/beach (1).jpg", "in/a.jpg", "got/y.txt", "got/only.zip"]
    );
    let named = PlanOptions {
        keep_in: vec![root.join("got")],
        ..opts
    };
    assert_eq!(kept(named), ["got/beach (1).jpg", "in/a.jpg", "got/y.txt"]);
    // Without such a folder the names still tell.
    let nowhere = PlanOptions {
        downloads: Some(d.join("not there")),
        ..Default::default()
    };
    assert_eq!(
        kept(nowhere),
        [
            "photos/2024/summer/beach.jpg",
            "in/a.jpg",
            "got/y.txt",
            "got/only.zip"
        ]
    );
    std::fs::remove_dir_all(&d).ok();
}

/// Copies on another drive than the one that stays are named, and stay.
#[test]
fn a_copy_on_another_drive_is_shown_and_stays() {
    let d = tmpdir("plan-drives");
    for f in ["a/1", "a/2", "b/longer 1", "b/longer 2"] {
        put(&d, f, &[1; 9_000]);
    }
    let (roots, opts) = ([d.clone()], PlanOptions::default());
    let mut search = Search::new(&roots, &opts).unwrap();
    let progress = Progress::default();
    let mut classes = search.walk(&roots, Path::new(""), &progress);
    // As if `b` were a drive of its own.
    let volumes = search.volumes.all.len() as u32;
    for f in &mut search.folders {
        if f.path.ends_with("b") {
            f.volume = volumes;
        }
    }
    let (_, length, files) = classes.pop().unwrap();
    let how = Comparing {
        threads: None,
        cache: None,
        progress: &progress,
        phases: false,
        read: &|_| {},
    };
    let files = files.into_iter().map(|f| (length, f)).collect();
    let mut groups = search.alike(files, &how).unwrap();
    let mut group = groups.pop().unwrap();
    let plan = search.planned(&group).unwrap();
    assert_eq!(below(&d, &plan.keep), ["a/1", "b/longer 1", "b/longer 2"]);
    assert_eq!(plan.keep[1].why, Some(Stays::OtherDrive));
    assert_eq!(below(&d, &plan.remove), ["a/2"]);
    // One copy a drive: shown, nothing to remove, nothing saved.
    group.copies.retain(|c| {
        let path = search.path(&c.names[0]);
        path.ends_with("1") || path.ends_with("longer 1")
    });
    let plan = search.planned(&group).unwrap();
    assert!(plan.remove.is_empty() && plan.saves == 0 && plan.keep.len() == 2);
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn a_place_leads_nowhere_else() {
    let place = |path: &str, bytes: Option<&str>| Place {
        volume: 0,
        path: path.into(),
        bytes: bytes.map(String::from),
        shown: String::new(),
    };
    let own = |path: &str| place(path, None).below();
    assert_eq!(own("a/b c/d."), Some(["a", "b c", "d."].iter().collect()));
    assert_eq!(own(""), Some(PathBuf::new()));
    for bad in ["../a", "a/../b", "/a", "a//b", "./a", "a/", "a/.", "a\0b"] {
        assert_eq!(own(bad), None, "{bad}");
    }
    if cfg!(windows) {
        for bad in [r"a\b", r"C:\a", "C:a", "a:stream", r"\\?\C:\a"] {
            assert_eq!(own(bad), None, "{bad}");
        }
    }
    // Text that is said to be none, and what is no base64.
    assert_eq!(place("a", Some("YQ==")).below(), None);
    assert_eq!(place("a", Some("not base64!")).below(), None);
    // The plan's root alone is no file.
    let file = PlanFile {
        place: place("", None),
        modified: 1,
        frees: None,
        copy: None,
        why: None,
    };
    assert_eq!(file.seen(Path::new("x")), None);
}

#[test]
fn names_that_are_no_text_are_kept_as_they_are() {
    #[cfg(windows)]
    let odd: OsString = std::os::windows::ffi::OsStringExt::from_wide(&[0x61, 0xD800, 0x62]);
    #[cfg(unix)]
    let odd: OsString = std::os::unix::ffi::OsStringExt::from_vec(vec![0x61, 0xFF, 0x62]);
    let below: PathBuf = [OsStr::new("ünï"), &odd].iter().collect();
    let place = Place::new(3, &below, "shown".into());
    assert!(place.bytes.is_some());
    let line = serde_json::to_string(&place).unwrap();
    let back: Place = serde_json::from_str(&line).unwrap();
    assert_eq!(back, place);
    assert_eq!(back.below(), Some(below));
    for text in ["", "f", "fo", "foo", "foob", "fooba", "foobar"] {
        assert_eq!(unbase64(&base64(text.as_bytes())).unwrap(), text.as_bytes());
    }
    assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    assert_eq!(base64(b"foob"), "Zm9vYg==");
}

#[test]
fn what_is_no_plan_is_refused() {
    let d = tmpdir("plan-no");
    let refused = |content: &str| {
        let file = put(&d, "p", content.as_bytes());
        Plan::open(&file).err().expect(content).to_string()
    };
    assert!(refused("").contains("no clean-up plan"));
    assert!(refused("{\"groups\":[]}\n").contains("no clean-up plan"));
    assert!(refused("{\"diskghost_plan\":2}\n").contains("form 2"));
    put(&d, "root/a", &[1; 9_000]);
    let file = d.join("plan.jsonl");
    plan(&d.join("root"), &file, &PlanOptions::default());
    let id = Plan::open(&file).unwrap().head.id;
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(refused(&text.replace(&id, "../../x")).contains("id"));
    std::fs::remove_dir_all(&d).ok();
}
