//! Novel sources: JS plugin files, installed from the same index the Android app uses.

pub mod engine;
pub mod html;
pub mod http;

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};
use serde::{Deserialize, Serialize};

pub use engine::Call;

/// The plugin repository the Android app installs from.
pub const DEFAULT_INDEX_URL: &str =
    "https://raw.githubusercontent.com/ohimeee/Kizuna/main/novel-sources/index.json";

/// The catalog's novel plugins (id, lang) when this version was built, so a restore can
/// tell novels from manga without waiting for the download. Newer plugins are sorted out when the
/// catalog arrives (`Db::mark_novel_sources`).
pub const KNOWN_NOVEL_PLUGINS: &[(&str, &str)] = &[
    ("royalroad", "en"),
    ("webnovel", "en"),
    ("novelfire", "en"),
    ("novelarrow", "en"),
    ("novelphoenix", "en"),
    ("azurechronicles", "en"),
    ("wtrlab", "en"),
    ("wattpad", "en"),
];

/// Kizuna's JS manga sources (kind "manga"). Kept apart from the novel index, which the Android
/// app also reads and which must stay novel-only.
pub const MANGA_INDEX_URL: &str = "https://raw.githubusercontent.com/ohimeee/Kizuna-iOS/main/manga-sources/index.json";

// ---- DTOs (same shapes and defaults as Android's JsNovelSource) -------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilterOption {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilterDef {
    pub id: String,
    pub name: String,
    pub options: Vec<FilterOption>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MetadataDto {
    id: String,
    name: String,
    lang: String,
    base_url: String,
    #[serde(default = "default_version")]
    version: String,
    #[serde(default = "default_true")]
    supports_latest: bool,
    #[serde(default)]
    filters: Vec<FilterDef>,
    #[serde(default)]
    icon_url: Option<String>,
    /// "novel" (default) or "manga": a manga plugin's chapters are image pages (`pageList`).
    #[serde(default = "default_kind")]
    kind: String,
    /// Headers for this source's images (covers, manga pages), e.g. a User-Agent its image host
    /// insists on. Referer defaults to the base URL.
    #[serde(default)]
    image_headers: std::collections::HashMap<String, String>,
}

fn default_kind() -> String {
    "novel".into()
}

fn default_version() -> String {
    "1.0.0".into()
}
fn default_true() -> bool {
    true
}

