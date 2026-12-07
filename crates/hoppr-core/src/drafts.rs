//! OpenCode's own UI state, and the one row that has to go.
//!
//! When the free limit lands, the desktop app records it in `drafts.sqlite`
//! under keys like `free-limit` and `go-upsell`. That row is what makes the
//! composer keep showing the wall after the address has already moved: the hop
//! worked, the card did not go away, and the user reasonably concludes the hop
//! did nothing.
//!
//! Clearing it is not a hack on OpenCode's logic - it is dropping a cached
//! opinion that is now false. Nothing else in the table is touched, and the
//! patterns are the ones the upstream project has used for years.

use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, OpenFlags};

use crate::paths;

/// Keys that mean "this account has hit the wall right now".
///
/// Matched with `LIKE` so a renamed variant still gets cleared. Kept narrow on
/// purpose: every pattern here deletes UI state, so a loose one would clear
/// something the user is looking at.
const STALE_KEYS: &[&str] = &[
    "free-limit",
    "go-upsell",
    "%free%limit%",
    "%quota%exceeded%",
    "%upsell%",
];

/// Clear the cached limit rows. Returns how many went.
///
/// Best effort: a missing file, a database locked by the running app, or a
/// schema without a `state` table all mean "nothing to clear", which is the
/// same outcome this function is after.
pub fn clear_free_limit() -> usize {
    let Some(path) = drafts_db() else {
        return 0;
    };
    clear_free_limit_at(&path)
}

/// Where the drafts store actually is on this machine.
fn drafts_db() -> Option<std::path::PathBuf> {
    paths::drafts_candidates().into_iter().find(|p| p.is_file())
}

fn clear_free_limit_at(path: &Path) -> usize {
    // Read-write on purpose, but only this one statement runs, and only rows
    // that match. Read-only opens of this file succeed while the app is open,
    // so the busy timeout matters more than the flags here.
    let Ok(conn) = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE) else {
        return 0;
    };
    conn.busy_timeout(Duration::from_millis(700)).ok();

    let mut total = 0;
    for pattern in STALE_KEYS {
        let Ok(mut stmt) = conn.prepare("DELETE FROM state WHERE key LIKE ?1") else {
            return total;
        };
        if let Ok(n) = stmt.execute([pattern]) {
            total += n;
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "hoppr-drafts-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("drafts.sqlite");
        let conn = Connection::open(&p).unwrap();
        conn.execute_batch(
            "CREATE TABLE state (key TEXT PRIMARY KEY, value TEXT);
             INSERT INTO state VALUES ('free-limit','{}');
             INSERT INTO state VALUES ('go-upsell','{}');
             INSERT INTO state VALUES ('some.free.limit.flag','{}');
             INSERT INTO state VALUES ('quota.exceeded.at','{}');
             INSERT INTO state VALUES ('tabs','[]');
             INSERT INTO state VALUES ('settings.v3','{}');",
        )
        .unwrap();
        p
    }

    #[test]
    fn clears_the_limit_rows_and_leaves_the_rest() {
        let db = temp_db();
        assert_eq!(clear_free_limit_at(&db), 4);

        let conn = Connection::open(&db).unwrap();
        let left: Vec<String> = conn
            .prepare("SELECT key FROM state ORDER BY key")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .flatten()
            .collect();
        assert_eq!(left, vec!["settings.v3", "tabs"]);
        std::fs::remove_dir_all(db.parent().unwrap()).ok();
    }

    #[test]
    fn a_second_pass_is_a_no_op() {
        let db = temp_db();
        assert_eq!(clear_free_limit_at(&db), 4);
        assert_eq!(clear_free_limit_at(&db), 0);
        std::fs::remove_dir_all(db.parent().unwrap()).ok();
    }

    #[test]
    fn a_missing_file_is_zero_not_a_panic() {
        let missing = std::env::temp_dir().join("hoppr-drafts-does-not-exist.sqlite");
        assert_eq!(clear_free_limit_at(&missing), 0);
    }
}
