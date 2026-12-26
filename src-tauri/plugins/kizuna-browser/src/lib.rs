//! iOS side of Kizuna's browser fetching (`src/browser.rs` in the app): a WKWebView page that
//! loads a site, runs JavaScript in it, and is shown as a sheet when Cloudflare wants the user to
//! complete a check. The user always solves checks themselves; nothing here automates or hides
//! one. Only the app's Rust code calls this (no JavaScript commands).

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tauri::{
    Manager, Runtime,
    plugin::{Builder, PluginHandle, TauriPlugin},
};

#[cfg(target_os = "ios")]
tauri::ios_plugin_binding!(init_plugin_kizuna_browser);

/// Handle to the Swift `BrowserPlugin` (managed state; `app.state::<Browser<R>>()`).
pub struct Browser<R: Runtime>(PluginHandle<R>);

#[derive(Serialize)]
struct UrlArgs<'a> {
    url: &'a str,
}

#[derive(Serialize)]
struct JsArgs<'a> {
    js: &'a str,
}

#[derive(Serialize)]
struct CookieArgs<'a> {
    url: &'a str,
    name: &'a str,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct EvalResult {
    result: Option<String>,
}

/// Whether the sheet is up, and whether the user closed it (Close or swipe down).
#[derive(Deserialize, Default, Clone, Copy)]
#[serde(default, rename_all = "camelCase")]
pub struct Status {
    pub open: bool,
    pub closed_by_user: bool,
}

#[derive(Serialize)]
struct OrientationArgs<'a> {
    mode: &'a str,
}

#[derive(Serialize)]
struct OnArgs {
    on: bool,
}

#[derive(Serialize)]
struct ZoomArgs {
    scale: f64,
}

#[derive(Serialize)]
struct StatusBarArgs {
    hidden: bool,
}

#[derive(Serialize)]
struct AppearanceArgs<'a> {
    style: &'a str,
}

#[derive(Serialize)]
struct PathArgs<'a> {
    path: &'a str,
}

#[derive(Serialize)]
struct SaveFileArgs<'a> {
    path: &'a str,
    name: &'a str,
    mime: &'a str,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct SaveFileResult {
    saved: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct AuthResult {
    ok: bool,
}

#[derive(Serialize)]
struct ShareFileArgs<'a> {
    path: &'a str,
    mime: &'a str,
    title: Option<&'a str>,
}

#[derive(Serialize)]
struct ShareArgs<'a> {
    url: &'a str,
    title: Option<&'a str>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct CookieResult {
    value: Option<String>,
}

impl<R: Runtime> Browser<R> {
    fn call<T: DeserializeOwned>(&self, cmd: &str, args: impl Serialize) -> Result<T, String> {
        self.0.run_mobile_plugin::<T>(cmd, args).map_err(|e| e.to_string())
    }

    /// Starts loading `url` in the page (returns at once; poll the page state to wait).
    pub fn navigate(&self, url: &str) -> Result<(), String> {
        self.call::<serde_json::Value>("navigate", UrlArgs { url }).map(|_| ())
    }

    /// Runs `js` in the page. The script's value must be a string (callers wrap it in
    /// `JSON.stringify`); `None` when it evaluated to undefined/null.
    pub fn eval(&self, js: &str) -> Result<Option<String>, String> {
        self.call::<EvalResult>("eval", JsArgs { js }).map(|r| r.result)
    }

    /// Android: opens a site's page on its own screen in the app ("Open in WebView").
    pub fn open_page(&self, page: serde_json::Value) -> Result<(), String> {
        self.call::<serde_json::Value>("openPage", page).map(|_| ())
    }

    /// Shows the page as a sheet so the user can complete a check.
    pub fn show(&self) -> Result<(), String> {
        self.call::<serde_json::Value>("show", ()).map(|_| ())
    }

    /// Takes the sheet down again (the page keeps running in the background).
    pub fn hide(&self) -> Result<(), String> {
        self.call::<serde_json::Value>("hide", ()).map(|_| ())
    }

    pub fn status(&self) -> Result<Status, String> {
        self.call::<Status>("status", ())
    }

    /// Hides or shows the system status bar (the reader's immersive mode).
    pub fn set_status_bar_hidden(&self, hidden: bool) -> Result<(), String> {
        self.call::<serde_json::Value>("statusBar", StatusBarArgs { hidden }).map(|_| ())
    }

    /// Android: zooms the app's page back to normal size from `scale` (a pinch zoom).
    pub fn reset_zoom(&self, scale: f64) -> Result<(), String> {
        self.call::<serde_json::Value>("resetZoom", ZoomArgs { scale }).map(|_| ())
    }

    /// Android: keeps the screen on while a reader is open.
    pub fn keep_screen_on(&self, on: bool) -> Result<(), String> {
        self.call::<serde_json::Value>("keepScreenOn", OnArgs { on }).map(|_| ())
    }

    /// Android: blocks screenshots / screen recording and hides the app's preview in Recents.
    pub fn secure_screen(&self, on: bool) -> Result<(), String> {
        self.call::<serde_json::Value>("secureScreen", OnArgs { on }).map(|_| ())
    }

    /// Android: clears the WebView's cookies (shared with Mihon extensions).
    pub fn clear_cookies(&self) -> Result<(), String> {
        self.call::<serde_json::Value>("clearCookies", ()).map(|_| ())
    }

    /// Android: whether the phone has a screen lock (App lock needs one).
    pub fn can_authenticate(&self) -> Result<bool, String> {
        self.call::<AuthResult>("canAuthenticate", ()).map(|r| r.ok)
    }

