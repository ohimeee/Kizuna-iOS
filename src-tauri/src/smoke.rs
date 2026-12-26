//! CI self-test (`KIZUNA_SMOKE=1`): after startup, run the novel chain against live sources the
//! way the UI would (index → install → popular → details → chapters → chapter text) and write a
//! JSON report to `<app data>/smoke.json`. The iOS workflow launches the Simulator app with the
//! variable set and reads the report back, so plugins, QuickJS, networking and SQLite are tested
//! on iOS itself, not just the build. Never runs unless the variable is set.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use anyhow::{Context, Result};
use serde::Serialize;

use crate::commands::AppState;
use crate::plugins;

/// How many sources to try before giving up (some may be down or behind Cloudflare).
const MAX_SOURCES: usize = 8;

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
struct Report {
    ok: bool,
    index_entries: usize,
    attempts: Vec<Attempt>,
    seconds: f64,
    error: Option<String>,
    /// The JS manga chain (MangaDex): popular → chapters → pages → one page image.
    manga: Option<MangaAttempt>,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
struct MangaAttempt {
    ok: bool,
    source: String,
    title: Option<String>,
    chapters: usize,
    pages: usize,
    image_bytes: u64,
    cover_bytes: u64,
    /// Pages saved by downloading the first chapter through the download queue's code.
    downloaded_pages: usize,
    /// A backup of the library made here, read back: its titles.
    backup_titles: usize,
    error: Option<String>,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
struct Attempt {
    source: String,
    popular: usize,
    novel: Option<String>,
    chapters: usize,
    chapter_chars: usize,
    error: Option<String>,
}

pub fn enabled() -> bool {
    std::env::var_os("KIZUNA_SMOKE").is_some()
}

/// Starts the self-test on a background thread.
pub fn start(state: Arc<AppState>, out: PathBuf) {
    std::thread::spawn(move || {
        let started = Instant::now();
        let mut report = Report::default();
        // The UI should land on the library, not the onboarding.
        let _ = state.db.set_setting("onboarded", &serde_json::Value::Bool(true));
        if let Err(e) = run(&state, &mut report) {
            report.error = Some(format!("{e:#}"));
        }
        let mut manga = MangaAttempt::default();
        if let Err(e) = try_manga(&state, &out, &mut manga) {
            manga.error = Some(format!("{e:#}"));
        }
        report.manga = Some(manga);
        report.seconds = started.elapsed().as_secs_f64();
        let text = serde_json::to_string_pretty(&report).unwrap_or_default();
        let _ = std::fs::write(&out, &text);
        println!("KIZUNA_SMOKE {text}");
    });
}

fn run(state: &AppState, report: &mut Report) -> Result<()> {
    let index = plugins::fetch_index(plugins::DEFAULT_INDEX_URL).context("source index")?;
    report.index_entries = index.len();
    for entry in index.iter().take(MAX_SOURCES) {
        let mut attempt = Attempt { source: entry.name.clone(), ..Default::default() };
        let result = try_source(state, entry, &mut attempt);
        let done = result.is_ok();
        if let Err(e) = result {
            attempt.error = Some(format!("{e:#}"));
        }
        report.attempts.push(attempt);
        if done {
            report.ok = true;
            break;
        }
    }
    Ok(())
}

fn try_source(state: &AppState, entry: &plugins::IndexEntry, a: &mut Attempt) -> Result<()> {
    let info = state.plugins.install(entry).context("install")?;
    let path = state.plugins.path_for(&info.id)?;
    let page = plugins::popular(&path, 1).context("popular")?;
    a.popular = page.novels.len();
    let first = page.novels.first().context("popular returned no novels")?;
    a.novel = Some(first.title.clone());
    let id = state.db.upsert_listed_novel(&info.id, &first.url, &first.title, first.cover.as_deref())?;
    let details = plugins::details(&path, &first.url).context("details")?;
    state.db.apply_details(id, &details)?;
    let list = plugins::chapters(&path, &first.url).context("chapters")?;
    a.chapters = list.len();
    state.db.sync_chapters(id, &list)?;
    // Shows up in the library screenshot.
    state.db.set_favorite(id, true)?;
    let chapter = list.iter().find(|c| !c.locked).context("no readable chapter")?;
    let text = plugins::content(&path, &chapter.url).context("chapter text")?;
    a.chapter_chars = text.chars().count();
    anyhow::ensure!(a.chapter_chars > 200, "chapter text is suspiciously short ({} chars)", a.chapter_chars);
    Ok(())
}

fn try_manga(state: &AppState, out: &std::path::Path, m: &mut MangaAttempt) -> Result<()> {
    let index = plugins::fetch_index(plugins::MANGA_INDEX_URL).context("manga index")?;
    let entry = index.first().context("manga index is empty")?;
    m.source = entry.name.clone();
    let info = state.plugins.install(entry).context("install")?;
    anyhow::ensure!(info.kind == "manga", "{} isn't a manga plugin", info.name);
    let path = state.plugins.path_for(&info.id)?;
    let page = plugins::popular(&path, 1).context("popular")?;
    // Licensed titles can have only chapters hosted elsewhere (MangaDex lists those with their
    // absolute external URL): take the first title with a chapter on the site itself.
    let hosted = |c: &plugins::ChapterItem| !c.url.starts_with("http");
    let (novel, list, read) = page
        .novels
        .iter()
        .take(8)
        .find_map(|n| {
            let list = plugins::chapters(&path, &n.url).ok()?;
            let read = list.iter().find(|c| hosted(c))?.clone();
            Some((n, list, read))
        })
        .context("no title with chapters on the site")?;
    m.title = Some(novel.title.clone());
    m.chapters = list.len();
    let id = state.db.upsert_listed(&info.id, &novel.url, &novel.title, novel.cover.as_deref(), "manga")?;
    state.db.sync_chapters(id, &list)?;
    state.db.set_favorite(id, true)?;
    let images = plugins::pages(&path, &read.url).context("pages")?;
    m.pages = images.len();
    let first = images.first().context("chapter has no pages")?;
    let file = out.with_file_name("smoke-page");
    plugins::http::HTTP.download_with(&first.url, &first.headers, &file).context("page image")?;
    m.image_bytes = std::fs::metadata(&file)?.len();
    anyhow::ensure!(m.image_bytes > 10_000, "page image is only {} bytes", m.image_bytes);
    // The cover, with the headers the kimg route sends (Referer + the plugin's imageHeaders).
    if let Some(cover) = &novel.cover {
        let mut headers = std::collections::HashMap::new();
        headers.insert("Referer".to_string(), format!("{}/", info.base_url.trim_end_matches('/')));
        headers.extend(info.image_headers.clone());
        let file = out.with_file_name("smoke-cover");
        plugins::http::HTTP.download_with(cover, &headers, &file).context("cover image")?;
        m.cover_bytes = std::fs::metadata(&file)?.len();
        anyhow::ensure!(m.cover_bytes > 2_000, "cover is only {} bytes", m.cover_bytes);
    }
    // Download the chapter the way the queue does, then check the reader would find every page.
    let ch = state.db.chapters(id)?.into_iter().find(|c| c.url == read.url).context("saved chapter")?;
    let item = crate::downloads::QueueItem { chapter_id: ch.id, novel_id: id, chapter_name: ch.name.clone(), novel_title: novel.title.clone() };
    crate::downloads::fetch_and_save(state, &item, &|_, _| {}).context("download")?;
    m.downloaded_pages = state.downloads.pages(&state.db, ch.id).map(|p| p.len()).unwrap_or(0);
    anyhow::ensure!(m.downloaded_pages == m.pages, "downloaded {} of {} pages", m.downloaded_pages, m.pages);
    // A source that lists nothing must leave the chapters alone.
    anyhow::ensure!(state.db.sync_chapters(id, &[]).is_err(), "an empty chapter list was accepted");
    anyhow::ensure!(!state.db.chapters(id)?.is_empty(), "an empty chapter list deleted the chapters");
    let (bytes, _) = crate::commands::backup_bytes(state).context("backup")?;
    m.backup_titles = crate::backup::parse(&bytes).context("reading the backup back")?.manga.len();
    anyhow::ensure!(m.backup_titles > 0, "the backup has no titles");
    m.ok = true;
    Ok(())
}
