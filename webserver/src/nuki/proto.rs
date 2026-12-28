//! Nuki Bluetooth protocol: message formats, encryption, pairing and commands.
//!
//! No Bluetooth here: messages go through the `Link` trait, so the tests can use a fake lock.
//! Ported from NukiBleEsp32 (https://github.com/I-Connect/NukiBleEsp32, MIT licence), the library of
//! Nuki Hub (https://github.com/technyon/nuki_hub), based on the Nuki Smart Lock API.

use jiff::{civil::DateTime, tz::TimeZone};
use crypto_secretbox::{aead::Aead, KeyInit, XSalsa20Poly1305};
use hmac::Mac;
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio::time::Instant;

/// Services advertised in pairing mode, and characteristic used to pair: up to 4.0, and Ultra/Go/5.0.
pub const PAIR_SERVICE: &str = "a92ee100-5501-11e4-916c-0800200c9a66";
pub const PAIR_CHAR: &str = "a92ee101-5501-11e4-916c-0800200c9a66";
pub const PAIR_SERVICE_ULTRA: &str = "a92ee300-5501-11e4-916c-0800200c9a66";
pub const PAIR_CHAR_ULTRA: &str = "a92ee301-5501-11e4-916c-0800200c9a66";
/// Characteristic for the encrypted commands of a paired device.
pub const USER_CHAR: &str = "a92ee202-5501-11e4-916c-0800200c9a66";
/// Start of the iBeacon that Nuki locks advertise (company 0x004c): type, length, service UUID.
pub const BEACON: [u8; 18] = [0x02, 0x15, 0xa9, 0x2e, 0xe2, 0x00, 0x55, 0x01, 0x11, 0xe4, 0x91, 0x6c, 0x08, 0x00, 0x20, 0x0c, 0x9a, 0x66];

pub mod cmd {
    pub const REQUEST_DATA: u16 = 0x0001;
    pub const PUBLIC_KEY: u16 = 0x0003;
    pub const CHALLENGE: u16 = 0x0004;
    pub const AUTH_AUTHENTICATOR: u16 = 0x0005;
    pub const AUTH_DATA: u16 = 0x0006;
    pub const AUTH_ID: u16 = 0x0007;
    pub const STATES: u16 = 0x000C;
    pub const LOCK_ACTION: u16 = 0x000D;
    pub const STATUS: u16 = 0x000E;
    pub const BATTERY: u16 = 0x0011;
    pub const ERROR: u16 = 0x0012;
    pub const SET_CONFIG: u16 = 0x0013;
    pub const REQUEST_CONFIG: u16 = 0x0014;
    pub const CONFIG: u16 = 0x0015;
    pub const AUTH_ID_CONFIRM: u16 = 0x001E;
    pub const VERIFY_PIN: u16 = 0x0020;
    pub const REQUEST_LOG: u16 = 0x0031;
    pub const LOG_ENTRY: u16 = 0x0032;
    pub const SET_ADVANCED: u16 = 0x0035;
    pub const REQUEST_ADVANCED: u16 = 0x0036;
    pub const ADVANCED: u16 = 0x0037;
    pub const ADD_CODE: u16 = 0x0041;
    pub const CODE_ID: u16 = 0x0042;
    pub const REQUEST_CODES: u16 = 0x0043;
    pub const CODE_COUNT: u16 = 0x0044;
    pub const CODE: u16 = 0x0045;
    pub const UPDATE_CODE: u16 = 0x0046;
    pub const REMOVE_CODE: u16 = 0x0047;
    pub const AUTH_INFO: u16 = 0x004C;
    pub const ACCESSORY: u16 = 0x0090;
    pub const REQUEST_ACCESSORY: u16 = 0x0091;
    pub const UPDATE_FINGER: u16 = 0x0096;
    pub const REMOVE_FINGER: u16 = 0x0097;
    pub const REQUEST_FINGERS: u16 = 0x0098;
    pub const FINGER: u16 = 0x0099;
    pub const REQUEST_KEYPAD: u16 = 0x009A;
    pub const KEYPAD: u16 = 0x009B;
    pub const SET_KEYPAD: u16 = 0x009C;
}

#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    /// Bluetooth problem: device out of reach, connection lost...
    Ble(String),
    /// The device did not answer in time
    Timeout,
    /// Refused by the device: error code of the Nuki API
    Lock(u8),
    /// Message that cannot be read
    Message(&'static str),
    /// Refused by us, before asking the device (English, Italian)
    Refused(&'static str, &'static str),
}

