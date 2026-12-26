//! Diskghost CLI — fast disk usage & duplicate finder.
//!
//! Human-readable by default; `--json` emits machine-readable output for
//! scripts and agents (headless use).

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use clap::{Args, Parser, Subcommand, ValueEnum};
use diskghost_core::{
    diff, du, find_duplicates_cached, format_timestamp, held_left_out, human_delta, human_size,
    phase, reclaim, remove_path, validate_globs, DiffReport, DuReport, DupGroup, FindReport,
    HashCache, HeldLeftOut, Hit, Kept, Kind, LeftOut, NotEntered, Options, Originals, Progress,
    Query, Reason, ReclaimAction, ReclaimReport, RemoveMode, RemoveReport, ScanReport, ScanTree,
    Seen, Snapshot, HASH_SAVE_INTERVAL,
};
use serde::Serialize;

mod cleanup;
mod drives;
mod ignore;
mod mcp;

/// Run `job` with a `Progress`, printing a live line to stderr while it works
/// (only when stderr is a terminal, so JSON/pipe output stays clean).
fn with_progress<T>(job: impl FnOnce(&Progress) -> T) -> T {
    let progress = Progress::default();
    if !std::io::stderr().is_terminal() {
        return job(&progress);
    }
    let done = Arc::new(AtomicBool::new(false));
    let (p, d) = (progress.clone(), done.clone());
    let handle = std::thread::spawn(move || {
        while !d.load(Ordering::Relaxed) {
            match p.phase() {
                phase::SAMPLE => eprint!(
                    "\r  comparing file ends… {} / {} files   ",
                    p.files(),
                    p.total_files()
                ),
                phase::HASH => eprint!(
                    "\r  hashing… {} / {} files, {} / {}   ",
                    p.files(),
                    p.total_files(),
                    human_size(p.bytes()),
                    human_size(p.total_bytes())
                ),
                phase::PLAN => eprint!(
                    "\r  comparing… {} / {} files, {} / {}   ",
                    p.files(),
                    p.total_files(),
                    human_size(p.bytes()),
                    human_size(p.total_bytes())
                ),
                phase::HELD => eprint!("\r  {} / {} files…   ", p.files(), p.total_files()),
                _ => eprint!(
                    "\r  working… {} files, {}   ",
                    p.files(),
                    human_size(p.bytes())
                ),
            }
            let _ = std::io::stderr().flush();
            std::thread::sleep(std::time::Duration::from_millis(120));
        }
    });
    let out = job(&progress);
    done.store(true, Ordering::Relaxed);
    let _ = handle.join();
    eprint!("\r\x1b[2K"); // clear the progress line
    let _ = std::io::stderr().flush();
    out
}

/// Refuse invalid exclude globs up front: skipping one would scan, or reclaim,
/// exactly what the caller meant to leave out.
fn check_globs(patterns: &[String]) -> bool {
    let bad = validate_globs(patterns);
    if !bad.is_empty() {
        eprintln!("error: invalid exclude glob(s): {}", bad.join(", "));
    }
    bad.is_empty()
}

#[derive(Parser)]
#[command(
    name = "diskghost",
    version,
    about = "Fast disk usage & duplicate finder 👻"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,

    /// Emit machine-readable JSON (for scripts / agents).
    #[arg(long, global = true)]
    json: bool,
}

