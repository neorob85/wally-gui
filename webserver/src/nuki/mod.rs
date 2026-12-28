//! NukiHUB: a Nuki lock and its keypad over Bluetooth, with their Home Assistant entities.
//!
//! Port of the part of Nuki Hub (https://github.com/technyon/nuki_hub, MIT licence) that handles the
//! lock and the keypad. One task talks to the lock (`Worker`), another one to the MQTT broker (`ha`);
//! they meet in `Status`. Without a paired lock both do nothing and Bluetooth is not touched.
//!
//! - `proto`: messages, encryption, pairing, commands
//! - `ble`: Bluetooth through BlueZ
//! - `ha`: MQTT topics and discovery

mod ble;
mod ha;
mod proto;

use crate::util::{self, ok, ApiError, ApiResult};
use crate::{paths, settings, tr};
use axum::http::StatusCode;
use axum::Json;
use ble::{Advert, Bluetooth};
use proto::{Client, Code, Config, Creds, Error, Finger, KeypadConfig, KeypadInfo, Link, LockState, LogEntry};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::OnceLock;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::{sleep, sleep_until, Instant};

/// How often to ask the lock even if it does not report changes (as Nuki Hub does: it saves its battery).
const EVERY_STATE: Duration = Duration::from_secs(30 * 60);
const EVERY_CONFIG: Duration = Duration::from_secs(60 * 60);
/// A door command that cannot be delivered within this time is dropped, not kept for later.
const DOOR_DEADLINE: Duration = Duration::from_secs(20);
const PAIRING_TIME: Duration = Duration::from_secs(120);

/// Kept on the tablet (secrets/nuki.json, only for root).
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    creds: Option<Creds>,
    /// Our ID towards the lock, chosen once
    app_id: u32,
    pin: Option<u32>,
    /// The lock accepted the PIN. A wrong one is not tried again: the lock blocks after a few errors.
    pin_ok: bool,
    /// Language of the names in Home Assistant: the one of the browser that did the pairing
    italian: bool,
}

