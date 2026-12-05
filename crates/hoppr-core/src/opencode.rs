//! Wire OpenCode's launcher environment.
//!
//! OpenCode reads `~/.config/opencode/service.json` before it starts its
//! background server, and everything that server spawns inherits that `env`
//! block. Writing three proxy variables there is the entire integration:
//! no shims, no PATH edits, no patching a signed application bundle.
//!
//! The same path is used on macOS, Windows and Linux.

use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use crate::error::{HopprError, Result};
use crate::paths;

/// Files OpenCode has used for service settings across versions. Writing all
/// of the ones that already exist keeps every generation wired.
const SERVICE_FILES: &[&str] = &["service.json", "service-main.json", "service-local.json"];

pub fn config_dir() -> PathBuf {
    if let Some(x) = std::env::var_os("XDG_CONFIG_HOME") {
        let p = PathBuf::from(x).join("opencode");
        if p.is_dir() {
            return p;
        }
    }
    paths::home().join(".config").join("opencode")
}

pub fn service_path() -> PathBuf {
    config_dir().join("service.json")
}

fn backup_dir() -> PathBuf {
    paths::data_dir().join("service-backup")
}

/// Keys OpenCode's HTTP clients honour. Both cases are set because some
/// libraries read only the lowercase spelling.
fn proxy_env(proxy_url: &str) -> Vec<(&'static str, String)> {
    let no_proxy = "127.0.0.1,localhost,::1".to_string();
    vec![
        ("HTTPS_PROXY", proxy_url.to_string()),
        ("HTTP_PROXY", proxy_url.to_string()),
        ("https_proxy", proxy_url.to_string()),
        ("http_proxy", proxy_url.to_string()),
        ("NO_PROXY", no_proxy.clone()),
        ("no_proxy", no_proxy),
    ]
}

fn read_json(path: &Path) -> Value {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

fn write_json(path: &Path, value: &Value) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("hoppr.tmp");
    let text = serde_json::to_string_pretty(value)?;
    {
        use std::io::Write;
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

fn backup_once(path: &Path) -> Result<()> {
    let dir = backup_dir();
    std::fs::create_dir_all(&dir)?;
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| HopprError::Other("service file name is not utf-8".into()))?;
    let dest = dir.join(name);
    if !dest.exists() && path.exists() {
        std::fs::copy(path, &dest)?;
    }
    Ok(())
}

/// Point OpenCode at Hoppr's listener.
pub fn wire(proxy_url: &str) -> Result<Vec<PathBuf>> {
    let dir = config_dir();
    std::fs::create_dir_all(&dir)?;

    let mut touched = Vec::new();
    let mut targets: Vec<PathBuf> = SERVICE_FILES
        .iter()
        .map(|n| dir.join(n))
        .filter(|p| p.exists())
        .collect();

    if targets.is_empty() {
        targets.push(dir.join("service.json"));
    }

    for path in targets {
        backup_once(&path)?;
        let mut root = read_json(&path);
        let obj = root
            .as_object_mut()
            .ok_or_else(|| HopprError::Other("service.json is not an object".into()))?;

        let env = obj
            .entry("env")
            .or_insert_with(|| Value::Object(Map::new()));
        if !env.is_object() {
            *env = Value::Object(Map::new());
        }
        let env_obj = env.as_object_mut().unwrap();
        for (k, v) in proxy_env(proxy_url) {
            env_obj.insert(k.to_string(), Value::String(v));
        }

        write_json(&path, &root)?;
        touched.push(path);
    }

    Ok(touched)
}

/// Ask OpenCode's background server to restart so it re-reads `service.json`.
///
/// Writing the file is not enough when OpenCode was already open: its service
/// process was spawned with the old environment and the desktop reuses it.
/// This is best-effort — an older OpenCode without the `service` command, or
/// no running service, is not a failure worth surfacing.
pub async fn restart_service() -> bool {
    let Some(bin) = paths::find_opencode() else {
        return false;
    };

    let run = tokio::process::Command::new(bin)
        .args(["service", "restart"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();

    matches!(
        tokio::time::timeout(std::time::Duration::from_secs(20), run).await,
        Ok(Ok(status)) if status.success()
    )
}

/// Remove the variables Hoppr wrote, restoring the pre-Hoppr file if we have
/// one. Never deletes a file the user had before.
pub fn unwire() -> Result<Vec<PathBuf>> {
    let dir = config_dir();
    let mut touched = Vec::new();

    for name in SERVICE_FILES {
        let path = dir.join(name);
        if !path.exists() {
            continue;
        }

        let backup = backup_dir().join(name);
        if backup.exists() {
            std::fs::copy(&backup, &path)?;
            touched.push(path);
            continue;
        }

        let mut root = read_json(&path);
        if let Some(obj) = root.as_object_mut() {
            if let Some(env) = obj.get_mut("env").and_then(Value::as_object_mut) {
                for (k, _) in proxy_env("") {
                    env.remove(k);
                }
                if env.is_empty() {
                    obj.remove("env");
                }
            }
        }
        write_json(&path, &root)?;
        touched.push(path);
    }

    Ok(touched)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Wiring {
    pub wired: bool,
    pub path: PathBuf,
    pub proxy_url: Option<String>,
}

pub fn status(port: u16) -> Wiring {
    let path = service_path();
    let value = read_json(&path);
    let url = value
        .get("env")
        .and_then(|e| e.get("HTTPS_PROXY"))
        .and_then(Value::as_str)
        .map(|s| s.to_string());

    // "Wired" means *this* Hoppr carries OpenCode, not merely that some
    // localhost proxy does. Another tool on another port is not our wiring.
    let wired = url
        .as_deref()
        .map(|u| u.trim() == format!("http://127.0.0.1:{port}"))
        .unwrap_or(false);

    Wiring {
        wired,
        path,
        proxy_url: url,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_block_has_both_cases() {
        let vars = proxy_env("http://127.0.0.1:41987");
        assert_eq!(vars.len(), 6);
        assert!(vars.iter().any(|(k, _)| *k == "HTTPS_PROXY"));
        assert!(vars.iter().any(|(k, _)| *k == "https_proxy"));
    }
}
