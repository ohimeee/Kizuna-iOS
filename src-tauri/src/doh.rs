//! DNS over HTTPS (More -> Settings -> Browse -> DNS over HTTPS), for networks that block or tamper
//! with sites through their DNS. Off by default. The plugins' HTTP client (plugins/http.rs) always
//! resolves through [`Resolver`], which asks the chosen provider's JSON API, or the system when it's
//! off, so a change applies to the next lookup. The choice is also written to `<data dir>/doh`, which
//! Mihon extensions' OkHttp client reads (kizuna-mihon NetworkHelper's KizunaDns).
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

use reqwest::dns::{Addrs, Name, Resolve, Resolving};

pub const SETTING: &str = "dohProvider";

pub struct Provider {
    pub id: &'static str,
    host: &'static str,
    url: &'static str,
    /// The provider's own addresses, so looking it up never needs DNS (or itself).
    ips: [IpAddr; 2],
}

const fn v4(a: u8, b: u8, c: u8, d: u8) -> IpAddr {
    IpAddr::V4(std::net::Ipv4Addr::new(a, b, c, d))
}

pub const PROVIDERS: &[Provider] = &[
    Provider { id: "cloudflare", host: "cloudflare-dns.com", url: "https://cloudflare-dns.com/dns-query", ips: [v4(1, 1, 1, 1), v4(1, 0, 0, 1)] },
    Provider { id: "google", host: "dns.google", url: "https://dns.google/resolve", ips: [v4(8, 8, 8, 8), v4(8, 8, 4, 4)] },
    Provider { id: "adguard", host: "dns-unfiltered.adguard.com", url: "https://dns-unfiltered.adguard.com/resolve", ips: [v4(94, 140, 14, 140), v4(94, 140, 14, 141)] },
];

static CHOICE: RwLock<Option<&'static Provider>> = RwLock::new(None);
static FILE: OnceLock<PathBuf> = OnceLock::new();
/// name -> (addresses, expiry), per provider id.
static CACHE: LazyLock<Mutex<HashMap<(String, &'static str), (Vec<IpAddr>, Instant)>>> = LazyLock::new(Default::default);

fn find(id: &str) -> Option<&'static Provider> {
    PROVIDERS.iter().find(|p| p.id == id)
}

/// At startup (AppState::open): the saved choice, also written for the Kotlin side.
pub fn init(data_dir: &std::path::Path, id: &str) {
    let _ = FILE.set(data_dir.join("doh"));
    set(id);
}

/// A new choice ("" or an unknown id = off).
pub fn set(id: &str) {
    let p = find(id);
    *CHOICE.write().unwrap_or_else(|e| e.into_inner()) = p;
    if let Some(f) = FILE.get() {
        let _ = std::fs::write(f, p.map(|p| p.id).unwrap_or(""));
    }
}

fn current() -> Option<&'static Provider> {
    *CHOICE.read().unwrap_or_else(|e| e.into_inner())
}

/// The client that talks to the providers: pinned to their IPs, so it never resolves anything.
static DOH_CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    let mut b = reqwest::Client::builder().connect_timeout(Duration::from_secs(8)).timeout(Duration::from_secs(10)).no_proxy();
    for p in PROVIDERS {
        let addrs: Vec<SocketAddr> = p.ips.iter().map(|ip| SocketAddr::new(*ip, 443)).collect();
        b = b.resolve_to_addrs(p.host, &addrs);
    }
    b.build().expect("DoH client")
});

#[derive(serde::Deserialize)]
struct Answer {
    #[serde(rename = "type")]
    kind: u16,
    #[serde(rename = "TTL", default)]
    ttl: u64,
    data: String,
}

#[derive(serde::Deserialize)]
struct Reply {
    #[serde(rename = "Status", default)]
    status: u32,
    /// Missing or `null` (AdGuard) when there's nothing.
    #[serde(rename = "Answer", default)]
    answer: Option<Vec<Answer>>,
}

