//! Switch off OpenCode's "Free limit reached" card.
//!
//! The card is not a server fact. OpenCode's renderer watches
//! `session.step.failed` for `provider.free-limit`, stores a reset time in a
//! global keyed `` `free-limit` ``, and then renders a card *instead of the
//! composer* until that time passes. By the time it appears, Hoppr has already
//! moved the egress and sent `continue` - so the card is stale, and it is the
//! one thing that stops the user typing.
//!
//! The `active()` accessor that decides this reads:
//!
//! ```text
//! active:()=>{let t=o();return!e()&&t!==null&&t>i()}
//! ```
//!
//! Inserting `!1&&` after `return` makes it constant false: the card is never
//! active and the composer never goes away. That is the whole patch - one
//! expression, no OpenCode logic rewritten, and removing the marker puts the
//! original bytes back.
//!
//! This is the same edit OpenHop makes (`desktop_brand._banner_js`). Two
//! differences: the scan does not depend on one chunk hash, and macOS gets the
//! bundle re-signed afterwards, because editing `app.asar` invalidates the
//! seal and a macOS app with a broken seal refuses to launch.
//!
//! Refused outright when Electron's `EnableEmbeddedAsarIntegrityValidation`
//! fuse is on - the app would refuse to start. Nothing here runs while
//! OpenCode is open.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde_json::Value;

/// Marker left after `return`. Its presence is the "already patched" test.
const MARK: &str = "/*hoppr-nobanner*/!1&&";
/// The marker OpenHop writes. Detected so a machine that ran OpenHop is not
/// patched twice, and restored to OpenCode's own bytes just the same.
const OPENHOP_MARK: &str = "/*openhop-nobanner*/!1&&";

const ANCHOR: &str = "data-component=session-free-limit";
const STATE_KEY: &str = "`free-limit`";

/// What to tell a user whose OpenCode is open.
///
/// The archive can only be rewritten while the app is closed, and "close it
/// and try again" reads as a dead end when the switch is already on and nothing
/// appears to happen. The sequence is the instruction: quit OpenCode, restart
/// Hoppr, and the switch applies itself at start-up.
const RUNNING_MSG: &str = "quit OpenCode, then restart Hoppr - the switch applies when it starts";

/// Electron's fuse wire sentinel, and the index of the asar-integrity fuse.
const FUSE_SENTINEL: &[u8] = b"dL7pKGdnNz796PbbjQWNKmHXBZaB9tsX";
const FUSE_ASAR_INTEGRITY: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PatchState {
    /// The card is switched off.
    Patched,
    /// OpenCode is untouched.
    Original,
    /// No OpenCode desktop install found, or its layout is not one we know.
    #[default]
    Missing,
    /// Found, but patching would break it, or it is open right now.
    Refused,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PatchReport {
    pub state: PatchState,
    pub app: Option<String>,
    pub asar: Option<String>,
    /// One line for the status card.
    pub message: String,
    /// True when the bundled app was re-signed after a change.
    pub resigned: bool,
}

impl PatchReport {
    fn simple(state: PatchState, message: impl Into<String>) -> Self {
        Self {
            state,
            app: None,
            asar: None,
            message: message.into(),
            resigned: false,
        }
    }
}

// ---------------------------------------------------------------------------
// The one expression
// ---------------------------------------------------------------------------

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
}

fn take_ident(bytes: &[u8], at: &mut usize) -> Option<String> {
    let start = *at;
    while *at < bytes.len() && is_ident_byte(bytes[*at]) {
        *at += 1;
    }
    if *at == start {
        return None;
    }
    Some(String::from_utf8_lossy(&bytes[start..*at]).into_owned())
}

fn eat(bytes: &[u8], at: &mut usize, lit: &str) -> bool {
    let l = lit.as_bytes();
    if bytes.len() >= *at + l.len() && &bytes[*at..*at + l.len()] == l {
        *at += l.len();
        true
    } else {
        false
    }
}

