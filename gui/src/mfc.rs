//! Decodifica H.264 in hardware con V4L2 (memory-to-memory). Due tipi di decoder:
//!
//! - «stateful»: legge da sé il flusso. Sul SM-T310 è l'MFC v5 dell'Exynos (`s5p-mfc-dec`), che
//!   produce immagini NV12 «a piastrelle» (64×32); altri decoder producono NV12 lineare.
//! - «stateless» (Hantro dei Rockchip, per esempio il RK3066 del Miia MT-101): decodifica
//!   un'immagine alla volta, e le intestazioni, l'ordine e i riferimenti glieli dà il programma
//!   (vedi `h264.rs`) con la «request API» del kernel.
//!
//! Si usa il primo decoder H.264 che c'è, di qualsiasi tipo. Non serve alcuna libreria: si parla
//! direttamente con il kernel.

use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::time::{Duration, Instant};
use crate::h264;

const OUT: u32 = 10; // V4L2_BUF_TYPE_VIDEO_OUTPUT_MPLANE: dati compressi verso il decoder
const CAP: u32 = 9; // V4L2_BUF_TYPE_VIDEO_CAPTURE_MPLANE: immagini dal decoder
const MMAP: u32 = 1;
const fn fourcc(c: &[u8; 4]) -> u32 { u32::from_le_bytes(*c) }
const H264: u32 = fourcc(b"H264");
const NV12: u32 = fourcc(b"NV12");
const NM12: u32 = fourcc(b"NM12"); // NV12 con i due piani in memorie separate
const TM12: u32 = fourcc(b"TM12"); // NV12MT: piastrelle 64×32 dell'MFC v5
const IN_SIZE: u32 = 1024 * 1024; // un fotogramma compresso
const S264: u32 = fourcc(b"S264"); // H.264 a fette, per i decoder stateless

#[repr(C)] #[derive(Clone, Copy, Default)]
struct PlaneFmt { sizeimage: u32, bytesperline: u32, reserved: [u16; 6] }
#[repr(C, packed)] #[derive(Clone, Copy)]
struct PixMp { width: u32, height: u32, pixelformat: u32, field: u32, colorspace: u32, plane: [PlaneFmt; 8], num_planes: u8, flags: u8, rest: [u8; 10] }
#[repr(C)] #[derive(Clone, Copy)]
union FmtU { pix: PixMp, raw: [u8; 200], _align: [usize; 25] }
#[repr(C)] #[derive(Clone, Copy)]
struct Format { typ: u32, u: FmtU }
#[repr(C)] #[derive(Clone, Copy, Default)]
struct ReqBufs { count: u32, typ: u32, memory: u32, capabilities: u32, flags: u8, reserved: [u8; 3] }
#[repr(C)] #[derive(Clone, Copy, Default)]
struct Plane { bytesused: u32, length: u32, m: usize, data_offset: u32, reserved: [u32; 11] }
#[repr(C)] #[derive(Clone, Copy)]
struct Buffer { index: u32, typ: u32, bytesused: u32, flags: u32, field: u32, timestamp: [i64; 2], timecode: [u32; 4], sequence: u32, memory: u32, planes: *mut Plane, length: u32, reserved2: u32, request_fd: i32 }
#[repr(C)] #[derive(Clone, Copy, Default)]
struct Control { id: u32, value: i32 }
#[repr(C)] #[derive(Clone, Copy, Default)]
struct Selection { typ: u32, target: u32, flags: u32, r: [i32; 4], reserved: [u32; 9] }
#[repr(C)] #[derive(Clone, Copy)]
struct Capability { driver: [u8; 16], card: [u8; 32], bus: [u8; 32], version: u32, capabilities: u32, device_caps: u32, reserved: [u32; 3] }
#[repr(C)] #[derive(Clone, Copy)]
struct FmtDesc { index: u32, typ: u32, flags: u32, description: [u8; 32], pixelformat: u32, mbus: u32, reserved: [u32; 3] }

const fn ioc<T>(dir: u32, nr: u32) -> u32 { ioc_of::<T>(b'V', dir, nr) }
const fn ioc_of<T>(kind: u8, dir: u32, nr: u32) -> u32 { dir << 30 | (size_of::<T>() as u32) << 16 | (kind as u32) << 8 | nr }

fn ioctl<T>(f: &File, dir: u32, nr: u32, arg: &mut T) -> io::Result<()> {
    ioctl_req(f.as_raw_fd(), ioc::<T>(dir, nr), arg as *mut T as *mut libc::c_void)
}

fn ioctl_req(fd: i32, req: u32, arg: *mut libc::c_void) -> io::Result<()> {
    loop {
        // SAFETY: i tipi hanno la stessa disposizione in memoria delle strutture del kernel
        // (dimensioni verificate nei test) e «arg» resta valido per tutta la chiamata.
        if unsafe { libc::ioctl(fd, req as _, arg) } >= 0 {
            return Ok(());
        }
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::Interrupted {
            return Err(e);
        }
    }
}

fn ctx(what: &str) -> impl Fn(io::Error) -> String + '_ {
    move |e| format!("decoder video, {what}: {e}")
}

struct Map { ptr: *mut u8, len: usize }
impl Map {
    fn new(f: &File, offset: usize, len: usize) -> io::Result<Map> {
        // SAFETY: mappatura nuova, liberata in Drop
        let p = unsafe { libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, f.as_raw_fd(), offset as _) };
        if p == libc::MAP_FAILED { Err(io::Error::last_os_error()) } else { Ok(Map { ptr: p as *mut u8, len }) }
    }
    fn slice(&self) -> &[u8] {
        // SAFETY: mappatura valida per len byte; si legge solo quando il buffer è nostro (dopo DQBUF)
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }
}
impl Drop for Map {
    fn drop(&mut self) {
        // SAFETY: ptr e len vengono da mmap
        unsafe { libc::munmap(self.ptr as _, self.len) };
    }
}

/// Immagine decodificata, RGBA 8 bit (con 3 byte per punto la GPU dovrebbe riconvertirla).
pub struct Frame { pub width: u32, pub height: u32, pub rgba: Vec<u8> }

