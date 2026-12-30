//! The tablet's own cameras, read straight from the kernel (V4L2 and media controller, no libraries).
//!
//! Supported so far: the Rockchip camera interface (`rockchip-cif`) of the Miia MT-101, where the
//! front and rear sensors share the same bus, so only one at a time can work; the Exynos camera
//! interface (`s5p-fimc-md`) of the Samsung SM-T310, where each sensor has its own MIPI receiver
//! and FIMC; and the cameras of the Lenovo TB-7305X (`gc2375h.rs`), one at a time. On the other
//! tablets `list` is empty and the functions that need a camera are not offered.
//!
//! On a PC (feature `desktop`) there are two fake cameras with a moving picture, for the tests.

/// Picture as it comes from the camera: NV12 without gaps between the rows.
#[derive(Default)]
pub struct Raw { pub width: u32, pub height: u32, pub data: Vec<u8> }

#[derive(Clone, PartialEq, Debug)]
pub struct Info {
    /// "front" or "rear"
    pub id: &'static str,
    pub sensor: String,
    pub sizes: Vec<(u32, u32)>,
}

impl Info {
    /// Size used when nobody asks for a precise one: the largest up to 800×600, which stays smooth.
    pub fn default_size(&self) -> (u32, u32) {
        self.sizes.iter().copied().filter(|s| s.0 <= 800).max().or(self.sizes.first().copied()).unwrap_or((640, 480))
    }
}

/// Cameras of this tablet, found once (they are there from boot).
pub fn list() -> Vec<Info> {
    static FOUND: std::sync::Mutex<Vec<Info>> = std::sync::Mutex::new(vec![]);
    let mut found = FOUND.lock().unwrap();
    if found.is_empty() {
        *found = imp::list();
    }
    found.clone()
}

/// Half the size, taking one point out of two: quick, and enough for a small screen.
pub fn half(p: &Raw) -> Raw {
    let (w, h) = (p.width as usize, p.height as usize);
    let (ow, oh) = (w / 4 * 2, h / 4 * 2);
    let (y, uv) = p.data.split_at(w * h);
    let mut data = Vec::with_capacity(ow * oh * 3 / 2);
    for row in y.chunks_exact(w).step_by(2).take(oh) {
        data.extend(row.as_chunks::<2>().0[..ow].iter().map(|c| c[0]));
    }
    for row in uv.chunks_exact(w).step_by(2).take(oh / 2) {
        row.as_chunks::<4>().0[..ow / 2].iter().for_each(|c| data.extend([c[0], c[1]]));
    }
    Raw { width: ow as u32, height: oh as u32, data }
}

/// Turns the picture clockwise and then, if asked, mirrors it left to right.
pub fn turn(p: &Raw, rotation: u32, mirror: bool) -> Raw {
    let (w, h) = (p.width as usize, p.height as usize);
    let (ow, oh) = if rotation % 180 == 90 { (h, w) } else { (w, h) };
    let mut data = vec![0u8; w * h * 3 / 2];
    let (y, uv) = p.data.split_at(w * h);
    let (oy, ouv) = data.split_at_mut(w * h);
    turn_plane::<1>(y, oy, w, h, rotation, mirror);
    turn_plane::<2>(uv, ouv, w / 2, h / 2, rotation, mirror);
    Raw { width: ow as u32, height: oh as u32, data }
}

/// `N` = bytes per point. It works in small squares: along the columns the cache would be wasted.
fn turn_plane<const N: usize>(src: &[u8], dst: &mut [u8], w: usize, h: usize, rotation: u32, mirror: bool) {
    const B: usize = 16;
    let (ow, oh) = if rotation % 180 == 90 { (h, w) } else { (w, h) };
    // position in the source of the point (x, y) of the result: start + x * dx + y * dy
    let at = |x: usize, y: usize| -> isize {
        let x = if mirror { ow - 1 - x } else { x };
        let (sx, sy) = match rotation {
            90 => (y, h - 1 - x),
            180 => (w - 1 - x, h - 1 - y),
            270 => (w - 1 - y, x),
            _ => (x, y),
        };
        (sy * w + sx) as isize
    };
    let start = at(0, 0);
    let (dx, dy) = (if ow > 1 { at(1, 0) - start } else { 0 }, if oh > 1 { at(0, 1) - start } else { 0 });
    for by in (0..oh).step_by(B) {
        for bx in (0..ow).step_by(B) {
            for y in by..(by + B).min(oh) {
                let n = B.min(ow - bx);
                let mut s = start + bx as isize * dx + y as isize * dy;
                for o in dst[(y * ow + bx) * N..][..n * N].chunks_exact_mut(N) {
                    o.copy_from_slice(&src[s as usize * N..][..N]);
                    s += dx;
                }
            }
        }
    }
}

