//! Log tailer for OpenCode's own log file.
//!
//! Byte offsets, not line counts: OpenCode writes multi-megabyte logs and
//! re-reading them to find the last line is the difference between 0.1% idle
//! CPU and 4%. The offset is kept in memory; on start we jump to the end so
//! the watcher reacts to new events only.
//!
//! One line can be two things at once. The free-limit line is also the only
//! line in the log that reliably names the session that hit the limit:
//!
//! ```text
//! level=ERROR message="Failed to drain Session" cause="AI.Error: Free usage
//! limit reached..." ... sessionID=ses_dbeac9723ffeDNCOkpJPYWaq5U
//! ```
//!
//! So a `Line` carries the signal *and* the session id. Treating the signal
//! as a single exclusive classification loses the id, and a hop with no id
//! cannot send `continue`.

use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use crate::state::now_ms;

/// Cap a single poll so a burst cannot allocate a gigabyte.
const MAX_CHUNK: u64 = 512 * 1024;

/// A limit older than this is history, not a live wall. Startup seeding uses
/// it so a limit from three hours ago does not trigger a hop the moment the
/// app opens.
pub const LIMIT_FRESH_MS: u64 = 15 * 60 * 1000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Signal {
    /// The provider told the client to stop until the user pays.
    FreeLimit,
    /// A line that names a session, useful for resuming.
    Session(String),
    Other,
}

#[derive(Debug, Clone)]
pub struct Line {
    pub text: String,
    pub signal: Signal,
    /// Present on any line that names a session, including the limit line.
    pub session: Option<String>,
    /// `timestamp=` from the log prefix, as unix milliseconds.
    pub at_ms: Option<u64>,
}

pub struct Tailer {
    path: PathBuf,
    offset: u64,
    partial: Vec<u8>,
}

impl Tailer {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            offset: 0,
            partial: Vec::new(),
        }
    }

    /// Skip everything written before now.
    pub fn start_at_end(&mut self) -> io::Result<()> {
        self.offset = std::fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0);
        self.partial.clear();
        Ok(())
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn offset(&self) -> u64 {
        self.offset
    }

    /// Read whatever is new. Returns classified lines in order.
    pub fn poll(&mut self) -> io::Result<Vec<Line>> {
        let len = match std::fs::metadata(&self.path) {
            Ok(m) => m.len(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };

        // Rotation or truncation: the file is shorter than our cursor.
        if len < self.offset {
            tracing::debug!(path = %self.path.display(), "log truncated, resetting");
            self.offset = 0;
            self.partial.clear();
        }

        if len == self.offset {
            return Ok(Vec::new());
        }

        let to_read = (len - self.offset).min(MAX_CHUNK);
        let mut buf = vec![0u8; to_read as usize];

        let mut f = std::fs::File::open(&self.path)?;
        f.seek(SeekFrom::Start(self.offset))?;
        let read = f.read(&mut buf)?;
        buf.truncate(read);
        self.offset = self.offset.saturating_add(read as u64);

        self.partial.extend_from_slice(&buf);

        let mut out = Vec::new();
        let mut start = 0usize;
        let mut i = 0usize;
        while i < self.partial.len() {
            if self.partial[i] == b'\n' {
                let raw = &self.partial[start..i];
                let text = String::from_utf8_lossy(raw)
                    .trim_end_matches('\r')
                    .to_string();
                if !text.is_empty() {
                    out.push(classify(text));
                }
                start = i + 1;
            }
            i += 1;
        }

        if start > 0 {
            self.partial.drain(..start);
        }
        // A partial line that never completes must not grow without bound.
        if self.partial.len() > 64 * 1024 {
            self.partial.clear();
        }

        Ok(out)
    }
}

/// Read the last `max_bytes` of a file without loading the whole thing.
///
/// The OpenCode log reaches a gigabyte on a busy machine; reading it to find
/// a session id at startup would stall the launch for seconds.
pub fn read_tail(path: &Path, max_bytes: u64) -> String {
    let Ok(meta) = std::fs::metadata(path) else {
        return String::new();
    };
    let len = meta.len();
    let from = len.saturating_sub(max_bytes);
    let Ok(mut f) = std::fs::File::open(path) else {
        return String::new();
    };
    if f.seek(SeekFrom::Start(from)).is_err() {
        return String::new();
    }
    let mut buf = Vec::with_capacity((len - from) as usize);
    if f.read_to_end(&mut buf).is_err() {
        return String::new();
    }
    // Drop the first line: the seek lands mid-line and a half line parses to
    // nonsense, which is exactly the kind of input that invents a session id.
    let text = String::from_utf8_lossy(&buf).into_owned();
    match text.find('\n') {
        Some(i) if from > 0 => text[i + 1..].to_string(),
        _ => text,
    }
}

