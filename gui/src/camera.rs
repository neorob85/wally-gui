//! Cameras: live video (RTSP, H.264 decoded in hardware or by the CPU) with audio, or pictures at
//! intervals (JPEG over HTTP; if missing, a frame of the stream).
//!
//! Every visible camera has a thread of its own, which leaves the latest picture in `Shared`; the
//! interface thread takes it. Late pictures are lost: only the most recent one counts.
//! Error messages never contain the addresses, which can contain the password.

use crate::audio;
use crate::cameras::{Camera, encode};
use crate::h264;
use crate::decoder::{Decoder, Frame};
use crate::local;
use futures_util::StreamExt;
use retina::client::{Credentials, PlayOptions, Session, SessionOptions, SetupOptions, TcpTransportOptions, Transport};
use retina::codec::{CodecItem, FrameFormat, ParameterSetInsertion, ParametersRef, aac, h26x};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::time::timeout;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Live,
    /// one picture every N seconds
    Every(f64),
}

#[derive(Default)]
struct Shared {
    frame: Mutex<Option<Frame>>,
    /// "" = all fine, otherwise what to show; the boolean says whether it changed
    status: Mutex<(String, bool)>,
    volume: AtomicU32,
    stop: tokio::sync::Notify,
    stopped: std::sync::atomic::AtomicBool,
}

impl Shared {
    fn set_status(&self, s: &str) {
        let mut g = self.status.lock().unwrap();
        if g.0 != s {
            *g = (s.to_string(), true);
        }
    }
    fn show(&self, f: Frame) {
        *self.frame.lock().unwrap() = Some(f);
        self.set_status("");
    }
}

/// What a widget shows: a camera of the network or the tablet's own one.
#[derive(Clone, PartialEq)]
pub enum Source { Network(Camera), Tablet(local::View) }

/// Status shown while connecting (the interface hides it over a picture already there).
pub const CONNECTING: &str = "Connecting…";

/// Running camera; it stops when it is dropped.
pub struct Stream { shared: Arc<Shared> }

impl Stream {
    pub fn start(source: Source, mode: Mode, with_audio: bool) -> Stream {
        let shared = Arc::new(Shared::default());
        shared.set_status(CONNECTING);
        let s = shared.clone();
        let cam = match source {
            Source::Network(c) => c,
            Source::Tablet(view) => {
                let _ = std::thread::Builder::new().name("camera".into()).spawn(move || show_local(&view, &s));
                return Stream { shared };
            }
        };
        let _ = std::thread::Builder::new().name("camera".into()).spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
            rt.block_on(async {
                tokio::select! {
                    _ = s.stop.notified() => {}
                    _ = run(&cam, mode, with_audio, &s) => {}
                }
            });
        });
        Stream { shared }
    }

    /// Latest picture received, if it has not been taken yet.
    pub fn frame(&self) -> Option<Frame> {
        self.shared.frame.lock().unwrap().take()
    }

    /// New status message, if it changed.
    pub fn status(&self) -> Option<String> {
        let mut g = self.shared.status.lock().unwrap();
        std::mem::take(&mut g.1).then(|| g.0.clone())
    }

    /// Volume 0–100; with 0 the audio is not even decoded.
    pub fn set_volume(&self, v: u32) {
        self.shared.volume.store(v, Ordering::Relaxed);
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.shared.stopped.store(true, Ordering::Relaxed);
        self.shared.stop.notify_one();
    }
}

/// The tablet's own camera, as long as the widget stays visible.
fn show_local(view: &local::View, s: &Shared) {
    // about 12 pictures per second: smooth enough, and it leaves the processor to the rest
    const STEP: Duration = Duration::from_millis(80);
    let pictures = local::Pictures::ask(&view.camera, None, false);
    let mut due = Instant::now();
    while !s.stopped.load(Ordering::Relaxed) {
        match pictures.next(Duration::from_millis(200)) {
            // while the screen has not taken the previous one yet, another would be wasted work
            local::News::Frame(raw) if Instant::now() + STEP / 4 >= due && s.frame.lock().unwrap().is_none() => {
                due = (due + STEP).max(Instant::now());
                s.show(view.draw(&raw));
            }
            local::News::Frame(_) => {}
            local::News::Status(t) => s.set_status(&t),
            local::News::Nothing => {}
        }
    }
}

