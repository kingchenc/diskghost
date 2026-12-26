//! `diskghost drives`, `--remember`, and the searches with `--everywhere`: over all
//! drives that are remembered, also those that are not there.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Subcommand};
use diskghost_core::{
    find_duplicates_everywhere, find_everywhere, forget_drive, format_timestamp, human_size,
    remember, remembered_drives, Alikes, Drive, DriveState, DuplicatesEverywhere, FoundEverywhere,
    HashCache, Kept, LeftOut, Plan, PlanError, PlanOptions, Progress, Query, HASH_SAVE_INTERVAL,
};
use serde::Serialize;

use crate::cleanup::{data, print_json};
use crate::{hit_line, ignore, with_progress};

#[derive(Args)]
pub struct DrivesArgs {
    #[command(subcommand)]
    what: Option<DrivesCommand>,
}

#[derive(Subcommand)]
enum DrivesCommand {
    /// Forget a drive: what is remembered of its files is deleted, the drive itself is
    /// not touched.
    Forget {
        /// The drive, by its number, its name or where it is mounted.
        drive: String,
    },
}

pub fn run(args: DrivesArgs, json: bool) -> ExitCode {
    let done = data().and_then(|data| match args.what {
        None => {
            let all = remembered_drives(&data);
            if json {
                print_json(&all);
            } else {
                print_drives(&all);
            }
            Ok(())
        }
        Some(DrivesCommand::Forget { drive }) => forget(&data, &drive, json),
    });
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn forget(data: &Path, which: &str, json: bool) -> Result<(), PlanError> {
    let all = remembered_drives(data);
    let bare = |at: &str| at.trim_end_matches(['/', '\\', ':']).to_lowercase();
    let named = |d: &&Drive| {
        // One of which nothing is known has no name to be called by.
        let label = !d.label.is_empty() && d.label.eq_ignore_ascii_case(which);
        d.id == which || label || (!d.at.is_empty() && bare(&d.at) == bare(which))
    };
    let mut found = all.iter().filter(named);
    let drive = match (found.next(), found.next()) {
        (Some(drive), None) => drive,
        (None, _) => return Err(PlanError::new(format!("no such drive: {which}"))),
        // Of two that were at one place, one can be meant that is not there.
        (Some(_), Some(_)) => {
            let why = format!("more than one drive is called {which}: name its number");
            return Err(PlanError::new(why));
        }
    };
    let bad = |e| PlanError::new(format!("cannot forget {}: {e}", drive.name()));
    forget_drive(data, &drive.id).map_err(bad)?;
    if json {
        print_json(drive);
    } else {
        println!("Forgotten: {}", drive.name());
    }
    Ok(())
}

fn state(d: &Drive) -> String {
    if d.at.is_empty() {
        return "which drive this is cannot be read".into();
    }
    match d.state {
        DriveState::Online => "is there".into(),
        DriveState::Offline => format!("not there, last seen {}", format_timestamp(d.last_seen)),
        DriveState::TwoAlike => "two drives with its number are there: taken for neither".into(),
    }
}

fn print_drives(all: &[Drive]) {
    if all.is_empty() {
        println!("No drive is remembered. `diskghost scan <folder> --remember` begins with one.");
        return;
    }
    for d in all {
        if d.at.is_empty() {
            println!("{}  {}", d.id, state(d));
        } else {
            println!("{}  {}", d.id, d.name());
            println!(
                "  {}; {} file(s), {} {}",
                state(d),
                d.files,
                human_size(d.size),
                d.fs
            );
        }
        if let Some(bad) = &d.unreadable {
            println!("  ! {}", bad.why);
            if bad.damaged {
                println!(
                    "    scan the drive again with --remember, or forget it: \
                     diskghost drives forget {}",
                    d.id
                );
            }
        }
        for f in &d.folders {
            println!("  read {}: {}", format_timestamp(f.read), f.path);
        }
    }
}

/// Keep what `progress` wrote down of the files, where that was asked for.
pub fn keep(progress: &Progress, hashes: Option<&HashCache>) -> Result<Vec<Kept>, PlanError> {
    remember(progress, &data()?, hashes)
}

/// Say what came of it.
pub fn print_kept(kept: &[Kept]) {
    for k in kept {
        match k.not {
            None => println!("  remembered: the files of {}", k.at),
            Some(why) => println!("  not remembered: {} ({why})", k.at),
        }
    }
}

// ------------------------------- find --everywhere -------------------------------

pub fn find(query: &Query, json: bool) -> ExitCode {
    let done = data().map_err(|e| e.to_string());
    let done = done.and_then(|data| {
        with_progress(|p| find_everywhere(&data, query, p)).map_err(|e| e.to_string())
    });
    let found = match done {
        Ok(found) => found,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };
    if json {
        print_json(&found);
    } else {
        print_found(&found);
    }
    if found.unreadable.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn print_found(r: &FoundEverywhere) {
    println!("In {} remembered drive(s)", r.drives.len());
    println!(
        "  found: {} file(s), {}, and {} folder(s)",
        r.files,
        human_size(r.file_bytes),
        r.dirs
    );
    print_unreadable(&r.drives);
    for d in &r.drives {
        println!("  {}: {}", d.name(), state(d));
    }
    if !r.hits.is_empty() {
        println!();
    }
    for h in &r.hits {
        let drive = r.drives.iter().find(|d| d.id == h.drive);
        println!("{}{}", hit_line(&h.hit), away(h.offline, drive));
    }
    if r.not_listed > 0 {
        println!("  … and {} more (--top lists more)", r.not_listed);
    }
}

/// What is said behind the path of a file whose drive is not there.
fn away(offline: bool, drive: Option<&Drive>) -> String {
    match drive.filter(|_| offline) {
        Some(d) if d.label.is_empty() => "  [not there]".into(),
        Some(d) => format!("  [not there: {}]", d.label),
        None => String::new(),
    }
}

fn print_unreadable(drives: &[Drive]) {
    for d in drives {
        let Some(bad) = &d.unreadable else { continue };
        let help = if bad.damaged {
            "; scan it again with --remember"
        } else {
            ""
        };
        eprintln!("  ! {}: {}{help}", d.name(), bad.why);
    }
}

// ------------------------------- dupes --everywhere -------------------------------

/// A file of a group.
#[derive(Serialize)]
pub struct FileOn {
    pub path: String,
    /// Which of `drives` it is on.
    pub drive: u32,
    pub offline: bool,
}

/// Files that are proven to be equal.
#[derive(Serialize)]
pub struct Equal {
    hash: String,
    pub size: u64,
    /// What comes free at most when a clean-up plan takes away what it can: copies on
    /// one drive, where one is there that stays.
    pub saves: u64,
    pub files: Vec<FileOn>,
}

#[derive(Serialize)]
struct Output<'a> {
    groups: Vec<Equal>,
    likely: &'a Alikes,
    same_size: &'a Alikes,
    drives: &'a [Drive],
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    unreadable: &'a [String],
    #[serde(skip_serializing_if = "Option::is_none")]
    ignored: Option<&'a LeftOut>,
}

pub struct Wanted {
    pub min_size: u64,
    pub walk: diskghost_core::Options,
    pub cache: Option<PathBuf>,
}

pub fn dupes(wanted: Wanted, json: bool) -> ExitCode {
    let done = data().and_then(|data| search(&data, wanted));
    let (groups, found) = match done {
        Ok(done) => done,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };
    if json {
        print_json(&Output {
            groups,
            likely: &found.likely,
            same_size: &found.same_size,
            drives: &found.drives,
            unreadable: &found.unreadable,
            ignored: found.plan.ignored.as_ref(),
        });
    } else {
        print_everywhere(&groups, &found);
    }
    if found.unreadable.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// A file that goes when this does.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn search(data: &Path, wanted: Wanted) -> Result<(Vec<Equal>, DuplicatesEverywhere), PlanError> {
    // What is read is kept from the first file on, by the same memory as the app's.
    let memory = wanted.cache.unwrap_or_else(|| data.join("hashes.bin"));
    let hashes = HashCache::load(&memory);
    let opts = PlanOptions {
        min_size: wanted.min_size,
        walk: wanted.walk,
        ..PlanOptions::default()
    };
    let found = with_progress(|p| {
        hashes.saving_while(&memory, HASH_SAVE_INTERVAL, || {
            equal_everywhere(data, &opts, p, &hashes)
        })
    });
    if let Err(e) = hashes.save_if_changed(&memory) {
        eprintln!("warning: cannot save hash cache: {e}");
    }
    found
}

/// The groups of equal files on all remembered drives, and what else the search says.
pub fn equal_everywhere(
    data: &Path,
    opts: &PlanOptions,
    progress: &Progress,
    hashes: &HashCache,
) -> Result<(Vec<Equal>, DuplicatesEverywhere), PlanError> {
    let dir = data.join("searches");
    let bad = |e: std::io::Error| PlanError::new(format!("{}: {e}", dir.display()));
    std::fs::create_dir_all(&dir).map_err(bad)?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let now = now.unwrap_or_default().as_nanos();
    let file = Scratch(dir.join(format!("{}-{now}.jsonl", std::process::id())));
    let found = find_duplicates_everywhere(data, &file.0, opts, progress, Some(hashes))?;
    let mut plan = Plan::open(&file.0)?;
    let mut groups = Vec::new();
    while let Some(g) = plan.next_group()? {
        let files = g.keep.into_iter().chain(g.remove);
        let mut files: Vec<FileOn> = files
            .map(|f| FileOn {
                offline: found
                    .drives
                    .get(f.place.volume as usize)
                    .is_none_or(|d| d.state != DriveState::Online),
                drive: f.place.volume,
                path: f.place.shown,
            })
            .collect();
        files.sort_by(|a, b| a.path.cmp(&b.path));
        groups.push(Equal {
            hash: g.hash,
            size: g.size,
            saves: g.saves,
            files,
        });
    }
    Ok((groups, found))
}

fn print_everywhere(groups: &[Equal], r: &DuplicatesEverywhere) {
    if r.drives.is_empty() {
        println!("No drive is remembered. `diskghost scan <folder> --remember` begins with one.");
        return;
    }
    let saves = groups.iter().map(|g| g.saves).sum();
    println!(
        "{} group(s) of equal files on {} remembered drive(s) — {} reclaimable:\n",
        groups.len(),
        r.drives.len(),
        human_size(saves)
    );
    let line = |path: &str, drive: u32, offline| {
        let drive = r.drives.get(drive as usize);
        println!("      {path}{}", away(offline, drive));
    };
    for g in groups {
        let (count, size) = (g.files.len(), human_size(g.size));
        println!("  {count} x {size} [{}]", &g.hash[..12]);
        for f in &g.files {
            line(&f.path, f.drive, f.offline);
        }
        println!();
    }
    for (all, what) in [
        (&r.likely, "likely equal: the same size and the same ends"),
        (&r.same_size, "of the same size, not compared"),
    ] {
        if all.groups == 0 {
            continue;
        }
        println!("{} group(s) {what}:\n", all.groups);
        for g in all.listed.iter().take(20) {
            println!("  {} x {}", g.files.len(), human_size(g.size));
            for f in &g.files {
                line(&f.path, f.drive, f.offline);
            }
            println!();
        }
        let more = all.groups.saturating_sub(20);
        if more > 0 {
            println!("  … and {more} more (--json lists more)\n");
        }
    }
    ignore::print_left_out(r.plan.ignored.as_ref());
    print_unreadable(&r.drives);
    for d in &r.drives {
        println!("  {}: {}", d.name(), state(d));
    }
    println!("  known from the last scan of each drive: newer files are not in it");
}