struct Capture { bufs: Vec<Vec<Map>>, fourcc: u32, stride: usize, buf_h: usize, crop: [usize; 4] }

/// Decoder H.264 hardware, di uno dei due tipi.
pub struct Decoder(Kind);

enum Kind { Stateful(Stateful), Stateless(Box<Stateless>) }

impl Decoder {
    pub fn new() -> Result<Decoder, String> {
        let (dev, name, stateless) = find()?;
        println!("decoder video: /dev/{name}{}", if stateless { " (stateless)" } else { "" });
        Ok(Decoder(if stateless { Kind::Stateless(Box::new(Stateless::new(dev, &name)?)) } else { Kind::Stateful(Stateful::new(dev)?) }))
    }

    /// Manda al decoder un fotogramma (formato Annex B). Il primo dev'essere SPS+PPS da soli.
    pub fn send(&mut self, data: &[u8]) -> Result<(), String> {
        match &mut self.0 {
            Kind::Stateful(d) => d.send(data),
            Kind::Stateless(d) => d.send(data),
        }
    }

    /// Prossima immagine pronta, aspettando al massimo `wait_ms`. Se ce n'è più d'una e `latest`
    /// è vero si convertono solo i dati dell'ultima (le altre sarebbero già vecchie).
    pub fn receive(&mut self, wait_ms: i32, latest: bool) -> Result<Option<Frame>, String> {
        match &mut self.0 {
            Kind::Stateful(d) => d.receive(wait_ms, latest),
            Kind::Stateless(d) => d.receive(latest),
        }
    }
}

struct Stateful {
    dev: File,
    input: Vec<Map>,
    free: Vec<u32>,
    cap: Option<Capture>,
    scratch: Vec<u8>,
}

/// C'è un decoder H.264 hardware?
#[allow(dead_code)] // non usata dagli esempi
pub fn present() -> bool {
    find().is_ok()
}

/// Primo decoder H.264 del sistema; vero = stateless.
fn find() -> Result<(File, String, bool), String> {
    let mut names: Vec<_> = std::fs::read_dir("/dev").map_err(|e| e.to_string())?.flatten().map(|d| d.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with("video")).collect();
    names.sort();
    for n in names {
        let Ok(f) = File::options().read(true).write(true).custom_flags(libc::O_NONBLOCK).open(format!("/dev/{n}")) else { continue };
        // SAFETY: strutture di soli interi, lo zero è un valore valido
        let mut c: Capability = unsafe { std::mem::zeroed() };
        if ioctl(&f, 2, 0, &mut c).is_err() || c.device_caps & 0x4000 == 0 {
            continue; // non è un memory-to-memory multi-piano
        }
        for index in 0..32 {
            // SAFETY: come sopra
            let mut d: FmtDesc = unsafe { std::mem::zeroed() };
            (d.index, d.typ) = (index, OUT);
            if ioctl(&f, 3, 2, &mut d).is_err() {
                break;
            }
            if d.pixelformat == H264 || d.pixelformat == S264 {
                return Ok((f, n, d.pixelformat == S264));
            }
        }
    }
    Err("questo tablet non ha un decodificatore video H.264".into())
}

impl Stateful {
    fn new(dev: File) -> Result<Stateful, String> {
        // SAFETY: soli interi
        let mut f: Format = unsafe { std::mem::zeroed() };
        f.typ = OUT;
        let mut plane = [PlaneFmt::default(); 8];
        plane[0].sizeimage = IN_SIZE;
        f.u.pix = PixMp { width: 0, height: 0, pixelformat: H264, field: 1, colorspace: 0, plane, num_planes: 1, flags: 0, rest: [0; 10] };
        ioctl(&dev, 3, 5, &mut f).map_err(ctx("formato"))?;
        // MFC: consegnare ogni immagine appena pronta (gli altri decoder ignorano il comando)
        const MFC_BASE: u32 = 0x0099_0000 | 0x1100;
        for (id, value) in [(MFC_BASE, 0), (MFC_BASE + 1, 1)] {
            let _ = ioctl(&dev, 3, 28, &mut Control { id, value });
        }
        let mut d = Stateful { dev, input: vec![], free: vec![], cap: None, scratch: vec![] };
        let n = d.request(OUT, 4)?;
        for i in 0..n {
            let mut p = d.map(OUT, i)?;
            d.input.push(p.swap_remove(0));
            d.free.push(i);
        }
        d.stream(OUT, true)?;
        Ok(d)
    }

    fn request(&self, typ: u32, count: u32) -> Result<u32, String> {
        let mut r = ReqBufs { count, typ, memory: MMAP, ..Default::default() };
        ioctl(&self.dev, 3, 8, &mut r).map_err(ctx("memorie"))?;
        Ok(r.count)
    }

    fn stream(&self, typ: u32, on: bool) -> Result<(), String> {
        let mut t = typ as i32;
        ioctl(&self.dev, 1, if on { 18 } else { 19 }, &mut t).map_err(ctx("avvio"))
    }

    fn buffer(typ: u32, index: u32, planes: &mut [Plane; 8]) -> Buffer {
        Buffer { index, typ, bytesused: 0, flags: 0, field: 1, timestamp: [0; 2], timecode: [0; 4], sequence: 0, memory: MMAP, planes: planes.as_mut_ptr(), length: 8, reserved2: 0, request_fd: 0 }
    }

    fn map(&self, typ: u32, index: u32) -> Result<Vec<Map>, String> {
        let mut planes = [Plane::default(); 8];
        let mut b = Self::buffer(typ, index, &mut planes);
        ioctl(&self.dev, 3, 9, &mut b).map_err(ctx("memoria"))?;
        planes[..b.length as usize].iter().map(|p| Map::new(&self.dev, p.m as u32 as usize, p.length as usize).map_err(ctx("mappatura"))).collect()
    }

    fn queue(&self, typ: u32, index: u32, used: u32, nplanes: usize) -> Result<(), String> {
        let mut planes = [Plane::default(); 8];
        planes[0].bytesused = used;
        let mut b = Self::buffer(typ, index, &mut planes);
        b.length = nplanes as u32;
        ioctl(&self.dev, 3, 15, &mut b).map_err(ctx("invio"))
    }

