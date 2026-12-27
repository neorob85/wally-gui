//! Formato di `layout.json`: schede, elementi, posizioni e collegamenti MQTT.
//!
//! Questo file è usato da DUE programmi: l'app grafica (`tab3-gui`) e il pannello web
//! (`tab3-web`, che lo include con `#[path]`). Non deve quindi dipendere da altri moduli.
//!
//! Le posizioni sono in celle di una griglia, separate per schermo orizzontale (`land`) e
//! verticale (`port`): lo stesso layout si adatta così a schermi di risoluzione diversa.

#![allow(dead_code)] // ciascun programma usa solo una parte delle funzioni

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const VERSION: u32 = 1;

/// Tipi di elemento disponibili.
pub const KINDS: &[&str] = &["panel", "button", "switch", "sensor", "climate", "lock", "camera"];

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Layout {
    pub version: u32,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub theme: Theme,
    #[serde(default)]
    pub grid: Grid,
    #[serde(default)]
    pub pages: Vec<Page>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Theme {
    /// "dark" oppure "light"
    pub mode: String,
    /// colore dei bordi luminosi, "#rrggbb"
    pub accent: String,
}

impl Default for Theme {
    fn default() -> Self {
        Theme { mode: "dark".into(), accent: "#00e5ff".into() }
    }
}

/// Colonne e righe della griglia nei due orientamenti.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Grid {
    pub land: [u32; 2],
    pub port: [u32; 2],
}

