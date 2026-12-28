//! Interpretation of the Home Assistant MQTT discovery messages
//! (`<prefix>/<component>/[<node>/]<object>/config`).
//!
//! Used by the web panel (`wally-web`, which includes this file with `#[path]`) when the
//! search buttons are pressed: the display app, while running, does NOT do discovery.
//!
//! Supports the components found on the broker: switch, sensor, climate, button, lock.
//! `tag`s (and unknown components) are ignored.

use crate::layout::Bind;
use serde::Serialize;
use serde_json::{Map, Value};

/// Discovery abbreviations used by the devices (official HA list, reduced to the keys
/// needed here).
const ABBREVIATIONS: &[(&str, &str)] = &[
    ("act_t", "action_topic"),
    ("avty", "availability"),
    ("val_tpl", "value_template"),
    ("stat_val_tpl", "state_value_template"),
    ("stat_locked", "state_locked"),
    ("stat_unlocked", "state_unlocked"),
    ("avty_t", "availability_topic"),
    ("cmd_t", "command_topic"),
    ("curr_temp_t", "current_temperature_topic"),
    ("dev", "device"),
    ("dev_cla", "device_class"),
    ("fan_mode_cmd_t", "fan_mode_command_topic"),
    ("fan_mode_stat_t", "fan_mode_state_topic"),
    ("fan_modes", "fan_modes"),
    ("max_temp", "max_temp"),
    ("min_temp", "min_temp"),
    ("mode_cmd_t", "mode_command_topic"),
    ("mode_stat_t", "mode_state_topic"),
    ("modes", "modes"),
    ("pl_avail", "payload_available"),
    ("pl_not_avail", "payload_not_available"),
    ("pl_off", "payload_off"),
    ("pl_on", "payload_on"),
    ("pl_prs", "payload_press"),
    ("pl_lock", "payload_lock"),
    ("pl_unlk", "payload_unlock"),
    ("pl_open", "payload_open"),
    ("stat_off", "state_off"),
    ("stat_on", "state_on"),
    ("stat_t", "state_topic"),
    ("sug_dsp_prc", "suggested_display_precision"),
    ("temp_cmd_t", "temperature_command_topic"),
    ("temp_stat_t", "temperature_state_topic"),
    ("temp_step", "temp_step"),
    ("uniq_id", "unique_id"),
    ("unit_of_meas", "unit_of_measurement"),
];

/// To be raised when `parse` learns new fields: the list of devices saved before lacks them, and the
/// composer asks to search again.
#[allow(dead_code)] // used only by the web panel
pub const FORMAT: u32 = 2;

const DEVICE_ABBREVIATIONS: &[(&str, &str)] = &[
    ("ids", "identifiers"),
    ("mf", "manufacturer"),
    ("mdl", "model"),
    ("sa", "suggested_area"),
    ("sw", "sw_version"),
    ("hw", "hw_version"),
    ("sn", "serial_number"),
];

/// Discovered entity, with the MQTT binding ready to be copied into a layout widget.
#[derive(Clone, Debug, Serialize)]
pub struct Entity {
    pub uid: String,
    pub name: String,
    /// switch | sensor | climate | button | lock (they are also the widget kinds)
    pub kind: String,
    pub device: String,
    pub device_id: String,
    pub area: String,
    pub model: String,
    pub bind: Bind,
}

fn expand(obj: &Map<String, Value>, table: &[(&str, &str)]) -> Map<String, Value> {
    let mut out = Map::new();
    for (k, v) in obj {
        let long = table.iter().find(|(a, _)| a == k).map(|(_, l)| *l).unwrap_or(k.as_str());
        out.insert(long.to_string(), v.clone());
    }
    out
}

fn s(m: &Map<String, Value>, k: &str) -> Option<String> {
    match m.get(k)? {
        Value::String(x) => Some(x.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn f(m: &Map<String, Value>, k: &str) -> Option<f64> {
    m.get(k).and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|x| x.parse().ok())))
}

fn list(m: &Map<String, Value>, k: &str) -> Option<Vec<String>> {
    Some(m.get(k)?.as_array()?.iter().filter_map(|v| v.as_str().map(String::from)).collect())
}

