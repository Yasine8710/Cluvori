//! The folder walk (spec 6; issue #6): names, sizes and dates of every file in the searched
//! folders. Skips hidden and system items, excluded names, links (no loops), and folders full of
//! one kind of file (render frames, caches).

use cluvori_core::names::Entry;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

pub(crate) const HIDDEN: u32 = 0x2;
pub(crate) const SYSTEM: u32 = 0x4;
pub(crate) const DIRECTORY: u32 = 0x10;
pub(crate) const REPARSE_POINT: u32 = 0x400;
pub(crate) const OFFLINE: u32 = 0x1000;
pub(crate) const RECALL_ON_OPEN: u32 = 0x40000;
pub(crate) const RECALL_ON_DATA_ACCESS: u32 = 0x400000;
/// More files than this of one extension in one folder: a dump, not a person's files.
pub const DUMP_LIMIT: usize = 5_000;
pub const MAX_ENTRIES: usize = 1_500_000;
const BATCH: usize = 2_000;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Stats {
    pub files: usize,
    pub dirs: usize,
    pub skipped_dirs: usize,
    pub errors: usize,
}

/// Rules shared by the walk and the watcher.
pub struct Rules {
    excluded: Vec<String>,
}

impl Rules {
    pub fn new(exclusions: &[String]) -> Self {
        Self {
            excluded: exclusions.iter().map(|s| s.trim().to_lowercase()).collect(),
        }
    }

    pub fn excluded_name(&self, name: &str) -> bool {
        let n = name.to_lowercase();
        self.excluded.contains(&n)
    }

    /// True when any folder part of `path` below `root` is excluded.
    pub fn excluded_path(&self, root: &Path, path: &Path) -> bool {
        path.strip_prefix(root).is_ok_and(|rel| {
            rel.components()
                .any(|c| self.excluded_name(&c.as_os_str().to_string_lossy()))
        })
    }
}

/// Roots without duplicates or roots inside other roots (Pictures inside a moved Documents).
pub fn distinct_roots(roots: &[String]) -> Vec<(u8, PathBuf)> {
    let mut out: Vec<(u8, PathBuf)> = Vec::new();
    for (i, r) in roots.iter().enumerate() {
        let p = PathBuf::from(r);
        let lower = r.to_lowercase();
        let inside = roots.iter().enumerate().any(|(j, o)| {
            let o = o.to_lowercase();
            j != i
                && (lower.starts_with(&(o.trim_end_matches('\\').to_string() + "\\"))
                    || (o == lower && j < i))
        });
        if !inside && p.is_dir() {
            out.push((i.min(255) as u8, p));
        }
    }
    out
}

pub(crate) fn unix(ft: u64) -> i64 {
    (ft / 10_000_000) as i64 - 11_644_473_600
}

/// Walks `roots`, sending entries in batches to `sink` as it goes, so search works on what is
/// ready. Stops early when `cancel` is set.
pub fn walk(
    roots: &[String],
    rules: &Rules,
    cancel: &AtomicBool,
    sink: &mut dyn FnMut(Vec<Entry>, &Stats),
) -> Stats {
    walk_roots(distinct_roots(roots), rules, cancel, sink)
}

/// Walks folders already paired with their root index (a rescan of one folder uses this).
pub fn walk_roots(
    roots: Vec<(u8, PathBuf)>,
    rules: &Rules,
    cancel: &AtomicBool,
    sink: &mut dyn FnMut(Vec<Entry>, &Stats),
) -> Stats {
    let mut stats = Stats::default();
    let mut batch = Vec::with_capacity(BATCH);
    for (root_ix, root) in roots {
        let mut stack = vec![root];
        while let Some(dir) = stack.pop() {
            if cancel.load(Ordering::Relaxed) || stats.files >= MAX_ENTRIES {
                break;
            }
            walk_one(&dir, root_ix, rules, &mut stack, &mut batch, &mut stats);
            if batch.len() >= BATCH {
                sink(std::mem::take(&mut batch), &stats);
            }
        }
    }
    sink(batch, &stats);
    stats
}

