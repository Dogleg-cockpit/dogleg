//! Where the game is installed: the LIVE folder that holds the build manifest
//! named in the configuration. Setup.ps1 finds it and writes it down.
use std::{
    path::{Path, PathBuf},
    sync::OnceLock,
};

static LIVE: OnceLock<PathBuf> = OnceLock::new();

/// Called once at the start, before anything reads the game's files.
pub fn set(manifest: &str) {
    if let Some(live) = folder(manifest) {
        let _ = LIVE.set(live);
    }
}
/// The tests name no real manifest. They get the folder beside Dogleg.
fn folder(manifest: &str) -> Option<PathBuf> {
    Path::new(manifest).parent().filter(|p| !p.as_os_str().is_empty()).map(Path::to_owned)
}
/// A file or folder in the game's LIVE folder.
pub fn file(name: &str) -> PathBuf {
    LIVE.get().map_or(Path::new("../StarCitizen/LIVE"), PathBuf::as_path).join(name)
}
pub fn log() -> PathBuf {
    file("Game.log")
}
pub fn old_logs() -> PathBuf {
    file("logbackups")
}
/// Where the daily copies go when the configuration names no folder. Dogleg
/// in a folder of another name, such as a second copy on this PC, gets its own,
/// so that one copy never writes over the records of the other.
/// Restore-Backup.ps1 and Restore-Bindings.ps1 follow the same rule.
pub fn backups() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("USERPROFILE")?);
    Some(home.join(backups_of(&std::env::current_dir().ok()?)))
}
fn backups_of(root: &Path) -> String {
    match root.file_name().map(|n| n.to_string_lossy()) {
        Some(name) if !name.eq_ignore_ascii_case("Dogleg") => format!("Dogleg backups ({name})"),
        _ => "Dogleg backups".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn beside_the_manifest() {
        assert_eq!(folder("D:/Any/StarCitizen/LIVE/build_manifest.id"), Some("D:/Any/StarCitizen/LIVE".into()));
        assert_eq!(folder("unused"), None);
        assert_eq!(file("Game.log"), Path::new("../StarCitizen/LIVE/Game.log"));
    }
    #[test]
    fn each_copy_has_its_own_backups() {
        assert_eq!(backups_of(Path::new("E:/Any/dogleg")), "Dogleg backups");
        assert_eq!(backups_of(Path::new("E:/Any/Dogleg-public")), "Dogleg backups (Dogleg-public)");
    }
}
