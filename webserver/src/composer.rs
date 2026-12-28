//! Composer: app layout, MQTT device search, screenshots.
//!
//! The search runs ONLY when the browser asks for it: we connect to the broker with our own ID,
//! listen to the discovery messages for a few seconds and disconnect.

use crate::layout::Layout;
use crate::util::{self, ApiError, ApiResult};
use crate::{discovery, gui, paths};
use crate::tr;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use rumqttc::{AsyncClient, Event, EventLoop, Incoming, MqttOptions, QoS};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Duration;
use tokio::time::Instant;

/// Only one search (or listen) at a time.
static BUSY: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

const SCAN_SECS: u64 = 12;

// ------------------------------------------------------------------ layout

/// Fingerprint of the file, to notice whether another browser saved it in the meantime.
fn revision(text: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(text.as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn layout_text() -> Result<String, ApiError> {
    match std::fs::read_to_string(paths::layout()) {
        Ok(t) => Ok(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(e.into()),
    }
}

/// Checks and saves the layout; the app reloads it by itself within a second.
pub fn write_layout(text: &str) -> Result<String, ApiError> {
    let layout = Layout::parse(text).map_err(ApiError::bad)?;
    let out = serde_json::to_string_pretty(&layout).map_err(|e| ApiError::internal(e.to_string()))?;
    gui::write_user_file(paths::layout(), out.as_bytes())?;
    Ok(revision(&out))
}

pub async fn layout_get() -> ApiResult {
    let text = layout_text()?;
    let layout: Value = if text.is_empty() { Value::Null } else { serde_json::from_str(&text).unwrap_or(Value::Null) };
    let devices: Value = std::fs::read_to_string(paths::devices()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    Ok(Json(json!({ "layout": layout, "revision": revision(&text), "devices": devices, "devices_old": !devices.is_null() && devices["format"] != crate::discovery::FORMAT })))
}

#[derive(Deserialize)]
pub struct LayoutReq {
    layout: Value,
    /// revision the edit started from; missing = overwrite anyway
    revision: Option<String>,
}

pub async fn layout_set(Json(r): Json<LayoutReq>) -> ApiResult {
    if r.revision.is_some_and(|rev| layout_text().map(|t| revision(&t) != rev).unwrap_or(false)) {
        return Err(ApiError(StatusCode::CONFLICT, tr!("the layout was changed from another window", "il layout è stato modificato da un'altra finestra")));
    }
    let revision = write_layout(&r.layout.to_string())?;
    Ok(Json(json!({ "ok": true, "revision": revision })))
}

// ------------------------------------------------------------------ MQTT

struct Broker {
    client: AsyncClient,
    events: EventLoop,
    prefix: String,
}

/// Prepares the connection using the broker data saved in the app configuration.
fn broker() -> Result<Broker, ApiError> {
    let text = std::fs::read_to_string(paths::gui_config()).unwrap_or_default();
    let cfg: toml::Value = toml::from_str(&text).map_err(|e| ApiError::internal(e.to_string()))?;
    let m = cfg.get("mqtt").cloned().unwrap_or(toml::Value::Table(Default::default()));
    let s = |k: &str| m.get(k).and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let host = s("host");
    if host.is_empty() {
        return Err(ApiError::bad(tr!("set up the MQTT broker first, in the «MQTT» page", "prima va impostato il broker MQTT nella pagina «MQTT»")));
    }
    let port = m.get("port").and_then(|v| v.as_integer()).and_then(|p| u16::try_from(p).ok()).unwrap_or(1883);
    // an ID different from the app's and from any other search: with the same ID they would kick each other out
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_micros()).unwrap_or(0);
    let mut opts = MqttOptions::new(format!("wally-composer-{unique:x}"), host, port);
    opts.set_keep_alive(Duration::from_secs(30));
    opts.set_max_packet_size(512 * 1024, 64 * 1024);
    if !s("username").is_empty() {
        opts.set_credentials(s("username"), s("password"));
    }
    let (client, events) = AsyncClient::new(opts, 1024);
    let prefix = Some(s("discovery_prefix")).filter(|p| !p.is_empty()).unwrap_or_else(|| "homeassistant".into());
    Ok(Broker { client, events, prefix })
}

/// Next event before the deadline; `None` = time is up.
async fn next_event(events: &mut EventLoop, end: Instant) -> Result<Option<Event>, ApiError> {
    match tokio::time::timeout_at(end, events.poll()).await {
        Err(_) => Ok(None),
        Ok(Ok(e)) => Ok(Some(e)),
        Ok(Err(e)) => Err(ApiError(StatusCode::BAD_GATEWAY, tr!("MQTT broker: {e}", "broker MQTT: {e}"))),
    }
}

/// Searches for devices like Home Assistant does: reads the configurations retained by the
/// broker and publishes «online», to which the devices reply by sending theirs again.
pub async fn discover() -> ApiResult {
    let _guard = BUSY.try_lock().map_err(|_| ApiError(StatusCode::CONFLICT, tr!("a search is already running", "c'è già una ricerca in corso")))?;
    let Broker { client, mut events, prefix } = broker()?;
    let end = Instant::now() + Duration::from_secs(SCAN_SECS);
    let mut found: BTreeMap<String, discovery::Entity> = BTreeMap::new(); // topic → entity
    let mut ignored: BTreeMap<String, HashSet<String>> = BTreeMap::new(); // kind → topics
    let mut values: HashMap<String, String> = HashMap::new();
    let mut watched: HashSet<String> = HashSet::new();
    let (mut connected, mut announced) = (false, false);

    while let Some(event) = next_event(&mut events, end).await? {
        match event {
            Event::Incoming(Incoming::ConnAck(_)) => {
                connected = true;
                for t in [format!("{prefix}/+/+/config"), format!("{prefix}/+/+/+/config")] {
                    let _ = client.try_subscribe(t, QoS::AtMostOnce);
                }
            }
            Event::Incoming(Incoming::SubAck(_)) if !announced => {
                announced = true;
                // not «retained»: the broker does not keep it, and «offline» is never published
                let _ = client.try_publish(format!("{prefix}/status"), QoS::AtMostOnce, false, "online");
            }
            Event::Incoming(Incoming::Publish(p)) => {
                let topic = String::from_utf8_lossy(p.topic.as_ref()).into_owned();
                let payload = String::from_utf8_lossy(&p.payload).into_owned();
                if !(topic.starts_with(&format!("{prefix}/")) && topic.ends_with("/config")) {
                    values.insert(topic, payload);
                } else if payload.trim().is_empty() {
                    found.remove(&topic); // entity deleted
                } else if let Some(e) = discovery::parse(&topic, &payload) {
                    let t = &e.bind.availability_topic;
                    // no wildcards: this data is written by other devices
                    if !t.is_empty() && !t.contains(['+', '#']) && watched.insert(t.clone()) {
                        let _ = client.try_subscribe(t.clone(), QoS::AtMostOnce);
                    }
                    found.insert(topic, e);
                } else {
                    let kind = topic[prefix.len() + 1..].split('/').next().unwrap_or("?").to_string();
                    ignored.entry(kind).or_default().insert(topic);
                }
            }
            _ => {}
        }
    }
    let _ = client.try_disconnect();
    let _ = tokio::time::timeout(Duration::from_millis(300), events.poll()).await;
    if !connected {
        return Err(ApiError(StatusCode::BAD_GATEWAY, tr!("the MQTT broker does not respond", "il broker MQTT non risponde")));
    }

    // the same uid can appear on several topics: one is enough
    let mut seen = HashSet::new();
    let entities: Vec<Value> = found
        .into_values()
        .filter(|e| seen.insert(e.uid.clone()))
        .map(|e| {
            // true/false if the device declares its availability, null if unknown
            let online = values.get(&e.bind.availability_topic).map(|v| *v != e.bind.payload_not_available);
            let online = if e.bind.availability_topic.is_empty() { None } else { Some(online.unwrap_or(false)) };
            let mut v = serde_json::to_value(&e).unwrap_or(Value::Null);
            v["online"] = json!(online);
            v
        })
        .collect();
    let ignored: BTreeMap<String, usize> = ignored.into_iter().map(|(k, v)| (k, v.len())).collect();
    let time = util::run("date", &["+%d/%m/%Y %H:%M"]).await.unwrap_or_default().trim().to_string();
    let doc = json!({ "format": crate::discovery::FORMAT, "time": time, "entities": entities, "ignored": ignored });
    let path = paths::devices();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    util::write_atomic(&path, doc.to_string().as_bytes(), 0o644)?;
    Ok(Json(doc))
}

#[derive(Deserialize)]
pub struct ListenReq {
    #[serde(default)]
    filter: String,
    #[serde(default)]
    seconds: u64,
}

/// Listens to the topics going by for a few seconds (for devices without discovery).
pub async fn listen(Json(r): Json<ListenReq>) -> ApiResult {
    const MAX_TOPICS: usize = 2000;
    let filter = if r.filter.trim().is_empty() { "#".to_string() } else { r.filter.trim().to_string() };
    let _guard = BUSY.try_lock().map_err(|_| ApiError(StatusCode::CONFLICT, tr!("a search is already running", "c'è già una ricerca in corso")))?;
    let Broker { client, mut events, .. } = broker()?;
    let end = Instant::now() + Duration::from_secs(r.seconds.clamp(2, 30));
    let mut topics: BTreeMap<String, String> = BTreeMap::new();
    let mut connected = false;
    while let Some(event) = next_event(&mut events, end).await? {
        match event {
            Event::Incoming(Incoming::ConnAck(_)) => {
                connected = true;
                client.try_subscribe(filter.clone(), QoS::AtMostOnce).map_err(|_| ApiError::bad(tr!("invalid filter: {filter}", "filtro non valido: {filter}")))?;
            }
            Event::Incoming(Incoming::Publish(p)) => {
                let topic = String::from_utf8_lossy(p.topic.as_ref()).into_owned();
                if topics.len() < MAX_TOPICS || topics.contains_key(&topic) {
                    // images and other binary data are not needed
                    let text = match std::str::from_utf8(&p.payload) {
                        Ok(t) => t.chars().take(300).collect(),
                        Err(_) => tr!("(binary data, {} bytes)", "(dati binari, {} byte)", p.payload.len()),
                    };
                    topics.insert(topic, text);
                }
            }
            _ => {}
        }
    }
    let _ = client.try_disconnect();
    let _ = tokio::time::timeout(Duration::from_millis(300), events.poll()).await;
    if !connected {
        return Err(ApiError(StatusCode::BAD_GATEWAY, tr!("the MQTT broker does not respond", "il broker MQTT non risponde")));
    }
    let full = topics.len() >= MAX_TOPICS;
    let list: Vec<Value> = topics.into_iter().map(|(t, v)| json!({ "topic": t, "value": v })).collect();
    Ok(Json(json!({ "topics": list, "full": full })))
}

// ------------------------------------------------------------------ screenshot

/// Asks the app for a picture of the screen and returns it (PNG).
// The body must be read even though it is not needed: closing the connection with unread data
// makes the system reset it (RST) and the image can arrive truncated.
pub async fn screenshot(_body: axum::body::Bytes) -> Result<Response, ApiError> {
    let dir = paths::run_dir();
    let (png, err) = (dir.join("shot.png"), dir.join("shot.error"));
    let _ = std::fs::remove_file(&png);
    let _ = std::fs::remove_file(&err);
    gui::write_user_file(dir.join("shot.request"), b"")?;
    for _ in 0..80 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        if let Ok(data) = std::fs::read(&png) {
            let _ = std::fs::remove_file(&png);
            return Ok(([(header::CONTENT_TYPE, "image/png"), (header::CACHE_CONTROL, "no-store")], data).into_response());
        }
        if let Ok(e) = std::fs::read_to_string(&err) {
            let _ = std::fs::remove_file(&err);
            return Err(ApiError::internal(tr!("screenshot failed: {e}", "screenshot non riuscito: {e}")));
        }
    }
    let _ = std::fs::remove_file(dir.join("shot.request"));
    Err(ApiError::internal(tr!("the display app does not respond: is it running?", "l'app grafica non risponde: è avviata?")))
}
