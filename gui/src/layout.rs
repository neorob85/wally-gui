//! Format of `layout.json`: tabs, widgets, positions and MQTT bindings.
//!
//! This file is used by TWO programs: the display app (`wally-gui`) and the web panel
//! (`wally-web`, which includes it with `#[path]`). It must therefore not depend on other modules.
//!
//! Positions are in cells of a grid, separate for landscape (`land`) and portrait (`port`)
//! screens: so the same layout adapts to screens of different resolution.

#![allow(dead_code)] // each program uses only part of the functions

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const VERSION: u32 = 1;

/// Available widget kinds.
pub const KINDS: &[&str] = &["panel", "button", "switch", "sensor", "climate", "lock", "camera", "tabletcam"];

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
    /// "dark" or "light"
    pub mode: String,
    /// colour of the glowing borders, "#rrggbb"
    pub accent: String,
}

impl Default for Theme {
    fn default() -> Self {
        Theme { mode: "dark".into(), accent: "#00e5ff".into() }
    }
}

/// Columns and rows of the grid in the two orientations.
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
    /// ask for confirmation before acting
    #[serde(default)]
    pub confirm: bool,
    /// switches only: without a toggle, the state is shown by the background
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plain: bool,
    /// show how long ago the value was updated or the state has not changed
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub age: bool,
    /// without an icon
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_icon: bool,
    /// locks only: buttons not shown («open», «unlock», «lock»)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hide: Vec<String>,
    /// locks only: texts of the buttons, if different from the usual ones
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub labels: BTreeMap<String, String>,
    /// position with a landscape / portrait screen (missing = not shown)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub land: Option<Rect>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<Rect>,
    #[serde(default)]
    pub bind: Bind,
    /// copy of what the discovery declared (used only by the composer to notice
    /// that a device changed topic)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disc: Option<serde_json::Value>,
}

/// MQTT binding (or local action) of a widget. Each kind uses only some fields;
/// an empty string means "not set".
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Bind {
    // origin (empty if added by hand)
    #[serde(skip_serializing_if = "String::is_empty")]
    pub uid: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub device: String,

    /// buttons only: "" or "mqtt" = publish, "page", "reboot", "poweroff"
    #[serde(skip_serializing_if = "String::is_empty")]
    pub action: String,
    /// buttons with action = "page" only: name of the tab to open
    #[serde(skip_serializing_if = "String::is_empty")]
    pub page: String,

    #[serde(skip_serializing_if = "String::is_empty")]
    pub state_topic: String,
    /// if the state is JSON: field to read, e.g. "temperature" or "sensor.value"
    #[serde(skip_serializing_if = "String::is_empty")]
    pub json_key: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub command_topic: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub availability_topic: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub payload_not_available: String,

    // button
    #[serde(skip_serializing_if = "String::is_empty")]
    pub payload_press: String,
    // switch
    #[serde(skip_serializing_if = "String::is_empty")]
    pub payload_on: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub payload_off: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub state_on: String,
    // sensor (min and max turn on the round gauge)
    #[serde(skip_serializing_if = "String::is_empty")]
    pub unit: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub precision: Option<usize>,
    // lock
    #[serde(skip_serializing_if = "String::is_empty")]
    pub payload_lock: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub payload_unlock: String,
    /// turns the key and pulls the latch too: only the locks that have it show «Open»
    #[serde(skip_serializing_if = "String::is_empty")]
    pub payload_open: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub state_locked: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub state_unlocked: String,
    // climate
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

    // camera
    /// identifier in cameras.json; for the tablet's own camera (`tabletcam`): "front" or "rear"
    #[serde(skip_serializing_if = "String::is_empty")]
    pub camera: String,
    /// in the tile: seconds between one picture and the next; missing = live video
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh: Option<f64>,
    /// audio: "" = never, "full" = only in full screen, "always" = also in the live tile
    #[serde(skip_serializing_if = "String::is_empty")]
    pub audio: String,
    /// volume 0–100
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume: Option<u32>,
    /// in full screen: seconds the screen stays on without touches
    #[serde(skip_serializing_if = "Option::is_none")]
    pub awake: Option<u32>,
    /// tablet's own camera: clockwise degrees (0, 90, 180, 270) and mirrored picture
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotate: Option<u32>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub mirror: bool,
}

