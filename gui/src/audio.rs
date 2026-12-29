//! Audio output and microphone straight to the kernel (ALSA), without libraries: a card with S16 stereo is enough.
//!
//! The speaker controls are set by reading the UCM profile of the system
//! (`/usr/share/alsa/ucm2/conf.d/<card>/HiFi.conf`), as `alsaucm` would do.

use std::collections::HashMap;
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::time::{Duration, Instant};

pub const RATE: u32 = 48000;

#[repr(C)] #[derive(Clone, Copy, Default)]
struct Interval { min: u32, max: u32, flags: u32 } // flags: 1 openmin, 2 openmax, 4 integer, 8 empty
#[repr(C)] #[derive(Clone, Copy)]
struct HwParams {
    flags: u32, masks: [[u32; 8]; 3], mres: [[u32; 8]; 5], intervals: [Interval; 12], ires: [Interval; 9],
    rmask: u32, cmask: u32, info: u32, msbits: u32, rate_num: u32, rate_den: u32, fifo_size: usize, reserved: [u8; 64],
}
#[repr(C)] #[derive(Clone, Copy)]
struct Xferi { result: isize, buf: *mut i16, frames: usize }
#[repr(C)] #[derive(Clone, Copy)]
struct ElemId { numid: u32, iface: i32, device: u32, subdevice: u32, name: [u8; 44], index: u32 }
#[repr(C)] #[derive(Clone, Copy)]
struct ElemInfo { id: ElemId, typ: i32, access: u32, count: u32, owner: i32, value: [u32; 32], reserved: [u8; 64] }
#[repr(C, align(8))] #[derive(Clone, Copy)]
struct Values([usize; 128]); // in the kernel it is aligned to 8 bytes also on 32 bit
#[repr(C)] #[derive(Clone, Copy)]
struct ElemValue { id: ElemId, indirect: u32, value: Values, reserved: [u8; 128] }

const fn code<T>(dir: u32, kind: u8, nr: u32) -> u32 { dir << 30 | (size_of::<T>() as u32) << 16 | (kind as u32) << 8 | nr }

