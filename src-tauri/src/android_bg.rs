//! Entry points for Android's Kotlin side: the manga bridge to the Mihon extensions running in the
//! app, and the Rust core called from a WorkManager worker with no window or Tauri runtime (the
//! app can be closed).
use jni::objects::{GlobalRef, JClass, JObject, JString};
use jni::sys::jstring;
use jni::{JNIEnv, JavaVM};
use serde_json::Value;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Instant;

// ---- Mihon bridge ------------------------------------------------------------------------
// Manga requests (src/manga/host.rs) go straight to app.kizuna.mihon.MihonBridge over JNI rather
// than through the Tauri plugin, so they also work in a background worker with no window.

static JVM: OnceLock<JavaVM> = OnceLock::new();
static BRIDGE: OnceLock<GlobalRef> = OnceLock::new();
static SCHEDULER: OnceLock<GlobalRef> = OnceLock::new();
static DOWNLOAD_SERVICE: OnceLock<GlobalRef> = OnceLock::new();
static WIDGET: OnceLock<GlobalRef> = OnceLock::new();
static BACKUP_JOB: OnceLock<GlobalRef> = OnceLock::new();
static READER: OnceLock<GlobalRef> = OnceLock::new();

/// KizunaNative.initBridge: called from the main thread at startup, where app classes can be found
/// (a Rust-spawned thread only sees the system class loader).
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_kizuna_beta_KizunaNative_initBridge<'l>(mut env: JNIEnv<'l>, _class: JClass<'l>) {
    if let Err(e) = init_bridge(&mut env) {
        crate::log_error!("mihon", "bridge: {e:#}");
    }
}

fn init_bridge(env: &mut JNIEnv) -> anyhow::Result<()> {
    if BRIDGE.get().is_some() {
        return Ok(());
    }
    let _ = JVM.set(env.get_java_vm()?);
    let bridge = env.find_class("app/kizuna/mihon/MihonBridge")?;
    let _ = BRIDGE.set(env.new_global_ref(bridge)?);
    let scheduler = env.find_class("app/kizuna/beta/LibraryUpdateJob")?;
    let _ = SCHEDULER.set(env.new_global_ref(scheduler)?);
    let service = env.find_class("app/kizuna/beta/DownloadService")?;
    let _ = DOWNLOAD_SERVICE.set(env.new_global_ref(service)?);
    let widget = env.find_class("app/kizuna/beta/UpdatesWidget")?;
    let _ = WIDGET.set(env.new_global_ref(widget)?);
    let backup = env.find_class("app/kizuna/beta/BackupJob")?;
    let _ = BACKUP_JOB.set(env.new_global_ref(backup)?);
    let reader = env.find_class("app/kizuna/beta/reader/ReaderActivity")?;
    let _ = READER.set(env.new_global_ref(reader)?);
    crate::manga::host::set_android_backend(Box::new(bridge_call));
    Ok(())
}

