//! Clear the client-side free-limit flag and ask OpenCode to carry on.
//!
//! Two separate actions:
//!   1. delete the lock rows from the desktop app's draft database
//!   2. `opencode run --session <id> continue`, which makes the server send
//!      the next turn from the session it already has
//!
//! Both touch only local files and a local process. Nothing here uploads.

use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use rusqlite::{Connection, OpenFlags};
use tokio::process::Command;

use crate::error::{HopprError, Result};
use crate::state::now_ms;

/// How long `continue` may run before we give up on it.
const RUN_TIMEOUT: Duration = Duration::from_secs(180);

/// Keys the desktop app writes when the provider says stop.
const DEAD_KEYS: &[&str] = &["free-limit", "go-upsell", "free_limit", "limit-reached"];

#[derive(Debug, Clone, serde::Serialize)]
pub struct ClearResult {
    pub database: Option<String>,
    pub deleted: usize,
    pub had_table: bool,
}

/// Remove rows that keep the desktop app in a paywalled state.
///
/// Opening read-write is the only way to delete, but the connection is
/// autocommit and touches a single table — no schema changes, no `VACUUM`,
/// nothing that can corrupt a database the user still has open.
pub fn clear_limit(db: &Path) -> Result<ClearResult> {
    let conn = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_WRITE)?;

    let has_table: bool = conn
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type='table' AND name='state'",
            [],
            |_| Ok(true),
        )
        .unwrap_or(false);

    if !has_table {
        return Ok(ClearResult {
            database: Some(db.display().to_string()),
            deleted: 0,
            had_table: false,
        });
    }

    let mut deleted = 0usize;
    for key in DEAD_KEYS {
        deleted += conn.execute("DELETE FROM state WHERE key = ?1", [key])?;
    }

    // Belt and braces for vendor key naming drift.
    deleted += conn.execute(
        "DELETE FROM state WHERE lower(key) LIKE '%free%limit%' \
                              OR lower(key) LIKE '%quota%exceed%' \
                              OR lower(key) LIKE '%go%upsell%'",
        [],
    )?;

    Ok(ClearResult {
        database: Some(db.display().to_string()),
        deleted,
        had_table: true,
    })
}

/// Try every known drafts location, stopping at the first that exists.
pub fn clear_any_limit() -> Result<ClearResult> {
    match crate::paths::find_drafts_db() {
        Some(db) => clear_limit(&db),
        None => Ok(ClearResult {
            database: None,
            deleted: 0,
            had_table: false,
        }),
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct RunResult {
    pub ok: bool,
    pub exit_code: Option<i32>,
    pub elapsed_ms: u64,
    pub stdout_tail: String,
    pub stderr_tail: String,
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
            Ok(RunResult {
                ok: out.status.success(),
                exit_code: out.status.code(),
                elapsed_ms: started.elapsed().as_millis() as u64,
                stdout_tail: tail(&stdout, 2000),
                stderr_tail: tail(&stderr, 2000),
            })
        }
        Ok(Err(e)) => Err(HopprError::Other(format!("wait opencode: {e}"))),
        Err(_) => Err(HopprError::Timeout("opencode continue")),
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
    format!("…{}", &trimmed[start..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clears_rows_in_a_temp_db() {
        // Unique per test process: a fixed path collides with a parallel run of
        // the same suite and fails on "table already exists".
        let dir = std::env::temp_dir().join(format!("hoppr-resume-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("drafts.sqlite");

        {
            let c = Connection::open(&path).unwrap();
            c.execute("CREATE TABLE state (key TEXT PRIMARY KEY, value TEXT)", [])
                .unwrap();
            c.execute(
                "INSERT INTO state (key, value) VALUES ('free-limit','1')",
                [],
            )
            .unwrap();
            c.execute("INSERT INTO state (key, value) VALUES ('theme','dark')", [])
                .unwrap();
        }

        let r = clear_limit(&path).unwrap();
        assert!(r.had_table);
        assert!(r.deleted >= 1);

        let c = Connection::open(&path).unwrap();
        let remaining: i64 = c
            .query_row("SELECT count(*) FROM state", [], |r| r.get(0))
            .unwrap();
        assert_eq!(remaining, 1);

        drop(c);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
