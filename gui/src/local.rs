//! Shares the tablet's own camera between the widgets and the webcam.
//!
//! The camera can be opened only once and only one sensor at a time works, so a single thread
//! reads it and gives every picture to all those who asked for that camera. The webcam comes first:
//! it decides camera and resolution; a widget with the other camera says that it is in use.
//! With nobody asking the camera is off.

use crate::capture::{self, Capture, Raw};
use crate::ffmpeg::Frame;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Slot { frame: Option<Arc<Raw>>, status: Option<String> }

struct Request { camera: String, size: Option<(u32, u32)>, first: bool, slot: Mutex<Slot>, news: Condvar }

impl Request {
    fn tell(&self, frame: Option<Arc<Raw>>, status: Option<&str>) {
        let mut s = self.slot.lock().unwrap();
        if frame.is_some() {
            s.frame = frame;
        }
        if let Some(t) = status {
            s.status = Some(t.into());
        }
        self.news.notify_all();
    }
}

struct Hub { requests: Vec<Arc<Request>>, running: bool }
static HUB: Mutex<Hub> = Mutex::new(Hub { requests: vec![], running: false });

pub enum News { Frame(Arc<Raw>), Status(String), Nothing }

/// Request for pictures; the camera is released when it is dropped.
pub struct Pictures(Arc<Request>);

impl Pictures {
    /// `size`: `None` = whatever is in use. `first`: comes before the others (webcam).
    pub fn ask(camera: &str, size: Option<(u32, u32)>, first: bool) -> Pictures {
        let r = Arc::new(Request { camera: camera.into(), size, first, slot: Mutex::default(), news: Condvar::new() });
        let mut hub = HUB.lock().unwrap();
        hub.requests.push(r.clone());
        if !hub.running {
            hub.running = std::thread::Builder::new().name("tablet camera".into()).spawn(read).is_ok();
        }
        Pictures(r)
    }

    /// Latest picture or new state; those not taken in time are lost.
    pub fn next(&self, wait: Duration) -> News {
        let mut s = self.0.slot.lock().unwrap();
        if s.frame.is_none() && s.status.is_none() {
            s = self.0.news.wait_timeout(s, wait).unwrap().0;
        }
        match (s.status.take(), s.frame.take()) {
            (Some(t), _) => News::Status(t),
            (_, Some(f)) => News::Frame(f),
            _ => News::Nothing,
        }
    }
}

impl Drop for Pictures {
    fn drop(&mut self) {
        HUB.lock().unwrap().requests.retain(|r| !Arc::ptr_eq(r, &self.0));
    }
}

/// Who decides: the webcam, otherwise whoever asked first.
fn winner(requests: &[Arc<Request>]) -> Option<&Arc<Request>> {
    requests.iter().find(|r| r.first).or(requests.first())
}

