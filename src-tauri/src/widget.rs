//! Android's home-screen widget (UpdatesWidget.kt): a grid of covers of library titles with unread
//! chapters found by updates in the last 3 months, newest first (Mihon's updates grid).
//!
//! Rust writes a snapshot the widget reads with no Rust or WebView running:
//!   <app data>/widget/updates.json   {"locked": bool, "items": [{"id", "title", "cover"}]}
//!   <app data>/widget/<file>.jpg     each cover, cropped to the widget's cover shape
//! then tells the widget to redraw. `schedule` runs that off the caller's thread after anything that
//! changes the list (an update, chapters marked read, library changes, app start).
use crate::commands::AppState;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Most covers a widget can show (a big tablet widget); phones show fewer.
const MAX_ITEMS: i64 = 30;
/// Updates older than this are left out (Mihon: 3 months).
const MAX_AGE_MS: i64 = 90 * 24 * 3600 * 1000;
/// Cover size in pixels: the widget's 58x87 dp tiles at about 3x.
const COVER_W: u32 = 174;
const COVER_H: u32 = 261;

#[derive(Serialize, Deserialize, Debug, PartialEq, Default)]
pub struct Snapshot {
    /// App lock is on: the widget shows a "locked" message instead of covers.
    pub locked: bool,
    pub items: Vec<Item>,
}

#[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
pub struct Item {
    pub id: i64,
    pub title: String,
    /// File name in the widget folder, or None (no cover, or it couldn't be fetched).
    pub cover: Option<String>,
}

/// A title for the widget, before its cover is fetched.
pub struct Entry {
    pub id: i64,
    pub title: String,
    pub cover: Option<String>,
    pub kind: String,
    pub source_id: String,
}

pub fn dir(state: &AppState) -> PathBuf {
    state.covers.with_file_name("widget")
}

/// Rebuilds the snapshot and redraws the widget, on a background thread. Calls made while one runs
/// are folded into a single rerun. Does nothing when no widget is on the home screen.
pub fn schedule(state: std::sync::Arc<AppState>) {
    #[cfg(target_os = "android")]
    {
        use std::sync::atomic::{AtomicU8, Ordering};
        // 0 idle, 1 running, 2 running and asked again.
        static RUN: AtomicU8 = AtomicU8::new(0);
        if RUN.try_update(Ordering::AcqRel, Ordering::Acquire, |v| Some(if v == 0 { 1 } else { 2 })).unwrap_or(0) != 0 {
            return;
        }
        std::thread::spawn(move || loop {
            if crate::android_bg::widget_count() > 0
                && let Err(e) = refresh(&state)
            {
                crate::log_warn!("widget", "{e:#}");
            }
            if RUN.compare_exchange(1, 0, Ordering::AcqRel, Ordering::Acquire).is_ok() {
                break;
            }
            RUN.store(1, Ordering::Release);
        });
    }
    #[cfg(not(target_os = "android"))]
    let _ = state;
}

/// Writes the snapshot and covers, then redraws the widget (Android).
pub fn refresh(state: &AppState) -> Result<()> {
    let dir = dir(state);
    std::fs::create_dir_all(&dir)?;
    let locked = state.db.settings()?.get("appLock").and_then(|v| v.as_bool()).unwrap_or(false);
    let entries = if locked { Vec::new() } else { state.db.widget_entries(crate::commands::now_ms() - MAX_AGE_MS, MAX_ITEMS)? };
    let items = entries
        .iter()
        .map(|e| Item { id: e.id, title: e.title.clone(), cover: cover_file(state, &dir, e) })
        .collect();
    let snap = Snapshot { locked, items };
    write_snapshot(&dir, &snap)?;
    prune(&dir, &snap);
    #[cfg(target_os = "android")]
    crate::android_bg::widget_redraw();
    Ok(())
}

fn write_snapshot(dir: &Path, snap: &Snapshot) -> Result<()> {
    let tmp = dir.join("updates.json.part");
    std::fs::write(&tmp, serde_json::to_vec(snap)?)?;
    std::fs::rename(&tmp, dir.join("updates.json"))?;
    Ok(())
}

