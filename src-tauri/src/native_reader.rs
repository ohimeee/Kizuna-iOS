//! Android's native manga reader (ReaderActivity, Kotlin): what it asks of the Rust core over JNI.
//!
//! The web side opens it (`native_reader_open`) with the chapter order and settings already worked
//! out and waits; the reader then asks here for page lists, page files and progress saves, so
//! downloads, the image cache, source headers, history and the widget work as in the web reader.
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

use anyhow::{Context, Result, anyhow};
use jni::JNIEnv;
use jni::objects::{JClass, JString};
use jni::sys::{jboolean, jint, jlong, jstring};
use serde_json::{Value, json};

use crate::commands::{AppState, MangaPageRef};
use crate::manga::page_lists;

static STATE: OnceLock<(Arc<AppState>, tauri::AppHandle)> = OnceLock::new();
/// Waits for the open reader to close (`open`); a new reader replaces it.
static CLOSED: Mutex<Option<Sender<String>>> = Mutex::new(None);
/// Page lists of the last few chapters, so a page request doesn't ask the source again.
static LISTS: Mutex<VecDeque<(i64, Arc<Chapter>)>> = Mutex::new(VecDeque::new());
const KEEP_LISTS: usize = 4;

struct Chapter {
    source: String,
    pages: Vec<MangaPageRef>,
    /// Read from the saved copy, so its image links may have expired.
    saved: bool,
}

pub fn init(state: Arc<AppState>, app: tauri::AppHandle) {
    let _ = STATE.set((state, app));
}

/// Opens the reader and blocks until it closes; returns what ReaderActivity reported.
pub fn open(session: &Value) -> Result<Value> {
    warm(session);
    let (tx, rx) = channel();
    *CLOSED.lock().unwrap() = Some(tx);
    if let Err(e) = crate::android_bg::open_reader(&session.to_string()) {
        CLOSED.lock().unwrap().take();
        return Err(e);
    }
    let reply = rx.recv().context("the reader was replaced by another one")?;
    Ok(serde_json::from_str(&reply)?)
}

fn state() -> Result<&'static Arc<AppState>> {
    STATE.get().map(|s| &s.0).ok_or_else(|| anyhow!("the app isn't ready"))
}

fn app() -> Result<&'static tauri::AppHandle> {
    STATE.get().map(|s| &s.1).ok_or_else(|| anyhow!("the app isn't ready"))
}

/// The long-press menu: "save", "share" or "cover". Returns what to tell the user ("" = nothing).
fn page_action(id: i64, index: usize, action: &str, stem: &str) -> Result<String> {
    let s = state()?;
    let bytes = std::fs::read(page_file(s, id, index, false)?)?;
    if action == "cover" {
        crate::commands::store_cover(s, s.db.chapter(id)?.novel_id, &bytes)?;
        crate::widget::schedule(s.clone());
        return Ok("Cover changed".into());
    }
    let mime = crate::manga::images::sniff(&bytes);
    let (path, name) = crate::commands::picture_to_cache(s, &bytes, stem)?;
    if action == "save" {
        let at = crate::commands::save_picture(app()?, &path, &name, mime).map_err(|e| anyhow!(e))?;
        return Ok(if at.is_empty() { at } else { format!("Page saved to {at}") });
    }
    use tauri::Manager;
    let b = app()?
        .try_state::<tauri_plugin_kizuna_browser::Browser<tauri::Wry>>()
        .ok_or_else(|| anyhow!("sharing isn't available"))?;
    b.share_file(&path.to_string_lossy(), mime, None).map_err(|e| anyhow!(e))?;
    Ok(String::new())
}

/// Changes made in the reader: `{"setting": key, "value": v}`, `{"bookmark": chapterId, "on": bool}`
/// or `{"download": [chapterId, ...]}` (download ahead).
fn change(what: &Value) -> Result<()> {
    let s = state()?;
    if let Some(key) = what["setting"].as_str() {
        s.db.set_setting(key, &what["value"])?;
    } else if let Some(id) = what["bookmark"].as_i64() {
        s.db.set_bookmark(&[id], what["on"].as_bool() == Some(true))?;
    } else if let Some(ids) = what["download"].as_array() {
        crate::commands::enqueue_downloads(s, app()?, ids.iter().filter_map(Value::as_i64).collect())?;
    }
    Ok(())
}