/// An installed source, as the UI sees it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceInfo {
    /// Stable numeric id, identical to the Android app's for the same plugin.
    /// Sent as a string because it can exceed JS's safe integer range.
    pub id: String,
    pub plugin_id: String,
    pub name: String,
    pub lang: String,
    pub base_url: String,
    pub version: String,
    pub supports_latest: bool,
    pub filters: Vec<FilterDef>,
    pub icon_url: Option<String>,
    pub file: String,
    /// "novel" or "manga".
    pub kind: String,
    #[serde(skip)]
    pub image_headers: std::collections::HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NovelItem {
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub cover: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NovelPage {
    pub novels: Vec<NovelItem>,
    #[serde(default)]
    pub has_next_page: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NovelDetails {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub genres: Option<Vec<String>>,
    #[serde(default)]
    pub status: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChapterItem {
    pub name: String,
    pub url: String,
    #[serde(default = "default_chapter_number")]
    pub chapter_number: f64,
    #[serde(default)]
    pub date_upload: i64,
    #[serde(default)]
    pub locked: bool,
    /// Manga extension memo (JSON object text); never set by novel plugins. `None` keeps the
    /// stored value.
    #[serde(skip)]
    pub memo: Option<String>,
    /// Manga scanlation group; novel plugins don't set it.
    #[serde(skip)]
    pub scanlator: Option<String>,
}

fn default_chapter_number() -> f64 {
    -1.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexEntry {
    pub id: String,
    pub name: String,
    pub lang: String,
    pub version: String,
    pub file_url: String,
    #[serde(default)]
    pub icon_url: Option<String>,
    /// "novel" or "manga": which Browse list it belongs in (the manga index sets "manga").
    #[serde(default = "novel_kind")]
    pub kind: String,
    /// 18+ source (adult or mixed content): hidden in Browse unless "Show 18+" is on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub nsfw: bool,
    /// The id its titles are stored under (`generate_id`), filled in by `fetch_index`.
    #[serde(default)]
    pub source_id: String,
}

fn novel_kind() -> String {
    "novel".into()
}

// ---- ids ---------------------------------------------------------------------------------

/// Mirrors Mihon's `HttpSource.generateId`: first 8 bytes of md5("<id lowercase>/<lang>"),
/// big-endian, sign bit cleared. Must stay identical to Android so backups and library
/// entries map to the same source.
pub fn generate_id(plugin_id: &str, lang: &str) -> i64 {
    let digest = md5::compute(format!("{}/{}", plugin_id.to_lowercase(), lang));
    let mut bytes = [0u8; 8];
    bytes.copy_from_slice(&digest.0[..8]);
    (u64::from_be_bytes(bytes) & i64::MAX as u64) as i64
}

// ---- loading and calling -----------------------------------------------------------------

pub fn load_info(path: &Path) -> Result<SourceInfo> {
    let script = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let file = file_name(path);
    let raw = engine::metadata(&script, &file)?;
    let meta: MetadataDto = serde_json::from_str(&raw).with_context(|| format!("{file}: bad Register(...) JSON"))?;
    Ok(SourceInfo {
        id: generate_id(&meta.id, &meta.lang).to_string(),
        plugin_id: meta.id,
        name: meta.name,
        lang: meta.lang,
        base_url: meta.base_url,
        version: meta.version,
        supports_latest: meta.supports_latest,
        filters: meta.filters,
        icon_url: meta.icon_url,
        file,
        kind: if meta.kind == "manga" { "manga".into() } else { "novel".into() },
        image_headers: meta.image_headers,
    })
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

fn run(path: &Path, call: &Call) -> Result<String> {
    let script = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    engine::invoke(&script, &file_name(path), call)
}

fn parse<T: for<'de> Deserialize<'de>>(what: &str, json: &str) -> Result<T> {
    serde_json::from_str(json).map_err(|e| {
        let preview: String = json.chars().take(200).collect();
        anyhow!("{what} returned invalid JSON ({e}): {preview}")
    })
}

pub fn popular(path: &Path, page: i32) -> Result<NovelPage> {
    parse("popularNovels", &run(path, &Call::Popular(page))?)
}

pub fn latest(path: &Path, page: i32) -> Result<NovelPage> {
    parse("latestNovels", &run(path, &Call::Latest(page))?)
}

pub fn search(path: &Path, query: &str, page: i32, filters_json: &str) -> Result<NovelPage> {
    let call = Call::Search {
        query: query.to_string(),
        page,
        filters_json: if filters_json.trim().is_empty() { "{}".into() } else { filters_json.to_string() },
    };
    parse("searchNovels", &run(path, &call)?)
}

pub fn details(path: &Path, url: &str) -> Result<NovelDetails> {
    parse("novelDetails", &run(path, &Call::Details(url.to_string()))?)
}

/// Chapters in natural reading order (chapter 1 first), as plugins return them.
pub fn chapters(path: &Path, url: &str) -> Result<Vec<ChapterItem>> {
    parse("chapterList", &run(path, &Call::Chapters(url.to_string()))?)
}

/// `chapters`, with the start of a long list handed to `on_partial` as soon as it's read.
/// `stop` ends the call early, with an error.
pub fn chapters_with_partial(
    path: &Path,
    url: &str,
    on_partial: impl Fn(Vec<ChapterItem>) + 'static,
    stop: impl Fn() -> bool + 'static,
) -> Result<Vec<ChapterItem>> {
    let partial = move |json: String| {
        if let Ok(list) = parse::<Vec<ChapterItem>>("partialChapters", &json)
            && !list.is_empty()
        {
            on_partial(list);
        }
    };
    engine::with_partial(Box::new(partial), Box::new(stop), || chapters(path, url))
}

/// The end of a chapter list: `chapters` is everything from position `start` (0 = the first) on.
#[derive(Debug, Deserialize)]
pub struct ChapterTail {
    pub start: usize,
    pub chapters: Vec<ChapterItem>,
}

/// Only the end of the chapter list, for a title with `known` chapters already: long lists come in
/// pages, and an update needs just the last ones. None when the plugin can't do that.
pub fn chapters_from(path: &Path, url: &str, known: usize) -> Result<Option<ChapterTail>> {
    let json = run(path, &Call::ChaptersFrom { url: url.to_string(), known })?;
    if json.is_empty() { Ok(None) } else { parse("chapterListFrom", &json).map(Some) }
}

pub fn content(path: &Path, url: &str) -> Result<String> {
    run(path, &Call::Content(url.to_string()))
}

/// One image of a manga chapter, as a manga plugin's `pageList(chapterUrl)` returns it: either
/// a URL string or `{ url, headers }`.
#[derive(Debug, Clone)]
pub struct PageItem {
    pub url: String,
    pub headers: std::collections::HashMap<String, String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum PageDto {
    Url(String),
    Full {
        url: String,
        #[serde(default)]
        headers: std::collections::HashMap<String, String>,
    },
}

/// A manga chapter's images, in reading order.
pub fn pages(path: &Path, url: &str) -> Result<Vec<PageItem>> {
    let list: Vec<PageDto> = parse("pageList", &run(path, &Call::Pages(url.to_string()))?)?;
    Ok(list
        .into_iter()
        .map(|p| match p {
            PageDto::Url(url) => PageItem { url, headers: Default::default() },
            PageDto::Full { url, headers } => PageItem { url, headers },
        })
        .collect())
}

// ---- installed plugin store --------------------------------------------------------------

/// One plugin file as last seen: its modification time and size, and its info (or the error).
struct Scanned {
    path: PathBuf,
    stamp: (Option<std::time::SystemTime>, u64),
    info: std::result::Result<SourceInfo, String>,
}

pub struct PluginStore {
    dir: PathBuf,
    /// Every plugin file's info, from the last scan of the folder. Reading a plugin's info means
    /// running its whole script in a fresh engine, so this is reused while a file's modification
    /// time and size are unchanged: a search over 30 sources, the image route (every cover) and
    /// each browse call would otherwise run every script again.
    scanned: std::sync::Mutex<Vec<Scanned>>,
}

impl PluginStore {
    pub fn new(dir: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
        Ok(Self { dir, scanned: Default::default() })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Brings the cached scan up to date with the folder (re-reading only new or changed files)
    /// and runs `f` on it.
    fn with_scan<T>(&self, f: impl FnOnce(&[Scanned]) -> T) -> T {
        let mut files: Vec<(PathBuf, (Option<std::time::SystemTime>, u64))> = std::fs::read_dir(&self.dir)
            .map(|it| {
                it.flatten()
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|e| e == "js"))
                    .map(|p| {
                        let m = std::fs::metadata(&p).ok();
                        let stamp = (m.as_ref().and_then(|m| m.modified().ok()), m.map_or(0, |m| m.len()));
                        (p, stamp)
                    })
                    .collect()
            })
            .unwrap_or_default();
        files.sort_by(|a, b| a.0.cmp(&b.0));
        let mut scanned = self.scanned.lock().unwrap_or_else(|e| e.into_inner());
        let fresh = scanned.len() == files.len() && scanned.iter().zip(&files).all(|(s, (p, st))| s.path == *p && s.stamp == *st);
        if !fresh {
            let mut old: std::collections::HashMap<PathBuf, Scanned> = scanned.drain(..).map(|s| (s.path.clone(), s)).collect();
            *scanned = files
                .into_iter()
                .map(|(path, stamp)| match old.remove(&path) {
                    Some(s) if s.stamp == stamp && stamp.0.is_some() => s,
                    _ => {
                        let info = load_info(&path).map_err(|e| format!("{e:#}"));
                        Scanned { path, stamp, info }
                    }
                })
                .collect();
        }
        f(&scanned)
    }

    pub fn list(&self) -> Vec<(PathBuf, Result<SourceInfo>)> {
        self.with_scan(|all| {
            all.iter()
                .map(|s| (s.path.clone(), s.info.clone().map_err(|e| anyhow!(e))))
                .collect()
        })
    }

    /// Path of the installed plugin with this numeric source id.
    pub fn path_for(&self, source_id: &str) -> Result<PathBuf> {
        self.info_for(source_id).map(|(p, _)| p)
    }

    /// Path and info of the installed plugin with this numeric source id.
    pub fn info_for(&self, source_id: &str) -> Result<(PathBuf, SourceInfo)> {
        self.with_scan(|all| {
            all.iter()
                .find_map(|s| s.info.as_ref().ok().filter(|i| i.id == source_id).map(|i| (s.path.clone(), i.clone())))
                .ok_or_else(|| anyhow!("source {source_id} is not installed"))
        })
    }

    pub fn install(&self, entry: &IndexEntry) -> Result<SourceInfo> {
        let script = http::HTTP.get(&entry.file_url, "")?;
        let safe_id: String = entry
            .id
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .collect();
        let tmp = self.dir.join(format!("{safe_id}.js.part"));
        std::fs::write(&tmp, &script)?;
        // Validate before replacing a working copy.
        let check = load_info(&tmp);
        if let Err(e) = check {
            let _ = std::fs::remove_file(&tmp);
            return Err(e.context(format!("downloaded {} is not a valid plugin", entry.name)));
        }
        let path = self.dir.join(format!("{safe_id}.js"));
        std::fs::rename(&tmp, &path)?;
        load_info(&path)
    }

    pub fn uninstall(&self, source_id: &str) -> Result<()> {
        let path = self.path_for(source_id)?;
        std::fs::remove_file(path)?;
        Ok(())
    }
}

pub fn fetch_index(url: &str) -> Result<Vec<IndexEntry>> {
    let body = http::HTTP.get(url, "")?;
    let mut list: Vec<IndexEntry> = serde_json::from_str(&body).context("plugin index is not valid JSON")?;
    for e in &mut list {
        e.source_id = generate_id(&e.id, &e.lang).to_string();
    }
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_novel_plugins_cover_the_catalog() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../novel-sources/index.json");
        let list: Vec<IndexEntry> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        for e in &list {
            assert!(KNOWN_NOVEL_PLUGINS.contains(&(e.id.as_str(), e.lang.as_str())), "add {} to KNOWN_NOVEL_PLUGINS", e.id);
        }
    }

    /// Every manga source of the iOS index loads in the app's own engine, as the entry says it is, with
    /// filters the app can show.
    #[test]
    fn all_manga_sources_load() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../manga-sources");
        let index: Vec<IndexEntry> = serde_json::from_str(&std::fs::read_to_string(root.join("index.json")).unwrap()).unwrap();
        for e in &index {
            let file = e.file_url.split("/manga-sources/").nth(1).unwrap();
            let info = load_info(&root.join(file)).unwrap_or_else(|err| panic!("{file}: {err:#}"));
            assert_eq!((&info.name, &info.version, info.kind.as_str()), (&e.name, &e.version, "manga"), "{file}");
            let mut ids = std::collections::HashSet::new();
            for f in &info.filters {
                assert!(ids.insert(&f.id) && !f.name.is_empty(), "{file}: filter {}", f.id);
                let values: std::collections::HashSet<_> = f.options.iter().map(|o| &o.value).collect();
                assert!(f.options.len() > 1 && values.len() == f.options.len(), "{file}: choices of {}", f.id);
                assert!(f.options.iter().all(|o| !o.label.trim().is_empty()), "{file}: a choice of {} has no name", f.id);
            }
        }
    }

    #[test]
    fn id_matches_mihon_scheme() {
        // Deterministic, positive, and case-insensitive on the plugin id.
        let a = generate_id("royalroad", "en");
        assert!(a > 0);
        assert_eq!(a, generate_id("RoyalRoad", "en"));
        assert_ne!(a, generate_id("royalroad", "es"));
    }

    #[test]
    fn store_reuses_info_until_a_file_changes() {
        let dir = std::env::temp_dir().join(format!("kizuna-test-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = PluginStore::new(dir.clone()).unwrap();
        let script = |name: &str| {
            format!(r#"Register('{{"id":"demo","name":"{name}","lang":"en","baseUrl":"https://example.com"}}'); globalThis.source = {{}};"#)
        };
        std::fs::write(dir.join("demo.js"), script("Demo")).unwrap();
        std::fs::write(dir.join("broken.js"), "this is not a plugin(").unwrap();
        let id = generate_id("demo", "en").to_string();
        let (path, info) = store.info_for(&id).unwrap();
        assert_eq!((info.name.as_str(), path.file_name().unwrap().to_str().unwrap()), ("Demo", "demo.js"));
        assert_eq!(store.list().iter().filter(|(_, i)| i.is_err()).count(), 1);
        // A changed file (here a different size) is read again.
        std::fs::write(dir.join("demo.js"), script("Demo Renamed")).unwrap();
        assert_eq!(store.info_for(&id).unwrap().1.name, "Demo Renamed");
        std::fs::remove_file(dir.join("demo.js")).unwrap();
        assert!(store.path_for(&id).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Live check of the MangaDex manga plugin through the real engine and HTTP client:
    /// `cargo test --lib mangadex_live -- --ignored` (needs the network).
    #[test]
    #[ignore]
    fn mangadex_live() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../manga-sources/mangadex.js");
        let info = load_info(&path).unwrap();
        assert_eq!(info.kind, "manga");
        let page = popular(&path, 1).unwrap();
        assert!(!page.novels.is_empty());
        let (title, list) = page
            .novels
            .iter()
            .take(8)
            .find_map(|n| chapters(&path, &n.url).ok().filter(|c| !c.is_empty()).map(|c| (n.title.clone(), c)))
            .expect("no title with chapters");
        let imgs = pages(&path, &list[0].url).unwrap();
        println!("{title}: {} chapters, {} pages, first {}", list.len(), imgs.len(), imgs[0].url);
        assert!(!imgs.is_empty());
        let out = std::env::temp_dir().join("kizuna-mangadex-page");
        http::HTTP.download_with(&imgs[0].url, &Default::default(), &out).unwrap();
        assert!(std::fs::metadata(&out).unwrap().len() > 10_000);
    }
}
