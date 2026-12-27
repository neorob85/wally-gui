//! Uscita audio diretta sul kernel (ALSA), senza librerie: basta una scheda con uscita S16 stereo.
//!
//! I regolatori degli altoparlanti si impostano leggendo il profilo UCM del sistema
//! (`/usr/share/alsa/ucm2/conf.d/<scheda>/HiFi.conf`), come farebbe `alsaucm`.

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
struct Interval { min: u32, max: u32, flags: u32 } // flags: 1 openmin, 2 openmax, 4 intero, 8 vuoto
#[repr(C)] #[derive(Clone, Copy)]
struct HwParams {
    flags: u32, masks: [[u32; 8]; 3], mres: [[u32; 8]; 5], intervals: [Interval; 12], ires: [Interval; 9],
    rmask: u32, cmask: u32, info: u32, msbits: u32, rate_num: u32, rate_den: u32, fifo_size: usize, reserved: [u8; 64],
}
#[repr(C)] #[derive(Clone, Copy)]
struct Xferi { result: isize, buf: *const i16, frames: usize }
#[repr(C)] #[derive(Clone, Copy)]
struct ElemId { numid: u32, iface: i32, device: u32, subdevice: u32, name: [u8; 44], index: u32 }
#[repr(C)] #[derive(Clone, Copy)]
struct ElemInfo { id: ElemId, typ: i32, access: u32, count: u32, owner: i32, value: [u32; 32], reserved: [u8; 64] }
#[repr(C, align(8))] #[derive(Clone, Copy)]
struct Values([usize; 128]); // nel kernel è allineato a 8 byte anche a 32 bit
#[repr(C)] #[derive(Clone, Copy)]
struct ElemValue { id: ElemId, indirect: u32, value: Values, reserved: [u8; 128] }

const fn code<T>(dir: u32, kind: u8, nr: u32) -> u32 { dir << 30 | (size_of::<T>() as u32) << 16 | (kind as u32) << 8 | nr }

