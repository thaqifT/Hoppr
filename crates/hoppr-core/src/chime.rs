//! Two sounds, because there are two moments worth hearing.
//!
//! The window is usually behind the editor, so the only evidence that Hoppr
//! noticed anything is the counter moving. A limit discovered with no sound is
//! indistinguishable from a watcher that died, and a hop that worked is
//! indistinguishable from one that did not - the same complaint both times.
//!
//! No audio crate: the tone is generated once into a small WAV and handed to
//! the platform's own player. That keeps the build free of an audio stack, and
//! it means the sound works the same way on a machine that has never installed
//! anything extra.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::paths;

/// Which moment this is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chime {
    /// OpenCode said "free limit reached".
    Limit,
    /// A new address was proved and a session was resumed onto it.
    Hop,
}

impl Chime {
    fn file(self) -> &'static str {
        match self {
            Chime::Limit => "limit.wav",
            Chime::Hop => "hop.wav",
        }
    }

    /// `(frequency, milliseconds)` pairs. Down for a closed door, up for an
    /// open one - the shape carries the meaning, so it reads without looking.
    fn notes(self) -> &'static [(f32, u32)] {
        match self {
            Chime::Limit => &[(659.25, 130), (0.0, 40), (440.00, 200)],
            Chime::Hop => &[(440.00, 110), (554.37, 110), (659.25, 190)],
        }
    }
}

/// Play `kind` without blocking the caller.
///
/// Best effort by design: a machine with no player is not a failure worth a
/// log line the user will never read. Returns whether a player was spawned.
pub fn play(kind: Chime) -> bool {
    let Some(wav) = wav_path(kind) else {
        // The tone file could not be written - a read-only data dir, or a
        // path the platform refuses. Silence with no line here is the worst
        // possible answer, because the user has been told a sound exists.
        tracing::warn!(kind = ?kind, "chime: no wav to play");
        return false;
    };
    let played = spawn_player(&wav);
    if played {
        tracing::info!(kind = ?kind, wav = %wav.display(), "chime played");
    } else {
        tracing::warn!(
            kind = ?kind,
            wav = %wav.display(),
            "chime: generated, but no player could be spawned"
        );
    }
    played
}

/// Wav beside the rest of Hoppr's state, generated on first use.
fn wav_path(kind: Chime) -> Option<PathBuf> {
    static READY: OnceLock<()> = OnceLock::new();
    static DIR: OnceLock<PathBuf> = OnceLock::new();

    let dir = DIR.get_or_init(|| paths::data_dir().join("sounds"));
    if READY.get().is_none() {
        let _ = std::fs::create_dir_all(dir);
        for k in [Chime::Limit, Chime::Hop] {
            let path = dir.join(k.file());
            // Regenerated only when missing: the tone never changes, and a
            // half-written file from a killed process would otherwise stick.
            if !path.is_file() {
                let _ = std::fs::write(&path, wav_bytes(k.notes()));
            }
        }
        let _ = READY.set(());
    }

    let path = dir.join(kind.file());
    path.is_file().then_some(path)
}

fn spawn_player(wav: &Path) -> bool {
    let mut cmd = if cfg!(target_os = "macos") {
        // Ships with macOS; no install, no permission prompt.
        let mut c = std::process::Command::new("afplay");
        c.arg("-v").arg("0.7").arg(wav);
        c
    } else if cfg!(windows) {
        // PowerShell is present on every supported Windows; `SoundPlayer`
        // plays a WAV and returns at once when `Play()` is used.
        let mut c = std::process::Command::new("powershell");
        c.args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
        ])
        .arg(format!(
            "(New-Object Media.SoundPlayer '{}').Play()",
            wav.display()
        ));
        c
    } else {
        // `paplay` (PulseAudio/PipeWire) then `aplay` (ALSA). Headless boxes
        // have neither and get silence, which is correct.
        let mut c = std::process::Command::new("paplay");
        c.arg(wav);
        c
    };

    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    paths::hide_console(&mut cmd);

    match cmd.spawn() {
        Ok(mut child) => {
            // Reaped in the background so no zombie accumulates over a night
            // of hops.
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            true
        }
        Err(_) if !cfg!(target_os = "macos") && !cfg!(windows) => {
            let mut fallback = std::process::Command::new("aplay");
            fallback
                .arg(wav)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            fallback.spawn().is_ok()
        }
        Err(_) => false,
    }
}

/// 44.1 kHz, 16-bit, mono PCM. A soft attack and decay per note so it sounds
/// like a chime and not a square-wave beep.
fn wav_bytes(notes: &[(f32, u32)]) -> Vec<u8> {
    const RATE: u32 = 44_100;
    const AMP: f32 = 0.22;

    let mut samples: Vec<i16> = Vec::new();
    for &(hz, ms) in notes {
        let count = (RATE as u64 * ms as u64 / 1000) as usize;
        for i in 0..count {
            if hz <= 0.0 {
                samples.push(0);
                continue;
            }
            let t = i as f32 / RATE as f32;
            let left = count.saturating_sub(i) as f32 / count.max(1) as f32;
            let attack = (i as f32 / (RATE as f32 * 0.008)).min(1.0);
            let env = attack * left * left;
            let s = (2.0 * std::f32::consts::PI * hz * t).sin() * env * AMP;
            samples.push((s * i16::MAX as f32) as i16);
        }
    }

    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // fmt chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes()); // byte rate
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_header_describes_the_body() {
        let body = wav_bytes(Chime::Hop.notes());
        assert_eq!(&body[0..4], b"RIFF");
        assert_eq!(&body[8..12], b"WAVE");
        assert_eq!(&body[36..40], b"data");

        let riff_len = u32::from_le_bytes(body[4..8].try_into().unwrap()) as usize;
        assert_eq!(riff_len, body.len() - 8, "RIFF length must cover the file");

        let data_len = u32::from_le_bytes(body[40..44].try_into().unwrap()) as usize;
        assert_eq!(
            data_len,
            body.len() - 44,
            "data length must cover the samples"
        );
    }

    #[test]
    fn notes_have_the_expected_length() {
        // 110 + 110 + 190 ms at 44.1 kHz, two bytes per sample.
        let body = wav_bytes(Chime::Hop.notes());
        let data_len = u32::from_le_bytes(body[40..44].try_into().unwrap()) as usize;
        let expected = ((44_100 * 410) / 1000) * 2;
        assert_eq!(data_len, expected);
    }

    #[test]
    fn silence_is_written_for_gaps() {
        // The 40 ms rest in the limit tone must be zeroes, not tone.
        let body = wav_bytes(Chime::Limit.notes());
        let gap_start = 44 + 130 * 44_100 / 1000 * 2;
        let gap = &body[gap_start..gap_start + 40];
        assert!(gap.iter().all(|b| *b == 0), "gap must be silent");
    }
}
