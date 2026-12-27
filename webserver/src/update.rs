//! Update of the "firmware" (= display app + web panel).
//!
//! Layout on the tablet (see `paths`):
//!   /opt/wally/releases/<version>/{wally-gui, wally-web, setup.sh, ..., manifest.json}
//!   /opt/wally/current  → releases/<version in use>   (used by the services)
//!   /opt/wally/previous → number of the previous version (to go back)
//!
//! Package (.tar.gz) with `manifest.json`:
//!   {"version": "0.6.0", "files": {"wally-gui": "<sha256>", "wally-web": "<sha256>", ...}}
//!
//! Update server (base URL, e.g. http://xxx.xxx.xxx.xxx:8090/wally):
//!   <base>/manifest.json → {"version": "0.6.0", "bundle": "wally-0.6.0.tar.gz", "sha256": "<sha256 of the package>"}
//!   <base>/<bundle>
//!
//! Activation is done by a separate script (it survives the restart of the server): it changes
//! the `current` link, restarts the services and, if the new version does not answer within
//! 30 s, goes back to the previous one.
//!
//! Transition from "tab3" (before 0.6.0): the packages also contain `tab3-gui` and `tab3-web`,
//! copies of the new programs, because the old web panels require them. Once such a package is
//! active, `migrate_later` moves the tablet to the new paths and names with `setup.sh --migrate`.

use crate::paths;
use crate::settings::{self, Settings};
use crate::tr;
use crate::util::{self, ok, ApiError, ApiResult};
use axum::extract::Multipart;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::sync::Mutex;

pub const DEFAULT_PORT: u16 = 8090;
/// Paths tried on the server when only its IP is given: the second one is the old name.
const SERVER_PATHS: [&str; 2] = ["wally", "tab3"];

#[derive(Default)]
struct UpdState {
    last_check: Option<String>,
    available: Option<Value>,
    last_error: Option<String>,
    busy: bool,
}

static STATE: Mutex<UpdState> = Mutex::new(UpdState { last_check: None, available: None, last_error: None, busy: false });

fn base() -> &'static str {
    paths::opt()
}

/// Programs that every package must contain (the names are also those of the services).
fn required() -> [&'static str; 2] {
    [paths::gui_service(), paths::web_service()]
}

/// Files of the package that are not needed here: the copies with the old names are only for
/// the tablets that have not been moved to the new names yet.
fn skipped(name: &str) -> bool {
    !paths::legacy() && (name == paths::old::GUI_SERVICE || name == paths::old::WEB_SERVICE)
}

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

pub fn log(msg: &str) {
    use std::io::Write;
    let path = paths::log("update");
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{} {msg}", now());
    }
    println!("update: {msg}");
}

/// Version in use: name of the folder pointed to by <opt>/current.
pub fn current_version() -> String {
    std::fs::read_link(format!("{}/current", base()))
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| format!("{} (development)", env!("CARGO_PKG_VERSION")))
}

fn previous_version() -> Option<String> {
    let v = util::read(&format!("{}/previous", base()));
    (!v.is_empty() && std::path::Path::new(&format!("{}/releases/{v}", base())).is_dir()).then_some(v)
}

fn releases() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(format!("{}/releases", base()))
        .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !n.starts_with('.')).collect())
        .unwrap_or_default();
    v.sort_by(|a, b| version_key(a).cmp(&version_key(b)));
    v
}

/// Numeric comparison of versions ("0.10.0" > "0.9.3").
fn version_key(v: &str) -> Vec<u64> {
    v.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).filter_map(|s| s.parse().ok()).collect()
}

fn valid_version(v: &str) -> bool {
    !v.is_empty() && v.len() <= 32 && v.chars().all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c)) && !v.starts_with('.')
}

/// Base URLs to try: an IP/name becomes http://<ip>:8090/wally, then http://<ip>:8090/tab3.
fn server_bases(s: &str) -> Vec<String> {
    let s = s.trim().trim_end_matches('/');
    if s.is_empty() {
        vec![]
    } else if s.contains("://") {
        vec![s.to_string()]
    } else if s.contains(':') || s.contains('/') {
        vec![format!("http://{s}")]
    } else {
        SERVER_PATHS.iter().map(|p| format!("http://{s}:{DEFAULT_PORT}/{p}")).collect()
    }
}

