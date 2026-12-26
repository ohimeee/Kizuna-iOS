//! Android side of Kizuna's manga add-on: Mihon extensions loaded inside the app (Kotlin,
//! `android/`), answering the same JSON requests as the desktop ext-host process, so the app's
//! manga code (`src/manga/`) is the same on both. Only the app's Rust code calls it.

use serde::{Deserialize, Serialize};
use tauri::{
    Manager, Runtime,
    plugin::{Builder, PluginHandle, TauriPlugin},
};

/// Handle to the Kotlin `MihonPlugin` (managed state on Android).
pub struct Mihon<R: Runtime>(PluginHandle<R>);

#[derive(Serialize)]
struct CallArgs<'a> {
    method: &'a str,
    /// JSON text: the request params, passed through untouched.
    params: String,
}

#[derive(Deserialize)]
struct CallResult {
    /// JSON text of the reply.
    json: String,
}

impl<R: Runtime> Mihon<R> {
    /// One request, as on desktop (`{"method", "params"}` -> result). Blocks until Kotlin answers,
    /// so never call it on the main thread.
    pub fn call(&self, method: &str, params: serde_json::Value) -> Result<serde_json::Value, String> {
        let r: CallResult = self
            .0
            .run_mobile_plugin("call", CallArgs { method, params: params.to_string() })
            .map_err(|e| e.to_string())?;
        serde_json::from_str(&r.json).map_err(|e| format!("bad reply to {method}: {e}"))
    }
}

#[derive(Deserialize)]
struct PickedFolder {
    name: Option<String>,
}

impl<R: Runtime> Mihon<R> {
    /// Opens the system folder picker for the local source. Blocks until the user picks or
    /// cancels; returns the folder's name (None when cancelled).
    pub fn pick_local_folder(&self) -> Result<Option<String>, String> {
        let r: PickedFolder = self.0.run_mobile_plugin("pickLocalFolder", ()).map_err(|e| e.to_string())?;
        Ok(r.name)
    }

    /// Opens the system folder picker for the old Kizuna's folder (to move its downloads in).
    /// Returns the tree URI, read access kept (None when cancelled).
    pub fn pick_legacy_folder(&self) -> Result<Option<String>, String> {
        let r: PickedUri = self.0.run_mobile_plugin("pickLegacyFolder", ()).map_err(|e| e.to_string())?;
        Ok(r.uri)
    }
}

#[derive(Deserialize)]
struct PickedUri {
    uri: Option<String>,
}

/// Registers the plugin. On Android it manages a [`Mihon`]; elsewhere it does nothing.
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("kizuna-mihon")
        .setup(|app, api| {
            #[cfg(target_os = "android")]
            {
                let handle = api.register_android_plugin("app.kizuna.mihon", "MihonPlugin")?;
                app.manage(Mihon(handle));
            }
            #[cfg(not(target_os = "android"))]
            let _ = (app, api);
            Ok(())
        })
        .build()
}
