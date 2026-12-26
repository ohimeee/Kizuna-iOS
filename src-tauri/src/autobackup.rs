//! Automatic backups: every `hours` (More -> Data), a .tachibk is written to `<app data>/backups`
//! as `kizuna_auto_<ms>.tachibk`, keeping the newest `keep`. The app checks when it starts and
//! comes back to the front; More lists them to save elsewhere or restore.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::Serialize;

const PREFIX: &str = "kizuna_auto_";
const EXT: &str = ".tachibk";

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AutoBackup {
    pub name: String,
    /// When it was made (ms).
    pub date: i64,
    pub size: u64,
}

/// The time an automatic backup's file name carries, if it is one.
fn stamp(name: &str) -> Option<i64> {
    name.strip_prefix(PREFIX)?.strip_suffix(EXT)?.parse().ok()
}

/// The automatic backups in `dir`, newest first.
pub fn list(dir: &Path) -> Vec<AutoBackup> {
    let mut out: Vec<AutoBackup> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let date = stamp(&name)?;
            Some(AutoBackup { size: e.metadata().map(|m| m.len()).unwrap_or(0), name, date })
        })
        .collect();
    out.sort_by(|a, b| b.date.cmp(&a.date));
    out
}

/// Whether a new backup is due: none yet, or the newest is at least `hours` old. 0 = off.
pub fn due(existing: &[AutoBackup], hours: u32, now: i64) -> bool {
    hours > 0 && existing.first().is_none_or(|b| now - b.date >= i64::from(hours) * 3_600_000)
}

/// Writes a new backup made at `now` and deletes all but the newest `keep`.
pub fn write(dir: &Path, bytes: &[u8], now: i64, keep: usize) -> Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(format!("{PREFIX}{now}{EXT}"));
    std::fs::write(&path, bytes)?;
    for old in list(dir).into_iter().skip(keep.max(1)) {
        let _ = std::fs::remove_file(dir.join(old.name));
    }
    Ok(path)
}

/// The file of a listed backup (only names this module made, nothing outside `dir`).
pub fn file(dir: &Path, name: &str) -> Result<PathBuf> {
    anyhow::ensure!(stamp(name).is_some(), "not an automatic backup: {name}");
    Ok(dir.join(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn due_writes_and_prunes() {
        let dir = std::env::temp_dir().join(format!("kizuna-autobackup-{}", crate::db::now_ms()));
        assert!(due(&list(&dir), 24, 1_000), "nothing yet");
        assert!(!due(&list(&dir), 0, 1_000), "off");
        for t in [1_000, 2_000, 3_000, 4_000] {
            write(&dir, b"x", t, 3).unwrap();
        }
        std::fs::write(dir.join("notes.txt"), "ignored").unwrap();
        let names: Vec<i64> = list(&dir).iter().map(|b| b.date).collect();
        assert_eq!(names, vec![4_000, 3_000, 2_000], "newest 3 kept, other files ignored");
        assert!(!due(&list(&dir), 1, 4_000 + 3_599_999));
        assert!(due(&list(&dir), 1, 4_000 + 3_600_000));
        assert!(file(&dir, "../kizuna.db").is_err());
        assert!(file(&dir, "kizuna_auto_4000.tachibk").is_ok());
        let _ = std::fs::remove_dir_all(dir);
    }
}
