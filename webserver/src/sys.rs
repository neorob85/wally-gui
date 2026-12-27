//! Impostazioni e stato del sistema.

use crate::settings;
use crate::util::{self, ok, run, ApiError, ApiResult};
use axum::extract::{Path, Query};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Mutex;

// ------------------------------------------------------------------ stato generale

static CPU_LAST: Mutex<Option<(u64, u64)>> = Mutex::new(None);

/// Uso della CPU (%) dall'ultima chiamata, da /proc/stat.
fn cpu_percent() -> f64 {
    let stat = util::read("/proc/stat");
    let Some(line) = stat.lines().next() else { return 0.0 };
    let v: Vec<u64> = line.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
    if v.len() < 5 {
        return 0.0;
    }
    let idle = v[3] + v[4];
    let total: u64 = v.iter().sum();
    let mut last = CPU_LAST.lock().unwrap();
    let pct = match *last {
        Some((li, lt)) if total > lt => 100.0 * (1.0 - (idle - li) as f64 / (total - lt) as f64),
        _ => 0.0,
    };
    *last = Some((idle, total));
    pct.clamp(0.0, 100.0)
}

fn meminfo() -> HashMap<String, u64> {
    util::read("/proc/meminfo")
        .lines()
        .filter_map(|l| {
            let (k, v) = l.split_once(':')?;
            Some((k.to_string(), v.split_whitespace().next()?.parse::<u64>().ok()? * 1024))
        })
        .collect()
}

fn disk(path: &str) -> Value {
    // busybox df -k: Filesystem 1K-blocks Used Available Use% Mounted
    let out = std::process::Command::new("df").args(["-k", path]).output().ok();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    if let Some(line) = text.lines().nth(1) {
        let f: Vec<u64> = line.split_whitespace().skip(1).take(3).filter_map(|x| x.parse().ok()).collect();
        if f.len() == 3 {
            return json!({ "total": f[0] * 1024, "used": f[1] * 1024, "free": f[2] * 1024 });
        }
    }
    Value::Null
}

fn battery() -> Value {
    let Ok(dir) = std::fs::read_dir("/sys/class/power_supply") else { return Value::Null };
    let mut bat = Value::Null;
    let mut charger = false;
    for d in dir.flatten() {
        let p = d.path().to_string_lossy().into_owned();
        let r = |f: &str| util::read(&format!("{p}/{f}"));
        match r("type").as_str() {
            "Battery" => {
                bat = json!({
                    "capacity": r("capacity").parse::<i64>().ok(),
                    "status": r("status"),
                    "health": r("health"),
                    "voltage": r("voltage_now").parse::<f64>().ok().map(|v| v / 1e6),
                    "current": r("current_now").parse::<f64>().ok().map(|v| v / 1e3),
                    "temp": r("temp").parse::<f64>().ok().map(|v| v / 10.0),
                })
            }
            "Mains" | "USB" => charger |= r("online") == "1",
            _ => {}
        }
    }
    if let Value::Object(m) = &mut bat {
        m.insert("charger".into(), json!(charger));
    }
    bat
}

fn cpu_temp() -> Option<f64> {
    for i in 0..8 {
        let base = format!("/sys/class/thermal/thermal_zone{i}");
        let t = util::read(&format!("{base}/type"));
        if t.is_empty() {
            break;
        }
        if t.contains("cpu") {
            return util::read_num(&format!("{base}/temp")).map(|v| v / 1000.0);
        }
    }
    None
}

fn os_name() -> String {
    util::read("/etc/os-release")
        .lines()
        .find_map(|l| l.strip_prefix("PRETTY_NAME=").map(|v| v.trim_matches('"').to_string()))
        .unwrap_or_default()
}

pub fn hostname() -> String {
    util::read("/proc/sys/kernel/hostname")
}

