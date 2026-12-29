//! Cameras of the Lenovo Tab M7 TB-7305X (driver `tb7305x-cam`): the kernel gives the raw picture of
//! the sensor (Bayer 1600×1200, 10 bit packed), so colours, white balance and exposure are done here.
//!
//! One point of the result comes from each 2×2 square of the sensor (800×600): no colour has to be
//! guessed, there is less noise, and it is quick enough for the four small cores of the tablet.

#![cfg_attr(not(feature = "kms"), allow(dead_code))]

use crate::capture::Raw;

const W: usize = 1600;
const H: usize = 1200;
const STRIDE: usize = W * 10 / 8;
const BLACK: i32 = 64;
/// Lines of the sensor in 10 ms, the period of the light of the lamps with the 50 Hz mains:
/// whole multiples give no moving bands.
const FLICKER: f32 = 437.5;
const MAX_GAIN: f32 = 32.0;

/// What a picture says about light and colour.
#[derive(Default, Clone, Copy, Debug)]
pub struct Stats { r: u64, g: u64, b: u64, n: u64, bright: u64, seen: u64, light: u64 }

/// Tables from the 10-bit value of the sensor to the final one, with white balance and gamma.
struct Tables { r: Box<[u8; 1024]>, g: Box<[u8; 1024]>, b: Box<[u8; 1024]> }

impl Tables {
    fn new((r, g, b): (f32, f32, f32)) -> Tables {
        let table = |gain: f32| {
            let mut t = Box::new([0u8; 1024]);
            for (i, v) in t.iter_mut().enumerate() {
                let x = ((i as i32 - BLACK).max(0) as f32 / (1023 - BLACK) as f32 * gain).min(1.0);
                *v = (x.powf(1.0 / 2.2) * 255.0).round() as u8;
            }
            t
        };
        Tables { r: table(r), g: table(g), b: table(b) }
    }
}

/// From the raw picture to NV12 800×600. `red_first`: the first point of the sensor is red (else blue).
fn develop(src: &[u8], red_first: bool, t: &Tables, out: &mut Raw) -> Stats {
    let (w, h) = (W / 2, H / 2);
    (out.width, out.height) = (w as u32, h as u32);
    out.data.resize(w * h * 3 / 2, 0);
    let (luma, chroma) = out.data.split_at_mut(w * h);
    let mut s = Stats::default();
    let mut sums = vec![[0i32; 3]; w / 2];
    let (first, last) = if red_first { (&t.r, &t.b) } else { (&t.b, &t.r) };
    for (y, line) in luma.chunks_exact_mut(w).enumerate() {
        let (a, b) = src[y * 2 * STRIDE..][..2 * STRIDE].split_at(STRIDE);
        // 5 bytes = 4 points of the sensor = 2 points of the result = 1 colour
        let groups = a.as_chunks::<5>().0.iter().zip(b.as_chunks::<5>().0);
        for ((o, sum), (a, b)) in line.as_chunks_mut::<2>().0.iter_mut().zip(&mut sums).zip(groups) {
            let (p, q) = (unpack(a), unpack(b));
            for i in 0..2 {
                let c0 = first[p[i * 2] & 1023] as i32;
                let g = t.g[(p[i * 2 + 1] + q[i * 2]) >> 1 & 1023] as i32;
                let c1 = last[q[i * 2 + 1] & 1023] as i32;
                let (r, b) = if red_first { (c0, c1) } else { (c1, c0) };
                o[i] = (16 + ((66 * r + 129 * g + 25 * b + 128) >> 8)) as u8;
                sum[0] += r;
                sum[1] += g;
                sum[2] += b;
            }
        }
        if y % 2 == 1 {
            let row = &mut chroma[y / 2 * w..][..w];
            for (c, sum) in row.as_chunks_mut::<2>().0.iter_mut().zip(&mut sums) {
                let [r, g, b] = std::mem::take(sum);
                // sums of 4 points, and colours 1.375 times stronger: those of the sensor are pale
                c[0] = (128 + ((-38 * r - 74 * g + 112 * b) * 11 >> 13)).clamp(16, 240) as u8;
                c[1] = (128 + ((112 * r - 94 * g - 18 * b) * 11 >> 13)).clamp(16, 240) as u8;
            }
        }
        if y % 4 == 0 {
            measure(a, b, y, red_first, &mut s);
        }
    }
    s
}

