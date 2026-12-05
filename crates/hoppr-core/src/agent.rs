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

use crate::egress::{self, Egress};
use crate::error::{HopprError, Result};
use crate::opencode;
use crate::paths;
use crate::proxy::{Metrics, Proxy, ProxyConfig};
use crate::resume;
use crate::state::{now_ms, Event, EventKind, HopRecord, Persisted, Runtime, Settings};
use crate::usage::{self, Usage};
use crate::warp::WarpCli;
use crate::watch::{Signal, Tailer};

const STATUS_TICK: Duration = Duration::from_secs(10);
const EGRESS_TICK: Duration = Duration::from_secs(60);
const LOG_TICK: Duration = Duration::from_millis(500);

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
    pub metrics: MetricsView,
    /// Totals read straight out of OpenCode's own database. `None` when the
    /// database is missing or mid-migration — the UI hides the card rather
    /// than showing zeros as if they were real.
    pub usage: Option<Usage>,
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
            metrics: MetricsView::default(),
            usage: usage::read(&paths::opencode_db()),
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
            last_hop: RwLock::new(None),
            persisted_path: paths::state_file(),
        });

        let agent = Agent { inner };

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

        // Each pass rotates the key pair and reconnects. On a healthy link the
        // first pass moves the /64; a degraded link sometimes needs two.
        for attempt in 1..=3u32 {
            if let Err(e) = warp.reconnect().await {
                tracing::warn!(attempt, error = %e, "reconnect failed");
                last_err = Some(e);
                continue;
            }

            match egress::probe(warp_addr).await {
                Ok(e) => {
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
        } else {
            "connected, address unchanged after three rotations".to_string()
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

        let cleared = resume::clear_any_limit()?;
        tracing::info!(deleted = cleared.deleted, db = ?cleared.database, "cleared limit rows");

        let session_id = match session {
            Some(s) => s,
            None => recover_session(&self.inner.snapshot.read().await.log_path)
                .ok_or_else(|| HopprError::Other("no session id found in the log".into()))?,
        };

        let url = format!("http://127.0.0.1:{}", settings.hoppr_proxy_port);
        let result = resume::continue_session(&opencode_bin, &session_id, &url, None).await;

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
                        format!(
                            "continue exited {}",
                            run.exit_code
                                .map(|c| c.to_string())
                                .unwrap_or_else(|| "?".into())
                        )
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
        snap.updated_at = now_ms();
        drop(snap);

        result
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

                let mut hit_limit = false;
                for line in &lines {
                    match &line.signal {
                        Signal::FreeLimit => hit_limit = true,
                        Signal::Session(id) => last_session = Some(id.clone()),
                        Signal::Other => {}
                    }
                }

                if !hit_limit {
                    continue;
                }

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
                self.persist().await;
                tracing::warn!("free limit detected in log");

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
                        tracing::info!(moved = r.moved, ms = r.ms, "hop complete");
                        self.persist().await;
                        if let Some(session) = last_session.clone() {
                            tokio::time::sleep(Duration::from_millis(1200)).await;
                            match self.resume_last(Some(session)).await {
                                Ok(run) => tracing::info!(
                                    ok = run.ok,
                                    ms = run.elapsed_ms,
                                    "continue sent"
                                ),
                                Err(e) => tracing::warn!(error = %e, "continue failed"),
                            }
                            self.persist().await;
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
pub fn recover_session(log_path: &str) -> Option<String> {
    let text = std::fs::read_to_string(log_path).ok()?;
    let mut found = None;
    for line in text.lines().rev().take(4000) {
        if let Some(id) = crate::watch::extract_session(line) {
            found = Some(id);
            break;
        }
    }
    found
}
