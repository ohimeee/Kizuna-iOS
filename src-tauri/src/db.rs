//! Local library database (SQLite). Novels, chapters, categories, reading history and settings.
//!
//! Chapter order: `source_order` is the chapter's index in the plugin's natural reading order
//! (0 = chapter 1). Android stores the reverse because Mihon's sort machinery expects
//! manga-extension newest-first order (see novel-reader-ui-notes.md, "Chapter switching");
//! there's no such machinery here, so the natural order is stored directly.

use std::path::Path;
use std::sync::Mutex;

use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::plugins::{ChapterItem, NovelDetails};

const SCHEMA_VERSION: i64 = 6;

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS novels (
    id            INTEGER PRIMARY KEY,
    source_id     TEXT    NOT NULL,
    url           TEXT    NOT NULL,
    title         TEXT    NOT NULL,
    cover         TEXT,
    author        TEXT,
    description   TEXT,
    genres        TEXT    NOT NULL DEFAULT '[]',
    status        TEXT,
    favorite      INTEGER NOT NULL DEFAULT 0,
    initialized   INTEGER NOT NULL DEFAULT 0,
    date_added    INTEGER NOT NULL DEFAULT 0,
    last_update   INTEGER NOT NULL DEFAULT 0,
    UNIQUE (source_id, url)
);
CREATE INDEX IF NOT EXISTS novels_favorite ON novels(favorite);

CREATE TABLE IF NOT EXISTS chapters (
    id             INTEGER PRIMARY KEY,
    novel_id       INTEGER NOT NULL REFERENCES novels(id) ON DELETE CASCADE,
    url            TEXT    NOT NULL,
    name           TEXT    NOT NULL,
    chapter_number REAL    NOT NULL DEFAULT -1,
    date_upload    INTEGER NOT NULL DEFAULT 0,
    source_order   INTEGER NOT NULL,
    read           INTEGER NOT NULL DEFAULT 0,
    bookmark       INTEGER NOT NULL DEFAULT 0,
    locked         INTEGER NOT NULL DEFAULT 0,
    last_paragraph INTEGER NOT NULL DEFAULT 0,
    progress       INTEGER NOT NULL DEFAULT 0,
    date_fetch     INTEGER NOT NULL DEFAULT 0,
    UNIQUE (novel_id, url)
);
CREATE INDEX IF NOT EXISTS chapters_novel ON chapters(novel_id, source_order);
CREATE INDEX IF NOT EXISTS chapters_fetch ON chapters(date_fetch);