/// Thread that reads the camera, as long as somebody wants it.
fn read() {
    type Open = (String, (u32, u32), Capture);
    let mut open: Option<Open> = None;
    let mut retry = Instant::now();
    // pictures already used: writing in the same memory again saves a good part of the work
    let mut pool: Vec<Arc<Raw>> = vec![];
    let perf = crate::paths::run_dir().join("perf");
    let (mut n, mut since) = (0, Instant::now());
    loop {
        if since.elapsed() >= Duration::from_secs(5) {
            if perf.exists() {
                println!("tablet camera: {:.1} pictures per second", n as f32 / since.elapsed().as_secs_f32());
            }
            (n, since) = (0, Instant::now());
        }
        let (requests, camera, size) = {
            let mut hub = HUB.lock().unwrap();
            let Some(w) = winner(&hub.requests) else {
                open = None; // off before saying that nobody is using it
                drop(open);
                hub.running = false;
                return;
            };
            let size = w.size.unwrap_or_else(|| capture::list().iter().find(|i| i.id == w.camera).map_or((640, 480), |i| i.default_size()));
            (hub.requests.clone(), w.camera.clone(), size)
        };
        for r in requests.iter().filter(|r| r.camera != camera) {
            r.tell(None, Some("The other camera of the tablet is in use"));
        }
        let mine = || requests.iter().filter(|r| r.camera == camera);
        let fail = |e: String| {
            eprintln!("{e}");
            mine().for_each(|r| r.tell(None, Some(&e)));
            Instant::now() + Duration::from_secs(3)
        };
        if open.as_ref().is_none_or(|(c, s, _)| (c, s) != (&camera, &size)) {
            drop(open.take()); // the old one must be off first
            if Instant::now() < retry {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            match Capture::open(&camera, size) {
                Ok(c) => open = Some((camera.clone(), size, c)),
                Err(e) => {
                    retry = fail(e);
                    continue;
                }
            }
        }
        let mut raw = pool.iter().position(|p| Arc::strong_count(p) == 1).map(|i| pool.swap_remove(i)).unwrap_or_default();
        let res = open.as_mut().unwrap().2.next(300, Arc::get_mut(&mut raw).expect("nobody else has it"));
        if matches!(res, Ok(true)) {
            n += 1;
            mine().for_each(|r| r.tell(Some(raw.clone()), None));
        }
        if pool.len() < 4 {
            pool.push(raw);
        }
        match res {
            Ok(_) => {}
            Err(e) => {
                open = None;
                retry = fail(e);
            }
        }
    }
}

/// What a widget shows of the camera.
#[derive(Clone, PartialEq, Debug)]
pub struct View { pub camera: String, pub rotation: u32, pub mirror: bool }

impl View {
    /// Picture for the screen (RGBA), turned as asked.
    pub fn draw(&self, raw: &Raw) -> Frame {
        let smaller;
        let raw = if raw.width <= 800 { raw } else {
            smaller = capture::half(raw);
            &smaller
        };
        let turned;
        let p = if self.rotation == 0 { raw } else {
            turned = capture::turn(raw, self.rotation, self.mirror);
            &turned
        };
        let (w, h) = (p.width as usize, p.height as usize);
        let mut rgba = vec![0u8; w * h * 4];
        for (y, out) in rgba.chunks_exact_mut(w * 4).enumerate() {
            crate::ffmpeg::yuv_row(&p.data[y * w..][..w], &p.data[(h + y / 2) * w..][..w], out);
            if self.rotation == 0 && self.mirror {
                out.as_chunks_mut::<4>().0.reverse();
            }
        }
        Frame { width: p.width, height: p.height, rgba }
    }
}

/// One picture for the web panel, after giving the camera the time to adjust to the light.
pub fn snapshot(v: &View) -> Result<Frame, String> {
    let pictures = Pictures::ask(&v.camera, None, false);
    let (start, mut first) = (Instant::now(), None);
    while start.elapsed() < Duration::from_secs(12) {
        match pictures.next(Duration::from_millis(500)) {
            News::Frame(f) if first.get_or_insert_with(Instant::now).elapsed() > Duration::from_millis(2500) => return Ok(v.draw(&f)),
            News::Status(e) => return Err(e),
            _ => {}
        }
    }
    Err("The camera sends no pictures".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_webcam_comes_first() {
        let r = |camera: &str, first| Arc::new(Request { camera: camera.into(), size: None, first, slot: Mutex::default(), news: Condvar::new() });
        assert!(winner(&[]).is_none());
        assert_eq!(winner(&[r("front", false), r("rear", false)]).unwrap().camera, "front");
        assert_eq!(winner(&[r("front", false), r("rear", true)]).unwrap().camera, "rear");
    }

    #[test]
    fn colours_and_size() {
        let raw = Raw { width: 4, height: 2, data: [[235u8; 8].as_slice(), &[128; 4]].concat() };
        let f = View { camera: "front".into(), rotation: 90, mirror: true }.draw(&raw);
        assert_eq!((f.width, f.height, f.rgba.len()), (2, 4, 32));
        assert!(f.rgba.iter().all(|v| *v >= 254));
    }
}
