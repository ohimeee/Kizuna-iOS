//! Fetching through a real browser, for sites behind a Cloudflare check.
//!
//! The app never imitates a browser (see CLAUDE.md). Instead, a hidden WebView2 window (the same
//! engine and profile the UI runs in) makes the request with the page's own `fetch`, so the site
//! talks to a real browser with its own cookies. When Cloudflare wants a human check, the window
//! is shown so the user can solve it, then hidden again. The pass is kept in the WebView2
//! profile, shared with the main window, so covers from that site load there too.
//!
//! On iOS the page is a WKWebView from the `kizuna-browser` plugin (plugins/kizuna-browser),
//! shown as a sheet for the check. The logic below only talks to a [`PageOps`].

use std::collections::HashSet;
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use serde::Deserialize;
use tauri::AppHandle;
#[cfg(desktop)]
use tauri::{Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use url::Url;

#[cfg(desktop)]
const LABEL: &str = "browser";
/// How long the user gets to solve a check.
const SOLVE_TIMEOUT: Duration = Duration::from_secs(180);
const LOAD_TIMEOUT: Duration = Duration::from_secs(45);
const FETCH_TIMEOUT: Duration = Duration::from_secs(60);
/// The window shows as soon as the check asks for a click (`interactive`). Cloudflare's wording
/// changes now and then, so any check still up after this shows the window too.
const SHOW_AFTER: Duration = Duration::from_secs(8);

static APP: OnceLock<AppHandle> = OnceLock::new();
/// One browser request at a time (one window, one page).
static LOCK: Mutex<()> = Mutex::new(());
/// Hosts that answered the plain client with a Cloudflare check: later requests go straight
/// to the browser.
static HOSTS: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);
/// Origins whose pages the site sends to another origin (old -> new), learned from redirects.
static MOVED: LazyLock<Mutex<std::collections::HashMap<String, String>>> = LazyLock::new(Default::default);

/// After loading an address of `origin`: if the page ended up on another origin (a redirect),
/// remembers the move and returns the same address on the new origin, plus that origin.
fn follow_move(w: &Page, target: &Url, origin: &str) -> Option<(Url, String)> {
    let at = Url::parse(&state(w).ok()?.href).ok()?;
    if at.origin() == target.origin() || !matches!(at.scheme(), "https" | "http") {
        return None;
    }
    let to = at.origin().ascii_serialization();
    let mut moved = MOVED.lock().unwrap_or_else(|e| e.into_inner());
    if moved.contains_key(&to) {
        return None; // A -> B -> A: don't loop
    }
    moved.insert(origin.to_string(), to.clone());
    Some((moved_url(target, &to)?, to))
}

/// `url` with its scheme, host and port taken from `origin` ("https://www.example.com").
fn moved_url(url: &Url, origin: &str) -> Option<Url> {
    let o = Url::parse(origin).ok()?;
    let mut u = url.clone();
    u.set_scheme(o.scheme()).ok()?;
    u.set_host(o.host_str()).ok()?;
    u.set_port(o.port()).ok()?;
    Some(u)
}

pub fn init(app: AppHandle) {
    let _ = APP.set(app);
}

/// False in tests and command-line tools, which have no window to show.
pub fn available() -> bool {
    APP.get().is_some()
}

pub fn host_needs_browser(url: &str) -> bool {
    host_of(url).is_some_and(|h| HOSTS.lock().unwrap().contains(&h))
}

pub fn remember_host(url: &str) {
    if let Some(h) = host_of(url) {
        HOSTS.lock().unwrap().insert(h);
    }
}

fn host_of(url: &str) -> Option<String> {
    Url::parse(url).ok()?.host_str().map(str::to_string)
}

/// Is this response Cloudflare's "Just a moment..." check rather than the page?
pub fn is_challenge(status: u16, cf_mitigated: Option<&str>, body: &str) -> bool {
    cf_mitigated == Some("challenge")
        || (matches!(status, 403 | 503)
            && (body.contains("<title>Just a moment...</title>") || body.contains("/cdn-cgi/challenge-platform/")))
}

