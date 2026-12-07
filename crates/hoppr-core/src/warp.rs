//! Thin, synchronous-in-spirit driver around `warp-cli`.
//!
//! Everything here is one CLI call and a timeout. No state is kept: the WARP
//! daemon is the source of truth, we ask it every time. That keeps Hoppr
//! honest after the user pokes WARP by hand.

use std::path::PathBuf;
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::process::Command;

use crate::error::{HopprError, Result};
use crate::paths;

/// Proxy mode can sit in "Connecting" for a long while on MASQUE.
const CMD_TIMEOUT: Duration = Duration::from_secs(30);
/// Reconnect is the slow one.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Status {
    pub connected: bool,
    pub reason: String,
    pub raw: String,
}

/// Whether the daemon accepted one rotation subcommand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Ok,
    /// It answered, and the answer was no. The text is what it said.
    Refused(String),
}

impl Step {
    pub fn ok(&self) -> bool {
        matches!(self, Step::Ok)
    }
}

/// What `rotate_egress` managed to do.
#[derive(Debug, Clone)]
pub struct RotateOutcome {
    pub keys: Step,
    pub endpoint: Step,
}

impl RotateOutcome {
    /// The first refusal, for a line the user can act on.
    pub fn first_error(&self) -> Option<String> {
        match (&self.keys, &self.endpoint) {
            (Step::Refused(e), _) => Some(format!("tunnel rotate-keys: {e}")),
            (_, Step::Refused(e)) => Some(format!("tunnel endpoint reset: {e}")),
            _ => None,
        }
    }

    pub fn all_ok(&self) -> bool {
        self.keys.ok() && self.endpoint.ok()
    }
}

#[derive(Debug, Clone)]
pub struct WarpCli {
    pub path: PathBuf,
}

impl WarpCli {
    pub fn discover() -> Result<Self> {
        paths::find_warp_cli()
            .map(|path| Self { path })
            .ok_or(HopprError::WarpCliMissing)
    }

    async fn exec_raw(&self, args: &[&str], timeout: Duration) -> Result<std::process::Output> {
        let mut cmd = Command::new(&self.path);
        cmd.args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let child = cmd
            .spawn()
            .map_err(|e| HopprError::Other(format!("spawn warp-cli: {e}")))?;

        match tokio::time::timeout(timeout, child.wait_with_output()).await {
            Ok(Ok(out)) => Ok(out),
            Ok(Err(e)) => Err(HopprError::Other(format!("wait warp-cli: {e}"))),
            Err(_) => Err(HopprError::Timeout("warp-cli")),
        }
    }

    /// Run a command, return stdout, error on a non-zero exit.
    async fn exec(&self, args: &[&str]) -> Result<String> {
        self.exec_with_timeout(args, CMD_TIMEOUT).await
    }

