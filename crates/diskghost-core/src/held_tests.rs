use super::*;
#[cfg(windows)]
use crate::careful::tests::IN_DOUBT;
#[cfg(unix)]
use crate::careful::tests::WITHOUT_EXCLUSIVE;
use crate::careful::tests::{links, tmpdir, BY_NAME, UNREADABLE};
use crate::journal::{tests::FULL, JOURNAL};
use crate::owner::tests::FOREIGN;
use crate::plan::{write_plan, Keep, PlanOptions};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

thread_local! {
    /// Folders nothing can be made in.
    pub(crate) static NOT_WRITABLE: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

/// A folder of the test's own with equal files in `root`, a plan for them, and what
/// was there. Everything stays below `d`: the holding folder too.
struct Case {
    d: PathBuf,
    plan: PathBuf,
    opts: HoldOptions,
    before: Tree,
}

/// Every file by its path below `root`: content, time, rights.
type Tree = BTreeMap<String, (Vec<u8>, u64, u32)>;

fn tree(root: &Path) -> Tree {
    let mut out = Tree::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for e in std::fs::read_dir(folder).unwrap().flatten() {
            let (path, meta) = (e.path(), std::fs::symlink_metadata(e.path()).unwrap());
            if meta.is_dir() {
                folders.push(path);
                continue;
            }
            #[cfg(unix)]
            let mode = std::os::unix::fs::MetadataExt::mode(&meta);
            #[cfg(windows)]
            let mode = std::os::windows::fs::MetadataExt::file_attributes(&meta);
            let name = path.strip_prefix(root).unwrap().to_string_lossy();
            let content = std::fs::read(&path).unwrap_or_default();
            let time = crate::walk::modified_ns(&meta);
            out.insert(name.replace('\\', "/"), (content, time, mode));
        }
    }
    out
}

fn put(path: &Path, content: &[u8], secs: u64) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
    let file = std::fs::File::options().write(true).open(path).unwrap();
    // FAT has no time before 1980, and none between two seconds.
    let time = std::time::Duration::from_secs(1_500_000_000 + 2 * secs);
    file.set_modified(UNIX_EPOCH + time).unwrap();
}

const FILES: [(&str, u8); 9] = [
    ("a", 1),
    ("copies/a", 1),
    ("copies/deeper/a again", 1),
    ("b", 2),
    ("copies/b", 2),
    ("copies/deeper/c", 3),
    ("c", 3),
    ("copies/d", 4),
    ("alone", 5),
];

impl Case {
    fn new(label: &str) -> Case {
        let d = tmpdir(&format!("held-{label}"));
        for (i, (name, byte)) in FILES.iter().enumerate() {
            let size = 5_000 * usize::from(*byte);
            put(
                &d.join("root").join(name),
                &vec![*byte; size],
                1_000 + i as u64,
            );
        }
        Case::of(d)
    }

    /// A plan for what is in `d/root`.
    fn of(d: PathBuf) -> Case {
        let plan = d.join("plan.jsonl");
        let _ = std::fs::remove_file(&plan);
        let opts = PlanOptions {
            keep: Keep::Shortest,
            ..Default::default()
        };
        let roots = [d.join("root")];
        write_plan(&roots, &plan, &opts, &Progress::default(), None).unwrap();
        std::fs::create_dir_all(d.join("hold")).unwrap();
        Case {
            before: tree(&d.join("root")),
            plan,
            opts: HoldOptions {
                data: d.join("data"),
                held_in: Some(d.join("hold")),
                ..HoldOptions::default()
            },
            d,
        }
    }

    fn root(&self) -> PathBuf {
        self.d.join("root")
    }

    fn apply(&self, watch: Watch<'_>) -> Result<ApplyReport, PlanError> {
        apply_watched(&self.plan, &self.opts, &Progress::default(), watch)
    }

    fn undo(&self, watch: Watch<'_>) -> Result<UndoReport, PlanError> {
        undo_watched(None, None, &self.opts.data, &Progress::default(), watch)
    }

    fn empty(&self, watch: Watch<'_>) -> Result<EmptyReport, PlanError> {
        empty_watched(None, &self.opts.data, false, &Progress::default(), watch)
    }

    fn held(&self) -> u64 {
        held_plans(&self.opts.data).iter().map(|h| h.files).sum()
    }

    /// Every content that was there is there still, at its place or held.
    fn nothing_is_lost(&self, at: &str) {
        let now = tree(&self.d);
        for (name, (content, ..)) in &self.before {
            let whole = |(path, (c, ..)): (&String, &(Vec<u8>, u64, u32))| {
                c == content && (path == &format!("root/{name}") || path.starts_with("hold/"))
            };
            assert!(
                now.iter().any(whole),
                "{at}: {name} is lost: {:?}",
                now.keys()
            );
        }
    }

    fn done(self) {
        std::fs::remove_dir_all(&self.d).ok();
    }
}

fn whys(left: &[Left]) -> Vec<(String, String)> {
    let name = |l: &Left| l.path.replace('\\', "/");
    let name = |l: &Left| name(l).rsplit("root/").next().unwrap().to_string();
    left.iter().map(|l| (name(l), l.why.clone())).collect()
}

fn can_link() -> bool {
    let d = tmpdir(&format!("links-{:?}", std::thread::current().id()));
    let can = links(&d);
    std::fs::remove_dir_all(&d).ok();
    can
}

/// Each way a file can be moved without replacing another.
fn each_way(test: impl Fn(&str)) {
    test("one step");
    // As on a server, where only the name tells two files from one.
    BY_NAME.set(true);
    test("one step");
    BY_NAME.set(false);
    // The second way needs a file system that gives a file two names.
    #[cfg(unix)]
    if can_link() {
        WITHOUT_EXCLUSIVE.set(true);
        test("two steps");
        WITHOUT_EXCLUSIVE.set(false);
    }
}

#[test]
fn carried_out_and_taken_back_all_is_as_before() {
    each_way(|way| {
        let c = Case::new("round");
        let dry = HoldOptions {
            dry_run: true,
            ..c.opts.clone()
        };
        let would = apply_plan(&c.plan, &dry, &Progress::default()).unwrap();
        assert_eq!((would.moved, tree(&c.root()) == c.before), (4, true));
        assert!(!c.opts.data.exists() && !c.d.join("hold").join(HELD_DIR).exists());

        let done = c.apply(&unwatched).unwrap();
        assert_eq!((done.moved, done.bytes), (4, would.bytes), "{way}");
        assert!(done.left.is_empty(), "{:?}", done.left);
        assert!(done.bytes >= 35_000);
        let now = tree(&c.root());
        let names: Vec<_> = now.keys().map(String::as_str).collect();
        assert_eq!(names, ["a", "alone", "b", "c", "copies/d"]);
        let all = held_plans(&c.opts.data);
        assert_eq!(
            (all.len(), all[0].files, all[0].state),
            (1, 4, HeldState::Here)
        );
        assert_eq!(all[0].bytes, done.bytes);
        assert_eq!(done.held, [all[0].folder.clone()]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let mode = |p: PathBuf| std::fs::metadata(p).unwrap().mode() & 0o777;
            // Where a file system has no rights all folders have the same.
            let base = mode(c.d.join("hold").join(HELD_DIR));
            let own = mode(c.d.join("hold"));
            assert!(base == 0o700 || base == own && own != 0o755 || !can_link());
        }
        // Once more: all of it is there already.
        let again = c.apply(&unwatched).unwrap();
        assert_eq!((again.moved, again.before, again.left.len()), (0, 4, 0));
        let dry = apply_plan(&c.plan, &dry, &Progress::default()).unwrap();
        assert_eq!((dry.moved, dry.before), (0, 4));

        // A folder that is gone is made again.
        std::fs::remove_dir(c.root().join("copies/deeper")).unwrap();
        let back = c.undo(&unwatched).unwrap();
        assert_eq!((back.returned, back.left.len()), (4, 0));
        assert_eq!(tree(&c.root()), c.before, "{way}");
        // Nothing is left of it.
        assert!(!c.d.join("hold").join(HELD_DIR).exists());
        assert!(held_plans(&c.opts.data).is_empty());
        assert!(c
            .undo(&unwatched)
            .unwrap_err()
            .to_string()
            .contains("nothing to undo"));
        // And it can be carried out again.
        assert_eq!(c.apply(&unwatched).unwrap().moved, 4);
        c.done();
    });
}

#[test]
fn emptied_what_is_equal_is_gone_for_good() {
    let c = Case::new("empty");
    let moved = c.apply(&unwatched).unwrap();
    let data = &c.opts.data;
    let dry = empty_held(None, data, true, &Progress::default()).unwrap();
    assert_eq!((dry.deleted, dry.bytes), (4, moved.bytes));
    assert_eq!(c.held(), 4);
    let done = c.empty(&unwatched).unwrap();
    assert_eq!((done.deleted, done.bytes), (4, moved.bytes));
    assert!(done.left.is_empty(), "{:?}", done.left);
    assert!(!c.d.join("hold").join(HELD_DIR).exists());
    assert_eq!(tree(&c.root()).len(), 5);
    assert!(held_plans(data).is_empty());
    // Undo says why there is nothing to bring back.
    let which = c.plan.to_str().unwrap().to_string();
    let gone = undo(Some(&which), None, data, &Progress::default());
    assert!(gone.unwrap_err().to_string().contains("gone for good"));
    c.done();
}

