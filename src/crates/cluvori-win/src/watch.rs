//! Keeps the name list fresh (issue #9): Windows reports changes in the searched folders
//! (ReadDirectoryChangesW through `notify`); the app collects them for 2 s and applies them here.

use crate::walk::{
    unix, walk_roots, Rules, DIRECTORY, DUMP_LIMIT, HIDDEN, OFFLINE, RECALL_ON_DATA_ACCESS,
    RECALL_ON_OPEN, REPARSE_POINT, SYSTEM,
};
use cluvori_core::names::{Entry, NameIndex};
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::HashMap;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Sender;

pub enum Change {
    /// Something at this path was added, changed, renamed or removed.
    Path(PathBuf),
    /// Windows lost track (buffer overflow): walk this searched folder again.
    Rescan,
}

/// Watches every root recursively until dropped.
pub fn start(roots: &[(u8, PathBuf)], tx: Sender<Change>) -> Option<RecommendedWatcher> {
    let mut w = notify::recommended_watcher(move |res: notify::Result<notify::Event>| match res {
        Ok(ev) if ev.need_rescan() => {
            let _ = tx.send(Change::Rescan);
        }
        Ok(ev) => {
            for p in ev.paths {
                let _ = tx.send(Change::Path(p));
            }
        }
        Err(_) => {
            let _ = tx.send(Change::Rescan);
        }
    })
    .ok()?;
    for (_, r) in roots {
        let _ = w.watch(r, RecursiveMode::Recursive);
    }
    Some(w)
}

fn root_of<'a>(roots: &'a [(u8, PathBuf)], p: &Path) -> Option<&'a (u8, PathBuf)> {
    roots.iter().find(|(_, r)| p.starts_with(r))
}

/// A path is skipped when it, or a folder between it and its root, is hidden, system, a link
/// or excluded by name.
fn skipped(root: &Path, p: &Path, rules: &Rules) -> bool {
    if rules.excluded_path(root, p) {
        return true;
    }
    let mut cur = p.parent();
    while let Some(dir) = cur {
        if dir == root || !dir.starts_with(root) {
            break;
        }
        let a = std::fs::symlink_metadata(dir).map_or(0, |m| m.file_attributes());
        if a & (HIDDEN | SYSTEM) != 0 || (a & REPARSE_POINT != 0 && a & CLOUD == 0) {
            return true;
        }
        cur = dir.parent();
    }
    false
}

const CLOUD: u32 = OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS;

/// Folders full of one kind of file are skipped by the walk; the watcher agrees.
fn dump(dir: &Path, cache: &mut HashMap<PathBuf, bool>) -> bool {
    *cache.entry(dir.to_path_buf()).or_insert_with(|| {
        let mut per: HashMap<String, usize> = HashMap::new();
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_lowercase();
                let ext = n
                    .rsplit_once('.')
                    .map(|(_, x)| x.to_string())
                    .unwrap_or_default();
                *per.entry(ext).or_default() += 1;
            }
        }
        per.values().any(|&n| n > DUMP_LIMIT)
    })
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Applied {
    pub added: usize,
    pub removed: usize,
}

/// Brings the list in line with what is on disk now at each changed path.
pub fn apply(
    idx: &mut NameIndex,
    paths: &[PathBuf],
    roots: &[(u8, PathBuf)],
    rules: &Rules,
) -> Applied {
    let mut out = Applied::default();
    let mut dumps = HashMap::new();
    let mut seen = std::collections::HashSet::new();
    for p in paths {
        if !seen.insert(p.clone()) {
            continue;
        }
        let Some((root_ix, root)) = root_of(roots, p) else {
            continue;
        };
        let text = p.display().to_string();
        let meta = std::fs::symlink_metadata(p);
        let Ok(meta) = meta else {
            // Gone: the file, or a folder and everything in it.
            out.removed += usize::from(idx.remove(&text)) + idx.remove_under(&text);
            continue;
        };
        let a = meta.file_attributes();
        if skipped(root, p, rules)
            || a & (HIDDEN | SYSTEM) != 0
            || rules.excluded_name(
                &p.file_name()
                    .map(|n| n.to_string_lossy())
                    .unwrap_or_default(),
            )
            || (a & REPARSE_POINT != 0 && a & CLOUD == 0)
        {
            out.removed += usize::from(idx.remove(&text)) + idx.remove_under(&text);
            continue;
        }
        if a & DIRECTORY != 0 {
            // A folder appeared or was renamed into place: read what it holds.
            out.removed += idx.remove_under(&text);
            walk_roots(
                vec![(*root_ix, p.clone())],
                rules,
                &AtomicBool::new(false),
                &mut |batch, _| {
                    out.added += batch.len();
                    for e in batch {
                        idx.upsert(e);
                    }
                },
            );
            continue;
        }
        if p.parent().is_some_and(|d| dump(d, &mut dumps)) {
            continue;
        }
        idx.upsert(Entry::new(
            text,
            meta.file_size(),
            unix(meta.last_write_time()),
            a & CLOUD != 0,
            *root_ix,
        ));
        out.added += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("cluvori-watch-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn apply_adds_renames_and_removes() {
        let d = tmp("apply");
        let roots = vec![(0u8, d.clone())];
        let rules = Rules::new(&["node_modules".to_string()]);
        let mut idx = NameIndex::default();
        let a = d.join("a.txt");
        std::fs::write(&a, "x").unwrap();
        assert_eq!(
            apply(&mut idx, std::slice::from_ref(&a), &roots, &rules).added,
            1
        );
        let b = d.join("b.txt");
        std::fs::rename(&a, &b).unwrap();
        apply(&mut idx, &[a.clone(), b.clone()], &roots, &rules);
        assert!(idx.get(&a.display().to_string()).is_none());
        assert!(idx.get(&b.display().to_string()).is_some());
        // A whole folder moved in, then deleted.
        let sub = d.join("Sub");
        std::fs::create_dir_all(sub.join("deep")).unwrap();
        std::fs::write(sub.join("deep").join("c.txt"), "x").unwrap();
        apply(&mut idx, std::slice::from_ref(&sub), &roots, &rules);
        assert_eq!(idx.len(), 2);
        std::fs::remove_dir_all(&sub).unwrap();
        apply(&mut idx, std::slice::from_ref(&sub), &roots, &rules);
        assert_eq!(idx.len(), 1);
        // Excluded folders stay out.
        let nm = d.join("node_modules").join("x.js");
        std::fs::create_dir_all(nm.parent().unwrap()).unwrap();
        std::fs::write(&nm, "x").unwrap();
        apply(&mut idx, &[nm], &roots, &rules);
        assert_eq!(idx.len(), 1);
    }

    #[test]
    fn watcher_reports_a_new_file_within_3_s() {
        let d = tmp("live");
        let (tx, rx) = std::sync::mpsc::channel();
        let roots = vec![(0u8, d.clone())];
        let _w = start(&roots, tx).expect("watcher");
        std::thread::sleep(Duration::from_millis(200));
        let f = d.join("new-file.docx");
        std::fs::write(&f, "x").unwrap();
        let t = Instant::now();
        let mut got = false;
        while t.elapsed() < Duration::from_secs(3) {
            if let Ok(Change::Path(p)) = rx.recv_timeout(Duration::from_millis(200)) {
                if p == f {
                    got = true;
                    break;
                }
            }
        }
        assert!(got, "no event for the new file");
    }
}