CREATE TABLE IF NOT EXISTS categories (
    id    INTEGER PRIMARY KEY,
    name  TEXT    NOT NULL,
    sort  INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS novel_categories (
    novel_id    INTEGER NOT NULL REFERENCES novels(id) ON DELETE CASCADE,
    category_id INTEGER NOT NULL REFERENCES categories(id) ON DELETE CASCADE,
    PRIMARY KEY (novel_id, category_id)
);

CREATE TABLE IF NOT EXISTS history (
    chapter_id INTEGER PRIMARY KEY REFERENCES chapters(id) ON DELETE CASCADE,
    last_read  INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS history_last_read ON history(last_read);

-- Screen time: seconds the app was in front and in use, per local day (YYYY-MM-DD).
CREATE TABLE IF NOT EXISTS usage (
    day      TEXT    PRIMARY KEY,
    novel_s  INTEGER NOT NULL DEFAULT 0,
    manga_s  INTEGER NOT NULL DEFAULT 0,
    other_s  INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
"#;

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub struct Db {
    conn: Mutex<Connection>,
}

/// One title from a source listing, for `Db::upsert_listed_page`.
pub struct ListedItem<'a> {
    pub url: &'a str,
    pub title: &'a str,
    pub cover: Option<&'a str>,
    pub memo: Option<String>,
}

// ---- row types -------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Novel {
    pub id: i64,
    pub source_id: String,
    pub url: String,
    pub title: String,
    pub cover: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    pub genres: Vec<String>,
    pub status: Option<String>,
    pub favorite: bool,
    pub initialized: bool,
    pub date_added: i64,
    pub last_update: i64,
    /// "novel" or "manga".
    pub kind: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Chapter {
    pub id: i64,
    pub novel_id: i64,
    pub url: String,
    pub name: String,
    pub chapter_number: f64,
    pub date_upload: i64,
    pub source_order: i64,
    pub read: bool,
    pub bookmark: bool,
    pub locked: bool,
    pub last_paragraph: i64,
    pub progress: i64,
    pub date_fetch: i64,
    /// Group that translated it (manga); empty when the source doesn't say.
    pub scanlator: Option<String>,
}

#[cfg(test)]
impl Chapter {
    pub fn test(id: i64, novel_id: i64, name: &str) -> Self {
        Self {
            id,
            novel_id,
            url: format!("/c/{id}"),
            name: name.into(),
            chapter_number: -1.0,
            date_upload: 0,
            source_order: id,
            read: false,
            bookmark: false,
            locked: false,
            last_paragraph: 0,
            progress: 0,
            date_fetch: 0,
            scanlator: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryItem {
    #[serde(flatten)]
    pub novel: Novel,
    pub unread: i64,
    pub total: i64,
    pub last_read: i64,
    pub category_ids: Vec<i64>,
    /// Chapters with a saved download.
    pub downloaded: i64,
    /// Newest chapter's upload date and newest fetch date (ms; 0 = none), for sorting.
    pub latest_upload: i64,
    pub latest_fetch: i64,
    /// Bookmarked chapters.
    pub bookmarked: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Category {
    pub id: i64,
    pub name: String,
    pub sort: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub novels: i64,
    pub manga: i64,
    pub chapters_read: i64,
    pub unread: i64,
    pub downloaded: i64,
    pub bookmarked: i64,
    pub finished: i64,
    /// last-read times (ms) of chapters read since the requested start
    pub activity: Vec<i64>,
    pub top_titles: Vec<TopTitle>,
    pub top_sources: Vec<TopSource>,
    pub top_genres: Vec<TopGenre>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage { pub days: Vec<UsageDay>, pub total: i64, pub first_day: Option<String> }

#[derive(Debug, Clone, Serialize)]
pub struct UsageDay { pub day: String, pub novel: i64, pub manga: i64, pub other: i64 }

#[derive(Debug, Clone, Serialize)]
pub struct TopTitle { pub id: i64, pub title: String, pub cover: Option<String>, pub kind: String, pub read: i64 }

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TopSource { pub source_id: String, pub kind: String, pub titles: i64 }

#[derive(Debug, Clone, Serialize)]
pub struct TopGenre { pub name: String, pub titles: i64 }

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryItem {
    pub chapter: Chapter,
    pub novel_title: String,
    pub novel_cover: Option<String>,
    pub last_read: i64,
    pub kind: String,
    pub source_id: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateItem {
    pub chapter: Chapter,
    pub novel_title: String,
    pub novel_cover: Option<String>,
    pub kind: String,
    pub source_id: String,
    /// The chapter has a saved download.
    pub downloaded: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct NovelCustom {
    pub title: Option<String>,
    /// `kizuna-cover:<file>` (a file under <app data>/covers).
    pub cover: Option<String>,
    pub notes: Option<String>,
    /// The source's own title, shown as the placeholder while editing.
    pub source_title: String,
}

/// A title the user renamed or gave their own cover (Edit) shows that everywhere: custom_title /
/// custom_cover win over the source's title / cover, which stay stored for "Reset".
const NOVEL_COLS: &str = "n.id, n.source_id, n.url, COALESCE(n.custom_title, n.title), COALESCE(n.custom_cover, n.cover), n.author, n.description, n.genres, \
     n.status, n.favorite, n.initialized, n.date_added, n.last_update, n.kind";

const CHAPTER_COLS: &str = "c.id, c.novel_id, c.url, c.name, c.chapter_number, c.date_upload, c.source_order, \
     c.read, c.bookmark, c.locked, c.last_paragraph, c.progress, c.date_fetch, c.scanlator";
/// How many columns CHAPTER_COLS selects: extra columns of a query start at this index.
const CHAPTER_N: usize = 14;

fn novel_from(row: &rusqlite::Row, o: usize) -> rusqlite::Result<Novel> {
    let genres: String = row.get(o + 7)?;
    Ok(Novel {
        id: row.get(o)?,
        source_id: row.get(o + 1)?,
        url: row.get(o + 2)?,
        title: row.get(o + 3)?,
        cover: row.get(o + 4)?,
        author: row.get(o + 5)?,
        description: row.get(o + 6)?,
        genres: serde_json::from_str(&genres).unwrap_or_default(),
        status: row.get(o + 8)?,
        favorite: row.get(o + 9)?,
        initialized: row.get(o + 10)?,
        date_added: row.get(o + 11)?,
        last_update: row.get(o + 12)?,
        kind: row.get(o + 13)?,
    })
}

fn chapter_from(row: &rusqlite::Row, o: usize) -> rusqlite::Result<Chapter> {
    Ok(Chapter {
        id: row.get(o)?,
        novel_id: row.get(o + 1)?,
        url: row.get(o + 2)?,
        name: row.get(o + 3)?,
        chapter_number: row.get(o + 4)?,
        date_upload: row.get(o + 5)?,
        source_order: row.get(o + 6)?,
        read: row.get(o + 7)?,
        bookmark: row.get(o + 8)?,
        locked: row.get(o + 9)?,
        last_paragraph: row.get(o + 10)?,
        progress: row.get(o + 11)?,
        date_fetch: row.get(o + 12)?,
        scanlator: row.get(o + 13)?,
    })
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path).with_context(|| format!("opening {}", path.display()))?;
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")?;
        // Android's background library update opens its own connection next to the app's.
        conn.busy_timeout(std::time::Duration::from_secs(10))?;
        conn.execute_batch(SCHEMA)?;
        // v2: manga live in the same table as novels.
        let has_kind: bool = conn
            .prepare("SELECT 1 FROM pragma_table_info('novels') WHERE name = 'kind'")?
            .exists([])?;
        if !has_kind {
            conn.execute_batch("ALTER TABLE novels ADD COLUMN kind TEXT NOT NULL DEFAULT 'novel';")?;
        }
        // v4: where a chapter's download is saved, relative to the downloads folder.
        let has_dl: bool = conn.prepare("SELECT 1 FROM pragma_table_info('chapters') WHERE name = 'download_path'")?.exists([])?;
        if !has_dl {
            conn.execute_batch("ALTER TABLE chapters ADD COLUMN download_path TEXT;")?;
        }
        // v5: a manga chapter's scanlator (the chapter list can filter by group).
        let has_scan: bool = conn.prepare("SELECT 1 FROM pragma_table_info('chapters') WHERE name = 'scanlator'")?.exists([])?;
        if !has_scan {
            conn.execute_batch("ALTER TABLE chapters ADD COLUMN scanlator TEXT;")?;
        }
        // v3: manga extensions' private `memo` (extension-lib 1.6), handed back on later calls.
        for table in ["novels", "chapters"] {
            let has_memo: bool = conn
                .prepare(&format!("SELECT 1 FROM pragma_table_info('{table}') WHERE name = 'memo'"))?
                .exists([])?;
            if !has_memo {
                conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN memo TEXT NOT NULL DEFAULT '{{}}';"))?;
            }
        }
        // v6: the user's own title, cover (a file under <app data>/covers) and notes (Edit).
        for col in ["custom_title", "custom_cover", "notes"] {
            let has: bool = conn
                .prepare(&format!("SELECT 1 FROM pragma_table_info('novels') WHERE name = '{col}'"))?
                .exists([])?;
            if !has {
                conn.execute_batch(&format!("ALTER TABLE novels ADD COLUMN {col} TEXT;"))?;
            }
        }
        // Sync between devices (sync.rs). iOS: not yet, until it's ported there.
        if cfg!(not(target_os = "ios")) {
            crate::sync::install(&conn)?;
        }
        // Only when it changed: a write here waits for the storage on every start.
        if conn.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? != SCHEMA_VERSION {
            conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        }
        Ok(Self { conn: Mutex::new(conn) })
    }

    fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().expect("db mutex poisoned")
    }

    /// Runs `f` in one transaction (committed when it returns Ok).
    pub fn transaction<T>(&self, f: impl FnOnce(&rusqlite::Transaction) -> Result<T>) -> Result<T> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let out = f(&tx)?;
        tx.commit()?;
        Ok(out)
    }

    /// This device's sync file contents (sync.rs).
    pub fn sync_snapshot(&self) -> Result<crate::sync::Snapshot> {
        crate::sync::snapshot(&self.conn())
    }

    /// Takes in another device's sync file.
    pub fn sync_merge(&self, other: &crate::sync::Snapshot) -> Result<crate::sync::Merged> {
        self.transaction(|tx| crate::sync::merge(tx, other))
    }

    /// Memory for SQLite's page cache, in KiB (its default is 2000). A big import with the default
    /// keeps writing pages out and reading them back.
    #[cfg_attr(target_os = "ios", allow(dead_code))]
    pub fn set_cache_kib(&self, kib: u32) -> Result<()> {
        Ok(self.conn().pragma_update(None, "cache_size", -i64::from(kib))?)
    }

    /// Files titles of these sources under novels: a restore that didn't know a newer novel plugin
    /// took them for manga. Returns how many changed.
    #[cfg_attr(target_os = "ios", allow(dead_code))]
    pub fn mark_novel_sources<'a>(&self, ids: impl Iterator<Item = &'a str>) -> Result<usize> {
        self.transaction(|tx| {
            let mut stmt = tx.prepare("UPDATE novels SET kind = 'novel' WHERE source_id = ?1 AND kind = 'manga'")?;
            let mut changed = 0;
            for id in ids {
                changed += stmt.execute([id])?;
            }
            Ok(changed)
        })
    }

    /// Library titles per source: (source id, "novel" or "manga", titles).
    pub fn library_sources(&self) -> Result<Vec<(String, String, usize)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT source_id, kind, COUNT(*) FROM novels WHERE favorite = 1 GROUP BY source_id, kind")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? as usize)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // ---- novels ------------------------------------------------------------------------

    /// Finds or creates the local row for a novel seen in a source listing; refreshes its
    /// title/cover while it isn't in the library (library entries keep their stored data).
    pub fn upsert_listed_novel(&self, source_id: &str, url: &str, title: &str, cover: Option<&str>) -> Result<i64> {
        self.upsert_listed(source_id, url, title, cover, "novel")
    }

    pub fn upsert_listed(&self, source_id: &str, url: &str, title: &str, cover: Option<&str>, kind: &str) -> Result<i64> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO novels (source_id, url, title, cover, kind) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(source_id, url) DO UPDATE SET
               title = CASE WHEN favorite = 0 THEN excluded.title ELSE title END,
               cover = CASE WHEN favorite = 0 AND excluded.cover IS NOT NULL THEN excluded.cover ELSE cover END",
            params![source_id, url, title, cover, kind],
        )?;
        Ok(conn.query_row(
            "SELECT id FROM novels WHERE source_id = ?1 AND url = ?2",
            params![source_id, url],
            |r| r.get(0),
        )?)
    }

    /// `upsert_listed` and `favorites_among` for a whole page of source results, in one
    /// transaction with cached statements (one disk sync per page instead of one per title, and the
    /// lock taken once: global search saves pages from several sources at the same time). A
    /// `Some` memo is stored on the row. Returns each item's (id, in library), in order.
    pub fn upsert_listed_page(&self, source_id: &str, kind: &str, items: &[ListedItem<'_>]) -> Result<Vec<(i64, bool)>> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let mut out = Vec::with_capacity(items.len());
        {
            let mut fav = tx.prepare_cached("SELECT 1 FROM novels WHERE source_id = ?1 AND url = ?2 AND favorite = 1")?;
            let favorites: Vec<bool> = items.iter().map(|it| fav.exists(params![source_id, it.url])).collect::<rusqlite::Result<_>>()?;
            let mut upsert = tx.prepare_cached(
                "INSERT INTO novels (source_id, url, title, cover, kind) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(source_id, url) DO UPDATE SET
                   title = CASE WHEN favorite = 0 THEN excluded.title ELSE title END,
                   cover = CASE WHEN favorite = 0 AND excluded.cover IS NOT NULL THEN excluded.cover ELSE cover END",
            )?;
            let mut id_of = tx.prepare_cached("SELECT id FROM novels WHERE source_id = ?1 AND url = ?2")?;
            let mut set_memo = tx.prepare_cached("UPDATE novels SET memo = ?2 WHERE id = ?1")?;
            for (it, favorite) in items.iter().zip(favorites) {
                upsert.execute(params![source_id, it.url, it.title, it.cover, kind])?;
                let id: i64 = id_of.query_row(params![source_id, it.url], |r| r.get(0))?;
                if let Some(memo) = &it.memo {
                    set_memo.execute(params![id, memo])?;
                }
                out.push((id, favorite));
            }
        }
        tx.commit()?;
        Ok(out)
    }

    pub fn novel(&self, id: i64) -> Result<Novel> {
        let conn = self.conn();
        conn.query_row(&format!("SELECT {NOVEL_COLS} FROM novels n WHERE n.id = ?1"), [id], |r| novel_from(r, 0))
            .with_context(|| format!("novel {id} not found"))
    }

    /// The user's own title / cover / notes for a title (None = the source's).
    pub fn novel_custom(&self, id: i64) -> Result<NovelCustom> {
        Ok(self.conn().query_row(
            "SELECT custom_title, custom_cover, notes, title FROM novels WHERE id = ?1",
            [id],
            |r| Ok(NovelCustom { title: r.get(0)?, cover: r.get(1)?, notes: r.get(2)?, source_title: r.get(3)? }),
        )?)
    }

    /// Edit: a blank title or notes clears it (back to the source's title / no notes).
    /// "novel" or "manga".
    pub fn novel_kind(&self, id: i64) -> Result<Option<String>> {
        Ok(self.conn().query_row("SELECT kind FROM novels WHERE id = ?1", [id], |r| r.get(0)).optional()?)
    }

    pub fn set_novel_custom(&self, id: i64, title: Option<&str>, notes: Option<&str>) -> Result<()> {
        let blank = |v: Option<&str>| v.map(str::trim).filter(|v| !v.is_empty()).map(str::to_string);
        self.conn().execute(
            "UPDATE novels SET custom_title = ?2, notes = ?3 WHERE id = ?1",
            params![id, blank(title), blank(notes)],
        )?;
        Ok(())
    }

    /// Sets (Some) or clears (None) the custom cover; returns the one it replaced.
    pub fn set_novel_cover(&self, id: i64, cover: Option<&str>) -> Result<Option<String>> {
        let conn = self.conn();
        let old: Option<String> = conn.query_row("SELECT custom_cover FROM novels WHERE id = ?1", [id], |r| r.get(0))?;
        conn.execute("UPDATE novels SET custom_cover = ?2 WHERE id = ?1", params![id, cover])?;
        Ok(old)
    }

    /// Favorite flags for a page of source results, keyed by url.
    pub fn favorites_among(&self, source_id: &str, urls: &[String]) -> Result<Vec<String>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached("SELECT 1 FROM novels WHERE source_id = ?1 AND url = ?2 AND favorite = 1")?;
        let mut out = Vec::new();
        for u in urls {
            if stmt.exists(params![source_id, u])? {
                out.push(u.clone());
            }
        }
        Ok(out)
    }

    pub fn apply_details(&self, id: i64, d: &NovelDetails) -> Result<()> {
        let genres = d.genres.as_ref().map(|g| serde_json::to_string(g).unwrap_or_else(|_| "[]".into()));
        self.conn().execute(
            "UPDATE novels SET
               title = COALESCE(NULLIF(?2, ''), title),
               cover = COALESCE(NULLIF(?3, ''), cover),
               author = COALESCE(?4, author),
               description = COALESCE(?5, description),
               genres = COALESCE(?6, genres),
               status = COALESCE(?7, status),
               initialized = 1,
               last_update = ?8
             WHERE id = ?1",
            params![id, d.title, d.cover, d.author, d.description, genres, d.status, now_ms()],
        )?;
        Ok(())
    }

    /// A manga's extension memo (JSON object text, `{}` when none).
    pub fn novel_memo(&self, id: i64) -> Result<String> {
        Ok(self.conn().query_row("SELECT memo FROM novels WHERE id = ?1", [id], |r| r.get(0))?)
    }

    pub fn set_novel_memo(&self, id: i64, memo: &str) -> Result<()> {
        self.conn().execute("UPDATE novels SET memo = ?2 WHERE id = ?1", params![id, memo])?;
        Ok(())
    }

    // ---- download paths (relative to the downloads folder; see downloads.rs) -------------

    pub fn download_path(&self, chapter_id: i64) -> Result<Option<String>> {
        Ok(self
            .conn()
            .query_row("SELECT download_path FROM chapters WHERE id = ?1", [chapter_id], |r| r.get(0))
            .optional()?
            .flatten())
    }

    pub fn set_download_path(&self, chapter_id: i64, path: Option<&str>) -> Result<()> {
        self.conn().execute("UPDATE chapters SET download_path = ?2 WHERE id = ?1", params![chapter_id, path])?;
        Ok(())
    }

    /// (chapter id, path) of a novel's downloaded chapters.
    pub fn download_paths(&self, novel_id: i64) -> Result<Vec<(i64, String)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached("SELECT id, download_path FROM chapters WHERE novel_id = ?1 AND download_path IS NOT NULL")?;
        let rows = stmt.query_map([novel_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// (chapter id, path) of every chapter marked downloaded.
    pub fn all_download_paths(&self) -> Result<Vec<(i64, String)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT id, download_path FROM chapters WHERE download_path IS NOT NULL")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// (id, title, favorite) of every title, for matching download folders to titles.
    pub fn novel_titles(&self) -> Result<Vec<(i64, String, bool)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT id, title, favorite FROM novels")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The folder a novel's downloads already use, if any.
    pub fn novel_download_folder(&self, novel_id: i64) -> Result<Option<String>> {
        Ok(self.download_paths(novel_id)?.into_iter().find_map(|(_, p)| p.split_once('/').map(|(f, _)| f.to_string())))
    }

    /// The novel whose downloads use `folder`, if any.
    pub fn download_folder_owner(&self, folder: &str) -> Result<Option<i64>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT novel_id FROM chapters WHERE substr(download_path, 1, length(?1) + 1) = ?1 || '/' LIMIT 1",
                [folder],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// The chapter saved at exactly `path`, if any.
    pub fn download_path_owner(&self, path: &str) -> Result<Option<i64>> {
        Ok(self.conn().query_row("SELECT id FROM chapters WHERE download_path = ?1 LIMIT 1", [path], |r| r.get(0)).optional()?)
    }

    pub fn chapter_memo(&self, id: i64) -> Result<String> {
        Ok(self.conn().query_row("SELECT memo FROM chapters WHERE id = ?1", [id], |r| r.get(0))?)
    }

    pub fn set_favorite(&self, id: i64, favorite: bool) -> Result<()> {
        self.conn().execute(
            "UPDATE novels SET favorite = ?2,
               date_added = CASE WHEN ?2 = 1 AND favorite = 0 THEN ?3 ELSE date_added END
             WHERE id = ?1",
            params![id, favorite, now_ms()],
        )?;
        Ok(())
    }

    // ---- chapters ----------------------------------------------------------------------

    pub fn chapters(&self, novel_id: i64) -> Result<Vec<Chapter>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT {CHAPTER_COLS} FROM chapters c WHERE c.novel_id = ?1 ORDER BY c.source_order"
        ))?;
        let rows = stmt.query_map([novel_id], |r| chapter_from(r, 0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn chapter(&self, id: i64) -> Result<Chapter> {
        let conn = self.conn();
        conn.query_row(&format!("SELECT {CHAPTER_COLS} FROM chapters c WHERE c.id = ?1"), [id], |r| chapter_from(r, 0))
            .with_context(|| format!("chapter {id} not found"))
    }

    /// Syncs a freshly fetched chapter list (natural order). Keeps read/bookmark/progress of
    /// chapters that still exist, removes chapters the source dropped, and stamps new ones
    /// with `date_fetch` (what the Updates screen lists). Returns how many were new.
    pub fn sync_chapters(&self, novel_id: i64, fetched: &[ChapterItem]) -> Result<usize> {
        self.sync_chapters_at(novel_id, 0, fetched, false)
    }

    /// A title's very first chapter list, maybe after the start of it was saved already: nothing in
    /// it is news for the Updates tab.
    pub fn sync_first_chapters(&self, novel_id: i64, fetched: &[ChapterItem]) -> Result<usize> {
        self.sync_chapters_at(novel_id, 0, fetched, true)
    }

    /// Adds the end of a chapter list (everything from position `start` on) to the chapters the
    /// title has. Only when it fits: it has to repeat the known chapters from `start` on, in the
    /// same order. Otherwise (chapters removed, moved or renumbered) nothing changes and it returns
    /// None: the whole list is needed.
    pub fn append_chapters(&self, novel_id: i64, start: usize, tail: &[ChapterItem]) -> Result<Option<usize>> {
        let known = self.chapter_urls(novel_id)?;
        let fits = start < known.len()
            && tail.len() >= known.len() - start
            && known[start..].iter().zip(tail).all(|(url, c)| *url == c.url);
        if !fits {
            return Ok(None);
        }
        self.sync_chapters_at(novel_id, start, tail, false).map(Some)
    }

    /// A title's chapter URLs in the source's order.
    fn chapter_urls(&self, novel_id: i64) -> Result<Vec<String>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached("SELECT url FROM chapters WHERE novel_id = ?1 ORDER BY source_order, id")?;
        let rows = stmt.query_map([novel_id], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn chapter_count(&self, novel_id: i64) -> Result<usize> {
        Ok(self.conn().query_row("SELECT COUNT(*) FROM chapters WHERE novel_id = ?1", [novel_id], |r| r.get::<_, i64>(0))? as usize)
    }

    /// `fetched` starts at position `start` of the list; chapters are only removed when it's the
    /// whole list (`start` 0).
    fn sync_chapters_at(&self, novel_id: i64, start: usize, fetched: &[ChapterItem], first: bool) -> Result<usize> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let had_any: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM chapters WHERE novel_id = ?1)", [novel_id], |r| r.get(0))?;
        // A source that suddenly lists nothing has failed (an error page, a changed layout):
        // deleting every chapter would take the read marks, positions and history with it.
        if fetched.is_empty() && had_any {
            anyhow::bail!("the source returned no chapters, so the ones you have were kept");
        }
        let had_any = had_any && !first;
        let now = now_ms();
        let mut new_count = 0;
        {
            let mut exists = tx.prepare_cached("SELECT 1 FROM chapters WHERE novel_id = ?1 AND url = ?2")?;
            let mut upsert = tx.prepare_cached(
                "INSERT INTO chapters (novel_id, url, name, chapter_number, date_upload, source_order, locked, date_fetch, memo, scanlator)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, COALESCE(?9, '{}'), ?10)
                 ON CONFLICT(novel_id, url) DO UPDATE SET
                   name = excluded.name, chapter_number = excluded.chapter_number,
                   date_upload = excluded.date_upload, source_order = excluded.source_order,
                   locked = excluded.locked, memo = COALESCE(?9, memo), scanlator = excluded.scanlator",
            )?;
            for (i, c) in fetched.iter().enumerate() {
                let is_new = !exists.exists(params![novel_id, c.url])?;
                // On the very first fetch nothing is "new" to the user — don't flood Updates.
                let fetch_time = if is_new && had_any { now } else { 0 };
                if is_new && had_any {
                    new_count += 1;
                }
                upsert.execute(params![
                    novel_id, c.url, c.name, c.chapter_number, c.date_upload, (start + i) as i64, c.locked, fetch_time, c.memo, c.scanlator
                ])?;
            }
        }
        // Drop chapters no longer listed by the source.
        if start == 0 {
            let urls: Vec<&str> = fetched.iter().map(|c| c.url.as_str()).collect();
            let json = serde_json::to_string(&urls)?;
            tx.execute(
                "DELETE FROM chapters WHERE novel_id = ?1 AND url NOT IN (SELECT value FROM json_each(?2))",
                params![novel_id, json],
            )?;
        }
        tx.commit()?;
        Ok(new_count)
    }

    /// Chapters of a title first seen at or after `since` (ms), oldest first, skipping locked
    /// (paid) ones: what "Download new chapters" fetches after a library update.
    pub fn new_chapters_since(&self, novel_id: i64, since: i64) -> Result<Vec<(i64, String)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(
            "SELECT id, name FROM chapters WHERE novel_id = ?1 AND date_fetch >= ?2 AND locked = 0 ORDER BY source_order DESC",
        )?;
        let rows = stmt.query_map(params![novel_id, since], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_read(&self, ids: &[i64], read: bool) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare_cached(
                "UPDATE chapters SET read = ?2, last_paragraph = CASE WHEN ?2 = 0 THEN 0 ELSE last_paragraph END,
                   progress = CASE WHEN ?2 = 1 THEN 100 ELSE 0 END WHERE id = ?1",
            )?;
            for id in ids {
                stmt.execute(params![id, read])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn set_bookmark(&self, ids: &[i64], bookmark: bool) -> Result<()> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached("UPDATE chapters SET bookmark = ?2 WHERE id = ?1")?;
        for id in ids {
            stmt.execute(params![id, bookmark])?;
        }
        Ok(())
    }

    /// Saves the reader position. `mark_read` only ever sets read (never clears it), matching
    /// Android: reaching the end marks read; scrolling back doesn't unmark.
    /// Returns true when this save marked the chapter read (it wasn't before).
    pub fn save_progress(&self, chapter_id: i64, paragraph: i64, percent: i64, mark_read: bool) -> Result<bool> {
        let conn = self.conn();
        let was_read: bool = conn
            .query_row("SELECT read FROM chapters WHERE id = ?1", params![chapter_id], |r| r.get(0))
            .optional()?
            .unwrap_or(false);
        conn.execute(
            "UPDATE chapters SET last_paragraph = ?2, progress = ?3,
               read = CASE WHEN ?4 = 1 THEN 1 ELSE read END WHERE id = ?1",
            params![chapter_id, paragraph, percent.clamp(0, 100), mark_read],
        )?;
        conn.execute(
            "INSERT INTO history (chapter_id, last_read) VALUES (?1, ?2)
             ON CONFLICT(chapter_id) DO UPDATE SET last_read = excluded.last_read",
            params![chapter_id, now_ms()],
        )?;
        Ok(mark_read && !was_read)
    }

    // ---- library -----------------------------------------------------------------------

    pub fn library(&self) -> Result<Vec<LibraryItem>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT {NOVEL_COLS},
               (SELECT COUNT(*) FROM chapters c WHERE c.novel_id = n.id AND c.read = 0),
               (SELECT COUNT(*) FROM chapters c WHERE c.novel_id = n.id),
               COALESCE((SELECT MAX(h.last_read) FROM history h JOIN chapters c ON c.id = h.chapter_id
                         WHERE c.novel_id = n.id), 0),
               COALESCE((SELECT json_group_array(category_id) FROM novel_categories nc WHERE nc.novel_id = n.id), '[]'),
               (SELECT COUNT(*) FROM chapters c WHERE c.novel_id = n.id AND c.download_path IS NOT NULL),
               COALESCE((SELECT MAX(c.date_upload) FROM chapters c WHERE c.novel_id = n.id), 0),
               COALESCE((SELECT MAX(c.date_fetch) FROM chapters c WHERE c.novel_id = n.id), 0),
               (SELECT COUNT(*) FROM chapters c WHERE c.novel_id = n.id AND c.bookmark = 1)
             FROM novels n WHERE n.favorite = 1"
        ))?;
        let rows = stmt.query_map([], |r| {
            let cats: String = r.get(17)?;
            Ok(LibraryItem {
                novel: novel_from(r, 0)?,
                unread: r.get(14)?,
                total: r.get(15)?,
                last_read: r.get(16)?,
                category_ids: serde_json::from_str(&cats).unwrap_or_default(),
                downloaded: r.get(18)?,
                latest_upload: r.get(19)?,
                latest_fetch: r.get(20)?,
                bookmarked: r.get(21)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn categories(&self) -> Result<Vec<Category>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached("SELECT id, name, sort FROM categories ORDER BY sort, id")?;
        let rows = stmt.query_map([], |r| Ok(Category { id: r.get(0)?, name: r.get(1)?, sort: r.get(2)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn create_category(&self, name: &str) -> Result<Category> {
        let conn = self.conn();
        let sort: i64 = conn.query_row("SELECT COALESCE(MAX(sort), -1) + 1 FROM categories", [], |r| r.get(0))?;
        conn.execute("INSERT INTO categories (name, sort) VALUES (?1, ?2)", params![name, sort])?;
        Ok(Category { id: conn.last_insert_rowid(), name: name.to_string(), sort })
    }

    pub fn rename_category(&self, id: i64, name: &str) -> Result<()> {
        self.conn().execute("UPDATE categories SET name = ?2 WHERE id = ?1", params![id, name])?;
        Ok(())
    }

    pub fn delete_category(&self, id: i64) -> Result<()> {
        self.conn().execute("DELETE FROM categories WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn reorder_categories(&self, ids: &[i64]) -> Result<()> {
        let conn = self.conn();
        for (i, id) in ids.iter().enumerate() {
            conn.execute("UPDATE categories SET sort = ?2 WHERE id = ?1", params![id, i as i64])?;
        }
        Ok(())
    }

    pub fn set_novel_categories(&self, novel_id: i64, category_ids: &[i64]) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM novel_categories WHERE novel_id = ?1", [novel_id])?;
        for c in category_ids {
            tx.execute("INSERT OR IGNORE INTO novel_categories (novel_id, category_id) VALUES (?1, ?2)", params![novel_id, c])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn novel_categories(&self, novel_id: i64) -> Result<Vec<i64>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached("SELECT category_id FROM novel_categories WHERE novel_id = ?1")?;
        let rows = stmt.query_map([novel_id], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // ---- history / updates -------------------------------------------------------------

    pub fn history(&self, limit: i64) -> Result<Vec<HistoryItem>> {
        let conn = self.conn();
        // One row per novel: its most recently read chapter (like Mihon's History).
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT {CHAPTER_COLS}, COALESCE(n.custom_title, n.title), COALESCE(n.custom_cover, n.cover), h.last_read, n.kind, n.source_id
             FROM history h
             JOIN chapters c ON c.id = h.chapter_id
             JOIN novels n ON n.id = c.novel_id
             WHERE h.last_read = (SELECT MAX(h2.last_read) FROM history h2 JOIN chapters c2 ON c2.id = h2.chapter_id
                                  WHERE c2.novel_id = c.novel_id)
             ORDER BY h.last_read DESC LIMIT ?1"
        ))?;
        let rows = stmt.query_map([limit], |r| {
            Ok(HistoryItem {
                chapter: chapter_from(r, 0)?,
                novel_title: r.get(CHAPTER_N)?,
                novel_cover: r.get(CHAPTER_N + 1)?,
                last_read: r.get(CHAPTER_N + 2)?,
                kind: r.get(CHAPTER_N + 3)?,
                source_id: r.get(CHAPTER_N + 4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The novel's most recently opened chapter (from history), if any.
    pub fn last_read_chapter(&self, novel_id: i64) -> Result<Option<i64>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT h.chapter_id FROM history h JOIN chapters c ON c.id = h.chapter_id
                 WHERE c.novel_id = ?1 ORDER BY h.last_read DESC LIMIT 1",
                [novel_id],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// More -> Clear database: forgets titles that aren't in the library (rows left from
    /// browsing), except ones with downloaded chapters and, with `keep_read`, ones you've read.
    /// Returns how many were removed.
    pub fn clear_unlisted(&self, keep_read: bool) -> Result<usize> {
        let conn = self.conn();
        let n = conn.execute(
            "DELETE FROM novels WHERE favorite = 0
               AND id NOT IN (SELECT novel_id FROM chapters WHERE download_path IS NOT NULL)
               AND (?1 = 0 OR id NOT IN (
                 SELECT c.novel_id FROM chapters c LEFT JOIN history h ON h.chapter_id = c.id
                 WHERE c.read = 1 OR h.chapter_id IS NOT NULL))",
            params![keep_read],
        )?;
        Ok(n)
    }

    /// Last read time per chapter of one title.
    pub fn history_of(&self, novel_id: i64) -> Result<std::collections::HashMap<i64, i64>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(
            "SELECT h.chapter_id, h.last_read FROM history h JOIN chapters c ON c.id = h.chapter_id WHERE c.novel_id = ?1",
        )?;
        let rows = stmt.query_map([novel_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn remove_history(&self, novel_id: i64) -> Result<()> {
        self.conn().execute(
            "DELETE FROM history WHERE chapter_id IN (SELECT id FROM chapters WHERE novel_id = ?1)",
            [novel_id],
        )?;
        Ok(())
    }

    pub fn clear_history(&self) -> Result<()> {
        self.conn().execute("DELETE FROM history", [])?;
        Ok(())
    }

    /// Adds screen time to a local day. Seconds are capped per call so a bad clock can't inflate it.
    pub fn add_usage(&self, day: &str, novel_s: i64, manga_s: i64, other_s: i64) -> Result<()> {
        let c = |s: i64| s.clamp(0, 600);
        self.conn().execute(
            "INSERT INTO usage (day, novel_s, manga_s, other_s) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(day) DO UPDATE SET novel_s = novel_s + excluded.novel_s,
               manga_s = manga_s + excluded.manga_s, other_s = other_s + excluded.other_s",
            params![day, c(novel_s), c(manga_s), c(other_s)],
        )?;
        Ok(())
    }

    /// Screen time per day from `since_day` on, plus all-time totals and the first tracked day.
    pub fn usage(&self, since_day: &str) -> Result<Usage> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached("SELECT day, novel_s, manga_s, other_s FROM usage WHERE day >= ?1 ORDER BY day")?;
        let days = stmt
            .query_map([since_day], |r| Ok(UsageDay { day: r.get(0)?, novel: r.get(1)?, manga: r.get(2)?, other: r.get(3)? }))?
            .collect::<rusqlite::Result<_>>()?;
        let (total, first): (i64, Option<String>) = conn.query_row(
            "SELECT COALESCE(SUM(novel_s + manga_s + other_s), 0), MIN(day) FROM usage",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(Usage { days, total, first_day: first })
    }

    /// Library statistics for More. "Library" means favorited titles. `since_ms` bounds the
    /// reading-activity timestamps (history keeps one row per chapter: its last read time).
    pub fn stats(&self, since_ms: i64) -> Result<Stats> {
        let conn = self.conn();
        let one = |sql: &str| -> Result<i64> { Ok(conn.query_row(sql, [], |r| r.get(0))?) };
        let lib = "FROM chapters c JOIN novels n ON n.id = c.novel_id WHERE n.favorite = 1";
        let mut s = Stats {
            novels: one("SELECT COUNT(*) FROM novels WHERE favorite = 1 AND kind = 'novel'")?,
            manga: one("SELECT COUNT(*) FROM novels WHERE favorite = 1 AND kind = 'manga'")?,
            chapters_read: one(&format!("SELECT COUNT(*) {lib} AND c.read = 1"))?,
            unread: one(&format!("SELECT COUNT(*) {lib} AND c.read = 0"))?,
            downloaded: one("SELECT COUNT(*) FROM chapters WHERE download_path IS NOT NULL")?,
            bookmarked: one(&format!("SELECT COUNT(*) {lib} AND c.bookmark = 1"))?,
            // titles with chapters and none left unread
            finished: one(
                "SELECT COUNT(*) FROM novels n WHERE n.favorite = 1
                   AND EXISTS (SELECT 1 FROM chapters c WHERE c.novel_id = n.id)
                   AND NOT EXISTS (SELECT 1 FROM chapters c WHERE c.novel_id = n.id AND c.read = 0)",
            )?,
            activity: Vec::new(),
            top_titles: Vec::new(),
            top_sources: Vec::new(),
            top_genres: Vec::new(),
        };
        let mut stmt = conn.prepare_cached("SELECT last_read FROM history WHERE last_read >= ?1")?;
        s.activity = stmt.query_map([since_ms], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        let mut stmt = conn.prepare_cached(
            "SELECT n.id, COALESCE(n.custom_title, n.title), COALESCE(n.custom_cover, n.cover), n.kind, COUNT(*) FROM chapters c JOIN novels n ON n.id = c.novel_id
             WHERE n.favorite = 1 AND c.read = 1 GROUP BY n.id ORDER BY COUNT(*) DESC, n.title LIMIT 5",
        )?;
        s.top_titles = stmt
            .query_map([], |r| Ok(TopTitle { id: r.get(0)?, title: r.get(1)?, cover: r.get(2)?, kind: r.get(3)?, read: r.get(4)? }))?
            .collect::<rusqlite::Result<_>>()?;
        let mut stmt = conn.prepare_cached(
            "SELECT source_id, kind, COUNT(*) FROM novels WHERE favorite = 1 GROUP BY source_id ORDER BY COUNT(*) DESC LIMIT 5",
        )?;
        s.top_sources = stmt
            .query_map([], |r| Ok(TopSource { source_id: r.get(0)?, kind: r.get(1)?, titles: r.get(2)? }))?
            .collect::<rusqlite::Result<_>>()?;
        // genres are a JSON array per title; tally them case-insensitively, keep the first spelling
        let mut tally: std::collections::HashMap<String, (String, i64)> = std::collections::HashMap::new();
        let mut stmt = conn.prepare_cached("SELECT genres FROM novels WHERE favorite = 1")?;
        for g in stmt.query_map([], |r| r.get::<_, String>(0))? {
            let list: Vec<String> = serde_json::from_str(&g?).unwrap_or_default();
            for name in list {
                let name = name.trim().to_string();
                if name.is_empty() {
                    continue;
                }
                tally.entry(name.to_lowercase()).or_insert((name, 0)).1 += 1;
            }
        }
        let mut genres: Vec<TopGenre> = tally.into_values().map(|(name, titles)| TopGenre { name, titles }).collect();
        genres.sort_by(|a, b| b.titles.cmp(&a.titles).then_with(|| a.name.cmp(&b.name)));
        genres.truncate(6);
        s.top_genres = genres;
        Ok(s)
    }

    /// Unread chapters on the Updates screen (library titles' chapters found by updates): the
    /// Updates tab's badge.
    pub fn updates_unread(&self) -> Result<i64> {
        Ok(self.conn().query_row(
            "SELECT COUNT(*) FROM chapters c JOIN novels n ON n.id = c.novel_id
             WHERE n.favorite = 1 AND c.date_fetch > 0 AND c.read = 0",
            [],
            |r| r.get(0),
        )?)
    }

    pub fn updates(&self, limit: i64) -> Result<Vec<UpdateItem>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT {CHAPTER_COLS}, COALESCE(n.custom_title, n.title), COALESCE(n.custom_cover, n.cover), n.kind, n.source_id, c.download_path IS NOT NULL
             FROM chapters c JOIN novels n ON n.id = c.novel_id
             WHERE n.favorite = 1 AND c.date_fetch > 0
             ORDER BY c.date_fetch DESC, c.source_order DESC LIMIT ?1"
        ))?;
        let rows = stmt.query_map([limit], |r| {
            Ok(UpdateItem {
                chapter: chapter_from(r, 0)?,
                novel_title: r.get(CHAPTER_N)?,
                novel_cover: r.get(CHAPTER_N + 1)?,
                kind: r.get(CHAPTER_N + 2)?,
                source_id: r.get(CHAPTER_N + 3)?,
                downloaded: r.get(CHAPTER_N + 4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Each library title's chapters as (upload, fetch) dates in ms, for release schedules
    /// (src/schedule.rs). Only `id` when given.
    pub fn release_dates(&self, id: Option<i64>) -> Result<std::collections::HashMap<i64, Vec<(i64, i64)>>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(
            "SELECT c.novel_id, c.date_upload, c.date_fetch FROM chapters c JOIN novels n ON n.id = c.novel_id
             WHERE (?1 IS NULL AND n.favorite = 1) OR n.id = ?1",
        )?;
        let mut out: std::collections::HashMap<i64, Vec<(i64, i64)>> = std::collections::HashMap::new();
        let rows = stmt.query_map([id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)))?;
        for row in rows {
            let (n, up, fetch) = row?;
            out.entry(n).or_default().push((up, fetch));
        }
        Ok(out)
    }

    /// The home-screen widget's titles: library titles with unread chapters found by updates since
    /// `since_ms`, the most recently updated first.
    pub fn widget_entries(&self, since_ms: i64, limit: i64) -> Result<Vec<crate::widget::Entry>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(
            "SELECT n.id, COALESCE(n.custom_title, n.title), COALESCE(n.custom_cover, n.cover), n.kind, n.source_id
             FROM chapters c JOIN novels n ON n.id = c.novel_id
             WHERE n.favorite = 1 AND c.date_fetch > ?1 AND c.read = 0
             GROUP BY n.id ORDER BY MAX(c.date_fetch) DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![since_ms, limit], |r| {
            Ok(crate::widget::Entry { id: r.get(0)?, title: r.get(1)?, cover: r.get(2)?, kind: r.get(3)?, source_id: r.get(4)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // ---- settings ----------------------------------------------------------------------

    pub fn settings(&self) -> Result<serde_json::Map<String, serde_json::Value>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached("SELECT key, value FROM settings")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut map = serde_json::Map::new();
        for row in rows {
            let (k, v) = row?;
            map.insert(k, serde_json::from_str(&v).unwrap_or(serde_json::Value::Null));
        }
        Ok(map)
    }

    pub fn set_setting(&self, key: &str, value: &serde_json::Value) -> Result<()> {
        self.conn().execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value.to_string()],
        )?;
        Ok(())
    }

    pub fn novel_by_source_url(&self, source_id: &str, url: &str) -> Result<Option<i64>> {
        Ok(self
            .conn()
            .query_row("SELECT id FROM novels WHERE source_id = ?1 AND url = ?2", params![source_id, url], |r| r.get(0))
            .optional()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ch(url: &str) -> ChapterItem {
        ChapterItem { name: url.into(), url: url.into(), chapter_number: -1.0, date_upload: 0, locked: false, memo: None, scanlator: None }
    }

    #[test]
    fn listed_page_saves_in_one_go_like_one_by_one() {
        let dir = std::env::temp_dir().join(format!("kizuna-test-listed-{}.db", now_ms()));
        let db = Db::open(&dir).unwrap();
        let kept = db.upsert_listed("9", "/b", "Library Title", Some("http://c/b.jpg"), "manga").unwrap();
        db.set_favorite(kept, true).unwrap();
        let items = [
            ListedItem { url: "/a", title: "A", cover: Some("http://c/a.jpg"), memo: Some(r#"{"k":1}"#.into()) },
            ListedItem { url: "/b", title: "B renamed", cover: Some("http://c/b2.jpg"), memo: None },
        ];
        let saved = db.upsert_listed_page("9", "manga", &items).unwrap();
        assert_eq!(saved.len(), 2);
        assert!(!saved[0].1);
        assert_eq!(saved[1], (kept, true));
        let a = db.novel(saved[0].0).unwrap();
        assert_eq!((a.title.as_str(), a.cover.as_deref(), a.kind.as_str()), ("A", Some("http://c/a.jpg"), "manga"));
        assert_eq!(db.novel_memo(saved[0].0).unwrap(), r#"{"k":1}"#);
        // A library title keeps its stored title and cover.
        let b = db.novel(kept).unwrap();
        assert_eq!((b.title.as_str(), b.cover.as_deref()), ("Library Title", Some("http://c/b.jpg")));
        // Same ids the second time.
        assert_eq!(db.upsert_listed_page("9", "manga", &items).unwrap(), saved);
        let _ = std::fs::remove_file(&dir);
    }

    #[test]
    fn novel_sources_taken_for_manga_are_refiled() {
        let dir = std::env::temp_dir().join(format!("kizuna-test-refile-{}.db", now_ms()));
        let db = Db::open(&dir).unwrap();
        for (source, url) in [("7", "/n"), ("8", "/m")] {
            let id = db.upsert_listed(source, url, "T", None, "manga").unwrap();
            db.set_favorite(id, true).unwrap();
        }
        assert_eq!(db.mark_novel_sources(["7", "99"].into_iter()).unwrap(), 1);
        assert_eq!(db.mark_novel_sources(["7", "99"].into_iter()).unwrap(), 0);
        let mut kinds: Vec<_> = db.library_sources().unwrap().into_iter().map(|(s, k, _)| (s, k)).collect();
        kinds.sort();
        assert_eq!(kinds, [("7".to_string(), "novel".to_string()), ("8".to_string(), "manga".to_string())]);
        drop(db);
        let _ = std::fs::remove_file(dir);
    }

    #[test]
    fn custom_title_and_cover_win_and_reset() {
        let dir = std::env::temp_dir().join(format!("kizuna-test-custom-{}.db", now_ms()));
        let db = Db::open(&dir).unwrap();
        let id = db.upsert_listed("9", "/m", "Source Title", Some("http://c/1.jpg"), "manga").unwrap();
        db.set_novel_custom(id, Some("  My Title "), Some("great so far")).unwrap();
        db.set_novel_cover(id, Some("kizuna-cover:1.png")).unwrap();
        let n = db.novel(id).unwrap();
        assert_eq!(n.title, "My Title");
        assert_eq!(n.cover.as_deref(), Some("kizuna-cover:1.png"));
        let c = db.novel_custom(id).unwrap();
        assert_eq!((c.notes.as_deref(), c.source_title.as_str()), (Some("great so far"), "Source Title"));
        // A source refresh changes the stored title, not what's shown.
        db.apply_details(id, &NovelDetails { title: Some("Renamed At Source".into()), ..Default::default() }).unwrap();
        assert_eq!(db.novel(id).unwrap().title, "My Title");
        // Blank = back to the source's; reset cover returns the old one for deletion.
        db.set_novel_custom(id, Some(" "), None).unwrap();
        assert_eq!(db.set_novel_cover(id, None).unwrap().as_deref(), Some("kizuna-cover:1.png"));
        let n = db.novel(id).unwrap();
        assert_eq!((n.title.as_str(), n.cover.as_deref()), ("Renamed At Source", Some("http://c/1.jpg")));
        drop(db);
        let _ = std::fs::remove_file(dir);
    }

    #[test]
    fn widget_lists_recently_updated_unread_library_titles() {
        let dir = std::env::temp_dir().join(format!("kizuna-test-widget-{}.db", now_ms()));
        let db = Db::open(&dir).unwrap();
        let old = db.upsert_listed("9", "/old", "Old", None, "manga").unwrap();
        let new = db.upsert_listed("9", "/new", "New", Some("http://c/n.jpg"), "manga").unwrap();
        let read = db.upsert_listed("9", "/read", "All read", None, "manga").unwrap();
        let browsed = db.upsert_listed("9", "/b", "Not in library", None, "manga").unwrap();
        for id in [old, new, read, browsed] {
            db.sync_chapters(id, &[ch(&format!("{id}-1")), ch(&format!("{id}-2"))]).unwrap();
        }
        for id in [old, new, read] {
            db.set_favorite(id, true).unwrap();
        }
        let fetched = |id: i64, at: i64| db.conn().execute("UPDATE chapters SET date_fetch = ?2 WHERE novel_id = ?1", params![id, at]).unwrap();
        fetched(old, 1_000);
        fetched(new, 5_000);
        fetched(read, 6_000);
        fetched(browsed, 7_000);
        db.conn().execute("UPDATE chapters SET read = 1 WHERE novel_id = ?1", [read]).unwrap();
        let ids = |since| db.widget_entries(since, 10).unwrap().iter().map(|e| e.id).collect::<Vec<_>>();
        assert_eq!(ids(0), vec![new, old], "newest first; read and non-library titles left out");
        assert_eq!(ids(2_000), vec![new], "too old");
        assert_eq!(db.widget_entries(0, 10).unwrap()[0].cover.as_deref(), Some("http://c/n.jpg"));
        drop(db);
        let _ = std::fs::remove_file(dir);
    }

    #[test]
    fn memos_are_stored_and_kept() {
        let dir = std::env::temp_dir().join(format!("kizuna-test-memo-{}.db", now_ms()));
        let db = Db::open(&dir).unwrap();
        let id = db.upsert_listed("9", "/m", "M", None, "manga").unwrap();
        assert_eq!(db.novel_memo(id).unwrap(), "{}");
        db.set_novel_memo(id, r#"{"k":1}"#).unwrap();
        assert_eq!(db.novel_memo(id).unwrap(), r#"{"k":1}"#);

        let mut a = ch("a");
        a.memo = Some(r#"{"p":"x"}"#.into());
        db.sync_chapters(id, &[a, ch("b")]).unwrap();
        let chapters = db.chapters(id).unwrap();
        assert_eq!(db.chapter_memo(chapters[0].id).unwrap(), r#"{"p":"x"}"#);
        assert_eq!(db.chapter_memo(chapters[1].id).unwrap(), "{}");
        db.sync_chapters(id, &[ch("a"), ch("b")]).unwrap();
        assert_eq!(db.chapter_memo(chapters[0].id).unwrap(), r#"{"p":"x"}"#, "None keeps the stored memo");
        drop(db);
        let _ = std::fs::remove_file(dir);
    }

    #[test]
    fn stats_count_the_library() {
        let dir = std::env::temp_dir().join(format!("kizuna-test-stats-{}.db", now_ms()));
        let db = Db::open(&dir).unwrap();
        let n = db.upsert_listed_novel("src.a", "/n", "Novel", None).unwrap();
        let m = db.upsert_listed("src.b", "/m", "Manga", None, "manga").unwrap();
        let other = db.upsert_listed_novel("src.a", "/x", "Not in library", None).unwrap();
        db.set_favorite(n, true).unwrap();
        db.set_favorite(m, true).unwrap();
        db.conn().execute("UPDATE novels SET genres = '[\"Fantasy\",\"Action\"]' WHERE id = ?1", [n]).unwrap();
        db.conn().execute("UPDATE novels SET genres = '[\"fantasy\"]' WHERE id = ?1", [m]).unwrap();
        db.sync_chapters(n, &[ch("1"), ch("2"), ch("3")]).unwrap();
        db.sync_chapters(m, &[ch("1")]).unwrap();
        db.sync_chapters(other, &[ch("1")]).unwrap();
        let nc = db.chapters(n).unwrap();
        db.save_progress(nc[0].id, 0, 100, true).unwrap();
        db.save_progress(nc[1].id, 0, 100, true).unwrap();
        db.save_progress(db.chapters(m).unwrap()[0].id, 0, 100, true).unwrap();
        db.save_progress(db.chapters(other).unwrap()[0].id, 0, 100, true).unwrap();
        db.set_bookmark(&[nc[2].id], true).unwrap();

        let s = db.stats(0).unwrap();
        assert_eq!((s.novels, s.manga), (1, 1));
        assert_eq!(s.chapters_read, 3, "the non-library title's read chapter doesn't count");
        assert_eq!(s.unread, 1);
        assert_eq!(s.bookmarked, 1);
        assert_eq!(s.finished, 1, "only the manga has nothing left unread");
        assert_eq!(s.activity.len(), 4, "activity is every chapter read since the start");
        assert_eq!(s.top_titles[0].title, "Novel");
        assert_eq!(s.top_titles[0].read, 2);
        assert_eq!(s.top_genres[0].name, "Fantasy");
        assert_eq!(s.top_genres[0].titles, 2, "genres tally case-insensitively");
        assert!(db.stats(now_ms() + 60_000).unwrap().activity.is_empty());

        db.add_usage("2026-11-27", 60, 0, 30).unwrap();
        db.add_usage("2026-11-28", 0, 120, 10).unwrap();
        db.add_usage("2026-11-28", 30, 0, 99_999).unwrap(); // capped at 600 per call
        let u = db.usage("2026-11-28").unwrap();
        assert_eq!(u.days.len(), 1);
        assert_eq!((u.days[0].novel, u.days[0].manga, u.days[0].other), (30, 120, 610));
        assert_eq!(u.total, 90 + 760);
        assert_eq!(u.first_day.as_deref(), Some("2026-11-27"));
        drop(db);
        let _ = std::fs::remove_file(dir);
    }

    #[test]
    fn save_progress_reports_newly_read() {
        let dir = std::env::temp_dir().join(format!("kizuna-test-np-{}.db", now_ms()));
        let db = Db::open(&dir).unwrap();
        let id = db.upsert_listed_novel("1", "/n", "N", None).unwrap();
        db.sync_chapters(id, &[ch("a")]).unwrap();
        let a = db.chapters(id).unwrap()[0].id;
        assert!(!db.save_progress(a, 1, 10, false).unwrap(), "progress only");
        assert!(db.save_progress(a, 9, 100, true).unwrap(), "just finished");
        assert!(!db.save_progress(a, 3, 30, true).unwrap(), "already read: rereading saves don't count");
        drop(db);
        let _ = std::fs::remove_file(dir);
    }

    #[test]
    fn append_adds_the_end_of_a_list_only_when_it_fits() {
        let dir = std::env::temp_dir().join(format!("kizuna-test-append-{}.db", now_ms()));
        let db = Db::open(&dir).unwrap();
        let id = db.upsert_listed_novel("1", "/n", "N", None).unwrap();
        let urls = |db: &Db| db.chapter_urls(id).unwrap().join("");
        assert_eq!(db.append_chapters(id, 0, &[ch("a")]).unwrap(), None, "nothing to add to");
        db.sync_chapters(id, &[ch("a"), ch("b"), ch("c")]).unwrap();
        let b = db.chapters(id).unwrap()[1].id;
        db.save_progress(b, 5, 40, true).unwrap();

        assert_eq!(db.append_chapters(id, 1, &[ch("b"), ch("c")]).unwrap(), Some(0), "nothing new");
        assert_eq!(db.append_chapters(id, 1, &[ch("b"), ch("c"), ch("d"), ch("e")]).unwrap(), Some(2));
        assert_eq!(urls(&db), "abcde");
        let chapters = db.chapters(id).unwrap();
        assert!(chapters[1].read && chapters[3].date_fetch > 0 && chapters[0].date_fetch == 0);

        // Shifted by a removed chapter, shorter than what's known, reordered, past the end.
        for (start, tail) in [(1, vec![ch("c"), ch("d"), ch("e"), ch("f")]), (3, vec![ch("d")]), (3, vec![ch("e"), ch("d")]), (5, vec![ch("f")]), (3, vec![])] {
            assert_eq!(db.append_chapters(id, start, &tail).unwrap(), None);
            assert_eq!(urls(&db), "abcde", "left alone");
        }
        drop(db);
        let _ = std::fs::remove_file(dir);
    }

    #[test]
    fn sync_keeps_state_and_flags_new() {
        let dir = std::env::temp_dir().join(format!("kizuna-test-{}.db", now_ms()));
        let db = Db::open(&dir).unwrap();
        let id = db.upsert_listed_novel("1", "/n", "N", None).unwrap();

        assert_eq!(db.sync_chapters(id, &[ch("a"), ch("b")]).unwrap(), 0, "first fetch isn't 'new'");
        let a = db.chapters(id).unwrap()[0].id;
        db.save_progress(a, 5, 40, true).unwrap();

        assert_eq!(db.sync_chapters(id, &[ch("a"), ch("b"), ch("c")]).unwrap(), 1);
        let chapters = db.chapters(id).unwrap();
        assert_eq!(chapters.len(), 3);
        assert!(chapters[0].read && chapters[0].last_paragraph == 5);
        assert!(chapters[2].date_fetch > 0 && chapters[0].date_fetch == 0);

        db.sync_chapters(id, &[ch("b"), ch("c")]).unwrap();
        assert_eq!(db.chapters(id).unwrap().len(), 2, "dropped chapter removed");
        assert_eq!(db.history(10).unwrap().len(), 0, "history cascades with the chapter");

        assert!(db.sync_chapters(id, &[]).is_err(), "an empty list is a failed fetch");
        assert_eq!(db.chapters(id).unwrap().len(), 2, "and deletes nothing");
        let _ = std::fs::remove_file(dir);
    }
}
