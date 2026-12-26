//! Font files the user added for the novel reader, in `<app data>/fonts`. A font is known by its
//! file name, which is also what the reader's `fontFamily` setting holds ("custom:<file>").

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};

/// Plenty for any font with full Chinese, Japanese and Korean, and small enough to hand to the page.
const MAX_BYTES: usize = 30 * 1024 * 1024;

/// The extension that fits the file's contents; None when it isn't a font a webview can use.
fn extension(bytes: &[u8]) -> Option<&'static str> {
    match bytes.get(..4)? {
        [0, 1, 0, 0] | b"true" => Some("ttf"),
        b"OTTO" => Some("otf"),
        b"wOFF" => Some("woff"),
        b"wOF2" => Some("woff2"),
        _ => None,
    }
}

/// `file` in `dir`, refusing names that lead out of it.
fn path(dir: &Path, file: &str) -> Result<PathBuf> {
    ensure!(!file.is_empty() && !file.starts_with('.') && !file.contains(['/', '\\', ':']), "bad font name: {file}");
    Ok(dir.join(file))
}

/// File names, A to Z.
pub fn list(dir: &Path) -> Result<Vec<String>> {
    if !dir.is_dir() {
        return Ok(vec![]);
    }
    let mut files: Vec<String> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|f| !f.ends_with(".part"))
        .collect();
    files.sort_by_key(|f| f.to_lowercase());
    Ok(files)
}

/// Saves a font under its own name (cleaned up) and returns the file name. The same name again
/// replaces it.
pub fn add(dir: &Path, name: &str, bytes: &[u8]) -> Result<String> {
    let ext = extension(bytes).context("that file isn't a font Kizuna can use (TTF, OTF, WOFF or WOFF2)")?;
    ensure!(bytes.len() <= MAX_BYTES, "that font is too big ({} MB, the limit is {} MB)", bytes.len() >> 20, MAX_BYTES >> 20);
    let stem = match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => name,
    };
    let clean: String = stem.chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '-' }).take(60).collect();
    let clean = clean.trim_matches([' ', '-']);
    let file = format!("{}.{ext}", if clean.is_empty() { "Font" } else { clean });
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("{file}.part"));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path(dir, &file)?)?;
    Ok(file)
}

pub fn read(dir: &Path, file: &str) -> Result<Vec<u8>> {
    std::fs::read(path(dir, file)?).with_context(|| format!("reading the font {file}"))
}

pub fn remove(dir: &Path, file: &str) -> Result<()> {
    std::fs::remove_file(path(dir, file)?).with_context(|| format!("removing the font {file}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_fonts_by_name_and_refuses_other_files() {
        let dir = std::env::temp_dir().join(format!("kizuna-test-fonts-{}", crate::db::now_ms()));
        assert!(list(&dir).unwrap().is_empty());
        let ttf = [&[0u8, 1, 0, 0][..], b"rest"].concat();
        assert_eq!(add(&dir, "Open Dyslexic-Regular.ttf", &ttf).unwrap(), "Open Dyslexic-Regular.ttf");
        assert_eq!(add(&dir, "../../evil.zip", b"OTTOrest").unwrap(), "evil.otf", "the contents decide the type");
        assert_eq!(add(&dir, "明朝.woff2", b"wOF2rest").unwrap(), "明朝.woff2");
        assert_eq!(list(&dir).unwrap(), ["evil.otf", "Open Dyslexic-Regular.ttf", "明朝.woff2"]);
        assert_eq!(read(&dir, "evil.otf").unwrap(), b"OTTOrest");
        assert!(add(&dir, "picture.ttf", b"\x89PNG....").is_err());
        assert!(add(&dir, "empty.ttf", b"").is_err());
        for bad in ["../kizuna.db", "..", "", "a\\b", "C:x"] {
            assert!(read(&dir, bad).is_err() && remove(&dir, bad).is_err(), "{bad}");
        }
        remove(&dir, "evil.otf").unwrap();
        assert_eq!(list(&dir).unwrap().len(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }
}
