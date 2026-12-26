//! The sync files in Google Drive's hidden app folder (`drive.appdata` scope: Kizuna sees only its
//! own files there, and the user's Drive doesn't list them). One file per device,
//! `kizuna-sync-<device>.json.gz`; each device writes only its own.
//!
//! The access token comes from the platform: Android's Google sign-in, Desktop's browser sign-in.

use std::collections::HashMap;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use serde::Deserialize;

use super::{decode, encode, Merged};
use crate::db::Db;

const PREFIX: &str = "kizuna-sync-";
const SUFFIX: &str = ".json.gz";

/// A file in the app folder.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteFile {
    pub id: String,
    pub name: String,
    /// Changes whenever the file's content does.
    #[serde(default)]
    pub modified_time: String,
}

/// Where the files live: Google Drive, or memory in tests.
pub trait Store {
    fn list(&self) -> Result<Vec<RemoteFile>>;
    fn download(&self, id: &str) -> Result<Vec<u8>>;
    fn create(&self, name: &str, bytes: &[u8]) -> Result<RemoteFile>;
    fn update(&self, id: &str, bytes: &[u8]) -> Result<RemoteFile>;
}

/// What one sync did.
#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct SyncOutcome {
    /// Other devices' files read this time (unchanged ones are skipped).
    pub read: usize,
    /// Other devices that have a file.
    pub devices: usize,
    pub merged: Merged,
    /// This device's file was written (it had changed).
    pub uploaded: bool,
}

/// Reads the other devices' files that changed since last time, merges them in, and writes this
/// device's file if its content changed.
pub fn sync(db: &Db, store: &dyn Store) -> Result<SyncOutcome> {
    sync_with(db, store, &HashMap::new()).map(|(out, _)| out)
}

/// `sync`, also sending `names` (this device's source names) along with the titles that use them.
/// Returns the other devices' source names too.
pub fn sync_with(db: &Db, store: &dyn Store, names: &HashMap<String, String>) -> Result<(SyncOutcome, HashMap<String, String>)> {
    let mut out = SyncOutcome::default();
    let mut theirs = HashMap::new();
    let device = db.transaction(|tx| super::device_id(tx))?;
    let mine = format!("{PREFIX}{device}{SUFFIX}");
    let files = store.list()?;
    for f in files.iter().filter(|f| f.name.starts_with(PREFIX) && f.name.ends_with(SUFFIX) && f.name != mine) {
        out.devices += 1;
        let seen_key = format!("seen:{}", f.id);
        if meta(db, &seen_key)?.as_deref() == Some(f.modified_time.as_str()) {
            continue;
        }
        let bytes = store.download(&f.id).with_context(|| format!("downloading {}", f.name))?;
        let snapshot = decode(&bytes)?;
        theirs.extend(snapshot.sources.iter().map(|(k, v)| (k.clone(), v.clone())));
        let merged = db.sync_merge(&snapshot)?;
        out.read += 1;
        out.merged.categories += merged.categories;
        out.merged.titles += merged.titles;
        out.merged.chapters += merged.chapters;
        set_meta(db, &seen_key, &f.modified_time)?;
    }
    // Our own file, unless nothing in it changed since it was last written.
    let mut snapshot = db.sync_snapshot()?;
    snapshot.at = 0; // not part of "changed"
    for t in &snapshot.titles {
        if let Some(n) = names.get(&t.source_id).filter(|n| !n.is_empty()) {
            snapshot.sources.insert(t.source_id.clone(), n.clone());
        }
    }
    let hash = format!("{:x}", md5::compute(serde_json::to_vec(&snapshot)?));
    let own = files.iter().find(|f| f.name == mine);
    if own.is_none() || meta(db, "uploaded")?.as_deref() != Some(hash.as_str()) {
        snapshot.at = crate::db::now_ms();
        let bytes = encode(&snapshot)?;
        let written = match own {
            Some(f) => store.update(&f.id, &bytes)?,
            None => store.create(&mine, &bytes)?,
        };
        // Our own write isn't news to us.
        set_meta(db, &format!("seen:{}", written.id), &written.modified_time)?;
        set_meta(db, "uploaded", &hash)?;
        out.uploaded = true;
    }
    set_meta(db, "last_sync", &crate::db::now_ms().to_string())?;
    Ok((out, theirs))
}

/// Forgets which files were read and what was written, so the next sync reads and writes everything
/// (after signing in with another account).
pub fn forget_remote(db: &Db) -> Result<()> {
    db.transaction(|tx| Ok(tx.execute("DELETE FROM sync_meta WHERE k LIKE 'seen:%' OR k IN ('uploaded', 'last_sync')", [])?))?;
    Ok(())
}

/// When the last sync finished (ms), if ever.
pub fn last_sync(db: &Db) -> Result<Option<i64>> {
    Ok(meta(db, "last_sync")?.and_then(|v| v.parse().ok()))
}

