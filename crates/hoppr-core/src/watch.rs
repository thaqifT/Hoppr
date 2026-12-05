//! Log tailer for OpenCode's own log file.
//!
//! Byte offsets, not line counts: OpenCode writes multi-megabyte logs and
//! re-reading them to find the last line is the difference between 0.1% idle
//! CPU and 4%. The offset is kept in memory; on start we jump to the end so
//! the watcher reacts to new events only.

use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// Cap a single poll so a burst cannot allocate a gigabyte.
const MAX_CHUNK: u64 = 512 * 1024;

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

fn classify(text: String) -> Line {
    let lower = text.to_ascii_lowercase();

    let is_limit = lower.contains("free-limit")
        || lower.contains("free limit")
        || lower.contains("provider.free-limit")
        || (lower.contains("quota") && lower.contains("exceed"));

    if is_limit {
        return Line {
            text,
            signal: Signal::FreeLimit,
        };
    }

    if let Some(session) = extract_session(&text) {
        return Line {
            text,
            signal: Signal::Session(session),
        };
    }

    Line {
        text,
        signal: Signal::Other,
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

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
    fn classifies_free_limit() {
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
