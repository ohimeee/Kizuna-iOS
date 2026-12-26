//! Opening a site link in the app: a URL shared to Kizuna (or pasted into global search) is matched
//! to the installed source on that site, and the title page opens. Pure helpers live here; the
//! command that calls sources is `commands::open_url`.

/// Host without the scheme, port, and the `www.` / `m.` prefixes sites use for the same pages.
pub fn site_key(host: &str) -> String {
    let h = host.trim().trim_end_matches('.').to_ascii_lowercase();
    let h = h.strip_prefix("www.").unwrap_or(&h);
    h.strip_prefix("m.").unwrap_or(h).to_string()
}

/// The link, parsed, when the text is an http(s) URL (and nothing else).
pub fn parse(text: &str) -> Option<url::Url> {
    let t = text.trim();
    if t.contains(char::is_whitespace) {
        return None;
    }
    let u = url::Url::parse(t).ok()?;
    matches!(u.scheme(), "http" | "https").then_some(())?;
    u.host_str()?;
    Some(u)
}

/// Whether a source whose base URL is `base` serves the link `link`.
pub fn same_site(base: &str, link: &url::Url) -> bool {
    let Ok(b) = url::Url::parse(base.trim()) else { return false };
    match (b.host_str(), link.host_str()) {
        (Some(a), Some(c)) => site_key(a) == site_key(c),
        _ => false,
    }
}

/// The forms a source may store a title's URL in, most likely first: the path relative to the
/// site (Mihon's `setUrlWithoutDomain`, with any query), the same without its leading slash
/// (JS novel plugins), then the whole link.
pub fn url_forms(link: &url::Url) -> Vec<String> {
    let mut path = link.path().to_string();
    if let Some(q) = link.query() {
        path.push('?');
        path.push_str(q);
    }
    let mut out = vec![path.clone()];
    let bare = path.trim_start_matches('/').to_string();
    if !bare.is_empty() {
        out.push(bare);
    }
    let mut full = link.clone();
    full.set_fragment(None);
    out.push(full.to_string());
    out.dedup();
    out.retain(|u| u != "/" && !u.is_empty());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn site_key_strips_www_and_mobile() {
        assert_eq!(site_key("www.Example.com"), "example.com");
        assert_eq!(site_key("m.example.com"), "example.com");
        assert_eq!(site_key("read.example.com"), "read.example.com");
    }

    #[test]
    fn parse_takes_only_a_lone_web_link() {
        assert!(parse(" https://example.com/manga/abc ").is_some());
        assert!(parse("look at https://example.com/x").is_none());
        assert!(parse("tachiyomi://add-repo?url=x").is_none());
        assert!(parse("Solo Leveling").is_none());
    }

    #[test]
    fn same_site_ignores_www_and_scheme() {
        let link = parse("https://www.example.com/series/abc/").unwrap();
        assert!(same_site("http://example.com", &link));
        assert!(same_site("https://example.com/", &link));
        assert!(!same_site("https://other.com", &link));
        assert!(!same_site("", &link));
    }

    #[test]
    fn url_forms_cover_relative_bare_and_full() {
        let link = parse("https://example.com/series/abc/?lang=en#top").unwrap();
        assert_eq!(
            url_forms(&link),
            vec!["/series/abc/?lang=en", "series/abc/?lang=en", "https://example.com/series/abc/?lang=en"]
        );
        let home = parse("https://example.com/").unwrap();
        assert_eq!(url_forms(&home), vec!["https://example.com/"]);
    }
}