    async fn exec_with_timeout(&self, args: &[&str], timeout: Duration) -> Result<String> {
        let out = self.exec_raw(args, timeout).await?;
        let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let detail = if stderr.is_empty() {
                stdout.trim().to_string()
            } else {
                stderr
            };
            return Err(HopprError::WarpCli {
                args: args.join(" "),
                stderr: detail,
            });
        }
        Ok(stdout)
    }

    /// Best-effort variant: a failure here is not worth aborting a flow over.
    async fn exec_quiet(&self, args: &[&str]) {
        if let Ok(out) = self.exec_raw(args, CMD_TIMEOUT).await {
            if !out.status.success() {
                tracing::debug!(
                    args = args.join(" "),
                    stderr = %String::from_utf8_lossy(&out.stderr).trim(),
                    "warp-cli non-fatal failure"
                );
            }
        }
    }

    pub async fn version(&self) -> Result<String> {
        self.exec(&["--version"])
            .await
            .map(|s| s.trim().to_string())
    }

    pub async fn status(&self) -> Result<Status> {
        let out = self.exec(&["-j", "status"]).await?;
        let text = out.trim().to_string();

        #[derive(Deserialize)]
        struct Raw {
            status: Option<String>,
            reason: Option<String>,
        }

        if let Ok(raw) = serde_json::from_str::<Raw>(&text) {
            let s = raw.status.unwrap_or_default();
            return Ok(Status {
                connected: s.eq_ignore_ascii_case("connected"),
                reason: raw.reason.unwrap_or(s),
                raw: text,
            });
        }

        // Older builds ignore -j and print a sentence.
        Ok(Status {
            connected: text.to_ascii_lowercase().contains("connected"),
            reason: text.clone(),
            raw: text,
        })
    }

    pub async fn is_connected(&self) -> bool {
        self.status().await.map(|s| s.connected).unwrap_or(false)
    }

    pub async fn settings(&self) -> Result<String> {
        self.exec(&["settings"]).await
    }

    /// `Mode: WarpProxy on port 40000` — the only line we care about.
    pub async fn proxy_port(&self) -> Option<u16> {
        let text = self.settings().await.ok()?;
        parse_proxy_port(&text)
    }

    /// Put WARP into local-proxy mode on `port`, MASQUE over HTTP/3.
    ///
    /// Local proxy mode only works over MASQUE — WireGuard has no SOCKS
    /// listener — so the protocol is forced before the mode.
    pub async fn ensure_proxy_mode(&self, port: u16) -> Result<()> {
        self.exec_quiet(&["protocol", "set", "masque"]).await;
        // Not every build exposes `protocol` at top level; `tunnel protocol` is
        // the newer spelling. Try it too, ignoring whichever is unknown.
        self.exec_quiet(&["tunnel", "protocol", "set", "masque"])
            .await;
        self.exec_quiet(&["proxy", "port", &port.to_string()]).await;

        if let Some(current) = self.proxy_port().await {
            if current != port {
                self.exec(&["proxy", "port", &port.to_string()]).await?;
            }
        }

        self.exec(&["mode", "proxy"]).await?;
        Ok(())
    }

    pub async fn connect(&self) -> Result<()> {
        self.exec_with_timeout(&["connect"], CONNECT_TIMEOUT)
            .await?;
        Ok(())
    }

    pub async fn disconnect(&self) -> Result<()> {
        self.exec(&["disconnect"]).await?;
        Ok(())
    }

    /// Registration refresh — last resort, and only when the daemon lost its
    /// registration entirely.
    pub async fn register_new(&self) -> Result<()> {
        self.exec_with_timeout(&["registration", "new"], CONNECT_TIMEOUT)
            .await?;
        Ok(())
    }

    pub async fn registration_missing(&self) -> bool {
        self.status()
            .await
            .map(|s| {
                let r = s.raw.to_ascii_lowercase();
                r.contains("registration") && (r.contains("missing") || r.contains("not found"))
            })
            .unwrap_or(false)
    }

    /// Rotate the key pair and reset the endpoint — this is what actually
    /// moves the egress address to a different Cloudflare /64.
    ///
    /// Both steps are best-effort by nature, but silence here is expensive: a
    /// `warp-cli` that does not know `tunnel rotate-keys` reconnects to the
    /// same /64 every time, and the window then reports "unchanged after N
    /// rotations" with no clue why. So each step records whether the daemon
    /// accepted it, and the caller can say which one did not.
    pub async fn rotate_egress(&self) -> RotateOutcome {
        let keys = self.try_step(&["tunnel", "rotate-keys"]).await;
        let endpoint = self.try_step(&["tunnel", "endpoint", "reset"]).await;
        let outcome = RotateOutcome { keys, endpoint };
        if let Some(err) = outcome.first_error() {
            tracing::warn!(error = %err, "WARP refused a rotation step");
        }
        outcome
    }

    async fn try_step(&self, args: &[&str]) -> Step {
        match self.exec_raw(args, CMD_TIMEOUT).await {
            Ok(out) if out.status.success() => Step::Ok,
            Ok(out) => {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
                let text = if stderr.is_empty() { stdout } else { stderr };
                Step::Refused(if text.is_empty() {
                    format!("{} exited {}", args.join(" "), out.status)
                } else {
                    text
                })
            }
            Err(e) => Step::Refused(e.to_string()),
        }
    }

    /// Does this `warp-cli` expose the two rotation subcommands?
    ///
    /// Asked with `--help`, never by running them: on a daemon that accepts the
    /// command, "checking" would rotate the user's keys.
    pub async fn rotation_supported(&self) -> bool {
        let Ok(out) = self.exec_raw(&["tunnel", "--help"], CMD_TIMEOUT).await else {
            return false;
        };
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
        .to_ascii_lowercase();
        text.contains("rotate-keys")
    }

    /// Poll until the daemon reports connected, or give up.
    pub async fn wait_connected(&self, max: Duration) -> Result<()> {
        let deadline = Instant::now() + max;
        loop {
            if self.is_connected().await {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(HopprError::WarpDown);
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }

    /// Full reconnect cycle. Returns how long it took.
    ///
    /// Order matters: rotate before disconnect so the daemon holds the new key
    /// pair when it re-establishes, and reset the endpoint so the anycast
    /// resolver is free to hand back a different ingress.
    pub async fn reconnect(&self) -> Result<(u64, RotateOutcome)> {
        let started = Instant::now();
        let rotated = self.rotate_egress().await;
        if !rotated.all_ok() {
            // Not fatal: a reconnect without a key rotation still sometimes
            // lands on a different anycast ingress. The caller reports it.
            tracing::warn!(
                detail = rotated.first_error().unwrap_or_default(),
                "reconnect without a full rotation"
            );
        }
        let _ = self.disconnect().await;
        tokio::time::sleep(Duration::from_millis(800)).await;
        self.connect().await?;
        self.wait_connected(Duration::from_secs(45)).await?;
        Ok((started.elapsed().as_millis() as u64, rotated))
    }
}

pub fn parse_proxy_port(settings_text: &str) -> Option<u16> {
    for line in settings_text.lines() {
        if !line.contains("WarpProxy") {
            continue;
        }
        // "Mode: WarpProxy on port 40000"
        let port = line
            .rsplit("port")
            .next()
            .map(|s| s.trim().trim_end_matches(|c: char| !c.is_ascii_digit()))
            .unwrap_or("");
        let digits: String = line
            .chars()
            .rev()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        let _ = port;
        if let Ok(p) = digits.chars().rev().collect::<String>().parse::<u16>() {
            return Some(p);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proxy_port_line() {
        let text = "Merged configuration:\n(user set)\tMode: WarpProxy on port 40000\n";
        assert_eq!(parse_proxy_port(text), Some(40000));
    }

    #[test]
    fn returns_none_when_absent() {
        assert_eq!(parse_proxy_port("Mode: Warp\n"), None);
    }
}