/// A limit that is still worth acting on: fresh, and with a session to resume.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stuck {
    pub session: String,
    pub at_ms: Option<u64>,
}

/// Find the newest fresh limit in the tail of the log, with its session id.
///
/// Used once at startup. OpenHop calls this "chats that were already stuck on
/// the free limit when the guard started" and it is the difference between a
/// guard that helps on the next limit and one that helps now.
pub fn find_stuck(path: &Path, tail_bytes: u64, now: u64) -> Option<Stuck> {
    let text = read_tail(path, tail_bytes);
    for raw in text.lines().rev() {
        let line = classify(raw.to_string());
        if line.signal != Signal::FreeLimit {
            continue;
        }
        let session = line.session?;
        if let Some(at) = line.at_ms {
            if now.saturating_sub(at) > LIMIT_FRESH_MS {
                // The newest limit is stale, and anything older is staler.
                return None;
            }
        }
        return Some(Stuck {
            session,
            at_ms: line.at_ms,
        });
    }
    None
}

/// True when the text says the provider refused on quota.
///
/// The live wording is "Free usage limit reached", which does not contain the
/// substring "free limit" - the words are "free usage limit". Matching only
/// the short form meant detection depended on the `AI.Error.QuotaExceeded`
/// stack frame that follows it, and a log with the stack elided went silent.
fn is_limit_text(lower: &str) -> bool {
    lower.contains("free usage limit")
        || lower.contains("free-limit")
        || lower.contains("free limit")
        || lower.contains("usage limit reached")
        || lower.contains("go-limit")
        || lower.contains("go limit reached")
        || (lower.contains("quota") && lower.contains("exceed"))
}

fn classify(text: String) -> Line {
    let lower = text.to_ascii_lowercase();
    let session = extract_session(&text);
    let at_ms = parse_timestamp_ms(&text);

    let signal = if is_limit_text(&lower) {
        Signal::FreeLimit
    } else if let Some(id) = &session {
        Signal::Session(id.clone())
    } else {
        Signal::Other
    };

    Line {
        text,
        signal,
        session,
        at_ms,
    }
}

/// Session ids are `ses_` followed by a run of URL-safe characters.
pub fn extract_session(text: &str) -> Option<String> {
    let idx = text.find("ses_")?;
    let tail = &text[idx..];
    let end = tail
        .char_indices()
        .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '_' || *c == '-'))
        .map(|(i, _)| i)
        .unwrap_or(tail.len());
    let id = &tail[..end];
    // Real ids carry a long random suffix; short matches are ordinary words.
    if id.len() > 16 {
        Some(id.to_string())
    } else {
        None
    }
}

/// `timestamp=2026-12-04T18:05:47.313Z` -> unix milliseconds.
///
/// Hand-rolled rather than pulling in a date crate for one fixed format. A
/// malformed stamp returns `None`, and a `None` timestamp is treated as fresh
/// by `find_stuck` - acting on a limit we cannot date is safer than ignoring
/// one we can.
pub fn parse_timestamp_ms(text: &str) -> Option<u64> {
    let idx = text.find("timestamp=")?;
    let rest = &text[idx + "timestamp=".len()..];
    let end = rest
        .find(|c: char| c.is_ascii_whitespace())
        .unwrap_or(rest.len());
    parse_iso8601(&rest[..end])
}

fn parse_iso8601(s: &str) -> Option<u64> {
    let b = s.as_bytes();
    if b.len() < 20 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' {
        return None;
    }
    let year: i64 = s.get(0..4)?.parse().ok()?;
    let month: u32 = s.get(5..7)?.parse().ok()?;
    let day: u32 = s.get(8..10)?.parse().ok()?;
    let hour: u64 = s.get(11..13)?.parse().ok()?;
    let min: u64 = s.get(14..16)?.parse().ok()?;
    let sec: u64 = s.get(17..19)?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }

    let mut millis = 0u64;
    if b.len() > 20 && b[19] == b'.' {
        let frac: String = s[20..].chars().take_while(|c| c.is_ascii_digit()).collect();
        if !frac.is_empty() {
            let mut n: u64 = frac.parse().ok()?;
            for _ in frac.len()..3 {
                n *= 10;
            }
            millis = n;
        }
    }

    let days = days_from_civil(year, month, day);
    if days < 0 {
        return None;
    }
    let secs = days as u64 * 86_400 + hour * 3_600 + min * 60 + sec;
    Some(secs * 1_000 + millis)
}

