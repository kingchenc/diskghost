use super::*;
use crate::careful::tests::tmpdir;
use crate::volume::readable;
use crate::{
    apply_plan, find_duplicates_cached, write_plan, DupGroup, HashCache, HoldOptions, PlanOptions,
    Progress,
};

fn put(root: &Path, name: &str, byte: u8) -> PathBuf {
    let path = root.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, [byte; 9_000]).unwrap();
    path
}

fn list(all: &[Ignored]) -> IgnoreList {
    let mut list = IgnoreList::default();
    assert!(all.iter().all(|e| list.add(e.clone())));
    list
}

fn text(path: &Path) -> String {
    readable(path)
}

/// Every file of a group, by its path below `root`, with `/`.
fn found(root: &Path, groups: &[DupGroup]) -> Vec<String> {
    let files = groups.iter().flat_map(|g| &g.files);
    let own = |f: &PathBuf| {
        let below = f.strip_prefix(root).unwrap().to_string_lossy();
        below.replace('\\', "/")
    };
    let mut all: Vec<String> = files.map(own).collect();
    all.sort();
    all
}

fn search(root: &Path, opts: &Options, cache: &HashCache) -> (Vec<String>, Option<LeftOut>) {
    let progress = Progress::default();
    let groups = find_duplicates_cached(root, 1, opts, &progress, cache);
    (found(root, &groups), progress.ignored())
}

fn ignoring(ignore: IgnoreList) -> Options {
    Options {
        ignore,
        ..Options::default()
    }
}

