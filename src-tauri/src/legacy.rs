//! Moving in from the old Kotlin Kizuna. Release builds are the same Android app (`app.kizuna`,
//! same signing key), so after the update the old app's files are still in our data folder:
//! its database (`databases/tachiyomi.db`) and its settings (`shared_prefs/*.xml`). On first
//! launch this reads them and merges everything into the new library, through the same importer
//! as backups (`backup::import`), so nothing is lost and running it twice changes nothing.
//!
//! What moves: every library entry and every title with reading history, with chapters, read and
//! bookmark marks, reading positions (novels: paragraph and percent, which old backups never
//! carried), history, categories, notes, excluded scanlators, reading time, extension repos and
//! the settings both apps share (theme, novel reader). Downloads move separately (they live in a
//! folder the user picked; see `legacyDownloads` in the UI).
//!
//! The old files are left in place: nothing here deletes or changes them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use rusqlite::Connection;
use serde_json::{json, Map, Value};

use crate::backup::{BCategory, BChapter, BManga, Backup};
use crate::db::Db;
use crate::manga;

/// Settings key set once the move is done (its value is when).
pub const DONE_KEY: &str = "legacyImportedAt";

/// The old app's database, if this install came from it.
pub fn find_db(data_dir: &Path) -> Option<PathBuf> {
    data_dir.ancestors().take(3).map(|d| d.join("databases").join("tachiyomi.db")).find(|p| p.is_file())
}

/// The old app's main settings file (`<package>_preferences.xml`).
fn find_prefs(db: &Path) -> Option<PathBuf> {
    let dir = db.parent()?.parent()?.join("shared_prefs");
    let files = std::fs::read_dir(&dir).ok()?;
    files
        .filter_map(|e| e.ok().map(|e| e.path()))
        .find(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with("_preferences.xml")))
}

/// Copies the database (with its WAL files) somewhere we can open it read-write without touching
/// the original: a WAL database can't be read through a read-only handle.
fn open_copy(db: &Path, tmp: &Path) -> Result<Connection> {
    std::fs::create_dir_all(tmp)?;
    for ext in ["", "-wal", "-shm"] {
        let from = PathBuf::from(format!("{}{ext}", db.display()));
        let to = tmp.join(format!("tachiyomi.db{ext}"));
        let _ = std::fs::remove_file(&to);
        if from.is_file() {
            std::fs::copy(&from, &to).with_context(|| format!("copying {}", from.display()))?;
        }
    }
    Ok(Connection::open(tmp.join("tachiyomi.db"))?)
}

/// Everything read from the old database, ready for `backup::import`, plus what backups don't carry.
pub struct Legacy {
    pub backup: Backup,
    /// (source id, url) -> notes
    pub notes: HashMap<(i64, String), String>,
    /// (source id, url) -> excluded scanlators
    pub excluded: HashMap<(i64, String), Vec<String>>,
    /// (source id, url, day "YYYY-MM-DD") -> seconds read
    pub reading: HashMap<(i64, String, String), i64>,
}

fn memo(blob: Option<Vec<u8>>) -> Option<String> {
    blob.and_then(|b| manga::memo_text(&manga::memo_value(&String::from_utf8_lossy(&b))))
}

