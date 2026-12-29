//! System settings and status.

use crate::{paths, settings};
use crate::tr;
use crate::util::{self, ok, run, ApiError, ApiResult};
use axum::extract::{Path, Query};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Mutex;

// ------------------------------------------------------------------ general status

static CPU_LAST: Mutex<Option<(u64, u64)>> = Mutex::new(None);

/// CPU usage (%) since the previous call, from /proc/stat.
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
    battery_in("/sys/class/power_supply")
}

/// The tablet's battery. There can be more than one "Battery": on the TB-7305X the charger chip adds
/// one without percentage and voltage, and Bluetooth keyboards have their own (scope "Device").
/// The one with a percentage wins, whatever the order of the directory.
fn battery_in(root: &str) -> Value {
    let Ok(dir) = std::fs::read_dir(root) else { return Value::Null };
    let mut bat = Value::Null;
    let mut charger = false;
    for d in dir.flatten() {
        let p = d.path().to_string_lossy().into_owned();
        let r = |f: &str| util::read(&format!("{p}/{f}"));
        match r("type").as_str() {
            "Battery" if r("scope") != "Device" => {
                let capacity = r("capacity").parse::<i64>().ok();
                if !bat.is_null() && (capacity.is_none() || !bat["capacity"].is_null()) {
                    continue;
                }
                bat = json!({
                    "capacity": capacity,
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
    let gui_state: Value = std::fs::read_to_string(paths::gui_state()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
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
            "running": pidof(paths::gui_service()).await.is_some(),
            "connected": gui_state.get("connected"),
            "widgets": gui_state.get("widgets"),
            "broker": gui_state.get("broker"),
        },
        "firmware": crate::update::current_version(),
        "web_version": env!("CARGO_PKG_VERSION"),
    })))
}

// ------------------------------------------------------------------ power

#[derive(Deserialize)]
pub struct PowerReq {
    action: String,
}

pub async fn power(Json(r): Json<PowerReq>) -> ApiResult {
    let cmd = match r.action.as_str() {
        "reboot" => "reboot",
        "poweroff" => "poweroff",
        _ => return Err(ApiError::bad(tr!("unknown action", "azione sconosciuta"))),
    };
    util::spawn_later(&format!("sleep 1; {cmd}"));
    ok()
}

// ------------------------------------------------------------------ device name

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
        return Err(ApiError::bad(tr!("invalid name: only letters, digits and hyphens", "nome non valido: solo lettere, numeri e trattini")));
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

// ------------------------------------------------------------------ date and time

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

/// ntpd configuration. `rc_need="!net"`: the network is handled by iwd, which does not provide
/// «net» to OpenRC; without this line ntpd does not start («networking would not start»). If
/// the network is not up yet at boot, ntpd retries by itself.
fn write_ntp_conf(server: &str) -> std::io::Result<()> {
    let text = format!("# written by wally-web\nNTPD_OPTS=\"-N -p {server}\"\nrc_need=\"!net\"\n");
    util::write_atomic("/etc/conf.d/ntpd", text.as_bytes(), 0o644)
}

/// At startup: fixes the configuration written by versions up to 0.3.1 (marker in Italian) and starts ntpd.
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

/// Camera audio needs the app user in the «audio» group. Done only once; groups apply from the
/// next start of the app, which is therefore restarted.
pub async fn repair_audio() {
    let groups = util::read("/etc/group");
    let Some(members) = groups.lines().find_map(|l| l.strip_prefix("audio:")).and_then(|l| l.rsplit(':').next().map(String::from)) else { return };
    if members.split(',').any(|m| m.trim() == paths::gui_user()) {
        return;
    }
    match run("addgroup", &[paths::gui_user(), "audio"]).await {
        Ok(_) => {
            println!("user «{}» added to the audio group", paths::gui_user());
            let _ = run("rc-service", &[paths::gui_service(), "restart"]).await;
        }
        Err(e) => eprintln!("audio group: {}", e.1),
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
            return Err(ApiError::bad(tr!("unknown time zone", "fuso orario sconosciuto")));
        }
        let _ = std::fs::remove_file("/etc/localtime");
        std::os::unix::fs::symlink(format!("{ZONEINFO}/{tz}"), "/etc/localtime")?;
        util::write_atomic("/etc/timezone", format!("{tz}\n").as_bytes(), 0o644)?;
    }
    if let Some(server) = r.ntp_server.as_ref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        if !server.chars().all(|c| c.is_ascii_alphanumeric() || ".-:".contains(c)) {
            return Err(ApiError::bad(tr!("invalid NTP server", "server NTP non valido")));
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
        // the browser sends "2026-12-21T22:30", or with seconds
        let dt = dt.replace('T', " ");
        if !dt.chars().all(|c| c.is_ascii_digit() || " -:".contains(c)) {
            return Err(ApiError::bad(tr!("invalid date", "data non valida")));
        }
        let dt = if dt.len() == 16 { format!("{dt}:00") } else { dt };
        run("date", &["-s", &dt]).await?;
        let _ = run("hwclock", &["-w"]).await;
    }
    ok()
}