pub use imp::Capture;

#[cfg(feature = "kms")]
mod imp {
    use super::{Info, Raw};
    use crate::gc2375h;
    use crate::mfc::{self, CAP, Format, Map, NV12, PixMp, PlaneFmt};
    use std::fs::File;
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;
    use std::time::{Duration, Instant};

    const UYVY8_2X8: u32 = 0x2006;
    const VYUY8_2X8: u32 = 0x2007; // what the MIPI receiver of the Exynos accepts from the sensors
    const YUYV8_2X8: u32 = 0x2008;
    const SENSOR: u32 = 0x0002_0001; // MEDIA_ENT_F_CAM_SENSOR
    const LINK_ENABLED: u32 = 1;

    /// `struct media_entity_desc`: 0 id, 1–8 name, 9 type, 18 and 19 device number.
    type Entity = [u32; 64];
    #[repr(C)] #[derive(Clone, Copy, Default)]
    struct Pad { entity: u32, index: u16, flags: u32, reserved: [u32; 2] }
    #[repr(C)] #[derive(Clone, Copy, Default)]
    struct Link { source: Pad, sink: Pad, flags: u32, reserved: [u32; 2] }
    /// `struct v4l2_subdev_format`
    #[repr(C)] #[derive(Clone, Copy, Default)]
    struct SubFormat { which: u32, pad: u32, width: u32, height: u32, code: u32, field: u32, colorspace: u32, rest: [u16; 14], stream: u32, reserved: [u32; 7] }
    /// `struct media_links_enum`
    #[repr(C)]
    struct LinksEnum { entity: u32, pads: *mut Pad, links: *mut Link, reserved: [u32; 4] }
    /// `struct v4l2_subdev_frame_size_enum`
    #[repr(C)] #[derive(Clone, Copy, Default)]
    struct SubSize { index: u32, pad: u32, code: u32, min_w: u32, max_w: u32, min_h: u32, max_h: u32, which: u32, stream: u32, reserved: [u32; 7] }

    fn ioctl<T>(f: &File, kind: u8, nr: u32, arg: &mut T) -> std::io::Result<()> {
        mfc::ioctl_req(f.as_raw_fd(), mfc::ioc_of::<T>(kind, 3, nr), arg as *mut T as _)
    }

    /// Message for a failed ioctl; "busy" is said in words.
    fn ctx(what: &'static str) -> impl Fn(std::io::Error) -> String {
        move |e| match e.raw_os_error() {
            Some(libc::EBUSY) => "Camera in use by another program".to_string(),
            _ => format!("camera, {what}: {e}"),
        }
    }

    fn open(path: &str) -> Result<File, String> {
        File::options().read(true).write(true).custom_flags(libc::O_NONBLOCK).open(path).map_err(|e| format!("camera, {path}: {e}"))
    }

    fn name(e: &Entity) -> String {
        let raw: Vec<u8> = e[1..9].iter().flat_map(|w| w.to_ne_bytes()).take_while(|b| *b != 0).collect();
        String::from_utf8_lossy(&raw).into_owned()
    }

    /// Name in /sys and /dev of the device of an entity, e.g. "v4l-subdev1".
    fn node(e: &Entity) -> Option<String> {
        let link = std::fs::read_link(format!("/sys/dev/char/{}:{}", e[18], e[19])).ok()?;
        Some(link.file_name()?.to_string_lossy().into_owned())
    }

    struct Sensor { id: &'static str, entity: u32, name: String, dev: String }
    /// The camera interface with all its parts.
    struct Bus { media: File, bridge: (u32, String), video: String, sensors: Vec<Sensor> }