async fn pidof(name: &str) -> Option<String> {
    run("pidof", &[name]).await.ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

pub async fn status() -> ApiResult {
    let mem = meminfo();
    let uptime = util::read("/proc/uptime").split_whitespace().next().and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0);
    let load: Vec<f64> = util::read("/proc/loadavg").split_whitespace().take(3).filter_map(|x| x.parse().ok()).collect();
    let wifi = crate::wifi::station().await.unwrap_or_default();
    let gui_state: Value = std::fs::read_to_string(settings::file(settings::GUI_STATE)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    let now = run("date", &["+%Y-%m-%d %H:%M:%S"]).await.unwrap_or_default();
    Ok(Json(json!({
        "hostname": hostname(),
        "model": util::read("/proc/device-tree/model").trim_matches('\0'),
        "os": os_name(),
        "kernel": util::read("/proc/sys/kernel/osrelease"),
        "arch": std::env::consts::ARCH,
        "uptime": uptime,
        "now": now.trim(),
        "load": load,
        "cpu": cpu_percent(),
        "cpus": std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
        "cpu_temp": cpu_temp(),
        "mem": { "total": mem.get("MemTotal"), "available": mem.get("MemAvailable") },
        "swap": { "total": mem.get("SwapTotal"), "free": mem.get("SwapFree") },
        "disk": disk("/"),
        "battery": battery(),
        "wifi": {
            "state": wifi.get("State"), "ssid": wifi.get("Connected network"),
            "ip": wifi.get("IPv4 address"), "rssi": wifi.get("RSSI"),
        },
        "gui": {
            "running": pidof("tab3-gui").await.is_some(),
            "connected": gui_state.get("connected"),
            "widgets": gui_state.get("widgets"),
            "broker": gui_state.get("broker"),
        },
        "firmware": crate::update::current_version(),
        "web_version": env!("CARGO_PKG_VERSION"),
    })))
}

// ------------------------------------------------------------------ alimentazione

#[derive(Deserialize)]
pub struct PowerReq {
    action: String,
}

pub async fn power(Json(r): Json<PowerReq>) -> ApiResult {
    let cmd = match r.action.as_str() {
        "reboot" => "reboot",
        "poweroff" => "poweroff",
        _ => return Err(ApiError::bad("azione sconosciuta")),
    };
    util::spawn_later(&format!("sleep 1; {cmd}"));
    ok()
}

// ------------------------------------------------------------------ nome del dispositivo

pub async fn hostname_get() -> ApiResult {
    Ok(Json(json!({ "hostname": hostname() })))
}

#[derive(Deserialize)]
pub struct HostnameReq {
    hostname: String,
}

pub async fn hostname_set(Json(r): Json<HostnameReq>) -> ApiResult {
    let h = r.hostname.trim().to_lowercase();
    if h.is_empty() || h.len() > 63 || !h.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') || h.starts_with('-') {
        return Err(ApiError::bad("nome non valido: solo lettere, numeri e trattini"));
    }
    let old = hostname();
    util::write_atomic("/etc/hostname", format!("{h}\n").as_bytes(), 0o644)?;
    let hosts = util::read("/etc/hosts");
    let new_hosts: Vec<String> = hosts
        .lines()
        .map(|l| {
            if l.starts_with("127.0.0.1") {
                format!("127.0.0.1\t{h} localhost.localdomain localhost")
            } else {
                l.split_whitespace().map(|w| if w == old { h.as_str() } else { w }).collect::<Vec<_>>().join("\t")
            }
        })
        .collect();
    util::write_atomic("/etc/hosts", (new_hosts.join("\n") + "\n").as_bytes(), 0o644)?;
    run("hostname", &[&h]).await?;
    ok()
}

// ------------------------------------------------------------------ data e ora

const ZONEINFO: &str = "/usr/share/zoneinfo";

fn zones() -> Vec<String> {
    let regions = ["Africa", "America", "Antarctica", "Arctic", "Asia", "Atlantic", "Australia", "Europe", "Indian", "Pacific"];
    let mut out = vec!["UTC".to_string()];
    fn walk(dir: &std::path::Path, prefix: &str, out: &mut Vec<String>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let full = format!("{prefix}/{name}");
            if e.path().is_dir() {
                walk(&e.path(), &full, out);
            } else {
                out.push(full);
            }
        }
    }
    for r in regions {
        walk(&std::path::Path::new(ZONEINFO).join(r), r, &mut out);
    }
    out.sort();
    out
}

fn current_timezone() -> String {
    std::fs::read_link("/etc/localtime")
        .ok()
        .map(|p| p.to_string_lossy().trim_start_matches(ZONEINFO).trim_start_matches('/').to_string())
        .unwrap_or_else(|| util::read("/etc/timezone"))
}

