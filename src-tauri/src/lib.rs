#[cfg(target_os = "android")]
mod android_bg;
pub mod applog;
pub mod backup;
pub mod browser;
pub mod commands;
pub mod db;
pub mod doh;
pub mod downloads;
#[cfg(target_os = "android")]
mod early;
pub mod errors;
pub mod fonts;
pub mod legacy;
pub mod legacy_downloads;
pub mod library_csv;
pub mod manga;
pub mod migrate;
#[cfg(target_os = "android")]
mod native_reader;
pub mod open_url;
pub mod autobackup;
pub mod plugins;
pub mod schedule;
pub mod sync;
pub mod widget;
mod smoke;

use std::sync::Arc;

use tauri::Manager;

use commands::AppState;

/// A startup step in the system log. On iOS it goes through NSLog: Appetize's "Debug Logs" only
/// show NSLog/Logger output (syslog lines never appeared there), and `log show` sees it too.
pub fn breadcrumb(msg: &str) {
    #[cfg(target_os = "ios")]
    {
        use std::ffi::{c_char, c_void};
        #[link(name = "CoreFoundation", kind = "framework")]
        unsafe extern "C" {
            fn CFStringCreateWithCString(alloc: *const c_void, s: *const c_char, encoding: u32) -> *const c_void;
            fn CFRelease(cf: *const c_void);
        }
        #[link(name = "Foundation", kind = "framework")]
        unsafe extern "C" {
            fn NSLog(format: *const c_void, ...);
        }
        const UTF8: u32 = 0x0800_0100; // kCFStringEncodingUTF8
        // Debug builds also draw the step on screen (kizuna-browser's StartupOverlay), for
        // places like Appetize where no log is visible.
        #[cfg(debug_assertions)]
        if let Ok(text) = std::ffi::CString::new(msg) {
            unsafe extern "C" {
                fn kizuna_startup_overlay(message: *const c_char);
            }
            unsafe { kizuna_startup_overlay(text.as_ptr()) };
        }
        if let Ok(text) = std::ffi::CString::new(format!("Kizuna: {msg}")) {
            unsafe {
                // CFString is toll-free bridged to NSString. "%@" so the message is never read
                // as a format string.
                let fmt = CFStringCreateWithCString(std::ptr::null(), c"%@".as_ptr(), UTF8);
                let s = CFStringCreateWithCString(std::ptr::null(), text.as_ptr(), UTF8);
                if !fmt.is_null() && !s.is_null() {
                    NSLog(fmt, s);
                }
                if !s.is_null() {
                    CFRelease(s);
                }
                if !fmt.is_null() {
                    CFRelease(fmt);
                }
            }
        }
    }
    applog::write(applog::Level::Info, "startup", msg);
}

