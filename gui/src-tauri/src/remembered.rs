//! Drives that are remembered: what a scan or a search read is kept for them, and
//! searches go over all of them, those too that are not there.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use diskghost_core::{
    find_duplicates_everywhere, find_everywhere, forget_drive, remember, remembered_drives, Alikes,
    Drive, FoundEverywhere, HashCache, PlanOptions, Preview, Progress, Query, HASH_SAVE_INTERVAL,
};
use serde::{Deserialize, Serialize};
use tauri::Emitter;

use crate::cleanup::{found, hashes, keep_preview, scratch, text, Found, Scratch};
use crate::{blocking, data_dir, Running, WalkOpts};

/// Keep what a scan wrote down, in the background: its view is shown at once.
pub fn keep(app: &tauri::AppHandle, progress: &Progress) {
    let Ok(memory) = data_dir(app).map(|d| d.join("hashes.bin")) else {
        return;
    };
    if let Ok(cache) = hashes(app, &memory) {
        keep_with(app, progress, cache, memory);
    }
}

/// The same for a search, which has also read files: that is kept in `memory` first.
pub fn keep_with(
    app: &tauri::AppHandle,
    progress: &Progress,
    cache: Arc<HashCache>,
    memory: PathBuf,
) {
    // One after the other: each reads what is there, and writes what is new.
    static ONE: Mutex<()> = Mutex::new(());
    let (app, progress) = (app.clone(), progress.clone());
    std::thread::spawn(move || {
        let _one = ONE.lock();
        let _ = cache.save_if_changed(&memory);
        let Ok(data) = data_dir(&app) else { return };
        match remember(&progress, &data, Some(&cache)) {
            Ok(kept) if kept.is_empty() => {}
            // What cannot be remembered is said where that was asked for alone: each
            // scan of a network drive would say it again.
            Ok(_) => {
                let _ = app.emit("remembered", None::<String>);
            }
            Err(e) => {
                let _ = app.emit("remembered", Some(e.to_string()));
            }
        }
    });
}

#[tauri::command]
pub async fn drives_remembered(app: tauri::AppHandle) -> Result<Vec<Drive>, String> {
    blocking(move || Ok(remembered_drives(&data_dir(&app)?))).await
}

/// Forget the drive with that id; those that are left.
#[tauri::command]
pub async fn drive_forget(app: tauri::AppHandle, id: String) -> Result<Vec<Drive>, String> {
    blocking(move || {
        let data = data_dir(&app)?;
        forget_drive(&data, &id).map_err(text)?;
        Ok(remembered_drives(&data))
    })
    .await
}

/// What is looked for by name.
#[derive(Deserialize)]
pub struct Wanted {
    name: String,
    /// "file" or "dir"; both where it is neither.
    only: Option<diskghost_core::Kind>,
    min_size: u64,
    top: usize,
}

/// Search the names on all drives that are remembered, as job `run`.
#[tauri::command]
pub async fn find_on_all(
    app: tauri::AppHandle,
    run: u64,
    wanted: Wanted,
) -> Result<FoundEverywhere, String> {
    let running = Running::start(&app, run);
    blocking(move || {
        let query = Query {
            pattern: wanted.name,
            only: wanted.only,
            min_size: wanted.min_size,
            top: wanted.top,
            ..Query::default()
        };
        find_everywhere(&data_dir(&app)?, &query, &running.progress).map_err(text)
    })
    .await
}

/// What a search for duplicates over all drives found.
#[derive(Serialize)]
pub struct FoundOnAll {
    #[serde(flatten)]
    found: Found,
    /// Copies that are not proven, as one of the drives is not there.
    likely: Alikes,
    same_size: Alikes,
    drives: Vec<Drive>,
    unreadable: Vec<String>,
}

/// Search all drives that are remembered for duplicates, as job `job`. What is proven
/// to be equal is looked at like what a search of one folder finds.
#[tauri::command]
pub async fn dupes_on_all(
    app: tauri::AppHandle,
    job: u64,
    opts: WalkOpts,
) -> Result<FoundOnAll, String> {
    let running = Running::start(&app, job);
    blocking(move || {
        let data = data_dir(&app)?;
        let memory = data.join("hashes.bin");
        let cache = hashes(&app, &memory)?;
        let plan = PlanOptions {
            walk: diskghost_core::Options {
                threads: opts.threads,
                ..diskghost_core::Options::default()
            },
            ..PlanOptions::default()
        };
        let file = Scratch(scratch(&app)?);
        let done = cache.saving_while(&memory, HASH_SAVE_INTERVAL, || {
            find_duplicates_everywhere(&data, &file.0, &plan, &running.progress, Some(&cache))
        });
        drop(running);
        let _ = cache.save_if_changed(&memory);
        let done = done.map_err(text)?;
        let preview = Preview::open(&file.0, true).map_err(text)?;
        let found = found(&preview);
        keep_preview(&app, job, preview)?;
        Ok(FoundOnAll {
            found,
            likely: done.likely,
            same_size: done.same_size,
            drives: done.drives,
            unreadable: done.unreadable,
        })
    })
    .await
}