struct Failure { text: String, auth: bool }

impl From<String> for Failure {
    fn from(text: String) -> Self { Failure { text, auth: false } }
}

fn auth_failure() -> Failure {
    Failure { text: "Wrong user or password".into(), auth: true }
}

/// Recently refused logins. Opening and closing the tabs would start from scratch every time,
/// and after a few wrong attempts many cameras (Reolink among them) lock up.
static REFUSED: Mutex<Vec<(Camera, Instant)>> = Mutex::new(vec![]);
const REFUSED_WAIT: Duration = Duration::from_secs(120);

fn refused_wait(cam: &Camera) -> Option<Duration> {
    let mut list = REFUSED.lock().unwrap();
    list.retain(|(_, t)| t.elapsed() < REFUSED_WAIT);
    list.iter().find(|(c, _)| c == cam).map(|(_, t)| REFUSED_WAIT.saturating_sub(t.elapsed()))
}

/// Repeats while the camera stays visible, retrying after errors.
async fn run(cam: &Camera, mode: Mode, with_audio: bool, s: &Shared) {
    let mut errors = 0;
    loop {
        if let Some(wait) = refused_wait(cam) {
            s.set_status(&auth_failure().text);
            tokio::time::sleep(wait).await;
        }
        let start = Instant::now();
        let res = match mode {
            Mode::Live => play(cam, with_audio, s).await,
            Mode::Every(_) => snapshot(cam).await.map(|(f, _)| s.show(f)),
        };
        let wait = match res {
            Ok(()) => {
                errors = 0;
                match mode {
                    Mode::Live => 2.0,
                    Mode::Every(secs) => (secs.max(1.0) - start.elapsed().as_secs_f64()).max(0.2),
                }
            }
            Err(e) => {
                eprintln!("camera «{}»: {}", cam.name, e.text);
                s.set_status(&e.text);
                // if it had worked for a long time it is a new interruption: start again from the short wait
                errors = if start.elapsed() > Duration::from_secs(60) { 1 } else { errors + 1 };
                if e.auth {
                    REFUSED.lock().unwrap().push((cam.clone(), Instant::now()));
                    0.0
                } else { [2.0, 5.0, 10.0, 30.0][(errors - 1usize).min(3)] }
            }
        };
        tokio::time::sleep(Duration::from_secs_f64(wait)).await;
    }
}

const CONNECT: Duration = Duration::from_secs(8);

fn rtsp_error(e: retina::Error) -> Failure {
    match e.status_code() {
        Some(401 | 403) => auth_failure(),
        Some(404 | 454) => "Video stream not found: check the address".to_string().into(),
        Some(c) => format!("The camera answers with error {c}").into(),
        None => {
            let t = e.to_string().to_lowercase();
            let text = if t.contains("refused") {
                "Connection refused: is RTSP enabled on the camera?"
            } else if t.contains("unreachable") || t.contains("no route") || t.contains("timed out") {
                "Camera unreachable"
            } else {
                "Video stream interrupted"
            };
            text.to_string().into()
        }
    }
}

/// Open connection: the session and which streams are video and audio.
struct Opened { session: retina::client::Demuxed, video: usize, audio: Option<(usize, String)> }

