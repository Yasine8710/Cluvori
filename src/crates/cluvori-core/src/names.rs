//! The in-memory list of file names (architecture 3; issues #6, #7): path, name, size, date and
//! the folded words used for matching. About 2 MB for 27,000 files; rebuilt by a walk at start.

use crate::normalize::name_words;
use serde::Serialize;
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    pub path: String,
    pub name: String,
    /// Lower case, no dot.
    pub ext: String,
    pub size: u64,
    /// Unix seconds.
    pub mtime: i64,
    /// Online-only cloud file: found by name, never opened for reading.
    pub cloud: bool,
    /// Index of the searched folder it lives in.
    pub root: u8,
    #[serde(skip)]
    pub words: Vec<String>,
    /// Words of the folder holding the file, for "invoices march" when the folder is Invoices.
    #[serde(skip)]
    pub folder_words: Vec<String>,
}

impl Entry {
    pub fn new(path: String, size: u64, mtime: i64, cloud: bool, root: u8) -> Self {
        let (dir, name) = match path.rfind(['\\', '/']) {
            Some(i) => (&path[..i], &path[i + 1..]),
            None => ("", path.as_str()),
        };
        let ext = name
            .rfind('.')
            .filter(|&i| i > 0)
            .map(|i| name[i + 1..].to_ascii_lowercase())
            .unwrap_or_default();
        let folder = dir.rsplit(['\\', '/']).next().unwrap_or("");
        Self {
            words: name_words(name),
            folder_words: name_words(folder),
            name: name.to_string(),
            ext,
            size,
            mtime,
            cloud,
            root,
            path,
        }
    }
}

#[derive(Default)]
pub struct NameIndex {
    entries: Vec<Entry>,
    by_path: HashMap<String, usize>,
}

/// Paths compare without case, as on Windows.
fn key(path: &str) -> String {
    path.to_lowercase()
}

impl NameIndex {
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Position in `entries()` of this path.
    pub fn position(&self, path: &str) -> Option<usize> {
        self.by_path.get(&key(path)).copied()
    }

    pub fn get(&self, path: &str) -> Option<&Entry> {
        self.by_path.get(&key(path)).map(|&i| &self.entries[i])
    }

    /// Adds or replaces by path.
    pub fn upsert(&mut self, e: Entry) {
        match self.by_path.get(&key(&e.path)) {
            Some(&i) => self.entries[i] = e,
            None => {
                self.by_path.insert(key(&e.path), self.entries.len());
                self.entries.push(e);
            }
        }
    }

    pub fn remove(&mut self, path: &str) -> bool {
        let Some(i) = self.by_path.remove(&key(path)) else {
            return false;
        };
        self.entries.swap_remove(i);
        if let Some(moved) = self.entries.get(i) {
            self.by_path.insert(key(&moved.path), i);
        }
        true
    }

    /// Removes every file under `dir` (a deleted or rescanned folder). Returns how many.
    pub fn remove_under(&mut self, dir: &str) -> usize {
        let prefix = key(dir.trim_end_matches(['\\', '/'])) + "\\";
        let before = self.entries.len();
        self.entries.retain(|e| !key(&e.path).starts_with(&prefix));
        if self.entries.len() != before {
            self.reindex();
        }
        before - self.entries.len()
    }

    /// Replaces everything (a fresh walk).
    pub fn replace(&mut self, entries: Vec<Entry>) {
        self.entries = entries;
        self.reindex();
    }

    fn reindex(&mut self) {
        self.by_path = self
            .entries
            .iter()
            .enumerate()
            .map(|(i, e)| (key(&e.path), i))
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(p: &str) -> Entry {
        Entry::new(p.into(), 1, 0, false, 0)
    }

    #[test]
    fn entry_parts() {
        let x = e(r"C:\Users\a\Invoices\Facture_Orange.PDF");
        assert_eq!(x.name, "Facture_Orange.PDF");
        assert_eq!(x.ext, "pdf");
        assert_eq!(x.folder_words, vec!["invoices"]);
        assert!(x.words.contains(&"orange".to_string()));
        assert_eq!(e(r"C:\a\.gitignore").ext, "", "dot files have no extension");
        assert_eq!(e(r"C:\a\Makefile").ext, "");
    }

    #[test]
    fn upsert_remove_keep_the_map_right() {
        let mut n = NameIndex::default();
        for p in [r"C:\a\1.txt", r"C:\a\2.txt", r"C:\b\3.txt"] {
            n.upsert(e(p));
        }
        n.upsert(e(r"C:\A\1.TXT"));
        assert_eq!(n.len(), 3, "same path in other case replaces");
        assert!(n.remove(r"C:\a\1.txt"));
        assert!(!n.remove(r"C:\a\1.txt"));
        assert!(n.get(r"C:\a\2.txt").is_some() && n.get(r"C:\b\3.txt").is_some());
        assert_eq!(n.remove_under(r"C:\a"), 1);
        assert_eq!(n.len(), 1);
        assert!(n.get(r"c:\B\3.txt").is_some());
    }
}
