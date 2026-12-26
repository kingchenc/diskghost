//! `diskghost plan`: what stays, what goes, and how much that saves.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, ValueEnum};
use diskghost_core::{
    human_size, write_plan, HashCache, Keep, Options, PlanOptions, PlanSummary, HASH_SAVE_INTERVAL,
};
use serde::Serialize;

use crate::{check_globs, print_not_entered, with_progress};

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
    #[arg(long, value_enum, default_value_t = KeepArg::Shortest)]
    keep: KeepArg,
    /// Copies in this folder stay, all of them (repeatable: the first folder that
    /// has any copy counts). Where none has one, --keep says which stays.
    #[arg(long, value_name = "DIR")]
    keep_in: Vec<PathBuf>,
    /// Glob(s) to exclude (repeatable), matched on path/component/name.
    #[arg(long)]
    exclude: Vec<String>,
    /// Threads listing directories, or files read at once on a hard disk.
    #[arg(long)]
    threads: Option<usize>,
    /// Read the NTFS Master File Table instead of listing directories (Windows,
    /// administrator console).
    #[arg(long)]
    mft: bool,
    /// Go into network drives below the folders too.
    #[arg(long)]
    network: bool,
    /// Stay on the file system of each folder, as `du -x`.
    #[arg(short = 'x', long, conflicts_with = "network")]
    one_file_system: bool,
    /// Keep file hashes in this file between runs, as `dupes --cache` does.
    #[arg(long, value_name = "FILE")]
    cache: Option<PathBuf>,
}

#[derive(Clone, Copy, ValueEnum)]
enum KeepArg {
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
            KeepArg::Shortest => Keep::Shortest,
            KeepArg::Oldest => Keep::Oldest,
            KeepArg::Newest => Keep::Newest,
        }
    }
}

/// Print `what` as JSON.
fn print_json(what: &impl Serialize) {
    match serde_json::to_string_pretty(what) {
        Ok(text) => println!("{text}"),
        Err(e) => eprintln!("error: {e}"),
    }
}

pub fn plan(args: PlanArgs, json: bool) -> ExitCode {
    if !check_globs(&args.exclude) {
        return ExitCode::FAILURE;
    }
    let opts = PlanOptions {
        min_size: args.min_mb.saturating_mul(1024 * 1024),
        keep: args.keep.into(),
        keep_in: args.keep_in,
        walk: Options {
            exclude: args.exclude,
            threads: args.threads,
            mft: args.mft,
            network: args.network,
            one_file_system: args.one_file_system,
            ..Options::default()
        },
    };
    let hashes = args.cache.as_deref().map(HashCache::load);
    let done = with_progress(|p| {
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
    match done {
        Ok(sum) if json => print_json(&sum),
        Ok(sum) => print_plan(&sum),
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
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
            "  {} copies are on another drive than the file that stays: listed, and they stay",
            s.other_drive
        );
    }
    if s.skipped > 0 {
        println!("  skipped: {} unreadable entries (permissions?)", s.skipped);
    }
    print_not_entered(&s.not_entered);
    println!("  programs and games are left out; nothing was changed");
}
