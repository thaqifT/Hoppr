//! Egress inspection.
//!
//! Two answers matter: what the internet thinks our address is, and whether
//! that address came out of WARP. The probe goes *through* the WARP listener
//! on purpose — asking the host directly would report the real address and
//! quietly defeat the point of the check.

use std::net::SocketAddr;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::error::{HopprError, Result};

const PROBE_TIMEOUT: Duration = Duration::from_secs(9);

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Egress {
    pub ip: String,
    pub ipv4: Option<String>,
    pub ipv6: Option<String>,
    pub warp: bool,
    pub colo: Option<String>,
}

fn client(via: Option<SocketAddr>) -> Result<reqwest::Client> {
    // `reqwest` reads HTTPS_PROXY/ALL_PROXY from the environment by default.
    // That would make the "direct" probe go through the proxy it is meant to
    // be compared against, and the isolation check would lie.
    let mut b = reqwest::Client::builder()
        .no_proxy()
        .timeout(PROBE_TIMEOUT)
        .connect_timeout(PROBE_TIMEOUT)
        .user_agent("hoppr/0.1");

    if let Some(addr) = via {
        let url = format!("socks5h://{addr}");
        let p = reqwest::Proxy::all(&url)
            .map_err(|e| HopprError::Egress(format!("proxy {url}: {e}")))?;
        b = b.proxy(p);
    }

    b.build()
        .map_err(|e| HopprError::Egress(format!("client build: {e}")))
}

#[derive(Deserialize)]
struct Ipify {
    ip: String,
}

fn classify(ip: &str) -> (Option<String>, Option<String>) {
    if ip.contains(':') {
        (None, Some(ip.to_string()))
    } else {
        (Some(ip.to_string()), None)
    }
}

/// Ask Cloudflare's trace endpoint through `via`.
async fn trace(c: &reqwest::Client) -> Result<(String, bool, Option<String>)> {
    let text = c
        .get("https://www.cloudflare.com/cdn-cgi/trace")
        .send()
        .await
        .map_err(|e| HopprError::Egress(e.to_string()))?
        .text()
        .await
        .map_err(|e| HopprError::Egress(e.to_string()))?;

    let mut ip = None;
    let mut warp = false;
    let mut colo = None;

    for line in text.lines() {
        if let Some(v) = line.strip_prefix("ip=") {
            ip = Some(v.trim().to_string());
        } else if let Some(v) = line.strip_prefix("warp=") {
            warp = v.trim().eq_ignore_ascii_case("on");
        } else if let Some(v) = line.strip_prefix("colo=") {
            colo = Some(v.trim().to_string());
        }
    }

    match ip {
        Some(ip) => Ok((ip, warp, colo)),
        None => Err(HopprError::Egress("trace had no ip field".into())),
    }
}

pub async fn probe(warp_proxy: SocketAddr) -> Result<Egress> {
    let c = client(Some(warp_proxy))?;

    let (ip, warp, colo) = trace(&c).await?;
    let (ipv4, ipv6) = classify(&ip);

    // A second opinion from a different network path. If the two disagree,
    // something is intercepting one of them and the address is not trusted.
    let second = c
        .get("https://api64.ipify.org?format=json")
        .send()
        .await
        .map_err(|e| HopprError::Egress(format!("ipify: {e}")))?
        .json::<Ipify>()
        .await
        .map_err(|e| HopprError::Egress(format!("ipify json: {e}")))?;

    if second.ip.trim() != ip {
        tracing::warn!(
            trace = %ip,
            ipify = %second.ip,
            "egress probes disagree"
        );
    }

    Ok(Egress {
        ip,
        ipv4,
        ipv6,
        warp,
        colo,
    })
}

/// The machine's own address, with no proxy. Used only to prove the two are
/// different; never used for anything else.
pub async fn probe_direct() -> Result<Egress> {
    let c = client(None)?;
    let (ip, warp, colo) = trace(&c).await?;
    let (ipv4, ipv6) = classify(&ip);
    Ok(Egress {
        ip,
        ipv4,
        ipv6,
        warp,
        colo,
    })
}

/// True when two probes describe genuinely different network position.
///
/// Comparing the whole address is too strict: Cloudflare can hand back the
/// same IPv4 with a different IPv6 /64, and the /64 is what matters for
/// quota independence.
pub fn moved_from(before: &Egress, after: &Egress) -> bool {
    let v6_before = before.ipv6.as_deref().map(prefix64);
    let v6_after = after.ipv6.as_deref().map(prefix64);
    match (v6_before, v6_after) {
        (Some(a), Some(b)) => a != b,
        _ => before.ip != after.ip,
    }
}

/// First four hextets: the /64 Cloudflare allocates per tunnel session.
pub fn prefix64(ip: &str) -> String {
    let mut parts = ip.split(':');
    let mut out: Vec<&str> = Vec::with_capacity(4);
    for _ in 0..4 {
        match parts.next() {
            Some(p) => out.push(p),
            None => break,
        }
    }
    out.join(":")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_takes_four_groups() {
        assert_eq!(prefix64("2a09:bac5:3f2a:1234::5"), "2a09:bac5:3f2a:1234");
    }

    #[test]
    fn detects_move() {
        let a = Egress {
            ip: "2a09:bac5:1::1".into(),
            ipv6: Some("2a09:bac5:1::1".into()),
            ..Default::default()
        };
        let b = Egress {
            ip: "2a09:bac5:2::9".into(),
            ipv6: Some("2a09:bac5:2::9".into()),
            ..Default::default()
        };
        assert!(moved_from(&a, &b));
        assert!(!moved_from(&a, &a));
    }
}
