//! `diskghost plan`, `apply`, `undo` and `held`: what stays and what goes, putting
//! that aside, bringing it back, and deleting it for good.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Subcommand, ValueEnum};
use diskghost_core::{
    apply_plan, data_dir, empty_held, format_timestamp, held_plans, human_size, write_plan,
    ApplyReport, EmptyReport, HashCache, HeldPlan, HeldState, HoldOptions, Keep, Kept, Left,
    Options, PlanError, PlanOptions, PlanSummary, UndoReport, HASH_SAVE_INTERVAL,
};
use serde::Serialize;

use crate::{check_globs, drives, ignore, print_not_entered, with_progress};

#[derive(Args)]
pub struct PlanArgs {
    /// The folders to search, all of them for one plan.
    #[arg(required = true, value_name = "FOLDER")]
    roots: Vec<PathBuf>,
    /// Write the plan to this file, which must not be there yet: one JSON object
    /// a line, the largest saving first, readable while it is written.
    #[arg(short, long, value_name = "FILE")]
    output: PathBuf,
    /// Ignore files smaller than this many megabytes.
    #[arg(long, default_value_t = 1)]
    min_mb: u64,
    /// Which copy of a file stays.
    #[arg(long, value_enum, default_value_t = KeepArg::Original)]
    keep: KeepArg,
    /// Copies in this folder stay, all of them (repeatable: the first folder that
    /// has any copy counts). Where none has one, --keep says which stays.
    #[arg(long, value_name = "DIR")]
    keep_in: Vec<PathBuf>,
    /// Take away copies on other drives than the file that stays too. They may be
    /// your backup: without this they are listed, and stay.
    #[arg(long)]
    across_drives: bool,
    /// Glob(s) to exclude (repeatable), matched on path/component/name.
    #[arg(long)]
    exclude: Vec<String>,
    /// Threads listing directories, or files read at once on a hard disk.
    #[arg(long)]
    threads: Option<usize>,
    /// Read the NTFS Master File Table instead of listing directories (Windows,
    /// administrator console, which does it by itself for a whole drive or a large
    /// part of one).
    #[arg(long)]
    mft: bool,
    /// Always list the directories.
    #[arg(long, conflicts_with = "mft")]
    no_mft: bool,
    /// Go into network drives below the folders too.
    #[arg(long)]
    network: bool,
    /// Stay on the file system of each folder, as `du -x`.
    #[arg(short = 'x', long, conflicts_with = "network")]
    one_file_system: bool,
    /// Keep file hashes in this file between runs, as `dupes --cache` does.
    #[arg(long, value_name = "FILE")]
    cache: Option<PathBuf>,
    /// Remember the files of these drives and what was read of them, for searches with
    /// --everywhere (see `diskghost drives`).
    #[arg(long)]
    remember: bool,
    /// Plan what is on your ignore list too, this time (see `diskghost ignore`).
    /// `diskghost apply` leaves it alone unless it is told the same.
    #[arg(long)]
    no_ignore: bool,
}

#[derive(Clone, Copy, ValueEnum)]
enum KeepArg {
    /// The likely original: not one in your Downloads folder, nor one named as a copy
    /// of another ("a (1).jpg" beside "a.jpg"), then the one with the shortest path.
    Original,
    /// The one with the shortest path.
    Shortest,
    /// The one changed longest ago.
    Oldest,
    /// The one changed last.
    Newest,
}

impl From<KeepArg> for Keep {
    fn from(k: KeepArg) -> Keep {
        match k {
            KeepArg::Original => Keep::Original,
            KeepArg::Shortest => Keep::Shortest,
            KeepArg::Oldest => Keep::Oldest,
            KeepArg::Newest => Keep::Newest,
        }
    }
}

/// Print `what` as JSON.
pub fn print_json(what: &impl Serialize) {
    match serde_json::to_string_pretty(what) {
        Ok(text) => println!("{text}"),
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    }
}