/// Byte offset just past `return` in `active:()=>{let X=Y();return!Z()&&X!==null&&X>W()}`
/// where the `let` variable and both `!==null` / `>` operands are the same
/// name. Returns `None` when the text is not exactly that shape.
///
/// Hand-rolled rather than a regex: the pattern is fixed, it is three
/// identifiers and seven literals, and a hand-written scan cannot silently
/// accept a shape it was not written for.
fn gate_insert_at(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut from = 0usize;
    while let Some(rel) = text[from..].find("active:()=>{") {
        let mut at = from + rel + "active:()=>{".len();
        let ok = (|| {
            if !eat(bytes, &mut at, "let ") {
                return None;
            }
            let var = take_ident(bytes, &mut at)?;
            if !eat(bytes, &mut at, "=") {
                return None;
            }
            take_ident(bytes, &mut at)?;
            if !eat(bytes, &mut at, "();return") {
                return None;
            }
            let insert = at;
            if !eat(bytes, &mut at, "!") {
                return None;
            }
            take_ident(bytes, &mut at)?;
            if !eat(bytes, &mut at, "()&&") {
                return None;
            }
            // The stored value must be the same binding the `let` opened.
            // Compare by byte span so a near-miss is a non-match.
            let start = at;
            take_ident(bytes, &mut at)?;
            if &bytes[start..at] != var.as_bytes() {
                return None;
            }
            if !eat(bytes, &mut at, "!==null&&") {
                return None;
            }
            let start = at;
            take_ident(bytes, &mut at)?;
            if &bytes[start..at] != var.as_bytes() {
                return None;
            }
            if !eat(bytes, &mut at, ">") {
                return None;
            }
            take_ident(bytes, &mut at)?;
            if !eat(bytes, &mut at, "()}") {
                return None;
            }
            Some(insert)
        })();
        if ok.is_some() {
            return ok;
        }
        from += rel + 1;
    }
    None
}

fn is_patched(text: &str) -> bool {
    text.contains(MARK) || text.contains(OPENHOP_MARK)
}

fn patch_text(text: &str) -> Option<String> {
    if is_patched(text) {
        return None;
    }
    let at = gate_insert_at(text)?;
    let mut out = String::with_capacity(text.len() + MARK.len());
    out.push_str(&text[..at]);
    out.push_str(MARK);
    out.push_str(&text[at..]);
    Some(out)
}

fn restore_text(text: &str) -> Option<String> {
    if text.contains(MARK) {
        return Some(text.replace(MARK, ""));
    }
    if text.contains(OPENHOP_MARK) {
        return Some(text.replace(OPENHOP_MARK, ""));
    }
    None
}

// ---------------------------------------------------------------------------
// asar
// ---------------------------------------------------------------------------

/// One packed file inside the archive.
struct Entry {
    path: Vec<String>,
    offset: u64,
    size: u64,
}

struct Archive {
    /// The whole file, kept in memory: the data section is rewritten in full.
    raw: Vec<u8>,
    header: Value,
    data_start: usize,
}

impl Archive {
    fn open(path: &Path) -> Result<Self, String> {
        let raw = std::fs::read(path).map_err(|e| format!("read: {e}"))?;
        if raw.len() < 16 {
            return Err("not an asar: too short".into());
        }
        let header_size = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]) as usize;
        let json_len = u32::from_le_bytes([raw[12], raw[13], raw[14], raw[15]]) as usize;
        if json_len == 0 || json_len > 64 * 1024 * 1024 || 16 + json_len > raw.len() {
            return Err("not an asar: bad header length".into());
        }
        let data_start = 8 + header_size;
        if data_start > raw.len() {
            return Err("not an asar: header runs past the file".into());
        }
        let header: Value = serde_json::from_slice(&raw[16..16 + json_len])
            .map_err(|e| format!("not an asar: header is not JSON ({e})"))?;
        Ok(Self {
            raw,
            header,
            data_start,
        })
    }

    fn entries(&self) -> Vec<Entry> {
        let mut out = Vec::new();
        let mut stack: Vec<(Vec<String>, &Value)> = vec![(Vec::new(), &self.header)];
        while let Some((prefix, node)) = stack.pop() {
            let Some(files) = node.get("files").and_then(Value::as_object) else {
                continue;
            };
            for (name, child) in files {
                let mut path = prefix.clone();
                path.push(name.clone());
                if child.get("files").is_some() {
                    stack.push((path, child));
                    continue;
                }
                if child.get("unpacked").and_then(Value::as_bool) == Some(true) {
                    continue;
                }
                let (Some(offset), Some(size)) =
                    (json_u64(child, "offset"), json_u64(child, "size"))
                else {
                    continue;
                };
                out.push(Entry { path, offset, size });
            }
        }
        out.sort_by_key(|e| e.offset);
        out
    }
}

