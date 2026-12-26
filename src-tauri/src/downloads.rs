//! Offline chapter downloads: a small pool of background workers, never more than one chapter
//! per source at a time (politely, with a short pause between chapters), and as many sources at
//! once as "Parallel source downloads" allows. Saved under readable names:
//!
//!   <app data>/downloads/<title>/<chapter name>.txt       novels
//!   <app data>/downloads/<title>/<chapter name>/000.webp   manga (one image per page)
//!   <app data>/downloads/<title>/<chapter name>.cbz        manga with "Save as CBZ" on
//!
//! Each chapter's path, relative to the downloads folder, is stored in the database
//! (`chapters.download_path`), so a title the source renames later, or two novels with the same
//! title, never lose track of their files. Files are written under a `.part` name and renamed
//! when complete. The readers use a saved copy first.
//!
//! Progress is pushed to the UI as `download-progress` events.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::commands::AppState;
use crate::db::{Chapter, Db, Novel};
use crate::plugins;

/// Pauses between chapters and after each page, for JS plugins and novels only: they have no rate
/// limiter of their own. Mihon extensions don't get them: like Mihon, Kizuna relies on the
/// extension's own rate-limit interceptor, and the fixed sleeps only added latency (measured
/// ~2x slower than Mihon on the same source).
const PAUSE_BETWEEN_CHAPTERS: Duration = Duration::from_millis(400);
const PAUSE_BETWEEN_PAGES: Duration = Duration::from_millis(150);
/// Android: fetch the next queued chapter's page list (same source) while the current chapter's
/// images download, so the next chapter starts with its pages known instead of a round trip.
const PREFETCH_PAGE_LISTS: bool = cfg!(target_os = "android");
/// A prefetched page list older than this is fetched again (image URLs can be signed and expire).
const PREFETCH_MAX_AGE: Duration = Duration::from_secs(120);
/// A page that fails is tried this many more times (flaky mobile data, an app just resumed).
const PAGE_RETRIES: u32 = 2;
const PAGE_RETRY_WAIT: Duration = Duration::from_millis(1500);
/// Folder and file name length limit, so paths stay well under Windows' 260 characters.
const MAX_NAME: usize = 80;
/// Upper bound for both parallel settings (sources at once, pages per chapter at once).
pub const MAX_PARALLEL: usize = 5;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueItem {
    pub chapter_id: i64,
    pub novel_id: i64,
    pub chapter_name: String,
    pub novel_title: String,
}

#[derive(Debug, Clone, Serialize)]
// rename_all only renames the variants; rename_all_fields makes `chapter_id` -> `chapterId`,
// which is what the UI reads.
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", tag = "state")]
pub enum Progress {
    Queued { chapter_id: i64 },
    Downloading { chapter_id: i64 },
    /// Pages saved so far (manga chapters), for the progress ring.
    Progress { chapter_id: i64, done: usize, total: usize },
    Done { chapter_id: i64, novel_id: i64 },
    Failed { chapter_id: i64, error: String },
    Removed { chapter_id: i64 },
}

#[derive(Default)]
struct Inner {
    queue: VecDeque<QueueItem>,
    /// Chapters downloading now (one per source).
    active: Vec<QueueItem>,
    /// Source of each queued or active title (novel id -> source id), for the one-per-source rule.
    sources: HashMap<i64, String>,
    paused: bool,
    /// "Download only on Wi-Fi" is on and the phone is on mobile data: the queue waits.
    waiting_wifi: bool,
    /// Pages saved / total of each active manga chapter (for the Android notification).
    pages: HashMap<i64, (usize, usize)>,
    /// Active chapters the user cancelled: their worker stops at the next page and saves nothing.
    cancelled: HashSet<i64>,
}

pub struct Downloads {
    /// The downloads folder; the user can move it (More -> Library -> Download location).
    dir: Mutex<PathBuf>,
    inner: Mutex<Inner>,
    wake: Condvar,
    /// Page lists being fetched or fetched ahead for queued chapters (chapter id ->), see
    /// PREFETCH_PAGE_LISTS.
    prefetched: Mutex<HashMap<i64, Prefetch>>,
}

struct Prefetch {
    started: Instant,
    handle: std::thread::JoinHandle<Result<Vec<crate::manga::PageDto>>>,
}

// ---- names ----------------------------------------------------------------------------------

/// A title or chapter name as a safe Windows file name: no `<>:"/\|?*` or control characters,
/// no trailing dots or spaces, not a reserved device name, at most MAX_NAME characters.
pub fn safe_name(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut name: String = collapsed.chars().take(MAX_NAME).collect();
    while name.ends_with(['.', ' ']) {
        name.pop();
    }
    let name = name.trim_start().to_string();
    if name.is_empty() {
        return fallback.to_string();
    }
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit());
    if reserved { format!("{name}_") } else { name }
}

/// A stored relative path is only ever plain names joined by `/` (never `..`, a drive or a root).
fn is_plain_relative(rel: &str) -> bool {
    !rel.is_empty() && Path::new(rel).components().all(|c| matches!(c, Component::Normal(_)))
}

impl Downloads {
    pub fn new(dir: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(&dir)?;
        Ok(Self { dir: Mutex::new(dir), inner: Mutex::new(Inner::default()), wake: Condvar::new(), prefetched: Mutex::default() })
    }

    pub fn dir(&self) -> PathBuf {
        self.dir.lock().unwrap().clone()
    }

    /// Moves the downloads folder (and everything in it) to `new`. Refused while anything is
    /// downloading. Stored paths are relative, so nothing in the database changes.
    pub fn move_to(&self, new: &Path) -> Result<()> {
        {
            let inner = self.inner.lock().unwrap();
            anyhow::ensure!(inner.active.is_empty() && inner.queue.is_empty(), "Wait for the download queue to finish first");
        }
        let old = self.dir();
        std::fs::create_dir_all(new).with_context(|| format!("couldn't create {}", new.display()))?;
        let (old_c, new_c) = (old.canonicalize()?, new.canonicalize()?);
        if old_c == new_c {
            return Ok(());
        }
        anyhow::ensure!(!new_c.starts_with(&old_c), "Pick a folder outside the current downloads folder");
        for entry in std::fs::read_dir(&old)?.flatten() {
            let dest = new.join(entry.file_name());
            anyhow::ensure!(!dest.exists(), "{} already has a \"{}\"", new.display(), entry.file_name().to_string_lossy());
            if std::fs::rename(entry.path(), &dest).is_err() {
                // Another drive: copy, then remove the original.
                copy_all(&entry.path(), &dest)?;
                remove_any(&entry.path())?;
            }
        }
        *self.dir.lock().unwrap() = new.to_path_buf();
        Ok(())
    }

    fn abs(&self, rel: &str) -> Option<PathBuf> {
        is_plain_relative(rel).then(|| self.dir().join(rel))
    }