impl Saved {
    fn load() -> Self {
        std::fs::read_to_string(paths::nuki()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }
    fn save(&self) {
        let path = paths::nuki();
        let _ = std::fs::create_dir_all(path.parent().unwrap());
        if let Err(e) = serde_json::to_vec(self).map_err(std::io::Error::other).and_then(|t| util::write_atomic(&path, &t, 0o600)) {
            eprintln!("nuki: {}: {e}", path.display());
        }
    }
}

/// Everything known about the lock.
#[derive(Clone, Default)]
struct Status {
    paired: bool,
    italian: bool,
    /// Pairing in progress
    pairing: bool,
    /// Something is being sent to the lock
    busy: bool,
    /// The last contacts went well
    reachable: bool,
    error: Option<Error>,
    pin: Pin,
    rssi: Option<i16>,
    /// When the state was read (seconds since 1970)
    updated: u64,
    state: Option<LockState>,
    voltage: Option<f32>,
    config: Option<Config>,
    advanced: Option<proto::Advanced>,
    keypad_info: Option<KeypadInfo>,
    keypad_config: Option<KeypadConfig>,
    codes: Option<Vec<Code>>,
    fingers: Vec<Finger>,
    log: Vec<LogEntry>,
    mqtt: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Pin {
    #[default]
    Missing,
    Ok,
    Wrong,
}

impl Status {
    /// Settings of the lock that this model has: name and value.
    fn settings(&self) -> impl Iterator<Item = (&'static str, u16, u16)> + '_ {
        let from = |list: &'static [proto::Setting], raw: Option<&'_ Vec<u8>>| {
            let raw = raw.cloned().unwrap_or_default();
            list.iter().filter_map(move |s| Some((s.key, proto::read_setting(&raw, s)?, s.max)))
        };
        from(proto::CONFIG, self.config.as_ref().map(|c| &c.0)).chain(from(proto::ADVANCED, self.advanced.as_ref().map(|c| &c.0)))
    }
}

#[derive(Clone, Debug)]
enum Cmd {
    Door(u8),
    Refresh,
    SetPin(u32),
    Setting(String, u16),
    Keypad(String, u16),
    CodeAdd(Code),
    CodeUpdate(Code),
    CodeEnable(u16, bool),
    CodeDelete(u16),
    FingerRename(String, String),
    FingerDelete(String),
    /// Register as a bridge (or as an app), PIN of the Ultra/Go/5.0 models, Italian names
    Pair { bridge: bool, pin: Option<u32>, italian: bool },
    PairCancel,
    Unpair,
}

struct Job {
    cmd: Cmd,
    /// Not to be started after this moment
    end: Instant,
    reply: Option<oneshot::Sender<Result<(), Error>>>,
}

impl Job {
    fn new(cmd: Cmd, reply: Option<oneshot::Sender<Result<(), Error>>>) -> Self {
        let wait = if matches!(cmd, Cmd::Door(_)) { DOOR_DEADLINE } else { Duration::from_secs(45) };
        Job { cmd, end: Instant::now() + wait, reply }
    }
    fn answer(&mut self, r: Result<(), Error>) {
        if let Err(e) = &r {
            eprintln!("nuki: {}: {}", self.cmd.name(), e.log());
        }
        if let Some(tx) = self.reply.take() {
            let _ = tx.send(r);
        }
    }
}

impl Cmd {
    /// For the log: without codes and PINs.
    fn name(&self) -> String {
        match self {
            Cmd::Door(a) => format!("door command {a} ({})", DOOR.iter().find(|d| d.1 == *a).map_or("", |d| d.0)),
            Cmd::Setting(k, v) => format!("setting {k} = {v}"),
            Cmd::Keypad(k, v) => format!("keypad {k} = {v}"),
            Cmd::CodeAdd(_) => "new code".into(),
            Cmd::CodeUpdate(c) => format!("change of code {}", c.id),
            Cmd::CodeEnable(id, on) => format!("code {id} enabled: {on}"),
            Cmd::CodeDelete(id) => format!("removal of code {id}"),
            Cmd::FingerRename(..) => "fingerprint name".into(),
            Cmd::FingerDelete(_) => "fingerprint removal".into(),
            Cmd::SetPin(_) => "PIN check".into(),
            Cmd::Refresh => "refresh".into(),
            Cmd::Pair { .. } => "pairing".into(),
            Cmd::PairCancel => "pairing cancelled".into(),
            Cmd::Unpair => "unpairing".into(),
        }
    }
}

struct Hub {
    jobs: mpsc::Sender<Job>,
    status: watch::Sender<Status>,
}

static HUB: OnceLock<Hub> = OnceLock::new();

/// Starts the two tasks.
pub fn start() {
    let (jobs, rx) = mpsc::channel(16);
    let status = watch::Sender::new(Status::default());
    let _ = HUB.set(Hub { jobs: jobs.clone(), status: status.clone() });
    tokio::spawn(Worker::new(rx, status.clone()).run());
    tokio::spawn(ha::run(jobs, status));
}

// ------------------------------------------------------------------ worker

/// What to read from the lock during a connection.
#[derive(Clone, Copy, Default, Debug)]
struct Need {
    config: bool,
    keypad: bool,
    log: bool,
}
const ALL: Need = Need { config: true, keypad: true, log: true };

struct Worker {
    jobs: mpsc::Receiver<Job>,
    status: watch::Sender<Status>,
    saved: Saved,
    bt: Option<Bluetooth>,
    next_state: Instant,
    next_config: Instant,
    failures: u32,
    /// The lock keeps its «changed» flag on if it registered us as an app: pause between two reads
    flag_pause: Duration,
    flag_from: Instant,
    rssi_at: Instant,
}

enum Event {
    Job(Option<Job>),
    Advert(Result<Advert, Error>),
    Due,
}

impl Worker {
    fn new(jobs: mpsc::Receiver<Job>, status: watch::Sender<Status>) -> Self {
        let now = Instant::now();
        let w = Worker { jobs, status, saved: Saved::load(), bt: None, next_state: now, next_config: now, failures: 0, flag_pause: Duration::ZERO, flag_from: now, rssi_at: now };
        w.show_saved();
        w
    }