async fn open(cam: &Camera, with_audio: bool) -> Result<Opened, Failure> {
    let url = url::Url::parse(&cam.stream).map_err(|_| "Invalid video address".to_string())?;
    let creds = (!cam.user.is_empty()).then(|| Credentials { username: cam.user.clone(), password: cam.password.clone() });
    let unreachable = |_| Failure::from("Camera unreachable".to_string());
    let mut session = timeout(CONNECT, Session::describe(url, SessionOptions::default().creds(creds).user_agent("wally".into()))).await.map_err(unreachable)?.map_err(rtsp_error)?;
    let codecs: Vec<(String, String)> = session.streams().iter().map(|s| (s.media().to_string(), s.encoding_name().to_lowercase())).collect();
    let Some(video) = codecs.iter().position(|(m, c)| m == "video" && c == "h264") else {
        let other = codecs.iter().find(|(m, _)| m == "video").map(|(_, c)| c.to_uppercase());
        return Err(match other.as_deref() {
            Some("H265") => "The stream is H.265, not supported: use the H.264 secondary stream".to_string(),
            Some(c) => format!("Video format {c} not supported"),
            None => "The camera sends no video".to_string(),
        }.into());
    };
    let audio = codecs.iter().position(|(m, c)| m == "audio" && ["mpeg4-generic", "pcmu", "pcma"].contains(&c.as_str())).filter(|_| with_audio);
    // SPS and PPS apart: the hardware decoder wants them alone, before the pictures
    let format = FrameFormat { h26x_framing: h26x::Framing::AnnexB, parameter_set_insertion: ParameterSetInsertion::Never, aac_framing: aac::Framing::Raw };
    for i in [Some(video), audio].into_iter().flatten() {
        let o = SetupOptions::default().transport(Transport::Tcp(TcpTransportOptions::default())).frame_format(format);
        timeout(CONNECT, session.setup(i, o)).await.map_err(unreachable)?.map_err(rtsp_error)?;
    }
    let session = timeout(CONNECT, session.play(PlayOptions::default())).await.map_err(unreachable)?.map_err(rtsp_error)?;
    Ok(Opened { session: session.demuxed().map_err(rtsp_error)?, video, audio: audio.map(|i| (i, codecs[i].1.clone())) })
}

/// Video decoding: waits for the first complete frame and follows format changes.
/// `reorder`: the camera sends pictures out of order, so the delay of the decoder is accepted.
struct Video { decoder: Option<Decoder>, header: Vec<u8>, reorder: bool }

impl Video {
    fn new() -> Video { Video { decoder: None, header: vec![], reorder: false } }

    fn push(&mut self, f: &retina::codec::VideoFrame, header: Option<&[u8]>) -> Result<Option<Frame>, String> {
        if let Some(h) = header.filter(|h| *h != self.header.as_slice()) {
            self.decoder = None; // free the old one first
            self.header = h.to_vec();
        }
        if !self.reorder && h264::has_b(f.data()) {
            println!("camera with pictures out of order: video with more delay");
            (self.decoder, self.reorder) = (None, true);
        }
        if self.decoder.is_none() {
            if !f.is_random_access_point() || self.header.is_empty() {
                return Ok(None);
            }
            let mut d = Decoder::new()?;
            let quick = if self.reorder { None } else { h264::low_delay(&self.header) };
            d.send(quick.as_ref().unwrap_or(&self.header))?;
            self.decoder = Some(d);
        }
        let d = self.decoder.as_mut().unwrap();
        d.send(f.data())?;
        d.receive(60, true)
    }
}

/// Plays the stream as long as it lasts.
async fn play(cam: &Camera, with_audio: bool, s: &Shared) -> Result<(), Failure> {
    let Opened { mut session, video, audio } = open(cam, with_audio).await?;
    let mut v = Video::new();
    let mut sound = audio.map(|(i, codec)| Sound::new(i, codec));
    loop {
        let item = timeout(Duration::from_secs(10), session.next()).await.map_err(|_| "The camera sends no more data".to_string())?;
        match item.ok_or_else(|| "Video stream interrupted".to_string())?.map_err(rtsp_error)? {
            CodecItem::VideoFrame(f) if f.stream_id() == video => {
                let header = match session.streams()[video].parameters() {
                    Some(ParametersRef::Video(p)) => Some(p.extra_data()),
                    _ => None,
                };
                if let Some(img) = v.push(&f, header)? {
                    s.show(img);
                }
            }
            CodecItem::AudioFrame(f) => {
                if let Some(a) = sound.as_mut().filter(|a| a.stream == f.stream_id()) {
                    let (extra, rate, ch) = match session.streams()[a.stream].parameters() {
                        Some(ParametersRef::Audio(p)) => (p.extra_data(), p.clock_rate(), p.channels().get() as usize),
                        _ => continue,
                    };
                    a.push(f.data(), extra, rate, ch, s.volume.load(Ordering::Relaxed));
                }
            }
            _ => {}
        }
        if s.stopped.load(Ordering::Relaxed) {
            return Ok(());
        }
    }
}

