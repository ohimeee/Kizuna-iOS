//! Tauri commands: the UI's API. Every command runs its work on a blocking thread — plugin
//! calls do synchronous network I/O and SQLite is synchronous too.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::State;

use crate::db::{self, Category, Chapter, Db, HistoryItem, LibraryItem, Novel, UpdateItem};
use crate::downloads::{Downloads, QueueItem};
use crate::plugins::{self, IndexEntry, NovelPage, PluginStore, SourceInfo};

pub struct AppState {
    pub db: Db,
    pub plugins: PluginStore,
    pub downloads: Downloads,
    pub manga: manga::ExtHost,
    pub manga_tmp: std::path::PathBuf,
    /// `<app data>/downloads`, used when the user hasn't picked another folder.
    pub default_downloads: std::path::PathBuf,
    pub image_cache: std::path::PathBuf,
    /// `<app data>/covers`: covers the user set (Edit, or a manga page's "Set as cover").
    pub covers: std::path::PathBuf,
    /// `<app data>/fonts`: fonts the user added to the novel reader.
    pub fonts: std::path::PathBuf,
    /// `<app data>/backups`: automatic backups.
    pub backups: std::path::PathBuf,
}

impl AppState {
    /// Opens the database, sources, downloads and manga host under `data_dir`. Used by the app at
    /// startup and by Android's background library update (no window, possibly no Tauri runtime).
    pub fn open(data_dir: &std::path::Path, image_cache: std::path::PathBuf) -> anyhow::Result<Self> {
        std::fs::create_dir_all(data_dir)?;
        let db = Db::open(&data_dir.join("kizuna.db"))?;
        let verbose = db.settings().ok().and_then(|s| s.get(crate::applog::VERBOSE_SETTING).and_then(|v| v.as_bool())) == Some(true);
        crate::applog::init(data_dir, verbose);
        let doh = db.settings().ok().and_then(|s| s.get(crate::doh::SETTING).and_then(|v| v.as_str().map(String::from))).unwrap_or_default();
        crate::doh::init(data_dir, &doh);
        let plugins = PluginStore::new(data_dir.join("sources"))?;
        // The download folder the user picked (More -> Library), else the default.
        let default_downloads = data_dir.join("downloads");
        let chosen = db
            .settings()?
            .get(DOWNLOAD_DIR_SETTING)
            .and_then(|v| v.as_str())
            .filter(|p| !p.is_empty())
            .map(std::path::PathBuf::from);
        let downloads = chosen
            .and_then(|p| Downloads::new(p).ok())
            .map(Ok)
            .unwrap_or_else(|| Downloads::new(default_downloads.clone()))?;
        // Downloads from before readable names: <novel id>/<chapter id> -> <title>/<chapter>.
        downloads.migrate_numeric(&db);
        let manga = manga::ExtHost::new(manga::EnginePaths::resolve(&data_dir.join("manga-engine"), data_dir.join("manga")));
        Ok(AppState {
            db,
            plugins,
            downloads,
            manga,
            manga_tmp: data_dir.join("manga-tmp"),
            default_downloads,
            image_cache,
            covers: data_dir.join("covers"),
            fonts: data_dir.join("fonts"),
            backups: data_dir.join("backups"),
        })
    }
}

pub type Shared<'a> = State<'a, Arc<AppState>>;

type CmdResult<T> = Result<T, String>;

async fn blocking<T, F>(state: &Shared<'_>, f: F) -> CmdResult<T>
where
    T: Send + 'static,
    F: FnOnce(&AppState) -> anyhow::Result<T> + Send + 'static,
{
    let state = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || f(&state))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| crate::errors::user_text(&e))
}

/// Runs `blocking`, then refreshes the home-screen widget (Android) when it succeeded: for
/// commands that change which titles have unread updates, or their titles and covers.
async fn blocking_widget<T, F>(state: &Shared<'_>, f: F) -> CmdResult<T>
where
    T: Send + 'static,
    F: FnOnce(&AppState) -> anyhow::Result<T> + Send + 'static,
{
    let out = blocking(state, f).await?;
    crate::widget::schedule(Arc::clone(state.inner()));
    Ok(out)
}

// ---- sources -----------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledSource {
    #[serde(flatten)]
    info: Option<SourceInfo>,
    file: String,
    error: Option<String>,
}

#[tauri::command]
pub async fn sources_installed(state: Shared<'_>) -> CmdResult<Vec<InstalledSource>> {
    blocking(&state, |s| {
        Ok(s.plugins
            .list()
            .into_iter()
            .map(|(path, info)| {
                let file = path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
                match info {
                    Ok(i) => InstalledSource { info: Some(i), file, error: None },
                    Err(e) => InstalledSource { info: None, file, error: Some(format!("{e:#}")) },
                }
            })
            .collect())
    })
    .await
}

#[tauri::command]
pub async fn sources_index(state: Shared<'_>, url: Option<String>) -> CmdResult<Vec<IndexEntry>> {
    blocking(&state, move |s| match url {
        Some(u) => plugins::fetch_index(&u),
        // The default listing: novel sources. Manga on Android and Windows comes from Mihon
        // extension repos (index.min.json); iOS can't run those, so its JS manga sources are
        // listed too (a manga index that can't be reached never hides the novel ones).
        None => {
            let index = plugins::fetch_index(plugins::DEFAULT_INDEX_URL)?;
            refile_novels(s, &index)?;
            #[cfg(target_os = "ios")]
            let index = with_manga_index(index, plugins::fetch_index(plugins::MANGA_INDEX_URL));
            Ok(index)
        }
    })
    .await
}

/// The novel index with the JS manga index after it, its entries marked as manga.
#[cfg(any(target_os = "ios", test))]
fn with_manga_index(mut novels: Vec<IndexEntry>, manga: anyhow::Result<Vec<IndexEntry>>) -> Vec<IndexEntry> {
    match manga {
        Ok(manga) => novels.extend(manga.into_iter().map(|e| IndexEntry { kind: "manga".into(), ..e })),
        Err(e) => crate::log_warn!("sources", "manga index: {e:#}"),
    }
    novels
}

#[tauri::command]
pub async fn source_install(state: Shared<'_>, entry: IndexEntry) -> CmdResult<SourceInfo> {
    blocking(&state, move |s| s.plugins.install(&entry)).await
}

#[tauri::command]
pub async fn source_uninstall(state: Shared<'_>, source_id: String) -> CmdResult<()> {
    blocking(&state, move |s| s.plugins.uninstall(&source_id)).await
}

/// A source listing page, with each novel's local id and library flag attached.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowsePage {
    novels: Vec<BrowseItem>,
    has_next_page: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowseItem {
    id: i64,
    title: String,
    url: String,
    cover: Option<String>,
    favorite: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum BrowseQuery {
    Popular,
    Latest,
    Search { query: String, filters: serde_json::Map<String, serde_json::Value> },
}

#[tauri::command]
pub async fn source_browse(state: Shared<'_>, source_id: String, query: BrowseQuery, page: i32) -> CmdResult<BrowsePage> {
    blocking(&state, move |s| {
        let t = std::time::Instant::now();
        // A JS manga plugin lists manga: saved as such so they open in the manga reader.
        // (Path and kind come from the store's cached info, not another run of the script.)
        let (path, info) = s.plugins.info_for(&source_id)?;
        let kind = info.kind;
        let result: NovelPage = match &query {
            BrowseQuery::Popular => plugins::popular(&path, page)?,
            BrowseQuery::Latest => plugins::latest(&path, page)?,
            BrowseQuery::Search { query, filters } => {
                plugins::search(&path, query, page, &serde_json::Value::Object(filters.clone()).to_string())?
            }
        };
        let fetched_ms = t.elapsed().as_millis();
        let listed: Vec<db::ListedItem> = result
            .novels
            .iter()
            .map(|n| db::ListedItem { url: &n.url, title: &n.title, cover: n.cover.as_deref(), memo: None })
            .collect();
        let saved = s.db.upsert_listed_page(&source_id, &kind, &listed)?;
        drop(listed);
        let novels: Vec<BrowseItem> = result
            .novels
            .into_iter()
            .zip(saved)
            .map(|(n, (id, favorite))| BrowseItem { id, favorite, title: n.title, url: n.url, cover: n.cover })
            .collect();
        if matches!(query, BrowseQuery::Search { .. }) {
            crate::log_info!("search", "{}: {} results in {fetched_ms} ms (+{} ms saving)", info.name, novels.len(), t.elapsed().as_millis() - fetched_ms);
        }
        Ok(BrowsePage { novels, has_next_page: result.has_next_page })
    })
    .await
}

// ---- novels ------------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NovelView {
    novel: Novel,
    chapters: Vec<Chapter>,
    category_ids: Vec<i64>,
    source: Option<SourceInfo>,
    /// Chapter ids with an offline copy.
    downloaded: Vec<i64>,
    /// Display name of the source (novel plugin or manga extension).
    source_name: Option<String>,
    /// The chapter opened most recently; the chapter list scrolls to it.
    last_read_chapter_id: Option<i64>,
}

/// The source is an installed JS plugin (novel or manga), not a Mihon extension.
fn is_js_source(s: &AppState, source_id: &str) -> bool {
    s.plugins.path_for(source_id).is_ok()
}

fn manga_source_name(s: &AppState, source_id: &str) -> Option<String> {
    if cfg!(target_os = "android") && source_id == LOCAL_SOURCE_ID {
        return Some("Local source".into());
    }
    s.db.settings().ok()?.get(MANGA_SOURCE_CACHE)?.get(source_id)?.get("name")?.as_str().map(str::to_string)
}

fn novel_view(s: &AppState, id: i64) -> anyhow::Result<NovelView> {
    let novel = s.db.novel(id)?;
    let source = if novel.kind == "manga" {
        None
    } else {
        s.plugins.info_for(&novel.source_id).ok().map(|(_, i)| i)
    };
    let source_name = if novel.kind == "manga" {
        manga_source_name(s, &novel.source_id)
    } else {
        source.as_ref().map(|i| i.name.clone())
    };
    Ok(NovelView {
        chapters: s.db.chapters(id)?,
        category_ids: s.db.novel_categories(id)?,
        last_read_chapter_id: s.db.last_read_chapter(id)?,
        downloaded: s.downloads.downloaded(&s.db, id),
        novel,
        source,
        source_name,
    })
}

#[tauri::command]
pub async fn novel_get(state: Shared<'_>, id: i64) -> CmdResult<NovelView> {
    blocking(&state, move |s| novel_view(s, id)).await
}

/// Fetches details and/or the chapter list from the source, saves them, returns the result.
#[tauri::command]
pub async fn novel_refresh(
    app: tauri::AppHandle,
    state: Shared<'_>,
    id: i64,
    details: bool,
    chapters: bool,
    first: Option<bool>,
) -> CmdResult<NovelView> {
    let shared = Arc::clone(state.inner());
    blocking(&state, move |s| {
        if first == Some(true) && chapters && !details {
            first_chapters(app, shared, id)?;
            return novel_view(s, id);
        }
        refresh_novel(s, id, details, chapters)?;
        novel_view(s, id)
    })
    .await
}

/// The chapter list of a title opened for the first time (Android). A long list comes in pages: its
/// start is saved and announced (`chapters-partial`) while the rest is still loading.
fn first_chapters(app: tauri::AppHandle, s: Arc<AppState>, id: i64) -> anyhow::Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    use tauri::Emitter;
    let novel = s.db.novel(id)?;
    if novel.kind == "manga" && !is_js_source(&s, &novel.source_id) {
        return refresh_novel(&s, id, false, true);
    }
    let path = s.plugins.path_for(&novel.source_id)?;
    // Several long lists at once run into the site's request limit, and the title just opened waits
    // for it too: once a load has shown its start, a newer one takes over. The page asks for the
    // rest on the next visit.
    static NEWEST: AtomicU64 = AtomicU64::new(0);
    let mine = NEWEST.fetch_add(1, Ordering::SeqCst) + 1;
    let shown = std::rc::Rc::new(std::cell::Cell::new(false));
    // Clearing the database meanwhile can give the id to another title.
    let url = novel.url.clone();
    let same = move |s: &AppState| s.db.novel(id).is_ok_and(|n| n.url == url);
    let (state, same_now, shown_now) = (Arc::clone(&s), same.clone(), shown.clone());
    let on_partial = move |start: Vec<plugins::ChapterItem>| {
        // Never over a longer list (a load that was cut short, then started again).
        if same_now(&state)
            && state.db.chapter_count(id).is_ok_and(|n| n < start.len())
            && state.db.sync_first_chapters(id, &start).is_ok()
        {
            let _ = app.emit("chapters-partial", id);
            shown_now.set(true);
        }
    };
    let list = plugins::chapters_with_partial(&path, &novel.url, on_partial, move || {
        shown.get() && NEWEST.load(Ordering::SeqCst) != mine
    })?;
    anyhow::ensure!(same(&s), "this title was removed meanwhile");
    s.db.sync_first_chapters(id, &list)?;
    Ok(())
}

/// Fetches a title's details and/or chapter list from its source into the database.
fn refresh_novel(s: &AppState, id: i64, details: bool, chapters: bool) -> anyhow::Result<()> {
    let novel = s.db.novel(id)?;
    if novel.kind == "manga" && !is_js_source(s, &novel.source_id) {
        manga_refresh(s, &novel, details, chapters)?;
        return Ok(());
    }
    let path = s.plugins.path_for(&novel.source_id)?;
    if details {
        let d = plugins::details(&path, &novel.url)?;
        s.db.apply_details(id, &d)?;
    }
    if chapters {
        let list = plugins::chapters(&path, &novel.url)?;
        s.db.sync_chapters(id, &list)?;
    }
    Ok(())
}

/// Moves (or with `remove_old` false, copies) a library title to another source's entry `to`:
/// fetches the target's details and chapters, then copies library state (migrate.rs).
/// `delete_downloads` removes the old title's downloaded chapters.
#[tauri::command]
pub async fn novel_migrate(
    state: Shared<'_>,
    from: i64,
    to: i64,
    chapters: bool,
    categories: bool,
    remove_old: bool,
    delete_downloads: bool,
) -> CmdResult<crate::migrate::Outcome> {
    blocking(&state, move |s| {
        refresh_novel(s, to, true, true)?;
        let out = crate::migrate::migrate(&s.db, from, to, crate::migrate::Options { chapters, categories, remove_old })?;
        if delete_downloads {
            s.downloads.delete_novel(&s.db, from)?;
        }
        Ok(out)
    })
    .await
}

