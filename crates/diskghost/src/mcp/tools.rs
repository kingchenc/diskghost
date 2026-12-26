//! What an assistant can do: look, search, and write down a proposal.
//!
//! Every answer is bounded, and says where it goes on. What is wrong with a question is
//! said in words the assistant can go by.

use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use diskghost_core::{
    data_dir, find_duplicates_with_progress, find_everywhere, format_timestamp, human_size,
    mounted_drives, remembered_drives, shown_is_ambiguous, validate_globs, write_plan, Alikes,
    DriveState, DupGroup, FindReport, HashCache, IgnoreList, Keep, Kind, LeftOut, NotEntered,
    Options, Plan, PlanGroup, PlanOptions, PlanSummary, Progress, Query, ScanTree,
};
use serde_json::{json, Map, Value};

use super::jobs::{Job, Jobs};
use super::Call;
use crate::drives::{equal_everywhere, Equal};

/// So long an answer waits for its job where nothing is said, and at most: assistants
/// give a call up after a minute.
const WAIT: u64 = 25;
const WAIT_MOST: u64 = 50;
/// So much room a list takes in an answer. It ends before, and says where it goes on.
const LIST_BYTES: usize = 24_000;
/// The app shows groups of files from this size on, until its user asks for smaller ones.
const APP_SHOWS_FROM: u64 = 1 << 20;
/// How many files of one group are named.
const FILES_OF_GROUP: usize = 20;
/// How many of what is only said beside: links, folders not entered.
const BESIDE: usize = 20;

/// What a job leaves.
pub enum Outcome {
    Scan(ScanTree),
    Equal(Vec<DupGroup>, Beside),
    EqualEverywhere(Box<Everywhere>),
    Plan(Box<Proposal>),
}

/// What a search left out.
pub struct Beside {
    not_entered: Vec<NotEntered>,
    ignored: Option<LeftOut>,
}

pub struct Everywhere {
    groups: Vec<Equal>,
    likely: Alikes,
    same_size: Alikes,
    /// Their names, as the groups number them.
    drives: Vec<String>,
    unreadable: Vec<String>,
    ignored: Option<LeftOut>,
}

pub struct Proposal {
    plan: PlanSummary,
    first: Vec<PlanGroup>,
    /// Smaller files than the app shows at first may be in it.
    small: bool,
}

pub struct Tools {
    jobs: Jobs<Outcome>,
}

type Answer = Result<Value, String>;

pub struct Tool {
    name: &'static str,
    title: &'static str,
    what: &'static str,
    /// Its arguments, by JSON schema.
    takes: fn() -> Value,
    needs: &'static [&'static str],
    /// It leaves everything as it is.
    only_looks: bool,
    run: fn(&Tools, &Args, &Call) -> Answer,
}

fn text(what: &str) -> Value {
    json!({"type": "string", "description": what})
}
fn texts(what: &str) -> Value {
    json!({"type": "array", "items": {"type": "string"}, "maxItems": 100, "description": what})
}
fn number(what: &str, least: u64, most: u64, else_: u64) -> Value {
    json!({"type": "integer", "minimum": least, "maximum": most, "default": else_, "description": what})
}
fn wait() -> Value {
    let what = "Seconds to wait for the end. What takes longer goes on as a job.";
    number(what, 0, WAIT_MOST, WAIT)
}
fn offset() -> Value {
    number(
        "Where the list begins: next_offset of the answer before.",
        0,
        1 << 32,
        0,
    )
}
fn exclude() -> Value {
    texts("Patterns to leave out, held against the name or the whole path, like node_modules or *.tmp.")
}

