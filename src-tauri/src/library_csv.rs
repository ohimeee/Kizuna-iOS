//! Library list export: one CSV row per library title (RFC 4180 quoting, UTF-8 with a BOM so
//! Excel reads accents right).

use crate::db::LibraryItem;
use std::collections::HashMap;

const HEADER: [&str; 9] = ["Title", "Author", "Type", "Source", "Status", "Categories", "Chapters", "Unread", "Added"];

fn field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// `names`: source id -> name; `categories`: category id -> name.
pub fn build(items: &[LibraryItem], names: &HashMap<String, String>, categories: &HashMap<i64, String>) -> String {
    let mut sorted: Vec<&LibraryItem> = items.iter().collect();
    sorted.sort_by_key(|i| i.novel.title.to_lowercase());
    let mut out = String::from("\u{feff}");
    out.push_str(&HEADER.join(","));
    out.push_str("\r\n");
    for i in sorted {
        let n = &i.novel;
        let cats: Vec<&str> = i.category_ids.iter().filter_map(|c| categories.get(c).map(String::as_str)).collect();
        let added = chrono::DateTime::from_timestamp_millis(n.date_added)
            .filter(|_| n.date_added > 0)
            .map(|d| d.format("%Y-%m-%d").to_string())
            .unwrap_or_default();
        let row = [
            field(&n.title),
            field(n.author.as_deref().unwrap_or("")),
            field(&n.kind),
            field(names.get(&n.source_id).map(String::as_str).unwrap_or(&n.source_id)),
            field(n.status.as_deref().unwrap_or("")),
            field(&cats.join("; ")),
            i.total.to_string(),
            i.unread.to_string(),
            added,
        ];
        out.push_str(&row.join(","));
        out.push_str("\r\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Novel;

    fn item(title: &str, author: Option<&str>, cats: Vec<i64>) -> LibraryItem {
        LibraryItem {
            novel: Novel {
                id: 1,
                source_id: "2499283573021220255".into(),
                url: "/x".into(),
                title: title.into(),
                cover: None,
                author: author.map(Into::into),
                description: None,
                genres: vec![],
                status: Some("Ongoing".into()),
                favorite: true,
                initialized: true,
                date_added: 1_764_979_200_000, // 2025-12-06
                last_update: 0,
                kind: "manga".into(),
            },
            unread: 3,
            total: 10,
            last_read: 0,
            category_ids: cats,
            downloaded: 0,
            latest_upload: 0,
            latest_fetch: 0,
            bookmarked: 0,
        }
    }

    #[test]
    fn quotes_what_needs_it_and_sorts_by_title() {
        let names = HashMap::from([("2499283573021220255".to_string(), "MangaDex".to_string())]);
        let cats = HashMap::from([(1, "Reading".to_string()), (2, "Faves, best".to_string())]);
        let csv = build(&[item("zeta", Some("A \"B\" C"), vec![]), item("Alpha, the", None, vec![1, 2])], &names, &cats);
        let lines: Vec<&str> = csv.trim_start_matches('\u{feff}').split("\r\n").collect();
        assert_eq!(lines[0], "Title,Author,Type,Source,Status,Categories,Chapters,Unread,Added");
        assert_eq!(lines[1], "\"Alpha, the\",,manga,MangaDex,Ongoing,\"Reading; Faves, best\",10,3,2025-12-06");
        assert_eq!(lines[2], "zeta,\"A \"\"B\"\" C\",manga,MangaDex,Ongoing,,10,3,2025-12-06");
        assert_eq!(lines[3], "");
    }
}