    fn show_saved(&self) {
        let s = &self.saved;
        let pin = match (s.pin, s.pin_ok) {
            (None, _) => Pin::Missing,
            (_, true) => Pin::Ok,
            (_, false) => Pin::Wrong,
        };
        self.status.send_modify(|st| {
            st.paired = s.creds.is_some();
            st.italian = s.italian;
            st.pin = pin;
        });
    }

    async fn run(mut self) {
        loop {
            let paired = self.saved.creds.is_some();
            if paired {
                if let Err(e) = self.listen().await {
                    // no Bluetooth: tried again later, answering the page in the meantime
                    self.bt = None;
                    self.failed(e);
                    self.next_state = self.next_state.max(Instant::now() + Duration::from_secs(15));
                }
            }
            let event = tokio::select! {
                j = self.jobs.recv() => Event::Job(j),
                a = async { match &mut self.bt { Some(bt) => bt.next().await, None => std::future::pending().await } } => Event::Advert(a),
                _ = sleep_until(self.next_state), if paired => Event::Due,
            };
            match event {
                Event::Job(None) => return,
                Event::Job(Some(job)) => self.job(job).await,
                Event::Advert(Ok(a)) => self.heard(a).await,
                Event::Advert(Err(e)) => {
                    self.bt = None;
                    self.failed(e);
                    sleep(Duration::from_secs(2)).await;
                }
                Event::Due => self.sync(None, Need::default()).await,
            }
        }
    }

    /// Listens to the advertisements of the paired lock.
    async fn listen(&mut self) -> Result<(), Error> {
        let address = self.saved.creds.as_ref().map(|c| c.address.clone());
        self.bluetooth().await?.scan(true, address.as_deref()).await
    }

    async fn bluetooth(&mut self) -> Result<&mut Bluetooth, Error> {
        if self.bt.is_none() {
            self.bt = Some(Bluetooth::open().await?);
        }
        Ok(self.bt.as_mut().unwrap())
    }

    async fn heard(&mut self, a: Advert) {
        if !self.saved.creds.as_ref().is_some_and(|c| c.address == a.address) {
            return;
        }
        let now = Instant::now();
        if let Some(r) = a.rssi.filter(|_| now >= self.rssi_at) {
            self.rssi_at = now + Duration::from_secs(30);
            self.status.send_modify(|s| s.rssi = Some(r));
        }
        match a.changed {
            Some(false) => self.flag_pause = Duration::ZERO,
            Some(true) if now >= self.flag_from => {
                self.flag_pause = (self.flag_pause * 2).clamp(Duration::from_secs(3), Duration::from_secs(300));
                self.sync(None, Need::default()).await;
                self.flag_from = Instant::now() + self.flag_pause;
            }
            _ => {}
        }
    }

    fn failed(&mut self, e: Error) {
        self.failures += 1;
        let pause = [5, 15, 60, 300][(self.failures as usize - 1).min(3)];
        self.next_state = Instant::now() + Duration::from_secs(pause);
        if self.failures <= 4 {
            eprintln!("nuki: {} (attempt {})", e.log(), self.failures);
        }
        self.status.send_modify(|s| {
            s.reachable &= self.failures < 3;
            s.error = Some(e);
        });
    }

    async fn job(&mut self, mut job: Job) {
        match &job.cmd {
            Cmd::Pair { bridge, pin, italian } => {
                if self.saved.creds.is_some() {
                    return job.answer(Err(Error::Refused("a lock is already paired", "c'è già una serratura associata")));
                }
                let (bridge, pin, italian) = (*bridge, *pin, *italian);
                job.answer(Ok(())); // the page follows the pairing in the status
                self.pair(bridge, pin, italian).await;
            }
            Cmd::PairCancel => job.answer(Ok(())),
            Cmd::Unpair => {
                let app_id = self.saved.app_id;
                self.saved = Saved { app_id, ..Default::default() };
                self.saved.save();
                self.bt = None;
                self.failures = 0;
                self.status.send_modify(|s| *s = Status { mqtt: s.mqtt, ..Default::default() });
                self.show_saved();
                job.answer(Ok(()));
            }
            _ if self.saved.creds.is_none() => job.answer(Err(Error::Refused("no lock is paired", "nessuna serratura associata"))),
            _ if Instant::now() > job.end => job.answer(Err(TOO_LATE)),
            _ => self.sync(Some(job), Need::default()).await,
        }
    }