fn bridge_call(method: &str, params: Value) -> Result<Value, String> {
    let (vm, class) = JVM.get().zip(BRIDGE.get()).ok_or("the manga bridge isn't ready")?;
    let mut env = vm.attach_current_thread_permanently().map_err(|e| e.to_string())?;
    let reply = (|| -> jni::errors::Result<String> {
        let class = JClass::from(env.new_local_ref(class.as_obj())?);
        let m = env.new_string(method)?;
        let p = env.new_string(params.to_string())?;
        let out = env
            .call_static_method(&class, "call", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;", &[(&m).into(), (&p).into()])?
            .l()?;
        let out = JString::from(out);
        let text: String = env.get_string(&out)?.into();
        env.delete_local_ref(out)?;
        env.delete_local_ref(m)?;
        env.delete_local_ref(p)?;
        env.delete_local_ref(class)?;
        Ok(text)
    })();
    let reply = reply.map_err(|e| {
        let _ = env.exception_clear();
        format!("manga bridge: {e}")
    })?;
    let mut v: Value = serde_json::from_str(&reply).map_err(|e| e.to_string())?;
    match v.get_mut("err").and_then(|e| e.as_str().map(String::from)) {
        Some(err) => Err(err),
        None => Ok(v.get_mut("ok").map(Value::take).unwrap_or(Value::Null)),
    }
}

/// Schedules (hours > 0) or cancels (0) the periodic background library update.
pub fn schedule_updates(hours: u32, wifi_only: bool, charging: bool) -> anyhow::Result<()> {
    let (vm, class) = JVM.get().zip(SCHEDULER.get()).ok_or_else(|| anyhow::anyhow!("not ready"))?;
    let mut env = vm.attach_current_thread_permanently()?;
    let class = JClass::from(env.new_local_ref(class.as_obj())?);
    let r = env.call_static_method(&class, "schedulePeriodic", "(IZZ)V", &[(hours as i32).into(), wifi_only.into(), charging.into()]);
    if r.is_err() {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
    }
    r?;
    Ok(())
}

/// Schedules (hours > 0) or cancels (0) the background automatic backup (BackupJob).
pub fn schedule_backups(hours: u32) -> anyhow::Result<()> {
    let (vm, class) = JVM.get().zip(BACKUP_JOB.get()).ok_or_else(|| anyhow::anyhow!("not ready"))?;
    let mut env = vm.attach_current_thread_permanently()?;
    let class = JClass::from(env.new_local_ref(class.as_obj())?);
    let r = env.call_static_method(&class, "schedulePeriodic", "(I)V", &[(hours as i32).into()]);
    if r.is_err() {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
    }
    r?;
    Ok(())
}

/// Opens the native manga reader (ReaderActivity.open) with a session as JSON.
pub fn open_reader(session: &str) -> anyhow::Result<()> {
    let (vm, class) = JVM.get().zip(READER.get()).ok_or_else(|| anyhow::anyhow!("not ready"))?;
    let mut env = vm.attach_current_thread_permanently()?;
    let class = JClass::from(env.new_local_ref(class.as_obj())?);
    let json = env.new_string(session)?;
    let r = env.call_static_method(&class, "open", "(Ljava/lang/String;)V", &[(&json).into()]);
    if r.is_err() {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
    }
    let _ = env.delete_local_ref(json);
    let _ = env.delete_local_ref(class);
    r?;
    Ok(())
}

/// A restore finished (BackupJob.notifyRestore: only posted while the app isn't in front).
pub fn notify_restore(title: &str, text: &str) {
    let r = (|| -> anyhow::Result<()> {
        let (vm, class) = JVM.get().zip(BACKUP_JOB.get()).ok_or_else(|| anyhow::anyhow!("not ready"))?;
        let mut env = vm.attach_current_thread_permanently()?;
        let class = JClass::from(env.new_local_ref(class.as_obj())?);
        let t = env.new_string(title)?;
        let x = env.new_string(text)?;
        let r = env.call_static_method(&class, "notifyRestore", "(Ljava/lang/String;Ljava/lang/String;)V", &[(&t).into(), (&x).into()]);
        if r.is_err() {
            let _ = env.exception_describe();
            let _ = env.exception_clear();
        }
        r?;
        Ok(())
    })();
    if let Err(e) = r {
        crate::log_warn!("backup", "restore notification: {e:#}");
    }
}

/// Shows or updates (`show`) or removes the download notification, which keeps downloads running
/// in the background (DownloadService).
pub fn download_notification(show: bool, title: &str, text: &str, done: usize, total: usize, left: usize) {
    let Some((vm, class)) = JVM.get().zip(DOWNLOAD_SERVICE.get()) else { return };
    let Ok(mut env) = vm.attach_current_thread_permanently() else { return };
    let r = (|| -> jni::errors::Result<()> {
        let class = JClass::from(env.new_local_ref(class.as_obj())?);
        let (t, x) = (env.new_string(title)?, env.new_string(text)?);
        env.call_static_method(
            &class,
            "update",
            "(ZLjava/lang/String;Ljava/lang/String;III)V",
            &[show.into(), (&t).into(), (&x).into(), (done as i32).into(), (total as i32).into(), (left as i32).into()],
        )?;
        env.delete_local_ref(t)?;
        env.delete_local_ref(x)?;
        env.delete_local_ref(class)
    })();
    if r.is_err() {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
    }
}

/// KizunaNative.pauseDownloads: the notification's Pause button.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_kizuna_beta_KizunaNative_pauseDownloads<'l>(_env: JNIEnv<'l>, _class: JClass<'l>) {
    crate::downloads::pause_from_notification();
}