#[derive(Deserialize)]
struct PageState {
    href: String,
    ready: String,
    challenge: bool,
    /// The check is waiting for the user (its "complete the action below" prompt), not
    /// running its automatic test.
    #[serde(default)]
    interactive: bool,
    /// Set on the page before navigating away, so the old page isn't mistaken for the new one.
    old: bool,
}

#[derive(Deserialize)]
struct FetchResult {
    status: Option<u16>,
    cf: Option<String>,
    body: Option<String>,
    error: Option<String>,
}

const STATE_JS: &str = r#"JSON.stringify({
  href: location.href,
  ready: document.readyState,
  // Only Cloudflare's interstitial: a Turnstile widget inside a normal page (login or comment
  // forms) isn't a check the user has to pass.
  challenge: document.title === "Just a moment..." ||
    !!document.querySelector('#challenge-form, #challenge-running, #cf-challenge-running'),
  // The checkbox itself is in a cross-site frame; the page around it says what it's waiting
  // for: "Verify you are human by completing the action below" vs "Verifying you are human.
  // This may take a few seconds."
  interactive: (() => {
    const t = (document.body && document.body.innerText || "").toLowerCase();
    return /completing the action below|complete the action below|click to verify/.test(t) &&
      !/may take a few seconds/.test(t);
  })(),
  old: !!window.__kzOld
})"#;

/// A cookie the browser window holds for `url` (HttpOnly ones included), if the window exists.
/// Sites fetched through the window set their cookies there, not in the plugins' own jar.
pub fn cookie(url: &str, name: &str) -> Option<String> {
    existing_page(APP.get()?)?.cookie_value(url, name)
}

/// More > Clear cookies: every cookie in the app's WebView2 profile (the browser window's sites,
/// Cloudflare checks). Only cookies: the app's own storage lives in the same profile.
#[cfg(windows)]
pub fn clear_cookies() -> Result<()> {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_2;
    use windows::core::Interface;
    let app = APP.get().context("no window")?;
    // Any window will do: they share one profile, and the browser window may not exist yet.
    let w = app.webview_windows().into_values().next().context("no window")?;
    let (tx, rx) = std::sync::mpsc::channel::<Result<(), String>>();
    w.with_webview(move |pw| unsafe {
        let run = || -> windows::core::Result<()> {
            pw.controller().CoreWebView2()?.cast::<ICoreWebView2_2>()?.CookieManager()?.DeleteAllCookies()
        };
        let _ = tx.send(run().map_err(|e| e.to_string()));
    })?;
    rx.recv_timeout(Duration::from_secs(10)).map_err(|_| anyhow!("the window didn't answer"))?.map_err(|e| anyhow!(e))
}

#[cfg(all(desktop, not(windows)))]
pub fn clear_cookies() -> Result<()> {
    Ok(())
}

/// What the fetching logic needs from a page: the hidden desktop window, or the iOS plugin's
/// WKWebView.
trait PageOps {
    fn go(&self, url: &str) -> Result<()>;
    /// Runs JavaScript and returns its JSON value.
    fn run(&self, js: &str) -> Result<serde_json::Value>;
    /// Shows the page so the user can complete a check.
    fn reveal(&self);
    fn conceal(&self);
    /// The user closed the page while it was shown.
    fn closed(&self) -> bool;
    fn cookie_value(&self, url: &str, name: &str) -> Option<String>;
}

#[cfg(desktop)]
type Page = WebviewWindow;

#[cfg(desktop)]
impl PageOps for WebviewWindow {
    fn go(&self, url: &str) -> Result<()> {
        self.navigate(url.parse().with_context(|| format!("bad url {url}"))?)?;
        Ok(())
    }
    fn run(&self, js: &str) -> Result<serde_json::Value> {
        eval(self, js)
    }
    fn reveal(&self) {
        let _ = self.show();
        let _ = self.unminimize();
        let _ = self.set_focus();
    }
    fn conceal(&self) {
        let _ = self.hide();
    }
    fn closed(&self) -> bool {
        self.is_visible().is_err()
    }
    fn cookie_value(&self, url: &str, name: &str) -> Option<String> {
        let cookies = self.cookies_for_url(Url::parse(url).ok()?).ok()?;
        cookies.into_iter().find(|c| c.name() == name).map(|c| c.value().to_string())
    }
}

