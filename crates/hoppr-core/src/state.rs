//! Persistent settings and runtime counters.
//!
//! Deliberately JSON on disk rather than a database: it is four hundred bytes,
//! a human can fix it with a text editor, and there is no migration story to
//! maintain. Writes are atomic (temp file, fsync, rename) so a crash mid-write
//! can never leave a truncated file behind.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::error::Result;

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Port the WARP client exposes its SOCKS5 listener on.
    pub warp_proxy_port: u16,
    /// Port Hoppr's own CONNECT proxy listens on.
    pub hoppr_proxy_port: u16,
    /// When true only OpenCode hosts are relayed; everything else is refused.
    pub allowlist_only: bool,
    /// Hop automatically when a free-limit line is seen in the log.
    pub auto_hop: bool,
    /// Minimum seconds between two automatic hops.
    pub hop_cooldown_secs: u64,
    /// Spend a registration refresh if a rotate does not move the egress IP.
    pub rotate_on_stale: bool,
    /// Hide the window instead of quitting when the close button is used.
    pub hide_on_close: bool,
    /// Start the agent at login.
    pub launch_at_login: bool,
    /// Play a sound when a limit is found and when a hop lands somewhere new.
    /// The window is usually behind the editor, so this is the only evidence
    /// that anything happened.
    pub chime: bool,
    /// Test a fresh address with one cheap message before resuming onto it.
    /// Most shared WARP `/64`s arrive with their free messages already spent,
    /// so a hop that only checks "the address changed" keeps landing on dead
    /// prefixes and the user sees a resume that fails for no visible reason.
    pub verify_ip: bool,
    /// Switch off OpenCode's "Free limit reached" card. The card replaces the
    /// composer until a stored reset time passes, which is the one thing that
    /// stops the user typing after Hoppr has already moved the egress.
    pub hide_limit_banner: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            warp_proxy_port: 40000,
            hoppr_proxy_port: 41987,
            allowlist_only: true,
            auto_hop: true,
            // Cloudflare hands the same /64 back often enough that a tight
            // cooldown burns three attempts on one address. OpenHop settled on
            // 75s and its own log shows why: a limit can return 15s after a
            // change, so the next attempt has to wait longer than that.
            hop_cooldown_secs: 75,
            rotate_on_stale: true,
            hide_on_close: true,
            launch_at_login: false,
            chime: true,
            // On by default: OpenHop tested the address before resuming for the
            // same reason, and a burnt prefix looks exactly like a failed hop.
            verify_ip: true,
            // On by default: OpenHop ships the same switch on, and a card that
            // outlives the limit it describes is wrong either way.
            hide_limit_banner: true,
        }
    }
}

/// One completed rotation, kept so the UI can show cadence rather than a
/// single number. Bounded on write; nothing here grows without a ceiling.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HopRecord {
    pub at: u64,
    pub ms: u64,
    pub moved: bool,
}

/// What happened, for the timeline. Kept separate from `HopRecord`: cadence
/// only cares about rotations, while the history view also wants the limits
/// that triggered them and the continues that followed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EventKind {
    Limit,
    Hop,
    Continue,
    #[default]
    Error,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Event {
    pub at: u64,
    pub kind: EventKind,
    pub ms: u64,
    pub moved: bool,
    pub before: Option<String>,
    pub after: Option<String>,
    pub colo: Option<String>,
    pub message: Option<String>,
}

/// Outcome of the last `continue` we sent.
///
/// Kept because a resume that fails silently is indistinguishable from a
/// resume that never happened, and the wall on the user's screen looks the
/// same either way.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ResumeRecord {
    pub at: u64,
    pub session: String,
    pub ok: bool,
    pub ms: u64,
    pub message: String,
    /// Where the child's own output was written.
    pub log: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Runtime {
    pub hops: u64,
    pub last_hop_ms: u64,
    pub last_hop_at: u64,
    pub egress_ipv4: Option<String>,
    pub egress_ipv6: Option<String>,
    pub last_error: Option<String>,
    pub started_at: u64,
    pub history: Vec<HopRecord>,
    /// Newest last. Bounded by [`MAX_EVENTS`](crate::agent::MAX_EVENTS).
    pub events: Vec<Event>,
    /// Limits seen across restarts. The snapshot used to reset this to zero
    /// every launch, which made the history tile lie.
    pub incidents: u64,
    /// When the current egress address was first seen. Restarting the app must
    /// not restart this clock - the tunnel did not move just because we did.
    pub egress_since: u64,
    /// `/64` prefixes WARP handed back that had already spent their free
    /// quota. Key is the prefix, value is when it stops being worth avoiding.
    /// Persisted so a restart does not march straight back onto a dead address.
    pub burnt: BTreeMap<String, u64>,
    pub last_resume: Option<ResumeRecord>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Persisted {
    pub settings: Settings,
    pub runtime: Runtime,
}

/// Load settings, or hand back defaults if the file is missing or corrupt.
///
/// A corrupt settings file is not an error worth crashing over — it is a user
/// who edited JSON by hand. Take the defaults, overwrite on next save.
pub fn load(path: &Path) -> Persisted {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
        Err(_) => Persisted::default(),
    }
}

/// Atomic write: temp file in the same directory, fsync, rename over target.
pub fn save(path: &Path, value: &Persisted) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_string_pretty(value)?;
    {
        use std::io::Write;
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_written_before_the_timeline_still_loads() {
        let old = r#"{
            "settings": { "auto_hop": false },
            "runtime": { "hops": 7, "last_hop_at": 123 }
        }"#;
        let p: Persisted = serde_json::from_str(old).expect("old state parses");
        assert_eq!(p.runtime.hops, 7);
        assert_eq!(p.runtime.last_hop_at, 123);
        assert!(p.runtime.events.is_empty());
        assert_eq!(p.runtime.incidents, 0);
        assert!(!p.settings.auto_hop);
    }

    #[test]
    fn event_kinds_use_the_wire_names_the_ui_reads() {
        assert_eq!(
            serde_json::to_string(&EventKind::Limit).unwrap(),
            "\"limit\""
        );
        assert_eq!(serde_json::to_string(&EventKind::Hop).unwrap(), "\"hop\"");
        assert_eq!(
            serde_json::to_string(&EventKind::Continue).unwrap(),
            "\"continue\""
        );
        assert_eq!(
            serde_json::to_string(&EventKind::Error).unwrap(),
            "\"error\""
        );
    }
}
