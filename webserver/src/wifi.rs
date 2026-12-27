//! Wi-Fi (iwd through iwctl) and IP addresses.
//!
//! iwd saves each network in /var/lib/iwd/<name>.psk (or .open). A static IP is set in the
//! [IPv4] section of the same file. DNS is in /etc/resolv.conf (iwd does not manage it:
//! NameResolvingService=none).

use crate::util::{self, ok, run, ApiError, ApiResult};
use crate::tr;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;

const IFACE: &str = "wlan0";
const IWD_DIR: &str = "/var/lib/iwd";

async fn iwctl(args: &[&str]) -> Result<String, ApiError> {
    Ok(util::strip_ansi(&run("iwctl", args).await?))
}

/// Station properties (`iwctl station wlan0 show`): "State", "Connected network", "RSSI"...
pub async fn station() -> Result<HashMap<String, String>, ApiError> {
    let out = iwctl(&["station", IFACE, "show"]).await?;
    let mut m = HashMap::new();
    for line in out.lines() {
        let cols = util::columns(line);
        // some lines start with the "Settable" column (*)
        let cols: Vec<&String> = cols.iter().filter(|c| c.as_str() != "*").collect();
        if cols.len() >= 2 && !line.contains("Property") && !line.contains("Station:") {
            m.insert(cols[0].clone(), cols[1..].iter().map(|s| s.as_str()).collect::<Vec<_>>().join(" "));
        }
    }
    Ok(m)
}

async fn known_networks() -> Vec<Value> {
    let out = iwctl(&["known-networks", "list"]).await.unwrap_or_default();
    let mut v = Vec::new();
    let mut started = false;
    for line in out.lines() {
        if line.contains("Name") && line.contains("Security") {
            started = true;
            continue;
        }
        if !started || line.trim().is_empty() || line.trim_start().starts_with('-') {
            continue;
        }
        let cols = util::columns(line);
        if cols.len() >= 2 {
            v.push(json!({ "name": cols[0], "security": cols[1], "last": cols.get(2..).map(|c| c.join(" ")) }));
        }
    }
    v
}

fn gateway() -> String {
    let out = std::process::Command::new("ip").args(["route", "show", "default"]).output().ok();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let w: Vec<&str> = text.split_whitespace().collect();
    w.iter().position(|x| *x == "via").and_then(|i| w.get(i + 1)).map(|s| s.to_string()).unwrap_or_default()
}

fn prefix_len() -> String {
    let out = std::process::Command::new("ip").args(["-4", "-o", "addr", "show", IFACE]).output().ok();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    text.split_whitespace().find(|w| w.contains('/') && w.contains('.')).and_then(|w| w.split('/').nth(1)).unwrap_or("").to_string()
}

fn dns_servers() -> Vec<String> {
    util::read("/etc/resolv.conf").lines().filter_map(|l| l.strip_prefix("nameserver")).map(|s| s.trim().to_string()).collect()
}

pub async fn status() -> ApiResult {
    let st = station().await.unwrap_or_default();
    Ok(Json(json!({
        "state": st.get("State"),
        "ssid": st.get("Connected network"),
        "ip": st.get("IPv4 address"),
        "prefix": prefix_len(),
        "gateway": gateway(),
        "dns": dns_servers(),
        "rssi": st.get("RSSI"),
        "frequency": st.get("Frequency"),
        "channel": st.get("Channel"),
        "security": st.get("Security"),
        "bitrate": st.get("TxBitrate"),
        "bss": st.get("ConnectedBss"),
        "mac": util::read(&format!("/sys/class/net/{IFACE}/address")),
        "known": known_networks().await,
    })))
}