    fn bus() -> Option<Bus> {
        let mut nodes: Vec<_> = std::fs::read_dir("/dev").ok()?.flatten().map(|d| d.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with("media")).collect();
        nodes.sort();
        nodes.iter().find_map(|n| {
            let media = File::options().read(true).write(true).open(format!("/dev/{n}")).ok()?;
            let mut info = [0u32; 64]; // struct media_device_info: the driver name comes first
            ioctl(&media, b'|', 0, &mut info).ok()?;
            let driver: Vec<u8> = info[..4].iter().flat_map(|w| w.to_ne_bytes()).take_while(|b| *b != 0).collect();
            if driver != b"rockchip-cif" {
                return None;
            }
            let (mut bridge, mut video, mut sensors) = (None, None, vec![]);
            let mut e: Entity = [0; 64];
            loop {
                e[0] |= 1 << 31; // the next one
                if ioctl(&media, b'|', 1, &mut e).is_err() {
                    break;
                }
                let (id, name) = (e[0], name(&e));
                match node(&e) {
                    Some(dev) if e[9] == SENSOR => {
                        // the device tree says which side it looks at: 0 front, 1 rear
                        let side = std::fs::read(format!("/sys/class/video4linux/{dev}/device/of_node/orientation")).ok();
                        let front = side.map_or(!name.starts_with("gc2035"), |v| v == [0, 0, 0, 0]);
                        sensors.push(Sensor { id: if front { "front" } else { "rear" }, entity: id, name, dev });
                    }
                    Some(dev) if name == "rkcif-dvp0" => bridge = Some((id, dev)),
                    Some(dev) if name == "rkcif-dvp0-id0" => video = Some(dev),
                    _ => {}
                }
            }
            Some(Bus { media, bridge: bridge?, video: video?, sensors })
        })
    }

    /// Sizes the sensor offers with that format, from 320 points wide up.
    fn info(s: &Sensor, code: u32) -> Option<Info> {
        let dev = open(&format!("/dev/{}", s.dev)).ok()?;
        let mut sizes = vec![];
        for index in 0..32 {
            let mut q = SubSize { index, code, which: 1, ..Default::default() };
            if ioctl(&dev, b'V', 74, &mut q).is_err() {
                break;
            }
            if q.max_w >= 320 {
                sizes.push((q.max_w, q.max_h));
            }
        }
        sizes.sort();
        sizes.dedup();
        (!sizes.is_empty()).then(|| Info { id: s.id, sensor: s.name.split(' ').next().unwrap_or("").to_string(), sizes })
    }

    pub fn list() -> Vec<Info> {
        let mut found: Vec<Info> = if let Some(bus) = bus() {
            bus.sensors.iter().filter_map(|s| info(s, UYVY8_2X8)).collect()
        } else if let Some(f) = fimc() {
            f.paths.iter().filter_map(|p| info(&p.sensor, VYUY8_2X8)).collect()
        } else {
            return gc2375h::list();
        };
        found.sort_by_key(|i| i.id);
        found.dedup_by_key(|i| i.id); // one camera per side
        found
    }

    // ---------------------------------------------------------------- Exynos (Samsung SM-T310)

    /// The way of one sensor: sensor → MIPI receiver (CSIS) → FIMC → capture device.
    struct FimcPath { sensor: Sensor, csis: (u32, String), fimc: (u32, String), video: String }
    /// All the MIPI receivers, to switch off the links of the others to our FIMC.
    struct Fimc { media: File, csis: Vec<u32>, paths: Vec<FimcPath> }

    /// Links that start from an entity, as (source entity, source pad, sink entity, sink pad, flags).
    fn links(media: &File, e: &Entity) -> Vec<(u32, u16, u32, u16, u32)> {
        let (npads, nlinks) = ((e[13] & 0xffff) as usize, (e[13] >> 16) as usize);
        let mut pads = vec![Pad::default(); npads.max(1)];
        let mut links = vec![Link::default(); nlinks.max(1)];
        let mut q = LinksEnum { entity: e[0], pads: pads.as_mut_ptr(), links: links.as_mut_ptr(), reserved: [0; 4] };
        if ioctl(media, b'|', 2, &mut q).is_err() {
            return vec![];
        }
        links[..nlinks].iter().map(|l| (l.source.entity, l.source.index, l.sink.entity, l.sink.index, l.flags)).collect()
    }