pub static TOOLS: [Tool; 9] = [
    Tool {
        name: "list_drives",
        title: "List drives",
        what: "The drives of this computer with their size and free space, and the drives whose files are remembered from earlier scans, also those that are not there now.",
        takes: || json!({}),
        needs: &[],
        only_looks: true,
        run: Tools::list_drives,
    },
    Tool {
        name: "scan_folder",
        title: "Scan a folder",
        what: "What takes the space in a folder or on a whole drive: the largest folders in it and the largest files anywhere below. Reads names and sizes, never contents. The scan stays in memory under its job: look_into_folder and find_files go on with it at once.",
        takes: || json!({
            "path": text("The whole path of the folder or drive, like C:\\ or /home/me."),
            "limit": number("How many folders and files are listed.", 1, 200, 20),
            "exclude": exclude(),
            "wait_seconds": wait(),
        }),
        needs: &["path"],
        only_looks: true,
        run: Tools::scan_folder,
    },
    Tool {
        name: "look_into_folder",
        title: "Look into a scanned folder",
        what: "The same as scan_folder for a folder within a scan that was made already. Reads nothing again.",
        takes: || json!({
            "job": text("The job of the scan."),
            "path": text("The whole path of a folder in it. Without one: the folder that was scanned."),
            "limit": number("How many folders and files are listed.", 1, 200, 20),
        }),
        needs: &["job"],
        only_looks: true,
        run: Tools::look_into_folder,
    },
    Tool {
        name: "find_files",
        title: "Find files and folders by name",
        what: "Files and folders whose name matches, the largest first. Give exactly one place: path (a folder, read now), job (a scan made already, answers at once) or everywhere (all remembered drives, also those that are not there, as they were when scanned last).",
        takes: || json!({
            "pattern": text("A part of the name, or a pattern the whole name has to match, like *.iso. With a / in it, it is held against the path. Upper and lower case never count. * finds all."),
            "path": text("Search this folder: its whole path."),
            "job": text("Search in the scan of this job."),
            "everywhere": json!({"type": "boolean", "default": false, "description": "Search all remembered drives."}),
            "only": json!({"type": "string", "enum": ["files", "folders"], "description": "Only files, or only folders."}),
            "min_bytes": number("Leave out what is smaller.", 0, 1 << 53, 0),
            "exclude": exclude(),
            "limit": number("How many are listed.", 1, 500, 50),
            "offset": offset(),
            "wait_seconds": wait(),
        }),
        needs: &["pattern"],
        only_looks: true,
        run: Tools::find_files,
    },
    Tool {
        name: "find_duplicates",
        title: "Find equal files",
        what: "Groups of files with the same content, compared by it, those that take the most space first. The user's ignore list is obeyed, and what it left out is said. Give path or everywhere. Reads files; on a large folder that takes minutes.",
        takes: || json!({
            "path": text("Search this folder: its whole path."),
            "everywhere": json!({"type": "boolean", "default": false, "description": "Search all remembered drives. Of one that is not there, only what was read before is known."}),
            "min_bytes": number("Leave out smaller files.", 1, 1 << 53, 1 << 20),
            "exclude": exclude(),
            "limit": number("How many groups are listed.", 1, 200, 20),
            "wait_seconds": wait(),
        }),
        needs: &[],
        only_looks: true,
        run: Tools::find_duplicates,
    },
    Tool {
        name: "propose_cleanup",
        title: "Propose a clean-up",
        what: "Compares the files in these folders and writes a clean-up plan into Diskghost's own folder: of equal files, which stays and which could go. Changes no file. Only the user carries a plan out, after looking at it in the Diskghost app; tell them where it is.",
        takes: || json!({
            "paths": texts("The folders, by their whole paths."),
            "min_bytes": number("Leave out smaller files.", 1, 1 << 53, 1 << 20),
            "keep": json!({"type": "string", "enum": ["original", "shortest", "oldest", "newest"], "default": "original", "description": "Which file of a group stays: the likely original, the one with the shortest path, the oldest, or the newest."}),
            "keep_in": texts("Folders, by their whole paths, in which every copy stays, the most important first."),
            "across_drives": json!({"type": "boolean", "default": false, "description": "Also propose copies whose equal is on another drive. They may be backups: only where the user asked for it."}),
            "exclude": exclude(),
            "wait_seconds": wait(),
        }),
        needs: &["paths"],
        only_looks: false,
        run: Tools::propose_cleanup,
    },
    Tool {
        name: "job_result",
        title: "The result of a job",
        what: "What came of a job, or how far it is. Waits for its end if it still runs.",
        takes: || json!({
            "job": text("The job, as an answer named it."),
            "limit": number("How many are listed.", 1, 200, 20),
            "offset": offset(),
            "wait_seconds": wait(),
        }),
        needs: &["job"],
        only_looks: true,
        run: Tools::job_result,
    },
    Tool {
        name: "list_jobs",
        title: "List jobs",
        what: "The jobs that run, and the last four that ended.",
        takes: || json!({}),
        needs: &[],
        only_looks: true,
        run: Tools::list_jobs,
    },
    Tool {
        name: "cancel_job",
        title: "Stop a job",
        what: "Stops a job of this server that still runs.",
        takes: || json!({"job": text("The job, as an answer named it.")}),
        needs: &["job"],
        only_looks: true,
        run: Tools::cancel_job,
    },
];

pub fn named(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.name == name)
}

/// The tools as an assistant is told of them, always in this order.
pub fn definitions() -> &'static [Value] {
    static ALL: LazyLock<Vec<Value>> = LazyLock::new(|| {
        let one = |t: &Tool| {
            json!({
                "name": t.name,
                "title": t.title,
                "description": t.what,
                "inputSchema": {
                    "type": "object",
                    "properties": (t.takes)(),
                    "required": t.needs,
                    "additionalProperties": false,
                },
                "annotations": {
                    "readOnlyHint": t.only_looks,
                    "destructiveHint": false,
                    "openWorldHint": false,
                },
            })
        };
        TOOLS.iter().map(one).collect()
    });
    &ALL
}

