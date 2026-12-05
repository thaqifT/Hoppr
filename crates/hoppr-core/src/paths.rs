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

pub fn opencode_log() -> PathBuf {
    opencode_dir().join("log").join("opencode.log")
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

pub fn find_warp_cli() -> Option<PathBuf> {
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
    if let Some(env) = std::env::var_os("HOPPR_OPENCODE_BIN") {
        let p = PathBuf::from(env);
        if p.is_file() {
            return Some(p);
        }
    }
    find_in_path(&["opencode"])
        .or_else(|| opencode_candidates().into_iter().find(|p| p.is_file()))
        .or_else(|| login_shell_which("opencode"))
}

/// Ask the user's login shell where a command lives.
///
/// The candidate list below is a guess at where an installer puts things. This
/// is the answer: the user's own `PATH`, read from `.zprofile` / `.zshrc` /
/// `.bash_profile` by the shell that would have run `opencode` in a terminal.
///
/// Cost is the reason it is last and cached. A shell start-up can run plugin
/// managers and take a second or two, and `find_opencode` is called on every
/// status tick, so the answer is resolved at most once per process and the
/// whole thing is abandoned after three seconds. A thread that overruns is
/// leaked rather than waited on; it holds nothing but its own stack.
#[cfg(unix)]
fn login_shell_which(cmd: &str) -> Option<PathBuf> {
    use std::sync::OnceLock;

    static CACHE: OnceLock<Option<PathBuf>> = OnceLock::new();

    CACHE
        .get_or_init(|| {
            use std::io::Read;
            use std::process::{Command, Stdio};
            use std::sync::mpsc;
            use std::time::Duration;

            let shell = std::env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into());
            // `-l` reads the login files, `-i` reads .zshrc (where most people
            // put PATH), `-c` runs one command. Without `-i` a zsh user's PATH
            // is invisible, which is the whole problem being solved here.
            let mut child = Command::new(shell)
                .args(["-lic", &format!("command -v {cmd}")])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .ok()?;

            let mut stdout = child.stdout.take()?;
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let mut buf = String::new();
                let _ = stdout.read_to_string(&mut buf);
                let _ = tx.send(buf);
            });

            let Ok(raw) = rx.recv_timeout(Duration::from_secs(3)) else {
                let _ = child.kill();
                return None;
            };
            let _ = child.wait();

            // A chatty rc file can print banners. Take the first line that is
            // an absolute path and actually exists.
            raw.lines()
                .map(str::trim)
                .filter(|l| l.starts_with('/'))
                .map(PathBuf::from)
                .find(|p| p.is_file())
        })
        .clone()
}

#[cfg(not(unix))]
fn login_shell_which(_cmd: &str) -> Option<PathBuf> {
    None
}

/// Expand `<root>/*/bin/<leaf>` without pulling in a glob crate. Used for
/// version-managed runtimes, where the directory name is the version.
fn expand_one_level(root: &Path, leaf: &str) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path().join("bin").join(leaf))
        .filter(|p| p.is_file())
        .collect();
    out.sort();
    out
}

/// Where the OpenCode binary actually lives when PATH does not say.
///
/// A GUI app launched from Finder or Explorer inherits a minimal PATH — on
/// macOS just `/usr/bin:/bin:/usr/sbin:/sbin` — so `which opencode` inside the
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
        // The desktop app ships the real CLI next to its resources. Prefer it
        // over the Electron launcher: `Contents/MacOS/opencode` starts the
        // window, it does not understand `run` or `service`.
        PathBuf::from("/Applications/OpenCode.app/Contents/Resources/opencode-cli"),
        PathBuf::from("/Applications/OpenCode.app/Contents/MacOS/opencode"),
        PathBuf::from("/Applications/OpenCode.app/Contents/Resources/opencode"),
        // Homebrew on Apple silicon and Intel, then the usual system prefixes.
        PathBuf::from("/opt/homebrew/bin/opencode"),
        PathBuf::from("/usr/local/bin/opencode"),
        PathBuf::from("/usr/bin/opencode"),
    ];

    // Version-managed Node runtimes keep the binary under the version.
    v.extend(expand_one_level(
        &h.join(".nvm").join("versions").join("node"),
        "opencode",
    ));
    v.extend(expand_one_level(
        &h.join(".local")
            .join("share")
            .join("fnm")
            .join("node-versions"),
        "opencode",
    ));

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