#[derive(Subcommand)]
enum Command {
    /// Scan a directory: total size, biggest sub-folders and biggest files.
    Scan {
        /// Directory to scan.
        path: PathBuf,
        /// How many top entries to show.
        #[arg(long, default_value_t = 20)]
        top: usize,
        #[command(flatten)]
        walk: WalkArgs,
        /// Save the scan as a snapshot (every folder and file, compressed) for a
        /// later `--since` or `diff`. Needs the whole tree: not with --max-depth.
        #[arg(long, value_name = "FILE", conflicts_with = "max_depth")]
        save: Option<PathBuf>,
        /// Compare against a snapshot saved earlier: what grew, shrank,
        /// appeared or vanished since then. Not with --max-depth.
        #[arg(long, value_name = "FILE", conflicts_with = "max_depth")]
        since: Option<PathBuf>,
        /// Leave out what clean-up plans put aside (`.diskghost-held`), and say in
        /// a line how much that is.
        #[arg(long)]
        hide_held: bool,
        /// Remember the files of this drive, for `find --everywhere` and `dupes
        /// --everywhere`: also when it is not there (see `diskghost drives`).
        #[arg(long)]
        remember: bool,
    },
    /// Compare two snapshots saved with `scan --save`.
    Diff {
        /// The older snapshot.
        old: PathBuf,
        /// The newer snapshot.
        new: PathBuf,
        /// Compare at this sub-folder instead of the scanned root.
        #[arg(long, value_name = "DIR")]
        at: Option<PathBuf>,
        /// How many entries to show per list.
        #[arg(long, default_value_t = 20)]
        top: usize,
    },
    /// Find files and folders by name, on the disk, in a saved snapshot or on all
    /// drives that are remembered.
    Find {
        /// A part of the name, or a glob the whole name has to match
        /// (`*.iso`, `setup-?.exe`). With a separator in it (`src/*.rs`) it is
        /// held against the path. Upper and lower case never count.
        pattern: String,
        /// Directory to search.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Search a snapshot saved with `scan --save` instead of the disk.
        #[arg(
            long = "in",
            value_name = "FILE",
            conflicts_with_all = [
                "path", "max_depth", "follow_symlinks", "threads", "mft", "no_mft",
                "network", "one_file_system"
            ]
        )]
        snapshot: Option<PathBuf>,
        /// Search all drives that are remembered instead, also those that are not
        /// there. No drive is read (see `diskghost drives`).
        #[arg(
            long,
            conflicts_with_all = [
                "path", "snapshot", "max_depth", "follow_symlinks", "threads", "mft",
                "no_mft", "network", "one_file_system"
            ]
        )]
        everywhere: bool,
        /// With --in: only below this folder of the snapshot.
        #[arg(long, value_name = "DIR", requires = "snapshot")]
        at: Option<PathBuf>,
        /// The name has to end in the pattern, taken as it is written.
        #[arg(long)]
        ending: bool,
        /// Only files.
        #[arg(long, conflicts_with = "dirs")]
        files: bool,
        /// Only folders.
        #[arg(long)]
        dirs: bool,
        /// Leave out what is smaller than this many megabytes (a folder counts
        /// with everything below it).
        #[arg(long, default_value_t = 0)]
        min_mb: u64,
        /// How many hits to list, the largest first; the rest is counted.
        #[arg(long, default_value_t = 100)]
        top: usize,
        #[command(flatten)]
        walk: WalkArgs,
    },
    /// What `du` says of folders and files: the space set aside for them, a file
    /// with several names counted once, links never followed.
    Du {
        /// The folders and files, all of them in one count.
        #[arg(default_value = ".")]
        paths: Vec<PathBuf>,
        /// The folders right below each path too.
        #[arg(long)]
        each: bool,
        /// Threads listing directories (default: twice the CPU cores).
        #[arg(long)]
        threads: Option<usize>,
    },
    /// Find duplicate (byte-identical) files; optionally reclaim their space.
    Dupes {
        /// Directory to scan.
        #[arg(required_unless_present = "everywhere")]
        path: Option<PathBuf>,
        /// Search all drives that are remembered instead, also those that are not
        /// there (see `diskghost drives`). Of those only what was read before is
        /// known: copies are proven, likely, or of the same size alone.
        #[arg(
            long,
            conflicts_with_all = [
                "path", "reclaim", "apply", "remember", "max_depth", "follow_symlinks",
                "mft", "no_mft", "network", "one_file_system"
            ]
        )]
        everywhere: bool,
        /// Remember the files of this drive and what was read of them, for later
        /// searches with --everywhere.
        #[arg(long)]
        remember: bool,
        /// Ignore files smaller than this many megabytes.
        #[arg(long, default_value_t = 1)]
        min_mb: u64,
        #[command(flatten)]
        walk: WalkArgs,
        /// Reclaim redundant copies. One file per group is always kept: the likely
        /// original, as with `plan --keep original`.
        /// Nothing is changed unless you also pass --apply.
        #[arg(long, value_enum)]
        reclaim: Option<ReclaimArg>,
        /// Actually perform the reclaim (default: dry-run).
        #[arg(long)]
        apply: bool,
        /// Keep file hashes in this file between runs: a repeated search only
        /// reads files whose size or modification time changed. Written every
        /// minute while the search runs, so one that was stopped is taken up
        /// from there.
        #[arg(long, value_name = "FILE")]
        cache: Option<PathBuf>,
        /// Search what is on your ignore list too, this time (see `diskghost
        /// ignore`).
        #[arg(long)]
        no_ignore: bool,
    },
    /// Write a clean-up plan: which copies of a file go, which one stays, and how
    /// much that frees. Changes nothing.
    Plan(cleanup::PlanArgs),
    /// Carry a clean-up plan out: move the copies that are to go into a holding
    /// folder on their own drive. Frees nothing yet. Dry-run by default.
    Apply(cleanup::ApplyArgs),
    /// Bring files back from a holding folder to where they were.
    Undo(cleanup::UndoArgs),
    /// List what waits in holding folders, or empty them for good.
    Held(cleanup::HeldArgs),
    /// The drives that are remembered, or forget one: their files are found also when
    /// they are not there.
    Drives(drives::DrivesArgs),
    /// Your ignore list: files, folders and patterns that `dupes` and `plan` leave
    /// out and `apply` leaves alone. Empty until you put something on it.
    Ignore(ignore::IgnoreArgs),
    /// A server for AI assistants: they can look at drives, scan, find files and
    /// duplicates, and propose a clean-up. They cannot delete or change a file.
    ///
    /// It speaks the Model Context Protocol on standard input and output. An assistant
    /// starts it by itself, once it was told of this command.
    Mcp,
    /// Delete a file or folder — permanently, or to the OS trash. Dry-run by default.
    Rm {
        /// File or directory to remove.
        path: PathBuf,
        /// Send to the OS trash / recycle bin (reversible) instead of deleting.
        #[arg(long)]
        trash: bool,
        /// Actually remove (default: dry-run that only reports what would go).
        #[arg(long)]
        apply: bool,
    },
}

