//! Every platform-specific path lives here and nowhere else.
//!
//! Three `cfg` branches per function is cheaper than a dependency on `dirs`
//! and keeps the macOS/Windows split visible in one screen of code.

use std::path::{Path, PathBuf};

/// `%USERPROFILE%` on Windows, `$HOME` everywhere else.
pub fn home() -> PathBuf {
    #[cfg(windows)]
    const HOME_VAR: &str = "USERPROFILE";
    #[cfg(not(windows))]
    const HOME_VAR: &str = "HOME";

    std::env::var_os(HOME_VAR)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Where settings, state and the agent marker live.
///
/// Windows: `%LOCALAPPDATA%\Hoppr`
/// macOS:   `~/Library/Application Support/Hoppr`
/// Linux:   `~/.local/share/hoppr`
pub fn data_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(p) = std::env::var_os("LOCALAPPDATA") {
            return PathBuf::from(p).join("Hoppr");
        }
        home().join("AppData").join("Local").join("Hoppr")
    }
    #[cfg(target_os = "macos")]
    {
        home()
            .join("Library")
            .join("Application Support")
            .join("Hoppr")
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        match std::env::var_os("XDG_DATA_HOME") {
            Some(p) => PathBuf::from(p).join("hoppr"),
            None => home().join(".local").join("share").join("hoppr"),
        }
    }
}

/// Where the local log file goes. macOS expects `~/Library/Logs`.
pub fn log_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        home().join("Library").join("Logs").join("Hoppr")
    }
    #[cfg(not(target_os = "macos"))]
    {
        data_dir().join("logs")
    }
}

pub fn state_file() -> PathBuf {
    data_dir().join("state.json")
}

pub fn settings_file() -> PathBuf {
    data_dir().join("settings.json")
}

/// The CLI and the desktop shell both write this so only one agent runs.
pub fn lock_file() -> PathBuf {
    data_dir().join("agent.lock")
}

// ---------------------------------------------------------------------------
// OpenCode locations
// ---------------------------------------------------------------------------

/// OpenCode stores its logs in the same path on every platform.
pub fn opencode_dir() -> PathBuf {
    home().join(".local").join("share").join("opencode")
}

/// Every place OpenCode has been seen to keep its log.
///
/// The CLI uses XDG on all three platforms, so `~/.local/share/opencode/log`
/// is the one that answers on a headless box. The macOS desktop build is the
/// reason this is a list: when its server runs under the app's own sandbox it
/// has been seen writing under `Library/Application Support` instead, and a
/// watcher pointed at a file nobody writes to never sees a limit line - which
/// looks exactly like "auto hop does nothing".
pub fn opencode_log_candidates() -> Vec<PathBuf> {
    let h = home();
    vec![
        h.join(".local")
            .join("share")
            .join("opencode")
            .join("log")
            .join("opencode.log"),
        h.join("Library")
            .join("Application Support")
            .join("opencode")
            .join("log")
            .join("opencode.log"),
        h.join(".opencode").join("log").join("opencode.log"),
        h.join(".local")
            .join("state")
            .join("opencode")
            .join("log")
            .join("opencode.log"),
        // The desktop app is its own Electron process and has written its log
        // in these two places across versions. A `stat` each is cheap; a
        // watcher pointed at a file nobody writes to is not.
        h.join("Library")
            .join("Logs")
            .join("opencode")
            .join("opencode.log"),
        h.join("Library")
            .join("Application Support")
            .join("ai.opencode.desktop")
            .join("logs")
            .join("opencode.log"),
    ]
}

/// The log OpenCode is actually writing to.
///
/// Resolved once and remembered: the tailer holds a byte offset into one file,
/// and a resolver that changed its mind mid-session would silently reset that
/// offset to a different file's length. When nothing exists yet the canonical
/// path is returned so the answer is still stable.
pub fn opencode_log() -> PathBuf {
    static CELL: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    CELL.get_or_init(|| {
        let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
        for p in opencode_log_candidates() {
            let Ok(meta) = std::fs::metadata(&p) else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let at = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
            if best.as_ref().map_or(true, |(t, _)| at > *t) {
                best = Some((at, p));
            }
        }
        best.map(|(_, p)| p)
            .unwrap_or_else(|| opencode_dir().join("log").join("opencode.log"))
    })
    .clone()
}

pub fn opencode_db() -> PathBuf {
    opencode_dir().join("opencode.db")
}

