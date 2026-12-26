//! Moving the old Kotlin Kizuna's downloads in (see legacy.rs for the library). The old app saved
//! downloads in a folder the user picked (a Storage Access Framework tree), laid out Mihon's way:
//!
//!   <folder>/downloads/<source name (LANG)>/<title>/<chapter>/001.jpg …   manga pages
//!   <folder>/downloads/<source name (LANG)>/<title>/<chapter>.cbz         manga as CBZ
//!   <folder>/downloads/<source name (LANG)>/<title>/<chapter>/chapter.txt novels
//!
//! It never stored which folder is which chapter: it found them by name. So this rebuilds every
//! name the old app may have used for a chapter (its current rule and the older ones, with and
//! without its "chapter name hash" and "ASCII-only names" options), matches the listing against
//! the old database's titles and chapters, and copies the matches into this app's downloads
//! folder under this app's names. Android code lists and copies (Rust can't open a SAF tree);
//! this module only decides what goes where. The old folder is left as it is.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result};
use serde::Deserialize;

use crate::backup::{BManga, Backup};
use crate::db::Db;

/// The old app's limit for a file name, in UTF-8 bytes (DiskUtil.MAX_FILE_NAME_BYTES).
const MAX_FILE_NAME_BYTES: usize = 240;

/// `DiskUtil.buildValidFilename`: trims dots and spaces, replaces characters FAT can't hold with
/// `_` (or, ASCII-only, every non-ASCII character with its UTF-8 bytes in hex) and cuts the name
/// to `max_bytes` UTF-8 bytes without splitting a character.
pub fn build_valid_filename(orig: &str, max_bytes: usize, disallow_non_ascii: bool) -> String {
    let name = orig.trim_matches(['.', ' ']);
    if name.is_empty() {
        return "(invalid)".into();
    }
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if disallow_non_ascii && c as u32 >= 0x80 {
            if c as u32 > 0xFFFF {
                // Kotlin walks UTF-16 units; each half of a surrogate pair encodes as "?".
                out.push_str("3f3f");
            } else {
                let mut buf = [0u8; 4];
                for b in c.encode_utf8(&mut buf).bytes() {
                    out.push_str(&format!("{b:02x}"));
                }
            }
        } else if (c as u32) < 0x20 || matches!(c, '"' | '*' | '/' | ':' | '<' | '>' | '?' | '\\' | '|' | '\u{7f}') {
            out.push('_');
        } else {
            out.push(c);
        }
    }
    truncate_bytes(&out, max_bytes)
}

fn truncate_bytes(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}

/// Every folder name (without `.cbz`) the old app may have saved a chapter under
/// (`DownloadProvider.getValidChapterDirNames`).
pub fn chapter_dir_names(name: &str, scanlator: Option<&str>, url: &str) -> Vec<String> {
    let name = if name.trim().is_empty() { "Chapter" } else { name };
    let scan = scanlator.filter(|s| !s.trim().is_empty());
    let hash = format!("_{}", &format!("{:x}", md5::compute(url.as_bytes()))[..6]);
    let short = MAX_FILE_NAME_BYTES - 11; // room for the hash and ".cbz"
    let mut out: Vec<String> = Vec::new();
    let mut add = |n: String| {
        if !out.contains(&n) {
            out.push(n);
        }
    };
    // The oldest rule: scanlator and name together, full length, no hash.
    add(build_valid_filename(&scan.map_or(name.to_string(), |s| format!("{s}_{name}")), MAX_FILE_NAME_BYTES, false));
    for ascii in [false, true] {
        let joined = build_valid_filename(&scan.map_or(name.to_string(), |s| format!("{s}_{name}")), short, ascii);
        let chapter = build_valid_filename(name, short, ascii);
        let mut split = Vec::new();
        match scan {
            Some(s) => {
                split.push(format!("{}_{chapter}", build_valid_filename(s, MAX_FILE_NAME_BYTES, false)));
                if !s.contains('/') {
                    split.push(format!("{s}_{chapter}")); // 0.21.x didn't clean the scanlator
                }
            }
            None => split.push(chapter),
        }
        for base in std::iter::once(joined).chain(split) {
            add(format!("{base}{hash}"));
            add(base);
        }
    }
    out
}

// ---- the listing (from Android) ----------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct Listing {
    /// False when the folder has no `downloads` folder.
    pub found: bool,
    pub titles: Vec<ListedTitle>,
}