    /// The camera interface of the Exynos 4 (`s5p-fimc-md`), if there is one with sensors.
    fn fimc() -> Option<Fimc> {
        let mut nodes: Vec<_> = std::fs::read_dir("/dev").ok()?.flatten().map(|d| d.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with("media")).collect();
        nodes.sort();
        nodes.iter().find_map(|n| {
            let media = File::options().read(true).write(true).open(format!("/dev/{n}")).ok()?;
            let mut info = [0u32; 64];
            ioctl(&media, b'|', 0, &mut info).ok()?;
            let driver: Vec<u8> = info[..4].iter().flat_map(|w| w.to_ne_bytes()).take_while(|b| *b != 0).collect();
            if driver != b"s5p-fimc-md" {
                return None;
            }
            let mut all: Vec<(Entity, String, Option<String>)> = vec![];
            let mut e: Entity = [0; 64];
            loop {
                e[0] |= 1 << 31; // the next one
                if ioctl(&media, b'|', 1, &mut e).is_err() {
                    break;
                }
                all.push((e, name(&e), node(&e)));
            }
            let find = |wanted: &str| all.iter().find(|(_, n, _)| n == wanted).and_then(|(e, _, d)| Some((e[0], d.clone()?)));
            let csis: Vec<u32> = all.iter().filter(|(_, n, _)| n.starts_with("s5p-mipi-csis.")).map(|(e, _, _)| e[0]).collect();
            let mut paths = vec![];
            for (e, name, dev) in all.iter().filter(|(e, _, _)| e[9] == SENSOR) {
                let Some(dev) = dev.clone() else { continue };
                // the MIPI receiver is the entity the sensor is linked to; its number says the FIMC
                let Some(rx) = links(&media, e).iter().find_map(|l| all.iter().find(|(x, n, _)| x[0] == l.2 && n.starts_with("s5p-mipi-csis.")))
                else { continue };
                let k = rx.1.trim_start_matches("s5p-mipi-csis.");
                let (Some(rx_dev), Some(fimc), Some(video)) = (rx.2.clone(), find(&format!("FIMC.{k}")), find(&format!("fimc.{k}.capture"))) else { continue };
                // which side it looks at: the device tree if it says so (0 front, 1 rear), else the sensor
                let side = std::fs::read(format!("/sys/class/video4linux/{dev}/device/of_node/orientation")).ok();
                let front = side.map_or(name.starts_with("sr130pc20"), |v| v == [0, 0, 0, 0]);
                let sensor = Sensor { id: if front { "front" } else { "rear" }, entity: e[0], name: name.clone(), dev };
                paths.push(FimcPath { sensor, csis: (rx.0[0], rx_dev), fimc, video: video.1 });
            }
            (!paths.is_empty()).then_some(Fimc { media, csis, paths })
        })
    }

    /// Turns on the way of one sensor and gives its capture device, ready for `Cif::start`.
    fn fimc_open(f: Fimc, id: &str, (w, h): (u32, u32)) -> Result<Cif, String> {
        let p = f.paths.iter().find(|p| p.sensor.id == id).ok_or("This tablet does not have that camera")?;
        // a FIMC takes pictures from one MIPI receiver only: the others off, then ours on
        let pad = |entity, index| Pad { entity, index, ..Default::default() };
        for &rx in f.csis.iter().filter(|&&rx| rx != p.csis.0).chain([&p.csis.0]) {
            let flags = if rx == p.csis.0 { LINK_ENABLED } else { 0 };
            let mut l = Link { source: pad(rx, 1), sink: pad(p.fimc.0, 0), flags, ..Default::default() };
            let r = ioctl(&f.media, b'|', 3, &mut l);
            if rx == p.csis.0 {
                r.map_err(ctx("selection"))?;
            }
        }
        // the same format and size all along: the driver checks them when the stream starts
        for (dev, pad, code) in [(&p.sensor.dev, 0, VYUY8_2X8), (&p.csis.1, 0, VYUY8_2X8), (&p.fimc.1, 0, VYUY8_2X8), (&p.fimc.1, 2, YUYV8_2X8)] {
            let mut s = SubFormat { which: 1, pad, width: w, height: h, code, field: 1, ..Default::default() };
            ioctl(&open(&format!("/dev/{dev}"))?, b'V', 5, &mut s).map_err(ctx("resolution"))?;
            if (s.width, s.height) != (w, h) {
                return Err(format!("The camera cannot do {w}×{h}"));
            }
        }
        // FIMC turns the YUV 4:2:2 of the sensor into NV12 by itself
        Cif::start(&p.video, &p.sensor.name, (w, h))
    }

    /// Camera turned on; it turns off when it is dropped.
    pub enum Capture { Cif(Cif), Gc2375h(gc2375h::Capture) }