fn ioctl<T>(f: &File, req: u32, arg: *mut T) -> io::Result<()> {
    // SAFETY: strutture identiche a quelle di <sound/asound.h> (dimensioni verificate nei test),
    // valide per tutta la chiamata
    if unsafe { libc::ioctl(f.as_raw_fd(), req as _, arg) } < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// Prima scheda con un'uscita audio: (numero scheda, dispositivo di uscita).
fn card() -> Option<(String, String)> {
    let mut v: Vec<String> = std::fs::read_dir("/dev/snd").ok()?.flatten().map(|d| d.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with("pcmC") && n.ends_with('p')).collect();
    v.sort();
    let pcm = v.into_iter().next()?;
    let n = pcm.strip_prefix("pcmC")?.split('D').next()?.to_string();
    Some((n, format!("/dev/snd/{pcm}")))
}

/// Righe `cset "name='X' valore"` della sezione generale e di quella dell'altoparlante.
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

/// Accende gli altoparlanti secondo il profilo della scheda.
fn setup_mixer(card: &str) -> Result<(), String> {
    let id = std::fs::read_to_string(format!("/proc/asound/card{card}/id")).unwrap_or_default();
    let path = format!("/usr/share/alsa/ucm2/conf.d/{}/HiFi.conf", id.trim());
    let Ok(conf) = std::fs::read_to_string(&path) else { return Ok(()) }; // nessun profilo: si usa com'è
    let ctl = File::options().read(true).write(true).open(format!("/dev/snd/controlC{card}")).map_err(|e| format!("regolatori audio: {e}"))?;
    let mut failed = HashMap::new();
    for (name, value) in speaker_settings(&conf) {
        if let Err(e) = set_control(&ctl, &name, &value) {
            failed.insert(name, e.to_string());
        }
    }
    if !failed.is_empty() {
        eprintln!("audio: {} regolatori non impostati, es. {:?}", failed.len(), failed.iter().next());
    }
    Ok(())
}

fn set_control(ctl: &File, name: &str, value: &str) -> io::Result<()> {
    let id = elem_id(name);
    // SAFETY: strutture di soli interi, lo zero è valido
    let mut info: ElemInfo = unsafe { std::mem::zeroed() };
    info.id = id;
    ioctl(ctl, code::<ElemInfo>(3, b'U', 0x11), &mut info)?;
    let (typ, count) = (info.typ, info.count as usize);
    let v: usize = match value.parse() {
        Ok(v) => v,
        // voce di un elenco indicata per nome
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
    // SAFETY: come sopra
    let mut val: ElemValue = unsafe { std::mem::zeroed() };
    val.id = info.id;
    if typ == 3 {
        // le voci di un elenco sono interi a 32 bit, gli altri valori «long»
        // SAFETY: value è lungo 128 parole, count non supera 128 per il kernel
        let p = val.value.0.as_mut_ptr() as *mut u32;
        (0..count.min(128)).for_each(|i| unsafe { *p.add(i) = v as u32 });
    } else {
        val.value.0.iter_mut().take(count).for_each(|x| *x = v);
    }
    ioctl(ctl, code::<ElemValue>(3, b'U', 0x13), &mut val)
}

/// Per la diagnosi: valori richiesti dal profilo e valori effettivi.
#[allow(dead_code)]
pub fn dump_mixer() {
    let Some((card, _)) = card() else { return };
    let id = std::fs::read_to_string(format!("/proc/asound/card{card}/id")).unwrap_or_default();
    let conf = std::fs::read_to_string(format!("/usr/share/alsa/ucm2/conf.d/{}/HiFi.conf", id.trim())).unwrap_or_default();
    let ctl = File::options().read(true).write(true).open(format!("/dev/snd/controlC{card}")).unwrap();
    for (name, want) in speaker_settings(&conf) {
        // SAFETY: soli interi
        let mut v: ElemValue = unsafe { std::mem::zeroed() };
        v.id = elem_id(&name);
        match ioctl(&ctl, code::<ElemValue>(3, b'U', 0x12), &mut v) {
            Ok(()) => println!("{name}: chiesto {want}, vale {} {}", v.value.0[0], v.value.0[1]),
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
    // O_NONBLOCK: se l'uscita è occupata si deve saperlo subito, senza restare in attesa. Il kernel
    // conserva questa modalità anche per la scrittura, dove EAGAIN significa «memoria piena».
    let f = File::options().read(true).write(true).custom_flags(libc::O_NONBLOCK).open(path).map_err(|e| format!("uscita audio: {e}"))?;
    // SAFETY: soli interi
    let mut p: HwParams = unsafe { std::mem::zeroed() };
    p.masks = [[u32::MAX; 8]; 3];
    p.mres = [[u32::MAX; 8]; 5];
    p.intervals = [Interval { min: 0, max: u32::MAX, flags: 0 }; 12];
    p.ires = p.intervals[..9].try_into().unwrap();
    p.masks[0] = [1 << 3, 0, 0, 0, 0, 0, 0, 0]; // accesso RW_INTERLEAVED
    p.masks[1] = [1 << 2, 0, 0, 0, 0, 0, 0, 0]; // formato S16_LE
    let fixed = |v| Interval { min: v, max: v, flags: 4 };
    p.intervals[2] = fixed(2); // canali
    p.intervals[3] = fixed(RATE);
    p.intervals[5] = Interval { min: 512, max: 2048, flags: 4 }; // campioni per periodo
    p.intervals[9] = Interval { min: 6000, max: 16384, flags: 4 }; // memoria: 125–340 ms
    (p.rmask, p.info) = (u32::MAX, u32::MAX);
    ioctl(&f, code::<HwParams>(3, b'A', 0x11), &mut p).map_err(|e| format!("formato audio: {e}"))?;
    ioctl::<u8>(&f, code::<()>(0, b'A', 0x40), std::ptr::null_mut()).map_err(|e| format!("avvio audio: {e}"))?;
    Ok(f)
}

/// Riproduce campioni stereo a 48 kHz in un thread proprio.
pub struct Player { tx: SyncSender<Vec<i16>> }

impl Player {
    pub fn start() -> Result<Player, String> {
        let (n, path) = card().ok_or("nessuna uscita audio")?;
        setup_mixer(&n)?;
        let pcm = open_pcm(&path)?;
        // Coda corta: se la telecamera manda più audio di quanto se ne suoni, si scarta invece di
        // accumulare ritardo rispetto al video.
        let (tx, rx) = sync_channel::<Vec<i16>>(8);
        let _ = std::thread::Builder::new().name("audio".into()).spawn(move || {
            let silence = vec![0i16; RATE as usize / 10 * 2]; // 100 ms, contro le irregolarità della rete
            let mut restart = true;
            while let Ok(data) = rx.recv() {
                let bufs = if restart { vec![&silence, &data] } else { vec![&data] };
                restart = false;
                for buf in bufs {
                    let mut done = 0;
                    let mut progress = Instant::now();
                    while done < buf.len() / 2 {
                        let mut x = Xferi { result: 0, buf: buf[done * 2..].as_ptr(), frames: buf.len() / 2 - done };
                        match ioctl(&pcm, code::<Xferi>(1, b'A', 0x50), &mut x) {
                            Ok(()) if x.result > 0 => {
                                done += x.result as usize;
                                progress = Instant::now();
                            }
                            Err(e) if e.kind() == io::ErrorKind::WouldBlock && progress.elapsed() < Duration::from_secs(2) => {
                                std::thread::sleep(Duration::from_millis(8));
                            }
                            Err(e) if e.raw_os_error() == Some(libc::EPIPE) => {
                                // memoria svuotata: si riparte, rimettendo la riserva al prossimo blocco
                                restart = true;
                                if ioctl::<u8>(&pcm, code::<()>(0, b'A', 0x40), std::ptr::null_mut()).is_err() {
                                    return;
                                }
                            }
                            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                            Err(e) => return eprintln!("uscita audio: {e}"),
                            Ok(()) => return eprintln!("uscita audio ferma"),
                        }
                    }
                }
            }
        });
        Ok(Player { tx })
    }

    /// `false` se il thread audio è terminato.
    pub fn play(&self, samples: Vec<i16>) -> bool {
        !matches!(self.tx.try_send(samples), Err(std::sync::mpsc::TrySendError::Disconnected(_)))
    }
}

/// Amplificazione al volume 100 (bit di un f32), regolabile dal pannello web: l'audio delle telecamere è
/// basso e i regolatori del chip sono già al livello previsto per questi altoparlanti. Il limitatore tiene i picchi sotto `CEILING`, quindi
/// gli altoparlanti non ricevono mai più di quanto riceverebbero da un suono a piena scala.
static BOOST: AtomicU32 = AtomicU32::new(4.0f32.to_bits());
const CEILING: f32 = 29000.0;

/// Imposta l'amplificazione, in decibel; ha effetto anche sull'audio in corso.
pub fn set_gain_db(db: f32) {
    let db = if db.is_finite() { db.clamp(0.0, 24.0) } else { 12.0 };
    BOOST.store(10f32.powf(db / 20.0).to_bits(), Ordering::Relaxed);
}

/// Rilascio del limitatore: circa 0,2 s a 48 kHz.
const RELEASE: f32 = 0.9999;

/// Porta i campioni a 48 kHz stereo (interpolazione lineare) e applica volume (0–100) e limitatore.
pub struct Resampler { pos: f64, last: [f32; 2], peak: f32 }

impl Resampler {
    pub fn new() -> Resampler { Resampler { pos: 0.0, last: [0.0; 2], peak: 0.0 } }

    pub fn run(&mut self, input: &[i16], channels: usize, rate: u32, volume: u32) -> Vec<i16> {
        let n = input.len() / channels.max(1);
        let at = |i: usize, c: usize| input[i * channels + c.min(channels - 1)] as f32;
        let (step, gain) = (rate as f64 / RATE as f64, volume.min(100) as f32 / 100.0 * f32::from_bits(BOOST.load(Ordering::Relaxed)));
        let mut out = Vec::with_capacity((n as f64 / step) as usize * 2 + 4);
        // pos: posizione in ingresso; tra -1 e 0 si interpola con l'ultimo campione del blocco prima
        while self.pos < n as f64 {
            let (i, frac) = (self.pos.floor() as usize, self.pos.fract() as f32);
            let v = [0, 1].map(|c| {
                let a = if i == 0 { self.last[c] } else { at(i - 1, c) };
                (a + (at(i, c) - a) * frac) * gain
            });
            // stessa riduzione sui due canali: immediata quando serve, poi rilasciata piano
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

/// G.711 (audio di molte telecamere economiche): byte → campione a 16 bit.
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
    fn dimensioni_strutture() {
        // valori di <sound/asound.h> (64 / 32 bit)
        let big = size_of::<usize>() == 8;
        assert_eq!(size_of::<HwParams>(), if big { 608 } else { 604 });
        assert_eq!(size_of::<ElemValue>(), if big { 1224 } else { 712 });
        assert_eq!(size_of::<Xferi>(), if big { 24 } else { 12 });
        assert_eq!((size_of::<ElemId>(), size_of::<ElemInfo>()), (64, 272));
        // posizioni dei campi, che la sola dimensione totale non garantisce
        assert_eq!(std::mem::offset_of!(ElemValue, value), 72);
        assert_eq!((std::mem::offset_of!(ElemInfo, value), std::mem::offset_of!(HwParams, intervals), std::mem::offset_of!(HwParams, rmask)), (80, 260, 512));
    }

    #[test]
    fn ricampionamento() {
        let mut r = Resampler::new();
        let mut n = 0;
        for _ in 0..10 {
            n += r.run(&[1000; 1024], 1, 16000, 50).len();
        }
        assert!((n as i32 - 10 * 1024 * 3 * 2).abs() <= 4, "{n}");
        assert!(r.run(&[1000; 16], 1, 16000, 50).iter().all(|v| *v == 2000));
    }

    #[test]
    fn limitatore() {
        let mut r = Resampler::new();
        let loud: Vec<i16> = (0..4800).map(|i| if i / 24 % 2 == 0 { i16::MAX } else { i16::MIN }).collect();
        let out = r.run(&loud, 1, 48000, 100);
        assert!(out.iter().all(|v| (*v as f32).abs() <= CEILING) && out.iter().any(|v| *v as f32 > CEILING - 2.0));
        // finito il rumore forte, dopo un secondo l'amplificazione torna piena
        r.run(&[0; 48000], 1, 48000, 100);
        assert!(r.run(&[1000; 100], 1, 48000, 100)[2..].iter().all(|v| *v == 4000));
        assert!(r.run(&loud, 1, 48000, 0)[2..].iter().all(|v| *v == 0));
    }

    #[test]
    fn g711_noti() {
        assert_eq!((g711(0xff, false), g711(0x80, false), g711(0x00, false)), (0, 32124, -32124));
        assert_eq!((g711(0xd5, true), g711(0x55, true), g711(0xaa, true)), (8, -8, 32256));
    }

    #[test]
    fn profilo_altoparlanti() {
        let c = "SectionVerb {\n EnableSequence [\n cset \"name='A Mux' DAC\"\n ]\n DisableSequence [\n cset \"name='B' 0\"\n ]\n}\nSectionDevice.\"Speaker\" {\n EnableSequence [\n cset \"name='SPK Switch' 1\"\n ]\n}\nSectionDevice.\"Headphones\" {\n EnableSequence [\n cset \"name='SPK Switch' 0\"\n ]\n}";
        let v = speaker_settings(c);
        assert_eq!(v, [("A Mux".into(), "DAC".into()), ("SPK Switch".into(), "1".into())]);
    }
}