/// The desktop app's draft store. Path differs per platform and per install
/// generation, so callers probe the list and take the first that exists.
pub fn drafts_candidates() -> Vec<PathBuf> {
    let h = home();
    let mut v = Vec::new();

    #[cfg(target_os = "macos")]
    {
        v.push(h.join("Library/Application Support/ai.opencode.desktop/drafts.sqlite"));
        v.push(h.join("Library/Application Support/opencode/drafts.sqlite"));
    }
    #[cfg(windows)]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            let base = PathBuf::from(appdata);
            v.push(base.join("ai.opencode.desktop").join("drafts.sqlite"));
            v.push(base.join("opencode").join("drafts.sqlite"));
            v.push(base.join("OpenCode").join("drafts.sqlite"));
        }
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        if let Some(x) = std::env::var_os("XDG_CONFIG_HOME") {
            v.push(
                PathBuf::from(x)
                    .join("ai.opencode.desktop")
                    .join("drafts.sqlite"),
            );
        }
        v.push(h.join(".config/ai.opencode.desktop/drafts.sqlite"));
    }

    v.push(h.join(".config/ai.opencode.desktop/drafts.sqlite"));
    v.push(h.join(".local/share/opencode/drafts.sqlite"));
    v
}

pub fn find_drafts_db() -> Option<PathBuf> {
    drafts_candidates().into_iter().find(|p| p.is_file())
}

// ---------------------------------------------------------------------------
// Binary discovery
// ---------------------------------------------------------------------------