    impl Capture {
        pub fn open(id: &str, size: (u32, u32)) -> Result<Capture, String> {
            if let Some(bus) = bus() {
                return Cif::open(bus, id, size).map(Capture::Cif);
            }
            if let Some(f) = fimc() {
                return fimc_open(f, id, size).map(Capture::Cif);
            }
            gc2375h::Capture::open(id, size).map(Capture::Gc2375h)
        }

        /// Next picture, written in `raw`; `false` if it does not arrive within `ms`.
        pub fn next(&mut self, ms: i32, raw: &mut Raw) -> Result<bool, String> {
            match self {
                Capture::Cif(c) => c.next(ms, raw),
                Capture::Gc2375h(c) => c.next(ms, raw),
            }
        }
    }

    /// Capture device in use (Rockchip interface or Exynos FIMC): NV12 pictures in 4 buffers.
    pub struct Cif { dev: File, bufs: Vec<Vec<Map>>, size: (usize, usize), stride: usize, last: Instant }

    impl Cif {
        fn open(bus: Bus, id: &str, (w, h): (u32, u32)) -> Result<Cif, String> {
            let on = bus.sensors.iter().find(|s| s.id == id).ok_or("This tablet does not have that camera")?;
            // One sensor at a time on the shared bus: first the others off, then this one on.
            for s in bus.sensors.iter().filter(|s| s.entity != on.entity).chain([on]) {
                let pad = |entity| Pad { entity, ..Default::default() };
                let flags = if s.entity == on.entity { LINK_ENABLED } else { 0 };
                let mut l = Link { source: pad(s.entity), sink: pad(bus.bridge.0), flags, ..Default::default() };
                ioctl(&bus.media, b'|', 3, &mut l).map_err(ctx("selection"))?;
            }
            for dev in [&on.dev, &bus.bridge.1] {
                let mut f = SubFormat { which: 1, width: w, height: h, code: UYVY8_2X8, field: 1, ..Default::default() };
                ioctl(&open(&format!("/dev/{dev}"))?, b'V', 5, &mut f).map_err(ctx("resolution"))?;
                if (f.width, f.height) != (w, h) {
                    return Err(format!("The camera cannot do {w}×{h}"));
                }
            }
            Cif::start(&bus.video, &on.name, (w, h))
        }

        /// Asks NV12 of the capture device, gives it 4 buffers and starts it.
        fn start(video: &str, sensor: &str, (w, h): (u32, u32)) -> Result<Cif, String> {
            let dev = open(&format!("/dev/{video}"))?;
            // SAFETY: only integers
            let mut f: Format = unsafe { std::mem::zeroed() };
            f.typ = CAP;
            f.u.pix = PixMp { width: w, height: h, pixelformat: NV12, field: 1, colorspace: 0, plane: [PlaneFmt::default(); 8], num_planes: 1, flags: 0, rest: [0; 10] };
            mfc::ioctl(&dev, 3, 5, &mut f).map_err(ctx("format"))?;
            // SAFETY: for multi-planar types the kernel fills «pix»
            let pix = unsafe { f.u.pix };
            let (fw, fh, four, plane) = (pix.width, pix.height, pix.pixelformat, pix.plane);
            if (fw, fh, four) != (w, h, NV12) {
                return Err("camera: unexpected picture format".into());
            }
            let own = |e: String| e.replace("video decoder", "camera");
            let n = mfc::reqbufs(&dev, CAP, 4).map_err(own)?;
            let mut bufs = vec![];
            for i in 0..n {
                bufs.push(mfc::map_buf(&dev, CAP, i).map_err(own)?);
                mfc::qbuf(&dev, CAP, i, 0, 1, 0, -1, 0).map_err(own)?;
            }
            let mut t = CAP as i32;
            mfc::ioctl(&dev, 1, 18, &mut t).map_err(ctx("start"))?;
            println!("camera: {sensor} on, {w}x{h}");
            Ok(Cif { dev, bufs, size: (w as usize, h as usize), stride: (plane[0].bytesperline as usize).max(w as usize), last: Instant::now() })
        }

