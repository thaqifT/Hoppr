//! Read-only token accounting out of OpenCode's own database.
//!
//! OpenCode already stores the numbers per session; there is nothing to count
//! ourselves and nothing to send anywhere. This opens `opencode.db` read-only,
//! sums the columns, and closes it again.

use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};

/// Aggregate usage across every session OpenCode has ever recorded on this machine.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    pub chats: i64,
    pub projects: i64,
    pub input: i64,
    pub output: i64,
    pub reasoning: i64,
    pub cache_read: i64,
    pub cache_write: i64,
    pub total: i64,
    pub cost: f64,
}

const SQL: &str = "\
SELECT COUNT(*),
       COUNT(DISTINCT project_id),
       COALESCE(SUM(tokens_input), 0),
       COALESCE(SUM(tokens_output), 0),
       COALESCE(SUM(tokens_reasoning), 0),
       COALESCE(SUM(tokens_cache_read), 0),
       COALESCE(SUM(tokens_cache_write), 0),
       COALESCE(SUM(cost), 0.0)
FROM session_v2";

/// Read the totals. `None` when the database is missing, locked, or from a
/// schema that predates the token columns — never an error the caller must
/// handle, because a missing usage card is better than a failed snapshot.
pub fn read(path: &Path) -> Option<Usage> {
    if !path.exists() {
        return None;
    }

    // Read-only keeps us out of OpenCode's way. Some WAL databases refuse a
    // read-only open until recovery runs, so fall back to a normal open with
    // `query_only` set, which cannot write either.
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .or_else(|_| Connection::open(path))
        .ok()?;

    conn.busy_timeout(Duration::from_millis(1500)).ok();
    conn.pragma_update(None, "query_only", true).ok();

    let mut stmt = conn.prepare(SQL).ok()?;
    let u = stmt
        .query_row([], |r| {
            let input = r.get::<_, i64>(2)?;
            let output = r.get::<_, i64>(3)?;
            let reasoning = r.get::<_, i64>(4)?;
            let cache_read = r.get::<_, i64>(5)?;
            let cache_write = r.get::<_, i64>(6)?;
            Ok(Usage {
                chats: r.get(0)?,
                projects: r.get(1)?,
                input,
                output,
                reasoning,
                cache_read,
                cache_write,
                total: input + output + reasoning + cache_read + cache_write,
                cost: r.get(7)?,
            })
        })
        .ok()?;

    Some(u)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_the_columns_it_was_given() {
        let dir = std::env::temp_dir().join(format!("hoppr-usage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("opencode.db");

        let c = Connection::open(&db).unwrap();
        c.execute_batch(
            "CREATE TABLE session_v2 (
                id TEXT PRIMARY KEY, project_id TEXT,
                cost REAL DEFAULT 0 NOT NULL,
                tokens_input INTEGER DEFAULT 0 NOT NULL,
                tokens_output INTEGER DEFAULT 0 NOT NULL,
                tokens_reasoning INTEGER DEFAULT 0 NOT NULL,
                tokens_cache_read INTEGER DEFAULT 0 NOT NULL,
                tokens_cache_write INTEGER DEFAULT 0 NOT NULL
            );
            INSERT INTO session_v2 VALUES ('a','p1',0.5,100,20,5,1000,0);
            INSERT INTO session_v2 VALUES ('b','p1',0.5,50,10,0,500,0);
            INSERT INTO session_v2 VALUES ('c','p2',0.0,10,1,0,0,0);",
        )
        .unwrap();
        drop(c);

        let u = read(&db).expect("usage");
        assert_eq!(u.chats, 3);
        assert_eq!(u.projects, 2);
        assert_eq!(u.input, 160);
        assert_eq!(u.output, 31);
        assert_eq!(u.reasoning, 5);
        assert_eq!(u.cache_read, 1500);
        assert_eq!(u.cache_write, 0);
        assert_eq!(u.total, 1696);
        assert!((u.cost - 1.0).abs() < f64::EPSILON);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_database_is_none_not_an_error() {
        assert!(read(Path::new("no-such-hoppr-db.sqlite")).is_none());
    }
}
