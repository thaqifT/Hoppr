//! Test a fresh address before spending a chat on it.
//!
//! Since late 2026 almost every new shared WARP `/64` arrives with its free
//! messages already spent by other people on the same prefix. A hop that only
//! checks "did the address change" therefore lands on addresses that are just
//! as finished as the one it left, and the resume fails a second later - which
//! from the window looks like "it keeps using used IPs".
//!
//! So the new address is asked one cheap question first, in a chat of Hoppr's
//! own that never appears in the user's list: it answers (the address has
//! quota), or it comes back with `provider.free-limit` (the address is spent,
//! rotate again). Anything else is `Unknown` and the caller carries on as if
//! the test had not happened - never worse than not testing.
//!
//! The test chat goes through the same proxy and the same model as the chat it
//! is standing in for, because quota is attached to the model, not the app.

use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};

use crate::paths;
use crate::state::now_ms;

/// How long to wait for an answer or a limit error. First token on a cold
/// tunnel can take a while; past this the test is a coin flip and `Unknown`
/// is the honest answer.
const WAIT: Duration = Duration::from_secs(45);
/// After this many messages the test chat is replaced, so it never grows into
/// something whose own history starts shaping the answer.
const MAX_MESSAGES: u32 = 40;
/// Different addresses reporting the same "back at" second means the *chat*
/// is limited, not the address.
const SAME_BACK_MS: u64 = 5_000;

const TITLE: &str = "Hoppr · IP test";
const MESSAGE: &str = "reply only with ok";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// The address has free messages left.
    Works,
    /// The address is out of quota until `back_at_ms` (when known).
    Spent { back_at_ms: Option<u64> },
    /// No usable answer: missing CLI, timeout, another error.
    Unknown(String),
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct ProbeState {
    session: String,
    model: String,
    day: String,
    count: u32,
    /// Set when two addresses reported the same reset time: that is the test
    /// chat's own limit, so the next run starts a new chat.
    drop: bool,
    last_spent_at_ms: u64,
    last_spent_ip: String,
}

fn state_path() -> PathBuf {
    paths::data_dir().join("ip-probe.json")
}

