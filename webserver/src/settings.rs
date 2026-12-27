//! Impostazioni del server web: /etc/tab3/web.toml

use serde::{Deserialize, Serialize};

pub const PATH: &str = "/etc/tab3/web.toml";

/// Percorsi usati dall'app grafica
pub const GUI_CONFIG: &str = "/home/user/.config/tab3-gui/config.toml";
pub const GUI_STATE: &str = "/home/user/.cache/tab3-gui/state.json";
/// Schermate dell'app, create con il composer
pub const GUI_LAYOUT: &str = "/home/user/.config/tab3-gui/layout.json";
/// Indirizzi e password delle telecamere
pub const GUI_CAMERAS: &str = "/home/user/.config/tab3-gui/cameras.json";
pub const GUI_CACHE: &str = "/home/user/.cache/tab3-gui";
/// Risultato dell'ultima ricerca dei dispositivi MQTT
pub const DEVICES: &str = "/etc/tab3/devices.json";
pub const GUI_USER: &str = "user";

/// Percorso effettivo di un file. Per le prove sul PC la variabile TAB3_ROOT indica una cartella
/// che fa da radice; sul tablet non è impostata.
pub fn file(path: &str) -> String {
    test_root().unwrap_or_default() + path
}

pub fn test_root() -> Option<String> {
    std::env::var("TAB3_ROOT").ok().filter(|r| !r.is_empty())
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Settings {
    /// Porta HTTP del pannello
    pub port: u16,
    /// Server degli aggiornamenti: IP (es. xxx.xxx.xxx.xxx) oppure URL completo
    pub update_server: String,
    /// Controllo e installazione automatici
    pub auto_update: bool,
    /// Ogni quante ore controllare
    pub check_hours: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { port: 80, update_server: String::new(), auto_update: false, check_hours: 6 }
    }
}

pub fn load() -> Settings {
    std::fs::read_to_string(file(PATH)).ok().and_then(|t| toml::from_str(&t).ok()).unwrap_or_default()
}

pub fn save(s: &Settings) -> std::io::Result<()> {
    std::fs::create_dir_all(file("/etc/tab3"))?;
    let text = toml::to_string_pretty(s).map_err(std::io::Error::other)?;
    crate::util::write_atomic(&file(PATH), text.as_bytes(), 0o644)
}

/// uid/gid dell'utente dell'app grafica (da /etc/passwd)
pub fn gui_uid_gid() -> (u32, u32) {
    let passwd = std::fs::read_to_string("/etc/passwd").unwrap_or_default();
    for line in passwd.lines() {
        let f: Vec<&str> = line.split(':').collect();
        if f.len() > 3 && f[0] == GUI_USER {
            return (f[2].parse().unwrap_or(10000), f[3].parse().unwrap_or(10000));
        }
    }
    (10000, 10000)
}