    /// Buffer restituito dal decoder: indice, byte del primo piano, errore. `None` = nessuno pronto.
    fn dequeue(&self, typ: u32) -> Result<Option<(u32, u32, bool)>, String> {
        let mut planes = [Plane::default(); 8];
        let mut b = Self::buffer(typ, 0, &mut planes);
        match ioctl(&self.dev, 3, 17, &mut b) {
            Ok(()) => Ok(Some((b.index, planes[0].bytesused, b.flags & 0x40 != 0))),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(e) => Err(ctx("ricezione")(e)),
        }
    }

    fn poll(&self, ms: i32) {
        let mut p = libc::pollfd { fd: self.dev.as_raw_fd(), events: libc::POLLIN | libc::POLLOUT | libc::POLLPRI, revents: 0 };
        // SAFETY: un solo pollfd valido
        unsafe { libc::poll(&mut p, 1, ms) };
        if p.revents & libc::POLLERR != 0 {
            std::thread::sleep(Duration::from_millis(1)); // code non ancora attive: niente attesa a vuoto
        }
    }

    fn reclaim(&mut self) -> Result<(), String> {
        while let Some((i, _, _)) = self.dequeue(OUT)? {
            self.free.push(i);
        }
        Ok(())
    }

    fn send(&mut self, data: &[u8]) -> Result<(), String> {
        if data.len() > self.input[0].len {
            return Err("fotogramma troppo grande".into());
        }
        let end = Instant::now() + Duration::from_secs(1);
        while self.free.is_empty() {
            if Instant::now() > end {
                return Err("il decoder video non risponde".into());
            }
            self.poll(20);
            self.reclaim()?;
        }
        let i = self.free.pop().unwrap();
        // SAFETY: il buffer è libero (non in mano al decoder) e la lunghezza è controllata sopra
        unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), self.input[i as usize].ptr, data.len()) };
        self.queue(OUT, i, data.len() as u32, 1)?;
        if self.cap.is_none() {
            self.setup_capture()?;
        }
        Ok(())
    }

    /// Letti SPS e PPS, il decoder conosce le dimensioni: si preparano le memorie d'uscita.
    fn setup_capture(&mut self) -> Result<(), String> {
        // SAFETY: soli interi
        let mut f: Format = unsafe { std::mem::zeroed() };
        f.typ = CAP;
        let end = Instant::now() + Duration::from_secs(1);
        while let Err(e) = ioctl(&self.dev, 3, 4, &mut f) {
            if Instant::now() > end {
                return Err(ctx("intestazione")(e));
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        // SAFETY: per i tipi multi-piano il kernel riempie «pix»
        let pix = unsafe { f.u.pix };
        let (w, h, four, planes) = (pix.width as usize, pix.height as usize, pix.pixelformat, pix.plane);
        if ![NV12, NM12, TM12].contains(&four) {
            return Err(format!("il decoder produce un formato non gestito ({})", String::from_utf8_lossy(&four.to_le_bytes())));
        }
        let mut s = Selection { typ: 1, target: 0x100, ..Default::default() }; // COMPOSE: parte visibile
        if ioctl(&self.dev, 3, 94, &mut s).is_err() || s.r[2] <= 0 {
            s = Selection { typ: 1, target: 0, ..Default::default() };
            if ioctl(&self.dev, 3, 94, &mut s).is_err() || s.r[2] <= 0 {
                s.r = [0, 0, w as i32, h as i32];
            }
        }
        let mut c = Control { id: 0x0098_0000 | 0x900 | 39, value: 0 }; // MIN_BUFFERS_FOR_CAPTURE
        let _ = ioctl(&self.dev, 3, 27, &mut c);
        let n = self.request(CAP, (c.value.max(1) as u32 + 2).min(32))?;
        let mut bufs = vec![];
        for i in 0..n {
            bufs.push(self.map(CAP, i)?);
        }
        for (i, b) in bufs.iter().enumerate() {
            self.queue(CAP, i as u32, 0, b.len())?;
        }
        self.stream(CAP, true)?;
        let crop = [s.r[0].max(0) as usize, s.r[1].max(0) as usize, (s.r[2] as usize).min(w), (s.r[3] as usize).min(h)];
        let stride = (planes[0].bytesperline as usize).max(w);
        println!("decoder video: {}x{} in {w}x{h} {}, {n} memorie", crop[2], crop[3], String::from_utf8_lossy(&four.to_le_bytes()));
        self.cap = Some(Capture { bufs, fourcc: four, stride, buf_h: h, crop });
        Ok(())
    }

    fn receive(&mut self, wait_ms: i32, latest: bool) -> Result<Option<Frame>, String> {
        self.reclaim()?;
        let Some(np) = self.cap.as_ref().map(|c| c.bufs[0].len()) else { return Ok(None) };
        let mut got = self.dequeue(CAP)?;
        if got.is_none() && wait_ms > 0 {
            self.poll(wait_ms);
            self.reclaim()?;
            got = self.dequeue(CAP)?;
        }
        if latest && got.is_some() {
            while let Some(next) = self.dequeue(CAP)? {
                self.queue(CAP, got.unwrap().0, 0, np)?;
                got = Some(next);
            }
        }
        let Some((i, used, bad)) = got else { return Ok(None) };
        let frame = if used > 0 && !bad { Some(to_frame(self.cap.as_ref().unwrap(), i as usize, &mut self.scratch)) } else { None };
        self.queue(CAP, i, 0, np)?;
        Ok(frame)
    }
}

/// Converte in RGBA l'immagine della memoria d'uscita `i`.
fn to_frame(c: &Capture, i: usize, scratch: &mut Vec<u8>) -> Frame {
        let [x0, y0, w, h] = c.crop;
        let b = &c.bufs[i];
        let stride = c.stride;
        let need = stride * (y0 + h).next_multiple_of(2) * 3 / 2;
        // La memoria del decoder non passa dalla cache: la si copia una volta sola, a blocchi.
        scratch.resize(need.max(scratch.len()), 0);
        let (ys, cs) = scratch.split_at_mut(stride * (y0 + h).next_multiple_of(2));
        if c.fourcc == TM12 {
            detile(b[0].slice(), ys, stride, c.buf_h, y0 + h);
            detile(b[1].slice(), cs, stride, c.buf_h / 2, (y0 + h).div_ceil(2));
        } else {
            let y = b[0].slice();
            let uv = if b.len() > 1 { b[1].slice() } else { &y[stride * c.buf_h..] };
            let n = ys.len().min(y.len());
            ys[..n].copy_from_slice(&y[..n]);
            let n = cs.len().min(uv.len()).min(stride * (y0 + h).div_ceil(2));
            cs[..n].copy_from_slice(&uv[..n]);
        }
        let mut rgba = vec![0u8; w * h * 4];
        for (row, out) in rgba.chunks_exact_mut(w * 4).enumerate() {
            let y = row + y0;
            yuv_row(&ys[y * stride + x0..][..w], &cs[y / 2 * stride + (x0 & !1)..][..w.next_multiple_of(2)], out);
        }
        Frame { width: w as u32, height: h as u32, rgba }
}

impl Drop for Stateful {
    fn drop(&mut self) {
        let _ = self.stream(OUT, false);
        let _ = self.stream(CAP, false);
    }
}

// ------------------------------------------------------------------ decoder stateless

const SL_IN_SIZE: u32 = 2 * 1024 * 1024; // un fotogramma compresso, anche 1080p
const CID_BASE: u32 = 0x00a4_0900; // V4L2_CID_CODEC_STATELESS_BASE
const CID_SPS: u32 = CID_BASE + 2;
const CID_PPS: u32 = CID_BASE + 3;
const CID_SCALING: u32 = CID_BASE + 4;
const CID_DECODE: u32 = CID_BASE + 7;
const WHICH_REQUEST: u32 = 0x0f01_0000; // V4L2_CTRL_WHICH_REQUEST_VAL
const BUF_FLAG_REQUEST_FD: u32 = 0x0080_0000;
const BUF_FLAG_ERROR: u32 = 0x40;
/// Immagini tenute per rimetterle in ordine, se l'SPS non lo dice (e i POC non escludono le B)
const REORDER: usize = 2;

// Strutture di <linux/v4l2-controls.h> (stesse dimensioni a 32 e 64 bit, verificate nei test)
#[repr(C)] #[derive(Clone, Copy)]
struct KSps {
    profile_idc: u8, constraint_set_flags: u8, level_idc: u8, seq_parameter_set_id: u8, chroma_format_idc: u8,
    bit_depth_luma_minus8: u8, bit_depth_chroma_minus8: u8, log2_max_frame_num_minus4: u8, pic_order_cnt_type: u8,
    log2_max_pic_order_cnt_lsb_minus4: u8, max_num_ref_frames: u8, num_ref_frames_in_pic_order_cnt_cycle: u8,
    offset_for_ref_frame: [i32; 255], offset_for_non_ref_pic: i32, offset_for_top_to_bottom_field: i32,
    pic_width_in_mbs_minus1: u16, pic_height_in_map_units_minus1: u16, flags: u32,
}
#[repr(C)] #[derive(Clone, Copy, Default)]
struct KPps {
    pic_parameter_set_id: u8, seq_parameter_set_id: u8, num_slice_groups_minus1: u8, num_ref_idx_l0_default_active_minus1: u8,
    num_ref_idx_l1_default_active_minus1: u8, weighted_bipred_idc: u8, pic_init_qp_minus26: i8, pic_init_qs_minus26: i8,
    chroma_qp_index_offset: i8, second_chroma_qp_index_offset: i8, flags: u16,
}
#[repr(C)] #[derive(Clone, Copy)]
struct KScaling { l4: [[u8; 16]; 6], l8: [[u8; 64]; 6] }
#[repr(C)] #[derive(Clone, Copy, Default)]
struct KDpb { reference_ts: u64, pic_num: u32, frame_num: u16, fields: u8, reserved: [u8; 5], top: i32, bottom: i32, flags: u32 }
#[repr(C)] #[derive(Clone, Copy, Default)]
struct KDecode {
    dpb: [KDpb; 16], nal_ref_idc: u16, frame_num: u16, top: i32, bottom: i32, idr_pic_id: u16, pic_order_cnt_lsb: u16,
    delta_pic_order_cnt_bottom: i32, delta_pic_order_cnt0: i32, delta_pic_order_cnt1: i32,
    dec_ref_pic_marking_bit_size: u32, pic_order_cnt_bit_size: u32, slice_group_change_cycle: u32, reserved: u32, flags: u32,
}
#[repr(C, packed)] #[derive(Clone, Copy)]
struct ExtCtrl { id: u32, size: u32, reserved2: u32, ptr: u64 }
#[repr(C)]
struct ExtCtrls { which: u32, count: u32, error_idx: u32, request_fd: i32, reserved: u32, controls: *mut ExtCtrl }

fn ext(id: u32, size: usize, ptr: *const u8) -> ExtCtrl { ExtCtrl { id, size: size as u32, reserved2: 0, ptr: ptr as usize as u64 } }

impl KSps {
    fn of(s: &h264::Sps) -> KSps {
        let mut off = [0i32; 255];
        off[..s.offset_for_ref_frame.len()].copy_from_slice(&s.offset_for_ref_frame);
        let flags = s.separate_colour_plane as u32 | (s.qpprime_y_zero_transform_bypass as u32) << 1
            | (s.delta_pic_order_always_zero as u32) << 2 | (s.gaps_in_frame_num_allowed as u32) << 3
            | (s.frame_mbs_only as u32) << 4 | (s.mb_adaptive_frame_field as u32) << 5 | (s.direct_8x8_inference as u32) << 6;
        KSps {
            profile_idc: s.profile_idc as u8, constraint_set_flags: s.constraint_flags as u8, level_idc: s.level_idc as u8,
            seq_parameter_set_id: s.id as u8, chroma_format_idc: s.chroma_format_idc as u8,
            bit_depth_luma_minus8: s.bit_depth_luma_minus8 as u8, bit_depth_chroma_minus8: s.bit_depth_chroma_minus8 as u8,
            log2_max_frame_num_minus4: s.log2_max_frame_num_minus4 as u8, pic_order_cnt_type: s.poc_type as u8,
            log2_max_pic_order_cnt_lsb_minus4: s.log2_max_poc_lsb_minus4 as u8, max_num_ref_frames: s.max_num_ref_frames as u8,
            num_ref_frames_in_pic_order_cnt_cycle: s.offset_for_ref_frame.len() as u8, offset_for_ref_frame: off,
            offset_for_non_ref_pic: s.offset_for_non_ref_pic, offset_for_top_to_bottom_field: s.offset_for_top_to_bottom_field,
            pic_width_in_mbs_minus1: s.width_mbs_minus1 as u16, pic_height_in_map_units_minus1: s.height_map_units_minus1 as u16, flags,
        }
    }
}

impl KPps {
    fn of(p: &h264::Pps, scaling: bool) -> KPps {
        let flags = p.entropy_coding_mode as u16 | (p.bottom_field_pic_order_in_frame_present as u16) << 1
            | (p.weighted_pred as u16) << 2 | (p.deblocking_filter_control_present as u16) << 3
            | (p.constrained_intra_pred as u16) << 4 | (p.redundant_pic_cnt_present as u16) << 5
            | (p.transform_8x8_mode as u16) << 6 | (scaling as u16) << 7;
        KPps {
            pic_parameter_set_id: p.id as u8, seq_parameter_set_id: p.sps_id as u8, num_slice_groups_minus1: 0,
            num_ref_idx_l0_default_active_minus1: p.num_ref_idx_l0_default_minus1 as u8,
            num_ref_idx_l1_default_active_minus1: p.num_ref_idx_l1_default_minus1 as u8,
            weighted_bipred_idc: p.weighted_bipred_idc as u8, pic_init_qp_minus26: p.pic_init_qp_minus26 as i8,
            pic_init_qs_minus26: p.pic_init_qs_minus26 as i8, chroma_qp_index_offset: p.chroma_qp_index_offset as i8,
            second_chroma_qp_index_offset: p.second_chroma_qp_index_offset as i8, flags,
        }
    }
}

/// Stato di una memoria d'uscita: un'immagine resta fuori dal decoder finché serve come
/// riferimento o non è ancora stata mostrata.
#[derive(Clone, Copy, Default)]
struct Slot { ts: u64, reference: bool, pending: bool, queued: bool }

/// Immagine decodificata in attesa di essere mostrata.
struct Ready { slot: usize, group: u64, poc: i32, bad: bool }

struct Stateless {
    dev: File,
    /// File della richiesta (request API), riusato per ogni immagine
    req: File,
    media: File,
    input: Option<Map>,
    cap: Option<Capture>,
    slots: Vec<Slot>,
    size: (u32, u32),
    sps: Vec<h264::Sps>,
    pps: Vec<h264::Pps>,
    refs: h264::Refs,
    /// Numero dell'immagine (etichetta delle memorie), gruppo (cambia a ogni IDR)
    seq: u64,
    group: u64,
    started: bool,
    /// Immagini da tenere prima di mostrare la più vecchia (0 = subito)
    window: usize,
    ready: Vec<Ready>,
    scratch: Vec<u8>,
    data: Vec<u8>,
}

impl Stateless {
    fn new(dev: File, name: &str) -> Result<Stateless, String> {
        // il dispositivo «media» dello stesso decoder (serve per le richieste)
        let dir = format!("/sys/class/video4linux/{name}/device");
        let media = std::fs::read_dir(&dir).map_err(|e| format!("decoder video, {dir}: {e}"))?.flatten()
            .map(|d| d.file_name().to_string_lossy().into_owned()).find(|n| n.starts_with("media"))
            .ok_or("decoder video: manca il dispositivo media (request API)")?;
        let media = File::options().read(true).write(true).open(format!("/dev/{media}")).map_err(|e| format!("decoder video, /dev/{media}: {e}"))?;
        let mut fd: i32 = -1;
        ioctl_req(media.as_raw_fd(), ioc_of::<i32>(b'|', 2, 0x05), &mut fd as *mut i32 as _).map_err(ctx("richiesta"))?;
        use std::os::fd::FromRawFd;
        // SAFETY: descrittore appena creato dal kernel, di nostra proprietà
        let req = unsafe { File::from_raw_fd(fd) };
        Ok(Stateless {
            dev, req, media, input: None, cap: None, slots: vec![], size: (0, 0), sps: vec![], pps: vec![],
            refs: h264::Refs::default(), seq: 0, group: 0, started: false, window: 0, ready: vec![], scratch: vec![], data: vec![],
        })
    }

    fn set_controls(&self, ctrls: &mut [ExtCtrl], request: bool) -> Result<(), String> {
        let mut c = ExtCtrls {
            which: if request { WHICH_REQUEST } else { 0 }, count: ctrls.len() as u32, error_idx: 0,
            request_fd: if request { self.req.as_raw_fd() } else { 0 }, reserved: 0, controls: ctrls.as_mut_ptr(),
        };
        ioctl(&self.dev, 3, 72, &mut c).map_err(ctx("parametri"))
    }

    /// Prima immagine: formati, memorie e avvio, secondo l'SPS.
    fn setup(&mut self, sps: &h264::Sps) -> Result<(), String> {
        let (w, h) = sps.coded_size();
        // SAFETY: soli interi
        let mut f: Format = unsafe { std::mem::zeroed() };
        f.typ = OUT;
        let mut plane = [PlaneFmt::default(); 8];
        plane[0].sizeimage = SL_IN_SIZE;
        f.u.pix = PixMp { width: w, height: h, pixelformat: S264, field: 1, colorspace: 0, plane, num_planes: 1, flags: 0, rest: [0; 10] };
        ioctl(&self.dev, 3, 5, &mut f).map_err(ctx("formato"))?;
        // l'SPS prima del formato d'uscita: il driver ne ricava profondità e dimensioni
        let k = KSps::of(sps);
        self.set_controls(&mut [ext(CID_SPS, size_of::<KSps>(), &k as *const _ as _)], false)?;
        // SAFETY: soli interi
        let mut f: Format = unsafe { std::mem::zeroed() };
        f.typ = CAP;
        ioctl(&self.dev, 3, 4, &mut f).map_err(ctx("formato d'uscita"))?;
        // SAFETY: per i tipi multi-piano il kernel riempie «pix»
        let mut pix = unsafe { f.u.pix };
        if pix.pixelformat != NV12 {
            pix.pixelformat = NV12;
            f.u.pix = pix;
            ioctl(&self.dev, 3, 5, &mut f).map_err(ctx("formato NV12"))?;
            // SAFETY: come sopra
            pix = unsafe { f.u.pix };
        }
        let (four, bw, bh, planes) = (pix.pixelformat, pix.width as usize, pix.height as usize, pix.plane);
        if ![NV12, NM12].contains(&four) {
            return Err(format!("il decoder produce un formato non gestito ({})", String::from_utf8_lossy(&four.to_le_bytes())));
        }
        let n_out = reqbufs(&self.dev, OUT, 1)?;
        if n_out < 1 {
            return Err("decoder video: nessuna memoria d'ingresso".into());
        }
        self.input = Some(map_buf(&self.dev, OUT, 0)?.swap_remove(0));
        // l'SPS dice quante immagini possono arrivare fuori ordine; il POC di tipo 2 le esclude
        self.window = sps.max_num_reorder.map_or(if sps.poc_type == 2 { 0 } else { REORDER }, |n| n.min(16) as usize);
        if self.window > 0 {
            println!("decoder video: immagini fuori ordine possibili, se ne tengono {} per riordinarle", self.window);
        }
        // riferimenti + immagine in corso + immagini da riordinare + una di scorta
        let want = (sps.max_num_ref_frames as usize + 2 + self.window + 1).clamp(4, 32) as u32;
        let n = reqbufs(&self.dev, CAP, want)?;
        let mut bufs = vec![];
        for i in 0..n {
            bufs.push(map_buf(&self.dev, CAP, i)?);
        }
        self.slots = vec![Slot::default(); n as usize];
        for (i, b) in bufs.iter().enumerate() {
            qbuf(&self.dev, CAP, i as u32, 0, b.len(), 0, -1, 0)?;
            self.slots[i].queued = true;
        }
        for t in [OUT, CAP] {
            let mut t = t as i32;
            ioctl(&self.dev, 1, 18, &mut t).map_err(ctx("avvio"))?;
        }
        let c = sps.crop;
        let crop = [c[0] as usize, c[2] as usize, (w - c[0] - c[1]) as usize, (h - c[2] - c[3]) as usize];
        let crop = [crop[0], crop[1], crop[2].min(bw), crop[3].min(bh)];
        let stride = (planes[0].bytesperline as usize).max(bw);
        println!("decoder video: {}x{} in {bw}x{bh} {}, {n} memorie", crop[2], crop[3], String::from_utf8_lossy(&four.to_le_bytes()));
        self.cap = Some(Capture { bufs, fourcc: four, stride, buf_h: bh, crop });
        self.size = (w, h);
        Ok(())
    }

    fn send(&mut self, data: &[u8]) -> Result<(), String> {
        let mut vcl: Vec<&[u8]> = vec![];
        for n in h264::nal_units(data) {
            match n[0] & 31 {
                7 => {
                    let s = h264::Sps::parse(n).ok_or("SPS non leggibile")?;
                    self.sps.retain(|o| o.id != s.id);
                    self.sps.push(s);
                }
                8 => {
                    let sps = &self.sps;
                    let p = h264::Pps::parse(n, |id| sps.iter().find(|s| s.id == id).map(|s| s.chroma_format_idc)).ok_or("PPS non leggibile")?;
                    self.pps.retain(|o| o.id != p.id);
                    self.pps.push(p);
                }
                1 | 5 => vcl.push(n),
                _ => {}
            }
        }
        let Some(first) = vcl.first() else { return Ok(()) };
        let (sps, pps) = (&self.sps, &self.pps);
        let find = |pid: u32| {
            let p = pps.iter().find(|p| p.id == pid)?;
            Some((sps.iter().find(|s| s.id == p.sps_id)?.clone(), p.clone()))
        };
        let slice = h264::Slice::parse(first, find).ok_or("intestazione della fetta non leggibile")?;
        let (sps, pps) = find(slice.pps_id).ok_or("SPS o PPS mancante")?;
        if slice.field_pic {
            return Err("video interlacciato: non gestito dal decoder stateless".into());
        }
        if !self.started && !slice.idr {
            return Ok(()); // si parte da un'immagine IDR
        }
        self.started = true;
        if self.cap.is_none() {
            self.setup(&sps)?;
        } else if sps.coded_size() != self.size {
            return Err("la telecamera ha cambiato risoluzione".into());
        }
        if slice.slice_type == 1 && self.window == 0 {
            return Err("immagini B in un flusso dichiarato senza riordino".into());
        }
        if slice.idr || slice.mmco.iter().any(|m| m.op == 5) {
            self.group += 1;
        }
        let poc = self.refs.poc(&sps, &slice);
        // dati: tutte le fette, con il codice d'inizio
        self.data.clear();
        for n in &vcl {
            self.data.extend_from_slice(&[0, 0, 1]);
            self.data.extend_from_slice(n);
        }
        let input = self.input.as_ref().unwrap();
        if self.data.len() > input.len {
            return Err("fotogramma troppo grande".into());
        }
        // SAFETY: la memoria d'ingresso è nostra (la richiesta precedente è finita) e la lunghezza è controllata
        unsafe { std::ptr::copy_nonoverlapping(self.data.as_ptr(), input.ptr, self.data.len()) };
        self.seq += 1;
        let ts = self.seq * 1_000_000_000;
        // parametri della richiesta
        let max_frame_num = 1i64 << (sps.log2_max_frame_num_minus4 + 4);
        let mut dec = KDecode::default();
        for (d, p) in dec.dpb.iter_mut().zip(&self.refs.pics) {
            let wrap = if p.frame_num > slice.frame_num { p.frame_num as i64 - max_frame_num } else { p.frame_num as i64 };
            *d = KDpb {
                reference_ts: p.ts, pic_num: p.long_term.map_or(wrap as i32 as u32, |l| l), frame_num: p.long_term.unwrap_or(p.frame_num) as u16,
                fields: 3, reserved: [0; 5], top: p.top, bottom: p.bottom, flags: 1 | 2 | if p.long_term.is_some() { 4 } else { 0 },
            };
        }
        dec.nal_ref_idc = slice.nal_ref_idc as u16;
        dec.frame_num = slice.frame_num as u16;
        (dec.top, dec.bottom) = poc;
        dec.idr_pic_id = slice.idr_pic_id as u16;
        dec.pic_order_cnt_lsb = slice.poc_lsb as u16;
        dec.delta_pic_order_cnt_bottom = slice.delta_poc_bottom;
        (dec.delta_pic_order_cnt0, dec.delta_pic_order_cnt1) = (slice.delta_poc[0], slice.delta_poc[1]);
        dec.dec_ref_pic_marking_bit_size = slice.marking_bits;
        dec.pic_order_cnt_bit_size = slice.poc_bits;
        dec.flags = if slice.idr { 1 } else { 0 } | match slice.slice_type { 0 | 3 => 8, 1 => 0x10, _ => 0 };
        let scaling = pps.scaling(&sps);
        let ks = KSps::of(&sps);
        let kp = KPps::of(&pps, scaling.is_some());
        let km = scaling.map_or(KScaling { l4: [[16; 16]; 6], l8: [[16; 64]; 6] }, |m| KScaling { l4: m.l4, l8: m.l8 });
        self.set_controls(&mut [
            ext(CID_SPS, size_of::<KSps>(), &ks as *const _ as _),
            ext(CID_PPS, size_of::<KPps>(), &kp as *const _ as _),
            ext(CID_SCALING, size_of::<KScaling>(), &km as *const _ as _),
            ext(CID_DECODE, size_of::<KDecode>(), &dec as *const _ as _),
        ], true)?;
        if !self.slots.iter().any(|s| s.queued) {
            return Err("decoder video: nessuna memoria d'uscita libera".into());
        }
        qbuf(&self.dev, OUT, 0, self.data.len() as u32, 1, BUF_FLAG_REQUEST_FD, self.req.as_raw_fd(), self.seq)?;
        ioctl_req(self.req.as_raw_fd(), ioc_of::<()>(b'|', 0, 0x80), std::ptr::null_mut()).map_err(ctx("invio della richiesta"))?;
        // si aspetta la fine della decodifica (pochi millisecondi)
        let mut p = libc::pollfd { fd: self.req.as_raw_fd(), events: libc::POLLPRI, revents: 0 };
        // SAFETY: un solo pollfd valido
        if unsafe { libc::poll(&mut p, 1, 1000) } <= 0 {
            return Err("il decoder video non risponde".into());
        }
        dqbuf(&self.dev, OUT)?;
        let (slot, _out_ts, flags) = dqbuf(&self.dev, CAP)?.ok_or("decoder video: immagine non restituita")?;
        ioctl_req(self.req.as_raw_fd(), ioc_of::<()>(b'|', 0, 0x81), std::ptr::null_mut()).map_err(ctx("richiesta"))?;
        let slot = slot as usize;
        self.slots[slot] = Slot { ts, reference: false, pending: true, queued: false };
        // riferimenti aggiornati: le immagini che non servono più tornano al decoder
        for gone in self.refs.mark(&sps, &slice, ts, poc) {
            if let Some(i) = self.slots.iter().position(|s| s.ts == gone && !s.queued) {
                self.slots[i].reference = false;
                self.release(i)?;
            }
        }
        self.slots[slot].reference = self.refs.pics.iter().any(|p| p.ts == ts);
        let poc = self.refs.pics.iter().find(|p| p.ts == ts).map_or(poc.0.min(poc.1), |p| p.top.min(p.bottom));
        self.ready.push(Ready { slot, group: self.group, poc, bad: flags & BUF_FLAG_ERROR != 0 });
        Ok(())
    }

    /// Rimette la memoria al decoder se non serve più.
    fn release(&mut self, i: usize) -> Result<(), String> {
        let s = &mut self.slots[i];
        if !s.reference && !s.pending && !s.queued {
            s.queued = true;
            let np = self.cap.as_ref().unwrap().bufs[i].len();
            qbuf(&self.dev, CAP, i as u32, 0, np, 0, -1, 0)?;
        }
        Ok(())
    }

    /// Prossima immagine da mostrare (nell'ordine giusto anche con le immagini B).
    fn next_ready(&mut self) -> Option<Ready> {
        if self.ready.is_empty() {
            return None;
        }
        let oldest = self.ready.iter().map(|r| r.group).min().unwrap();
        if self.ready.len() <= self.window && self.ready.iter().all(|r| r.group == oldest) {
            return None; // potrebbe ancora arrivare un'immagine che va prima
        }
        let i = (0..self.ready.len()).filter(|&i| self.ready[i].group == oldest).min_by_key(|&i| self.ready[i].poc)?;
        Some(self.ready.remove(i))
    }

    fn receive(&mut self, latest: bool) -> Result<Option<Frame>, String> {
        let mut got = self.next_ready();
        while latest && got.is_some() {
            let Some(next) = self.next_ready() else { break };
            let old = got.replace(next).unwrap();
            self.slots[old.slot].pending = false;
            self.release(old.slot)?;
        }
        let Some(r) = got else { return Ok(None) };
        let frame = if r.bad { None } else { Some(to_frame(self.cap.as_ref().unwrap(), r.slot, &mut self.scratch)) };
        self.slots[r.slot].pending = false;
        self.release(r.slot)?;
        Ok(frame)
    }
}

impl Drop for Stateless {
    fn drop(&mut self) {
        let _ = &self.media; // resta aperto quanto la richiesta
        for t in [OUT, CAP] {
            let mut t = t as i32;
            let _ = ioctl(&self.dev, 1, 19, &mut t);
        }
    }
}

fn reqbufs(dev: &File, typ: u32, count: u32) -> Result<u32, String> {
    let mut r = ReqBufs { count, typ, memory: MMAP, ..Default::default() };
    ioctl(dev, 3, 8, &mut r).map_err(ctx("memorie"))?;
    Ok(r.count)
}

fn map_buf(dev: &File, typ: u32, index: u32) -> Result<Vec<Map>, String> {
    let mut planes = [Plane::default(); 8];
    let mut b = Stateful::buffer(typ, index, &mut planes);
    ioctl(dev, 3, 9, &mut b).map_err(ctx("memoria"))?;
    planes[..b.length as usize].iter().map(|p| Map::new(dev, p.m as u32 as usize, p.length as usize).map_err(ctx("mappatura"))).collect()
}

#[allow(clippy::too_many_arguments)]
fn qbuf(dev: &File, typ: u32, index: u32, used: u32, nplanes: usize, flags: u32, request_fd: i32, sec: u64) -> Result<(), String> {
    let mut planes = [Plane::default(); 8];
    planes[0].bytesused = used;
    let mut b = Stateful::buffer(typ, index, &mut planes);
    b.length = nplanes as u32;
    b.flags = flags;
    b.request_fd = request_fd;
    b.timestamp = [(sec as i64), 0];
    ioctl(dev, 3, 15, &mut b).map_err(ctx("invio"))
}

/// Memoria restituita: indice, etichetta in ns, flag. `None` = nessuna pronta.
fn dqbuf(dev: &File, typ: u32) -> Result<Option<(u32, u64, u32)>, String> {
    let mut planes = [Plane::default(); 8];
    let mut b = Stateful::buffer(typ, 0, &mut planes);
    for _ in 0..100 {
        match ioctl(dev, 3, 17, &mut b) {
            Ok(()) => return Ok(Some((b.index, (b.timestamp[0] as u64) * 1_000_000_000 + b.timestamp[1] as u64 * 1000, b.flags))),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(1)),
            Err(e) => return Err(ctx("ricezione")(e)),
        }
    }
    Ok(None)
}

