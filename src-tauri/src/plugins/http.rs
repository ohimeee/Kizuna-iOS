//! The `Http` bridge plugins call (`Http.get`, `Http.post`, `Http.getCookie`, and `fetchApi` on
//! top of them). Blocking on purpose: the plugin contract is synchronous, and every plugin call
//! runs on a `spawn_blocking` thread, never on the async runtime or the UI thread.
//!
//! Behaviour mirrors `JsNovelSource` on Android: the body is returned whatever the HTTP status,
//! except rate-limit answers (429, or 503 with `Retry-After`), which are waited out and retried.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use anyhow::{Context, Result};
use reqwest::blocking::{Client, RequestBuilder};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, RETRY_AFTER};
use reqwest_cookie_store::{CookieStore, CookieStoreMutex};
use url::Url;

/// A desktop Edge UA matching the WebView2 runtime the app's UI runs in.
pub const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
     (KHTML, like Gecko) Chrome/158.0.0.0 Safari/537.36 Edg/158.0.0.0";

const MAX_RATE_LIMIT_RETRIES: u32 = 3;
const DEFAULT_RETRY_AFTER_SECS: u64 = 2;

pub struct HttpClient {
    client: Client,
    jar: Arc<CookieStoreMutex>,
}

pub static HTTP: LazyLock<HttpClient> = LazyLock::new(HttpClient::new);