// ------------------------------------------------------------------ display

fn backlight_dir() -> Option<String> {
    std::fs::read_dir(settings::file("/sys/class/backlight")).ok()?.flatten().next().map(|e| e.path().to_string_lossy().into_owned())
}

/// Raw reading of the light sensor (the same files the app uses, see gui/src/light.rs).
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

/// Changes the brightness at once (preview); the permanent value is in the app configuration.
pub async fn display_set(Json(r): Json<DisplayReq>) -> ApiResult {
    let d = backlight_dir().ok_or_else(|| ApiError::internal(tr!("no backlight", "nessuna retroilluminazione")))?;
    let max = util::read_num(&format!("{d}/max_brightness")).unwrap_or(255.0) as u32;
    // with the screen off the backlight is not turned on: the app would not know about it
    if util::read_num(&format!("{d}/brightness")) == Some(0.0) {
        return Ok(Json(json!({ "ok": true, "off": true })));
    }
    std::fs::write(format!("{d}/bl_power"), "0")?;
    std::fs::write(format!("{d}/brightness"), r.brightness.clamp(1, max).to_string())?;
    ok()
}

// ------------------------------------------------------------------ security

#[derive(Deserialize)]
pub struct PasswordReq {
    user: String,
    password: String,
}

pub async fn password(Json(r): Json<PasswordReq>) -> ApiResult {
    if r.user != "user" && r.user != "root" {
        return Err(ApiError::bad(tr!("user not managed", "utente non gestito")));
    }
    if r.password.is_empty() || r.password.contains('\n') || r.password.contains(':') {
        return Err(ApiError::bad(tr!("invalid password (empty or containing ':')", "password non valida (vuota o con ':')")));
    }
    util::run_stdin("chpasswd", &[], &format!("{}:{}\n", r.user, r.password)).await?;
    ok()
}

/// Account used to log in with SSH (it is not the app user).
const SSH_USER: &str = "user";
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
    let (uid, gid) = settings::user_ids(SSH_USER);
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

// ------------------------------------------------------------------ services

pub async fn services() -> ApiResult {
    // runlevel of each service
    let mut runlevels: HashMap<String, String> = HashMap::new();
    for l in run("rc-update", &["show", "-v"]).await.unwrap_or_default().lines() {
        if let Some((n, r)) = l.split_once('|') {
            runlevels.insert(n.trim().to_string(), r.trim().to_string());
        }
    }
    // status (started, stopped, crashed...)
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
        return Err(ApiError::bad(tr!("unknown service", "servizio sconosciuto")));
    }
    if name == paths::web_service() && (action == "stop" || action == "restart") {
        // the server would stop before replying: it is done afterwards
        util::spawn_later(&format!("sleep 1; rc-service {name} {action}"));
        return ok();
    }
    match action.as_str() {
        "start" | "stop" | "restart" => run("rc-service", &[&name, &action]).await?,
        "enable" => run("rc-update", &["add", &name, "default"]).await?,
        "disable" => run("rc-update", &["del", &name, "default"]).await?,
        _ => return Err(ApiError::bad(tr!("unknown action", "azione sconosciuta"))),
    };
    ok()
}

// ------------------------------------------------------------------ logs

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
        "gui" => std::fs::read_to_string(paths::log("gui")).unwrap_or_default(),
        "web" => std::fs::read_to_string(paths::log("web")).unwrap_or_default(),
        "update" => std::fs::read_to_string(paths::log("update")).unwrap_or_default(),
        "apk" => std::fs::read_to_string("/var/log/apk.log").unwrap_or_default(),
        _ => return Err(ApiError::bad(tr!("unknown source", "sorgente sconosciuta"))),
    };
    Ok(Json(json!({ "text": util::tail(&text, n) })))
}
// ------------------------------------------------------------------ backup and restore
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
        "type": "wally-backup",
        "version": 1,
        "created": run("date", &["+%Y-%m-%d %H:%M:%S"]).await.unwrap_or_default().trim(),
        "firmware": crate::update::current_version(),
        "hostname": hostname(),
        "timezone": current_timezone(),
        "gui_config": std::fs::read_to_string(paths::gui_config()).ok(),
        "gui_cameras": std::fs::read_to_string(paths::cameras()).ok(),
        "webcam": std::fs::read_to_string(paths::webcam()).ok(),
        "gui_layout": std::fs::read_to_string(paths::layout()).ok(),
        "web_config": std::fs::read_to_string(paths::web_config()).ok(),
        "authorized_keys": std::fs::read_to_string(AUTH_KEYS).ok(),
        "wifi": wifi_files(),
    });
    let name = format!("wally-backup-{}.json", hostname());
    (
        [
            (axum::http::header::CONTENT_TYPE, "application/json".to_string()),
            (axum::http::header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}\"")),
        ],
        serde_json::to_string_pretty(&doc).unwrap_or_default(),
    )
        .into_response()
}