impl Widget {
    /// Shows a camera, of the network or of the tablet.
    pub fn is_camera(&self) -> bool {
        self.kind == "camera" || self.kind == "tabletcam"
    }

    /// Buttons of a lock, in order: action and text.
    pub fn lock_buttons(&self) -> Vec<(&str, &str)> {
        [("open", "Open"), ("unlock", "Unlock"), ("lock", "Lock")]
            .into_iter()
            .filter(|(k, _)| !self.hide.iter().any(|h| h == k) && (*k != "open" || !self.bind.payload_open.is_empty()))
            .map(|(k, text)| (k, self.labels.get(k).map(|l| l.trim()).filter(|l| !l.is_empty()).unwrap_or(text)))
            .collect()
    }
}

/// Default values of the cameras (the same shown by the composer).
pub const CAMERA_VOLUME: u32 = 80;
pub const CAMERA_AWAKE: u32 = 120;

impl Bind {
    /// Topics the widget receives data from.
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

    /// Topics the widget publishes on.
    pub fn write_topics(&self) -> Vec<&str> {
        [&self.command_topic, &self.target_command_topic, &self.mode_command_topic, &self.fan_command_topic]
            .into_iter()
            .map(|s| s.as_str())
            .filter(|s| !s.is_empty())
            .collect()
    }
}

impl Layout {
    /// Reads and checks a layout. The error is a sentence to show to the user.
    pub fn parse(text: &str) -> Result<Layout, String> {
        let l: Layout = serde_json::from_str(text).map_err(|e| format!("unreadable layout: {e}"))?;
        l.check()?;
        Ok(l)
    }

    pub fn check(&self) -> Result<(), String> {
        if self.version != VERSION {
            return Err(format!("layout version not supported: {}", self.version));
        }
        if !["dark", "light"].contains(&self.theme.mode.as_str()) {
            return Err(format!("unknown theme: {}", self.theme.mode));
        }
        if parse_color(&self.theme.accent).is_none() {
            return Err(format!("invalid colour: {}", self.theme.accent));
        }
        for n in self.grid.land.iter().chain(&self.grid.port) {
            if !(4..=64).contains(n) {
                return Err("the grid must have between 4 and 64 columns and rows".into());
            }
        }
        if self.pages.len() > 24 {
            return Err("too many tabs (at most 24)".into());
        }
        let mut ids = BTreeSet::new();
        for p in &self.pages {
            if p.name.trim().is_empty() {
                return Err("there is a tab without a name".into());
            }
            if p.widgets.len() > 100 {
                return Err(format!("tab «{}»: too many widgets (at most 100)", p.name));
            }
            for w in &p.widgets {
                let who = format!("tab «{}», widget «{}»", p.name, w.title);
                if w.id.is_empty() || !ids.insert(w.id.as_str()) {
                    return Err(format!("{who}: identifier missing or duplicate"));
                }
                if !KINDS.contains(&w.kind.as_str()) {
                    return Err(format!("{who}: unknown kind «{}»", w.kind));
                }
                for (r, g) in [(w.land, self.grid.land), (w.port, self.grid.port)] {
                    let Some(r) = r else { continue };
                    let fits = |a: u32, len: u32, n: u32| len > 0 && a.checked_add(len).is_some_and(|end| end <= n);
                    if !fits(r.x, r.w, g[0]) || !fits(r.y, r.h, g[1]) {
                        return Err(format!("{who}: it goes off the screen"));
                    }
                }
                if w.bind.refresh.is_some_and(|s| !(1.0..=3600.0).contains(&s)) {
                    return Err(format!("{who}: the refresh goes from 1 to 3600 seconds"));
                }
                if !["", "full", "always"].contains(&w.bind.audio.as_str()) || w.bind.volume.is_some_and(|v| v > 100) {
                    return Err(format!("{who}: invalid audio settings"));
                }
                if w.bind.rotate.is_some_and(|r| ![0, 90, 180, 270].contains(&r)) {
                    return Err(format!("{who}: the rotation can be 0, 90, 180 or 270"));
                }
                if w.kind == "tabletcam" && !["", "front", "rear"].contains(&w.bind.camera.as_str()) {
                    return Err(format!("{who}: unknown camera of the tablet"));
                }
                for t in w.bind.read_topics().into_iter().chain(w.bind.write_topics()) {
                    // with + and # the widget would receive the data of other devices
                    if t.contains(['+', '#', '\0']) {
                        return Err(format!("{who}: the topic «{t}» cannot contain + or #"));
                    }
                }
            }
        }
        Ok(())
    }

