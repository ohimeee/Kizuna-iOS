//! Migration: move a library title to another source (Mihon's "Migrate"). The target is a novel
//! row like any browsed title; this copies the library state onto it: in the library, date added,
//! categories, read chapters, bookmarks and reading history. Chapters are matched by chapter
//! number (from the source, or read from the name when the source gives none), else by name.
use crate::db::{Chapter, Db};
use anyhow::Result;
use rusqlite::params;
use serde::Serialize;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// Copy read chapters, bookmarks and history.
    pub chapters: bool,
    /// Copy the category set.
    pub categories: bool,
    /// Take the old title out of the library ("Migrate"; false = "Copy", both stay).
    pub remove_old: bool,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    /// Target chapters marked read.
    pub read: usize,
    pub bookmarks: usize,
    pub history: usize,
}

/// The number of a chapter: the source's own when it gave one, else read from the name
/// ("Chapter 12", "Ch. 12.5", "Episode 3", "12 - Title"). None when there's nothing to go on.
pub fn chapter_key(number: f64, name: &str) -> Option<f64> {
    if number >= 0.0 {
        return Some(number);
    }
    let lower = name.to_lowercase();
    for word in ["chapter", "episode", "ch.", "ch ", "ep.", "ep ", "#"] {
        let mut from = 0;
        while let Some(i) = lower[from..].find(word) {
            let start = from + i + word.len();
            if let Some(n) = leading_number(&lower[start..]) {
                return Some(n);
            }
            from = start;
        }
    }
    leading_number(&lower)
}

