//! NukiHUB on MQTT: state topics, commands and automatic creation of the Home Assistant entities.
//!
//! Every topic is retained. The wanted topics are computed from `Status` and compared with what is on
//! the broker: only differences are sent, and what is no longer wanted is removed.
//! Broker and prefix are those of the display app («MQTT» page).

use super::{door_action, Cmd, Job, Status};
use crate::paths;
use rumqttc::{AsyncClient, Event, EventLoop, Incoming, LastWill, MqttOptions, QoS};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;
use tokio::sync::{mpsc, watch};
use tokio::time::sleep;

type Topics = BTreeMap<String, String>;

#[derive(Clone, PartialEq)]
struct Broker {
    host: String,
    port: u16,
    user: String,
    password: String,
    prefix: String,
}

impl Broker {
    fn load() -> Option<Self> {
        let cfg: toml::Value = toml::from_str(&std::fs::read_to_string(paths::gui_config()).ok()?).ok()?;
        let m = cfg.get("mqtt")?;
        let s = |k: &str| m.get(k).and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let host = Some(s("host")).filter(|h| !h.is_empty())?;
        let port = m.get("port").and_then(|v| v.as_integer()).and_then(|p| u16::try_from(p).ok()).unwrap_or(1883);
        let prefix = Some(s("discovery_prefix")).filter(|p| !p.is_empty()).unwrap_or_else(|| "homeassistant".into());
        Some(Broker { host, port, user: s("username"), password: s("password"), prefix })
    }

    fn connect(&self, base: &str) -> (AsyncClient, EventLoop) {
        let mut o = MqttOptions::new(format!("wally-nuki-{}", crate::sys::hostname()), self.host.clone(), self.port);
        o.set_keep_alive(Duration::from_secs(30));
        o.set_max_packet_size(256 * 1024, 64 * 1024);
        o.set_last_will(LastWill::new(format!("{base}/available"), "offline", QoS::AtLeastOnce, true));
        if !self.user.is_empty() {
            o.set_credentials(self.user.clone(), self.password.clone());
        }
        AsyncClient::new(o, 512)
    }
}

/// Base of the topics: one per tablet.
fn base() -> String {
    let name: String = crate::sys::hostname().chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    format!("wally/{name}/nuki")
}