impl Error {
    pub fn text(&self) -> String {
        use crate::tr;
        match self {
            Error::Ble(e) => tr!("Bluetooth: {e}", "Bluetooth: {e}"),
            Error::Timeout => tr!("the lock did not answer in time", "la serratura non ha risposto in tempo"),
            Error::Message(e) => tr!("unexpected message from the lock ({e})", "messaggio inatteso dalla serratura ({e})"),
            Error::Refused(en, it) => tr!("{en}", "{it}"),
            Error::Lock(c) => match c {
                0x10 => tr!("the lock is not in pairing mode", "la serratura non è in modalità di associazione"),
                0x13 => tr!("the lock has no room for other users", "la serratura non ha posto per altri utenti"),
                0x20 => tr!("not authorised: pair the lock again", "non autorizzato: ripeti l'associazione"),
                0x21 => tr!("wrong PIN", "PIN sbagliato"),
                0x24 | 0x25 => tr!("this authorisation was removed or disabled in the Nuki app", "questa autorizzazione è stata tolta o disattivata nell'app Nuki"),
                0x27 => tr!("not allowed at this time", "non consentito in questo orario"),
                0x28 => tr!("too many wrong PINs: wait before trying again", "troppi PIN sbagliati: aspetta prima di riprovare"),
                0x29 => tr!("no room for other codes", "non c'è posto per altri codici"),
                0x2A => tr!("this code already exists", "questo codice esiste già"),
                0x2B..=0x2E => tr!("code not valid", "codice non valido"),
                0x42 => tr!("motor blocked", "motore bloccato"),
                0x45 => tr!("the lock is busy", "la serratura è occupata"),
                0x46 => tr!("cancelled", "annullato"),
                0x47 => tr!("the lock is not calibrated", "la serratura non è calibrata"),
                0x49 | 0x4C => tr!("battery too low", "batteria troppo scarica"),
                _ => tr!("the lock refused (error {c:#04x})", "la serratura ha rifiutato (errore {c:#04x})"),
            },
        }
    }
    /// English text for the log.
    pub fn log(&self) -> String {
        self.text() // outside a request `tr!` is always English
    }
    pub fn bad_pin(&self) -> bool {
        matches!(self, Error::Lock(0x21 | 0x28))
    }
}

type Result<T> = std::result::Result<T, Error>;

/// Way to the device: whole messages in both directions.
pub trait Link {
    fn send(&mut self, data: &[u8]) -> impl Future<Output = Result<()>> + Send;
    /// Next message, or `Error::Timeout`.
    fn recv(&mut self, wait: Duration) -> impl Future<Output = Result<Vec<u8>>> + Send;
}

/// Result of the pairing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Creds {
    pub address: String,
    /// Long-term shared key
    pub key: [u8; 32],
    /// ID given to us by the lock
    pub auth_id: u32,
    /// ID chosen by us
    pub app_id: u32,
    /// Ultra, Go, 5.0 Pro: 6-digit PIN and other messages
    pub ultra: bool,
}

// ------------------------------------------------------------------ messages

/// CRC-16/CCITT-FALSE
fn crc(data: &[u8]) -> u16 {
    data.iter().fold(0xffff, |mut c, b| {
        c ^= (*b as u16) << 8;
        for _ in 0..8 {
            c = if c & 0x8000 != 0 { (c << 1) ^ 0x1021 } else { c << 1 };
        }
        c
    })
}

fn plain(command: u16, payload: &[u8]) -> Vec<u8> {
    let mut m = command.to_le_bytes().to_vec();
    m.extend(payload);
    m.extend(crc(&m).to_le_bytes());
    m
}

fn open_plain(m: &[u8]) -> Result<(u16, Vec<u8>)> {
    if m.len() < 4 {
        return Err(Error::Message("too short"));
    }
    let (body, c) = m.split_at(m.len() - 2);
    if crc(body).to_le_bytes() != c {
        return Err(Error::Message("wrong CRC"));
    }
    Ok((u16::from_le_bytes([body[0], body[1]]), body[2..].to_vec()))
}

fn seal(key: &[u8; 32], id: u32, command: u16, payload: &[u8]) -> Vec<u8> {
    let mut body = id.to_le_bytes().to_vec();
    body.extend(command.to_le_bytes());
    body.extend(payload);
    body.extend(crc(&body).to_le_bytes());
    let nonce: [u8; 24] = random();
    let sealed = XSalsa20Poly1305::new(key.into()).encrypt(&nonce.into(), body.as_slice()).expect("in-memory encryption");
    let mut m = nonce.to_vec();
    m.extend(id.to_le_bytes());
    m.extend((sealed.len() as u16).to_le_bytes());
    m.extend(sealed);
    m
}

fn open(key: &[u8; 32], m: &[u8]) -> Result<(u16, Vec<u8>)> {
    if m.len() < 30 + 16 + 8 {
        return Err(Error::Message("too short"));
    }
    let nonce: [u8; 24] = m[..24].try_into().unwrap();
    let len = u16::from_le_bytes([m[28], m[29]]) as usize;
    let sealed = m.get(30..30 + len).ok_or(Error::Message("cut"))?;
    let body = XSalsa20Poly1305::new(key.into()).decrypt(&nonce.into(), sealed).map_err(|_| Error::Message("wrong key"))?;
    if body.len() < 8 {
        return Err(Error::Message("too short"));
    }
    open_plain(&body).map_err(|_| Error::Message("wrong CRC"))?;
    Ok((u16::from_le_bytes([body[4], body[5]]), body[6..body.len() - 2].to_vec()))
}

pub fn random<const N: usize>() -> [u8; N] {
    let mut b = [0; N];
    getrandom::fill(&mut b).expect("system random numbers");
    b
}

