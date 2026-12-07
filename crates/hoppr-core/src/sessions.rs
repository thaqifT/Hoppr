//! Recent OpenCode sessions, read straight from OpenCode's own database.
//!
//! The Continue button used to always guess "the last session in the log".
//! That is wrong as soon as two projects are open: the viewer wants to pick the
//! conversation to nudge. This module is the read-only half — the resume itself
//! still goes through `opencode run --session`, the documented CLI path.

use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, Serialize)]
pub struct SessionSummary {
    pub id: String,
    pub title: String,
    pub directory: String,
    /// Milliseconds since the Unix epoch, as OpenCode stores it.
    pub updated_at: u64,
    /// `provider/model` when the database has one. `None` for older rows.
    pub model: Option<String>,
    pub cost: f64,
    pub tokens: i64,
}

const SQL: &str = "\
SELECT id,
       COALESCE(NULLIF(title, ''), slug, 'Untitled session'),
       COALESCE(directory, ''),
       COALESCE(time_updated, 0),
       model,
       COALESCE(cost, 0.0),
       COALESCE(tokens_input, 0)
         + COALESCE(tokens_output, 0)
         + COALESCE(tokens_reasoning, 0)
         + COALESCE(tokens_cache_read, 0)
         + COALESCE(tokens_cache_write, 0)
FROM session_v2
WHERE parent_id IS NULL
ORDER BY time_updated DESC
LIMIT ?1";

/// Newest sessions first. Empty when the database is missing, locked, or from a
/// schema that predates `session_v2` — the picker can say "no sessions" without
/// turning a read into a failure.
pub fn recent(path: &Path, limit: usize) -> Vec<SessionSummary> {
    if !path.exists() {
        return Vec::new();
    }

    // Same read-only strategy as `usage::read`: WAL databases sometimes refuse
    // a read-only open until recovery runs, so fall back to a normal open with
    // `query_only` set, which cannot write either.
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .or_else(|_| Connection::open(path))
        .ok();
    let Some(conn) = conn else {
        return Vec::new();
    };

    conn.busy_timeout(Duration::from_millis(1500)).ok();
    conn.pragma_update(None, "query_only", true).ok();

    let Ok(mut stmt) = conn.prepare(SQL) else {
        return Vec::new();
    };

    let take = limit.clamp(1, 50) as i64;
    let rows = stmt.query_map([take], |r| {
        Ok(SessionSummary {
            id: r.get(0)?,
            title: r.get(1)?,
            directory: r.get(2)?,
            updated_at: r.get::<_, i64>(3)?.max(0) as u64,
            model: model_label(r.get::<_, Option<String>>(4)?),
            cost: r.get(5)?,
            tokens: r.get(6)?,
        })
    });

    match rows {
        Ok(iter) => iter.flatten().collect(),
        Err(_) => Vec::new(),
    }
}

/// The folder a session was started in.
///
/// `opencode run --session <id> continue` inherits the working directory of
/// whoever spawned it, and a macOS app started from Finder has `/` for one.
/// OpenCode then treats the whole disk as the project: it scans it, and that
/// scan is what raises "Hoppr would like to access your Photos / Music /
/// Documents". Resuming in the session's own folder is both correct and quiet.
///
/// `None` for a missing database, an unknown session, or an empty column. The
/// caller decides what to do with that - it must not fall back to inheriting.
pub fn directory_of(path: &Path, session_id: &str) -> Option<PathBuf> {
    if !path.exists() || session_id.is_empty() {
        return None;
    }
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .or_else(|_| Connection::open(path))
        .ok()?;
    conn.busy_timeout(Duration::from_millis(800)).ok();
    conn.pragma_update(None, "query_only", true).ok();

    let dir: Option<String> = conn
        .query_row(
            "SELECT directory FROM session_v2 WHERE id = ?1",
            [session_id],
            |r| r.get(0),
        )
        .ok();
    let dir = dir?;
    if dir.trim().is_empty() {
        return None;
    }
    Some(PathBuf::from(dir))
}

/// `{"id":"…","providerID":"…"}` → `provider/id`. Anything unexpected is left
/// out rather than shown as raw JSON in a row that only has one line.
fn model_label(raw: Option<String>) -> Option<String> {
    let raw = raw?;
    let value: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let id = value.get("id")?.as_str()?;
    match value.get("providerID").and_then(|v| v.as_str()) {
        Some(provider) if !provider.is_empty() => Some(format!("{provider}/{id}")),
        _ => Some(id.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_recent_sessions_newest_first() {
        let dir = std::env::temp_dir().join(format!("hoppr-sessions-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("opencode.db");

        let c = Connection::open(&db).unwrap();
        c.execute_batch(
            "CREATE TABLE session_v2 (
                id TEXT PRIMARY KEY, project_id TEXT, parent_id TEXT,
                slug TEXT, title TEXT, directory TEXT, time_updated INTEGER,
                model TEXT, cost REAL DEFAULT 0 NOT NULL,
                tokens_input INTEGER DEFAULT 0 NOT NULL,
                tokens_output INTEGER DEFAULT 0 NOT NULL,
                tokens_reasoning INTEGER DEFAULT 0 NOT NULL,
                tokens_cache_read INTEGER DEFAULT 0 NOT NULL,
                tokens_cache_write INTEGER DEFAULT 0 NOT NULL
            );
            INSERT INTO session_v2 VALUES
                ('old','p',NULL,'old-slug','Older','/tmp/a',100,
                 '{\"id\":\"m1\",\"providerID\":\"prov\"}',0,1,0,0,0,0),
                ('new','p',NULL,'new-slug','Newer','/tmp/b',200,NULL,0,2,3,0,0,0),
                ('child','p','new','kid','Child','/tmp/b',300,NULL,0,9,0,0,0,0);",
        )
        .unwrap();
        drop(c);

        let rows = recent(&db, 10);
        assert_eq!(rows.len(), 2, "child sessions are not top-level");
        assert_eq!(rows[0].id, "new");
        assert_eq!(rows[0].tokens, 5);
        assert_eq!(rows[1].model.as_deref(), Some("prov/m1"));
        assert_eq!(rows[1].title, "Older");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_database_is_empty_not_an_error() {
        assert!(recent(Path::new("no-such-hoppr-sessions.sqlite"), 10).is_empty());
    }
}
