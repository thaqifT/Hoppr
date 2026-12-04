//! The local CONNECT proxy.
//!
//! OpenCode is pointed at this listener via `HTTPS_PROXY`. Every tunnel is
//! opened through WARP's SOCKS5 listener, so no request can leave with the
//! machine's real address by accident. If the WARP listener is not there, the
//! request fails — it never falls back to a direct connection. That is the
//! whole safety property of this file.

use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

use crate::error::{HopprError, Result};
use crate::socks5;

/// A browser sends small headers; a CLI sends smaller ones. Anything past this
/// is either broken or hostile.
const MAX_HEADER_BYTES: usize = 16 * 1024;
const HEADER_READ_TIMEOUT: Duration = Duration::from_secs(20);

/// Hosts Hoppr will tunnel when the allowlist is on.
pub const DEFAULT_ALLOW_HOSTS: &[&str] =
    &["opencode.ai", "opencode.com", "opencode.dev", "models.dev"];

#[derive(Debug, Clone)]
pub struct ProxyConfig {
    pub listen: SocketAddr,
    pub warp_proxy: SocketAddr,
    pub allowlist_only: bool,
    pub allow_hosts: Vec<String>,
}

impl ProxyConfig {
    pub fn new(listen: SocketAddr, warp_proxy: SocketAddr) -> Self {
        Self {
            listen,
            warp_proxy,
            allowlist_only: true,
            allow_hosts: DEFAULT_ALLOW_HOSTS.iter().map(|s| s.to_string()).collect(),
        }
    }
}

#[derive(Debug, Default)]
pub struct Metrics {
    pub accepted: AtomicU64,
    pub tunnels: AtomicU64,
    pub refused_host: AtomicU64,
    pub upstream_errors: AtomicU64,
    pub bytes_up: AtomicU64,
    pub bytes_down: AtomicU64,
}

#[derive(Clone)]
pub struct Proxy {
    cfg: Arc<ProxyConfig>,
    metrics: Arc<Metrics>,
    epoch: watch::Receiver<u64>,
}

impl Proxy {
    pub fn new(cfg: ProxyConfig, epoch: watch::Receiver<u64>) -> Self {
        Self {
            cfg: Arc::new(cfg),
            metrics: Arc::new(Metrics::default()),
            epoch,
        }
    }

    pub fn metrics(&self) -> Arc<Metrics> {
        self.metrics.clone()
    }

    /// Bind the listener now so the port is known before the accept loop runs.
    ///
    /// Failures here are fatal on purpose: running without a listener would
    /// leave OpenCode pointed at a dead port.
    pub async fn bind(&self) -> Result<TcpListener> {
        TcpListener::bind(self.cfg.listen)
            .await
            .map_err(|e| HopprError::Proxy(format!("bind {}: {e}", self.cfg.listen)))
    }