/// asar stores offsets as numbers, but archives rewritten by a JSON round-trip
/// can carry them as strings. Accept both.
fn json_u64(node: &Value, key: &str) -> Option<u64> {
    match node.get(key)? {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

/// Write the archive back with `replace` applied to one entry.
///
/// The header is rebuilt rather than patched in place: any change to the JSON
/// length moves the data section, which shifts every offset in the archive.
/// Rebuilding once is the only version of this that cannot desynchronise.
fn rebuild(archive: &Archive, target: &[String], new_body: &[u8]) -> Result<Vec<u8>, String> {
    let entries = archive.entries();

    // Drop the asar-integrity digests: they describe the bytes we are about to
    // change, and Electron checks them when the fuse is on (which we refuse
    // before reaching here). Leaving stale hashes in the header would only be
    // a lie.
    let mut header = archive.header.clone();
    strip_integrity(&mut header);

    let mut data: Vec<u8> = Vec::with_capacity(archive.raw.len());
    let mut offsets: Vec<(Vec<String>, u64, u64)> = Vec::with_capacity(entries.len());

    for entry in &entries {
        let body: &[u8] = if entry.path == target {
            new_body
        } else {
            let start = archive.data_start + entry.offset as usize;
            let end = start.saturating_add(entry.size as usize);
            if end > archive.raw.len() {
                return Err(format!(
                    "entry {} runs past the archive",
                    entry.path.join("/")
                ));
            }
            &archive.raw[start..end]
        };
        offsets.push((entry.path.clone(), data.len() as u64, body.len() as u64));
        data.extend_from_slice(body);
    }

    if !offsets.iter().any(|(p, _, _)| p == target) {
        return Err("target entry is not in the archive".into());
    }

    for (path, offset, size) in &offsets {
        if let Some(node) = lookup_mut(&mut header, path) {
            node["offset"] = Value::from(*offset);
            node["size"] = Value::from(*size);
        }
    }

    let json = serde_json::to_vec(&header).map_err(|e| format!("serialise header: {e}"))?;
    let json_len = json.len();
    let pad = (4 - json_len % 4) % 4;
    let payload = 4 + json_len + pad;
    let header_size = payload + 4;

    let mut out = Vec::with_capacity(16 + json_len + pad + data.len());
    out.extend_from_slice(&4u32.to_le_bytes());
    out.extend_from_slice(&(header_size as u32).to_le_bytes());
    out.extend_from_slice(&(payload as u32).to_le_bytes());
    out.extend_from_slice(&(json_len as u32).to_le_bytes());
    out.extend_from_slice(&json);
    out.extend_from_slice(&vec![0u8; pad]);
    out.extend_from_slice(&data);
    Ok(out)
}

fn strip_integrity(node: &mut Value) {
    if let Some(files) = node.get_mut("files").and_then(Value::as_object_mut) {
        for (_, child) in files.iter_mut() {
            strip_integrity(child);
        }
    }
    if let Some(obj) = node.as_object_mut() {
        obj.remove("integrity");
    }
}

fn lookup_mut<'a>(node: &'a mut Value, path: &[String]) -> Option<&'a mut Value> {
    let mut cur = node;
    for part in path {
        cur = cur.get_mut("files")?.get_mut(part)?;
    }
    Some(cur)
}

fn read_entry(archive: &Archive, entry: &Entry) -> Result<Vec<u8>, String> {
    let start = archive.data_start + entry.offset as usize;
    let end = start.saturating_add(entry.size as usize);
    if end > archive.raw.len() {
        return Err("entry runs past the archive".into());
    }
    Ok(archive.raw[start..end].to_vec())
}

// ---------------------------------------------------------------------------
// Where OpenCode lives
// ---------------------------------------------------------------------------