/// Whether the web page died twice already in the last minute (see `run`).
#[cfg(any(target_os = "ios", test))]
fn page_death_repeats() -> bool {
    use std::time::{Duration, Instant};
    static DEATHS: std::sync::Mutex<Vec<Instant>> = std::sync::Mutex::new(Vec::new());
    let mut deaths = DEATHS.lock().unwrap_or_else(|e| e.into_inner());
    deaths.retain(|t| t.elapsed() < Duration::from_secs(60));
    deaths.push(Instant::now());
    deaths.len() > 2
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    breadcrumb("run() start");
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init());
    #[cfg(desktop)]
    let builder = builder
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        // Remember size/position/maximized, but not the reader's fullscreen mode.
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(
                    tauri_plugin_window_state::StateFlags::all() & !tauri_plugin_window_state::StateFlags::FULLSCREEN,
                )
                .build(),
        );
    #[cfg(mobile)]
    let builder = builder.plugin(tauri_plugin_haptics::init());
    #[cfg(mobile)]
    let builder = builder.plugin(tauri_plugin_kizuna_browser::init());
    #[cfg(target_os = "android")]
    let builder = builder.plugin(tauri_plugin_kizuna_mihon::init());
    // iOS stops the web view's process when memory runs low (long webtoons, or a while in the
    // background), which left a blank page. Load the same page again: the readers go back to the
    // saved position. A page that keeps running out goes to the library instead of trying forever.
    #[cfg(target_os = "ios")]
    let builder = builder.on_web_content_process_terminate(|webview| {
        if webview.label() != "main" {
            return;
        }
        let again = page_death_repeats();
        log_warn!("webview", "iOS stopped the page's process; loading {}", if again { "the library" } else { "it again" });
        let home = webview.url().ok().and_then(|u| u.join("/library").ok());
        let loaded = match home {
            Some(home) if again => webview.navigate(home),
            _ => webview.reload(),
        };
        if let Err(e) = loaded {
            log_warn!("webview", "loading the page again: {e}");
        }
    });
    // Managed before the window exists, so the page can't ask before it's there.
    #[cfg(target_os = "android")]
    let builder = match early::take() {
        Some(state) => {
            breadcrumb("library opened early");
            builder.manage(state)
        }
        None => builder,
    };
    builder
        .setup(|app| {
            breadcrumb("setup: start");
            browser::init(app.handle().clone());
            breadcrumb("setup: browser ready");
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            // Phones: the Caches folder, which isn't backed up to iCloud and which the system
            // may clear when storage runs low (covers are fetched again as needed).
            #[cfg(mobile)]
            let image_cache = app.path().app_cache_dir().map(|d| d.join("image-cache")).unwrap_or_else(|_| data_dir.join("image-cache"));
            #[cfg(desktop)]
            let image_cache = data_dir.join("image-cache");
            // Android: manga requests go to the extensions running inside the app over JNI
            // (android_bg, set up by KizunaNative.init), so background work can use them too.
            #[cfg(target_os = "android")]
            let opened = app.try_state::<Arc<AppState>>().map(|s| s.inner().clone());
            #[cfg(not(target_os = "android"))]
            let opened: Option<Arc<AppState>> = None;
            let state = match opened {
                Some(state) => state,
                None => Arc::new(AppState::open(&data_dir, image_cache)?),
            };
            breadcrumb(&format!("setup: database open in {}", data_dir.display()));
            app.manage(state.clone());
            #[cfg(target_os = "android")]
            native_reader::init(state.clone(), app.handle().clone());
            breadcrumb("setup: state ready");
            // The home-screen widget (Android): catch up on anything changed while the app was closed.
            // A few seconds in, so it doesn't compete with the library's first paint.
            #[cfg(not(target_os = "android"))]
            widget::schedule(state.clone());
            #[cfg(target_os = "android")]
            {
                let state = state.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(3));
                    widget::schedule(state);
                });
            }
            // iOS: downloaded chapters stay out of iCloud backups (they can be fetched again).
            // Off the main thread: setup runs on it, and the plugin call waits for Swift.
            #[cfg(target_os = "ios")]
            {
                let handle = app.handle().clone();
                let dir = state.downloads.dir();
                std::thread::spawn(move || {
                    if let Some(b) = handle.try_state::<tauri_plugin_kizuna_browser::Browser<tauri::Wry>>()
                        && let Err(e) = b.exclude_from_backup(&dir.to_string_lossy())
                    {
                        eprintln!("excluding downloads from backup: {e}");
                    }
                });
            }
            // CI only: the Simulator smoke test launches the app with KIZUNA_SMOKE set.
            if smoke::enabled() {
                smoke::start(state, data_dir.join("smoke.json"));
            }
            downloads::Downloads::start(app.handle().clone());
            // The UI shows the (initially hidden) window once its splash is painted. Safety net in
            // case the frontend fails to load: show it anyway after a few seconds. Not on Android,
            // where the window is always shown and MainActivity's splash has its own timeout.
            #[cfg(not(target_os = "android"))]
            let handle = app.handle().clone();
            #[cfg(not(target_os = "android"))]
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(4));
                match handle.get_webview_window("main") {
                    Some(w) => breadcrumb(&format!("fallback: showing the window ({:?})", w.show().err())),
                    None => breadcrumb("fallback: no main window"),
                }
            });
            breadcrumb("setup: done");
            Ok(())
        })
        // Manga covers/pages, fetched by the extension host with each source's headers.
        .register_asynchronous_uri_scheme_protocol("kimg", |ctx, request, responder| {
            let state = ctx.app_handle().state::<Arc<AppState>>().inner().clone();
            let uri = request.uri().to_string();
            std::thread::spawn(move || {
                responder.respond(manga::images::handle(&state.manga, &state.plugins, &state.image_cache, &state.covers, &state.downloads, &state.db, &uri));
            });
        })
        .invoke_handler(tauri::generate_handler![
            commands::sources_installed,
            commands::sources_index,
            commands::source_install,
            commands::source_uninstall,
            commands::source_browse,
            commands::novel_get,
            commands::novel_refresh,
            commands::novel_migrate,
            commands::database_clear_unlisted,
            commands::image_cache_size,
            commands::image_cache_clear,
            commands::cover_load,
            commands::novel_set_favorite,
            commands::novel_set_categories,
            commands::chapter_get,
            commands::chapter_content,
            commands::chapter_save_progress,
            commands::chapters_set_read,
            commands::downloads_delete_read,
            commands::chapters_set_bookmark,
            commands::library_list,
            commands::library_update,
            commands::sources_missing,
            commands::library_schedule_updates,
            commands::library_upcoming,
            commands::novel_schedule,
            commands::categories_list,
            commands::category_create,
            commands::category_rename,
            commands::category_delete,
            commands::categories_reorder,
            commands::history_list,
            commands::history_remove,
            commands::history_clear,
            commands::library_stats,
            commands::usage_add,
            commands::usage_get,
            commands::updates_list,
            commands::updates_unread_count,
            commands::downloads_enqueue,
            commands::downloads_cancel,
            commands::downloads_reorder,
            commands::downloads_reindex,
            commands::downloads_clear,
            commands::downloads_set_paused,
            commands::downloads_state,
            commands::downloads_delete,
            commands::downloads_delete_novel,
            commands::downloads_size,
            commands::settings_get,
            commands::settings_set,
            commands::log_append,
            commands::log_read,
            commands::log_size,
            commands::log_clear,
            commands::log_share,
            commands::now_ms,
            commands::status_bar_set_hidden,
            commands::keep_screen_on,
            commands::reset_zoom,
            commands::secure_screen,
            commands::app_lock_available,
            commands::app_lock_authenticate,
            sync::commands::sync_status,
            sync::commands::sync_sign_in,
            sync::commands::sync_now,
            sync::commands::sync_sign_out,
            commands::manga_page_save,
            commands::novel_custom_get,
            commands::novel_custom_set,
            commands::novel_cover_set_bytes,
            commands::reader_fonts_list,
            commands::reader_font_add,
            commands::reader_font_read,
            commands::reader_font_remove,
            commands::novel_cover_set_page,
            commands::novel_cover_reset,
            commands::manga_page_share,
            commands::volume_keys,
            commands::screen_orientation,
            commands::battery_optimized,
            commands::battery_allow,
            commands::cookies_clear,
            commands::appearance_set,
            commands::share_link,
            commands::web_page_open,
            commands::web_page_address,
            commands::log_breadcrumb,
            commands::backup_import,
            commands::backup_create,
            commands::backup_auto_run,
            commands::backup_schedule,
            commands::backup_auto_list,
            commands::backup_auto_read,
            commands::backup_auto_save,
            commands::library_export,
            commands::library_export_file_name,
            commands::app_arch,
            commands::android_update_download,
            commands::android_update_install,
            commands::backup_file_name,
            commands::downloads_location,
            commands::downloads_set_location,
            commands::downloads_open_folder,
            commands::manga_engine_status,
            commands::manga_engine_install,
            commands::manga_engine_remove,
            commands::manga_repo_list,
            commands::manga_extensions,
            commands::manga_extension_install,
            commands::manga_extension_uninstall,
            commands::manga_extension_trust,
            commands::manga_browse,
            commands::open_url,
            commands::manga_pages,
            commands::native_reader_open,
            commands::manga_sources_cached,
            commands::local_folder_get,
            commands::local_folder_pick,
            commands::legacy_import,
            commands::legacy_downloads,
            commands::legacy_folder_pick,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| match event {
            // Closing the main window quits, even while the (hidden) browser window exists.
            tauri::RunEvent::WindowEvent { label, event: tauri::WindowEvent::Destroyed, .. } if label == "main" => {
                app.exit(0);
            }
            // Stop the extension host with the app.
            tauri::RunEvent::Exit => app.state::<Arc<AppState>>().manga.stop(),
            _ => {}
        });
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_page_that_keeps_dying_stops_reloading() {
        assert!(!super::page_death_repeats());
        assert!(!super::page_death_repeats());
        assert!(super::page_death_repeats());
    }
}