#[cfg(desktop)]
fn existing_page(app: &AppHandle) -> Option<Page> {
    app.get_webview_window(LABEL)
}

#[cfg(mobile)]
#[derive(Clone)]
struct Page(AppHandle);

#[cfg(mobile)]
impl Page {
    fn plugin(&self) -> tauri::State<'_, tauri_plugin_kizuna_browser::Browser<tauri::Wry>> {
        use tauri::Manager;
        self.0.state()
    }
}

#[cfg(mobile)]
impl PageOps for Page {
    fn go(&self, url: &str) -> Result<()> {
        self.plugin().navigate(url).map_err(|e| anyhow!(e))
    }
    fn run(&self, js: &str) -> Result<serde_json::Value> {
        // WKWebView / Android WebView hand back plain values; stringify in the page so this matches WebView2's
        // JSON results. `eval` (not `(js)`) because some scripts are statement lists
        // ("window.__kzOld = true; true"), like WebView2's ExecuteScript accepts.
        let wrapped = format!("JSON.stringify(eval({}))", serde_json::to_string(js)?);
        let raw = self.plugin().eval(&wrapped).map_err(|e| anyhow!(e))?;
        Ok(raw.and_then(|r| serde_json::from_str(&r).ok()).unwrap_or(serde_json::Value::Null))
    }
    fn reveal(&self) {
        let _ = self.plugin().show();
    }
    fn conceal(&self) {
        let _ = self.plugin().hide();
    }
    fn closed(&self) -> bool {
        self.plugin().status().is_ok_and(|s| s.closed_by_user)
    }
    fn cookie_value(&self, url: &str, name: &str) -> Option<String> {
        self.plugin().cookie(url, name).ok().flatten()
    }
}

#[cfg(mobile)]
fn existing_page(app: &AppHandle) -> Option<Page> {
    Some(Page(app.clone()))
}

/// Makes a request through the browser window and returns the response body.
pub fn request(url: &str, method: &str, body: Option<&str>, headers: &[(String, String)]) -> Result<String> {
    let app = APP.get().context("no browser window available")?;
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut target = Url::parse(url).with_context(|| format!("bad url {url}"))?;
    // A site that sent this origin's pages elsewhere before (m.webnovel.com -> www.webnovel.com
    // for a desktop browser): ask the new origin directly, as an HTTP client following the
    // redirect would.
    if let Some(to) = MOVED.lock().unwrap_or_else(|e| e.into_inner()).get(&target.origin().ascii_serialization()) {
        target = moved_url(&target, to).unwrap_or(target);
    }
    let url = target.to_string();
    let origin = target.origin().ascii_serialization();
    let w = window(app)?;
    let result = request_in(&w, &target, &origin, &url, method, body, headers);
    // Whatever happened, don't leave the window up once the request is over.
    w.conceal();
    result
}