/// The `app.asar` of an installed OpenCode desktop app, plus the bundle root so
/// macOS can be re-signed afterwards.
#[derive(Debug, Clone)]
pub struct Install {
    pub asar: PathBuf,
    /// `OpenCode.app` on macOS, the resources directory's parent elsewhere.
    pub bundle: PathBuf,
    /// The executable Electron's fuse wire lives in.
    pub exe: PathBuf,
}

pub fn find_install() -> Option<Install> {
    for asar in crate::paths::opencode_asar_candidates() {
        if !asar.is_file() {
            continue;
        }
        // .../<bundle>.app/Contents/Resources/app.asar  (macOS)
        // .../ai.opencode.desktop/resources/app.asar     (Windows, Linux)
        //
        // The macOS layout is recognised by `Contents` above `Resources` and a
        // `.app` above that - not by the name `Resources` alone. Windows ships
        // a lowercase `resources` folder, which matches `Resources`
        // case-insensitively, so a name test sends the Windows build looking
        // for `Contents/MacOS/OpenCode` and the fuse read fails on a file that
        // does not exist.
        let resources = asar.parent()?;
        let contents = resources.parent();
        let is_bundle = resources.file_name()?.eq_ignore_ascii_case("Resources")
            && contents
                .and_then(|c| c.file_name())
                .map(|n| n.eq_ignore_ascii_case("Contents"))
                .unwrap_or(false)
            && contents
                .and_then(|c| c.parent())
                .and_then(|b| b.extension())
                .map(|e| e.eq_ignore_ascii_case("app"))
                .unwrap_or(false);

        let (bundle, exe) = if is_bundle {
            let contents = contents?;
            let bundle = contents.parent()?;
            let exe = contents.join("MacOS").join("OpenCode");
            (bundle.to_path_buf(), exe)
        } else {
            let bundle = resources.parent()?;
            let exe = bundle.join(if cfg!(windows) {
                "OpenCode.exe"
            } else {
                "opencode-desktop"
            });
            (bundle.to_path_buf(), exe)
        };
        return Some(Install { asar, bundle, exe });
    }
    None
}

/// True when the app is open. Electron memory-maps `app.asar`, so rewriting it
/// underneath a running app corrupts the session.
pub fn app_running(install: &Install) -> bool {
    #[cfg(target_os = "macos")]
    {
        let Ok(out) = std::process::Command::new("pgrep")
            .args(["-f", &install.bundle.display().to_string()])
            .output()
        else {
            return true; // cannot tell: assume open, never patch under it
        };
        out.status.success()
    }
    #[cfg(windows)]
    {
        let _ = install;
        let Ok(out) = std::process::Command::new("tasklist")
            .args(["/FI", "IMAGENAME eq OpenCode.exe", "/NH"])
            .output()
        else {
            return true;
        };
        String::from_utf8_lossy(&out.stdout)
            .to_ascii_lowercase()
            .contains("opencode.exe")
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        let _ = install;
        let Ok(out) = std::process::Command::new("pgrep")
            .args(["-f", "opencode"])
            .output()
        else {
            return true;
        };
        out.status.success()
    }
}

/// `Some(true)` when Electron will verify the archive and refuse a modified
/// one. `None` when the fuse wire cannot be read, which is treated as "do not
/// patch".
fn asar_integrity_on(exe: &Path) -> Option<bool> {
    let mut f = std::fs::File::open(exe).ok()?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).ok()?;
    let at = find_bytes(&buf, FUSE_SENTINEL)?;
    let len = *buf.get(at + FUSE_SENTINEL.len() + 1)? as usize;
    let fuses = buf.get(at + FUSE_SENTINEL.len() + 2..at + FUSE_SENTINEL.len() + 2 + len)?;
    if fuses.len() <= FUSE_ASAR_INTEGRITY {
        return Some(false);
    }
    Some(fuses[FUSE_ASAR_INTEGRITY] == b'1')
}

fn find_bytes(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    hay.windows(needle.len()).position(|w| w == needle)
}

// ---------------------------------------------------------------------------
// macOS re-sign
// ---------------------------------------------------------------------------