/// Flags shared by scan, find + dupes that control how the tree is walked.
#[derive(Args)]
struct WalkArgs {
    /// Glob(s) to exclude (repeatable), matched on path/component/name.
    /// e.g. --exclude "*.tmp" --exclude node_modules
    #[arg(long)]
    exclude: Vec<String>,
    /// Read only this many levels below the root (1 = the root's own entries).
    /// Folders the limit cuts off are not measured: their sizes are reported
    /// as lower bounds, or as not measured at all.
    #[arg(long, value_parser = clap::builder::RangedU64ValueParser::<usize>::new().range(1..))]
    max_depth: Option<usize>,
    /// Follow symbolic links / junctions.
    #[arg(long)]
    follow_symlinks: bool,
    /// Threads listing directories (default: twice the CPU cores, 3 on a hard
    /// disk). On a hard disk `dupes` reads as many files at once (default: 2).
    #[arg(long)]
    threads: Option<usize>,
    /// Read the NTFS Master File Table instead of listing directories (Windows;
    /// needs an administrator console, falls back to the directory walk
    /// otherwise). Such a console does it by itself where it is likely to be
    /// faster: for a whole drive or a large part of one.
    #[arg(long)]
    mft: bool,
    /// Always list the directories.
    #[arg(long, conflicts_with = "mft")]
    no_mft: bool,
    /// Go into network drives (NFS, SMB, sshfs and other FUSE mounts) below the
    /// root or behind a followed link too. Otherwise they are named and not
    /// read; one that is the root itself always is.
    #[arg(long)]
    network: bool,
    /// Stay on the file system of the root, as `du -x`.
    #[arg(short = 'x', long, conflicts_with = "network")]
    one_file_system: bool,
}

impl WalkArgs {
    fn to_options(&self) -> Options {
        Options {
            max_depth: self.max_depth,
            follow_symlinks: self.follow_symlinks,
            exclude: self.exclude.clone(),
            threads: self.threads,
            mft: self.mft,
            mft_where_it_pays: !self.no_mft,
            network: self.network,
            one_file_system: self.one_file_system,
            ..Options::default()
        }
    }
}

#[derive(Clone, ValueEnum)]
enum ReclaimArg {
    /// Permanently delete redundant copies.
    Delete,
    /// Move redundant copies to the OS trash / recycle bin.
    Trash,
    /// Replace redundant copies with a hard link to the kept file.
    Hardlink,
}