/// Also accepts the backups made before the rename (type «tab3-backup»).
pub async fn restore(Json(doc): Json<Value>) -> ApiResult {
    if !matches!(doc.get("type").and_then(|t| t.as_str()), Some("wally-backup" | "tab3-backup")) {
        return Err(ApiError::bad(tr!("this is not a Wally backup", "non è un backup di Wally")));
    }
    let mut done: Vec<String> = Vec::new();
    if let Some(h) = doc.get("hostname").and_then(|v| v.as_str()) {
        let _ = hostname_set(Json(HostnameReq { hostname: h.into() })).await?;
        done.push(tr!("name", "nome"));
    }
    if let Some(tz) = doc.get("timezone").and_then(|v| v.as_str()) {
        let _ = time_set(Json(TimeReq { timezone: Some(tz.into()), ntp: None, ntp_server: None, datetime: None })).await?;
        done.push(tr!("time zone", "fuso orario"));
    }
    if let Some(c) = doc.get("gui_config").and_then(|v| v.as_str()) {
        crate::gui::write_config_text(c)?;
        done.push(tr!("display app", "app grafica"));
    }
    if let Some(c) = doc.get("gui_cameras").and_then(|v| v.as_str()) {
        crate::cameras_api::write(&crate::cameras::Cameras::parse(c).map_err(ApiError::bad)?)?;
        done.push(tr!("cameras", "telecamere"));
    }
    if let Some(c) = doc.get("webcam").and_then(|v| v.as_str()) {
        crate::webcam_api::write(&crate::webcam::Webcam::parse(c).map_err(ApiError::bad)?)?;
        done.push("webcam".into());
    }
    if let Some(c) = doc.get("gui_layout").and_then(|v| v.as_str()) {
        crate::composer::write_layout(c)?;
        done.push(tr!("screens", "schermate"));
    }
    if let Some(c) = doc.get("web_config").and_then(|v| v.as_str()) {
        let s: settings::Settings = toml::from_str(c).map_err(|e| ApiError::bad(e.to_string()))?;
        settings::save(&s)?;
        done.push(tr!("updates", "aggiornamenti"));
    }
    if let Some(k) = doc.get("authorized_keys").and_then(|v| v.as_str()) {
        let _ = sshkeys_set(Json(KeysReq { keys: k.into() })).await?;
        done.push(tr!("SSH keys", "chiavi SSH"));
    }
    if let Some(list) = doc.get("wifi").and_then(|v| v.as_array()) {
        for w in list {
            let (Some(f), Some(c)) = (w["file"].as_str(), w["content"].as_str()) else { continue };
            if f.contains('/') || f.starts_with('.') {
                continue;
            }
            util::write_atomic(&format!("/var/lib/iwd/{f}"), c.as_bytes(), 0o600)?;
        }
        done.push(tr!("Wi-Fi networks", "reti Wi-Fi"));
    }
    let _ = run("rc-service", &[paths::gui_service(), "restart"]).await;
    Ok(Json(json!({ "ok": true, "restored": done })))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes a fake /sys/class/power_supply: (name, [(file, value)]).
    fn supplies(test: &str, list: &[(&str, &[(&str, &str)])]) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("wally-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (name, files) in list {
            std::fs::create_dir_all(root.join(name)).unwrap();
            for (f, v) in *files {
                std::fs::write(root.join(name).join(f), format!("{v}\n")).unwrap();
            }
        }
        root
    }

    #[test]
    fn battery_with_percentage_wins() {
        let real: (&str, &[(&str, &str)]) = (
            "x",
            &[("type", "Battery"), ("capacity", "86"), ("status", "Charging"), ("voltage_now", "4034000"), ("temp", "307")],
        );
        let empty: &[(&str, &str)] = &[("type", "Battery")];
        let usb: &[(&str, &str)] = &[("type", "USB"), ("online", "1")];
        let keyboard: &[(&str, &str)] = &[("type", "Battery"), ("scope", "Device"), ("capacity", "12"), ("status", "Discharging")];
        // same supplies with the names swapped: the order of the directory must not matter
        for (i, (a, b)) in [("battery", "bq256xx-battery"), ("bq256xx-battery", "battery")].into_iter().enumerate() {
            let root = supplies(&format!("web{i}"), &[(a, real.1), (b, empty), ("hid-battery", keyboard), ("usb", usb)]);
            let v = battery_in(root.to_str().unwrap());
            std::fs::remove_dir_all(&root).unwrap();
            assert_eq!(v["capacity"], 86);
            assert_eq!(v["status"], "Charging");
            assert_eq!(v["voltage"], 4.034);
            assert_eq!(v["charger"], true);
        }
        let root = supplies("web-none", &[("usb", usb), ("hid-battery", keyboard)]);
        assert!(battery_in(root.to_str().unwrap()).is_null());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Values read on a tablet: `<test binary> --ignored --nocapture real_battery`
    #[test]
    #[ignore]
    fn real_battery() {
        println!("{:#}", battery());
    }
}