    /// One connection: the command, if there is one, then the reads that are due.
    async fn sync(&mut self, mut job: Option<Job>, mut need: Need) {
        let Some(creds) = self.saved.creds.clone() else { return };
        if Instant::now() >= self.next_config || self.status.borrow().config.is_none() {
            need = ALL;
        }
        self.status.send_modify(|s| s.busy = true);
        let end = job.as_ref().map_or_else(|| Instant::now() + Duration::from_secs(40), |j| j.end);
        let link = match self.bluetooth().await {
            Ok(bt) => bt.connect(&creds.address, proto::USER_CHAR, end).await,
            Err(e) => Err(e),
        };
        let result = match link {
            Ok(mut link) => {
                let pin = self.saved.pin.filter(|_| self.saved.pin_ok);
                let mut client = Client { link: &mut link, creds: &creds, pin };
                let r = session(&mut client, job.as_mut(), need, &self.status).await;
                link.close().await;
                r
            }
            Err(e) => {
                if let Some(j) = &mut job {
                    j.answer(Err(e.clone()));
                }
                Err(e)
            }
        };
        match result {
            Ok(done) => {
                self.failures = 0;
                self.next_state = Instant::now() + EVERY_STATE;
                if done.config {
                    self.next_config = Instant::now() + EVERY_CONFIG;
                }
                self.status.send_modify(|s| {
                    s.reachable = true;
                    s.error = None;
                });
            }
            Err(e) => self.failed(e),
        }
        // a PIN just accepted, or refused by a command
        let pin = self.status.borrow().pin;
        if let Some(Job { cmd: Cmd::SetPin(p), .. }) = &job {
            if pin == Pin::Ok {
                (self.saved.pin, self.saved.pin_ok) = (Some(*p), true);
                self.saved.save();
            }
        } else if pin == Pin::Wrong && self.saved.pin_ok {
            self.saved.pin_ok = false;
            self.saved.save();
        }
        self.show_saved();
        self.status.send_modify(|s| s.busy = false);
    }

    /// Waits for a lock in pairing mode, for two minutes at most, and pairs with it.
    async fn pair(&mut self, bridge: bool, pin: Option<u32>, italian: bool) {
        if self.saved.app_id == 0 {
            self.saved.app_id = u32::from_le_bytes(proto::random()).max(1);
            self.saved.save();
        }
        self.status.send_modify(|s| {
            s.pairing = true;
            s.error = None;
        });
        println!("nuki: waiting for a lock in pairing mode");
        let end = Instant::now() + PAIRING_TIME;
        let result = loop {
            match self.pair_once(bridge, pin, end).await {
                Ok(c) => break Ok(c),
                // the mode ended, or the signal is weak: until the time is up it can be tried again
                Err(e @ (Error::Ble(_) | Error::Timeout | Error::Message(_) | Error::Lock(0x10))) if Instant::now() + Duration::from_secs(3) < end => {
                    eprintln!("nuki: pairing: {}", e.log());
                    self.bt = None;
                    sleep(Duration::from_secs(1)).await;
                }
                Err(e) => break Err(e),
            }
        };
        self.bt = None;
        match result {
            Ok(Some(creds)) => {
                println!("nuki: paired with {}", creds.address);
                // on the new models the PIN has just been checked by the pairing itself
                self.saved = Saved { pin: pin.filter(|_| creds.ultra), pin_ok: creds.ultra, creds: Some(creds), italian, app_id: self.saved.app_id };
                self.saved.save();
                (self.next_state, self.next_config, self.failures) = (Instant::now(), Instant::now(), 0);
            }
            Ok(None) => println!("nuki: pairing cancelled"),
            Err(e) => {
                eprintln!("nuki: pairing failed: {}", e.log());
                self.status.send_modify(|s| s.error = Some(e));
            }
        }
        self.status.send_modify(|s| s.pairing = false);
        self.show_saved();
    }