        fn next(&mut self, ms: i32, raw: &mut Raw) -> Result<bool, String> {
            let mut p = libc::pollfd { fd: self.dev.as_raw_fd(), events: libc::POLLIN, revents: 0 };
            // SAFETY: p is valid for the whole call
            let ready = unsafe { libc::poll(&mut p, 1, ms) } > 0;
            let got = if ready { mfc::dqbuf(&self.dev, CAP).map_err(|e| e.replace("video decoder", "camera"))? } else { None };
            let Some((i, _, flags)) = got else {
                return if self.last.elapsed() > Duration::from_secs(5) { Err("The camera sends no pictures".into()) } else { Ok(false) };
            };
            let (w, h) = self.size;
            let good = flags & 0x40 == 0;
            if good {
                let src = self.bufs[i as usize][0].slice();
                raw.data.clear();
                (0..h * 3 / 2).for_each(|y| raw.data.extend_from_slice(&src[y * self.stride..][..w]));
                (raw.width, raw.height) = (w as u32, h as u32);
            }
            mfc::qbuf(&self.dev, CAP, i, 0, 1, 0, -1, 0).map_err(|e| e.replace("video decoder", "camera"))?;
            if good {
                self.last = Instant::now();
            }
            Ok(good)
        }
    }

    impl Drop for Cif {
        fn drop(&mut self) {
            let mut t = CAP as i32;
            let _ = mfc::ioctl(&self.dev, 1, 19, &mut t);
            println!("camera: off");
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn structure_sizes() {
            // values of <linux/media.h> and <linux/v4l2-subdev.h>, the same on 32 and 64 bit
            assert_eq!((size_of::<Entity>(), size_of::<Pad>(), size_of::<Link>()), (256, 20, 52));
            assert_eq!((size_of::<SubFormat>(), size_of::<SubSize>()), (88, 64));
        }
    }
}

#[cfg(not(feature = "kms"))]
mod imp {
    use super::{Info, Raw};
    use std::time::{Duration, Instant};

    pub fn list() -> Vec<Info> {
        vec![
            Info { id: "front", sensor: "test".into(), sizes: vec![(320, 240), (640, 480)] },
            Info { id: "rear", sensor: "test".into(), sizes: vec![(800, 600), (1600, 1200)] },
        ]
    }

    pub struct Capture { size: (usize, usize), n: usize, next: Instant }

    impl Capture {
        pub fn open(_: &str, (w, h): (u32, u32)) -> Result<Capture, String> {
            Ok(Capture { size: (w as usize, h as usize), n: 0, next: Instant::now() })
        }

        /// Grey scale with a white square at the top left and a moving bar.
        pub fn next(&mut self, _: i32, raw: &mut Raw) -> Result<bool, String> {
            std::thread::sleep(self.next.saturating_duration_since(Instant::now()));
            self.next = Instant::now() + Duration::from_millis(60);
            let (w, h) = self.size;
            self.n += 1;
            let bar = self.n * 8 % w;
            let mut data = vec![128u8; w * h * 3 / 2];
            for (i, p) in data[..w * h].iter_mut().enumerate() {
                let (x, y) = (i % w, i / w);
                *p = if x < w / 8 && y < w / 8 { 235 } else if x.abs_diff(bar) < 6 { 16 } else { 60 + (x * 120 / w) as u8 };
            }
            *raw = Raw { width: w as u32, height: h as u32, data };
            Ok(true)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turning() {
        // 4×2 points: 0 1 2 3 / 4 5 6 7
        let src: Vec<u8> = (0..8).collect();
        let t = |r, m| {
            let mut o = vec![0; 8];
            turn_plane::<1>(&src, &mut o, 4, 2, r, m);
            o
        };
        assert_eq!(t(0, false), src);
        assert_eq!(t(0, true), [3, 2, 1, 0, 7, 6, 5, 4]);
        assert_eq!(t(90, false), [4, 0, 5, 1, 6, 2, 7, 3]);
        assert_eq!(t(180, false), [7, 6, 5, 4, 3, 2, 1, 0]);
        assert_eq!(t(270, false), [3, 7, 2, 6, 1, 5, 0, 4]);
        assert_eq!(t(90, true), [0, 4, 1, 5, 2, 6, 3, 7]);
        let h = half(&Raw { width: 8, height: 4, data: (0..48).collect() });
        assert_eq!((h.width, h.height, h.data), (4, 2, vec![0, 2, 4, 6, 16, 18, 20, 22, 32, 33, 36, 37]));
        let p = turn(&Raw { width: 64, height: 48, data: vec![7; 64 * 48 * 3 / 2] }, 90, false);
        assert_eq!((p.width, p.height, p.data.len()), (48, 64, 64 * 48 * 3 / 2));
    }
}