impl Default for Grid {
    fn default() -> Self {
        Grid { land: [48, 24], port: [32, 44] }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Page {
    pub name: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub widgets: Vec<Widget>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Widget {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub icon: String,
    /// chiedere conferma prima di agire
    #[serde(default)]
    pub confirm: bool,
    /// solo interruttori: senza levetta, lo stato si vede dallo sfondo
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plain: bool,
    /// mostrare da quanto tempo il valore è aggiornato o lo stato non cambia
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub age: bool,
    /// senza icona
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_icon: bool,
    /// posizione con schermo orizzontale / verticale (assente = non mostrato)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub land: Option<Rect>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<Rect>,
    #[serde(default)]
    pub bind: Bind,
    /// copia di ciò che aveva dichiarato la discovery (usata solo dal composer per
    /// accorgersi che un dispositivo ha cambiato topic)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disc: Option<serde_json::Value>,
}

/// Collegamento MQTT (o azione locale) di un elemento. Ogni tipo usa solo alcuni campi;
/// una stringa vuota vale "non impostato".
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Bind {
    // provenienza (vuoti se inserito a mano)
    #[serde(skip_serializing_if = "String::is_empty")]
    pub uid: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub device: String,

    /// solo pulsanti: "" o "mqtt" = pubblica, "page", "reboot", "poweroff"
    #[serde(skip_serializing_if = "String::is_empty")]
    pub action: String,
    /// solo pulsanti con action = "page": nome della scheda da aprire
    #[serde(skip_serializing_if = "String::is_empty")]
    pub page: String,

    #[serde(skip_serializing_if = "String::is_empty")]
    pub state_topic: String,
    /// se lo stato è un JSON: campo da leggere, es. "temperatura" o "sensore.valore"
    #[serde(skip_serializing_if = "String::is_empty")]
    pub json_key: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub command_topic: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub availability_topic: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub payload_not_available: String,

    // pulsante
    #[serde(skip_serializing_if = "String::is_empty")]
    pub payload_press: String,
    // interruttore
    #[serde(skip_serializing_if = "String::is_empty")]
    pub payload_on: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub payload_off: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub state_on: String,
    // sensore (min e max attivano l'indicatore circolare)
    #[serde(skip_serializing_if = "String::is_empty")]
    pub unit: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub precision: Option<usize>,
    // serratura
    #[serde(skip_serializing_if = "String::is_empty")]
    pub payload_lock: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub payload_unlock: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub state_locked: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub state_unlocked: String,
    // clima
    #[serde(skip_serializing_if = "String::is_empty")]
    pub current_topic: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub target_state_topic: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub target_command_topic: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub mode_state_topic: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub mode_command_topic: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub fan_state_topic: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub fan_command_topic: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub action_topic: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub modes: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fan_modes: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<f64>,

    // telecamera
    /// identificativo in cameras.json
    #[serde(skip_serializing_if = "String::is_empty")]
    pub camera: String,
    /// nel riquadro: secondi tra un'immagine e l'altra; assente = video dal vivo
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh: Option<f64>,
    /// audio: "" = mai, "full" = solo a schermo intero, "always" = anche nel riquadro dal vivo
    #[serde(skip_serializing_if = "String::is_empty")]
    pub audio: String,
    /// volume 0–100
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume: Option<u32>,
    /// a schermo intero: secondi in cui lo schermo resta acceso senza tocchi
    #[serde(skip_serializing_if = "Option::is_none")]
    pub awake: Option<u32>,
}

/// Valori predefiniti delle telecamere (gli stessi mostrati dal composer).
pub const CAMERA_VOLUME: u32 = 80;
pub const CAMERA_AWAKE: u32 = 120;

impl Bind {
    /// Topic da cui l'elemento riceve dati.
    pub fn read_topics(&self) -> Vec<&str> {
        [
            &self.state_topic,
            &self.availability_topic,
            &self.current_topic,
            &self.target_state_topic,
            &self.mode_state_topic,
            &self.fan_state_topic,
            &self.action_topic,
        ]
        .into_iter()
        .map(|s| s.as_str())
        .filter(|s| !s.is_empty())
        .collect()
    }

    /// Topic su cui l'elemento pubblica.
    pub fn write_topics(&self) -> Vec<&str> {
        [&self.command_topic, &self.target_command_topic, &self.mode_command_topic, &self.fan_command_topic]
            .into_iter()
            .map(|s| s.as_str())
            .filter(|s| !s.is_empty())
            .collect()
    }
}

impl Layout {
    /// Legge e controlla un layout. L'errore è una frase da mostrare all'utente.
    pub fn parse(text: &str) -> Result<Layout, String> {
        let l: Layout = serde_json::from_str(text).map_err(|e| format!("layout non leggibile: {e}"))?;
        l.check()?;
        Ok(l)
    }

    pub fn check(&self) -> Result<(), String> {
        if self.version != VERSION {
            return Err(format!("versione del layout non gestita: {}", self.version));
        }
        if !["dark", "light"].contains(&self.theme.mode.as_str()) {
            return Err(format!("tema sconosciuto: {}", self.theme.mode));
        }
        if parse_color(&self.theme.accent).is_none() {
            return Err(format!("colore non valido: {}", self.theme.accent));
        }
        for n in self.grid.land.iter().chain(&self.grid.port) {
            if !(4..=64).contains(n) {
                return Err("la griglia deve avere tra 4 e 64 colonne e righe".into());
            }
        }
        if self.pages.len() > 24 {
            return Err("troppe schede (massimo 24)".into());
        }
        let mut ids = BTreeSet::new();
        for p in &self.pages {
            if p.name.trim().is_empty() {
                return Err("c'è una scheda senza nome".into());
            }
            if p.widgets.len() > 100 {
                return Err(format!("scheda «{}»: troppi elementi (massimo 100)", p.name));
            }
            for w in &p.widgets {
                let who = format!("scheda «{}», elemento «{}»", p.name, w.title);
                if w.id.is_empty() || !ids.insert(w.id.as_str()) {
                    return Err(format!("{who}: identificativo mancante o doppio"));
                }
                if !KINDS.contains(&w.kind.as_str()) {
                    return Err(format!("{who}: tipo sconosciuto «{}»", w.kind));
                }
                for (r, g) in [(w.land, self.grid.land), (w.port, self.grid.port)] {
                    let Some(r) = r else { continue };
                    let fits = |a: u32, len: u32, n: u32| len > 0 && a.checked_add(len).is_some_and(|end| end <= n);
                    if !fits(r.x, r.w, g[0]) || !fits(r.y, r.h, g[1]) {
                        return Err(format!("{who}: esce dallo schermo"));
                    }
                }
                if w.bind.refresh.is_some_and(|s| !(1.0..=3600.0).contains(&s)) {
                    return Err(format!("{who}: l'aggiornamento va da 1 a 3600 secondi"));
                }
                if !["", "full", "always"].contains(&w.bind.audio.as_str()) || w.bind.volume.is_some_and(|v| v > 100) {
                    return Err(format!("{who}: impostazioni dell'audio non valide"));
                }
                for t in w.bind.read_topics().into_iter().chain(w.bind.write_topics()) {
                    // con + e # l'elemento riceverebbe i dati di altri dispositivi
                    if t.contains(['+', '#', '\0']) {
                        return Err(format!("{who}: il topic «{t}» non può contenere + o #"));
                    }
                }
            }
        }
        Ok(())
    }

    /// Tutti i topic a cui iscriversi.
    pub fn topics(&self) -> BTreeSet<String> {
        self.pages.iter().flat_map(|p| &p.widgets).flat_map(|w| w.bind.read_topics()).map(String::from).collect()
    }
}

/// "#rrggbb" → (r, g, b)
pub fn parse_color(s: &str) -> Option<(u8, u8, u8)> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 || !h.is_ascii() {
        return None;
    }
    let c = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some((c(0)?, c(2)?, c(4)?))
}

/// Etichetta italiana per i modi dei climatizzatori.
pub fn mode_label(mode: &str) -> &str {
    match mode {
        "auto" => "Auto",
        "off" => "Spento",
        "cool" => "Freddo",
        "heat" => "Caldo",
        "dry" => "Deumid.",
        "fan_only" => "Ventola",
        "heat_cool" => "Caldo/Fr.",
        "low" => "Bassa",
        "medium" => "Media",
        "high" => "Alta",
        other => other,
    }
}

/// Icona per i modi dei climatizzatori.
pub fn mode_icon(mode: &str) -> &'static str {
    match mode {
        "off" => "power",
        "cool" => "snow",
        "heat" => "sun",
        "dry" => "drop",
        "fan_only" => "fan",
        _ => "auto",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(widget: &str) -> Result<Layout, String> {
        Layout::parse(&format!(r#"{{"version":1,"pages":[{{"name":"A","widgets":[{widget}]}}]}}"#))
    }

    #[test]
    fn layout_valido() {
        let l = layout(r#"{"id":"a","type":"switch","land":{"x":0,"y":0,"w":4,"h":3},"bind":{"state_topic":"x/s","command_topic":"x/c"}}"#).unwrap();
        assert_eq!(l.topics().into_iter().collect::<Vec<_>>(), ["x/s"]);
        assert_eq!(l.grid.land, [48, 24]);
    }

    #[test]
    fn layout_rifiutati() {
        // fuori dallo schermo, anche con numeri enormi
        assert!(layout(r#"{"id":"a","type":"switch","land":{"x":46,"y":0,"w":4,"h":3}}"#).is_err());
        assert!(layout(r#"{"id":"a","type":"switch","land":{"x":4294967295,"y":0,"w":4,"h":3}}"#).is_err());
        assert!(layout(r#"{"id":"a","type":"boh"}"#).is_err());
        assert!(layout(r##"{"id":"a","type":"sensor","bind":{"state_topic":"casa/#"}}"##).is_err());
        assert!(layout(r#"{"id":"a","type":"panel"},{"id":"a","type":"panel"}"#).is_err());
    }

    #[test]
    fn colori() {
        assert_eq!(parse_color("#00e5ff"), Some((0, 229, 255)));
        assert_eq!(parse_color("#00e5f"), None);
        assert_eq!(parse_color("ciano"), None);
    }
}