/// Interprets a discovery message. Returns `None` for unsupported components, empty
/// payloads (entity removed) or invalid JSON.
pub fn parse(topic: &str, payload: &str) -> Option<Entity> {
    let parts: Vec<&str> = topic.split('/').collect();
    if parts.len() < 4 || *parts.last()? != "config" {
        return None;
    }
    let component = parts[1];
    let raw: Value = serde_json::from_str(payload).ok()?;
    let mut m = expand(raw.as_object()?, ABBREVIATIONS);

    // "~" = common prefix of the topics
    if let Some(base) = s(&m, "~") {
        for v in m.values_mut() {
            if let Value::String(x) = v {
                if x.starts_with('~') {
                    *x = format!("{base}{}", &x[1..]);
                } else if x.ends_with('~') {
                    *x = format!("{}{base}", &x[..x.len() - 1]);
                }
            }
        }
    }

    let dev = m.get("device").and_then(|d| d.as_object()).map(|d| expand(d, DEVICE_ABBREVIATIONS)).unwrap_or_default();
    let device_id = dev
        .get("identifiers")
        .and_then(|v| v.as_array().and_then(|a| a.first().cloned()).or(Some(v.clone())))
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_else(|| parts[2].to_string());
    let device_name = s(&dev, "name").unwrap_or_else(|| device_id.clone());

    let uid = s(&m, "unique_id").unwrap_or_else(|| parts[2..parts.len() - 1].join("_"));
    let text = |k: &str, default: &str| s(&m, k).unwrap_or_else(|| default.to_string());

    // availability: `availability_topic` or the first item of the `availability` list
    let avail = m
        .get("availability")
        .and_then(|v| v.as_array().and_then(|a| a.first()).or(Some(v)))
        .and_then(|v| v.as_object())
        .map(|o| expand(o, &[("t", "topic"), ("pl_not_avail", "payload_not_available")]))
        .unwrap_or_default();

    let mut bind = Bind {
        uid: uid.clone(),
        device: device_name.clone(),
        state_topic: text("state_topic", ""),
        command_topic: text("command_topic", ""),
        availability_topic: s(&m, "availability_topic").or_else(|| s(&avail, "topic")).unwrap_or_default(),
        json_key: s(&m, "value_template").or_else(|| s(&m, "state_value_template")).and_then(|t| json_key(&t)).unwrap_or_default(),
        ..Default::default()
    };
    if !bind.availability_topic.is_empty() {
        bind.payload_not_available =
            s(&m, "payload_not_available").or_else(|| s(&avail, "payload_not_available")).unwrap_or_else(|| "offline".into());
    }

    match component {
        "sensor" => {
            bind.unit = text("unit_of_measurement", "");
            bind.precision = m.get("suggested_display_precision").and_then(|v| v.as_u64()).map(|x| x as usize);
        }
        "switch" => {
            bind.payload_on = text("payload_on", "ON");
            bind.payload_off = text("payload_off", "OFF");
            bind.state_on = s(&m, "state_on").unwrap_or_else(|| bind.payload_on.clone());
        }
        "button" => bind.payload_press = text("payload_press", "PRESS"),
        "lock" => {
            bind.payload_lock = text("payload_lock", "LOCK");
            bind.payload_unlock = text("payload_unlock", "UNLOCK");
            bind.payload_open = text("payload_open", "");
            bind.state_locked = text("state_locked", "LOCKED");
            bind.state_unlocked = text("state_unlocked", "UNLOCKED");
        }
        "climate" => {
            bind.current_topic = text("current_temperature_topic", "");
            bind.target_state_topic = text("temperature_state_topic", "");
            bind.target_command_topic = text("temperature_command_topic", "");
            bind.mode_state_topic = text("mode_state_topic", "");
            bind.mode_command_topic = text("mode_command_topic", "");
            bind.fan_state_topic = text("fan_mode_state_topic", "");
            bind.fan_command_topic = text("fan_mode_command_topic", "");
            bind.action_topic = text("action_topic", "");
            bind.min = Some(f(&m, "min_temp").unwrap_or(7.0));
            bind.max = Some(f(&m, "max_temp").unwrap_or(35.0));
            bind.step = Some(f(&m, "temp_step").unwrap_or(0.5));
            // Home Assistant defaults if the device does not declare them
            if !bind.mode_command_topic.is_empty() {
                bind.modes = list(&m, "modes").unwrap_or_else(|| ["auto", "off", "cool", "heat", "dry", "fan_only"].map(String::from).to_vec());
            }
            if !bind.fan_command_topic.is_empty() {
                bind.fan_modes = list(&m, "fan_modes").unwrap_or_else(|| ["auto", "low", "medium", "high"].map(String::from).to_vec());
            }
        }
        _ => return None,
    }

    Some(Entity {
        uid,
        name: text("name", component),
        kind: component.to_string(),
        device: device_name,
        device_id,
        area: s(&dev, "suggested_area").unwrap_or_default().trim().to_string(),
        model: [s(&dev, "manufacturer"), s(&dev, "model")].into_iter().flatten().collect::<Vec<_>>().join(" "),
        bind,
    })
}

