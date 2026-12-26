//! `kimg://` image route for manga covers and pages. The webview can't send each source's
//! required headers (Referer, cookies, custom image interceptors), so images are fetched by the
//! extension host with the source's own client, cached on disk, then served from here.
//!
//!   kimg://localhost/i?s=<source id>&u=<image url>    direct image
//!   kimg://localhost/i?s=<source id>&p=<page url>     image URL resolved from a reader page
//!   kimg://localhost/i?s=<source id>&u=<image>&p=<page url>   a reader page with both (cached by
//!                                                       image URL; the page URL goes to the source)
//!
//!   kimg://localhost/i?c=<file>                       a cover the user set (<app data>/covers)
//!
//!   `&t=1` on a direct image: a cover thumbnail (at most THUMB_WIDTH wide, cached beside the
//!   original), so a grid doesn't decode dozens of full-size covers.
//!
//!   `&q=1` (Android, covers): only answers from the cache. The WebView has a handful of threads for
//!   these requests and each one waits for its answer, so covers being downloaded there held back
//!   the ones already finished. The page asks `cover_load` for a missing one instead.
//!
//! (On Windows the webview addresses it as http://kimg.localhost/...)

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};
use tauri::http::{Response, StatusCode, header};

use super::ExtHost;

pub fn handle(
    host: &ExtHost,
    plugins: &crate::plugins::PluginStore,
    cache_dir: &Path,
    covers: &Path,
    downloads: &crate::downloads::Downloads,
    db: &crate::db::Db,
    uri: &str,
) -> Response<Vec<u8>> {
    match serve(host, plugins, cache_dir, covers, downloads, db, uri) {
        Ok((bytes, mime)) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, mime)
            .header(header::CACHE_CONTROL, "max-age=604800")
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .body(bytes)
            .unwrap(),
        Err(e) => Response::builder()
            .status(StatusCode::BAD_GATEWAY)
            .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .body(format!("{e:#}").into_bytes())
            .unwrap(),
    }
}

/// The bytes and content type behind a `kimg` URL (the reader's long-press save / share).
pub fn fetch(
    host: &ExtHost,
    plugins: &crate::plugins::PluginStore,
    cache_dir: &Path,
    covers: &Path,
    downloads: &crate::downloads::Downloads,
    db: &crate::db::Db,
    uri: &str,
) -> Result<(Vec<u8>, &'static str)> {
    serve(host, plugins, cache_dir, covers, downloads, db, uri)
}

fn serve(
    host: &ExtHost,
    plugins: &crate::plugins::PluginStore,
    cache_dir: &Path,
    covers: &Path,
    downloads: &crate::downloads::Downloads,
    db: &crate::db::Db,
    uri: &str,
) -> Result<(Vec<u8>, &'static str)> {
    let parsed = url::Url::parse(uri).with_context(|| format!("bad image url {uri}"))?;
    // A cover the user set: a bare file name in the covers folder, nothing else.
    if let Some((_, c)) = parsed.query_pairs().find(|(k, _)| k == "c") {
        if c.is_empty() || c.contains(['/', '\\']) || c.contains("..") {
            anyhow::bail!("bad cover {c}");
        }
        let bytes = std::fs::read(covers.join(c.as_ref())).with_context(|| format!("reading cover {c}"))?;
        let mime = sniff(&bytes);
        return Ok((bytes, mime));
    }
    // `&d=1`: the reader's dark "Panel background" (panels.rs).
    let dark = parsed.query_pairs().any(|(k, v)| k == "d" && v == "1");
    // A downloaded page: `?l=<chapter id>/<file>`, only ever a page of a downloaded chapter.
    if let Some((_, l)) = parsed.query_pairs().find(|(k, _)| k == "l") {
        let bytes = downloads.page_bytes(db, &l).ok_or_else(|| anyhow!("bad local page {l}"))?;
        // The size too: a chapter downloaded again can bring other pictures under the same name.
        if dark && let Some(out) = dark_gaps(&bytes, &cache_path(cache_dir, "dark", &format!("{l}|{}", bytes.len()))) {
            return Ok((out, "image/jpeg"));
        }
        let mime = sniff(&bytes);
        return Ok((bytes, mime));
    }
    let mut source = None;
    let mut image = None;
    let mut page = None;
    for (k, v) in parsed.query_pairs() {
        match k.as_ref() {
            "s" => source = Some(v.into_owned()),
            "u" => image = Some(v.into_owned()),
            "p" => page = Some(v.into_owned()),
            _ => {}
        }
    }
    let source = source.ok_or_else(|| anyhow!("missing source"))?;
    let thumb = parsed.query_pairs().any(|(k, v)| k == "t" && v == "1");
    if thumb {
        image = image.map(|u| small_cover(&u));
    }
    if let Some(u) = &image
        && parsed.query_pairs().any(|(k, v)| k == "q" && v == "1")
        && !cover_ready(&cache_path(cache_dir, &source, u))
    {
        anyhow::bail!("not cached yet");
    }
    let path = cached_file(host, plugins, cache_dir, &source, image.as_deref(), page.as_deref())?;
    if thumb && let Some(bytes) = thumbnail(&path) {
        return Ok((bytes, "image/jpeg"));
    }
    let bytes = std::fs::read(&path)?;
    if dark && let Some(out) = dark_gaps(&bytes, &path) {
        return Ok((out, "image/jpeg"));
    }
    let mime = sniff(&bytes);
    Ok((bytes, mime))
}