fn ioctl<T>(f: &File, req: u32, arg: *mut T) -> io::Result<()> {
    // SAFETY: structures identical to those of <sound/asound.h> (sizes checked in the tests),
    // valid for the whole call
    if unsafe { libc::ioctl(f.as_raw_fd(), req as _, arg) } < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// First card with an audio output ('p') or input ('c'): (card number, device).
fn card(way: char) -> Option<(String, String)> {
    let mut v: Vec<String> = std::fs::read_dir("/dev/snd").ok()?.flatten().map(|d| d.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with("pcmC") && n.ends_with(way)).collect();
    v.sort();
    let pcm = v.into_iter().next()?;
    let n = pcm.strip_prefix("pcmC")?.split('D').next()?.to_string();
    Some((n, format!("/dev/snd/{pcm}")))
}

/// Lines `cset "name='X' value"` of the general section and of the speaker one.
fn speaker_settings(conf: &str) -> Vec<(String, String)> {
    let (mut section, mut enable, mut out) = (true, false, vec![]);
    for l in conf.lines().map(str::trim) {
        if l.starts_with("Section") {
            section = l.starts_with("SectionVerb") || l.contains("\"Speaker\"");
        } else if l.starts_with("EnableSequence") {
            enable = true;
        } else if l.starts_with(']') {
            enable = false;
        } else if let (true, Some(r)) = (section && enable, l.strip_prefix("cset \"name='")) {
            if let Some((name, value)) = r.trim_end_matches('"').split_once("' ") {
                out.push((name.to_string(), value.trim().to_string()));
            }
        }
    }
    out
}

/// Turns the speakers on following the profile of the card.
fn setup_mixer(card: &str) -> Result<(), String> {
    let id = std::fs::read_to_string(format!("/proc/asound/card{card}/id")).unwrap_or_default();
    let path = format!("/usr/share/alsa/ucm2/conf.d/{}/HiFi.conf", id.trim());
    let Ok(conf) = std::fs::read_to_string(&path) else { return Ok(()) }; // no profile: used as it is
    let ctl = File::options().read(true).write(true).open(format!("/dev/snd/controlC{card}")).map_err(|e| format!("audio controls: {e}"))?;
    let mut failed = HashMap::new();
    for (name, value) in speaker_settings(&conf) {
        if let Err(e) = set_control(&ctl, &name, &value) {
            failed.insert(name, e.to_string());
        }
    }
    if !failed.is_empty() {
        eprintln!("audio: {} controls not set, e.g. {:?}", failed.len(), failed.iter().next());
    }
    Ok(())
}

fn set_control(ctl: &File, name: &str, value: &str) -> io::Result<()> {
    let id = elem_id(name);
    // SAFETY: structures made only of integers, zero is valid
    let mut info: ElemInfo = unsafe { std::mem::zeroed() };
    info.id = id;
    ioctl(ctl, code::<ElemInfo>(3, b'U', 0x11), &mut info)?;
    let (typ, count) = (info.typ, info.count as usize);
    let v: usize = match value.parse() {
        Ok(v) => v,
        // item of a list given by name
        Err(_) if typ == 3 => {
            let items = info.value[0];
            (0..items).find(|i| {
                let mut q = info;
                q.value[1] = *i;
                ioctl(ctl, code::<ElemInfo>(3, b'U', 0x11), &mut q).is_ok() && {
                    let raw: Vec<u8> = q.value[2..18].iter().flat_map(|w| w.to_ne_bytes()).take_while(|b| *b != 0).collect();
                    raw == value.as_bytes()
                }
            }).ok_or(io::ErrorKind::InvalidInput)? as usize
        }
        Err(_) => return Err(io::ErrorKind::InvalidInput.into()),
    };
    // SAFETY: as above
    let mut val: ElemValue = unsafe { std::mem::zeroed() };
    val.id = info.id;
    if typ == 3 {
        // list items are 32-bit integers, the other values «long»
        // SAFETY: value is 128 words long, count does not exceed 128 for the kernel
        let p = val.value.0.as_mut_ptr() as *mut u32;
        (0..count.min(128)).for_each(|i| unsafe { *p.add(i) = v as u32 });
    } else {
        val.value.0.iter_mut().take(count).for_each(|x| *x = v);
    }
    ioctl(ctl, code::<ElemValue>(3, b'U', 0x13), &mut val)
}

/// For diagnosis: values asked by the profile and actual values.
#[allow(dead_code)]
pub fn dump_mixer() {
    let Some((card, _)) = card('p') else { return };
    let id = std::fs::read_to_string(format!("/proc/asound/card{card}/id")).unwrap_or_default();
    let conf = std::fs::read_to_string(format!("/usr/share/alsa/ucm2/conf.d/{}/HiFi.conf", id.trim())).unwrap_or_default();
    let ctl = File::options().read(true).write(true).open(format!("/dev/snd/controlC{card}")).unwrap();
    for (name, want) in speaker_settings(&conf) {
        // SAFETY: only integers
        let mut v: ElemValue = unsafe { std::mem::zeroed() };
        v.id = elem_id(&name);
        match ioctl(&ctl, code::<ElemValue>(3, b'U', 0x12), &mut v) {
            Ok(()) => println!("{name}: asked {want}, is {} {}", v.value.0[0], v.value.0[1]),
            Err(e) => println!("{name}: {e}"),
        }
    }
}

fn elem_id(name: &str) -> ElemId {
    let mut id = ElemId { numid: 0, iface: 2, device: 0, subdevice: 0, name: [0; 44], index: 0 };
    let n = name.len().min(43);
    id.name[..n].copy_from_slice(&name.as_bytes()[..n]);
    id
}

fn open_pcm(path: &str) -> Result<File, String> {
    // O_NONBLOCK: if the output is busy we must know at once, without waiting. The kernel
    // keeps this mode for writing too, where EAGAIN means «buffer full».
    let f = File::options().read(true).write(true).custom_flags(libc::O_NONBLOCK).open(path).map_err(|e| e.to_string())?;
    // SAFETY: only integers
    let mut p: HwParams = unsafe { std::mem::zeroed() };
    p.masks = [[u32::MAX; 8]; 3];
    p.mres = [[u32::MAX; 8]; 5];
    p.intervals = [Interval { min: 0, max: u32::MAX, flags: 0 }; 12];
    p.ires = p.intervals[..9].try_into().unwrap();
    p.masks[0] = [1 << 3, 0, 0, 0, 0, 0, 0, 0]; // access RW_INTERLEAVED
    p.masks[1] = [1 << 2, 0, 0, 0, 0, 0, 0, 0]; // format S16_LE
    let fixed = |v| Interval { min: v, max: v, flags: 4 };
    p.intervals[2] = fixed(2); // channels
    p.intervals[3] = fixed(RATE);
    p.intervals[5] = Interval { min: 512, max: 2048, flags: 4 }; // samples per period
    p.intervals[9] = Interval { min: 6000, max: 16384, flags: 4 }; // buffer: 125–340 ms
    (p.rmask, p.info) = (u32::MAX, u32::MAX);
    ioctl(&f, code::<HwParams>(3, b'A', 0x11), &mut p).map_err(|e| format!("audio format: {e}"))?;
    ioctl::<u8>(&f, code::<()>(0, b'A', 0x40), std::ptr::null_mut()).map_err(|e| format!("audio start: {e}"))?;
    Ok(f)
}

/// Plays 48 kHz stereo samples in a thread of its own.
pub struct Player { tx: SyncSender<Vec<i16>> }

impl Player {
    pub fn start() -> Result<Player, String> {
        let (n, path) = card('p').ok_or("no audio output")?;
        setup_mixer(&n)?;
        let pcm = open_pcm(&path).map_err(|e| format!("audio output: {e}"))?;
        // Short queue: if the camera sends more audio than is played, it is dropped instead of
        // building up delay compared to the video.
        let (tx, rx) = sync_channel::<Vec<i16>>(8);
        let _ = std::thread::Builder::new().name("audio".into()).spawn(move || {
            let silence = vec![0i16; RATE as usize / 10 * 2]; // 100 ms, against network irregularities
            let mut restart = true;
            while let Ok(data) = rx.recv() {
                let bufs = if restart { vec![&silence, &data] } else { vec![&data] };
                restart = false;
                for buf in bufs {
                    let mut done = 0;
                    let mut progress = Instant::now();
                    while done < buf.len() / 2 {
                        let mut x = Xferi { result: 0, buf: buf[done * 2..].as_ptr() as *mut i16, frames: buf.len() / 2 - done };
                        match ioctl(&pcm, code::<Xferi>(1, b'A', 0x50), &mut x) {
                            Ok(()) if x.result > 0 => {
                                done += x.result as usize;
                                progress = Instant::now();
                            }
                            Err(e) if e.kind() == io::ErrorKind::WouldBlock && progress.elapsed() < Duration::from_secs(2) => {
                                std::thread::sleep(Duration::from_millis(8));
                            }
                            Err(e) if e.raw_os_error() == Some(libc::EPIPE) => {
                                // buffer emptied: start again, putting the reserve back at the next block
                                restart = true;
                                if ioctl::<u8>(&pcm, code::<()>(0, b'A', 0x40), std::ptr::null_mut()).is_err() {
                                    return;
                                }
                            }
                            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                            Err(e) => return eprintln!("audio output: {e}"),
                            Ok(()) => return eprintln!("audio output stopped"),
                        }
                    }
                }
            }
        });
        Ok(Player { tx })
    }

    /// `false` if the audio thread has ended.
    pub fn play(&self, samples: Vec<i16>) -> bool {
        !matches!(self.tx.try_send(samples), Err(std::sync::mpsc::TrySendError::Disconnected(_)))
    }
}

/// True if the tablet has a microphone input.
pub fn has_microphone() -> bool {
    card('c').is_some()
}

/// Microphone: 48 kHz, mono (the left channel). The levels of the chip are set by the system.
pub struct Recorder { pcm: File, buf: Vec<i16> }

impl Recorder {
    pub fn open() -> Result<Recorder, String> {
        let (_, path) = card('c').ok_or("no microphone")?;
        Ok(Recorder { pcm: open_pcm(&path).map_err(|e| format!("microphone: {e}"))?, buf: vec![0; 2048 * 2] })
    }

    /// Waits for the next samples (at most 1 s) and adds them to `out`.
    pub fn read(&mut self, out: &mut Vec<i16>) -> Result<(), String> {
        let start = Instant::now();
        loop {
            let mut x = Xferi { result: 0, buf: self.buf.as_mut_ptr(), frames: self.buf.len() / 2 };
            match ioctl(&self.pcm, code::<Xferi>(2, b'A', 0x51), &mut x) {
                Ok(()) if x.result > 0 => {
                    out.extend(self.buf[..x.result as usize * 2].chunks_exact(2).map(|c| c[0]));
                    return Ok(());
                }
                Ok(()) => return Err("microphone stopped".into()),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) if e.kind() == io::ErrorKind::WouldBlock && start.elapsed() < Duration::from_secs(1) => std::thread::sleep(Duration::from_millis(8)),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Err("the microphone sends nothing".into()),
                Err(e) => return Err(format!("microphone: {e}")),
            }
        }
    }
}

