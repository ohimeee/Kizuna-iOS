//! Sync between devices (phone, desktop, later iPhone), through a small file per device in the
//! user's own Google Drive (decision 2026-12-19). This module is the part that needs no network:
//! what changed and when, the file each device writes, and merging the other devices' files in.
//!
//! What syncs: the library (titles and their categories), categories, read marks, bookmarks, the
//! position in a chapter and history. Not settings, not downloads.
//!
//! How changes are known: triggers (`TRIGGERS`) note every change to those values in the `sync_*`
//! tables, with the time it happened, wherever in the app it was made (also the Android background
//! job's own connection). They're keyed by source + web address, not by this device's row ids, so a
//! title or chapter can be matched on any device, and a value survives its row being deleted.
//!
//! Merging: per value, the newer change wins; on a tie the device keeps its own. So unmarking a
//! chapter or removing a title syncs too. A value for a chapter this device hasn't loaded yet waits
//! in `sync_chapters` and is put on the chapter when its list comes in (trigger `sync_chapter_new`).
//!
//! What was there before sync existed counts as changed at time 1 (`SEED`), so it loses to any real
//! change but is merged in where the other device has nothing.

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

/// Milliseconds since 1970 in SQL. `sync_meta.clock` overrides it (tests).
macro_rules! now_sql {
    () => {
        "(SELECT COALESCE((SELECT v FROM sync_meta WHERE k = 'clock'), CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)))"
    };
}

/// Set while a merge applies the other devices' values: those changes keep the time they came with.
macro_rules! not_quiet {
    () => {
        "NOT EXISTS (SELECT 1 FROM sync_meta WHERE k = 'quiet')"
    };
}

