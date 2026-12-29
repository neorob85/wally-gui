//! Webcam: the tablet's camera and microphone as an RTSP stream (H.264 and AAC), for VLC, Home
//! Assistant, go2rtc, video recorders or another Wally.
//!
//! - The server (`run`, `client`) speaks RTSP 1.0 over TCP and sends RTP on the same connection or
//!   over UDP, only to the address that asked. Login: Digest, if required by the settings.
//! - `Media` reads camera and microphone and compresses them with two `ffmpeg` processes (the
//!   chips of these tablets cannot encode H.264 with the current kernel). Everything is on only
//!   while somebody is watching, plus a few seconds.
//!
//! No password and no login attempt is written to the log.

use crate::capture::{self, Raw};
use crate::local::{News, Pictures};
use crate::webcam::Webcam;
use crate::audio;
use base64::Engine;
use md5::{Digest, Md5};
use std::collections::{HashMap, VecDeque};
use std::io::{BufReader, Read, Write};
use std::net::{IpAddr, SocketAddr};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU16, AtomicU32, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::{broadcast, watch};
use tokio::time::timeout;

const VIDEO: usize = 0;
const AUDIO: usize = 1;
/// Samples per second of the compressed audio.
const RATE: u32 = 16000;
const CLOCK: [u32; 2] = [90000, RATE];
/// Largest RTP payload: with the headers it fits in a network packet.
const MTU: usize = 1400;
const MAX_CLIENTS: usize = 6;
/// Camera and encoders stay on this long after the last client: many disconnect and come back at once.
const LINGER: Duration = Duration::from_secs(8);

// ------------------------------------------------------------------ control from the app

/// State for the web panel and for the indicator on the screen.
#[derive(Clone, Default, PartialEq, serde::Serialize)]
pub struct Status {
    pub listening: bool,
    /// camera (and microphone) on
    pub active: bool,
    pub clients: usize,
    pub error: String,
    pub audio_error: String,
    /// pictures per second and kbit/s of the last few seconds
    pub fps: f32,
    pub kbps: u32,
}

/// Webcam of the app: started once, it follows the settings.
pub struct Control { settings: watch::Sender<Option<Webcam>>, status: Arc<Mutex<Status>> }

impl Control {
    pub fn start() -> Control {
        let (tx, rx) = watch::channel(None);
        let status = Arc::new(Mutex::new(Status::default()));
        let s = status.clone();
        let _ = std::thread::Builder::new().name("webcam".into()).spawn(move || {
            tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime").block_on(run(rx, s));
        });
        Control { settings: tx, status }
    }

    /// New settings; if they changed whoever is watching is disconnected.
    pub fn set(&self, w: Option<Webcam>) {
        self.settings.send_if_modified(|old| {
            let changed = *old != w;
            *old = w;
            changed
        });
    }

    pub fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }
}

async fn run(mut settings: watch::Receiver<Option<Webcam>>, status: Arc<Mutex<Status>>) {
    loop {
        let cfg = settings.borrow_and_update().clone().filter(|c| c.enabled);
        *status.lock().unwrap() = Status::default();
        let changed = async |s: &mut watch::Receiver<_>| if s.changed().await.is_err() { std::future::pending::<()>().await };
        let Some(cfg) = cfg else {
            changed(&mut settings).await;
            continue;
        };
        match TcpListener::bind(("0.0.0.0", cfg.port)).await {
            Ok(l) => {
                println!("webcam: listening on port {}, login {}", cfg.port, if cfg.login { "required" } else { "not required" });
                status.lock().unwrap().listening = true;
                let media = Arc::new(Media::new(cfg, status.clone()));
                let _closing = Closing(media.clone());
                tokio::select! {
                    _ = changed(&mut settings) => {}
                    _ = serve(l, media) => {}
                }
            }
            Err(e) => {
                eprintln!("webcam, port {}: {e}", cfg.port);
                status.lock().unwrap().error = format!("Port {} cannot be used: {e}", cfg.port);
                let _ = timeout(Duration::from_secs(10), changed(&mut settings)).await;
            }
        }
    }
}

struct Closing(Arc<Media>);
impl Drop for Closing {
    fn drop(&mut self) {
        self.0.closed.store(true, Relaxed);
    }
}

async fn serve(l: TcpListener, media: Arc<Media>) {
    let mut clients = tokio::task::JoinSet::new(); // dropped with this function: all disconnected
    loop {
        tokio::select! {
            Some(_) = clients.join_next() => {}
            c = l.accept() => match c {
                Ok((sock, peer)) if clients.len() < MAX_CLIENTS => {
                    let _ = sock.set_nodelay(true);
                    let m = media.clone();
                    clients.spawn(async move { Client::new(sock, peer, m).run().await });
                }
                Ok(_) => eprintln!("webcam: too many connections"),
                Err(_) => tokio::time::sleep(Duration::from_millis(200)).await,
            }
        }
    }
}

// ------------------------------------------------------------------ camera, microphone and encoders

/// A picture or a block of audio, already divided into RTP packets (number and source are missing).
struct Unit { track: usize, key: bool, packets: Vec<Vec<u8>> }

struct Users { count: usize, running: bool, since: Instant }