pub async fn scan() -> ApiResult {
    let _ = iwctl(&["station", IFACE, "scan"]).await;
    tokio::time::sleep(std::time::Duration::from_secs(4)).await;
    let out = iwctl(&["station", IFACE, "get-networks", "rssi-dbms"]).await?;
    let known: Vec<String> = known_networks().await.iter().filter_map(|k| k["name"].as_str().map(String::from)).collect();
    let mut nets = Vec::new();
    let mut started = false;
    for line in out.lines() {
        if line.contains("Network name") {
            started = true;
            continue;
        }
        if !started || line.trim().is_empty() || line.trim_start().starts_with('-') {
            continue;
        }
        let connected = line.trim_start().starts_with('>');
        let clean = line.trim_start().trim_start_matches('>');
        let cols = util::columns(clean);
        if cols.len() < 2 {
            continue;
        }
        let rssi = cols.get(2).and_then(|s| s.split_whitespace().next()).and_then(|s| s.parse::<f64>().ok()).map(|v| if v.abs() > 1000.0 { v / 100.0 } else { v });
        nets.push(json!({
            "ssid": cols[0], "security": cols[1], "rssi": rssi,
            "connected": connected, "known": known.contains(&cols[0]),
        }));
    }
    Ok(Json(json!({ "networks": nets })))
}

/// iwd file name of a network (iwd uses "=<hex>" for names with special characters).
fn iwd_file(ssid: &str, ext: &str) -> String {
    let plain = ssid.chars().all(|c| c.is_ascii_alphanumeric() || " _-".contains(c));
    let base = if plain { ssid.to_string() } else { format!("={}", ssid.bytes().map(|b| format!("{b:02x}")).collect::<String>()) };
    format!("{IWD_DIR}/{base}.{ext}")
}