    pub async fn serve(self, listener: TcpListener, mut stop: watch::Receiver<bool>) {
        loop {
            let accepted = tokio::select! {
                a = listener.accept() => a,
                _ = stop.changed() => {
                    if *stop.borrow() { break; }
                    continue;
                }
            };

            match accepted {
                Ok((stream, peer)) => {
                    self.metrics.accepted.fetch_add(1, Ordering::Relaxed);
                    let me = self.clone();
                    tokio::spawn(async move {
                        if let Err(e) = me.handle(stream).await {
                            tracing::debug!(%peer, error = %e, "connection ended");
                        }
                    });
                }
                Err(e) => {
                    tracing::warn!(error = %e, "accept failed");
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            }
        }
        tracing::info!("proxy listener stopped");
    }

    fn host_allowed(&self, host: &str) -> bool {
        if !self.cfg.allowlist_only {
            return true;
        }
        let h = host.trim_end_matches('.').to_ascii_lowercase();
        self.cfg.allow_hosts.iter().any(|suffix| {
            let s = suffix.to_ascii_lowercase();
            h == s || h.ends_with(&format!(".{s}"))
        })
    }

    async fn handle(&self, mut client: TcpStream) -> Result<()> {
        let _ = client.set_nodelay(true);

        let (header, leftover) =
            match tokio::time::timeout(HEADER_READ_TIMEOUT, read_header(&mut client)).await {
                Ok(Ok(v)) => v,
                Ok(Err(e)) => return Err(e),
                Err(_) => {
                    let _ = respond(&mut client, 408, "Request Timeout").await;
                    return Ok(());
                }
            };

        let text = match std::str::from_utf8(&header) {
            Ok(t) => t,
            Err(_) => {
                let _ = respond(&mut client, 400, "Bad Request").await;
                return Ok(());
            }
        };

        let mut lines = text.split("\r\n");
        let request_line = lines.next().unwrap_or("");
        let parts: Vec<&str> = request_line.split_whitespace().collect();
        if parts.len() < 3 {
            let _ = respond(&mut client, 400, "Bad Request").await;
            return Ok(());
        }
        let method = parts[0];
        let target = parts[1];

        if method.eq_ignore_ascii_case("CONNECT") {
            let (host, port) = match parse_authority(target) {
                Some(v) => v,
                None => {
                    let _ = respond(&mut client, 400, "Bad Request").await;
                    return Ok(());
                }
            };
            self.tunnel(client, &host, port, leftover, CONNECT_PREAMBLE)
                .await
        } else if let Some(abs) = target.strip_prefix("http://") {
            let (host, port, path) = match parse_absolute(abs) {
                Some(v) => v,
                None => {
                    let _ = respond(&mut client, 400, "Bad Request").await;
                    return Ok(());
                }
            };
            // Rewrite absolute-form to origin-form; upstream servers have no
            // idea what a proxy is.
            let mut rewritten = Vec::with_capacity(header.len() + 16);
            rewritten.extend_from_slice(format!("{method} {path} {}\r\n", parts[2]).as_bytes());
            for line in lines {
                let lower = line.to_ascii_lowercase();
                if lower.starts_with("proxy-connection:")
                    || lower.starts_with("proxy-authorization:")
                {
                    continue;
                }
                rewritten.extend_from_slice(line.as_bytes());
                rewritten.extend_from_slice(b"\r\n");
            }
            rewritten.extend_from_slice(b"\r\n");
            self.tunnel_raw(client, &host, port, rewritten, leftover)
                .await
        } else {
            let _ = respond(&mut client, 405, "Method Not Allowed").await;
            Ok(())
        }
    }

    async fn tunnel(
        &self,
        mut client: TcpStream,
        host: &str,
        port: u16,
        leftover: Vec<u8>,
        preamble: &[u8],
    ) -> Result<()> {
        if !self.host_allowed(host) {
            self.metrics.refused_host.fetch_add(1, Ordering::Relaxed);
            tracing::debug!(host, "refused: not on allowlist");
            let _ = respond(&mut client, 403, "Forbidden").await;
            return Ok(());
        }

        let mut upstream = match socks5::connect(self.cfg.warp_proxy, host, port).await {
            Ok(s) => s,
            Err(e) => {
                self.metrics.upstream_errors.fetch_add(1, Ordering::Relaxed);
                tracing::warn!(host, port, error = %e, "upstream refused");
                let _ = respond(&mut client, 502, "Bad Gateway").await;
                return Ok(());
            }
        };
        self.metrics.tunnels.fetch_add(1, Ordering::Relaxed);

        client.write_all(preamble).await?;
        if !leftover.is_empty() {
            upstream.write_all(&leftover).await?;
        }
        self.relay(client, upstream).await;
        Ok(())
    }

    async fn tunnel_raw(
        &self,
        mut client: TcpStream,
        host: &str,
        port: u16,
        head: Vec<u8>,
        leftover: Vec<u8>,
    ) -> Result<()> {
        if !self.host_allowed(host) {
            self.metrics.refused_host.fetch_add(1, Ordering::Relaxed);
            let _ = respond(&mut client, 403, "Forbidden").await;
            return Ok(());
        }

        let mut upstream = match socks5::connect(self.cfg.warp_proxy, host, port).await {
            Ok(s) => s,
            Err(e) => {
                self.metrics.upstream_errors.fetch_add(1, Ordering::Relaxed);
                let _ = respond(&mut client, 502, "Bad Gateway").await;
                return Err(e);
            }
        };
        self.metrics.tunnels.fetch_add(1, Ordering::Relaxed);

        upstream.write_all(&head).await?;
        if !leftover.is_empty() {
            upstream.write_all(&leftover).await?;
        }
        self.relay(client, upstream).await;
        Ok(())
    }

    /// Pump bytes until both directions close or the egress changes.
    ///
    /// Killing live tunnels on a hop is deliberate. A tunnel that survives a
    /// key rotation is still bound to the old /64, and that is exactly the
    /// leak this program exists to prevent.
    async fn relay(&self, mut a: TcpStream, mut b: TcpStream) {
        let _ = a.set_nodelay(true);
        let _ = b.set_nodelay(true);

        let mut epoch = self.epoch.clone();
        let base = *epoch.borrow();

        tokio::select! {
            copy = tokio::io::copy_bidirectional(&mut a, &mut b) => {
                if let Ok((up, down)) = copy {
                    self.metrics.bytes_up.fetch_add(up, Ordering::Relaxed);
                    self.metrics.bytes_down.fetch_add(down, Ordering::Relaxed);
                }
            }
            _ = epoch.wait_for(|e| *e != base) => {
                tracing::debug!("tunnel closed: egress changed");
            }
        }
        let _ = a.shutdown().await;
        let _ = b.shutdown().await;
    }
}

const CONNECT_PREAMBLE: &[u8] =
    b"HTTP/1.1 200 Connection Established\r\nProxy-Agent: Hoppr\r\n\r\n";

async fn respond(stream: &mut TcpStream, code: u16, reason: &str) -> std::io::Result<()> {
    let body = format!("{reason}\n");
    let head = format!(
        "HTTP/1.1 {code} {reason}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(body.as_bytes()).await?;
    stream.shutdown().await
}

async fn read_header(stream: &mut TcpStream) -> Result<(Vec<u8>, Vec<u8>)> {
    let mut buf: Vec<u8> = Vec::with_capacity(2048);
    let mut chunk = [0u8; 2048];

    loop {
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            return Err(HopprError::Proxy("client closed before header".into()));
        }
        buf.extend_from_slice(&chunk[..n]);

        if let Some(end) = find_header_end(&buf) {
            let leftover = buf.split_off(end);
            return Ok((buf, leftover));
        }
        if buf.len() > MAX_HEADER_BYTES {
            return Err(HopprError::Proxy("header too large".into()));
        }
    }
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4)
}