/// Whether the phone is on an unmetered network (Wi-Fi); true when that can't be told.
pub fn network_unmetered() -> bool {
    let Some((vm, class)) = JVM.get().zip(SCHEDULER.get()) else { return true };
    let Ok(mut env) = vm.attach_current_thread_permanently() else { return true };
    let r = (|| -> jni::errors::Result<bool> {
        let class = JClass::from(env.new_local_ref(class.as_obj())?);
        env.call_static_method(&class, "isUnmetered", "()Z", &[])?.z()
    })();
    r.unwrap_or_else(|_| {
        let _ = env.exception_clear();
        true
    })
}

/// How many updates widgets are on the home screen (UpdatesWidget.count); 0 when that can't be told.
pub fn widget_count() -> i32 {
    let Some((vm, class)) = JVM.get().zip(WIDGET.get()) else { return 0 };
    let Ok(mut env) = vm.attach_current_thread_permanently() else { return 0 };
    let r = (|| -> jni::errors::Result<i32> {
        let class = JClass::from(env.new_local_ref(class.as_obj())?);
        env.call_static_method(&class, "count", "()I", &[])?.i()
    })();
    r.unwrap_or_else(|_| {
        let _ = env.exception_clear();
        0
    })
}

/// Redraws the updates widgets from the snapshot (src/widget.rs).
pub fn widget_redraw() {
    let Some((vm, class)) = JVM.get().zip(WIDGET.get()) else { return };
    let Ok(mut env) = vm.attach_current_thread_permanently() else { return };
    let r = (|| -> jni::errors::Result<()> {
        let class = JClass::from(env.new_local_ref(class.as_obj())?);
        env.call_static_method(&class, "redraw", "()V", &[])?;
        Ok(())
    })();
    if r.is_err() {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
    }
}

/// UpdatesWidget: a widget was just placed, so it needs a snapshot (Rust may not be running).
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_kizuna_beta_UpdatesWidget_00024Companion_nativeRefresh<'l>(
    mut env: JNIEnv<'l>,
    _this: JObject<'l>,
    data_dir: JString<'l>,
    cache_dir: JString<'l>,
) {
    let data_dir: String = env.get_string(&data_dir).map(Into::into).unwrap_or_default();
    let cache_dir: String = env.get_string(&cache_dir).map(Into::into).unwrap_or_default();
    let r = crate::commands::AppState::open(Path::new(&data_dir), Path::new(&cache_dir).join("image-cache"))
        .and_then(|state| crate::widget::refresh(&state));
    if let Err(e) = r {
        crate::log_warn!("widget", "{e:#}");
    }
}

// ---- background library update ----------------------------------------------------------

/// LibraryUpdateJob.Updater.nativeUpdate: checks the library for new chapters with the same code as the
/// in-app update. Calls `worker.onProgress(done, total, title)` as it goes; returns the result as
/// JSON (`LibraryUpdateResult`), or `{"error": ...}`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_kizuna_beta_LibraryUpdateJob_00024Updater_nativeUpdate<'l>(
    mut env: JNIEnv<'l>,
    worker: JObject<'l>,
    data_dir: JString<'l>,
    cache_dir: JString<'l>,
) -> jstring {
    let data_dir: String = env.get_string(&data_dir).map(Into::into).unwrap_or_default();
    let cache_dir: String = env.get_string(&cache_dir).map(Into::into).unwrap_or_default();
    let t = Instant::now();
    let out = (|| -> anyhow::Result<String> {
        let state = crate::commands::AppState::open(Path::new(&data_dir), Path::new(&cache_dir).join("image-cache"))?;
        // `phase`: 0 = checking titles, 1 = downloading new chapters.
        let mut report = |phase: i32, done: usize, total: usize, text: &str| {
            let r = (|| -> jni::errors::Result<()> {
                let text = env.new_string(text)?;
                env.call_method(
                    &worker,
                    "onProgress",
                    "(IIILjava/lang/String;)V",
                    &[phase.into(), (done as i32).into(), (total as i32).into(), (&text).into()],
                )?;
                env.delete_local_ref(text)
            })();
            if r.is_err() {
                let _ = env.exception_clear();
            }
        };
        let mut res = crate::commands::update_library(&state, None, |done, total, title| report(0, done, total, title))?;
        crate::log_info!("update", "background: {} checked, {} new, {} errors in {} ms", res.checked, res.new_chapters, res.errors.len(), t.elapsed().as_millis());
        // "Download new chapters": right here, since the app's download queue may not be running.
        let mut items = crate::commands::auto_download_items(&state, &res)?;
        if !items.is_empty() && !crate::downloads::network_allowed(&state) {
            crate::log_info!("update", "background: not on Wi-Fi, skipping {} downloads", items.len());
            items.clear();
        }
        for (i, item) in items.iter().enumerate() {
            report(1, i, items.len(), &format!("{} · {}", item.chapter_name, item.novel_title));
            match crate::downloads::fetch_and_save(&state, item, &|_, _| {}) {
                Ok(()) => res.downloads += 1,
                Err(e) => res.errors.push(format!("{} {}: {e:#}", item.novel_title, item.chapter_name)),
            }
        }
        if !items.is_empty() {
            report(1, items.len(), items.len(), "");
            crate::log_info!("update", "background: downloaded {}/{} new chapters", res.downloads, items.len());
        }
        if widget_count() > 0 && let Err(e) = crate::widget::refresh(&state) {
            crate::log_warn!("widget", "{e:#}");
        }
        for e in &res.errors {
            crate::log_warn!("update", "background: {e}");
        }
        Ok(serde_json::to_string(&res)?)
    })()
    .unwrap_or_else(|e| {
        crate::log_error!("update", "background: {e:#}");
        serde_json::json!({ "error": format!("{e:#}") }).to_string()
    });
    env.new_string(out).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}