/// A program that is stopped dead at any point: nothing is lost, and the next run
/// takes it up from there.
fn stopped_at_each_point(
    label: &str,
    before: impl Fn(&Case),
    run: impl Fn(&Case, Watch<'_>) -> Result<(), PlanError>,
    after: impl Fn(&Case, &str),
) {
    each_way(|way| {
        for point in 0.. {
            let c = Case::new(label);
            before(&c);
            let (count, seen) = (Cell::new(0), RefCell::new(None));
            // Only this thread asks.
            struct Here<T>(T);
            // SAFETY: the watch is called by the thread that made it alone.
            unsafe impl<T> Sync for Here<T> {}
            let state = Here((&count, &seen));
            let watch = move |s: Step, at: &Path| {
                let Here((count, seen)) = &state;
                count.set(count.get() + 1);
                let stop = count.get() == point + 1;
                if stop {
                    *seen.borrow_mut() = Some(format!("{s:?} {}", at.display()));
                }
                !stop
            };
            let ended = run(&c, &watch);
            let Some(at) = seen.take() else {
                ended.unwrap();
                assert!(point > 5, "{point} points alone");
                c.done();
                return;
            };
            assert_eq!(ended.unwrap_err().to_string(), "stopped");
            let at = format!("{way}, stopped at {at}");
            after(&c, &at);
            c.done();
        }
    });
}

#[test]
fn a_run_stopped_anywhere_is_taken_up() {
    stopped_at_each_point(
        "stop-apply",
        |_| {},
        |c, watch| c.apply(watch).map(|_| ()),
        |c, at| {
            c.nothing_is_lost(at);
            let done = c.apply(&unwatched).unwrap();
            assert!(done.left.is_empty(), "{at}: {:?}", done.left);
            assert_eq!(done.moved + done.before, 4, "{at}");
            assert_eq!(c.held(), 4, "{at}");
            assert_eq!(tree(&c.root()).len(), 5, "{at}");
            assert_eq!(c.undo(&unwatched).unwrap().returned, 4, "{at}");
            assert_eq!(tree(&c.root()), c.before, "{at}");
            assert!(!c.d.join("hold").join(HELD_DIR).exists(), "{at}");
        },
    );
}

#[test]
fn a_run_stopped_anywhere_can_be_undone_at_once() {
    stopped_at_each_point(
        "stop-back",
        |_| {},
        |c, watch| c.apply(watch).map(|_| ()),
        |c, at| {
            let back = c.undo(&unwatched).unwrap();
            assert!(back.left.is_empty(), "{at}: {:?}", back.left);
            assert_eq!(tree(&c.root()), c.before, "{at}");
            assert!(!c.d.join("hold").join(HELD_DIR).exists(), "{at}");
        },
    );
}

#[test]
fn an_undo_stopped_anywhere_is_taken_up() {
    stopped_at_each_point(
        "stop-undo",
        |c| assert_eq!(c.apply(&unwatched).unwrap().moved, 4),
        |c, watch| c.undo(watch).map(|_| ()),
        |c, at| {
            c.nothing_is_lost(at);
            // The last point is after the last file: then nothing is held any more.
            let _ = c.undo(&unwatched);
            assert_eq!(tree(&c.root()), c.before, "{at}");
            assert!(!c.d.join("hold").join(HELD_DIR).exists(), "{at}");
        },
    );
}

#[test]
fn an_emptying_stopped_anywhere_is_taken_up() {
    stopped_at_each_point(
        "stop-empty",
        |c| assert_eq!(c.apply(&unwatched).unwrap().moved, 4),
        |c, watch| c.empty(watch).map(|_| ()),
        |c, at| {
            let kept = |c: &Case| {
                let now = tree(&c.root());
                assert_eq!(now.len(), 5, "{at}");
                for (name, was) in &now {
                    assert_eq!(was, &c.before[name], "{at}: {name}");
                }
            };
            kept(c);
            let _ = c.empty(&unwatched).unwrap();
            kept(c);
            assert!(!c.d.join("hold").join(HELD_DIR).exists(), "{at}");
            assert!(held_plans(&c.opts.data).is_empty(), "{at}");
        },
    );
}

/// What stays is gone, changed, a link or the copy itself - before the run, and
/// between the look and the move.
#[test]
fn without_the_file_that_stays_nothing_moves() {
    type Change = fn(&Path);
    let changes: [(Change, &str); 5] = [
        (|a| std::fs::remove_file(a).unwrap(), "not there any more"),
        (|a| std::fs::write(a, b"new").unwrap(), "changed"),
        // As long as before, and another time.
        (|a| std::fs::write(a, [9; 5_000]).unwrap(), "changed"),
        (
            |a| {
                std::fs::remove_file(a).unwrap();
                std::fs::create_dir(a).unwrap();
            },
            "changed",
        ),
        (
            |a| {
                let copies = a.with_file_name("copies");
                std::fs::remove_file(a).unwrap();
                std::fs::hard_link(copies.join("a"), a).unwrap();
                std::fs::remove_file(copies.join("deeper/a again")).unwrap();
                std::fs::hard_link(a, copies.join("deeper/a again")).unwrap();
            },
            "kept file itself",
        ),
    ];
    let can_link = can_link();
    for (nth, (change, why)) in changes.into_iter().enumerate() {
        if why.starts_with("kept") && !can_link {
            continue;
        }
        // Before the run, and when the intent of the first batch is written.
        for late in [false, true] {
            let c = Case::new(&format!("kept-{nth}-{late}"));
            let a = c.root().join("a");
            if !late {
                change(&a);
            }
            let once = std::sync::Once::new();
            let watch = |s: Step, _: &Path| {
                if late && s == Step::Intended {
                    // `a` has the second-largest saving: its copies come first or
                    // in the second batch, and are not moved yet in either.
                    once.call_once(|| change(&a));
                }
                true
            };
            let done = c.apply(&watch).unwrap();
            let left = whys(&done.left);
            let of_a = left
                .iter()
                .filter(|(name, _)| name.contains("/a") || name.ends_with("a again"));
            let of_a: Vec<_> = of_a.collect();
            assert_eq!(of_a.len(), 2, "{nth} {late}: {left:?}");
            assert!(
                of_a.iter().all(|l| l.1.contains(why)),
                "{nth} {late}: {left:?}"
            );
            assert_eq!(done.moved, 2);
            for name in ["copies/a", "copies/deeper/a again"] {
                assert_eq!(std::fs::read(c.root().join(name)).unwrap(), [1; 5_000]);
            }
            assert_eq!(c.undo(&unwatched).unwrap().returned, 2);
            c.done();
        }
    }
}

/// The file that stays goes away with the copy: one file at two paths, which no
/// number told. It is put back at once.
#[test]
fn a_file_seen_at_two_paths_goes_back() {
    each_way(|way| {
        let c = Case::new("twopaths");
        let (b, aside) = (c.root().join("b"), c.d.join("b aside"));
        let watch = |s: Step, at: &Path| {
            let is_b = |p: &Path| p.ends_with("copies/b");
            if s == Step::Moved && is_b(at) {
                let held = at.components().any(|c| c.as_os_str() == HELD_DIR);
                let (from, to) = if held { (&b, &aside) } else { (&aside, &b) };
                std::fs::rename(from, to).unwrap();
            }
            true
        };
        let done = c.apply(&watch).unwrap();
        let left = whys(&done.left);
        // In two steps nobody says when the first one is done.
        if way == "one step" {
            assert_eq!(left.len(), 1, "{left:?}");
            assert!(left[0].1.contains("put back"), "{left:?}");
            assert_eq!((done.moved, c.held()), (3, 3));
            assert_eq!(
                std::fs::read(c.root().join("copies/b")).unwrap().len(),
                10_000
            );
        }
        c.undo(&unwatched).unwrap();
        assert_eq!(tree(&c.root()), c.before);
        c.done();
    });
}

/// Windows moves a file also on a drive that a program shows: there a copy that may be
/// the kept file does not even move, and what is held already is not deleted.
#[cfg(windows)]
#[test]
fn in_doubt_nothing_moves_and_nothing_held_is_deleted() {
    let c = Case::new("doubt");
    let whys = |left: &[Left]| {
        assert!(!left.is_empty());
        let doubt = Why::PerhapsOneFile.to_string();
        assert!(whys(left).iter().all(|l| l.1 == doubt), "{left:?}");
        left.len()
    };
    IN_DOUBT.set(true);
    let done = c.apply(&unwatched).unwrap();
    IN_DOUBT.set(false);
    assert_eq!((done.moved, whys(&done.left)), (0, 4));
    assert_eq!(tree(&c.root()), c.before);

    assert_eq!(c.apply(&unwatched).unwrap().moved, 4);
    IN_DOUBT.set(true);
    let done = c.empty(&unwatched).unwrap();
    IN_DOUBT.set(false);
    assert_eq!((done.deleted, whys(&done.left), c.held()), (0, 4, 4));
    c.undo(&unwatched).unwrap();
    assert_eq!(tree(&c.root()), c.before);
    c.done();
}

#[test]
fn a_copy_that_changed_stays() {
    let c = Case::new("copies");
    let root = c.root();
    std::fs::write(root.join("copies/a"), b"new").unwrap();
    std::fs::remove_file(root.join("copies/deeper/a again")).unwrap();
    let done = c.apply(&unwatched).unwrap();
    let mut left = whys(&done.left);
    left.sort();
    assert_eq!(left.len(), 2, "{left:?}");
    assert!(left[0].0 == "copies/a" && left[0].1.contains("changed"));
    assert!(left[1].0.ends_with("a again") && left[1].1.contains("not there"));
    assert_eq!(std::fs::read(root.join("copies/a")).unwrap(), b"new");
    c.done();
}

#[test]
fn something_new_at_the_old_place_is_never_replaced() {
    each_way(|_| {
        let c = Case::new("newthere");
        c.apply(&unwatched).unwrap();
        put(&c.root().join("copies/b"), b"mine", 5_000);
        let back = c.undo(&unwatched).unwrap();
        assert_eq!(back.returned, 3);
        let left = whys(&back.left);
        assert_eq!(left.len(), 1);
        assert!(
            left[0].0 == "copies/b" && left[0].1.contains("in its place"),
            "{left:?}"
        );
        assert_eq!(std::fs::read(c.root().join("copies/b")).unwrap(), b"mine");
        assert_eq!(c.held(), 1);
        // It comes while the file is on its way.
        std::fs::remove_file(c.root().join("copies/b")).unwrap();
        let watch = |s: Step, _: &Path| {
            if s == Step::Intended {
                put(&c.root().join("copies/b"), b"mine", 5_000);
            }
            true
        };
        assert_eq!(c.undo(&watch).unwrap().returned, 0);
        assert_eq!(c.held(), 1);
        std::fs::remove_file(c.root().join("copies/b")).unwrap();
        assert_eq!(c.undo(&unwatched).unwrap().returned, 1);
        assert_eq!(tree(&c.root()), c.before);
        c.done();
    });
}

#[test]
fn one_file_or_one_folder_comes_back() {
    let c = Case::new("single");
    c.apply(&unwatched).unwrap();
    let undo = |path: &str| {
        let path = c.root().join(path);
        undo(None, Some(&path), &c.opts.data, &Progress::default())
    };
    assert_eq!(undo("copies/b").unwrap().returned, 1);
    assert_eq!(c.held(), 3);
    assert!(c.root().join("copies/b").exists());
    assert!(undo("copies/b")
        .unwrap_err()
        .to_string()
        .contains("no file from there"));
    assert!(undo("nowhere/x").is_err());
    assert_eq!(undo("copies/deeper").unwrap().returned, 2);
    assert_eq!(c.held(), 1);
    assert_eq!(undo("copies").unwrap().returned, 1);
    assert_eq!(tree(&c.root()), c.before);
    c.done();
}

/// Emptying reads both: what is not equal any more stays held.
#[test]
fn emptying_deletes_only_what_is_equal_now() {
    let c = Case::new("unequal");
    c.apply(&unwatched).unwrap();
    // Changed, gone, and only its time is another one.
    std::fs::write(c.root().join("a"), [7; 5_000]).unwrap();
    std::fs::remove_file(c.root().join("b")).unwrap();
    put(&c.root().join("c"), &[3; 15_000], 9_000);
    let done = c.empty(&unwatched).unwrap();
    assert_eq!(done.deleted, 1);
    let mut left = whys(&done.left);
    left.sort();
    assert_eq!(left.len(), 3, "{left:?}");
    assert!(left[0].1.contains("not equal") && left[2].1.contains("not equal"));
    assert!(left[1].1.contains("file to keep is not there"), "{left:?}");
    // They come back whole, and undo says nothing of the one that is gone.
    let back = c.undo(&unwatched).unwrap();
    assert_eq!((back.returned, back.left.len()), (3, 0));
    let now = tree(&c.root());
    assert_eq!(now["copies/b"], c.before["copies/b"]);
    assert!(!now.contains_key("copies/deeper/c"));
    assert!(!c.d.join("hold").join(HELD_DIR).exists());
    c.done();
}

#[test]
fn a_held_file_that_is_the_kept_one_is_not_deleted() {
    if !can_link() {
        return;
    }
    let c = Case::new("linked");
    c.apply(&unwatched).unwrap();
    let held = PathBuf::from(&held_plans(&c.opts.data)[0].folder);
    let find = |name: &str| {
        let all = tree(&held);
        held.join(all.keys().find(|k| k.ends_with(name)).unwrap())
    };
    let b = c.root().join("b");
    std::fs::remove_file(&b).unwrap();
    std::fs::hard_link(find("copies/b"), &b).unwrap();
    let done = c.empty(&unwatched).unwrap();
    let left = whys(&done.left);
    assert_eq!((done.deleted, left.len()), (3, 1), "{left:?}");
    assert!(left[0].1.contains("under another name"));
    assert_eq!(std::fs::read(&b).unwrap().len(), 10_000);
    c.done();
}

#[test]
fn two_runs_at_once_are_one() {
    let c = Case::new("two");
    let second = RefCell::new(Vec::new());
    struct Here<T>(T);
    // SAFETY: the watch is called by the thread that made it alone.
    unsafe impl<T> Sync for Here<T> {}
    let here = Here((&c, &second));
    let watch = move |s: Step, _: &Path| {
        let Here((c, second)) = &here;
        if s == Step::Intended {
            let all = [
                c.apply(&unwatched).err(),
                c.undo(&unwatched).err(),
                c.empty(&unwatched).err(),
            ];
            second.borrow_mut().extend(all);
            // To look is allowed.
            assert_eq!(held_plans(&c.opts.data).len(), 1);
        }
        true
    };
    let done = c.apply(&watch).unwrap();
    assert_eq!(done.moved, 4);
    let second = second.into_inner();
    assert!(second.len() >= 6);
    for e in second {
        assert!(e.unwrap().to_string().contains("another diskghost"));
    }
    assert_eq!(c.undo(&unwatched).unwrap().returned, 4);
    assert_eq!(tree(&c.root()), c.before);
    c.done();
}

#[test]
fn a_plan_that_is_not_whole_or_not_true_is_refused() {
    let c = Case::new("notwhole");
    let text = std::fs::read_to_string(&c.plan).unwrap();
    let with = |text: &str| {
        std::fs::write(&c.plan, text).unwrap();
        c.apply(&unwatched)
    };
    let lines: Vec<&str> = text.lines().collect();
    let cut = lines[..lines.len() - 1].join("\n") + "\n";
    assert!(with(&cut).unwrap_err().to_string().contains("not whole"));
    // The last line is there, a byte of it is not.
    assert!(with(text.trim_end())
        .unwrap_err()
        .to_string()
        .contains("not whole"));
    let mut less = lines.clone();
    less.remove(1);
    let less = less.join("\n") + "\n";
    assert!(with(&less).unwrap_err().to_string().contains("groups"));
    assert_eq!(tree(&c.root()), c.before);
    // Paths that lead somewhere else.
    let wrong = |from: &str, to: &str| {
        let done = with(&text.replace(from, to)).unwrap();
        let left = done.left.iter().map(|l| l.why.clone()).collect::<Vec<_>>();
        c.undo(&unwatched).unwrap();
        left
    };
    assert!(wrong("root/copies/b", "root/../root/copies/b")[0].contains("not a path"));
    let held = wrong("root/copies/b", "root/.diskghost-held/b");
    assert!(held[0].contains("holding folder"), "{held:?}");
    assert_eq!(tree(&c.root()), c.before);
    c.done();
}

#[test]
fn the_holding_folder_is_the_topmost_that_can_be_made() {
    let c = Case::new("topmost");
    let (top, folder) = (c.d.clone(), c.root().join("copies/deeper"));
    let make = || make_topmost(&top, &folder, "p");
    assert_eq!(make(), Ok(top.join(HELD_DIR).join("p")));
    NOT_WRITABLE.set(vec![top.clone()]);
    // It is there from before: nothing has to be made.
    std::fs::create_dir_all(top.join(HELD_DIR).join("p")).unwrap();
    assert_eq!(make(), Ok(top.join(HELD_DIR).join("p")));
    std::fs::remove_dir_all(top.join(HELD_DIR)).unwrap();
    assert_eq!(make(), Ok(c.root().join(HELD_DIR).join("p")));
    std::fs::remove_dir_all(c.root().join(HELD_DIR)).unwrap();
    let all = folder.ancestors().map(Path::to_path_buf);
    NOT_WRITABLE.set(all.collect());
    assert_eq!(make(), Err(Why::NoHoldingFolder));
    // By its own path: on a Mac that is one on the data volume.
    let mut volumes = Volumes::default();
    let (_, below) = volumes.of(&c.d.join("hold")).unwrap();
    NOT_WRITABLE.set(vec![volumes.all[0].1.join(below)]);
    // Then every copy stays, and is named.
    let done = c.apply(&unwatched).unwrap();
    assert_eq!((done.moved, done.left.len()), (0, 4));
    assert!(done
        .left
        .iter()
        .all(|l| l.why.contains("no holding folder")));
    assert_eq!(tree(&c.root()), c.before);
    NOT_WRITABLE.set(Vec::new());
    // What has its name and is none is not used.
    std::fs::write(c.d.join("hold").join(HELD_DIR), b"a file").unwrap();
    let done = c.apply(&unwatched).unwrap();
    assert!(done.left.len() == 4 && done.left[0].why.contains("somebody else"));
    #[cfg(unix)]
    if can_link() {
        std::fs::remove_file(c.d.join("hold").join(HELD_DIR)).unwrap();
        std::os::unix::fs::symlink(c.root(), c.d.join("hold").join(HELD_DIR)).unwrap();
        let done = c.apply(&unwatched).unwrap();
        assert!(done.left.len() == 4 && done.left[0].why.contains("a link"));
    }
    assert_eq!(tree(&c.root()), c.before);
    c.done();
}

/// The end of the journal as a power cut may leave it.
#[test]
fn a_torn_journal_is_read_as_far_as_it_goes() {
    let c = Case::new("torn");
    c.apply(&unwatched).unwrap();
    let journal = PathBuf::from(&held_plans(&c.opts.data)[0].folder).join(JOURNAL);
    let whole = std::fs::read(&journal).unwrap();
    let last = whole[..whole.len() - 1].iter().rposition(|b| *b == b'\n');
    // The last line says what came of the last batch: any part of it can be there.
    for end in last.unwrap() + 1..whole.len() {
        std::fs::write(&journal, &whole[..end]).unwrap();
        assert_eq!(c.apply(&unwatched).unwrap().before, 4, "cut at {end}");
        let again = std::fs::read(&journal).unwrap();
        assert!(again.starts_with(&whole[..=last.unwrap()]));
        assert!(again
            .split(|b| *b == b'\n')
            .all(|l| l.is_empty() || l[0] == b'{'));
    }
    // Blocks that never came to the disk read as zeros.
    let mut zeros = whole.clone();
    zeros[last.unwrap() + 1..].fill(0);
    std::fs::write(&journal, &zeros).unwrap();
    assert_eq!(c.apply(&unwatched).unwrap().before, 4);
    // A line in the middle is no reason to forget those after it: what is in there
    // is not deleted, and its file is still found.
    let lines: Vec<&[u8]> = whole.split_inclusive(|b| *b == b'\n').collect();
    let nth = lines.iter().position(|l| kind_of(l) == "here").unwrap();
    let mut broken = lines.concat();
    let start: usize = lines[..nth].iter().map(|l| l.len()).sum();
    broken[start + 2] = b'x';
    std::fs::write(&journal, &broken).unwrap();
    let back = c.undo(&unwatched).unwrap();
    assert_eq!((back.returned, back.left.len()), (4, 0));
    assert_eq!(back.damaged.len(), 1);
    assert_eq!(tree(&c.root()), c.before);
    c.done();
}

/// What a line of the journal is on.
fn kind_of(line: &[u8]) -> String {
    let json: serde_json::Value = serde_json::from_slice(line).unwrap();
    let mut names = json.as_object().unwrap().keys();
    names.find(|k| *k != "sum").unwrap().clone()
}

/// A plan that is carried out, then the line `nth` of its journal is damaged; which
/// it was. Nothing where there is no such line.
fn damaged(label: &str, nth: usize, newline: bool) -> Option<(Case, PathBuf, String)> {
    let c = Case::new(label);
    c.apply(&unwatched).unwrap();
    let folder = PathBuf::from(&held_plans(&c.opts.data)[0].folder);
    let journal = folder.join(JOURNAL);
    let text = std::fs::read(&journal).unwrap();
    let mut lines: Vec<Vec<u8>> = text
        .split_inclusive(|b| *b == b'\n')
        .map(<[u8]>::to_vec)
        .collect();
    // Two lines that became one, or a letter in one of them.
    if nth + usize::from(newline) >= lines.len() {
        c.done();
        return None;
    }
    let kind = kind_of(&lines[nth]);
    let at = if newline {
        lines[nth].len() - 1
    } else {
        lines[nth].len() - 4
    };
    lines[nth][at] ^= 1;
    std::fs::write(&journal, lines.concat()).unwrap();
    Some((c, folder, kind))
}

/// The files in a holding folder, by their old places below the root.
fn in_there(folder: &Path) -> Vec<String> {
    let files = folder.join("files");
    if !files.exists() {
        return Vec::new();
    }
    let all = tree(&files);
    let own = |k: &String| k.rsplit("root/").next().unwrap().to_string();
    all.keys().map(own).collect()
}

/// What is in the folder is named in `left`.
fn all_named(left: &[Left], folder: &Path, at: &str) {
    let mut names: Vec<String> = whys(left).into_iter().map(|w| w.0).collect();
    names.sort();
    names.dedup();
    for f in in_there(folder) {
        assert!(names.contains(&f), "{at}: {f} is not named: {left:?}");
    }
}

/// `run` for each line of a journal that is damaged, a letter in it and its end.
fn each_damage(label: &str, mut run: impl FnMut(&Case, &Path, &str, bool)) {
    for newline in [false, true] {
        for nth in 0.. {
            let Some((c, folder, kind)) = damaged(label, nth, newline) else {
                assert!(nth > 5);
                break;
            };
            let at = format!("line {nth}, {kind}, its end: {newline}");
            let held = &held_plans(&c.opts.data)[0];
            assert!(held.damaged && held.state == HeldState::Here, "{at}");
            assert_eq!(held.files as usize + held.unknown.len(), 4, "{at}");
            c.nothing_is_lost(&at);
            run(&c, &folder, &kind, newline);
            c.done();
        }
    }
}

/// Whichever line it is: no file takes another's place, what is in the folder then
/// is named, and nothing is deleted that the journal does not know.
#[test]
fn a_damaged_line_hides_no_file() {
    let mut kinds = std::collections::BTreeSet::new();
    each_damage("damaged-undo", |c, folder, kind, newline| {
        kinds.insert(kind.to_string());
        let back = c.undo(&unwatched).unwrap();
        assert_eq!(back.damaged.len(), 1, "{kind}");
        all_named(&back.left, folder, kind);
        c.nothing_is_lost(kind);
        let now = tree(&c.root());
        for (name, was) in &now {
            assert_eq!(was, &c.before[name], "{kind}: {name}");
        }
        let stays = in_there(folder);
        assert_eq!(now.len() + stays.len(), c.before.len(), "{kind}");
        assert_eq!(back.returned as usize + stays.len(), 4, "{kind}");
        if !newline {
            assert_eq!(stays.len(), usize::from(kind == "move"), "{kind}");
        }
        // The rest is said each time, and never deleted.
        for _ in 0..2 {
            if !stays.is_empty() {
                assert_eq!(c.held(), 0);
                let done = c.empty(&unwatched).unwrap();
                assert_eq!((done.deleted, done.left.len()), (0, stays.len()));
                all_named(&done.left, folder, kind);
            }
        }
        assert_eq!(in_there(folder), stays);
    });
    let kinds: Vec<_> = kinds.iter().map(String::as_str).collect();
    assert_eq!(kinds, ["group", "held", "here", "move"]);
}

/// The same where it is carried out again, then emptied.
#[test]
fn what_no_line_knows_is_never_deleted() {
    each_damage("damaged-empty", |c, folder, kind, newline| {
        let dry = empty_held(None, &c.opts.data, true, &Progress::default()).unwrap();
        let done = c.apply(&unwatched).unwrap();
        assert_eq!((done.moved, done.damaged.len()), (0, 1), "{kind}");
        let stray = |left: &[Left]| {
            let all = left.iter().filter(|l| l.why.contains("not known"));
            all.count()
        };
        assert_eq!(stray(&done.left), stray(&dry.left), "{kind}");
        assert_eq!(done.before as usize + stray(&done.left), 4, "{kind}");
        let gone = c.empty(&unwatched).unwrap();
        all_named(&gone.left, folder, kind);
        let stays = in_there(folder);
        assert_eq!(gone.deleted as usize + stays.len(), 4, "{kind}");
        assert_eq!((gone.deleted, gone.bytes), (dry.deleted, dry.bytes));
        assert_eq!(whys(&gone.left), whys(&dry.left), "{kind}");
        if !newline {
            let without = usize::from(kind == "move" || kind == "group");
            assert!(stays.len() >= without, "{kind}");
            assert!(without == 1 || stays.is_empty(), "{kind}");
        }
    });
}

/// The journal is gone, or nothing of it is left: the files are not. Every command
/// says so, right then and after another one made a new journal.
#[test]
fn files_without_a_journal_are_not_gone() {
    type Said = (Vec<Left>, usize);
    type Command<'a> = (&'a str, &'a dyn Fn(&Case) -> Said);
    let empty = |c: &Case, dry_run| -> Said {
        let done = empty_held(None, &c.opts.data, dry_run, &Progress::default()).unwrap();
        assert_eq!(done.deleted, 0);
        (done.left, done.damaged.len())
    };
    let apply = |c: &Case, dry_run| -> Said {
        let opts = HoldOptions {
            dry_run,
            ..c.opts.clone()
        };
        let done = apply_plan(&c.plan, &opts, &Progress::default()).unwrap();
        assert_eq!((done.moved, done.before), (0, 0));
        (done.left, done.damaged.len())
    };
    let undone = |c: &Case, which: Option<&str>| -> Said {
        let done = undo(which, None, &c.opts.data, &Progress::default()).unwrap();
        assert_eq!(done.returned, 0);
        (done.left, done.damaged.len())
    };
    let commands: [Command<'_>; 6] = [
        ("empty, dry", &|c| empty(c, true)),
        ("empty", &|c| empty(c, false)),
        ("apply, dry", &|c| apply(c, true)),
        ("apply", &|c| apply(c, false)),
        ("undo", &|c| undone(c, None)),
        ("undo by the folder", &|c| {
            let folder = held_plans(&c.opts.data)[0].folder.clone();
            undone(c, Some(&folder))
        }),
    ];
    let c = Case::new("no-journal");
    c.apply(&unwatched).unwrap();
    let folder = PathBuf::from(&held_plans(&c.opts.data)[0].folder);
    let journal = folder.join(JOURNAL);
    let all = in_there(&folder);
    assert_eq!(all.len(), 4);
    let held = |at: &str| {
        let held = held_plans(&c.opts.data);
        assert_eq!((held.len(), held[0].files), (1, 0), "{at}");
        assert_eq!(held[0].state, HeldState::Here, "{at}");
        assert!(held[0].damaged && held[0].unknown.len() == 4, "{at}");
    };
    for (what, run) in commands {
        for lost in ["removed", "without a byte", "made anew"] {
            let at = format!("{what}, {lost}");
            match lost {
                "removed" => std::fs::remove_file(&journal).unwrap(),
                "without a byte" => std::fs::write(&journal, b"").unwrap(),
                _ => {}
            }
            held(&at);
            let (left, damaged) = run(&c);
            assert_eq!(damaged, 1, "{at}");
            all_named(&left, &folder, &at);
            assert_eq!(in_there(&folder), all, "{at}");
            held(&at);
            // A dry run made none: there has to be one to remove.
            let _ = std::fs::File::options()
                .append(true)
                .create(true)
                .open(&journal);
        }
    }
    // The data folder is lost too: by the folder, and by the plan's file.
    std::fs::remove_file(&journal).unwrap();
    std::fs::remove_dir_all(&c.opts.data).unwrap();
    let which = folder.to_str().unwrap().to_string();
    let (left, damaged) = undone(&c, Some(&which));
    assert_eq!((left.len(), damaged), (4, 1));
    let above = c.root().join(HELD_DIR);
    std::fs::rename(folder.parent().unwrap(), &above).unwrap();
    std::fs::remove_file(above.join(folder.file_name().unwrap()).join(JOURNAL)).unwrap();
    let plan = c.plan.to_str().unwrap().to_string();
    let (left, damaged) = undone(&c, Some(&plan));
    assert_eq!((left.len(), damaged), (4, 1));
    c.done();
}

/// A run that ended right after it took the journal away left nothing to speak of.
#[test]
fn a_folder_with_nothing_left_in_it_is_gone() {
    let c = Case::new("closing");
    c.apply(&unwatched).unwrap();
    let folder = PathBuf::from(&held_plans(&c.opts.data)[0].folder);
    let away = c.d.join("files");
    std::fs::rename(folder.join("files"), &away).unwrap();
    std::fs::remove_file(folder.join(JOURNAL)).unwrap();
    std::fs::create_dir_all(folder.join("files/empty")).unwrap();
    assert_eq!(held_plans(&c.opts.data)[0].state, HeldState::Gone);
    let done = c.empty(&unwatched).unwrap();
    assert_eq!((done.left.len(), done.damaged.len()), (1, 0));
    assert!(held_plans(&c.opts.data).is_empty());
    // Any folder can have one named `files`: only ours is one to work in.
    let other = c.d.to_str().unwrap().to_string();
    assert!(away.exists());
    let done = undo(Some(&other), None, &c.opts.data, &Progress::default());
    assert!(done.is_err() && !c.d.join(JOURNAL).exists());
    c.done();
}

/// A file that lies aside and that no line knows keeps the folder too.
#[test]
fn what_lies_aside_is_not_forgotten() {
    for undo_first in [true, false] {
        let c = Case::new("aside");
        c.apply(&unwatched).unwrap();
        let folder = PathBuf::from(&held_plans(&c.opts.data)[0].folder);
        let stray = folder.join("aside").join("7");
        std::fs::write(&stray, b"mine").unwrap();
        for round in 0..3 {
            let left = if undo_first == (round == 0) {
                c.undo(&unwatched).unwrap().left
            } else {
                c.empty(&unwatched).unwrap().left
            };
            assert_eq!(left.len(), 1, "{round}: {left:?}");
            assert_eq!(left[0].path, readable(&stray));
            let held = &held_plans(&c.opts.data)[0];
            assert_eq!((held.files, held.unknown.len()), (0, 1), "{round}");
            assert_eq!(std::fs::read(&stray).unwrap(), b"mine");
        }
        // Once somebody took it, the folder goes.
        std::fs::remove_file(&stray).unwrap();
        c.undo(&unwatched).unwrap();
        assert!(!folder.exists() && held_plans(&c.opts.data).is_empty());
        c.done();
    }
}

/// One file or folder is asked for: only what came from there is told of.
#[test]
fn a_file_no_line_knows_is_named_where_it_is_asked_for() {
    let nth = (0..).find(|n| damaged("asked", *n, false).is_some_and(|d| d.2 == "move"));
    let (c, folder, _) = damaged("asked", nth.unwrap(), false).unwrap();
    let held = &held_plans(&c.opts.data)[0];
    let path = PathBuf::from(&held.unknown[0].path);
    assert!(path.starts_with(&folder) && path.exists(), "{path:?}");
    let own = whys(&held.unknown)[0].0.clone();
    let was = readable(&c.root().join(&own)).replace('\\', "/");
    assert!(held.unknown[0].why.replace('\\', "/").ends_with(&was));
    let ask = |name: &str| {
        let at = c.root().join(name);
        undo(None, Some(&at), &c.opts.data, &Progress::default())
    };
    let back = ask(&own).unwrap();
    assert_eq!((back.returned, back.left.len()), (0, 1));
    // The copy is at its old place again, as it was: it does not make the one in the
    // folder a known one, that could be deleted.
    let (content, time, _) = &c.before[&own];
    let again = c.root().join(&own);
    std::fs::create_dir_all(again.parent().unwrap()).unwrap();
    std::fs::write(&again, content).unwrap();
    let file = std::fs::File::options().write(true).open(&again).unwrap();
    let time = UNIX_EPOCH + std::time::Duration::from_nanos(*time);
    file.set_modified(time).unwrap();
    drop(file);
    let done = c.apply(&unwatched).unwrap();
    assert_eq!((done.moved, done.before), (0, 3));
    let taken = done.left.iter().any(|l| l.why.contains("in its place"));
    assert!(taken, "{:?}", done.left);
    assert!(again.exists() && path.exists());
    assert_eq!(held_plans(&c.opts.data)[0].unknown.len(), 1);
    let other = in_there(&folder).into_iter().find(|f| *f != own).unwrap();
    let back = ask(&other).unwrap();
    assert_eq!((back.returned, back.left.len()), (1, 0), "{:?}", back.left);
    // Without its first line too the folder says all that is needed.
    c.done();
    let (c, folder, kind) = damaged("asked", 0, false).unwrap();
    assert_eq!(kind, "held");
    std::fs::remove_dir_all(&c.opts.data).unwrap();
    let which = folder.to_str().unwrap().to_string();
    let back = undo(Some(&which), None, &c.opts.data, &Progress::default()).unwrap();
    assert_eq!((back.returned, back.left.len()), (4, 0));
    assert_eq!(tree(&c.root()), c.before);
    assert!(!folder.exists());
    c.done();
}

/// A power cut can take back a move the journal already says: the disk is asked.
#[test]
fn the_disk_is_believed_before_the_journal() {
    let c = Case::new("behind");
    c.apply(&unwatched).unwrap();
    let held = PathBuf::from(&held_plans(&c.opts.data)[0].folder);
    let all = tree(&held);
    let b = all.keys().find(|k| k.ends_with("copies/b")).unwrap();
    std::fs::rename(held.join(b), c.root().join("copies/b")).unwrap();
    let again = c.apply(&unwatched).unwrap();
    assert_eq!((again.moved, again.before), (1, 3));
    std::fs::rename(held.join(b), c.root().join("copies/b")).unwrap();
    let back = c.undo(&unwatched).unwrap();
    assert_eq!((back.returned, back.left.len()), (3, 0));
    assert_eq!(tree(&c.root()), c.before);
    assert!(!held.exists());
    c.done();
}

/// The data folder is lost, or another machine has the drive: the folder says all.
#[test]
fn the_holding_folder_needs_nothing_else() {
    let c = Case::new("alone");
    c.apply(&unwatched).unwrap();
    let folder = held_plans(&c.opts.data)[0].folder.clone();
    std::fs::remove_dir_all(&c.opts.data).unwrap();
    std::fs::remove_file(&c.plan).unwrap();
    let progress = Progress::default();
    assert!(undo(None, None, &c.opts.data, &progress).is_err());
    assert!(undo(Some("nobody"), None, &c.opts.data, &progress).is_err());
    let back = undo(Some(&folder), None, &c.opts.data, &progress).unwrap();
    assert_eq!(back.returned, 4);
    assert_eq!(tree(&c.root()), c.before);
    // By the plan's file: above the folder that was searched.
    let mut c = Case::of(c.d);
    c.opts.held_in = Some(c.root());
    c.apply(&unwatched).unwrap();
    std::fs::remove_dir_all(&c.opts.data).unwrap();
    let again = c.apply(&unwatched).unwrap();
    assert_eq!((again.moved, again.before, again.left.len()), (0, 4, 0));
    std::fs::remove_dir_all(&c.opts.data).unwrap();
    let plan = c.plan.to_str().unwrap().to_string();
    assert_eq!(
        undo(Some(&plan), None, &c.opts.data, &progress)
            .unwrap()
            .returned,
        4
    );
    assert_eq!(tree(&c.root()), c.before);
    c.done();
}

/// Files the journal does not name are not deleted with the folder.
#[test]
fn what_somebody_else_put_there_stays() {
    let c = Case::new("strange");
    c.apply(&unwatched).unwrap();
    let folder = PathBuf::from(&held_plans(&c.opts.data)[0].folder);
    let strange = folder.join("files").join("mine");
    std::fs::write(&strange, b"mine").unwrap();
    let done = c.empty(&unwatched).unwrap();
    assert_eq!((done.deleted, done.left.len()), (4, 1));
    assert_eq!(done.left[0].path, readable(&strange));
    assert!(done.damaged.is_empty());
    assert_eq!(std::fs::read(&strange).unwrap(), b"mine");
    c.done();
}

#[test]
fn odd_names_come_back_as_they_were() {
    let d = tmpdir("held-odd");
    let mut deep = d.join("root");
    // Each its own name: on a network drive the same ones over and over are a loop.
    for n in 0.. {
        deep.push(format!("a folder with a long name {n}"));
        if deep.as_os_str().len() > 330 {
            break;
        }
    }
    std::fs::create_dir_all(&deep).unwrap();
    let mut names: Vec<std::ffi::OsString> = Vec::new();
    names.extend(["dot.", "space ", "ünï ☃ 名", "x"].map(Into::into));
    #[cfg(windows)]
    names.push(std::os::windows::ffi::OsStringExt::from_wide(&[
        0x61, 0xD800,
    ]));
    #[cfg(target_os = "linux")]
    names.push(std::os::unix::ffi::OsStringExt::from_vec(vec![0x61, 0xFF]));
    let mut made = 0;
    for name in &names {
        made += u64::from(std::fs::write(deep.join(name), b"the same").is_ok());
    }
    std::fs::write(d.join("root/k"), b"the same").unwrap();
    let c = Case::of(d);
    let done = c.apply(&unwatched).unwrap();
    assert_eq!((done.moved, done.left.len()), (made, 0), "{:?}", done.left);
    assert_eq!(tree(&c.root()).len(), 1);
    // The names in the journal lead back.
    std::fs::remove_dir_all(c.root().join("a folder with a long name 0")).unwrap();
    assert_eq!(c.undo(&unwatched).unwrap().returned, made);
    for name in &names {
        if c.before.len() as u64 == names.len() as u64 + 1 {
            assert_eq!(std::fs::read(deep.join(name)).unwrap(), b"the same");
        }
    }
    assert_eq!(tree(&c.root()), c.before);
    c.done();
}

/// Two names of one copy, and one of another that has a name elsewhere.
#[test]
fn a_copy_with_several_names_is_moved_with_them() {
    let d = tmpdir("held-names");
    let of = |name: &str| d.join("root").join(name);
    put(&of("k"), &[1; 20_000], 1);
    put(&of("one"), &[1; 20_000], 2);
    put(&of("two"), &[1; 20_000], 3);
    if links(&d) {
        std::fs::hard_link(of("one"), of("one again")).unwrap();
        std::fs::hard_link(of("two"), d.join("elsewhere")).unwrap();
        let c = Case::of(d.clone());
        let done = c.apply(&unwatched).unwrap();
        assert_eq!((done.moved, done.left.len()), (3, 0), "{:?}", done.left);
        // Only the first one's space comes free.
        assert!((20_000..40_000).contains(&done.bytes), "{}", done.bytes);
        assert_eq!(held_plans(&c.opts.data)[0].bytes, done.bytes);
        c.undo(&unwatched).unwrap();
        assert_eq!(tree(&c.root()), c.before);
        let id = |p: PathBuf| look(&p).unwrap().id;
        assert_eq!(id(of("one")), id(of("one again")));
        assert_eq!(id(of("two")), id(d.join("elsewhere")));
        c.apply(&unwatched).unwrap();
        assert_eq!(c.empty(&unwatched).unwrap().bytes, done.bytes);
        assert_eq!(std::fs::read(d.join("elsewhere")).unwrap(), [1; 20_000]);
    }
    std::fs::remove_dir_all(&d).ok();
}

/// A scan shows the holding folder, or leaves it out and says how much it is.
#[test]
fn a_scan_can_leave_the_holding_folder_out() {
    use crate::{Options, ScanTree, Snapshot};
    let mut c = Case::new("scan");
    c.opts.held_in = Some(c.root());
    c.apply(&unwatched).unwrap();
    let scan = |hide_held| {
        let opts = Options {
            hide_held,
            ..Options::default()
        };
        ScanTree::build(&c.root(), &opts, &Progress::default())
    };
    let (whole, less) = (scan(false), scan(true));
    let (all, own) = (whole.root_report(20), less.root_report(20));
    assert_eq!(own.total_files, 5);
    // The journal, its room and the lock are in there too.
    assert_eq!(all.total_files, 5 + 4 + 3);
    assert!(all.not_entered.is_empty() && held_left_out(&all.not_entered).is_none());
    let hidden = held_left_out(&own.not_entered).unwrap();
    assert_eq!(hidden.folders, [c.root().join(HELD_DIR)]);
    assert!(hidden.size >= 35_000, "{}", hidden.size);
    assert!(own.complete);
    // A snapshot keeps that it was left out.
    let file = c.d.join("snap");
    Snapshot::capture(&less).save(&file).unwrap();
    let back = Snapshot::load(&file).unwrap().to_tree().unwrap();
    assert_eq!(back.root_report(20).not_entered, own.not_entered);
    c.done();
}

/// A journal without what came of the last batch: the program died right then.
fn forget_the_outcome(journal: &Path) {
    let text = std::fs::read(journal).unwrap();
    let last = text[..text.len() - 1].iter().rposition(|b| *b == b'\n');
    std::fs::write(journal, &text[..=last.unwrap()]).unwrap();
}

/// Names that look like what a broken step leaves are files like any other.
#[test]
fn a_file_with_an_ending_of_ours_is_no_leftover() {
    // Two names of one file, and two files with one time.
    for linked in [true, false] {
        if linked && !can_link() {
            continue;
        }
        let d = tmpdir(&format!("held-ending-{linked}"));
        let of = |name: &str| d.join("root").join(name);
        put(&of("k"), &[1; 9_000], 1);
        put(&of("yy"), &[1; 9_000], 2);
        if linked {
            std::fs::hard_link(of("yy"), of("yy.dghtmp")).unwrap();
        } else {
            put(&of("yy.dghtmp"), &[1; 9_000], 2);
        }
        put(&of(".1-1.dghtmp"), &[1; 9_000], 2);
        let c = Case::of(d.clone());
        let all = c.before.len() as u64 - 1;
        // Everything is held, and only one of them, when it dies.
        for home in [0, 1, 2] {
            let done = c.apply(&unwatched).unwrap();
            assert_eq!((done.moved, done.left.len()), (all, 0), "{:?}", done.left);
            let folder = PathBuf::from(&held_plans(&c.opts.data)[0].folder);
            forget_the_outcome(&folder.join(JOURNAL));
            let files = tree(&folder.join("files"));
            for name in files.keys().filter(|k| k.contains("yy")).take(home) {
                let own = name.rsplit('/').next().unwrap();
                std::fs::rename(folder.join("files").join(name), of(own)).unwrap();
            }
            let back = c.undo(&unwatched).unwrap();
            assert!(back.left.is_empty(), "{linked} {home}: {:?}", back.left);
            assert_eq!(tree(&c.root()), c.before, "{linked} {home}");
        }
        c.done();
    }
}

/// What cannot be looked at for a moment is not gone.
#[test]
fn an_error_is_not_taken_for_gone() {
    let c = Case::new("noaccess");
    c.apply(&unwatched).unwrap();
    let folder = PathBuf::from(&held_plans(&c.opts.data)[0].folder);
    let files = tree(&folder.join("files"));
    let deep = files.keys().find(|k| k.contains("deeper")).unwrap();
    let deep = folder.join("files").join(deep);
    let deep = deep.parent().unwrap().to_path_buf();
    let deep = own_path(&deep);

    // Two held files are there, and nobody can look at them while it is emptied.
    let hidden = |path: &Path, run: &dyn Fn()| {
        UNREADABLE.set(vec![path.to_path_buf()]);
        run();
        UNREADABLE.set(Vec::new());
    };
    hidden(&deep, &|| {
        for deleted in [2, 0] {
            let done = c.empty(&unwatched).unwrap();
            assert_eq!((done.deleted, done.left.len()), (deleted, 2));
            assert!(
                done.left.iter().all(|l| l.why == "no access"),
                "{:?}",
                done.left
            );
        }
        assert_eq!(c.held(), 2);
        let back = c.undo(&unwatched).unwrap();
        assert_eq!((back.returned, back.left.len()), (0, 2));
        let again = c.apply(&unwatched).unwrap();
        assert_eq!((again.moved, again.before), (0, 2), "{:?}", again.left);
    });
    // The same for the folder itself: it is named, and not forgotten.
    hidden(&own_path(&folder), &|| {
        assert_eq!(held_plans(&c.opts.data)[0].state, HeldState::Unreadable);
        let done = c.empty(&unwatched).unwrap();
        assert_eq!((done.deleted, done.left.len()), (0, 1), "{:?}", done.left);
        assert_eq!(c.undo(&unwatched).unwrap().left.len(), 1);
        assert!(c.apply(&unwatched).is_err());
    });
    assert_eq!(c.held(), 2);
    let back = c.undo(&unwatched).unwrap();
    assert_eq!((back.returned, back.left.len()), (2, 0), "{:?}", back.left);
    for name in ["copies/deeper/a again", "copies/deeper/c"] {
        assert_eq!(tree(&c.root())[name], c.before[name]);
    }
    c.done();
}

/// Nor is it when a file cannot be looked at in the middle of a move.
#[test]
fn an_error_after_a_crash_leaves_the_intent_open() {
    each_way(|way| {
        for stop in [Step::Moved, Step::Linked, Step::Acted] {
            let c = Case::new("noaccess-crash");
            let stopped = c.apply(&|s: Step, _: &Path| s != stop);
            if stopped.is_ok() {
                c.done();
                continue;
            }
            UNREADABLE.set(vec![c.d.clone(), own_path(&c.d)]);
            let _ = c.undo(&unwatched);
            UNREADABLE.set(Vec::new());
            let back = c.undo(&unwatched);
            assert!(back.is_ok_and(|b| b.left.is_empty()), "{way} {stop:?}");
            assert_eq!(tree(&c.root()), c.before, "{way} {stop:?}");
            c.done();
        }
    });
}

/// `path` as the program names it: on a Mac on its data volume.
fn own_path(path: &Path) -> PathBuf {
    let mut volumes = Volumes::default();
    let own = std::fs::canonicalize(path).unwrap();
    let (_, below) = volumes.of(&own).unwrap();
    volumes.all[0].1.join(below)
}

/// A journal of somebody else could say anything of where files are to go.
#[test]
fn a_holding_folder_of_somebody_else_is_not_used() {
    let mut c = Case::new("foreign");
    c.opts.held_in = Some(c.root());
    c.apply(&unwatched).unwrap();
    let held = tree(&c.root());
    let (plan, none) = (c.plan.to_str().unwrap().to_string(), c.d.join("no data"));
    let folder = held_plans(&c.opts.data)[0].folder.clone();
    let progress = Progress::default();
    // Known by its note; found beside the folder that was searched; named itself.
    let refused = |what: &str| {
        for (which, data) in [
            (None, &c.opts.data),
            (Some(plan.as_str()), &c.opts.data),
            (Some(plan.as_str()), &none),
            (Some(folder.as_str()), &none),
        ] {
            let opts = |dry_run| HoldOptions {
                data: data.clone(),
                dry_run,
                ..c.opts.clone()
            };
            let all = [
                undo(which, None, data, &progress).map(|r| (r.returned, r.left)),
                empty_held(which, data, false, &progress).map(|r| (r.deleted, r.left)),
                empty_held(which, data, true, &progress).map(|r| (r.deleted, r.left)),
                apply_plan(&c.plan, &opts(false), &progress).map(|r| (r.moved, r.left)),
                apply_plan(&c.plan, &opts(true), &progress).map(|r| (r.moved, r.left)),
            ];
            for (nth, done) in all.into_iter().enumerate() {
                let why = match done {
                    Err(e) => e.to_string(),
                    Ok((0, left)) if !left.is_empty() => left[0].why.clone(),
                    Ok(done) => panic!("{what} {which:?} {nth}: {done:?}"),
                };
                assert!(
                    why.contains("somebody else's"),
                    "{what} {which:?} {nth}: {why}"
                );
            }
        }
        assert_eq!(tree(&c.root()), held, "{what}");
    };
    for theirs in [HELD_DIR, folder.rsplit(['/', '\\']).next().unwrap()] {
        FOREIGN.set(vec![Box::leak(theirs.to_string().into_boxed_str())]);
        refused(theirs);
        FOREIGN.set(Vec::new());
    }
    // A link to a real one.
    #[cfg(unix)]
    if can_link() {
        let (base, real) = (c.root().join(HELD_DIR), c.d.join("moved"));
        std::fs::rename(&base, &real).unwrap();
        std::os::unix::fs::symlink(&real, &base).unwrap();
        let e = undo(Some(&plan), None, &c.opts.data, &progress).unwrap();
        assert!(e.returned == 0 && e.left[0].why.contains("a link"));
        std::fs::remove_file(&base).unwrap();
        std::fs::rename(&real, &base).unwrap();
    }
    assert_eq!(c.undo(&unwatched).unwrap().returned, 4);
    assert_eq!(tree(&c.root()), c.before);
    c.done();
}

/// On a drive that is full the journal has the room that was kept for it.
#[test]
fn a_full_drive_is_emptied_and_undone() {
    for undone in [true, false] {
        let c = Case::new(&format!("full-{undone}"));
        c.apply(&unwatched).unwrap();
        FULL.set(true);
        let done = if undone {
            c.undo(&unwatched).map(|r| r.returned)
        } else {
            c.empty(&unwatched).map(|r| r.deleted)
        };
        FULL.set(false);
        assert_eq!(done, Ok(4));
        assert!(!c.d.join("hold").join(HELD_DIR).exists());
        assert!(!undone || tree(&c.root()) == c.before);
        c.done();
    }
}

/// The same on a drive that really is full.
#[cfg(target_os = "linux")]
#[test]
fn as_root_a_drive_with_no_byte_left_is_emptied_and_undone() {
    use crate::as_root::{asked, Mounted};
    if !asked() {
        return;
    }
    let d = tmpdir("held-nobyte");
    for undone in [true, false] {
        let at = d.join(undone.to_string());
        std::fs::create_dir_all(&at).unwrap();
        let mounted = Mounted::new(&["-t", "tmpfs", "-o", "size=2m", "tmpfs"], &at);
        for i in 0..40u8 {
            for name in ["a", "b"] {
                let path = at.join("root").join(format!("{name}{i}"));
                put(&path, &vec![i + 1; 9_000], u64::from(i));
            }
        }
        let c = Case::of(at.clone());
        assert_eq!(c.apply(&unwatched).unwrap().moved, 40);
        // Down to the last byte.
        use std::io::Write;
        let mut rest = std::fs::File::create(at.join("rest")).unwrap();
        for size in [4096, 1] {
            while rest.write(&vec![b'x'; size]).is_ok_and(|n| n > 0) {}
        }
        drop(rest);
        let done = if undone {
            c.undo(&unwatched).map(|r| (r.returned, r.left))
        } else {
            c.empty(&unwatched).map(|r| (r.deleted, r.left))
        };
        let now = tree(&c.root());
        drop(mounted);
        assert_eq!(done, Ok((40, Vec::new())));
        assert!(if undone {
            now == c.before
        } else {
            now.len() == 40
        });
    }
    std::fs::remove_dir_all(&d).ok();
}

/// Several files stayed: one that is still equal is enough, whichever it is.
#[test]
fn any_file_that_stayed_and_is_equal_will_do() {
    let d = tmpdir("held-several");
    let of = |name: &str| d.join("root").join(name);
    for (n, name) in ["in/a", "in/b", "in/c", "out/copy"].iter().enumerate() {
        put(&of(name), &[1; 9_000], n as u64);
    }
    let c = Case::of(d.clone());
    std::fs::remove_file(&c.plan).unwrap();
    let opts = PlanOptions {
        keep_in: vec![of("in")],
        ..Default::default()
    };
    write_plan(&[c.root()], &c.plan, &opts, &Progress::default(), None).unwrap();
    assert_eq!(c.apply(&unwatched).unwrap().moved, 1);
    // All of them have another content by now: then it stays.
    let all = ["in/a", "in/b", "in/c"];
    for name in all {
        std::fs::write(of(name), [2; 9_000]).unwrap();
    }
    let done = c.empty(&unwatched).unwrap();
    assert_eq!((done.deleted, done.left.len()), (0, 1));
    assert!(done.left[0].why.contains("not equal"), "{:?}", done.left);
    // The first is changed, the second gone, the third is as it was.
    std::fs::remove_file(of("in/b")).unwrap();
    std::fs::write(of("in/c"), [1; 9_000]).unwrap();
    let done = c.empty(&unwatched).unwrap();
    assert_eq!((done.deleted, done.left), (1, Vec::new()));
    c.done();
}

/// A holding folder that another user has, and wrote the journal of.
#[cfg(target_os = "linux")]
#[test]
fn as_root_a_holding_folder_another_user_has_is_refused() {
    use std::os::unix::fs::chown;
    if !crate::as_root::asked() {
        return;
    }
    let mut c = Case::new("given");
    c.opts.held_in = Some(c.root());
    c.apply(&unwatched).unwrap();
    let plan = c.plan.to_str().unwrap().to_string();
    let folder = PathBuf::from(&held_plans(&c.opts.data)[0].folder);
    let (base, held) = (folder.parent().unwrap(), tree(&c.root()));
    let progress = Progress::default();
    for theirs in [base, folder.as_path()] {
        chown(theirs, Some(12_345), None).unwrap();
        for data in [c.opts.data.clone(), c.d.join("no data")] {
            let opts = HoldOptions {
                data: data.clone(),
                ..c.opts.clone()
            };
            let said = [
                undo(Some(&plan), None, &data, &progress).map(|r| r.left),
                empty_held(Some(&plan), &data, false, &progress).map(|r| r.left),
                apply_plan(&c.plan, &opts, &progress).map(|r| r.left),
            ];
            for said in said {
                let said = said.map_or_else(|e| e.to_string(), |left| left[0].why.clone());
                assert!(said.contains("somebody else's"), "{theirs:?}: {said}");
            }
            assert_eq!(tree(&c.root()), held, "{theirs:?}");
        }
        chown(theirs, Some(0), None).unwrap();
    }
    assert_eq!(c.undo(&unwatched).unwrap().returned, 4);
    assert_eq!(tree(&c.root()), c.before);
    c.done();
}

/// Two folders that are drives of their own, with copies on both.
struct TwoDrives {
    d: PathBuf,
    one: PathBuf,
    two: PathBuf,
    plan: PathBuf,
    data: PathBuf,
    before: Tree,
}

impl TwoDrives {
    fn new(label: &str) -> TwoDrives {
        let d = tmpdir(&format!("across-{label}"));
        let (one, two) = (d.join("one"), d.join("two"));
        put(&one.join("a"), &[1; 9_000], 1);
        put(&two.join("backup/of a"), &[1; 9_000], 2);
        put(&two.join("backup/of a too"), &[1; 9_000], 3);
        put(&one.join("long name of b"), &[2; 5_000], 4);
        put(&two.join("b"), &[2; 5_000], 5);
        crate::volume::DRIVES.set(vec![one.clone(), two.clone()]);
        TwoDrives {
            before: tree(&d),
            plan: d.join("plan.jsonl"),
            data: d.join("data"),
            one,
            two,
            d,
        }
    }

    fn plan(&self, across_drives: bool) -> crate::PlanSummary {
        let _ = std::fs::remove_file(&self.plan);
        let opts = PlanOptions {
            across_drives,
            ..Default::default()
        };
        let roots = [self.one.clone(), self.two.clone()];
        write_plan(&roots, &self.plan, &opts, &Progress::default(), None).unwrap()
    }

    fn apply(&self) -> ApplyReport {
        let opts = HoldOptions {
            data: self.data.clone(),
            ..HoldOptions::default()
        };
        apply_plan(&self.plan, &opts, &Progress::default()).unwrap()
    }

    fn names(&self) -> Vec<String> {
        let all = tree(&self.d).into_keys();
        let held = |n: &String| n.contains(HELD_DIR);
        all.filter(|n| !held(n) && (n.starts_with("one/") || n.starts_with("two/")))
            .collect()
    }

    /// As the drive is known by the folder it is, without that it is not there.
    fn without<T>(&self, drive: &Path, f: impl FnOnce() -> T) -> T {
        let away = drive.with_extension("away");
        std::fs::rename(drive, &away).unwrap();
        let done = f();
        std::fs::rename(&away, drive).unwrap();
        done
    }

    fn done(self) {
        crate::volume::DRIVES.take();
        std::fs::remove_dir_all(&self.d).ok();
    }
}

fn reasons(left: &[Left]) -> Vec<Why> {
    left.iter().map(|l| l.reason.clone()).collect()
}

#[test]
fn a_plan_over_two_drives_is_carried_out_undone_and_emptied() {
    let c = TwoDrives::new("whole");
    // Not asked for, the copies on the other drive are named, and stay.
    let sum = c.plan(false);
    assert_eq!((sum.remove, sum.other_drive), (0, 3));
    assert_eq!(c.apply().moved, 0);
    let sum = c.plan(true);
    assert_eq!((sum.groups, sum.remove, sum.other_drive), (2, 3, 0));
    let done = c.apply();
    assert_eq!((done.moved, done.left.len(), done.held.len()), (3, 0, 2));
    assert_eq!(c.names(), ["one/a", "two/b"]);
    let back = undo(Some(&done.plan), None, &c.data, &Progress::default()).unwrap();
    assert_eq!((back.returned, back.left.len()), (3, 0));
    let mut now = tree(&c.d);
    now.retain(|name, _| c.before.contains_key(name));
    assert_eq!(now, c.before);

    c.plan(true);
    c.apply();
    // The file that stays is on a drive that is not there by now: nothing is deleted
    // on the ground of it.
    let empty = || empty_held(None, &c.data, false, &Progress::default()).unwrap();
    let kept_away = c.without(&c.one, empty);
    assert_eq!(kept_away.deleted, 0);
    let mut why = reasons(&kept_away.left);
    why.sort_by_key(|w| format!("{w:?}"));
    // The holding folder of that drive is not there either.
    let away = Why::KeptDriveAway;
    assert_eq!(why, [away.clone(), away, Why::NoSuchVolume]);
    // It is there and another one: the same.
    put(&c.one.join("a"), &[7; 9_000], 1);
    let done = empty();
    assert_eq!(
        (done.deleted, reasons(&done.left)),
        (1, vec![Why::Different; 2])
    );
    put(&c.one.join("a"), &[1; 9_000], 1);
    let done = empty();
    assert_eq!((done.deleted, done.left.len()), (2, 0));
    assert_eq!(c.names(), ["one/a", "two/b"]);
    c.done();
}

/// Between the plan and the yes a drive went, or the file that stays did.
#[test]
fn nothing_goes_for_a_file_on_a_drive_that_is_not_there() {
    let c = TwoDrives::new("away");
    c.plan(true);
    let before = c.names();
    let done = c.without(&c.one, || c.apply());
    assert_eq!(done.moved, 0);
    let mut why = reasons(&done.left);
    why.sort_by_key(|w| format!("{w:?}"));
    let away = Why::KeptDriveAway;
    assert_eq!(why, [away.clone(), away, Why::NoSuchVolume]);
    assert_eq!(c.names(), before);
    std::fs::remove_file(c.one.join("a")).unwrap();
    let done = c.apply();
    assert_eq!(
        (done.moved, reasons(&done.left)),
        (1, vec![Why::KeptGone; 2])
    );

    // A plan that does not say it goes over drives does not.
    put(&c.one.join("b here"), &[2; 5_000], 4);
    c.plan(true);
    let text = std::fs::read_to_string(&c.plan).unwrap();
    std::fs::write(&c.plan, text.replace(",\"across_drives\":true", "")).unwrap();
    let done = c.apply();
    // The copy beside its own kept file goes, the other one stays.
    assert_eq!(
        (done.moved, reasons(&done.left)),
        (1, vec![Why::OtherDrive])
    );
    c.done();
}

/// The app's way: looked at first, the switch for other drives off, then on.
#[test]
fn the_preview_lets_copies_on_other_drives_go_where_that_is_switched_on() {
    use crate::{On, Preview, ReclaimAction, Sift, Which};
    let c = TwoDrives::new("preview");
    c.plan(false);
    let mut p = Preview::open(&c.plan, false).unwrap();
    let sift = |across| Sift {
        across_drives: across,
        ..Sift::default()
    };
    let sum = p.sift(sift(None)).unwrap();
    assert_eq!((sum.files, sum.saves, sum.volumes.len()), (5, 0, 2));
    assert_eq!(p.switch(Which::All, true).unwrap(), On::default());
    let sum = p.sift(sift(Some(true))).unwrap();
    assert!(sum.saves >= 23_000 && sum.on.files == 0);
    let on = p.switch(Which::All, true).unwrap();
    assert_eq!((on.files, on.saves), (3, sum.saves));
    // Off again nothing of it goes.
    assert_eq!(p.sift(sift(Some(false))).unwrap().on.files, 0);
    p.sift(sift(Some(true))).unwrap();
    let new = c.d.join("chosen.jsonl");
    p.write(&new).unwrap();
    assert!(Plan::open(&new).unwrap().head.across_drives);
    let gone = c.without(&c.one, || {
        p.reclaim(ReclaimAction::Delete, &Progress::default())
    });
    assert!(gone.is_err());
    let done = p
        .reclaim(ReclaimAction::Delete, &Progress::default())
        .unwrap();
    assert_eq!((done.removed, done.left.len()), (3, 0));
    assert_eq!(c.names(), ["one/a", "two/b"]);
    c.done();
}