    /// Where a chapter's download lives, if it has one on disk.
    fn saved(&self, db: &Db, chapter_id: i64) -> Option<PathBuf> {
        let rel = db.download_path(chapter_id).ok()??;
        self.abs(&rel).filter(|p| p.exists())
    }

    pub fn is_downloaded(&self, db: &Db, chapter_id: i64) -> bool {
        self.saved(db, chapter_id).is_some()
    }

    pub fn read(&self, db: &Db, chapter_id: i64) -> Option<String> {
        let p = self.saved(db, chapter_id)?;
        if p.is_file() { std::fs::read_to_string(p).ok() } else { None }
    }

    /// A downloaded manga chapter's page files (or CBZ entries), in reading order.
    pub fn pages(&self, db: &Db, chapter_id: i64) -> Option<Vec<String>> {
        let saved = self.saved(db, chapter_id)?;
        let mut names: Vec<String> = if is_cbz(&saved) {
            cbz_pages(&saved).ok()?
        } else if saved.is_dir() {
            std::fs::read_dir(saved)
                .ok()?
                .flatten()
                .filter(|e| e.path().is_file())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        } else {
            return None;
        };
        names.sort();
        (!names.is_empty()).then_some(names)
    }

    /// A page's bytes from a `<chapter id>/<file>` reference (the kimg route's `l=`), or None if
    /// it isn't a page of a downloaded chapter (a file in its folder, or an image in its CBZ).
    pub fn page_bytes(&self, db: &Db, reference: &str) -> Option<Vec<u8>> {
        let (chapter, file) = reference.split_once('/')?;
        let chapter: i64 = chapter.parse().ok()?;
        let saved = self.saved(db, chapter)?;
        if is_cbz(&saved) {
            // Only an image entry the archive lists; the name is never used as a path.
            if !cbz_pages(&saved).ok()?.iter().any(|n| n == file) {
                return None;
            }
            let mut zip = zip::ZipArchive::new(std::fs::File::open(&saved).ok()?).ok()?;
            let mut entry = zip.by_name(file).ok()?;
            let mut bytes = Vec::with_capacity(entry.size() as usize);
            std::io::Read::read_to_end(&mut entry, &mut bytes).ok()?;
            return Some(bytes);
        }
        let safe_file = !file.is_empty() && !file.starts_with('.') && file.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.');
        if !safe_file || !saved.is_dir() {
            return None;
        }
        std::fs::read(saved.join(file)).ok()
    }

    /// The file of a downloaded page, for a chapter saved as a folder of images. None for a CBZ
    /// (read the entry with `page_bytes`) or when `file` isn't one of its pages.
    pub fn page_path(&self, db: &Db, chapter_id: i64, file: &str) -> Option<PathBuf> {
        let saved = self.saved(db, chapter_id)?;
        let plain = !file.is_empty() && !file.contains(['/', '\\']) && !file.starts_with('.');
        let path = saved.join(file);
        (plain && saved.is_dir() && path.is_file()).then_some(path)
    }

    /// Chapter ids of a novel that have a saved copy.
    pub fn downloaded(&self, db: &Db, novel_id: i64) -> Vec<i64> {
        db.download_paths(novel_id)
            .unwrap_or_default()
            .into_iter()
            .filter(|(_, rel)| self.abs(rel).is_some_and(|p| p.exists()))
            .map(|(id, _)| id)
            .collect()
    }

    pub fn delete(&self, db: &Db, chapter_ids: &[i64]) -> Result<()> {
        for &id in chapter_ids {
            if let Some(p) = db.download_path(id)?.and_then(|rel| self.abs(&rel)) {
                remove_any(&p)?;
                if let Some(parent) = p.parent().filter(|d| *d != self.dir()) {
                    let _ = std::fs::remove_dir(parent); // only if now empty
                }
            }
            db.set_download_path(id, None)?;
        }
        Ok(())
    }

    pub fn delete_novel(&self, db: &Db, novel_id: i64) -> Result<()> {
        let ids: Vec<i64> = db.download_paths(novel_id)?.into_iter().map(|(id, _)| id).collect();
        self.delete(db, &ids)
    }

    /// Picks the paths for a new download: the novel's folder (reused if it already has
    /// downloads, so a renamed title keeps one folder) and a chapter name not already taken.
    pub(crate) fn target(&self, db: &Db, novel: &Novel, chapter: &Chapter, ext: Option<&str>) -> Result<String> {
        let folder = match db.novel_download_folder(novel.id)? {
            Some(f) if is_plain_relative(&f) => f,
            _ => {
                let base = safe_name(&novel.title, &format!("Novel {}", novel.id));
                // Another novel (same title, other source) already has this folder.
                let taken = db.download_folder_owner(&base)?.is_some_and(|owner| owner != novel.id);
                if taken { format!("{base} ({})", novel.id) } else { base }
            }
        };
        let base = safe_name(&chapter.name, &format!("Chapter {}", chapter.id));
        let with_ext = |n: &str| match ext {
            Some(e) => format!("{folder}/{n}.{e}"),
            None => format!("{folder}/{n}"),
        };
        let first = with_ext(&base);
        let taken = |rel: &str| -> Result<bool> {
            Ok(db.download_path_owner(rel)?.is_some_and(|owner| owner != chapter.id)
                || (self.dir().join(rel).exists() && db.download_path(chapter.id)?.as_deref() != Some(rel)))
        };
        Ok(if taken(&first)? { with_ext(&format!("{base} ({})", chapter.id)) } else { first })
    }

