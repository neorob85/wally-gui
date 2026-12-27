//! File di configurazione: `~/.config/tab3-gui/config.toml` (o percorso passato come argomento).
//! Viene scritto anche dal pannello web (tab3-web), che poi riavvia l'app.

use serde::Deserialize;

#[derive(Deserialize, Clone)]
pub struct Config {
    pub mqtt: MqttConfig,
    #[serde(default)]
    pub display: DisplayConfig,
    #[serde(default)]
    pub audio: AudioConfig,
}

#[derive(Deserialize, Clone)]
pub struct MqttConfig {
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default = "default_client_id")]
    pub client_id: String,
}

#[derive(Deserialize, Clone)]
#[serde(default)]
pub struct DisplayConfig {
    /// Luminosità normale (1–255)
    pub brightness: u32,
    /// Luminosità regolata dal sensore di luce, tra `auto_min` e `auto_max` (1–255)
    pub auto_brightness: bool,
    pub auto_min: u32,
    pub auto_max: u32,
    /// Letture del sensore da considerare «buio» e «piena luce»
    pub light_dark: f32,
    pub light_bright: f32,
    /// Spegnimento dello schermo dopo N secondi senza tocchi (0 = mai)
    pub screen_off_secs: u32,
    /// Rotazione dello schermo: 0, 90, 180, 270
    pub rotation: u32,
    /// "auto" = GPU (OpenGL ES, FemtoVG) con ripiego sul software · "software" = solo CPU
    pub renderer: String,
}

impl Default for DisplayConfig {
    fn default() -> Self {
        DisplayConfig {
            brightness: 160,
            auto_brightness: false,
            auto_min: 20,
            auto_max: 255,
            light_dark: 5.0,
            light_bright: 300.0,
            screen_off_secs: 120,
            rotation: 0,
            renderer: "auto".into(),
        }
    }
}

#[derive(Deserialize, Clone)]
#[serde(default)]
pub struct AudioConfig {
    /// Amplificazione dell'audio delle telecamere, in decibel (0–24). Si applica senza riavvio.
    pub gain_db: f32,
}

impl Default for AudioConfig {
    fn default() -> Self {
        AudioConfig { gain_db: 12.0 }
    }
}

fn default_port() -> u16 { 1883 }
fn default_client_id() -> String { "tab3-gui".into() }

/// Percorso del file di configurazione; accanto c'è `layout.json`.
pub fn path() -> std::path::PathBuf {
    std::env::args().nth(1).map(Into::into).unwrap_or_else(|| {
        format!("{}/.config/tab3-gui/config.toml", std::env::var("HOME").unwrap_or_else(|_| ".".into())).into()
    })
}

impl Config {
    pub fn load() -> Result<Config, String> {
        let path = path();
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut cfg: Config = toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        if cfg.mqtt.client_id == default_client_id() {
            // Due client con lo stesso ID si scollegano a vicenda: con il nome predefinito si
            // aggiungono le ultime cifre del MAC, così ogni tablet ha il suo.
            if let Some(suffix) = mac_suffix() {
                cfg.mqtt.client_id = format!("{}-{suffix}", default_client_id());
            }
        }
        Ok(cfg)
    }
}

fn mac_suffix() -> Option<String> {
    let mac = ["wlan0", "eth0"].iter().find_map(|i| std::fs::read_to_string(format!("/sys/class/net/{i}/address")).ok())?;
    let hex: String = mac.trim().chars().filter(|c| c.is_ascii_hexdigit()).collect();
    hex.get(hex.len().checked_sub(6)?..).map(String::from)
}
