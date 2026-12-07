pub mod agent;
pub mod chime;
pub mod desktop_patch;
pub mod doctor;
pub mod egress;
pub mod error;
pub mod opencode;
pub mod paths;
pub mod proxy;
pub mod quota;
pub mod resume;
pub mod sessions;
pub mod socks5;
pub mod state;
pub mod usage;
pub mod warp;
pub mod watch;

pub use error::{HopprError, Result};