fn request_in(
    w: &Page,
    target: &Url,
    origin: &str,
    url: &str,
    method: &str,
    body: Option<&str>,
    headers: &[(String, String)],
) -> Result<String> {
    let w = w.clone();

    // Be on the site first, so the page's fetch is same-origin and carries its cookies.
    let on_origin = |w: &Page| state(w).is_ok_and(|s| Url::parse(&s.href).is_ok_and(|u| u.origin().ascii_serialization() == origin));
    if !on_origin(&w) {
        open(&w, &format!("{origin}/"))?;
        // Some sites send their home page elsewhere (m.webnovel.com/ redirects a desktop browser
        // to www.webnovel.com/), which would make every fetch to this origin cross-origin and fail
        // with "Failed to fetch". Load the requested page itself instead.
        if !on_origin(&w) {
            open(&w, url)?;
        }
        // Still elsewhere: the site redirects this origin (Webnovel sends a desktop browser from
        // m. to www, a phone the other way). The page's fetch can't reach the old origin from
        // there, so follow the redirect like an HTTP client would: same path on the new origin,
        // remembered for the next requests.
        if let Some((moved, to)) = follow_move(&w, target, origin) {
            return request_in(&w, &moved, &to, moved.as_str(), method, body, headers);
        }
    }
    let r = match page_fetch(&w, url, method, body, headers) {
        Ok(r) => r,
        Err(e) => {
            // The page is on the right origin, but this address redirects to another one inside
            // the fetch (m.webnovel.com/book/.../catalog -> www), which the browser blocks. Load
            // it in the page instead: a navigation follows the redirect, then ask the new origin.
            open(&w, url)?;
            if let Some((moved, to)) = follow_move(&w, target, origin) {
                return request_in(&w, &moved, &to, moved.as_str(), method, body, headers);
            }
            return Err(e);
        }
    };
    if is_challenge(r.0, r.1.as_deref(), &r.2) {
        // The pass expired or this page wants its own check: load it for the user, then retry.
        open(&w, url)?;
        let r = page_fetch(&w, url, method, body, headers)?;
        if is_challenge(r.0, r.1.as_deref(), &r.2) {
            bail!("{} still shows a Cloudflare check", target.host_str().unwrap_or("the site"));
        }
        return Ok(r.2);
    }
    Ok(r.2)
}

#[cfg(mobile)]
fn window(app: &AppHandle) -> Result<Page> {
    existing_page(app).context("sites behind Cloudflare are not supported here")
}

#[cfg(desktop)]
fn window(app: &AppHandle) -> Result<Page> {
    if let Some(w) = app.get_webview_window(LABEL) {
        return Ok(w);
    }
    WebviewWindowBuilder::new(app, LABEL, WebviewUrl::External("about:blank".parse().unwrap()))
        .title("Verify you're human · Kizuna")
        .inner_size(520.0, 680.0)
        .visible(false)
        .build()
        .context("couldn't open the browser window")
}

/// Navigates and waits for the page, showing the window while Cloudflare checks the user.
fn open(w: &Page, url: &str) -> Result<()> {
    let _ = w.run("window.__kzOld = true; true");
    w.go(url)?;
    let started = Instant::now();
    let mut shown = false;
    let mut challenged_at: Option<Instant> = None;
    let result = loop {
        // The CI self-test has nobody to solve a check: give up quickly there.
        let solve = if std::env::var_os("KIZUNA_SMOKE").is_some() { Duration::from_secs(20) } else { SOLVE_TIMEOUT };
        let limit = if shown { solve } else { LOAD_TIMEOUT };
        if started.elapsed() > limit {
            break Err(if shown {
                anyhow!("the Cloudflare check wasn't completed")
            } else {
                anyhow!("the page didn't load in time")
            });
        }
        // Errors are expected mid-navigation; the user closing the window ends the wait.
        if shown && w.closed() {
            break Err(anyhow!("the verification window was closed"));
        }
        match state(w) {
            Ok(s) if !s.old && s.challenge => {
                let since = *challenged_at.get_or_insert_with(Instant::now);
                if !shown && (s.interactive || since.elapsed() >= SHOW_AFTER) {
                    shown = true;
                    w.reveal();
                }
            }
            Ok(s) if !s.old && s.ready == "complete" => break Ok(()),
            Ok(_) => {}
            Err(_) if w.closed() => break Err(anyhow!("the verification window was closed")),
            Err(_) => {}
        }
        std::thread::sleep(Duration::from_millis(300));
    };
    if shown {
        w.conceal();
    }
    result
}

fn state(w: &Page) -> Result<PageState> {
    let raw = w.run(STATE_JS)?;
    Ok(serde_json::from_str(raw.as_str().context("no page state")?)?)
}

