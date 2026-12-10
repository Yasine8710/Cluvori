//! Keeps the name list (issue #6): a background walk at start, batches added as they come so
//! search works on what is ready, then the complete list replaces the old one.

use crate::{lock, AppState};
use cluvori_core::names::NameIndex;
use cluvori_win::walk::{distinct_roots, walk, Rules};
use cluvori_win::watch::{self, Change};
use cluvori_win::{power, walk as w};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::sync::RwLock;
use std::time::Duration;
use std::time::Instant;
use tauri::{AppHandle, Emitter, Manager};

#[derive(Default)]
pub struct Names {
    pub index: RwLock<NameIndex>,
    pub scanning: AtomicBool,
    /// Files in the last complete walk, to show "12,400 of about 27,000".
    pub last_total: AtomicUsize,
    pub cancel: AtomicBool,
    /// Dropping it stops watching (when the folders change).
    pub watcher: Mutex<Option<notify::RecommendedWatcher>>,
}

#[derive(Serialize, Clone)]
pub struct Progress {
    pub scanning: bool,
    pub files: usize,
    pub about: usize,
}

pub fn progress(n: &Names) -> Progress {
    Progress {
        scanning: n.scanning.load(Ordering::Relaxed),
        files: n.index.read().map(|i| i.len()).unwrap_or(0),
        about: n.last_total.load(Ordering::Relaxed),
    }
}

/// Walks the folders in the background. A walk already running is left alone.
pub fn rescan(app: &AppHandle) {
    let names = &app.state::<AppState>().names;
    if names.scanning.swap(true, Ordering::SeqCst) {
        return;
    }
    names.cancel.store(false, Ordering::SeqCst);
    let app = app.clone();
    std::thread::spawn(move || {
        power::below_normal();
        let state = app.state::<AppState>();
        let (roots, exclusions) = {
            let s = lock(&state.settings);
            (s.folders.clone(), s.exclusions.clone())
        };
        let rules = Rules::new(&exclusions);
        let t = Instant::now();
        let mut all = Vec::new();
        let first = state
            .names
            .index
            .read()
            .map(|i| i.is_empty())
            .unwrap_or(true);
        let stats = walk(&roots, &rules, &state.names.cancel, &mut |batch, _| {
            if first {
                if let Ok(mut idx) = state.names.index.write() {
                    for e in &batch {
                        idx.upsert(e.clone());
                    }
                }
            }
            all.extend(batch);
            let _ = app.emit("names-progress", progress(&state.names));
        });
        if !state.names.cancel.load(Ordering::SeqCst) {
            state.names.last_total.store(all.len(), Ordering::Relaxed);
            if let Ok(mut idx) = state.names.index.write() {
                idx.replace(all);
            }
        }
        state.names.scanning.store(false, Ordering::SeqCst);
        crate::content::wake(&app);
        crate::looks::wake(&app);
        state.log.event(
            "walk",
            &[
                ("files", stats.files as i64),
                ("dirs", stats.dirs as i64),
                ("skipped_dirs", stats.skipped_dirs as i64),
                ("errors", stats.errors as i64),
                ("ms", t.elapsed().as_millis() as i64),
                ("capped", (stats.files >= w::MAX_ENTRIES) as i64),
            ],
        );
        let _ = app.emit("names-progress", progress(&state.names));
    });
}

#[tauri::command]
pub fn names_status(state: tauri::State<'_, AppState>) -> Progress {
    progress(&state.names)
}

/// Watches the searched folders; changes are gathered for 2 s, then applied to the list.
pub fn watch(app: &AppHandle) {
    let state = app.state::<AppState>();
    let (roots, exclusions) = {
        let s = lock(&state.settings);
        (distinct_roots(&s.folders), s.exclusions.clone())
    };
    let (tx, rx) = std::sync::mpsc::channel::<Change>();
    *lock(&state.names.watcher) = watch::start(&roots, tx);
    let app = app.clone();
    std::thread::spawn(move || {
        let rules = Rules::new(&exclusions);
        // Ends when the watcher is dropped (its sender goes with it).
        while let Ok(first) = rx.recv() {
            std::thread::sleep(Duration::from_secs(2));
            let mut paths = Vec::new();
            let mut rescan_all = false;
            for c in std::iter::once(first).chain(rx.try_iter()) {
                match c {
                    Change::Path(p) => paths.push(p),
                    Change::Rescan => rescan_all = true,
                }
            }
            let state = app.state::<AppState>();
            if rescan_all {
                state.log.event("watch_overflow", &[]);
                rescan(&app);
                continue;
            }
            let t = Instant::now();
            let done = match state.names.index.write() {
                Ok(mut idx) => watch::apply(&mut idx, &paths, &roots, &rules),
                Err(_) => continue,
            };
            if done.added + done.removed > 0 {
                crate::content::wake(&app);
                crate::looks::wake(&app);
            }
            state.log.event(
                "watch",
                &[
                    ("paths", paths.len() as i64),
                    ("added", done.added as i64),
                    ("removed", done.removed as i64),
                    ("ms", t.elapsed().as_millis() as i64),
                ],
            );
        }
    });
}
