//! Keeps the name list (issue #6): a background walk at start, batches added as they come so
//! search works on what is ready, then the complete list replaces the old one.

use crate::{lock, AppState};
use cluvori_core::names::NameIndex;
use cluvori_win::walk::{walk, Rules};
use cluvori_win::{power, walk as w};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::RwLock;
use std::time::Instant;
use tauri::{AppHandle, Emitter, Manager};

#[derive(Default)]
pub struct Names {
    pub index: RwLock<NameIndex>,
    pub scanning: AtomicBool,
    /// Files in the last complete walk, to show "12,400 of about 27,000".
    pub last_total: AtomicUsize,
    pub cancel: AtomicBool,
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