fn ntp_server() -> String {
    let conf = util::read("/etc/conf.d/ntpd");
    conf.lines()
        .find_map(|l| l.strip_prefix("NTPD_OPTS="))
        .and_then(|v| {
            let w: Vec<&str> = v.trim_matches('"').split_whitespace().collect();
            w.iter().position(|x| *x == "-p").and_then(|i| w.get(i + 1)).map(|s| s.to_string())
        })
        .unwrap_or_else(|| "pool.ntp.org".into())
}

/// Configurazione di ntpd. `rc_need="!net"`: la rete è gestita da iwd, che per OpenRC non fornisce
/// «net»; senza questa riga ntpd non parte («networking would not start»). Se all'avvio la rete
/// non c'è ancora, ntpd riprova da solo.
fn write_ntp_conf(server: &str) -> std::io::Result<()> {
    let text = format!("# scritto da tab3-web\nNTPD_OPTS=\"-N -p {server}\"\nrc_need=\"!net\"\n");
    util::write_atomic("/etc/conf.d/ntpd", text.as_bytes(), 0o644)
}

/// All'avvio: corregge la configurazione scritta dalle versioni fino alla 0.3.1 e avvia ntpd.
pub async fn repair_ntp() {
    let conf = util::read("/etc/conf.d/ntpd");
    if !conf.contains("scritto da tab3-web") || conf.contains("rc_need") {
        return;
    }
    if let Err(e) = write_ntp_conf(&ntp_server()) {
        eprintln!("ntpd: {e}");
    } else if in_default_runlevel("ntpd").await {
        if let Err(e) = run("rc-service", &["ntpd", "restart"]).await {
            eprintln!("ntpd: {}", e.1);
        }
    }
}

/// L'audio delle telecamere richiede che l'utente dell'app sia nel gruppo «audio». Si fa una volta
/// sola; i gruppi valgono dal prossimo avvio dell'app, che quindi va riavviata.
pub async fn repair_audio() {
    let groups = util::read("/etc/group");
    let Some(members) = groups.lines().find_map(|l| l.strip_prefix("audio:")).and_then(|l| l.rsplit(':').next().map(String::from)) else { return };
    if members.split(',').any(|m| m.trim() == settings::GUI_USER) {
        return;
    }
    match run("addgroup", &[settings::GUI_USER, "audio"]).await {
        Ok(_) => {
            println!("utente «{}» aggiunto al gruppo audio", settings::GUI_USER);
            let _ = run("rc-service", &["tab3-gui", "restart"]).await;
        }
        Err(e) => eprintln!("gruppo audio: {}", e.1),
    }
}

async fn in_default_runlevel(service: &str) -> bool {
    run("rc-update", &["show", "default"]).await.unwrap_or_default().lines().any(|l| l.split('|').next().map(str::trim) == Some(service))
}

pub async fn time_get() -> ApiResult {
    let now = run("date", &["+%Y-%m-%dT%H:%M:%S"]).await?;
    let ntp_running = run("rc-service", &["ntpd", "status"]).await.is_ok();
    Ok(Json(json!({
        "now": now.trim(),
        "timezone": current_timezone(),
        "zones": zones(),
        "ntp": in_default_runlevel("ntpd").await,
        "ntp_running": ntp_running,
        "ntp_server": ntp_server(),
    })))
}

#[derive(Deserialize)]
pub struct TimeReq {
    timezone: Option<String>,
    ntp: Option<bool>,
    ntp_server: Option<String>,
    datetime: Option<String>,
}

