//! The clean-up plan by the command line: made, looked at, carried out, undone.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// A folder of the test's own. Not the system's own one for such things: that is
/// among the programs' folders on Windows and on a Mac.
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