    /// Brings the download marks in line with the folder (Mihon's "Reindex downloads"): forgets
    /// chapters whose files are gone, and finds chapter files the database lost (after a restore,
    /// say) by the names downloads are saved under. Returns (forgotten, found).
    pub fn reindex(&self, db: &Db) -> Result<(usize, usize)> {
        let root = self.dir();
        let mut forgotten = 0;
        for (id, rel) in db.all_download_paths()? {
            if !self.abs(&rel).is_some_and(|p| p.exists()) {
                db.set_download_path(id, None)?;
                forgotten += 1;
            }
        }
        // Title folders: "<title>" or "<title> (<novel id>)" (when two titles share a name).
        let mut by_name: std::collections::HashMap<String, Vec<(i64, bool)>> = std::collections::HashMap::new();
        for (id, title, fav) in db.novel_titles()? {
            by_name.entry(safe_name(&title, &format!("Novel {id}"))).or_default().push((id, fav));
        }
        let mut found = 0;
        for dir in std::fs::read_dir(&root)?.flatten().filter(|e| e.path().is_dir()) {
            let folder = dir.file_name().to_string_lossy().into_owned();
            let suffix_id = folder.rsplit_once(" (").and_then(|(_, r)| r.strip_suffix(')')).and_then(|n| n.parse::<i64>().ok());
            let novel_id = match (db.download_folder_owner(&folder)?, suffix_id) {
                (Some(owner), _) => Some(owner),
                (None, Some(id)) if db.novel(id).is_ok() => Some(id),
                _ => by_name.get(&folder).and_then(|ids| {
                    // A title in the library wins over a browsed one of the same name.
                    ids.iter().find(|(_, fav)| *fav).or(ids.first()).map(|(id, _)| *id)
                }),
            };
            let Some(novel_id) = novel_id else { continue };
            for c in db.chapters(novel_id)? {
                if self.is_downloaded(db, c.id) {
                    continue;
                }
                let names = [safe_name(&c.name, &format!("Chapter {}", c.id)), format!("{} ({})", safe_name(&c.name, &format!("Chapter {}", c.id)), c.id)];
                let hit = names.iter().flat_map(|n| [format!("{folder}/{n}"), format!("{folder}/{n}.txt"), format!("{folder}/{n}.cbz")]).find(|rel| {
                    let p = root.join(rel);
                    let full = if p.is_dir() { std::fs::read_dir(&p).map(|mut it| it.next().is_some()).unwrap_or(false) } else { p.is_file() };
                    full && db.download_path_owner(rel).ok().flatten().is_none()
                });
                if let Some(rel) = hit {
                    db.set_download_path(c.id, Some(&rel))?;
                    found += 1;
                }
            }
        }
        Ok((forgotten, found))
    }

    /// Moves downloads saved in the old `<novel id>/<chapter id>` layout to readable names.
    /// Runs at startup; anything it can't place is left where it is.
    pub fn migrate_numeric(&self, db: &Db) {
        let Ok(novels) = std::fs::read_dir(self.dir()) else { return };
        for novel_dir in novels.flatten() {
            let name = novel_dir.file_name().to_string_lossy().into_owned();
            if !novel_dir.path().is_dir() || name.parse::<i64>().is_err() {
                continue;
            }
            let Ok(entries) = std::fs::read_dir(novel_dir.path()) else { continue };
            for e in entries.flatten() {
                let file = e.file_name().to_string_lossy().into_owned();
                if file.ends_with(".part") {
                    let _ = remove_any(&e.path());
                    continue;
                }
                let is_text = file.ends_with(".txt");
                let Ok(chapter_id) = file.trim_end_matches(".txt").parse::<i64>() else { continue };
                let (Ok(chapter), true) = (db.chapter(chapter_id), is_text || e.path().is_dir()) else { continue };
                let Ok(novel) = db.novel(chapter.novel_id) else { continue };
                let Ok(rel) = self.target(db, &novel, &chapter, is_text.then_some("txt")) else { continue };
                let dest = self.dir().join(&rel);
                let moved = dest.parent().map(std::fs::create_dir_all).transpose().is_ok() && std::fs::rename(e.path(), &dest).is_ok();
                if moved {
                    let _ = db.set_download_path(chapter_id, Some(&rel));
                }
            }
            let _ = std::fs::remove_dir(novel_dir.path()); // only if now empty
        }
    }

    /// Total bytes used by downloads.
    pub fn size(&self) -> u64 {
        dir_size(&self.dir())
    }

    pub fn enqueue(&self, db: &Db, items: Vec<QueueItem>, app: &AppHandle) {
        let mut inner = self.inner.lock().unwrap();
        for it in items {
            let dup = inner.queue.iter().any(|q| q.chapter_id == it.chapter_id)
                || (inner.active.iter().any(|a| a.chapter_id == it.chapter_id) && !inner.cancelled.contains(&it.chapter_id))
                || self.is_downloaded(db, it.chapter_id);
            if !dup {
                if !inner.sources.contains_key(&it.novel_id) {
                    let source = db.novel(it.novel_id).map(|n| n.source_id).unwrap_or_default();
                    inner.sources.insert(it.novel_id, source);
                }
                let _ = app.emit("download-progress", Progress::Queued { chapter_id: it.chapter_id });
                inner.queue.push_back(it);
            }
        }
        self.wake.notify_all();
    }

    pub fn cancel(&self, chapter_ids: &[i64], app: &AppHandle) {
        self.prefetched.lock().unwrap().retain(|id, _| !chapter_ids.contains(id));
        let mut inner = self.inner.lock().unwrap();
        inner.queue.retain(|q| {
            let keep = !chapter_ids.contains(&q.chapter_id);
            if !keep {
                let _ = app.emit("download-progress", Progress::Removed { chapter_id: q.chapter_id });
            }
            keep
        });
        // Not on iOS, whose queue screen only cancels waiting chapters.
        if cfg!(not(target_os = "ios")) {
            let Inner { active, cancelled, .. } = &mut *inner;
            for a in active.iter().filter(|a| chapter_ids.contains(&a.chapter_id)) {
                if cancelled.insert(a.chapter_id) {
                    let _ = app.emit("download-progress", Progress::Removed { chapter_id: a.chapter_id });
                }
            }
        }
    }

    fn is_cancelled(&self, chapter_id: i64) -> bool {
        self.inner.lock().unwrap().cancelled.contains(&chapter_id)
    }

    /// Puts the queue in the order of `chapter_ids` (the UI's reordered list). Chapters it doesn't
    /// name (queued meanwhile) keep their order after the named ones.
    pub fn reorder(&self, chapter_ids: &[i64]) {
        let mut inner = self.inner.lock().unwrap();
        let rank = |id: i64| chapter_ids.iter().position(|&c| c == id).unwrap_or(usize::MAX);
        inner.queue.make_contiguous().sort_by_key(|q| rank(q.chapter_id));
    }

    pub fn clear(&self, app: &AppHandle) {
        let ids: Vec<i64> = self.inner.lock().unwrap().queue.iter().map(|q| q.chapter_id).collect();
        self.cancel(&ids, app);
    }

    pub fn set_paused(&self, paused: bool) {
        self.inner.lock().unwrap().paused = paused;
        self.wake.notify_all();
    }

    pub fn snapshot(&self) -> (Vec<QueueItem>, Vec<QueueItem>, bool, bool) {
        let inner = self.inner.lock().unwrap();
        let active = inner.active.iter().filter(|a| !inner.cancelled.contains(&a.chapter_id)).cloned().collect();
        (active, inner.queue.iter().cloned().collect(), inner.paused, inner.waiting_wifi)
    }

    /// The next queued chapter a worker may take: the first whose source has nothing downloading,
    /// while fewer than `limit` chapters are downloading.
    fn take_next(inner: &mut Inner, limit: usize) -> Option<QueueItem> {
        if inner.active.len() >= limit {
            return None;
        }
        let busy = |inner: &Inner, novel_id: i64| {
            let src = inner.sources.get(&novel_id);
            inner.active.iter().any(|a| a.novel_id == novel_id || (src.is_some() && inner.sources.get(&a.novel_id) == src))
        };
        let pos = (0..inner.queue.len()).find(|&i| !busy(inner, inner.queue[i].novel_id))?;
        let item = inner.queue.remove(pos)?;
        inner.active.push(item.clone());
        Some(item)
    }