/// Audio of the stream. If something goes wrong the video goes on without sound.
struct Sound {
    stream: usize,
    codec: String,
    aac: Option<symphonia_codec_aac::AacDecoder>,
    player: Option<audio::Player>,
    resampler: audio::Resampler,
    failed: bool,
}

impl Sound {
    fn new(stream: usize, codec: String) -> Sound {
        Sound { stream, codec, aac: None, player: None, resampler: audio::Resampler::new(), failed: false }
    }

    fn push(&mut self, data: &[u8], extra: &[u8], rate: u32, channels: usize, volume: u32) {
        if volume == 0 {
            self.player = None; // frees the audio output
            self.failed = false; // turning audio back on tries again
            return;
        }
        if self.failed {
            return;
        }
        if let Err(e) = self.try_push(data, extra, rate, channels, volume) {
            eprintln!("camera audio: {e}");
            self.failed = true;
            self.player = None;
        }
    }

    fn try_push(&mut self, data: &[u8], extra: &[u8], rate: u32, channels: usize, volume: u32) -> Result<(), String> {
        let (pcm, rate, channels) = self.decode(data, extra, rate, channels)?;
        if pcm.is_empty() {
            return Ok(());
        }
        if self.player.is_none() {
            self.player = Some(audio::Player::start()?);
        }
        let out = self.resampler.run(&pcm, channels, rate, volume);
        if self.player.as_ref().unwrap().play(out) { Ok(()) } else { Err("audio output interrupted".into()) }
    }

    fn decode(&mut self, data: &[u8], extra: &[u8], rate: u32, channels: usize) -> Result<(Vec<i16>, u32, usize), String> {
        if self.codec != "mpeg4-generic" {
            let alaw = self.codec == "pcma";
            return Ok((data.iter().map(|b| audio::g711(*b, alaw)).collect(), rate, channels));
        }
        use symphonia_core::codecs::audio::{AudioCodecParameters, AudioDecoder, AudioDecoderOptions, well_known::CODEC_ID_AAC};
        use symphonia_core::packet::PacketRef;
        use symphonia_core::units::{Duration, Timestamp};
        if self.aac.is_none() {
            let mut p = AudioCodecParameters::new();
            p.for_codec(CODEC_ID_AAC).with_sample_rate(rate).with_extra_data(extra.into());
            self.aac = Some(symphonia_codec_aac::AacDecoder::try_new(&p, &AudioDecoderOptions::default()).map_err(|e| format!("AAC: {e}"))?);
        }
        let buf = match self.aac.as_mut().unwrap().decode_ref(&PacketRef::new(0, Timestamp::ZERO, Duration::from(1024u32), data)) {
            Ok(b) => b,
            Err(_) => return Ok((vec![], rate, channels)), // damaged block: skipped
        };
        let mut pcm: Vec<i16> = vec![];
        let (rate, channels) = (buf.spec().rate(), buf.spec().channels().count());
        buf.copy_to_vec_interleaved(&mut pcm);
        Ok((pcm, rate, channels))
    }
}

/// A single picture. Also returns where it comes from, for the test from the web panel.
async fn snapshot(cam: &Camera) -> Result<(Frame, &'static str), Failure> {
    if !cam.snapshot.is_empty() {
        let c = cam.clone();
        match tokio::task::spawn_blocking(move || http_snapshot(&c)).await {
            Ok(Ok(f)) => return Ok((f, "HTTP image")),
            Ok(Err(e)) if e.auth => return Err(e),
            _ => {} // picture not available: it is taken from the stream
        }
    }
    let mut o = open(cam, false).await?;
    let mut v = Video::new();
    let end = Instant::now() + Duration::from_secs(15); // the complete frame can take a while
    while Instant::now() < end {
        let item = timeout(Duration::from_secs(10), o.session.next()).await.map_err(|_| "The camera sends no data".to_string())?;
        if let CodecItem::VideoFrame(f) = item.ok_or_else(|| "Video stream interrupted".to_string())?.map_err(rtsp_error)? {
            let header = match o.session.streams()[o.video].parameters() {
                Some(ParametersRef::Video(p)) => Some(p.extra_data()),
                _ => None,
            };
            if let Some(img) = v.push(&f, header)? {
                return Ok((img, "video stream"));
            }
        }
    }
    Err("No picture from the camera".to_string().into())
}