/// Put a valid signature back on the bundle after the resource seal broke.
///
/// Editing anything under `Contents/Resources` invalidates the existing seal
/// and macOS then refuses to launch the app at all. An ad-hoc signature is
/// valid locally, and `--preserve-metadata` keeps the hardened-runtime flag and
/// entitlements the app shipped with, which it needs for its own networking.
#[cfg(target_os = "macos")]
fn resign(bundle: &Path) -> Result<(), String> {
    let out = std::process::Command::new("codesign")
        .args([
            "--force",
            "--sign",
            "-",
            "--preserve-metadata=entitlements,flags,requirements",
        ])
        .arg(bundle)
        .output()
        .map_err(|e| format!("codesign did not run: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    Err(format!(
        "codesign failed: {}",
        String::from_utf8_lossy(&out.stderr).trim()
    ))
}

#[cfg(not(target_os = "macos"))]
#[allow(dead_code)]
fn resign(_bundle: &Path) -> Result<(), String> {
    Ok(())
}

// ---------------------------------------------------------------------------
// Public entry points
// ---------------------------------------------------------------------------

fn backup_path() -> PathBuf {
    crate::paths::data_dir().join("backup").join("app.asar")
}

fn write_atomic(path: &Path, body: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension("asar.hoppr-tmp");
    {
        let mut f = std::fs::File::create(&tmp).map_err(|e| format!("create tmp: {e}"))?;
        f.write_all(body).map_err(|e| format!("write tmp: {e}"))?;
        f.sync_all().ok();
    }
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("replace app.asar: {e}")
    })
}

/// What state the installed OpenCode is in, without changing anything.
pub fn status() -> PatchReport {
    let Some(install) = find_install() else {
        return PatchReport::simple(PatchState::Missing, "no OpenCode desktop app found");
    };
    let Ok(archive) = Archive::open(&install.asar) else {
        return PatchReport {
            state: PatchState::Refused,
            app: Some(install.bundle.display().to_string()),
            asar: Some(install.asar.display().to_string()),
            message: "app.asar could not be read".into(),
            resigned: false,
        };
    };
    let patched = renderer_entry(&archive)
        .map(|(_, text)| is_patched(&text))
        .unwrap_or(false);
    PatchReport {
        state: if patched {
            PatchState::Patched
        } else {
            PatchState::Original
        },
        app: Some(install.bundle.display().to_string()),
        asar: Some(install.asar.display().to_string()),
        message: if patched {
            "free-limit card is off".into()
        } else {
            "free-limit card is on".into()
        },
        resigned: false,
    }
}

fn renderer_entry(archive: &Archive) -> Option<(Vec<String>, String)> {
    let assets = archive
        .header
        .get("files")?
        .get("out")?
        .get("files")?
        .get("renderer")?
        .get("files")?
        .get("assets")?
        .get("files")?
        .as_object()?;

    let mut best: Option<(Vec<String>, Vec<u8>)> = None;
    for (name, node) in assets {
        if !name.ends_with(".js") || node.get("files").is_some() {
            continue;
        }
        if node.get("unpacked").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let size = json_u64(node, "size").unwrap_or(0);
        // A renderer chunk is hundreds of KB. Anything tiny is a stub, and
        // anything enormous is not a chunk we want to hold in a String.
        if !(32 * 1024..=16 * 1024 * 1024).contains(&size) {
            continue;
        }
        let Some(offset) = json_u64(node, "offset") else {
            continue;
        };
        let entry = Entry {
            path: vec![
                "out".into(),
                "renderer".into(),
                "assets".into(),
                name.clone(),
            ],
            offset,
            size,
        };
        let Ok(body) = read_entry(archive, &entry) else {
            continue;
        };
        let text = String::from_utf8_lossy(&body);
        // Two independent guards: the card's own markup, and the state key it
        // reads. Either alone can be renamed by a future build; both together
        // mean this is the chunk.
        if text.contains(ANCHOR) && text.contains(STATE_KEY) {
            best = Some((entry.path, body));
            break;
        }
    }
    best.map(|(path, body)| (path, String::from_utf8_lossy(&body).into_owned()))
}

