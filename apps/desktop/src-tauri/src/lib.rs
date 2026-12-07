#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hoppr_core::agent::{Agent, Snapshot};
use hoppr_core::doctor::{self, Check};
use hoppr_core::sessions;
use hoppr_core::state::{load, save, Settings};
use hoppr_core::{opencode, paths};
use serde::Serialize;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_autostart::MacosLauncher;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tauri_plugin_notification::NotificationExt;

struct Shared {
    agent: Mutex<Option<Agent>>,
    settings: Mutex<Settings>,
    start_error: Mutex<Option<String>>,
    /// One hop at a time, whichever surface asked for it: button, menu, tray
    /// or the global shortcut.
    hop_busy: AtomicBool,
}

type SharedState<'a> = State<'a, Arc<Shared>>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tone {
    Green,
    Amber,
    Grey,
}

fn tray_image(tone: Tone) -> Image<'static> {
    const S: u32 = 32;
    let (r, g, b) = match tone {
        Tone::Green => (61u8, 220u8, 132u8),
        Tone::Amber => (240u8, 165u8, 42u8),
        Tone::Grey => (140u8, 147u8, 162u8),
    };
    let centre = (S as f32 - 1.0) / 2.0;
    let radius = 12.5f32;
    let mut rgba = vec![0u8; (S * S * 4) as usize];

    for y in 0..S {
        for x in 0..S {
            let dx = x as f32 - centre;
            let dy = y as f32 - centre;
            let d = (dx * dx + dy * dy).sqrt();
            let alpha = ((radius - d).clamp(0.0, 1.0) * 255.0) as u8;
            let i = ((y * S + x) * 4) as usize;
            rgba[i] = r;
            rgba[i + 1] = g;
            rgba[i + 2] = b;
            rgba[i + 3] = alpha;
        }
    }

    Image::new_owned(rgba, S, S)
}

async fn snapshot_of(shared: &Shared) -> Snapshot {
    let agent = shared.agent.lock().ok().and_then(|g| g.clone());
    match agent {
        Some(a) => a.snapshot().await,
        None => Snapshot {
            platform: std::env::consts::OS.to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            log_path: paths::opencode_log().display().to_string(),
            last_error: shared.start_error.lock().ok().and_then(|g| g.clone()),
            ..Snapshot::default()
        },
    }
}

#[tauri::command]
async fn get_snapshot(shared: SharedState<'_>) -> Result<Snapshot, String> {
    Ok(snapshot_of(&shared).await)
}

#[tauri::command]
async fn hop_now(shared: SharedState<'_>) -> Result<serde_json::Value, String> {
    let agent = shared
        .agent
        .lock()
        .map_err(|_| "state poisoned".to_string())?
        .clone()
        .ok_or_else(|| "agent is not running".to_string())?;

    let report = agent.hop().await.map_err(|e| e.to_string())?;
    agent.persist().await;
    serde_json::to_value(report).map_err(|e| e.to_string())
}

#[tauri::command]
async fn run_doctor(shared: SharedState<'_>) -> Result<Vec<Check>, String> {
    let settings = shared
        .settings
        .lock()
        .map_err(|_| "state poisoned".to_string())?
        .clone();
    Ok(doctor::run(&settings).await)
}