/// A page with its panel gaps turned dark, kept next to `original` in the image cache as `.dark`.
/// None when the page stays as it is: no gaps (remembered as an empty file), or a picture that can't
/// be read here (AVIF, JPEG XL) or moves (GIF).
fn dark_gaps(bytes: &[u8], original: &Path) -> Option<Vec<u8>> {
    if !matches!(sniff(bytes), "image/jpeg" | "image/png" | "image/webp") {
        return None;
    }
    let mut kept = original.as_os_str().to_os_string();
    kept.push(".dark");
    let kept = PathBuf::from(kept);
    // One page at a time: a long webtoon page takes some 100 MB while it's worked on.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let read = || std::fs::read(&kept).ok();
    let out = match read() {
        Some(out) => out,
        None => {
            let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
            match read() {
                Some(out) => out,
                None => {
                    let mut page = image::load_from_memory(bytes).ok()?.into_rgb8();
                    let mut out = Vec::new();
                    if super::panels::darken(&mut page) {
                        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92).encode_image(&page).ok()?;
                    }
                    let tmp = kept.with_extension("dark-part");
                    if kept.parent().is_some_and(|dir| std::fs::create_dir_all(dir).is_ok()) && std::fs::write(&tmp, &out).is_ok() {
                        let _ = std::fs::rename(&tmp, &kept);
                    }
                    out
                }
            }
        }
    };
    (!out.is_empty()).then_some(out)
}

fn cache_path(cache_dir: &Path, source: &str, image: &str) -> PathBuf {
    cache_dir.join(format!("{:x}", md5::compute(format!("{source}|{image}").as_bytes())))
}

/// Downloads a cover and makes its thumbnail, unless both are there.
pub fn warm_cover(host: &ExtHost, plugins: &crate::plugins::PluginStore, cache_dir: &Path, source: &str, url: &str) -> Result<()> {
    let url = &small_cover(url);
    if cover_ready(&cache_path(cache_dir, source, url)) {
        return Ok(());
    }
    let path = cached_file(host, plugins, cache_dir, source, Some(url), None)?;
    thumbnail(&path);
    Ok(())
}

/// MangaDex offers each cover in 512 px too (its API docs: the address plus `.512.jpg`): about
/// 0.1 MB instead of the several a full one can take, for a tile that shows 360 px.
fn small_cover(url: &str) -> String {
    let full = url.starts_with("https://uploads.mangadex.org/covers/") && !url.ends_with(".256.jpg") && !url.ends_with(".512.jpg");
    if full { format!("{url}.512.jpg") } else { url.to_string() }
}

/// A cover that can be served without downloading or shrinking anything.
fn cover_ready(original: &Path) -> bool {
    original.is_file() && (thumb_path(original).is_file() || !needs_thumb(original))
}

/// One download per file: a cover can be asked for by the list that names it and by its tile.
fn file_lock(path: &Path) -> std::sync::Arc<std::sync::Mutex<()>> {
    use std::sync::{Arc, LazyLock, Mutex};
    static LOCKS: LazyLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = LazyLock::new(Default::default);
    let mut locks = LOCKS.lock().unwrap();
    locks.retain(|_, l| Arc::strong_count(l) > 1);
    locks.entry(path.to_path_buf()).or_default().clone()
}