struct Media {
    cfg: Webcam,
    audio: bool,
    out: broadcast::Sender<Arc<Unit>>,
    /// SPS and PPS, known after the first picture
    params: watch::Sender<Option<(Vec<u8>, Vec<u8>)>>,
    users: Mutex<Users>,
    closed: AtomicBool,
    start: Instant,
    /// how much the clock of the sound card is late compared to the system one, in microseconds
    drift: AtomicI64,
    pictures: AtomicU32,
    bytes: AtomicUsize,
    playing: AtomicUsize,
    status: Arc<Mutex<Status>>,
}

/// Keeps camera and encoders on.
struct Use(Arc<Media>);
impl Drop for Use {
    fn drop(&mut self) {
        let mut u = self.0.users.lock().unwrap();
        (u.count, u.since) = (u.count - 1, Instant::now());
    }
}

impl Media {
    fn new(cfg: Webcam, status: Arc<Mutex<Status>>) -> Media {
        Media {
            audio: cfg.audio && audio::has_microphone(),
            cfg, status,
            out: broadcast::channel(128).0,
            params: watch::channel(None).0,
            users: Mutex::new(Users { count: 0, running: false, since: Instant::now() }),
            closed: AtomicBool::new(false),
            start: Instant::now(),
            drift: AtomicI64::new(0),
            pictures: AtomicU32::new(0),
            bytes: AtomicUsize::new(0),
            playing: AtomicUsize::new(0),
        }
    }

    fn turn_on(self: &Arc<Media>) -> Use {
        let mut u = self.users.lock().unwrap();
        u.count += 1;
        if !u.running {
            let m = self.clone();
            u.running = std::thread::Builder::new().name("webcam video".into()).spawn(move || m.video()).is_ok();
        }
        drop(u);
        Use(self.clone())
    }

    /// True when it is time to turn off; from then on a new client starts everything again.
    fn finished(&self) -> bool {
        let mut u = self.users.lock().unwrap();
        let end = self.closed.load(Relaxed) || (u.count == 0 && u.since.elapsed() > LINGER);
        u.running = !end;
        end
    }

    fn report(&self, f: impl FnOnce(&mut Status)) {
        if !self.closed.load(Relaxed) {
            f(&mut self.status.lock().unwrap());
        }
    }

    /// RTP time of an instant.
    fn time(&self, track: usize, t: Instant) -> u32 {
        let us = t.saturating_duration_since(self.start).as_micros() as i64 - if track == AUDIO { self.drift.load(Relaxed) } else { 0 };
        (us.max(0) as u64 * CLOCK[track] as u64 / 1_000_000) as u32
    }

    fn send(&self, track: usize, key: bool, mut packets: Vec<Vec<u8>>) {
        if let Some(p) = packets.last_mut() {
            p[1] |= 0x80; // end of the picture (or of the audio block)
        }
        self.bytes.fetch_add(packets.iter().map(Vec::len).sum(), Relaxed);
        let _ = self.out.send(Arc::new(Unit { track, key, packets }));
    }

    /// Thread of the video; it also starts the audio one.
    fn video(self: Arc<Media>) {
        println!("webcam: on ({}, {}x{})", self.cfg.camera, self.cfg.width, self.cfg.height);
        self.report(|s| (s.active, s.error, s.audio_error) = (true, String::new(), String::new()));
        let sound = Arc::new(AtomicBool::new(true));
        if self.audio {
            let (m, on) = (self.clone(), sound.clone());
            let _ = std::thread::Builder::new().name("webcam audio".into()).spawn(move || m.sound(&on));
        }
        let pictures = Pictures::ask(&self.cfg.camera, Some((self.cfg.width, self.cfg.height)), true);
        let mut encoder: Option<(Encoder, Times)> = None;
        let step = Duration::from_secs(1) / self.cfg.fps;
        let (mut due, mut retry) = (Instant::now(), Instant::now());
        let mut measured = Instant::now();
        let mut timing: Vec<Instant> = vec![];
        while !self.finished() {
            if measured.elapsed() >= Duration::from_secs(4) {
                let secs = measured.elapsed().as_secs_f32();
                let (n, b) = (self.pictures.swap(0, Relaxed), self.bytes.swap(0, Relaxed));
                self.report(|s| (s.fps, s.kbps) = ((n as f32 / secs * 10.0).round() / 10.0, (b as f32 * 8.0 / 1000.0 / secs) as u32));
                measured = Instant::now();
            }
            let raw = match pictures.next(Duration::from_millis(300)) {
                News::Frame(raw) => raw,
                News::Status(e) => {
                    self.report(|s| s.error = e);
                    continue;
                }
                News::Nothing => continue,
            };
            // no more pictures than asked; the tolerance is for the irregular ones
            let now = Instant::now();
            if now + step / 4 < due || now < retry {
                continue;
            }
            due = (due + step).max(now);
            // the encoder wants to know how many pictures arrive: in the dark the camera slows down
            if encoder.is_none() && timing.len() < 7 {
                timing.push(now);
                if timing.len() < 7 {
                    continue;
                }
            }
            let fps = timing.last().zip(timing.first()).map_or(1.0, |(b, a)| 6.0 / (*b - *a).as_secs_f32().max(0.1)).round().clamp(1.0, self.cfg.fps as f32) as u32;
            let turned;
            let p: &Raw = if self.cfg.rotation == 0 && !self.cfg.mirror { &raw } else {
                turned = capture::turn(&raw, self.cfg.rotation, self.cfg.mirror);
                &turned
            };
            if encoder.is_none() {
                encoder = Encoder::video(&self, p.width, p.height, fps).inspect_err(|e| self.report(|s| s.error = e.clone())).ok();
            }
            let res = match &mut encoder {
                Some((e, times)) => {
                    times.lock().unwrap().push_back(now);
                    e.stdin.write_all(&p.data).map_err(|e| format!("Video encoder stopped: {e}"))
                }
                None => Err("Video encoder not started".into()),
            };
            match res {
                Ok(()) => self.report(|s| s.error.clear()),
                Err(e) => {
                    eprintln!("webcam: {e}");
                    self.report(|s| if s.error.is_empty() { s.error = e });
                    (encoder, retry) = (None, Instant::now() + Duration::from_secs(3));
                }
            }
        }
        sound.store(false, Relaxed);
        if !self.users.lock().unwrap().running { // unless somebody has already started it again
            self.report(|s| (s.active, s.fps, s.kbps) = (false, 0.0, 0));
        }
        println!("webcam: off");
    }