/// A number at the start of `s` (after spaces, ':' or '-'), like "12", "12.5".
fn leading_number(s: &str) -> Option<f64> {
    let s = s.trim_start_matches(|c: char| c.is_whitespace() || c == ':' || c == '-' || c == '.');
    let end = s.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(s.len());
    let digits = s[..end].trim_end_matches('.');
    if digits.is_empty() || !digits.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

fn name_key(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// Which target chapters get what, worked out from the two lists (no database).
#[derive(Debug, Default, PartialEq)]
pub struct Plan {
    pub read: Vec<i64>,
    pub bookmark: Vec<i64>,
    /// (target chapter, last_read)
    pub history: Vec<(i64, i64)>,
}

/// `old_history` is last_read per old chapter id. Like Mihon, every target chapter up to the
/// highest chapter number read on the old source is marked read (sources split and number
/// chapters differently); bookmarks and history go to the matching chapter only.
pub fn plan(old: &[Chapter], target: &[Chapter], old_history: &HashMap<i64, i64>) -> Plan {
    let key = |c: &Chapter| chapter_key(c.chapter_number, &c.name);
    let mut by_number: HashMap<u64, i64> = HashMap::new();
    let mut by_name: HashMap<String, i64> = HashMap::new();
    for c in target {
        if let Some(k) = key(c) {
            by_number.entry(k.to_bits()).or_insert(c.id);
        }
        by_name.entry(name_key(&c.name)).or_insert(c.id);
    }
    let find = |c: &Chapter| -> Option<i64> {
        key(c).and_then(|k| by_number.get(&k.to_bits()).copied()).or_else(|| by_name.get(&name_key(&c.name)).copied())
    };

    let mut p = Plan::default();
    let max_read = old.iter().filter(|c| c.read).filter_map(key).fold(None, |m: Option<f64>, k| Some(m.map_or(k, |m| m.max(k))));
    let mut read: std::collections::HashSet<i64> = std::collections::HashSet::new();
    if let Some(max) = max_read {
        for c in target {
            if !c.read && key(c).is_some_and(|k| k <= max) {
                read.insert(c.id);
            }
        }
    }
    for c in old {
        let Some(t) = find(c) else { continue };
        if c.read && !target.iter().any(|x| x.id == t && x.read) {
            read.insert(t);
        }
        if c.bookmark {
            p.bookmark.push(t);
        }
        if let Some(&at) = old_history.get(&c.id) {
            p.history.push((t, at));
        }
    }
    p.read = read.into_iter().collect();
    p.read.sort_unstable();
    p.bookmark.sort_unstable();
    p.bookmark.dedup();
    p
}

/// Applies a migration from `from` to `to`. The target's chapter list must already be fetched.
pub fn migrate(db: &Db, from: i64, to: i64, opts: Options) -> Result<Outcome> {
    anyhow::ensure!(from != to, "that's the same title");
    let old_novel = db.novel(from)?;
    let old = db.chapters(from)?;
    let target = db.chapters(to)?;
    let history = db.history_of(from)?;
    let plan = if opts.chapters { plan(&old, &target, &history) } else { Plan::default() };
    let categories = if opts.categories { Some(db.novel_categories(from)?) } else { None };
    db.transaction(|tx| {
        // In the library, keeping the old title's date added.
        tx.execute(
            "UPDATE novels SET favorite = 1, date_added = CASE WHEN ?2 > 0 THEN ?2 ELSE date_added END WHERE id = ?1",
            params![to, old_novel.date_added],
        )?;
        if let Some(cats) = &categories {
            tx.execute("DELETE FROM novel_categories WHERE novel_id = ?1", params![to])?;
            for c in cats {
                tx.execute("INSERT OR IGNORE INTO novel_categories (novel_id, category_id) VALUES (?1, ?2)", params![to, c])?;
            }
        }
        for id in &plan.read {
            tx.execute("UPDATE chapters SET read = 1, progress = 100 WHERE id = ?1", params![id])?;
        }
        for id in &plan.bookmark {
            tx.execute("UPDATE chapters SET bookmark = 1 WHERE id = ?1", params![id])?;
        }
        for (id, at) in &plan.history {
            tx.execute(
                "INSERT INTO history (chapter_id, last_read) VALUES (?1, ?2)
                 ON CONFLICT(chapter_id) DO UPDATE SET last_read = MAX(last_read, excluded.last_read)",
                params![id, at],
            )?;
        }
        if opts.remove_old {
            tx.execute("UPDATE novels SET favorite = 0 WHERE id = ?1", params![from])?;
        }
        Ok(())
    })?;
    Ok(Outcome { read: plan.read.len(), bookmarks: plan.bookmark.len(), history: plan.history.len() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ch(id: i64, name: &str, number: f64, read: bool, bookmark: bool) -> Chapter {
        let mut c = Chapter::test(id, 1, name);
        c.chapter_number = number;
        c.read = read;
        c.bookmark = bookmark;
        c
    }

    #[test]
    fn reads_numbers_from_names() {
        assert_eq!(chapter_key(-1.0, "Chapter 12: The Fall"), Some(12.0));
        assert_eq!(chapter_key(-1.0, "Vol. 2 Ch. 12.5"), Some(12.5));
        assert_eq!(chapter_key(-1.0, "Episode 3"), Some(3.0));
        assert_eq!(chapter_key(-1.0, "12 - Homecoming"), Some(12.0));
        assert_eq!(chapter_key(-1.0, "Prologue"), None);
        assert_eq!(chapter_key(-1.0, "Chapter. 7"), Some(7.0));
        assert_eq!(chapter_key(4.0, "Chapter 9"), Some(4.0));
    }

    #[test]
    fn plans_read_bookmarks_and_history() {
        let old = vec![
            ch(1, "Prologue", -1.0, true, false),
            ch(2, "Chapter 1", -1.0, true, true),
            ch(3, "Chapter 2", -1.0, true, false),
            ch(4, "Chapter 3", -1.0, false, true),
        ];
        let target = vec![
            ch(10, "Prologue", -1.0, false, false),
            ch(11, "Ch. 1", 1.0, false, false),
            ch(12, "Ch. 1.5 (extra)", 1.5, false, false),
            ch(13, "Ch. 2", 2.0, false, false),
            ch(14, "Ch. 3", 3.0, false, false),
        ];
        let history = HashMap::from([(3, 500), (1, 100)]);
        let p = plan(&old, &target, &history);
        // everything up to chapter 2 (incl. the extra 1.5 the old source didn't have), and the
        // prologue by name
        assert_eq!(p.read, vec![10, 11, 12, 13]);
        assert_eq!(p.bookmark, vec![11, 14]);
        let mut h = p.history.clone();
        h.sort();
        assert_eq!(h, vec![(10, 100), (13, 500)]);
    }

    #[test]
    fn migrates_in_the_database() {
        use crate::plugins::ChapterItem;
        let dir = std::env::temp_dir().join(format!("kizuna-migrate-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.db");
        let _ = std::fs::remove_file(&path);
        let db = Db::open(&path).unwrap();
        let item = |n: &str, num: f64| ChapterItem { name: n.into(), url: format!("/{n}"), chapter_number: num, date_upload: 0, locked: false, memo: None, scanlator: None };
        let a = db.upsert_listed("old-src", "/a", "Title", None, "novel").unwrap();
        let b = db.upsert_listed("new-src", "/b", "Title", None, "novel").unwrap();
        db.sync_chapters(a, &[item("Chapter 1", -1.0), item("Chapter 2", -1.0)]).unwrap();
        db.sync_chapters(b, &[item("Ch 1", 1.0), item("Ch 2", 2.0), item("Ch 3", 3.0)]).unwrap();
        db.set_favorite(a, true).unwrap();
        let cat = db.create_category("Reading").unwrap();
        db.set_novel_categories(a, &[cat.id]).unwrap();
        let old = db.chapters(a).unwrap();
        let c1 = old.iter().find(|c| c.name == "Chapter 1").unwrap().id;
        db.save_progress(c1, 0, 100, true).unwrap();

        let out = migrate(&db, a, b, Options { chapters: true, categories: true, remove_old: true }).unwrap();
        assert_eq!(out, Outcome { read: 1, bookmarks: 0, history: 1 });
        assert!(db.novel(b).unwrap().favorite);
        assert!(!db.novel(a).unwrap().favorite);
        assert_eq!(db.novel_categories(b).unwrap(), vec![cat.id]);
        let read: Vec<String> = db.chapters(b).unwrap().into_iter().filter(|c| c.read).map(|c| c.name).collect();
        assert_eq!(read, vec!["Ch 1".to_string()]);
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clear_unlisted_keeps_library_downloads_and_read() {
        use crate::plugins::ChapterItem;
        let dir = std::env::temp_dir().join(format!("kizuna-clear-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.db");
        let _ = std::fs::remove_file(&path);
        let db = Db::open(&path).unwrap();
        let item = |n: &str| ChapterItem { name: n.into(), url: format!("/{n}"), chapter_number: -1.0, date_upload: 0, locked: false, memo: None, scanlator: None };
        let lib = db.upsert_listed("s", "/lib", "Lib", None, "novel").unwrap();
        db.set_favorite(lib, true).unwrap();
        let read = db.upsert_listed("s", "/read", "Read", None, "novel").unwrap();
        db.sync_chapters(read, &[item("c1")]).unwrap();
        db.save_progress(db.chapters(read).unwrap()[0].id, 0, 10, false).unwrap();
        let dl = db.upsert_listed("s", "/dl", "Dl", None, "novel").unwrap();
        db.sync_chapters(dl, &[item("c1")]).unwrap();
        db.set_download_path(db.chapters(dl).unwrap()[0].id, Some("x/y")).unwrap();
        let _junk = db.upsert_listed("s", "/junk", "Junk", None, "novel").unwrap();

        assert_eq!(db.clear_unlisted(true).unwrap(), 1);
        assert!(db.novel(read).is_ok());
        assert_eq!(db.clear_unlisted(false).unwrap(), 1);
        assert!(db.novel(read).is_err());
        assert!(db.novel(lib).is_ok() && db.novel(dl).is_ok());
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nothing_read_marks_nothing() {
        let old = vec![ch(1, "Chapter 1", -1.0, false, false)];
        let target = vec![ch(10, "Chapter 1", -1.0, false, false)];
        assert_eq!(plan(&old, &target, &HashMap::new()), Plan::default());
    }
}