fn http_snapshot(cam: &Camera) -> Result<Frame, Failure> {
    use std::io::Read;
    let url = cam.snapshot.replace("{user}", &encode(&cam.user)).replace("{password}", &encode(&cam.password));
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(8))).http_status_as_error(false).build().into();
    let mut data = vec![];
    // the ureq error can contain the address, hence the password: it is not reported
    let missing = || Failure::from("Picture not available".to_string());
    let mut res = agent.get(&url).call().map_err(|_| missing())?;
    // The addresses obtained with ONVIF do not contain the password: the challenge is answered (Digest or Basic)
    if res.status().as_u16() == 401 && !cam.user.is_empty() {
        let header = res.headers().get("www-authenticate").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        let path = url::Url::parse(&url).map(|u| u[url::Position::BeforePath..url::Position::AfterQuery].to_string()).unwrap_or_default();
        let answer = http_auth::PasswordClient::try_from(header.as_str()).ok().and_then(|mut c| {
            c.respond(&http_auth::PasswordParams { username: &cam.user, password: &cam.password, uri: &path, method: "GET", body: Some(&[]) }).ok()
        });
        if let Some(a) = answer {
            res = agent.get(&url).header("Authorization", &a).call().map_err(|_| missing())?;
        }
    }
    match res.status().as_u16() {
        200 => {}
        401 | 403 => return Err(auth_failure()),
        _ => return Err(missing()),
    }
    res.into_body().into_reader().take(12 * 1024 * 1024).read_to_end(&mut data).map_err(|_| "Picture interrupted".to_string())?;
    if !data.starts_with(&[0xff, 0xd8]) {
        // Reolink answers 200 even when it refuses the login, with a JSON text
        let t = String::from_utf8_lossy(&data[..data.len().min(600)]).to_lowercase();
        return Err(if t.contains("login") || t.contains("password") { auth_failure() } else { "The camera did not send a JPEG picture".to_string().into() });
    }
    decode_jpeg(&data).map_err(Failure::from)
}

/// Decodes a JPEG and, if it is much larger than the screen, shrinks it.
fn decode_jpeg(data: &[u8]) -> Result<Frame, String> {
    use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};
    let bad = |_| "Unreadable JPEG picture".to_string();
    let opts = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut d = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(data), opts);
    let rgba = d.decode().map_err(bad)?;
    let info = d.info().ok_or("Unreadable JPEG picture")?;
    let (w, h) = (info.width as usize, info.height as usize);
    let k = w.div_ceil(1280).max(h.div_ceil(1280)).max(1);
    if k == 1 {
        return Ok(Frame { width: w as u32, height: h as u32, rgba });
    }
    let (nw, nh) = (w / k, h / k);
    let mut out = Vec::with_capacity(nw * nh * 4);
    for y in 0..nh {
        for x in 0..nw {
            for c in 0..4 {
                let sum: u32 = (0..k * k).map(|i| rgba[((y * k + i / k) * w + x * k + i % k) * 4 + c] as u32).sum();
                out.push((sum / (k * k) as u32) as u8);
            }
        }
    }
    Ok(Frame { width: nw as u32, height: nh as u32, rgba: out })
}

/// Test from the web panel: checks video, audio and picture, and returns picture and summary.
pub fn test(cam: &Camera) -> Result<(Frame, serde_json::Value), String> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    rt.block_on(async {
        // the stream first, which is needed in any case
        let stream = Camera { snapshot: String::new(), ..cam.clone() };
        let o = open(&stream, true).await.map_err(|e| e.text)?;
        let audio = match &o.audio {
            Some((_, c)) if c == "mpeg4-generic" => "AAC",
            Some(_) => "G.711",
            None => "",
        };
        drop(o);
        let (frame, _) = snapshot(&stream).await.map_err(|e| e.text)?;
        let http = if cam.snapshot.is_empty() { "not set" } else {
            match snapshot(cam).await {
                Ok((_, "HTTP image")) => "ok",
                Ok(_) => "not available: the video stream is used",
                Err(_) => "user or password refused",
            }
        };
        let info = serde_json::json!({ "video": format!("H.264 {}×{}", frame.width, frame.height), "audio": audio, "snapshot": http });
        Ok((frame, info))
    })
}