fn hmac(key: &[u8; 32], parts: &[&[u8]]) -> [u8; 32] {
    let mut m = <hmac::Hmac<sha2::Sha256> as hmac::KeyInit>::new_from_slice(key).expect("any length is valid");
    parts.iter().for_each(|p| m.update(p));
    m.finalize().into_bytes().into()
}

/// Shared key of NaCl's crypto_box: X25519 followed by HSalsa20.
fn shared_key(mine: [u8; 32], theirs: [u8; 32]) -> [u8; 32] {
    let dh = x25519_dalek::x25519(mine, theirs);
    salsa20::hsalsa::<salsa20::cipher::consts::U10>(&dh.into(), &Default::default()).into()
}

fn padded<const N: usize>(text: &str) -> [u8; N] {
    let mut out = [0; N];
    let mut n = text.len().min(N);
    while !text.is_char_boundary(n) {
        n -= 1; // do not cut an accented letter in half
    }
    out[..n].copy_from_slice(&text.as_bytes()[..n]);
    out
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b.split(|c| *c == 0).next().unwrap_or_default()).trim().to_string()
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    b.get(i..i + 2).map_or(0, |x| u16::from_le_bytes([x[0], x[1]]))
}
fn u32_at(b: &[u8], i: usize) -> u32 {
    b.get(i..i + 4).map_or(0, |x| u32::from_le_bytes(x.try_into().unwrap()))
}

/// The lock keeps its dates in UTC; outside this file they are always in the time zone of the tablet.
/// (The daily hours of a code are not dates, and are passed as they are.)
fn zone() -> TimeZone {
    #[cfg(test)]
    return TimeZone::get("Europe/Rome").unwrap();
    #[cfg(not(test))]
    TimeZone::system()
}

/// Year (2 bytes), month, day, hour, minute, second in UTC → "2026-12-28 10:15:00" local ("" if not set)
fn time_at(b: &[u8], i: usize) -> String {
    let read = |t: &[u8]| {
        let [month, day, hour, minute, second] = [2, 3, 4, 5, 6].map(|i| t[i] as i8);
        let utc = DateTime::new(u16_at(t, 0) as i16, month, day, hour, minute, second, 0).ok()?.to_zoned(TimeZone::UTC).ok()?;
        Some(utc.with_time_zone(zone()).strftime("%Y-%m-%d %H:%M:%S").to_string())
    };
    b.get(i..i + 7).filter(|t| u16_at(t, 0) > 0).and_then(read).unwrap_or_default()
}

/// Opposite of `time_at`; also accepts "2026-12-28T10:15". Empty = not set.
fn time_bytes(s: &str) -> Option<[u8; 7]> {
    if s.trim().is_empty() {
        return Some([0; 7]);
    }
    let local: DateTime = s.trim().parse().ok().filter(|d: &DateTime| (2000..=2099).contains(&d.year()))?;
    let t = local.to_zoned(zone()).ok()?.with_time_zone(TimeZone::UTC);
    let y = (t.year() as u16).to_le_bytes();
    Some([y[0], y[1], t.month() as u8, t.day() as u8, t.hour() as u8, t.minute() as u8, t.second() as u8])
}

// ------------------------------------------------------------------ data

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct LockState {
    /// 1 locked, 2 unlocking, 3 unlocked, 4 locking, 5 unlatched, 6 unlocked (lock 'n' go), 7 unlatching
    pub state: u8,
    pub trigger: u8,
    pub battery_critical: bool,
    pub battery_charging: bool,
    pub battery: Option<u8>,
    /// Changes when the configuration changes
    pub config_count: u8,
    pub last_action: u8,
    /// 2 closed, 3 open, others: no sensor or state unknown
    pub door: u8,
    pub night_mode: bool,
    pub keypad_battery_critical: Option<bool>,
}

impl LockState {
    pub fn parse(b: &[u8]) -> Result<Self> {
        if b.len() < 18 {
            return Err(Error::Message("state"));
        }
        let at = |i: usize| b.get(i).copied().unwrap_or(255);
        let pct = (b[12] & 0xfc) >> 1;
        Ok(LockState {
            state: b[1],
            trigger: b[2],
            battery_critical: b[12] & 1 != 0,
            battery_charging: b[12] & 2 != 0,
            // the oldest models do not report it
            battery: (b[12] != 255 && (pct > 0 || b[12] & 1 != 0)).then_some(pct.min(100)),
            config_count: b[13],
            last_action: b[15],
            door: b.get(18).copied().unwrap_or(0),
            night_mode: at(19) == 1,
            keypad_battery_critical: (at(20) != 255 && at(20) & 1 != 0).then_some(at(20) & 2 != 0),
        })
    }
    pub fn moving(&self) -> bool {
        matches!(self.state, 2 | 4 | 7)
    }
    /// State for Home Assistant
    pub fn ha(&self) -> &'static str {
        match self.state {
            1 => "locked",
            2 => "unlocking",
            3 | 6 => "unlocked",
            4 => "locking",
            5 => "open",
            7 => "opening",
            _ => "jammed",
        }
    }
}

/// A setting that can be read and changed: name, position in the read message, highest value.
/// Settings of more than one byte are the timeouts (2 bytes).
pub struct Setting {
    pub key: &'static str,
    pub at: usize,
    pub max: u16,
    pub wide: bool,
}
const fn set(key: &'static str, at: usize, max: u16) -> Setting {
    Setting { key, at, max, wide: false }
}