// ---- background automatic backup ---------------------------------------------------------

/// BackupJob.nativeBackup: makes an automatic backup if one is due, with the hours and count from
/// the app's settings. Returns `{"name": ...}` (made), `{"name": null}` (not due) or `{"error": ...}`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_kizuna_beta_BackupJob_00024Companion_nativeBackup<'l>(
    mut env: JNIEnv<'l>,
    _this: JObject<'l>,
    data_dir: JString<'l>,
    cache_dir: JString<'l>,
) -> jstring {
    let data_dir: String = env.get_string(&data_dir).map(Into::into).unwrap_or_default();
    let cache_dir: String = env.get_string(&cache_dir).map(Into::into).unwrap_or_default();
    let out = (|| -> anyhow::Result<String> {
        let state = crate::commands::AppState::open(Path::new(&data_dir), Path::new(&cache_dir).join("image-cache"))?;
        let settings = state.db.settings()?;
        let num = |k: &str, d: u64| settings.get(k).and_then(Value::as_u64).unwrap_or(d);
        let hours = num("autoBackupHours", 24) as u32;
        if hours == 0 {
            return Ok(serde_json::json!({ "name": null }).to_string());
        }
        let name = crate::commands::auto_backup(&state, hours, num("autoBackupKeep", 5) as usize, false)?;
        crate::log_info!("backup", "background: {}", name.as_deref().unwrap_or("not due"));
        Ok(serde_json::json!({ "name": name }).to_string())
    })()
    .unwrap_or_else(|e| {
        crate::log_error!("backup", "background: {e:#}");
        serde_json::json!({ "error": format!("{e:#}") }).to_string()
    });
    env.new_string(out).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}

/// Called once per process (MainActivity and LibraryUpdateJob) before any Rust networking: without it
/// every HTTPS request from reqwest fails on Android ("couldn't connect").
#[jni22::jni_mangle("app.kizuna.beta.KizunaNative")]
pub fn init_tls<'caller>(
    mut unowned_env: jni22::EnvUnowned<'caller>,
    _class: jni22::objects::JClass<'caller>,
    context: jni22::objects::JObject<'caller>,
) {
    use jni22::errors::ThrowRuntimeExAndDefault;
    unowned_env
        .with_env(|env| rustls_platform_verifier::android::init_with_env(env, context))
        .resolve::<ThrowRuntimeExAndDefault>();
}

/// Debug check (DebugHooks): one request through `browser::request` (the path Cloudflare-protected novel sources use).
/// Blocks until done, so MainActivity calls it off the main thread.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_kizuna_beta_KizunaNative_browserFetch<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    url: JString<'l>,
) -> jstring {
    let url: String = env.get_string(&url).map(Into::into).unwrap_or_default();
    let t = Instant::now();
    let out = match crate::browser::request(&url, "GET", None, &[]) {
        Ok(body) => format!("ok in {} ms, {} bytes: {}", t.elapsed().as_millis(), body.len(), body.chars().take(160).collect::<String>().replace('\n', " ")),
        Err(e) => format!("error after {} ms: {e:#}", t.elapsed().as_millis()),
    };
    env.new_string(out).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}