impl HttpClient {
    fn new() -> Self {
        let jar = Arc::new(CookieStoreMutex::new(CookieStore::default()));
        let client = Client::builder()
            .user_agent(USER_AGENT)
            .cookie_provider(jar.clone())
            // DNS over HTTPS when it's turned on (crate::doh), else the system's DNS.
            .dns_resolver(Arc::new(crate::doh::Resolver))
            .connect_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(60))
            .build()
            .expect("failed to build HTTP client");
        Self { client, jar }
    }

    /// Forgets every cookie the plugins' client holds (More → Clear cookies).
    pub fn clear_cookies(&self) {
        self.jar.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    pub fn get(&self, url: &str, headers_json: &str) -> Result<String> {
        let headers = parse_headers(headers_json)?;
        // iOS: as before, until it's ported there.
        if cfg!(target_os = "ios") {
            return self.send("GET", url, None, headers);
        }
        share(format!("{url}\n{headers_json}"), || self.send("GET", url, None, headers))
    }

    pub fn post(&self, url: &str, body: &str, headers_json: &str) -> Result<String> {
        let headers = parse_headers(headers_json)?;
        self.send("POST", url, Some(body.to_string()), headers)
    }

    /// Plain request first; a Cloudflare check sends this host's requests through the real
    /// browser window from then on (crate::browser). Never imitates a browser itself.
    fn send(&self, method: &str, url: &str, body: Option<String>, headers: HeaderMap) -> Result<String> {
        let via_browser = |headers: &HeaderMap| {
            let pairs: Vec<(String, String)> = headers
                .iter()
                .filter_map(|(k, v)| Some((k.as_str().to_string(), v.to_str().ok()?.to_string())))
                .collect();
            crate::browser::request(url, method, body.as_deref(), &pairs)
        };
        if crate::browser::available() && crate::browser::host_needs_browser(url) {
            return via_browser(&headers);
        }
        let (status, cf, text) = self.execute(|| {
            let req = if method == "POST" { self.client.post(url) } else { self.client.get(url) };
            let req = req.headers(headers.clone());
            match &body {
                Some(b) => req.body(b.clone()),
                None => req,
            }
        })?;
        if crate::browser::available() && crate::browser::is_challenge(status, cf.as_deref(), &text) {
            crate::browser::remember_host(url);
            return via_browser(&headers);
        }
        // An error page from the site's proxy is not the page the plugin asked for: parsed as one
        // it reads as "no chapters".
        if is_gateway_error(status) && !crate::browser::is_challenge(status, cf.as_deref(), &text) {
            let host = Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_else(|| "the site".into());
            anyhow::bail!("Couldn't reach {}: {SITE_DOWN} {status})", host.trim_start_matches("www."));
        }
        Ok(text)
    }

    /// Downloads a file (e.g. an extension APK) to `out`. Fails on a non-success status.
    pub fn download(&self, url: &str, out: &std::path::Path) -> Result<()> {
        let mut response = self.client.get(url).send().map_err(friendly_error)?;
        anyhow::ensure!(response.status().is_success(), "HTTP {} for {url}", response.status().as_u16());
        // Unique per call: the same cover can be asked for twice at once.
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let tmp = out.with_extension(format!("part{}", N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let mut file = std::fs::File::create(&tmp)?;
        if let Err(e) = response.copy_to(&mut file) {
            drop(file);
            let _ = std::fs::remove_file(&tmp);
            return Err(e.into());
        }
        drop(file);
        std::fs::rename(&tmp, out)?;
        Ok(())
    }

    /// Downloads an image for a JS manga source, with the plugin's headers (e.g. Referer).
    pub fn download_with(&self, url: &str, headers: &HashMap<String, String>, out: &std::path::Path) -> Result<()> {
        let mut map = HeaderMap::new();
        for (k, v) in headers {
            if let (Ok(k), Ok(v)) = (HeaderName::from_bytes(k.as_bytes()), HeaderValue::from_str(v)) {
                map.insert(k, v);
            }
        }
        let mut response = self.client.get(url).headers(map).send().map_err(friendly_error)?;
        anyhow::ensure!(response.status().is_success(), "HTTP {} for {url}", response.status().as_u16());
        // Unique per call: the same cover can be asked for twice at once.
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let tmp = out.with_extension(format!("part{}", N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let mut file = std::fs::File::create(&tmp)?;
        if let Err(e) = response.copy_to(&mut file) {
            drop(file);
            let _ = std::fs::remove_file(&tmp);
            return Err(e.into());
        }
        drop(file);
        std::fs::rename(&tmp, out)?;
        Ok(())
    }

    /// Value of cookie `name` that would be sent to `url`, or "" (matches Android's contract).
    pub fn get_cookie(&self, url: &str, name: &str) -> String {
        let Ok(parsed) = Url::parse(url) else { return String::new() };
        // A site fetched through the browser window (Cloudflare) gets that window's cookies with
        // each request, so those come first: a token from this client's own jar could differ from
        // the cookie actually sent, and the site rejects the pair (Webnovel's _csrfToken did).
        let via_browser = crate::browser::available() && crate::browser::host_needs_browser(url);
        let browser = || if via_browser { crate::browser::cookie(url, name) } else { None };
        let own = || {
            let store = self.jar.lock().expect("cookie jar poisoned");
            store.matches(&parsed).into_iter().find(|c| c.name() == name).map(|c| c.value().to_string())
        };
        (if via_browser { browser().or_else(own) } else { own() }).unwrap_or_default()
    }

    /// Sends with rate-limit retries: (status, cf-mitigated header, body).
    fn execute(&self, build: impl Fn() -> RequestBuilder) -> Result<(u16, Option<String>, String)> {
        let mut retries = 0;
        let started = std::time::Instant::now();
        loop {
            let response = build().send().map_err(|e| {
                crate::log_info!("http", "{}: failed after {} ms: {e}", e.url().map(|u| u.host_str().unwrap_or("").to_string() + u.path()).unwrap_or_default(), started.elapsed().as_millis());
                friendly_error(e)
            })?;
            let status = response.status().as_u16();
            crate::log_info!("http", "{}{}: {status} in {} ms{}", response.url().host_str().unwrap_or(""), response.url().path(), started.elapsed().as_millis(), if retries > 0 { format!(" (retry {retries})") } else { String::new() });
            let retry_after = response
                .headers()
                .get(RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            let rate_limited = status == 429 || (status == 503 && retry_after.is_some());
            if !rate_limited || retries >= MAX_RATE_LIMIT_RETRIES {
                let cf = response.headers().get("cf-mitigated").and_then(|v| v.to_str().ok()).map(str::to_string);
                return Ok((status, cf, response.text()?));
            }
            drop(response);
            let secs = retry_after
                .and_then(|v| v.trim().parse::<u64>().ok())
                .unwrap_or(DEFAULT_RETRY_AFTER_SECS)
                .clamp(1, 10);
            retries += 1;
            std::thread::sleep(Duration::from_secs(secs));
        }
    }
}

/// The same page asked for twice at the same time (a title's details and chapters are often on one
/// page) is fetched once; both get the answer.
fn share(key: String, fetch: impl FnOnce() -> Result<String>) -> Result<String> {
    use std::sync::{Mutex, OnceLock};
    type Answer = Arc<OnceLock<Result<String, String>>>;
    static RUNNING: LazyLock<Mutex<HashMap<String, Answer>>> = LazyLock::new(Default::default);
    let answer = RUNNING.lock().unwrap_or_else(|e| e.into_inner()).entry(key.clone()).or_default().clone();
    // The first caller fetches, the others wait here for it.
    let out = answer
        .get_or_init(|| {
            let out = fetch().map_err(|e| format!("{e:#}"));
            RUNNING.lock().unwrap_or_else(|e| e.into_inner()).remove(&key);
            out
        })
        .clone();
    out.map_err(|e| anyhow::anyhow!(e))
}

const SITE_DOWN: &str = "the site is down (HTTP";

/// Statuses a proxy (Cloudflare's 520-527 included) sends when the site behind it doesn't answer.
fn is_gateway_error(status: u16) -> bool {
    matches!(status, 502..=504 | 520..=527)
}

/// Whether a plugin call failed because the site didn't answer at all (timed out, or its proxy
/// said so), so asking it for more right away is pointless.
pub fn is_site_down(error: &str) -> bool {
    error.contains("connection timed out") || error.contains(SITE_DOWN)
}

/// Turns reqwest's nested transport errors into one readable line, e.g.
/// "Couldn't reach azurechronicles.com: connection timed out".
fn friendly_error(e: reqwest::Error) -> anyhow::Error {
    let host = e
        .url()
        .and_then(|u| u.host_str())
        .unwrap_or("the site")
        .trim_start_matches("www.")
        .to_string();
    let why = if e.is_timeout() {
        "connection timed out"
    } else if e.is_connect() {
        let chain = format!("{e:#}").to_lowercase();
        if chain.contains("dns") || chain.contains("resolve") || chain.contains("no such host") {
            "couldn't look up the address (offline?)"
        } else if chain.contains("timed out") {
            "connection timed out"
        } else if chain.contains("refused") {
            "connection refused"
        } else if chain.contains("certificate") || chain.contains("tls") {
            "secure connection failed"
        } else {
            "couldn't connect"
        }
    } else if e.is_redirect() {
        "too many redirects"
    } else if e.is_body() || e.is_decode() {
        "the response was cut off"
    } else {
        return anyhow::Error::new(e);
    };
    anyhow::anyhow!("Couldn't reach {host}: {why}")
}

fn parse_headers(headers_json: &str) -> Result<HeaderMap> {
    let mut map = HeaderMap::new();
    if headers_json.trim().is_empty() {
        return Ok(map);
    }
    let raw: HashMap<String, serde_json::Value> =
        serde_json::from_str(headers_json).context("headers must be a JSON object")?;
    for (k, v) in raw {
        let value = match v {
            serde_json::Value::String(s) => s,
            serde_json::Value::Null => continue,
            other => other.to_string(),
        };
        map.insert(HeaderName::from_bytes(k.as_bytes())?, HeaderValue::from_str(&value)?);
    }
    Ok(map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    /// A local server that answers one request with `status` and an HTML page.
    fn serve(status: &'static str) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/book", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let _ = s.read(&mut [0; 4096]);
            let body = "<html><title>page</title></html>";
            let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        });
        url
    }

    #[test]
    fn the_same_page_at_once_is_fetched_once() {
        // `serve` answers a single request, so a second one would fail.
        let url = serve("200 OK");
        let both: Vec<_> = (0..2)
            .map(|_| {
                let key = url.clone();
                std::thread::spawn(move || {
                    share(key.clone(), || {
                        std::thread::sleep(Duration::from_millis(200));
                        HTTP.send("GET", &key, None, HeaderMap::new())
                    })
                })
            })
            .collect();
        assert!(both.into_iter().all(|t| t.join().unwrap().unwrap().contains("page")));
        // Not kept afterwards: the next call fetches again.
        assert_eq!(share(url, || Ok("new".into())).unwrap(), "new");
    }

    #[test]
    fn gateway_error_pages_are_errors_not_content() {
        let err = HTTP.get(&serve("522 Origin timed out"), "{}").unwrap_err();
        assert!(is_site_down(&format!("{err:#}")), "{err:#}");
        // Plugins read other error bodies themselves (rate limits, API errors).
        assert!(HTTP.get(&serve("404 Not Found"), "{}").unwrap().contains("page"));
        assert!(!is_site_down("the source returned no chapters, so the ones you have were kept"));
    }
}