/// One record type (1 = A, 28 = AAAA): the addresses and the shortest TTL.
async fn query(p: &Provider, name: &str, kind: u16) -> anyhow::Result<(Vec<IpAddr>, u64)> {
    let reply: Reply = DOH_CLIENT
        .get(p.url)
        .query(&[("name", name), ("type", if kind == 1 { "A" } else { "AAAA" })])
        .header("accept", "application/dns-json")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    // 3 = NXDOMAIN: a real answer ("no such site"), not a failure to fall back from.
    anyhow::ensure!(reply.status == 0 || reply.status == 3, "DNS status {}", reply.status);
    let mut ttl = u64::MAX;
    let ips = reply
        .answer
        .iter()
        .flatten()
        .filter(|a| a.kind == kind)
        .filter_map(|a| {
            ttl = ttl.min(a.ttl);
            a.data.parse().ok()
        })
        .collect();
    Ok((ips, ttl))
}

pub async fn lookup(p: &'static Provider, name: &str) -> anyhow::Result<Vec<IpAddr>> {
    let key = (name.to_ascii_lowercase(), p.id);
    if let Some((ips, until)) = CACHE.lock().unwrap_or_else(|e| e.into_inner()).get(&key)
        && *until > Instant::now()
    {
        return Ok(ips.clone());
    }
    let (a, aaaa) = tokio::join!(query(p, name, 1), query(p, name, 28));
    // IPv4 first: many phone networks have no working IPv6.
    let (mut ips, mut ttl) = a?;
    if let Ok((v6, t6)) = aaaa {
        ips.extend(v6);
        ttl = ttl.min(t6);
    }
    anyhow::ensure!(!ips.is_empty(), "{name} not found ({} DNS)", p.id);
    crate::log_info!("dns", "{name}: {} via {}", ips.len(), p.id);
    let ttl = Duration::from_secs(ttl.clamp(60, 600));
    CACHE.lock().unwrap_or_else(|e| e.into_inner()).insert(key, (ips.clone(), Instant::now() + ttl));
    Ok(ips)
}

async fn system(name: String) -> std::io::Result<Vec<SocketAddr>> {
    tokio::task::spawn_blocking(move || std::net::ToSocketAddrs::to_socket_addrs(&(name.as_str(), 0)).map(Iterator::collect))
        .await
        .map_err(std::io::Error::other)?
}

/// reqwest's resolver for the plugins' client.
pub struct Resolver;

impl Resolve for Resolver {
    fn resolve(&self, name: Name) -> Resolving {
        let name = name.as_str().to_string();
        Box::pin(async move {
            let addrs: Vec<SocketAddr> = match current() {
                None => system(name).await?,
                Some(p) => match lookup(p, &name).await {
                    Ok(ips) => ips.into_iter().map(|ip| SocketAddr::new(ip, 0)).collect(),
                    // The provider itself unreachable (a network that blocks DoH): the system's
                    // answer beats no answer. "Not found" is an answer and isn't retried.
                    Err(e) if e.to_string().contains("not found") => return Err(e.into()),
                    Err(e) => {
                        crate::log_warn!("dns", "{}: {e:#}; using the system's DNS", p.id);
                        system(name).await?
                    }
                },
            };
            Ok(Box::new(addrs.into_iter()) as Addrs)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Live: each provider answers for a well-known name. `cargo test --lib doh -- --ignored`
    #[test]
    #[ignore]
    fn providers_answer() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        for p in PROVIDERS {
            let ips = rt.block_on(lookup(p, "github.com")).unwrap_or_else(|e| panic!("{}: {e:#}", p.id));
            assert!(!ips.is_empty(), "{}", p.id);
            let err = rt.block_on(lookup(p, "no-such-name.invalid")).unwrap_err();
            assert!(err.to_string().contains("not found"), "{}: {err:#}", p.id);
        }
    }
}