    /// All the topics to subscribe to.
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

/// Labels for the modes of the climate devices.
pub fn mode_label(mode: &str) -> &str {
    match mode {
        "auto" => "Auto",
        "off" => "Off",
        "cool" => "Cool",
        "heat" => "Heat",
        "dry" => "Dry",
        "fan_only" => "Fan",
        "heat_cool" => "Heat/Cool",
        "low" => "Low",
        "medium" => "Medium",
        "high" => "High",
        other => other,
    }
}

/// Icon for the modes of the climate devices.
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
    fn valid_layout() {
        let l = layout(r#"{"id":"a","type":"switch","land":{"x":0,"y":0,"w":4,"h":3},"bind":{"state_topic":"x/s","command_topic":"x/c"}}"#).unwrap();
        assert_eq!(l.topics().into_iter().collect::<Vec<_>>(), ["x/s"]);
        assert_eq!(l.grid.land, [48, 24]);
    }

    #[test]
    fn rejected_layouts() {
        // off the screen, even with huge numbers
        assert!(layout(r#"{"id":"a","type":"switch","land":{"x":46,"y":0,"w":4,"h":3}}"#).is_err());
        assert!(layout(r#"{"id":"a","type":"switch","land":{"x":4294967295,"y":0,"w":4,"h":3}}"#).is_err());
        assert!(layout(r#"{"id":"a","type":"boh"}"#).is_err());
        assert!(layout(r#"{"id":"a","type":"tabletcam","bind":{"camera":"front","rotate":90}}"#).is_ok());
        assert!(layout(r#"{"id":"a","type":"tabletcam","bind":{"camera":"front","rotate":45}}"#).is_err());
        assert!(layout(r#"{"id":"a","type":"tabletcam","bind":{"camera":"cam1"}}"#).is_err());
        assert!(layout(r##"{"id":"a","type":"sensor","bind":{"state_topic":"casa/#"}}"##).is_err());
        assert!(layout(r#"{"id":"a","type":"panel"},{"id":"a","type":"panel"}"#).is_err());
    }

    #[test]
    fn colours() {
        assert_eq!(parse_color("#00e5ff"), Some((0, 229, 255)));
        assert_eq!(parse_color("#00e5f"), None);
        assert_eq!(parse_color("cyan"), None);
    }

    #[test]
    fn lock_buttons() {
        let w = |t: &str| serde_json::from_str::<Widget>(t).unwrap();
        // a lock that does not declare the latch cannot show «Open»
        assert_eq!(w(r#"{"id":"a","type":"lock"}"#).lock_buttons(), [("unlock", "Unlock"), ("lock", "Lock")]);
        let all = w(r#"{"id":"a","type":"lock","labels":{"open":"Apri","lock":" "},"bind":{"payload_open":"unlatch"}}"#);
        assert_eq!(all.lock_buttons(), [("open", "Apri"), ("unlock", "Unlock"), ("lock", "Lock")]);
        let some = w(r#"{"id":"a","type":"lock","hide":["unlock"],"bind":{"payload_open":"unlatch"}}"#);
        assert_eq!(some.lock_buttons(), [("open", "Open"), ("lock", "Lock")]);
    }
}