#[tauri::command]
async fn get_settings(shared: SharedState<'_>) -> Result<Settings, String> {
    shared
        .settings
        .lock()
        .map(|s| s.clone())
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn save_settings(shared: SharedState<'_>, settings: Settings) -> Result<(), String> {
    let path = paths::state_file();
    let mut persisted = load(&path);
    persisted.settings = settings.clone();

    *shared
        .settings
        .lock()
        .map_err(|_| "state poisoned".to_string())? = settings.clone();

    save(&path, &persisted).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
async fn wire_opencode(shared: SharedState<'_>) -> Result<Vec<String>, String> {
    let settings = shared
        .settings
        .lock()
        .map_err(|_| "state poisoned".to_string())?
        .clone();
    let url = format!("http://127.0.0.1:{}", settings.hoppr_proxy_port);
    let touched = opencode::wire(&url).map_err(|e| e.to_string())?;

    // Writing the file only affects the next service start. If OpenCode is
    // already open, ask its background server to restart now.
    if opencode::restart_service().await {
        tracing::info!("opencode service restarted");
    }

    // The window's snapshot is what the wiring chip reads. Refresh it now so
    // the chip flips immediately instead of waiting for the ten-second status
    // tick after the user has already seen "wired" in the button.
    if let Some(agent) = shared.agent.lock().ok().and_then(|g| g.clone()) {
        agent.refresh().await;
    }

    Ok(touched
        .into_iter()
        .map(|p| p.display().to_string())
        .collect())
}

#[tauri::command]
async fn unwire_opencode(shared: SharedState<'_>) -> Result<Vec<String>, String> {
    let touched = opencode::unwire().map_err(|e| e.to_string())?;

    if let Some(agent) = shared.agent.lock().ok().and_then(|g| g.clone()) {
        agent.refresh().await;
    }

    Ok(touched
        .into_iter()
        .map(|p| p.display().to_string())
        .collect())
}

#[tauri::command]
async fn resume_last(shared: SharedState<'_>) -> Result<String, String> {
    let agent = shared
        .agent
        .lock()
        .map_err(|_| "state poisoned".to_string())?
        .clone()
        .ok_or_else(|| "agent is not running".to_string())?;

    let run = agent.resume_last(None).await.map_err(|e| e.to_string())?;

    if run.ok {
        return Ok(format!(
            "continue sent — exit {} in {} ms",
            run.exit_code
                .map(|c| c.to_string())
                .unwrap_or_else(|| "?".into()),
            run.elapsed_ms
        ));
    }

    // A non-zero exit is a real answer, not a success with a footnote. The
    // window used to say "continue sent" for both, which is why a broken
    // binary on the Mac looked like a working hop.
    let detail = if run.stderr_tail.is_empty() {
        run.stdout_tail.clone()
    } else {
        run.stderr_tail.clone()
    };
    let first = detail
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("no output");
    Err(match run.log {
        Some(p) => format!("continue failed — {first} (full log: {p})"),
        None => format!("continue failed — {first}"),
    })
}

#[tauri::command]
async fn recent_sessions() -> Result<Vec<sessions::SessionSummary>, String> {
    Ok(sessions::recent(&paths::opencode_db(), 12))
}

#[tauri::command]
async fn resume_session(shared: SharedState<'_>, session: String) -> Result<String, String> {
    let agent = shared
        .agent
        .lock()
        .map_err(|_| "state poisoned".to_string())?
        .clone()
        .ok_or_else(|| "agent is not running".to_string())?;

    let run = agent
        .resume_last(Some(session))
        .await
        .map_err(|e| e.to_string())?;

    Ok(format!(
        "continue sent — exit {} in {} ms",
        run.exit_code
            .map(|c| c.to_string())
            .unwrap_or_else(|| "?".into()),
        run.elapsed_ms
    ))
}

/// A single text blob the user can paste into a bug report. Everything here is
/// local state they already own: no machine id, no account, no request bodies.
#[tauri::command]
async fn diagnostics(shared: SharedState<'_>) -> Result<String, String> {
    let settings = shared
        .settings
        .lock()
        .map_err(|_| "state poisoned".to_string())?
        .clone();
    let snap = snapshot_of(&shared).await;
    let checks = doctor::run(&settings).await;
    let log = tail_log(200).await.unwrap_or_default();

    // warp-cli --version prints a second "Build date" line. Diagnostics is a
    // line-oriented report, so keep the first non-empty line only.
    let warp_version = snap
        .warp_version
        .as_deref()
        .and_then(|v| v.lines().map(str::trim).find(|l| !l.is_empty()))
        .unwrap_or("unknown");

    let mut out = String::new();
    let _ = writeln!(out, "Hoppr diagnostics");
    let _ = writeln!(out, "================");
    let _ = writeln!(out, "version: {}", snap.version);
    let _ = writeln!(
        out,
        "platform: {} {}",
        snap.platform,
        std::env::consts::ARCH
    );
    let _ = writeln!(out, "generated: {} (unix ms)", hoppr_core::state::now_ms());
    let _ = writeln!(out, "running: {}", snap.running);
    let _ = writeln!(
        out,
        "warp: {} ({})",
        if snap.warp_connected {
            "connected"
        } else {
            "not connected"
        },
        warp_version
    );
    let _ = writeln!(
        out,
        "egress: {} ({})",
        snap.egress
            .as_ref()
            .map(|e| e.ip.as_str())
            .unwrap_or("none"),
        snap.egress
            .as_ref()
            .and_then(|e| e.colo.as_deref())
            .unwrap_or("—")
    );
    let _ = writeln!(
        out,
        "proxy: 127.0.0.1:{} → 127.0.0.1:{}",
        snap.proxy_port, snap.warp_proxy_port
    );
    let _ = writeln!(
        out,
        "wired: {} ({})",
        snap.wired,
        snap.wiring_url.as_deref().unwrap_or("no proxy configured")
    );
    let _ = writeln!(out, "service file: {}", snap.wiring_path);
    let _ = writeln!(
        out,
        "opencode: {}",
        snap.opencode_path.as_deref().unwrap_or("not found")
    );
    let _ = writeln!(out, "log: {}", snap.log_path);
    let _ = writeln!(out, "log detail: {}", log_detail());
    let _ = writeln!(out, "data dir: {}", snap.data_dir);
    let _ = writeln!(out, "hops: {} · limits seen: {}", snap.hops, snap.incidents);
    let _ = writeln!(
        out,
        "last error: {}",
        snap.last_error.as_deref().unwrap_or("none")
    );

    let _ = writeln!(out, "\nsettings:");
    let _ = writeln!(
        out,
        "{}",
        serde_json::to_string_pretty(&settings).unwrap_or_else(|_| "{}".into())
    );

    let _ = writeln!(out, "\ndoctor:");
    for c in &checks {
        let _ = writeln!(out, "[{:?}] {} — {}", c.state, c.name, c.detail);
        if let Some(r) = &c.remedy {
            let _ = writeln!(out, "        → {r}");
        }
    }

    let _ = writeln!(out, "\n{} (last {} lines):", snap.log_path, log.len());
    for line in log {
        let _ = writeln!(out, "{line}");
    }

    Ok(out)
}

#[tauri::command]
async fn tail_log(lines: usize) -> Result<Vec<String>, String> {
    let path = paths::opencode_log();
    // Read a bounded tail. The log reaches a gigabyte and reading it whole
    // blocked the window for seconds every time the activity tab opened.
    let text = hoppr_core::watch::read_tail(&path, 2 * 1024 * 1024);
    if text.is_empty() {
        return Ok(Vec::new());
    }

    let take = lines.clamp(1, 2000);
    let mut out: Vec<String> = text
        .lines()
        .rev()
        .take(take)
        .map(|l| l.to_string())
        .collect();
    out.reverse();
    Ok(out)
}

#[derive(Serialize)]
struct PlatformInfo {
    os: &'static str,
    arch: &'static str,
    version: &'static str,
}

#[tauri::command]
async fn platform_info() -> PlatformInfo {
    PlatformInfo {
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        version: env!("CARGO_PKG_VERSION"),
    }
}

#[tauri::command]
async fn open_data_dir() -> Result<(), String> {
    let dir = paths::data_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

    #[cfg(target_os = "windows")]
    let mut cmd = std::process::Command::new("explorer");
    #[cfg(target_os = "macos")]
    let mut cmd = std::process::Command::new("open");
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = std::process::Command::new("xdg-open");

    cmd.arg(&dir);
    cmd.spawn().map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
async fn quit_app(app: AppHandle) {
    app.exit(0);
}

/// Size, age, and the other candidate paths for the log Hoppr tails.
///
/// "Auto hop does nothing" and "the log is the wrong file" look identical from
/// the window, so diagnostics answers both at once: whether the file we watch
/// is being written, and which of the candidates exist at all.
fn log_detail() -> String {
    use hoppr_core::state::now_ms;

    let live = paths::opencode_log();
    let mut parts = Vec::new();
    match std::fs::metadata(&live) {
        Ok(m) => {
            let age = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| now_ms().saturating_sub(d.as_millis() as u64) / 1000)
                .map(|s| format!("{s}s ago"))
                .unwrap_or_else(|| "unknown age".into());
            parts.push(format!("{} bytes, last write {age}", m.len()));
        }
        Err(_) => parts.push("missing".into()),
    }

    let others: Vec<String> = paths::opencode_log_candidates()
        .into_iter()
        .filter(|p| *p != live && p.is_file())
        .map(|p| p.display().to_string())
        .collect();
    if !others.is_empty() {
        parts.push(format!("other logs present: {}", others.join(", ")));
    }
    parts.join("; ")
}

/// Switch OpenCode's "Free limit reached" card off (or back on).
///
/// Touching that card means rewriting OpenCode's `app.asar`, which is why this
/// is a button and not something that happens behind the user's back. The
/// report says what happened either way - a refusal is a normal outcome on a
/// build that verifies its own files.
#[tauri::command]
async fn set_limit_banner(
    app: AppHandle,
    shared: SharedState<'_>,
    hide: bool,
) -> Result<serde_json::Value, String> {
    let agent = shared
        .agent
        .lock()
        .map_err(|_| "state poisoned".to_string())?
        .clone()
        .ok_or_else(|| "agent is not running".to_string())?;

    let report = agent.set_banner(hide).await;
    agent.persist().await;
    let _ = app.emit("state", snapshot_of(&shared).await);
    serde_json::to_value(report).map_err(|e| e.to_string())
}

/// Open one of a short list of links in the real browser. The webview must not
/// be able to launch arbitrary URLs — that turns a UI bug into a way to run
/// something on the user's machine — so the target is matched against a fixed
/// list and rejected otherwise.
#[tauri::command]
async fn open_url(url: String) -> Result<(), String> {
    const ALLOWED: [&str; 4] = [
        "https://github.com/thaqifT/Hoppr",
        "https://github.com/thaqifT/Hoppr/releases",
        "https://developers.cloudflare.com/warp-client/",
        "https://opencode.ai",
    ];
    if !ALLOWED.contains(&url.as_str()) {
        return Err("link not allowed".to_string());
    }

    #[cfg(target_os = "windows")]
    let mut cmd = std::process::Command::new("rundll32");
    #[cfg(target_os = "windows")]
    cmd.arg("url.dll,FileProtocolHandler");
    #[cfg(target_os = "macos")]
    let mut cmd = std::process::Command::new("open");
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = std::process::Command::new("xdg-open");

    cmd.arg(&url);
    cmd.spawn().map_err(|e| e.to_string())?;
    Ok(())
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn jump(app: &AppHandle, view: &str) {
    show_main(app);
    let _ = app.emit("navigate", view.to_string());
}

/// One hop path for every trigger surface. Returns immediately if a hop is
/// already in flight so the global shortcut cannot start a second rotation on
/// top of a button press.
async fn trigger_hop(app: &AppHandle) {
    let shared = app.state::<Arc<Shared>>().inner().clone();
    if shared.hop_busy.swap(true, Ordering::SeqCst) {
        return;
    }

    if let Some(agent) = shared.agent.lock().ok().and_then(|g| g.clone()) {
        if let Err(e) = agent.hop().await {
            tracing::warn!(error = %e, "hop failed");
        }
        agent.persist().await;
        let _ = app.emit("state", snapshot_of(&shared).await);
    }

    shared.hop_busy.store(false, Ordering::SeqCst);
}

fn notify(app: &AppHandle, title: &str, body: &str) {
    if let Err(e) = app.notification().builder().title(title).body(body).show() {
        tracing::debug!(error = %e, "desktop notification failed");
    }
}

pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "hoppr_core=info,hoppr_desktop_lib=info".into()),
        )
        .init();

    let shared = Arc::new(Shared {
        agent: Mutex::new(None),
        settings: Mutex::new(Settings::default()),
        start_error: Mutex::new(None),
        hop_busy: AtomicBool::new(false),
    });

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            show_main(app);
        }))
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--hidden"]),
        ))
        .plugin(tauri_plugin_notification::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        let app = app.clone();
                        tauri::async_runtime::spawn(async move {
                            trigger_hop(&app).await;
                        });
                    }
                })
                .build(),
        )
        .manage(shared.clone())
        .invoke_handler(tauri::generate_handler![
            get_snapshot,
            hop_now,
            run_doctor,
            save_settings,
            get_settings,
            wire_opencode,
            unwire_opencode,
            resume_last,
            recent_sessions,
            resume_session,
            diagnostics,
            tail_log,
            platform_info,
            open_data_dir,
            open_url,
            quit_app,
            set_limit_banner,
        ])
        .on_menu_event(|app, event| {
            let id = event.id().as_ref().to_string();
            match id.as_str() {
                "quit" => app.exit(0),
                "show" | "status" => jump(app, "status"),
                "settings" => jump(app, "settings"),
                "activity" => jump(app, "activity"),
                "hop" | "resume" | "doctor" => {
                    let app = app.clone();
                    let shared = app.state::<Arc<Shared>>().inner().clone();
                    tauri::async_runtime::spawn(async move {
                        match id.as_str() {
                            "hop" => trigger_hop(&app).await,
                            "resume" => {
                                if let Some(agent) =
                                    shared.agent.lock().ok().and_then(|g| g.clone())
                                {
                                    let _ = agent.resume_last(None).await;
                                    let _ = app.emit("state", snapshot_of(&shared).await);
                                }
                            }
                            _ => {
                                let settings = shared
                                    .settings
                                    .lock()
                                    .map(|g| g.clone())
                                    .unwrap_or_default();
                                let _ = doctor::run(&settings).await;
                                jump(&app, "status");
                            }
                        }
                    });
                }
                _ => {}
            }
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            let persisted = load(&paths::state_file());
            *shared.settings.lock().unwrap() = persisted.settings.clone();

            // The proxy and the watcher come up before the window, so the very
            // first paint already has a real address instead of a spinner.
            let mut restart_opencode = false;
            let started = tauri::async_runtime::block_on(async {
                match Agent::start(persisted.settings.clone()).await {
                    Ok((agent, addr)) => {
                        // `hoppr run` wires OpenCode before it serves traffic.
                        // The window has to do the same: a GUI user should not
                        // have to find Settings → Wire before their traffic is
                        // actually proxied.
                        //
                        // But only onto a blank slate. If the service file
                        // already names some other proxy, something else owns
                        // this machine's traffic - another tool, another build
                        // of Hoppr, the user's own setup - and quietly taking
                        // it over on launch is not ours to do. The Wire button
                        // is right there when they want it.
                        let port = addr.port();
                        let wiring = opencode::status(port);
                        if wiring.wired {
                            // already us
                        } else if let Some(other) = wiring.proxy_url.as_deref() {
                            tracing::info!(
                                %other,
                                "OpenCode is wired to another proxy; leaving it alone"
                            );
                        } else {
                            let url = format!("http://127.0.0.1:{port}");
                            match opencode::wire(&url) {
                                Ok(touched) => {
                                    restart_opencode = true;
                                    tracing::info!(files = touched.len(), %url, "opencode wired")
                                }
                                Err(e) => tracing::warn!(error = %e, "could not wire opencode"),
                            }
                        }
                        // Pick the new wiring state up before the snapshot is
                        // first painted.
                        agent.refresh().await;
                        Ok::<_, hoppr_core::HopprError>((agent, addr))
                    }
                    Err(e) => Err(e),
                }
            });

            match started {
                Ok((agent, _addr)) => {
                    *shared.agent.lock().unwrap() = Some(agent);
                }
                Err(e) => {
                    tracing::warn!(error = %e, "agent failed to start");
                    *shared.start_error.lock().unwrap() = Some(e.to_string());
                }
            }

            // Restarting OpenCode's service can take a moment; never hold the
            // window back for it.
            if restart_opencode {
                tauri::async_runtime::spawn(async {
                    if opencode::restart_service().await {
                        tracing::info!("opencode service restarted");
                    }
                });
            }

            build_menu(&handle)?;
            build_tray(&handle, &shared)?;
            build_window(&handle, &shared)?;

            // Best-effort: another app may already own this combination, and a
            // convenience shortcut must never stop Hoppr from starting.
            if let Err(e) = handle
                .global_shortcut()
                .register("CommandOrControl+Shift+H")
            {
                tracing::warn!(error = %e, "could not register global hop hotkey");
            }

            start_broadcast(handle.clone(), shared.clone());

            let hidden = std::env::args().any(|a| a == "--hidden");
            if !hidden {
                if let Some(w) = handle.get_webview_window("main") {
                    let _ = w.show();
                    let _ = w.set_focus();
                }
            }

            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building Hoppr")
        .run(|_app, event| {
            if let tauri::RunEvent::ExitRequested { api, .. } = event {
                // The tray keeps the app alive; only an explicit Quit exits.
                api.prevent_exit();
            }
        });
}

fn build_menu(app: &AppHandle) -> tauri::Result<()> {
    // macOS puts undo/cut/copy/paste in the menu and routes the keyboard
    // shortcuts through it. Without this submenu, ⌘C and ⌘V do nothing
    // anywhere in the window - selecting a log line and copying it is dead,
    // and so is pasting into any field.
    let edit_menu = Submenu::with_items(
        app,
        "Edit",
        true,
        &[
            &PredefinedMenuItem::undo(app, None)?,
            &PredefinedMenuItem::redo(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::cut(app, None)?,
            &PredefinedMenuItem::copy(app, None)?,
            &PredefinedMenuItem::paste(app, None)?,
            &PredefinedMenuItem::select_all(app, None)?,
        ],
    )?;

    let app_menu = Submenu::with_items(
        app,
        "Hoppr",
        true,
        &[
            &MenuItem::with_id(app, "about", "About Hoppr", true, None::<&str>)?,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, "settings", "Settings…", true, Some("CmdOrCtrl+,"))?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::services(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::hide(app, None)?,
            &PredefinedMenuItem::hide_others(app, None)?,
            &PredefinedMenuItem::show_all(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, "quit", "Quit Hoppr", true, Some("CmdOrCtrl+Q"))?,
        ],
    )?;

    let conn_menu = Submenu::with_items(
        app,
        "Connection",
        true,
        &[
            &MenuItem::with_id(app, "hop", "Hop Now", true, None::<&str>)?,
            &MenuItem::with_id(
                app,
                "resume",
                "Send Continue",
                true,
                Some("CmdOrCtrl+Shift+R"),
            )?,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, "doctor", "Run Doctor", true, None::<&str>)?,
        ],
    )?;

    let view_menu = Submenu::with_items(
        app,
        "View",
        true,
        &[
            &MenuItem::with_id(app, "status", "Status", true, Some("CmdOrCtrl+1"))?,
            &MenuItem::with_id(app, "activity", "Activity", true, Some("CmdOrCtrl+2"))?,
            &MenuItem::with_id(app, "settings", "Settings", true, Some("CmdOrCtrl+3"))?,
        ],
    )?;

    let menu = Menu::with_items(app, &[&app_menu, &edit_menu, &conn_menu, &view_menu])?;
    app.set_menu(menu)?;
    Ok(())
}

fn build_tray(app: &AppHandle, shared: &Arc<Shared>) -> tauri::Result<()> {
    let hop = MenuItem::with_id(app, "hop", "Hop Now", true, None::<&str>)?;
    let status = MenuItem::with_id(app, "status", "Open Hoppr", true, None::<&str>)?;
    let resume = MenuItem::with_id(app, "resume", "Send Continue", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&hop, &status, &resume, &quit])?;

    let _ = shared;

    TrayIconBuilder::with_id("main")
        .icon(tray_image(Tone::Grey))
        .tooltip("Hoppr")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            let id = event.id().as_ref().to_string();
            match id.as_str() {
                "quit" => app.exit(0),
                "status" => show_main(app),
                "hop" | "resume" => {
                    let app = app.clone();
                    let shared = app.state::<Arc<Shared>>().inner().clone();
                    tauri::async_runtime::spawn(async move {
                        if id == "hop" {
                            trigger_hop(&app).await;
                        } else if let Some(agent) = shared.agent.lock().ok().and_then(|g| g.clone())
                        {
                            let _ = agent.resume_last(None).await;
                            let _ = app.emit("state", snapshot_of(&shared).await);
                        }
                    });
                }
                _ => {}
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        })
        .build(app)?;

    Ok(())
}

