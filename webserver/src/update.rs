//! Aggiornamento del "firmware" (= app grafica + server web).
//!
//! Struttura sul tablet:
//!   /opt/tab3/releases/<versione>/{tab3-gui, tab3-web, manifest.json}
//!   /opt/tab3/current  → releases/<versione in uso>   (usato dai servizi)
//!   /opt/tab3/previous → numero della versione precedente (per tornare indietro)
//!
//! Pacchetto (.tar.gz) con `manifest.json`:
//!   {"version": "0.2.1", "files": {"tab3-gui": "<sha256>", "tab3-web": "<sha256>"}}
//!
//! Server degli aggiornamenti (URL base, es. http://xxx.xxx.xxx.xxx:8090/tab3):
//!   <base>/manifest.json → {"version": "0.2.1", "bundle": "tab3-0.2.1.tar.gz", "sha256": "<sha256 del pacchetto>"}
//!   <base>/<bundle>
//!
//! L'attivazione è fatta da uno script separato (sopravvive al riavvio del server): cambia il
//! collegamento `current`, riavvia i servizi e, se la nuova versione non risponde entro 30 s,
//! torna alla precedente.

use crate::settings::{self, Settings};
use crate::util::{self, ok, ApiError, ApiResult};
use axum::extract::Multipart;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::sync::Mutex;

const BASE: &str = "/opt/tab3";
const REQUIRED: [&str; 2] = ["tab3-gui", "tab3-web"];
pub const DEFAULT_PORT: u16 = 8090;

#[derive(Default)]
struct UpdState {
    last_check: Option<String>,
    available: Option<Value>,
    last_error: Option<String>,
    busy: bool,
}

static STATE: Mutex<UpdState> = Mutex::new(UpdState { last_check: None, available: None, last_error: None, busy: false });

fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

fn now() -> String {
    std::process::Command::new("date")
        .arg("+%Y-%m-%d %H:%M:%S")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

fn log(msg: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open("/var/log/tab3-update.log") {
        let _ = writeln!(f, "{} {msg}", now());
    }
    println!("aggiornamento: {msg}");
}

/// Versione in uso: nome della cartella puntata da /opt/tab3/current.
pub fn current_version() -> String {
    std::fs::read_link(format!("{BASE}/current"))
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| format!("{} (sviluppo)", env!("CARGO_PKG_VERSION")))
}

fn previous_version() -> Option<String> {
    let v = util::read(&format!("{BASE}/previous"));
    (!v.is_empty() && std::path::Path::new(&format!("{BASE}/releases/{v}")).is_dir()).then_some(v)
}

fn releases() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(format!("{BASE}/releases"))
        .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !n.starts_with('.')).collect())
        .unwrap_or_default();
    v.sort_by(|a, b| version_key(a).cmp(&version_key(b)));
    v
}

/// Confronto numerico delle versioni ("0.10.0" > "0.9.3").
fn version_key(v: &str) -> Vec<u64> {
    v.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).filter_map(|s| s.parse().ok()).collect()
}

fn valid_version(v: &str) -> bool {
    !v.is_empty() && v.len() <= 32 && v.chars().all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c)) && !v.starts_with('.')
}

/// URL base del server: un IP/nome diventa http://<ip>:8090/tab3
pub fn server_base(s: &str) -> Option<String> {
    let s = s.trim().trim_end_matches('/');
    if s.is_empty() {
        None
    } else if s.contains("://") {
        Some(s.to_string())
    } else if s.contains(':') || s.contains('/') {
        Some(format!("http://{s}"))
    } else {
        Some(format!("http://{s}:{DEFAULT_PORT}/tab3"))
    }
}

// ------------------------------------------------------------------ API

pub async fn info() -> ApiResult {
    let s = settings::load();
    let st = STATE.lock().unwrap();
    Ok(Json(json!({
        "current": current_version(),
        "previous": previous_version(),
        "releases": releases(),
        "settings": s,
        "server_url": server_base(&s.update_server),
        "last_check": st.last_check,
        "available": st.available,
        "last_error": st.last_error,
        "busy": st.busy,
    })))
}

pub async fn settings_set(Json(new): Json<Settings>) -> ApiResult {
    let mut s = settings::load();
    s.update_server = new.update_server.trim().to_string();
    s.auto_update = new.auto_update;
    s.check_hours = new.check_hours.clamp(1, 168);
    settings::save(&s)?;
    ok()
}

fn fetch(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    let mut resp = ureq::get(url).call().map_err(|e| format!("{url}: {e}"))?;
    let mut data = Vec::new();
    resp.body_mut().as_reader().take(limit).read_to_end(&mut data).map_err(|e| e.to_string())?;
    Ok(data)
}

/// Legge il manifest remoto; restituisce `Some(manifest)` se c'è una versione più nuova.
fn check_blocking() -> Result<Option<Value>, String> {
    let s = settings::load();
    let base = server_base(&s.update_server).ok_or("indirizzo del server non impostato")?;
    let data = fetch(&format!("{base}/manifest.json"), 64 * 1024)?;
    let m: Value = serde_json::from_slice(&data).map_err(|e| format!("manifest non valido: {e}"))?;
    let ver = m["version"].as_str().ok_or("manifest senza 'version'")?;
    if !valid_version(ver) || m["bundle"].as_str().is_none() || m["sha256"].as_str().is_none() {
        return Err("manifest incompleto (servono version, bundle, sha256)".into());
    }
    let newer = version_key(ver) > version_key(&current_version());
    Ok(newer.then_some(m))
}