#[inline(always)]
fn unpack(a: &[u8; 5]) -> [usize; 4] {
    let v = a.map(|x| x as usize);
    [v[0] | (v[1] & 3) << 8, v[1] >> 2 | (v[2] & 15) << 6, v[2] >> 4 | (v[3] & 63) << 4, v[3] >> 6 | v[4] << 2]
}

fn measure(a: &[u8], b: &[u8], y: usize, red_first: bool, s: &mut Stats) {
    let middle = y > H / 8 && y < H * 3 / 8;
    for (x, (a, b)) in a.as_chunks::<5>().0.iter().zip(b.as_chunks::<5>().0).enumerate().step_by(2) {
        let (p, q) = (unpack(a), unpack(b));
        let (c0, g, c1) = (p[0] as i32 - BLACK, ((p[1] + q[0]) / 2) as i32 - BLACK, q[1] as i32 - BLACK);
        let (r, b) = if red_first { (c0, c1) } else { (c1, c0) };
        // the middle of the picture counts three times as much
        let weight = if middle && x > W / 16 && x < W * 3 / 16 { 3 } else { 1 };
        s.seen += weight;
        s.light += g.max(0) as u64 * weight;
        s.bright += if p[1] > 950 { weight } else { 0 };
        // for the white balance: neither dark nor burnt, and not of a strong colour
        if g > 24 && g < 800 && r < 900 && b < 900 && r * 10 > g * 3 && r * 10 < g * 13 && b * 10 > g * 2 && b * 10 < g * 13 {
            s.r += r as u64;
            s.g += g as u64;
            s.b += b as u64;
            s.n += 1;
        }
    }
}

/// Exposure (in lines) and gain (1.0 = none) for a quantity of light, "lines × gain".
fn exposure(total: f32) -> (u32, f32) {
    let total = total.clamp(1.0, FLICKER * 6.0 * MAX_GAIN);
    if total < FLICKER {
        return (total.round().max(1.0) as u32, 1.0);
    }
    // up to 30 ms while the gain stays low, then the pictures slow down too (up to 60 ms)
    let steps = (1..=3).find(|n| total / (FLICKER * *n as f32) <= 2.0)
        .or_else(|| (3..=6).find(|n| total / (FLICKER * *n as f32) <= 12.0)).unwrap_or(6);
    let lines = FLICKER * steps as f32;
    (lines.round() as u32, (total / lines).clamp(1.0, MAX_GAIN))
}

/// Exposure and white balance, adjusted picture after picture.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Auto { total: f32, red: f32, blue: f32, settled: bool }

impl Auto {
    const START: Auto = Auto { total: 1750.0, red: 1.4, blue: 1.7, settled: false };

    /// `true` if the exposure has to change.
    fn update(&mut self, s: &Stats) -> bool {
        if s.n > s.seen / 100 {
            let speed = if self.settled { 0.1 } else { 0.6 };
            let near = |old: f32, c: u64| old + (((s.g as f32 / c.max(1) as f32).clamp(0.8, 3.0)) - old) * speed;
            (self.red, self.blue) = (near(self.red, s.r), near(self.blue, s.b));
        }
        let mean = s.light as f32 / s.seen.max(1) as f32;
        // when much of the picture is burnt it goes darker, whatever the rest says
        let burnt = s.bright as f32 / s.seen.max(1) as f32;
        let target = 170.0 * (1.0 - (burnt - 0.03).max(0.0) * 3.0).max(0.4);
        let ratio = (target / mean.max(1.0)).clamp(0.2, 5.0);
        if ratio > 0.85 && ratio < 1.18 {
            self.settled = true;
            return false;
        }
        let old = self.total;
        self.total = (old * ratio.powf(0.8)).clamp(4.0, FLICKER * 6.0 * MAX_GAIN);
        (self.total / old - 1.0).abs() > 0.02
    }

