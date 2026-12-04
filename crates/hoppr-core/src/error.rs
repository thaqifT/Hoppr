use std::path::Path;

/// Everything that can go wrong, in one place.
#[derive(Debug, thiserror::Error)]
pub enum HopprError {
    #[error("warp-cli not found — install the Cloudflare WARP client first")]
    WarpCliMissing,

    #[error("warp-cli failed ({args}): {stderr}")]
    WarpCli { args: String, stderr: String },

    #[error("WARP is not connected")]
    WarpDown,

    #[error("egress probe failed: {0}")]
    Egress(String),

    #[error("proxy: {0}")]
    Proxy(String),

    #[error("opencode not found on PATH")]
    OpenCodeMissing,

    #[error("timed out waiting for {0}")]
    Timeout(&'static str),

    #[error("no Hoppr data directory available")]
    NoDataDir,

    #[error("io: {0}")]
    Io(#[from] std::io::Error),

    #[error("json: {0}")]
    Json(#[from] serde_json::Error),

    #[error("sqlite: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, HopprError>;

impl HopprError {
    pub fn other(msg: impl Into<String>) -> Self {
        HopprError::Other(msg.into())
    }
}

/// A path we can report on without making the caller deal with Option.
pub fn display(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}