// ------------------------------- what is asked -------------------------------

/// The arguments of a call. Each is held against the schema when it is asked for.
struct Args<'a> {
    all: &'a Map<String, Value>,
    takes: Value,
}

impl<'a> Args<'a> {
    fn new(tool: &Tool, all: &'a Map<String, Value>) -> Result<Args<'a>, String> {
        let takes = (tool.takes)();
        let known = || takes.as_object().into_iter().flat_map(Map::keys);
        if let Some(other) = all.keys().find(|k| !known().any(|n| n == *k)) {
            let known: Vec<_> = known().map(String::as_str).collect();
            let other: String = other.chars().take(100).collect();
            return Err(format!(
                "{} takes no {other:?}, only: {}",
                tool.name,
                known.join(", ")
            ));
        }
        if let Some(missing) = tool.needs.iter().find(|n| !all.contains_key(**n)) {
            return Err(format!("{} needs {missing}", tool.name));
        }
        Ok(Args { all, takes })
    }

    /// Nothing where it is not said, or null.
    fn get(&self, name: &str) -> Option<&'a Value> {
        self.all.get(name).filter(|v| !v.is_null())
    }

    fn text(&self, name: &str) -> Result<Option<&'a str>, String> {
        let Some(value) = self.get(name) else {
            return Ok(None);
        };
        let Some(text) = value.as_str() else {
            return Err(format!("{name} is a text"));
        };
        if let Some(Value::Array(of)) = self.takes[name].get("enum") {
            if !of.iter().any(|o| o == value) {
                return Err(format!("{name} is one of {}", Value::from(of.clone())));
            }
        }
        // No system has a longer path.
        if text.is_empty() || text.len() > 100_000 || text.contains('\0') {
            return Err(format!("{name} is empty, too long, or has a zero in it"));
        }
        Ok(Some(text))
    }

    fn texts(&self, name: &str) -> Result<Vec<&'a str>, String> {
        let bad = || format!("{name} is a list of at most 100 texts");
        let Some(value) = self.get(name) else {
            return Ok(Vec::new());
        };
        let all = value
            .as_array()
            .filter(|a| a.len() <= 100)
            .ok_or_else(bad)?;
        let good = |v: &'a Value| v.as_str().filter(|t| !t.is_empty() && !t.contains('\0'));
        all.iter().map(|v| good(v).ok_or_else(bad)).collect()
    }

    fn number(&self, name: &str) -> Result<u64, String> {
        let rule = |what: &str| self.takes[name][what].as_u64().unwrap_or(0);
        let Some(value) = self.get(name) else {
            return Ok(rule("default"));
        };
        let (least, most) = (rule("minimum"), rule("maximum"));
        let number = value.as_u64().filter(|n| (least..=most).contains(n));
        number.ok_or_else(|| format!("{name} is a whole number from {least} to {most}"))
    }

    fn yes(&self, name: &str) -> Result<bool, String> {
        let Some(value) = self.get(name) else {
            return Ok(false);
        };
        value
            .as_bool()
            .ok_or_else(|| format!("{name} is true or false"))
    }

    fn wait(&self) -> Result<Duration, String> {
        self.number("wait_seconds").map(Duration::from_secs)
    }

    fn exclude(&self) -> Result<Vec<String>, String> {
        let all: Vec<String> = self
            .texts("exclude")?
            .iter()
            .map(|t| t.to_string())
            .collect();
        let bad = validate_globs(&all);
        if bad.is_empty() {
            Ok(all)
        } else {
            Err(format!("no such pattern can be read: {}", bad.join(", ")))
        }
    }
}

/// The folder of this path. One on another machine is not even looked at: a name an
/// assistant has read somewhere could lead there, and Windows would show that machine
/// who the user is.
fn folder(path: &str) -> Result<PathBuf, String> {
    let at = PathBuf::from(path);
    if !at.is_absolute() {
        return Err(format!(
            "{path:?} is no whole path, like C:\\Users or /home"
        ));
    }
    if elsewhere(&at) {
        return Err(format!(
            "{path:?} is on another machine: that is only read in the Diskghost app"
        ));
    }
    if !at.is_dir() {
        return Err(format!("there is no folder {path:?}, or it cannot be read"));
    }
    if shown_is_ambiguous(&at) {
        return Err(looks_the_same(path));
    }
    Ok(at)
}

