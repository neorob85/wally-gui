//! ONVIF: asks the camera for its video streams, so that typing its IP address is enough.
//!
//! Used only while a camera is being configured from the panel, never during normal operation:
//! the addresses found end up in `cameras.json`. We only ever talk to the address typed by the
//! user, whatever the camera answers; the password never travels in clear text (WS-Security
//! «PasswordDigest» or HTTP Digest) and never appears in errors.

use roxmltree::{Document, Node};
use serde::Serialize;
use sha1::{Digest, Sha1};
use std::io::Read;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use crate::tr;

/// Ports tried when the user gives none (8000 Reolink, 2020 Tapo, 8899 others).
const PORTS: [u16; 5] = [80, 8000, 8080, 2020, 8899];
const MEDIA: &str = "http://www.onvif.org/ver10/media/wsdl";
const DEVICE: &str = "http://www.onvif.org/ver10/device/wsdl";

#[derive(Serialize, Debug, PartialEq)]
pub struct Profile {
    pub name: String,
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub audio: bool,
    /// the tablet can show it: H.264 up to 1920×1088
    pub usable: bool,
    pub stream: String,
    pub snapshot: String,
    #[serde(skip)]
    token: String,
}

#[derive(Serialize)]
pub struct Found {
    /// address and port the camera answered on
    pub address: String,
    pub profiles: Vec<Profile>,
    /// index of the recommended stream
    pub preferred: Option<usize>,
}

/// Address typed by the user: `host` or `host:port`.
pub fn parse_address(a: &str) -> Result<(String, Option<u16>), String> {
    let bad = || tr!("Invalid IP address", "Indirizzo IP non valido");
    let (host, port) = match a.trim().split_once(':') {
        Some((h, p)) => (h, Some(p.parse::<u16>().ok().filter(|p| *p > 0).ok_or_else(bad)?)),
        None => (a.trim(), None),
    };
    if host.is_empty() || !host.chars().all(|c| c.is_ascii_alphanumeric() || "-._".contains(c)) {
        return Err(bad());
    }
    Ok((host.to_string(), port))
}

struct Client {
    agent: ureq::Agent,
    user: String,
    password: String,
    /// difference between the camera clock and ours: it is part of the password calculation
    offset: i64,
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}

fn iso(t: i64) -> String {
    let (days, s) = (t.div_euclid(86400), t.rem_euclid(86400));
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{:02}T{:02}:{:02}:{:02}Z", doy - (153 * mp + 2) / 5 + 1, s / 3600, s / 60 % 60, s % 60)
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn b64(d: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(d)
}

fn password_digest(nonce: &[u8], created: &str, password: &str) -> String {
    b64(&Sha1::new().chain_update(nonce).chain_update(created).chain_update(password).finalize())
}

/// First descendant with that name, whatever its XML prefix.
fn find<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.descendants().find(|x| x.is_element() && x.tag_name().name() == name)
}

fn text<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> {
    find(n, name).and_then(|x| x.text()).map(str::trim).filter(|t| !t.is_empty())
}

fn number(n: Node, name: &str) -> Option<i64> {
    text(n, name)?.parse::<f64>().ok().map(|v| v as i64)
}

fn refused() -> String {
    tr!("Wrong user or password, or the user is not allowed to use ONVIF", "Utente o password errati, oppure l'utente non è abilitato a ONVIF")
}