/// Base URL shown in the panel.
pub fn server_base(s: &str) -> Option<String> {
    server_bases(s).into_iter().next()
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

/// Reads the remote manifest; returns the base URL that answered and, if there is a newer
/// version, its manifest.
fn check_blocking() -> Result<(String, Option<Value>), String> {
    let s = settings::load();
    let bases = server_bases(&s.update_server);
    if bases.is_empty() {
        return Err(tr!("server address not set", "indirizzo del server non impostato"));
    }
    let mut error = String::new();
    for base in bases {
        let data = match fetch(&format!("{base}/manifest.json"), 64 * 1024) {
            Ok(d) => d,
            Err(e) => {
                if error.is_empty() {
                    error = e;
                }
                continue;
            }
        };
        let m: Value = serde_json::from_slice(&data).map_err(|e| tr!("invalid manifest: {e}", "manifest non valido: {e}"))?;
        let ver = m["version"].as_str().ok_or_else(|| tr!("manifest without 'version'", "manifest senza 'version'"))?;
        if !valid_version(ver) || m["bundle"].as_str().is_none() || m["sha256"].as_str().is_none() {
            return Err(tr!("incomplete manifest (version, bundle and sha256 are needed)", "manifest incompleto (servono version, bundle, sha256)"));
        }
        let newer = version_key(ver) > version_key(&current_version());
        return Ok((base, newer.then_some(m)));
    }
    Err(error)
}

pub async fn check() -> ApiResult {
    let res = util::blocking(check_blocking).await.map_err(|e| ApiError::internal(e.to_string()))?;
    let mut st = STATE.lock().unwrap();
    st.last_check = Some(now());
    match res {
        Ok((_, avail)) => {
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

/// Downloads the available version from the server and installs it.
fn install_remote_blocking() -> Result<String, String> {
    let (base, m) = check_blocking()?;
    let m = m.ok_or_else(|| tr!("no newer version on the server", "nessuna versione più recente sul server"))?;
    let bundle = m["bundle"].as_str().unwrap();
    if bundle.contains('/') || bundle.contains("..") {
        return Err(tr!("invalid package name", "nome del pacchetto non valido"));
    }
    log(&format!("download {base}/{bundle}"));
    let data = fetch(&format!("{base}/{bundle}"), 128 * 1024 * 1024)?;
    let hash = sha256_hex(&data);
    if !hash.eq_ignore_ascii_case(m["sha256"].as_str().unwrap()) {
        return Err(tr!("wrong SHA-256 of the package ({hash})", "SHA-256 del pacchetto errato ({hash})"));
    }
    install_bundle(&data)
}

fn set_busy(b: bool) -> Result<(), ApiError> {
    let mut st = STATE.lock().unwrap();
    if b && st.busy {
        return Err(ApiError::bad(tr!("an update is already running", "un aggiornamento è già in corso")));
    }
    st.busy = b;
    Ok(())
}

pub async fn install_remote() -> ApiResult {
    set_busy(true)?;
    let res = util::blocking(install_remote_blocking).await.map_err(|e| ApiError::internal(e.to_string()));
    set_busy(false)?;
    match res? {
        Ok(v) => Ok(Json(json!({ "ok": true, "version": v }))),
        Err(e) => {
            log(&format!("error: {e}"));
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
    let data = data.ok_or_else(|| ApiError::bad(tr!("no file received", "nessun file ricevuto")))?;
    set_busy(true)?;
    let res = util::blocking(move || install_bundle(&data)).await.map_err(|e| ApiError::internal(e.to_string()));
    set_busy(false)?;
    match res? {
        Ok(v) => Ok(Json(json!({ "ok": true, "version": v }))),
        Err(e) => {
            log(&format!("error in the uploaded package: {e}"));
            Err(ApiError::bad(e))
        }
    }
}

#[derive(Deserialize)]
pub struct ActivateReq {
    version: String,
}

/// Goes back to the previous version (or to an installed version of choice).
pub async fn rollback(body: Option<Json<ActivateReq>>) -> ApiResult {
    let target = match body {
        Some(Json(r)) => r.version,
        None => previous_version().ok_or_else(|| ApiError::bad(tr!("no previous version", "nessuna versione precedente")))?,
    };
    // a version without the programs with the current names cannot run here
    if !valid_version(&target) || !std::path::Path::new(&format!("{}/releases/{target}/{}", base(), paths::gui_service())).is_file() {
        return Err(ApiError::bad(tr!("version not installed", "versione non installata")));
    }
    if target == current_version() {
        return Err(ApiError::bad(tr!("it is already the version in use", "è già la versione in uso")));
    }
    log(&format!("manual return to version {target}"));
    activate(&target).map_err(ApiError::internal)?;
    ok()
}

// ------------------------------------------------------------------ installation

/// Extracts and checks the package, then activates the new version. Returns the version.
fn install_bundle(data: &[u8]) -> Result<String, String> {
    use std::os::unix::fs::PermissionsExt;
    let base = base();
    let incoming = format!("{base}/releases/.incoming");
    let _ = std::fs::remove_dir_all(&incoming);
    std::fs::create_dir_all(&incoming).map_err(|e| e.to_string())?;

    let invalid = |e: std::io::Error| tr!("invalid package: {e}", "pacchetto non valido: {e}");
    let gz = flate2::read::GzDecoder::new(data);
    let mut archive = tar::Archive::new(gz);
    for entry in archive.entries().map_err(invalid)? {
        let mut entry = entry.map_err(invalid)?;
        let path = entry.path().map_err(|e| e.to_string())?.into_owned();
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        // only files in the root, no paths
        if !entry.header().entry_type().is_file() || name.is_empty() || name.starts_with('.') || skipped(&name) {
            continue;
        }
        entry.unpack(format!("{incoming}/{name}")).map_err(|e| e.to_string())?;
    }

    let manifest: Value = serde_json::from_str(&std::fs::read_to_string(format!("{incoming}/manifest.json")).map_err(|_| tr!("manifest.json is missing from the package", "manca manifest.json nel pacchetto"))?)
        .map_err(|e| tr!("invalid manifest.json: {e}", "manifest.json non valido: {e}"))?;
    let version = manifest["version"].as_str().ok_or_else(|| tr!("manifest without 'version'", "manifest senza 'version'"))?.to_string();
    if !valid_version(&version) {
        return Err(tr!("invalid version number", "numero di versione non valido"));
    }
    let files = manifest["files"].as_object().ok_or_else(|| tr!("manifest without 'files'", "manifest senza 'files'"))?;
    for req in required() {
        if !files.contains_key(req) {
            return Err(tr!("{req} is missing from the package", "nel pacchetto manca {req}"));
        }
    }
    for (name, hash) in files.iter().filter(|(n, _)| !skipped(n)) {
        let path = format!("{incoming}/{name}");
        let content = std::fs::read(&path).map_err(|_| tr!("file {name} missing", "file {name} mancante"))?;
        let h = sha256_hex(&content);
        if !hash.as_str().is_some_and(|x| x.eq_ignore_ascii_case(&h)) {
            return Err(tr!("SHA-256 of {name} does not match", "SHA-256 di {name} non corrisponde"));
        }
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    }
    if version == current_version() {
        let _ = std::fs::remove_dir_all(&incoming);
        return Err(tr!("version {version} is already in use", "la versione {version} è già in uso"));
    }

    let dest = format!("{base}/releases/{version}");
    let _ = std::fs::remove_dir_all(&dest);
    std::fs::rename(&incoming, &dest).map_err(|e| e.to_string())?;
    log(&format!("installed version {version}"));
    activate(&version)?;
    Ok(version)
}

const APPLY_SCRIPT: &str = r#"#!/bin/sh
# Activation of a Wally version (written by the web panel).
# Arguments: NEW PREVIOUS PORT BASE GUI-SERVICE WEB-SERVICE LOG REFRESH
NEW="$1"; PREV="$2"; PORT="$3"; B="$4"; GUI="$5"; WEB="$6"; LOG="$7"; REFRESH="$8"
log() { echo "$(date '+%Y-%m-%d %H:%M:%S') $*" >> "$LOG"; }
switch() {
    ln -sfn "releases/$1" "$B/current"
    # services, udev rule and sudo rule of that version
    [ "$REFRESH" = 1 ] && [ -f "$B/current/setup.sh" ] && sh "$B/current/setup.sh" --refresh >> "$LOG" 2>&1
}
restart() { rc-service "$GUI" restart >/dev/null 2>&1; rc-service "$WEB" restart >/dev/null 2>&1; }

sleep 1
ip link set lo up 2>/dev/null   # the check uses 127.0.0.1
log "activating $NEW (previous: ${PREV:-none})"
switch "$NEW"
restart
sleep 20
ok=1
wget -q -T 5 -O - "http://127.0.0.1:$PORT/api/version" 2>/dev/null | grep -q "\"$NEW\"" || { ok=0; log "the web panel does not answer with version $NEW"; }
p1=$(pidof "$GUI"); sleep 10; p2=$(pidof "$GUI")
if [ -z "$p1" ] || [ "$p1" != "$p2" ]; then ok=0; log "the display app does not keep running"; fi

if [ "$ok" = 1 ]; then
    [ -n "$PREV" ] && echo "$PREV" > "$B/previous"
    # keeps only the current and the previous version
    for d in "$B"/releases/*; do
        v=$(basename "$d"); [ "$v" = "$NEW" ] || [ "$v" = "$PREV" ] || rm -rf "$d"
    done
    log "version $NEW active"
elif [ -n "$PREV" ] && [ -d "$B/releases/$PREV" ]; then
    log "automatic return to version $PREV"
    switch "$PREV"
    restart
else
    log "no previous version to go back to"
fi
"#;

/// Starts the activation script in a separate session.
fn activate(version: &str) -> Result<(), String> {
    let base = base();
    let prev = std::fs::read_link(format!("{base}/current"))
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_default();
    // in /run (only root can write there), not in /run/wally, which the app user can change
    let script = if paths::legacy() { "/run/tab3-apply.sh" } else { "/run/wally-apply.sh" };
    std::fs::write(script, APPLY_SCRIPT).map_err(|e| e.to_string())?;
    let port = settings::load().port.to_string();
    let log = paths::log("update").to_string_lossy().into_owned();
    let refresh = if paths::legacy() { "0" } else { "1" };
    std::process::Command::new("setsid")
        .args(["sh", script, version, &prev, &port, base, paths::gui_service(), paths::web_service(), &log, refresh])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Periodic automatic check.
pub async fn auto_loop() {
    tokio::time::sleep(std::time::Duration::from_secs(120)).await;
    loop {
        let s = settings::load();
        if s.auto_update && !s.update_server.is_empty() {
            let busy = STATE.lock().unwrap().busy;
            if !busy {
                match tokio::task::spawn_blocking(check_blocking).await {
                    Ok(Ok((_, Some(m)))) => {
                        log(&format!("found version {} on the server", m["version"]));
                        let _ = install_remote().await;
                    }
                    Ok(Ok((_, None))) => {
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

// ------------------------------------------------------------------ move from "tab3"

/// On a "tab3" installation that is running this version, moves the tablet to the new paths,
/// names and user (see `paths` and deploy/setup.sh). Does nothing on the other installations.
pub async fn migrate_later() {
    if !paths::legacy() {
        return;
    }
    let release = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf()));
    let Some(release) = release.filter(|d| d.join("setup.sh").is_file() && d.join(paths::GUI_SERVICE).is_file()) else {
        log("tab3 installation without setup.sh: it is not moved to the new paths");
        return;
    };
    let failed = format!("{}/migration-failed", paths::old::ETC);
    if std::path::Path::new(&failed).exists() {
        log(&format!("move to /var/lib/wally skipped: it already failed once (delete {failed} to try again)"));
        return;
    }
    // the activation script of the old version checks this one for about 35 s: wait for it
    tokio::time::sleep(std::time::Duration::from_secs(90)).await;
    let version = release.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if current_version() != version {
        return; // the old version came back
    }
    log(&format!("moving the tablet to the new paths and names (version {version})"));
    let setup = release.join("setup.sh");
    let res = std::process::Command::new("setsid")
        .args(["sh", &setup.to_string_lossy(), "--migrate"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    if let Err(e) = res {
        log(&format!("setup.sh: {e}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_addresses() {
        assert_eq!(server_bases("xxx.xxx.xxx.xxx"), ["http://xxx.xxx.xxx.xxx:8090/wally", "http://xxx.xxx.xxx.xxx:8090/tab3"]);
        assert_eq!(server_bases("xxx.xxx.xxx.xxx:9000/fw/"), ["http://xxx.xxx.xxx.xxx:9000/fw"]);
        assert_eq!(server_bases("https://x/y"), ["https://x/y"]);
        assert!(server_bases(" ").is_empty());
    }
}