/// From the simplest templates it gets the JSON field to read:
/// `{{ value_json.a.b }}` or `{{ value_json['a'] | round(1) }}` → "a.b", "a".
/// More complex templates are not supported.
fn json_key(template: &str) -> Option<String> {
    let inner = template.trim().strip_prefix("{{")?.strip_suffix("}}")?;
    let expr = inner.split('|').next()?.trim().strip_prefix("value_json")?;
    let path = expr.replace("['", ".").replace("[\"", ".").replace("']", "").replace("\"]", "");
    let path = path.strip_prefix('.')?;
    let ok = !path.is_empty() && path.chars().all(|c| c.is_alphanumeric() || "._-".contains(c));
    ok.then(|| path.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abbreviated_switch() {
        let e = parse(
            "homeassistant/switch/juuunlic/config",
            r#"{"dev":{"ids":["kw9jik2y"],"name":"Circolatore_kw9jik2y","mf":"Renovatiotech","mdl":"Kamstrup Multical 66","sa":"Interrato"},"avty_t":"homeassistant/kw9jik2y/availability","cmd_t":"homeassistant/kw9jik2y/juuunlic/cmd","name":"Pompa Circolatore","pl_avail":"online","pl_not_avail":"offline","pl_off":"OFF","pl_on":"ON","stat_off":"OFF","stat_on":"ON","stat_t":"homeassistant/kw9jik2y/juuunlic/status","uniq_id":"juuunlic"}"#,
        )
        .unwrap();
        assert_eq!(e.uid, "juuunlic");
        assert_eq!(e.device_id, "kw9jik2y");
        assert_eq!(e.area, "Interrato");
        assert_eq!(e.kind, "switch");
        assert_eq!(e.bind.command_topic, "homeassistant/kw9jik2y/juuunlic/cmd");
        assert_eq!(e.bind.payload_not_available, "offline");
    }

    #[test]
    fn lock_long_names() {
        let e = parse(
            "homeassistant/lock/ESP_32DEA18A/lock/config",
            r#"{"name":"Lock","unique_id":"BEF171B26EFF","device":{"identifiers":["BEF171B26EFF","HK-32DEA18A"],"name":"HK-Garage"},"state_topic":"ESP_32DEA18A/homekit/state","command_topic":"ESP_32DEA18A/homekit/set_target_state","payload_lock":"1","payload_unlock":"0","state_locked":"1","state_unlocked":"0","availability_topic":"ESP_32DEA18A/status"}"#,
        )
        .unwrap();
        assert_eq!(e.device, "HK-Garage");
        assert_eq!(e.bind.payload_lock, "1");
        assert_eq!(e.bind.payload_open, "");
        assert_eq!(e.bind.state_locked, "1");
    }

    #[test]
    fn climate_without_modes() {
        let e = parse(
            "homeassistant/climate/uldwn1q4/config",
            r#"{"avty_t":"homeassistant/17hf28cw/availability","uniq_id":"uldwn1q4","name":"Fancoil","curr_temp_t":"a/t","temp_stat_t":"a/ts","temp_cmd_t":"a/tc","min_temp":10,"max_temp":30,"mode_stat_t":"a/ms","mode_cmd_t":"a/mc","fan_mode_stat_t":"a/fs","fan_mode_cmd_t":"a/fc","dev":{"ids":["17hf28cw"],"name":"Fancoil_17hf28cw"}}"#,
        )
        .unwrap();
        assert_eq!((e.bind.min, e.bind.max), (Some(10.0), Some(30.0)));
        assert_eq!(e.bind.modes.len(), 6);
        assert_eq!(e.bind.fan_modes[1], "low");
        assert_eq!(e.bind.read_topics().len(), 5);
    }

    #[test]
    fn simple_templates() {
        assert_eq!(json_key("{{ value_json.temperatura }}").as_deref(), Some("temperatura"));
        assert_eq!(json_key("{{ value_json['a'].b | round(1) }}").as_deref(), Some("a.b"));
        assert_eq!(json_key("{{ value_json.a * 2 }}"), None);
        assert_eq!(json_key("{{ value }}"), None);
    }

    #[test]
    fn availability_in_list() {
        let e = parse("homeassistant/sensor/x/config", r#"{"stat_t":"a/b","avty":[{"t":"a/lwt","pl_not_avail":"KO"}]}"#).unwrap();
        assert_eq!((e.bind.availability_topic.as_str(), e.bind.payload_not_available.as_str()), ("a/lwt", "KO"));
    }

    #[test]
    fn tag_ignored() {
        assert!(parse("homeassistant/tag/x/config", r#"{"topic":"t","value_template":"{{x}}"}"#).is_none());
    }
}