impl Client {
    fn security(&self) -> Result<String, String> {
        if self.user.is_empty() {
            return Ok(String::new());
        }
        let mut nonce = [0u8; 16];
        std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut nonce)).map_err(|e| e.to_string())?;
        let created = iso(now() + self.offset);
        Ok(format!(
            r#"<s:Header><Security s:mustUnderstand="1" xmlns="http://docs.oasis-open.org/wss/2004/01/oasis-200401-wss-wssecurity-secext-1.0.xsd"><UsernameToken><Username>{}</Username><Password Type="http://docs.oasis-open.org/wss/2004/01/oasis-200401-wss-username-token-profile-1.0#PasswordDigest">{}</Password><Nonce EncodingType="http://docs.oasis-open.org/wss/2004/01/oasis-200401-wss-soap-message-security-1.0#Base64Binary">{}</Nonce><Created xmlns="http://docs.oasis-open.org/wss/2004/01/oasis-200401-wss-wssecurity-utility-1.0.xsd">{created}</Created></UsernameToken></Security></s:Header>"#,
            escape(&self.user), password_digest(&nonce, &created, &self.password), b64(&nonce)
        ))
    }

    fn post(&self, url: &str, body: &str, authorization: Option<&str>) -> Result<(u16, String, Option<String>), String> {
        let mut r = self.agent.post(url).header("Content-Type", "application/soap+xml; charset=utf-8");
        if let Some(a) = authorization {
            r = r.header("Authorization", a);
        }
        let res = r.send(body).map_err(|_| tr!("The camera does not respond", "La telecamera non risponde"))?;
        let challenge = res.headers().get_all("www-authenticate").iter().filter_map(|v| v.to_str().ok())
            .find(|v| v.trim_start().to_ascii_lowercase().starts_with("digest")).map(String::from);
        let status = res.status().as_u16();
        let mut data = vec![];
        res.into_body().into_reader().take(1024 * 1024).read_to_end(&mut data).map_err(|_| tr!("Reply interrupted", "Risposta interrotta"))?;
        Ok((status, String::from_utf8_lossy(&data).into_owned(), challenge))
    }

    /// Sends a request; `auth` = with the credentials.
    fn call(&self, url: &str, request: &str, auth: bool) -> Result<String, String> {
        let head = if auth { self.security()? } else { String::new() };
        let body = format!(r#"<?xml version="1.0" encoding="UTF-8"?><s:Envelope xmlns:s="http://www.w3.org/2003/05/soap-envelope">{head}<s:Body>{request}</s:Body></s:Envelope>"#);
        let (mut status, mut text, challenge) = self.post(url, &body, None)?;
        // some cameras want HTTP authentication instead
        if let (401, true, false, Some(ch)) = (status, auth, self.user.is_empty(), challenge) {
            let path = url.splitn(4, '/').nth(3).map_or("/".to_string(), |p| format!("/{p}"));
            let answer = http_auth::PasswordClient::try_from(ch.as_str()).ok()
                .and_then(|mut c| c.respond(&http_auth::PasswordParams { username: &self.user, password: &self.password, uri: &path, method: "POST", body: Some(body.as_bytes()) }).ok());
            if let Some(a) = answer {
                (status, text, _) = self.post(url, &body, Some(&a))?;
            }
        }
        let low = text.to_ascii_lowercase();
        if status == 401 || status == 403 || (status >= 400 || low.contains("fault>")) && ["notauthorized", "not authorized", "failedauthentication", "authority failure", "unauthorized"].iter().any(|k| low.contains(k)) {
            return Err(refused());
        }
        if !low.contains("envelope") {
            return Err(tr!("ONVIF does not answer at this address", "A questo indirizzo non risponde ONVIF"));
        }
        if status >= 400 {
            return Err(tr!("The camera refused the ONVIF request (error {status})", "La telecamera ha rifiutato la richiesta ONVIF (errore {status})"));
        }
        Ok(text)
    }
}

fn camera_time(xml: &str) -> Option<i64> {
    let d = Document::parse(xml).ok()?;
    let u = find(d.root(), "UTCDateTime")?;
    let n = |k| number(u, k);
    Some(days_from_civil(n("Year")?, n("Month")?, n("Day")?) * 86400 + n("Hour")? * 3600 + n("Minute")? * 60 + n("Second")?)
}