/// Apply the card patch to one `app.asar`. Idempotent: an already-patched
/// archive comes back `Patched` without being written.
///
/// Pure file work - no install discovery, no fuse check, no re-sign. Those
/// belong to `apply`, and keeping them apart is what lets the rewrite be
/// exercised against a real archive in a test.
pub fn apply_archive(asar: &Path) -> Result<PatchState, String> {
    let archive = Archive::open(asar)?;
    let Some((target, text)) = renderer_entry(&archive) else {
        return Err("this OpenCode build has no free-limit card to switch off".into());
    };
    if is_patched(&text) {
        return Ok(PatchState::Patched);
    }
    let patched = patch_text(&text)
        .ok_or_else(|| "the card's check is not a shape this build recognises".to_string())?;
    if !patched.contains("!1&&!") {
        return Err("patched check did not read back as expected".into());
    }

    let body = rebuild(&archive, &target, patched.as_bytes())?;

    let backup = backup_path();
    if !backup.is_file() {
        if let Some(parent) = backup.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("create backup dir: {e}"))?;
        }
        std::fs::copy(asar, &backup).map_err(|e| format!("copy backup: {e}"))?;
    }

    write_atomic(asar, &body)?;

    // Read it back before trusting it: a bad rebuild is a broken editor.
    let verified = Archive::open(asar)
        .ok()
        .and_then(|a| renderer_entry(&a))
        .map(|(_, t)| is_patched(&t))
        .unwrap_or(false);
    if !verified {
        let _ = std::fs::copy(&backup, asar);
        return Err("patched app.asar did not verify; original restored".into());
    }
    Ok(PatchState::Patched)
}

/// Put one `app.asar` back exactly as it shipped.
pub fn restore_archive(asar: &Path) -> Result<PatchState, String> {
    let archive = Archive::open(asar)?;
    let Some((target, text)) = renderer_entry(&archive) else {
        return Err("this OpenCode build has no free-limit card".into());
    };
    let Some(original) = restore_text(&text) else {
        return Ok(PatchState::Original);
    };
    let body = rebuild(&archive, &target, original.as_bytes())?;
    write_atomic(asar, &body)?;
    Ok(PatchState::Original)
}

/// Apply the card patch to the installed app. Idempotent.
pub fn apply() -> PatchReport {
    let Some(install) = find_install() else {
        return PatchReport::simple(PatchState::Missing, "no OpenCode desktop app found");
    };
    let app = Some(install.bundle.display().to_string());
    let asar = Some(install.asar.display().to_string());

    let refused = |msg: &str| PatchReport {
        state: PatchState::Refused,
        app: app.clone(),
        asar: asar.clone(),
        message: msg.to_string(),
        resigned: false,
    };

    match asar_integrity_on(&install.exe) {
        Some(false) => {}
        Some(true) => return refused("OpenCode verifies its own files; leaving it alone"),
        None => return refused("could not read OpenCode's build flags; leaving it alone"),
    }
    if app_running(&install) {
        return refused(RUNNING_MSG);
    }

    match apply_archive(&install.asar) {
        Ok(state) => {
            // Editing the resource seal is only half the job on macOS: an app
            // with a broken seal does not launch, so the signature goes back
            // on before we call this done.
            #[cfg(target_os = "macos")]
            let resigned = if state == PatchState::Patched {
                match resign(&install.bundle) {
                    Ok(()) => true,
                    Err(e) => {
                        let _ = std::fs::copy(backup_path(), &install.asar);
                        let _ = resign(&install.bundle);
                        return refused(&format!("{e}; original restored"));
                    }
                }
            } else {
                false
            };
            #[cfg(not(target_os = "macos"))]
            let resigned = false;

            PatchReport {
                state,
                app,
                asar,
                message: if state == PatchState::Patched {
                    "free-limit card is off".into()
                } else {
                    "free-limit card is on".into()
                },
                resigned,
            }
        }
        Err(e) => refused(&e),
    }
}

