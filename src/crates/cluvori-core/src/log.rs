//! The private log (spec 7.1; issue #5): counts, timings and error kinds only. Every field name and
//! event name is a `&'static str` and every value a number, so a path, file name, query or
//! description cannot reach the log by construction. Rolls at 1 MB, keeps 3 files.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const MAX_BYTES: u64 = 1024 * 1024;
const KEEP: usize = 3;

pub struct Log {
    path: PathBuf,
    lock: Mutex<()>,
}

impl Log {
    pub fn new(dir: &Path) -> Self {
        let _ = std::fs::create_dir_all(dir);
        Self {
            path: dir.join("cluvori.log"),
            lock: Mutex::new(()),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// One line: `<unix seconds> <event> k=v k=v`.
    pub fn event(&self, event: &'static str, fields: &[(&'static str, i64)]) {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        self.roll();
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let mut line = format!("{secs} {event}");
        for (k, v) in fields {
            line.push_str(&format!(" {k}={v}"));
        }
        line.push('\n');
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
        {
            let _ = f.write_all(line.as_bytes());
        }
    }

    fn roll(&self) {
        let big = std::fs::metadata(&self.path).is_ok_and(|m| m.len() >= MAX_BYTES);
        if !big {
            return;
        }
        for i in (1..KEEP).rev() {
            let from = if i == 1 {
                self.path.clone()
            } else {
                self.path.with_extension(format!("log.{}", i - 1))
            };
            let _ = std::fs::rename(from, self.path.with_extension(format!("log.{i}")));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("cluvori-log-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn writes_event_and_numbers() {
        let log = Log::new(&dir("write"));
        log.event("search", &[("rows", 12), ("ms", 3)]);
        let text = std::fs::read_to_string(log.path()).unwrap();
        assert!(text.trim_end().ends_with("search rows=12 ms=3"), "{text}");
    }

    #[test]
    fn rolls_and_keeps_three_files() {
        let d = dir("roll");
        let log = Log::new(&d);
        std::fs::write(log.path(), vec![b'x'; MAX_BYTES as usize]).unwrap();
        log.event("a", &[]);
        std::fs::write(log.path(), vec![b'x'; MAX_BYTES as usize]).unwrap();
        log.event("b", &[]);
        std::fs::write(log.path(), vec![b'x'; MAX_BYTES as usize]).unwrap();
        log.event("c", &[]);
        let names: Vec<_> = std::fs::read_dir(&d)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names.len(), KEEP, "{names:?}");
        assert!(std::fs::read_to_string(log.path()).unwrap().contains(" c"));
    }
}