    /// Red, green and blue gain, never below 1 so that what is burnt stays white.
    fn balance(&self) -> (f32, f32, f32) {
        let least = self.red.min(self.blue).min(1.0);
        (self.red / least, 1.0 / least, self.blue / least)
    }
}

#[cfg(feature = "kms")]
pub use device::{Capture, list};

#[cfg(feature = "kms")]
mod device {
    use super::*;
    use crate::capture::{Info, half};
    use crate::mfc::{self, CAP, Map};
    use std::fs::File;
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    const EXPOSURE: u32 = 0x0098_0911; // V4L2_CID_EXPOSURE
    const GAIN: u32 = 0x009e_0903; // V4L2_CID_ANALOGUE_GAIN, in 1/64
    const CACHED: u8 = 1; // V4L2_MEMORY_FLAG_NON_COHERENT: reading is several times quicker
    /// Not more than 20 pictures per second: the sensor gives 35, but each one costs work.
    const STEP: u64 = 45_000_000;

    /// Last settings of the two cameras: at the next start the picture is good at once.
    static LAST: Mutex<[Auto; 2]> = Mutex::new([Auto::START; 2]);

    fn open(path: &str) -> Option<(File, &'static str)> {
        let dev = File::options().read(true).write(true).custom_flags(libc::O_NONBLOCK).open(path).ok()?;
        let mut cap = [0u32; 26]; // struct v4l2_capability: driver (16 bytes), then card
        mfc::ioctl(&dev, 2, 0, &mut cap).ok()?;
        let text: Vec<u8> = cap[..12].iter().flat_map(|w| w.to_ne_bytes()).collect();
        if !text.starts_with(b"tb7305x-cam\0") {
            return None;
        }
        Some((dev, if text[16..].starts_with(b"gc2375h front") { "front" } else { "rear" }))
    }

    fn find(id: Option<&str>) -> Vec<(File, &'static str)> {
        (0..8).filter_map(|n| open(&format!("/dev/video{n}"))).filter(|c| id.is_none_or(|id| id == c.1)).collect()
    }

    pub fn list() -> Vec<Info> {
        let mut found: Vec<_> = find(None).iter().map(|c| Info { id: c.1, sensor: "gc2375h".into(), sizes: vec![(400, 300), (800, 600)] }).collect();
        found.sort_by_key(|i| i.id);
        found
    }

    /// Camera turned on; it turns off when it is dropped.
    pub struct Capture { dev: File, bufs: Vec<Vec<Map>>, front: bool, small: bool, auto: Auto, tables: Tables, changed: u64, wait: u64, taken: u64, last: Instant }