    /// `None` = cancelled from the page.
    async fn pair_once(&mut self, bridge: bool, pin: Option<u32>, end: Instant) -> Result<Option<Creds>, Error> {
        self.bluetooth().await?.scan(true, None).await?;
        let (address, ultra) = loop {
            let bt = self.bt.as_mut().unwrap();
            tokio::select! {
                a = bt.next() => {
                    let a = a?;
                    if let Some(ultra) = a.pairing {
                        println!("nuki: {} is in pairing mode", a.name.as_deref().unwrap_or(&a.address));
                        break (a.address, ultra);
                    }
                }
                j = self.jobs.recv() => match j {
                    Some(mut j) if matches!(j.cmd, Cmd::PairCancel) => {
                        j.answer(Ok(()));
                        return Ok(None);
                    }
                    Some(mut j) => j.answer(Err(Error::Refused("pairing in progress", "associazione in corso"))),
                    None => return Ok(None),
                },
                _ = sleep_until(end) => return Err(Error::Refused("no lock in pairing mode was found", "nessuna serratura in modalità di associazione")),
            }
        };
        if ultra && pin.is_none() {
            return Err(Error::Refused("this model is paired with its 6-digit PIN: enter it and try again", "questo modello si associa con il suo PIN a 6 cifre: scrivilo e riprova"));
        }
        let uuid = if ultra { proto::PAIR_CHAR_ULTRA } else { proto::PAIR_CHAR };
        let name = format!("Wally {}", crate::sys::hostname());
        let app_id = self.saved.app_id;
        let mut link = self.bluetooth().await?.connect(&address, uuid, end).await?;
        let r = proto::pair(&mut link, &address, app_id, bridge, pin.filter(|_| ultra), &name).await;
        link.close().await;
        r.map(Some)
    }
}

const TOO_LATE: Error = Error::Refused("the lock was not reached in time: command cancelled", "serratura non raggiunta in tempo: comando annullato");

/// The conversation of a connection. Answers the command as soon as its result is known; a refused
/// command is not an error of the connection. Returns what was read.
async fn session<L: Link>(c: &mut Client<'_, L>, job: Option<&mut Job>, mut need: Need, status: &watch::Sender<Status>) -> Result<Need, Error> {
    let show = |s: LockState| {
        status.send_modify(|st| {
            st.state = Some(s);
            st.updated = now();
        })
    };
    let mut door = false;
    if let Some(job) = job {
        let r = match &job.cmd {
            Cmd::Door(_) if Instant::now() > job.end => Err(TOO_LATE),
            Cmd::Door(a) => {
                door = true;
                let mut sent = false;
                let r = c.action(*a, &mut sent, show).await;
                if !sent && r == Err(Error::Timeout) && Instant::now() < job.end {
                    // not delivered: only in this case it can be sent again without moving the door twice
                    c.action(*a, &mut sent, show).await
                } else {
                    r
                }
            }
            Cmd::SetPin(p) => {
                c.pin = Some(*p);
                let r = c.verify_pin().await;
                if r.is_ok() {
                    need = ALL;
                    status.send_modify(|s| s.pin = Pin::Ok);
                }
                r
            }
            Cmd::Refresh => {
                need = ALL;
                Ok(())
            }
            Cmd::Setting(k, v) => {
                need.config = true;
                c.set(k, *v).await
            }
            other => {
                need.keypad = true;
                keypad_command(c, other, status).await
            }
        };
        if !matches!(job.cmd, Cmd::SetPin(_)) && r.as_ref().is_err_and(Error::bad_pin) {
            c.pin = None;
            status.send_modify(|s| s.pin = Pin::Wrong);
        }
        let lost = matches!(r, Err(Error::Ble(_)));
        if let (Cmd::SetPin(_), Err(_)) = (&job.cmd, &r) {
            c.pin = None;
        }
        job.answer(r.clone());
        if lost {
            r?;
        }
    }

    // --- state: until the motor stops
    let before = status.borrow().state.clone();
    let mut s = c.state().await?;
    let end = Instant::now() + Duration::from_secs(20);
    while s.moving() && Instant::now() < end {
        show(s);
        sleep(Duration::from_secs(1)).await;
        s = c.state().await?;
    }
    if before.as_ref().is_none_or(|b| b.config_count != s.config_count) {
        need.config = true;
        need.keypad = true;
    }
    need.log |= door || before.as_ref().is_none_or(|b| (b.state, b.last_action, b.door) != (s.state, s.last_action, s.door));
    show(s);

    // --- configuration
    if need.config {
        let config = c.config().await?;
        let advanced = c.advanced().await?;
        let voltage = c.battery().await.ok();
        let keypad_config = if config.keypad2() { c.keypad_config().await.ok() } else { None };
        status.send_modify(|st| {
            st.config = Some(config);
            st.advanced = Some(advanced);
            st.voltage = voltage;
            st.keypad_config = keypad_config;
        });
    }

    // --- with the PIN: access log and keypad
    if c.pin.is_some() {
        let r = with_pin(c, need, status).await;
        if r.as_ref().is_err_and(Error::bad_pin) {
            status.send_modify(|s| s.pin = Pin::Wrong);
        } else {
            r?;
        }
    }
    Ok(need)
}

async fn with_pin<L: Link>(c: &mut Client<'_, L>, need: Need, status: &watch::Sender<Status>) -> Result<(), Error> {
    if need.log {
        let log = c.log(20).await?;
        status.send_modify(|s| s.log = log);
    }
    let (keypad, keypad2) = status.borrow().config.as_ref().map_or((false, false), |c| (c.keypad(), c.keypad2()));
    if need.keypad && keypad {
        let codes = c.codes().await?;
        status.send_modify(|s| s.codes = Some(codes));
        if keypad2 {
            // the first firmware versions do not have them: their absence is not an error
            let fingers = c.fingers().await.unwrap_or_default();
            let info = c.keypad_info().await.ok();
            status.send_modify(|s| {
                s.fingers = fingers;
                s.keypad_info = info;
            });
        }
    }
    Ok(())
}

async fn keypad_command<L: Link>(c: &mut Client<'_, L>, cmd: &Cmd, status: &watch::Sender<Status>) -> Result<(), Error> {
    if c.pin.is_none() {
        return Err(proto::NO_PIN);
    }
    // changes start from the list read now: it may have been changed in the Nuki app
    let find = |list: Vec<Code>, id: u16| list.into_iter().find(|c| c.id == id).ok_or(Error::Refused("this code no longer exists", "questo codice non esiste più"));
    match cmd {
        Cmd::Keypad(k, v) => {
            c.set_keypad(k, *v).await?;
            let new = c.keypad_config().await?;
            status.send_modify(|s| s.keypad_config = Some(new));
            Ok(())
        }
        Cmd::CodeAdd(code) => c.add_code(code).await,
        Cmd::CodeUpdate(code) => {
            let old = find(c.codes().await?, code.id)?;
            // no digits = keep the ones it has
            let code = Code { code: if code.code == 0 { old.code } else { code.code }, ..code.clone() };
            c.update_code(&code).await
        }
        Cmd::CodeEnable(id, on) => {
            let old = find(c.codes().await?, *id)?;
            c.update_code(&Code { enabled: *on, ..old }).await
        }
        Cmd::CodeDelete(id) => c.remove_code(*id).await,
        Cmd::FingerRename(id, name) => c.rename_finger(id, name).await,
        Cmd::FingerDelete(id) => c.remove_finger(id).await,
        _ => Err(proto::BAD_VALUE),
    }
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

// ------------------------------------------------------------------ API

/// State for the page. Without PIN and without the digits of the codes.
pub async fn status() -> ApiResult {
    let hub = HUB.get().ok_or_else(|| ApiError::internal("nuki"))?;
    let s = hub.status.borrow().clone();
    let bluetooth = std::fs::read_dir(settings::file("/sys/class/bluetooth")).is_ok_and(|mut d| d.next().is_some());
    Ok(Json(json!({
        "bluetooth": bluetooth,
        "paired": s.paired,
        "pairing": s.pairing,
        "busy": s.busy,
        "reachable": s.reachable,
        "error": s.error.as_ref().map(Error::text),
        "pin": s.pin,
        "rssi": s.rssi,
        "updated": s.updated,
        "mqtt": s.mqtt,
        "state": s.state,
        "trigger": s.state.as_ref().map(|x| proto::trigger(x.trigger)),
        "voltage": s.voltage,
        "device": s.config.as_ref().map(|c| json!({
            "name": c.name(), "id": format!("{:08X}", c.nuki_id()), "firmware": c.firmware(), "hardware": c.hardware(), "type": c.device_type(),
            "keypad": c.keypad(), "keypad2": c.keypad2(),
        })),
        "settings": s.settings().map(|(k, v, max)| (k.to_string(), json!({ "value": v, "max": max }))).collect::<serde_json::Map<_, _>>(),
        "keypad": { "info": s.keypad_info, "config": s.keypad_config, "codes": s.codes, "fingers": s.fingers },
        "log": s.log,
    })))
}

/// Sends a command to the worker and waits for its result.
async fn send(cmd: Cmd) -> ApiResult {
    let hub = HUB.get().ok_or_else(|| ApiError::internal("nuki"))?;
    let (tx, rx) = oneshot::channel();
    hub.jobs.try_send(Job::new(cmd, Some(tx))).map_err(|_| ApiError(StatusCode::CONFLICT, tr!("too many commands waiting", "troppi comandi in attesa")))?;
    match rx.await {
        Ok(Ok(())) => ok(),
        Ok(Err(e)) => Err(ApiError(StatusCode::BAD_GATEWAY, capital(&e.text()))),
        Err(_) => Err(ApiError::internal("nuki")),
    }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

fn missing() -> ApiError {
    ApiError::bad(tr!("value not valid", "valore non valido"))
}

/// PIN as typed: 4 digits up to the 4.0 models, 6 on the new ones.
fn pin_of(v: &Value) -> Result<Option<u32>, ApiError> {
    match v.as_str().map(str::trim) {
        None | Some("") => Ok(None),
        Some(p) if matches!(p.len(), 4 | 6) && p.bytes().all(|b| b.is_ascii_digit()) => Ok(p.parse().ok()),
        _ => Err(ApiError::bad(tr!("the PIN has 4 or 6 digits", "il PIN ha 4 o 6 cifre"))),
    }
}

/// All the commands of the page: `{"do": "...", ...}`. Only JSON is accepted, so another web site
/// opened in the same browser cannot send them.
pub async fn command(Json(b): Json<Value>) -> ApiResult {
    let text = |k: &str| b[k].as_str().map(String::from).ok_or_else(missing);
    let number = |k: &str| b[k].as_u64().and_then(|v| u16::try_from(v).ok()).ok_or_else(missing);
    let code = || serde_json::from_value::<Code>(b["code"].clone()).map_err(|_| missing());
    let cmd = match b["do"].as_str().unwrap_or_default() {
        "door" => Cmd::Door(match b["action"].as_str() {
            Some(a) => door_action(a).ok_or_else(missing)?,
            None => return Err(missing()),
        }),
        "refresh" => Cmd::Refresh,
        "pin" => Cmd::SetPin(pin_of(&b["pin"])?.ok_or_else(missing)?),
        "setting" => Cmd::Setting(text("key")?, number("value")?),
        "keypad" => Cmd::Keypad(text("key")?, number("value")?),
        "code_add" => Cmd::CodeAdd(code()?),
        "code_update" => Cmd::CodeUpdate(code()?),
        "code_enable" => Cmd::CodeEnable(number("id")?, b["on"].as_bool().ok_or_else(missing)?),
        "code_delete" => Cmd::CodeDelete(number("id")?),
        "finger_rename" => Cmd::FingerRename(text("id")?, text("name")?),
        "finger_delete" => Cmd::FingerDelete(text("id")?),
        "pair" => Cmd::Pair { bridge: b["bridge"].as_bool().unwrap_or(true), pin: pin_of(&b["pin"])?, italian: util::italian() },
        "pair_cancel" => Cmd::PairCancel,
        "unpair" => Cmd::Unpair,
        _ => return Err(missing()),
    };
    if matches!(cmd, Cmd::Door(_)) {
        println!("nuki: from the page: {}", cmd.name());
    }
    send(cmd).await
}

/// Commands for the door, with the numbers of the Nuki API. «unlock» only turns the key; «unlatch»
/// also pulls the latch, and is the one that opens a door without a handle outside.
const DOOR: &[(&str, u8)] = &[("unlock", 1), ("lock", 2), ("unlatch", 3), ("lockngo", 4)];

fn door_action(name: &str) -> Option<u8> {
    DOOR.iter().find(|d| d.0 == name).map(|d| d.1)
}