fn load() -> ProbeState {
    std::fs::read_to_string(state_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save(state: &ProbeState) {
    let path = state_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(text) = serde_json::to_string(state) {
        let _ = std::fs::write(path, text);
    }
}

/// UTC day, so a chat is not replaced at local midnight mid-test.
fn utc_day() -> String {
    let secs = now_ms() / 1000;
    let (y, m, d) = civil_from_days((secs / 86_400) as i64);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Inverse of `days_from_civil`. Only the date matters here.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// OpenCode's database, read-only, with the same fallback `sessions` uses.
fn open_db() -> Option<Connection> {
    let path = paths::opencode_db();
    if !path.is_file() {
        return None;
    }
    let conn = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .or_else(|_| Connection::open(&path))
        .ok()?;
    conn.busy_timeout(Duration::from_millis(1200)).ok();
    conn.pragma_update(None, "query_only", true).ok();
    Some(conn)
}

fn last_seq(session: &str) -> i64 {
    let Some(conn) = open_db() else {
        return -1;
    };
    conn.query_row(
        "SELECT MAX(seq) FROM session_message WHERE session_id = ?1",
        [session],
        |r| r.get::<_, Option<i64>>(0),
    )
    .ok()
    .flatten()
    .unwrap_or(-1)
}

/// `provider/model` for a session, so the test burns the same quota the chat
/// will. `None` when the row has no model recorded.
pub fn model_of(session_id: &str) -> Option<String> {
    let conn = open_db()?;
    let raw: Option<String> = conn
        .query_row(
            "SELECT model FROM session_v2 WHERE id = ?1",
            [session_id],
            |r| r.get(0),
        )
        .ok();
    parse_model(&raw?)
}

/// Pull `provider/id` out of the stored model JSON.
///
/// Separate from the query so the shape can be tested without a database.
fn parse_model(raw: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(raw).ok()?;
    let provider = v.get("providerID").and_then(|x| x.as_str())?;
    // The row stores `{"id","providerID","variant"}`, not the
    // `{"providerID","modelID"}` shape the message rows use. Reading only
    // `modelID` returned None on every chat, which silently skipped the
    // address test after every hop — the one thing this module exists for.
    let model = v
        .get("modelID")
        .or_else(|| v.get("id"))
        .and_then(|x| x.as_str())?;
    Some(format!("{provider}/{model}"))
}

struct Answer {
    verdict: Verdict,
}

/// The first assistant row written after `since_ms` past `after_seq`.
fn answer(session: &str, since_ms: u64, after_seq: i64) -> Option<Answer> {
    let conn = open_db()?;
    let mut stmt = conn
        .prepare(
            "SELECT data FROM session_message \
             WHERE session_id = ?1 AND type = 'assistant' \
               AND time_created >= ?2 AND seq > ?3 ORDER BY seq",
        )
        .ok()?;
    let rows = stmt
        .query_map(
            rusqlite::params![session, since_ms as i64, after_seq],
            |r| r.get::<_, Option<String>>(0),
        )
        .ok()?;

    for row in rows.flatten() {
        let Some(text) = row else { continue };
        let Ok(d) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        if let Some(err) = d.get("error").filter(|e| !e.is_null()) {
            let kind = err.get("type").and_then(|v| v.as_str()).unwrap_or("");
            if kind == "provider.free-limit" {
                let ms = err
                    .get("retryAfterMs")
                    .or_else(|| d.get("retryAfterMs"))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                return Some(Answer {
                    verdict: Verdict::Spent {
                        back_at_ms: if ms > 0 { Some(now_ms() + ms) } else { None },
                    },
                });
            }
            return Some(Answer {
                verdict: Verdict::Unknown(if kind.is_empty() {
                    "other error".to_string()
                } else {
                    kind.to_string()
                }),
            });
        }

        let has_content = d.get("content").map(|c| !c.is_null()).unwrap_or(false);
        let output = d
            .get("tokens")
            .and_then(|t| t.get("output"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        if has_content || output > 0 {
            return Some(Answer {
                verdict: Verdict::Works,
            });
        }
    }
    None
}

/// Ask the current address whether it has free messages left.
///
/// `model` is `provider/model` from the chat that is waiting to be resumed;
/// `ip` only labels the last spent address in the state file. The daemon is
/// synchronous under the hood, so this runs on a blocking task.
pub async fn check(opencode: &Path, proxy_url: &str, model: &str, ip: &str) -> Verdict {
    let oc = opencode.to_path_buf();
    let proxy = proxy_url.to_string();
    let model = model.to_string();
    let ip = ip.to_string();
    match tokio::task::spawn_blocking(move || run(&oc, &proxy, &model, &ip)).await {
        Ok(v) => v,
        Err(e) => Verdict::Unknown(format!("test task failed: {e}")),
    }
}

fn run(opencode: &Path, proxy_url: &str, model: &str, ip: &str) -> Verdict {
    let dir = paths::data_dir().join("ip-test");
    if std::fs::create_dir_all(&dir).is_err() {
        return Verdict::Unknown("cannot create the test chat's folder".into());
    }

    let mut state = load();
    let day = utc_day();
    let reuse = !state.session.is_empty()
        && state.model == model
        && state.day == day
        && state.count < MAX_MESSAGES
        && !state.drop;
    if !reuse {
        state.session.clear();
        state.model = model.to_string();
        state.day = day;
        state.count = 0;
        state.drop = false;
    }
    let first_run = state.session.is_empty();

    let mut cmd = std::process::Command::new(opencode);
    cmd.arg("run")
        .arg("--format")
        .arg("json")
        .arg("--model")
        .arg(model);
    if first_run {
        // Archived: it exists, it goes through the real service, and it never
        // shows up in the user's chat list.
        cmd.arg("--archived").arg("--title").arg(TITLE);
    } else {
        cmd.arg("--session").arg(&state.session);
    }
    cmd.arg(MESSAGE);

    cmd.current_dir(&dir);
    cmd.env("HTTP_PROXY", proxy_url)
        .env("HTTPS_PROXY", proxy_url)
        .env("http_proxy", proxy_url)
        .env("https_proxy", proxy_url)
        .env("NO_PROXY", "127.0.0.1,localhost,::1")
        .env("no_proxy", "127.0.0.1,localhost,::1")
        .env("PWD", &dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    paths::hide_console(&mut cmd);

    let after_seq = if first_run {
        -1
    } else {
        last_seq(&state.session)
    };
    let since = now_ms().saturating_sub(1_500);

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return Verdict::Unknown(format!("could not start OpenCode: {e}")),
    };

    // The session id of a new chat only exists in what the CLI prints.
    let stdout = child.stdout.take();
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    if let Some(out) = stdout {
        std::thread::spawn(move || {
            use std::io::Read;
            let buf = String::new();
            let out = out;
            let mut out = out.take(256 * 1024);
            let mut buf = buf;
            let _ = out.read_to_string(&mut buf);
            let _ = tx.send(buf);
        });
    }

    let deadline = std::time::Instant::now() + WAIT;
    let mut verdict: Option<Answer> = None;
    while std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(900));

        if first_run && state.session.is_empty() {
            if let Ok(text) = rx.try_recv() {
                if let Some(id) = crate::watch::extract_session(&text) {
                    state.session = id;
                }
            }
        }

        if !state.session.is_empty() {
            if let Some(a) = answer(&state.session, since, after_seq) {
                verdict = Some(a);
                break;
            }
        }

        match child.try_wait() {
            Ok(Some(_)) => {
                // Give the database a beat to commit the last row.
                std::thread::sleep(Duration::from_millis(700));
                if !state.session.is_empty() {
                    verdict = answer(&state.session, since, after_seq);
                }
                break;
            }
            Ok(None) => {}
            Err(_) => break,
        }
    }

    let _ = child.kill();
    let _ = child.wait();

    state.count = state.count.saturating_add(1);
    let Some(a) = verdict else {
        save(&state);
        return Verdict::Unknown("no answer in time".into());
    };

    if let Verdict::Spent { back_at_ms } = a.verdict {
        let same = !state.last_spent_ip.is_empty()
            && state.last_spent_ip != ip
            && state.last_spent_at_ms > 0
            && state.last_spent_at_ms.abs_diff(back_at_ms.unwrap_or(0)) <= SAME_BACK_MS;
        if same {
            // Same reset second from two different addresses: the test chat is
            // what is limited. Ignore it and start a new chat next time.
            state.drop = true;
            state.last_spent_at_ms = 0;
            state.last_spent_ip.clear();
            save(&state);
            return Verdict::Unknown("the test chat itself is limited".into());
        }
        state.last_spent_at_ms = back_at_ms.unwrap_or(0);
        state.last_spent_ip = ip.to_string();
    } else {
        state.last_spent_at_ms = 0;
        state.last_spent_ip.clear();
    }
    save(&state);
    a.verdict
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_day_roundtrip() {
        // 2026-12-07 UTC.
        let days = 20_794;
        let (y, m, d) = civil_from_days(days);
        assert_eq!((y, m, d), (2026, 12, 7));
    }

    #[test]
    fn state_defaults_are_empty() {
        let s = ProbeState::default();
        assert!(s.session.is_empty());
        assert_eq!(s.count, 0);
        assert!(!s.drop);
    }

    #[test]
    fn model_parses_the_row_shape() {
        // What the desktop app actually writes into session_v2.model.
        let raw = r#"{"id":"deepseek-v4.1-flash-free","providerID":"opencode","variant":"max"}"#;
        assert_eq!(
            parse_model(raw).as_deref(),
            Some("opencode/deepseek-v4.1-flash-free")
        );
    }

    #[test]
    fn model_parses_the_older_shape() {
        let raw = r#"{"providerID":"anthropic","modelID":"claude-sonnet-4"}"#;
        assert_eq!(
            parse_model(raw).as_deref(),
            Some("anthropic/claude-sonnet-4")
        );
    }

    #[test]
    fn model_is_none_when_the_row_has_no_model() {
        assert!(parse_model("{}").is_none());
        assert!(parse_model("null").is_none());
        assert!(parse_model("not json").is_none());
    }
}