pub fn plan(args: PlanArgs, json: bool) -> ExitCode {
    if !check_globs(&args.exclude) {
        return ExitCode::FAILURE;
    }
    let Some(ignore) = ignore::list(args.no_ignore) else {
        return ExitCode::FAILURE;
    };
    let opts = PlanOptions {
        min_size: args.min_mb.saturating_mul(1024 * 1024),
        keep: args.keep.into(),
        keep_in: args.keep_in,
        downloads: None,
        across_drives: args.across_drives,
        walk: Options {
            exclude: args.exclude,
            ignore,
            threads: args.threads,
            mft: args.mft,
            mft_where_it_pays: !args.no_mft,
            network: args.network,
            one_file_system: args.one_file_system,
            ..Options::default()
        },
    };
    let hashes = args.cache.as_deref().map(HashCache::load);
    let mut recorded = None;
    let done = with_progress(|p| {
        if args.remember {
            p.record();
            recorded = Some(p.clone());
        }
        let write = || write_plan(&args.roots, &args.output, &opts, p, hashes.as_ref());
        match (&hashes, &args.cache) {
            (Some(h), Some(file)) => h.saving_while(file, HASH_SAVE_INTERVAL, write),
            _ => write(),
        }
    });
    if let (Some(h), Some(file)) = (&hashes, &args.cache) {
        if let Err(e) = h.save_if_changed(file) {
            eprintln!("warning: cannot save hash cache: {e}");
        }
    }
    let done = done.and_then(|sum| {
        let kept = recorded.map(|p| drives::keep(&p, hashes.as_ref()));
        Ok((sum, kept.transpose()?.unwrap_or_default()))
    });
    match done {
        Ok((plan, remembered)) if json => print_json(&PlanOutput { plan, remembered }),
        Ok((sum, remembered)) => {
            print_plan(&sum);
            drives::print_kept(&remembered);
        }
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

#[derive(Serialize)]
struct PlanOutput {
    #[serde(flatten)]
    plan: PlanSummary,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    remembered: Vec<Kept>,
}

fn print_plan(s: &PlanSummary) {
    println!("Plan {} in {}", s.id, s.file.display());
    println!(
        "  {} group(s) of equal files: {} file(s) can go, which frees up to {}",
        s.groups,
        s.remove,
        human_size(s.saves)
    );
    if s.other_drive > 0 {
        println!(
            "  {} file(s) on another drive than the file that stays: listed, and left there \
             (--across-drives takes them too)",
            s.other_drive
        );
    }
    if s.skipped > 0 {
        println!("  skipped: {} unreadable entries (permissions?)", s.skipped);
    }
    print_not_entered(&s.not_entered);
    ignore::print_left_out(s.ignored.as_ref());
    println!("  nothing was changed: `diskghost apply` carries it out");
}

#[derive(Args)]
pub struct ApplyArgs {
    /// A plan written by `diskghost plan`.
    plan: PathBuf,
    /// Actually move the copies (default: dry-run).
    #[arg(long)]
    apply: bool,
    /// Make the holding folder in this one, which has to be on the drive of the
    /// copies (default: the topmost folder of the drive that can be written to).
    #[arg(long, value_name = "DIR")]
    held_in: Option<PathBuf>,
    /// Move copies that are on your ignore list too, this time (see `diskghost
    /// ignore`).
    #[arg(long)]
    no_ignore: bool,
}

#[derive(Args)]
pub struct UndoArgs {
    /// Which plan: its id, its file or its holding folder. Not needed where only
    /// one is held (`diskghost held` lists them).
    plan: Option<String>,
    /// Only this file, or everything below this folder, by its old place.
    #[arg(long, value_name = "PATH")]
    file: Option<PathBuf>,
}

#[derive(Args)]
pub struct HeldArgs {
    #[command(subcommand)]
    what: Option<HeldCommand>,
}

#[derive(Subcommand)]
enum HeldCommand {
    /// Delete held copies for good, which frees their space. Each is read whole and
    /// deleted only where it is equal to the file that stayed. Dry-run by default.
    Empty {
        /// Which plan: its id, its file or its holding folder (default: all).
        plan: Option<String>,
        /// Actually delete (default: dry-run). This cannot be undone.
        #[arg(long)]
        apply: bool,
    },
}

/// The folder that remembers where the holding folders are.
pub fn data() -> Result<PathBuf, PlanError> {
    data_dir().ok_or_else(|| {
        PlanError::new("no folder for the program's data is known: set DISKGHOST_DATA to one")
    })
}

/// Print what came of it, as JSON or in words. A file left as it was is a failure,
/// as with the other commands, and so is a damaged journal.
fn say<T: Serialize>(
    done: Result<T, PlanError>,
    json: bool,
    words: impl FnOnce(&T),
    left: impl Fn(&T) -> &[Left],
    damaged: impl Fn(&T) -> &[String],
) -> ExitCode {
    let done = match done {
        Ok(done) => done,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };
    if json {
        print_json(&done);
    } else {
        for l in left(&done) {
            eprintln!("  ! {}: {}", l.path, l.why);
        }
        words(&done);
    }
    if left(&done).is_empty() && damaged(&done).is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

pub fn apply(args: ApplyArgs, json: bool) -> ExitCode {
    let Some(ignore) = ignore::list(args.no_ignore) else {
        return ExitCode::FAILURE;
    };
    let done = data().and_then(|data| {
        let opts = HoldOptions {
            data,
            held_in: args.held_in,
            ignore,
            dry_run: !args.apply,
        };
        with_progress(|p| apply_plan(&args.plan, &opts, p))
    });
    say(done, json, print_apply, |r| &r.left, |r| &r.damaged)
}

/// Said of a holding folder whose journal is damaged.
const DAMAGED: &str =
    "is damaged or lost: files in there that it does not know are named, and stay";

fn print_damaged(folders: &[String]) {
    for folder in folders {
        println!("  the journal in {folder} {DAMAGED}");
    }
}

fn print_apply(r: &ApplyReport) {
    let space = human_size(r.bytes);
    if r.dry_run {
        println!(
            "DRY-RUN: {} file(s), {space}, would move into a holding folder on their own drive",
            r.moved
        );
    } else if r.held.is_empty() {
        println!("Nothing was moved.");
    } else {
        println!("{} file(s), {space}, moved into a holding folder:", r.moved);
        for dir in &r.held {
            println!("  {dir}");
        }
    }
    if r.before > 0 {
        println!("  {} more are in there from a run before", r.before);
    }
    if !r.left.is_empty() {
        println!("  {} file(s) left as they are", r.left.len());
    }
    print_damaged(&r.damaged);
    if r.dry_run {
        println!("  pass --apply to actually move them");
    } else if !r.held.is_empty() {
        println!("  Nothing is deleted, and no space is free yet: that comes with");
        println!("  `diskghost held empty`. `diskghost undo` brings everything back.");
    }
}

pub fn undo(args: UndoArgs, json: bool) -> ExitCode {
    let done = data().and_then(|data| {
        with_progress(|p| {
            let (plan, file) = (args.plan.as_deref(), args.file.as_deref());
            diskghost_core::undo(plan, file, &data, p)
        })
    });
    let words = |r: &UndoReport| {
        println!("{} file(s) of plan {} are back", r.returned, r.plan);
        if !r.left.is_empty() {
            println!("  {} file(s) stay in the holding folder", r.left.len());
        }
        print_damaged(&r.damaged);
    };
    say(done, json, words, |r| &r.left, |r| &r.damaged)
}

pub fn held(args: HeldArgs, json: bool) -> ExitCode {
    match args.what {
        None => {
            let all = match data() {
                Ok(data) => held_plans(&data),
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            if json {
                print_json(&all);
            } else {
                print_held(&all);
            }
            if all.iter().all(|h| !h.damaged && h.unknown.is_empty()) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Some(HeldCommand::Empty { plan, apply }) => {
            let done = data()
                .and_then(|data| with_progress(|p| empty_held(plan.as_deref(), &data, !apply, p)));
            say(done, json, print_empty, |r| &r.left, |r| &r.damaged)
        }
    }
}

fn print_held(all: &[HeldPlan]) {
    if all.is_empty() {
        println!("Nothing is held.");
        return;
    }
    for h in all {
        println!("Plan {}, carried out {}", h.plan, format_timestamp(h.made));
        match h.state {
            HeldState::Here => println!(
                "  {} file(s), {}, wait in {}",
                h.files,
                human_size(h.bytes),
                h.folder
            ),
            HeldState::DriveAway => println!("  its drive is not there; it was {}", h.folder),
            HeldState::Gone => println!("  its holding folder is gone: {}", h.folder),
            HeldState::Unreadable => println!(
                "  its holding folder cannot be read, or is somebody else's: {}",
                h.folder
            ),
        }
        if h.damaged {
            println!("  its journal {DAMAGED}");
        }
        for u in &h.unknown {
            println!("  ! {}: {}", u.path, u.why);
        }
    }
    println!("`diskghost undo` brings files back, `diskghost held empty` deletes them for good.");
}

fn print_empty(r: &EmptyReport) {
    let what = format!("{} file(s), {}", r.deleted, human_size(r.bytes));
    if r.dry_run {
        println!("DRY-RUN: {what}, would be deleted for good, each only where it is equal to the file that stayed");
        println!("  pass --apply to actually delete them; that cannot be undone");
    } else {
        println!("{what}, deleted for good");
    }
    if !r.left.is_empty() {
        println!("  {} left", r.left.len());
    }
    print_damaged(&r.damaged);
}