impl From<ReclaimArg> for ReclaimAction {
    fn from(a: ReclaimArg) -> Self {
        match a {
            ReclaimArg::Delete => ReclaimAction::Delete,
            ReclaimArg::Trash => ReclaimAction::Trash,
            ReclaimArg::Hardlink => ReclaimAction::Hardlink,
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();

    match cli.command {
        Command::Scan {
            path,
            top,
            walk,
            save,
            since,
            hide_held,
            remember,
        } => {
            if !path.is_dir() {
                eprintln!("error: not a directory: {}", path.display());
                return ExitCode::FAILURE;
            }
            if !check_globs(&walk.exclude) {
                return ExitCode::FAILURE;
            }
            let opts = Options {
                hide_held,
                ..walk.to_options()
            };
            // Load the old snapshot before scanning, so a bad file fails fast.
            let old = match since.as_deref().map(Snapshot::load) {
                Some(Ok(s)) => Some(s),
                Some(Err(e)) => {
                    eprintln!("error: cannot read snapshot: {e}");
                    return ExitCode::FAILURE;
                }
                None => None,
            };
            let started = std::time::Instant::now();
            let mut recorded = None;
            let tree = with_progress(|p| {
                if remember {
                    p.record();
                    recorded = Some(p.clone());
                }
                ScanTree::build(&path, &opts, p)
            });
            let elapsed = started.elapsed();
            let remembered = match recorded.map(|p| drives::keep(&p, None)).transpose() {
                Ok(kept) => kept.unwrap_or_default(),
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            let report = tree.root_report(top);
            let snapshot = (old.is_some() || save.is_some()).then(|| Snapshot::capture(&tree));
            let changes = match (&old, &snapshot) {
                (Some(old), Some(new)) => match diff(old, new, &report.root) {
                    Ok(mut d) => {
                        d.truncate(top);
                        Some(d)
                    }
                    Err(e) => {
                        eprintln!("error: {e}");
                        return ExitCode::FAILURE;
                    }
                },
                _ => None,
            };
            // Save before printing, so a failure leaves stdout empty.
            let saved = match (&save, &snapshot) {
                (Some(file), Some(snap)) => {
                    if let Err(e) = snap.save(file) {
                        eprintln!("error: cannot save snapshot: {e}");
                        return ExitCode::FAILURE;
                    }
                    Some(file.as_path())
                }
                _ => None,
            };
            let held = held_left_out(&report.not_entered);
            if cli.json {
                let out = ScanOutput {
                    report: &report,
                    held_left_out: held.as_ref(),
                    diff: changes.as_ref(),
                    engine: tree.engine(),
                    mft_fallback: tree.mft_fallback(),
                    snapshot_saved: saved,
                    remembered: &remembered,
                };
                println!("{}", serde_json::to_string_pretty(&out).unwrap());
            } else {
                print_scan(&report, held.as_ref(), walk.max_depth);
                drives::print_kept(&remembered);
                if let Some(d) = &changes {
                    println!();
                    print_diff(d);
                }
                let engine = if tree.engine() == "mft" {
                    " (NTFS MFT)"
                } else {
                    ""
                };
                println!("\nScanned in {}{engine}", fmt_duration(elapsed));
                if let Some(why) = tree.mft_fallback() {
                    eprintln!("note: --mft not used: {why}");
                }
                if let Some(file) = saved {
                    eprintln!("snapshot saved to {}", file.display());
                }
            }
        }
        Command::Diff { old, new, at, top } => {
            let (old, new) = match (Snapshot::load(&old), Snapshot::load(&new)) {
                (Ok(o), Ok(n)) => (o, n),
                (Err(e), _) | (_, Err(e)) => {
                    eprintln!("error: cannot read snapshot: {e}");
                    return ExitCode::FAILURE;
                }
            };
            let at = at.unwrap_or_else(|| new.root.clone());
            let mut report = match diff(&old, &new, &at) {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            report.truncate(top);
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&report).unwrap());
            } else {
                print_diff(&report);
            }
        }
        Command::Find {
            pattern,
            path,
            snapshot,
            everywhere,
            at,
            ending,
            files,
            dirs,
            min_mb,
            top,
            walk,
        } => {
            if !check_globs(&walk.exclude) {
                return ExitCode::FAILURE;
            }
            let query = Query {
                pattern,
                ending,
                only: match (files, dirs) {
                    (true, _) => Some(Kind::File),
                    (_, true) => Some(Kind::Dir),
                    _ => None,
                },
                min_size: min_mb * 1024 * 1024,
                exclude: walk.exclude.clone(),
                top,
            };
            if everywhere {
                return drives::find(&query, cli.json);
            }
            let started = std::time::Instant::now();
            let mut tree = None;
            let found = if let Some(file) = &snapshot {
                match Snapshot::load(file) {
                    Ok(snap) => snap.find_names(at.as_deref().unwrap_or(&snap.root), &query),
                    Err(e) => {
                        eprintln!("error: cannot read snapshot: {e}");
                        return ExitCode::FAILURE;
                    }
                }
            } else {
                if !path.is_dir() {
                    eprintln!("error: not a directory: {}", path.display());
                    return ExitCode::FAILURE;
                }
                // A bad pattern is said before the whole drive is read for it.
                if let Err(e) = query.check() {
                    eprintln!("error: {e}");
                    return ExitCode::FAILURE;
                }
                let opts = walk.to_options();
                let built = with_progress(|p| ScanTree::build(&path, &opts, p));
                let found = built.find_names(&query);
                tree = Some(built);
                found
            };
            let found = match found {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            let skipped = tree.as_ref().map(|t| t.root_report(0).skipped);
            let mft_fallback = tree.as_ref().and_then(|t| t.mft_fallback());
            if cli.json {
                let out = FindOutput {
                    report: &found,
                    skipped,
                    engine: tree.as_ref().map(|t| t.engine()),
                    mft_fallback,
                };
                println!("{}", serde_json::to_string_pretty(&out).unwrap());
            } else {
                print_find(&found, skipped.unwrap_or(0));
                println!("\nSearched in {}", fmt_duration(started.elapsed()));
                if let Some(why) = mft_fallback {
                    eprintln!("note: --mft not used: {why}");
                }
            }
        }
        Command::Dupes {
            path,
            everywhere,
            remember,
            min_mb,
            walk,
            reclaim: reclaim_arg,
            apply,
            cache,
            no_ignore,
        } => {
            let path = path.unwrap_or_default();
            if !everywhere && !path.is_dir() {
                eprintln!("error: not a directory: {}", path.display());
                return ExitCode::FAILURE;
            }
            if !check_globs(&walk.exclude) {
                return ExitCode::FAILURE;
            }
            let Some(ignore) = ignore::list(no_ignore) else {
                return ExitCode::FAILURE;
            };
            let opts = Options {
                ignore,
                ..walk.to_options()
            };
            if everywhere {
                let wanted = drives::Wanted {
                    min_size: min_mb.saturating_mul(1024 * 1024),
                    walk: opts,
                    cache,
                };
                return drives::dupes(wanted, cli.json);
            }
            let hashes = cache.as_deref().map(HashCache::load).unwrap_or_default();
            let (mut not_entered, mut ignored) = (Vec::new(), None);
            let mut recorded = None;
            let groups = with_progress(|p| {
                if remember {
                    p.record();
                    recorded = Some(p.clone());
                }
                let min = min_mb * 1024 * 1024;
                let search = || find_duplicates_cached(&path, min, &opts, p, &hashes);
                let groups = match &cache {
                    Some(file) => hashes.saving_while(file, HASH_SAVE_INTERVAL, search),
                    None => search(),
                };
                (not_entered, ignored) = (p.not_entered(), p.ignored());
                groups
            });
            let kept = recorded.map(|p| drives::keep(&p, Some(&hashes)));
            let remembered = match kept.transpose() {
                Ok(kept) => kept.unwrap_or_default(),
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            // With --json, warnings go into the output instead of stderr.
            let mut warnings = Vec::new();
            if let Some(file) = &cache {
                if let Err(e) = hashes.save_if_changed(file) {
                    let w = format!("cannot save hash cache: {e}");
                    if cli.json {
                        warnings.push(w);
                    } else {
                        eprintln!("warning: {w}");
                    }
                }
            }
            let stays = reclaim_arg.is_some().then(|| who_stays(&path, &groups));
            if !cli.json {
                print_dupes(&groups, stays.as_deref());
                print_not_entered(&not_entered);
                ignore::print_left_out(ignored.as_ref());
                drives::print_kept(&remembered);
            }
            let reclaimed = reclaim_arg.zip(stays.as_deref());
            let reclaimed = reclaimed
                .map(|(arg, stays)| run_reclaim(&path, &groups, stays, arg.into(), !apply));
            if cli.json {
                let group = |nth: usize| GroupOutput {
                    group: &groups[nth],
                    stays: (stays.as_ref()).map(|s| groups[nth].files[s[nth]].as_path()),
                };
                let out = DupesOutput {
                    groups: (0..groups.len()).map(group).collect(),
                    reclaim: reclaimed.as_ref(),
                    not_entered: &not_entered,
                    ignored: ignored.as_ref(),
                    remembered: &remembered,
                    warnings,
                };
                println!("{}", serde_json::to_string_pretty(&out).unwrap());
            } else if let Some(r) = &reclaimed {
                print_reclaim(r);
            }
            if reclaimed.is_some_and(|r| !r.errors.is_empty()) {
                return ExitCode::FAILURE;
            }
        }
        Command::Du {
            paths,
            each,
            threads,
        } => {
            if let Some(gone) = paths.iter().find(|p| !p.exists()) {
                eprintln!("error: no such path: {}", gone.display());
                return ExitCode::FAILURE;
            }
            let report = match du(&paths, each, threads) {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&report).unwrap());
            } else {
                print_du(&report);
            }
        }
        Command::Plan(args) => return cleanup::plan(args, cli.json),
        Command::Apply(args) => return cleanup::apply(args, cli.json),
        Command::Undo(args) => return cleanup::undo(args, cli.json),
        Command::Held(args) => return cleanup::held(args, cli.json),
        Command::Drives(args) => return drives::run(args, cli.json),
        Command::Ignore(args) => return ignore::run(args, cli.json),
        Command::Mcp => return mcp::serve(),
        Command::Rm { path, trash, apply } => {
            if !path.exists() {
                eprintln!("error: no such path: {}", path.display());
                return ExitCode::FAILURE;
            }
            // Refuse a filesystem / drive root (e.g. `/` or `C:\`) — a path with
            // no parent — so a stray `rm C:\ --apply` can't nuke the volume.
            if path.parent().is_none() {
                eprintln!(
                    "error: refusing to remove a filesystem root: {}",
                    path.display()
                );
                return ExitCode::FAILURE;
            }
            let mode = if trash {
                RemoveMode::Trash
            } else {
                RemoveMode::Delete
            };
            let started = std::time::Instant::now();
            let report = with_progress(|p| remove_path(&path, mode, !apply, p));
            let elapsed = started.elapsed();
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&report).unwrap());
            } else {
                print_remove(&report, trash);
                if !report.dry_run {
                    println!("  done in {}", fmt_duration(elapsed));
                }
            }
            if !report.errors.is_empty() {
                return ExitCode::FAILURE;
            }
        }
    }

    ExitCode::SUCCESS
}