    impl Capture {
        pub fn open(id: &str, size: (u32, u32)) -> Result<Capture, String> {
            if ![(400, 300), (800, 600)].contains(&size) {
                return Err(format!("The camera cannot do {}×{}", size.0, size.1));
            }
            let (dev, id) = find(Some(id)).pop().ok_or("This tablet does not have that camera")?;
            let own = |e: String| e.replace("video decoder", "camera");
            let n = mfc::reqbufs_flags(&dev, CAP, 4, CACHED).map_err(own)?;
            let mut bufs = vec![];
            for i in 0..n {
                bufs.push(mfc::map_buf(&dev, CAP, i).map_err(own)?);
                if bufs[i as usize][0].len < STRIDE * H {
                    return Err("camera: unexpected picture format".into());
                }
                mfc::qbuf(&dev, CAP, i, 0, 1, 0, -1, 0).map_err(own)?;
            }
            let front = id == "front";
            let auto = Auto { settled: false, ..LAST.lock().unwrap()[front as usize] };
            let mut c = Capture { dev, bufs, front, small: size.0 == 400, auto, tables: Tables::new(auto.balance()), changed: 0, wait: 0, taken: 0, last: Instant::now() };
            c.expose();
            let mut t = CAP as i32;
            mfc::ioctl(&c.dev, 1, 18, &mut t).map_err(|e| match e.raw_os_error() {
                Some(libc::EBUSY) => "Camera in use by another program".to_string(),
                _ => format!("camera, start: {e}"),
            })?;
            println!("camera: gc2375h {id} on, {}x{}", size.0, size.1);
            Ok(c)
        }

        fn expose(&mut self) {
            let (lines, gain) = exposure(self.auto.total);
            for (id, v) in [(EXPOSURE, lines), (GAIN, (gain * 64.0).round() as u32)] {
                let mut c = [id, v]; // struct v4l2_control
                if let Err(e) = mfc::ioctl(&self.dev, 3, 28, &mut c) {
                    eprintln!("camera, exposure: {e}");
                }
            }
            // the pictures under way still have the old values: three of them, at the longest
            self.wait = (lines.max(1240) as f32 / FLICKER * 10e6) as u64 * 3;
        }

        /// Next picture, written in `raw`; `false` if it does not arrive within `ms`.
        pub fn next(&mut self, ms: i32, raw: &mut Raw) -> Result<bool, String> {
            let end = Instant::now() + Duration::from_millis(ms as u64);
            let own = |e: String| e.replace("video decoder", "camera");
            loop {
                let left = end.saturating_duration_since(Instant::now()).as_millis() as i32;
                let mut p = libc::pollfd { fd: self.dev.as_raw_fd(), events: libc::POLLIN, revents: 0 };
                // SAFETY: p is valid for the whole call
                let ready = unsafe { libc::poll(&mut p, 1, left) } > 0;
                let Some((i, at, flags)) = (if ready { mfc::dqbuf(&self.dev, CAP).map_err(own)? } else { None }) else {
                    return if self.last.elapsed() > Duration::from_secs(5) { Err("The camera sends no pictures".into()) } else { Ok(false) };
                };
                // too close to the one before, or damaged: straight back to the camera
                let good = flags & 0x40 == 0 && at >= self.taken + STEP;
                if good {
                    self.develop(i as usize, at, raw);
                }
                mfc::qbuf(&self.dev, CAP, i, 0, 1, 0, -1, 0).map_err(own)?;
                if good {
                    (self.taken, self.last) = (at, Instant::now());
                    return Ok(true);
                }
                if Instant::now() >= end {
                    return Ok(false);
                }
            }
        }

        fn develop(&mut self, i: usize, at: u64, raw: &mut Raw) {
            let stats = develop(self.bufs[i][0].slice(), !self.front, &self.tables, raw);
            if self.small {
                *raw = half(raw);
            }
            if self.changed == 0 {
                self.changed = at; // the first one: from here on the times are known
            }
            if at < self.changed + self.wait {
                return;
            }
            let old = self.auto;
            if self.auto.update(&stats) {
                self.expose();
                self.changed = at;
            }
            if (self.auto.red, self.auto.blue) != (old.red, old.blue) {
                self.tables = Tables::new(self.auto.balance());
            }
        }
    }