/// Where the window was last time. Restoring this is most of what makes a
/// window feel like an app you own rather than a page you opened.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
struct Geometry {
    x: i32,
    y: i32,
    w: u32,
    h: u32,
}

fn geometry_path() -> std::path::PathBuf {
    paths::state_file().with_file_name("window.json")
}

fn load_geometry() -> Option<Geometry> {
    let text = std::fs::read_to_string(geometry_path()).ok()?;
    let g: Geometry = serde_json::from_str(&text).ok()?;
    // A monitor may be gone since last run. Refuse anything that could land
    // off-screen or below the layout's minimum.
    if g.w < 700 || g.h < 520 || g.x < -4000 || g.y < -4000 {
        return None;
    }
    Some(g)
}

fn save_geometry(window: &tauri::WebviewWindow) {
    if window.is_maximized().unwrap_or(false) || window.is_minimized().unwrap_or(false) {
        return;
    }
    let (Ok(pos), Ok(size)) = (window.outer_position(), window.outer_size()) else {
        return;
    };
    let g = Geometry {
        x: pos.x,
        y: pos.y,
        w: size.width,
        h: size.height,
    };
    if let Ok(text) = serde_json::to_string(&g) {
        let _ = std::fs::write(geometry_path(), text);
    }
}

fn build_window(app: &AppHandle, shared: &Arc<Shared>) -> tauri::Result<()> {
    let geom = load_geometry();
    let mut builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("Hoppr")
        .inner_size(
            geom.map(|g| g.w as f64).unwrap_or(820.0),
            geom.map(|g| g.h as f64).unwrap_or(780.0),
        )
        .min_inner_size(700.0, 520.0)
        .resizable(true)
        .visible(false)
        .theme(Some(tauri::Theme::Dark))
        .background_color(tauri::window::Color(15, 17, 22, 255));

    builder = match geom {
        Some(g) => builder.position(g.x as f64, g.y as f64),
        None => builder.center(),
    };

    #[cfg(target_os = "macos")]
    let builder = builder
        .decorations(true)
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .traffic_light_position(tauri::LogicalPosition::new(14.0, 20.0));

    #[cfg(not(target_os = "macos"))]
    let builder = builder.decorations(false);

    let window = builder.build()?;

    // Closing the window hides it. Quitting is the menu's job. This is the
    // single biggest difference between an app and a tab.
    let hide_on_close = Arc::clone(shared);
    let w = window.clone();
    window.on_window_event(move |event| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            save_geometry(&w);
            let hide = hide_on_close
                .settings
                .lock()
                .map(|s| s.hide_on_close)
                .unwrap_or(true);
            if hide {
                api.prevent_close();
                let _ = w.hide();
            }
        }
        if let tauri::WindowEvent::Destroyed = event {
            save_geometry(&w);
        }
    });

    Ok(())
}