    /// Thread of the microphone. If something goes wrong the video goes on without sound.
    fn sound(self: Arc<Media>, on: &AtomicBool) {
        while on.load(Relaxed) {
            if let Err(e) = self.record(on) {
                eprintln!("webcam audio: {e}");
                self.report(|s| s.audio_error = e);
                std::thread::sleep(Duration::from_secs(2));
            }
        }
    }

    fn record(self: &Arc<Media>, on: &AtomicBool) -> Result<(), String> {
        let mut mic = audio::Recorder::open()?;
        let gain = 10f32.powf(self.cfg.mic_gain as f32 / 20.0);
        let mut encoder: Option<Encoder> = None;
        let (mut samples, mut total, mut first) = (vec![], 0u64, Instant::now());
        self.drift.store(0, Relaxed);
        while on.load(Relaxed) {
            samples.clear();
            mic.read(&mut samples)?;
            if total == 0 {
                first = Instant::now() - Duration::from_secs_f64(samples.len() as f64 / audio::RATE as f64);
            }
            // the input takes about a second to settle, with a loud thump: silence meanwhile
            let quiet = total < audio::RATE as u64;
            total += samples.len() as u64;
            let late = first.elapsed().as_micros() as i64 - (total * 1_000_000 / audio::RATE as u64) as i64;
            let d = self.drift.load(Relaxed);
            self.drift.store(d + (late - d) / 64, Relaxed);
            let bytes: Vec<u8> = samples.iter().flat_map(|s| if quiet { [0; 2] } else { ((*s as f32 * gain).clamp(-32768.0, 32767.0) as i16).to_le_bytes() }).collect();
            if encoder.is_none() {
                encoder = Some(Encoder::audio(self, first)?);
                self.report(|s| s.audio_error.clear());
            }
            encoder.as_mut().unwrap().stdin.write_all(&bytes).map_err(|e| format!("Audio encoder stopped: {e}"))?;
        }
        Ok(())
    }
}

/// When the pictures inside the encoder were taken: they come out in the same order.
type Times = Arc<Mutex<VecDeque<Instant>>>;

/// An `ffmpeg` process that compresses, and the thread that reads its result.
struct Encoder { child: Child, stdin: ChildStdin }

impl Encoder {
    fn start(args: &str) -> Result<(Encoder, BufReader<ChildStdout>), String> {
        // low priority: the interface comes first
        let mut child = Command::new("nice").args(["-n", "5", "ffmpeg", "-v", "error", "-nostdin", "-probesize", "32", "-analyzeduration", "0", "-fflags", "nobuffer"]).args(args.split_whitespace())
            .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(|e| format!("ffmpeg: {e}"))?;
        let (stdin, out) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
        Ok((Encoder { child, stdin }, BufReader::new(out)))
    }

    /// H.264 without delay: no pictures out of order, a complete one every 2 seconds. The FLV format
    /// is only a wrapping that gives the length of every picture.
    fn video(m: &Arc<Media>, w: u32, h: u32, fps: u32) -> Result<(Encoder, Times), String> {
        if !has_ffmpeg() {
            return Err("The ffmpeg package is missing on the tablet".into());
        }
        let (b, gop) = (m.cfg.bitrate, fps * 2);
        println!("webcam: H.264 {w}x{h}, {fps} pictures per second");
        let (e, mut out) = Encoder::start(&format!(
            "-f rawvideo -pix_fmt nv12 -s {w}x{h} -framerate {fps} -i pipe:0 -an \
             -c:v libx264 -preset ultrafast -tune zerolatency -profile:v baseline -threads 2 -fps_mode passthrough \
             -g {gop} -keyint_min {gop} -sc_threshold 0 -b:v {b}k -maxrate {b}k -bufsize {b}k \
             -flush_packets 1 -flvflags no_duration_filesize -f flv pipe:1"))?;
        let (m, times) = (m.clone(), Times::default());
        let taken = times.clone();
        std::thread::spawn(move || {
            let mut header = [0; 13];
            if out.read_exact(&mut header).is_err() {
                return;
            }
            while let Some((kind, data)) = flv_tag(&mut out) {
                if kind != 9 || data.len() < 5 {
                    continue;
                }
                if data[1] == 0 {
                    if let Some(p) = avc_header(&data[5..]) {
                        m.params.send_replace(Some(p));
                    }
                    continue;
                }
                let key = data[0] >> 4 == 1;
                let ts = m.time(VIDEO, taken.lock().unwrap().pop_front().unwrap_or_else(Instant::now));
                let mut packets = vec![];
                if key && let Some((sps, pps)) = &*m.params.borrow() {
                    h264_packets(sps, ts, &mut packets);
                    h264_packets(pps, ts, &mut packets);
                }
                length_nals(&data[5..]).filter(|n| matches!(n[0] & 31, 1 | 5)).for_each(|n| h264_packets(n, ts, &mut packets));
                m.pictures.fetch_add(1, Relaxed);
                m.send(VIDEO, key, packets);
            }
        });
        Ok((e, times))
    }

