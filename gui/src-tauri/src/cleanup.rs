//! Duplicates and what becomes of them: the search, the preview in which each file
//! is switched on or off, carrying that out, what is held, and the ignore list.
//!
//! A search writes a clean-up plan, and the preview reads it: the page asks for the
//! lines it draws and sends back numbers. Nothing goes that is not switched on.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use diskghost_core::{
    apply_plan, empty_held, held_plans, undo, undo_one, write_plan, Asked, EmptyReport, FolderSet,
    HashCache, HeldFile, HeldPlan, HoldOptions, IgnoreList, Ignored, IgnoredKind, Left, NotEntered,
    On, PlanOptions, Preview, ReclaimAction, Row, Sift, Sifted, UndoReport, Which, Written,
    HASH_SAVE_INTERVAL,
};
use serde::Serialize;
use tauri::Manager;
use tauri_plugin_dialog::DialogExt;

use crate::{blocking, data_dir, forget_paths, AppState, Running, WalkOpts};

type Shared = Arc<Mutex<Preview>>;

pub(crate) fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn preview_of(app: &tauri::AppHandle, job: u64) -> Result<Shared, String> {
    let state = app.state::<AppState>();
    let previews = state.previews.lock().map_err(text)?;
    let found = previews.get(&job).cloned();
    found.ok_or_else(|| "this search is no longer in memory — search again".into())
}

/// Do `f` with the preview of job `job`, off the page's thread.
async fn with<R: Send + 'static>(
    app: tauri::AppHandle,
    job: u64,
    f: impl FnOnce(&mut Preview) -> Result<R, diskghost_core::PlanError> + Send + 'static,
) -> Result<R, String> {
    blocking(move || {
        let shared = preview_of(&app, job)?;
        let mut preview = shared.lock().map_err(text)?;
        f(&mut preview).map_err(text)
    })
    .await
}

// ------------------------------- searching -------------------------------

/// What a search, or a plan that was opened, is about.
#[derive(Serialize)]
pub struct Found {
    /// The folders that were searched.
    roots: Vec<String>,
    /// When the plan was made, in seconds since 1970.
    made: u64,
    /// Folders left out by intent.
    not_entered: Vec<NotEntered>,
    /// Entries that could not be read.
    skipped: u64,
    /// Copies on other drives than the file that stays are proposed too.
    across_drives: bool,
    /// The search was broken off: the largest savings it had found are there.
    broken_off: bool,
}

/// Files of a search and of what is carried out lie here while they are needed.
pub(crate) fn scratch(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let dir = data_dir(app)?.join("searches");
    std::fs::create_dir_all(&dir).map_err(text)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = now.unwrap_or_default().as_nanos();
    Ok(dir.join(format!("{}-{now}.jsonl", std::process::id())))
}

