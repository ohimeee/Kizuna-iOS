//! Desktop sign-in to Google. The browser opens Google's page, which sends the user back to a
//! one-time listener on 127.0.0.1 (Google's loopback flow for installed apps, with PKCE). The
//! refresh token stays in `sync_meta`; access tokens are kept in memory until they expire.
//!
//! The client id and secret are built in from `KIZUNA_GOOGLE_CLIENT` (the client JSON from Google
//! Cloud, see build.rs). Google treats a desktop client's secret as not confidential, but it stays
//! out of the repository; a build without it says sync isn't set up.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use base64::Engine;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::drive;
use crate::db::Db;

const CLIENT_ID: Option<&str> = option_env!("KIZUNA_GOOGLE_CLIENT_ID");
const CLIENT_SECRET: Option<&str> = option_env!("KIZUNA_GOOGLE_CLIENT_SECRET");
const SCOPE: &str = "https://www.googleapis.com/auth/drive.appdata";
const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const REVOKE_URL: &str = "https://oauth2.googleapis.com/revoke";
/// `sync_meta` row holding the refresh token.
const REFRESH: &str = "google_refresh";
/// How long the browser page may take before sign-in gives up.
const WAIT: Duration = Duration::from_secs(300);

/// The access token and when to stop using it (a minute before Google's expiry).
static CACHED: Mutex<Option<(String, Instant)>> = Mutex::new(None);

pub fn configured() -> bool {
    CLIENT_ID.is_some() && CLIENT_SECRET.is_some()
}