    fn audio(m: &Arc<Media>, first: Instant) -> Result<Encoder, String> {
        let (e, mut out) = Encoder::start(&format!("-f s16le -ar {} -ac 1 -i pipe:0 -vn -c:a aac -ar {RATE} -b:a 48k -flush_packets 1 -f adts pipe:1", audio::RATE))?;
        let start = (first.saturating_duration_since(m.start).as_micros() as u64 * RATE as u64 / 1_000_000) as u32;
        let m = m.clone();
        std::thread::spawn(move || {
            // the first block is the one the encoder uses to warm up
            let mut ts = start.wrapping_sub(1024);
            while let Some(data) = adts_frame(&mut out) {
                let mut p = rtp_header(97, ts);
                p.extend([0, 16]); // one block: 16 bits of headers
                p.extend(((data.len() as u16) << 3).to_be_bytes());
                p.extend(data);
                m.send(AUDIO, true, vec![p]);
                ts = ts.wrapping_add(1024);
            }
        });
        Ok(e)
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn has_ffmpeg() -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join("ffmpeg").exists())) || std::path::Path::new("/usr/bin/ffmpeg").exists()
}

/// (kind, content) of the next FLV block.
fn flv_tag(r: &mut impl Read) -> Option<(u8, Vec<u8>)> {
    let mut h = [0; 11];
    r.read_exact(&mut h).ok()?;
    let mut data = vec![0; u32::from_be_bytes([0, h[1], h[2], h[3]]) as usize];
    r.read_exact(&mut data).ok()?;
    r.read_exact(&mut [0; 4]).ok()?;
    Some((h[0], data))
}

/// First SPS and PPS of an `avcC` header.
fn avc_header(d: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let part = |at: usize| {
        let n = u16::from_be_bytes([*d.get(at)?, *d.get(at + 1)?]) as usize;
        Some((d.get(at + 2..at + 2 + n)?.to_vec(), at + 2 + n))
    };
    let (sps, end) = part(6)?;
    let (pps, _) = part(end + 1)?;
    (sps.len() > 3 && !pps.is_empty()).then_some((sps, pps))
}

/// NAL units preceded by their length on 4 bytes.
fn length_nals(mut d: &[u8]) -> impl Iterator<Item = &[u8]> {
    std::iter::from_fn(move || {
        let (n, rest) = d.split_first_chunk::<4>()?;
        let n = u32::from_be_bytes(*n) as usize;
        let nal = rest.get(..n).filter(|n| !n.is_empty())?;
        d = &rest[n..];
        Some(nal)
    })
}

/// Next AAC block, without its ADTS header.
fn adts_frame(r: &mut impl Read) -> Option<Vec<u8>> {
    let mut h = [0; 7];
    r.read_exact(&mut h).ok()?;
    if h[0] != 0xff || h[1] & 0xf0 != 0xf0 {
        return None;
    }
    let len = (h[3] as usize & 3) << 11 | (h[4] as usize) << 3 | h[5] as usize >> 5;
    let extra = if h[1] & 1 == 0 { 2 } else { 0 }; // checksum
    let mut data = vec![0; len.checked_sub(7)?];
    r.read_exact(&mut data).ok()?;
    data.drain(..extra.min(data.len()));
    Some(data)
}

fn rtp_header(kind: u8, ts: u32) -> Vec<u8> {
    let mut p = Vec::with_capacity(MTU + 20);
    p.extend([0x80, kind, 0, 0]);
    p.extend(ts.to_be_bytes());
    p.extend([0; 4]);
    p
}

/// A NAL unit in one packet, or in several pieces if it is too large (FU-A).
fn h264_packets(nal: &[u8], ts: u32, out: &mut Vec<Vec<u8>>) {
    if nal.len() <= MTU {
        let mut p = rtp_header(96, ts);
        p.extend(nal);
        out.push(p);
        return;
    }
    let pieces = nal[1..].chunks(MTU - 2);
    let last = pieces.len() - 1;
    for (i, piece) in pieces.enumerate() {
        let mut p = rtp_header(96, ts);
        p.push(nal[0] & 0xe0 | 28);
        p.push(nal[0] & 31 | if i == 0 { 0x80 } else { 0 } | if i == last { 0x40 } else { 0 });
        p.extend(piece);
        out.push(p);
    }
}

// ------------------------------------------------------------------ RTSP

