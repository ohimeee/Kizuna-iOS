#![cfg_attr(target_os = "ios", allow(dead_code))]
//! Saved manga page lists: reopening a chapter within a week doesn't ask the source again. Used by
//! Android's native reader and the desktop reader; a list whose pages won't load is asked for again.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::commands::{AppState, MangaPageRef};

/// A saved page list is used this long; a chapter's pages seldom change after it's out.
pub const LIST_DAYS: u64 = 7;

/// Where chapter `id`'s list is saved, and the key (source and URL) that says it's still that chapter's.
pub fn file_and_key(s: &AppState, id: i64, source: &str, url: &str) -> (PathBuf, String) {
    (s.image_cache.join("page-lists").join(format!("{id}.json")), format!("{source}|{url}"))
}

/// The list saved for the chapter `key`, unless it's too old.
pub fn saved(file: &Path, key: &str) -> Option<Vec<MangaPageRef>> {
    let age = std::fs::metadata(file).ok()?.modified().ok()?.elapsed().ok()?;
    if age.as_secs() > LIST_DAYS * 86_400 {
        return None;
    }
    let (saved, pages): (String, Vec<MangaPageRef>) = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    (saved == key).then_some(pages)
}

pub fn save(file: &Path, key: &str, pages: &[MangaPageRef]) -> Result<()> {
    std::fs::create_dir_all(file.parent().context("no folder")?)?;
    let tmp = file.with_extension("part");
    std::fs::write(&tmp, serde_json::to_vec(&(key, pages))?)?;
    Ok(std::fs::rename(&tmp, file)?)
}

/// Desktop: a chapter's pages, from the saved list unless `fresh` (the reader asks again when a
/// saved list's pages won't load: image links can expire).
#[cfg(desktop)]
pub fn list(s: &AppState, id: i64, fresh: bool) -> Result<Vec<MangaPageRef>> {
    let chapter = s.db.chapter(id)?;
    let source = s.db.novel(chapter.novel_id)?.source_id;
    // Downloaded chapters and the local source are already on the device.
    let online = source != crate::commands::LOCAL_SOURCE_ID && s.downloads.pages(&s.db, id).is_none();
    if !online {
        return crate::commands::manga_page_list(s, id);
    }
    let (file, key) = file_and_key(s, id, &source, &chapter.url);
    if !fresh && let Some(pages) = saved(&file, &key) {
        return Ok(pages);
    }
    let pages = crate::commands::manga_page_list(s, id)?;
    if !pages.is_empty() && let Err(e) = save(&file, &key, &pages) {
        crate::log_warn!("reader", "saving the page list of chapter {id}: {e:#}");
    }
    Ok(pages)
}