    /// Starts the worker threads. Call once, after the state is managed by Tauri.
    pub fn start(app: AppHandle) {
        let _ = APP.set(app.clone());
        #[cfg(target_os = "android")]
        {
            let app = app.clone();
            std::thread::Builder::new().name("downloads-notify".into()).spawn(move || Self::notifier(app)).expect("spawning download notifier");
        }
        for n in 0..MAX_PARALLEL {
            let app = app.clone();
            std::thread::Builder::new()
                .name(format!("downloads-{n}"))
                .spawn(move || Self::worker(app))
                .expect("spawning download worker");
        }
    }

    fn worker(app: AppHandle) {
        let state = app.state::<Arc<AppState>>().inner().clone();
        let dl = &state.downloads;
        let set_waiting = |inner: &mut Inner, on: bool| {
            if inner.waiting_wifi != on {
                inner.waiting_wifi = on;
                let _ = app.emit("download-waiting", on);
            }
        };
        loop {
            {
                let mut inner = dl.inner.lock().unwrap();
                while inner.paused || inner.queue.is_empty() {
                    if inner.active.is_empty() {
                        set_waiting(&mut inner, false);
                    }
                    inner = dl.wake.wait(inner).unwrap();
                }
            }
            // Mobile data with "Download only on Wi-Fi": look again every few seconds.
            if !network_allowed(&state) {
                let mut inner = dl.inner.lock().unwrap();
                set_waiting(&mut inner, true);
                let _ = dl.wake.wait_timeout(inner, WIFI_RECHECK).unwrap();
                continue;
            }
            let limit = parallel_setting(&state, "downloadParallelSources");
            let item = {
                let mut inner = dl.inner.lock().unwrap();
                set_waiting(&mut inner, false);
                match Self::take_next(&mut inner, limit) {
                    Some(item) => item,
                    None => {
                        // Every free source is busy or the limit is reached: wait for a change.
                        let _ = dl.wake.wait_timeout(inner, WIFI_RECHECK).unwrap();
                        continue;
                    }
                }
            };
            let _ = app.emit("download-progress", Progress::Downloading { chapter_id: item.chapter_id });
            let chapter_id = item.chapter_id;
            let progress = |done: usize, total: usize| {
                let mut inner = dl.inner.lock().unwrap();
                if inner.cancelled.contains(&chapter_id) {
                    return;
                }
                inner.pages.insert(chapter_id, (done, total));
                drop(inner);
                let _ = app.emit("download-progress", Progress::Progress { chapter_id, done, total });
            };
            let pause = needs_pause(&state, &item);
            if PREFETCH_PAGE_LISTS {
                Self::prefetch_next(&state, &item);
            }
            let result = fetch_and_save(&state, &item, &progress);
            let cancelled = {
                let mut inner = dl.inner.lock().unwrap();
                inner.active.retain(|a| a.chapter_id != chapter_id);
                inner.pages.remove(&chapter_id);
                let novel_id = item.novel_id;
                let still_used = inner.queue.iter().chain(inner.active.iter()).any(|q| q.novel_id == novel_id);
                if !still_used {
                    inner.sources.remove(&novel_id);
                }
                inner.cancelled.remove(&chapter_id)
            };
            if cancelled && result.is_err() {
                dl.wake.notify_all();
                continue; // `cancel` told the UI already
            }
            let event = match result {
                Ok(()) => Progress::Done { chapter_id: item.chapter_id, novel_id: item.novel_id },
                Err(e) => Progress::Failed { chapter_id: item.chapter_id, error: crate::errors::user_text(&e) },
            };
            let _ = app.emit("download-progress", event);
            if pause {
                std::thread::sleep(PAUSE_BETWEEN_CHAPTERS);
            }
            dl.wake.notify_all();
        }
    }

    /// Starts fetching the page list of the chapter that comes after `current` from the same
    /// source (the first one queued), if it's a Mihon extension's manga chapter and isn't being
    /// fetched already. `save_manga_chapter` picks it up with `take_prefetched`.
    fn prefetch_next(state: &Arc<AppState>, current: &QueueItem) {
        let dl = &state.downloads;
        let next = {
            let inner = dl.inner.lock().unwrap();
            let src = inner.sources.get(&current.novel_id);
            inner
                .queue
                .iter()
                .find(|q| q.novel_id == current.novel_id || (src.is_some() && inner.sources.get(&q.novel_id) == src))
                .cloned()
        };
        let Some(next) = next else { return };
        {
            let mut pre = dl.prefetched.lock().unwrap();
            // Leftovers (a chapter taken from the queue some other way): drop them.
            pre.retain(|_, p| p.started.elapsed() < PREFETCH_MAX_AGE);
            if pre.contains_key(&next.chapter_id) {
                return;
            }
        }
        let (Ok(chapter), Ok(novel)) = (state.db.chapter(next.chapter_id), state.db.novel(next.novel_id)) else { return };
        if novel.kind != "manga" || state.plugins.path_for(&novel.source_id).is_ok() {
            return;
        }
        let st = Arc::clone(state);
        let spawned = std::thread::Builder::new().name("downloads-prefetch".into()).spawn(move || {
            let memo = st.db.chapter_memo(chapter.id)?;
            crate::manga::pages(&st.manga, &novel.source_id, &chapter.url, &memo)
        });
        if let Ok(handle) = spawned {
            dl.prefetched.lock().unwrap().insert(next.chapter_id, Prefetch { started: Instant::now(), handle });
        }
    }

    /// A chapter's prefetched page list (waiting for it if the fetch is still running), or None
    /// when there is none, it failed or it's too old: the caller then fetches it itself.
    fn take_prefetched(&self, chapter_id: i64) -> Option<Vec<crate::manga::PageDto>> {
        let p = self.prefetched.lock().unwrap().remove(&chapter_id)?;
        if p.started.elapsed() > PREFETCH_MAX_AGE {
            return None;
        }
        p.handle.join().ok()?.ok().filter(|list| !list.is_empty())
    }