/// Howard Hinnant's days-from-civil. Epoch-relative, no leap-second table.
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = month as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Milliseconds since the log line was written, if it can be dated.
pub fn age_ms(line: &Line) -> Option<u64> {
    line.at_ms.map(|at| now_ms().saturating_sub(at))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const LIMIT_LINE: &str = concat!(
        "timestamp=2026-12-04T20:04:49.235Z level=ERROR run=0be4a993 ",
        "message=\"Failed to drain Session\" cause=\"AI.Error: Free usage limit ",
        "reached. Free models work in OpenCode (https://opencode.ai); subscribe ",
        "to OpenCode Go to keep going: https://opencode.ai/go\" sessionID=",
        "ses_dbeac9723ffeDNCOkpJPYWaq5U"
    );

    #[test]
    fn extracts_session_id() {
        let line = r#"INFO session=ses_03f2a1b9c4d8e7f6 request"#;
        assert_eq!(
            extract_session(line).as_deref(),
            Some("ses_03f2a1b9c4d8e7f6")
        );
        assert_eq!(extract_session("ses_short"), None);
        assert_eq!(extract_session("nothing here"), None);
    }

    #[test]
    fn limit_line_carries_both_signal_and_session() {
        let l = classify(LIMIT_LINE.to_string());
        assert_eq!(l.signal, Signal::FreeLimit);
        assert_eq!(
            l.session.as_deref(),
            Some("ses_dbeac9723ffeDNCOkpJPYWaq5U"),
            "the limit line is the only line naming the session"
        );
    }

    #[test]
    fn detects_the_live_wording() {
        // "Free usage limit reached" does not contain "free limit".
        assert!(!LIMIT_LINE.to_ascii_lowercase().contains("free limit"));
        let l = classify(LIMIT_LINE.to_string());
        assert_eq!(l.signal, Signal::FreeLimit);

        let l = classify("ERROR provider.free-limit reached".into());
        assert_eq!(l.signal, Signal::FreeLimit);
        let l = classify("quota exceeded for this account".into());
        assert_eq!(l.signal, Signal::FreeLimit);
        let l = classify("INFO hello".into());
        assert_eq!(l.signal, Signal::Other);
    }

    #[test]
    fn classifies_the_real_opencode_quota_error() {
        // Copied from opencode.log. The message wraps the web request error as
        // an embedded cause, so the whole thing arrives as one physical line.
        let line = r#"timestamp=2026-12-05T12:07:05.653Z level=ERROR run=b7dd2cc3 message="Failed to drain Session" cause="AI.Error: Free usage limit reached. Free models work in OpenCode (https://opencode.ai); subscribe to OpenCode Go to keep going: https://opencode.ai/go\n  [cause]: AI.Error.QuotaExceeded: Free usage limit reached." role=server sessionID=ses_dba763812ffe8s9ePEUFYOK3vp"#;
        assert_eq!(classify(line.into()).signal, Signal::FreeLimit);
    }

    #[test]
    fn parses_the_log_timestamp() {
        // 2026-12-04T20:04:49.235Z
        assert_eq!(parse_timestamp_ms(LIMIT_LINE), Some(1_796_414_689_235));
        assert_eq!(parse_timestamp_ms("no stamp here"), None);
        assert_eq!(parse_timestamp_ms("timestamp=nonsense"), None);
    }

    #[test]
    fn finds_a_fresh_stuck_session() {
        let dir = std::env::temp_dir().join(format!("hoppr-stuck-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("opencode.log");

        std::fs::write(&path, format!("{LIMIT_LINE}\n")).unwrap();
        let at = parse_timestamp_ms(LIMIT_LINE).unwrap();

        let fresh = find_stuck(&path, 64 * 1024, at + 60_000);
        assert_eq!(
            fresh.map(|s| s.session).as_deref(),
            Some("ses_dbeac9723ffeDNCOkpJPYWaq5U")
        );

        // Three hours later the same line is history, not a wall.
        assert!(find_stuck(&path, 64 * 1024, at + 3 * 3_600_000).is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_only_new_bytes() {
        let dir = std::env::temp_dir().join("hoppr-tail-test");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("log.txt");
        std::fs::write(&path, "line one\n").unwrap();

        let mut t = Tailer::new(&path);
        let first = t.poll().unwrap();
        assert_eq!(first.len(), 1);

        let second = t.poll().unwrap();
        assert!(second.is_empty());

        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        writeln!(f, "line two").unwrap();
        let third = t.poll().unwrap();
        assert_eq!(third.len(), 1);
        assert_eq!(third[0].text, "line two");
    }
}