/// `scan --json` output: the report's fields at the top level, plus `diff`
/// when `--since` was given.
#[derive(Serialize)]
struct ScanOutput<'a> {
    #[serde(flatten)]
    report: &'a ScanReport,
    /// What `--hide-held` left out.
    #[serde(skip_serializing_if = "Option::is_none")]
    held_left_out: Option<&'a HeldLeftOut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    diff: Option<&'a DiffReport>,
    /// "walk" or "mft".
    engine: &'a str,
    /// Why --mft was asked for but not used.
    #[serde(skip_serializing_if = "Option::is_none")]
    mft_fallback: Option<&'a str>,
    /// Where `--save` wrote the snapshot.
    #[serde(skip_serializing_if = "Option::is_none")]
    snapshot_saved: Option<&'a Path>,
    /// The drives whose files are remembered now, or why not (`--remember`).
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    remembered: &'a [Kept],
}

/// `find --json` output: the report's fields at the top level, plus how the disk
/// was read where it was.
#[derive(Serialize)]
struct FindOutput<'a> {
    #[serde(flatten)]
    report: &'a FindReport,
    /// Unreadable entries: what is in them was not searched.
    #[serde(skip_serializing_if = "Option::is_none")]
    skipped: Option<u64>,
    /// "walk" or "mft".
    #[serde(skip_serializing_if = "Option::is_none")]
    engine: Option<&'a str>,
    /// Why --mft was asked for but not used.
    #[serde(skip_serializing_if = "Option::is_none")]
    mft_fallback: Option<&'a str>,
}