pub async fn time_set(Json(r): Json<TimeReq>) -> ApiResult {
    if let Some(tz) = r.timezone.filter(|t| !t.is_empty()) {
        if tz.contains("..") || !std::path::Path::new(ZONEINFO).join(&tz).is_file() {
            return Err(ApiError::bad("fuso orario sconosciuto"));
        }
        let _ = std::fs::remove_file("/etc/localtime");
        std::os::unix::fs::symlink(format!("{ZONEINFO}/{tz}"), "/etc/localtime")?;
        util::write_atomic("/etc/timezone", format!("{tz}\n").as_bytes(), 0o644)?;
    }
    if let Some(server) = r.ntp_server.as_ref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        if !server.chars().all(|c| c.is_ascii_alphanumeric() || ".-:".contains(c)) {
            return Err(ApiError::bad("server NTP non valido"));
        }
        write_ntp_conf(server)?;
    }
    match r.ntp {
        Some(true) => {
            let _ = run("rc-update", &["add", "ntpd", "default"]).await;
            run("rc-service", &["ntpd", "restart"]).await?;
        }
        Some(false) => {
            let _ = run("rc-update", &["del", "ntpd", "default"]).await;
            let _ = run("rc-service", &["ntpd", "stop"]).await;
        }
        None => {}
    }
    if let Some(dt) = r.datetime.filter(|d| !d.is_empty()) {
        // dal browser arriva "2026-12-21T22:30" o con i secondi
        let dt = dt.replace('T', " ");
        if !dt.chars().all(|c| c.is_ascii_digit() || " -:".contains(c)) {
            return Err(ApiError::bad("data non valida"));
        }
        let dt = if dt.len() == 16 { format!("{dt}:00") } else { dt };
        run("date", &["-s", &dt]).await?;
        let _ = run("hwclock", &["-w"]).await;
    }
    ok()
}

// ------------------------------------------------------------------ schermo

fn backlight_dir() -> Option<String> {
    std::fs::read_dir(settings::file("/sys/class/backlight")).ok()?.flatten().next().map(|e| e.path().to_string_lossy().into_owned())
}

/// Lettura grezza del sensore di luce (gli stessi file che usa l'app, vedi gui/src/light.rs).
fn light() -> Option<f64> {
    let names = ["in_illuminance_input", "in_illuminance_raw", "in_intensity_clear_raw", "in_intensity_both_raw"];
    let dirs: Vec<_> = std::fs::read_dir(settings::file("/sys/bus/iio/devices")).ok()?.flatten().map(|e| e.path()).collect();
    let file = dirs.iter().find_map(|d| names.iter().map(|n| d.join(n)).find(|p| p.exists()))?;
    util::read_num(&file.to_string_lossy())
}

pub async fn display_get() -> ApiResult {
    let Some(d) = backlight_dir() else { return Ok(Json(json!({ "available": false }))) };
    Ok(Json(json!({
        "available": true,
        "brightness": util::read_num(&format!("{d}/brightness")),
        "max": util::read_num(&format!("{d}/max_brightness")),
        "on": util::read(&format!("{d}/bl_power")) == "0" && util::read_num(&format!("{d}/actual_brightness")).unwrap_or(1.0) > 0.0,
        "light": light(),
    })))
}

#[derive(Deserialize)]
pub struct DisplayReq {
    brightness: u32,
}

/// Cambia subito la luminosità (per l'anteprima); il valore permanente sta nella configurazione dell'app.
pub async fn display_set(Json(r): Json<DisplayReq>) -> ApiResult {
    let d = backlight_dir().ok_or_else(|| ApiError::internal("nessuna retroilluminazione"))?;
    let max = util::read_num(&format!("{d}/max_brightness")).unwrap_or(255.0) as u32;
    // a schermo spento non si accende la retroilluminazione: l'app non lo saprebbe
    if util::read_num(&format!("{d}/brightness")) == Some(0.0) {
        return Ok(Json(json!({ "ok": true, "off": true })));
    }
    std::fs::write(format!("{d}/bl_power"), "0")?;
    std::fs::write(format!("{d}/brightness"), r.brightness.clamp(1, max).to_string())?;
    ok()
}

// ------------------------------------------------------------------ sicurezza

#[derive(Deserialize)]
pub struct PasswordReq {
    user: String,
    password: String,
}

pub async fn password(Json(r): Json<PasswordReq>) -> ApiResult {
    if r.user != "user" && r.user != "root" {
        return Err(ApiError::bad("utente non gestito"));
    }
    if r.password.is_empty() || r.password.contains('\n') || r.password.contains(':') {
        return Err(ApiError::bad("password non valida (vuota o con ':')"));
    }
    util::run_stdin("chpasswd", &[], &format!("{}:{}\n", r.user, r.password)).await?;
    ok()
}

