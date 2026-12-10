//! Where things live: the person's known folders (they may be moved to OneDrive) and
//! `%LocalAppData%\Cluvori`.

use std::path::PathBuf;
use windows::core::GUID;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_LocalAppData,
    FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Videos, SHGetKnownFolderPath, KF_FLAG_DEFAULT,
};

fn known(id: &GUID) -> Option<PathBuf> {
    // SAFETY: Windows allocates the string; it is copied and freed here.
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}

/// Desktop, Documents, Downloads, Pictures, Videos, Music (spec 6), the ones that exist.
pub fn default_folders() -> Vec<String> {
    [
        FOLDERID_Desktop,
        FOLDERID_Documents,
        FOLDERID_Downloads,
        FOLDERID_Pictures,
        FOLDERID_Videos,
        FOLDERID_Music,
    ]
    .iter()
    .filter_map(known)
    .filter(|p| p.is_dir())
    .map(|p| p.display().to_string())
    .collect()
}

/// Pictures and Videos only: look mode never starts on Desktop or Downloads (spec 7.2).
pub fn default_look_folders() -> Vec<String> {
    [FOLDERID_Pictures, FOLDERID_Videos]
        .iter()
        .filter_map(known)
        .filter(|p| p.is_dir())
        .map(|p| p.display().to_string())
        .collect()
}

/// `%LocalAppData%\Cluvori`: settings, log, index.
pub fn data_dir() -> PathBuf {
    known(&FOLDERID_LocalAppData)
        .unwrap_or_else(std::env::temp_dir)
        .join("Cluvori")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_folders_resolve() {
        assert!(!default_folders().is_empty());
        assert!(data_dir().ends_with("Cluvori"));
    }
}