fn start_broadcast(app: AppHandle, shared: Arc<Shared>) {
    tauri::async_runtime::spawn(async move {
        let mut last = Tone::Grey;
        let mut last_tip: Option<String> = None;
        // Transition trackers for notifications. `None` means "first look":
        // startup must not fire a burst for state that was already true.
        let mut last_incidents: Option<u64> = None;
        let mut last_hop_at: Option<u64> = None;
        let mut last_error_at: Option<u64> = None;
        let mut last_wired: Option<bool> = None;
        let mut last_warp: Option<bool> = None;
        let mut last_running: Option<bool> = None;
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;

            let snap = snapshot_of(&shared).await;
            let _ = app.emit("state", &snap);

            if let Some(prev) = last_incidents {
                if snap.incidents > prev {
                    notify(
                        &app,
                        "Free limit detected",
                        if snap.auto_hop {
                            "OpenCode hit its free limit. Hoppr is rotating the egress."
                        } else {
                            "OpenCode hit its free limit. Auto hop is off — press Hop now."
                        },
                    );
                }
            }
            last_incidents = Some(snap.incidents);

            if let Some(prev) = last_hop_at {
                if snap.last_hop_at != prev {
                    if let Some(h) = snap.history.last() {
                        if h.moved {
                            let ip = snap
                                .egress
                                .as_ref()
                                .map(|e| e.ip.as_str())
                                .unwrap_or("new address");
                            notify(
                                &app,
                                "Egress moved",
                                &format!("{ip} · {:.1} s", h.ms as f64 / 1000.0),
                            );
                        } else {
                            notify(
                                &app,
                                "Hop did not move",
                                "WARP handed back the same /64. Open Hoppr and try again.",
                            );
                        }
                    }
                }
            }
            last_hop_at = Some(snap.last_hop_at);

            let latest_error = snap
                .events
                .iter()
                .rev()
                .find(|e| e.kind == hoppr_core::state::EventKind::Error)
                .map(|e| e.at);
            if let (Some(prev), Some(at)) = (last_error_at, latest_error) {
                if at > prev {
                    let body = snap
                        .events
                        .iter()
                        .rev()
                        .find(|e| e.kind == hoppr_core::state::EventKind::Error)
                        .and_then(|e| e.message.clone())
                        .unwrap_or_else(|| "Open Hoppr for the details.".into());
                    notify(&app, "Hoppr error", &body);
                }
            }
            last_error_at = latest_error;

            if let Some(prev) = last_wired {
                if prev && !snap.wired {
                    notify(
                        &app,
                        "OpenCode is not wired",
                        "Its traffic is no longer going through Hoppr. Press Wire in Hoppr.",
                    );
                }
            }
            last_wired = Some(snap.wired);

            if let Some(prev) = last_warp {
                if prev && !snap.warp_connected {
                    notify(
                        &app,
                        "WARP disconnected",
                        "Egress is no longer tunnelled. Open Hoppr to check WARP.",
                    );
                }
            }
            last_warp = Some(snap.warp_connected);

            if let Some(prev) = last_running {
                if prev && !snap.running {
                    notify(
                        &app,
                        "Hoppr stopped",
                        "The local proxy is no longer running. Restart Hoppr.",
                    );
                }
            }
            last_running = Some(snap.running);

            let tone = if !snap.running {
                Tone::Grey
            } else if snap.warp_connected {
                Tone::Green
            } else {
                Tone::Amber
            };

            if tone != last {
                if let Some(tray) = app.tray_by_id("main") {
                    let _ = tray.set_icon(Some(tray_image(tone)));
                }
                last = tone;
            }

            // The tooltip is the one place the address is visible without
            // opening the window. Only rewritten when it changes, so the tray
            // is not touched every second.
            let tip = match (&snap.egress, snap.wired) {
                (Some(e), true) => format!(
                    "Hoppr · {} · {} · wired",
                    e.ip,
                    e.colo.as_deref().unwrap_or("—")
                ),
                (Some(e), false) => format!(
                    "Hoppr · {} · {} · not wired",
                    e.ip,
                    e.colo.as_deref().unwrap_or("—")
                ),
                (None, true) => "Hoppr · reading egress · wired".to_string(),
                (None, false) => "Hoppr · reading egress · not wired".to_string(),
            };
            if last_tip.as_deref() != Some(tip.as_str()) {
                if let Some(tray) = app.tray_by_id("main") {
                    let _ = tray.set_tooltip(Some(&tip));
                }
                last_tip = Some(tip);
            }
        }
    });
}