/// Gain at volume 100 (bits of an f32), adjustable from the web panel: the camera audio is
/// quiet and the chip controls are already at the level meant for these speakers. The limiter keeps peaks below `CEILING`, so
/// the speakers never get more than they would get from a full-scale sound.
static BOOST: AtomicU32 = AtomicU32::new(4.0f32.to_bits());
const CEILING: f32 = 29000.0;

/// Sets the gain, in decibels; it also applies to the audio being played.
pub fn set_gain_db(db: f32) {
    let db = if db.is_finite() { db.clamp(0.0, 24.0) } else { 12.0 };
    BOOST.store(10f32.powf(db / 20.0).to_bits(), Ordering::Relaxed);
}

/// Release of the limiter: about 0.2 s at 48 kHz.
const RELEASE: f32 = 0.9999;

/// Converts the samples to 48 kHz stereo (linear interpolation) and applies volume (0–100) and limiter.
pub struct Resampler { pos: f64, last: [f32; 2], peak: f32 }

impl Resampler {
    pub fn new() -> Resampler { Resampler { pos: 0.0, last: [0.0; 2], peak: 0.0 } }

    pub fn run(&mut self, input: &[i16], channels: usize, rate: u32, volume: u32) -> Vec<i16> {
        let n = input.len() / channels.max(1);
        let at = |i: usize, c: usize| input[i * channels + c.min(channels - 1)] as f32;
        let (step, gain) = (rate as f64 / RATE as f64, volume.min(100) as f32 / 100.0 * f32::from_bits(BOOST.load(Ordering::Relaxed)));
        let mut out = Vec::with_capacity((n as f64 / step) as usize * 2 + 4);
        // pos: input position; between -1 and 0 it interpolates with the last sample of the previous block
        while self.pos < n as f64 {
            let (i, frac) = (self.pos.floor() as usize, self.pos.fract() as f32);
            let v = [0, 1].map(|c| {
                let a = if i == 0 { self.last[c] } else { at(i - 1, c) };
                (a + (at(i, c) - a) * frac) * gain
            });
            // same reduction on both channels: immediate when needed, then released slowly
            self.peak = (self.peak * RELEASE).max(v[0].abs()).max(v[1].abs());
            let k = if self.peak > CEILING { CEILING / self.peak } else { 1.0 };
            out.extend(v.map(|x| (x * k) as i16));
            self.pos += step;
        }
        self.pos -= n as f64;
        if n > 0 {
            self.last = [at(n - 1, 0), at(n - 1, 1)];
        }
        out
    }
}