pub fn read(db: &Path, tmp: &Path) -> Result<Legacy> {
    let conn = open_copy(db, tmp)?;
    let mut b = Backup::default();

    let mut stmt = conn.prepare("SELECT name, `order` FROM category WHERE id > 0")?;
    b.categories = stmt.query_map([], |r| Ok(BCategory { name: r.get(0)?, order: r.get(1)? }))?.collect::<rusqlite::Result<_>>()?;

    let mut stmt = conn.prepare("SELECT id, name FROM source")?;
    for row in stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
        let (id, name) = row?;
        b.sources.insert(id, name);
    }

    let mut stmt = conn.prepare("SELECT index_url FROM extension_store")?;
    b.repos = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;

    let mut notes = HashMap::new();
    let mut excluded = HashMap::new();
    let mut reading: HashMap<(i64, String, String), i64> = HashMap::new();

    // The library, plus anything with reading history (as a backup would have it).
    let mut stmt = conn.prepare(
        "SELECT id, source_id, remote_url, remote_title, remote_author, remote_artist, remote_description,
                remote_genre, remote_status, remote_cover, remote_memo, user_favorite_at, state_initialized, user_notes
         FROM manga
         WHERE user_favorite_at IS NOT NULL OR id IN (SELECT manga_id FROM history)",
    )?;
    let rows: Vec<(i64, BManga, String)> = stmt
        .query_map([], |r| {
            let genre: Option<String> = r.get(7)?;
            let favorite_at: Option<i64> = r.get(11)?;
            Ok((
                r.get(0)?,
                BManga {
                    source: r.get(1)?,
                    url: r.get(2)?,
                    title: r.get(3)?,
                    author: r.get(4)?,
                    artist: r.get(5)?,
                    description: r.get(6)?,
                    genres: genre.filter(|g| !g.is_empty()).map(|g| g.split(", ").map(str::to_string).collect()).unwrap_or_default(),
                    status: r.get(8)?,
                    thumbnail: r.get(9)?,
                    memo: memo(r.get(10)?),
                    favorite: favorite_at.is_some(),
                    date_added: favorite_at.unwrap_or(0),
                    initialized: r.get(12)?,
                    ..Default::default()
                },
                r.get::<_, String>(13)?,
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;

    let mut cats = conn.prepare(
        "SELECT c.`order` FROM manga_category mc JOIN category c ON c.id = mc.category_id WHERE mc.manga_id = ?1 AND c.id > 0",
    )?;
    let mut chs = conn.prepare(
        "SELECT c.remote_url, c.remote_name, c.remote_scanlator, c.remote_chapter_number, c.remote_date_upload,
                c.remote_order, c.remote_memo, c.user_read, c.user_bookmark, c.user_last_page_read, p.progress
         FROM chapter c LEFT JOIN novel_chapter_progress p ON p.chapter_id = c.id
         WHERE c.manga_id = ?1",
    )?;
    let mut hist = conn.prepare(
        "SELECT c.remote_url, h.read_at, h.read_duration FROM history h JOIN chapter c ON c.id = h.chapter_id WHERE h.manga_id = ?1",
    )?;
    let mut excl = conn.prepare("SELECT scanlator FROM excluded_scanlator WHERE manga_id = ?1")?;

    for (id, mut m, note) in rows {
        m.categories = cats.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        m.chapters = chs
            .query_map([id], |r| {
                Ok(BChapter {
                    url: r.get(0)?,
                    name: r.get(1)?,
                    scanlator: r.get::<_, Option<String>>(2)?.filter(|s| !s.trim().is_empty()),
                    chapter_number: r.get(3)?,
                    date_upload: r.get::<_, Option<i64>>(4)?.unwrap_or(0),
                    source_order: r.get(5)?,
                    memo: memo(r.get(6)?),
                    read: r.get(7)?,
                    bookmark: r.get(8)?,
                    last_page_read: r.get(9)?,
                    progress: r.get(10)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        for row in hist.query_map([id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<i64>>(1)?, r.get::<_, i64>(2)?)))? {
            let (url, at, duration_ms) = row?;
            let at = at.unwrap_or(0);
            if at > 0 {
                m.history.push((url, at));
                if duration_ms > 0 {
                    let day = chrono::DateTime::from_timestamp_millis(at)
                        .map(|t| t.with_timezone(&chrono::Local).format("%Y-%m-%d").to_string())
                        .unwrap_or_default();
                    *reading.entry((m.source, m.url.clone(), day)).or_default() += duration_ms / 1000;
                }
            }
        }
        let ex: Vec<String> = excl.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        if !ex.is_empty() {
            excluded.insert((m.source, m.url.clone()), ex);
        }
        if !note.trim().is_empty() {
            notes.insert((m.source, m.url.clone()), note);
        }
        b.manga.push(m);
    }
    Ok(Legacy { backup: b, notes, excluded, reading })
}

/// Writes what backups don't carry. Returns excluded scanlators keyed by new title id, for the
/// UI's `excludedScanlators` setting.
pub fn apply_extras(db: &Db, l: &Legacy) -> Result<HashMap<String, Vec<String>>> {
    let id_of = |source: i64, url: &str| db.novel_by_source_url(&source.to_string(), url);
    for ((source, url), note) in &l.notes {
        if let Some(id) = id_of(*source, url)? {
            let custom = db.novel_custom(id)?;
            if custom.notes.as_deref().is_none_or(str::is_empty) {
                db.set_novel_custom(id, custom.title.as_deref(), Some(note))?;
            }
        }
    }
    let mut excluded = HashMap::new();
    for ((source, url), list) in &l.excluded {
        if let Some(id) = id_of(*source, url)? {
            excluded.insert(id.to_string(), list.clone());
        }
    }
    for ((source, url, day), secs) in &l.reading {
        if day.is_empty() {
            continue;
        }
        if let Some(id) = id_of(*source, url)? {
            let manga = db.novel_kind(id)?.as_deref() == Some("manga");
            db.add_usage(day, if manga { 0 } else { *secs }, if manga { *secs } else { 0 }, 0)?;
        }
    }
    Ok(excluded)
}

// ---- settings ---------------------------------------------------------------------------------

/// The old app's settings that this app has too, as this app's setting keys and values.
pub fn read_prefs(db: &Path) -> Map<String, Value> {
    let mut out = Map::new();
    let Some(text) = find_prefs(db).and_then(|p| std::fs::read_to_string(p).ok()) else { return out };
    let prefs = parse_prefs(&text);
    let s = |k: &str| prefs.get(k).and_then(Value::as_str).map(str::to_string);
    let mut put = |k: &str, v: Value| {
        out.insert(k.into(), v);
    };

    if let Some(mode) = s("pref_theme_mode_key") {
        put("themeMode", json!(mode.to_lowercase()));
    }
    if let Some(theme) = s("pref_app_theme").and_then(|t| app_theme(&t)) {
        put("appTheme", json!(theme));
    }
    let copies: [(&str, &str); 12] = [
        ("pref_theme_dark_amoled_key", "pureBlack"),
        ("pref_novel_reader_font_size", "fontSize"),
        ("pref_novel_reader_line_spacing", "lineSpacing"),
        ("pref_novel_reader_padding", "contentPadding"),
        ("pref_novel_reader_fullscreen", "fullscreen"),
        ("pref_novel_reader_show_battery_time", "showBatteryAndTime"),
        ("pref_novel_reader_show_seekbar", "showVerticalSeekbar"),
        ("pref_novel_reader_remove_extra_spacing", "removeExtraSpacing"),
        ("pref_novel_reader_bionic_reading", "bionicReading"),
        ("pref_novel_reader_auto_scroll", "autoScroll"),
        ("pref_novel_reader_auto_scroll_speed", "autoScrollSpeed"),
        ("__APP_STATE_incognito_mode", "incognito"),
    ];
    for (old, new) in copies {
        if let Some(v) = prefs.get(old) {
            put(new, v.clone());
        }
    }
    if let Some(t) = s("pref_novel_reader_theme") {
        let t = t.to_lowercase();
        put("readerTheme", json!(if t == "follow_system" { "follow".into() } else { t }));
    }
    if let Some(a) = s("pref_novel_reader_text_align") {
        put("textAlign", json!(a.to_lowercase()));
    }
    if let Some(f) = s("pref_novel_reader_font_family") {
        let f = match f.to_lowercase().as_str() {
            "sans_serif" | "sansserif" => "sans".to_string(),
            "monospace" => "mono".to_string(),
            other => other.to_string(),
        };
        put("fontFamily", json!(f));
    }
    out
}

/// Old theme names (an enum) to this app's theme ids. The old default was Kizuna's own.
fn app_theme(old: &str) -> Option<&'static str> {
    Some(match old {
        "DEFAULT" | "MONET" | "DARK_BLUE" | "HOT_PINK" | "BLUE" => "kizuna",
        "CATPPUCCIN" => "catppuccin",
        "GREEN_APPLE" => "green-apple",
        "LAVENDER" => "lavender",
        "MIDNIGHT_DUSK" => "midnight-dusk",
        "NORD" => "nord",
        "STRAWBERRY_DAIQUIRI" => "strawberry",
        "TAKO" => "tako",
        "TEALTURQUOISE" => "teal-turqoise",
        "TIDAL_WAVE" => "tidal-wave",
        "YINYANG" => "yin-yang",
        "YOTSUBA" => "yotsuba",
        "TOKYONIGHT" => "tokyo-night",
        "MONOCHROME" => "monochrome",
        _ => return None,
    })
}

/// Android's SharedPreferences XML: `<string name="k">v</string>`, `<boolean name="k" value="true" />`,
/// `<int …/>`, `<long …/>`, `<float …/>`.
fn parse_prefs(xml: &str) -> HashMap<String, Value> {
    let mut out = HashMap::new();
    let attr = |tag: &str, name: &str| -> Option<String> {
        let key = format!("{name}=\"");
        let start = tag.find(&key)? + key.len();
        let end = tag[start..].find('"')? + start;
        Some(unescape(&tag[start..end]))
    };
    let mut rest = xml;
    while let Some(open) = rest.find('<') {
        rest = &rest[open + 1..];
        let Some(close) = rest.find('>') else { break };
        let tag = &rest[..close];
        let kind = tag.split_whitespace().next().unwrap_or("");
        let Some(name) = attr(tag, "name") else { continue };
        match kind {
            "string" if !tag.ends_with('/') => {
                let body = &rest[close + 1..];
                if let Some(end) = body.find("</string>") {
                    out.insert(name, json!(unescape(&body[..end])));
                }
            }
            "boolean" => {
                if let Some(v) = attr(tag, "value") {
                    out.insert(name, json!(v == "true"));
                }
            }
            "int" | "long" => {
                if let Some(v) = attr(tag, "value").and_then(|v| v.parse::<i64>().ok()) {
                    out.insert(name, json!(v));
                }
            }
            "float" => {
                if let Some(v) = attr(tag, "value").and_then(|v| v.parse::<f64>().ok()) {
                    out.insert(name, json!((v * 100.0).round() / 100.0));
                }
            }
            _ => {}
        }
    }
    out
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&#10;", "\n").replace("&amp;", "&")
}

/// The old app's download folder (a folder the user picked, as a content:// tree URI), if set.
pub fn storage_dir(db: &Path) -> Option<String> {
    let text = std::fs::read_to_string(find_prefs(db)?).ok()?;
    parse_prefs(&text).get("__APP_STATE_storage_dir").and_then(Value::as_str).map(str::to_string)
}

/// Whether the move already happened on this install.
pub fn done(db: &Db) -> Result<bool> {
    Ok(db.settings()?.get(DONE_KEY).is_some_and(|v| !v.is_null()))
}

pub fn mark_done(db: &Db) -> Result<()> {
    db.set_setting(DONE_KEY, &json!(crate::db::now_ms()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The old app's tables (from its .sq files, column types without SQLDelight's adapters).
    const OLD_SCHEMA: &str = "
        CREATE TABLE manga(id INTEGER NOT NULL PRIMARY KEY, source_id INTEGER NOT NULL, remote_url TEXT NOT NULL,
            remote_title TEXT NOT NULL, remote_author TEXT, remote_artist TEXT, remote_description TEXT, remote_genre TEXT,
            remote_status INTEGER NOT NULL, remote_cover TEXT, remote_update_strategy INTEGER NOT NULL, remote_memo BLOB NOT NULL,
            user_favorite_at INTEGER, user_notes TEXT NOT NULL, user_reader_flags INTEGER NOT NULL, user_chapter_flags INTEGER NOT NULL,
            state_chapter_last_update INTEGER, state_chapter_next_update INTEGER, state_chapter_fetch_interval INTEGER NOT NULL,
            state_cover_last_modified INTEGER, state_initialized INTEGER NOT NULL, UNIQUE(source_id, remote_url));
        CREATE TABLE chapter(id INTEGER NOT NULL PRIMARY KEY, manga_id INTEGER NOT NULL, remote_url TEXT NOT NULL,
            remote_name TEXT NOT NULL, remote_scanlator TEXT, remote_chapter_number REAL NOT NULL, remote_date_upload INTEGER,
            remote_order INTEGER NOT NULL, remote_memo BLOB NOT NULL, user_read INTEGER NOT NULL, user_bookmark INTEGER NOT NULL,
            user_last_page_read INTEGER NOT NULL, state_date_fetch INTEGER NOT NULL, UNIQUE(manga_id, remote_url));
        CREATE TABLE history(id INTEGER NOT NULL PRIMARY KEY, manga_id INTEGER NOT NULL, chapter_id INTEGER NOT NULL UNIQUE,
            read_at INTEGER, read_duration INTEGER NOT NULL);
        CREATE TABLE category(id INTEGER NOT NULL PRIMARY KEY, name TEXT NOT NULL, `order` INTEGER NOT NULL UNIQUE, flags INTEGER NOT NULL);
        CREATE TABLE manga_category(manga_id INTEGER NOT NULL, category_id INTEGER NOT NULL, UNIQUE(manga_id, category_id));
        CREATE TABLE novel_chapter_progress(chapter_id INTEGER NOT NULL PRIMARY KEY, progress INTEGER NOT NULL);
        CREATE TABLE extension_store(index_url TEXT NOT NULL PRIMARY KEY, name TEXT NOT NULL, badge_label TEXT NOT NULL,
            signing_key TEXT NOT NULL, contact_website TEXT NOT NULL, contact_discord TEXT, is_legacy INTEGER NOT NULL,
            extension_list_url TEXT);
        CREATE TABLE excluded_scanlator(manga_id INTEGER NOT NULL, scanlator TEXT NOT NULL, UNIQUE(manga_id, scanlator));
        CREATE TABLE source(id INTEGER NOT NULL PRIMARY KEY, name TEXT NOT NULL, language TEXT NOT NULL);
    ";

    #[test]
    fn moves_an_old_library() {
        let root = std::env::temp_dir().join(format!("kizuna-legacy-{}", crate::db::now_ms()));
        let old = root.join("databases").join("tachiyomi.db");
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        {
            let c = Connection::open(&old).unwrap();
            c.execute_batch(OLD_SCHEMA).unwrap();
            c.execute_batch(
                "INSERT INTO category VALUES (0, '', 0, 0), (1, 'Reading', 1, 0);
                 INSERT INTO source VALUES (42, 'Royal Road', 'en'), (7, 'MangaDex', 'en');
                 INSERT INTO extension_store VALUES ('https://repo.example/index.min.json', 'Repo', '', 'k', 'w', NULL, 0, NULL);
                 -- a novel in the library, a manga in the library, and one only in history
                 INSERT INTO manga VALUES (1, 42, '/fiction/1', 'Mother of Learning', 'nobody103', NULL, 'Time loop.', 'Fantasy, Magic',
                     2, 'http://c/1.jpg', 0, X'7B7D', 1700000000000, 'Great', 0, 0, NULL, NULL, 0, NULL, 1);
                 INSERT INTO manga VALUES (2, 7, '/title/2', 'Some Manga', NULL, 'Artist', NULL, '', 1, NULL, 0, X'7B7D',
                     1700000001000, '', 0, 0, NULL, NULL, 0, NULL, 0);
                 INSERT INTO manga VALUES (3, 7, '/title/3', 'Read Once', NULL, NULL, NULL, NULL, 1, NULL, 0, X'7B7D',
                     NULL, '', 0, 0, NULL, NULL, 0, NULL, 0);
                 INSERT INTO manga_category VALUES (1, 1), (1, 0);
                 INSERT INTO chapter VALUES (10, 1, '/c/1', 'Chapter 1', NULL, 1, 0, 1, X'7B7D', 1, 0, 0, 0),
                                            (11, 1, '/c/2', 'Chapter 2', NULL, 2, 0, 0, X'7B7D', 0, 1, 37, 0),
                                            (20, 2, '/m/1', 'Ch. 1', 'Group A', 1, 0, 0, X'7B7D', 0, 0, 5, 0),
                                            (30, 3, '/m/9', 'Ch. 9', NULL, 9, 0, 0, X'7B7D', 1, 0, 0, 0);
                 INSERT INTO novel_chapter_progress VALUES (11, 42);
                 INSERT INTO history VALUES (1, 1, 11, 1700000500000, 600000), (2, 3, 30, 1700000600000, 0);
                 INSERT INTO excluded_scanlator VALUES (2, 'Group B');",
            )
            .unwrap();
        }
        let shared = root.join("shared_prefs");
        std::fs::create_dir_all(&shared).unwrap();
        std::fs::write(
            shared.join("app.kizuna_preferences.xml"),
            r#"<map><string name="pref_app_theme">NORD</string><int name="pref_novel_reader_font_size" value="20" /></map>"#,
        )
        .unwrap();

        assert_eq!(find_db(&root.join("files")), Some(old.clone()));
        let legacy = read(&old, &root.join("tmp")).unwrap();
        assert_eq!(legacy.backup.manga.len(), 3);
        assert_eq!(legacy.backup.repos, vec!["https://repo.example/index.min.json".to_string()]);

        let db = Db::open(&root.join("new.db")).unwrap();
        let kinds = crate::backup::SourceKinds {
            novel: ["42".to_string()].into(),
            installed_novel: ["42".to_string()].into(),
            installed_manga: ["7".to_string()].into(),
        };
        let (sum, _) = crate::backup::import(&db, &legacy.backup, &kinds).unwrap();
        assert_eq!((sum.novels, sum.manga, sum.history, sum.categories_created), (1, 2, 2, 1));
        let excluded = apply_extras(&db, &legacy).unwrap();

        let novel = db.novel_by_source_url("42", "/fiction/1").unwrap().unwrap();
        let chapters = db.chapters(novel).unwrap();
        let c2 = chapters.iter().find(|c| c.url == "/c/2").unwrap();
        assert!(c2.bookmark && !c2.read);
        assert_eq!((c2.last_paragraph, c2.progress), (37, 42));
        assert!(chapters.iter().find(|c| c.url == "/c/1").unwrap().read);
        assert_eq!(db.novel_custom(novel).unwrap().notes.as_deref(), Some("Great"));
        let manga = db.novel_by_source_url("7", "/title/2").unwrap().unwrap();
        assert_eq!(excluded.get(&manga.to_string()), Some(&vec!["Group B".to_string()]));
        assert_eq!(db.usage("2000-01-01").unwrap().total, 600);
        let lib: Vec<String> = db.library().unwrap().into_iter().map(|i| i.novel.title).collect();
        assert!(lib.contains(&"Mother of Learning".to_string()) && lib.contains(&"Some Manga".to_string()));
        assert!(!lib.contains(&"Read Once".to_string()));

        let prefs = read_prefs(&old);
        assert_eq!(prefs["appTheme"], json!("nord"));
        assert_eq!(prefs["fontSize"], json!(20));

        // Running it again changes nothing.
        let (again, _) = crate::backup::import(&db, &read(&old, &root.join("tmp")).unwrap().backup, &kinds).unwrap();
        assert_eq!(again.categories_created, 0);
        assert_eq!(db.chapters(novel).unwrap().len(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn reads_shared_prefs() {
        let xml = r#"<?xml version='1.0' encoding='utf-8' standalone='yes' ?>
<map>
    <string name="pref_theme_mode_key">DARK</string>
    <string name="pref_app_theme">GREEN_APPLE</string>
    <boolean name="pref_theme_dark_amoled_key" value="true" />
    <int name="pref_novel_reader_font_size" value="19" />
    <float name="pref_novel_reader_line_spacing" value="1.6" />
    <string name="pref_novel_reader_font_family">SANS_SERIF</string>
    <string name="__APP_STATE_storage_dir">content://x/tree/primary%3AKizuna</string>
</map>"#;
        let p = parse_prefs(xml);
        assert_eq!(p["pref_theme_mode_key"], json!("DARK"));
        assert_eq!(p["pref_theme_dark_amoled_key"], json!(true));
        assert_eq!(p["pref_novel_reader_font_size"], json!(19));
        assert_eq!(p["pref_novel_reader_line_spacing"], json!(1.6));
        assert_eq!(app_theme("GREEN_APPLE"), Some("green-apple"));
    }
}