/// The image cache's file for an image (`image` = its URL) or a reader page (`page` = its page URL),
/// fetched first when it isn't there yet. Android's native reader decodes straight from this file.
pub fn cached_file(
    host: &ExtHost,
    plugins: &crate::plugins::PluginStore,
    cache_dir: &Path,
    source: &str,
    image: Option<&str>,
    page: Option<&str>,
) -> Result<PathBuf> {
    let key = match (image, page) {
        (Some(u), _) => format!("{source}|{u}"),
        (None, Some(p)) => format!("{source}|page|{p}"),
        _ => anyhow::bail!("missing image or page url"),
    };
    let path: PathBuf = cache_dir.join(format!("{:x}", md5::compute(key.as_bytes())));
    if path.is_file() {
        return Ok(path);
    }
    let lock = file_lock(&path);
    let _one = lock.lock().unwrap_or_else(|e| e.into_inner());

    if !path.is_file() && let Ok(plugin) = plugins.path_for(source) {
        let url = image.or(page).ok_or_else(|| anyhow!("missing image url"))?;
        std::fs::create_dir_all(cache_dir)?;
        plugin_image(&plugin, url, &HashMap::new(), &path)?;
    }
    if !path.is_file() {
        let url = match (image, page) {
            (Some(u), _) => u.to_string(),
            (None, Some(p)) => super::image_url(host, source, p)?,
            _ => unreachable!(),
        };
        std::fs::create_dir_all(cache_dir)?;
        super::image(host, source, &url, page, &path)?;
    }
    Ok(path)
}

/// Cover thumbnails: about the size a grid tile shows on a phone screen (3 per row at ~2.6x).
const THUMB_WIDTH: u32 = 360;

fn thumb_path(original: &Path) -> PathBuf {
    let mut p = original.as_os_str().to_os_string();
    p.push(".thumb");
    PathBuf::from(p)
}

/// Whether an image is wider than a thumbnail, from its header alone. False when it can't be read.
fn needs_thumb(original: &Path) -> bool {
    image::ImageReader::open(original)
        .ok()
        .and_then(|r| r.with_guessed_format().ok())
        .and_then(|r| r.into_dimensions().ok())
        .is_some_and(|(w, _)| w > THUMB_WIDTH)
}

/// A cached image's thumbnail (`<file>.thumb`), made on first use. None when the image can't be
/// decoded (AVIF, JPEG XL), so the original is served instead. Small images are their own thumbnail.
fn thumbnail(original: &Path) -> Option<Vec<u8>> {
    let thumb_path = thumb_path(original);
    if let Ok(b) = std::fs::read(&thumb_path) {
        return Some(b);
    }
    if !needs_thumb(original) {
        return None;
    }
    let img = image::ImageReader::open(original).ok()?.with_guessed_format().ok()?.decode().ok()?;
    let h = ((img.height() as u64 * THUMB_WIDTH as u64) / img.width() as u64).max(1) as u32;
    let small = img.resize_exact(THUMB_WIDTH, h, image::imageops::FilterType::Triangle).into_rgb8();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85).encode_image(&small).ok()?;
    let tmp = thumb_path.with_extension("thumb-part");
    if std::fs::write(&tmp, &out).is_ok() {
        let _ = std::fs::rename(&tmp, &thumb_path);
    }
    Some(out)
}

/// Downloads an image for a JS manga plugin (page URLs are already image URLs), sending the
/// site as Referer, which image hosts commonly require, plus the plugin's own `imageHeaders`.
/// `page_headers` (a page's own headers from `pageList`) win over both. Used by the image route
/// and by chapter downloads.
pub fn plugin_image(plugin: &Path, url: &str, page_headers: &HashMap<String, String>, out: &Path) -> Result<()> {
    let mut headers = plugin_headers(plugin);
    headers.extend(page_headers.clone());
    let _slot = Slot::take();
    // One retry: a grid asks for a whole page of covers at once, and on a slow phone or network
    // a single timeout or reset shouldn't leave a placeholder for good.
    crate::plugins::http::HTTP.download_with(url, &headers, out).or_else(|e| {
        std::thread::sleep(std::time::Duration::from_millis(800));
        crate::plugins::http::HTTP.download_with(url, &headers, out).map_err(|e2| e2.context(format!("first try: {e:#}")))
    })
}

/// Referer + `imageHeaders` of a plugin, cached per file and modification time: reading them
/// means running the plugin script, which a grid of covers would otherwise do for every image.
fn plugin_headers(plugin: &Path) -> HashMap<String, String> {
    use std::sync::{LazyLock, Mutex};
    type Cache = HashMap<PathBuf, (Option<std::time::SystemTime>, HashMap<String, String>)>;
    static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(Default::default);
    let modified = std::fs::metadata(plugin).and_then(|m| m.modified()).ok();
    if let Some((m, h)) = CACHE.lock().unwrap().get(plugin)
        && *m == modified
    {
        return h.clone();
    }
    let mut headers = HashMap::new();
    if let Ok(info) = crate::plugins::load_info(plugin) {
        headers.insert("Referer".to_string(), format!("{}/", info.base_url.trim_end_matches('/')));
        headers.extend(info.image_headers);
        CACHE.lock().unwrap().insert(plugin.to_path_buf(), (modified, headers.clone()));
    }
    headers
}