/// Sections of an iwd INI file (order preserved).
fn parse_ini(text: &str) -> Vec<(String, Vec<(String, String)>)> {
    let mut out: Vec<(String, Vec<(String, String)>)> = Vec::new();
    for line in text.lines() {
        let l = line.trim();
        if l.starts_with('[') && l.ends_with(']') {
            out.push((l[1..l.len() - 1].to_string(), vec![]));
        } else if let Some((k, v)) = l.split_once('=') {
            if out.is_empty() {
                out.push((String::new(), vec![]));
            }
            out.last_mut().unwrap().1.push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    out
}

fn write_ini(sections: &[(String, Vec<(String, String)>)]) -> String {
    let mut s = String::new();
    for (name, kv) in sections {
        if kv.is_empty() {
            continue;
        }
        if !name.is_empty() {
            s.push_str(&format!("[{name}]\n"));
        }
        for (k, v) in kv {
            s.push_str(&format!("{k}={v}\n"));
        }
        s.push('\n');
    }
    s
}

fn network_file(ssid: &str) -> Option<String> {
    ["psk", "open"].iter().map(|e| iwd_file(ssid, e)).find(|p| std::path::Path::new(p).exists())
}

#[derive(Deserialize)]
pub struct ConnectReq {
    ssid: String,
    passphrase: Option<String>,
}

pub async fn connect(Json(r): Json<ConnectReq>) -> ApiResult {
    if r.ssid.is_empty() || r.ssid.len() > 32 || r.ssid.contains('\n') {
        return Err(ApiError::bad(tr!("invalid network name", "nome di rete non valido")));
    }
    let pass = r.passphrase.unwrap_or_default();
    if !pass.is_empty() {
        if pass.len() < 8 || pass.len() > 63 || pass.contains('\n') {
            return Err(ApiError::bad(tr!("the Wi-Fi password must be 8 to 63 characters long", "la password Wi-Fi deve avere da 8 a 63 caratteri")));
        }
        let path = iwd_file(&r.ssid, "psk");
        // keep an [IPv4] section if there is one
        let mut ini = parse_ini(&std::fs::read_to_string(&path).unwrap_or_default());
        ini.retain(|(n, _)| n != "Security");
        ini.insert(0, ("Security".into(), vec![("Passphrase".into(), pass)]));
        util::write_atomic(&path, write_ini(&ini).as_bytes(), 0o600)?;
    } else if network_file(&r.ssid).is_none() {
        util::write_atomic(&iwd_file(&r.ssid, "open"), b"[Settings]\nAutoConnect=true\n", 0o600)?;
    }
    // connecting can move the tablet to another network: it is done after the reply
    let ssid = r.ssid.replace('\'', "'\\''");
    util::spawn_later(&format!("sleep 1; iwctl station {IFACE} connect '{ssid}'"));
    ok()
}

#[derive(Deserialize)]
pub struct ForgetReq {
    ssid: String,
}

pub async fn forget(Json(r): Json<ForgetReq>) -> ApiResult {
    iwctl(&["known-networks", &r.ssid, "forget"]).await?;
    ok()
}

pub async fn ip_get() -> ApiResult {
    let st = station().await.unwrap_or_default();
    let ssid = st.get("Connected network").cloned().unwrap_or_default();
    let ini = network_file(&ssid).map(|p| parse_ini(&std::fs::read_to_string(p).unwrap_or_default())).unwrap_or_default();
    let ipv4: HashMap<String, String> = ini.iter().find(|(n, _)| n == "IPv4").map(|(_, kv)| kv.iter().cloned().collect()).unwrap_or_default();
    Ok(Json(json!({
        "ssid": ssid,
        "mode": if ipv4.contains_key("Address") { "static" } else { "dhcp" },
        "address": ipv4.get("Address").cloned().or(st.get("IPv4 address").cloned()),
        "netmask": ipv4.get("Netmask").cloned().unwrap_or_else(|| prefix_to_mask(&prefix_len())),
        "gateway": ipv4.get("Gateway").cloned().unwrap_or_else(gateway),
        "dns": dns_servers().join(", "),
    })))
}

fn prefix_to_mask(p: &str) -> String {
    let Ok(n) = p.parse::<u32>() else { return "255.255.255.0".into() };
    let m: u32 = if n == 0 { 0 } else { u32::MAX << (32 - n.min(32)) };
    format!("{}.{}.{}.{}", m >> 24, (m >> 16) & 255, (m >> 8) & 255, m & 255)
}

fn valid_ipv4(s: &str) -> bool {
    s.parse::<std::net::Ipv4Addr>().is_ok()
}

#[derive(Deserialize)]
pub struct IpReq {
    mode: String,
    address: Option<String>,
    netmask: Option<String>,
    gateway: Option<String>,
    dns: Option<String>,
}

pub async fn ip_set(Json(r): Json<IpReq>) -> ApiResult {
    let st = station().await?;
    let ssid = st.get("Connected network").cloned().ok_or_else(|| ApiError::bad(tr!("no network connected", "nessuna rete connessa")))?;
    let path = network_file(&ssid).ok_or_else(|| ApiError::internal(tr!("network file not found", "file della rete non trovato")))?;
    let mut ini = parse_ini(&std::fs::read_to_string(&path).unwrap_or_default());
    ini.retain(|(n, _)| n != "IPv4");

    if r.mode == "static" {
        let a = r.address.unwrap_or_default();
        let m = r.netmask.unwrap_or_default();
        let g = r.gateway.unwrap_or_default();
        if !valid_ipv4(&a) || !valid_ipv4(&m) || (!g.is_empty() && !valid_ipv4(&g)) {
            return Err(ApiError::bad(tr!("invalid address, netmask or gateway", "indirizzo, maschera o gateway non validi")));
        }
        let mut kv = vec![("Address".to_string(), a), ("Netmask".to_string(), m)];
        if !g.is_empty() {
            kv.push(("Gateway".into(), g));
        }
        ini.push(("IPv4".into(), kv));
    }

    // DNS (applies to both DHCP and static IP)
    if let Some(dns) = r.dns {
        let servers: Vec<&str> = dns.split([',', ' ']).map(str::trim).filter(|s| !s.is_empty()).collect();
        if servers.iter().any(|s| !valid_ipv4(s)) {
            return Err(ApiError::bad(tr!("invalid DNS servers", "server DNS non validi")));
        }
        if !servers.is_empty() {
            let text: String = servers.iter().map(|s| format!("nameserver {s}\n")).collect();
            util::write_atomic("/etc/resolv.conf", text.as_bytes(), 0o644)?;
        }
    }

    util::write_atomic(&path, write_ini(&ini).as_bytes(), 0o600)?;
    // reconnect to apply the new address (the page loses the connection if the IP changes)
    let ssid = ssid.replace('\'', "'\\''");
    util::spawn_later(&format!("sleep 1; iwctl station {IFACE} disconnect; sleep 2; iwctl station {IFACE} connect '{ssid}'"));
    ok()
}