/// Starts on the chapter and the page it opens at while ReaderActivity is still coming up. An
/// error is dropped here: the reader asks again and shows it.
fn warm(session: &Value) {
    let start = session["start"].as_u64().unwrap_or(0) as usize;
    let Some(id) = session["chapters"][start]["id"].as_i64() else { return };
    std::thread::spawn(move || {
        let r = state().and_then(|s| {
            let ch = s.db.chapter(id)?;
            let last = pages(s, id, None)?.pages.len().saturating_sub(1);
            let at = if ch.read { 0 } else { (ch.last_paragraph.max(0) as usize).min(last) };
            page_file(s, id, at, false)
        });
        if let Err(e) = r {
            crate::log_warn!("reader", "loading chapter {id} early: {e:#}");
        }
    });
}

/// A chapter's page list: from memory, the saved copy, or the source. `stale` is a list whose
/// pages wouldn't load, which is asked for again.
fn pages(s: &AppState, id: i64, stale: Option<&Arc<Chapter>>) -> Result<Arc<Chapter>> {
    let _turn = Turn::take((id, usize::MAX)); // one request per chapter
    if let Some((_, c)) = LISTS.lock().unwrap().iter().find(|(i, _)| *i == id)
        && !stale.is_some_and(|old| Arc::ptr_eq(old, c))
    {
        return Ok(c.clone());
    }
    let chapter = s.db.chapter(id)?;
    let source = s.db.novel(chapter.novel_id)?.source_id;
    // Downloaded chapters and the local source are already on the device.
    let online = source != crate::commands::LOCAL_SOURCE_ID && s.downloads.pages(&s.db, id).is_none();
    let (file, key) = page_lists::file_and_key(s, id, &source, &chapter.url);
    let saved = if online && stale.is_none() { page_lists::saved(&file, &key) } else { None };
    let list = Arc::new(match saved {
        Some(pages) => Chapter { source, pages, saved: true },
        None => {
            let pages = crate::commands::manga_page_list(s, id)?;
            if online && !pages.is_empty() && let Err(e) = page_lists::save(&file, &key, &pages) {
                crate::log_warn!("reader", "saving the page list of chapter {id}: {e:#}");
            }
            Chapter { source, pages, saved: false }
        }
    });
    let mut lists = LISTS.lock().unwrap();
    lists.retain(|(i, _)| *i != id);
    lists.push_back((id, list.clone()));
    while lists.len() > KEEP_LISTS {
        lists.pop_front();
    }
    Ok(list)
}

/// Pages taken out of a CBZ for decoding, in their own folder so they can be dropped together.
fn cbz_dir(s: &AppState) -> PathBuf {
    s.image_cache.with_file_name("reader-pages")
}

/// The file holding a page, fetched or unpacked first when needed. `refetch` drops a cached copy
/// that wouldn't decode (a download cut short).
fn page_file(s: &AppState, id: i64, index: usize, refetch: bool) -> Result<PathBuf> {
    let _turn = Turn::take((id, index));
    let mut chapter = pages(s, id, None)?;
    // The last try didn't decode: an expired link can answer with an error page.
    if refetch && chapter.saved {
        chapter = pages(s, id, Some(&chapter))?;
    }
    match page_of(s, &chapter, id, index, refetch) {
        Err(_) if chapter.saved => page_of(s, &*pages(s, id, Some(&chapter))?, id, index, refetch),
        r => r,
    }
}

fn page_of(s: &AppState, chapter: &Chapter, id: i64, index: usize, refetch: bool) -> Result<PathBuf> {
    let page = chapter.pages.get(index).ok_or_else(|| anyhow!("no page {}", index + 1))?;
    if let Some(local) = &page.local {
        let file = local.split_once('/').map(|(_, f)| f).unwrap_or(local);
        if let Some(p) = s.downloads.page_path(&s.db, id, file) {
            return Ok(p);
        }
        let dir = cbz_dir(s);
        let out = dir.join(format!("{id}-{index}"));
        if refetch || !out.is_file() {
            let bytes = s.downloads.page_bytes(&s.db, local).ok_or_else(|| anyhow!("the downloaded page is missing"))?;
            std::fs::create_dir_all(&dir)?;
            let tmp = dir.join(format!("{id}-{index}.part"));
            std::fs::write(&tmp, bytes)?;
            std::fs::rename(&tmp, &out)?;
        }
        return Ok(out);
    }
    // Same key as the web reader's kimg URL (src/lib/manga.ts mangaPageImage): one cached copy.
    let image = page.image.as_deref();
    let page_url = (!page.page_url.is_empty() && image != Some(page.page_url.as_str())).then_some(page.page_url.as_str());
    let fetch = || crate::manga::images::cached_file(&s.manga, &s.plugins, &s.image_cache, &chapter.source, image, page_url);
    let path = fetch()?;
    if refetch {
        std::fs::remove_file(&path)?;
        return fetch();
    }
    Ok(path)
}

