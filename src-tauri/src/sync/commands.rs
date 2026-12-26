//! The app's sync commands (More -> Sync). Android signs in through Google Play services, desktop
//! through the browser (google.rs).

use std::sync::{Arc, Mutex};

use anyhow::{anyhow, Result};
use serde::Serialize;

use super::drive::{self, Drive, SyncOutcome};
use crate::commands::{AppState, Shared};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    /// This device can sync (has a way to sign in).
    pub available: bool,
    /// Signed in and syncing.
    pub enabled: bool,
    /// When the last sync finished (ms).
    pub last_sync: Option<i64>,
}

/// One sync at a time (a sync on return can meet one from the Sync button).
static RUNNING: Mutex<()> = Mutex::new(());

const ENABLED: &str = "enabled";

fn enabled(s: &AppState) -> Result<bool> {
    Ok(drive::meta(&s.db, ENABLED)?.as_deref() == Some("1"))
}

#[tauri::command]
pub async fn sync_status(state: Shared<'_>) -> Result<SyncStatus, String> {
    let s = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || -> Result<SyncStatus> {
        Ok(SyncStatus { available: available(), enabled: enabled(&s)?, last_sync: drive::last_sync(&s.db)? })
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| crate::errors::user_text(&e))
}

/// Signs in to Google (its own screens) and syncs for the first time.
#[tauri::command]
pub async fn sync_sign_in(app: tauri::AppHandle, state: Shared<'_>) -> Result<SyncOutcome, String> {
    let s = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || -> Result<SyncOutcome> {
        let token = token_fn(&app, &s, true, None)?.ok_or_else(|| anyhow!("Google sign-in didn't finish"))?;
        // Whatever was read or written before belongs to whichever account it was.
        drive::forget_remote(&s.db)?;
        drive::set_meta(&s.db, ENABLED, "1")?;
        run(&app, &s, token)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| crate::errors::user_text(&e))
}

/// Syncs now, if signed in (None when sync is off). Never shows a screen: when Google wants the
/// user again, it says so in the error.
#[tauri::command]
pub async fn sync_now(app: tauri::AppHandle, state: Shared<'_>) -> Result<Option<SyncOutcome>, String> {
    let s = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || -> Result<Option<SyncOutcome>> {
        if !available() || !enabled(&s)? {
            return Ok(None);
        }
        let token = token_fn(&app, &s, false, None)?.ok_or_else(|| anyhow!(drive::SIGNED_OUT))?;
        run(&app, &s, token).map(Some)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| crate::errors::user_text(&e))
}

/// Stops syncing on this device. The Drive files stay (other devices still use them).
#[tauri::command]
pub async fn sync_sign_out(state: Shared<'_>) -> Result<(), String> {
    let s = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || -> Result<()> {
        drive::set_meta(&s.db, ENABLED, "0")?;
        #[cfg(desktop)]
        super::google::forget(&s.db)?;
        drive::forget_remote(&s.db)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| crate::errors::user_text(&e))
}

fn run(app: &tauri::AppHandle, s: &AppState, token: String) -> Result<SyncOutcome> {
    let _one = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
    let t = std::time::Instant::now();
    let names = crate::commands::known_source_names(s)?;
    let out = match drive::sync_with(&s.db, &Drive::new(&token)?, &names) {
        // Google's cached token can be revoked or expired early: one more try with a fresh one.
        Err(e) if e.to_string() == drive::SIGNED_OUT => {
            let fresh = token_fn(app, s, false, Some(&token))?.ok_or_else(|| anyhow!(drive::SIGNED_OUT))?;
            drive::sync_with(&s.db, &Drive::new(&fresh)?, &names)
        }
        other => other,
    };
    // Other devices' source names: Browse -> "Sources to install" names sources not installed here.
    let out = match out {
        Ok((o, theirs)) => {
            let new = theirs.into_iter().filter(|(id, _)| !names.contains_key(id));
            if let Err(e) = crate::commands::remember_source_names(s, new) {
                crate::applog::write(crate::applog::Level::Warn, "sync", &format!("source names: {e:#}"));
            }
            Ok(o)
        }
        Err(e) => Err(e),
    };
    match &out {
        Ok(o) => crate::applog::write(
            crate::applog::Level::Info,
            "sync",
            &format!(
                "{} other device(s), {} read, {} title(s) / {} chapter(s) changed, {} in {} ms",
                o.devices,
                o.read,
                o.merged.titles,
                o.merged.chapters,
                if o.uploaded { "written" } else { "nothing to write" },
                t.elapsed().as_millis()
            ),
        ),
        Err(e) => crate::applog::write(crate::applog::Level::Warn, "sync", &format!("{e:#}")),
    }
    out
}

#[cfg(target_os = "android")]
fn available() -> bool {
    true
}

#[cfg(desktop)]
fn available() -> bool {
    super::google::configured()
}

#[cfg(target_os = "ios")]
fn available() -> bool {
    false
}

#[cfg(target_os = "android")]
fn token_fn(app: &tauri::AppHandle, _s: &AppState, interactive: bool, stale: Option<&str>) -> Result<Option<String>> {
    use tauri::Manager;
    let b = app
        .try_state::<tauri_plugin_kizuna_browser::Browser<tauri::Wry>>()
        .ok_or_else(|| anyhow!("Google sign-in isn't available"))?;
    b.google_drive_token(interactive, stale).map_err(|e| match e.as_str() {
        "cancelled" => anyhow!("Sign-in cancelled"),
        _ => anyhow!("Google sign-in failed: {e}"),
    })
}

#[cfg(desktop)]
fn token_fn(app: &tauri::AppHandle, s: &AppState, interactive: bool, stale: Option<&str>) -> Result<Option<String>> {
    super::google::token(app, &s.db, interactive, stale)
}

#[cfg(target_os = "ios")]
fn token_fn(_app: &tauri::AppHandle, _s: &AppState, _interactive: bool, _stale: Option<&str>) -> Result<Option<String>> {
    Err(anyhow!("Sync isn't on this device yet"))
}