    impl Drop for Capture {
        fn drop(&mut self) {
            LAST.lock().unwrap()[self.front as usize] = self.auto;
            let mut t = CAP as i32;
            let _ = mfc::ioctl(&self.dev, 1, 19, &mut t);
            println!("camera: off");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Raw picture all of one colour (values of the sensor, without the black level).
    fn plain(r: u16, g: u16, b: u16, red_first: bool) -> Vec<u8> {
        let (c0, c1) = if red_first { (r, b) } else { (b, r) };
        let mut v = Vec::with_capacity(STRIDE * H);
        for y in 0..H {
            let pair = if y % 2 == 0 { [c0, g] } else { [g, c1] }.map(|p| (p + BLACK as u16) as u64);
            let bits = pair[0] | pair[1] << 10 | pair[0] << 20 | pair[1] << 30;
            (0..W / 4).for_each(|_| v.extend_from_slice(&bits.to_le_bytes()[..5]));
        }
        v
    }

    #[test]
    fn unpacking() {
        // first bytes of a real picture of the rear camera
        assert_eq!(unpack(&[0x41, 0x10, 0x41, 0x44, 0x11]), [65, 68, 68, 69]);
    }

    #[test]
    fn colours() {
        let t = Tables::new((1.0, 1.0, 1.0));
        for red_first in [true, false] {
            let mut out = Raw::default();
            let mut look = |r, g, b| {
                develop(&plain(r, g, b, red_first), red_first, &t, &mut out);
                assert_eq!((out.width, out.height, out.data.len()), (800, 600, 800 * 600 * 3 / 2));
                assert!(out.data[..480000].iter().all(|v| *v == out.data[0]));
                assert!(out.data[480000..].as_chunks::<2>().0.iter().all(|c| *c == [out.data[480000], out.data[480001]]));
                (out.data[0], out.data[480000], out.data[480001])
            };
            assert_eq!(look(0, 0, 0), (16, 128, 128));
            assert_eq!(look(959, 959, 959), (235, 128, 128));
            let (_, u, v) = look(600, 100, 100);
            assert!(v > 160 && u < 128, "red: {u} {v}");
            let (_, u, v) = look(100, 100, 600);
            assert!(u > 160 && v < 128, "blue: {u} {v}");
        }
    }

    #[test]
    fn exposure_steps() {
        assert_eq!(exposure(100.0), (100, 1.0));
        assert_eq!(exposure(437.5), (438, 1.0));
        let mut before = 0.0;
        for i in 1..400 {
            let total = i as f32 * i as f32 * 0.6;
            let (lines, gain) = exposure(total);
            assert!((1..=2625).contains(&lines) && (1.0..=32.0).contains(&gain), "{lines} {gain}");
            assert!(lines < 438 || (lines as f32 / FLICKER).fract().min(1.0 - (lines as f32 / FLICKER).fract()) < 0.01);
            assert!(lines as f32 * gain >= before - 1.0);
            before = lines as f32 * gain;
        }
    }

    #[test]
    fn it_adjusts_by_itself() {
        // a scene lit by warm light, of which the sensor sees `light` for each line of exposure
        for light in [0.004, 0.03, 0.3, 3.0, 20.0] {
            let mut a = Auto::START;
            let mut changes = 0;
            for _ in 0..25 {
                let (lines, gain) = exposure(a.total);
                let seen = |k: f32| (light * k * lines as f32 * gain).min(959.0) as u16;
                let s = {
                    let mut s = Stats::default();
                    let raw = plain(seen(0.7), seen(1.0), seen(0.5), true);
                    (0..H / 2).step_by(4).for_each(|y| measure(&raw[y * 2 * STRIDE..][..STRIDE], &raw[(y * 2 + 1) * STRIDE..][..STRIDE], y, true, &mut s));
                    s
                };
                changes = if a.update(&s) { changes + 1 } else { 0 };
            }
            assert!(changes == 0, "{light}: it keeps changing");
            let (lines, gain) = exposure(a.total);
            let g = light * lines as f32 * gain;
            assert!((130.0..220.0).contains(&g), "{light}: {g}");
            assert!((a.red - 1.0 / 0.7).abs() < 0.1 && (a.blue - 2.0).abs() < 0.15, "{light}: {a:?}");
        }
    }
}