    /// Android: fingerprint / face / screen lock. Ok(true) when confirmed. Blocks until the
    /// prompt closes: call it off the main thread.
    pub fn authenticate(&self, title: &str) -> Result<bool, String> {
        #[derive(Serialize)]
        struct A<'a> {
            title: &'a str,
        }
        self.call::<AuthResult>("authenticate", A { title }).map(|r| r.ok)
    }

    /// Android, sync: a Google Drive token for the app folder. `interactive` lets Google show its
    /// account chooser and consent screen; without it, None when the user hasn't granted access
    /// yet. `stale` = a token Drive refused (dropped from Google's cache first). Blocks: call it
    /// off the main thread. Err("cancelled") when the user backed out.
    pub fn google_drive_token(&self, interactive: bool, stale: Option<&str>) -> Result<Option<String>, String> {
        #[derive(Serialize)]
        struct A<'a> {
            interactive: bool,
            stale: Option<&'a str>,
        }
        #[derive(Deserialize, Default)]
        #[serde(default, rename_all = "camelCase")]
        struct R {
            token: Option<String>,
            needs_sign_in: bool,
            cancelled: bool,
        }
        let r: R = self.call("googleDriveToken", A { interactive, stale })?;
        if r.cancelled {
            return Err("cancelled".into());
        }
        Ok(if r.needs_sign_in { None } else { r.token })
    }

    /// Android: true while battery optimisation applies to the app.
    pub fn battery_optimized(&self) -> Result<bool, String> {
        #[derive(Deserialize)]
        struct R {
            optimized: bool,
        }
        self.call::<R>("batteryOptimized", ()).map(|r| r.optimized)
    }

    /// Android: the system dialog that exempts the app from battery optimisation.
    pub fn allow_background(&self) -> Result<(), String> {
        self.call::<serde_json::Value>("allowBackground", ()).map(|_| ())
    }

    /// Android: locks the screen to "portrait" or "landscape"; "free" unlocks it.
    pub fn set_orientation(&self, mode: &str) -> Result<(), String> {
        self.call::<serde_json::Value>("orientation", OrientationArgs { mode }).map(|_| ())
    }

    /// Android: while on, the volume keys reach the page as `kizuna-volume-key` events
    /// (detail "up"/"down") instead of changing the volume.
    pub fn volume_keys(&self, on: bool) -> Result<(), String> {
        self.call::<serde_json::Value>("volumeKeys", OnArgs { on }).map(|_| ())
    }

    /// Keeps a folder out of iCloud/device backups (created if missing). Don't call this on the
    /// main thread: it waits for the Swift side.
    pub fn exclude_from_backup(&self, path: &str) -> Result<(), String> {
        self.call::<serde_json::Value>("excludeFromBackup", PathArgs { path }).map(|_| ())
    }

    /// Opens the system share sheet for a link.
    pub fn share(&self, url: &str, title: Option<&str>) -> Result<(), String> {
        self.call::<serde_json::Value>("share", ShareArgs { url, title }).map(|_| ())
    }

    /// The system "Save to…" picker (Files on iOS); copies the file at `path` where the user
    /// picks (iOS keeps the file's own name). Ok(false) when they back out. Blocks until the picker closes, so call it off the
    /// main thread.
    pub fn save_file(&self, path: &str, name: &str, mime: &str) -> Result<bool, String> {
        self.call::<SaveFileResult>("saveFile", SaveFileArgs { path, name, mime }).map(|r| r.saved)
    }

    /// The share sheet for the file at `path` (in the app's cache).
    pub fn share_file(&self, path: &str, mime: &str, title: Option<&str>) -> Result<(), String> {
        self.call::<serde_json::Value>("shareFile", ShareFileArgs { path, mime, title }).map(|_| ())
    }

    /// Saves the picture at `path` to Pictures/Kizuna (Android 10+; Ok(false) on older) or to
    /// Photos (iOS, which asks once for permission to add pictures).
    pub fn save_picture(&self, path: &str, name: &str, mime: &str) -> Result<bool, String> {
        self.call::<SaveFileResult>("savePicture", SaveFileArgs { path, name, mime }).map(|r| r.saved)
    }

    /// Android: hands the APK at `path` (in the cache's `updates/`) to the system installer.
    /// Returns "started", or "permission" when Android first needs "Install unknown apps" allowed
    /// (its settings page is opened instead).
    pub fn install_apk(&self, path: &str) -> Result<String, String> {
        self.call::<serde_json::Value>("installApk", PathArgs { path })
            .map(|v| v.get("status").and_then(|s| s.as_str()).unwrap_or("started").to_string())
    }

    /// Native UI appearance: "light", "dark" or "system" (status bar text, sheets, pickers).
    pub fn set_appearance(&self, style: &str) -> Result<(), String> {
        self.call::<serde_json::Value>("appearance", AppearanceArgs { style }).map(|_| ())
    }

    /// A cookie the page's data store holds for `url` (HttpOnly ones included).
    pub fn cookie(&self, url: &str, name: &str) -> Result<Option<String>, String> {
        self.call::<CookieResult>("cookie", CookieArgs { url, name }).map(|r| r.value)
    }
}

/// Registers the plugin. On iOS and Android it manages a [`Browser`]; on desktop it does nothing.
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("kizuna-browser")
        .setup(|app, api| {
            #[cfg(target_os = "ios")]
            {
                let handle = api.register_ios_plugin(init_plugin_kizuna_browser)?;
                app.manage(Browser(handle));
            }
            // Android: everything but excludeFromBackup (iOS-only; Android backups are opt-in).
            #[cfg(target_os = "android")]
            {
                let handle = api.register_android_plugin("app.kizuna.browser", "BrowserPlugin")?;
                app.manage(Browser(handle));
            }
            #[cfg(not(mobile))]
            let _ = (app, api);
            Ok(())
        })
        .build()
}