pub async fn check() -> ApiResult {
    let res = tokio::task::spawn_blocking(check_blocking).await.map_err(|e| ApiError::internal(e.to_string()))?;
    let mut st = STATE.lock().unwrap();
    st.last_check = Some(now());
    match res {
        Ok(avail) => {
            st.available = avail.clone();
            st.last_error = None;
            Ok(Json(json!({ "ok": true, "available": avail })))
        }
        Err(e) => {
            st.last_error = Some(e.clone());
            Err(ApiError::internal(e))
        }
    }
}

/// Scarica dal server e installa la versione disponibile.
fn install_remote_blocking() -> Result<String, String> {
    let m = check_blocking()?.ok_or("nessuna versione più recente sul server")?;
    let base = server_base(&settings::load().update_server).ok_or("server non impostato")?;
    let bundle = m["bundle"].as_str().unwrap();
    if bundle.contains('/') || bundle.contains("..") {
        return Err("nome del pacchetto non valido".into());
    }
    log(&format!("download {base}/{bundle}"));
    let data = fetch(&format!("{base}/{bundle}"), 128 * 1024 * 1024)?;
    let hash = sha256_hex(&data);
    if !hash.eq_ignore_ascii_case(m["sha256"].as_str().unwrap()) {
        return Err(format!("SHA-256 del pacchetto errato ({hash})"));
    }
    install_bundle(&data)
}

fn set_busy(b: bool) -> Result<(), ApiError> {
    let mut st = STATE.lock().unwrap();
    if b && st.busy {
        return Err(ApiError::bad("un aggiornamento è già in corso"));
    }
    st.busy = b;
    Ok(())
}

pub async fn install_remote() -> ApiResult {
    set_busy(true)?;
    let res = tokio::task::spawn_blocking(install_remote_blocking).await.map_err(|e| ApiError::internal(e.to_string()));
    set_busy(false)?;
    match res? {
        Ok(v) => Ok(Json(json!({ "ok": true, "version": v }))),
        Err(e) => {
            log(&format!("errore: {e}"));
            STATE.lock().unwrap().last_error = Some(e.clone());
            Err(ApiError::internal(e))
        }
    }
}

pub async fn upload(mut mp: Multipart) -> ApiResult {
    let mut data = None;
    while let Some(field) = mp.next_field().await.map_err(|e| ApiError::bad(e.to_string()))? {
        if field.name() == Some("file") {
            data = Some(field.bytes().await.map_err(|e| ApiError::bad(e.to_string()))?);
        }
    }
    let data = data.ok_or_else(|| ApiError::bad("nessun file ricevuto"))?;
    set_busy(true)?;
    let res = tokio::task::spawn_blocking(move || install_bundle(&data)).await.map_err(|e| ApiError::internal(e.to_string()));
    set_busy(false)?;
    match res? {
        Ok(v) => Ok(Json(json!({ "ok": true, "version": v }))),
        Err(e) => {
            log(&format!("errore pacchetto caricato: {e}"));
            Err(ApiError::bad(e))
        }
    }
}

#[derive(Deserialize)]
pub struct ActivateReq {
    version: String,
}

/// Torna alla versione precedente (o a una versione installata a scelta).
pub async fn rollback(body: Option<Json<ActivateReq>>) -> ApiResult {
    let target = match body {
        Some(Json(r)) => r.version,
        None => previous_version().ok_or_else(|| ApiError::bad("nessuna versione precedente"))?,
    };
    if !valid_version(&target) || !std::path::Path::new(&format!("{BASE}/releases/{target}")).is_dir() {
        return Err(ApiError::bad("versione non installata"));
    }
    if target == current_version() {
        return Err(ApiError::bad("è già la versione in uso"));
    }
    log(&format!("ritorno manuale alla versione {target}"));
    activate(&target).map_err(ApiError::internal)?;
    ok()
}

// ------------------------------------------------------------------ installazione