#[derive(Debug, Deserialize)]
pub struct ListedTitle {
    pub source: String,
    pub title: String,
    pub entries: Vec<Entry>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Entry {
    pub name: String,
    /// Document id in the tree, passed back to copy it.
    pub id: String,
    pub dir: bool,
    pub size: u64,
}

/// One chapter to copy.
#[derive(Debug, Clone)]
pub struct Job {
    pub novel_id: i64,
    pub chapter_id: i64,
    pub entry: Entry,
}

/// Whether a listed entry is a finished chapter: a folder (not one still downloading) or a CBZ.
fn usable(e: &Entry) -> bool {
    if e.dir { !e.name.ends_with("_tmp") } else { e.name.to_lowercase().ends_with(".cbz") }
}

/// The listed title folder that holds `m`'s downloads, if any.
fn title_folder<'a>(m: &BManga, sources: &HashMap<i64, String>, listing: &'a Listing) -> Option<&'a ListedTitle> {
    let names = [build_valid_filename(&m.title, MAX_FILE_NAME_BYTES, false), build_valid_filename(&m.title, MAX_FILE_NAME_BYTES, true)];
    let hits: Vec<&ListedTitle> = listing.titles.iter().filter(|t| names.iter().any(|n| n.eq_ignore_ascii_case(&t.title) || *n == t.title)).collect();
    // The source folder is `Source.toString()`, "<name> (<LANG>)" for extensions.
    let source = sources.get(&m.source).map(|s| build_valid_filename(s, MAX_FILE_NAME_BYTES, false).to_lowercase());
    match source {
        Some(src) => hits
            .iter()
            .copied()
            .find(|t| t.source.to_lowercase() == src || t.source.to_lowercase().starts_with(&format!("{src} (")))
            .or_else(|| (hits.len() == 1).then(|| hits[0])),
        None => (hits.len() == 1).then(|| hits[0]),
    }
}

/// Matches the listing against the old library and this app's database: one job per downloaded
/// chapter that isn't downloaded here yet.
pub fn plan(old: &Backup, listing: &Listing, db: &Db, already: impl Fn(i64) -> bool) -> Result<Vec<Job>> {
    let mut jobs = Vec::new();
    for m in &old.manga {
        let Some(folder) = title_folder(m, &old.sources, listing) else { continue };
        let Some(novel_id) = db.novel_by_source_url(&m.source.to_string(), &m.url)? else { continue };
        let ours: HashMap<String, i64> = db.chapters(novel_id)?.into_iter().map(|c| (c.url, c.id)).collect();
        let entries: HashMap<String, &Entry> = folder.entries.iter().filter(|e| usable(e)).map(|e| (e.name.to_lowercase(), e)).collect();
        let mut taken = std::collections::HashSet::new();
        for c in &m.chapters {
            let Some(&chapter_id) = ours.get(&c.url) else { continue };
            if already(chapter_id) {
                continue;
            }
            let hit = chapter_dir_names(&c.name, c.scanlator.as_deref(), &c.url)
                .into_iter()
                .flat_map(|n| [n.to_lowercase(), format!("{}.cbz", n.to_lowercase())])
                .find_map(|n| entries.get(&n).copied().filter(|e| !taken.contains(&e.id)));
            if let Some(e) = hit {
                taken.insert(e.id.clone());
                jobs.push(Job { novel_id, chapter_id, entry: e.clone() });
            }
        }
    }
    Ok(jobs)
}

// ---- after a copy ------------------------------------------------------------------------------

const IMAGE_EXT: [&str; 10] = ["jpg", "jpeg", "png", "webp", "gif", "avif", "jxl", "heif", "heic", "bmp"];