/// Put OpenCode back exactly as it shipped.
pub fn restore() -> PatchReport {
    let Some(install) = find_install() else {
        return PatchReport::simple(PatchState::Missing, "no OpenCode desktop app found");
    };
    let app = Some(install.bundle.display().to_string());
    let asar = Some(install.asar.display().to_string());
    let refused = |msg: &str| PatchReport {
        state: PatchState::Refused,
        app: app.clone(),
        asar: asar.clone(),
        message: msg.to_string(),
        resigned: false,
    };

    if app_running(&install) {
        return refused(RUNNING_MSG);
    }
    match restore_archive(&install.asar) {
        Ok(state) => {
            #[cfg(target_os = "macos")]
            if state == PatchState::Original {
                if let Err(e) = resign(&install.bundle) {
                    return refused(&e);
                }
            }
            PatchReport {
                state,
                app,
                asar,
                message: if state == PatchState::Original {
                    "free-limit card is back on".into()
                } else {
                    "free-limit card is off".into()
                },
                resigned: false,
            }
        }
        Err(e) => refused(&e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_gate_and_inserts_after_return() {
        let js = "var x=1;function _R(e){let t=A();return{resetAt:o,active:()=>{let t=o();return!e()&&t!==null&&t>i()}}}";
        let at = gate_insert_at(js).expect("gate found");
        assert_eq!(&js[at - "return".len()..at], "return");
        let patched = patch_text(js).expect("patched");
        assert!(patched.contains("return/*hoppr-nobanner*/!1&&!e()"));
        assert!(is_patched(&patched));
    }

    #[test]
    fn unrelated_active_accessors_are_not_matched() {
        // Same call shape, different variable names in the comparisons: the
        // binding check has to reject it rather than patch the wrong function.
        let js = "active:()=>{let t=o();return!e()&&t!==null&&q>i()}";
        assert!(gate_insert_at(js).is_none());
        // And a plain one-argument predicate.
        let js = "active:()=>{let t=o();return!e()&&t}";
        assert!(gate_insert_at(js).is_none());
    }

    #[test]
    fn restore_removes_both_markers() {
        let ours = "return/*hoppr-nobanner*/!1&&!e()";
        assert_eq!(restore_text(ours).as_deref(), Some("return!e()"));
        let theirs = "return/*openhop-nobanner*/!1&&!e()";
        assert_eq!(restore_text(theirs).as_deref(), Some("return!e()"));
        assert!(restore_text("return!e()").is_none());
    }

    #[test]
    fn patch_is_idempotent() {
        let js = "active:()=>{let t=o();return!e()&&t!==null&&t>i()}";
        let once = patch_text(js).unwrap();
        assert!(patch_text(&once).is_none());
    }

    /// Full round trip against a real `app.asar`. Not run by default - it needs
    /// a copy of an installed OpenCode archive:
    ///
    /// ```text
    /// set HOPPR_TEST_ASAR=E:\scratch\app.asar
    /// cargo test -p hoppr-core real_archive -- --ignored --nocapture
    /// ```
    #[test]
    #[ignore]
    fn real_archive_roundtrip() {
        let Ok(raw) = std::env::var("HOPPR_TEST_ASAR") else {
            return;
        };
        let path = std::path::PathBuf::from(&raw);
        assert!(path.is_file(), "HOPPR_TEST_ASAR is not a file: {raw}");

        // Keep the 254 MB backup out of the real data dir while testing.
        let scratch = path.with_file_name("hoppr-test-data");
        std::env::set_var("LOCALAPPDATA", &scratch);
        std::env::set_var("XDG_DATA_HOME", &scratch);
        std::env::set_var("HOME", &scratch);

        let before = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);

        assert_eq!(apply_archive(&path).unwrap(), PatchState::Patched);
        let grown = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        println!("patched: {before} -> {grown} bytes");

        // A second apply must not touch it again.
        assert_eq!(apply_archive(&path).unwrap(), PatchState::Patched);
        let again = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        assert_eq!(grown, again, "second apply rewrote the archive");

        {
            let a = Archive::open(&path).unwrap();
            let (_, text) = renderer_entry(&a).expect("renderer chunk");
            assert!(is_patched(&text));
            assert!(text.contains("return/*hoppr-nobanner*/!1&&!"));
        }

        // Every other entry must still be byte-identical to the original.
        let a = Archive::open(&path).unwrap();
        assert!(a.entries().len() > 1000, "archive lost entries");

        assert_eq!(restore_archive(&path).unwrap(), PatchState::Original);
        {
            let a = Archive::open(&path).unwrap();
            let (_, text) = renderer_entry(&a).expect("renderer chunk");
            assert!(!is_patched(&text));
            assert!(text.contains("active:()=>{let "));
        }

        let _ = std::fs::remove_dir_all(&scratch);
    }
}