pub const CONFIG: &[Setting] = &[
    set("auto_unlatch", 44, 1),
    set("pairing_enabled", 45, 1),
    set("button_enabled", 46, 1),
    set("led_enabled", 47, 1),
    set("led_brightness", 48, 5),
    set("single_lock", 63, 1),
];

pub const ADVANCED: &[Setting] = &[
    set("lockngo_timeout", 10, 60),
    set("single_button", 11, 6),
    set("double_button", 12, 6),
    set("unlatch_duration", 16, 30),
    Setting { key: "auto_lock_timeout", at: 17, max: 1800, wide: true },
    set("auto_unlock_disabled", 19, 1),
    set("night_mode", 20, 1),
    set("night_auto_lock", 25, 1),
    set("night_no_auto_unlock", 26, 1),
    set("night_lock_on_start", 27, 1),
    set("auto_lock", 28, 1),
    set("immediate_auto_lock", 29, 1),
    set("auto_update", 30, 1),
];

pub fn read_setting(raw: &[u8], s: &Setting) -> Option<u16> {
    let v = if s.wide { raw.get(s.at + 1).map(|_| u16_at(raw, s.at)) } else { raw.get(s.at).map(|v| *v as u16) }?;
    (v != if s.wide { 65535 } else { 255 }).then_some(v)
}

/// Raw configuration, as read. It is written back whole: only the byte asked for changes.
#[derive(Clone, Debug, Default)]
pub struct Config(pub Vec<u8>);

impl Config {
    pub fn parse(b: Vec<u8>) -> Result<Self> {
        if b.len() < 71 { Err(Error::Message("configuration")) } else { Ok(Config(b)) }
    }
    pub fn nuki_id(&self) -> u32 {
        u32_at(&self.0, 0)
    }
    pub fn name(&self) -> String {
        text(&self.0[4..36])
    }
    pub fn firmware(&self) -> String {
        format!("{}.{}.{}", self.0[66], self.0[67], self.0[68])
    }
    pub fn hardware(&self) -> String {
        format!("{}.{}", self.0[69], self.0[70])
    }
    pub fn device_type(&self) -> Option<u8> {
        self.0.get(74).copied().filter(|v| *v != 255)
    }
    pub fn keypad2(&self) -> bool {
        self.0.get(76).is_some_and(|v| *v != 0 && *v != 255)
    }
    pub fn keypad(&self) -> bool {
        self.0[65] == 1 || self.keypad2()
    }
    /// Message for «set config»; None if the firmware is too old and does not send all the fields.
    fn to_write(&self) -> Option<Vec<u8>> {
        let b = &self.0;
        if b.len() < 74 {
            return None;
        }
        Some([&b[4..49], &b[56..59], &b[60..65], &b[72..74]].concat())
    }
}

#[derive(Clone, Debug, Default)]
pub struct Advanced(pub Vec<u8>);