const AUTH_KEYS: &str = "/home/user/.ssh/authorized_keys";

pub async fn sshkeys_get() -> ApiResult {
    Ok(Json(json!({ "keys": std::fs::read_to_string(AUTH_KEYS).unwrap_or_default() })))
}

#[derive(Deserialize)]
pub struct KeysReq {
    keys: String,
}

pub async fn sshkeys_set(Json(r): Json<KeysReq>) -> ApiResult {
    use std::os::unix::fs::PermissionsExt;
    let (uid, gid) = settings::gui_uid_gid();
    std::fs::create_dir_all("/home/user/.ssh")?;
    std::fs::set_permissions("/home/user/.ssh", std::fs::Permissions::from_mode(0o700))?;
    util::chown("/home/user/.ssh", uid, gid)?;
    let mut text = r.keys.replace('\r', "");
    if !text.ends_with('\n') && !text.is_empty() {
        text.push('\n');
    }
    util::write_atomic(AUTH_KEYS, text.as_bytes(), 0o600)?;
    util::chown(AUTH_KEYS, uid, gid)?;
    ok()
}

// ------------------------------------------------------------------ servizi

pub async fn services() -> ApiResult {
    // runlevel di ogni servizio
    let mut runlevels: HashMap<String, String> = HashMap::new();
    for l in run("rc-update", &["show", "-v"]).await.unwrap_or_default().lines() {
        if let Some((n, r)) = l.split_once('|') {
            runlevels.insert(n.trim().to_string(), r.trim().to_string());
        }
    }
    // stato (started, stopped, crashed...)
    let mut status: HashMap<String, String> = HashMap::new();
    for l in run("rc-status", &["-a", "-f", "ini"]).await.unwrap_or_default().lines() {
        if let Some((n, s)) = l.split_once('=') {
            status.insert(n.trim().to_string(), s.split_whitespace().next().unwrap_or("").to_string());
        }
    }
    let mut list = Vec::new();
    if let Ok(rd) = std::fs::read_dir("/etc/init.d") {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.contains('.') || !e.path().is_file() {
                continue;
            }
            list.push(json!({
                "name": name,
                "runlevels": runlevels.get(&name).cloned().unwrap_or_default(),
                "status": status.get(&name).cloned().unwrap_or_else(|| "stopped".into()),
            }));
        }
    }
    list.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    Ok(Json(json!({ "services": list })))
}

pub async fn service_action(Path((name, action)): Path<(String, String)>) -> ApiResult {
    if !util::safe_name(&name) || !std::path::Path::new("/etc/init.d").join(&name).is_file() {
        return Err(ApiError::bad("servizio sconosciuto"));
    }
    if name == "tab3-web" && (action == "stop" || action == "restart") {
        // il server si fermerebbe prima di rispondere: si esegue dopo
        util::spawn_later(&format!("sleep 1; rc-service tab3-web {action}"));
        return ok();
    }
    match action.as_str() {
        "start" | "stop" | "restart" => run("rc-service", &[&name, &action]).await?,
        "enable" => run("rc-update", &["add", &name, "default"]).await?,
        "disable" => run("rc-update", &["del", &name, "default"]).await?,
        _ => return Err(ApiError::bad("azione sconosciuta")),
    };
    ok()
}

// ------------------------------------------------------------------ log

#[derive(Deserialize)]
pub struct LogQuery {
    source: String,
    lines: Option<usize>,
}

pub async fn logs(Query(q): Query<LogQuery>) -> ApiResult {
    let n = q.lines.unwrap_or(300).clamp(10, 5000);
    let text = match q.source.as_str() {
        "system" => run("logread", &[]).await.unwrap_or_else(|e| e.1),
        "kernel" => run("dmesg", &[]).await.unwrap_or_else(|e| e.1),
        "gui" => std::fs::read_to_string("/var/log/tab3-gui.log").unwrap_or_default(),
        "web" => std::fs::read_to_string("/var/log/tab3-web.log").unwrap_or_default(),
        "update" => std::fs::read_to_string("/var/log/tab3-update.log").unwrap_or_default(),
        "apk" => std::fs::read_to_string("/var/log/apk.log").unwrap_or_default(),
        _ => return Err(ApiError::bad("sorgente sconosciuta")),
    };
    Ok(Json(json!({ "text": util::tail(&text, n) })))
}