/// At most a few image downloads at once (a cover grid asks for ~24 together); the rest wait.
struct Slot;
const MAX_IMAGE_DOWNLOADS: usize = 6;
static SLOTS: (std::sync::Mutex<usize>, std::sync::Condvar) = (std::sync::Mutex::new(0), std::sync::Condvar::new());
impl Slot {
    fn take() -> Slot {
        let mut used = SLOTS.0.lock().unwrap();
        while *used >= MAX_IMAGE_DOWNLOADS {
            used = SLOTS.1.wait(used).unwrap();
        }
        *used += 1;
        Slot
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        *SLOTS.0.lock().unwrap() -= 1;
        SLOTS.1.notify_one();
    }
}

/// File extension for saved pages, from the file's magic bytes.
pub fn extension(b: &[u8]) -> &'static str {
    match sniff(b) {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/avif" => "avif",
        "image/jxl" => "jxl",
        _ => "bin",
    }
}

/// Content type from the file's magic bytes (the cache doesn't keep headers).
pub fn sniff(b: &[u8]) -> &'static str {
    match b {
        [0xFF, 0xD8, 0xFF, ..] => "image/jpeg",
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [b'G', b'I', b'F', b'8', ..] => "image/gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        [_, _, _, _, b'f', b't', b'y', b'p', b'a', b'v', b'i', b'f', ..] => "image/avif",
        [0xFF, 0x0A, ..] | [0, 0, 0, 0x0C, b'J', b'X', b'L', b' ', ..] => "image/jxl",
        _ => "application/octet-stream",
    }
}

/// Bytes used by the image cache.
pub fn cache_size(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .map(|it| it.flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::sniff;

    #[test]
    fn mangadex_covers_use_the_small_size() {
        let full = "https://uploads.mangadex.org/covers/a/b.png";
        assert_eq!(super::small_cover(full), format!("{full}.512.jpg"));
        let small = format!("{full}.256.jpg");
        assert_eq!(super::small_cover(&small), small);
        assert_eq!(super::small_cover("https://example.org/covers/a.jpg"), "https://example.org/covers/a.jpg");
    }

    #[test]
    fn thumbnails_shrink_big_covers_and_skip_small_ones() {
        let dir = std::env::temp_dir().join(format!("kizuna-thumb-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let big = dir.join("big");
        image::RgbImage::from_pixel(1000, 1500, image::Rgb([200, 30, 60])).save_with_format(&big, image::ImageFormat::Png).unwrap();
        let out = super::thumbnail(&big).expect("a thumbnail");
        assert_eq!(sniff(&out), "image/jpeg");
        let t = image::load_from_memory(&out).unwrap();
        assert_eq!((t.width(), t.height()), (super::THUMB_WIDTH, 540));
        assert!(dir.join("big.thumb").is_file(), "cached");
        assert_eq!(super::thumbnail(&big).unwrap(), out, "served from the cache");
        let small = dir.join("small");
        image::RgbImage::new(200, 300).save_with_format(&small, image::ImageFormat::Png).unwrap();
        assert!(super::thumbnail(&small).is_none());
        assert!(super::thumbnail(&dir.join("missing")).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn dark_gaps_are_made_once_and_remembered() {
        let dir = std::env::temp_dir().join(format!("kizuna-dark-{}", std::process::id()));
        let png = |img: image::RgbImage| {
            let mut out = std::io::Cursor::new(Vec::new());
            img.write_to(&mut out, image::ImageFormat::Png).unwrap();
            out.into_inner()
        };
        let page = png(image::RgbImage::from_pixel(200, 100, image::Rgb([255; 3])));
        let out = super::dark_gaps(&page, &dir.join("a")).expect("a white page has gaps");
        assert_eq!(sniff(&out), "image/jpeg");
        assert!(image::load_from_memory(&out).unwrap().into_rgb8().get_pixel(50, 50).0[0] < 30);
        std::fs::write(dir.join("a.dark"), b"kept").unwrap();
        assert_eq!(super::dark_gaps(&page, &dir.join("a")).unwrap(), b"kept");

        let art = png(image::RgbImage::from_pixel(200, 100, image::Rgb([20, 90, 160])));
        assert!(super::dark_gaps(&art, &dir.join("b")).is_none());
        assert_eq!(std::fs::metadata(dir.join("b.dark")).unwrap().len(), 0, "remembered as unchanged");
        assert!(super::dark_gaps(b"GIF89a", &dir.join("c")).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn sniffs_common_formats() {
        assert_eq!(sniff(&[0xFF, 0xD8, 0xFF, 0xE0]), "image/jpeg");
        assert_eq!(sniff(b"\x89PNG\r\n"), "image/png");
        assert_eq!(sniff(b"RIFF\0\0\0\0WEBPVP8"), "image/webp");
    }
}