const TABLES: &str = r#"
CREATE TABLE IF NOT EXISTS sync_meta (k TEXT PRIMARY KEY, v);
CREATE TABLE IF NOT EXISTS sync_categories (
    name     TEXT PRIMARY KEY,
    sort     INTEGER NOT NULL DEFAULT 0,
    sort_at  INTEGER NOT NULL DEFAULT 0,
    present  INTEGER NOT NULL DEFAULT 1,
    at       INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS sync_novels (
    source_id   TEXT NOT NULL,
    url         TEXT NOT NULL,
    title       TEXT NOT NULL DEFAULT '',
    cover       TEXT,
    kind        TEXT NOT NULL DEFAULT 'novel',
    favorite    INTEGER NOT NULL DEFAULT 0,
    favorite_at INTEGER NOT NULL DEFAULT 0,
    cats        TEXT NOT NULL DEFAULT '[]',
    cats_at     INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (source_id, url)
);
CREATE TABLE IF NOT EXISTS sync_chapters (
    source_id      TEXT NOT NULL,
    novel_url      TEXT NOT NULL,
    url            TEXT NOT NULL,
    read           INTEGER NOT NULL DEFAULT 0,
    read_at        INTEGER NOT NULL DEFAULT 0,
    bookmark       INTEGER NOT NULL DEFAULT 0,
    bookmark_at    INTEGER NOT NULL DEFAULT 0,
    last_paragraph INTEGER NOT NULL DEFAULT 0,
    progress       INTEGER NOT NULL DEFAULT 0,
    pos_at         INTEGER NOT NULL DEFAULT 0,
    last_read      INTEGER NOT NULL DEFAULT 0,
    last_read_at   INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (source_id, novel_url, url)
);
"#;

/// A title's category names, sorted, as JSON (`novel` = an SQL expression for its id).
macro_rules! cats_of {
    ($novel:literal) => {
        concat!(
            "(SELECT json_group_array(name) FROM (SELECT c.name FROM novel_categories nc JOIN categories c ",
            "ON c.id = nc.category_id WHERE nc.novel_id = ",
            $novel,
            " ORDER BY c.name))"
        )
    };
}

/// Notes a title's category list (`novels` = which titles, as a FROM/WHERE on `novels n`).
macro_rules! note_cats {
    ($where:literal) => {
        concat!(
            "INSERT INTO sync_novels (source_id, url, title, cover, kind, favorite, cats, cats_at)
             SELECT n.source_id, n.url, n.title, n.cover, n.kind, n.favorite, ",
            cats_of!("n.id"),
            ", ",
            now_sql!(),
            " FROM novels n WHERE ",
            $where,
            " ON CONFLICT (source_id, url) DO UPDATE SET
               cats_at = CASE WHEN cats IS NOT excluded.cats THEN excluded.cats_at ELSE cats_at END,
               cats = excluded.cats;"
        )
    };
}

/// Notes a chapter's history time (`value` = the new last_read, `id` = the chapter's id).
macro_rules! note_history {
    ($id:literal, $value:literal) => {
        concat!(
            "INSERT INTO sync_chapters (source_id, novel_url, url, last_read, last_read_at)
             SELECT n.source_id, n.url, c.url, ",
            $value,
            ", ",
            now_sql!(),
            " FROM chapters c JOIN novels n ON n.id = c.novel_id WHERE c.id = ",
            $id,
            " ON CONFLICT (source_id, novel_url, url) DO UPDATE SET
               last_read_at = CASE WHEN last_read IS NOT excluded.last_read THEN excluded.last_read_at ELSE last_read_at END,
               last_read = excluded.last_read;"
        )
    };
}

/// Raise when `TRIGGERS` changes.
const TRIGGERS_VERSION: i64 = 1;

const TRIGGERS: &str = concat!(
    // ---- chapters: read, bookmark, position ------------------------------------------------
    "CREATE TRIGGER IF NOT EXISTS sync_chapter_state AFTER UPDATE OF read, bookmark, last_paragraph, progress ON chapters
     WHEN (NEW.read IS NOT OLD.read OR NEW.bookmark IS NOT OLD.bookmark
           OR NEW.last_paragraph IS NOT OLD.last_paragraph OR NEW.progress IS NOT OLD.progress) AND ",
    not_quiet!(),
    " BEGIN
       INSERT INTO sync_chapters (source_id, novel_url, url, read, read_at, bookmark, bookmark_at, last_paragraph, progress, pos_at)
       SELECT n.source_id, n.url, NEW.url,
         NEW.read, CASE WHEN NEW.read IS NOT OLD.read THEN ",
    now_sql!(),
    " ELSE 0 END,
         NEW.bookmark, CASE WHEN NEW.bookmark IS NOT OLD.bookmark THEN ",
    now_sql!(),
    " ELSE 0 END,
         NEW.last_paragraph, NEW.progress,
         CASE WHEN NEW.last_paragraph IS NOT OLD.last_paragraph OR NEW.progress IS NOT OLD.progress THEN ",
    now_sql!(),
    " ELSE 0 END
       FROM novels n WHERE n.id = NEW.novel_id
       ON CONFLICT (source_id, novel_url, url) DO UPDATE SET
         read_at = CASE WHEN NEW.read IS NOT OLD.read AND read IS NOT NEW.read THEN ",
    now_sql!(),
    " ELSE read_at END,
         read = CASE WHEN NEW.read IS NOT OLD.read THEN NEW.read ELSE read END,
         bookmark_at = CASE WHEN NEW.bookmark IS NOT OLD.bookmark AND bookmark IS NOT NEW.bookmark THEN ",
    now_sql!(),
    " ELSE bookmark_at END,
         bookmark = CASE WHEN NEW.bookmark IS NOT OLD.bookmark THEN NEW.bookmark ELSE bookmark END,
         pos_at = CASE WHEN (NEW.last_paragraph IS NOT OLD.last_paragraph OR NEW.progress IS NOT OLD.progress)
                        AND (last_paragraph IS NOT NEW.last_paragraph OR progress IS NOT NEW.progress) THEN ",
    now_sql!(),
    " ELSE pos_at END,
         last_paragraph = CASE WHEN NEW.last_paragraph IS NOT OLD.last_paragraph OR NEW.progress IS NOT OLD.progress
                               THEN NEW.last_paragraph ELSE last_paragraph END,
         progress = CASE WHEN NEW.last_paragraph IS NOT OLD.last_paragraph OR NEW.progress IS NOT OLD.progress
                         THEN NEW.progress ELSE progress END;
     END;",
    // A chapter that comes in (a list loaded, a title added) gets what other devices said about it.
    // Only values that were changed somewhere (their time isn't 0).
    "CREATE TRIGGER IF NOT EXISTS sync_chapter_new AFTER INSERT ON chapters
     WHEN EXISTS (SELECT 1 FROM novels n JOIN sync_chapters s ON s.source_id = n.source_id AND s.novel_url = n.url
                  WHERE n.id = NEW.novel_id AND s.url = NEW.url)
     BEGIN
       UPDATE chapters SET
         read = CASE WHEN s.read_at > 0 THEN s.read ELSE chapters.read END,
         bookmark = CASE WHEN s.bookmark_at > 0 THEN s.bookmark ELSE chapters.bookmark END,
         last_paragraph = CASE WHEN s.pos_at > 0 THEN s.last_paragraph ELSE chapters.last_paragraph END,
         progress = CASE WHEN s.pos_at > 0 THEN s.progress ELSE chapters.progress END
       FROM sync_chapters s JOIN novels n ON n.source_id = s.source_id AND n.url = s.novel_url
       WHERE chapters.id = NEW.id AND n.id = NEW.novel_id AND s.url = NEW.url;
       INSERT INTO history (chapter_id, last_read)
       SELECT NEW.id, s.last_read FROM sync_chapters s JOIN novels n ON n.source_id = s.source_id AND n.url = s.novel_url
       WHERE n.id = NEW.novel_id AND s.url = NEW.url AND s.last_read > 0
       ON CONFLICT (chapter_id) DO UPDATE SET last_read = MAX(last_read, excluded.last_read);
     END;",
    // One that comes in already read (a restore), with nothing known about it yet, is noted.
    "CREATE TRIGGER IF NOT EXISTS sync_chapter_noted AFTER INSERT ON chapters
     WHEN (NEW.read = 1 OR NEW.bookmark = 1 OR NEW.last_paragraph > 0 OR NEW.progress > 0) AND ",
    not_quiet!(),
    " BEGIN
       INSERT INTO sync_chapters (source_id, novel_url, url, read, read_at, bookmark, bookmark_at, last_paragraph, progress, pos_at)
       SELECT n.source_id, n.url, NEW.url, NEW.read, CASE WHEN NEW.read = 1 THEN ",
    now_sql!(),
    " ELSE 0 END,
         NEW.bookmark, CASE WHEN NEW.bookmark = 1 THEN ",
    now_sql!(),
    " ELSE 0 END,
         NEW.last_paragraph, NEW.progress, CASE WHEN NEW.last_paragraph > 0 OR NEW.progress > 0 THEN ",
    now_sql!(),
    " ELSE 0 END
       FROM novels n WHERE n.id = NEW.novel_id
       ON CONFLICT (source_id, novel_url, url) DO NOTHING;
     END;",
    // ---- history ---------------------------------------------------------------------------
    "CREATE TRIGGER IF NOT EXISTS sync_history_add AFTER INSERT ON history WHEN ",
    not_quiet!(),
    " BEGIN ",
    note_history!("NEW.chapter_id", "NEW.last_read"),
    " END;",
    "CREATE TRIGGER IF NOT EXISTS sync_history_set AFTER UPDATE OF last_read ON history
     WHEN NEW.last_read IS NOT OLD.last_read AND ",
    not_quiet!(),
    " BEGIN ",
    note_history!("NEW.chapter_id", "NEW.last_read"),
    " END;",
    // Removed from history by the user. Not when the chapter itself goes (a source dropped it, or
    // the title was cleared): that's no decision about the history, and the chapter may come back.
    "CREATE TRIGGER IF NOT EXISTS sync_history_del AFTER DELETE ON history
     WHEN EXISTS (SELECT 1 FROM chapters WHERE id = OLD.chapter_id) AND ",
    not_quiet!(),
    " BEGIN ",
    note_history!("OLD.chapter_id", "0"),
    " END;",
    // ---- titles: in the library, categories ------------------------------------------------
    "CREATE TRIGGER IF NOT EXISTS sync_novel_favorite AFTER UPDATE OF favorite ON novels
     WHEN NEW.favorite IS NOT OLD.favorite AND ",
    not_quiet!(),
    " BEGIN
       INSERT INTO sync_novels (source_id, url, title, cover, kind, favorite, favorite_at)
       VALUES (NEW.source_id, NEW.url, NEW.title, NEW.cover, NEW.kind, NEW.favorite, ",
    now_sql!(),
    ")
       ON CONFLICT (source_id, url) DO UPDATE SET
         favorite_at = CASE WHEN favorite IS NOT excluded.favorite THEN excluded.favorite_at ELSE favorite_at END,
         favorite = excluded.favorite, title = excluded.title, cover = excluded.cover, kind = excluded.kind;
     END;",
    // A title that comes in (browsed, restored) takes what other devices said about it; one added
    // straight into the library (a restore, a migration) is noted.
    "CREATE TRIGGER IF NOT EXISTS sync_novel_new AFTER INSERT ON novels BEGIN
       UPDATE novels SET favorite = s.favorite,
         date_added = CASE WHEN s.favorite = 1 AND novels.date_added = 0 THEN s.favorite_at ELSE novels.date_added END
       FROM sync_novels s
       WHERE novels.id = NEW.id AND s.source_id = NEW.source_id AND s.url = NEW.url AND s.favorite_at > 0;
       INSERT OR IGNORE INTO novel_categories (novel_id, category_id)
       SELECT NEW.id, c.id FROM sync_novels s, json_each(s.cats) j JOIN categories c ON c.name = j.value
       WHERE s.source_id = NEW.source_id AND s.url = NEW.url AND s.cats_at > 0;
       INSERT INTO sync_novels (source_id, url, title, cover, kind, favorite, favorite_at)
       SELECT NEW.source_id, NEW.url, NEW.title, NEW.cover, NEW.kind, 1, ",
    now_sql!(),
    " WHERE NEW.favorite = 1 AND ",
    not_quiet!(),
    " ON CONFLICT (source_id, url) DO NOTHING;
     END;",
    "CREATE TRIGGER IF NOT EXISTS sync_novel_cat_add AFTER INSERT ON novel_categories WHEN ",
    not_quiet!(),
    " BEGIN ",
    note_cats!("n.id = NEW.novel_id"),
    " END;",
    "CREATE TRIGGER IF NOT EXISTS sync_novel_cat_del AFTER DELETE ON novel_categories WHEN ",
    not_quiet!(),
    " BEGIN ",
    note_cats!("n.id = OLD.novel_id"),
    " END;",
    // ---- categories ------------------------------------------------------------------------
    "CREATE TRIGGER IF NOT EXISTS sync_category_add AFTER INSERT ON categories WHEN ",
    not_quiet!(),
    " BEGIN
       INSERT INTO sync_categories (name, sort, sort_at, present, at) VALUES (NEW.name, NEW.sort, ",
    now_sql!(),
    ", 1, ",
    now_sql!(),
    ")
       ON CONFLICT (name) DO UPDATE SET
         at = CASE WHEN present = 0 THEN excluded.at ELSE at END, present = 1,
         sort_at = CASE WHEN sort IS NOT excluded.sort THEN excluded.sort_at ELSE sort_at END, sort = excluded.sort;
     END;",
    "CREATE TRIGGER IF NOT EXISTS sync_category_del AFTER DELETE ON categories WHEN ",
    not_quiet!(),
    " BEGIN
       INSERT INTO sync_categories (name, sort, present, at) VALUES (OLD.name, OLD.sort, 0, ",
    now_sql!(),
    ")
       ON CONFLICT (name) DO UPDATE SET at = CASE WHEN present = 1 THEN excluded.at ELSE at END, present = 0;
     END;",
    // A rename is the old name gone and a new one there; the titles in it get the new name.
    "CREATE TRIGGER IF NOT EXISTS sync_category_set AFTER UPDATE OF name, sort ON categories WHEN ",
    not_quiet!(),
    " BEGIN
       INSERT INTO sync_categories (name, sort, present, at) SELECT OLD.name, OLD.sort, 0, ",
    now_sql!(),
    " WHERE NEW.name IS NOT OLD.name
       ON CONFLICT (name) DO UPDATE SET at = CASE WHEN present = 1 THEN excluded.at ELSE at END, present = 0;
       INSERT INTO sync_categories (name, sort, sort_at, present, at) VALUES (NEW.name, NEW.sort, ",
    now_sql!(),
    ", 1, ",
    now_sql!(),
    ")
       ON CONFLICT (name) DO UPDATE SET
         at = CASE WHEN present = 0 THEN excluded.at ELSE at END, present = 1,
         sort_at = CASE WHEN sort IS NOT excluded.sort THEN excluded.sort_at ELSE sort_at END, sort = excluded.sort;
     END;",
    "CREATE TRIGGER IF NOT EXISTS sync_category_rename AFTER UPDATE OF name ON categories
     WHEN NEW.name IS NOT OLD.name AND ",
    not_quiet!(),
    " BEGIN ",
    note_cats!("n.id IN (SELECT novel_id FROM novel_categories WHERE category_id = NEW.id)"),
    " END;",
);

/// What was there before sync: counts as changed at time 1, or at its history time when it has one.
const SEED: &str = concat!(
    "INSERT OR IGNORE INTO sync_categories (name, sort, sort_at, present, at) SELECT name, sort, 1, 1, 1 FROM categories;
     INSERT OR IGNORE INTO sync_novels (source_id, url, title, cover, kind, favorite, favorite_at, cats, cats_at)
     SELECT n.source_id, n.url, n.title, n.cover, n.kind, 1, 1, ",
    cats_of!("n.id"),
    ", 1 FROM novels n WHERE n.favorite = 1;
     INSERT OR IGNORE INTO sync_chapters
       (source_id, novel_url, url, read, read_at, bookmark, bookmark_at, last_paragraph, progress, pos_at, last_read, last_read_at)
     SELECT n.source_id, n.url, c.url,
       c.read, CASE WHEN c.read = 1 THEN COALESCE(h.last_read, 1) ELSE 0 END,
       c.bookmark, CASE WHEN c.bookmark = 1 THEN 1 ELSE 0 END,
       c.last_paragraph, c.progress, CASE WHEN c.last_paragraph > 0 OR c.progress > 0 THEN COALESCE(h.last_read, 1) ELSE 0 END,
       COALESCE(h.last_read, 0), COALESCE(h.last_read, 0)
     FROM chapters c JOIN novels n ON n.id = c.novel_id LEFT JOIN history h ON h.chapter_id = c.id
     WHERE c.read = 1 OR c.bookmark = 1 OR c.last_paragraph > 0 OR c.progress > 0 OR h.chapter_id IS NOT NULL;"
);

/// Creates the sync tables and triggers, and the first time also notes what's already there.
/// Called on every open (each statement only does something the first time).
pub fn install(conn: &Connection) -> Result<()> {
    conn.execute_batch(TABLES)?;
    // Triggers changed in a newer version replace the old ones.
    let version: Option<i64> = conn.query_row("SELECT v FROM sync_meta WHERE k = 'triggers'", [], |r| r.get(0)).optional()?;
    if version != Some(TRIGGERS_VERSION) {
        let old: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'trigger' AND name LIKE 'sync\\_%' ESCAPE '\\'")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for name in old {
            conn.execute_batch(&format!("DROP TRIGGER \"{name}\""))?;
        }
        conn.execute_batch(TRIGGERS).context("sync triggers")?;
        conn.execute("INSERT OR REPLACE INTO sync_meta (k, v) VALUES ('triggers', ?1)", [TRIGGERS_VERSION])?;
    }
    let seeded: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM sync_meta WHERE k = 'seeded')", [], |r| r.get(0))?;
    if !seeded {
        let once = format!("{SEED} INSERT INTO sync_meta (k, v) VALUES ('seeded', 1);");
        if conn.is_autocommit() {
            conn.execute_batch(&format!("BEGIN; {once} COMMIT;"))?;
        } else {
            conn.execute_batch(&once)?;
        }
    }
    Ok(())
}

/// This device's name in the sync folder, made once.
pub fn device_id(conn: &Connection) -> Result<String> {
    if let Some(id) = conn.query_row("SELECT v FROM sync_meta WHERE k = 'device'", [], |r| r.get(0)).optional()? {
        return Ok(id);
    }
    use std::hash::BuildHasher;
    // RandomState is seeded from the system's randomness.
    let random = std::collections::hash_map::RandomState::new().hash_one(crate::db::now_ms());
    let id = format!("{:016x}", random);
    conn.execute("INSERT OR IGNORE INTO sync_meta (k, v) VALUES ('device', ?1)", [&id])?;
    Ok(conn.query_row("SELECT v FROM sync_meta WHERE k = 'device'", [], |r| r.get(0))?)
}

/// Notes, in a few set-wide statements, every value that differs from what's noted. For bulk
/// writes (a restore of 100,000 chapters), which run with the triggers quiet (`bulk`): there the
/// triggers cost about ten times the write itself.
const RECONCILE: &str = concat!(
    "INSERT INTO sync_categories (name, sort, sort_at, present, at)
     SELECT c.name, c.sort, ", now_sql!(), ", 1, ", now_sql!(), " FROM categories c
     LEFT JOIN sync_categories s ON s.name = c.name WHERE s.name IS NULL OR s.present = 0 OR s.sort IS NOT c.sort
     ON CONFLICT (name) DO UPDATE SET
       at = CASE WHEN present = 0 THEN excluded.at ELSE at END, present = 1,
       sort_at = CASE WHEN sort IS NOT excluded.sort THEN excluded.sort_at ELSE sort_at END, sort = excluded.sort;
     UPDATE sync_categories SET present = 0, at = ", now_sql!(), "
     WHERE present = 1 AND name NOT IN (SELECT name FROM categories);
     INSERT INTO sync_novels (source_id, url, title, cover, kind, favorite, favorite_at, cats, cats_at)
     SELECT n.source_id, n.url, n.title, n.cover, n.kind, n.favorite,
       CASE WHEN n.favorite IS NOT COALESCE(s.favorite, 0) THEN ", now_sql!(), " ELSE 0 END,
       ", cats_of!("n.id"), ",
       CASE WHEN ", cats_of!("n.id"), " IS NOT COALESCE(s.cats, '[]') THEN ", now_sql!(), " ELSE 0 END
     FROM novels n LEFT JOIN sync_novels s ON s.source_id = n.source_id AND s.url = n.url
     WHERE n.favorite IS NOT COALESCE(s.favorite, 0) OR ", cats_of!("n.id"), " IS NOT COALESCE(s.cats, '[]')
     ON CONFLICT (source_id, url) DO UPDATE SET
       favorite_at = CASE WHEN favorite IS NOT excluded.favorite THEN ", now_sql!(), " ELSE favorite_at END,
       favorite = excluded.favorite, title = excluded.title, cover = excluded.cover, kind = excluded.kind,
       cats_at = CASE WHEN cats IS NOT excluded.cats THEN ", now_sql!(), " ELSE cats_at END, cats = excluded.cats;
     INSERT INTO sync_chapters
       (source_id, novel_url, url, read, read_at, bookmark, bookmark_at, last_paragraph, progress, pos_at, last_read, last_read_at)
     SELECT n.source_id, n.url, c.url,
       c.read, CASE WHEN c.read IS NOT COALESCE(s.read, 0) THEN ", now_sql!(), " ELSE 0 END,
       c.bookmark, CASE WHEN c.bookmark IS NOT COALESCE(s.bookmark, 0) THEN ", now_sql!(), " ELSE 0 END,
       c.last_paragraph, c.progress,
       CASE WHEN c.last_paragraph IS NOT COALESCE(s.last_paragraph, 0) OR c.progress IS NOT COALESCE(s.progress, 0) THEN ", now_sql!(), " ELSE 0 END,
       COALESCE(h.last_read, 0), CASE WHEN COALESCE(h.last_read, 0) IS NOT COALESCE(s.last_read, 0) THEN ", now_sql!(), " ELSE 0 END
     FROM chapters c JOIN novels n ON n.id = c.novel_id LEFT JOIN history h ON h.chapter_id = c.id
     LEFT JOIN sync_chapters s ON s.source_id = n.source_id AND s.novel_url = n.url AND s.url = c.url
     WHERE c.read IS NOT COALESCE(s.read, 0) OR c.bookmark IS NOT COALESCE(s.bookmark, 0)
        OR c.last_paragraph IS NOT COALESCE(s.last_paragraph, 0) OR c.progress IS NOT COALESCE(s.progress, 0)
        OR COALESCE(h.last_read, 0) IS NOT COALESCE(s.last_read, 0)
     ON CONFLICT (source_id, novel_url, url) DO UPDATE SET
       read_at = CASE WHEN read IS NOT excluded.read THEN ", now_sql!(), " ELSE read_at END, read = excluded.read,
       bookmark_at = CASE WHEN bookmark IS NOT excluded.bookmark THEN ", now_sql!(), " ELSE bookmark_at END, bookmark = excluded.bookmark,
       pos_at = CASE WHEN last_paragraph IS NOT excluded.last_paragraph OR progress IS NOT excluded.progress THEN ", now_sql!(), " ELSE pos_at END,
       last_paragraph = excluded.last_paragraph, progress = excluded.progress,
       last_read_at = CASE WHEN last_read IS NOT excluded.last_read THEN ", now_sql!(), " ELSE last_read_at END, last_read = excluded.last_read;"
);

/// Runs a bulk write (`f`, inside the caller's transaction) with the triggers quiet, then notes
/// what it changed in one go. Values from other devices still go onto chapters and titles that
/// come in (those triggers aren't quiet-dependent).
pub fn bulk<T>(conn: &Connection, f: impl FnOnce() -> Result<T>) -> Result<T> {
    if !installed(conn)? {
        return f();
    }
    conn.execute("INSERT OR REPLACE INTO sync_meta (k, v) VALUES ('quiet', 1)", [])?;
    let out = f();
    conn.execute("DELETE FROM sync_meta WHERE k = 'quiet'", [])?;
    let out = out?;
    conn.execute_batch(RECONCILE).context("noting a bulk change for sync")?;
    Ok(out)
}

/// iOS doesn't have the sync tables yet.
fn installed(conn: &Connection) -> Result<bool> {
    Ok(conn.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name = 'sync_meta')", [], |r| r.get(0))?)
}

// ---- the file ---------------------------------------------------------------------------------

/// One device's file: everything it knows, with the time each value changed.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Snapshot {
    /// Format version.
    pub v: u32,
    pub device: String,
    /// When it was written (ms).
    pub at: i64,
    pub categories: Vec<CategoryState>,
    pub titles: Vec<TitleState>,
    /// Names of the titles' sources (id -> name), so a device without one can name it in Browse ->
    /// "Sources to install". Filled in when the file is written.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub sources: std::collections::BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct CategoryState {
    pub name: String,
    pub sort: i64,
    pub sort_at: i64,
    pub present: bool,
    pub at: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct TitleState {
    pub source_id: String,
    pub url: String,
    #[serde(default)]
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub favorite_at: i64,
    #[serde(default)]
    pub cats: Vec<String>,
    #[serde(default)]
    pub cats_at: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chapters: Vec<ChapterState>,
}

/// A chapter's values, short keys: there can be 100,000 of them.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ChapterState {
    #[serde(rename = "u")]
    pub url: String,
    #[serde(rename = "r", default)]
    pub read: bool,
    #[serde(rename = "ra", default)]
    pub read_at: i64,
    #[serde(rename = "b", default)]
    pub bookmark: bool,
    #[serde(rename = "ba", default)]
    pub bookmark_at: i64,
    #[serde(rename = "p", default)]
    pub last_paragraph: i64,
    #[serde(rename = "pc", default)]
    pub progress: i64,
    #[serde(rename = "pa", default)]
    pub pos_at: i64,
    #[serde(rename = "h", default)]
    pub last_read: i64,
    #[serde(rename = "ha", default)]
    pub last_read_at: i64,
}

pub const FORMAT: u32 = 1;

/// The file's bytes: gzip'd JSON.
pub fn encode(s: &Snapshot) -> Result<Vec<u8>> {
    use std::io::Write;
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(&serde_json::to_vec(s)?)?;
    Ok(gz.finish()?)
}

pub fn decode(bytes: &[u8]) -> Result<Snapshot> {
    let s: Snapshot = serde_json::from_reader(flate2::read::GzDecoder::new(bytes)).context("reading a sync file")?;
    anyhow::ensure!(s.v <= FORMAT, "this sync file is from a newer Kizuna: update the app");
    Ok(s)
}

/// Everything this device knows, for its own file.
pub fn snapshot(conn: &Connection) -> Result<Snapshot> {
    let mut categories = Vec::new();
    {
        let mut stmt = conn.prepare("SELECT name, sort, sort_at, present, at FROM sync_categories ORDER BY name")?;
        let rows = stmt.query_map([], |r| {
            Ok(CategoryState { name: r.get(0)?, sort: r.get(1)?, sort_at: r.get(2)?, present: r.get(3)?, at: r.get(4)? })
        })?;
        for r in rows {
            categories.push(r?);
        }
    }
    let mut titles: std::collections::BTreeMap<(String, String), TitleState> = Default::default();
    {
        let mut stmt = conn.prepare(
            "SELECT source_id, url, title, cover, kind, favorite, favorite_at, cats, cats_at FROM sync_novels",
        )?;
        let rows = stmt.query_map([], |r| {
            let cats: String = r.get(7)?;
            Ok(TitleState {
                source_id: r.get(0)?,
                url: r.get(1)?,
                title: r.get(2)?,
                cover: r.get(3)?,
                kind: r.get(4)?,
                favorite: r.get(5)?,
                favorite_at: r.get(6)?,
                cats: serde_json::from_str(&cats).unwrap_or_default(),
                cats_at: r.get(8)?,
                chapters: Vec::new(),
            })
        })?;
        for r in rows {
            let t = r?;
            titles.insert((t.source_id.clone(), t.url.clone()), t);
        }
    }
    {
        // Titles that only have chapter values (read but never in the library) still need their
        // name, so the other device could show them.
        let mut stmt = conn.prepare(
            "SELECT s.source_id, s.novel_url, s.url, s.read, s.read_at, s.bookmark, s.bookmark_at, s.last_paragraph,
                    s.progress, s.pos_at, s.last_read, s.last_read_at, n.title, n.cover, n.kind
             FROM sync_chapters s LEFT JOIN novels n ON n.source_id = s.source_id AND n.url = s.novel_url
             ORDER BY s.source_id, s.novel_url, s.url",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let key: (String, String) = (r.get(0)?, r.get(1)?);
            let title = titles.entry(key.clone()).or_insert_with(|| TitleState {
                source_id: key.0.clone(),
                url: key.1.clone(),
                title: r.get::<_, Option<String>>(12).ok().flatten().unwrap_or_default(),
                cover: r.get(13).ok().flatten(),
                kind: r.get::<_, Option<String>>(14).ok().flatten().unwrap_or_else(|| "novel".into()),
                ..Default::default()
            });
            title.chapters.push(ChapterState {
                url: r.get(2)?,
                read: r.get(3)?,
                read_at: r.get(4)?,
                bookmark: r.get(5)?,
                bookmark_at: r.get(6)?,
                last_paragraph: r.get(7)?,
                progress: r.get(8)?,
                pos_at: r.get(9)?,
                last_read: r.get(10)?,
                last_read_at: r.get(11)?,
            });
        }
    }
    Ok(Snapshot {
        v: FORMAT,
        device: device_id(conn)?,
        at: crate::db::now_ms(),
        categories,
        titles: titles.into_values().collect(),
        sources: Default::default(),
    })
}

// ---- merging ----------------------------------------------------------------------------------

/// What a merge changed on this device.
#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize)]
pub struct Merged {
    pub categories: usize,
    pub titles: usize,
    pub chapters: usize,
}

impl Merged {
    pub fn any(&self) -> bool {
        self.categories + self.titles + self.chapters > 0
    }
}

/// Takes in another device's file: every value that changed there later than here. Runs in the
/// caller's transaction.
pub fn merge(conn: &Connection, other: &Snapshot) -> Result<Merged> {
    conn.execute("INSERT OR REPLACE INTO sync_meta (k, v) VALUES ('quiet', 1)", [])?;
    let out = merge_quietly(conn, other);
    conn.execute("DELETE FROM sync_meta WHERE k = 'quiet'", [])?;
    out
}

fn merge_quietly(conn: &Connection, other: &Snapshot) -> Result<Merged> {
    let mut merged = Merged::default();
    for c in &other.categories {
        if merge_category(conn, c)? {
            merged.categories += 1;
        }
    }
    for t in &other.titles {
        if merge_title(conn, t)? {
            merged.titles += 1;
        }
        let novel_id: Option<i64> = conn
            .query_row("SELECT id FROM novels WHERE source_id = ?1 AND url = ?2", params![t.source_id, t.url], |r| r.get(0))
            .optional()?;
        for ch in &t.chapters {
            if merge_chapter(conn, t, novel_id, ch)? {
                merged.chapters += 1;
            }
        }
    }
    Ok(merged)
}

fn merge_category(conn: &Connection, c: &CategoryState) -> Result<bool> {
    let local: Option<(i64, bool)> = conn
        .query_row("SELECT at, present FROM sync_categories WHERE name = ?1", [&c.name], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    let local_sort_at: i64 =
        conn.query_row("SELECT COALESCE((SELECT sort_at FROM sync_categories WHERE name = ?1), 0)", [&c.name], |r| r.get(0))?;
    let presence = c.at > local.map_or(0, |l| l.0);
    let sort = c.sort_at > local_sort_at;
    if !presence && !sort {
        return Ok(false);
    }
    conn.execute(
        "INSERT INTO sync_categories (name, sort, sort_at, present, at) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (name) DO UPDATE SET
           sort = CASE WHEN ?6 THEN excluded.sort ELSE sort END, sort_at = CASE WHEN ?6 THEN excluded.sort_at ELSE sort_at END,
           present = CASE WHEN ?7 THEN excluded.present ELSE present END, at = CASE WHEN ?7 THEN excluded.at ELSE at END",
        params![c.name, c.sort, c.sort_at, c.present, c.at, sort, presence],
    )?;
    let (present, sort_value): (bool, i64) =
        conn.query_row("SELECT present, sort FROM sync_categories WHERE name = ?1", [&c.name], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let exists: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM categories WHERE name = ?1)", [&c.name], |r| r.get(0))?;
    if present && !exists {
        conn.execute("INSERT INTO categories (name, sort) VALUES (?1, ?2)", params![c.name, sort_value])?;
    } else if present {
        conn.execute("UPDATE categories SET sort = ?2 WHERE name = ?1", params![c.name, sort_value])?;
    } else if exists {
        conn.execute("DELETE FROM categories WHERE name = ?1", [&c.name])?;
    }
    Ok(true)
}

fn merge_title(conn: &Connection, t: &TitleState) -> Result<bool> {
    let local: Option<(i64, i64)> = conn
        .query_row(
            "SELECT favorite_at, cats_at FROM sync_novels WHERE source_id = ?1 AND url = ?2",
            params![t.source_id, t.url],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (fav_at, cats_at) = local.unwrap_or((0, 0));
    let take_fav = t.favorite_at > fav_at;
    let take_cats = t.cats_at > cats_at;
    if !take_fav && !take_cats {
        // Still learn its name and cover, for chapter values that wait for it.
        if local.is_none() {
            conn.execute(
                "INSERT OR IGNORE INTO sync_novels (source_id, url, title, cover, kind) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![t.source_id, t.url, t.title, t.cover, kind(t)],
            )?;
        }
        return Ok(false);
    }
    let cats = serde_json::to_string(&t.cats)?;
    conn.execute(
        "INSERT INTO sync_novels (source_id, url, title, cover, kind, favorite, favorite_at, cats, cats_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT (source_id, url) DO UPDATE SET
           favorite = CASE WHEN ?10 THEN excluded.favorite ELSE favorite END,
           favorite_at = CASE WHEN ?10 THEN excluded.favorite_at ELSE favorite_at END,
           title = CASE WHEN ?10 AND excluded.title != '' THEN excluded.title ELSE title END,
           cover = CASE WHEN ?10 AND excluded.cover IS NOT NULL THEN excluded.cover ELSE cover END,
           cats = CASE WHEN ?11 THEN excluded.cats ELSE cats END,
           cats_at = CASE WHEN ?11 THEN excluded.cats_at ELSE cats_at END",
        params![
            t.source_id,
            t.url,
            t.title,
            t.cover,
            kind(t),
            if take_fav { t.favorite } else { false },
            if take_fav { t.favorite_at } else { 0 },
            if take_cats { cats.as_str() } else { "[]" },
            if take_cats { t.cats_at } else { 0 },
            take_fav,
            take_cats,
        ],
    )?;
    let (favorite, favorite_at, title, cover, kind, cats): (bool, i64, String, Option<String>, String, String) = conn.query_row(
        "SELECT favorite, favorite_at, title, cover, kind, cats FROM sync_novels WHERE source_id = ?1 AND url = ?2",
        params![t.source_id, t.url],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
    )?;
    let id: Option<i64> = conn
        .query_row("SELECT id FROM novels WHERE source_id = ?1 AND url = ?2", params![t.source_id, t.url], |r| r.get(0))
        .optional()?;
    let id = match id {
        Some(id) => id,
        // Only titles in the library are created here; others wait in sync_novels until opened.
        None if favorite && !title.is_empty() => {
            conn.execute(
                "INSERT INTO novels (source_id, url, title, cover, kind, favorite, date_added) VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6)",
                params![t.source_id, t.url, title, cover, kind, favorite_at],
            )?;
            conn.last_insert_rowid()
        }
        None => return Ok(true),
    };
    if take_fav {
        conn.execute(
            "UPDATE novels SET favorite = ?2,
               date_added = CASE WHEN ?2 = 1 AND favorite = 0 THEN ?3 ELSE date_added END WHERE id = ?1",
            params![id, favorite, favorite_at],
        )?;
    }
    if take_cats {
        conn.execute("DELETE FROM novel_categories WHERE novel_id = ?1", [id])?;
        conn.execute(
            "INSERT OR IGNORE INTO novel_categories (novel_id, category_id)
             SELECT ?1, c.id FROM json_each(?2) j JOIN categories c ON c.name = j.value",
            params![id, cats],
        )?;
    }
    Ok(true)
}

fn kind(t: &TitleState) -> &str {
    if t.kind.is_empty() { "novel" } else { &t.kind }
}

fn merge_chapter(conn: &Connection, t: &TitleState, novel_id: Option<i64>, c: &ChapterState) -> Result<bool> {
    let local: Option<(i64, i64, i64, i64)> = conn
        .query_row(
            "SELECT read_at, bookmark_at, pos_at, last_read_at FROM sync_chapters WHERE source_id = ?1 AND novel_url = ?2 AND url = ?3",
            params![t.source_id, t.url, c.url],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let (read_at, bookmark_at, pos_at, last_read_at) = local.unwrap_or((0, 0, 0, 0));
    let read = c.read_at > read_at;
    let bookmark = c.bookmark_at > bookmark_at;
    let pos = c.pos_at > pos_at;
    let history = c.last_read_at > last_read_at;
    if !(read || bookmark || pos || history) {
        return Ok(false);
    }
    // A chapter this device has, with values it never noted: they're the starting point.
    if local.is_none()
        && let Some(nid) = novel_id
    {
        conn.execute(
            "INSERT OR IGNORE INTO sync_chapters (source_id, novel_url, url, read, bookmark, last_paragraph, progress, last_read)
             SELECT ?1, ?2, c.url, c.read, c.bookmark, c.last_paragraph, c.progress, COALESCE(h.last_read, 0)
             FROM chapters c LEFT JOIN history h ON h.chapter_id = c.id WHERE c.novel_id = ?3 AND c.url = ?4",
            params![t.source_id, t.url, nid, c.url],
        )?;
    }
    conn.execute(
        "INSERT INTO sync_chapters (source_id, novel_url, url) VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING",
        params![t.source_id, t.url, c.url],
    )?;
    conn.execute(
        "UPDATE sync_chapters SET
           read = CASE WHEN ?4 THEN ?5 ELSE read END, read_at = CASE WHEN ?4 THEN ?6 ELSE read_at END,
           bookmark = CASE WHEN ?7 THEN ?8 ELSE bookmark END, bookmark_at = CASE WHEN ?7 THEN ?9 ELSE bookmark_at END,
           last_paragraph = CASE WHEN ?10 THEN ?11 ELSE last_paragraph END, progress = CASE WHEN ?10 THEN ?12 ELSE progress END,
           pos_at = CASE WHEN ?10 THEN ?13 ELSE pos_at END,
           last_read = CASE WHEN ?14 THEN ?15 ELSE last_read END, last_read_at = CASE WHEN ?14 THEN ?16 ELSE last_read_at END
         WHERE source_id = ?1 AND novel_url = ?2 AND url = ?3",
        params![
            t.source_id,
            t.url,
            c.url,
            read,
            c.read,
            c.read_at,
            bookmark,
            c.bookmark,
            c.bookmark_at,
            pos,
            c.last_paragraph,
            c.progress,
            c.pos_at,
            history,
            c.last_read,
            c.last_read_at
        ],
    )?;
    let Some(nid) = novel_id else { return Ok(true) };
    let Some(chapter_id): Option<i64> = conn
        .query_row("SELECT id FROM chapters WHERE novel_id = ?1 AND url = ?2", params![nid, c.url], |r| r.get(0))
        .optional()?
    else {
        return Ok(true);
    };
    conn.execute(
        "UPDATE chapters SET read = s.read, bookmark = s.bookmark, last_paragraph = s.last_paragraph, progress = s.progress
         FROM sync_chapters s WHERE chapters.id = ?1 AND s.source_id = ?2 AND s.novel_url = ?3 AND s.url = ?4",
        params![chapter_id, t.source_id, t.url, c.url],
    )?;
    if history {
        if c.last_read > 0 {
            conn.execute(
                "INSERT INTO history (chapter_id, last_read) VALUES (?1, ?2)
                 ON CONFLICT (chapter_id) DO UPDATE SET last_read = excluded.last_read",
                params![chapter_id, c.last_read],
            )?;
        } else {
            conn.execute("DELETE FROM history WHERE chapter_id = ?1", [chapter_id])?;
        }
    }
    Ok(true)
}

pub mod commands;
pub mod drive;
#[cfg(desktop)]
pub mod google;

#[cfg(test)]
mod tests;