struct Request { method: String, uri: String, headers: HashMap<String, String> }

impl Request {
    fn header(&self, name: &str) -> &str {
        self.headers.get(name).map_or("", |s| s.as_str())
    }
}

/// Takes the next request out of the received data; the RTCP blocks between them are skipped.
/// `Err` = this is not RTSP.
fn take_request(buf: &mut Vec<u8>) -> Result<Option<Request>, ()> {
    while buf.first() == Some(&b'$') {
        let Some(h) = buf.get(..4) else { return Ok(None) };
        let n = 4 + u16::from_be_bytes([h[2], h[3]]) as usize;
        if buf.len() < n {
            return Ok(None);
        }
        buf.drain(..n);
    }
    let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") else {
        return if buf.len() > 16384 { Err(()) } else { Ok(None) };
    };
    let text = String::from_utf8(buf[..end].to_vec()).map_err(|_| ())?;
    let mut lines = text.trim_start().split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let (Some(method), Some(uri), Some("RTSP/1.0")) = (first.next(), first.next(), first.next()) else { return Err(()) };
    let headers: HashMap<String, String> = lines.filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_lowercase(), v.trim().to_string())).collect();
    let body = headers.get("content-length").map_or(Ok(0), |n| n.parse::<usize>()).map_err(|_| ())?;
    if body > 65536 {
        return Err(());
    }
    if buf.len() < end + 4 + body {
        return Ok(None);
    }
    let r = Request { method: method.into(), uri: uri.into(), headers };
    buf.drain(..end + 4 + body);
    Ok(Some(r))
}

/// Path of an address, without host, query and slashes at the ends.
fn path_of(uri: &str) -> &str {
    let p = match uri.split_once("://") {
        Some((_, rest)) => rest.split_once('/').map_or("", |x| x.1),
        None => uri,
    };
    p.split('?').next().unwrap_or("").trim_matches('/')
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

fn md5(text: &str) -> String {
    hex(&Md5::digest(text.as_bytes()))
}

fn random<const N: usize>() -> [u8; N] {
    let mut b = [0; N];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).expect("/dev/urandom");
    b
}

/// Checks an `Authorization: Digest` header.
fn authorized(header: &str, method: &str, nonce: &str, user: &str, password: &str) -> bool {
    let Some(rest) = header.strip_prefix("Digest ") else { return false };
    let mut f: HashMap<&str, &str> = HashMap::new();
    // values are between quotes and can contain commas
    let mut s = rest.trim();
    while let Some((k, v)) = s.split_once('=') {
        let (v, next) = match v.strip_prefix('"') {
            Some(q) => q.split_once('"').unwrap_or((q, "")),
            None => v.split_once(',').unwrap_or((v, "")),
        };
        f.insert(k.trim(), v.trim());
        s = next.trim_start_matches([',', ' ']);
    }
    let get = |k: &str| f.get(k).copied().unwrap_or("");
    let expected = md5(&format!("{}:{nonce}:{}", md5(&format!("{user}:{REALM}:{password}")), md5(&format!("{method}:{}", get("uri")))));
    let given = get("response").to_lowercase();
    // same time whatever the wrong digit is
    let same = given.len() == expected.len() && given.bytes().zip(expected.bytes()).fold(0, |a, (x, y)| a | (x ^ y)) == 0;
    get("nonce") == nonce && get("username") == user && same
}

const REALM: &str = "Wally";

/// Where the packets of a track go.
enum Way { Tcp(u8), Udp { rtp: UdpSocket, rtcp: UdpSocket } }

struct Track { way: Way, ssrc: u32, seq: u16, packets: u32, octets: u32, wait_key: bool }

struct Client {
    sock: TcpStream,
    peer: IpAddr,
    media: Arc<Media>,
    nonce: String,
    session: String,
    tracks: [Option<Track>; 2],
    playing: Option<broadcast::Receiver<Arc<Unit>>>,
    on: Option<Use>,
    seen: Instant,
}

impl Drop for Client {
    fn drop(&mut self) {
        self.play(false);
    }
}

type Closed = std::io::Error;

impl Client {
    fn new(sock: TcpStream, peer: SocketAddr, media: Arc<Media>) -> Client {
        Client { sock, peer: peer.ip(), media, nonce: hex(&random::<16>()), session: hex(&random::<8>()), tracks: [None, None], playing: None, on: None, seen: Instant::now() }
    }

    fn play(&mut self, on: bool) {
        if on != self.playing.is_some() {
            if on { self.media.playing.fetch_add(1, Relaxed) } else { self.media.playing.fetch_sub(1, Relaxed) };
            let n = self.media.playing.load(Relaxed);
            self.media.report(|s| s.clients = n);
            println!("webcam: {} {}, {n} watching", self.peer, if on { "connected" } else { "disconnected" });
        }
        self.playing = on.then(|| self.media.out.subscribe());
    }

