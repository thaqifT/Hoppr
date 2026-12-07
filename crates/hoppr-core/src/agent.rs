//! The running program: proxy, WARP control, watcher and resumer together.
//!
//! One task owns each loop. They share a `Snapshot` behind an `RwLock`, which
//! is what both the CLI and the desktop window read. Nothing here polls the
//! network harder than once a minute.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, watch, RwLock};

use crate::desktop_patch;
use crate::egress::{self, Egress};
use crate::error::{HopprError, Result};
use crate::opencode;
use crate::paths;
use crate::proxy::{Metrics, Proxy, ProxyConfig};
use crate::resume;
use crate::sessions;
use crate::state::{
    now_ms, Event, EventKind, HopRecord, Persisted, ResumeRecord, Runtime, Settings,
};
use crate::usage::{self, Usage};
use crate::warp::WarpCli;
use crate::watch::{Signal, Tailer};

const STATUS_TICK: Duration = Duration::from_secs(10);
const EGRESS_TICK: Duration = Duration::from_secs(60);
const LOG_TICK: Duration = Duration::from_millis(500);
/// How far back the startup scan looks for a chat already stuck on the wall.
/// 4 MB is roughly 3000 lines of OpenCode's log - deeper than a single session
/// goes, shallow enough to read in a millisecond.
const STUCK_TAIL_BYTES: u64 = 4 * 1024 * 1024;
/// Rotations per hop. Cloudflare hands back the same /64 often enough that
/// three was not enough to get off a dead address.
const HOP_PASSES: u32 = 6;