/// One fetch at a time per page: opening the next chapter while its first pages are being fetched
/// ahead asks for the same page twice, and both would write the same partial file.
struct Turn((i64, usize));
static BUSY: (Mutex<Vec<(i64, usize)>>, Condvar) = (Mutex::new(Vec::new()), Condvar::new());
impl Turn {
    fn take(page: (i64, usize)) -> Turn {
        let mut busy = BUSY.0.lock().unwrap();
        while busy.contains(&page) {
            busy = BUSY.1.wait(busy).unwrap();
        }
        busy.push(page);
        Turn(page)
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        BUSY.0.lock().unwrap().retain(|p| *p != self.0);
        BUSY.1.notify_all();
    }
}

fn reply(env: &mut JNIEnv, r: Result<Value>) -> jstring {
    let v = r.unwrap_or_else(|e| json!({ "error": crate::errors::user_text(&e) }));
    env.new_string(v.to_string()).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}

/// ReaderNative.chapter: `{name, read, lastPage, pages}`; blocks while the source answers.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_kizuna_beta_reader_ReaderNative_chapter<'l>(mut env: JNIEnv<'l>, _c: JClass<'l>, id: jlong) -> jstring {
    let r = (|| {
        let s = state()?;
        let ch = s.db.chapter(id)?;
        let list = pages(s, id, None)?;
        Ok(json!({ "name": ch.name, "read": ch.read, "lastPage": ch.last_paragraph, "pages": list.pages.len() }))
    })();
    reply(&mut env, r)
}

/// ReaderNative.page: `{path}`; blocks while the page is fetched.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_kizuna_beta_reader_ReaderNative_page<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    id: jlong,
    index: jint,
    refetch: jboolean,
) -> jstring {
    let r = state()
        .and_then(|s| page_file(s, id, index.max(0) as usize, refetch != 0))
        .map(|p: PathBuf| json!({ "path": p.to_string_lossy() }));
    reply(&mut env, r)
}

/// ReaderNative.webUrl: `{url}`, empty when the extension has no address for the chapter.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_kizuna_beta_reader_ReaderNative_webUrl<'l>(mut env: JNIEnv<'l>, _c: JClass<'l>, id: jlong) -> jstring {
    let r = state()
        .and_then(|s| crate::commands::extension_page(s, id, true))
        .map(|u| json!({ "url": u.unwrap_or_default() }));
    reply(&mut env, r)
}

/// ReaderNative.progress: the same save the web reader makes (history, read mark, widget).
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_kizuna_beta_reader_ReaderNative_progress<'l>(
    _env: JNIEnv<'l>,
    _c: JClass<'l>,
    id: jlong,
    page: jint,
    percent: jint,
    read: jboolean,
) {
    let r = state().and_then(|s| {
        if s.db.save_progress(id, page as i64, percent as i64, read != 0)? {
            crate::widget::schedule(s.clone());
        }
        Ok(())
    });
    if let Err(e) = r {
        crate::log_warn!("reader", "saving progress: {e:#}");
    }
}

/// ReaderNative.pageAction: `{message}`; blocks while the page is read and handed over.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_kizuna_beta_reader_ReaderNative_pageAction<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    id: jlong,
    index: jint,
    action: JString<'l>,
    stem: JString<'l>,
) -> jstring {
    let action: String = env.get_string(&action).map(Into::into).unwrap_or_default();
    let stem: String = env.get_string(&stem).map(Into::into).unwrap_or_default();
    let r = page_action(id, index.max(0) as usize, &action, &stem).map(|m| json!({ "message": m }));
    reply(&mut env, r)
}

/// ReaderNative.change: see `change`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_kizuna_beta_reader_ReaderNative_change<'l>(mut env: JNIEnv<'l>, _c: JClass<'l>, what: JString<'l>) {
    let what: String = env.get_string(&what).map(Into::into).unwrap_or_default();
    if let Err(e) = serde_json::from_str(&what).map_err(Into::into).and_then(|v| change(&v)) {
        crate::log_warn!("reader", "saving a change: {e:#}");
    }
}

/// ReaderNative.closed: the reader is done; `result` goes back to the waiting web side.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_kizuna_beta_reader_ReaderNative_closed<'l>(mut env: JNIEnv<'l>, _c: JClass<'l>, result: JString<'l>) {
    let result: String = env.get_string(&result).map(Into::into).unwrap_or_default();
    if let Some(tx) = CLOSED.lock().unwrap().take() {
        let _ = tx.send(result);
    }
    LISTS.lock().unwrap().clear();
    if let Ok(s) = state() {
        remove_dir(&cbz_dir(s));
    }
}

fn remove_dir(dir: &Path) {
    if dir.is_dir() && let Err(e) = std::fs::remove_dir_all(dir) {
        crate::log_warn!("reader", "clearing {}: {e}", dir.display());
    }
}