/// Removes covers the snapshot no longer uses.
fn prune(dir: &Path, snap: &Snapshot) {
    let keep: std::collections::HashSet<&str> = snap.items.iter().filter_map(|i| i.cover.as_deref()).collect();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name();
        let name = name.to_string_lossy();
        if name.ends_with(".jpg") && !keep.contains(name.as_ref()) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// The cover's file in the widget folder, made if it isn't there yet. Named after the cover URL,
/// so a changed cover gets a new file.
fn cover_file(state: &AppState, dir: &Path, e: &Entry) -> Option<String> {
    let url = e.cover.as_deref().filter(|c| !c.is_empty())?;
    let name = format!("{}-{:x}.jpg", e.id, md5::compute(url.as_bytes()));
    let path = dir.join(&name);
    if path.is_file() {
        return Some(name);
    }
    let made = cover_bytes(state, e, url).and_then(|b| fit(&b)).and_then(|jpg| {
        let tmp = path.with_extension("part");
        std::fs::write(&tmp, jpg)?;
        std::fs::rename(&tmp, &path)?;
        Ok(())
    });
    match made {
        Ok(()) => Some(name),
        Err(err) => {
            crate::log_warn!("widget", "cover for {}: {err:#}", e.title);
            None
        }
    }
}

/// The cover image's bytes: a cover the user set, a manga cover through the kimg route (each
/// source's headers), or a novel cover straight from its URL.
fn cover_bytes(state: &AppState, e: &Entry, url: &str) -> Result<Vec<u8>> {
    if let Some(file) = url.strip_prefix("kizuna-cover:") {
        anyhow::ensure!(!file.contains(['/', '\\']) && !file.contains(".."), "bad cover {file}");
        return Ok(std::fs::read(state.covers.join(file))?);
    }
    if e.kind == "manga" {
        let uri = format!(
            "kimg://localhost/i?s={}&u={}&t=1",
            urlencoding(&e.source_id),
            urlencoding(url)
        );
        let (bytes, _) = crate::manga::images::fetch(&state.manga, &state.plugins, &state.image_cache, &state.covers, &state.downloads, &state.db, &uri)?;
        return Ok(bytes);
    }
    let cached = state.image_cache.join(format!("novel-{:x}", md5::compute(url.as_bytes())));
    if !cached.is_file() {
        std::fs::create_dir_all(&state.image_cache)?;
        crate::plugins::http::HTTP.download(url, &cached)?;
    }
    Ok(std::fs::read(&cached)?)
}

fn urlencoding(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

/// Crops and scales an image to the widget's cover shape, as JPEG.
fn fit(bytes: &[u8]) -> Result<Vec<u8>> {
    let img = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()?
        .decode()
        .context("decoding the cover")?;
    let small = img.resize_to_fill(COVER_W, COVER_H, image::imageops::FilterType::Triangle).into_rgb8();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85).encode_image(&small)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_crops_to_the_cover_shape() {
        let wide = image::RgbImage::from_pixel(800, 300, image::Rgb([200, 30, 60]));
        let mut png = Vec::new();
        wide.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let out = image::load_from_memory(&fit(&png).unwrap()).unwrap();
        assert_eq!((out.width(), out.height()), (COVER_W, COVER_H));
        assert!(fit(b"not an image").is_err());
    }

    #[test]
    fn prune_keeps_only_used_covers() {
        let dir = std::env::temp_dir().join(format!("kizuna-widget-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for f in ["1-a.jpg", "2-b.jpg", "updates.json"] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        let snap = Snapshot { locked: false, items: vec![Item { id: 1, title: "A".into(), cover: Some("1-a.jpg".into()) }] };
        prune(&dir, &snap);
        assert!(dir.join("1-a.jpg").is_file());
        assert!(!dir.join("2-b.jpg").exists());
        assert!(dir.join("updates.json").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
