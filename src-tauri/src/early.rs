//! Android: opens the library before Tauri is up. MainActivity starts it as soon as the Rust library
//! is loaded (KizunaNative.openEarly), so it runs while the web engine and the window are starting,
//! and is done before the page can ask for anything.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use jni::JNIEnv;
use jni::objects::{JClass, JString};

use crate::commands::AppState;

/// Once per process: a later MainActivity finds the app already running.
static ASKED: AtomicBool = AtomicBool::new(false);
static OPENING: Mutex<Option<JoinHandle<anyhow::Result<AppState>>>> = Mutex::new(None);

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_kizuna_beta_KizunaNative_openEarly<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    data_dir: JString<'l>,
    cache_dir: JString<'l>,
) {
    let mut path = |s: &JString| env.get_string(s).map(|s| PathBuf::from(String::from(s)));
    let (Ok(data), Ok(cache)) = (path(&data_dir), path(&cache_dir)) else { return };
    if ASKED.swap(true, Ordering::SeqCst) {
        return;
    }
    let opening = std::thread::spawn(move || AppState::open(&data, cache.join("image-cache")));
    *OPENING.lock().unwrap_or_else(|e| e.into_inner()) = Some(opening);
}

/// The library opened early, waiting for it if need be. None when it wasn't asked for or failed:
/// setup then opens it the usual way and reports the error.
pub fn take() -> Option<Arc<AppState>> {
    let opening = OPENING.lock().unwrap_or_else(|e| e.into_inner()).take()?;
    opening.join().ok()?.ok().map(Arc::new)
}