// ------------------------------------------------------------------ backup e ripristino

fn wifi_files() -> Vec<Value> {
    let mut v = Vec::new();
    if let Ok(rd) = std::fs::read_dir("/var/lib/iwd") {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.ends_with(".psk") || name.ends_with(".open") || name.ends_with(".8021x") {
                v.push(json!({ "file": name, "content": std::fs::read_to_string(e.path()).unwrap_or_default() }));
            }
        }
    }
    v
}

pub async fn backup() -> axum::response::Response {
    use axum::response::IntoResponse;
    let doc = json!({
        "type": "tab3-backup",
        "version": 1,
        "created": run("date", &["+%Y-%m-%d %H:%M:%S"]).await.unwrap_or_default().trim(),
        "firmware": crate::update::current_version(),
        "hostname": hostname(),
        "timezone": current_timezone(),
        "gui_config": std::fs::read_to_string(settings::GUI_CONFIG).ok(),
        "gui_cameras": std::fs::read_to_string(settings::file(settings::GUI_CAMERAS)).ok(),
        "gui_layout": std::fs::read_to_string(settings::file(settings::GUI_LAYOUT)).ok(),
        "web_config": std::fs::read_to_string(settings::PATH).ok(),
        "authorized_keys": std::fs::read_to_string(AUTH_KEYS).ok(),
        "wifi": wifi_files(),
    });
    let name = format!("tab3-backup-{}.json", hostname());
    (
        [
            (axum::http::header::CONTENT_TYPE, "application/json".to_string()),
            (axum::http::header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}\"")),
        ],
        serde_json::to_string_pretty(&doc).unwrap_or_default(),
    )
        .into_response()
}

pub async fn restore(Json(doc): Json<Value>) -> ApiResult {
    if doc.get("type").and_then(|t| t.as_str()) != Some("tab3-backup") {
        return Err(ApiError::bad("non è un backup di tab3"));
    }
    let mut done = Vec::new();
    if let Some(h) = doc.get("hostname").and_then(|v| v.as_str()) {
        let _ = hostname_set(Json(HostnameReq { hostname: h.into() })).await?;
        done.push("nome");
    }
    if let Some(tz) = doc.get("timezone").and_then(|v| v.as_str()) {
        let _ = time_set(Json(TimeReq { timezone: Some(tz.into()), ntp: None, ntp_server: None, datetime: None })).await?;
        done.push("fuso orario");
    }
    if let Some(c) = doc.get("gui_config").and_then(|v| v.as_str()) {
        crate::gui::write_config_text(c)?;
        done.push("app grafica");
    }
    if let Some(c) = doc.get("gui_cameras").and_then(|v| v.as_str()) {
        crate::cameras_api::write(&crate::cameras::Cameras::parse(c).map_err(ApiError::bad)?)?;
        done.push("telecamere");
    }
    if let Some(c) = doc.get("gui_layout").and_then(|v| v.as_str()) {
        crate::composer::write_layout(c)?;
        done.push("schermate");
    }
    if let Some(c) = doc.get("web_config").and_then(|v| v.as_str()) {
        let s: settings::Settings = toml::from_str(c).map_err(|e| ApiError::bad(e.to_string()))?;
        settings::save(&s)?;
        done.push("aggiornamenti");
    }
    if let Some(k) = doc.get("authorized_keys").and_then(|v| v.as_str()) {
        let _ = sshkeys_set(Json(KeysReq { keys: k.into() })).await?;
        done.push("chiavi SSH");
    }
    if let Some(list) = doc.get("wifi").and_then(|v| v.as_array()) {
        for w in list {
            let (Some(f), Some(c)) = (w["file"].as_str(), w["content"].as_str()) else { continue };
            if f.contains('/') || f.starts_with('.') {
                continue;
            }
            util::write_atomic(&format!("/var/lib/iwd/{f}"), c.as_bytes(), 0o600)?;
        }
        done.push("reti Wi-Fi");
    }
    let _ = run("rc-service", &["tab3-gui", "restart"]).await;
    Ok(Json(json!({ "ok": true, "restored": done })))
}