/// Estrae e verifica il pacchetto, poi attiva la nuova versione. Restituisce la versione.
fn install_bundle(data: &[u8]) -> Result<String, String> {
    use std::os::unix::fs::PermissionsExt;
    let incoming = format!("{BASE}/releases/.incoming");
    let _ = std::fs::remove_dir_all(&incoming);
    std::fs::create_dir_all(&incoming).map_err(|e| e.to_string())?;

    let gz = flate2::read::GzDecoder::new(data);
    let mut archive = tar::Archive::new(gz);
    for entry in archive.entries().map_err(|e| format!("pacchetto non valido: {e}"))? {
        let mut entry = entry.map_err(|e| format!("pacchetto non valido: {e}"))?;
        let path = entry.path().map_err(|e| e.to_string())?.into_owned();
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        // solo file in radice, niente percorsi
        if !entry.header().entry_type().is_file() || name.is_empty() || name.starts_with('.') {
            continue;
        }
        entry.unpack(format!("{incoming}/{name}")).map_err(|e| e.to_string())?;
    }

    let manifest: Value = serde_json::from_str(&std::fs::read_to_string(format!("{incoming}/manifest.json")).map_err(|_| "manca manifest.json nel pacchetto")?)
        .map_err(|e| format!("manifest.json non valido: {e}"))?;
    let version = manifest["version"].as_str().ok_or("manifest senza 'version'")?.to_string();
    if !valid_version(&version) {
        return Err("numero di versione non valido".into());
    }
    let files = manifest["files"].as_object().ok_or("manifest senza 'files'")?;
    for req in REQUIRED {
        if !files.contains_key(req) {
            return Err(format!("nel pacchetto manca {req}"));
        }
    }
    for (name, hash) in files {
        let path = format!("{incoming}/{name}");
        let content = std::fs::read(&path).map_err(|_| format!("file {name} mancante"))?;
        let h = sha256_hex(&content);
        if !hash.as_str().is_some_and(|x| x.eq_ignore_ascii_case(&h)) {
            return Err(format!("SHA-256 di {name} non corrisponde"));
        }
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    }
    if version == current_version() {
        let _ = std::fs::remove_dir_all(&incoming);
        return Err(format!("la versione {version} è già in uso"));
    }

    let dest = format!("{BASE}/releases/{version}");
    let _ = std::fs::remove_dir_all(&dest);
    std::fs::rename(&incoming, &dest).map_err(|e| e.to_string())?;
    log(&format!("installata la versione {version}"));
    activate(&version)?;
    Ok(version)
}

const APPLY_SCRIPT: &str = r#"#!/bin/sh
# Attivazione di una versione di tab3 (scritto da tab3-web). Argomenti: NUOVA PRECEDENTE PORTA
NEW="$1"; PREV="$2"; PORT="$3"; B=/opt/tab3
log() { echo "$(date '+%Y-%m-%d %H:%M:%S') $*" >> /var/log/tab3-update.log; }
switch() { ln -sfn "releases/$1" "$B/current"; }
restart() { rc-service tab3-gui restart >/dev/null 2>&1; rc-service tab3-web restart >/dev/null 2>&1; }

sleep 1
ip link set lo up 2>/dev/null   # il controllo usa 127.0.0.1
log "attivazione $NEW (precedente: ${PREV:-nessuna})"
switch "$NEW"
restart
sleep 20
ok=1
wget -q -T 5 -O - "http://127.0.0.1:$PORT/api/version" 2>/dev/null | grep -q "\"$NEW\"" || { ok=0; log "il server web non risponde con la versione $NEW"; }
p1=$(pidof tab3-gui); sleep 10; p2=$(pidof tab3-gui)
if [ -z "$p1" ] || [ "$p1" != "$p2" ]; then ok=0; log "l'app grafica non resta avviata"; fi

if [ "$ok" = 1 ]; then
    [ -n "$PREV" ] && echo "$PREV" > "$B/previous"
    # tiene solo la versione attuale e la precedente
    for d in "$B"/releases/*; do
        v=$(basename "$d"); [ "$v" = "$NEW" ] || [ "$v" = "$PREV" ] || rm -rf "$d"
    done
    log "versione $NEW attiva"
elif [ -n "$PREV" ] && [ -d "$B/releases/$PREV" ]; then
    log "ritorno automatico alla versione $PREV"
    switch "$PREV"
    restart
else
    log "nessuna versione precedente a cui tornare"
fi
"#;

/// Avvia lo script di attivazione in una sessione separata.
fn activate(version: &str) -> Result<(), String> {
    let prev = std::fs::read_link(format!("{BASE}/current"))
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_default();
    let script = "/run/tab3-apply.sh";
    std::fs::write(script, APPLY_SCRIPT).map_err(|e| e.to_string())?;
    let port = settings::load().port.to_string();
    std::process::Command::new("setsid")
        .args(["sh", script, version, &prev, &port])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Controllo automatico periodico.
pub async fn auto_loop() {
    tokio::time::sleep(std::time::Duration::from_secs(120)).await;
    loop {
        let s = settings::load();
        if s.auto_update && !s.update_server.is_empty() {
            let busy = STATE.lock().unwrap().busy;
            if !busy {
                match tokio::task::spawn_blocking(check_blocking).await {
                    Ok(Ok(Some(m))) => {
                        log(&format!("trovata la versione {} sul server", m["version"]));
                        let _ = install_remote().await;
                    }
                    Ok(Ok(None)) => {
                        let mut st = STATE.lock().unwrap();
                        st.last_check = Some(now());
                        st.available = None;
                        st.last_error = None;
                    }
                    Ok(Err(e)) => {
                        let mut st = STATE.lock().unwrap();
                        st.last_check = Some(now());
                        st.last_error = Some(e);
                    }
                    Err(_) => {}
                }
            }
        }
        tokio::time::sleep(std::time::Duration::from_secs(s.check_hours.max(1) as u64 * 3600)).await;
    }
}