impl Advanced {
    fn to_write(&self, ultra: bool) -> Option<Vec<u8>> {
        // motor speed and «slow at night» exist only on the newest models
        self.0.get(2..if ultra { 33 } else { 31 }).map(<[u8]>::to_vec)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Code {
    pub id: u16,
    /// 6 digits. It never leaves the program: neither to the browser nor to MQTT.
    #[serde(skip_serializing)]
    pub code: u32,
    pub name: String,
    pub enabled: bool,
    pub created: String,
    pub last_used: String,
    pub count: u16,
    pub limited: bool,
    pub from: String,
    pub until: String,
    /// bit 6 = Monday ... bit 0 = Sunday; 0 = every day
    pub weekdays: u8,
    /// [hour, minute] of the start and of the end; all zero = the whole day
    pub from_time: [u8; 2],
    pub until_time: [u8; 2],
}

impl Code {
    fn parse(b: &[u8]) -> Option<Self> {
        if b.len() < 63 {
            return None;
        }
        Some(Code {
            id: u16_at(b, 0),
            code: u32_at(b, 2),
            name: text(&b[6..26]),
            enabled: b[26] == 1,
            created: time_at(b, 27),
            last_used: time_at(b, 34),
            count: u16_at(b, 41),
            limited: b[43] == 1,
            from: time_at(b, 44),
            until: time_at(b, 51),
            weekdays: b[58],
            from_time: [b[59], b[60]],
            until_time: [b[61], b[62]],
        })
    }
    /// Checks that the keypad would refuse anyway, with a clear message.
    pub fn check(&self) -> Result<()> {
        let digits = self.code.to_string();
        if digits.len() != 6 || digits.contains('0') || digits.starts_with("12") {
            return Err(Error::Refused("the code must have 6 digits from 1 to 9 and cannot start with 12", "il codice deve avere 6 cifre da 1 a 9 e non può iniziare con 12"));
        }
        if self.name.trim().is_empty() || self.name.len() > 20 {
            return Err(Error::Refused("the name must have 1 to 20 characters", "il nome deve avere da 1 a 20 caratteri"));
        }
        if time_bytes(&self.from).is_none() || time_bytes(&self.until).is_none() {
            return Err(Error::Refused("date not valid", "data non valida"));
        }
        if self.weekdays > 127 || [self.from_time, self.until_time].iter().any(|t| t[0] > 23 || t[1] > 59) {
            return Err(Error::Refused("time or days not valid", "orario o giorni non validi"));
        }
        Ok(())
    }
    fn limits(&self) -> Vec<u8> {
        if !self.limited {
            return vec![0; 20];
        }
        let mut b = vec![1];
        b.extend(time_bytes(&self.from).unwrap_or_default());
        b.extend(time_bytes(&self.until).unwrap_or_default());
        b.push(self.weekdays);
        b.extend(self.from_time);
        b.extend(self.until_time);
        b
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Finger {
    /// 64 hex digits
    pub id: String,
    pub code_id: u16,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct LogEntry {
    pub index: u32,
    pub time: String,
    pub name: String,
    /// lock_action, keypad_action, door, keypad_error, theft, other
    pub kind: &'static str,
    /// Lock action, or for the door: 0 opened, 1 closed, 2 blocked
    pub action: u8,
    /// app, manual, button, automatic, code, fingerprint, arrow_key...
    pub source: &'static str,
    /// 0 = done
    pub result: u8,
    pub code_id: Option<u16>,
}

impl LogEntry {
    fn parse(b: &[u8]) -> Option<Self> {
        if b.len() < 48 {
            return None;
        }
        let d = |i: usize| b.get(48 + i).copied().unwrap_or(0);
        let mut e = LogEntry { index: u32_at(b, 0), time: time_at(b, 4), name: text(&b[15..47]), kind: "other", action: d(0), ..Default::default() };
        match b[47] {
            2 => {
                e.kind = "lock_action";
                e.source = trigger(d(1));
                e.result = d(3);
            }
            5 => {
                e.kind = "keypad_action";
                e.source = match d(1) {
                    0 => "arrow_key",
                    1 => "code",
                    2 => "fingerprint",
                    // NFC keys of the Keypad 2 NFC are not described in the API: kept apart
                    _ => "keypad",
                };
                e.result = d(2);
                e.code_id = Some(u16::from_le_bytes([d(3), d(4)]));
            }
            6 => e.kind = "door",
            9 => {
                e.kind = "keypad_error";
                e.result = d(1);
            }
            14 => {
                e.kind = "theft";
                e.result = d(0);
            }
            _ => {}
        }
        Some(e)
    }
}

pub fn trigger(t: u8) -> &'static str {
    match t {
        0 => "app",
        1 => "manual",
        2 => "button",
        3 => "automatic",
        6 => "auto_lock",
        0xab => "homekit",
        0xac => "mqtt",
        _ => "other",
    }
}

/// What the lock last heard from a Keypad 2.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct KeypadInfo {
    pub firmware: String,
    /// Volts
    pub voltage: f32,
    pub temperature: i8,
    pub updated: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct KeypadConfig {
    pub led_brightness: u8,
    pub battery_type: u8,
    pub button_mode: u8,
    /// 0 smart, 1 unlock, 2 lock, 3 unlatch, 4 lock 'n' go
    pub lock_action: u8,
    /// Only on the models that send them
    pub nfc_mode: Option<u8>,
    pub nfc_interval: Option<u8>,
    pub theft_detection: Option<u8>,
}

impl KeypadConfig {
    fn parse(b: &[u8]) -> Result<Self> {
        if b.len() < 5 {
            return Err(Error::Message("keypad settings"));
        }
        let opt = |i: usize| b.get(i).copied().filter(|v| *v != 255);
        Ok(KeypadConfig { led_brightness: b[1], battery_type: b[2], button_mode: b[3], lock_action: b[4], nfc_mode: opt(5), nfc_interval: opt(6), theft_detection: opt(7) })
    }
    pub fn set(&mut self, key: &str, value: u16) -> Result<()> {
        let v = u8::try_from(value).ok().filter(|v| *v < 255).ok_or(BAD_VALUE)?;
        let max = match key {
            "led_brightness" => 5,
            "lock_action" => 4,
            "button_mode" | "theft_detection" => 1,
            _ => 254,
        };
        if v > max {
            return Err(BAD_VALUE);
        }
        let new_field = |f: &mut Option<u8>| match f {
            Some(x) => {
                *x = v;
                Ok(())
            }
            None => Err(Error::Refused("this keypad does not have this setting", "questo keypad non ha questa impostazione")),
        };
        match key {
            "led_brightness" => self.led_brightness = v,
            "button_mode" => self.button_mode = v,
            "lock_action" => self.lock_action = v,
            "nfc_mode" => return new_field(&mut self.nfc_mode),
            "theft_detection" => return new_field(&mut self.theft_detection),
            _ => return Err(BAD_VALUE),
        }
        Ok(())
    }
    fn to_write(self) -> Vec<u8> {
        let mut b = vec![self.led_brightness, self.battery_type, self.button_mode, self.lock_action];
        if let (Some(m), Some(i), Some(t)) = (self.nfc_mode, self.nfc_interval, self.theft_detection) {
            b.extend([m, i, t]);
        }
        b
    }
}

pub const BAD_VALUE: Error = Error::Refused("value not valid", "valore non valido");
const OLD_FIRMWARE: Error = Error::Refused("this firmware of the lock does not allow it", "questo firmware della serratura non lo permette");

// ------------------------------------------------------------------ pairing

/// Pairing with a device in pairing mode. `pin` = 6 digits, only for the Ultra/Go/5.0 models.
pub async fn pair(link: &mut impl Link, address: &str, app_id: u32, bridge: bool, ultra_pin: Option<u32>, name: &str) -> Result<Creds> {
    const WAIT: Duration = Duration::from_secs(10);
    /// Next message of the kind asked for; errors of the device end the pairing.
    async fn expect(link: &mut impl Link, want: u16, min: usize) -> Result<Vec<u8>> {
        let end = Instant::now() + WAIT;
        loop {
            let (c, p) = open_plain(&link.recv(end.saturating_duration_since(Instant::now())).await?)?;
            match c {
                cmd::ERROR => return Err(Error::Lock(p.first().copied().unwrap_or(0xff))),
                c if c == want && p.len() >= min => return Ok(p),
                c if c == want => return Err(Error::Message("pairing")),
                _ => {}
            }
        }
    }

    let secret: [u8; 32] = random();
    let public = x25519_dalek::x25519(secret, x25519_dalek::X25519_BASEPOINT_BYTES);

    link.send(&plain(cmd::REQUEST_DATA, &cmd::PUBLIC_KEY.to_le_bytes())).await?;
    let theirs: [u8; 32] = expect(link, cmd::PUBLIC_KEY, 32).await?[..32].try_into().unwrap();
    link.send(&plain(cmd::PUBLIC_KEY, &public)).await?;
    let key = shared_key(secret, theirs);

    let challenge = expect(link, cmd::CHALLENGE, 32).await?;
    link.send(&plain(cmd::AUTH_AUTHENTICATOR, &hmac(&key, &[&public, &theirs, &challenge[..32]]))).await?;

    let id = app_id.to_le_bytes();
    let name: [u8; 32] = padded(name);
    let done = |auth_id| Creds { address: address.into(), key, auth_id, app_id, ultra: ultra_pin.is_some() };

    if let Some(pin) = ultra_pin {
        expect(link, cmd::AUTH_INFO, 0).await?;
        let data = [&id[..], &name, &pin.to_le_bytes()].concat();
        // from here on every error is final: trying again with a wrong PIN would block the lock
        let silent = |e: Error| {
            eprintln!("nuki: after the PIN: {}", e.log());
            Error::Refused("the lock did not confirm: check the 6-digit PIN before trying again", "la serratura non ha confermato: controlla il PIN a 6 cifre prima di riprovare")
        };
        link.send(&seal(&key, app_id, cmd::AUTH_DATA, &data)).await.map_err(silent)?;
        let end = Instant::now() + WAIT;
        loop {
            let m = link.recv(end.saturating_duration_since(Instant::now())).await.map_err(silent)?;
            // the answer is encrypted; an error may arrive in clear
            let (c, p) = open(&key, &m).or_else(|e| open_plain(&m).map_err(|_| e))?;
            match c {
                cmd::ERROR => return Err(Error::Lock(p.first().copied().unwrap_or(0xff))),
                cmd::AUTH_ID if p.len() >= 20 => return Ok(done(u32_at(&p, 0))),
                _ => {}
            }
        }
    }

    let challenge = expect(link, cmd::CHALLENGE, 32).await?;
    let kind = [bridge as u8];
    let nonce: [u8; 32] = random();
    let auth = hmac(&key, &[&kind, &id, &name, &nonce, &challenge[..32]]);
    link.send(&plain(cmd::AUTH_DATA, &[&auth[..], &kind, &id, &name, &nonce].concat())).await?;

    // authenticator (32), our new ID (4), ID of the lock (16), nonce (32)
    let p = expect(link, cmd::AUTH_ID, 84).await?;
    if hmac(&key, &[&p[32..84], &nonce]) != p[..32] {
        // Nuki Hub does not check it at all; the confirmation below fails anyway with a wrong key
        eprintln!("nuki: unexpected authenticator from the lock");
    }
    let auth = hmac(&key, &[&p[32..36], &p[52..84]]);
    link.send(&plain(cmd::AUTH_ID_CONFIRM, &[&auth[..], &p[32..36]].concat())).await?;
    loop {
        if expect(link, cmd::STATUS, 1).await?[0] == 0 {
            return Ok(done(u32_at(&p, 32)));
        }
    }
}

// ------------------------------------------------------------------ commands

/// A paired device, during a connection.
pub struct Client<'a, L: Link> {
    pub link: &'a mut L,
    pub creds: &'a Creds,
    pub pin: Option<u32>,
}

const REPLY: Duration = Duration::from_secs(5);

impl<L: Link> Client<'_, L> {
    async fn send(&mut self, command: u16, payload: &[u8]) -> Result<()> {
        let m = seal(&self.creds.key, self.creds.auth_id, command, payload);
        self.link.send(&m).await
    }

    async fn recv(&mut self, wait: Duration) -> Result<(u16, Vec<u8>)> {
        let m = self.link.recv(wait).await?;
        open(&self.creds.key, &m)
    }

    /// Plain read («request data»).
    async fn read(&mut self, what: u16) -> Result<Vec<u8>> {
        self.send(cmd::REQUEST_DATA, &what.to_le_bytes()).await?;
        let end = Instant::now() + REPLY;
        loop {
            match self.recv(end.saturating_duration_since(Instant::now())).await? {
                (cmd::ERROR, p) => return Err(Error::Lock(p.first().copied().unwrap_or(0xff))),
                (c, p) if c == what => return Ok(p),
                _ => {}
            }
        }
    }

    /// Asks for a challenge and sends the command with it. Whatever was still on its way from the
    /// command before arrives ahead of the challenge, and is dropped there.
    async fn start(&mut self, command: u16, payload: &[u8], with_pin: bool) -> Result<()> {
        let challenge = self.read(cmd::CHALLENGE).await?;
        let mut p = [payload, &challenge].concat();
        if with_pin {
            let pin = self.pin.ok_or(NO_PIN)?;
            p.extend(if self.creds.ultra { pin.to_le_bytes().to_vec() } else { (pin as u16).to_le_bytes().to_vec() });
        }
        self.send(command, &p).await
    }

    /// Command answered by a list: collects the messages `want` until «complete», until there are
    /// `max` of them, or until the device has nothing more to say.
    async fn list(&mut self, command: u16, payload: &[u8], pin: bool, want: u16, max: usize) -> Result<Vec<Vec<u8>>> {
        self.start(command, payload, pin).await?;
        let (mut out, mut total, mut answered) = (Vec::new(), max, false);
        while out.len() < total {
            match self.recv(if answered { Duration::from_millis(2500) } else { REPLY }).await {
                Ok((cmd::ERROR, p)) => return Err(Error::Lock(p.first().copied().unwrap_or(0xff))),
                Ok((cmd::STATUS, p)) if p.first() == Some(&0) => break,
                Ok((cmd::CODE_COUNT, p)) => total = max.min(u16_at(&p, 0) as usize),
                Ok((c, p)) if c == want => out.push(p),
                Ok(_) => {}
                Err(Error::Timeout) if answered => break,
                Err(e) => return Err(e),
            }
            answered = true;
        }
        Ok(out)
    }

    /// One message expected.
    async fn one(&mut self, command: u16, payload: &[u8], pin: bool, want: u16) -> Result<Vec<u8>> {
        self.list(command, payload, pin, want, 1).await?.pop().ok_or(Error::Message("no data"))
    }

    /// Command that changes something: waits for «complete».
    async fn change(&mut self, command: u16, payload: &[u8]) -> Result<()> {
        self.start(command, payload, true).await?;
        let end = Instant::now() + REPLY;
        loop {
            match self.recv(end.saturating_duration_since(Instant::now())).await? {
                (cmd::ERROR, p) => return Err(Error::Lock(p.first().copied().unwrap_or(0xff))),
                (cmd::STATUS, p) if p.first() == Some(&0) => return Ok(()),
                (cmd::CODE_ID, _) => return Ok(()),
                _ => {}
            }
        }
    }

    pub async fn state(&mut self) -> Result<LockState> {
        LockState::parse(&self.read(cmd::STATES).await?)
    }

    /// Battery voltage, in volts
    pub async fn battery(&mut self) -> Result<f32> {
        Ok(u16_at(&self.read(cmd::BATTERY).await?, 2) as f32 / 1000.0)
    }

    /// Moves the lock. `on_state` receives every state until the motor stops. Once the command has
    /// been sent it is never repeated: the caller must not either (`sent`).
    pub async fn action(&mut self, action: u8, sent: &mut bool, mut on_state: impl FnMut(LockState)) -> Result<()> {
        let mut p = vec![action];
        p.extend(self.creds.app_id.to_le_bytes());
        p.push(0);
        let challenge = self.read(cmd::CHALLENGE).await?;
        *sent = true;
        self.send(cmd::LOCK_ACTION, &[&p[..], &challenge].concat()).await?;
        let mut accepted = false;
        let end = Instant::now() + Duration::from_secs(25);
        loop {
            let left = end.saturating_duration_since(Instant::now());
            match self.recv(if accepted { left } else { left.min(REPLY) }).await {
                Ok((cmd::ERROR, p)) => return Err(Error::Lock(p.first().copied().unwrap_or(0xff))),
                Ok((cmd::STATUS, p)) if p.first() == Some(&0) => return Ok(()),
                Ok((cmd::STATUS, _)) => accepted = true,
                Ok((cmd::STATES, p)) => on_state(LockState::parse(&p)?),
                Ok(_) => {}
                // accepted, but the end was not reported: the state is read again afterwards
                Err(_) if accepted => return Ok(()),
                Err(e) => return Err(e),
            }
        }
    }

    pub async fn verify_pin(&mut self) -> Result<()> {
        self.change(cmd::VERIFY_PIN, &[]).await
    }

    pub async fn config(&mut self) -> Result<Config> {
        Config::parse(self.one(cmd::REQUEST_CONFIG, &[], false, cmd::CONFIG).await?)
    }
    pub async fn advanced(&mut self) -> Result<Advanced> {
        Ok(Advanced(self.one(cmd::REQUEST_ADVANCED, &[], false, cmd::ADVANCED).await?))
    }

    /// Reads the configuration, changes one value and writes it back.
    pub async fn set(&mut self, key: &str, value: u16) -> Result<()> {
        let put = |raw: &mut [u8], s: &Setting| {
            if value > s.max {
                return Err(BAD_VALUE);
            }
            if read_setting(raw, s).is_none() {
                return Err(OLD_FIRMWARE);
            }
            raw[s.at..s.at + 1 + s.wide as usize].copy_from_slice(&value.to_le_bytes()[..1 + s.wide as usize]);
            Ok(())
        };
        if let Some(s) = CONFIG.iter().find(|s| s.key == key) {
            let mut c = self.config().await?;
            put(&mut c.0, s)?;
            let p = c.to_write().ok_or(OLD_FIRMWARE)?;
            self.change(cmd::SET_CONFIG, &p).await
        } else if let Some(s) = ADVANCED.iter().find(|s| s.key == key) {
            let mut c = self.advanced().await?;
            put(&mut c.0, s)?;
            let p = c.to_write(self.creds.ultra).ok_or(OLD_FIRMWARE)?;
            self.change(cmd::SET_ADVANCED, &p).await
        } else {
            Err(BAD_VALUE)
        }
    }

    pub async fn log(&mut self, count: u16) -> Result<Vec<LogEntry>> {
        // from the newest (index 0), `count` entries, descending, without the total
        let p = [&[0; 4][..], &count.to_le_bytes(), &[1, 0]].concat();
        let list = self.list(cmd::REQUEST_LOG, &p, true, cmd::LOG_ENTRY, count as usize).await?;
        Ok(list.iter().filter_map(|b| LogEntry::parse(b)).collect())
    }

    pub async fn codes(&mut self) -> Result<Vec<Code>> {
        let p = [0u16.to_le_bytes(), 200u16.to_le_bytes()].concat();
        let list = self.list(cmd::REQUEST_CODES, &p, true, cmd::CODE, 200).await?;
        Ok(list.iter().filter_map(|b| Code::parse(b)).collect())
    }
    pub async fn add_code(&mut self, c: &Code) -> Result<()> {
        c.check()?;
        self.change(cmd::ADD_CODE, &[&c.code.to_le_bytes()[..], &padded::<20>(c.name.trim()), &c.limits()].concat()).await
    }
    pub async fn update_code(&mut self, c: &Code) -> Result<()> {
        c.check()?;
        let p = [&c.id.to_le_bytes()[..], &c.code.to_le_bytes(), &padded::<20>(c.name.trim()), &[c.enabled as u8], &c.limits()].concat();
        self.change(cmd::UPDATE_CODE, &p).await
    }
    pub async fn remove_code(&mut self, id: u16) -> Result<()> {
        self.change(cmd::REMOVE_CODE, &id.to_le_bytes()).await
    }

    pub async fn fingers(&mut self) -> Result<Vec<Finger>> {
        let list = self.list(cmd::REQUEST_FINGERS, &[], true, cmd::FINGER, 200).await?;
        Ok(list
            .iter()
            .filter(|b| b.len() >= 34)
            .map(|b| Finger { id: b[..32].iter().map(|x| format!("{x:02x}")).collect(), code_id: u16_at(b, 32), name: text(&b[34..]) })
            .collect())
    }
    pub async fn rename_finger(&mut self, id: &str, name: &str) -> Result<()> {
        self.change(cmd::UPDATE_FINGER, &[&finger_id(id)?[..], &padded::<20>(name.trim())].concat()).await
    }
    pub async fn remove_finger(&mut self, id: &str) -> Result<()> {
        self.change(cmd::REMOVE_FINGER, &finger_id(id)?).await
    }

    pub async fn keypad_info(&mut self) -> Result<KeypadInfo> {
        let b = self.one(cmd::REQUEST_ACCESSORY, &[5], true, cmd::ACCESSORY).await?;
        if b.len() < 21 {
            return Err(Error::Message("keypad"));
        }
        Ok(KeypadInfo { firmware: format!("{}.{}.{}", b[12], b[13], b[14]), voltage: u16_at(&b, 18) as f32 / 1000.0, temperature: b[20] as i8, updated: time_at(&b, 0) })
    }
    pub async fn keypad_config(&mut self) -> Result<KeypadConfig> {
        KeypadConfig::parse(&self.one(cmd::REQUEST_KEYPAD, &[], false, cmd::KEYPAD).await?)
    }
    pub async fn set_keypad(&mut self, key: &str, value: u16) -> Result<()> {
        let mut c = self.keypad_config().await?;
        c.set(key, value)?;
        self.change(cmd::SET_KEYPAD, &c.to_write()).await
    }
}

pub const NO_PIN: Error = Error::Refused("the security PIN of the lock is needed: set it in the NukiHUB page", "serve il PIN di sicurezza della serratura: impostalo nella pagina NukiHUB");

fn finger_id(hex: &str) -> Result<[u8; 32]> {
    let b: Option<Vec<u8>> = (hex.len() == 64 && hex.is_ascii()).then(|| (0..64).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok()).collect()).flatten();
    b.and_then(|b| b.try_into().ok()).ok_or(BAD_VALUE)
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