    /// Android: keeps the "Downloading" notification (and with it the foreground service that lets
    /// downloads go on in the background) in step with the queue, checking twice a second.
    #[cfg(target_os = "android")]
    fn notifier(app: AppHandle) {
        let state = app.state::<Arc<AppState>>().inner().clone();
        let mut last: Option<(bool, String, String, usize, usize, usize)> = None;
        loop {
            // Read before taking the queue lock: page workers report progress under that lock,
            // and a database query held there would stall them whenever the database is busy.
            let hide = state.db.settings().ok().and_then(|s| s.get("hideNotificationContent").and_then(|v| v.as_bool())) == Some(true);
            let now = {
                let inner = state.downloads.inner.lock().unwrap();
                let left = inner.queue.len() + inner.active.len();
                let show = !inner.paused && left > 0;
                let first = inner.active.first();
                let (done, total) = first.and_then(|a| inner.pages.get(&a.chapter_id).copied()).unwrap_or((0, 0));
                let (title, text) = match first {
                    _ if inner.waiting_wifi => ("Waiting for Wi-Fi".to_string(), String::new()),
                    Some(a) if !hide => (a.novel_title.clone(), a.chapter_name.clone()),
                    _ => ("Downloading".to_string(), String::new()),
                };
                (show, title, text, done, total, left)
            };
            if last.as_ref() != Some(&now) {
                let (show, title, text, done, total, left) = &now;
                crate::android_bg::download_notification(*show, title, text, *done, *total, *left);
                last = Some(now);
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }
}

static APP: std::sync::OnceLock<AppHandle> = std::sync::OnceLock::new();

/// The Android notification's Pause button: pauses the queue and tells the UI.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn pause_from_notification() {
    if let Some(app) = APP.get() {
        app.state::<Arc<AppState>>().downloads.set_paused(true);
        let _ = app.emit("download-paused", true);
    }
}

/// Whether a chapter gets PAUSE_BETWEEN_CHAPTERS after it: everything but Mihon extensions' manga,
/// which are paced by the extension's own rate limiter (as in Mihon).
fn needs_pause(state: &AppState, item: &QueueItem) -> bool {
    match state.db.novel(item.novel_id) {
        Ok(n) => !(n.kind == "manga" && state.plugins.path_for(&n.source_id).is_err()),
        Err(_) => true,
    }
}

/// The first bytes of a file, enough to tell its image type.
fn file_head(path: &Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut head = Vec::with_capacity(16);
    std::fs::File::open(path)?.take(16).read_to_end(&mut head)?;
    Ok(head)
}

/// A 1..=MAX_PARALLEL setting (default 1; Android the maximum, like settings.svelte.ts).
fn parallel_setting(state: &AppState, key: &str) -> usize {
    let default = if cfg!(target_os = "android") { MAX_PARALLEL as u64 } else { 1 };
    let n = state.db.settings().ok().and_then(|s| s.get(key).and_then(|v| v.as_u64())).unwrap_or(default) as usize;
    n.clamp(1, MAX_PARALLEL)
}

const WIFI_RECHECK: Duration = Duration::from_secs(5);

/// False when "Download only on Wi-Fi" is on and the phone isn't on Wi-Fi (Android only).
pub(crate) fn network_allowed(state: &AppState) -> bool {
    let wifi_only = state.db.settings().ok().and_then(|s| s.get("downloadOnlyWifi").and_then(|v| v.as_bool())) == Some(true);
    if !wifi_only {
        return true;
    }
    #[cfg(target_os = "android")]
    return crate::android_bg::network_unmetered();
    #[cfg(not(target_os = "android"))]
    true
}

fn copy_all(from: &Path, to: &Path) -> Result<()> {
    if from.is_dir() {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)?.flatten() {
            copy_all(&e.path(), &to.join(e.file_name()))?;
        }
    } else {
        std::fs::copy(from, to).with_context(|| format!("copying {}", from.display()))?;
    }
    Ok(())
}

fn remove_any(p: &Path) -> Result<()> {
    if p.is_dir() {
        std::fs::remove_dir_all(p).with_context(|| format!("deleting {}", p.display()))?;
    } else if p.exists() {
        std::fs::remove_file(p).with_context(|| format!("deleting {}", p.display()))?;
    }
    Ok(())
}

fn is_cbz(p: &Path) -> bool {
    p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("cbz"))
}

const IMAGE_EXTS: [&str; 7] = ["jpg", "jpeg", "png", "webp", "gif", "avif", "jxl"];

/// The image entries of a CBZ (top level or in folders, not hidden or macOS metadata), sorted.
fn cbz_pages(path: &Path) -> Result<Vec<String>> {
    let zip = zip::ZipArchive::new(std::fs::File::open(path)?)?;
    let mut names: Vec<String> = zip
        .file_names()
        .filter_map(|n| n.ok().map(|n| n.into_owned()))
        .filter(|n| {
            let base = n.rsplit('/').next().unwrap_or(n);
            let ext = base.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
            !base.starts_with('.') && !n.starts_with("__MACOSX/") && IMAGE_EXTS.contains(&ext.as_str())
        })
        .collect();
    names.sort();
    Ok(names)
}

fn xml_escape(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() || matches!(c, '\t' | '\n'))
        .map(|c| match c {
            '&' => "&amp;".to_string(),
            '<' => "&lt;".to_string(),
            '>' => "&gt;".to_string(),
            '"' => "&quot;".to_string(),
            c => c.to_string(),
        })
        .collect()
}

/// Packs a finished page folder into a CBZ (pages stored as they are, images don't compress),
/// with a ComicInfo.xml so other comic readers show the series and chapter.
fn write_cbz(pages_dir: &Path, out: &Path, novel: &Novel, chapter: &Chapter) -> Result<()> {
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    let mut files: Vec<PathBuf> = std::fs::read_dir(pages_dir)?.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
    files.sort();
    let mut zip = zip::ZipWriter::new(std::fs::File::create(out)?);
    let stored = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for f in &files {
        zip.start_file(f.file_name().unwrap().to_string_lossy(), stored)?;
        zip.write_all(&std::fs::read(f)?)?;
    }
    let number = if chapter.chapter_number >= 0.0 { format!("<Number>{}</Number>", chapter.chapter_number) } else { String::new() };
    let info = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<ComicInfo xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\n  <Title>{}</Title>\n  <Series>{}</Series>\n  {number}\n  <PageCount>{}</PageCount>\n</ComicInfo>\n",
        xml_escape(&chapter.name),
        xml_escape(&novel.title),
        files.len()
    );
    zip.start_file("ComicInfo.xml", SimpleFileOptions::default())?;
    zip.write_all(info.as_bytes())?;
    zip.finish()?.sync_all()?;
    Ok(())
}

fn part_path(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_os_string();
    s.push(".part");
    PathBuf::from(s)
}