#[tauri::command]
pub async fn novel_set_favorite(state: Shared<'_>, id: i64, favorite: bool, category_ids: Option<Vec<i64>>) -> CmdResult<()> {
    blocking_widget(&state, move |s| {
        s.db.set_favorite(id, favorite)?;
        if let Some(c) = category_ids {
            s.db.set_novel_categories(id, &c)?;
        }
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn novel_set_categories(state: Shared<'_>, id: i64, category_ids: Vec<i64>) -> CmdResult<()> {
    blocking(&state, move |s| s.db.set_novel_categories(id, &category_ids)).await
}

// ---- chapters / reader -------------------------------------------------------------------

#[tauri::command]
pub async fn chapter_get(state: Shared<'_>, id: i64) -> CmdResult<Chapter> {
    blocking(&state, move |s| s.db.chapter(id)).await
}

#[tauri::command]
pub async fn chapter_content(state: Shared<'_>, chapter_id: i64) -> CmdResult<String> {
    blocking(&state, move |s| {
        let chapter = s.db.chapter(chapter_id)?;
        if let Some(saved) = s.downloads.read(&s.db, chapter.id) {
            return Ok(saved);
        }
        let novel = s.db.novel(chapter.novel_id)?;
        let path = s.plugins.path_for(&novel.source_id)?;
        plugins::content(&path, &chapter.url)
    })
    .await
}

#[tauri::command]
pub async fn chapter_save_progress(
    state: Shared<'_>,
    chapter_id: i64,
    paragraph: i64,
    percent: i64,
    mark_read: bool,
) -> CmdResult<()> {
    let newly_read = blocking(&state, move |s| s.db.save_progress(chapter_id, paragraph, percent, mark_read)).await?;
    // The widget lists unread updates: only a chapter that just became read changes it, not every
    // progress save while reading (that redrew it about every second).
    if newly_read {
        crate::widget::schedule(Arc::clone(state.inner()));
    }
    Ok(())
}

#[tauri::command]
pub async fn chapters_set_read(state: Shared<'_>, ids: Vec<i64>, read: bool) -> CmdResult<()> {
    blocking_widget(&state, move |s| {
        s.db.set_read(&ids, read)?;
        if read {
            delete_read_downloads(s, &ids)?;
        }
        Ok(())
    })
    .await
}

/// Setting `deleteAfterRead` (Mihon's "Delete after marked as read"): removes the downloads of
/// those chapters that are read and not bookmarked. Returns how many were deleted.
fn delete_read_downloads(s: &AppState, ids: &[i64]) -> anyhow::Result<usize> {
    if s.db.settings()?.get("deleteAfterRead").and_then(|v| v.as_bool()) != Some(true) {
        return Ok(0);
    }
    let mut gone = Vec::new();
    for &id in ids {
        let Ok(c) = s.db.chapter(id) else { continue };
        if c.read && !c.bookmark && s.db.download_path(id)?.is_some() {
            gone.push(id);
        }
    }
    s.downloads.delete(&s.db, &gone)?;
    Ok(gone.len())
}

/// Readers call this when leaving a chapter (not when it's marked read, so pages still on
/// screen keep their files).
#[tauri::command]
pub async fn downloads_delete_read(state: Shared<'_>, ids: Vec<i64>) -> CmdResult<usize> {
    blocking(&state, move |s| delete_read_downloads(s, &ids)).await
}

#[tauri::command]
pub async fn chapters_set_bookmark(state: Shared<'_>, ids: Vec<i64>, bookmark: bool) -> CmdResult<()> {
    blocking(&state, move |s| s.db.set_bookmark(&ids, bookmark)).await
}

// ---- library, categories, history, updates -----------------------------------------------

#[tauri::command]
pub async fn library_list(state: Shared<'_>) -> CmdResult<Vec<LibraryItem>> {
    blocking(&state, |s| s.db.library()).await
}

#[tauri::command]
pub async fn categories_list(state: Shared<'_>) -> CmdResult<Vec<Category>> {
    blocking(&state, |s| s.db.categories()).await
}

#[tauri::command]
pub async fn category_create(state: Shared<'_>, name: String) -> CmdResult<Category> {
    blocking(&state, move |s| s.db.create_category(&name)).await
}

#[tauri::command]
pub async fn category_rename(state: Shared<'_>, id: i64, name: String) -> CmdResult<()> {
    blocking(&state, move |s| s.db.rename_category(id, &name)).await
}

#[tauri::command]
pub async fn category_delete(state: Shared<'_>, id: i64) -> CmdResult<()> {
    blocking(&state, move |s| s.db.delete_category(id)).await
}

#[tauri::command]
pub async fn categories_reorder(state: Shared<'_>, ids: Vec<i64>) -> CmdResult<()> {
    blocking(&state, move |s| s.db.reorder_categories(&ids)).await
}

#[tauri::command]
pub async fn history_list(state: Shared<'_>) -> CmdResult<Vec<HistoryItem>> {
    blocking(&state, |s| s.db.history(500)).await
}

#[tauri::command]
pub async fn history_remove(state: Shared<'_>, novel_id: i64) -> CmdResult<()> {
    blocking(&state, move |s| s.db.remove_history(novel_id)).await
}

#[tauri::command]
pub async fn history_clear(state: Shared<'_>) -> CmdResult<()> {
    blocking(&state, |s| s.db.clear_history()).await
}

#[tauri::command]
pub async fn usage_add(state: Shared<'_>, day: String, novel: i64, manga: i64, other: i64) -> CmdResult<()> {
    blocking(&state, move |s| s.db.add_usage(&day, novel, manga, other)).await
}

#[tauri::command]
pub async fn usage_get(state: Shared<'_>, since_day: String) -> CmdResult<crate::db::Usage> {
    blocking(&state, move |s| s.db.usage(&since_day)).await
}

#[tauri::command]
pub async fn library_stats(state: Shared<'_>, since_ms: i64) -> CmdResult<crate::db::Stats> {
    blocking(&state, move |s| s.db.stats(since_ms)).await
}

/// The Updates tab's badge: unread chapters among the updates.
#[tauri::command]
pub async fn updates_unread_count(state: Shared<'_>) -> CmdResult<i64> {
    blocking(&state, |s| s.db.updates_unread()).await
}

#[tauri::command]
pub async fn updates_list(state: Shared<'_>) -> CmdResult<Vec<UpdateItem>> {
    blocking(&state, |s| s.db.updates(500)).await
}

/// Checks every library novel for new chapters. Returns how many new chapters were found
/// and which novels failed.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryUpdateResult {
    pub new_chapters: usize,
    pub checked: usize,
    pub errors: Vec<String>,
    /// The same failures with their source, for a readable message in the app.
    pub failures: Vec<UpdateFailure>,
    /// Titles that got new chapters, for the update notification.
    pub updated: Vec<UpdatedTitle>,
    /// New chapters downloaded (Android background update) or queued (in the app) because of
    /// "Download new chapters".
    pub downloads: usize,
    /// When the update started (ms): chapters first seen since then are the new ones.
    #[serde(skip)]
    pub started: i64,
    /// Titles left out by the "Skip titles" rules.
    pub skipped: usize,
    /// Setting `hideNotificationContent`: the background job's notification leaves out titles.
    pub hide_content: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateFailure {
    pub title: String,
    pub source_id: String,
    pub source_name: Option<String>,
    /// See `errors::update_failure_kind`.
    pub kind: &'static str,
}

/// Library update rules from settings (More -> Library).
#[derive(Default, Clone)]
pub struct UpdateRules {
    /// `updateRefreshDetails`: also fetch cover, description and status for every title.
    pub refresh_details: bool,
    /// `updateSkipCompleted`: titles whose status says completed / finished.
    pub skip_completed: bool,
    /// `updateSkipUnread`: titles that still have unread chapters.
    pub skip_unread: bool,
    /// `updateSkipUnstarted`: titles with no chapter read yet.
    pub skip_unstarted: bool,
    /// `updateExcludeCategories`: titles in any of these categories sit out a full update
    /// (updating one category by hand still checks all of it).
    pub exclude_categories: Vec<i64>,
    /// `updateSkipNotDue`: skip titles whose next chapter isn't expected yet (src/schedule.rs).
    pub skip_not_due: bool,
}

impl UpdateRules {
    pub fn from_settings(settings: &serde_json::Map<String, serde_json::Value>) -> Self {
        let on = |k: &str| settings.get(k).and_then(|v| v.as_bool()) == Some(true);
        Self {
            refresh_details: on("updateRefreshDetails"),
            skip_completed: on("updateSkipCompleted"),
            skip_unread: on("updateSkipUnread"),
            skip_unstarted: on("updateSkipUnstarted"),
            skip_not_due: on("updateSkipNotDue"),
            exclude_categories: settings
                .get("updateExcludeCategories")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_i64()).collect())
                .unwrap_or_default(),
        }
    }

    /// Whether a library title is left out of an update (same wording of "completed" as the
    /// library filter: the status mentions complete or finished).
    pub fn skips(&self, item: &db::LibraryItem) -> bool {
        let completed = item.novel.status.as_deref().is_some_and(|st| {
            let st = st.to_lowercase();
            st.contains("complete") || st.contains("finished")
        });
        let started = item.total > 0 && item.unread < item.total;
        (self.skip_completed && completed)
            || (self.skip_unread && item.unread > 0)
            || (self.skip_unstarted && item.total > 0 && !started)
            || item.category_ids.iter().any(|c| self.exclude_categories.contains(c))
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdatedTitle {
    pub id: i64,
    pub title: String,
    pub new_chapters: usize,
    #[serde(skip)]
    pub category_ids: Vec<i64>,
}

/// The new chapters that "Download new chapters" (settings `autoDownloadNew`, limited to
/// `autoDownloadCategories` when that isn't empty) asks for after an update.
pub fn auto_download_items(s: &AppState, res: &LibraryUpdateResult) -> anyhow::Result<Vec<QueueItem>> {
    let settings = s.db.settings()?;
    if settings.get("autoDownloadNew").and_then(|v| v.as_bool()) != Some(true) {
        return Ok(vec![]);
    }
    let categories: Vec<i64> = settings
        .get("autoDownloadCategories")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_i64()).collect())
        .unwrap_or_default();
    let mut items = vec![];
    for t in &res.updated {
        if !categories.is_empty() && !t.category_ids.iter().any(|c| categories.contains(c)) {
            continue;
        }
        for (chapter_id, name) in s.db.new_chapters_since(t.id, res.started)? {
            if !s.downloads.is_downloaded(&s.db, chapter_id) {
                items.push(QueueItem { chapter_id, novel_id: t.id, chapter_name: name, novel_title: t.title.clone() });
            }
        }
    }
    Ok(items)
}

/// Checks every library title (or one category's: -1 = titles without a category) for new
/// chapters. `progress(done, total, title)` is called before each title. Shared by the in-app
/// update and Android's background update.
/// Sources checked at once by a library update (Mihon also runs 5).
const UPDATE_PARALLEL_SOURCES: usize = 5;
/// Settings key: sources whose site timed out during an update (source id -> ms).
const UNREACHABLE_KEY: &str = "updateUnreachableSources";
/// How long an update skips a source whose site timed out.
const UNREACHABLE_FOR_MS: i64 = 3 * 3_600_000;

pub fn update_library(
    s: &AppState,
    category: Option<i64>,
    mut progress: impl FnMut(usize, usize, &str),
) -> anyhow::Result<LibraryUpdateResult> {
    let mut res = LibraryUpdateResult { new_chapters: 0, checked: 0, errors: vec![], failures: vec![], updated: vec![], downloads: 0, started: db::now_ms(), skipped: 0, hide_content: false };
    res.hide_content = s.db.settings()?.get("hideNotificationContent").and_then(|v| v.as_bool()) == Some(true);
    let mut rules = UpdateRules::from_settings(&s.db.settings()?);
    if category.is_some() {
        rules.exclude_categories.clear();
    }
    let mut library = s.db.library()?;
    if let Some(c) = category {
        library.retain(|i| if c == -1 { i.category_ids.is_empty() } else { i.category_ids.contains(&c) });
    }
    let before = library.len();
    library.retain(|i| !rules.skips(i));
    if rules.skip_not_due {
        // Due today or tomorrow counts (Mihon's one-day grace); never-checked titles always run.
        let settings = s.db.settings()?;
        let dates = s.db.release_dates(None)?;
        let today = crate::schedule::local_today();
        let due_by = today + chrono::Duration::days(1);
        library.retain(|i| {
            i.novel.last_update == 0
                || release_schedule(&settings, i.novel.id, dates.get(&i.novel.id).map_or(&[][..], |v| v), today).next_check(today) <= due_by
        });
    }
    res.skipped = before - library.len();
    let total = library.len();
    // Sources run in parallel (up to UPDATE_PARALLEL_SOURCES at once), each source's titles one
    // after another, as Mihon does: a slow or dead site only holds up its own titles, and no site
    // gets more than one request at a time from the update.
    let mut groups: Vec<Vec<(usize, crate::db::LibraryItem)>> = Vec::new();
    let mut group_of: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let source_of: std::collections::HashMap<i64, String> = library.iter().map(|i| (i.novel.id, i.novel.source_id.clone())).collect();
    for (i, item) in library.into_iter().enumerate() {
        let g = *group_of.entry(item.novel.source_id.clone()).or_insert_with(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        groups[g].push((i, item));
    }
    // Sources whose site timed out in a recent update (source id -> ms): their titles are skipped
    // for UNREACHABLE_FOR instead of each waiting out the connect timeout again.
    let now = db::now_ms();
    let unreachable: std::collections::HashMap<String, i64> = s
        .db
        .settings()?
        .get(UNREACHABLE_KEY)
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let next_group = std::sync::atomic::AtomicUsize::new(0);
    let started = std::sync::atomic::AtomicUsize::new(0);
    // (library position, outcome) per title, put back in library order afterwards.
    let outcomes: std::sync::Mutex<Vec<(usize, String, i64, Vec<i64>, anyhow::Result<usize>)>> = std::sync::Mutex::new(Vec::with_capacity(total));
    // Workers report each title they start here; `progress` runs on this thread (the background
    // job's callback holds a JNIEnv, which can't move between threads).
    let (tx, rx) = std::sync::mpsc::channel::<(usize, String)>();
    let check = |n: &crate::db::Novel| -> anyhow::Result<usize> {
        if let Some(&at) = unreachable.get(&n.source_id)
            && now - at < UNREACHABLE_FOR_MS
        {
            let mins = (now - at) / 60_000;
            anyhow::bail!("skipped: the site didn't answer {mins} min ago (a site that times out is tried again after {} h)", UNREACHABLE_FOR_MS / 3_600_000);
        }
        // Never refreshed here (e.g. imported from a phone backup): also fetch details once,
        // since a backup's cover URL may be long gone from the site (HTTP 410).
        let details = n.last_update == 0 || rules.refresh_details;
        if n.kind == "manga" && !is_js_source(s, &n.source_id) {
            return manga_refresh(s, n, details, true);
        }
        let path = s.plugins.path_for(&n.source_id)?;
        if details {
            s.db.apply_details(n.id, &plugins::details(&path, &n.url)?)?;
        }
        // Long lists come in pages: get only the end when the source can. Refreshing the title itself
        // still reads the whole list. (iOS keeps reading it all until this is ported there.)
        let known = if cfg!(not(target_os = "ios")) { s.db.chapter_count(n.id)? } else { 0 };
        if known > 0
            && let Some(tail) = plugins::chapters_from(&path, &n.url, known)?
        {
            if tail.start == 0 {
                return s.db.sync_chapters(n.id, &tail.chapters); // that is the whole list
            }
            if let Some(new) = s.db.append_chapters(n.id, tail.start, &tail.chapters)? {
                return Ok(new);
            }
            crate::log_info!("update", "{}: the end of the chapter list doesn't fit the {known} known, reading it all", n.title);
        }
        let list = plugins::chapters(&path, &n.url)?;
        s.db.sync_chapters(n.id, &list)
    };
    std::thread::scope(|scope| {
        for _ in 0..UPDATE_PARALLEL_SOURCES.min(groups.len()) {
            let tx = tx.clone();
            let (groups, next_group, started, outcomes, check) = (&groups, &next_group, &started, &outcomes, &check);
            scope.spawn(move || {
                while let Some(group) = groups.get(next_group.fetch_add(1, std::sync::atomic::Ordering::SeqCst)) {
                    let mut down = false;
                    for (i, item) in group {
                        let n = &item.novel;
                        let k = started.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        let _ = tx.send((k, n.title.clone()));
                        let t = std::time::Instant::now();
                        // The site didn't answer for an earlier title: don't wait it out again.
                        let outcome = if down {
                            Err(anyhow::anyhow!("skipped: the site isn't answering"))
                        } else {
                            check(n)
                        };
                        if outcome.as_ref().is_err_and(|e| plugins::http::is_site_down(&format!("{e:#}"))) {
                            down = true;
                        }
                        crate::log_info!("update", "{} ({}): {} ms, {}", n.title, n.source_id, t.elapsed().as_millis(), match &outcome {
                            Ok(c) => format!("{c} new"),
                            Err(e) => format!("failed: {e:#}"),
                        });
                        outcomes.lock().unwrap().push((*i, n.title.clone(), n.id, item.category_ids.clone(), outcome));
                    }
                }
            });
        }
        drop(tx);
        for (k, title) in rx {
            progress(k, total, &title);
        }
    });
    let mut outcomes = outcomes.into_inner().unwrap();
    outcomes.sort_by_key(|o| o.0);
    // Remember sources that timed out (connecting, not "offline"), forget ones that answered.
    let mut marks = unreachable.clone();
    for (_, _, id, _, outcome) in &outcomes {
        let Some(src) = source_of.get(id) else { continue };
        match outcome {
            Ok(_) => {
                marks.remove(src);
            }
            Err(e) if plugins::http::is_site_down(&format!("{e:#}")) => {
                marks.insert(src.clone(), now);
            }
            Err(_) => {}
        }
    }
    marks.retain(|_, at| now - *at < UNREACHABLE_FOR_MS);
    if marks != unreachable {
        s.db.set_setting(UNREACHABLE_KEY, &serde_json::to_value(&marks)?)?;
    }
    let names = if outcomes.iter().any(|o| o.4.is_err()) { known_source_names(s)? } else { Default::default() };
    for (_, title, id, category_ids, outcome) in outcomes {
        res.checked += 1;
        match outcome {
            Ok(0) => {}
            Ok(c) => {
                res.new_chapters += c;
                res.updated.push(UpdatedTitle { id, title, new_chapters: c, category_ids });
            }
            Err(e) => {
                let error = format!("{e:#}");
                res.errors.push(format!("{title}: {error}"));
                let source_id = source_of.get(&id).cloned().unwrap_or_default();
                let source_name = names.get(&source_id).cloned();
                res.failures.push(UpdateFailure { title, source_id, source_name, kind: crate::errors::update_failure_kind(&error) });
            }
        }
    }
    progress(total, total, "");
    Ok(res)
}

/// A title's release schedule: the interval the user set for it (`fetchIntervalBySeries`), else
/// one estimated from its chapters.
pub fn release_schedule(
    settings: &serde_json::Map<String, serde_json::Value>,
    id: i64,
    dates: &[(i64, i64)],
    today: chrono::NaiveDate,
) -> crate::schedule::Schedule {
    use crate::schedule::{Schedule, local_day};
    let custom = settings
        .get("fetchIntervalBySeries")
        .and_then(|m| m.get(id.to_string()))
        .and_then(|v| v.as_i64())
        .filter(|&d| d > 0);
    let estimated = Schedule::estimate(dates, today, local_day);
    match custom {
        Some(days) => Schedule::fixed(days, estimated.last_release, today),
        None => estimated,
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleView {
    /// Local midnight (ms) of the next day a new chapter is expected / checked for.
    pub next: i64,
    /// Days between releases.
    pub interval: i64,
    /// The user set the interval.
    pub custom: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpcomingItem {
    pub id: i64,
    pub title: String,
    pub cover: Option<String>,
    pub kind: String,
    pub source_id: String,
    #[serde(flatten)]
    pub schedule: ScheduleView,
}

fn is_completed(status: Option<&str>) -> bool {
    status.is_some_and(|st| {
        let st = st.to_lowercase();
        st.contains("complete") || st.contains("finished")
    })
}

fn schedule_view(sc: &crate::schedule::Schedule, today: chrono::NaiveDate) -> ScheduleView {
    ScheduleView { next: crate::schedule::day_start_ms(sc.next_check(today)), interval: sc.interval, custom: sc.custom }
}

/// Upcoming: library titles that aren't completed and have chapters to go by, with the day their
/// next chapter is expected, soonest first.
#[tauri::command]
pub async fn library_upcoming(state: Shared<'_>) -> CmdResult<Vec<UpcomingItem>> {
    blocking(&state, |s| {
        let settings = s.db.settings()?;
        let dates = s.db.release_dates(None)?;
        let today = crate::schedule::local_today();
        let mut out: Vec<UpcomingItem> = s
            .db
            .library()?
            .into_iter()
            .filter(|i| !is_completed(i.novel.status.as_deref()))
            .filter_map(|i| {
                let n = i.novel;
                let sc = release_schedule(&settings, n.id, dates.get(&n.id).map_or(&[][..], |v| v), today);
                sc.last_release?;
                Some(UpcomingItem { id: n.id, title: n.title, cover: n.cover, kind: n.kind, source_id: n.source_id, schedule: schedule_view(&sc, today) })
            })
            .collect();
        out.sort_by(|a, b| a.schedule.next.cmp(&b.schedule.next).then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase())));
        Ok(out)
    })
    .await
}

/// A title's next expected chapter (the details page), or None when it's completed or has no
/// chapters to go by.
#[tauri::command]
pub async fn novel_schedule(state: Shared<'_>, id: i64) -> CmdResult<Option<ScheduleView>> {
    blocking(&state, move |s| {
        let n = s.db.novel(id)?;
        let settings = s.db.settings()?;
        let dates = s.db.release_dates(Some(id))?;
        let today = crate::schedule::local_today();
        let sc = release_schedule(&settings, id, dates.get(&id).map_or(&[][..], |v| v), today);
        if (is_completed(n.status.as_deref()) && !sc.custom) || sc.last_release.is_none() {
            return Ok(None);
        }
        Ok(Some(schedule_view(&sc, today)))
    })
    .await
}

/// Android: schedules the background library update every `hours` (0 = off), optionally only on
/// an unmetered network / while charging. Elsewhere a no-op.
#[tauri::command]
pub fn library_schedule_updates(hours: u32, wifi_only: Option<bool>, charging: Option<bool>) -> CmdResult<()> {
    let (wifi_only, charging) = (wifi_only.unwrap_or(false), charging.unwrap_or(false));
    #[cfg(target_os = "android")]
    crate::android_bg::schedule_updates(hours, wifi_only, charging).map_err(|e| format!("{e:#}"))?;
    let _ = (hours, wifi_only, charging);
    Ok(())
}

#[tauri::command]
pub async fn library_update(
    state: Shared<'_>,
    app: tauri::AppHandle,
    category: Option<i64>,
) -> CmdResult<LibraryUpdateResult> {
    blocking_widget(&state, move |s| {
        let mut res = update_library(s, category, |_, _, _| {})?;
        let items = auto_download_items(s, &res)?;
        res.downloads = items.len();
        if !items.is_empty() {
            s.downloads.enqueue(&s.db, items, &app);
        }
        Ok(res)
    })
    .await
}

// ---- downloads ---------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadState {
    active: Vec<QueueItem>,
    queue: Vec<QueueItem>,
    paused: bool,
    waiting_wifi: bool,
}

#[tauri::command]
pub async fn downloads_enqueue(state: Shared<'_>, app: tauri::AppHandle, chapter_ids: Vec<i64>) -> CmdResult<()> {
    blocking(&state, move |s| enqueue_downloads(s, &app, chapter_ids)).await
}

/// Queues chapters; those already downloaded or queued are left out.
pub fn enqueue_downloads(s: &AppState, app: &tauri::AppHandle, chapter_ids: Vec<i64>) -> anyhow::Result<()> {
    let mut items = Vec::with_capacity(chapter_ids.len());
    let mut titles = std::collections::HashMap::new();
    for id in chapter_ids {
        let c = s.db.chapter(id)?;
        let title = match titles.get(&c.novel_id) {
            Some(t) => t,
            None => {
                let t = s.db.novel(c.novel_id)?.title;
                titles.entry(c.novel_id).or_insert(t)
            }
        }
        .clone();
        items.push(QueueItem { chapter_id: c.id, novel_id: c.novel_id, chapter_name: c.name, novel_title: title });
    }
    s.downloads.enqueue(&s.db, items, app);
    Ok(())
}

/// More -> Data and storage -> Clear database (titles not in the library). Returns how many went.
#[tauri::command]
pub async fn database_clear_unlisted(state: Shared<'_>, keep_read: bool) -> CmdResult<usize> {
    blocking(&state, move |s| s.db.clear_unlisted(keep_read)).await
}

/// Android: fetches a manga cover into the image cache, for a grid tile whose `kimg` URL (`&q=1`)
/// said it isn't there yet (manga/images.rs).
#[tauri::command]
pub async fn cover_load(state: Shared<'_>, source_id: String, url: String) -> CmdResult<()> {
    blocking(&state, move |s| manga::images::warm_cover(&s.manga, &s.plugins, &s.image_cache, &source_id, &url)).await
}

/// Android: starts on the covers the first screen shows while the page is still drawing the list.
fn warm_first_covers(state: &Arc<AppState>, source_id: &str, covers: impl Iterator<Item = String>) {
    for url in covers.take(15) {
        let (s, source) = (Arc::clone(state), source_id.to_string());
        tauri::async_runtime::spawn_blocking(move || {
            // A failure shows on the tile, which asks for it again.
            let _ = manga::images::warm_cover(&s.manga, &s.plugins, &s.image_cache, &source, &url);
        });
    }
}

/// Bytes in the cover / page image cache.
#[tauri::command]
pub async fn image_cache_size(state: Shared<'_>) -> CmdResult<u64> {
    blocking(&state, |s| Ok(crate::downloads::dir_size(&s.image_cache))).await
}

/// Empties the cover / page image cache (pictures are fetched again when needed).
#[tauri::command]
pub async fn image_cache_clear(state: Shared<'_>) -> CmdResult<()> {
    blocking(&state, |s| {
        if s.image_cache.exists() {
            for e in std::fs::read_dir(&s.image_cache)?.flatten() {
                let p = e.path();
                let _ = if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
            }
        }
        Ok(())
    })
    .await
}

/// More -> Data and storage -> Reindex downloads: (forgotten, found).
#[tauri::command]
pub async fn downloads_reindex(state: Shared<'_>) -> CmdResult<(usize, usize)> {
    blocking(&state, |s| Ok(s.downloads.reindex(&s.db)?)).await
}

#[tauri::command]
pub async fn downloads_reorder(state: Shared<'_>, chapter_ids: Vec<i64>) -> CmdResult<()> {
    blocking(&state, move |s| {
        s.downloads.reorder(&chapter_ids);
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn downloads_cancel(state: Shared<'_>, app: tauri::AppHandle, chapter_ids: Vec<i64>) -> CmdResult<()> {
    blocking(&state, move |s| {
        s.downloads.cancel(&chapter_ids, &app);
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn downloads_clear(state: Shared<'_>, app: tauri::AppHandle) -> CmdResult<()> {
    blocking(&state, move |s| {
        s.downloads.clear(&app);
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn downloads_set_paused(state: Shared<'_>, paused: bool) -> CmdResult<()> {
    blocking(&state, move |s| {
        s.downloads.set_paused(paused);
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn downloads_state(state: Shared<'_>) -> CmdResult<DownloadState> {
    blocking(&state, |s| {
        let (active, queue, paused, waiting_wifi) = s.downloads.snapshot();
        Ok(DownloadState { active, queue, paused, waiting_wifi })
    })
    .await
}

#[tauri::command]
pub async fn downloads_delete(state: Shared<'_>, novel_id: i64, chapter_ids: Vec<i64>) -> CmdResult<()> {
    blocking(&state, move |s| {
        let _ = novel_id; // kept in the API; paths come from each chapter
        s.downloads.delete(&s.db, &chapter_ids)
    })
    .await
}

#[tauri::command]
pub async fn downloads_delete_novel(state: Shared<'_>, novel_id: i64) -> CmdResult<()> {
    blocking(&state, move |s| s.downloads.delete_novel(&s.db, novel_id)).await
}

#[tauri::command]
pub async fn downloads_size(state: Shared<'_>) -> CmdResult<u64> {
    blocking(&state, |s| Ok(s.downloads.size())).await
}

// ---- settings ----------------------------------------------------------------------------

#[tauri::command]
pub async fn settings_get(state: Shared<'_>) -> CmdResult<serde_json::Map<String, serde_json::Value>> {
    blocking(&state, |s| s.db.settings()).await
}

#[tauri::command]
pub async fn settings_set(state: Shared<'_>, key: String, value: serde_json::Value) -> CmdResult<()> {
    let lock = key == "appLock";
    if key == crate::applog::VERBOSE_SETTING {
        crate::applog::set_verbose(value.as_bool() == Some(true));
    }
    if key == crate::doh::SETTING {
        crate::doh::set(value.as_str().unwrap_or(""));
    }
    blocking(&state, move |s| s.db.set_setting(&key, &value)).await?;
    if lock {
        crate::widget::schedule(Arc::clone(state.inner()));
    }
    Ok(())
}

// ---- app log (src/applog.rs) ---------------------------------------------------------------

/// A line from the web side: uncaught errors, failure toasts; info lines only when verbose.
#[tauri::command]
pub fn log_append(level: String, text: String) {
    let text: String = text.chars().take(4000).collect();
    crate::applog::write(crate::applog::Level::parse(&level), "ui", &text);
}

/// The log's last 400 KB (Desktop and iOS: Copy logs).
#[tauri::command]
pub fn log_read() -> String {
    crate::applog::read(400 * 1024)
}

#[tauri::command]
pub fn log_size() -> u64 {
    crate::applog::size()
}

#[tauri::command]
pub fn log_clear() {
    crate::applog::clear();
}

/// Android: the log as a text file through the share sheet, with `header` (app and OS version)
/// on top, so the user picks where it goes.
#[tauri::command]
pub async fn log_share(app: tauri::AppHandle, state: Shared<'_>, header: String) -> CmdResult<()> {
    let path = blocking(&state, move |s| {
        let body = crate::applog::read(800 * 1024);
        let dir = s.image_cache.join("shared");
        std::fs::create_dir_all(&dir)?;
        // Only the latest shared file is kept (pages share this folder).
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for e in entries.flatten() {
                let _ = std::fs::remove_file(e.path());
            }
        }
        let path = dir.join(format!("kizuna-log-{}.txt", chrono::Local::now().format("%Y%m%d-%H%M")));
        let verbose = if crate::applog::verbose() { "on" } else { "off" };
        let text = if body.is_empty() { "(the log is empty)\n".to_string() } else { body };
        std::fs::write(&path, format!("{header}\nVerbose logging: {verbose}\n\n{text}"))?;
        Ok(path)
    })
    .await?;
    #[cfg(target_os = "android")]
    {
        use tauri::Manager;
        let b = app
            .try_state::<tauri_plugin_kizuna_browser::Browser<tauri::Wry>>()
            .ok_or_else(|| "sharing isn't available".to_string())?;
        b.share_file(&path.to_string_lossy(), "text/plain", None)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, path);
        Err("Sharing logs works on Android".to_string())
    }
}

/// A step from the web side (UI loaded, settings loaded, window shown) for the system log.
#[tauri::command]
pub fn log_breadcrumb(msg: String) {
    crate::breadcrumb(&format!("ui: {msg}"));
}

// Commands that call the iOS plugin must be `async`: a sync command runs on the main thread,
// and the plugin's Swift side finishes on the main queue, so waiting for it there deadlocks
// the whole app (it froze on the launch screen when appearance_set was sync).

/// Phones: hides/shows the system bars (the reader's immersive mode). No-op on desktop.
#[tauri::command]
pub async fn status_bar_set_hidden(app: tauri::AppHandle, hidden: bool) {
    #[cfg(mobile)]
    {
        use tauri::Manager;
        if let Some(b) = app.try_state::<tauri_plugin_kizuna_browser::Browser<tauri::Wry>>() {
            let _ = b.set_status_bar_hidden(hidden);
        }
    }
    #[cfg(not(mobile))]
    let _ = (app, hidden);
}

/// Android: keeps the screen on (readers). Elsewhere the page uses the Screen Wake Lock API,
/// which Android's WebView lacks.
#[tauri::command]
pub async fn keep_screen_on(app: tauri::AppHandle, on: bool) {
    #[cfg(target_os = "android")]
    {
        use tauri::Manager;
        if let Some(b) = app.try_state::<tauri_plugin_kizuna_browser::Browser<tauri::Wry>>() {
            let _ = b.keep_screen_on(on);
        }
    }
    #[cfg(not(target_os = "android"))]
    let _ = (app, on);
}

/// Android: undoes a pinch zoom of the app's page (novel reader double tap). No-op elsewhere.
#[tauri::command]
pub async fn reset_zoom(app: tauri::AppHandle, scale: f64) {
    #[cfg(target_os = "android")]
    {
        use tauri::Manager;
        if let Some(b) = app.try_state::<tauri_plugin_kizuna_browser::Browser<tauri::Wry>>() {
            let _ = b.reset_zoom(scale);
        }
    }
    #[cfg(not(target_os = "android"))]
    let _ = (app, scale);
}

/// Android: More -> Secure screen (no screenshots, blank preview in Recents). No-op elsewhere.
#[tauri::command]
pub async fn secure_screen(app: tauri::AppHandle, on: bool) {
    #[cfg(target_os = "android")]
    {
        use tauri::Manager;
        if let Some(b) = app.try_state::<tauri_plugin_kizuna_browser::Browser<tauri::Wry>>() {
            let _ = b.secure_screen(on);
        }
    }
    #[cfg(not(target_os = "android"))]
    let _ = (app, on);
}

/// More → Clear cookies: the plugins' own cookie jar and, on Android, the WebView's cookies
/// (shared with Mihon extensions). Helps when a site keeps failing after a login or check.
#[tauri::command]
pub async fn cookies_clear(app: tauri::AppHandle) -> CmdResult<()> {
    crate::plugins::http::HTTP.clear_cookies();
    #[cfg(target_os = "android")]
    {
        use tauri::Manager;
        if let Some(b) = app.try_state::<tauri_plugin_kizuna_browser::Browser<tauri::Wry>>() {
            b.clear_cookies()?;
        }
    }
    // Desktop: the browser window's cookies (sites fetched through it, Cloudflare checks) and the
    // manga engine's, when it's running (engine 2; an older one has no "clearCookies").
    #[cfg(desktop)]
    {
        tauri::async_runtime::spawn_blocking(crate::browser::clear_cookies).await.map_err(|e| e.to_string())?.map_err(|e| format!("{e:#}"))?;
        use tauri::Manager;
        let s = app.state::<Arc<AppState>>();
        if s.manga.is_running() {
            let s = Arc::clone(s.inner());
            let _ = tauri::async_runtime::spawn_blocking(move || s.manga.call::<serde_json::Value>("clearCookies", serde_json::json!({}))).await;
        }
    }
    let _ = app;
    Ok(())
}

/// App lock: whether this device can confirm the user (Android: a screen lock is set). False on
/// desktop, where App lock isn't offered.
#[tauri::command]
pub async fn app_lock_available(app: tauri::AppHandle) -> bool {
    #[cfg(target_os = "android")]
    {
        use tauri::Manager;
        if let Some(b) = app.try_state::<tauri_plugin_kizuna_browser::Browser<tauri::Wry>>() {
            return b.can_authenticate().unwrap_or(false);
        }
    }
    let _ = app;
    false
}

/// App lock: fingerprint / face / screen lock. True when the user confirmed.
#[tauri::command]
pub async fn app_lock_authenticate(app: tauri::AppHandle) -> CmdResult<bool> {
    #[cfg(target_os = "android")]
    {
        use tauri::Manager;
        return tauri::async_runtime::spawn_blocking(move || {
            let b = app
                .try_state::<tauri_plugin_kizuna_browser::Browser<tauri::Wry>>()
                .ok_or_else(|| "App lock isn't available".to_string())?;
            b.authenticate("Unlock Kizuna")
        })
        .await
        .map_err(|e| e.to_string())?;
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        Ok(true)
    }
}

/// Android: whether battery optimisation still applies (it can stop background updates).
/// Always false elsewhere.
#[tauri::command]
pub async fn battery_optimized(app: tauri::AppHandle) -> bool {
    #[cfg(target_os = "android")]
    {
        use tauri::Manager;
        if let Some(b) = app.try_state::<tauri_plugin_kizuna_browser::Browser<tauri::Wry>>() {
            return b.battery_optimized().unwrap_or(false);
        }
    }
    let _ = app;
    false
}

/// Android: opens the system dialog that exempts the app from battery optimisation.
#[tauri::command]
pub async fn battery_allow(app: tauri::AppHandle) {
    #[cfg(target_os = "android")]
    {
        use tauri::Manager;
        if let Some(b) = app.try_state::<tauri_plugin_kizuna_browser::Browser<tauri::Wry>>() {
            let _ = b.allow_background();
        }
    }
    let _ = app;
}

/// Android: the manga reader's orientation lock ("free", "portrait" or "landscape").
#[tauri::command]
pub async fn screen_orientation(app: tauri::AppHandle, mode: String) {
    #[cfg(target_os = "android")]
    {
        use tauri::Manager;
        if let Some(b) = app.try_state::<tauri_plugin_kizuna_browser::Browser<tauri::Wry>>() {
            let _ = b.set_orientation(&mode);
        }
    }
    #[cfg(not(target_os = "android"))]
    let _ = (app, mode);
}

/// Android: while on, the volume keys turn pages (`kizuna-volume-key` window events).
#[tauri::command]
pub async fn volume_keys(app: tauri::AppHandle, on: bool) {
    #[cfg(target_os = "android")]
    {
        use tauri::Manager;
        if let Some(b) = app.try_state::<tauri_plugin_kizuna_browser::Browser<tauri::Wry>>() {
            let _ = b.volume_keys(on);
        }
    }
    #[cfg(not(target_os = "android"))]
    let _ = (app, on);
}

/// A file name from a reader-made stem ("Title - Chapter 3 - p12"): path separators and other
/// characters file systems refuse become spaces, and it's kept to a sane length.
fn file_stem(stem: &str) -> String {
    let clean: String = stem
        .chars()
        .map(|c| if c.is_control() || r#"\/:*?"<>|"#.contains(c) { ' ' } else { c })
        .collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean: String = clean.chars().take(120).collect();
    if clean.is_empty() { "page".into() } else { clean }
}

/// The image behind a reader page's `kimg` URL, written to the cache as `<stem>.<ext>`.
fn page_to_cache(s: &AppState, uri: &str, stem: &str) -> anyhow::Result<(std::path::PathBuf, &'static str, String)> {
    let (bytes, mime) = crate::manga::images::fetch(&s.manga, &s.plugins, &s.image_cache, &s.covers, &s.downloads, &s.db, uri)?;
    let (path, name) = picture_to_cache(s, &bytes, stem)?;
    Ok((path, mime, name))
}

/// A picture as `<stem>.<type>` in the cache's "shared" folder, to hand to another app.
pub fn picture_to_cache(s: &AppState, bytes: &[u8], stem: &str) -> anyhow::Result<(std::path::PathBuf, String)> {
    let name = format!("{}.{}", file_stem(stem), crate::manga::images::extension(bytes));
    let dir = s.image_cache.join("shared");
    std::fs::create_dir_all(&dir)?;
    // Only the latest shared page is kept.
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for e in entries.flatten() {
            let _ = std::fs::remove_file(e.path());
        }
    }
    let path = dir.join(&name);
    std::fs::write(&path, bytes)?;
    Ok((path, name))
}

// ---- Edit: custom title, cover, notes --------------------------------------------------

const COVER_PREFIX: &str = "kizuna-cover:";

/// Stores `bytes` as a title's cover (a new file name each time, so the webview doesn't show a
/// cached old one) and removes the cover it replaces.
pub fn store_cover(s: &AppState, id: i64, bytes: &[u8]) -> anyhow::Result<String> {
    let ext = crate::manga::images::extension(bytes);
    anyhow::ensure!(ext != "bin", "that file isn't a picture Kizuna can show");
    std::fs::create_dir_all(&s.covers)?;
    let name = format!("{id}-{}.{ext}", db::now_ms());
    std::fs::write(s.covers.join(&name), bytes)?;
    let old = s.db.set_novel_cover(id, Some(&format!("{COVER_PREFIX}{name}")))?;
    remove_cover_file(s, old);
    Ok(name)
}

fn remove_cover_file(s: &AppState, old: Option<String>) {
    if let Some(file) = old.as_deref().and_then(|o| o.strip_prefix(COVER_PREFIX)) {
        let _ = std::fs::remove_file(s.covers.join(file));
    }
}

#[tauri::command]
pub async fn novel_custom_get(state: Shared<'_>, id: i64) -> CmdResult<db::NovelCustom> {
    blocking(&state, move |s| s.db.novel_custom(id)).await
}

/// Edit → Save: the title shown instead of the source's (blank = the source's) and notes.
#[tauri::command]
pub async fn novel_custom_set(state: Shared<'_>, id: i64, title: Option<String>, notes: Option<String>) -> CmdResult<()> {
    blocking_widget(&state, move |s| s.db.set_novel_custom(id, title.as_deref(), notes.as_deref())).await
}

/// Edit → Change cover: a picture the user picked.
#[tauri::command]
pub async fn novel_cover_set_bytes(state: Shared<'_>, id: i64, bytes: Vec<u8>) -> CmdResult<()> {
    blocking_widget(&state, move |s| store_cover(s, id, &bytes).map(|_| ())).await
}

/// Novel reader: the fonts the user added (file names).
#[tauri::command]
pub async fn reader_fonts_list(state: Shared<'_>) -> CmdResult<Vec<String>> {
    blocking(&state, move |s| crate::fonts::list(&s.fonts)).await
}

/// Saves a picked font file (base64: Android's IPC carries text) and returns its file name.
#[tauri::command]
pub async fn reader_font_add(state: Shared<'_>, name: String, data: String) -> CmdResult<String> {
    blocking(&state, move |s| {
        use base64::Engine;
        crate::fonts::add(&s.fonts, &name, &base64::engine::general_purpose::STANDARD.decode(data)?)
    })
    .await
}

#[tauri::command]
pub async fn reader_font_read(state: Shared<'_>, file: String) -> CmdResult<tauri::ipc::Response> {
    Ok(tauri::ipc::Response::new(blocking(&state, move |s| crate::fonts::read(&s.fonts, &file)).await?))
}

#[tauri::command]
pub async fn reader_font_remove(state: Shared<'_>, file: String) -> CmdResult<()> {
    blocking(&state, move |s| crate::fonts::remove(&s.fonts, &file)).await
}

/// Manga reader long-press → Set as cover: the page behind a `kimg` URL.
#[tauri::command]
pub async fn novel_cover_set_page(state: Shared<'_>, id: i64, uri: String) -> CmdResult<()> {
    blocking_widget(&state, move |s| {
        let (bytes, _) = crate::manga::images::fetch(&s.manga, &s.plugins, &s.image_cache, &s.covers, &s.downloads, &s.db, &uri)?;
        store_cover(s, id, &bytes).map(|_| ())
    })
    .await
}

/// Edit → Reset cover: back to the source's.
#[tauri::command]
pub async fn novel_cover_reset(state: Shared<'_>, id: i64) -> CmdResult<()> {
    blocking_widget(&state, move |s| {
        let old = s.db.set_novel_cover(id, None)?;
        remove_cover_file(s, old);
        Ok(())
    })
    .await
}

/// Manga reader long-press → Save: Android puts the page in Pictures/Kizuna (older Android: the
/// "Save to…" picker); desktop writes it to Pictures\Kizuna. Returns where it went, or "" if the
/// user backed out of the picker.
#[tauri::command]
pub async fn manga_page_save(app: tauri::AppHandle, state: Shared<'_>, uri: String, stem: String) -> CmdResult<String> {
    let (path, mime, name) = blocking(&state, move |s| page_to_cache(s, &uri, &stem)).await?;
    #[cfg(target_os = "android")]
    {
        return tauri::async_runtime::spawn_blocking(move || save_picture(&app, &path, &name, mime))
            .await
            .map_err(|e| e.to_string())?;
    }
    #[cfg(not(target_os = "android"))]
    {
        use tauri::Manager;
        let _ = mime;
        let dir = app.path().picture_dir().map_err(|e| e.to_string())?.join("Kizuna");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let out = dir.join(&name);
        std::fs::copy(&path, &out).map_err(|e| format!("Couldn't save the page: {e}"))?;
        Ok(out.to_string_lossy().into_owned())
    }
}

/// Puts a picture in Pictures/Kizuna (older Android: wherever the user picks). Returns where it
/// went, or "" if the user backed out of the picker. Blocks.
#[cfg(target_os = "android")]
pub fn save_picture(app: &tauri::AppHandle, path: &std::path::Path, name: &str, mime: &str) -> CmdResult<String> {
    use tauri::Manager;
    let b = app
        .try_state::<tauri_plugin_kizuna_browser::Browser<tauri::Wry>>()
        .ok_or_else(|| "saving isn't available".to_string())?;
    let p = path.to_string_lossy();
    if b.save_picture(&p, name, mime)? {
        return Ok("Pictures/Kizuna".into());
    }
    Ok(if b.save_file(&p, name, mime)? { name.to_string() } else { String::new() })
}

/// Manga reader long-press → Share: the page image through the share sheet. Phones only.
#[tauri::command]
pub async fn manga_page_share(app: tauri::AppHandle, state: Shared<'_>, uri: String, stem: String) -> CmdResult<()> {
    let (path, mime, _) = blocking(&state, move |s| page_to_cache(s, &uri, &stem)).await?;
    #[cfg(target_os = "android")]
    {
        use tauri::Manager;
        let b = app
            .try_state::<tauri_plugin_kizuna_browser::Browser<tauri::Wry>>()
            .ok_or_else(|| "sharing isn't available".to_string())?;
        b.share_file(&path.to_string_lossy(), mime, None)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, path, mime);
        Err("Sharing pages works on phones".into())
    }
}

/// Phones: the system share sheet for a link. Errors on desktop.
#[tauri::command]
pub async fn share_link(app: tauri::AppHandle, url: String, title: Option<String>) -> CmdResult<()> {
    #[cfg(mobile)]
    {
        use tauri::Manager;
        let b = app
            .try_state::<tauri_plugin_kizuna_browser::Browser<tauri::Wry>>()
            .ok_or_else(|| "sharing isn't available".to_string())?;
        b.share(&url, title.as_deref())
    }
    #[cfg(not(mobile))]
    {
        let _ = (app, url, title);
        Err("sharing is only available on phones".to_string())
    }
}

/// The address of a title's or chapter's page as its extension gives it; `None` when it has none
/// to give (novel sources, the local folder), and the stored address is the one to use.
pub fn extension_page(s: &AppState, id: i64, chapter: bool) -> anyhow::Result<Option<String>> {
    let (novel, url, title, memo) = if chapter {
        let c = s.db.chapter(id)?;
        (s.db.novel(c.novel_id)?, c.url, c.name, s.db.chapter_memo(id)?)
    } else {
        let n = s.db.novel(id)?;
        let (url, title) = (n.url.clone(), n.title.clone());
        (n, url, title, s.db.novel_memo(id)?)
    };
    if novel.kind != "manga" || is_js_source(s, &novel.source_id) {
        return Ok(None);
    }
    Ok(match manga::web_url(&s.manga, &novel.source_id, &url, &title, &memo, chapter) {
        Ok(u) => Some(u).filter(|u| u.starts_with("http")),
        Err(e) => {
            crate::log_warn!("web", "no page address for {title}: {e:#}");
            None
        }
    })
}

/// Android: see `extension_page`.
#[tauri::command]
pub async fn web_page_address(state: Shared<'_>, id: i64, chapter: bool) -> CmdResult<Option<String>> {
    blocking(&state, move |s| extension_page(s, id, chapter)).await
}

/// Android: a title's or chapter's page on its site, inside the app (`src/lib/webPage.ts`).
#[tauri::command]
pub async fn web_page_open(app: tauri::AppHandle, page: serde_json::Value) -> CmdResult<()> {
    #[cfg(target_os = "android")]
    {
        use tauri::Manager;
        let b = app
            .try_state::<tauri_plugin_kizuna_browser::Browser<tauri::Wry>>()
            .ok_or_else(|| "web pages aren't available".to_string())?;
        b.open_page(page)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, page);
        Err("web pages open in the browser here".to_string())
    }
}

/// Phones: the app's Light/Dark choice for native UI ("light", "dark" or "system"): status bar
/// text/icons, sheets, pickers. No-op on desktop.
#[tauri::command]
pub async fn appearance_set(app: tauri::AppHandle, style: String) {
    #[cfg(mobile)]
    {
        use tauri::Manager;
        if let Some(b) = app.try_state::<tauri_plugin_kizuna_browser::Browser<tauri::Wry>>() {
            let _ = b.set_appearance(&style);
        }
    }
    #[cfg(not(mobile))]
    let _ = (app, style);
}

#[tauri::command]
pub fn now_ms() -> i64 {
    db::now_ms()
}

// ---- manga (extension host) ----------------------------------------------------------------

use crate::manga::{self, InstalledExtension, RepoExtension};

/// Source names/langs of installed manga extensions, cached in settings so screens can show
/// them without starting the engine.
pub const MANGA_SOURCE_CACHE: &str = "_mangaSources";

fn cache_manga_sources(s: &AppState, exts: &[InstalledExtension]) -> anyhow::Result<()> {
    let map: serde_json::Map<String, serde_json::Value> = exts
        .iter()
        .flat_map(|e| e.sources.iter())
        .map(|src| {
            (
                src.id.clone(),
                serde_json::json!({ "name": src.name, "lang": src.lang, "pkgName": src.pkg_name,
                                    "supportsLatest": src.supports_latest, "baseUrl": src.base_url }),
            )
        })
        .collect();
    // A removed extension's source names stay known, for "Sources to install".
    if let Some(old) = s.db.settings()?.get(MANGA_SOURCE_CACHE).and_then(|v| v.as_object()) {
        let gone = old.iter().filter(|(id, _)| !map.contains_key(*id));
        remember_source_names(s, gone.filter_map(|(id, v)| Some((id.clone(), v.get("name")?.as_str()?.to_string()))))?;
    }
    s.db.set_setting(MANGA_SOURCE_CACHE, &serde_json::Value::Object(map))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MangaEngineStatus {
    installed: bool,
    running: bool,
    java: String,
    jar: String,
    /// Installed download's version (None when not installed or running from dev overrides).
    version: Option<u32>,
    /// Version this app build ships with; newer than `version` means "update available".
    latest: u32,
    /// Bytes to download.
    download_size: u64,
    /// Using KIZUNA_JAVA / KIZUNA_EXT_HOST_JAR instead of the download.
    dev: bool,
}

fn engine_status(s: &AppState) -> MangaEngineStatus {
    let p = s.manga.paths();
    MangaEngineStatus {
        installed: p.installed(),
        running: s.manga.is_running(),
        java: p.java.display().to_string(),
        jar: p.jar.display().to_string(),
        version: manga::engine::installed_version(&p.engine_dir),
        latest: manga::engine::ENGINE_VERSION,
        download_size: manga::engine::ENGINE_SIZE,
        dev: p.dev,
    }
}

#[tauri::command]
pub async fn manga_engine_status(state: Shared<'_>) -> CmdResult<MangaEngineStatus> {
    blocking(&state, |s| Ok(engine_status(s))).await
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct EngineProgress {
    done: u64,
    total: u64,
}

static ENGINE_BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Downloads and installs (or updates) the manga engine, emitting `manga-engine-progress`.
#[tauri::command]
pub async fn manga_engine_install(state: Shared<'_>, app: tauri::AppHandle) -> CmdResult<MangaEngineStatus> {
    use std::sync::atomic::Ordering;
    use tauri::Emitter;
    blocking(&state, move |s| {
        anyhow::ensure!(!ENGINE_BUSY.swap(true, Ordering::SeqCst), "The manga engine is already being installed");
        let result = (|| {
            s.manga.stop();
            let dir = s.manga.paths().engine_dir;
            manga::engine::install(&dir, |done, total| {
                let _ = app.emit("manga-engine-progress", EngineProgress { done, total });
            })
        })();
        ENGINE_BUSY.store(false, Ordering::SeqCst);
        result?;
        Ok(engine_status(s))
    })
    .await
}

#[tauri::command]
pub async fn manga_engine_remove(state: Shared<'_>) -> CmdResult<MangaEngineStatus> {
    blocking(&state, |s| {
        anyhow::ensure!(!ENGINE_BUSY.load(std::sync::atomic::Ordering::SeqCst), "The manga engine is being installed");
        s.manga.stop();
        manga::engine::remove(&s.manga.paths().engine_dir)?;
        Ok(engine_status(s))
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoListing {
    extensions: Vec<RepoExtension>,
    errors: Vec<String>,
}

#[tauri::command]
pub async fn manga_repo_list(state: Shared<'_>, repos: Vec<String>) -> CmdResult<RepoListing> {
    blocking(&state, move |_| {
        let mut out = RepoListing { extensions: vec![], errors: vec![] };
        for r in repos {
            match manga::fetch_repo(&r) {
                Ok(mut list) => out.extensions.append(&mut list),
                Err(e) => out.errors.push(format!("{r}: {e:#}")),
            }
        }
        // The same repo under two URLs (phone backups often have both GitHub forms), or two repos
        // with the same extension: list each package once, newest version first.
        out.extensions.sort_by(|a, b| a.pkg.cmp(&b.pkg).then(b.code.cmp(&a.code)));
        out.extensions.dedup_by(|a, b| a.pkg == b.pkg);
        Ok(out)
    })
    .await
}

#[tauri::command]
pub async fn manga_extensions(state: Shared<'_>) -> CmdResult<Vec<InstalledExtension>> {
    blocking(&state, |s| {
        let exts = manga::extensions(&s.manga)?;
        cache_manga_sources(s, &exts)?;
        Ok(exts)
    })
    .await
}

#[tauri::command]
pub async fn manga_extension_install(state: Shared<'_>, entry: RepoExtension) -> CmdResult<InstalledExtension> {
    blocking(&state, move |s| {
        let ext = manga::install(&s.manga, &entry, &s.manga_tmp)?;
        cache_manga_sources(s, &manga::extensions(&s.manga)?)?;
        Ok(ext)
    })
    .await
}

#[tauri::command]
pub async fn manga_extension_trust(state: Shared<'_>, pkg: String) -> CmdResult<Vec<InstalledExtension>> {
    blocking(&state, move |s| {
        let list = manga::trust(&s.manga, &pkg)?;
        cache_manga_sources(s, &list)?;
        Ok(list)
    })
    .await
}

#[tauri::command]
pub async fn manga_extension_uninstall(state: Shared<'_>, pkg: String) -> CmdResult<()> {
    blocking(&state, move |s| {
        manga::uninstall(&s.manga, &pkg)?;
        cache_manga_sources(s, &manga::extensions(&s.manga)?)
    })
    .await
}

#[tauri::command]
pub async fn manga_browse(
    state: Shared<'_>,
    source_id: String,
    kind: String,
    page: i32,
    query: Option<String>,
) -> CmdResult<BrowsePage> {
    let shared = Arc::clone(state.inner());
    blocking(&state, move |s| {
        let t = std::time::Instant::now();
        let res = manga::browse(&s.manga, &source_id, &kind, page, query.as_deref().unwrap_or(""))?;
        let fetched_ms = t.elapsed().as_millis();
        if cfg!(not(target_os = "ios")) && page == 1 && source_id != LOCAL_SOURCE_ID {
            warm_first_covers(&shared, &source_id, res.mangas.iter().filter_map(|m| m.thumbnail_url.clone()));
        }
        let listed: Vec<db::ListedItem> = res
            .mangas
            .iter()
            .map(|m| db::ListedItem { url: &m.url, title: &m.title, cover: m.thumbnail_url.as_deref(), memo: manga::memo_text(&m.memo) })
            .collect();
        let saved = s.db.upsert_listed_page(&source_id, "manga", &listed)?;
        drop(listed);
        let novels: Vec<BrowseItem> = res
            .mangas
            .into_iter()
            .zip(saved)
            .map(|(m, (id, favorite))| BrowseItem { id, favorite, title: m.title, url: m.url, cover: m.thumbnail_url })
            .collect();
        if kind == "search" {
            crate::log_info!("search", "{source_id}: {} results in {fetched_ms} ms (+{} ms saving)", novels.len(), t.elapsed().as_millis() - fetched_ms);
        }
        Ok(BrowsePage { novels, has_next_page: res.has_next_page })
    })
    .await
}

/// An extension's details as the app stores them, plus the memo to keep (if any).
fn manga_novel_details(d: manga::MangaDto) -> (plugins::NovelDetails, Option<String>) {
    let memo = manga::memo_text(&d.memo);
    let nd = plugins::NovelDetails {
        title: Some(d.title).filter(|t| !t.is_empty()),
        cover: d.thumbnail_url,
        author: match (d.author, d.artist) {
            (Some(a), Some(b)) if a != b => Some(format!("{a}, {b}")),
            (a, b) => a.or(b),
        },
        description: d.description,
        genres: Some(d.genre).filter(|g| !g.is_empty()),
        status: manga::status_text(d.status).map(str::to_string),
    };
    (nd, memo)
}

/// A source whose site matches a shared link (see `open_url`).
struct SiteSource {
    id: String,
    name: String,
    kind: String,
    /// The JS plugin file; `None` for a Mihon extension.
    js: Option<std::path::PathBuf>,
}

/// Opens a site link in the app: finds the installed source on that site and the title the link
/// points at, saved like a browsed title. `None` when no installed source is on that site (the
/// caller searches instead). Tries the title's details with each URL form a source may store,
/// then the source's own search with the link (many extensions accept a URL there).
#[tauri::command]
pub async fn open_url(state: Shared<'_>, url: String) -> CmdResult<Option<i64>> {
    use crate::open_url::{parse, same_site, url_forms};
    blocking(&state, move |s| {
        let Some(link) = parse(&url) else { return Ok(None) };
        let mut found: Vec<SiteSource> = Vec::new();
        for (path, info) in s.plugins.list() {
            if let Ok(i) = info {
                if same_site(&i.base_url, &link) {
                    found.push(SiteSource { id: i.id, name: i.name, kind: i.kind, js: Some(path) });
                }
            }
        }
        if let Some(cache) = s.db.settings()?.get(MANGA_SOURCE_CACHE).and_then(|v| v.as_object()).cloned() {
            for (id, v) in cache {
                let base = v.get("baseUrl").and_then(|b| b.as_str()).unwrap_or("");
                if same_site(base, &link) {
                    let name = v.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string();
                    found.push(SiteSource { id, name, kind: "manga".into(), js: None });
                }
            }
        }
        if found.is_empty() {
            return Ok(None);
        }
        let forms = url_forms(&link);
        // Already saved (in the library, or browsed before).
        for src in &found {
            for f in &forms {
                if let Some(id) = s.db.novel_by_source_url(&src.id, f)? {
                    return Ok(Some(id));
                }
            }
        }
        let mut last_err: Option<anyhow::Error> = None;
        for src in &found {
            for f in &forms {
                match open_by_details(s, src, f) {
                    Ok(Some(id)) => return Ok(Some(id)),
                    Ok(None) => {}
                    Err(e) => last_err = Some(e),
                }
            }
            match open_by_search(s, src, link.as_str()) {
                Ok(Some(id)) => return Ok(Some(id)),
                Ok(None) => {}
                Err(e) => last_err = Some(e),
            }
        }
        let names: Vec<&str> = found.iter().map(|f| f.name.as_str()).collect();
        Err(match last_err {
            Some(e) => anyhow::anyhow!("{} couldn't open this link: {e}", names.join(", ")),
            None => anyhow::anyhow!("{} found no title at this link", names.join(", ")),
        })
    })
    .await
}

/// The title at `url` (one stored URL form) through the source's details, saved; `None` when the
/// source answers without a title.
fn open_by_details(s: &AppState, src: &SiteSource, url: &str) -> anyhow::Result<Option<i64>> {
    if let Some(path) = &src.js {
        let d = plugins::details(path, url)?;
        let Some(title) = d.title.clone().filter(|t| !t.trim().is_empty()) else { return Ok(None) };
        let id = s.db.upsert_listed(&src.id, url, &title, d.cover.as_deref(), &src.kind)?;
        s.db.apply_details(id, &d)?;
        return Ok(Some(id));
    }
    let (nd, memo) = manga_novel_details(manga::details(&s.manga, &src.id, url, "", "")?);
    let Some(title) = nd.title.clone().filter(|t| !t.trim().is_empty()) else { return Ok(None) };
    let id = s.db.upsert_listed(&src.id, url, &title, nd.cover.as_deref(), "manga")?;
    if let Some(memo) = memo {
        s.db.set_novel_memo(id, &memo)?;
    }
    s.db.apply_details(id, &nd)?;
    Ok(Some(id))
}

/// The source's search with the whole link as the query; taken only when it finds exactly one title.
fn open_by_search(s: &AppState, src: &SiteSource, link: &str) -> anyhow::Result<Option<i64>> {
    if let Some(path) = &src.js {
        let page = plugins::search(path, link, 1, "{}")?;
        let [n] = page.novels.as_slice() else { return Ok(None) };
        return Ok(Some(s.db.upsert_listed(&src.id, &n.url, &n.title, n.cover.as_deref(), &src.kind)?));
    }
    let page = manga::browse(&s.manga, &src.id, "search", 1, link)?;
    let [m] = page.mangas.as_slice() else { return Ok(None) };
    let id = s.db.upsert_listed(&src.id, &m.url, &m.title, m.thumbnail_url.as_deref(), "manga")?;
    if let Some(memo) = manga::memo_text(&m.memo) {
        s.db.set_novel_memo(id, &memo)?;
    }
    Ok(Some(id))
}

/// Manga equivalent of a novel refresh: details and/or chapters through the host.
pub fn manga_refresh(s: &AppState, novel: &Novel, details: bool, chapters: bool) -> anyhow::Result<usize> {
    let mut listed = None;
    if details {
        let memo = s.db.novel_memo(novel.id)?;
        let d = if cfg!(target_os = "android") && chapters && novel.source_id != LOCAL_SOURCE_ID {
            let (d, list) = manga::details_and_chapters(&s.manga, &novel.source_id, &novel.url, &novel.title, &memo)?;
            listed = Some(list);
            d
        } else {
            manga::details(&s.manga, &novel.source_id, &novel.url, &novel.title, &memo)?
        };
        let (nd, memo) = manga_novel_details(d);
        if let Some(memo) = memo {
            s.db.set_novel_memo(novel.id, &memo)?;
        }
        s.db.apply_details(novel.id, &nd)?;
    }
    if chapters {
        let fetched = match listed {
            Some(list) => list,
            None => manga::chapters(&s.manga, &novel.source_id, &novel.url, &s.db.novel_memo(novel.id)?)?,
        };
        let list: Vec<plugins::ChapterItem> = fetched
            .into_iter()
            .map(|c| plugins::ChapterItem {
                memo: manga::memo_text(&c.memo),
                name: c.name,
                url: c.url,
                chapter_number: c.chapter_number,
                date_upload: c.date_upload,
                locked: false,
                scanlator: c.scanlator.filter(|s| !s.trim().is_empty()),
            })
            .collect();
        return s.db.sync_chapters(novel.id, &list);
    }
    Ok(0)
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MangaPageRef {
    pub index: i32,
    /// Direct image URL when the source already knows it; otherwise resolved from `page_url`.
    pub image: Option<String>,
    pub page_url: String,
    /// Downloaded copy, as `<chapter id>/<file>` for the kimg route's `l=`.
    pub local: Option<String>,
}

#[tauri::command]
pub async fn manga_pages(state: Shared<'_>, chapter_id: i64, fresh: Option<bool>) -> CmdResult<Vec<MangaPageRef>> {
    // Desktop keeps the list for a week (manga/page_lists.rs); Android's native reader does its own.
    #[cfg(desktop)]
    return blocking(&state, move |s| crate::manga::page_lists::list(s, chapter_id, fresh == Some(true))).await;
    #[cfg(mobile)]
    {
        let _ = fresh;
        blocking(&state, move |s| manga_page_list(s, chapter_id)).await
    }
}

/// A manga chapter's pages: the saved copy when it's downloaded, else the source's list. Also
/// used by Android's native reader (native_reader.rs).
pub fn manga_page_list(s: &AppState, chapter_id: i64) -> anyhow::Result<Vec<MangaPageRef>> {
    let chapter = s.db.chapter(chapter_id)?;
    let novel = s.db.novel(chapter.novel_id)?;
    // Downloaded: read the saved pages, no network or engine needed.
    if let Some(files) = s.downloads.pages(&s.db, chapter.id) {
        return Ok(files
            .into_iter()
            .enumerate()
            .map(|(i, f)| MangaPageRef {
                index: i as i32,
                image: None,
                page_url: String::new(),
                local: Some(format!("{}/{f}", chapter.id)),
            })
            .collect());
    }
    if let Ok(path) = s.plugins.path_for(&novel.source_id) {
        return Ok(plugins::pages(&path, &chapter.url)?
            .into_iter()
            .enumerate()
            .map(|(i, p)| MangaPageRef { index: i as i32, image: Some(p.url.clone()), page_url: p.url, local: None })
            .collect());
    }
    let memo = s.db.chapter_memo(chapter_id)?;
    let pages = manga::pages(&s.manga, &novel.source_id, &chapter.url, &memo)?;
    Ok(pages
        .into_iter()
        .map(|p| MangaPageRef { index: p.index, image: p.image_url.filter(|u| !u.is_empty()), page_url: p.url, local: None })
        .collect())
}

/// Android: opens the native manga reader (ReaderActivity) over the page and waits until it
/// closes. `session` is what the web side worked out (chapter order, settings; see
/// src/lib/reader/nativeReader.ts); the reply says where reading stopped and why it closed.
#[tauri::command]
pub async fn native_reader_open(session: serde_json::Value) -> CmdResult<serde_json::Value> {
    #[cfg(target_os = "android")]
    {
        // Open for as long as the user reads: wait off the async runtime.
        return tauri::async_runtime::spawn_blocking(move || crate::native_reader::open(&session).map_err(|e| crate::errors::user_text(&e)))
            .await
            .map_err(|e| e.to_string())?;
    }
    #[allow(unreachable_code)]
    {
        let _ = session;
        Err("only on Android".into())
    }
}

#[tauri::command]
pub async fn manga_sources_cached(state: Shared<'_>) -> CmdResult<serde_json::Value> {
    blocking(&state, |s| {
        let mut v = s.db.settings()?.get(MANGA_SOURCE_CACHE).cloned().unwrap_or(serde_json::json!({}));
        // Android: the built-in local source is listed with the extensions' sources.
        if cfg!(target_os = "android") && let Some(map) = v.as_object_mut() {
            map.insert(
                LOCAL_SOURCE_ID.into(),
                serde_json::json!({ "name": "Local source", "lang": "all", "pkgName": "local",
                                    "supportsLatest": true, "baseUrl": null }),
            );
        }
        Ok(v)
    })
    .await
}

/// Mihon's id for the local source (manga from a folder on the phone; kizuna-mihon's LocalSource.kt).
pub const LOCAL_SOURCE_ID: &str = "0";

/// The local source's folder name, or None when no folder is chosen (or access was lost).
#[tauri::command]
pub async fn local_folder_get(state: Shared<'_>) -> CmdResult<Option<String>> {
    blocking(&state, |s| Ok(s.manga.call::<Option<String>>("localFolder", serde_json::json!({}))?)).await
}

/// Android: lets the user choose the local source's folder (the system picker). Returns the
/// chosen folder's name, or None when cancelled.
#[tauri::command]
pub async fn local_folder_pick(app: tauri::AppHandle) -> CmdResult<Option<String>> {
    #[cfg(target_os = "android")]
    {
        use tauri::Manager;
        // The picker is a separate activity: wait for it off the async runtime.
        return tauri::async_runtime::spawn_blocking(move || {
            let mihon = app.try_state::<tauri_plugin_kizuna_mihon::Mihon<tauri::Wry>>().ok_or("not available")?;
            mihon.pick_local_folder()
        })
        .await
        .map_err(|e| e.to_string())?;
    }
    #[allow(unreachable_code)]
    {
        let _ = app;
        Err("The local source is only on Android".into())
    }
}

// ---- backup import -------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupImportResult {
    #[serde(flatten)]
    summary: crate::backup::ImportSummary,
    /// Extension repo URLs from the backup, for the UI to add to its `mangaRepos` setting.
    repos: Vec<String>,
}

/// Imports a Kizuna Android / Mihon backup. The request body is the file's raw bytes, or on
/// Android (whose IPC can't carry a raw body) `{ "base64": "..." }`.
#[tauri::command]
pub async fn backup_import(app: tauri::AppHandle, state: Shared<'_>, request: tauri::ipc::Request<'_>) -> CmdResult<BackupImportResult> {
    let bytes = match request.body() {
        tauri::ipc::InvokeBody::Raw(bytes) => bytes.clone(),
        tauri::ipc::InvokeBody::Json(v) => {
            use base64::Engine;
            let text = v.get("base64").and_then(|b| b.as_str()).ok_or("expected the backup file's bytes")?;
            base64::engine::general_purpose::STANDARD.decode(text).map_err(|e| format!("the backup file is damaged ({e})"))?
        }
    };
    let res = blocking_widget(&state, move |s| {
        let t = std::time::Instant::now();
        // The novel source catalog (see `source_kinds`) downloads while the file is parsed; it's
        // only waited for when the backup uses a source that isn't installed here. Android doesn't
        // wait for it at all: see `catalog_after_restore`. Desktop does the same (2026-12-20), so a
        // restore works offline.
        #[cfg(target_os = "ios")]
        let index = std::thread::spawn(|| plugins::fetch_index(plugins::DEFAULT_INDEX_URL));
        let backup = crate::backup::parse(&bytes)?;
        let parsed_ms = t.elapsed().as_millis();
        #[cfg(target_os = "ios")]
        let kinds = source_kinds_with(s, &backup, move || {
            index.join().unwrap_or_else(|_| Err(anyhow::anyhow!("loading the novel source list failed")))
        })?;
        #[cfg(not(target_os = "ios"))]
        let kinds = {
            let mut kinds = source_kinds_with(s, &backup, || Ok(Vec::new()))?;
            kinds.novel.extend(plugins::KNOWN_NOVEL_PLUGINS.iter().map(|(id, lang)| plugins::generate_id(id, lang).to_string()));
            kinds
        };
        let kinds_ms = t.elapsed().as_millis();
        // Android and desktop show the progress (backupImport.svelte.ts), a few times a second at most.
        let mut last: Option<std::time::Instant> = None;
        let report = |done: usize, total: usize| {
            use tauri::Emitter;
            if cfg!(not(target_os = "ios")) && (done == total || last.is_none_or(|t| t.elapsed().as_millis() >= 80)) {
                last = Some(std::time::Instant::now());
                let _ = app.emit("backup-import-progress", serde_json::json!({ "done": done, "total": total }));
            }
        };
        #[cfg(not(target_os = "ios"))]
        s.db.set_cache_kib(64 * 1024)?;
        let imported = crate::backup::import_with(&s.db, &backup, &kinds, report);
        #[cfg(not(target_os = "ios"))]
        s.db.set_cache_kib(2000)?;
        #[cfg_attr(target_os = "ios", allow(unused_mut))]
        let (mut summary, repos) = imported?;
        // Android and desktop keep a "Sources to install" list in Browse: the names come from the
        // backup, and the summary lists the same sources (the ones library titles use, not only history).
        #[cfg(not(target_os = "ios"))]
        {
            remember_source_names(s, backup.sources.iter().map(|(id, name)| (id.to_string(), name.clone())))?;
            summary.missing_sources = missing_sources(s)?
                .into_iter()
                .map(|m| crate::backup::MissingSource { name: m.name, kind: m.kind, entries: m.titles })
                .collect();
        }
        crate::log_info!(
            "backup",
            "restore: {} titles, {} chapters in {} ms (parse {parsed_ms} ms, sources {} ms, database {} ms)",
            summary.novels + summary.manga,
            summary.chapters,
            t.elapsed().as_millis(),
            kinds_ms - parsed_ms,
            t.elapsed().as_millis() - kinds_ms,
        );
        Ok(BackupImportResult { summary, repos })
    })
    .await;
    #[cfg(not(target_os = "ios"))]
    if res.is_ok() {
        catalog_after_restore(Arc::clone(state.inner()));
    }
    // A big restore can outlast a trip to another app: say when it's done (Android posts this only
    // while Kizuna isn't in front; in front, the restore dialog shows the result).
    #[cfg(target_os = "android")]
    match &res {
        Ok(r) => {
            let s = &r.summary;
            let n = |count: usize, word: &str| format!("{count} {word}{}", if count == 1 { "" } else { "s" });
            let mut text = format!("{} and {} manga, {}", n(s.novels, "novel"), s.manga, n(s.chapters, "chapter"));
            if !s.missing_sources.is_empty() {
                text.push_str(&format!(". {} to install", n(s.missing_sources.len(), "source")));
            }
            crate::android_bg::notify_restore("Restore complete", &text);
        }
        Err(e) => crate::android_bg::notify_restore("Restore failed", e),
    }
    res
}

/// Loads the novel catalog after a restore and files titles of novel plugins newer than this
/// version under novels. Offline it does nothing; opening the source list does the same later.
#[cfg(not(target_os = "ios"))]
fn catalog_after_restore(state: Arc<AppState>) {
    std::thread::spawn(move || {
        if let Err(e) = plugins::fetch_index(plugins::DEFAULT_INDEX_URL).and_then(|index| refile_novels(&state, &index)) {
            crate::log_warn!("backup", "novel source list after a restore: {e:#}");
        }
    });
}

fn refile_novels(s: &AppState, index: &[IndexEntry]) -> anyhow::Result<()> {
    let changed = s.db.mark_novel_sources(index.iter().map(|e| e.source_id.as_str()))?;
    if changed > 0 {
        crate::log_info!("backup", "{changed} restored titles are novels, not manga");
    }
    Ok(())
}

/// Settings key: source id -> name, for sources that aren't installed (from restored backups and
/// removed extensions).
const SOURCE_NAMES_KEY: &str = "knownSourceNames";

pub(crate) fn remember_source_names(s: &AppState, names: impl Iterator<Item = (String, String)>) -> anyhow::Result<()> {
    let mut known = s.db.settings()?.get(SOURCE_NAMES_KEY).and_then(|v| v.as_object()).cloned().unwrap_or_default();
    let before = known.clone();
    known.extend(names.filter(|(_, n)| !n.is_empty()).map(|(id, n)| (id, serde_json::Value::String(n))));
    if known == before {
        return Ok(());
    }
    s.db.set_setting(SOURCE_NAMES_KEY, &serde_json::Value::Object(known))
}

/// `source_names`, plus the remembered names of sources that aren't installed.
pub(crate) fn known_source_names(s: &AppState) -> anyhow::Result<std::collections::HashMap<String, String>> {
    let mut names = source_names(s)?;
    if let Some(known) = s.db.settings()?.get(SOURCE_NAMES_KEY).and_then(|v| v.as_object()) {
        for (id, n) in known {
            if let Some(n) = n.as_str() {
                names.entry(id.clone()).or_insert_with(|| n.to_string());
            }
        }
    }
    Ok(names)
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MissingLibrarySource {
    pub id: String,
    pub name: String,
    /// "novel" or "manga".
    pub kind: String,
    /// Library titles that need it.
    pub titles: usize,
}

/// Sources the library's titles need that aren't installed, most titles first.
fn missing_sources(s: &AppState) -> anyhow::Result<Vec<MissingLibrarySource>> {
    let mut installed: std::collections::HashSet<String> =
        s.plugins.list().into_iter().filter_map(|(_, info)| info.ok().map(|i| i.id)).collect();
    if let Some(cache) = s.db.settings()?.get(MANGA_SOURCE_CACHE).and_then(|v| v.as_object()) {
        installed.extend(cache.keys().cloned());
    }
    installed.insert(LOCAL_SOURCE_ID.into());
    let names = known_source_names(s)?;
    let mut list: Vec<MissingLibrarySource> = s
        .db
        .library_sources()?
        .into_iter()
        .filter(|(id, ..)| !installed.contains(id))
        .map(|(id, kind, titles)| MissingLibrarySource {
            name: names.get(&id).cloned().unwrap_or_else(|| format!("Source {id}")),
            id,
            kind,
            titles,
        })
        .collect();
    list.sort_by(|a, b| b.titles.cmp(&a.titles).then(a.name.cmp(&b.name)));
    Ok(list)
}

#[tauri::command]
pub async fn sources_missing(state: Shared<'_>) -> CmdResult<Vec<MissingLibrarySource>> {
    blocking(&state, missing_sources).await
}

/// Which of a backup's sources are novels, and what's installed here.
fn source_kinds(s: &AppState, backup: &crate::backup::Backup) -> anyhow::Result<crate::backup::SourceKinds> {
    source_kinds_with(s, backup, || plugins::fetch_index(plugins::DEFAULT_INDEX_URL))
}

/// `source_kinds`, with the novel catalog from `index`, which is only called when the backup uses
/// a source that isn't installed here (with every source installed the catalog changes nothing).
fn source_kinds_with(
    s: &AppState,
    backup: &crate::backup::Backup,
    index: impl FnOnce() -> anyhow::Result<Vec<IndexEntry>>,
) -> anyhow::Result<crate::backup::SourceKinds> {
    let installed_novel: std::collections::HashSet<String> =
        s.plugins.list().into_iter().filter_map(|(_, info)| info.ok().map(|i| i.id)).collect();
    let installed_manga: std::collections::HashSet<String> = s
        .db
        .settings()?
        .get(MANGA_SOURCE_CACHE)
        .and_then(|v| v.as_object())
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();
    let mut novel = installed_novel.clone();
    let unknown = backup.manga.iter().map(|m| m.source.to_string()).any(|id| !novel.contains(&id) && !installed_manga.contains(&id));
    if unknown {
        match index() {
            Ok(index) => novel.extend(index.iter().map(|e| plugins::generate_id(&e.id, &e.lang).to_string())),
            // Without the catalog, an uninstalled novel plugin would look like a manga source.
            Err(e) => return Err(e.context("couldn't load the novel source list to tell novels from manga; check your connection")),
        }
    }
    Ok(crate::backup::SourceKinds { novel, installed_novel, installed_manga })
}

// ---- moving in from the old Kotlin app (Android) ----------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacyImportResult {
    #[serde(flatten)]
    summary: crate::backup::ImportSummary,
    /// Extension repo URLs, for the UI's `mangaRepos` setting.
    repos: Vec<String>,
    /// New title id -> excluded scanlators, for the UI's `excludedScanlators` setting.
    excluded_scanlators: std::collections::HashMap<String, Vec<String>>,
    /// The old app's settings this app shares, as this app's keys.
    settings: serde_json::Map<String, serde_json::Value>,
    /// Manga sources the library uses that aren't installed (id, name): the UI installs them from the repos.
    missing_manga_sources: Vec<(String, String)>,
    /// Novel sources installed here for the library.
    novel_sources_installed: usize,
    /// The old app's download folder (content:// tree URI), for moving downloads.
    storage_dir: Option<String>,
}

/// First launch after updating from the old Kotlin Kizuna: moves its library, history, settings
/// and the rest into this app (see legacy.rs). `None` when there's nothing to move or it's done.
#[tauri::command]
pub async fn legacy_import(app: tauri::AppHandle, state: Shared<'_>) -> CmdResult<Option<LegacyImportResult>> {
    use tauri::Manager;
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let tmp = app.path().app_cache_dir().map_err(|e| e.to_string())?.join("legacy-import");
    blocking(&state, move |s| {
        let Some(old) = crate::legacy::find_db(&data_dir) else { return Ok(None) };
        if crate::legacy::done(&s.db)? {
            return Ok(None);
        }
        let legacy = crate::legacy::read(&old, &tmp)?;
        let _ = std::fs::remove_dir_all(&tmp);
        let mut kinds = source_kinds(s, &legacy.backup)?;

        // Install the novel sources the library uses, so its titles open right away.
        let used: std::collections::HashSet<String> = legacy.backup.manga.iter().map(|m| m.source.to_string()).collect();
        let mut novel_sources_installed = 0;
        let wanted: Vec<&String> = used.iter().filter(|id| kinds.novel.contains(*id) && !kinds.installed_novel.contains(*id)).collect();
        if !wanted.is_empty() {
            if let Ok(index) = plugins::fetch_index(plugins::DEFAULT_INDEX_URL) {
                for e in index.iter().filter(|e| wanted.contains(&&plugins::generate_id(&e.id, &e.lang).to_string())) {
                    match s.plugins.install(e) {
                        Ok(info) => {
                            kinds.installed_novel.insert(info.id);
                            novel_sources_installed += 1;
                        }
                        Err(err) => crate::log_warn!("legacy", "import: installing {}: {err:#}", e.id),
                    }
                }
            }
        }
        let missing_manga_sources: Vec<(String, String)> = used
            .iter()
            .filter(|id| !kinds.novel.contains(*id) && !kinds.installed_manga.contains(*id) && id.as_str() != LOCAL_SOURCE_ID)
            .map(|id| {
                let name = id.parse::<i64>().ok().and_then(|n| legacy.backup.sources.get(&n).cloned()).unwrap_or_else(|| format!("Source {id}"));
                (id.clone(), name)
            })
            .collect();

        let (summary, repos) = crate::backup::import(&s.db, &legacy.backup, &kinds)?;
        let excluded_scanlators = crate::legacy::apply_extras(&s.db, &legacy)?;
        let settings = crate::legacy::read_prefs(&old);
        let storage_dir = crate::legacy::storage_dir(&old);
        crate::legacy::mark_done(&s.db)?;
        Ok(Some(LegacyImportResult {
            summary,
            repos,
            excluded_scanlators,
            settings,
            missing_manga_sources,
            novel_sources_installed,
            storage_dir,
        }))
    })
    .await
}

/// Settings key set once the old app's downloads were moved (or the user skipped it).
const LEGACY_DOWNLOADS_KEY: &str = "legacyDownloadsAt";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacyDownloadsResult {
    /// "needsFolder": no access to the old folder (the user picks it); "notFound": the picked
    /// folder has no downloads; "tooBig": not enough free space; "done".
    state: &'static str,
    moved: usize,
    failed: usize,
    /// Bytes to copy ("tooBig") or copied ("done").
    bytes: u64,
    free: u64,
    /// Set when the old folder became the local source's folder.
    local_folder: Option<String>,
}

/// Moves the old Kotlin app's downloaded chapters in (see legacy_downloads.rs), after
/// `legacy_import`. `tree` is a folder the user picked when the old one couldn't be opened;
/// `skip` gives up on it. `None` when there's nothing to move. Progress: `legacy-downloads-progress`.
#[tauri::command]
pub async fn legacy_downloads(app: tauri::AppHandle, state: Shared<'_>, tree: Option<String>, skip: bool) -> CmdResult<Option<LegacyDownloadsResult>> {
    use tauri::{Emitter, Manager};
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let tmp = app.path().app_cache_dir().map_err(|e| e.to_string())?.join("legacy-downloads");
    blocking(&state, move |s| {
        let done = |s: &AppState| s.db.set_setting(LEGACY_DOWNLOADS_KEY, &serde_json::json!(crate::db::now_ms()));
        let Some(old) = crate::legacy::find_db(&data_dir) else { return Ok(None) };
        if s.db.settings()?.get(LEGACY_DOWNLOADS_KEY).is_some_and(|v| !v.is_null()) {
            return Ok(None);
        }
        let picked = tree.is_some();
        let Some(tree) = tree.or_else(|| crate::legacy::storage_dir(&old)) else {
            done(s)?;
            return Ok(None);
        };
        if skip {
            done(s)?;
            return Ok(None);
        }
        let result = |state, moved, failed, bytes, free, local_folder| LegacyDownloadsResult { state, moved, failed, bytes, free, local_folder };
        if !s.manga.call::<bool>("legacyAccess", serde_json::json!({ "tree": tree }))? {
            return Ok(Some(result("needsFolder", 0, 0, 0, 0, None)));
        }
        let listing: crate::legacy_downloads::Listing = s.manga.call("legacyList", serde_json::json!({ "tree": tree }))?;
        if !listing.found && picked {
            return Ok(Some(result("notFound", 0, 0, 0, 0, None)));
        }
        let backup = crate::legacy::read(&old, &tmp)?.backup;
        let _ = std::fs::remove_dir_all(&tmp);
        let mut jobs = crate::legacy_downloads::plan(&backup, &listing, &s.db, |id| s.downloads.is_downloaded(&s.db, id))?;
        // Folder sizes, only for the chapters that matched (each one is a folder query).
        let dirs: Vec<usize> = (0..jobs.len()).filter(|&i| jobs[i].entry.dir).collect();
        for chunk in dirs.chunks(200) {
            let ids: Vec<&str> = chunk.iter().map(|&i| jobs[i].entry.id.as_str()).collect();
            let sizes: Vec<u64> = s.manga.call("legacySizes", serde_json::json!({ "tree": tree, "ids": ids }))?;
            for (&i, size) in chunk.iter().zip(sizes) {
                jobs[i].entry.size = size;
            }
        }
        let need: u64 = jobs.iter().map(|j| j.entry.size).sum();
        let dir = s.downloads.dir();
        let free: u64 = s.manga.call("freeSpace", serde_json::json!({ "path": dir.to_string_lossy() }))?;
        if need + 200 * 1024 * 1024 > free {
            return Ok(Some(result("tooBig", 0, 0, need, free, None)));
        }
        let (mut moved, mut failed, mut bytes) = (0, 0, 0u64);
        for (i, job) in jobs.iter().enumerate() {
            let _ = app.emit("legacy-downloads-progress", serde_json::json!({ "done": i, "total": jobs.len() }));
            let attempt = || -> anyhow::Result<u64> {
                let novel = s.db.novel(job.novel_id)?;
                let chapter = s.db.chapter(job.chapter_id)?;
                let is_novel = s.db.novel_kind(job.novel_id)?.as_deref() != Some("manga");
                anyhow::ensure!(job.entry.dir || !is_novel, "a CBZ for a novel");
                let ext = if !job.entry.dir { Some("cbz") } else if is_novel { Some("txt") } else { None };
                let rel = s.downloads.target(&s.db, &novel, &chapter, ext)?;
                let dest = dir.join(&rel);
                let part = std::path::PathBuf::from(format!("{}.part", dest.display()));
                let n: u64 = s.manga.call(
                    "legacyCopy",
                    serde_json::json!({ "tree": tree, "id": job.entry.id, "dir": job.entry.dir, "out": part.to_string_lossy() }),
                )?;
                if let Err(e) = crate::legacy_downloads::finish(&part, &dest, is_novel) {
                    let _ = std::fs::remove_dir_all(&part);
                    let _ = std::fs::remove_file(&part);
                    return Err(e);
                }
                s.db.set_download_path(job.chapter_id, Some(&rel))?;
                Ok(n)
            };
            match attempt() {
                Ok(n) => {
                    moved += 1;
                    bytes += n;
                }
                Err(e) => {
                    failed += 1;
                    crate::log_warn!("legacy", "downloads: {}: {e:#}", job.entry.name);
                }
            }
        }
        let _ = app.emit("legacy-downloads-progress", serde_json::json!({ "done": jobs.len(), "total": jobs.len() }));
        let local_folder = s.manga.call::<Option<String>>("legacyAdoptLocal", serde_json::json!({ "tree": tree })).unwrap_or(None);
        done(s)?;
        Ok(Some(result("done", moved, failed, bytes, free, local_folder)))
    })
    .await
}

/// Android: the system folder picker, for the old Kizuna's folder. Returns its tree URI.
#[tauri::command]
pub async fn legacy_folder_pick(app: tauri::AppHandle) -> CmdResult<Option<String>> {
    #[cfg(target_os = "android")]
    {
        use tauri::Manager;
        return tauri::async_runtime::spawn_blocking(move || {
            let mihon = app.try_state::<tauri_plugin_kizuna_mihon::Mihon<tauri::Wry>>().ok_or("not available")?;
            mihon.pick_legacy_folder()
        })
        .await
        .map_err(|e| e.to_string())?;
    }
    #[allow(unreachable_code)]
    {
        let _ = app;
        Err("Only on Android".into())
    }
}

// ---- backup export -------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupCreateResult {
    #[serde(flatten)]
    summary: crate::backup::ExportSummary,
    /// False when the user backed out of the phone's "Save to…" picker.
    saved: bool,
}

/// Backup file name, Mihon style: `kizuna_2026-12-06_14-30.tachibk` (local time).
#[tauri::command]
pub fn backup_file_name() -> String {
    format!("kizuna_{}.tachibk", chrono::Local::now().format("%Y-%m-%d_%H-%M"))
}

/// Writes a backup of the library (restorable here and in the old Android app). Desktop: to
/// `path`, chosen in a save dialog. Android: into the app's cache, then the system "Save to…"
/// picker copies it where the user wants it (`path` is ignored).
#[tauri::command]
pub async fn backup_create(app: tauri::AppHandle, state: Shared<'_>, path: Option<String>) -> CmdResult<BackupCreateResult> {
    let (bytes, summary) = blocking(&state, backup_bytes).await?;
    let saved = save_bytes(&app, bytes, &backup_file_name(), "application/octet-stream", path).await?;
    Ok(BackupCreateResult { summary, saved })
}

fn backup_bytes(s: &AppState) -> anyhow::Result<(Vec<u8>, crate::backup::ExportSummary)> {
    let names = source_names(s)?;
    let repos: Vec<String> = s
        .db
        .settings()?
        .get("mangaRepos")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|r| r.as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    crate::backup::export(&s.db, &names, &repos)
}

/// Automatic backups: makes one when the newest is `hours` old (0 = off; `force`: right now),
/// keeping `keep`.
/// Returns the new backup's name, or null when none was due.
#[tauri::command]
pub async fn backup_auto_run(state: Shared<'_>, hours: u32, keep: usize, force: Option<bool>) -> CmdResult<Option<String>> {
    blocking(&state, move |s| auto_backup(s, hours, keep, force == Some(true))).await
}

/// One automatic backup if due (or `force`); the new file's name. Shared with Android's
/// background BackupJob (android_bg.rs).
pub fn auto_backup(s: &AppState, hours: u32, keep: usize, force: bool) -> anyhow::Result<Option<String>> {
    let now = db::now_ms();
    if !force && !crate::autobackup::due(&crate::autobackup::list(&s.backups), hours, now) {
        return Ok(None);
    }
    let (bytes, _) = anyhow::Context::context(backup_bytes(s), "Couldn't read the library for the backup")?;
    let path = anyhow::Context::context(crate::autobackup::write(&s.backups, &bytes, now, keep), "Couldn't save the backup file")?;
    Ok(path.file_name().map(|n| n.to_string_lossy().into_owned()))
}

/// Android: the background automatic backup (BackupJob), checked about every `hours / 2`
/// (0 = off). Elsewhere a no-op: the app checks while it's open.
#[tauri::command]
pub fn backup_schedule(hours: u32) -> CmdResult<()> {
    #[cfg(target_os = "android")]
    crate::android_bg::schedule_backups(hours).map_err(|e| format!("{e:#}"))?;
    let _ = hours;
    Ok(())
}

#[tauri::command]
pub async fn backup_auto_list(state: Shared<'_>) -> CmdResult<Vec<crate::autobackup::AutoBackup>> {
    blocking(&state, |s| Ok(crate::autobackup::list(&s.backups))).await
}

/// An automatic backup's bytes (restore hands them to the import).
#[tauri::command]
pub async fn backup_auto_read(state: Shared<'_>, name: String) -> CmdResult<tauri::ipc::Response> {
    let bytes = blocking(&state, move |s| Ok(std::fs::read(crate::autobackup::file(&s.backups, &name)?)?)).await?;
    Ok(tauri::ipc::Response::new(bytes))
}

/// Copies an automatic backup somewhere the user picks (Android: "Save to…"; desktop: `path`).
#[tauri::command]
pub async fn backup_auto_save(app: tauri::AppHandle, state: Shared<'_>, name: String, path: Option<String>) -> CmdResult<bool> {
    let n = name.clone();
    let bytes = blocking(&state, move |s| Ok(std::fs::read(crate::autobackup::file(&s.backups, &n)?)?)).await?;
    save_bytes(&app, bytes, &name, "application/octet-stream", path).await
}

/// Source id -> name, for installed novel plugins and every manga source seen.
fn source_names(s: &AppState) -> anyhow::Result<std::collections::HashMap<String, String>> {
    let mut names: std::collections::HashMap<String, String> =
        s.plugins.list().into_iter().filter_map(|(_, info)| info.ok().map(|i| (i.id, i.name))).collect();
    if let Some(cache) = s.db.settings()?.get(MANGA_SOURCE_CACHE).and_then(|v| v.as_object()) {
        for (id, v) in cache {
            if let Some(name) = v.get("name").and_then(|n| n.as_str()) {
                names.entry(id.clone()).or_insert_with(|| name.to_string());
            }
        }
    }
    Ok(names)
}

/// Saves a file the user asked for. Android: the system "Save to…" picker (false if they back
/// out). Desktop: `path`, picked by the page's save dialog.
async fn save_bytes(app: &tauri::AppHandle, bytes: Vec<u8>, name: &str, mime: &str, path: Option<String>) -> CmdResult<bool> {
    #[cfg(target_os = "android")]
    {
        use tauri::Manager;
        let _ = path;
        let dir = app.path().app_cache_dir().map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let tmp = dir.join("export.tmp");
        std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
        let tmp_path = tmp.to_string_lossy().into_owned();
        let (handle, name, mime) = (app.clone(), name.to_string(), mime.to_string());
        // The picker blocks until it closes: off the async runtime.
        let saved = tauri::async_runtime::spawn_blocking(move || {
            let browser = handle
                .try_state::<tauri_plugin_kizuna_browser::Browser<tauri::Wry>>()
                .ok_or_else(|| "saving files isn't available".to_string())?;
            browser.save_file(&tmp_path, &name, &mime)
        })
        .await
        .map_err(|e| e.to_string())??;
        let _ = std::fs::remove_file(&tmp);
        Ok(saved)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, name, mime);
        let path = path.ok_or_else(|| "no file chosen".to_string())?;
        std::fs::write(&path, &bytes).map_err(|e| format!("Couldn't write the file: {e}"))?;
        Ok(true)
    }
}

/// The library as a CSV file name with today's date.
#[tauri::command]
pub fn library_export_file_name() -> String {
    chrono::Local::now().format("kizuna_library_%Y-%m-%d.csv").to_string()
}

/// Library list export (Mihon's): one CSV row per library title. Returns false when the user
/// backed out of the picker.
#[tauri::command]
pub async fn library_export(app: tauri::AppHandle, state: Shared<'_>, path: Option<String>) -> CmdResult<bool> {
    let csv = blocking(&state, |s| {
        let names = source_names(s)?;
        let cats: std::collections::HashMap<i64, String> = s.db.categories()?.into_iter().map(|c| (c.id, c.name)).collect();
        Ok(crate::library_csv::build(&s.db.library()?, &names, &cats))
    })
    .await?;
    save_bytes(&app, csv.into_bytes(), &library_export_file_name(), "text/csv", path).await
}

// ---- Android in-app updates ----------------------------------------------------------------

/// Only APKs attached to ohimeee/Kizuna's GitHub releases are downloaded. (Android also refuses an
/// update signed with another key, so nothing else could install over the app anyway.)
const ANDROID_RELEASES: &str = "https://github.com/ohimeee/Kizuna/releases/download/";

/// The CPU architecture this build runs on ("aarch64", "x86_64"), to pick the matching APK.
#[tauri::command]
pub fn app_arch() -> &'static str {
    std::env::consts::ARCH
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct UpdateProgress {
    done: u64,
    total: u64,
}

/// Downloads a release APK into the app cache's `updates/` folder, emitting
/// `android-update-progress`. Returns the file's path for `android_update_install`.
#[tauri::command]
pub async fn android_update_download(app: tauri::AppHandle, url: String) -> CmdResult<String> {
    use std::io::{Read, Write};
    use tauri::{Emitter, Manager};
    if !url.starts_with(ANDROID_RELEASES) || !url.ends_with(".apk") {
        return Err("not a Kizuna release APK".into());
    }
    let dir = app.path().app_cache_dir().map_err(|e| e.to_string())?.join("updates");
    tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<String> {
        std::fs::create_dir_all(&dir)?;
        let out = dir.join("kizuna-update.apk");
        let client = reqwest::blocking::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(30))
            .timeout(None)
            .build()?;
        let mut response = client.get(&url).send().map_err(|e| anyhow::anyhow!("couldn't reach GitHub: {e}"))?;
        anyhow::ensure!(response.status().is_success(), "HTTP {} downloading the update", response.status().as_u16());
        let total = response.content_length().unwrap_or(0);
        let mut file = std::fs::File::create(&out)?;
        let mut buf = vec![0u8; 256 * 1024];
        let (mut done, mut last) = (0u64, 0u64);
        let _ = app.emit("android-update-progress", UpdateProgress { done, total });
        loop {
            let n = response.read(&mut buf).map_err(|e| anyhow::anyhow!("the download was interrupted: {e}"))?;
            if n == 0 {
                break;
            }
            file.write_all(&buf[..n])?;
            done += n as u64;
            if done - last >= 512 * 1024 {
                let _ = app.emit("android-update-progress", UpdateProgress { done, total });
                last = done;
            }
        }
        file.flush()?;
        anyhow::ensure!(total == 0 || done == total, "the download was cut short; try again");
        let _ = app.emit("android-update-progress", UpdateProgress { done, total: total.max(done) });
        Ok(out.to_string_lossy().into_owned())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| format!("{e:#}"))
}

/// Opens the system installer for a downloaded update. "started", or "permission" when Android
/// first needs "Install unknown apps" allowed for Kizuna (its settings page opens instead).
#[tauri::command]
pub async fn android_update_install(app: tauri::AppHandle, path: String) -> CmdResult<String> {
    #[cfg(target_os = "android")]
    {
        use tauri::Manager;
        let b = app
            .try_state::<tauri_plugin_kizuna_browser::Browser<tauri::Wry>>()
            .ok_or_else(|| "installing updates isn't available".to_string())?;
        b.install_apk(&path)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, path);
        Err("APK updates are Android-only".into())
    }
}

// ---- download location -----------------------------------------------------------------------

/// Settings key holding the download folder the user picked ("" or absent = default).
pub const DOWNLOAD_DIR_SETTING: &str = "_downloadDir";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadLocation {
    path: String,
    is_default: bool,
}

fn download_location(s: &AppState) -> DownloadLocation {
    let dir = s.downloads.dir();
    DownloadLocation { is_default: dir == s.default_downloads, path: dir.display().to_string() }
}

#[tauri::command]
pub async fn downloads_location(state: Shared<'_>) -> CmdResult<DownloadLocation> {
    blocking(&state, |s| Ok(download_location(s))).await
}

/// Moves the downloads (and future downloads) to `path`, or back to the default when None.
#[tauri::command]
pub async fn downloads_set_location(state: Shared<'_>, path: Option<String>) -> CmdResult<DownloadLocation> {
    blocking(&state, move |s| {
        let target = match path.as_deref().filter(|p| !p.trim().is_empty()) {
            Some(p) => std::path::PathBuf::from(p),
            None => s.default_downloads.clone(),
        };
        s.downloads.move_to(&target)?;
        let saved = if target == s.default_downloads { String::new() } else { target.display().to_string() };
        s.db.set_setting(DOWNLOAD_DIR_SETTING, &serde_json::Value::String(saved))?;
        Ok(download_location(s))
    })
    .await
}

#[tauri::command]
pub async fn downloads_open_folder(state: Shared<'_>, app: tauri::AppHandle) -> CmdResult<()> {
    use tauri_plugin_opener::OpenerExt;
    blocking(&state, move |s| {
        let dir = s.downloads.dir();
        std::fs::create_dir_all(&dir)?;
        app.opener().open_path(dir.display().to_string(), None::<&str>)?;
        Ok(())
    })
    .await
}

#[cfg(test)]
mod missing_sources_tests {
    use super::*;

    #[test]
    fn lists_what_library_titles_need() {
        let dir = std::env::temp_dir().join(format!("kizuna-test-missing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = AppState::open(&dir, dir.join("images")).unwrap();
        s.db.transaction(|tx| {
            for (source, url, kind, favorite) in
                [("5", "/a", "manga", 1), ("5", "/b", "manga", 1), ("6", "/c", "novel", 1), ("7", "/d", "manga", 0), ("8", "/e", "manga", 1), ("0", "/f", "manga", 1)]
            {
                tx.execute(
                    "INSERT INTO novels (source_id, url, title, favorite, kind) VALUES (?1, ?2, ?2, ?4, ?3)",
                    rusqlite::params![source, url, kind, favorite],
                )?;
            }
            Ok(())
        })
        .unwrap();
        s.db.set_setting(MANGA_SOURCE_CACHE, &serde_json::json!({ "8": { "name": "Installed" } })).unwrap();
        remember_source_names(&s, [("5".to_string(), "Toonily".to_string()), ("9".to_string(), String::new())].into_iter()).unwrap();
        let got = missing_sources(&s).unwrap();
        let want = [("5", "Toonily", "manga", 2), ("6", "Source 6", "novel", 1)]
            .map(|(id, name, kind, titles)| MissingLibrarySource { id: id.into(), name: name.into(), kind: kind.into(), titles });
        assert_eq!(got, want);

        // Removing an extension keeps its name.
        cache_manga_sources(&s, &[]).unwrap();
        assert!(missing_sources(&s).unwrap().iter().any(|m| m.id == "8" && m.name == "Installed"));
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod update_rules_tests {
    use super::UpdateRules;
    use crate::db::{LibraryItem, Novel};

    fn item(status: Option<&str>, unread: i64, total: i64) -> LibraryItem {
        LibraryItem {
            novel: Novel {
                id: 1,
                source_id: "s".into(),
                url: "/n".into(),
                title: "T".into(),
                cover: None,
                author: None,
                description: None,
                genres: vec![],
                status: status.map(Into::into),
                favorite: true,
                initialized: true,
                date_added: 0,
                last_update: 1,
                kind: "novel".into(),
            },
            unread,
            total,
            last_read: 0,
            category_ids: vec![],
            downloaded: 0,
            latest_upload: 0,
            latest_fetch: 0,
            bookmarked: 0,
        }
    }

    #[test]
    fn skips_by_rule() {
        let none = UpdateRules::default();
        assert!(!none.skips(&item(Some("Completed"), 5, 5)));

        let completed = UpdateRules { skip_completed: true, ..Default::default() };
        assert!(completed.skips(&item(Some("Completed"), 0, 5)));
        assert!(completed.skips(&item(Some("Publishing finished"), 0, 5)));
        assert!(!completed.skips(&item(Some("Ongoing"), 0, 5)));
        assert!(!completed.skips(&item(None, 0, 5)));

        let unread = UpdateRules { skip_unread: true, ..Default::default() };
        assert!(unread.skips(&item(None, 1, 5)));
        assert!(!unread.skips(&item(None, 0, 5)));

        let unstarted = UpdateRules { skip_unstarted: true, ..Default::default() };
        assert!(unstarted.skips(&item(None, 5, 5)));
        assert!(!unstarted.skips(&item(None, 4, 5)));
        // A title with no chapters yet isn't "unstarted": it still needs checking.
        assert!(!unstarted.skips(&item(None, 0, 0)));

        let excluded = UpdateRules { exclude_categories: vec![3], ..Default::default() };
        let mut in_three = item(None, 0, 5);
        in_three.category_ids = vec![1, 3];
        assert!(excluded.skips(&in_three));
        assert!(!excluded.skips(&item(None, 0, 5)));
        let parsed = UpdateRules::from_settings(&serde_json::json!({ "updateExcludeCategories": [3, 4] }).as_object().unwrap().clone());
        assert_eq!(parsed.exclude_categories, vec![3, 4]);
    }
}

#[cfg(test)]
mod file_stem_tests {
    #[test]
    fn cleans_names() {
        assert_eq!(super::file_stem("Solo: Leveling / Ch 3 - p1"), "Solo Leveling Ch 3 - p1");
        assert_eq!(super::file_stem("  \t "), "page");
        assert_eq!(super::file_stem(&"a".repeat(300)).len(), 120);
    }
}

#[cfg(test)]
mod index_tests {
    use super::*;

    /// iOS lists its own manga sources after the novel ones (a merge from Android once dropped them).
    #[test]
    fn manga_index_joins_the_novel_one() {
        let read = |file: &str| -> Vec<IndexEntry> {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(file);
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
        };
        let novels = read("novel-sources/index.json");
        let count = novels.len();
        let manga = read("manga-sources/index.json");
        assert!(manga.len() > 70, "the iOS manga sources are in the repo");
        let all = with_manga_index(novels, Ok(manga));
        assert!(all[..count].iter().all(|e| e.kind == "novel") && all[count..].iter().all(|e| e.kind == "manga"));
        let novels = read("novel-sources/index.json");
        assert_eq!(with_manga_index(novels, Err(anyhow::anyhow!("offline"))).len(), count, "novels stay without it");
    }
}