/// Turns a copied chapter (`part`, written by Android) into this app's layout at `dest`:
/// a CBZ is renamed; a novel folder gives up its `chapter.txt`; a manga folder's images move into
/// `dest` as `000.jpg`, `001.jpg`, … in reading order (other files are dropped).
pub fn finish(part: &Path, dest: &Path, novel: bool) -> Result<()> {
    if part.is_file() {
        std::fs::rename(part, dest)?;
        return Ok(());
    }
    if novel {
        let text = part.join("chapter.txt");
        anyhow::ensure!(text.is_file(), "no chapter.txt in the old download");
        std::fs::rename(&text, dest)?;
    } else {
        let mut pages: Vec<(String, String)> = std::fs::read_dir(part)?
            .flatten()
            .filter(|e| e.path().is_file())
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let ext = name.rsplit_once('.')?.1.to_lowercase();
                IMAGE_EXT.contains(&ext.as_str()).then_some((name, ext))
            })
            .collect();
        anyhow::ensure!(!pages.is_empty(), "no pages in the old download");
        pages.sort();
        std::fs::create_dir_all(dest)?;
        for (i, (name, ext)) in pages.iter().enumerate() {
            std::fs::rename(part.join(name), dest.join(format!("{i:03}.{ext}"))).with_context(|| format!("moving {name}"))?;
        }
    }
    std::fs::remove_dir_all(part)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_filenames_match_the_old_app() {
        assert_eq!(build_valid_filename(" .Re:Zero? ", 240, false), "Re_Zero_");
        assert_eq!(build_valid_filename("...", 240, false), "(invalid)");
        assert_eq!(build_valid_filename("é", 240, true), "c3a9");
        assert_eq!(build_valid_filename("ééé", 4, false), "éé");
    }

    #[test]
    fn chapter_names_cover_old_rules() {
        let names = chapter_dir_names("Ch. 1: Start", Some("Group/A"), "/c/1");
        assert_eq!(names[0], "Group_A_Ch. 1_ Start");
        let hash = format!("_{}", &format!("{:x}", md5::compute(b"/c/1"))[..6]);
        assert!(names.contains(&format!("Group_A_Ch. 1_ Start{hash}")));
        // A scanlator with "/" is never used uncleaned.
        assert!(!names.iter().any(|n| n.starts_with("Group/")));
        assert_eq!(chapter_dir_names(" ", None, "u")[0], "Chapter");
    }

    #[test]
    fn plans_and_finishes() {
        use crate::backup::BChapter;
        let root = std::env::temp_dir().join(format!("kizuna-legacy-dl-{}", crate::db::now_ms()));
        std::fs::create_dir_all(&root).unwrap();
        let db = Db::open(&root.join("k.db")).unwrap();
        let mut old = Backup::default();
        old.sources.insert(7, "MangaDex".into());
        old.manga.push(BManga {
            source: 7,
            url: "/t/1".into(),
            title: "Some: Manga".into(),
            favorite: true,
            chapters: vec![
                BChapter { url: "/c/1".into(), name: "Ch. 1".into(), ..Default::default() },
                BChapter { url: "/c/2".into(), name: "Ch. 2".into(), scanlator: Some("G".into()), ..Default::default() },
                BChapter { url: "/c/3".into(), name: "Ch. 3".into(), ..Default::default() },
            ],
            ..Default::default()
        });
        let kinds = crate::backup::SourceKinds {
            novel: Default::default(),
            installed_novel: Default::default(),
            installed_manga: ["7".to_string()].into(),
        };
        crate::backup::import(&db, &old, &kinds).unwrap();
        let entry = |name: &str, dir| Entry { name: name.into(), id: format!("id:{name}"), dir, size: 1 };
        let listing = Listing {
            found: true,
            titles: vec![
                ListedTitle { source: "Other (EN)".into(), title: "Some_ Manga".into(), entries: vec![entry("Ch. 1", true)] },
                ListedTitle {
                    source: "MangaDex (EN)".into(),
                    title: "some_ manga".into(),
                    entries: vec![entry("Ch. 1", true), entry("G_Ch. 2.cbz", false), entry("Ch. 3_tmp", true)],
                },
            ],
        };
        let jobs = plan(&old, &listing, &db, |_| false).unwrap();
        assert_eq!(jobs.iter().map(|j| j.entry.id.as_str()).collect::<Vec<_>>(), ["id:Ch. 1", "id:G_Ch. 2.cbz"]);

        let part = root.join("p.part");
        std::fs::create_dir_all(&part).unwrap();
        for f in ["002.jpg", "001.jpg", "001__002.png", "ComicInfo.xml"] {
            std::fs::write(part.join(f), f).unwrap();
        }
        let dest = root.join("Ch. 1");
        finish(&part, &dest, false).unwrap();
        let mut got: Vec<String> = std::fs::read_dir(&dest).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        got.sort();
        assert_eq!(got, ["000.jpg", "001.png", "002.jpg"]);
        assert_eq!(std::fs::read_to_string(dest.join("001.png")).unwrap(), "001__002.png");
        assert!(!part.exists());

        let part = root.join("n.part");
        std::fs::create_dir_all(&part).unwrap();
        std::fs::write(part.join("chapter.txt"), "text").unwrap();
        finish(&part, &root.join("Prologue.txt"), true).unwrap();
        assert_eq!(std::fs::read_to_string(root.join("Prologue.txt")).unwrap(), "text");
        let _ = std::fs::remove_dir_all(&root);
    }
}