pub(crate) fn fetch_and_save(state: &AppState, item: &QueueItem, progress: &(dyn Fn(usize, usize) + Sync)) -> Result<()> {
    let chapter = state.db.chapter(item.chapter_id)?;
    let novel = state.db.novel(chapter.novel_id)?;
    if novel.kind == "manga" {
        return save_manga_chapter(state, &novel, &chapter, progress);
    }
    let path = state.plugins.path_for(&novel.source_id)?;
    let text = plugins::content(&path, &chapter.url)?;
    anyhow::ensure!(!text.trim().is_empty(), "the source returned an empty chapter");
    anyhow::ensure!(!state.downloads.is_cancelled(chapter.id), "cancelled");
    let rel = state.downloads.target(&state.db, &novel, &chapter, Some("txt"))?;
    let out = state.downloads.dir().join(&rel);
    std::fs::create_dir_all(out.parent().unwrap())?;
    // Write then rename, so a half-written file never counts as downloaded.
    let tmp = part_path(&out);
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, &out)?;
    state.db.set_download_path(chapter.id, Some(&rel))?;
    Ok(())
}

/// Where a manga page's image comes from.
enum PageSource {
    /// A JS manga plugin: the page URL is the image URL, plus the page's own headers.
    Plugin(plugins::PageItem),
    /// A Mihon extension: an image URL, or a reader page to resolve through the extension host.
    Host { image: Option<String>, page: String },
}

