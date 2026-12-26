//! Two databases stand for two devices; `clock` sets the time the triggers note.

use super::*;
use crate::db::Db;
use crate::plugins::ChapterItem;

struct Device {
    db: Db,
    path: std::path::PathBuf,
}

impl Drop for Device {
    fn drop(&mut self) {
        for ext in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{ext}", self.path.display()));
        }
    }
}

fn device(name: &str) -> Device {
    let path = std::env::temp_dir().join(format!(
        "kizuna-sync-{name}-{}-{}.db",
        std::process::id(),
        std::thread::current().name().unwrap_or("t").replace("::", "-")
    ));
    let _ = std::fs::remove_file(&path);
    Device { db: Db::open(&path).unwrap(), path }
}

fn clock(d: &Device, ms: i64) {
    d.db.transaction(|tx| Ok(tx.execute("INSERT OR REPLACE INTO sync_meta (k, v) VALUES ('clock', ?1)", [ms])?)).unwrap();
}

fn ch(url: &str) -> ChapterItem {
    ChapterItem { name: url.into(), url: url.into(), chapter_number: -1.0, date_upload: 0, locked: false, memo: None, scanlator: None }
}

/// A library title with chapters c1..c3.
fn title(d: &Device) -> i64 {
    let id = d.db.upsert_listed("src", "/t", "Title", Some("http://c/t.jpg"), "novel").unwrap();
    d.db.set_favorite(id, true).unwrap();
    d.db.sync_chapters(id, &[ch("c1"), ch("c2"), ch("c3")]).unwrap();
    id
}

fn chapter(d: &Device, novel: i64, url: &str) -> crate::db::Chapter {
    d.db.chapters(novel).unwrap().into_iter().find(|c| c.url == url).unwrap()
}

fn novel_id(d: &Device) -> Option<i64> {
    d.db.novel_by_source_url("src", "/t").unwrap()
}

/// `from`'s file, through bytes like the real thing.
fn send(from: &Device, to: &Device) -> Merged {
    let file = encode(&from.db.sync_snapshot().unwrap()).unwrap();
    to.db.sync_merge(&decode(&file).unwrap()).unwrap()
}

