//! Composer: layout dell'app grafica, ricerca dei dispositivi su MQTT, screenshot.
//!
//! La ricerca avviene SOLO su richiesta dal browser: ci si collega al broker con un ID proprio,
//! si ascolta la discovery per qualche secondo e ci si scollega.

use crate::layout::Layout;
use crate::util::{self, ApiError, ApiResult};
use crate::{discovery, gui, settings};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use rumqttc::{AsyncClient, Event, EventLoop, Incoming, MqttOptions, QoS};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Duration;
use tokio::time::Instant;

/// Una sola ricerca (o ascolto) alla volta.
static BUSY: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

const SCAN_SECS: u64 = 12;

// ------------------------------------------------------------------ layout

/// Impronta del file, per accorgersi se un altro browser lo ha salvato nel frattempo.
fn revision(text: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(text.as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn layout_text() -> Result<String, ApiError> {
    match std::fs::read_to_string(settings::file(settings::GUI_LAYOUT)) {
        Ok(t) => Ok(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(e.into()),
    }
}

/// Controlla e salva il layout; l'app lo ricarica da sola entro un secondo.
pub fn write_layout(text: &str) -> Result<String, ApiError> {
    let layout = Layout::parse(text).map_err(ApiError::bad)?;
    let out = serde_json::to_string_pretty(&layout).map_err(|e| ApiError::internal(e.to_string()))?;
    gui::write_user_file(&settings::file(settings::GUI_LAYOUT), out.as_bytes())?;
    Ok(revision(&out))
}

pub async fn layout_get() -> ApiResult {
    let text = layout_text()?;
    let layout: Value = if text.is_empty() { Value::Null } else { serde_json::from_str(&text).unwrap_or(Value::Null) };
    let devices: Value = std::fs::read_to_string(settings::file(settings::DEVICES)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    Ok(Json(json!({ "layout": layout, "revision": revision(&text), "devices": devices })))
}

#[derive(Deserialize)]
pub struct LayoutReq {
    layout: Value,
    /// revisione da cui si è partiti; assente = sovrascrivi comunque
    revision: Option<String>,
}

pub async fn layout_set(Json(r): Json<LayoutReq>) -> ApiResult {
    if r.revision.is_some_and(|rev| layout_text().map(|t| revision(&t) != rev).unwrap_or(false)) {
        return Err(ApiError(StatusCode::CONFLICT, "il layout è stato modificato da un'altra finestra".into()));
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

/// Prepara il collegamento con i dati del broker salvati nella configurazione dell'app.
fn broker() -> Result<Broker, ApiError> {
    let text = std::fs::read_to_string(settings::file(settings::GUI_CONFIG)).unwrap_or_default();
    let cfg: toml::Value = toml::from_str(&text).map_err(|e| ApiError::internal(e.to_string()))?;
    let m = cfg.get("mqtt").cloned().unwrap_or(toml::Value::Table(Default::default()));
    let s = |k: &str| m.get(k).and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let host = s("host");
    if host.is_empty() {
        return Err(ApiError::bad("prima va impostato il broker MQTT nella pagina «App grafica»"));
    }
    let port = m.get("port").and_then(|v| v.as_integer()).and_then(|p| u16::try_from(p).ok()).unwrap_or(1883);
    // ID diverso da quello dell'app e da ogni altra ricerca: con lo stesso ID si scollegherebbero
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_micros()).unwrap_or(0);
    let mut opts = MqttOptions::new(format!("tab3-composer-{unique:x}"), host, port);
    opts.set_keep_alive(Duration::from_secs(30));
    opts.set_max_packet_size(512 * 1024, 64 * 1024);
    if !s("username").is_empty() {
        opts.set_credentials(s("username"), s("password"));
    }
    let (client, events) = AsyncClient::new(opts, 1024);
    let prefix = Some(s("discovery_prefix")).filter(|p| !p.is_empty()).unwrap_or_else(|| "homeassistant".into());
    Ok(Broker { client, events, prefix })
}

/// Prossimo evento prima della scadenza; `None` = tempo finito.
async fn next_event(events: &mut EventLoop, end: Instant) -> Result<Option<Event>, ApiError> {
    match tokio::time::timeout_at(end, events.poll()).await {
        Err(_) => Ok(None),
        Ok(Ok(e)) => Ok(Some(e)),
        Ok(Err(e)) => Err(ApiError(StatusCode::BAD_GATEWAY, format!("broker MQTT: {e}"))),
    }
}

/// Cerca i dispositivi come farebbe Home Assistant: legge le configurazioni conservate dal broker
/// e pubblica «online», a cui i dispositivi rispondono rimandando la propria.
pub async fn discover() -> ApiResult {
    let _guard = BUSY.try_lock().map_err(|_| ApiError(StatusCode::CONFLICT, "c'è già una ricerca in corso".into()))?;
    let Broker { client, mut events, prefix } = broker()?;
    let end = Instant::now() + Duration::from_secs(SCAN_SECS);
    let mut found: BTreeMap<String, discovery::Entity> = BTreeMap::new(); // topic → entità
    let mut ignored: BTreeMap<String, HashSet<String>> = BTreeMap::new(); // tipo → topic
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
                // non «retained»: il broker non lo conserva, e non si pubblica mai «offline»
                let _ = client.try_publish(format!("{prefix}/status"), QoS::AtMostOnce, false, "online");
            }
            Event::Incoming(Incoming::Publish(p)) => {
                let topic = String::from_utf8_lossy(p.topic.as_ref()).into_owned();
                let payload = String::from_utf8_lossy(&p.payload).into_owned();
                if !(topic.starts_with(&format!("{prefix}/")) && topic.ends_with("/config")) {
                    values.insert(topic, payload);
                } else if payload.trim().is_empty() {
                    found.remove(&topic); // entità cancellata
                } else if let Some(e) = discovery::parse(&topic, &payload) {
                    let t = &e.bind.availability_topic;
                    // niente caratteri jolly: è un dato scritto da altri dispositivi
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
        return Err(ApiError(StatusCode::BAD_GATEWAY, "il broker MQTT non risponde".into()));
    }

    // lo stesso uid può comparire su più topic: ne basta uno
    let mut seen = HashSet::new();
    let entities: Vec<Value> = found
        .into_values()
        .filter(|e| seen.insert(e.uid.clone()))
        .map(|e| {
            // true/false se il dispositivo dichiara la disponibilità, null se non si sa
            let online = values.get(&e.bind.availability_topic).map(|v| *v != e.bind.payload_not_available);
            let online = if e.bind.availability_topic.is_empty() { None } else { Some(online.unwrap_or(false)) };
            let mut v = serde_json::to_value(&e).unwrap_or(Value::Null);
            v["online"] = json!(online);
            v
        })
        .collect();
    let ignored: BTreeMap<String, usize> = ignored.into_iter().map(|(k, v)| (k, v.len())).collect();
    let time = util::run("date", &["+%d/%m/%Y %H:%M"]).await.unwrap_or_default().trim().to_string();
    let doc = json!({ "time": time, "entities": entities, "ignored": ignored });
    let path = settings::file(settings::DEVICES);
    if let Some(dir) = std::path::Path::new(&path).parent() {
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

/// Ascolta i topic in transito per qualche secondo (per i dispositivi senza discovery).
pub async fn listen(Json(r): Json<ListenReq>) -> ApiResult {
    const MAX_TOPICS: usize = 2000;
    let filter = if r.filter.trim().is_empty() { "#".to_string() } else { r.filter.trim().to_string() };
    let _guard = BUSY.try_lock().map_err(|_| ApiError(StatusCode::CONFLICT, "c'è già una ricerca in corso".into()))?;
    let Broker { client, mut events, .. } = broker()?;
    let end = Instant::now() + Duration::from_secs(r.seconds.clamp(2, 30));
    let mut topics: BTreeMap<String, String> = BTreeMap::new();
    let mut connected = false;
    while let Some(event) = next_event(&mut events, end).await? {
        match event {
            Event::Incoming(Incoming::ConnAck(_)) => {
                connected = true;
                client.try_subscribe(filter.clone(), QoS::AtMostOnce).map_err(|_| ApiError::bad(format!("filtro non valido: {filter}")))?;
            }
            Event::Incoming(Incoming::Publish(p)) => {
                let topic = String::from_utf8_lossy(p.topic.as_ref()).into_owned();
                if topics.len() < MAX_TOPICS || topics.contains_key(&topic) {
                    // le immagini e gli altri dati binari non servono
                    let text = match std::str::from_utf8(&p.payload) {
                        Ok(t) => t.chars().take(300).collect(),
                        Err(_) => format!("(dati binari, {} byte)", p.payload.len()),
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
        return Err(ApiError(StatusCode::BAD_GATEWAY, "il broker MQTT non risponde".into()));
    }
    let full = topics.len() >= MAX_TOPICS;
    let list: Vec<Value> = topics.into_iter().map(|(t, v)| json!({ "topic": t, "value": v })).collect();
    Ok(Json(json!({ "topics": list, "full": full })))
}

// ------------------------------------------------------------------ screenshot

/// Chiede all'app un'immagine dello schermo e la restituisce (PNG).
// Il corpo va letto anche se non serve: chiudendo la connessione con dati non letti il sistema la
// interrompe (RST) e l'immagine può arrivare tronca.
pub async fn screenshot(_body: axum::body::Bytes) -> Result<Response, ApiError> {
    let dir = settings::file(settings::GUI_CACHE);
    let (png, err) = (format!("{dir}/shot.png"), format!("{dir}/shot.error"));
    let _ = std::fs::remove_file(&png);
    let _ = std::fs::remove_file(&err);
    gui::write_user_file(&format!("{dir}/shot.request"), b"")?;
    for _ in 0..80 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        if let Ok(data) = std::fs::read(&png) {
            let _ = std::fs::remove_file(&png);
            return Ok(([(header::CONTENT_TYPE, "image/png"), (header::CACHE_CONTROL, "no-store")], data).into_response());
        }
        if let Ok(e) = std::fs::read_to_string(&err) {
            let _ = std::fs::remove_file(&err);
            return Err(ApiError::internal(format!("screenshot non riuscito: {e}")));
        }
    }
    let _ = std::fs::remove_file(format!("{dir}/shot.request"));
    Err(ApiError::internal("l'app grafica non risponde: è avviata?"))
}