/// `dupes --json` output: the groups, plus `reclaim` when `--reclaim` was
/// given and `warnings` for problems that did not stop the search.
#[derive(Serialize)]
struct DupesOutput<'a> {
    groups: Vec<GroupOutput<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reclaim: Option<&'a ReclaimReport>,
    /// Folders left out by intent: network drives, other file systems.
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    not_entered: &'a [NotEntered],
    /// What the ignore list left out: how many folders and files, and one of them.
    #[serde(skip_serializing_if = "Option::is_none")]
    ignored: Option<&'a LeftOut>,
    /// The drives whose files are remembered now, or why not (`--remember`).
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    remembered: &'a [Kept],
    #[serde(skip_serializing_if = "Vec::is_empty")]
    warnings: Vec<String>,
}

/// A group of `dupes --json`.
#[derive(Serialize)]
struct GroupOutput<'a> {
    #[serde(flatten)]
    group: &'a DupGroup,
    /// Which of its files stays when the others are reclaimed (`--reclaim`).
    #[serde(skip_serializing_if = "Option::is_none")]
    stays: Option<&'a Path>,
}

fn print_diff(d: &DiffReport) {
    println!(
        "Changes in {} since {} (now {})",
        d.root.display(),
        format_timestamp(d.old_taken_at),
        format_timestamp(d.new_taken_at)
    );
    println!(
        "  total: {} ({} -> {}), {:+} file(s)",
        human_delta(d.delta),
        human_size(d.old_size),
        human_size(d.new_size),
        d.files_delta
    );
    if d.each_name_counted {
        println!(
            "  one of the two is from before 0.14 and counts a file with several names (hard \
             links) once for each: compared that way"
        );
    }
    if d.is_unchanged() {
        println!("  nothing changed");
        return;
    }
    if !d.grown.is_empty() {
        println!("\nGrew:");
        for g in &d.grown {
            println!(
                "  {:>10}  {}  ({} -> {})",
                human_delta(g.delta),
                g.path.display(),
                human_size(g.old_size),
                human_size(g.new_size)
            );
        }
    }
    if !d.shrunk.is_empty() {
        println!("\nShrank:");
        for s in &d.shrunk {
            println!(
                "  {:>10}  {}  ({} -> {})",
                human_delta(s.delta),
                s.path.display(),
                human_size(s.old_size),
                human_size(s.new_size)
            );
        }
    }
    if !d.added.is_empty() {
        println!("\nNew folders:");
        for a in &d.added {
            println!("  {:>10}  {}", human_size(a.size), a.path.display());
        }
    }
    if !d.removed.is_empty() {
        println!("\nRemoved folders:");
        for r in &d.removed {
            println!("  {:>10}  {}", human_size(r.size), r.path.display());
        }
    }
}

fn print_remove(r: &RemoveReport, trash: bool) {
    let dest = if trash { "trash" } else { "delete" };
    let what = format!(
        "{} file(s), {} dir(s), {}",
        r.files,
        r.dirs,
        human_size(r.bytes)
    );
    if r.dry_run {
        println!("DRY-RUN [{dest}] {}: would remove {what}", r.root.display());
        println!("  pass --apply to actually remove");
    } else {
        println!("[{dest}] {}: removed {what}", r.root.display());
    }
    for e in &r.errors {
        eprintln!("  ! {e}");
    }
    if !r.errors.is_empty() {
        eprintln!("  {} error(s)", r.errors.len());
    }
}

