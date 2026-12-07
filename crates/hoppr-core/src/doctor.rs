//! Diagnostic checks, one line each, every failure with a fix attached.
//!
//! `hoppr doctor` is what a user runs when nothing works. It must never say
//! "something went wrong" — it names the box that is broken and the command
//! that fixes it.

use std::net::TcpStream;
use std::time::Duration;

use serde::Serialize;

use crate::egress;
use crate::opencode;
use crate::paths;
use crate::state::Settings;
use crate::warp::WarpCli;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckState {
    Pass,
    Fail,
    Skip,
}

#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub name: String,
    pub state: CheckState,
    pub detail: String,
    pub remedy: Option<String>,
}

impl Check {
    fn pass(name: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            state: CheckState::Pass,
            detail: detail.into(),
            remedy: None,
        }
    }
    fn fail(name: impl Into<String>, detail: impl Into<String>, remedy: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            state: CheckState::Fail,
            detail: detail.into(),
            remedy: Some(remedy.into()),
        }
    }
    fn skip(name: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            state: CheckState::Skip,
            detail: detail.into(),
            remedy: None,
        }
    }
}

fn port_open(port: u16) -> bool {
    let addr = format!("127.0.0.1:{port}");
    match addr.parse() {
        Ok(a) => TcpStream::connect_timeout(&a, Duration::from_millis(600)).is_ok(),
        Err(_) => false,
    }
}

pub async fn run(settings: &Settings) -> Vec<Check> {
    let mut out = Vec::new();

    // 1. warp-cli present
    let warp = match WarpCli::discover() {
        Ok(w) => {
            let v = w.version().await.unwrap_or_else(|_| "unknown".into());
            out.push(Check::pass(
                "warp-cli",
                format!("{} ({v})", w.path.display()),
            ));
            Some(w)
        }
        Err(_) => {
            out.push(Check::fail(
                "warp-cli",
                "not found",
                "install Cloudflare WARP from 1.1.1.1 — the CLI ships inside the app bundle",
            ));
            None
        }
    };

    // 2. connected
    match &warp {
        Some(w) => match w.status().await {
            Ok(s) if s.connected => out.push(Check::pass("warp status", s.reason)),
            Ok(s) => out.push(Check::fail(
                "warp status",
                s.reason,
                "run: warp-cli connect",
            )),
            Err(e) => out.push(Check::fail(
                "warp status",
                e.to_string(),
                "run: warp-cli status",
            )),
        },
        None => out.push(Check::skip("warp status", "warp-cli missing")),
    };

    // 3. proxy mode and port
    if let Some(w) = &warp {
        let text = w.settings().await.unwrap_or_default();
        let mode_proxy = text.contains("WarpProxy");
        let port = w.proxy_port().await;
        match (mode_proxy, port) {
            (true, Some(p)) if p == settings.warp_proxy_port => out.push(Check::pass(
                "warp proxy mode",
                format!("WarpProxy on port {p}"),
            )),
            (true, Some(p)) => out.push(Check::fail(
                "warp proxy mode",
                format!("on port {p}, expected {}", settings.warp_proxy_port),
                format!("run: warp-cli proxy port {}", settings.warp_proxy_port),
            )),
            _ => out.push(Check::fail(
                "warp proxy mode",
                "not in local proxy mode",
                "run: warp-cli mode proxy",
            )),
        }
    } else {
        out.push(Check::skip("warp proxy mode", "warp-cli missing"));
    }

    // 4. the rotation commands this whole thing depends on
    if let Some(w) = &warp {
        if w.rotation_supported().await {
            out.push(Check::pass(
                "warp rotation",
                "tunnel rotate-keys and endpoint reset are available",
            ));
        } else {
            out.push(Check::fail(
                "warp rotation",
                "this warp-cli does not list `tunnel rotate-keys`",
                "update Cloudflare WARP from 1.1.1.1 — hops cannot move the address without it",
            ));
        }
    } else {
        out.push(Check::skip("warp rotation", "warp-cli missing"));
    }

    // 5. warp listener
    if port_open(settings.warp_proxy_port) {
        out.push(Check::pass(
            "warp listener",
            format!("127.0.0.1:{} accepting", settings.warp_proxy_port),
        ));
    } else {
        out.push(Check::fail(
            "warp listener",
            format!("127.0.0.1:{} is closed", settings.warp_proxy_port),
            "warp-cli mode proxy && warp-cli connect",
        ));
    }

    // 5. hoppr port
    if port_open(settings.hoppr_proxy_port) {
        out.push(Check::pass(
            "hoppr listener",
            format!("127.0.0.1:{} accepting", settings.hoppr_proxy_port),
        ));
    } else {
        out.push(Check::skip(
            "hoppr listener",
            format!(
                "127.0.0.1:{} closed — start the agent",
                settings.hoppr_proxy_port
            ),
        ));
    }

    // 6. egress through warp
    let warp_addr: std::net::SocketAddr = format!("127.0.0.1:{}", settings.warp_proxy_port)
        .parse()
        .expect("valid loopback address");

    match egress::probe(warp_addr).await {
        Ok(e) => out.push(Check::pass(
            "egress",
            format!(
                "{} via {} (warp={})",
                e.ip,
                e.colo.clone().unwrap_or_default(),
                e.warp
            ),
        )),
        Err(e) => out.push(Check::fail(
            "egress",
            format!("{e} — probe through WARP timed out"),
            "retry; if it repeats, warp-cli disconnect && warp-cli connect",
        )),
    }

    // 7. is the address actually different from the host's own?
    match egress::probe_direct().await {
        Ok(direct) => match egress::probe(warp_addr).await {
            Ok(proxied) => {
                if proxied.ip == direct.ip {
                    if direct.warp {
                        // The machine is tunnelling everything already, so
                        // there is nothing left for the allowlist to isolate.
                        // That is a configuration, not a fault.
                        out.push(Check::skip(
                            "egress isolation",
                            "all traffic already goes through WARP (full-tunnel mode)",
                        ));
                    } else {
                        out.push(Check::fail(
                            "egress isolation",
                            format!("same address with and without the proxy ({})", proxied.ip),
                            "warp-cli disconnect && warp-cli connect",
                        ));
                    }
                } else {
                    out.push(Check::pass(
                        "egress isolation",
                        format!("host={} hoppr={}", direct.ip, proxied.ip),
                    ));
                }
            }
            Err(_) => out.push(Check::skip("egress isolation", "proxied probe failed")),
        },
        Err(e) => out.push(Check::skip("egress isolation", e.to_string())),
    }

    // 8. opencode binary
    match paths::find_opencode() {
        Some(p) if paths::is_desktop_gui_binary(&p) => out.push(Check::fail(
            "opencode",
            format!("{} is the desktop app, not a CLI", p.display()),
            "set HOPPR_OPENCODE_BIN to opencode-cli and restart Hoppr",
        )),
        Some(p) => out.push(Check::pass(
            "opencode",
            format!("{} ({})", p.display(), paths::opencode_kind(&p)),
        )),
        None => out.push(Check::fail(
            "opencode",
            format!(
                "not on PATH, not in {} known install locations, not in the login shell's PATH",
                paths::opencode_candidates().len() + paths::opencode_cli_candidates().len()
            ),
            "set HOPPR_OPENCODE_BIN to the binary and restart Hoppr",
        )),
    }

    // 9. wiring
    let wiring = opencode::status(settings.hoppr_proxy_port);
    if wiring.wired {
        out.push(Check::pass(
            "service.json",
            format!(
                "{} → {}",
                wiring.path.display(),
                wiring.proxy_url.unwrap_or_default()
            ),
        ));
    } else {
        out.push(Check::fail(
            "service.json",
            format!("{} not wired", wiring.path.display()),
            "Settings → Wire (or run hoppr wire)",
        ));
    }

    // 9b. the model the address test will use
    //
    // The test burns the same quota the chat will, and it reads the model out
    // of OpenCode's own row. When that read finds nothing, every hop silently
    // skips verification - so it is worth one visible line.
    match crate::sessions::recent(&paths::opencode_db(), 1).first() {
        Some(s) => match crate::quota::model_of(&s.id) {
            Some(m) => out.push(Check::pass("opencode model", m)),
            None => out.push(Check::skip(
                "opencode model",
                "the newest chat has no model recorded - the address test will skip",
            )),
        },
        None => out.push(Check::skip("opencode model", "no chat in the log yet")),
    }

    // 10. log file
    let log = paths::opencode_log();
    match std::fs::metadata(&log) {
        Ok(m) if m.len() > 0 => out.push(Check::pass(
            "opencode log",
            format!("{} ({} bytes)", log.display(), m.len()),
        )),
        Ok(_) => out.push(Check::skip("opencode log", "exists but empty")),
        Err(_) => out.push(Check::skip(
            "opencode log",
            format!("{} not created yet — run opencode once", log.display()),
        )),
    }

    // 11. drafts database
    match paths::find_drafts_db() {
        Some(p) => out.push(Check::pass("drafts db", p.display().to_string())),
        None => out.push(Check::skip(
            "drafts db",
            "no desktop drafts database found — CLI only",
        )),
    }

    // 12. state directory writable
    let dir = paths::data_dir();
    match std::fs::create_dir_all(&dir) {
        Ok(_) => out.push(Check::pass("state dir", dir.display().to_string())),
        Err(e) => out.push(Check::fail(
            "state dir",
            e.to_string(),
            "check folder permissions",
        )),
    }

    out
}