fn profiles(xml: &str) -> Result<Vec<Profile>, String> {
    let d = Document::parse(xml).map_err(|_| tr!("Unreadable ONVIF reply", "Risposta ONVIF non leggibile"))?;
    let mut out = vec![];
    for p in d.descendants().filter(|n| n.is_element() && n.tag_name().name() == "Profiles") {
        let (Some(token), Some(v)) = (p.attribute("token"), find(p, "VideoEncoderConfiguration")) else { continue };
        let size = find(v, "Resolution").unwrap_or(v);
        let dim = |k| number(size, k).unwrap_or(0).clamp(0, 100_000) as u32;
        let (width, height) = (dim("Width"), dim("Height"));
        let codec = text(v, "Encoding").unwrap_or("?").to_uppercase().replace("H26", "H.26");
        out.push(Profile {
            // the name is a direct child: the inner ones belong to configurations
            name: p.children().find(|x| x.tag_name().name() == "Name").and_then(|x| x.text()).unwrap_or(token).trim().to_string(),
            usable: codec == "H.264" && width <= 1920 && height <= 1088,
            fps: number(v, "FrameRateLimit").unwrap_or(0).clamp(0, 1000) as u32,
            audio: find(p, "AudioEncoderConfiguration").is_some(),
            token: token.to_string(),
            stream: String::new(),
            snapshot: String::new(),
            codec, width, height,
        });
    }
    Ok(out)
}

/// The lightest stream that still looks good; if they are all small, the largest one.
fn preferred(p: &[Profile]) -> Option<usize> {
    let ok = || p.iter().enumerate().filter(|(_, p)| p.usable && !p.stream.is_empty());
    ok().filter(|(_, p)| p.width >= 600).min_by_key(|(_, p)| p.width * p.height)
        .or_else(|| ok().max_by_key(|(_, p)| p.width * p.height)).map(|(i, _)| i)
}

/// Puts the host typed by the user in the received address and removes any credentials.
fn same_host(url: &str, host: &str) -> Option<String> {
    let (scheme, rest) = url.trim().split_once("://")?;
    let end = rest.find(['/', '?']).unwrap_or(rest.len());
    let (authority, path) = rest.split_at(end);
    let authority = authority.rsplit('@').next()?;
    let port = authority.rsplit_once(':').and_then(|(_, p)| p.parse::<u16>().ok()).map_or(String::new(), |p| format!(":{p}"));
    Some(format!("{scheme}://{host}{port}{path}"))
}