/// Human-friendly elapsed time: sub-second in ms, seconds with one decimal,
/// minutes+seconds when it runs long.
fn fmt_duration(d: std::time::Duration) -> String {
    let secs = d.as_secs_f64();
    if secs < 1.0 {
        format!("{} ms", d.as_millis())
    } else if secs < 60.0 {
        format!("{secs:.1} s")
    } else {
        let m = (secs / 60.0).floor() as u64;
        let s = secs - (m as f64) * 60.0;
        format!("{m}m {s:.0}s")
    }
}

/// A folder's size as far as it is known: `≥` when part of it was not read,
/// `?` when none of it was.
fn dir_size_text(size: u64, complete: bool) -> String {
    match (complete, size) {
        (true, _) => human_size(size),
        (false, 0) => "?".to_string(),
        (false, _) => format!("≥ {}", human_size(size)),
    }
}

/// Names what was left out by intent, and how to have it.
fn print_not_entered(all: &[NotEntered]) {
    const SHOWN: usize = 5;
    let (twice, all): (Vec<_>, Vec<_>) = all
        .iter()
        // They have a line of their own.
        .filter(|n| n.reason != Reason::Held)
        .partition(|n| matches!(n.reason, Reason::ShownElsewhere));
    if let Some(one) = twice.first() {
        println!(
            "  {} folder(s) are shown at two places, like {}, and count at the other one",
            twice.len(),
            one.path.display()
        );
    }
    for n in all.iter().take(SHOWN) {
        println!("  not entered: {} ({})", n.path.display(), n.reason);
    }
    if all.len() > SHOWN {
        println!("  not entered: … and {} more", all.len() - SHOWN);
    }
    if all
        .iter()
        .any(|n| matches!(n.reason, Reason::Network | Reason::FirstUse))
    {
        println!("  (--network goes into network drives and such, or name one as the folder)");
    }
}

fn print_scan(r: &ScanReport, held: Option<&HeldLeftOut>, max_depth: Option<usize>) {
    println!("Scan of {}", r.root.display());
    let at_least = if r.complete { "" } else { "≥ " };
    println!(
        "  total: {at_least}{} across {at_least}{} files in {at_least}{} dirs",
        human_size(r.total_size),
        r.total_files,
        r.total_dirs
    );
    if r.disk_total > 0 {
        let used = r.disk_total.saturating_sub(r.disk_free);
        let pct = (used as f64 / r.disk_total as f64) * 100.0;
        println!(
            "  disk: {} free of {} ({:.0}% used)",
            human_size(r.disk_free),
            human_size(r.disk_total),
            pct
        );
    }
    if r.other_names > 0 {
        println!(
            "  names: {} more of files that have several (hard links); each file counts once",
            r.other_names
        );
    }
    if r.skipped > 0 {
        println!("  skipped: {} unreadable entries (permissions?)", r.skipped);
    }
    if let Some(h) = held {
        println!(
            "  left out: {} in {} holding folder(s) of clean-up plans, like {}",
            human_size(h.size),
            h.folders.len(),
            h.folders[0].display()
        );
    }
    print_not_entered(&r.not_entered);
    if r.cancelled {
        println!("  CANCELLED: partial result, the numbers cover only what was scanned");
    } else if !r.complete {
        let limit = max_depth.map_or(String::new(), |m| format!(" (--max-depth {m})"));
        println!(
            "  DEPTH LIMIT{limit}: deeper folders were not read; ≥ marks a lower bound, ? a folder not measured"
        );
    }
    println!();

    println!("Biggest sub-folders:");
    for d in &r.children {
        let note = match d.not_measured {
            Some(why) => format!("  (not measured: {why})"),
            None if !d.complete && d.size == 0 => "  (not measured)".to_string(),
            None => String::new(),
        };
        println!(
            "  {:>10}  {}{note}",
            dir_size_text(d.size, d.complete),
            d.path.display()
        );
    }
    if r.root_files_count > 0 {
        println!(
            "  {:>10}  ({} file(s) directly in root)",
            human_size(r.root_files_size),
            r.root_files_count
        );
    }

    println!("\nBiggest files:");
    for f in &r.top_files {
        let note = if f.counted {
            ""
        } else {
            "  (another name of a file counted already)"
        };
        println!("  {:>10}  {}{note}", human_size(f.size), f.path.display());
    }
}

fn hit_line(h: &Hit) -> String {
    // A folder is told from a file by the separator after its name.
    let end = if h.kind == Kind::Dir {
        std::path::MAIN_SEPARATOR_STR
    } else {
        ""
    };
    format!("  {:>10}  {}{end}", human_size(h.size), h.path.display())
}