/// PATH lookup that understands `PATHEXT` on Windows.
///
/// `std::process::Command` does this for us at spawn time, but we need the
/// resolved path up front to report it in `doctor`.
pub fn find_in_path(names: &[&str]) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;

    #[cfg(windows)]
    let exts: Vec<String> = {
        let raw = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
        let mut v: Vec<String> = raw
            .split(';')
            .filter(|s| !s.is_empty())
            .map(|s| s.to_ascii_lowercase())
            .collect();
        v.push(String::new());
        v
    };
    #[cfg(not(windows))]
    let exts: Vec<String> = vec![String::new()];

    for dir in std::env::split_paths(&path) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        for name in names {
            for ext in &exts {
                let mut fname = name.to_string();
                if !ext.is_empty() && !name.to_ascii_lowercase().ends_with(ext.as_str()) {
                    fname.push_str(ext);
                }
                let candidate = dir.join(&fname);
                if is_executable(&candidate) {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

#[cfg(windows)]
fn is_executable(p: &Path) -> bool {
    p.is_file()
}

#[cfg(not(windows))]
fn is_executable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match std::fs::metadata(p) {
        Ok(m) => m.is_file() && (m.permissions().mode() & 0o111) != 0,
        Err(_) => false,
    }
}

/// The WARP client ships `warp-cli` inside its install directory, which is
/// not on PATH on any platform. Probe the known homes first.
pub fn warp_cli_candidates() -> Vec<PathBuf> {
    let mut v = Vec::new();

    #[cfg(windows)]
    {
        if let Some(pf) = std::env::var_os("ProgramFiles") {
            v.push(PathBuf::from(pf).join("Cloudflare/Cloudflare WARP/warp-cli.exe"));
        }
        if let Some(pf86) = std::env::var_os("ProgramFiles(x86)") {
            v.push(PathBuf::from(pf86).join("Cloudflare/Cloudflare WARP/warp-cli.exe"));
        }
        if let Some(lad) = std::env::var_os("LOCALAPPDATA") {
            v.push(PathBuf::from(lad).join("Cloudflare/Cloudflare WARP/warp-cli.exe"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        v.push(PathBuf::from(
            "/Applications/Cloudflare WARP.app/Contents/Resources/warp-cli",
        ));
        v.push(home().join("Applications/Cloudflare WARP.app/Contents/Resources/warp-cli"));
        v.push(PathBuf::from("/usr/local/bin/warp-cli"));
        v.push(PathBuf::from("/opt/homebrew/bin/warp-cli"));
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        v.push(PathBuf::from("/usr/bin/warp-cli"));
        v.push(PathBuf::from("/usr/local/bin/warp-cli"));
    }

    v
}

// ---------------------------------------------------------------------------
// Discovery, resolved once
// ---------------------------------------------------------------------------
//
// Every probe below is a `stat` on a fixed path. That is cheap on Linux and
// Windows, and it is not free on macOS: a `stat` that lands in a TCC-gated
// folder is what raises "Hoppr would like to access files in your Pictures
// folder", and an app that re-probes on a ten second tick raises it over and
// over. Two rules follow from that, and both are load-bearing:
//
//   1. No directory walk, and no shell. The candidate list is static. There is
//      no `read_dir` over home, no glob over a version manager, and nothing
//      spawns the user's login shell - `.zshrc` belongs to the user, and we do
//      not get to run it behind their back.
//   2. A hit is remembered for the life of the process, and a miss is
//      remembered for `MISS_TTL_MS`, so the status tick costs nothing.
//
// This is the same shape as OpenHop's `ouc_common.find_opencode_cli`: a short
// literal tuple, `shutil.which`, and nothing that walks.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

/// How long a "not installed" answer is trusted before probing again.
const MISS_TTL_MS: u64 = 30_000;

fn memo(
    cell: &'static OnceLock<Option<PathBuf>>,
    missed_at: &'static AtomicU64,
    resolve: impl FnOnce() -> Option<PathBuf>,
) -> Option<PathBuf> {
    if let Some(Some(hit)) = cell.get() {
        return Some(hit.clone());
    }
    if missed_at.load(Ordering::Relaxed) != 0 {
        let now = crate::state::now_ms();
        if now.saturating_sub(missed_at.load(Ordering::Relaxed)) < MISS_TTL_MS {
            return None;
        }
    }
    match resolve() {
        Some(found) => {
            let _ = cell.set(Some(found.clone()));
            missed_at.store(0, Ordering::Relaxed);
            Some(found)
        }
        None => {
            missed_at.store(crate::state::now_ms(), Ordering::Relaxed);
            None
        }
    }
}

pub fn find_warp_cli() -> Option<PathBuf> {
    static CELL: OnceLock<Option<PathBuf>> = OnceLock::new();
    static MISS: AtomicU64 = AtomicU64::new(0);
    memo(&CELL, &MISS, resolve_warp_cli)
}

fn resolve_warp_cli() -> Option<PathBuf> {
    if let Some(env) = std::env::var_os("HOPPR_WARP_BIN") {
        let p = PathBuf::from(env);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Some(p) = warp_cli_candidates().into_iter().find(|p| p.is_file()) {
        return Some(p);
    }
    find_in_path(&["warp-cli"])
}

pub fn find_opencode() -> Option<PathBuf> {
    static CELL: OnceLock<Option<PathBuf>> = OnceLock::new();
    static MISS: AtomicU64 = AtomicU64::new(0);
    memo(&CELL, &MISS, resolve_opencode)
}

fn resolve_opencode() -> Option<PathBuf> {
    if let Some(env) = std::env::var_os("HOPPR_OPENCODE_BIN") {
        let p = PathBuf::from(env);
        if p.is_file() {
            return Some(p);
        }
    }

    // The desktop app's own CLI first. `opencode run --session <id> continue`
    // has to speak the same protocol version as the server the user is
    // looking at, and this is the only binary guaranteed to.
    if let Some(p) = opencode_cli_candidates().into_iter().next() {
        return Some(p);
    }

    // A standalone install, which is what a headless box has.
    if let Some(p) = find_in_path(&["opencode-cli"]) {
        return Some(p);
    }
    if let Some(p) = find_in_path(&["opencode"]) {
        return Some(p);
    }

    // Last: the literal install locations. The desktop app's GUI executable is
    // not a CLI and never goes in this list - see `opencode_candidates`.
    opencode_candidates().into_iter().find(|p| p.is_file())
}

/// The CLI the OpenCode desktop app itself runs.
///
/// The app does not ship a binary called `opencode`. From its own bundle:
///
/// ```text
/// process.platform === 'win32' ? 'opencode-cli.exe' : 'opencode-cli'
/// ```
///
/// It keeps one copy inside the installed app and stages a second, versioned
/// copy under the user data directory. That staged copy is the one that
/// matches the running server, so it is listed first.
///
/// Newest version last in each group; the caller takes `.next()`, so the
/// vectors are reversed before they are chained.
pub fn opencode_cli_candidates() -> Vec<PathBuf> {
    #[cfg(windows)]
    const LEAF: &str = "opencode-cli.exe";
    #[cfg(not(windows))]
    const LEAF: &str = "opencode-cli";

    let mut staged: Vec<PathBuf> = Vec::new();

    #[cfg(target_os = "macos")]
    {
        staged.extend(expand_flat(
            &home()
                .join("Library")
                .join("Application Support")
                .join("ai.opencode.desktop")
                .join("cli"),
            LEAF,
        ));
    }
    #[cfg(windows)]
    {
        if let Some(roaming) = std::env::var_os("APPDATA") {
            staged.extend(expand_flat(
                &PathBuf::from(roaming)
                    .join("ai.opencode.desktop")
                    .join("cli"),
                LEAF,
            ));
        }
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        let root = match std::env::var_os("XDG_CONFIG_HOME") {
            Some(x) => PathBuf::from(x),
            None => home().join(".config"),
        };
        staged.extend(expand_flat(
            &root.join("ai.opencode.desktop").join("cli"),
            LEAF,
        ));
    }

    // Newest staged build first.
    staged.reverse();

    // Linux has no `bundled` entries, and `mut` on a vector nothing pushes to
    // is a warning the workspace treats as an error.
    #[cfg(any(windows, target_os = "macos"))]
    let mut bundled: Vec<PathBuf> = Vec::new();
    #[cfg(all(not(windows), not(target_os = "macos")))]
    let bundled: Vec<PathBuf> = Vec::new();

    #[cfg(target_os = "macos")]
    {
        bundled.push(PathBuf::from(format!(
            "/Applications/OpenCode.app/Contents/Resources/{LEAF}"
        )));
        bundled.push(PathBuf::from(format!(
            "/Applications/OpenCode.app/Contents/MacOS/{LEAF}"
        )));
        bundled.push(home().join(format!(
            "Applications/OpenCode.app/Contents/Resources/{LEAF}"
        )));
    }
    #[cfg(windows)]
    {
        if let Some(lad) = std::env::var_os("LOCALAPPDATA") {
            let base = PathBuf::from(lad);
            bundled.push(
                base.join("Programs")
                    .join("ai.opencode.desktop")
                    .join("resources")
                    .join(LEAF),
            );
            bundled.push(base.join("opencode").join("resources").join(LEAF));
        }
        if let Some(pf) = std::env::var_os("ProgramFiles") {
            bundled.push(
                PathBuf::from(pf)
                    .join("OpenCode")
                    .join("resources")
                    .join(LEAF),
            );
        }
    }

    staged
        .into_iter()
        .chain(bundled)
        .filter(|p| p.is_file())
        .collect()
}

/// Expand `<root>/*/<leaf>` with no `bin` level. The desktop app stages its
/// CLI as `cli/<version>-<arch>/opencode-cli`, so the version is the folder
/// and the binary sits straight inside it.
///
/// Newest last after sorting, so callers that want the current build read the
/// vector backwards.
fn expand_flat(root: &Path, leaf: &str) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path().join(leaf))
        .filter(|p| p.is_file())
        .collect();
    out.sort();
    out
}

/// Where the OpenCode binary actually lives when PATH does not say.
///
/// A GUI app launched from Finder or Explorer inherits a minimal PATH â€” on
/// macOS just `/usr/bin:/bin:/usr/sbin:/sbin` â€” so `which opencode` inside the
/// bundle finds nothing even when the CLI is installed and running. These are
/// the install locations each platform's installer and package managers use.
///
/// No `cfg` gates here on purpose: the environment variables that gate the
/// Windows entries are absent elsewhere, so one list works everywhere and
/// nothing goes unused on a platform that skips half of it.
pub fn opencode_candidates() -> Vec<PathBuf> {
    let h = home();
    let mut v = vec![
        // The official installer.
        h.join(".opencode").join("bin").join("opencode"),
        // npm / pnpm / bun globals, per-platform roots.
        h.join(".npm-global").join("bin").join("opencode"),
        h.join(".bun").join("bin").join("opencode"),
        h.join(".local").join("bin").join("opencode"),
        h.join(".local").join("share").join("pnpm").join("opencode"),
        // macOS pnpm, Volta, asdf, mise.
        h.join("Library").join("pnpm").join("opencode"),
        h.join(".volta").join("bin").join("opencode"),
        h.join(".asdf").join("shims").join("opencode"),
        h.join(".local")
            .join("share")
            .join("mise")
            .join("shims")
            .join("opencode"),
        // OpenHop downloads its own copy of the CLI. A machine that has only
        // ever run OpenHop has opencode here and nowhere else.
        h.join(".openhop").join("bin").join("opencode"),
        h.join("Library")
            .join("Application Support")
            .join("openhop")
            .join("bin")
            .join("opencode"),
        h.join(".local")
            .join("share")
            .join("openhop")
            .join("bin")
            .join("opencode"),
        // The desktop app bundle is deliberately absent here. Its
        // `Contents/MacOS/opencode` is the Electron GUI, not a CLI: running
        // `opencode run --session x continue` against it launches a second
        // copy of the app and never reaches a session. The real binary is
        // `opencode-cli`, found by `opencode_cli_candidates`.
        // Homebrew on Apple silicon and Intel, then the usual system prefixes.
        PathBuf::from("/opt/homebrew/bin/opencode"),
        PathBuf::from("/usr/local/bin/opencode"),
        PathBuf::from("/usr/bin/opencode"),
    ];

    // Windows npm shims. APPDATA and LOCALAPPDATA do not exist on macOS or
    // Linux, so these never fire there.
    if let Some(a) = std::env::var_os("APPDATA") {
        v.push(PathBuf::from(&a).join("npm").join("opencode.cmd"));
        v.push(PathBuf::from(&a).join("npm").join("opencode"));
    }
    if let Some(l) = std::env::var_os("LOCALAPPDATA") {
        v.push(
            PathBuf::from(&l)
                .join("opencode")
                .join("bin")
                .join("opencode.cmd"),
        );
        v.push(
            PathBuf::from(&l)
                .join("openhop")
                .join("bin")
                .join("opencode.cmd"),
        );
    }
    v
}

/// True when a path is the desktop app's GUI executable rather than a CLI.
///
/// `OpenCode.app/Contents/MacOS/opencode` is the Electron shell. Running
/// `opencode run --session x continue` against it opens a second window and
/// never reaches a session - which is exactly the failure that made the Mac
/// build unable to resume. It must never be chosen as the CLI.
pub fn is_desktop_gui_binary(p: &Path) -> bool {
    let name = p.file_name().and_then(|s| s.to_str()).unwrap_or_default();
    if name != "opencode" {
        return false;
    }
    let mut in_macos = false;
    for c in p.components() {
        if c.as_os_str() == "MacOS" {
            in_macos = true;
        }
    }
    in_macos
}

/// Human label for whichever OpenCode binary was found.
pub fn opencode_kind(p: &Path) -> &'static str {
    if is_desktop_gui_binary(p) {
        return "desktop app - not a CLI";
    }
    let name = p.file_name().and_then(|s| s.to_str()).unwrap_or_default();
    if name.starts_with("opencode-cli") {
        "desktop CLI"
    } else {
        "standalone CLI"
    }
}

/// Every place an installer puts the desktop app's `app.asar`.
///
/// Static, short, and only the paths an installer actually writes to. This is
/// read once at start-up when the user has asked for the free-limit card to be
/// switched off, not on a timer.
pub fn opencode_asar_candidates() -> Vec<PathBuf> {
    let mut v = Vec::new();

    #[cfg(target_os = "macos")]
    {
        v.push(PathBuf::from(
            "/Applications/OpenCode.app/Contents/Resources/app.asar",
        ));
        v.push(home().join("Applications/OpenCode.app/Contents/Resources/app.asar"));
        // Some builds install under the bundle identifier instead.
        v.push(PathBuf::from(
            "/Applications/ai.opencode.desktop.app/Contents/Resources/app.asar",
        ));
        v.push(home().join("Applications/ai.opencode.desktop.app/Contents/Resources/app.asar"));
    }
    #[cfg(windows)]
    {
        if let Some(lad) = std::env::var_os("LOCALAPPDATA") {
            let base = PathBuf::from(lad);
            v.push(
                base.join("Programs")
                    .join("ai.opencode.desktop")
                    .join("resources")
                    .join("app.asar"),
            );
            v.push(
                base.join("Programs")
                    .join("OpenCode")
                    .join("resources")
                    .join("app.asar"),
            );
            v.push(base.join("OpenCode").join("resources").join("app.asar"));
        }
        if let Some(pf) = std::env::var_os("ProgramFiles") {
            v.push(
                PathBuf::from(pf)
                    .join("OpenCode")
                    .join("resources")
                    .join("app.asar"),
            );
        }
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        v.push(PathBuf::from("/opt/OpenCode/resources/app.asar"));
        v.push(PathBuf::from(
            "/usr/lib/opencode-desktop/resources/app.asar",
        ));
    }

    v
}

// ---------------------------------------------------------------------------
// Process helpers
// ---------------------------------------------------------------------------

/// A child process must not inherit our console window on Windows. Without
/// this every `warp-cli` call flashes a black box over the desktop shell.
pub fn hide_console(command: &mut std::process::Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = command;
    }
}
