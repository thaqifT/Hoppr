//! Ask OpenCode to carry on after a hop.
//!
//! There is no client-side flag to clear. The desktop app's "Free limit
//! reached" panel is not stored anywhere: it is rendered from the last turn's
//! error, and it goes away when a turn succeeds. Hoppr used to delete rows
//! from the desktop app's draft database on the theory that a `free-limit` key
//! lived there - there is no such key on either platform, and the delete
//! matched zero rows every time.
//!
//! So the whole job is one thing: `opencode run --session <id> continue`,
//! through the new egress, with the child's output kept on disk so a failure
//! is readable instead of swallowed.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use tokio::process::Command;

use crate::error::{HopprError, Result};
use crate::paths;
use crate::state::now_ms;

/// How long `continue` may run before we give up on it.
///
/// A `continue` is a real model turn and a long tool loop can run for minutes.
/// A ceiling on a process that has hung and will never return, not a budget for
/// the turn. The old value was three minutes, which is inside the range of a
/// real answer on a long chat: the CLI was killed mid-turn and the failure was
/// reported as if the resume had been rejected. Thirty minutes is longer than
/// any turn that is still making progress, and matches what the upstream
/// project allows a resume to take.
const RUN_TIMEOUT: Duration = Duration::from_secs(1800);

#[derive(Debug, Clone, serde::Serialize)]
pub struct RunResult {
    pub ok: bool,
    pub exit_code: Option<i32>,
    pub elapsed_ms: u64,
    pub stdout_tail: String,
    pub stderr_tail: String,
    /// Where the full child output was written, when it could be written.
    pub log: Option<String>,
}

/// Send `continue` to an existing session with the proxy environment forced.
///
/// `--session` takes the id that appeared in the log, so the model resumes the
/// conversation rather than starting a new one and losing context.
pub async fn continue_session(
    opencode: &Path,
    session_id: &str,
    proxy_url: &str,
    cwd: Option<&Path>,
) -> Result<RunResult> {
    let mut cmd = Command::new(opencode);
    cmd.arg("run")
        .arg("--session")
        .arg(session_id)
        .arg("continue")
        .env("HTTPS_PROXY", proxy_url)
        .env("HTTP_PROXY", proxy_url)
        .env("https_proxy", proxy_url)
        .env("http_proxy", proxy_url)
        .env("NO_PROXY", "127.0.0.1,localhost,::1")
        .env("no_proxy", "127.0.0.1,localhost,::1")
        .env("HOPPR_RESUME", now_ms().to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }

    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let started = Instant::now();
    let child = cmd
        .spawn()
        .map_err(|e| HopprError::Other(format!("spawn opencode: {e}")))?;

    match tokio::time::timeout(RUN_TIMEOUT, child.wait_with_output()).await {
        Ok(Ok(out)) => {
            let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
            let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
            let log = write_run_log(session_id, &stdout, &stderr, out.status.code());
            Ok(RunResult {
                ok: out.status.success(),
                exit_code: out.status.code(),
                elapsed_ms: started.elapsed().as_millis() as u64,
                stdout_tail: tail(&stdout, 2000),
                stderr_tail: tail(&stderr, 2000),
                log,
            })
        }
        Ok(Err(e)) => Err(HopprError::Other(format!("wait opencode: {e}"))),
        Err(_) => Err(HopprError::Timeout("opencode continue")),
    }
}

/// Keep the child's output next to Hoppr's own log.
///
/// The session id is sanitised to `[A-Za-z0-9_-]` before it reaches a path:
/// it comes from a log file, and a log line is outside input.
fn write_run_log(
    session_id: &str,
    stdout: &str,
    stderr: &str,
    code: Option<i32>,
) -> Option<String> {
    let safe: String = session_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(80)
        .collect();
    if safe.is_empty() {
        return None;
    }

    let dir = paths::log_dir().join("continue");
    if std::fs::create_dir_all(&dir).is_err() {
        return None;
    }
    let path: PathBuf = dir.join(format!("{safe}.log"));

    let mut body = String::with_capacity(stdout.len() + stderr.len() + 128);
    body.push_str(&format!(
        "# hoppr continue {}\nexit={:?}\n--- stdout ---\n",
        session_id,
        code.unwrap_or(-1)
    ));
    body.push_str(stdout);
    body.push_str("\n--- stderr ---\n");
    body.push_str(stderr);
    body.push('\n');

    match std::fs::write(&path, body) {
        Ok(()) => Some(path.display().to_string()),
        Err(e) => {
            tracing::debug!(error = %e, "could not write continue log");
            None
        }
    }
}

fn tail(s: &str, n: usize) -> String {
    let trimmed = s.trim();
    if trimmed.len() <= n {
        return trimmed.to_string();
    }
    let mut start = trimmed.len() - n;
    while start < trimmed.len() && !trimmed.is_char_boundary(start) {
        start += 1;
    }
    format!(".{}", &trimmed[start..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tails_on_a_char_boundary() {
        let s = "aaaa\u{1F600}bbbb";
        let t = tail(s, 5);
        assert!(t.starts_with('.'));
        // Must be valid UTF-8, which it is by construction of the type.
        assert!(t.chars().count() > 0);
    }

    #[test]
    fn keeps_the_whole_string_when_short() {
        assert_eq!(tail("  hello  ", 100), "hello");
    }

    #[test]
    fn run_log_path_is_sanitised() {
        let out = write_run_log("ses_../evil", "out", "err", Some(0));
        let path = out.expect("log written");
        // Every character outside [A-Za-z0-9_-] becomes an underscore, so the
        // path cannot climb out of the continue directory.
        assert!(path.contains("ses____evil"), "{path}");
        assert!(!path.contains("..\\"), "{path}");
        assert!(!path.contains("../"), "{path}");
        let _ = std::fs::remove_file(&path);
    }
}