fn print_find(r: &FindReport, skipped: u64) {
    let when = r.taken_at.map_or(String::new(), |t| {
        format!(" (snapshot of {})", format_timestamp(t))
    });
    println!("In {}{when}", r.root.display());
    println!(
        "  found: {} file(s), {}, and {} folder(s)",
        r.files,
        human_size(r.file_bytes),
        r.dirs
    );
    if r.file_bytes_again > 0 {
        println!(
            "  {} of that is there once more: further names of the same files",
            human_size(r.file_bytes_again)
        );
    }
    if !r.files_searched {
        println!("  this snapshot only knows folders: files were not searched");
    }
    if !r.complete {
        println!("  not every folder was read: more may match");
    }
    if skipped > 0 {
        println!("  skipped: {skipped} unreadable entries (permissions?)");
    }
    print_not_entered(&r.not_entered);
    if !r.hits.is_empty() || !r.links.is_empty() {
        println!();
    }
    for h in &r.hits {
        println!("{}", hit_line(h));
    }
    if r.not_listed > 0 {
        println!("  … and {} more (--top lists more)", r.not_listed);
    }
    for l in &r.links {
        println!("  {:>10}  {}", "link", l.display());
    }
}

fn print_du(r: &DuReport) {
    for p in &r.paths {
        for c in p.children.iter().flatten() {
            println!("{:>10}  {}", human_size(c.allocated), c.path.display());
        }
        println!("{:>10}  {}", human_size(p.allocated), p.path.display());
        if p.skipped > 0 {
            println!("            ({} folders could not be read)", p.skipped);
        }
    }
    if r.shared {
        println!("  (some files have names in several of these, and count in one)");
    }
}

fn print_dupes(groups: &[DupGroup], stays: Option<&[usize]>) {
    if groups.is_empty() {
        println!("No duplicates found.");
        return;
    }
    let total: u64 = groups.iter().map(|g| g.wasted).sum();
    println!(
        "Found {} duplicate group(s) — {} reclaimable:\n",
        groups.len(),
        human_size(total)
    );
    for (nth, g) in groups.iter().enumerate() {
        println!(
            "  {} x {} ({} wasted) [{}]",
            g.files.len(),
            human_size(g.size),
            human_size(g.wasted),
            &g.hash[..12]
        );
        let stays = stays.map(|s| s[nth]);
        for (i, f) in g.files.iter().enumerate() {
            let mark = if stays == Some(i) { "  [stays]" } else { "" };
            println!("      {}{mark}", f.display());
        }
        println!();
    }
}

/// Which file of each group stays when the others are reclaimed: the likely original.
fn who_stays(root: &Path, groups: &[DupGroup]) -> Vec<usize> {
    let originals = Originals::below(root);
    groups.iter().map(|g| originals.of(&g.files)).collect()
}

/// Reclaim space across all groups; of each the file that `stays` names is kept.
fn run_reclaim(
    root: &Path,
    groups: &[DupGroup],
    stays: &[usize],
    action: ReclaimAction,
    dry_run: bool,
) -> ReclaimReport {
    let mut total = ReclaimReport {
        removed: 0,
        reclaimed: 0,
        errors: Vec::new(),
        left: Vec::new(),
        dry_run,
    };
    for (g, &kept) in groups.iter().zip(stays) {
        if g.files.len() < 2 {
            continue;
        }
        let copies = (0..g.files.len()).filter(|i| *i != kept);
        let copies: Vec<Seen> = copies.map(|i| g.seen(i)).collect();
        let report = reclaim(root, &g.seen(kept), &copies, g.size, action, dry_run);
        total.removed += report.removed;
        total.reclaimed += report.reclaimed;
        total.errors.extend(report.errors);
        total.left.extend(report.left);
    }
    total
}

fn print_reclaim(r: &ReclaimReport) {
    for e in &r.errors {
        eprintln!("  ! {e}");
    }
    let mode = if r.dry_run {
        "DRY-RUN — nothing changed; pass --apply to act"
    } else {
        "applied"
    };
    print!(
        "\nReclaim [{mode}]: {} file(s), {} reclaimable",
        r.removed,
        human_size(r.reclaimed)
    );
    if !r.errors.is_empty() {
        print!(", {} left as they are", r.errors.len());
    }
    println!();
    if let Some(hint) = doubt_hint(r.left.iter().filter(|l| l.in_doubt()).count()) {
        println!("{hint}");
    }
}

/// What to do about copies that were left because nothing proves that they are any.
fn doubt_hint(copies: usize) -> Option<String> {
    (copies > 0).then(|| {
        format!(
            "  {copies} of them in doubt: a network drive, an overlay (containers) or a Windows\n  \
             drive seen from WSL can show the kept file itself at a second place, and\n  \
             nothing here can tell. If you know that one is a real copy, delete it yourself."
        )
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_hint_comes_only_with_a_doubt() {
        assert_eq!(super::doubt_hint(0), None);
        let hint = super::doubt_hint(2).unwrap();
        assert!(hint.starts_with("  2 of them in doubt") && hint.lines().count() == 3);
        assert!(hint
            .lines()
            .all(|l| l.starts_with("  ") && !l.starts_with("   ")));
    }
}
