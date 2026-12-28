//! Configuration file: `/var/lib/wally/config/gui.toml` (see `paths`), or the path given as argument.
//! It is also written by the web panel (wally-web), which then restarts the app.
//!
//! On a tablet just installed the file does not exist yet: the app starts anyway with the default
//! values and without MQTT, and shows how to open the web panel.

use serde::Deserialize;

#[derive(Deserialize, Clone, Default)]
pub struct Config {
    #[serde(default)]
    pub mqtt: MqttConfig,
    #[serde(default)]
    pub display: DisplayConfig,
    #[serde(default)]
    pub audio: AudioConfig,
}

#[derive(Deserialize, Clone)]
pub struct MqttConfig {
    /// Address of the broker; empty = not configured yet
    #[serde(default)]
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

impl Default for MqttConfig {
    fn default() -> Self {
        MqttConfig { host: String::new(), port: default_port(), username: String::new(), password: String::new(), client_id: default_client_id() }
    }
}

impl MqttConfig {
    pub fn configured(&self) -> bool {
        !self.host.trim().is_empty()
    }

    /// "address:port", empty if the broker is not configured.
    pub fn broker(&self) -> String {
        if self.configured() { format!("{}:{}", self.host, self.port) } else { String::new() }
    }
}

#[derive(Deserialize, Clone)]
#[serde(default)]
pub struct DisplayConfig {
    /// Normal brightness (1–255)
    pub brightness: u32,
    /// Brightness set by the light sensor, between `auto_min` and `auto_max` (1–255)
    pub auto_brightness: bool,
    pub auto_min: u32,
    pub auto_max: u32,
    /// Sensor readings to treat as «dark» and «full light»
    pub light_dark: f32,
    pub light_bright: f32,
    /// Screen off after N seconds without touches (0 = never)
    pub screen_off_secs: u32,
    /// Screen rotation: 0, 90, 180, 270
    pub rotation: u32,
    /// "auto" = GPU (OpenGL ES, FemtoVG) falling back to software · "software" = CPU only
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
    /// Gain of the camera audio, in decibels (0–24). Applied without restarting.
    pub gain_db: f32,
}

impl Default for AudioConfig {
    fn default() -> Self {
        AudioConfig { gain_db: 12.0 }
    }
}

fn default_port() -> u16 { 1883 }
fn default_client_id() -> String { "wally-gui".into() }
/// Default client ID of the versions called "tab3": it gets the MAC suffix as well.
const OLD_CLIENT_ID: &str = "tab3-gui";

/// Path of the configuration file.
pub fn path() -> std::path::PathBuf {
    std::env::args().nth(1).map(Into::into).unwrap_or_else(crate::paths::gui_config)
}

impl Config {
    pub fn load() -> Result<Config, String> {
        Config::load_from(&path())
    }

    /// A missing file is a tablet not configured yet; a file that cannot be read or is wrong is an error.
    fn load_from(path: &std::path::Path) -> Result<Config, String> {
        let mut cfg: Config = match std::fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Config::default(),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        if cfg.mqtt.client_id == default_client_id() || cfg.mqtt.client_id == OLD_CLIENT_ID {
            // Two clients with the same ID kick each other out: with the default name the last digits
            // of the MAC address are added, so every tablet has its own.
            if let Some(suffix) = mac_suffix() {
                cfg.mqtt.client_id = format!("{}-{suffix}", cfg.mqtt.client_id);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_is_a_new_tablet() {
        let dir = std::env::temp_dir().join(format!("wally-config-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("gui.toml");
        let c = Config::load_from(&file).unwrap();
        assert!(!c.mqtt.configured() && c.mqtt.broker().is_empty());
        assert_eq!((c.display.brightness, c.display.screen_off_secs), (160, 120));
        // without the [mqtt] section the other settings still count
        std::fs::write(&file, "[display]\nbrightness = 90\n").unwrap();
        let c = Config::load_from(&file).unwrap();
        assert!(!c.mqtt.configured() && c.display.brightness == 90);
        std::fs::write(&file, "[mqtt]\nhost = \"xxx.xxx.xxx.xxx\"\n").unwrap();
        assert_eq!(Config::load_from(&file).unwrap().mqtt.broker(), "xxx.xxx.xxx.xxx:1883");
        // a wrong file is not mistaken for a new tablet
        std::fs::write(&file, "[mqtt\n").unwrap();
        assert!(Config::load_from(&file).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