/// Take away what a run that was broken off left there. Not what is new: another
/// window may be searching.
pub fn sweep(app: &tauri::AppHandle) {
    let all = data_dir(app).and_then(|d| std::fs::read_dir(d.join("searches")).map_err(text));
    for entry in all.into_iter().flatten().flatten() {
        let time = entry.metadata().and_then(|m| m.modified()).ok();
        let age = time.and_then(|t| t.elapsed().ok());
        if age.is_some_and(|a| a > Duration::from_secs(24 * 3600)) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// A file that goes when this does. An open one can still be read.
pub(crate) struct Scratch(pub(crate) PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub(crate) fn keep_preview(
    app: &tauri::AppHandle,
    job: u64,
    preview: Preview,
) -> Result<(), String> {
    let state = app.state::<AppState>();
    let mut previews = state.previews.lock().map_err(text)?;
    previews.insert(job, Arc::new(Mutex::new(preview)));
    Ok(())
}

/// The hashes of earlier searches, read at the first one.
pub(crate) fn hashes(app: &tauri::AppHandle, file: &Path) -> Result<Arc<HashCache>, String> {
    let state = app.state::<AppState>();
    let mut slot = state.hashes.lock().map_err(text)?;
    let hashes = slot.get_or_insert_with(|| Arc::new(HashCache::load(file)));
    Ok(hashes.clone())
}

/// Search `path` for duplicates as job `job`: everything in it, whatever the
/// settings leave out. They work on what was found, so that a change of them needs
/// no new search.
#[tauri::command]
pub async fn find_dupes(
    app: tauri::AppHandle,
    job: u64,
    path: String,
    opts: WalkOpts,
) -> Result<Found, String> {
    let running = Running::start(&app, job);
    blocking(move || {
        let root = PathBuf::from(&path);
        if !root.is_dir() {
            return Err(format!("not a directory: {path}"));
        }
        if diskghost_core::shown_is_ambiguous(&root) {
            return Err(crate::looks_the_same(&path));
        }
        let memory = data_dir(&app)?.join("hashes.bin");
        let cache = hashes(&app, &memory)?;
        let plan = PlanOptions {
            walk: diskghost_core::Options {
                exclude: Vec::new(),
                max_depth: None,
                ..opts.to_options()
            },
            ..PlanOptions::default()
        };
        let file = Scratch(scratch(&app)?);
        if opts.remember {
            running.progress.record();
        }
        let written = cache.saving_while(&memory, HASH_SAVE_INTERVAL, || {
            write_plan(&[root], &file.0, &plan, &running.progress, Some(&cache))
        });
        crate::remembered::keep_with(&app, &running.progress, cache, memory);
        drop(running);
        let written = written.map_err(text)?;
        let preview = Preview::open(&file.0, true).map_err(text)?;
        let found = Found {
            not_entered: written.not_entered,
            skipped: written.skipped,
            ..found(&preview)
        };
        keep_preview(&app, job, preview)?;
        Ok(found)
    })
    .await
}

pub(crate) fn found(preview: &Preview) -> Found {
    Found {
        roots: preview.searched(),
        made: preview.head.made,
        not_entered: Vec::new(),
        skipped: 0,
        across_drives: preview.head.across_drives,
        broken_off: !preview.whole,
    }
}

/// Ask for a plan's file; nothing where that was cancelled.
#[tauri::command]
pub async fn pick_plan(app: tauri::AppHandle) -> Result<Option<String>, String> {
    blocking(move || {
        let ask = app.dialog().file().add_filter("Diskghost", &["jsonl"]);
        Ok(ask.blocking_pick_file().map(|p| p.to_string()))
    })
    .await
}

/// Open the plan in `path` as job `job`.
#[tauri::command]
pub async fn open_plan(app: tauri::AppHandle, job: u64, path: String) -> Result<Found, String> {
    blocking(move || {
        let preview = Preview::open(Path::new(&path), false).map_err(text)?;
        let found = found(&preview);
        keep_preview(&app, job, preview)?;
        Ok(found)
    })
    .await
}

/// Job `job` was closed.
#[tauri::command]
pub async fn forget_dupes(app: tauri::AppHandle, job: u64) {
    if let Ok(mut previews) = app.state::<AppState>().previews.lock() {
        previews.remove(&job);
    }
}

// ------------------------------- looking at it -------------------------------

/// Show what these settings and the ignore list let through.
#[tauri::command]
pub async fn sift_dupes(app: tauri::AppHandle, job: u64, sift: Sift) -> Result<Sifted, String> {
    let ignore = data_dir(&app).and_then(|d| IgnoreList::load(&d).map_err(text))?;
    with(app, job, move |p| p.sift(Sift { ignore, ..sift })).await
}

#[tauri::command]
pub async fn dupe_rows(
    app: tauri::AppHandle,
    job: u64,
    from: u64,
    n: usize,
) -> Result<Vec<Row>, String> {
    with(app, job, move |p| p.rows(from, n)).await
}

#[tauri::command]
pub async fn dupe_sets(
    app: tauri::AppHandle,
    job: u64,
    most: usize,
) -> Result<Vec<FolderSet>, String> {
    with(app, job, move |p| p.folder_sets(most)).await
}

#[tauri::command]
pub async fn switch_dupes(
    app: tauri::AppHandle,
    job: u64,
    which: Which,
    on: bool,
) -> Result<On, String> {
    with(app, job, move |p| p.switch(which, on)).await
}

#[tauri::command]
pub async fn keep_dupe(app: tauri::AppHandle, job: u64, which: Which) -> Result<On, String> {
    with(app, job, move |p| p.keep(which)).await
}

/// Write what is switched on to a new file the user names; nothing where that was
/// cancelled.
#[tauri::command]
pub async fn save_plan(app: tauri::AppHandle, job: u64) -> Result<Option<Written>, String> {
    let ask = app.clone();
    let file = blocking(move || {
        let ask = ask.dialog().file().add_filter("Diskghost", &["jsonl"]);
        let ask = ask.set_file_name("clean-up.jsonl");
        let file = ask.blocking_save_file();
        file.map(|f| f.into_path().map_err(text)).transpose()
    })
    .await?;
    match file {
        // The page has the words for it.
        Some(file) if file.exists() => Err("there".into()),
        Some(file) => with(app, job, move |p| p.write(&file)).await.map(Some),
        None => Ok(None),
    }
}

// ------------------------------- carrying it out -------------------------------

/// What came of [`carry_out`].
#[derive(Serialize)]
pub struct CarriedOut {
    files: u64,
    /// What is free now, or comes free when the holding folder is emptied.
    bytes: u64,
    left: Vec<Left>,
    /// The holding folders whose journal is damaged.
    damaged: Vec<String>,
    cancelled: bool,
    /// What is shown now.
    shown: Sifted,
}

/// Let go what is switched on, as job `run`: into a holding folder, or deleted, put
/// into the trash or hard-linked. `asked`: what the user was shown and said yes to.
/// Where that is not what is on, or a drive is not where it was, nothing is done.
#[tauri::command]
pub async fn carry_out(
    app: tauri::AppHandle,
    job: u64,
    run: u64,
    how: String,
    sift: Sift,
    asked: Asked,
) -> Result<CarriedOut, String> {
    let running = Running::start(&app, run);
    blocking(move || {
        let action = match how.as_str() {
            "hold" => None,
            "delete" => Some(ReclaimAction::Delete),
            "trash" => Some(ReclaimAction::Trash),
            "hardlink" => Some(ReclaimAction::Hardlink),
            other => return Err(format!("unknown action: {other}")),
        };
        let data = data_dir(&app)?;
        let shared = preview_of(&app, job)?;
        let mut preview = shared.lock().map_err(text)?;
        // The list as it is now: the command line changes it too.
        let ignore = IgnoreList::load(&data).map_err(text)?;
        let sift = Sift {
            ignore: ignore.clone(),
            ..sift
        };
        if !preview.is_still(sift, &asked).map_err(text)? {
            // The page has the words for it.
            return Err("changed".into());
        }
        let done = match action {
            None => {
                let file = Scratch(scratch(&app)?);
                preview.write(&file.0).map_err(text)?;
                let opts = HoldOptions {
                    data,
                    ignore,
                    ..HoldOptions::default()
                };
                let done = apply_plan(&file.0, &opts, &running.progress);
                done.map(|r| (r.moved, r.bytes, r.left, r.damaged, r.cancelled))
            }
            Some(action) => preview
                .reclaim(action, &running.progress)
                .map(|r| (r.removed, r.bytes, r.left, Vec::new(), r.cancelled)),
        };
        drop(running);
        // Also after an error: some may have gone before it.
        let settled = preview.settle();
        drop(preview);
        if let Ok((gone, _)) = &settled {
            forget_paths(&app, gone);
        }
        let (files, bytes, left, damaged, cancelled) = done.map_err(text)?;
        Ok(CarriedOut {
            files,
            bytes,
            left,
            damaged,
            cancelled,
            shown: settled.map_err(text)?.1,
        })
    })
    .await
}

// ------------------------------- what is held -------------------------------

/// Every holding folder that is known.
#[tauri::command]
pub async fn held_list(app: tauri::AppHandle) -> Result<Vec<HeldPlan>, String> {
    blocking(move || Ok(held_plans(&data_dir(&app)?))).await
}

/// The files that wait in one of them.
#[tauri::command]
pub async fn held_files(folder: String) -> Result<Vec<HeldFile>, String> {
    blocking(move || diskghost_core::held_files(Path::new(&folder)).map_err(text)).await
}

/// Bring back what waits in `folder`, or only `file`, one of [`held_files`].
#[tauri::command]
pub async fn undo_held(
    app: tauri::AppHandle,
    run: u64,
    folder: String,
    file: Option<HeldFile>,
) -> Result<UndoReport, String> {
    let running = Running::start(&app, run);
    blocking(move || {
        let data = data_dir(&app)?;
        let done = match &file {
            Some(file) => undo_one(&folder, file, &data, &running.progress),
            None => undo(Some(&folder), None, &data, &running.progress),
        };
        drop(running);
        // What is back is shown again where it was found.
        let state = app.state::<AppState>();
        let previews: Vec<Shared> = match state.previews.lock() {
            Ok(all) => all.values().cloned().collect(),
            Err(_) => Vec::new(),
        };
        for shared in previews {
            if let Ok(mut preview) = shared.lock() {
                let _ = preview.look_for_returned();
            }
        }
        done.map_err(text)
    })
    .await
}

/// Delete what waits in `folder` for good, each file only where it is equal to the
/// one that stayed.
#[tauri::command]
pub async fn empty_held_folder(
    app: tauri::AppHandle,
    run: u64,
    folder: String,
) -> Result<EmptyReport, String> {
    let running = Running::start(&app, run);
    blocking(move || {
        let data = data_dir(&app)?;
        empty_held(Some(&folder), &data, false, &running.progress).map_err(text)
    })
    .await
}

// ------------------------------- the ignore list -------------------------------

/// An entry of the list as the settings show it.
#[derive(Serialize)]
pub struct Entry {
    what: String,
    pattern: bool,
    /// Whether something is there by that path.
    there: bool,
}

fn entries(data: &Path) -> Result<Vec<Entry>, String> {
    let list = IgnoreList::load(data).map_err(text)?;
    let entry = |e: &Ignored| Entry {
        what: e.what.clone(),
        pattern: e.kind == IgnoredKind::Pattern,
        there: e.is_there(),
    };
    Ok(list.entries().iter().map(entry).collect())
}

#[tauri::command]
pub async fn ignore_list(app: tauri::AppHandle) -> Result<Vec<Entry>, String> {
    blocking(move || entries(&data_dir(&app)?)).await
}

/// The list, and what was put on it as it stands there.
#[derive(Serialize)]
pub struct Added {
    what: String,
    entries: Vec<Entry>,
}

/// Put a path or a pattern on the list, as somebody wrote it.
#[tauri::command]
pub async fn ignore_add(app: tauri::AppHandle, what: String) -> Result<Added, String> {
    blocking(move || {
        let data = data_dir(&app)?;
        let new = Ignored::of_whole(what.trim()).map_err(text)?;
        // The page has the words for it.
        let new = new.ok_or("not whole")?;
        let what = new.what.clone();
        IgnoreList::change(&data, |list| Ok(list.add(new))).map_err(text)?;
        let entries = entries(&data)?;
        Ok(Added { what, entries })
    })
    .await
}

/// Put a file of the preview on the list, or the folder so far `up` from it.
#[tauri::command]
pub async fn ignore_dupe(
    app: tauri::AppHandle,
    job: u64,
    group: u32,
    file: u32,
    up: Option<u32>,
) -> Result<String, String> {
    let data = data_dir(&app)?;
    let path = with(app, job, move |p| p.path(group, file, up)).await?;
    blocking(move || {
        let new = Ignored::path(&path).map_err(text)?;
        let what = new.what.clone();
        IgnoreList::change(&data, |list| Ok(list.add(new))).map_err(text)?;
        Ok(what)
    })
    .await
}

/// Take an entry off the list, by its words there.
#[tauri::command]
pub async fn ignore_remove(app: tauri::AppHandle, what: String) -> Result<Vec<Entry>, String> {
    blocking(move || {
        let data = data_dir(&app)?;
        IgnoreList::change(&data, |list| Ok(list.remove(&what))).map_err(text)?;
        entries(&data)
    })
    .await
}