/// `example.com:443`, `[2606:4700::1]:443`, `example.com` → (host, port)
fn parse_authority(s: &str) -> Option<(String, u16)> {
    parse_authority_with(s, 443)
}

fn parse_authority_with(s: &str, default_port: u16) -> Option<(String, u16)> {
    if let Some(rest) = s.strip_prefix('[') {
        let (host, tail) = rest.split_once(']')?;
        let port = tail
            .strip_prefix(':')
            .and_then(|p| p.parse().ok())
            .unwrap_or(default_port);
        return Some((host.to_string(), port));
    }
    match s.rsplit_once(':') {
        Some((host, port)) if !host.is_empty() && !port.is_empty() => {
            Some((host.to_string(), port.parse().ok()?))
        }
        Some(_) => None,
        None if !s.is_empty() => Some((s.to_string(), default_port)),
        None => None,
    }
}

/// `example.com:8080/path?q=1` (already stripped of the scheme) → parts.
/// `http://` defaults to port 80, not 443.
fn parse_absolute(s: &str) -> Option<(String, u16, String)> {
    let (authority, path) = match s.find('/') {
        Some(i) => (&s[..i], &s[i..]),
        None => (s, "/"),
    };
    let (host, port) = parse_authority_with(authority, 80)?;
    Some((host, port, path.to_string()))
}

/// Host set used by the UI to show what is allowed.
pub fn allowlist_display(cfg: &ProxyConfig) -> HashSet<String> {
    cfg.allow_hosts
        .iter()
        .map(|s| s.to_ascii_lowercase())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_authority() {
        assert_eq!(
            parse_authority("example.com:443"),
            Some(("example.com".into(), 443))
        );
        assert_eq!(
            parse_authority("example.com"),
            Some(("example.com".into(), 443))
        );
        assert_eq!(parse_authority("[::1]:8443"), Some(("::1".into(), 8443)));
        assert_eq!(parse_authority("[::1]"), Some(("::1".into(), 443)));
        assert_eq!(parse_authority(""), None);
    }

    #[test]
    fn splits_absolute_form() {
        assert_eq!(
            parse_absolute("opencode.ai/v1/models?x=1"),
            Some(("opencode.ai".into(), 80, "/v1/models?x=1".into()))
        );
        assert_eq!(
            parse_absolute("example.com:8080"),
            Some(("example.com".into(), 8080, "/".into()))
        );
    }

    #[test]
    fn finds_header_end() {
        let buf = b"GET / HTTP/1.1\r\nHost: x\r\n\r\nBODY";
        assert_eq!(find_header_end(buf), Some(27));
    }

    #[test]
    fn allowlist_matches_subdomains_only() {
        let cfg = ProxyConfig::new(
            "127.0.0.1:0".parse().unwrap(),
            "127.0.0.1:1".parse().unwrap(),
        );
        let p = Proxy {
            cfg: Arc::new(cfg),
            metrics: Arc::new(Metrics::default()),
            epoch: watch::channel(0u64).1,
        };
        assert!(p.host_allowed("api.opencode.ai"));
        assert!(p.host_allowed("opencode.ai"));
        assert!(p.host_allowed("OPENCODE.AI."));
        assert!(!p.host_allowed("evil-opencode.ai"));
        assert!(!p.host_allowed("example.com"));
    }
}