    async fn run(mut self) -> Result<(), Closed> {
        let mut buf = vec![];
        let mut report = tokio::time::interval(Duration::from_secs(5));
        loop {
            let unit = async {
                match &mut self.playing {
                    Some(rx) => rx.recv().await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                n = self.sock.read_buf(&mut buf) => {
                    if n? == 0 {
                        return Ok(());
                    }
                    self.seen = Instant::now();
                    loop {
                        match take_request(&mut buf) {
                            Ok(Some(r)) => if !self.answer(r).await? { return Ok(()) },
                            Ok(None) => break,
                            Err(()) => return Ok(()),
                        }
                    }
                }
                u = unit => match u {
                    Ok(u) => self.send(&u).await?,
                    // the network does not keep up: the video starts again from a complete picture
                    Err(broadcast::error::RecvError::Lagged(_)) => if let Some(t) = &mut self.tracks[VIDEO] { t.wait_key = true },
                    Err(_) => return Ok(()),
                },
                _ = report.tick() => {
                    if self.playing.is_some() { self.send_reports().await? }
                    let mut udp = false;
                    for t in self.tracks.iter().flatten() {
                        if let Way::Udp { rtp, rtcp } = &t.way {
                            udp = true;
                            for s in [rtp, rtcp] {
                                while s.try_recv(&mut [0; 1500]).is_ok() { self.seen = Instant::now() }
                            }
                        }
                    }
                    // over TCP a client that is gone blocks the writes; without playing nobody can stay forever
                    if (udp || self.playing.is_none()) && self.seen.elapsed() > Duration::from_secs(90) {
                        return Ok(());
                    }
                }
            }
        }
    }

    async fn write(&mut self, data: &[u8]) -> Result<(), Closed> {
        timeout(Duration::from_secs(10), self.sock.write_all(data)).await.map_err(|_| Closed::from(std::io::ErrorKind::TimedOut))?
    }

    async fn send(&mut self, u: &Unit) -> Result<(), Closed> {
        let Some(t) = &mut self.tracks[u.track] else { return Ok(()) };
        if t.wait_key && !u.key {
            return Ok(());
        }
        t.wait_key = false;
        let mut tcp = vec![];
        for p in &u.packets {
            let start = tcp.len();
            if let Way::Tcp(ch) = t.way {
                tcp.extend([b'$', ch]);
                tcp.extend((p.len() as u16).to_be_bytes());
            }
            let at = tcp.len();
            tcp.extend(p);
            tcp[at + 2..at + 4].copy_from_slice(&t.seq.to_be_bytes());
            tcp[at + 8..at + 12].copy_from_slice(&t.ssrc.to_be_bytes());
            t.seq = t.seq.wrapping_add(1);
            t.packets = t.packets.wrapping_add(1);
            t.octets = t.octets.wrapping_add(p.len() as u32 - 12);
            if let Way::Udp { rtp, .. } = &t.way {
                let _ = rtp.send(&tcp[start..]).await; // a lost packet is normal
                tcp.clear();
            }
        }
        if tcp.is_empty() { Ok(()) } else { self.write(&tcp).await }
    }

    /// RTCP: relation between the RTP times and the clock, to keep audio and video together.
    async fn send_reports(&mut self) -> Result<(), Closed> {
        let ntp = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        let now = Instant::now();
        let mut tcp = vec![];
        for (i, t) in self.tracks.iter().enumerate().filter_map(|(i, t)| Some((i, t.as_ref()?))) {
            let mut r = vec![0x80, 200, 0, 6];
            for v in [t.ssrc, (ntp.as_secs() + 2_208_988_800) as u32, (((ntp.subsec_nanos() as u64) << 32) / 1_000_000_000) as u32, self.media.time(i, now), t.packets, t.octets] {
                r.extend(v.to_be_bytes());
            }
            // name of the source (SDES, CNAME): the same for the two tracks
            r.extend([0x81, 202, 0, 3]);
            r.extend(t.ssrc.to_be_bytes());
            r.extend(b"\x01\x05wally\0");
            match &t.way {
                Way::Tcp(ch) => {
                    tcp.extend([b'$', ch + 1]);
                    tcp.extend((r.len() as u16).to_be_bytes());
                    tcp.extend(r);
                }
                Way::Udp { rtcp, .. } => { let _ = rtcp.send(&r).await; }
            }
        }
        if tcp.is_empty() { Ok(()) } else { self.write(&tcp).await }
    }

    async fn reply(&mut self, r: &Request, code: &str, headers: &str, body: &str) -> Result<(), Closed> {
        let length = if body.is_empty() { String::new() } else { format!("Content-Length: {}\r\n", body.len()) };
        let cseq: String = r.header("cseq").chars().filter(char::is_ascii_digit).collect();
        self.write(format!("RTSP/1.0 {code}\r\nCSeq: {cseq}\r\nServer: Wally\r\n{headers}{length}\r\n{body}").as_bytes()).await
    }

    /// Answers a request; `false` = close the connection.
    async fn answer(&mut self, r: Request) -> Result<bool, Closed> {
        if r.method == "OPTIONS" {
            self.reply(&r, "200 OK", "Public: OPTIONS, DESCRIBE, SETUP, PLAY, PAUSE, GET_PARAMETER, SET_PARAMETER, TEARDOWN\r\n", "").await?;
            return Ok(true);
        }
        let c = &self.media.cfg;
        if c.login && !authorized(r.header("authorization"), &r.method, &self.nonce, &c.user, &c.password) {
            if !r.header("authorization").is_empty() {
                tokio::time::sleep(Duration::from_secs(1)).await; // against those who try many passwords
            }
            let h = format!("WWW-Authenticate: Digest realm=\"{REALM}\", nonce=\"{}\"\r\n", self.nonce);
            self.reply(&r, "401 Unauthorized", &h, "").await?;
            return Ok(true);
        }
        let session = format!("Session: {};timeout=60\r\n", self.session);
        let path = path_of(&r.uri).to_string();
        let track = path.strip_prefix(&c.path).and_then(|p| match p { "/trackID=0" => Some(VIDEO), "/trackID=1" if self.media.audio => Some(AUDIO), _ => None });
        match r.method.as_str() {
            "DESCRIBE" if path == c.path => {
                self.on = Some(self.media.turn_on());
                let mut params = self.media.params.subscribe();
                let found = match timeout(Duration::from_secs(12), params.wait_for(|p| p.is_some())).await {
                    Ok(Ok(p)) => p.clone(),
                    _ => None,
                };
                let Some((sps, pps)) = found else {
                    self.reply(&r, "503 Service Unavailable", "", "").await?;
                    return Ok(false);
                };
                let local = self.sock.local_addr()?.ip();
                let base = format!("Content-Type: application/sdp\r\nContent-Base: rtsp://{}/{}/\r\n", self.sock.local_addr()?, self.media.cfg.path);
                self.reply(&r, "200 OK", &base, &sdp(local, &sps, &pps, self.media.audio)).await?;
            }
            "SETUP" => {
                let Some(track) = track else {
                    self.reply(&r, "404 Not Found", "", "").await?;
                    return Ok(true);
                };
                let Some((way, transport)) = self.transport(r.header("transport"), track).await else {
                    self.reply(&r, "461 Unsupported Transport", "", "").await?;
                    return Ok(true);
                };
                if self.on.is_none() {
                    self.on = Some(self.media.turn_on());
                }
                let ssrc = u32::from_be_bytes(random());
                self.tracks[track] = Some(Track { way, ssrc, seq: u16::from_be_bytes(random()), packets: 0, octets: 0, wait_key: true });
                self.reply(&r, "200 OK", &format!("Transport: {transport};ssrc={ssrc:08X}\r\n{session}"), "").await?;
            }
            "PLAY" if self.tracks.iter().any(Option::is_some) => {
                let host = self.sock.local_addr()?;
                let now = Instant::now();
                let info: Vec<String> = self.tracks.iter().enumerate().filter_map(|(i, t)| {
                    Some(format!("url=rtsp://{host}/{}/trackID={i};seq={};rtptime={}", self.media.cfg.path, t.as_ref()?.seq, self.media.time(i, now)))
                }).collect();
                self.reply(&r, "200 OK", &format!("{session}Range: npt=now-\r\nRTP-Info: {}\r\n", info.join(",")), "").await?;
                self.play(true);
                self.send_reports().await?;
            }
            "PAUSE" => {
                self.play(false);
                self.tracks.iter_mut().flatten().for_each(|t| t.wait_key = true);
                self.reply(&r, "200 OK", &session, "").await?;
            }
            "GET_PARAMETER" | "SET_PARAMETER" => self.reply(&r, "200 OK", &session, "").await?,
            "TEARDOWN" => {
                self.reply(&r, "200 OK", &session, "").await?;
                return Ok(false);
            }
            "DESCRIBE" => self.reply(&r, "404 Not Found", "", "").await?,
            "PLAY" => self.reply(&r, "455 Method Not Valid in This State", "", "").await?,
            _ => self.reply(&r, "501 Not Implemented", "", "").await?,
        }
        Ok(true)
    }

    /// Chooses the first usable transport among those proposed. UDP goes only to the address of
    /// the connection: with another destination the tablet could be used to flood somebody.
    async fn transport(&self, header: &str, track: usize) -> Option<(Way, String)> {
        for t in header.split(',').map(str::trim) {
            let field = |k: &str| t.split(';').find_map(|f| f.trim().strip_prefix(k)?.strip_prefix('='));
            if t.starts_with("RTP/AVP/TCP") {
                let ch = field("interleaved").map_or(Some(track as u8 * 2), |v| v.split('-').next()?.parse().ok()).filter(|c| *c < 255)?;
                return Some((Way::Tcp(ch), format!("RTP/AVP/TCP;unicast;interleaved={ch}-{}", ch + 1)));
            }
            if t.starts_with("RTP/AVP") && !t.contains("multicast") {
                let port: u16 = field("client_port")?.split('-').next()?.parse().ok().filter(|p| (1024..65535).contains(p))?;
                let (rtp, rtcp, own) = udp_pair().await?;
                rtp.connect((self.peer, port)).await.ok()?;
                rtcp.connect((self.peer, port + 1)).await.ok()?;
                return Some((Way::Udp { rtp, rtcp }, format!("RTP/AVP;unicast;client_port={port}-{};server_port={own}-{}", port + 1, own + 1)));
            }
        }
        None
    }
}

/// Two consecutive UDP ports, the first one even.
async fn udp_pair() -> Option<(UdpSocket, UdpSocket, u16)> {
    static NEXT: AtomicU16 = AtomicU16::new(0);
    for _ in 0..50 {
        let port = 40000 + NEXT.fetch_add(2, Relaxed) % 2000;
        if let (Ok(a), Ok(b)) = (UdpSocket::bind(("0.0.0.0", port)).await, UdpSocket::bind(("0.0.0.0", port + 1)).await) {
            return Some((a, b, port));
        }
    }
    None
}

/// Description of the stream.
fn sdp(ip: IpAddr, sps: &[u8], pps: &[u8], audio: bool) -> String {
    let b64 = |d: &[u8]| base64::engine::general_purpose::STANDARD.encode(d);
    let mut s = format!(
        "v=0\r\no=- 1 1 IN IP4 {ip}\r\ns=Wally\r\nc=IN IP4 0.0.0.0\r\nt=0 0\r\na=control:*\r\na=range:npt=now-\r\n\
         m=video 0 RTP/AVP 96\r\na=rtpmap:96 H264/90000\r\na=fmtp:96 packetization-mode=1;profile-level-id={};sprop-parameter-sets={},{}\r\na=control:trackID=0\r\n",
        hex(&sps[1..4]).to_uppercase(), b64(sps), b64(pps));
    if audio {
        // 1408 = AAC-LC, 16 kHz, one channel
        s += &format!("m=audio 0 RTP/AVP 97\r\na=rtpmap:97 MPEG4-GENERIC/{RATE}/1\r\n\
            a=fmtp:97 streamtype=5;profile-level-id=1;mode=AAC-hbr;sizelength=13;indexlength=3;indexdeltalength=3;config=1408\r\na=control:trackID=1\r\n");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests() {
        // an RTCP block, a request with a body and the start of another one
        let mut b = b"$\x01\x00\x02xxGET_PARAMETER rtsp://t:8554/webcam RTSP/1.0\r\nCSeq: 4\r\nContent-Length: 3\r\n\r\nabcPLAY rtsp".to_vec();
        let r = take_request(&mut b).unwrap().unwrap();
        assert_eq!((r.method.as_str(), r.header("cseq"), b.as_slice()), ("GET_PARAMETER", "4", &b"PLAY rtsp"[..]));
        assert!(take_request(&mut b).unwrap().is_none());
        assert!(take_request(&mut b"GET / HTTP/1.1\r\n\r\n".to_vec()).is_err());
        assert!(take_request(&mut vec![b'x'; 20000]).is_err());
        assert_eq!(path_of("rtsp://xxx.xxx.xxx.xxx:8554/webcam/trackID=0"), "webcam/trackID=0");
        assert_eq!((path_of("rtsp://xxx.xxx.xxx.xxx:8554/webcam/?a=/b"), path_of("rtsp://xxx.xxx.xxx.xxx")), ("webcam", ""));
    }

    #[test]
    fn login() {
        let header = |user: &str, password: &str, nonce: &str| {
            let r = md5(&format!("{}:{nonce}:{}", md5(&format!("{user}:Wally:{password}")), md5("DESCRIBE:rtsp://t/a,b")));
            format!("Digest username=\"{user}\", realm=\"Wally\", nonce=\"{nonce}\", uri=\"rtsp://t/a,b\", response=\"{r}\"")
        };
        let ok = |h: &str| authorized(h, "DESCRIBE", "n1", "wally", "se=cr,et");
        assert!(ok(&header("wally", "se=cr,et", "n1")));
        assert!(!ok(&header("wally", "wrong", "n1")));
        assert!(!ok(&header("other", "se=cr,et", "n1")));
        assert!(!ok(&header("wally", "se=cr,et", "n0"))); // another connection
        assert!(!authorized(&header("wally", "se=cr,et", "n1"), "PLAY", "n1", "wally", "se=cr,et"));
        assert!(!ok("") && !ok("Digest ") && !ok("Basic d2FsbHk6"));
    }

    #[test]
    fn packets() {
        let nal: Vec<u8> = [0x65].into_iter().chain((0..3000).map(|i| i as u8)).collect();
        let mut out = vec![];
        h264_packets(&nal, 7, &mut out);
        assert_eq!(out.len(), 3);
        assert_eq!((out[0][12..14].to_vec(), out[1][13], out[2][13]), (vec![0x7c, 0x85], 0x05, 0x45));
        let back: Vec<u8> = out.iter().flat_map(|p| p[14..].to_vec()).collect();
        assert_eq!(back, nal[1..]);
        assert!(out.iter().all(|p| p.len() <= MTU + 12 && p[4..8] == [0, 0, 0, 7]));
    }

    #[test]
    fn wrappings() {
        let d = [&[0, 0, 0, 2, 9, 1, 0, 0, 0, 1, 5][..], &[0, 0, 9]].concat();
        assert_eq!(length_nals(&d).collect::<Vec<_>>(), [&[9u8, 1][..], &[5]]);
        let avcc = [1, 66, 0, 31, 255, 0xe1, 0, 4, 0x67, 66, 0, 31, 1, 0, 2, 0x68, 9];
        assert_eq!(avc_header(&avcc).unwrap(), (vec![0x67, 66, 0, 31], vec![0x68, 9]));
        assert!(avc_header(&avcc[..12]).is_none());
        let mut a = &[0xff, 0xf1, 0x60, 0x40, 0x01, 0x3f, 0xfc, 1, 2, 0xff][..];
        assert_eq!(adts_frame(&mut a).unwrap(), [1, 2]);
        assert!(adts_frame(&mut a).is_none());
    }
}