/// Reads one folder level: files go to `out`, kept subfolders to `stack`.
fn walk_one(
    dir: &Path,
    root: u8,
    rules: &Rules,
    stack: &mut Vec<PathBuf>,
    out: &mut Vec<Entry>,
    stats: &mut Stats,
) {
    let Ok(read) = std::fs::read_dir(dir) else {
        stats.errors += 1;
        return;
    };
    stats.dirs += 1;
    let mut files = Vec::new();
    let mut per_ext: std::collections::HashMap<String, usize> = Default::default();
    for item in read {
        let Ok(item) = item else {
            stats.errors += 1;
            continue;
        };
        let Ok(meta) = item.metadata() else {
            stats.errors += 1;
            continue;
        };
        let attrs = meta.file_attributes();
        let name = item.file_name().to_string_lossy().to_string();
        if attrs & (HIDDEN | SYSTEM) != 0 || rules.excluded_name(&name) {
            if attrs & DIRECTORY != 0 {
                stats.skipped_dirs += 1;
            }
            continue;
        }
        let cloud = attrs & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0;
        let is_dir = attrs & DIRECTORY != 0;
        // Junctions and links are not followed: no loops, no walking other drives. Cloud
        // placeholders are reparse points too, and are kept.
        if attrs & REPARSE_POINT != 0 && !cloud {
            if is_dir {
                stats.skipped_dirs += 1;
            }
            continue;
        }
        if is_dir {
            stack.push(item.path());
            continue;
        }
        let ext = name
            .rfind('.')
            .map(|i| name[i + 1..].to_ascii_lowercase())
            .unwrap_or_default();
        *per_ext.entry(ext).or_default() += 1;
        files.push((
            item.path(),
            meta.file_size(),
            unix(meta.last_write_time()),
            cloud,
        ));
    }
    if per_ext.values().any(|&n| n > DUMP_LIMIT) {
        // A frame or cache dump: skip the whole folder, its subfolders too.
        stats.skipped_dirs += 1;
        stack.retain(|p| !p.starts_with(dir));
        return;
    }
    stats.files += files.len();
    out.extend(files.into_iter().map(|(p, size, mtime, cloud)| {
        Entry::new(p.display().to_string(), size, mtime, cloud, root)
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("cluvori-walk-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn touch(p: &Path) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, b"x").unwrap();
    }

    fn all(roots: &[String], rules: &Rules) -> (Vec<Entry>, Stats) {
        let mut got = Vec::new();
        let stats = walk(roots, rules, &AtomicBool::new(false), &mut |b, _| {
            got.extend(b)
        });
        (got, stats)
    }

    #[test]
    fn finds_unicode_skips_hidden_excluded_and_links() {
        let d = tmp("mix");
        touch(&d.join("résumé.pdf"));
        touch(&d.join("فاتورة.docx"));
        touch(&d.join("Sub").join("deep").join("a.txt"));
        touch(&d.join("node_modules").join("x.js"));
        touch(&d.join("hidden.txt"));
        Command::new("attrib")
            .arg("+h")
            .arg(d.join("hidden.txt"))
            .status()
            .unwrap();
        // A junction pointing back up: must not loop.
        let made = Command::new("cmd")
            .raw_arg(format!(
                "/c mklink /J \"{}\" \"{}\"",
                d.join("Sub").join("loop").display(),
                d.display()
            ))
            .output()
            .unwrap();
        assert!(made.status.success(), "junction not made");
        let rules = Rules::new(&["node_modules".to_string()]);
        let (got, stats) = all(&[d.display().to_string()], &rules);
        let mut names: Vec<_> = got.iter().map(|e| e.name.clone()).collect();
        names.sort();
        assert_eq!(names, vec!["a.txt", "résumé.pdf", "فاتورة.docx"]);
        assert_eq!(stats.files, 3);
        assert!(
            stats.skipped_dirs >= 2,
            "node_modules and the junction: {stats:?}"
        );
    }

    #[test]
    fn dump_folders_are_skipped() {
        let d = tmp("dump");
        let frames = d.join("render");
        std::fs::create_dir_all(&frames).unwrap();
        for i in 0..(DUMP_LIMIT + 1) {
            std::fs::write(frames.join(format!("f{i:05}.png")), b"").unwrap();
        }
        touch(&frames.join("inner").join("keep-not.txt"));
        touch(&d.join("real.docx"));
        let (got, _) = all(&[d.display().to_string()], &Rules::new(&[]));
        let names: Vec<_> = got.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["real.docx"]);
    }

    #[test]
    fn nested_and_repeated_roots_walk_once() {
        let d = tmp("roots");
        touch(&d.join("Docs").join("Pics").join("p.jpg"));
        let roots = [
            d.join("Docs").display().to_string(),
            d.join("Docs").join("Pics").display().to_string(),
            d.join("Docs").display().to_string(),
        ];
        let (got, _) = all(&roots, &Rules::new(&[]));
        assert_eq!(got.len(), 1);
    }

    #[test]
    fn excluded_path_checks_every_part_below_root() {
        let r = Rules::new(&["AppData".to_string()]);
        let root = Path::new(r"C:\Users\a");
        assert!(r.excluded_path(root, Path::new(r"C:\Users\a\AppData\x\y.txt")));
        assert!(!r.excluded_path(root, Path::new(r"C:\Users\a\Docs\appdata.txt.bak\z")));
    }
}

#[cfg(test)]
mod bench {
    use super::*;

    /// Times a walk of this PC's real folders: `cargo test -p cluvori-win -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn walk_real_folders() {
        let roots = crate::folders::default_folders();
        let rules = Rules::new(
            &cluvori_core::settings::DEFAULT_EXCLUSIONS
                .iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>(),
        );
        let t = std::time::Instant::now();
        let mut n = 0;
        let stats = walk(&roots, &rules, &AtomicBool::new(false), &mut |b, _| {
            n += b.len()
        });
        println!("walk: {n} files, {stats:?}, {} ms", t.elapsed().as_millis());
    }
}

#[cfg(test)]
mod extract_bench {
    use super::*;

    /// Reads the text of up to 300 real documents per type on this PC, counts only:
    /// `cargo test -p cluvori-win --release extract_real -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn extract_real_files() {
        let roots = crate::folders::default_folders();
        let mut files = Vec::new();
        walk(
            &roots,
            &Rules::new(&[]),
            &AtomicBool::new(false),
            &mut |b, _| files.extend(b),
        );
        let mut per: std::collections::BTreeMap<String, (usize, usize, u128)> = Default::default();
        for e in files
            .iter()
            .filter(|e| cluvori_core::extract::readable(&e.ext) && !e.cloud && e.size < 300 << 20)
        {
            let slot = per.entry(e.ext.clone()).or_default();
            if slot.0 >= 300 {
                continue;
            }
            let t = std::time::Instant::now();
            let ok = std::fs::read(&e.path)
                .ok()
                .and_then(|b| cluvori_core::extract::extract(&e.ext, &b))
                .is_some();
            slot.0 += 1;
            slot.1 += usize::from(ok);
            slot.2 += t.elapsed().as_millis();
        }
        for (ext, (n, ok, ms)) in per {
            println!("{ext:>5}: {ok}/{n} with text, {ms} ms total");
        }
    }
}