fn left_on_broker() -> BTreeSet<String> {
    std::fs::read_to_string(paths::nuki_topics()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub async fn run(jobs: mpsc::Sender<Job>, status: watch::Sender<Status>) {
    let mut changes = status.subscribe();
    loop {
        // without a lock, and with nothing to remove, no connection
        if !changes.borrow_and_update().paired && left_on_broker().is_empty() {
            if changes.changed().await.is_err() {
                return;
            }
            continue;
        }
        if let Some(b) = Broker::load() {
            serve(&b, &jobs, &status, &mut changes).await;
            status.send_modify(|s| s.mqtt = false);
        }
        sleep(Duration::from_secs(5)).await;
    }
}

/// A connection to the broker, until it falls, the settings change, or there is nothing left to do.
async fn serve(broker: &Broker, jobs: &mpsc::Sender<Job>, status: &watch::Sender<Status>, changes: &mut watch::Receiver<Status>) {
    let base = base();
    let (client, mut connection) = broker.connect(&base);
    // on its own: interrupting `poll` halfway would drop the connection
    let (tx, mut events) = mpsc::channel(64);
    let mut reader = tokio::spawn(async move {
        loop {
            let e = connection.poll().await;
            let end = e.is_err();
            if tx.send(e).await.is_err() || end {
                return;
            }
        }
    });
    let commands = format!("{base}/set/");
    let mut sent = Topics::new();
    let mut stored = left_on_broker();
    let mut old = stored.clone();
    let mut connected = false;
    let mut check = tokio::time::interval(Duration::from_secs(10));
    loop {
        let publish = tokio::select! {
            e = events.recv() => match e {
                Some(Ok(Event::Incoming(Incoming::ConnAck(_)))) => {
                    connected = true;
                    let _ = client.try_subscribe(format!("{commands}#"), QoS::AtLeastOnce);
                    status.send_if_modified(|s| !std::mem::replace(&mut s.mqtt, true));
                    true
                }
                Some(Ok(Event::Incoming(Incoming::Publish(p)))) => {
                    let topic = String::from_utf8_lossy(p.topic.as_ref()).into_owned();
                    // a retained command is an old one: it would open the door at every connection
                    if let Some(key) = topic.strip_prefix(&commands).filter(|_| !p.retain) {
                        let value = String::from_utf8_lossy(&p.payload).trim().to_string();
                        match command(key, &value, &status.borrow()) {
                            Some(cmd) => {
                                println!("nuki: from MQTT: {}", cmd.name());
                                let _ = jobs.try_send(Job::new(cmd, None));
                            }
                            None => eprintln!("nuki: MQTT command not valid: {key}"),
                        }
                    }
                    false
                }
                Some(Ok(_)) => false,
                Some(Err(e)) => {
                    eprintln!("nuki: MQTT: {e}");
                    return;
                }
                None => return,
            },
            r = changes.changed() => {
                if r.is_err() {
                    reader.abort();
                    return;
                }
                true
            }
            _ = check.tick() => {
                if Broker::load().as_ref() != Some(broker) {
                    let _ = client.try_publish(format!("{base}/available"), QoS::AtLeastOnce, true, "offline");
                    close(client, events, &mut reader).await;
                    return;
                }
                false
            }
        };
        if !(publish && connected) {
            continue;
        }

        let s = changes.borrow_and_update().clone();
        let wanted = topics(&s, &base, &broker.prefix);
        for (t, v) in &wanted {
            if sent.get(t) != Some(v) && client.try_publish(t, QoS::AtLeastOnce, true, v.clone()).is_ok() {
                sent.insert(t.clone(), v.clone());
            }
        }
        // what is not known yet (just started, PIN missing) is left alone
        let known = |t: &str| !s.paired || (s.config.is_some() && (s.codes.is_some() || !t.contains("code_")));
        let gone: Vec<String> = old.iter().chain(sent.keys()).filter(|t| !wanted.contains_key(*t) && known(t)).cloned().collect();
        for t in gone {
            if client.try_publish(&t, QoS::AtLeastOnce, true, "").is_ok() {
                old.remove(&t);
                sent.remove(&t);
            }
        }
        let now: BTreeSet<String> = old.iter().chain(sent.keys()).cloned().collect();
        if now != stored {
            let _ = crate::util::write_atomic(paths::nuki_topics(), json!(now).to_string().as_bytes(), 0o644);
            stored = now.clone();
        }
        old = now;
        if !s.paired && old.is_empty() {
            close(client, events, &mut reader).await;
            return;
        }
    }
}

/// Lets the last messages leave (the disconnection is queued after them), then closes.
async fn close(client: AsyncClient, mut events: mpsc::Receiver<Result<Event, rumqttc::ConnectionError>>, reader: &mut tokio::task::JoinHandle<()>) {
    let _ = client.try_disconnect();
    let _ = tokio::time::timeout(Duration::from_secs(3), async { while events.recv().await.is_some() {} }).await;
    reader.abort();
}

/// Command received: `<base>/set/<key>`.
fn command(key: &str, value: &str, s: &Status) -> Option<Cmd> {
    let on = match value {
        "ON" => Some(true),
        "OFF" => Some(false),
        _ => None,
    };
    let number = || on.map(u16::from).or_else(|| value.parse::<f64>().ok().filter(|v| (0.0..=65534.0).contains(v)).map(|v| v as u16));
    if key == "lock" {
        return door_action(value).map(Cmd::Door);
    }
    if let Some(id) = key.strip_prefix("code_") {
        return Some(Cmd::CodeEnable(id.parse().ok()?, on?));
    }
    if let Some(k) = key.strip_prefix("keypad_") {
        let v = CHOICES.iter().find(|c| c.0 == key).map_or_else(number, |c| choice(c, value));
        return Some(Cmd::Keypad(k.into(), v?));
    }
    // only the settings that this lock has
    s.settings().find(|(k, ..)| *k == key)?;
    let v = CHOICES.iter().find(|c| c.0 == key).map_or_else(number, |c| choice(c, value));
    Some(Cmd::Setting(key.into(), v?))
}

/// Settings with a list of values: key, English, Italian.
type Choice = (&'static str, &'static [&'static str], &'static [&'static str]);
const BUTTON: (&[&str], &[&str]) = (
    &["No action", "Smart", "Unlock", "Lock", "Unlatch", "Lock 'n' Go", "Show status"],
    &["Nessuna azione", "Intelligente", "Sblocca", "Blocca", "Apri", "Lock 'n' Go", "Mostra stato"],
);
const CHOICES: &[Choice] = &[
    ("single_button", BUTTON.0, BUTTON.1),
    ("double_button", BUTTON.0, BUTTON.1),
    ("keypad_lock_action", &["Smart", "Unlock", "Lock", "Unlatch", "Lock 'n' Go"], &["Intelligente", "Sblocca", "Blocca", "Apri", "Lock 'n' Go"]),
];

fn choice(c: &Choice, value: &str) -> Option<u16> {
    [c.1, c.2].iter().find_map(|l| l.iter().position(|x| *x == value)).map(|i| i as u16)
}

/// Names of the settings in Home Assistant: key, English, Italian, unit.
const NAMES: &[(&str, &str, &str, &str)] = &[
    ("auto_unlatch", "Unlatch when unlocking", "Apri quando sblocchi", ""),
    ("pairing_enabled", "Bluetooth pairing with the button", "Associazione Bluetooth con il pulsante", ""),
    ("button_enabled", "Button", "Pulsante", ""),
    ("led_enabled", "LED", "LED", ""),
    ("led_brightness", "LED brightness", "Luminosità LED", ""),
    ("single_lock", "Lock with a single turn", "Blocca con una sola mandata", ""),
    ("lockngo_timeout", "Lock 'n' Go time", "Tempo Lock 'n' Go", "s"),
    ("single_button", "Button pressed once", "Pulsante premuto una volta", ""),
    ("double_button", "Button pressed twice", "Pulsante premuto due volte", ""),
    ("unlatch_duration", "Unlatch time", "Tempo di apertura", "s"),
    ("auto_lock_timeout", "Auto lock time", "Tempo blocco automatico", "s"),
    ("auto_unlock_disabled", "Auto unlock turned off", "Sblocco automatico disattivato", ""),
    ("night_mode", "Night mode", "Modalità notte", ""),
    ("night_auto_lock", "Night mode: auto lock", "Notte: blocco automatico", ""),
    ("night_no_auto_unlock", "Night mode: no auto unlock", "Notte: niente sblocco automatico", ""),
    ("night_lock_on_start", "Night mode: lock at the start", "Notte: blocca all'inizio", ""),
    ("auto_lock", "Auto lock", "Blocco automatico", ""),
    ("immediate_auto_lock", "Lock as soon as the door is closed", "Blocca appena si chiude la porta", ""),
    ("auto_update", "Automatic firmware updates", "Aggiornamenti automatici del firmware", ""),
];

/// All the topics wanted: states and, if the lock is known, the entities.
fn topics(s: &Status, base: &str, prefix: &str) -> Topics {
    let mut out = Topics::new();
    if !s.paired {
        return out;
    }
    let onoff = |b: bool| if b { "ON" } else { "OFF" }.to_string();
    let mut state = |k: &str, v: String| {
        out.insert(format!("{base}/{k}"), v);
    };
    state("available", if s.reachable { "online" } else { "offline" }.into());
    let (Some(st), Some(c)) = (&s.state, &s.config) else { return out };

    // (component, key, name, other fields); the state topic is <base>/<key>
    let mut entities: Vec<(&str, String, String, Value)> = Vec::new();
    let n = |en: &str, it: &str| if s.italian { it } else { en }.to_string();
    let mut add = |component, key: &str, name: String, extra: Value| entities.push((component, key.to_string(), name, extra));

    state("lock", st.ha().into());
    add("lock", "lock", String::new(), json!({
        "payload_lock": "lock", "payload_unlock": "unlock", "payload_open": "unlatch", "optimistic": false,
        "state_locked": "locked", "state_locking": "locking", "state_unlocked": "unlocked", "state_unlocking": "unlocking",
        "state_open": "open", "state_opening": "opening", "state_jammed": "jammed",
    }));
    if let Some(b) = st.battery {
        state("battery", b.to_string());
        add("sensor", "battery", n("Battery", "Batteria"), json!({ "device_class": "battery", "unit_of_measurement": "%", "state_class": "measurement", "entity_category": "diagnostic" }));
        state("battery_charging", onoff(st.battery_charging));
        add("binary_sensor", "battery_charging", n("Battery charging", "Batteria in carica"), json!({ "device_class": "battery_charging", "entity_category": "diagnostic" }));
    }
    state("battery_low", onoff(st.battery_critical));
    add("binary_sensor", "battery_low", n("Battery low", "Batteria scarica"), json!({ "device_class": "battery", "entity_category": "diagnostic" }));
    if let Some(v) = s.voltage {
        state("voltage", format!("{v:.2}"));
        add("sensor", "voltage", n("Battery voltage", "Tensione batteria"), json!({ "device_class": "voltage", "unit_of_measurement": "V", "state_class": "measurement", "entity_category": "diagnostic" }));
    }
    if let Some(r) = s.rssi {
        state("rssi", r.to_string());
        add("sensor", "rssi", n("Bluetooth signal", "Segnale Bluetooth"), json!({ "device_class": "signal_strength", "unit_of_measurement": "dBm", "state_class": "measurement", "entity_category": "diagnostic" }));
    }
    // 0 = no sensor, 1 = turned off
    if st.door > 1 {
        state("door", match st.door { 2 => "OFF", 3 => "ON", _ => "None" }.into());
        add("binary_sensor", "door", n("Door", "Porta"), json!({ "device_class": "door" }));
    }

    let source = |x: &str| match x {
        "app" => n("app", "app"),
        "manual" => n("by hand", "a mano"),
        "button" => n("button", "pulsante"),
        "automatic" => n("automatic", "automatico"),
        "auto_lock" => n("auto lock", "blocco automatico"),
        "code" => n("code", "codice"),
        "fingerprint" => n("fingerprint", "impronta"),
        "arrow_key" => n("keypad arrow", "freccia del keypad"),
        "keypad" => "keypad".into(),
        "homekit" => "HomeKit".into(),
        "mqtt" => "MQTT".into(),
        _ => n("other", "altro"),
    };
    let action = |a: u8| match a {
        1 => n("unlocked", "sbloccata"),
        2 | 6 => n("locked", "bloccata"),
        3 => n("opened", "aperta"),
        4 | 5 => "Lock 'n' Go".into(),
        _ => n("other", "altro"),
    };
    if let Some(e) = s.log.iter().find(|e| matches!(e.kind, "lock_action" | "keypad_action") && e.result == 0) {
        state("last_access", if e.name.is_empty() { source(e.source) } else { e.name.clone() });
        state("last_access_info", json!({ "action": action(e.action), "source": source(e.source), "time": e.time }).to_string());
        add("sensor", "last_access", n("Last access", "Ultimo accesso"), json!({ "icon": "mdi:account-key", "json_attributes_topic": format!("{base}/last_access_info") }));
    }

    // --- keypad
    if c.keypad() {
        if let Some(low) = st.keypad_battery_critical {
            state("keypad_battery_low", onoff(low));
            add("binary_sensor", "keypad_battery_low", n("Keypad battery low", "Batteria keypad scarica"), json!({ "device_class": "battery", "entity_category": "diagnostic" }));
        }
        if let Some(i) = &s.keypad_info {
            state("keypad_voltage", format!("{:.2}", i.voltage));
            add("sensor", "keypad_voltage", n("Keypad battery voltage", "Tensione batteria keypad"), json!({ "device_class": "voltage", "unit_of_measurement": "V", "state_class": "measurement", "entity_category": "diagnostic" }));
            state("keypad_temperature", i.temperature.to_string());
            add("sensor", "keypad_temperature", n("Keypad temperature", "Temperatura keypad"), json!({ "device_class": "temperature", "unit_of_measurement": "°C", "state_class": "measurement", "entity_category": "diagnostic" }));
        }
        if let Some(e) = s.log.iter().find(|e| e.kind == "keypad_action") {
            // wrong codes and fingerprints are worth an automation
            state("keypad_last", match e.result { 0 => n("accepted", "accettato"), 9 => n("not allowed", "non autorizzato"), _ => n("refused", "rifiutato") });
            state("keypad_last_info", json!({ "name": e.name, "action": action(e.action), "source": source(e.source), "time": e.time }).to_string());
            add("sensor", "keypad_last", n("Keypad last use", "Ultimo uso del keypad"), json!({ "icon": "mdi:dialpad", "json_attributes_topic": format!("{base}/keypad_last_info") }));
        }
        for code in s.codes.iter().flatten() {
            let key = format!("code_{}", code.id);
            state(&key, onoff(code.enabled));
            let name = if code.name.is_empty() { code.id.to_string() } else { code.name.clone() };
            add("switch", &key, format!("{} {name}", n("Code", "Codice")), json!({ "icon": "mdi:key-variant", "entity_category": "config" }));
        }
        if let Some(k) = &s.keypad_config {
            state("keypad_led_brightness", k.led_brightness.to_string());
            add("number", "keypad_led_brightness", n("Keypad LED brightness", "Luminosità LED keypad"), json!({ "min": 0, "max": 5, "entity_category": "config" }));
            select(&mut state, &mut add, s.italian, &CHOICES[2], k.lock_action as u16, n("Keypad action", "Azione del keypad"));
            if let Some(t) = k.theft_detection {
                state("keypad_theft_detection", onoff(t != 0));
                add("switch", "keypad_theft_detection", n("Keypad theft detection", "Antifurto del keypad"), json!({ "entity_category": "config" }));
            }
        }
    }

    // --- settings of the lock: they need the PIN
    if s.pin == super::Pin::Ok {
        for (key, value, max) in s.settings() {
            let Some((_, en, it, unit)) = NAMES.iter().find(|x| x.0 == key) else { continue };
            let name = n(en, it);
            if let Some(c) = CHOICES.iter().find(|c| c.0 == key) {
                select(&mut state, &mut add, s.italian, c, value, name);
            } else if max == 1 {
                state(key, onoff(value != 0));
                add("switch", key, name, json!({ "entity_category": "config" }));
            } else {
                state(key, value.to_string());
                let mut extra = json!({ "min": 0, "max": max, "mode": "box", "entity_category": "config" });
                if !unit.is_empty() {
                    extra["unit_of_measurement"] = json!(unit);
                }
                add("number", key, name, extra);
            }
        }
    }

    // --- discovery
    let id = format!("nuki_{:08x}", c.nuki_id());
    let device = json!({
        "identifiers": [id], "manufacturer": "Nuki", "model": if c.keypad2() { "Smart Lock + Keypad 2" } else if c.keypad() { "Smart Lock + Keypad" } else { "Smart Lock" },
        "name": if c.name().is_empty() { "Nuki".to_string() } else { c.name() }, "sw_version": c.firmware(), "hw_version": c.hardware(),
    });
    let origin = json!({ "name": "Wally NukiHUB", "sw_version": env!("CARGO_PKG_VERSION") });
    for (component, key, name, mut e) in entities {
        e["name"] = if name.is_empty() { Value::Null } else { json!(name) };
        e["unique_id"] = json!(format!("{id}_{key}"));
        e["state_topic"] = json!(format!("{base}/{key}"));
        if matches!(component, "lock" | "switch" | "number" | "select") {
            e["command_topic"] = json!(format!("{base}/set/{key}"));
        }
        e["availability_topic"] = json!(format!("{base}/available"));
        e["device"] = device.clone();
        e["origin"] = origin.clone();
        out.insert(format!("{prefix}/{component}/{id}/{key}/config"), e.to_string());
    }
    out
}

fn select<'a>(state: &mut impl FnMut(&str, String), add: &mut impl FnMut(&'a str, &str, String, Value), italian: bool, c: &Choice, value: u16, name: String) {
    let list = if italian { c.2 } else { c.1 };
    let Some(v) = list.get(value as usize) else { return };
    state(c.0, v.to_string());
    add("select", c.0, name, json!({ "options": list, "entity_category": "config" }));
}

#[cfg(test)]
mod tests {
    use super::super::proto::{Code, Config, LockState};
    use super::*;

    fn status() -> Status {
        let mut raw = vec![0u8; 79];
        raw[..4].copy_from_slice(&0x5041340fu32.to_le_bytes());
        raw[4..9].copy_from_slice(b"Porta");
        raw[47] = 1;
        raw[48] = 3;
        raw[65] = 1;
        let mut state = [255u8; 21];
        state[..19].copy_from_slice(&[2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0b1010_0000, 1, 0, 2, 0, 0, 2]);
        Status {
            paired: true,
            italian: true,
            reachable: true,
            pin: super::super::Pin::Ok,
            state: Some(LockState::parse(&state).unwrap()),
            config: Some(Config::parse(raw).unwrap()),
            codes: Some(vec![Code { id: 7, code: 345678, name: "Nonna".into(), enabled: true, ..Default::default() }]),
            ..Default::default()
        }
    }

    #[test]
    fn entities() {
        let t = topics(&status(), "wally/x/nuki", "homeassistant");
        assert_eq!(t["wally/x/nuki/lock"], "locked");
        assert_eq!(t["wally/x/nuki/battery"], "80");
        assert_eq!(t["wally/x/nuki/door"], "OFF");
        assert_eq!(t["wally/x/nuki/code_7"], "ON");
        let lock = &t["homeassistant/lock/nuki_5041340f/lock/config"];
        // Wally's own composer can use the lock too
        let e = crate::discovery::parse("homeassistant/lock/nuki_5041340f/lock/config", lock).unwrap();
        assert_eq!((e.device.as_str(), e.bind.payload_lock.as_str(), e.bind.state_locked.as_str()), ("Porta", "lock", "locked"));
        assert_eq!(e.bind.payload_open, "unlatch");
        assert_eq!(e.bind.command_topic, "wally/x/nuki/set/lock");
        assert!(t["homeassistant/switch/nuki_5041340f/code_7/config"].contains("Codice Nonna"));
        assert!(t.contains_key("homeassistant/number/nuki_5041340f/led_brightness/config"));
        // the digits of a code are never published
        assert!(t.values().all(|v| !v.contains("345678")));
        // without a lock nothing is wanted: everything gets removed
        assert!(topics(&Status::default(), "b", "p").is_empty());
    }

    #[test]
    fn commands() {
        let s = status();
        let c = |k, v| command(k, v, &s).map(|c| format!("{c:?}"));
        assert_eq!(c("lock", "unlatch").as_deref(), Some("Door(3)"));
        assert_eq!(c("lock", "UNLOCK"), None);
        assert_eq!(c("lock", ""), None);
        assert_eq!(c("code_7", "OFF").as_deref(), Some("CodeEnable(7, false)"));
        assert_eq!(c("led_enabled", "ON").as_deref(), Some("Setting(\"led_enabled\", 1)"));
        assert_eq!(c("led_brightness", "4").as_deref(), Some("Setting(\"led_brightness\", 4)"));
        assert_eq!(c("keypad_lock_action", "Sblocca").as_deref(), Some("Keypad(\"lock_action\", 1)"));
        // not read from this lock: refused
        assert_eq!(c("night_mode", "ON"), None);
        assert_eq!(c("anything", "1"), None);
    }

    /// Connection to a small broker made here. Needs its own folder:
    /// `WALLY_DATA=/tmp/x cargo test -- --ignored broker`
    #[tokio::test]
    #[ignore]
    async fn broker() {
        use rumqttc::mqttbytes::v4::{self as m, Packet};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        assert!(crate::settings::test_root().is_some(), "WALLY_DATA is missing");
        std::fs::create_dir_all(paths::nuki_topics().parent().unwrap()).unwrap();
        // an entity of an old code, left by an earlier run
        std::fs::write(paths::nuki_topics(), r#"["homeassistant/switch/nuki_5041340f/code_3/config"]"#).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let gui = paths::gui_config();
        std::fs::create_dir_all(gui.parent().unwrap()).unwrap();
        std::fs::write(gui, format!("[mqtt]\nhost = \"127.0.0.1\"\nport = {}\n", listener.local_addr().unwrap().port())).unwrap();
        let broker = Broker::load().unwrap();
        let kept = std::sync::Arc::new(std::sync::Mutex::new(Topics::from([("homeassistant/switch/nuki_5041340f/code_3/config".to_string(), "{}".to_string())])));
        let topics = kept.clone();
        tokio::spawn(async move {
            let (mut c, _) = listener.accept().await.unwrap();
            let (mut buf, mut out) = (bytes::BytesMut::new(), bytes::BytesMut::new());
            while c.read_buf(&mut buf).await.unwrap_or(0) > 0 {
                while let Ok(p) = Packet::read(&mut buf, 1 << 20) {
                    match p {
                        Packet::Connect(_) => { m::ConnAck::new(m::ConnectReturnCode::Success, false).write(&mut out).unwrap(); }
                        Packet::Subscribe(s) => {
                            m::SubAck::new(s.pkid, vec![m::SubscribeReasonCode::Success(QoS::AtLeastOnce)]).write(&mut out).unwrap();
                            // first an old retained command, then a true one
                            for (retain, v) in [(true, "unlatch"), (false, "lock")] {
                                let mut p = m::Publish::new(s.filters[0].path.replace('#', "lock"), QoS::AtMostOnce, v);
                                p.retain = retain;
                                p.write(&mut out).unwrap();
                            }
                        }
                        Packet::Publish(p) => {
                            assert!(p.retain);
                            m::PubAck::new(p.pkid).write(&mut out).unwrap();
                            let mut k = topics.lock().unwrap();
                            if p.payload.is_empty() { k.remove(&p.topic); } else { k.insert(p.topic, String::from_utf8(p.payload.to_vec()).unwrap()); }
                        }
                        _ => {}
                    }
                }
                c.write_all(&out.split()).await.unwrap();
            }
        });
        let (jobs, mut rx) = mpsc::channel(8);
        let st = watch::Sender::new(status());
        let s2 = st.clone();
        let task = tokio::spawn(async move { let mut ch = s2.subscribe(); serve(&broker, &jobs, &s2, &mut ch).await });
        let has = |t: &str| kept.lock().unwrap().keys().any(|k| k.contains(t));
        assert!(matches!(rx.recv().await.unwrap().cmd, Cmd::Door(2)), "the retained command must be ignored");
        sleep(Duration::from_secs(1)).await;
        assert!(has("code_7") && has("/lock/config") && !has("code_3"));
        st.send_modify(|s| s.codes = Some(vec![]));
        sleep(Duration::from_secs(1)).await;
        assert!(!has("code_7") && has("/lock/config"));
        // unpaired: nothing is left, and the connection ends
        st.send_modify(|s| *s = Status::default());
        tokio::time::timeout(Duration::from_secs(8), task).await.unwrap().unwrap();
        assert!(kept.lock().unwrap().is_empty(), "{:?}", kept.lock().unwrap());
        assert!(left_on_broker().is_empty());
        assert!(rx.try_recv().is_err());
    }
}