/// Da piastrelle 64×32 (ordine «a Z» dell'MFC v5) a righe normali.
fn detile(src: &[u8], dst: &mut [u8], stride: usize, buf_h: usize, rows: usize) {
    const TW: usize = 64;
    const TH: usize = 32;
    let (wt, ht) = (stride.div_ceil(TW).next_multiple_of(2), buf_h.div_ceil(TH));
    for ty in 0..rows.div_ceil(TH) {
        for tx in 0..stride.div_ceil(TW) {
            let mut n = tx + (ty & !1) * wt;
            if ty & 1 == 1 {
                n += (tx & !3) + 2;
            } else if ht & 1 == 0 || ty != ht - 1 {
                n += (tx + 2) & !3;
            }
            let Some(tile) = src.get(n * TW * TH..(n + 1) * TW * TH) else { continue };
            let len = TW.min(stride - tx * TW);
            for r in 0..TH.min(rows - ty * TH) {
                let d = (ty * TH + r) * stride + tx * TW;
                if let Some(d) = dst.get_mut(d..d + len) {
                    d.copy_from_slice(&tile[r * TW..][..len]);
                }
            }
        }
    }
}

/// Una riga da YUV (BT.601, gamma ridotta 16–235) a RGBA, con numeri interi.
pub(crate) fn yuv_row(y: &[u8], uv: &[u8], out: &mut [u8]) {
    for ((y, c), o) in y.chunks(2).zip(uv.chunks_exact(2)).zip(out.chunks_mut(8)) {
        let (u, v) = (c[0] as i32 - 128, c[1] as i32 - 128);
        let (r, g, b) = (102 * v + 32, -25 * u - 52 * v + 32, 129 * u + 32);
        for (y, o) in y.iter().zip(o.chunks_exact_mut(4)) {
            let l = 75 * (*y as i32 - 16);
            o[0] = ((l + r) >> 6).clamp(0, 255) as u8;
            o[1] = ((l + g) >> 6).clamp(0, 255) as u8;
            o[2] = ((l + b) >> 6).clamp(0, 255) as u8;
            o[3] = 255;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colori_yuv() {
        let mut o = [0u8; 8];
        yuv_row(&[235, 16], &[128, 128], &mut o); // bianco e nero
        assert!(o[..4].iter().all(|v| *v >= 254) && o[4..7].iter().all(|v| *v <= 1), "{o:?}");
        yuv_row(&[81, 81], &[90, 240], &mut o); // rosso
        assert!(o[0] > 250 && o[1] < 6 && o[2] < 6, "{o:?}");
    }

    #[test]
    fn dimensioni_strutture() {
        // valori di <linux/videodev2.h> (64 bit / 32 bit con time_t a 64 bit)
        let big = size_of::<usize>() == 8;
        assert_eq!(size_of::<Format>(), if big { 208 } else { 204 });
        assert_eq!(size_of::<Buffer>(), if big { 88 } else { 80 });
        assert_eq!(size_of::<Plane>(), if big { 64 } else { 60 });
        assert_eq!((size_of::<PixMp>(), size_of::<ReqBufs>(), size_of::<Selection>()), (192, 20, 64));
        assert_eq!((size_of::<Capability>(), size_of::<FmtDesc>()), (104, 64));
        // <linux/v4l2-controls.h>, uguali a 32 e 64 bit
        assert_eq!((size_of::<KSps>(), size_of::<KPps>(), size_of::<KScaling>()), (1048, 12, 480));
        assert_eq!((size_of::<KDpb>(), size_of::<KDecode>(), size_of::<ExtCtrl>()), (32, 560, 20));
        assert_eq!(size_of::<ExtCtrls>(), if big { 32 } else { 24 });
    }
}