pub fn discover(address: &str, user: &str, password: &str) -> Result<Found, String> {
    let (host, port) = parse_address(address)?;
    let agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(2))).timeout_global(Some(Duration::from_secs(8)))
        .http_status_as_error(false).max_redirects(0).build().into();
    let mut c = Client { agent, user: user.into(), password: password.into(), offset: 0 };

    // the time can be asked without a password: it also tells which port ONVIF answers on
    let ports = port.map_or(PORTS.to_vec(), |p| vec![p]);
    let mut found = None;
    for p in ports {
        let url = format!("http://{host}:{p}/onvif/device_service");
        match c.call(&url, &format!(r#"<GetSystemDateAndTime xmlns="{DEVICE}"/>"#), false) {
            Ok(xml) => {
                c.offset = camera_time(&xml).map_or(0, |t| t - now());
                found = Some((p, url));
            }
            Err(e) if e == refused() => found = Some((p, url)),
            Err(_) => continue,
        }
        break;
    }
    let (p, device) = found.ok_or_else(|| tr!("The camera does not answer ONVIF: check the address and that ONVIF is enabled in its settings", "La telecamera non risponde a ONVIF: controlla l'indirizzo e che ONVIF sia attivo nelle sue impostazioni"))?;

    let caps = c.call(&device, &format!(r#"<GetCapabilities xmlns="{DEVICE}"><Category>Media</Category></GetCapabilities>"#), true)?;
    let media = Document::parse(&caps).ok()
        .and_then(|d| find(d.root(), "Media").and_then(|m| text(m, "XAddr")).and_then(|u| same_host(u, &host)))
        .filter(|u| u.starts_with("http://"))
        .ok_or_else(|| tr!("The camera does not offer its video streams through ONVIF", "La telecamera non offre i flussi video con ONVIF"))?;

    let mut list = profiles(&c.call(&media, &format!(r#"<GetProfiles xmlns="{MEDIA}"/>"#), true)?)?;
    list.truncate(12);
    for q in &mut list {
        let token = escape(&q.token);
        let uri = |xml: String| Document::parse(&xml).ok().and_then(|d| text(d.root(), "Uri").and_then(|u| same_host(u, &host)));
        q.stream = c.call(&media, &format!(r#"<GetStreamUri xmlns="{MEDIA}"><StreamSetup><Stream xmlns="http://www.onvif.org/ver10/schema">RTP-Unicast</Stream><Transport xmlns="http://www.onvif.org/ver10/schema"><Protocol>RTSP</Protocol></Transport></StreamSetup><ProfileToken>{token}</ProfileToken></GetStreamUri>"#), true)
            .ok().and_then(uri).filter(|u| u.starts_with("rtsp://")).unwrap_or_default();
        // the single image is optional: if missing, the app takes it from the video
        if q.usable {
            q.snapshot = c.call(&media, &format!(r#"<GetSnapshotUri xmlns="{MEDIA}"><ProfileToken>{token}</ProfileToken></GetSnapshotUri>"#), true)
                .ok().and_then(uri).filter(|u| u.starts_with("http://")).unwrap_or_default();
        }
    }
    list.retain(|q| !q.stream.is_empty());
    if list.is_empty() {
        return Err(tr!("The camera reported no video stream", "La telecamera non ha indicato nessun flusso video"));
    }
    Ok(Found { address: format!("{host}:{p}"), preferred: preferred(&list), profiles: list })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn date() {
        assert_eq!(iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso(days_from_civil(2024, 2, 29) * 86400 + 3661), "2024-02-29T01:01:01Z");
        assert_eq!(iso(days_from_civil(2026, 12, 23) * 86400), "2026-12-23T00:00:00Z");
    }

    #[test]
    fn password() {
        // example from the ONVIF specification (Application Programmer's Guide)
        use base64::Engine;
        let nonce = base64::engine::general_purpose::STANDARD.decode("LKqI6G/AikKCQrN0zqZFlg==").unwrap();
        assert_eq!(password_digest(&nonce, "2010-09-16T07:50:45Z", "userpassword"), "tuOSpGlFlIXsozq4HFNeeGeFLEI=");
    }

    #[test]
    fn addresses() {
        assert_eq!(parse_address(" xxx.xxx.xxx.xxx "), Ok(("xxx.xxx.xxx.xxx".into(), None)));
        assert_eq!(parse_address("cam:8000"), Ok(("cam".into(), Some(8000))));
        assert!(parse_address("a@b").is_err() && parse_address("xxx.xxx.xxx.xxx/x").is_err() && parse_address("").is_err() && parse_address("a:0").is_err());
        assert_eq!(same_host("rtsp://u:p@xxx.xxx.xxx.xxx:554/a?b=1", "cam").unwrap(), "rtsp://cam:554/a?b=1");
        assert_eq!(same_host("http://xxx.xxx.xxx.xxx/x", "cam").unwrap(), "http://cam/x");
    }

    #[test]
    fn profile_list() {
        let p = |t: &str, enc: &str, w: u32, h: u32| format!(r#"<trt:Profiles token="{t}"><tt:Name>P{t}</tt:Name><tt:VideoEncoderConfiguration token="v"><tt:Name>altro</tt:Name><tt:Encoding>{enc}</tt:Encoding><tt:Resolution><tt:Width>{w}</tt:Width><tt:Height>{h}</tt:Height></tt:Resolution><tt:RateControl><tt:FrameRateLimit>15</tt:FrameRateLimit></tt:RateControl></tt:VideoEncoderConfiguration></trt:Profiles>"#);
        let xml = format!(r#"<e xmlns:trt="a" xmlns:tt="b">{}{}{}</e>"#, p("0", "H265", 3840, 2160), p("1", "H264", 1280, 720), p("2", "H264", 640, 360));
        let mut l = profiles(&xml).unwrap();
        assert_eq!(l.iter().map(|p| (p.name.as_str(), p.codec.as_str(), p.usable)).collect::<Vec<_>>(), [("P0", "H.265", false), ("P1", "H.264", true), ("P2", "H.264", true)]);
        assert_eq!(preferred(&l), None);
        l.iter_mut().for_each(|p| p.stream = "rtsp://x".into());
        assert_eq!(preferred(&l), Some(2));
    }
}