/// A token for Drive. Interactive: always through the browser. Otherwise the cached or refreshed
/// one, or None when the user has to sign in again. `stale` is a token Drive just refused.
pub fn token(app: &tauri::AppHandle, db: &Db, interactive: bool, stale: Option<&str>) -> Result<Option<String>> {
    let (id, secret) = client()?;
    if interactive {
        let t = browser_sign_in(app, id, secret)?;
        let refresh = t.refresh_token.clone().ok_or_else(|| anyhow!("Google didn't allow offline access: sign in again"))?;
        drive::set_meta(db, REFRESH, &refresh)?;
        return Ok(Some(keep(t)));
    }
    {
        let cached = CACHED.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((t, until)) = cached.as_ref() {
            if Instant::now() < *until && Some(t.as_str()) != stale {
                return Ok(Some(t.clone()));
            }
        }
    }
    let Some(refresh) = drive::meta(db, REFRESH)? else { return Ok(None) };
    match exchange(&[
        ("client_id", id),
        ("client_secret", secret),
        ("refresh_token", &refresh),
        ("grant_type", "refresh_token"),
    ]) {
        Ok(t) => Ok(Some(keep(t))),
        // Revoked in the Google account, or expired (testing-mode clients' tokens last 7 days).
        Err(e) if e.to_string().contains("invalid_grant") => {
            forget(db)?;
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

/// Signs this device out: drops the tokens and asks Google to revoke them (best effort).
pub fn forget(db: &Db) -> Result<()> {
    *CACHED.lock().unwrap_or_else(|e| e.into_inner()) = None;
    if let Some(refresh) = drive::meta(db, REFRESH)? {
        db.transaction(|tx| Ok(tx.execute("DELETE FROM sync_meta WHERE k = ?1", [REFRESH])?))?;
        std::thread::spawn(move || {
            let body = form(&[("token", &refresh)]);
            let _ = http().and_then(|c| {
                c.post(REVOKE_URL)
                    .header("Content-Type", "application/x-www-form-urlencoded")
                    .body(body)
                    .send()
                    .map_err(Into::into)
            });
        });
    }
    Ok(())
}

fn client() -> Result<(&'static str, &'static str)> {
    match (CLIENT_ID, CLIENT_SECRET) {
        (Some(id), Some(secret)) => Ok((id, secret)),
        _ => bail!("Sync isn't set up in this build"),
    }
}

#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    expires_in: Option<u64>,
    refresh_token: Option<String>,
}

fn keep(t: Tokens) -> String {
    let life = Duration::from_secs(t.expires_in.unwrap_or(3600).saturating_sub(60));
    *CACHED.lock().unwrap_or_else(|e| e.into_inner()) = Some((t.access_token.clone(), Instant::now() + life));
    t.access_token
}

fn browser_sign_in(app: &tauri::AppHandle, id: &str, secret: &str) -> Result<Tokens> {
    use tauri_plugin_opener::OpenerExt;
    let listener = TcpListener::bind("127.0.0.1:0").context("Couldn't start sign-in")?;
    let redirect = format!("http://127.0.0.1:{}", listener.local_addr()?.port());
    let verifier = random_text(32)?;
    let state = random_text(16)?;
    let challenge = b64(&Sha256::digest(verifier.as_bytes()));
    let url = url::Url::parse_with_params(
        AUTH_URL,
        &[
            ("client_id", id),
            ("redirect_uri", &redirect),
            ("response_type", "code"),
            ("scope", SCOPE),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("state", &state),
            ("access_type", "offline"),
            // Without it Google leaves out the refresh token when this app was allowed before.
            ("prompt", "consent"),
        ],
    )?;
    app.opener().open_url(url.as_str(), None::<&str>).map_err(|e| anyhow!("Couldn't open the browser: {e}"))?;

    let code = wait_for_code(&listener, &state)?;
    exchange(&[
        ("client_id", id),
        ("client_secret", secret),
        ("code", &code),
        ("code_verifier", &verifier),
        ("redirect_uri", &redirect),
        ("grant_type", "authorization_code"),
    ])
}

/// Waits for Google to send the browser back with `?code=...` (or `?error=...`).
fn wait_for_code(listener: &TcpListener, state: &str) -> Result<String> {
    listener.set_nonblocking(true)?;
    let deadline = Instant::now() + WAIT;
    loop {
        if Instant::now() > deadline {
            bail!("Google sign-in didn't finish");
        }
        let mut stream = match listener.accept() {
            Ok((s, _)) => s,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        let mut line = String::new();
        if BufReader::new(&stream).read_line(&mut line).is_err() {
            continue;
        }
        let path = line.split_whitespace().nth(1).unwrap_or("/");
        let Ok(u) = url::Url::parse(&format!("http://127.0.0.1{path}")) else { continue };
        let get = |k: &str| u.query_pairs().find(|(n, _)| n == k).map(|(_, v)| v.into_owned());
        // The browser also asks for /favicon.ico and the like.
        if get("code").is_none() && get("error").is_none() {
            reply(&mut stream, "404 Not Found", "");
            continue;
        }
        if get("state").as_deref() != Some(state) {
            reply(&mut stream, "400 Bad Request", &page("This sign-in link is out of date. Try again from Kizuna."));
            continue;
        }
        if let Some(err) = get("error") {
            reply(&mut stream, "200 OK", &page("Sign-in cancelled. You can close this tab."));
            bail!(if err == "access_denied" { "Sign-in cancelled".to_string() } else { format!("Google sign-in failed: {err}") });
        }
        reply(&mut stream, "200 OK", &page("Signed in. You can close this tab and go back to Kizuna."));
        return Ok(get("code").unwrap_or_default());
    }
}

fn reply(stream: &mut TcpStream, status: &str, body: &str) {
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.flush();
}

fn page(text: &str) -> String {
    format!(
        "<!doctype html><meta charset=utf-8><title>Kizuna</title>\
         <body style=\"font:18px system-ui,sans-serif;background:#141414;color:#eee;display:grid;place-items:center;height:90vh\">\
         <p>{text}</p>"
    )
}

fn exchange(fields: &[(&str, &str)]) -> Result<Tokens> {
    let resp = http()?
        .post(TOKEN_URL)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(form(fields))
        .send()
        .context("Couldn't reach Google")?;
    let status = resp.status();
    let text = resp.text()?;
    if !status.is_success() {
        #[derive(Deserialize)]
        struct Err {
            error: String,
        }
        let err = serde_json::from_str::<Err>(&text).map(|e| e.error).unwrap_or_else(|_| status.to_string());
        bail!("Google sign-in failed: {err}");
    }
    Ok(serde_json::from_str(&text)?)
}

fn form(fields: &[(&str, &str)]) -> String {
    url::form_urlencoded::Serializer::new(String::new()).extend_pairs(fields).finish()
}

fn http() -> Result<reqwest::blocking::Client> {
    Ok(reqwest::blocking::Client::builder().timeout(Duration::from_secs(30)).build()?)
}

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// Unguessable text for PKCE and the state check.
fn random_text(bytes: usize) -> Result<String> {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).map_err(|e| anyhow!("No random numbers: {e}"))?;
    Ok(b64(&buf))
}
