//! The clean-up plan by the command line: made, looked at, carried out, undone.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// A folder of the test's own.
fn scratch(label: &str) -> PathBuf {
    let base = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let d = base.join(format!("diskghost-cleanup-{}-{label}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("root/copies")).unwrap();
    for (name, byte) in [("one", 1), ("two", 2)] {
        for at in ["root", "root/copies"] {
            std::fs::write(d.join(at).join(name), vec![byte; 60_000]).unwrap();
        }
    }
    d
}

fn run(d: &Path, args: &[&str]) -> Output {
    let mut run = Command::new(env!("CARGO_BIN_EXE_diskghost"));
    run.current_dir(d).env("DISKGHOST_DATA", d.join("data"));
    run.args(args).output().unwrap()
}

fn text(out: &Output) -> String {
    let all = [&out.stdout[..], &out.stderr[..]].concat();
    String::from_utf8_lossy(&all).into_owned()
}

fn json(out: &Output) -> serde_json::Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{e}: {}", text(out)))
}

#[test]
fn a_plan_is_written_and_nothing_changed() {
    let d = scratch("plan");
    let out = run(&d, &["plan", "root", "-o", "p.jsonl", "--min-mb", "0"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(text(&out).contains("2 file(s) can go"), "{}", text(&out));
    let plan = std::fs::read_to_string(d.join("p.jsonl")).unwrap();
    let lines: Vec<serde_json::Value> = plan
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 4);
    assert_eq!(lines[0]["diskghost_plan"], 1);
    assert_eq!(lines[1]["remove"].as_array().unwrap().len(), 1);
    assert_eq!(lines[3]["end"], true);
    for f in ["root/one", "root/two", "root/copies/one", "root/copies/two"] {
        assert_eq!(std::fs::read(d.join(f)).unwrap().len(), 60_000);
    }
    // Never over a file that is there; the smallest size is a megabyte.
    let again = run(&d, &["plan", "root", "-o", "p.jsonl"]);
    assert!(!again.status.success());
    let out = run(&d, &["plan", "root", "-o", "q.jsonl", "--json"]);
    assert_eq!(json(&out)["groups"], 0);
    let bad = run(&d, &["plan", "root", "-o", "r.jsonl", "--exclude", "[x"]);
    assert!(!bad.status.success() && !d.join("r.jsonl").exists());
    std::fs::remove_dir_all(&d).ok();
}

/// `dupes --reclaim` lets the same file stay as a plan does.
#[test]
fn what_is_named_as_a_copy_goes_first() {
    let d = scratch("original");
    for name in ["a - Kopie.bin", "a.bin"] {
        std::fs::write(d.join("root/copies").join(name), [7; 80_000]).unwrap();
    }
    let plan = ["plan", "root", "-o", "p.jsonl", "--min-mb", "0"];
    assert!(run(&d, &plan).status.success());
    let text_of = std::fs::read_to_string(d.join("p.jsonl")).unwrap();
    let largest = text_of.lines().nth(1).unwrap();
    let group: serde_json::Value = serde_json::from_str(largest).unwrap();
    let kept = group["keep"][0]["path"].as_str().unwrap();
    assert!(kept.ends_with("copies/a.bin"), "{kept}");
    // Which one stays is said before anything goes, and nothing else changed for it.
    let dupes = ["dupes", "root", "--min-mb", "0", "--json"];
    let with = |more: &[&str]| run(&d, &[&dupes[..], more].concat());
    let (plain, dry) = (json(&with(&[])), json(&with(&["--reclaim", "delete"])));
    let stays = |g: &serde_json::Value| Path::new(g["stays"].as_str().unwrap()).to_path_buf();
    let in_root = |name: &str| Path::new("root").join(name);
    let mut groups = dry["groups"].as_array().unwrap().clone();
    assert_eq!(stays(&groups[0]), in_root("copies").join("a.bin"));
    assert_eq!(groups[0]["files"].as_array().unwrap().len(), 2);
    assert!(groups[1..].iter().all(|g| {
        let stays = stays(g);
        [in_root("one"), in_root("two")].contains(&stays)
    }));
    for g in &mut groups {
        g.as_object_mut().unwrap().remove("stays");
    }
    assert_eq!(plain["groups"], serde_json::Value::from(groups));
    let said = text(&run(&d, &[&dupes[..4], &["--reclaim", "delete"]].concat()));
    let marked: Vec<&str> = said.lines().filter(|l| l.contains("[stays]")).collect();
    assert_eq!(marked.len(), 3, "{said}");
    assert!(marked[0].ends_with("a.bin  [stays]"), "{said}");
    assert!(!text(&run(&d, &dupes[..4])).contains("[stays]"));

    let out = run(
        &d,
        &[
            "dupes",
            "root",
            "--min-mb",
            "0",
            "--reclaim",
            "delete",
            "--apply",
        ],
    );
    assert!(out.status.success(), "{}", text(&out));
    assert!(d.join("root/copies/a.bin").exists());
    assert!(!d.join("root/copies/a - Kopie.bin").exists());
    assert!(d.join("root/one").exists() && !d.join("root/copies/one").exists());
    std::fs::remove_dir_all(&d).ok();
}

/// What the command line remembers it was asked to; a drive that is not there is one
/// whose number was changed.
#[test]
fn drives_are_remembered_searched_and_forgotten() {
    let d = scratch("drives");
    let ok = |args: &[&str]| {
        let out = run(&d, args);
        assert!(out.status.success(), "{args:?}: {}", text(&out));
        out
    };
    let none = ok(&["drives"]);
    assert!(text(&none).contains("No drive is remembered"));
    assert!(text(&ok(&["dupes", "--everywhere"])).contains("No drive is remembered"));
    ok(&["scan", "root"]);
    ok(&["dupes", "root", "--min-mb", "0"]);
    assert!(!d.join("data/drives").exists());
    let kept = json(&ok(&["scan", "root", "--remember", "--json"]));
    if kept["remembered"][0].get("not").is_some() {
        // A machine whose drives have no number: a container.
        assert!(text(&ok(&["scan", "root", "--remember"])).contains("not remembered"));
        std::fs::remove_dir_all(&d).ok();
        return;
    }
    let drive = |n: usize| json(&ok(&["drives", "--json"]))[n].clone();
    let (id, at) = (drive(0)["id"].clone(), drive(0)["at"].clone());
    let (id, at) = (id.as_str().unwrap(), at.as_str().unwrap());
    assert_eq!(kept["remembered"][0]["drive"], id);
    assert_eq!(
        (&drive(0)["files"], &drive(0)["state"]),
        (&4.into(), &"online".into())
    );

    // With what a search has read a copy is proven also when it cannot be read.
    let search = ["dupes", "root", "--min-mb", "0", "--remember", "--json"];
    assert_eq!(json(&ok(&search))["remembered"][0]["drive"], id);
    let about = d.join("data/drives").join(id).join("drive.json");
    let there = std::fs::read_to_string(&about).unwrap();
    let mut gone: serde_json::Value = serde_json::from_str(&there).unwrap();
    gone["volume"]["id"] = "taken off".into();
    gone["last_seen"] = 86_400.into();
    std::fs::write(&about, gone.to_string()).unwrap();
    assert_eq!(drive(0)["state"], "offline");
    assert!(text(&ok(&["drives"])).contains("last seen 1970-01-02 00:00"));
    let found = json(&ok(&["dupes", "--everywhere", "--min-mb", "0", "--json"]));
    let groups = found["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 2, "{found}");
    for g in groups {
        assert_eq!((&g["size"], &g["saves"]), (&60_000.into(), &0.into()));
        assert!(g["files"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| f["offline"] == true));
    }
    assert_eq!(
        (&found["likely"]["groups"], &found["same_size"]["groups"]),
        (&0.into(), &0.into())
    );
    assert!(text(&ok(&["dupes", "--everywhere", "--min-mb", "0"])).contains("[not there"));
    // Nothing of that search stays behind.
    assert_eq!(
        std::fs::read_dir(d.join("data/searches")).unwrap().count(),
        0
    );

    let hits = json(&ok(&["find", "on", "--everywhere", "--files", "--json"]));
    assert_eq!(
        (&hits["files"], &hits["hits"][0]["offline"]),
        (&2.into(), &true.into())
    );
    assert!(text(&ok(&["find", "copies", "--everywhere"])).contains("1 folder(s)"));
    for args in [
        &["find", "x", "root", "--everywhere"][..],
        &["dupes", "root", "--everywhere"],
        &["dupes", "--everywhere", "--reclaim", "delete"],
        &["dupes"],
        &["drives", "forget", "no such"],
    ] {
        assert!(!run(&d, args).status.success(), "{args:?}");
    }
    // Damaged it is still there, and every way to look at it says so.
    let good = std::fs::read(&about).unwrap();
    assert_eq!(drive(0).get("unreadable"), None);
    std::fs::write(&about, vec![0; good.len()]).unwrap();
    assert_eq!(
        (&drive(0)["unreadable"]["damaged"], &drive(0)["id"]),
        (&true.into(), &id.into())
    );
    let listed = text(&ok(&["drives"]));
    assert!(
        listed.contains("cannot be read") && listed.contains(id),
        "{listed}"
    );
    for search in [["find", "on"], ["dupes", "--min-mb=0"]] {
        let out = run(&d, &[&search[..], &["--everywhere"]].concat());
        assert!(!out.status.success());
        assert!(
            text(&out).contains("is damaged; scan it again"),
            "{}",
            text(&out)
        );
    }
    // Nothing that names no drive forgets it.
    for none in ["", "/", ":"] {
        assert!(!run(&d, &["drives", "forget", none]).status.success());
    }
    std::fs::write(&about, good).unwrap();
    // By the place it was at last, as people write that.
    ok(&["drives", "forget", at.trim_end_matches('\\')]);
    assert_eq!(json(&ok(&["drives", "--json"])), serde_json::json!([]));
    assert!(d.join("root/one").exists());

    let plan = [
        "plan",
        "root",
        "-o",
        "p.jsonl",
        "--min-mb",
        "0",
        "--remember",
        "--json",
    ];
    assert_eq!(json(&ok(&plan))["remembered"][0]["drive"], id);
    let found = json(&ok(&["dupes", "--everywhere", "--min-mb", "0", "--json"]));
    assert_eq!(found["groups"].as_array().unwrap().len(), 2);
    assert!(found["groups"][0]["saves"].as_u64().unwrap() > 0);
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn the_ignore_list_is_kept_and_gone_by() {
    let d = scratch("ignore");
    let ok = |args: &[&str]| {
        let out = run(&d, args);
        assert!(out.status.success(), "{args:?}: {}", text(&out));
        out
    };
    let refused = |args: &[&str]| {
        let out = run(&d, args);
        assert!(!out.status.success(), "{args:?}: {}", text(&out));
        text(&out)
    };
    let dupes = |more: &[&str]| {
        let all = [&["dupes", "root", "--min-mb", "0", "--json"], more].concat();
        let out = json(&ok(&all));
        (
            out["groups"].as_array().unwrap().len(),
            out["ignored"].clone(),
        )
    };
    assert!(text(&ok(&["ignore"])).contains("Nothing is ignored"));
    assert_eq!(dupes(&[]), (2, serde_json::Value::Null));
    ok(&["plan", "root", "-o", "p.jsonl", "--min-mb", "0"]);

    // A folder by its path from here, and a name.
    let out = json(&ok(&["ignore", "add", "root/copies/", "*.tmp", "--json"]));
    assert_eq!(
        (&out["added"], &out["entries"][1]["kind"]),
        (&2.into(), &"pattern".into())
    );
    let folder = out["entries"][0]["what"].as_str().unwrap().to_string();
    assert!(Path::new(&folder).is_absolute() && Path::new(&folder).ends_with("root/copies"));
    assert!(text(&ok(&["ignore", "add", &folder])).contains("already"));
    let shown = text(&ok(&["ignore", "list"]));
    assert!(
        shown.contains(&folder) && shown.contains("*.tmp  (pattern)"),
        "{shown}"
    );

    let (groups, ignored) = dupes(&[]);
    assert_eq!(
        (groups, &ignored["folders"], &ignored["files"]),
        (0, &1.into(), &0.into())
    );
    assert_eq!(dupes(&["--no-ignore"]), (2, serde_json::Value::Null));
    let words = text(&ok(&["dupes", "root", "--min-mb", "0"]));
    assert!(
        words.contains("left out by your ignore list: 1 folder(s), 0 file(s)"),
        "{words}"
    );
    let words = text(&ok(&["plan", "root", "-o", "q.jsonl", "--min-mb", "0"]));
    assert!(
        words.contains("0 file(s) can go") && words.contains("ignore list: 1 folder(s)"),
        "{words}"
    );
    let all = [
        "plan",
        "root",
        "-o",
        "r.jsonl",
        "--min-mb",
        "0",
        "--no-ignore",
        "--json",
    ];
    assert_eq!(json(&ok(&all))["remove"], 2);
    // The plan is older than the list: what is on it by now stays.
    assert_eq!(
        refused(&["apply", "p.jsonl"])
            .matches("is on the ignore list")
            .count(),
        2
    );
    assert!(text(&ok(&["apply", "p.jsonl", "--no-ignore"])).contains("DRY-RUN: 2 file(s)"));

    // All of what is asked for or nothing.
    refused(&["ignore", "add", "fine", "[bad"]);
    refused(&["ignore", "remove", "*.tmp", "never there"]);
    let out = json(&ok(&["ignore", "--json"]));
    assert_eq!(out["entries"].as_array().unwrap().len(), 2);
    ok(&["ignore", "remove", "./root/copies", "*.tmp"]);
    assert_eq!(dupes(&[]).0, 2);

    // A list that cannot be read is not taken for an empty one.
    std::fs::write(d.join("data/ignore.json"), "{").unwrap();
    for args in [
        &["dupes", "root"][..],
        &["plan", "root", "-o", "s.jsonl"],
        &["apply", "p.jsonl"],
        &["ignore"],
    ] {
        assert!(refused(args).contains("damaged"), "{args:?}");
    }
    assert!(!d.join("s.jsonl").exists());
    assert_eq!(dupes(&["--no-ignore"]).0, 2);
    std::fs::remove_dir_all(&d).ok();
}

/// The journal of the one holding folder in `d/hold`.
fn journal(d: &Path) -> PathBuf {
    let mut all = std::fs::read_dir(d.join("hold/.diskghost-held")).unwrap();
    all.next().unwrap().unwrap().path().join("journal.jsonl")
}

#[test]
fn a_damaged_journal_is_said_and_no_file_forgotten() {
    for kind in ["move", "group", "held"] {
        let d = scratch(&format!("damaged-{kind}"));
        std::fs::create_dir_all(d.join("hold")).unwrap();
        run(&d, &["plan", "root", "-o", "p.jsonl", "--min-mb", "0"]);
        let apply = ["apply", "p.jsonl", "--apply", "--held-in", "hold"];
        assert!(run(&d, &apply).status.success());
        let journal = journal(&d);
        let mut whole = std::fs::read(&journal).unwrap();
        let line = format!("\"{kind}\":");
        let at = whole.windows(line.len()).position(|w| w == line.as_bytes());
        whole[at.unwrap() + 1] ^= 1;
        std::fs::write(&journal, whole).unwrap();
        // Each command says it, and none calls it a success.
        for args in [&["held"][..], &["held", "empty"], &apply, &["undo"]] {
            let out = run(&d, args);
            let text = text(&out);
            assert!(!out.status.success(), "{kind} {args:?}: {text}");
            assert!(text.contains("is damaged"), "{kind} {args:?}: {text}");
            assert_eq!(text.contains("is not known"), kind == "move", "{text}");
        }
        let back = std::fs::read_dir(d.join("root/copies")).unwrap().count();
        assert_eq!(back, if kind == "move" { 1 } else { 2 }, "{kind}");
        std::fs::remove_dir_all(&d).ok();
    }
}

#[test]
fn a_plan_is_carried_out_undone_and_emptied() {
    let d = scratch("whole");
    let ok = |args: &[&str]| {
        let out = run(&d, args);
        assert!(out.status.success(), "{args:?}: {}", text(&out));
        out
    };
    let copies = || {
        let all = std::fs::read_dir(d.join("root/copies"));
        all.map_or(0, |all| all.count())
    };
    ok(&["plan", "root", "-o", "p.jsonl", "--min-mb", "0"]);
    std::fs::create_dir_all(d.join("hold")).unwrap();
    let hold = ["--held-in", "hold"];
    let out = text(&ok(&[&["apply", "p.jsonl"], &hold[..]].concat()));
    assert!(out.contains("DRY-RUN: 2 file(s)") && copies() == 2, "{out}");
    assert!(text(&ok(&["held"])).contains("Nothing is held"));

    let apply = [&["apply", "p.jsonl", "--apply"], &hold[..]].concat();
    let out = text(&ok(&apply));
    assert!(
        out.contains("no space is free yet") && copies() == 0,
        "{out}"
    );
    let held = json(&ok(&["held", "--json"]));
    assert_eq!(
        (&held[0]["files"], &held[0]["state"]),
        (&2.into(), &"here".into())
    );
    let shown = text(&ok(&["scan", "hold"]));
    // The copies, the journal, its room and the lock.
    assert!(shown.contains("across 5 files"), "{shown}");
    assert!(!shown.contains("left out"), "{shown}");
    let hidden = text(&ok(&["scan", "hold", "--hide-held"]));
    assert!(hidden.contains("across 0 files"), "{hidden}");
    assert!(hidden.contains("KB in 1 holding folder"), "{hidden}");
    let hidden = json(&ok(&["scan", "hold", "--hide-held", "--json"]));
    let size = hidden["held_left_out"]["size"].as_u64().unwrap();
    assert!(size >= 120_000, "{size}");
    let one = json(&ok(&["undo", "--file", "root/copies/one", "--json"]));
    assert_eq!((&one["returned"], copies()), (&1.into(), 1));
    // Something new is there: it is named, and the exit code says so.
    std::fs::write(d.join("root/copies/two"), b"mine").unwrap();
    let out = run(&d, &["undo"]);
    assert!(!out.status.success() && text(&out).contains("in its place"));
    std::fs::remove_file(d.join("root/copies/two")).unwrap();
    assert!(text(&ok(&["undo", "p.jsonl"])).contains("1 file(s)"));
    assert_eq!(copies(), 2);
    assert!(!d.join("hold/.diskghost-held").exists());

    ok(&apply);
    assert!(text(&ok(&["held", "empty"])).contains("DRY-RUN: 2 file(s)"));
    assert_eq!(json(&ok(&["held", "--json"]))[0]["files"], 2);
    let gone = json(&ok(&["held", "empty", "--apply", "--json"]));
    assert_eq!(gone["deleted"], 2);
    assert!(!d.join("hold/.diskghost-held").exists());
    let out = run(&d, &["undo", "p.jsonl"]);
    assert!(!out.status.success() && text(&out).contains("gone for good"));
    assert_eq!(std::fs::read(d.join("root/two")).unwrap(), [2; 60_000]);
    std::fs::remove_dir_all(&d).ok();
}

/// A name that is no text.
fn no_text() -> std::ffi::OsString {
    #[cfg(windows)]
    return std::os::windows::ffi::OsStringExt::from_wide(&[0x61, 0xD800, 0x62]);
    #[cfg(unix)]
    return std::os::unix::ffi::OsStringExt::from_vec(vec![0x61, 0xFF, 0x62]);
}

#[test]
fn json_whatever_a_name_is() {
    let d = scratch("no-text");
    let odd = d.join("root").join(no_text());
    if std::fs::create_dir(&odd).is_err() {
        eprintln!("not run: this file system takes no such name");
        return;
    }
    let shown = "a\u{FFFD}b";
    for name in ["one", "two"] {
        std::fs::write(odd.join(name), vec![7; 90_000]).unwrap();
        std::fs::write(odd.join(name).with_extension(no_text()), vec![8; 80_000]).unwrap();
    }
    let raw = |args: &[&std::ffi::OsStr]| {
        let mut run = Command::new(env!("CARGO_BIN_EXE_diskghost"));
        run.current_dir(&d).env("DISKGHOST_DATA", d.join("data"));
        json(&run.args(args).arg("--json").output().unwrap())
    };
    let of = |args: &[&str]| {
        let all: Vec<_> = args.iter().map(|a| a.as_ref()).collect();
        raw(&all)
    };
    // In each answer such a name stands, and is shown.
    let says = |what: &serde_json::Value| assert!(what.to_string().contains(shown), "{what}");

    let scan = of(&["scan", "root", "--save", "a.dgs"]);
    says(&scan["children"]);
    says(&scan["top_files"]);
    says(&of(&["find", "b", "root"])["hits"]);
    says(&of(&["du", "root", "--each"]));
    says(&raw(&["du".as_ref(), odd.as_ref()])["paths"]);
    says(&raw(&["scan".as_ref(), odd.as_ref()])["root"]);
    says(&raw(&["rm".as_ref(), odd.as_ref()])["root"]);
    of(&["ignore", "add", "*.no such"]);
    std::fs::write(odd.join("three"), [9; 9]).unwrap();
    says(&of(&["scan", "root", "--since", "a.dgs", "--save", "b.dgs"])["diff"]);
    says(&of(&["diff", "a.dgs", "b.dgs"]));

    // The folder that is asked for has such a name itself.
    let own = |args: &[&str]| {
        let all = args.iter().map(|a| match *a {
            "ODD" => odd.as_os_str(),
            a => a.as_ref(),
        });
        raw(&all.collect::<Vec<_>>())
    };
    own(&["scan", "ODD", "--save", "c.dgs"]);
    std::fs::write(odd.join("four"), [4; 44_000]).unwrap();
    let since = own(&["scan", "ODD", "--since", "c.dgs", "--save", "d.dgs"]);
    says(&since["diff"]["root"]);
    assert_eq!(since["diff"]["files_delta"], 1);
    assert_eq!(of(&["diff", "c.dgs", "d.dgs"])["files_delta"], 1);
    says(&of(&["find", "four", "--in", "d.dgs"])["hits"]);
    says(&own(&["find", "four", "ODD"])["hits"]);
    own(&["scan", "ODD", "--remember"]);
    let groups = own(&["dupes", "ODD", "--min-mb", "0"]);
    assert_eq!(groups["groups"].as_array().unwrap().len(), 2);
    own(&["plan", "ODD", "-o", "own.jsonl", "--min-mb", "0"]);
    assert_eq!(of(&["apply", "own.jsonl", "--apply"])["moved"], 2);
    assert_eq!(of(&["undo"])["returned"], 2);
    std::fs::remove_file(odd.join("four")).unwrap();
    // One that looks the same is another folder.
    let double = d.join("root").join(shown);
    std::fs::create_dir(&double).unwrap();
    let mut run = Command::new(env!("CARGO_BIN_EXE_diskghost"));
    run.current_dir(&d).env("DISKGHOST_DATA", d.join("data"));
    let other = run
        .arg("scan")
        .arg(&double)
        .args(["--since", "c.dgs", "--json"])
        .output()
        .unwrap();
    assert!(text(&other).contains("different directories"), "{other:?}");
    std::fs::remove_dir(&double).unwrap();

    let groups = &["dupes", "root", "--min-mb", "0"];
    says(&of(groups)["groups"]);
    of(&["scan", "root", "--remember"]);
    of(&["drives"]);
    of(&["find", "b", "--everywhere"]);
    of(&["dupes", "--everywhere", "--min-mb", "0"]);
    of(&["plan", "root", "-o", "p.jsonl", "--min-mb", "0"]);
    assert_eq!(of(&["apply", "p.jsonl"])["moved"], 4);
    assert_eq!(of(&["apply", "p.jsonl", "--apply"])["moved"], 4);
    of(&["held"]);
    assert_eq!(of(&["undo"])["returned"], 4);

    // The report comes after the copies are gone.
    let gone = of(&[&groups[..], &["--reclaim", "delete", "--apply"]].concat());
    says(&gone["groups"][0]["stays"]);
    says(&gone["groups"][1]["stays"]);
    assert_eq!(gone["reclaim"]["errors"], serde_json::json!([]));
    assert_eq!(std::fs::read_dir(&odd).unwrap().count(), 3);
    std::fs::remove_dir_all(&d).ok();
}
