//! `%LocalAppData%\Cluvori\settings.json` (spec 6, 7; issue #5). Versioned; a broken file is kept
//! as `settings.json.bad` and defaults are used.

use serde::{Deserialize, Serialize};
use std::path::Path;

pub const VERSION: u32 = 1;

/// Shortcut values besides a recorded combo such as `Ctrl+Shift+F` (spec 4.4).
pub const DOUBLE_CTRL: &str = "double-ctrl";
pub const DOUBLE_SHIFT: &str = "double-shift";
pub const DOUBLE_ALT: &str = "double-alt";
pub const OFF: &str = "off";

/// Motion in every window (issue #58): full, calm (fades without bounces) or off.
pub const MOTIONS: &[&str] = &["full", "calm", "off"];
/// Colour themes (issue #59); the first is the default and follows Windows light or dark.
pub const THEMES: &[&str] = &["sun", "night", "paper", "moss", "tide", "ember"];
/// Search bar styles (issue #60): the owl capsule (default) or the lens with a preview pane.
pub const BARS: &[&str] = &["capsule", "lens"];

/// Folder and file names never walked (spec 6). Compared case-insensitively to one path part.
pub const DEFAULT_EXCLUSIONS: &[&str] = &[
    "AppData",
    "node_modules",
    ".git",
    "$Recycle.Bin",
    "__pycache__",
    ".venv",
    ".cache",
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub version: u32,
    /// Folders searched by name and content.
    pub folders: Vec<String>,
    /// Path parts that are skipped wherever they appear.
    pub exclusions: Vec<String>,
    pub shortcut: String,
    /// Ignore the double tap while a full-screen game or video is in front.
    pub ignore_fullscreen: bool,
    pub start_with_windows: bool,
    pub onboarded: bool,
    /// Read the text inside documents (spec 5, content mode).
    pub content_search: bool,
    /// Look mode: photos described by Gemini (spec 7.2). Off until the person agrees.
    pub look_enabled: bool,
    pub look_folders: Vec<String>,
    /// Pictures per request (issue #15 measures the best size).
    pub look_batch: usize,
    /// Most look requests a day, leaving room in the free limit for described searches.
    pub look_daily_cap: i64,
    pub model: String,
    /// "Listary uses the same keys" was shown once.
    pub listary_warned: bool,
    /// One of `MOTIONS`.
    pub motion: String,
    /// One of `THEMES`.
    pub theme: String,
    /// One of `BARS`.
    pub bar: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: VERSION,
            folders: Vec::new(),
            exclusions: DEFAULT_EXCLUSIONS.iter().map(|s| s.to_string()).collect(),
            shortcut: DOUBLE_CTRL.into(),
            ignore_fullscreen: true,
            start_with_windows: false,
            onboarded: false,
            content_search: true,
            look_enabled: false,
            look_folders: Vec::new(),
            look_batch: 8,
            look_daily_cap: 100,
            model: crate::DEFAULT_MODEL.into(),
            listary_warned: false,
            motion: MOTIONS[0].into(),
            theme: THEMES[0].into(),
            bar: BARS[0].into(),
        }
    }
}

impl Settings {
    /// Defaults with the person's own folders (known folders come from Windows).
    pub fn with_folders(folders: Vec<String>, look_folders: Vec<String>) -> Self {
        Self {
            folders,
            look_folders,
            ..Self::default()
        }
    }

    /// Reads settings; a missing file gives `defaults`, a broken one is kept as `.bad`.
    pub fn load(path: &Path, defaults: Settings) -> Settings {
        let Ok(text) = std::fs::read_to_string(path) else {
            return defaults;
        };
        match serde_json::from_str::<Settings>(&text) {
            Ok(mut s) => {
                if s.folders.is_empty() {
                    s.folders = defaults.folders;
                }
                if s.look_folders.is_empty() {
                    s.look_folders = defaults.look_folders;
                }
                s.version = VERSION;
                s
            }
            Err(_) => {
                let _ = std::fs::rename(path, path.with_extension("json.bad"));
                defaults
            }
        }
    }

    /// Writes through a temp file so a crash never leaves half a file.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(&tmp, text)?;
        std::fs::rename(tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> std::path::PathBuf {
        let d =
            std::env::temp_dir().join(format!("cluvori-settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn missing_file_gives_defaults_with_folders() {
        let d = dir("missing");
        let def = Settings::with_folders(vec!["C:\\Users\\a\\Documents".into()], vec![]);
        let s = Settings::load(&d.join("settings.json"), def.clone());
        assert_eq!(s, def);
        assert_eq!(s.shortcut, DOUBLE_CTRL);
        assert!(!s.look_enabled, "look mode is off until consent");
    }

    #[test]
    fn save_then_load_round_trips() {
        let d = dir("round");
        let p = d.join("settings.json");
        let mut s = Settings::with_folders(vec!["C:\\x".into()], vec!["C:\\p".into()]);
        s.shortcut = "Ctrl+Shift+F".into();
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p, Settings::default()), s);
    }

    #[test]
    fn broken_file_is_kept_as_bad_and_defaults_are_used() {
        let d = dir("bad");
        let p = d.join("settings.json");
        std::fs::write(&p, "{ not json").unwrap();
        let s = Settings::load(&p, Settings::default());
        assert_eq!(s, Settings::default());
        assert!(d.join("settings.json.bad").exists());
        assert!(!p.exists());
    }

    #[test]
    fn unknown_and_missing_fields_are_tolerated() {
        let d = dir("partial");
        let p = d.join("settings.json");
        std::fs::write(&p, r#"{"shortcut":"double-shift","future":1}"#).unwrap();
        let def = Settings::with_folders(vec!["C:\\d".into()], vec![]);
        let s = Settings::load(&p, def);
        assert_eq!(s.shortcut, DOUBLE_SHIFT);
        assert_eq!(
            s.folders,
            vec!["C:\\d".to_string()],
            "empty folders fall back"
        );
    }
}