/// The page's own `fetch`: (status, cf-mitigated header, body).
fn page_fetch(w: &Page, url: &str, method: &str, body: Option<&str>, headers: &[(String, String)]) -> Result<(u16, Option<String>, String)> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let opts = serde_json::json!({
        "method": method,
        "headers": headers.iter().cloned().collect::<std::collections::HashMap<_, _>>(),
        "body": body,
        "credentials": "include",
    });
    // ExecuteScript doesn't wait for promises: start the fetch, then poll for its result.
    let start = format!(
        "(() => {{ const k = window.__kz || (window.__kz = {{}}); const id = {id}; k[id] = null;
           fetch({url}, {opts})
             .then(async r => {{ k[id] = {{ status: r.status, cf: r.headers.get('cf-mitigated'), body: await r.text() }}; }})
             .catch(e => {{ k[id] = {{ error: String(e) }}; }});
           return true; }})()",
        url = serde_json::to_string(url)?,
    );
    w.run(&start)?;
    let poll = format!("(() => {{ const k = window.__kz || {{}}; const v = k[{id}]; if (v) delete k[{id}]; return v ? JSON.stringify(v) : null; }})()");
    let started = Instant::now();
    loop {
        if let Some(raw) = w.run(&poll)?.as_str() {
            let r: FetchResult = serde_json::from_str(raw)?;
            if let Some(e) = r.error {
                // Say where the page was: "Load failed" alone doesn't tell a cross-origin page
                // from a challenge page or a navigation that cut the fetch off.
                let at = w
                    .run("JSON.stringify({ href: location.href, title: document.title, ready: document.readyState })")
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_string))
                    .unwrap_or_default();
                bail!("the browser couldn't fetch {url}: {e} (page: {at})");
            }
            return Ok((r.status.unwrap_or(0), r.cf, r.body.unwrap_or_default()));
        }
        if started.elapsed() > FETCH_TIMEOUT {
            bail!("the browser didn't get {url} in time");
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Runs JavaScript in the browser window and returns its (JSON) result.
#[cfg(windows)]
fn eval(w: &WebviewWindow, js: &str) -> Result<serde_json::Value> {
    use webview2_com::{CoTaskMemPWSTR, ExecuteScriptCompletedHandler};

    let (tx, rx) = std::sync::mpsc::channel::<Result<String, String>>();
    let js = js.to_string();
    w.with_webview(move |pw| unsafe {
        let fail = tx.clone();
        let run = || -> windows::core::Result<()> {
            let core = pw.controller().CoreWebView2()?;
            let handler = ExecuteScriptCompletedHandler::create(Box::new(move |hr, result| {
                let _ = tx.send(hr.map(|_| result).map_err(|e| e.to_string()));
                Ok(())
            }));
            let js = CoTaskMemPWSTR::from(js.as_str());
            core.ExecuteScript(*js.as_ref().as_pcwstr(), &handler)
        };
        if let Err(e) = run() {
            let _ = fail.send(Err(e.to_string()));
        }
    })?;
    let raw = rx
        .recv_timeout(Duration::from_secs(30))
        .map_err(|_| anyhow!("the browser window didn't answer"))?
        .map_err(|e| anyhow!(e))?;
    Ok(serde_json::from_str(&raw).unwrap_or(serde_json::Value::Null))
}

#[cfg(all(desktop, not(windows)))]
fn eval(_w: &WebviewWindow, _js: &str) -> Result<serde_json::Value> {
    bail!("browser fetching is only implemented on Windows")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spots_cloudflare_checks() {
        assert!(is_challenge(403, Some("challenge"), ""));
        assert!(is_challenge(403, None, "<html><head><title>Just a moment...</title>"));
        assert!(is_challenge(503, None, r#"<script src="/cdn-cgi/challenge-platform/h/b/orchestrate"#));
        assert!(!is_challenge(200, None, "<title>Just a moment...</title> in a novel"));
        assert!(!is_challenge(403, None, "Forbidden"));
    }

    #[test]
    fn remembers_hosts() {
        assert!(!host_needs_browser("https://cf.example/a"));
        remember_host("https://cf.example/x");
        assert!(host_needs_browser("https://cf.example/b"));
        assert!(!host_needs_browser("https://other.example/"));
    }
}
