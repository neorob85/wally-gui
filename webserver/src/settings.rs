//! Settings of the web panel (config/web.toml, see `paths`) and system accounts.

use crate::paths;
use serde::{Deserialize, Serialize};

/// Real path of a system file. During tests on a PC (`WALLY_DATA`) system files such as
/// /sys/class/backlight are looked for inside that folder; on the tablet nothing changes.
pub fn file(path: &str) -> String {
    paths::test_root().map(|r| r.to_string_lossy().into_owned()).unwrap_or_default() + path
}

pub fn test_root() -> Option<std::path::PathBuf> {
    paths::test_root()
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Settings {
    /// HTTP port of the panel
    pub port: u16,
    /// Update server: an IP (e.g. xxx.xxx.xxx.xxx) or a full URL
    pub update_server: String,
    /// Automatic check and installation
    pub auto_update: bool,
    /// How many hours between checks
    pub check_hours: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { port: 80, update_server: String::new(), auto_update: false, check_hours: 6 }
    }
}

pub fn load() -> Settings {
    std::fs::read_to_string(paths::web_config()).ok().and_then(|t| toml::from_str(&t).ok()).unwrap_or_default()
}

pub fn save(s: &Settings) -> std::io::Result<()> {
    let path = paths::web_config();
    std::fs::create_dir_all(path.parent().unwrap())?;
    let text = toml::to_string_pretty(s).map_err(std::io::Error::other)?;
    // only for root: it decides where updates come from
    crate::util::write_atomic(&path, text.as_bytes(), 0o600)
}

/// uid/gid of a user (from /etc/passwd); 10000 if it does not exist.
pub fn user_ids(user: &str) -> (u32, u32) {
    let passwd = std::fs::read_to_string("/etc/passwd").unwrap_or_default();
    for line in passwd.lines() {
        let f: Vec<&str> = line.split(':').collect();
        if f.len() > 3 && f[0] == user {
            return (f[2].parse().unwrap_or(10000), f[3].parse().unwrap_or(10000));
        }
    }
    (10000, 10000)
}
