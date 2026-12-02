//! Name lookup for the HTTP clients: rotates through every address a CDN offers, so parallel
//! connections land on different edge servers. Optionally over HTTPS (DoH).
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use serde::Deserialize;
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

/// Set from the settings.
pub static DOH: AtomicBool = AtomicBool::new(false);

type Cache = HashMap<String, (Instant, Vec<IpAddr>)>;
static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(Default::default);
static TURN: AtomicUsize = AtomicUsize::new(0);

pub struct Resolver;

impl Resolve for Resolver {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let host = name.as_str().to_string();
            let mut ips = lookup(&host).await?;
            if ips.is_empty() {
                return Err(format!("no address for {host}").into());
            }
            // Rotate inside the preferred family only; the other one stays as fallback.
            let v6 = ips[0].is_ipv6();
            let (mut first, rest): (Vec<_>, Vec<_>) = ips.drain(..).partition(|i| i.is_ipv6() == v6);
            let k = TURN.fetch_add(1, Relaxed) % first.len();
            first.rotate_left(k);
            first.extend(rest);
            Ok(Box::new(first.into_iter().map(|ip| SocketAddr::new(ip, 0))) as Addrs)
        })
    }
}

async fn lookup(host: &str) -> Result<Vec<IpAddr>, Box<dyn std::error::Error + Send + Sync>> {
    if let Some((at, ips)) = CACHE.lock().unwrap().get(host)
        && at.elapsed() < Duration::from_secs(60)
    {
        return Ok(ips.clone());
    }
    let mut ips = Vec::new();
    // Names that only exist on this network never leave it.
    if DOH.load(Relaxed) && host.contains('.') && !host.ends_with(".local") {
        ips = doh(host).await.unwrap_or_default();
    }
    if ips.is_empty() {
        ips = tokio::net::lookup_host((host, 0)).await?.map(|a| a.ip()).collect();
    }
    let mut c = CACHE.lock().unwrap();
    if c.len() > 1000 {
        c.clear();
    }
    c.insert(host.into(), (Instant::now(), ips.clone()));
    Ok(ips)
}

#[derive(Deserialize)]
struct Answer {
    #[serde(rename = "Answer", default)]
    answer: Vec<Record>,
}
#[derive(Deserialize)]
struct Record {
    data: String,
}

pub async fn doh(host: &str) -> Option<Vec<IpAddr>> {
    // By address, so looking this one up does not need DNS.
    static CLIENT: LazyLock<Option<reqwest::Client>> =
        LazyLock::new(|| reqwest::Client::builder().timeout(Duration::from_secs(4)).build().ok());
    let c = CLIENT.as_ref()?;
    let ask = async |kind: &str| -> Option<Vec<IpAddr>> {
        let url = url::Url::parse_with_params("https://1.1.1.1/dns-query", [("name", host), ("type", kind)]).ok()?;
        let r = c.get(url).header("accept", "application/dns-json").send().await.ok()?;
        let a: Answer = serde_json::from_slice(&r.bytes().await.ok()?).ok()?;
        Some(a.answer.into_iter().filter_map(|r| r.data.parse().ok()).collect())
    };
    let (v4, v6) = tokio::join!(ask("A"), ask("AAAA"));
    let mut all = v4.unwrap_or_default();
    all.extend(v6.unwrap_or_default());
    Some(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn rotates_addresses() {
        let ips: Vec<IpAddr> = ["10.0.0.1", "10.0.0.2", "10.0.0.3"].iter().map(|s| s.parse().unwrap()).collect();
        CACHE.lock().unwrap().insert("cdn.test".into(), (Instant::now(), ips));
        let mut firsts = std::collections::HashSet::new();
        for _ in 0..6 {
            let mut a = Resolver.resolve("cdn.test".parse().unwrap()).await.unwrap();
            firsts.insert(a.next().unwrap().ip());
        }
        assert_eq!(firsts.len(), 3);
    }
}