pub(crate) fn meta(db: &Db, k: &str) -> Result<Option<String>> {
    use rusqlite::OptionalExtension;
    db.transaction(|tx| {
        Ok(tx
            .query_row("SELECT CAST(v AS TEXT) FROM sync_meta WHERE k = ?1", [k], |r| r.get(0))
            .optional()?)
    })
}

pub(crate) fn set_meta(db: &Db, k: &str, v: &str) -> Result<()> {
    db.transaction(|tx| Ok(tx.execute("INSERT OR REPLACE INTO sync_meta (k, v) VALUES (?1, ?2)", [k, v])?))?;
    Ok(())
}

// ---- Google Drive -------------------------------------------------------------------------------

const API: &str = "https://www.googleapis.com/drive/v3/files";
const UPLOAD: &str = "https://www.googleapis.com/upload/drive/v3/files";
const FIELDS: &str = "id,name,modifiedTime";

pub struct Drive {
    token: String,
    http: reqwest::blocking::Client,
}

impl Drive {
    pub fn new(access_token: &str) -> Result<Self> {
        let http = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(60))
            .connect_timeout(Duration::from_secs(15))
            .build()?;
        Ok(Self { token: access_token.to_string(), http })
    }

    fn send(&self, req: reqwest::blocking::RequestBuilder) -> Result<reqwest::blocking::Response> {
        let res = req.bearer_auth(&self.token).send().map_err(|e| anyhow!("Couldn't reach Google Drive: {e}"))?;
        let status = res.status();
        if status.is_success() {
            return Ok(res);
        }
        let body = res.text().unwrap_or_default();
        match status.as_u16() {
            401 => bail!(SIGNED_OUT),
            403 if body.contains("storageQuotaExceeded") => bail!("Your Google Drive is full"),
            403 if body.contains("accessNotConfigured") || body.contains("SERVICE_DISABLED") => {
                bail!("Google Drive access isn't switched on for Kizuna's Google project")
            }
            403 => bail!("Google Drive refused access ({})", first_line(&body)),
            _ => bail!("Google Drive answered {status}: {}", first_line(&body)),
        }
    }
}

/// The error a stale or revoked token gives; the app asks for a new token (or a new sign-in).
pub const SIGNED_OUT: &str = "Signed out of Google: sign in again";

fn first_line(s: &str) -> String {
    let msg = serde_json::from_str::<serde_json::Value>(s)
        .ok()
        .and_then(|v| v["error"]["message"].as_str().map(str::to_string))
        .unwrap_or_else(|| s.to_string());
    msg.lines().next().unwrap_or_default().chars().take(160).collect()
}

impl Store for Drive {
    fn list(&self) -> Result<Vec<RemoteFile>> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Page {
            files: Vec<RemoteFile>,
            next_page_token: Option<String>,
        }
        let mut all = Vec::new();
        let mut page: Option<String> = None;
        loop {
            let mut q = vec![
                ("spaces", "appDataFolder".to_string()),
                ("fields", format!("nextPageToken,files({FIELDS})")),
                ("pageSize", "100".to_string()),
                ("q", format!("name contains '{PREFIX}' and trashed = false")),
            ];
            if let Some(p) = &page {
                q.push(("pageToken", p.clone()));
            }
            let p: Page = self.send(self.http.get(API).query(&q))?.json()?;
            all.extend(p.files);
            match p.next_page_token {
                Some(t) => page = Some(t),
                None => return Ok(all),
            }
        }
    }

    fn download(&self, id: &str) -> Result<Vec<u8>> {
        Ok(self.send(self.http.get(format!("{API}/{id}")).query(&[("alt", "media")]))?.bytes()?.to_vec())
    }

    fn create(&self, name: &str, bytes: &[u8]) -> Result<RemoteFile> {
        let meta = serde_json::json!({ "name": name, "parents": ["appDataFolder"] });
        let boundary = "kizuna-sync-boundary-7f3a";
        let mut body = format!(
            "--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{meta}\r\n--{boundary}\r\nContent-Type: application/gzip\r\n\r\n"
        )
        .into_bytes();
        body.extend_from_slice(bytes);
        body.extend_from_slice(format!("\r\n--{boundary}--").as_bytes());
        let req = self
            .http
            .post(UPLOAD)
            .query(&[("uploadType", "multipart"), ("fields", FIELDS)])
            .header("Content-Type", format!("multipart/related; boundary={boundary}"))
            .body(body);
        Ok(self.send(req)?.json()?)
    }

    fn update(&self, id: &str, bytes: &[u8]) -> Result<RemoteFile> {
        let req = self
            .http
            .patch(format!("{UPLOAD}/{id}"))
            .query(&[("uploadType", "media"), ("fields", FIELDS)])
            .header("Content-Type", "application/gzip")
            .body(bytes.to_vec());
        Ok(self.send(req)?.json()?)
    }
}