/// A name that is no text is shown with U+FFFD, and two can look the same.
fn looks_the_same(path: &str) -> String {
    format!(
        "{path:?} cannot be shown exactly, and another name beside it looks the same: take the \
         folder that holds both"
    )
}

fn elsewhere(path: &Path) -> bool {
    use std::path::Prefix;
    match path.components().next() {
        Some(Component::Prefix(p)) => {
            !matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
        }
        _ => false,
    }
}

// ------------------------------- what is answered -------------------------------

fn shown(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// A size for programs, and for people.
fn sized(mut of: Value, bytes: u64) -> Value {
    of["bytes"] = bytes.into();
    of["size"] = human_size(bytes).into();
    of
}

/// As many of `all` as have room, and whether one was left.
fn list<T>(
    all: impl IntoIterator<Item = T>,
    most: usize,
    one: impl Fn(T) -> Value,
) -> (Vec<Value>, bool) {
    let (mut out, mut room) = (Vec::new(), LIST_BYTES);
    for item in all {
        if out.len() == most {
            return (out, true);
        }
        let value = one(item);
        let long = value.to_string().len();
        if long > room && !out.is_empty() {
            return (out, true);
        }
        room = room.saturating_sub(long);
        out.push(value);
    }
    (out, false)
}

/// Put a page of `all` into `of`, and where the next one begins.
fn page<T>(
    of: &mut Value,
    name: &str,
    all: impl IntoIterator<Item = T>,
    (offset, limit): (usize, usize),
    one: impl Fn(T) -> Value,
) {
    let (items, more) = list(all.into_iter().skip(offset), limit, one);
    if more {
        of["next_offset"] = (offset + items.len()).into();
    }
    of[name] = items.into();
}

/// What was left out by intent.
fn say_left_out(of: &mut Value, not_entered: &[NotEntered], ignored: Option<&LeftOut>) {
    if !not_entered.is_empty() {
        let one = |n: &NotEntered| json!({"path": shown(&n.path), "why": n.reason.to_string()});
        let (first, _) = list(not_entered, BESIDE, one);
        of["not_entered"] = json!({"count": not_entered.len(), "first": first});
    }
    if let Some(i) = ignored {
        of["left_out_by_ignore_list"] =
            json!({"folders": i.folders, "files": i.files, "like": shown(&i.like)});
    }
}

fn report(job: &str, tree: &ScanTree, path: &Path, limit: usize) -> Answer {
    let r = tree.report(path, limit).ok_or_else(|| {
        let (path, root) = (shown(path), shown(tree.root()));
        format!("there is no folder {path:?} in the scan of {root:?}")
    })?;
    let mut out = json!({
        "job": job,
        "state": "done",
        "folder": shown(&r.root),
        "files": r.total_files,
        "folders": r.total_dirs,
        "files_directly_in_it": sized(json!({"files": r.root_files_count}), r.root_files_size),
        "read_by": if tree.engine() == "mft" { "file table" } else { "folders" },
    });
    out = sized(out, r.total_size);
    let folder = |d: &diskghost_core::DirSize| {
        let mut one = sized(
            json!({"path": shown(&d.path), "files": d.file_count}),
            d.size,
        );
        if !d.complete {
            one["at_least"] = true.into();
        }
        if let Some(why) = &d.not_measured {
            one["not_read"] = why.to_string().into();
        }
        one
    };
    let file = |f: &diskghost_core::FileEntry| {
        let mut one = sized(json!({"path": shown(&f.path)}), f.size);
        if !f.counted {
            one["other_name_of_a_file_counted_elsewhere"] = true.into();
        }
        one
    };
    let (folders, more) = list(&r.children, limit, folder);
    out["largest_folders"] = folders.into();
    if more || r.children.len() == limit {
        out["perhaps_more_folders"] = "ask with a higher limit, or look into one of them".into();
    }
    out["largest_files"] = list(&r.top_files, limit, file).0.into();
    if r.skipped > 0 {
        out["could_not_be_read"] = r.skipped.into();
    }
    if !r.complete {
        out["complete"] = false.into();
    }
    if r.disk_total > 0 {
        out["drive"] = json!({
            "bytes": r.disk_total, "size": human_size(r.disk_total),
            "free_bytes": r.disk_free, "free": human_size(r.disk_free),
        });
    }
    say_left_out(&mut out, &r.not_entered, None);
    Ok(out)
}

fn found(r: &FindReport, at: (usize, usize)) -> Value {
    let mut out = json!({"files": r.files, "folders": r.dirs});
    out = sized(out, r.file_bytes);
    page(&mut out, "hits", &r.hits, at, |h| {
        let kind = if h.kind == Kind::Dir {
            "folder"
        } else {
            "file"
        };
        sized(json!({"path": shown(&h.path), "kind": kind}), h.size)
    });
    if r.not_listed > 0 && out.get("next_offset").is_none() {
        out["next_offset"] = r.hits.len().into();
    }
    if !r.links.is_empty() {
        let first = list(&r.links, BESIDE, |l| shown(l).into()).0;
        out["links"] = json!({"count": r.links.len(), "first": first});
    }
    say_left_out(&mut out, &r.not_entered, None);
    out
}

/// The files of a group, as many as have room.
fn files_of<T>(mut of: Value, all: &[T], one: impl Fn(&T) -> Value) -> Value {
    let named = list(all, FILES_OF_GROUP, one).0;
    if named.len() < all.len() {
        of["files_not_listed"] = (all.len() - named.len()).into();
    }
    of["files"] = named.into();
    of
}

fn equal(groups: &[DupGroup], beside: &Beside, at: (usize, usize)) -> Value {
    let frees: u64 = groups.iter().map(|g| g.wasted).sum();
    let mut out = json!({"groups_in_all": groups.len(), "copies_take_bytes": frees, "copies_take": human_size(frees)});
    page(&mut out, "groups", groups, at, |g| {
        let one = json!({"count": g.files.len(), "copies_take_bytes": g.wasted});
        files_of(sized(one, g.size), &g.files, |f| shown(f).into())
    });
    say_left_out(&mut out, &beside.not_entered, beside.ignored.as_ref());
    out
}

fn equal_on_all(e: &Everywhere, at: (usize, usize)) -> Value {
    let on = |path: &str, drive: u32, offline: bool| {
        let mut one = json!({"path": path});
        if let Some(name) = e.drives.get(drive as usize) {
            one["drive"] = name.as_str().into();
        }
        if offline {
            one["drive_is_not_there"] = true.into();
        }
        one
    };
    let mut out = json!({"groups_in_all": e.groups.len(), "drives": e.drives});
    page(&mut out, "groups", &e.groups, at, |g| {
        let one = json!({"count": g.files.len(), "a_plan_would_free_bytes": g.saves});
        files_of(sized(one, g.size), &g.files, |f| {
            on(&f.path, f.drive, f.offline)
        })
    });
    for (name, alike) in [
        ("likely_equal", &e.likely),
        ("only_the_same_size", &e.same_size),
    ] {
        if alike.groups > 0 {
            let first = list(&alike.listed, BESIDE, |a| {
                files_of(sized(json!({}), a.size), &a.files, |f| {
                    on(&f.path, f.drive, f.offline)
                })
            });
            out[name] = json!({"groups": alike.groups, "files": alike.files, "first": first.0});
        }
    }
    if !e.unreadable.is_empty() {
        out["could_not_be_read"] = e.unreadable.clone().into();
    }
    say_left_out(&mut out, &[], e.ignored.as_ref());
    out
}

fn proposed(p: &Proposal) -> Value {
    let s = &p.plan;
    let mut out = json!({
        "plan": s.id,
        "file": shown(&s.file),
        "groups": s.groups,
        "files_that_could_go": s.remove,
        "frees_up_to_bytes": s.saves,
        "frees_up_to": human_size(s.saves),
        "nothing_was_changed": true,
        "for_the_user": "In the Diskghost app, \"Open a plan…\" opens this file. There each file can be switched on or off, and only there, by the user, is it carried out.",
    });
    if p.small {
        out["for_the_user_too"] = "The app shows files from 1 MB on at first: with 0 in the field \"from … MB\" the smaller ones of this plan are seen too.".into();
    }
    let names = |files: &[diskghost_core::PlanFile]| {
        list(files, FILES_OF_GROUP, |f| f.place.shown.as_str().into()).0
    };
    let (first, _) = list(&p.first, p.first.len(), |g| {
        let mut one = sized(
            json!({"stay": names(&g.keep), "could_go": names(&g.remove)}),
            g.size,
        );
        let left = (g.keep.len() + g.remove.len()).saturating_sub(2 * FILES_OF_GROUP);
        if left > 0 {
            one["at_least_not_listed"] = left.into();
        }
        one
    });
    out["first_groups"] = first.into();
    if s.other_drive > 0 {
        out["copies_on_another_drive_that_stay"] = s.other_drive.into();
    }
    if s.skipped > 0 {
        out["could_not_be_read"] = s.skipped.into();
    }
    say_left_out(&mut out, &s.not_entered, s.ignored.as_ref());
    out
}

fn outcome(job: &Job<Outcome>, done: &Outcome, at: (usize, usize)) -> Answer {
    let mut out = match done {
        Outcome::Scan(tree) => return report(&job.id, tree, tree.root(), at.1),
        Outcome::Equal(groups, beside) => equal(groups, beside, at),
        Outcome::EqualEverywhere(all) => equal_on_all(all, at),
        Outcome::Plan(plan) => proposed(plan),
    };
    out["job"] = job.id.as_str().into();
    out["state"] = "done".into();
    Ok(out)
}

// ------------------------------- the tools -------------------------------

/// Search by the ignore list of the user, as the app and the command line do.
fn ignore_list() -> Result<IgnoreList, String> {
    data_dir().map_or_else(
        || Ok(IgnoreList::default()),
        |d| IgnoreList::load(&d).map_err(|e| e.to_string()),
    )
}

fn data() -> Result<PathBuf, String> {
    data_dir().ok_or_else(|| "no folder for Diskghost's data is known on this computer".into())
}

fn options(exclude: Vec<String>) -> Options {
    Options {
        exclude,
        mft_where_it_pays: true,
        ..Options::default()
    }
}

/// A plan's file: a new one each time, by the time and a number.
fn propose(
    data: &Path,
    roots: &[PathBuf],
    opts: &PlanOptions,
    p: &Progress,
) -> Result<Proposal, String> {
    let dir = data.join("proposals");
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let now = now.unwrap_or_default();
    let day = format_timestamp(now.as_secs()).replace(':', "-");
    let name = format!("proposal {day} {:09}.jsonl", now.subsec_nanos());
    // It never writes over a file that is there.
    let plan = write_plan(roots, &dir.join(name), opts, p, None).map_err(|e| e.to_string())?;
    let mut read = Plan::open(&plan.file).map_err(|e| e.to_string())?;
    let mut first = Vec::new();
    while first.len() < 10 {
        match read.next_group().map_err(|e| e.to_string())? {
            Some(group) => first.push(group),
            None => break,
        }
    }
    let small = opts.min_size < APP_SHOWS_FROM;
    Ok(Proposal { plan, first, small })
}

impl Tools {
    pub fn new() -> Tools {
        Tools { jobs: Jobs::new() }
    }

    pub fn call(&self, tool: &Tool, all: &Map<String, Value>, call: &Call) -> Answer {
        (tool.run)(self, &Args::new(tool, all)?, call)
    }

    #[cfg(test)]
    pub fn jobs_for_test(&self) -> &Jobs<Outcome> {
        &self.jobs
    }

    #[cfg(test)]
    pub fn start_for_test(
        &self,
        work: impl FnOnce(&Progress) -> Result<Outcome, String> + Send + 'static,
    ) -> Arc<Job<Outcome>> {
        self.jobs.start("for a test".into(), work).unwrap()
    }

    pub fn stop(&self, most: Duration) {
        self.jobs.stop_all(most);
    }

    /// Wait for the job, and tell how far it is meanwhile. What came of it, or nothing
    /// where it still runs.
    fn wait(
        &self,
        job: &Job<Outcome>,
        most: Duration,
        call: &Call,
    ) -> Option<Result<Arc<Outcome>, String>> {
        const STEP: Duration = Duration::from_millis(200);
        let (began, mut told) = (Instant::now(), Instant::now());
        loop {
            if let Some(done) = job.result() {
                return Some(done);
            }
            let left = most.saturating_sub(began.elapsed());
            if left.is_zero() || call.cancelled() {
                return None;
            }
            job.wait(left.min(STEP));
            if told.elapsed() >= Duration::from_secs(1) {
                told = Instant::now();
                call.tell(&job.doing());
            }
        }
    }

    /// Start a job and wait for it. Cancelled meanwhile, the job stops too: nobody was
    /// told its name.
    fn begin(
        &self,
        what: String,
        most: Duration,
        call: &Call,
        work: impl FnOnce(&Progress) -> Result<Outcome, String> + Send + 'static,
        then: impl FnOnce(&Job<Outcome>, &Outcome) -> Answer,
    ) -> Answer {
        let job = self.jobs.start(what, work)?;
        let done = self.wait(&job, most, call);
        if call.cancelled() {
            job.progress.cancel();
        }
        match done {
            Some(done) => then(&job, &*done?),
            None => Ok(still(&job)),
        }
    }

    fn list_drives(&self, _: &Args, _: &Call) -> Answer {
        let drives = list(mounted_drives(), 200, |d| {
            json!({
                "path": d.path, "label": d.label, "file_system": d.fs, "kind": d.kind,
                "bytes": d.total, "size": human_size(d.total),
                "free_bytes": d.free, "free": human_size(d.free),
            })
        });
        let remembered = data_dir()
            .map(|d| remembered_drives(&d))
            .unwrap_or_default();
        let remembered = list(&remembered, 200, |d| {
            let folders = list(
                &d.folders,
                BESIDE,
                |f| json!({"path": f.path, "scanned": format_timestamp(f.read)}),
            );
            let mut one = json!({
                "name": d.name(),
                "there_now": d.state == DriveState::Online,
                "last_seen": format_timestamp(d.last_seen),
                "files": d.files,
                "folders_scanned": folders.0,
            });
            if let Some(u) = &d.unreadable {
                one["cannot_be_read"] = u.why.as_str().into();
            }
            one
        });
        Ok(json!({"drives": drives.0, "remembered_from_scans": remembered.0}))
    }

    fn scan_folder(&self, args: &Args, call: &Call) -> Answer {
        let root = folder(args.text("path")?.unwrap_or_default())?;
        let (limit, most) = (args.number("limit")? as usize, args.wait()?);
        let opts = options(args.exclude()?);
        self.begin(
            format!("scan of {}", shown(&root)),
            most,
            call,
            move |p| Ok(Outcome::Scan(ScanTree::build(&root, &opts, p))),
            |job, done| outcome(job, done, (0, limit)),
        )
    }

    /// The scan that a job made.
    fn scanned(&self, id: &str) -> Result<Arc<Outcome>, String> {
        let job = self.jobs.get(id)?;
        let done = job.result().ok_or_else(|| {
            format!(
                "{id} still runs ({}): ask for it with job_result first",
                job.doing()
            )
        })??;
        match &*done {
            Outcome::Scan(_) => Ok(done),
            _ => Err(format!("{id} is no scan")),
        }
    }

    fn look_into_folder(&self, args: &Args, _: &Call) -> Answer {
        let id = args.text("job")?.unwrap_or_default();
        let limit = args.number("limit")? as usize;
        let done = self.scanned(id)?;
        let Outcome::Scan(tree) = &*done else {
            return Err(format!("{id} is no scan"));
        };
        let Some(path) = args.text("path")? else {
            return report(id, tree, tree.root(), limit);
        };
        match &tree.folders_shown_as(Path::new(path))[..] {
            [] => report(id, tree, Path::new(path), limit),
            [one] => report(id, tree, one, limit),
            _ => Err(looks_the_same(path)),
        }
    }

    fn find_files(&self, args: &Args, call: &Call) -> Answer {
        let (path, job) = (args.text("path")?, args.text("job")?);
        let everywhere = args.yes("everywhere")?;
        let (offset, limit) = (
            args.number("offset")? as usize,
            args.number("limit")? as usize,
        );
        let query = Query {
            pattern: args.text("pattern")?.unwrap_or_default().into(),
            only: args.text("only")?.map(|o| match o {
                "files" => Kind::File,
                _ => Kind::Dir,
            }),
            min_size: args.number("min_bytes")?,
            exclude: args.exclude()?,
            top: offset.saturating_add(limit),
            ..Query::default()
        };
        query.check().map_err(|e| e.to_string())?;
        let on_all = query.clone();
        let search = move |id: &str, done: &Outcome| {
            let Outcome::Scan(tree) = done else {
                return Err(format!("{id} is no scan"));
            };
            let report = tree.find_names(&query).map_err(|e| e.to_string())?;
            let mut out = found(&report, (offset, limit));
            out["job"] = id.into();
            out["searched"] = shown(tree.root()).into();
            Ok(out)
        };
        match (path, job, everywhere) {
            (Some(path), None, false) => {
                let (root, opts) = (folder(path)?, options(Vec::new()));
                let what = format!("scan of {}", shown(&root));
                let work = move |p: &Progress| Ok(Outcome::Scan(ScanTree::build(&root, &opts, p)));
                let mut out = self.begin(what, args.wait()?, call, work, |job, done| {
                    search(&job.id, done)
                })?;
                if out["state"] == "running" {
                    out["next"] = "once job_result says it is done, ask find_files again with this job in place of the path".into();
                }
                Ok(out)
            }
            (None, Some(id), false) => search(id, &*self.scanned(id)?),
            (None, None, true) => {
                let all = find_everywhere(&data()?, &on_all, &call.progress);
                let all = all.map_err(|e| e.to_string())?;
                let mut out = json!({"files": all.files, "folders": all.dirs});
                out = sized(out, all.file_bytes);
                page(&mut out, "hits", &all.hits, (offset, limit), |h| {
                    let kind = if h.hit.kind == Kind::Dir {
                        "folder"
                    } else {
                        "file"
                    };
                    let drive = all.drives.iter().find(|d| d.id == h.drive);
                    let mut one = json!({"path": shown(&h.hit.path), "kind": kind, "drive": drive.map(|d| d.name())});
                    if h.offline {
                        one["drive_is_not_there"] = true.into();
                    }
                    sized(one, h.hit.size)
                });
                if all.not_listed > 0 && out.get("next_offset").is_none() {
                    out["next_offset"] = all.hits.len().into();
                }
                out["searched"] = all.drives.iter().map(|d| d.name()).collect();
                if !all.unreadable.is_empty() {
                    out["could_not_be_read"] = all.unreadable.into();
                }
                Ok(out)
            }
            _ => Err("give exactly one of path, job and everywhere".into()),
        }
    }

    fn find_duplicates(&self, args: &Args, call: &Call) -> Answer {
        let min_size = args.number("min_bytes")?;
        let (limit, most) = (args.number("limit")? as usize, args.wait()?);
        let opts = Options {
            ignore: ignore_list()?,
            ..options(args.exclude()?)
        };
        let then = |job: &Job<Outcome>, done: &Outcome| outcome(job, done, (0, limit));
        match (args.text("path")?, args.yes("everywhere")?) {
            (Some(path), false) => {
                let root = folder(path)?;
                let what = format!("equal files in {}", shown(&root));
                let work = move |p: &Progress| {
                    let groups = find_duplicates_with_progress(&root, min_size, &opts, p);
                    let beside = Beside {
                        not_entered: p.not_entered(),
                        ignored: p.ignored(),
                    };
                    Ok(Outcome::Equal(groups, beside))
                };
                self.begin(what, most, call, work, then)
            }
            (None, true) => {
                let data = data()?;
                let opts = PlanOptions {
                    min_size,
                    walk: opts,
                    ..PlanOptions::default()
                };
                let work = move |p: &Progress| {
                    // What the app has read before is used, and nothing written to it.
                    let hashes = HashCache::load(&data.join("hashes.bin"));
                    let all = equal_everywhere(&data, &opts, p, &hashes);
                    let (groups, found) = all.map_err(|e| e.to_string())?;
                    Ok(Outcome::EqualEverywhere(Box::new(Everywhere {
                        groups,
                        likely: found.likely,
                        same_size: found.same_size,
                        drives: found.drives.iter().map(|d| d.name()).collect(),
                        unreadable: found.unreadable,
                        ignored: found.plan.ignored,
                    })))
                };
                let what = "equal files on all remembered drives".into();
                self.begin(what, most, call, work, then)
            }
            _ => Err("give either path or everywhere".into()),
        }
    }

    fn propose_cleanup(&self, args: &Args, call: &Call) -> Answer {
        let folders = |name| -> Result<Vec<PathBuf>, String> {
            args.texts(name)?.into_iter().map(folder).collect()
        };
        let roots = folders("paths")?;
        if roots.is_empty() {
            return Err("paths names at least one folder".into());
        }
        let opts = PlanOptions {
            min_size: args.number("min_bytes")?,
            keep: match args.text("keep")? {
                Some("shortest") => Keep::Shortest,
                Some("oldest") => Keep::Oldest,
                Some("newest") => Keep::Newest,
                _ => Keep::Original,
            },
            keep_in: folders("keep_in")?,
            across_drives: args.yes("across_drives")?,
            walk: Options {
                ignore: ignore_list()?,
                ..options(args.exclude()?)
            },
            ..PlanOptions::default()
        };
        let (data, most) = (data()?, args.wait()?);
        let named: Vec<_> = roots.iter().map(|r| shown(r)).collect();
        let work = move |p: &Progress| {
            let done = propose(&data, &roots, &opts, p)?;
            Ok(Outcome::Plan(Box::new(done)))
        };
        let what = format!("proposal for {}", named.join(", "));
        self.begin(what, most, call, work, |job, done| {
            outcome(job, done, (0, 20))
        })
    }

    fn job_result(&self, args: &Args, call: &Call) -> Answer {
        let job = self.jobs.get(args.text("job")?.unwrap_or_default())?;
        let at = (
            args.number("offset")? as usize,
            args.number("limit")? as usize,
        );
        match self.wait(&job, args.wait()?, call) {
            Some(done) => outcome(&job, &*done?, at),
            None => Ok(still(&job)),
        }
    }

    fn list_jobs(&self, _: &Args, _: &Call) -> Answer {
        let all: Vec<_> = self.jobs.list().iter().map(|j| j.view()).collect();
        Ok(json!({"jobs": all}))
    }

    fn cancel_job(&self, args: &Args, _: &Call) -> Answer {
        let job = self.jobs.get(args.text("job")?.unwrap_or_default())?;
        job.progress.cancel();
        job.wait(Duration::from_secs(5));
        Ok(job.view())
    }
}

/// A job that is not done yet, and what to do about it.
fn still(job: &Job<Outcome>) -> Value {
    let mut out = job.view();
    out["next"] = "ask for it with job_result; cancel_job stops it".into();
    out
}