/// Saves every page of a manga chapter: JS plugins fetch directly (with the plugin's Referer and
/// image headers, as the reader does), Mihon extensions through the extension host.
fn save_manga_chapter(state: &AppState, novel: &Novel, chapter: &Chapter, progress: &(dyn Fn(usize, usize) + Sync)) -> Result<()> {
    let started = Instant::now();
    let plugin = state.plugins.path_for(&novel.source_id).ok();
    let mut prefetched = false;
    let pages: Vec<PageSource> = match &plugin {
        Some(path) => plugins::pages(path, &chapter.url)?.into_iter().map(PageSource::Plugin).collect(),
        None => {
            let list = match state.downloads.take_prefetched(chapter.id) {
                Some(list) => {
                    prefetched = true;
                    list
                }
                None => {
                    let memo = state.db.chapter_memo(chapter.id)?;
                    crate::manga::pages(&state.manga, &novel.source_id, &chapter.url, &memo)?
                }
            };
            list.into_iter()
                .map(|p| PageSource::Host { image: p.image_url.filter(|u| !u.is_empty()), page: p.url })
                .collect()
        }
    };
    anyhow::ensure!(!pages.is_empty(), "the source returned no pages");
    let listed_ms = started.elapsed().as_millis();
    let as_cbz = state.db.settings().ok().and_then(|s| s.get("downloadAsCbz").and_then(|v| v.as_bool())).unwrap_or(cfg!(target_os = "android"));
    let rel = state.downloads.target(&state.db, novel, chapter, as_cbz.then_some("cbz"))?;
    let out = state.downloads.dir().join(&rel);
    let tmp = part_path(&out);
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp)?;
    progress(0, pages.len());
    let save_page = |i: usize, p: &PageSource| -> Result<()> {
        let raw = tmp.join(format!("{i:03}.img"));
        let fetch = || -> Result<()> {
            match p {
                PageSource::Plugin(item) => {
                    let path = plugin.as_deref().expect("plugin pages come from a plugin");
                    crate::manga::images::plugin_image(path, &item.url, &item.headers, &raw)
                }
                PageSource::Host { image, page } => {
                    let url = match image {
                        Some(u) => u.clone(),
                        None => crate::manga::image_url(&state.manga, &novel.source_id, page)?,
                    };
                    let page_url = Some(page.as_str()).filter(|p| !p.is_empty());
                    crate::manga::image(&state.manga, &novel.source_id, &url, page_url, &raw).map(|_| ())
                }
            }
        };
        let mut saved = fetch();
        for _ in 0..PAGE_RETRIES {
            if saved.is_ok() {
                break;
            }
            std::thread::sleep(PAGE_RETRY_WAIT);
            saved = fetch();
        }
        saved.with_context(|| format!("page {} of {}", i + 1, pages.len()))?;
        // Only the magic bytes are needed, not the whole image.
        let ext = crate::manga::images::extension(&file_head(&raw)?);
        std::fs::rename(&raw, tmp.join(format!("{i:03}.{ext}")))?;
        Ok(())
    };
    // "Parallel page downloads": that many pages at once, each worker taking the next page.
    let workers = parallel_setting(state, "downloadParallelPages").min(pages.len());
    let (next, done) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let failed: Mutex<Option<anyhow::Error>> = Mutex::new(None);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                if failed.lock().unwrap().is_some() || state.downloads.is_cancelled(chapter.id) {
                    return;
                }
                let i = next.fetch_add(1, Ordering::SeqCst);
                let Some(p) = pages.get(i) else { return };
                if let Err(e) = save_page(i, p) {
                    failed.lock().unwrap().get_or_insert(e);
                    return;
                }
                progress(done.fetch_add(1, Ordering::SeqCst) + 1, pages.len());
                if matches!(p, PageSource::Plugin(_)) {
                    std::thread::sleep(PAUSE_BETWEEN_PAGES);
                }
            });
        }
    });
    if let Some(e) = failed.into_inner().unwrap() {
        return Err(e);
    }
    if state.downloads.is_cancelled(chapter.id) {
        let _ = std::fs::remove_dir_all(&tmp);
        anyhow::bail!("cancelled");
    }
    let _ = remove_any(&out);
    if as_cbz {
        let zip_tmp = part_path(&out.with_extension("cbz-tmp"));
        let packed = write_cbz(&tmp, &zip_tmp, novel, chapter);
        let _ = std::fs::remove_dir_all(&tmp);
        if let Err(e) = packed {
            let _ = std::fs::remove_file(&zip_tmp);
            return Err(e.context("saving the CBZ"));
        }
        std::fs::rename(&zip_tmp, &out)?;
    } else {
        std::fs::rename(&tmp, &out)?;
    }
    state.db.set_download_path(chapter.id, Some(&rel))?;
    // For timing downloads on a phone (logs/kizuna.log).
    crate::log_info!(
        "downloads",
        "chapter {}: {} pages in {} ms (page list {} ms{}, {workers} at once, cbz {as_cbz})",
        chapter.id,
        pages.len(),
        started.elapsed().as_millis(),
        listed_ms,
        if prefetched { ", prefetched" } else { "" }
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reindex_forgets_missing_and_finds_unmarked_files() {
        let root = std::env::temp_dir().join(format!("kizuna-dl-reindex-{}-{}", std::process::id(), crate::db::now_ms()));
        let d = Downloads::new(root.join("downloads")).unwrap();
        let db = Db::open(&root.join("t.db")).unwrap();
        let a = db.upsert_listed("1", "/a", "Ice: Lord", None, "manga").unwrap();
        let n = db.upsert_listed("2", "/n", "Some Novel", None, "novel").unwrap();
        let ch = |url: &str, name: &str| crate::plugins::ChapterItem { name: name.into(), url: url.into(), chapter_number: 1.0, date_upload: 0, locked: false, memo: None, scanlator: None };
        db.sync_chapters(a, &[ch("x", "Chapter 1"), ch("y", "Chapter 2")]).unwrap();
        db.sync_chapters(n, &[ch("p", "Prologue")]).unwrap();
        let ca = db.chapters(a).unwrap();
        let cn = db.chapters(n).unwrap();
        // Marked but gone; on disk but unmarked (a manga page folder and a novel text file).
        db.set_download_path(ca[0].id, Some("Ice_ Lord/Chapter 1")).unwrap();
        std::fs::create_dir_all(d.dir().join("Ice_ Lord/Chapter 2")).unwrap();
        std::fs::write(d.dir().join("Ice_ Lord/Chapter 2/000.png"), b"x").unwrap();
        std::fs::create_dir_all(d.dir().join("Some Novel")).unwrap();
        std::fs::write(d.dir().join("Some Novel/Prologue.txt"), b"text").unwrap();
        std::fs::create_dir_all(d.dir().join("Ice_ Lord/Chapter 1")).unwrap(); // empty: not a download
        db.set_download_path(ca[0].id, Some("Ice_ Lord/Gone")).unwrap();

        assert_eq!(d.reindex(&db).unwrap(), (1, 2));
        assert!(!d.is_downloaded(&db, ca[0].id));
        assert_eq!(db.download_path(ca[1].id).unwrap().as_deref(), Some("Ice_ Lord/Chapter 2"));
        assert_eq!(db.download_path(cn[0].id).unwrap().as_deref(), Some("Some Novel/Prologue.txt"));
        assert_eq!(d.reindex(&db).unwrap(), (0, 0), "a second run changes nothing");
        drop(db);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn reorder_follows_the_given_ids_and_keeps_the_rest_after() {
        let d = Downloads::new(std::env::temp_dir().join("kizuna-dl-reorder-test")).unwrap();
        let item = |id: i64| QueueItem { chapter_id: id, novel_id: 1, chapter_name: String::new(), novel_title: String::new() };
        d.inner.lock().unwrap().queue.extend([1, 2, 3, 4].map(item));
        d.reorder(&[3, 1]);
        let ids: Vec<i64> = d.snapshot().1.iter().map(|q| q.chapter_id).collect();
        assert_eq!(ids, [3, 1, 2, 4]);
    }

    #[test]
    fn take_next_runs_one_chapter_per_source_up_to_the_limit() {
        let item = |id: i64, novel: i64| QueueItem { chapter_id: id, novel_id: novel, chapter_name: String::new(), novel_title: String::new() };
        let mut inner = Inner::default();
        // Titles 1 and 2 share source "a"; title 3 is on "b"; title 4 on "c".
        for (n, s) in [(1, "a"), (2, "a"), (3, "b"), (4, "c")] {
            inner.sources.insert(n, s.into());
        }
        inner.queue.extend([item(10, 1), item(11, 1), item(20, 2), item(30, 3), item(40, 4)]);
        assert_eq!(Downloads::take_next(&mut inner, 2).map(|q| q.chapter_id), Some(10));
        // Source "a" is busy (title 2 too), so title 3's chapter goes next.
        assert_eq!(Downloads::take_next(&mut inner, 2).map(|q| q.chapter_id), Some(30));
        assert!(Downloads::take_next(&mut inner, 2).is_none(), "limit reached");
        assert_eq!(Downloads::take_next(&mut inner, 3).map(|q| q.chapter_id), Some(40));
        assert!(Downloads::take_next(&mut inner, 5).is_none(), "every queued source is busy");
        inner.active.retain(|a| a.chapter_id != 10);
        assert_eq!(Downloads::take_next(&mut inner, 5).map(|q| q.chapter_id), Some(11));
    }

    #[test]
    fn cbz_downloads_serve_their_pages() {
        let root = std::env::temp_dir().join(format!("kizuna-dl-cbz-{}-{}", std::process::id(), crate::db::now_ms()));
        let d = Downloads::new(root.join("downloads")).unwrap();
        let db = Db::open(&root.join("t.db")).unwrap();
        let a = db.upsert_listed("1", "/a", "Tom & Jerry <3", None, "manga").unwrap();
        let ch = crate::plugins::ChapterItem { name: "Chapter 1".into(), url: "x".into(), chapter_number: 1.0, date_upload: 0, locked: false, memo: None, scanlator: None };
        db.sync_chapters(a, &[ch]).unwrap();
        let (novel, chapter) = (db.novel(a).unwrap(), db.chapters(a).unwrap().remove(0));
        let pages = root.join("pages");
        std::fs::create_dir_all(&pages).unwrap();
        std::fs::write(pages.join("001.png"), b"two").unwrap();
        std::fs::write(pages.join("000.webp"), b"one").unwrap();
        let rel = d.target(&db, &novel, &chapter, Some("cbz")).unwrap();
        assert_eq!(rel, "Tom & Jerry _3/Chapter 1.cbz");
        std::fs::create_dir_all(d.dir().join("Tom & Jerry _3")).unwrap();
        write_cbz(&pages, &d.dir().join(&rel), &novel, &chapter).unwrap();
        db.set_download_path(chapter.id, Some(&rel)).unwrap();

        assert_eq!(d.pages(&db, chapter.id).unwrap(), ["000.webp", "001.png"], "ComicInfo.xml isn't a page");
        assert_eq!(d.page_bytes(&db, &format!("{}/001.png", chapter.id)).unwrap(), b"two");
        assert!(d.page_bytes(&db, &format!("{}/ComicInfo.xml", chapter.id)).is_none());
        let mut zip = zip::ZipArchive::new(std::fs::File::open(d.dir().join(&rel)).unwrap()).unwrap();
        let mut info = String::new();
        std::io::Read::read_to_string(&mut zip.by_name("ComicInfo.xml").unwrap(), &mut info).unwrap();
        assert!(info.contains("<Series>Tom &amp; Jerry &lt;3</Series>") && info.contains("<Number>1</Number>"), "{info}");
        // Reindex finds a CBZ the database forgot.
        db.set_download_path(chapter.id, None).unwrap();
        assert_eq!(d.reindex(&db).unwrap(), (0, 1));
        d.delete(&db, &[chapter.id]).unwrap();
        assert!(!d.dir().join(&rel).exists());
        drop(db);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn prefetched_page_lists_are_handed_over_once_and_not_when_stale() {
        let d = Downloads::new(std::env::temp_dir().join("kizuna-dl-prefetch-test")).unwrap();
        let page = |i: i32| crate::manga::PageDto { index: i, url: format!("p{i}"), image_url: None };
        let fresh = std::thread::spawn(move || Ok(vec![page(0), page(1)]));
        let stale = std::thread::spawn(move || Ok(vec![page(0)]));
        let failed = std::thread::spawn(|| Err(anyhow::anyhow!("offline")));
        {
            let mut pre = d.prefetched.lock().unwrap();
            pre.insert(1, Prefetch { started: Instant::now(), handle: fresh });
            pre.insert(2, Prefetch { started: Instant::now() - PREFETCH_MAX_AGE - Duration::from_secs(1), handle: stale });
            pre.insert(3, Prefetch { started: Instant::now(), handle: failed });
        }
        assert_eq!(d.take_prefetched(1).map(|l| l.len()), Some(2));
        assert!(d.take_prefetched(1).is_none(), "taken once");
        assert!(d.take_prefetched(2).is_none(), "too old: fetched again");
        assert!(d.take_prefetched(3).is_none(), "a failed prefetch falls back to a normal fetch");
        assert!(d.take_prefetched(4).is_none());
    }

    #[test]
    fn file_head_reads_only_the_magic_bytes() {
        let p = std::env::temp_dir().join(format!("kizuna-dl-head-{}.img", std::process::id()));
        let mut bytes = b"RIFF\0\0\0\0WEBPVP8 ".to_vec();
        bytes.extend(std::iter::repeat_n(7u8, 4096));
        std::fs::write(&p, &bytes).unwrap();
        let head = file_head(&p).unwrap();
        assert_eq!(head.len(), 16);
        assert_eq!(crate::manga::images::extension(&head), "webp");
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn progress_events_use_camel_case_fields() {
        let json = serde_json::to_value(Progress::Progress { chapter_id: 7, done: 2, total: 9 }).unwrap();
        assert_eq!(json, serde_json::json!({ "state": "progress", "chapterId": 7, "done": 2, "total": 9 }));
        let json = serde_json::to_value(Progress::Done { chapter_id: 7, novel_id: 3 }).unwrap();
        assert_eq!(json, serde_json::json!({ "state": "done", "chapterId": 7, "novelId": 3 }));
    }

    #[test]
    fn names_are_safe_on_windows() {
        assert_eq!(safe_name("Ice Lord", "x"), "Ice Lord");
        assert_eq!(safe_name("Re:Zero? <Part 2> \"A|B\"*", "x"), "Re_Zero_ _Part 2_ _A_B__");
        assert_eq!(safe_name("  Chapter 12...  ", "x"), "Chapter 12");
        assert_eq!(safe_name("a/b\\c", "x"), "a_b_c");
        assert_eq!(safe_name("CON", "x"), "CON_");
        assert_eq!(safe_name("com1.txt", "x"), "com1.txt_");
        assert_eq!(safe_name("Comic", "x"), "Comic");
        assert_eq!(safe_name("...", "Fallback"), "Fallback");
        assert_eq!(safe_name(&"長".repeat(200), "x").chars().count(), MAX_NAME);
    }

    #[test]
    fn stored_paths_must_be_plain() {
        assert!(is_plain_relative("Ice Lord/Chapter 12"));
        for bad in ["", "../x", "Ice Lord/../../etc", "C:/Windows", "/abs", "\\\\server\\share"] {
            assert!(!is_plain_relative(bad), "{bad}");
        }
    }

    #[test]
    fn readable_targets_with_collisions_and_page_refs() {
        let root = std::env::temp_dir().join(format!("kizuna-dl-test-{}-{}", std::process::id(), crate::db::now_ms()));
        let d = Downloads::new(root.join("downloads")).unwrap();
        let db = Db::open(&root.join("t.db")).unwrap();
        let a = db.upsert_listed("1", "/a", "Ice: Lord", None, "manga").unwrap();
        let b = db.upsert_listed("2", "/b", "Ice: Lord", None, "manga").unwrap();
        let ch = |url: &str| crate::plugins::ChapterItem { name: "Chapter 12".into(), url: url.into(), chapter_number: 12.0, date_upload: 0, locked: false, memo: None, scanlator: None };
        db.sync_chapters(a, &[ch("x"), ch("y")]).unwrap();
        db.sync_chapters(b, &[ch("z")]).unwrap();
        let (na, nb) = (db.novel(a).unwrap(), db.novel(b).unwrap());
        let ca = db.chapters(a).unwrap();
        let cb = db.chapters(b).unwrap();

        let first = d.target(&db, &na, &ca[0], None).unwrap();
        assert_eq!(first, "Ice_ Lord/Chapter 12");
        std::fs::create_dir_all(d.dir().join(&first)).unwrap();
        std::fs::write(d.dir().join(&first).join("000.webp"), b"x").unwrap();
        db.set_download_path(ca[0].id, Some(&first)).unwrap();

        // Same chapter name in the same manga, then the same title from another source.
        assert_eq!(d.target(&db, &na, &ca[1], None).unwrap(), format!("Ice_ Lord/Chapter 12 ({})", ca[1].id));
        assert_eq!(d.target(&db, &nb, &cb[0], None).unwrap(), format!("Ice_ Lord ({b})/Chapter 12"));

        // The kimg route only serves files of downloaded chapters.
        assert_eq!(d.pages(&db, ca[0].id).unwrap(), ["000.webp"]);
        assert!(d.page_bytes(&db, &format!("{}/000.webp", ca[0].id)).is_some());
        for bad in [format!("{}/../x", ca[0].id), format!("{}/.hidden", ca[0].id), format!("{}/000.webp", ca[1].id), "x/000.webp".into()] {
            assert!(d.page_bytes(&db, &bad).is_none(), "{bad}");
        }
        assert_eq!(d.downloaded(&db, a), [ca[0].id]);

        d.delete(&db, &[ca[0].id]).unwrap();
        assert!(!d.dir().join("Ice_ Lord").exists(), "empty title folder removed");
        assert!(d.downloaded(&db, a).is_empty());

        // Moving the folder keeps downloads working (paths are relative).
        db.set_download_path(ca[1].id, Some("Ice_ Lord/Chapter 12 b")).unwrap();
        std::fs::create_dir_all(d.dir().join("Ice_ Lord/Chapter 12 b")).unwrap();
        std::fs::write(d.dir().join("Ice_ Lord/Chapter 12 b/000.png"), b"x").unwrap();
        let moved = root.join("elsewhere");
        d.move_to(&moved).unwrap();
        assert_eq!(d.dir(), moved);
        assert_eq!(d.pages(&db, ca[1].id).unwrap(), ["000.png"]);
        assert!(d.move_to(&moved.join("inside")).is_err(), "can't move into itself");
        drop(db);
        let _ = std::fs::remove_dir_all(root);
    }
}

/// Bytes used by the files under `p` (0 when it doesn't exist).
pub fn dir_size(p: &Path) -> u64 {
    std::fs::read_dir(p)
        .map(|it| {
            it.flatten()
                .map(|e| match e.metadata() {
                    Ok(m) if m.is_dir() => dir_size(&e.path()),
                    Ok(m) => m.len(),
                    Err(_) => 0,
                })
                .sum()
        })
        .unwrap_or(0)
}