#[test]
fn a_new_device_gets_the_library_and_the_reading_state() {
    let phone = device("new-phone");
    let pc = device("new-pc");
    clock(&phone, 1000);
    let id = title(&phone);
    let cat = phone.db.create_category("Action").unwrap();
    phone.db.set_novel_categories(id, &[cat.id]).unwrap();
    let [c1, c2, c3] = ["c1", "c2", "c3"].map(|u| chapter(&phone, id, u).id);
    phone.db.set_read(&[c1], true).unwrap();
    phone.db.set_bookmark(&[c2], true).unwrap();
    phone.db.save_progress(c3, 42, 30, false).unwrap();

    let merged = send(&phone, &pc);
    assert!(merged.any());
    // In the library, in its category; chapters come once its list loads.
    let pid = novel_id(&pc).expect("title created");
    let lib = pc.db.library().unwrap();
    assert_eq!(lib.len(), 1);
    assert_eq!(pc.db.categories().unwrap().iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Action"]);
    assert_eq!(pc.db.novel_categories(pid).unwrap().len(), 1);
    assert!(pc.db.chapters(pid).unwrap().is_empty());

    pc.db.sync_chapters(pid, &[ch("c1"), ch("c2"), ch("c3"), ch("c4")]).unwrap();
    assert!(chapter(&pc, pid, "c1").read);
    assert!(chapter(&pc, pid, "c2").bookmark);
    let c3 = chapter(&pc, pid, "c3");
    assert_eq!((c3.last_paragraph, c3.progress), (42, 30));
    assert!(!chapter(&pc, pid, "c4").read);
    assert!(pc.db.history_of(pid).unwrap().contains_key(&c3.id));

    // Nothing new the second time, both ways.
    assert!(!send(&phone, &pc).any());
    assert!(!send(&pc, &phone).any());
}

#[test]
fn unread_and_removal_sync_and_newer_wins() {
    let phone = device("lww-phone");
    let pc = device("lww-pc");
    clock(&phone, 1000);
    let id = title(&phone);
    let c1 = chapter(&phone, id, "c1").id;
    phone.db.set_read(&[c1], true).unwrap();
    send(&phone, &pc);
    let pid = novel_id(&pc).unwrap();
    pc.db.sync_chapters(pid, &[ch("c1"), ch("c2"), ch("c3")]).unwrap();
    assert!(chapter(&pc, pid, "c1").read);

    // Later on the PC: unread, and out of the library.
    clock(&pc, 2000);
    pc.db.set_read(&[chapter(&pc, pid, "c1").id], false).unwrap();
    pc.db.set_favorite(pid, false).unwrap();
    // Earlier on the phone (its clock is behind): a bookmark, a separate value, still counts.
    clock(&phone, 1500);
    phone.db.set_bookmark(&[c1], true).unwrap();

    send(&pc, &phone);
    send(&phone, &pc);
    for (d, nid) in [(&phone, id), (&pc, pid)] {
        let c = chapter(d, nid, "c1");
        assert!(!c.read, "unread is newer");
        assert!(c.bookmark, "the bookmark is a separate value");
        assert!(d.db.library().unwrap().is_empty(), "removed from the library");
    }

    // An older read mark doesn't come back.
    clock(&phone, 1800);
    let stale = phone.db.sync_snapshot().unwrap();
    assert!(!pc.db.sync_merge(&stale).unwrap().any());
}

#[test]
fn merged_values_keep_their_time() {
    let phone = device("time-phone");
    let pc = device("time-pc");
    clock(&phone, 1000);
    let id = title(&phone);
    phone.db.set_read(&[chapter(&phone, id, "c2").id], true).unwrap();
    clock(&pc, 9000);
    send(&phone, &pc);
    let pid = novel_id(&pc).unwrap();
    pc.db.sync_chapters(pid, &[ch("c1"), ch("c2"), ch("c3")]).unwrap();
    let snap = pc.db.sync_snapshot().unwrap();
    let t = snap.titles.iter().find(|t| t.url == "/t").unwrap();
    assert_eq!(t.favorite_at, 1000, "not the PC's clock");
    let c2 = t.chapters.iter().find(|c| c.url == "c2").unwrap();
    assert_eq!((c2.read, c2.read_at), (true, 1000));
}

#[test]
fn what_was_there_before_sync_is_merged_in() {
    let phone = device("seed-phone");
    let id = title(&phone);
    phone.db.set_read(&[chapter(&phone, id, "c1").id], true).unwrap();
    // As if those were made before sync existed.
    phone
        .db
        .transaction(|tx| {
            tx.execute_batch("DELETE FROM sync_novels; DELETE FROM sync_chapters; DELETE FROM sync_categories; DELETE FROM sync_meta WHERE k = 'seeded';")?;
            install(tx)
        })
        .unwrap();
    let snap = phone.db.sync_snapshot().unwrap();
    let t = &snap.titles[0];
    assert_eq!((t.favorite, t.favorite_at), (true, 1));
    assert_eq!(t.chapters.len(), 1);
    assert!(t.chapters[0].read && t.chapters[0].read_at >= 1);

    let pc = device("seed-pc");
    send(&phone, &pc);
    assert_eq!(pc.db.library().unwrap().len(), 1);
}

#[test]
fn a_chapter_a_source_drops_and_brings_back_keeps_its_state() {
    let phone = device("drop-phone");
    let id = title(&phone);
    let c2 = chapter(&phone, id, "c2").id;
    phone.db.save_progress(c2, 7, 50, true).unwrap();
    // The source lists only c1 and c3 for a while: c2 goes, with its history row.
    phone.db.sync_chapters(id, &[ch("c1"), ch("c3")]).unwrap();
    let snap = phone.db.sync_snapshot().unwrap();
    let c = snap.titles[0].chapters.iter().find(|c| c.url == "c2").unwrap();
    assert!(c.last_read > 0, "losing the chapter isn't removing it from history");
    phone.db.sync_chapters(id, &[ch("c1"), ch("c2"), ch("c3")]).unwrap();
    let back = chapter(&phone, id, "c2");
    assert!(back.read);
    assert_eq!(back.last_paragraph, 7);
    assert!(phone.db.history_of(id).unwrap().contains_key(&back.id));
}

#[test]
fn history_removal_syncs() {
    let phone = device("hist-phone");
    let pc = device("hist-pc");
    clock(&phone, 1000);
    let id = title(&phone);
    phone.db.save_progress(chapter(&phone, id, "c1").id, 3, 10, false).unwrap();
    send(&phone, &pc);
    let pid = novel_id(&pc).unwrap();
    pc.db.sync_chapters(pid, &[ch("c1"), ch("c2"), ch("c3")]).unwrap();
    assert_eq!(pc.db.history_of(pid).unwrap().len(), 1);
    clock(&phone, 2000);
    phone.db.remove_history(id).unwrap();
    send(&phone, &pc);
    assert!(pc.db.history_of(pid).unwrap().is_empty());
}

#[test]
fn categories_rename_and_delete_sync() {
    let phone = device("cat-phone");
    let pc = device("cat-pc");
    clock(&phone, 1000);
    let id = title(&phone);
    let a = phone.db.create_category("Action").unwrap();
    let b = phone.db.create_category("Later").unwrap();
    phone.db.set_novel_categories(id, &[a.id]).unwrap();
    send(&phone, &pc);
    clock(&phone, 2000);
    phone.db.rename_category(a.id, "Fighting").unwrap();
    phone.db.delete_category(b.id).unwrap();
    send(&phone, &pc);
    let names: Vec<_> = pc.db.categories().unwrap().into_iter().map(|c| c.name).collect();
    assert_eq!(names, ["Fighting"]);
    let pid = novel_id(&pc).unwrap();
    let cats = pc.db.novel_categories(pid).unwrap();
    assert_eq!(cats, [pc.db.categories().unwrap()[0].id], "the title moved with the rename");
}

#[test]
fn files_read_back_the_same() {
    let phone = device("file-phone");
    let id = title(&phone);
    phone.db.set_read(&[chapter(&phone, id, "c1").id], true).unwrap();
    let snap = phone.db.sync_snapshot().unwrap();
    assert_eq!(decode(&encode(&snap).unwrap()).unwrap(), snap);
    let mut newer = snap.clone();
    newer.v = FORMAT + 1;
    assert!(decode(&encode(&newer).unwrap()).is_err());
}

#[test]
fn chapters_restored_already_read_are_noted() {
    let phone = device("restore-phone");
    let id = phone.db.upsert_listed("src", "/t", "Title", None, "novel").unwrap();
    phone
        .db
        .transaction(|tx| {
            Ok(tx.execute(
                "INSERT INTO chapters (novel_id, url, name, source_order, read, bookmark) VALUES (?1, 'c1', 'c1', 0, 1, 1)",
                [id],
            )?)
        })
        .unwrap();
    let snap = phone.db.sync_snapshot().unwrap();
    let c = &snap.titles[0].chapters[0];
    assert!(c.read && c.read_at > 0 && c.bookmark && c.bookmark_at > 0);
}

/// A restore-sized write with and without the triggers: `cargo test --lib sync -- --ignored --nocapture`.
#[test]
#[ignore]
fn restore_sized_write_timing() {
    for (with, bulky) in [(false, false), (true, false), (true, true)] {
        let d = device(&format!("time-{with}-{bulky}"));
        if !with {
            d.db.transaction(|tx| {
                let names: Vec<String> = tx
                    .prepare("SELECT name FROM sqlite_master WHERE type = 'trigger' AND name LIKE 'sync_%'")?
                    .query_map([], |r| r.get(0))?
                    .collect::<rusqlite::Result<_>>()?;
                for n in names {
                    tx.execute_batch(&format!("DROP TRIGGER {n}"))?;
                }
                Ok(())
            })
            .unwrap();
        }
        let t = std::time::Instant::now();
        d.db.transaction(|tx| bulk_if(tx, bulky, || {
            let mut novel = tx.prepare("INSERT INTO novels (source_id, url, title, favorite) VALUES ('s', ?1, 'T', 1)")?;
            let mut chapter = tx.prepare(
                "INSERT INTO chapters (novel_id, url, name, source_order, read, last_paragraph, progress) VALUES (?1, ?2, 'c', ?3, ?4, 0, 0)",
            )?;
            let mut hist = tx.prepare("INSERT INTO history (chapter_id, last_read) VALUES (?1, 5)")?;
            for n in 0..300 {
                novel.execute([format!("/n{n}")])?;
                let nid = tx.last_insert_rowid();
                for c in 0..333 {
                    chapter.execute(rusqlite::params![nid, format!("c{c}"), c, c < 200])?;
                    if c % 50 == 0 {
                        hist.execute([tx.last_insert_rowid()])?;
                    }
                }
            }
            Ok(())
        }))
        .unwrap();
        let ms = t.elapsed().as_millis();
        let t = std::time::Instant::now();
        let snap = d.db.sync_snapshot().unwrap();
        let bytes = encode(&snap).unwrap();
        eprintln!(
            "triggers {with}, bulk {bulky}: write {ms} ms; snapshot+encode {} ms, {} KB gz",
            t.elapsed().as_millis(),
            bytes.len() / 1024
        );
    }
}

fn bulk_if<T>(conn: &Connection, on: bool, f: impl FnOnce() -> Result<T>) -> Result<T> {
    if on { bulk(conn, f) } else { f() }
}

#[test]
fn a_bulk_write_is_noted_like_one_by_one() {
    let a = device("bulk-a");
    let b = device("bulk-b");
    for (d, bulky) in [(&a, false), (&b, true)] {
        clock(d, 1000);
        let id = title(d);
        let cat = d.db.create_category("Old").unwrap();
        d.db.set_novel_categories(id, &[cat.id]).unwrap();
        clock(d, 2000);
        d.db.transaction(|tx| {
            bulk_if(tx, bulky, || {
                tx.execute_batch(
                    "UPDATE chapters SET read = 1 WHERE url = 'c1';
                     UPDATE chapters SET bookmark = 1, last_paragraph = 4, progress = 20 WHERE url = 'c2';
                     INSERT INTO history (chapter_id, last_read) SELECT id, 1500 FROM chapters WHERE url = 'c3';
                     INSERT INTO categories (name, sort) VALUES ('New', 5);
                     DELETE FROM categories WHERE name = 'Old';
                     INSERT INTO novels (source_id, url, title, favorite) VALUES ('src', '/u', 'U', 1);",
                )?;
                Ok(())
            })
        })
        .unwrap();
    }
    let strip = |mut s: Snapshot| {
        s.device.clear();
        s.at = 0;
        s
    };
    assert_eq!(strip(a.db.sync_snapshot().unwrap()), strip(b.db.sync_snapshot().unwrap()));
}

/// Google Drive's app folder, in memory.
#[derive(Default)]
struct MemStore {
    files: std::cell::RefCell<Vec<(drive::RemoteFile, Vec<u8>)>>,
    writes: std::cell::Cell<u32>,
}

impl drive::Store for MemStore {
    fn list(&self) -> Result<Vec<drive::RemoteFile>> {
        Ok(self.files.borrow().iter().map(|f| f.0.clone()).collect())
    }
    fn download(&self, id: &str) -> Result<Vec<u8>> {
        Ok(self.files.borrow().iter().find(|f| f.0.id == id).unwrap().1.clone())
    }
    fn create(&self, name: &str, bytes: &[u8]) -> Result<drive::RemoteFile> {
        self.writes.set(self.writes.get() + 1);
        let f = drive::RemoteFile { id: format!("id{}", self.files.borrow().len()), name: name.into(), modified_time: format!("t{}", self.writes.get()) };
        self.files.borrow_mut().push((f.clone(), bytes.to_vec()));
        Ok(f)
    }
    fn update(&self, id: &str, bytes: &[u8]) -> Result<drive::RemoteFile> {
        self.writes.set(self.writes.get() + 1);
        let mut files = self.files.borrow_mut();
        let f = files.iter_mut().find(|f| f.0.id == id).unwrap();
        f.0.modified_time = format!("t{}", self.writes.get());
        f.1 = bytes.to_vec();
        Ok(f.0.clone())
    }
}

#[test]
fn sync_now_through_a_shared_folder() {
    let store = MemStore::default();
    let phone = device("drive-phone");
    let pc = device("drive-pc");
    clock(&phone, 1000);
    let id = title(&phone);
    phone.db.set_read(&[chapter(&phone, id, "c1").id], true).unwrap();

    let first = drive::sync(&phone.db, &store).unwrap();
    assert!(first.uploaded && first.devices == 0);
    let pc_first = drive::sync(&pc.db, &store).unwrap();
    assert_eq!((pc_first.devices, pc_first.read), (1, 1));
    assert_eq!(pc_first.merged.titles, 1);
    assert!(pc_first.uploaded, "the PC writes its own file");
    assert_eq!(pc.db.library().unwrap().len(), 1);

    // Nothing changed: nothing read, nothing written.
    let writes = store.writes.get();
    let again = drive::sync(&phone.db, &store).unwrap();
    assert_eq!(again.read, 1, "the PC's new file is read once");
    let quiet = drive::sync(&phone.db, &store).unwrap();
    assert_eq!((quiet.read, quiet.uploaded), (0, false));
    assert!(!drive::sync(&pc.db, &store).unwrap().uploaded);
    assert_eq!(store.writes.get(), writes + u32::from(again.uploaded));

    // A change on the PC reaches the phone.
    let pid = novel_id(&pc).unwrap();
    pc.db.sync_chapters(pid, &[ch("c1"), ch("c2"), ch("c3")]).unwrap();
    clock(&pc, 5000);
    pc.db.set_bookmark(&[chapter(&pc, pid, "c3").id], true).unwrap();
    assert!(drive::sync(&pc.db, &store).unwrap().uploaded);
    let got = drive::sync(&phone.db, &store).unwrap();
    assert_eq!(got.merged.chapters, 1);
    assert!(chapter(&phone, id, "c3").bookmark);
    assert!(drive::last_sync(&phone.db).unwrap().is_some());
}

#[test]
fn source_names_travel_with_the_titles() {
    let store = MemStore::default();
    let phone = device("names-phone");
    let pc = device("names-pc");
    let id = title(&phone);
    let _ = id;
    let src = "src".to_string();
    let names: std::collections::HashMap<String, String> =
        [(src.clone(), "Royal Road".to_string()), ("unused".to_string(), "Not in the library".to_string())].into();
    drive::sync_with(&phone.db, &store, &names).unwrap();
    let (_, got) = drive::sync_with(&pc.db, &store, &Default::default()).unwrap();
    assert_eq!(got.get(&src).map(String::as_str), Some("Royal Road"));
    assert!(!got.contains_key("unused"), "only the sources the titles use");
}