#[test]
fn what_an_entry_is() {
    let d = tmpdir("ignore-kinds");
    put(&d, "photos/a", 1);
    let here = plain(&d);
    let is = |text: &str| Ignored::of(text).unwrap();
    // Without a separator it is a pattern for names, also where one is there.
    for name in ["node_modules", "*.iso", "a[bc]?", "{a,b}"] {
        let e = is(name);
        assert_eq!((e.kind, &*e.what), (IgnoredKind::Pattern, name));
    }
    let sep = MAIN_SEPARATOR;
    let photos = text(&d.join("photos"));
    for named in [
        photos.clone(),
        format!("{photos}{sep}"),
        format!("{photos}{sep}.{sep}"),
        format!("{photos}{sep}..{sep}photos"),
    ] {
        let e = is(&named);
        assert_eq!(
            (e.kind, &*e.what, e.own),
            (IgnoredKind::Path, &*photos, None)
        );
    }
    // One that is not there yet, or not any more, is known by its name alone.
    let gone = is(&text(&d.join("gone")));
    assert!(!gone.is_there() && gone.what == text(&d.join("gone")));
    // Windows takes `..` for the folder named before it, others ask the disk.
    let up = Ignored::of(&format!("{}{sep}no{sep}..{sep}gone", here.display()));
    assert_eq!(up.is_ok(), cfg!(windows));
    // A pattern for whole paths.
    let e = is(&format!("{photos}{sep}*.raw"));
    assert_eq!(e.kind, IgnoredKind::Pattern);
    assert_eq!(e.what, format!("{photos}{sep}*.raw"));
    assert_eq!(is("*/cache/*").what, "*/cache/*");
    for bad in [
        "",
        "  ",
        "[a",
        &format!("{photos}{sep}*{sep}..{sep}no"),
        &format!("{photos}{sep}[a"),
    ] {
        assert!(Ignored::of(bad).is_err(), "{bad:?}");
    }
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn the_list_is_kept_and_never_lost_without_a_word() {
    let d = tmpdir("ignore-kept");
    let data = d.join("not there yet");
    assert!(IgnoreList::load(&data).unwrap().is_empty());
    // Several at once: each finds what the others wrote.
    std::thread::scope(|s| {
        for i in 0..8 {
            let data = &data;
            s.spawn(move || {
                let new = Ignored::of(&format!("name {i}")).unwrap();
                assert!(IgnoreList::change(data, |l| Ok(l.add(new))).unwrap());
            });
        }
    });
    let kept = IgnoreList::load(&data).unwrap();
    assert_eq!(kept.entries().len(), 8);
    let again = |l: &mut IgnoreList| Ok(l.add(Ignored::of("name 3")?));
    assert!(!IgnoreList::change(&data, again).unwrap());
    let off = |l: &mut IgnoreList| Ok(l.remove("name 3"));
    assert!(IgnoreList::change(&data, off).unwrap().is_some());
    assert!(IgnoreList::change(&data, off).unwrap().is_none());
    assert_eq!(IgnoreList::load(&data).unwrap().entries().len(), 7);
    // One change that fails leaves all as it was.
    let fails = |l: &mut IgnoreList| {
        l.remove("name 1");
        Err::<(), _>(Error::other("no"))
    };
    assert!(IgnoreList::change(&data, fails).is_err());
    assert_eq!(IgnoreList::load(&data).unwrap().entries().len(), 7);

    let file = IgnoreList::file(&data);
    let whole = std::fs::read_to_string(&file).unwrap();
    let newer = whole.replace("\"diskghost_ignore\": 1", "\"diskghost_ignore\": 2");
    let broken = whole.replace("name 1", "[name");
    for (wrong, says) in [
        (&whole[..whole.len() / 2], "damaged"),
        ("", "damaged"),
        (&newer, "newer version"),
        (&broken, "[name"),
    ] {
        std::fs::write(&file, wrong).unwrap();
        let e = IgnoreList::load(&data).unwrap_err().to_string();
        assert!(e.contains(says), "{e}");
        // Nor is it written over.
        assert!(IgnoreList::change(&data, again).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), wrong);
    }
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn a_search_leaves_out_what_is_on_it_and_counts_it() {
    let d = tmpdir("ignore-search");
    let root = d.join("root");
    for name in [
        "a",
        "b",
        "photos/a",
        "photos/deep/a",
        "x/cache/a",
        "x/a.raw",
    ] {
        put(&root, name, 1);
    }
    let cache = HashCache::new();
    let all = search(&root, &Options::default(), &cache);
    assert_eq!((all.0.len(), all.1), (6, None));
    assert_eq!(cache.len(), 6);
    let sep = MAIN_SEPARATOR;
    let own = text(&root);
    let left = |names: &[&str]| {
        let entries: Vec<Ignored> = names.iter().map(|n| Ignored::of(n).unwrap()).collect();
        search(&root, &ignoring(list(&entries)), &cache)
    };
    let (files, out) = left(&[&format!("{own}{sep}photos"), &format!("{own}{sep}b")]);
    assert_eq!(files, ["a", "x/a.raw", "x/cache/a"]);
    let out = out.unwrap();
    assert_eq!((out.folders, out.files), (1, 1));
    assert_eq!(text(&root.join("b")), out.like.to_str().unwrap());
    let (files, out) = left(&["cache", "*.raw"]);
    assert_eq!(files, ["a", "b", "photos/a", "photos/deep/a"]);
    assert_eq!(out.map(|o| (o.folders, o.files)), Some((1, 1)));
    let (files, _) = left(&[&format!("{own}{sep}x{sep}*")]);
    assert_eq!(files, ["a", "b", "photos/a", "photos/deep/a"]);
    // The names above the folder searched do not count, as with --exclude ...
    let (files, out) = left(&["root"]);
    assert_eq!((files.len(), out), (6, None));
    // ... but a folder that was named itself is left out with all below it.
    for up in [text(&d), own.clone()] {
        let (files, out) = left(&[&up]);
        assert!(files.is_empty());
        assert_eq!(out.map(|o| (o.folders, o.files)), Some((1, 0)));
    }
    // A name that only begins like one on the list is another one.
    assert_eq!(left(&[&format!("{own}{sep}phot")]).0.len(), 6);
    // What was read once is known still when it comes off the list again.
    assert_eq!(cache.len(), 6);
    if cfg!(windows) {
        assert_eq!(left(&[&own.to_uppercase()]).0.len(), 0);
        let (files, _) = left(&[&format!("{}/photos", own.replace('\\', "/"))]);
        assert_eq!(files.len(), 4);
    }
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn a_name_with_wildcards_in_it_is_that_name() {
    let d = tmpdir("ignore-odd");
    let root = d.join("root");
    let mut odd = vec!["[ab]", "{a,b}", "a]b", "!x", "ä ö"];
    if cfg!(unix) {
        odd.extend(["*", "a?", "back\\slash", "\\", "[\\]"]);
    }
    for name in &odd {
        put(&root, &format!("{name}/one"), 1);
    }
    put(&root, "a/one", 1);
    put(&root, "ab/one", 1);
    for name in &odd {
        let named = format!("{}{MAIN_SEPARATOR}{name}", text(&root));
        let e = Ignored::of(&named).unwrap();
        assert_eq!((e.kind, &e.what), (IgnoredKind::Path, &named));
        let (files, out) = search(&root, &ignoring(list(&[e])), &HashCache::new());
        assert_eq!(files.len(), odd.len() + 1, "{name}: {files:?}");
        assert!(!files.contains(&format!("{name}/one")));
        assert_eq!(out.map(|o| o.folders), Some(1), "{name}");
    }
    std::fs::remove_dir_all(&d).ok();
}

#[cfg(unix)]
#[test]
fn it_holds_whichever_way_leads_there() {
    let d = tmpdir("ignore-links");
    let root = d.join("root");
    for name in ["a", "b", "photos/a", "photos/deep/a"] {
        put(&root, name, 1);
    }
    std::os::unix::fs::symlink(&root, d.join("way")).unwrap();
    std::os::unix::fs::symlink(root.join("photos"), root.join("link")).unwrap();
    let own = Ignored::path(&root.join("photos")).unwrap();
    let by_link = Ignored::path(&d.join("way/photos")).unwrap();
    assert_eq!(by_link.what, text(&d.join("way/photos")));
    assert_eq!(by_link.own.as_ref(), Some(&own.what));
    let by_pattern = Ignored::of(&text(&d.join("way/photos/*"))).unwrap();
    for e in [own, by_link, by_pattern] {
        for root in [root.clone(), d.join("way")] {
            for follow_symlinks in [false, true] {
                let opts = Options {
                    follow_symlinks,
                    ..ignoring(list(std::slice::from_ref(&e)))
                };
                let (files, out) = search(&root, &opts, &HashCache::new());
                assert_eq!(files, ["a", "b"], "{e:?} {}", root.display());
                assert!(out.is_some());
            }
        }
    }
    // Through a link into the middle of an ignored folder.
    std::fs::remove_file(root.join("link")).unwrap();
    let e = Ignored::path(&d.join("aside")).unwrap();
    put(&d, "aside/deep/a", 1);
    std::os::unix::fs::symlink(d.join("aside/deep"), root.join("link")).unwrap();
    let opts = Options {
        follow_symlinks: true,
        ..ignoring(list(&[e]))
    };
    assert_eq!(search(&root, &opts, &HashCache::new()).0.len(), 4);
    let opts = Options {
        ignore: IgnoreList::default(),
        ..opts
    };
    assert_eq!(search(&root, &opts, &HashCache::new()).0.len(), 5);
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn a_plan_goes_by_it_and_so_does_what_is_moved() {
    let d = tmpdir("ignore-plan");
    let root = d.join("root");
    for name in ["a", "copies/a", "copies/deep/a", "other/a"] {
        put(&root, name, 1);
    }
    std::fs::create_dir_all(d.join("hold")).unwrap();
    let write = |file: &str, walk: Options| {
        let opts = PlanOptions {
            walk,
            ..PlanOptions::default()
        };
        let (roots, file) = ([root.clone()], d.join(file));
        write_plan(&roots, &file, &opts, &Progress::default(), None).unwrap()
    };
    let deep = text(&root.join("copies/deep"));
    let entry = |text: &str| list(&[Ignored::of(text).unwrap()]);
    let sum = write("less.jsonl", ignoring(entry(&deep)));
    assert_eq!(sum.remove, 2);
    let out = sum.ignored.unwrap();
    assert_eq!((out.folders, out.files), (1, 0));
    assert_eq!(out.like.to_str(), Some(&*deep));
    // A whole path to exclude counts in a plan too.
    let exclude = Options {
        exclude: vec![deep.clone()],
        ..Options::default()
    };
    let sum = write("excluded.jsonl", exclude);
    assert_eq!((sum.remove, sum.ignored), (2, None));

    // On the list since the plan was made: it stays, and is named.
    assert_eq!(write("all.jsonl", Options::default()).remove, 3);
    let apply = |ignore: IgnoreList, dry_run: bool| {
        let opts = HoldOptions {
            data: d.join("data"),
            held_in: Some(d.join("hold")),
            ignore,
            dry_run,
        };
        apply_plan(&d.join("all.jsonl"), &opts, &Progress::default()).unwrap()
    };
    let by_name = apply(entry("deep"), true);
    assert_eq!((by_name.moved, by_name.left.len()), (2, 1));
    assert_eq!(apply(entry("root"), true).moved, 3);
    assert_eq!(apply(entry(&text(&d)), true).moved, 0);
    let done = apply(entry(&text(&root.join("copies"))), false);
    assert_eq!((done.moved, done.left.len()), (1, 2));
    assert!(done.left.iter().all(|l| l.why == "is on the ignore list"));
    assert!(root.join("copies/deep/a").exists() && !root.join("other/a").exists());
    // Off it again, the same plan goes on.
    let done = apply(IgnoreList::default(), false);
    assert_eq!((done.moved, done.before), (2, 1));
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn an_app_takes_only_what_says_where_it_begins() {
    let what = |text: &str| Ignored::of_whole(text).unwrap().map(|e| (e.kind, e.what));
    let pattern = |text: &str| Some((IgnoredKind::Pattern, text.to_string()));
    for name in ["*.iso", "node_modules", "a?.[jp]pg"] {
        assert_eq!(what(name), pattern(name));
    }
    let sep = MAIN_SEPARATOR;
    let anywhere = format!("*{sep}sub{sep}*");
    assert_eq!(what(&anywhere), pattern(&anywhere));
    for part in [
        format!("sub{sep}*.jpg"),
        format!("Photos{sep}2024"),
        format!(".{sep}a"),
        format!("..{sep}a"),
        ".".into(),
        "..".into(),
    ] {
        assert_eq!(what(&part), None, "{part}");
    }
    if cfg!(windows) {
        for part in [r"\Photos", "/Photos", "D:Photos", r"D:*.jpg"] {
            assert_eq!(what(part), None, "{part}");
        }
    }
    // Whole ones are taken as they are, also where nothing is there.
    let root = if cfg!(windows) {
        r"Q:\"
    } else {
        "/no such folder/"
    };
    let path = format!("{root}Photos{sep}2024");
    assert_eq!(what(&path), Some((IgnoredKind::Path, path.clone())));
    let jpgs = format!("{path}{sep}*.jpg");
    assert_eq!(what(&jpgs), pattern(&jpgs));
    if cfg!(windows) {
        let drive = Some((IgnoredKind::Path, r"Q:\".to_string()));
        assert_eq!((what("Q:"), what(r"Q:\")), (drive.clone(), drive));
    }
    assert!(Ignored::of_whole(" ").is_err());
}
