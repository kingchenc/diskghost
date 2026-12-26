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