/// Enough history to explain a day of limits without turning every snapshot
/// into a document. The file stays small; the UI shows the newest slice.
pub const MAX_EVENTS: usize = 200;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MetricsView {
    pub accepted: u64,
    pub tunnels: u64,
    pub refused_host: u64,
    pub upstream_errors: u64,
    pub bytes_up: u64,
    pub bytes_down: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Snapshot {
    pub running: bool,
    pub platform: String,
    pub version: String,
    pub warp_connected: bool,
    pub warp_version: Option<String>,
    pub proxy_port: u16,
    pub warp_proxy_port: u16,
    pub allowlist_only: bool,
    pub egress: Option<Egress>,
    pub hops: u64,
    pub last_hop_ms: u64,
    pub last_hop_at: u64,
    /// Newest last. Capped so a long-running install cannot grow the state file
    /// without a ceiling.
    pub history: Vec<HopRecord>,
    /// Limits, hops, continues and errors in order. Newest last.
    pub events: Vec<Event>,
    /// Whether the watcher will rotate on its own. The tray and notifications
    /// need this to explain what happens next.
    pub auto_hop: bool,
    /// Milliseconds since the current egress address was first seen. 0 when no
    /// address has ever been read, so the UI can tell "just started" from "held
    /// for a while" instead of showing a fresh zero as a long hold.
    pub egress_since: u64,
    pub cooldown_remaining: u64,
    pub wired: bool,
    pub wiring_path: String,
    /// Whatever proxy OpenCode is actually pointed at right now, ours or not.
    pub wiring_url: Option<String>,
    pub opencode_found: bool,
    pub opencode_path: Option<String>,
    pub log_path: String,
    /// Where Hoppr keeps its own config and log. Distinct from `log_path`,
    /// which is OpenCode's log — the About card used to show the wrong one.
    pub data_dir: String,
    pub incidents: u64,
    pub last_error: Option<String>,
    /// The last `continue` Hoppr sent, and whether it landed. Without this a
    /// failed resume looks exactly like one that was never attempted.
    pub last_resume: Option<ResumeRecord>,
    /// `/64` prefixes known to be out of quota. The UI shows the count; the
    /// hop loop reads the map.
    pub burnt: u64,
    pub metrics: MetricsView,
    /// Totals read straight out of OpenCode's own database. `None` when the
    /// database is missing or mid-migration — the UI hides the card rather
    /// than showing zeros as if they were real.
    pub usage: Option<Usage>,
    /// Whether OpenCode's "Free limit reached" card has been switched off.
    /// Read once at start-up and after each apply/restore, never on a tick:
    /// answering it means opening a 250 MB archive.
    pub banner: desktop_patch::PatchReport,
    pub started_at: u64,
    pub updated_at: u64,
}

impl Snapshot {
    fn new(settings: &Settings) -> Self {
        let wiring = opencode::status(settings.hoppr_proxy_port);
        let oc = paths::find_opencode();
        Self {
            running: false,
            platform: std::env::consts::OS.to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            warp_connected: false,
            warp_version: None,
            proxy_port: settings.hoppr_proxy_port,
            warp_proxy_port: settings.warp_proxy_port,
            allowlist_only: settings.allowlist_only,
            egress: None,
            hops: 0,
            last_hop_ms: 0,
            last_hop_at: 0,
            history: Vec::new(),
            events: Vec::new(),
            auto_hop: settings.auto_hop,
            egress_since: 0,
            cooldown_remaining: 0,
            wired: wiring.wired,
            wiring_path: wiring.path.display().to_string(),
            wiring_url: wiring.proxy_url.clone(),
            opencode_found: oc.is_some(),
            opencode_path: oc.as_ref().map(|p| p.display().to_string()),
            log_path: paths::opencode_log().display().to_string(),
            data_dir: paths::data_dir().display().to_string(),
            incidents: 0,
            last_error: None,
            last_resume: None,
            burnt: 0,
            metrics: MetricsView::default(),
            usage: usage::read(&paths::opencode_db()),
            banner: desktop_patch::PatchReport {
                state: desktop_patch::PatchState::Missing,
                app: None,
                asar: None,
                message: "not checked yet".into(),
                resigned: false,
            },
            started_at: now_ms(),
            updated_at: now_ms(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct HopReport {
    pub ok: bool,
    /// False when the pre-hop address could not be measured. The hop may still
    /// have worked; it just cannot be proven, and the UI must not claim it did.
    pub verified: bool,
    pub before: Option<String>,
    pub after: Option<String>,
    pub moved: bool,
    pub ms: u64,
    pub message: String,
}

struct Inner {
    settings: RwLock<Settings>,
    snapshot: RwLock<Snapshot>,
    epoch: watch::Sender<u64>,
    stop: watch::Sender<bool>,
    events: broadcast::Sender<Snapshot>,
    metrics: Arc<Metrics>,
    last_hop: RwLock<Option<Instant>>,
    persisted_path: PathBuf,
    /// `/64` -> unix seconds after which it is worth trying again. Kept live
    /// in memory so the hop loop reads it without touching the state file.
    burnt: RwLock<std::collections::BTreeMap<String, u64>>,
    /// Last result of the free-limit card patch. Touching it means reading a
    /// 250 MB archive, so it is cached here rather than recomputed.
    patch: RwLock<desktop_patch::PatchReport>,
}

#[derive(Clone)]
pub struct Agent {
    inner: Arc<Inner>,
}

impl Agent {
    /// Bind the listener and start every background loop.
    pub async fn start(settings: Settings) -> Result<(Self, std::net::SocketAddr)> {
        let mut persisted = crate::state::load(&paths::state_file());
        // Caller-provided settings win over whatever was on disk.
        persisted.settings = settings.clone();

        let mut snap = Snapshot::new(&settings);
        snap.hops = persisted.runtime.hops;
        snap.last_hop_ms = persisted.runtime.last_hop_ms;
        snap.last_hop_at = persisted.runtime.last_hop_at;
        snap.history = persisted.runtime.history.clone();
        snap.events = persisted.runtime.events.clone();
        snap.incidents = persisted.runtime.incidents;
        snap.egress_since = persisted.runtime.egress_since;
        snap.last_resume = persisted.runtime.last_resume.clone();
        snap.burnt = persisted.runtime.burnt.len() as u64;

        let (epoch_tx, epoch_rx) = watch::channel(0u64);
        let (stop_tx, stop_rx) = watch::channel(false);
        let (events, _) = broadcast::channel(64);

        let listen: std::net::SocketAddr = format!("127.0.0.1:{}", settings.hoppr_proxy_port)
            .parse()
            .map_err(|e| HopprError::Proxy(format!("listen addr: {e}")))?;
        let warp_addr: std::net::SocketAddr = format!("127.0.0.1:{}", settings.warp_proxy_port)
            .parse()
            .map_err(|e| HopprError::Proxy(format!("warp addr: {e}")))?;

        let mut cfg = ProxyConfig::new(listen, warp_addr);
        cfg.allowlist_only = settings.allowlist_only;

        let proxy = Proxy::new(cfg, epoch_rx);
        let metrics = proxy.metrics();
        let listener = proxy.bind().await?;
        let local_addr = listener.local_addr()?;

        let inner = Arc::new(Inner {
            settings: RwLock::new(settings),
            snapshot: RwLock::new(snap),
            epoch: epoch_tx,
            stop: stop_tx,
            events,
            metrics,
            last_hop: RwLock::new(seed_last_hop(persisted.runtime.last_hop_at)),
            persisted_path: paths::state_file(),
            burnt: RwLock::new(persisted.runtime.burnt.clone()),
            patch: RwLock::new(desktop_patch::PatchReport {
                state: desktop_patch::PatchState::Missing,
                app: None,
                asar: None,
                message: "not checked yet".into(),
                resigned: false,
            }),
        });

        let agent = Agent { inner };

        // The card patch runs once, off the runtime: it rewrites a 250 MB file
        // and (on macOS) re-signs a bundle, neither of which belongs on an
        // async worker. Failing is fine - the report says why.
        if agent.settings().await.hide_limit_banner {
            let a = agent.clone();
            tokio::spawn(async move {
                let report = match tokio::task::spawn_blocking(desktop_patch::apply).await {
                    Ok(report) => report,
                    Err(e) => desktop_patch::PatchReport {
                        state: desktop_patch::PatchState::Refused,
                        app: None,
                        asar: None,
                        message: format!("patch task failed: {e}"),
                        resigned: false,
                    },
                };
                tracing::info!(state = ?report.state, msg = %report.message, "free-limit card");
                a.set_patch(report).await;
            });
        }

        {
            let stop = stop_rx.clone();
            tokio::spawn(async move { proxy.serve(listener, stop).await });
        }

        agent.clone().spawn_status_loop(stop_rx.clone());
        agent.clone().spawn_watch_loop(stop_rx);

        {
            let mut s = agent.inner.snapshot.write().await;
            s.running = true;
            s.proxy_port = local_addr.port();
            s.updated_at = now_ms();
        }

        tracing::info!(port = local_addr.port(), "hoppr listening");
        Ok((agent, local_addr))
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Snapshot> {
        self.inner.events.subscribe()
    }

    pub async fn snapshot(&self) -> Snapshot {
        self.inner.snapshot.read().await.clone()
    }

    /// Record the free-limit card result and push it to the UI.
    pub async fn set_patch(&self, report: desktop_patch::PatchReport) {
        *self.inner.patch.write().await = report.clone();
        {
            let mut snap = self.inner.snapshot.write().await;
            snap.banner = report;
            snap.updated_at = now_ms();
        }
        self.refresh().await;
    }

    /// Switch OpenCode's free-limit card off, or put it back.
    pub async fn set_banner(&self, hide: bool) -> desktop_patch::PatchReport {
        let report = tokio::task::spawn_blocking(move || {
            if hide {
                desktop_patch::apply()
            } else {
                desktop_patch::restore()
            }
        })
        .await
        .unwrap_or_else(|e| desktop_patch::PatchReport {
            state: desktop_patch::PatchState::Refused,
            app: None,
            asar: None,
            message: format!("patch task failed: {e}"),
            resigned: false,
        });
        self.set_patch(report.clone()).await;
        report
    }

    pub async fn settings(&self) -> Settings {
        self.inner.settings.read().await.clone()
    }

    pub async fn stop(&self) {
        let _ = self.inner.stop.send(true);
        let mut s = self.inner.snapshot.write().await;
        s.running = false;
    }

    async fn publish(&self, snap: Snapshot) {
        let _ = self.inner.events.send(snap);
    }

    /// Pull live facts from the daemon and the upstream probe.
    pub async fn refresh(&self) {
        let settings = self.settings().await;
        let warp = WarpCli::discover();

        let mut snap = self.inner.snapshot.read().await.clone();

        if let Ok(w) = &warp {
            if snap.warp_version.is_none() {
                snap.warp_version = w.version().await.ok();
            }
            if let Ok(st) = w.status().await {
                snap.warp_connected = st.connected;
            }
        }

        let wiring = opencode::status(settings.hoppr_proxy_port);
        snap.wired = wiring.wired;
        snap.wiring_url = wiring.proxy_url;
        snap.allowlist_only = settings.allowlist_only;
        snap.auto_hop = settings.auto_hop;
        snap.proxy_port = settings.hoppr_proxy_port;
        snap.banner = self.inner.patch.read().await.clone();

        let m = &self.inner.metrics;
        snap.metrics = MetricsView {
            accepted: m.accepted.load(Ordering::Relaxed),
            tunnels: m.tunnels.load(Ordering::Relaxed),
            refused_host: m.refused_host.load(Ordering::Relaxed),
            upstream_errors: m.upstream_errors.load(Ordering::Relaxed),
            bytes_up: m.bytes_up.load(Ordering::Relaxed),
            bytes_down: m.bytes_down.load(Ordering::Relaxed),
        };

        if let Some(last) = *self.inner.last_hop.read().await {
            let elapsed = last.elapsed().as_secs();
            snap.cooldown_remaining = settings.hop_cooldown_secs.saturating_sub(elapsed);
        } else {
            snap.cooldown_remaining = 0;
        }

        snap.updated_at = now_ms();
        *self.inner.snapshot.write().await = snap.clone();
        self.publish(snap).await;
    }

    /// Ask WARP for a different /64.
    ///
    /// Nothing here trusts the daemon's own word. The only proof of a hop is
    /// that the address the internet reports has changed.
    pub async fn hop(&self) -> Result<HopReport> {
        let started = Instant::now();
        let settings = self.settings().await;
        let warp = WarpCli::discover()?;
        let warp_addr: SocketAddr = format!("127.0.0.1:{}", settings.warp_proxy_port)
            .parse()
            .map_err(|_| HopprError::other("bad warp proxy port"))?;

        {
            let mut s = self.inner.snapshot.write().await;
            s.last_error = None;
        }

        warp.ensure_proxy_mode(settings.warp_proxy_port).await?;

        // Baseline. A hop that cannot be measured is not a hop that failed —
        // but it is also not a hop that can be proven, and the report has to
        // say which one it is.
        let before = egress::probe(warp_addr).await.ok();
        let verified = before.is_some();

        let mut after: Option<egress::Egress> = None;
        let mut last_err: Option<HopprError> = None;
        let mut moved = false;
        // A `warp-cli` that refuses `tunnel rotate-keys` reconnects onto the
        // same /64 forever. Hold the refusal so the report can name it instead
        // of only saying "unchanged".
        let mut refused_rotation: Option<String> = None;

        // Each pass rotates the key pair and reconnects. Cloudflare hands the
        // same /64 back often enough that a hop which stops at the first
        // address change can land straight back on a dead prefix, so a
        // blacklisted answer is rotated again rather than accepted.
        for attempt in 1..=HOP_PASSES {
            match warp.reconnect().await {
                Ok((_, rotated)) => {
                    if let Some(detail) = rotated.first_error() {
                        refused_rotation = Some(detail);
                    }
                }
                Err(e) => {
                    tracing::warn!(attempt, error = %e, "reconnect failed");
                    last_err = Some(e);
                    continue;
                }
            }

            match egress::probe(warp_addr).await {
                Ok(e) => {
                    let prefix = prefix_of(&e);
                    if self.is_burnt(&prefix).await {
                        tracing::info!(attempt, %prefix, "address is burnt, rotating again");
                        after = Some(e);
                        last_err = None;
                        continue;
                    }

                    match &before {
                        Some(b) if egress::moved_from(b, &e) => {
                            moved = true;
                            after = Some(e);
                            last_err = None;
                            break;
                        }
                        Some(_) => {
                            tracing::info!(attempt, ip = %e.ip, "egress unchanged, rotating again");
                            after = Some(e);
                            last_err = None;
                        }
                        None => {
                            // Nothing to compare against. Connected is all
                            // that can be asserted.
                            after = Some(e);
                            last_err = None;
                            break;
                        }
                    }
                }
                Err(e) => {
                    tracing::warn!(attempt, error = %e, "post-hop probe failed");
                    last_err = Some(e);
                }
            }
        }

        // The last pass can end on a burnt address without ever having had a
        // chance to rotate off it. Say so instead of reporting a clean hop.
        if let Some(e) = &after {
            let prefix = prefix_of(e);
            if self.is_burnt(&prefix).await {
                last_err = Some(HopprError::Other(format!(
                    "{prefix} is still out of quota after {HOP_PASSES} rotations"
                )));
            }
        }

        // Live tunnels are bound to the old /64 — drop them.
        let next = *self.inner.epoch.borrow() + 1;
        let _ = self.inner.epoch.send(next);

        let ms = started.elapsed().as_millis() as u64;
        *self.inner.last_hop.write().await = Some(Instant::now());

        let message = if after.is_none() {
            last_err
                .as_ref()
                .map(|e| e.to_string())
                .unwrap_or_else(|| "hop failed".into())
        } else if moved {
            "new egress".to_string()
        } else if !verified {
            "connected — could not measure the address before the hop".to_string()
        } else if let Some(why) = &refused_rotation {
            // The useful case on a `warp-cli` that does not take the rotation
            // commands at all: say what it said, because "unchanged" on its own
            // sends the user looking in the wrong place.
            format!("connected, address unchanged — WARP refused the rotation: {why}")
        } else {
            format!("connected, address unchanged after {HOP_PASSES} rotations")
        };

        {
            let mut snap = self.inner.snapshot.write().await;
            let at = now_ms();
            snap.hops += 1;
            snap.last_hop_ms = ms;
            snap.last_hop_at = at;
            snap.history.push(HopRecord { at, ms, moved });
            let over = snap.history.len().saturating_sub(24);
            if over > 0 {
                snap.history.drain(0..over);
            }
            if let Some(a) = &after {
                snap.egress = Some(a.clone());
                // A hop is a fresh egress by definition; the clock restarts even
                // if WARP handed back the same /64, because that is a new tunnel.
                snap.egress_since = now_ms();
            }
            if let Some(e) = &last_err {
                snap.last_error = Some(e.to_string());
            }
            push_event(
                &mut snap,
                Event {
                    at,
                    kind: EventKind::Hop,
                    ms,
                    moved,
                    before: before.as_ref().map(|e| e.ip.clone()),
                    after: after.as_ref().map(|e| e.ip.clone()),
                    colo: after.as_ref().and_then(|e| e.colo.clone()),
                    message: Some(message.clone()),
                },
            );
            snap.updated_at = now_ms();
        }
        self.refresh().await;

        // Only a hop that actually changed the prefix is worth a sound. A
        // rotation that handed back the same /64 has not done anything yet,
        // and chiming for it would teach the user to ignore the chime.
        if moved && after.is_some() {
            let settings = self.settings().await;
            if settings.chime {
                crate::chime::play(crate::chime::Chime::Hop);
            }
        }

        Ok(HopReport {
            ok: after.is_some(),
            verified,
            before: before.as_ref().map(|e| e.ip.clone()),
            after: after.as_ref().map(|e| e.ip.clone()),
            moved,
            ms,
            message,
        })
    }

    /// Clear the client-side flag and send `continue` to the last session.
    pub async fn resume_last(&self, session: Option<String>) -> Result<resume::RunResult> {
        let settings = self.settings().await;
        let opencode_bin = paths::find_opencode().ok_or(HopprError::OpenCodeMissing)?;

        let session_id = match session {
            Some(s) => s,
            None => {
                let log = self.inner.snapshot.read().await.log_path.clone();
                recover_session(&log)
                    .ok_or_else(|| HopprError::Other("no session id found in the log".into()))?
            }
        };

        let url = format!("http://127.0.0.1:{}", settings.hoppr_proxy_port);
        let started = now_ms();

        // Resume *in the chat's own folder*. Inheriting ours is what made the
        // Mac build scan the whole disk: a Finder-launched app has `/` for a
        // working directory, so OpenCode treated the filesystem as the project.
        // When the folder is unknown, use an empty run directory rather than
        // passing nothing - nothing means "inherit", and inherit is the bug.
        let dir = sessions::directory_of(&paths::opencode_db(), &session_id)
            .filter(|d| d.is_dir())
            .unwrap_or_else(|| {
                let d = paths::data_dir().join("run");
                let _ = std::fs::create_dir_all(&d);
                d
            });
        // The chat had already given up before this run started. Dropping the
        // cached "we are over the limit" row is what lets OpenCode paint the
        // composer again after the address moved - without it the hop works and
        // the wall stays on screen, which reads as "Hoppr does nothing".
        let cleared = crate::drafts::clear_free_limit();
        if cleared > 0 {
            tracing::info!(rows = cleared, "cleared OpenCode's cached limit state");
        }
        let result = resume::continue_session(&opencode_bin, &session_id, &url, Some(&dir)).await;

        // Two views of the same fact: the timeline wants "what happened and
        // when", the status card wants the last one at a glance.
        let record = match &result {
            Ok(run) => ResumeRecord {
                at: started,
                session: session_id.clone(),
                ok: run.ok,
                ms: run.elapsed_ms,
                message: if run.ok {
                    "continue sent".to_string()
                } else {
                    let detail = if run.stderr_tail.is_empty() {
                        run.stdout_tail.clone()
                    } else {
                        run.stderr_tail.clone()
                    };
                    first_line(&detail, 200)
                },
                log: run.log.clone(),
            },
            Err(e) => ResumeRecord {
                at: started,
                session: session_id.clone(),
                ok: false,
                ms: now_ms().saturating_sub(started),
                message: e.to_string(),
                log: None,
            },
        };

        {
            let mut snap = self.inner.snapshot.write().await;
            match &result {
                Ok(run) => push_event(
                    &mut snap,
                    Event {
                        at: now_ms(),
                        kind: EventKind::Continue,
                        ms: run.elapsed_ms,
                        message: Some(if run.ok {
                            "continue sent".to_string()
                        } else {
                            format!("continue failed: {}", record.message)
                        }),
                        ..Event::default()
                    },
                ),
                Err(e) => push_event(
                    &mut snap,
                    Event {
                        at: now_ms(),
                        kind: EventKind::Error,
                        message: Some(format!("continue failed: {e}")),
                        ..Event::default()
                    },
                ),
            }
            snap.last_resume = Some(record.clone());
            snap.updated_at = now_ms();
        }

        if record.ok {
            tracing::info!(session = %session_id, ms = record.ms, "continue sent");
        } else {
            tracing::warn!(
                session = %session_id,
                message = %record.message,
                log = ?record.log,
                "continue failed"
            );
        }

        result
    }

    /// Mark the address currently in use as out of quota.
    ///
    /// Called when a limit arrives, because a limit is the only proof that the
    /// address is spent. The entry expires rather than being deleted: quotas
    /// reset on a clock, and an address that was dead at noon is worth trying
    /// again tomorrow.
    async fn mark_burnt(&self, prefix: String) {
        const BURNT_SECS: u64 = 6 * 3_600;
        let until = now_ms() / 1000 + BURNT_SECS;
        let mut burnt = self.inner.burnt.write().await;
        burnt.insert(prefix.clone(), until);
        // Bounded: a long session on a bad night should not grow the map
        // without a ceiling.
        if burnt.len() > 64 {
            let now = now_ms() / 1000;
            burnt.retain(|_, t| *t > now);
            while burnt.len() > 64 {
                let oldest = burnt
                    .iter()
                    .min_by_key(|(_, t)| **t)
                    .map(|(k, _)| k.clone());
                match oldest {
                    Some(k) => {
                        burnt.remove(&k);
                    }
                    None => break,
                }
            }
        }
        let count = burnt.len() as u64;
        drop(burnt);

        tracing::info!(%prefix, count, "marked address burnt");
        self.inner.snapshot.write().await.burnt = count;
    }

    async fn is_burnt(&self, prefix: &str) -> bool {
        let now = now_ms() / 1000;
        self.inner
            .burnt
            .read()
            .await
            .get(prefix)
            .map(|until| *until > now)
            .unwrap_or(false)
    }

    fn spawn_status_loop(self, mut stop: watch::Receiver<bool>) {
        tokio::spawn(async move {
            let mut last_egress = Instant::now() - EGRESS_TICK;
            let mut ticks: u32 = 0;
            tracing::info!("status loop started");

            loop {
                // Work first, sleep second. A fresh window used to show
                // "no address" for ten seconds because the first tick was the
                // first thing the loop did.
                self.refresh().await;
                tracing::debug!(ticks, "status tick");

                // The usage query opens OpenCode's 1 GB database. Once a minute
                // is plenty for a number that only moves while a session runs.
                ticks = ticks.wrapping_add(1);
                if ticks == 1 || ticks % 6 == 0 {
                    if let Some(u) = usage::read(&paths::opencode_db()) {
                        self.inner.snapshot.write().await.usage = Some(u);
                    }
                }

                let stale = last_egress.elapsed() >= EGRESS_TICK;
                let missing = self.inner.snapshot.read().await.egress.is_none();

                if stale || missing {
                    let settings = self.settings().await;
                    let addr = format!("127.0.0.1:{}", settings.warp_proxy_port);
                    match addr.parse::<std::net::SocketAddr>() {
                        Ok(a) => match egress::probe(a).await {
                            Ok(e) => {
                                tracing::info!(ip = %e.ip, colo = ?e.colo, "egress read");
                                let mut snap = self.inner.snapshot.write().await;
                                // The address changing on its own (WARP
                                // reconnecting, a different machine coming up)
                                // is a real event for the hold clock.
                                let moved =
                                    snap.egress.as_ref().map(|p| p.ip != e.ip).unwrap_or(true);
                                if moved || snap.egress_since == 0 {
                                    snap.egress_since = now_ms();
                                }
                                snap.egress = Some(e);
                            }
                            // Silent here once cost a day: the card said "no
                            // address" with no reason anywhere in the log.
                            Err(e) => tracing::warn!(error = %e, "egress probe failed"),
                        },
                        Err(e) => tracing::warn!(addr, error = %e, "egress address unparsable"),
                    }
                    last_egress = Instant::now();
                }

                tokio::select! {
                    _ = tokio::time::sleep(STATUS_TICK) => {}
                    _ = stop.changed() => { if *stop.borrow() { break; } }
                }
            }
            tracing::info!("status loop stopped");
        });
    }

    fn spawn_watch_loop(self, mut stop: watch::Receiver<bool>) {
        tokio::spawn(async move {
            let log_path = paths::opencode_log();
            let mut tailer = Tailer::new(&log_path);
            let _ = tailer.start_at_end();

            let mut last_session: Option<String> = None;
            let mut incidents = self.inner.snapshot.read().await.incidents;
            let mut hit_limit = false;

            // A chat can already be sitting on the wall when the app opens.
            // `start_at_end` makes the tailer blind to it, which is why the
            // old build only ever helped on the *next* limit. Look once.
            match crate::watch::find_stuck(&log_path, STUCK_TAIL_BYTES, now_ms()) {
                Some(stuck) => {
                    tracing::info!(
                        session = %stuck.session,
                        at_ms = ?stuck.at_ms,
                        "a chat was already stuck on the free limit at startup"
                    );
                    last_session = Some(stuck.session);
                    hit_limit = true;
                    incidents += 1;
                }
                None => tracing::debug!("no stuck chat in the log at startup"),
            }

            loop {
                tokio::select! {
                    _ = tokio::time::sleep(LOG_TICK) => {}
                    _ = stop.changed() => { if *stop.borrow() { break; } continue; }
                }

                let lines = match tailer.poll() {
                    Ok(l) => l,
                    Err(e) => {
                        tracing::debug!(error = %e, "log poll failed");
                        continue;
                    }
                };

                for line in &lines {
                    // Session first, and unconditionally: the limit line is
                    // the one line that names the session, so a classifier
                    // that returns early on the limit throws the id away.
                    if let Some(id) = &line.session {
                        last_session = Some(id.clone());
                    }
                    if line.signal == Signal::FreeLimit {
                        hit_limit = true;
                    }
                }

                if !hit_limit {
                    continue;
                }
                hit_limit = false;
                incidents += 1;

                {
                    let mut s = self.inner.snapshot.write().await;
                    s.incidents = incidents;
                    s.last_error = Some("free limit reached".into());
                    push_event(
                        &mut s,
                        Event {
                            at: now_ms(),
                            kind: EventKind::Limit,
                            message: Some("free limit detected in the OpenCode log".into()),
                            ..Event::default()
                        },
                    );
                    s.updated_at = now_ms();
                }
                // The limit itself is worth keeping even when auto-hop is off.
                if self.settings().await.chime {
                    crate::chime::play(crate::chime::Chime::Limit);
                }
                self.persist().await;
                tracing::warn!("free limit detected in log");

                // The address we are on just proved it is spent. Remember it
                // so the hop loop does not land back on it.
                let current = self.inner.snapshot.read().await.egress.clone();
                if let Some(e) = current {
                    self.mark_burnt(prefix_of(&e)).await;
                }

                let settings = self.settings().await;
                if !settings.auto_hop {
                    continue;
                }

                let cooled = {
                    let last = *self.inner.last_hop.read().await;
                    match last {
                        Some(t) => t.elapsed().as_secs() >= settings.hop_cooldown_secs,
                        None => true,
                    }
                };
                if !cooled {
                    tracing::info!("hop skipped: cooldown");
                    continue;
                }

                match self.hop().await {
                    Ok(r) => {
                        tracing::info!(moved = r.moved, ms = r.ms, message = %r.message, "hop complete");
                        self.persist().await;

                        // A hop that did not move the /64 has not solved
                        // anything; resuming onto the same address just
                        // re-hits the wall.
                        if !r.ok {
                            continue;
                        }

                        match last_session.clone() {
                            Some(session) => {
                                // A moved /64 is not the same thing as an
                                // address with quota left: most shared WARP
                                // prefixes arrive already spent. Ask first, in
                                // a chat of Hoppr's own, so the user's chat is
                                // not handed to a dead address and a fresh
                                // "continue" is not wasted on it.
                                let model = crate::quota::model_of(&session);
                                if settings.verify_ip && model.is_none() {
                                    tracing::info!(
                                        session = %session,
                                        "no model recorded for this chat - skipping the address test"
                                    );
                                }
                                if let (true, Some(model)) = (settings.verify_ip, model) {
                                    let ip = self
                                        .inner
                                        .snapshot
                                        .read()
                                        .await
                                        .egress
                                        .as_ref()
                                        .map(|e| e.ip.clone())
                                        .unwrap_or_default();

                                    if let Some(bin) = paths::find_opencode() {
                                        let url = format!(
                                            "http://127.0.0.1:{}",
                                            settings.hoppr_proxy_port
                                        );
                                        let verdict =
                                            crate::quota::check(&bin, &url, &model, &ip).await;
                                        let mut s = self.inner.snapshot.write().await;
                                        let note = match &verdict {
                                            crate::quota::Verdict::Works => {
                                                format!("{ip} answers - resuming")
                                            }
                                            crate::quota::Verdict::Spent { back_at_ms } => {
                                                format!(
                                                    "{ip} is already used up{}",
                                                    back_at_ms
                                                        .map(|t| format!(" until {}", t / 1000))
                                                        .unwrap_or_default()
                                                )
                                            }
                                            crate::quota::Verdict::Unknown(why) => {
                                                format!(
                                                    "could not test {ip} ({why}) - resuming anyway"
                                                )
                                            }
                                        };
                                        push_event(
                                            &mut s,
                                            Event {
                                                at: now_ms(),
                                                kind: match verdict {
                                                    crate::quota::Verdict::Works => EventKind::Hop,
                                                    crate::quota::Verdict::Spent { .. } => {
                                                        EventKind::Limit
                                                    }
                                                    crate::quota::Verdict::Unknown(_) => {
                                                        EventKind::Error
                                                    }
                                                },
                                                message: Some(note.clone()),
                                                ..Event::default()
                                            },
                                        );
                                        s.updated_at = now_ms();
                                        drop(s);

                                        if matches!(verdict, crate::quota::Verdict::Spent { .. }) {
                                            // Remember it so the next hop does
                                            // not land back here, then rotate
                                            // again instead of resuming.
                                            self.mark_burnt(egress::prefix64(&ip)).await;
                                            tracing::info!(%ip, "address has no quota left");
                                            self.persist().await;
                                            continue;
                                        }
                                    }
                                }

                                tokio::time::sleep(Duration::from_millis(1200)).await;
                                if let Err(e) = self.resume_last(Some(session)).await {
                                    tracing::warn!(error = %e, "continue failed");
                                }
                            }
                            // A hop with no session id cannot resume anything.
                            // Say so: this is the failure that used to look
                            // like "auto hop does nothing".
                            None => {
                                tracing::warn!(
                                    "hop done but no session id was seen - nothing to resume"
                                )
                            }
                        }
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "hop failed");
                        let mut s = self.inner.snapshot.write().await;
                        push_event(
                            &mut s,
                            Event {
                                at: now_ms(),
                                kind: EventKind::Error,
                                message: Some(format!("hop failed: {e}")),
                                ..Event::default()
                            },
                        );
                        s.updated_at = now_ms();
                        drop(s);
                        self.persist().await;
                    }
                }
            }
            tracing::info!("watch loop stopped");
        });
    }

    pub async fn persist(&self) {
        let settings = self.settings().await;
        let snap = self.inner.snapshot.read().await.clone();
        let runtime = Runtime {
            hops: snap.hops,
            last_hop_ms: snap.last_hop_ms,
            last_hop_at: snap.last_hop_at,
            egress_ipv4: snap.egress.as_ref().and_then(|e| e.ipv4.clone()),
            egress_ipv6: snap.egress.as_ref().and_then(|e| e.ipv6.clone()),
            last_error: snap.last_error.clone(),
            started_at: snap.started_at,
            history: snap.history.clone(),
            events: snap.events.clone(),
            incidents: snap.incidents,
            egress_since: snap.egress_since,
            burnt: self.inner.burnt.read().await.clone(),
            last_resume: snap.last_resume.clone(),
        };
        let p = Persisted { settings, runtime };
        if let Err(e) = crate::state::save(&self.inner.persisted_path, &p) {
            tracing::warn!(error = %e, "could not persist state");
        }
    }
}

/// Append one event, dropping the oldest when the ceiling is reached. Bounded
/// in memory and on disk: a machine left running for a month must not turn its
/// state file into a log of its own.
fn push_event(snap: &mut Snapshot, event: Event) {
    snap.events.push(event);
    let over = snap.events.len().saturating_sub(MAX_EVENTS);
    if over > 0 {
        snap.events.drain(0..over);
    }
}

/// Find the most recent `ses_` id in the tail of the log.
///
/// Reads the last 4 MB rather than the whole file: OpenCode's log reaches a
/// gigabyte, and reading it to the end blocked the caller for seconds.
pub fn recover_session(log_path: &str) -> Option<String> {
    let text = crate::watch::read_tail(std::path::Path::new(log_path), STUCK_TAIL_BYTES);
    text.lines()
        .rev()
        .take(4000)
        .find_map(crate::watch::extract_session)
}

/// The `/64` an address lives in, or the whole address when it is IPv4.
fn prefix_of(e: &Egress) -> String {
    match e.ipv6.as_deref() {
        Some(v6) => egress::prefix64(v6),
        None => e.ip.clone(),
    }
}

/// Restore the cooldown clock across a restart.
///
/// The gate lives in memory as an `Instant`, so a fresh process used to look
/// like "never hopped" and the startup stuck-chat scan would fire a rotation
/// on every launch. `last_hop_at` is persisted, so rebuild the instant from
/// it. A clock that jumped backwards yields `None`, which is the old
/// behaviour rather than a negative duration.
fn seed_last_hop(last_hop_at: u64) -> Option<Instant> {
    if last_hop_at == 0 {
        return None;
    }
    let ago = now_ms().saturating_sub(last_hop_at);
    Instant::now().checked_sub(Duration::from_millis(ago))
}

/// First non-empty line, capped. Used to put a child's failure into a field
/// the window can show without a scrollbar.
fn first_line(s: &str, max: usize) -> String {
    let line = s
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    if line.chars().count() <= max {
        return line.to_string();
    }
    line.chars().take(max).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_uses_the_v6_when_present() {
        let e = Egress {
            ip: "2a09:bac5:4d42:1d0f::2e5:11".into(),
            ipv6: Some("2a09:bac5:4d42:1d0f::2e5:11".into()),
            ..Default::default()
        };
        assert_eq!(prefix_of(&e), "2a09:bac5:4d42:1d0f");
    }

    #[test]
    fn prefix_falls_back_to_the_whole_v4() {
        let e = Egress {
            ip: "203.0.113.9".into(),
            ipv4: Some("203.0.113.9".into()),
            ..Default::default()
        };
        assert_eq!(prefix_of(&e), "203.0.113.9");
    }

    #[test]
    fn first_line_skips_blanks() {
        assert_eq!(first_line("\n\n  boom  \nmore", 40), "boom");
        assert_eq!(first_line("", 40), "");
    }
}