/// G.711 (audio of many cheap cameras): byte → 16-bit sample.
pub fn g711(b: u8, alaw: bool) -> i16 {
    if alaw {
        let b = b ^ 0x55;
        let (e, m) = ((b >> 4 & 7) as i32, (b & 15) as i32);
        let v = if e == 0 { (m << 4) + 8 } else { ((m << 4) + 0x108) << (e - 1) };
        (if b & 0x80 != 0 { v } else { -v }) as i16
    } else {
        let b = !b;
        let v = ((((b & 15) as i32) << 3) + 0x84) << (b >> 4 & 7);
        (if b & 0x80 != 0 { 0x84 - v } else { v - 0x84 }) as i16
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn structure_sizes() {
        // values of <sound/asound.h> (64 / 32 bit)
        let big = size_of::<usize>() == 8;
        assert_eq!(size_of::<HwParams>(), if big { 608 } else { 604 });
        assert_eq!(size_of::<ElemValue>(), if big { 1224 } else { 712 });
        assert_eq!(size_of::<Xferi>(), if big { 24 } else { 12 });
        assert_eq!((size_of::<ElemId>(), size_of::<ElemInfo>()), (64, 272));
        // field positions, which the total size alone does not guarantee
        assert_eq!(std::mem::offset_of!(ElemValue, value), 72);
        assert_eq!((std::mem::offset_of!(ElemInfo, value), std::mem::offset_of!(HwParams, intervals), std::mem::offset_of!(HwParams, rmask)), (80, 260, 512));
    }

    #[test]
    fn resampling() {
        let mut r = Resampler::new();
        let mut n = 0;
        for _ in 0..10 {
            n += r.run(&[1000; 1024], 1, 16000, 50).len();
        }
        assert!((n as i32 - 10 * 1024 * 3 * 2).abs() <= 4, "{n}");
        assert!(r.run(&[1000; 16], 1, 16000, 50).iter().all(|v| *v == 2000));
    }

    #[test]
    fn limiter() {
        let mut r = Resampler::new();
        let loud: Vec<i16> = (0..4800).map(|i| if i / 24 % 2 == 0 { i16::MAX } else { i16::MIN }).collect();
        let out = r.run(&loud, 1, 48000, 100);
        assert!(out.iter().all(|v| (*v as f32).abs() <= CEILING) && out.iter().any(|v| *v as f32 > CEILING - 2.0));
        // once the loud noise is over, after a second the gain is full again
        r.run(&[0; 48000], 1, 48000, 100);
        assert!(r.run(&[1000; 100], 1, 48000, 100)[2..].iter().all(|v| *v == 4000));
        assert!(r.run(&loud, 1, 48000, 0)[2..].iter().all(|v| *v == 0));
    }

    #[test]
    fn known_g711() {
        assert_eq!((g711(0xff, false), g711(0x80, false), g711(0x00, false)), (0, 32124, -32124));
        assert_eq!((g711(0xd5, true), g711(0x55, true), g711(0xaa, true)), (8, -8, 32256));
    }

    #[test]
    fn speaker_profile() {
        let c = "SectionVerb {\n EnableSequence [\n cset \"name='A Mux' DAC\"\n ]\n DisableSequence [\n cset \"name='B' 0\"\n ]\n}\nSectionDevice.\"Speaker\" {\n EnableSequence [\n cset \"name='SPK Switch' 1\"\n ]\n}\nSectionDevice.\"Headphones\" {\n EnableSequence [\n cset \"name='SPK Switch' 0\"\n ]\n}";
        let v = speaker_settings(c);
        assert_eq!(v, [("A Mux".into(), "DAC".into()), ("SPK Switch".into(), "1".into())]);
    }
}