pub fn all_passed(checks: &[Check]) -> bool {
    checks.iter().all(|c| c.state != CheckState::Fail)
}
#[cfg(test)]
mod tests {
    use super::*;

    // The desktop UI compares `check.state` against the strings "pass", "fail"
    // and "skip". It used to compare against "Pass", "Fail" and "Skip", and
    // every comparison missed: the doctor drew a dash on all twelve rows,
    // counted zero passing, and told the user all checks had passed. Nothing
    // caught it because the mismatch lived in the seam between Rust's serde
    // output and a TypeScript union, and neither side tests the other.
    //
    // This pins the wire format from the Rust end, and it runs on every
    // platform in CI, so the contract is proven on macOS without a Mac.
    #[test]
    fn check_state_serialises_lowercase() {
        for (state, want) in [
            (CheckState::Pass, "pass"),
            (CheckState::Fail, "fail"),
            (CheckState::Skip, "skip"),
        ] {
            let json = serde_json::to_string(&Check {
                name: "probe".into(),
                state,
                detail: String::new(),
                remedy: None,
            })
            .expect("Check is a plain struct of owned values");
            assert!(
                json.contains(&format!("\"state\":\"{want}\"")),
                "wire format drifted: {json}"
            );
        }
    }

    #[test]
    fn all_passed_ignores_skipped_checks() {
        let pass = Check::pass("a", "");
        let skip = Check::skip("b", "not applicable");
        assert!(all_passed(&[pass, skip]));

        let fail = Check::fail("c", "broken", "fix it");
        assert!(!all_passed(&[fail]));
    }
}
