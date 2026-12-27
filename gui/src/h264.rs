//! Intestazioni H.264.
//!
//! - Video dal vivo senza ritardo: se l'SPS non dice quante immagini possono arrivare fuori
//!   ordine, il decoder deve supporre il massimo permesso dal livello: con «5.1» a 640×360 ne
//!   trattiene 16, un secondo a 15 fps. Le telecamere però non riordinano (niente immagini B):
//!   basta dichiararlo.
//! - Decoder «stateless» (VPU Hantro dei Rockchip, Allwinner, i.MX8…): il kernel vuole
//!   dal programma SPS, PPS, i campi dell'intestazione della fetta, l'ordine delle immagini (POC)
//!   e l'elenco delle immagini di riferimento. Qui si leggono e si tengono aggiornati
//!   (H.264 capitoli 7.3, 8.2.1 e 8.2.5; solo immagini intere, non a campi).

struct Bits<'a> { data: &'a [u8], pos: usize }

impl Bits<'_> {
    fn se(&mut self) -> Option<i32> {
        let k = self.ue()? as i64;
        Some(if k % 2 == 1 { (k + 1) / 2 } else { -(k / 2) } as i32)
    }
    /// Ci sono ancora dati prima del bit di chiusura dell'RBSP?
    fn more_data(&self) -> bool {
        let Some(last) = self.data.iter().rposition(|&b| b != 0) else { return false };
        let stop = last * 8 + 7 - self.data[last].trailing_zeros() as usize;
        self.pos < stop
    }
    fn bit(&mut self) -> Option<u32> {
        let b = *self.data.get(self.pos / 8)? >> (7 - self.pos % 8) & 1;
        self.pos += 1;
        Some(b as u32)
    }
    fn u(&mut self, n: u32) -> Option<u32> {
        (0..n).try_fold(0u32, |v, _| Some(v << 1 | self.bit()?))
    }
    fn ue(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while self.bit()? == 0 {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        Some(((1u64 << zeros) - 1 + self.u(zeros)? as u64) as u32)
    }
}

fn put_ue(out: &mut Vec<bool>, v: u32) {
    let len = (v + 1).ilog2();
    out.extend((0..len).map(|_| false));
    out.extend((0..=len).rev().map(|i| (v + 1) >> i & 1 == 1));
}

/// Toglie i byte 03 di protezione.
fn unescape(nal: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = vec![];
    let mut zeros = 0;
    for &b in nal {
        if zeros >= 2 && b == 3 {
            zeros = 0;
            continue;
        }
        zeros = if b == 0 { zeros + 1 } else { 0 };
        out.push(b);
    }
    out
}

fn escape(raw: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = vec![];
    let mut zeros = 0;
    for &b in raw {
        if zeros >= 2 && b <= 3 {
            out.push(3);
            zeros = 0;
        }
        zeros = if b == 0 { zeros + 1 } else { 0 };
        out.push(b);
    }
    out
}

/// Riscrive un SPS (senza codice d'inizio) dichiarando che le immagini arrivano già in ordine.
/// `None` se lo dichiara già o se contiene parti non gestite: si usa allora l'originale.
fn sps_in_order(nal: &[u8]) -> Option<Vec<u8>> {
    let raw = unescape(nal);
    let mut b = Bits { data: &raw, pos: 8 };
    let profile = b.u(8)?;
    b.u(16)?;
    b.ue()?;
    if [100, 110, 122, 244, 44, 83, 86, 118, 128].contains(&profile) {
        if b.ue()? == 3 {
            b.u(1)?;
        }
        (b.ue()?, b.ue()?, b.u(1)?);
        if b.u(1)? == 1 {
            return None; // matrici di scala: mai viste nelle telecamere
        }
    }
    b.ue()?;
    match b.ue()? {
        0 => { b.ue()?; }
        1 => {
            (b.u(1)?, b.ue()?, b.ue()?);
            for _ in 0..b.ue()?.min(255) {
                b.ue()?;
            }
        }
        _ => {}
    }
    let refs = b.ue()?;
    (b.u(1)?, b.ue()?, b.ue()?);
    if b.u(1)? == 0 {
        b.u(1)?;
    }
    b.u(1)?;
    if b.u(1)? == 1 {
        (b.ue()?, b.ue()?, b.ue()?, b.ue()?);
    }
    let vui_at = b.pos;
    let vui = b.u(1)? == 1;
    if vui {
        if b.u(1)? == 1 && b.u(8)? == 255 {
            b.u(32)?;
        }
        if b.u(1)? == 1 {
            b.u(1)?;
        }
        if b.u(1)? == 1 {
            b.u(4)?;
            if b.u(1)? == 1 {
                b.u(24)?;
            }
        }
        if b.u(1)? == 1 {
            (b.ue()?, b.ue()?);
        }
        if b.u(1)? == 1 {
            (b.u(32)?, b.u(32)?, b.u(1)?);
        }
        let mut hrd = false;
        for _ in 0..2 {
            if b.u(1)? == 1 {
                hrd = true;
                let n = b.ue()?.min(31);
                b.u(8)?;
                for _ in 0..=n {
                    (b.ue()?, b.ue()?, b.u(1)?);
                }
                b.u(20)?;
            }
        }
        if hrd {
            b.u(1)?;
        }
        b.u(1)?;
        if b.u(1)? == 1 {
            return None;
        }
    }
    let keep = if vui { b.pos - 1 } else { vui_at };
    let mut out: Vec<bool> = (0..keep).map(|i| raw[i / 8] >> (7 - i % 8) & 1 == 1).collect();
    if !vui {
        out.push(true); // VUI presente, con tutte le parti facoltative assenti:
        out.extend([false; 8]); // proporzioni, overscan, segnale, crominanza, tempi, 2 HRD, struttura
    }
    out.extend([true, true]); // limiti presenti; vettori anche fuori dall'immagine
    for v in [0, 0, 15, 15, 0, refs.max(1)] {
        put_ue(&mut out, v); // …, 0 immagini riordinate, memoria pari ai riferimenti
    }
    out.push(true);
    out.resize(out.len().next_multiple_of(8), false);
    let bytes: Vec<u8> = out.chunks(8).map(|c| c.iter().fold(0, |v, b| v << 1 | *b as u8)).collect();
    Some(escape(&bytes))
}

/// Unità NAL di un blocco Annex B.
fn nals(data: &[u8]) -> Vec<&[u8]> {
    let starts: Vec<usize> = (0..data.len().saturating_sub(3)).filter(|&i| data[i..i + 3] == [0, 0, 1]).map(|i| i + 3).collect();
    starts.iter().enumerate().map(|(k, &s)| {
        let mut n = &data[s..starts.get(k + 1).map_or(data.len(), |e| e - 3)];
        while let [rest @ .., 0] = n {
            n = rest;
        }
        n
    }).collect()
}

/// Intestazione (SPS + PPS, Annex B) per una decodifica senza attese; `None` = va bene l'originale.
pub fn low_delay(header: &[u8]) -> Option<Vec<u8>> {
    let mut out = vec![];
    let mut changed = false;
    for n in nals(header) {
        out.extend([0, 0, 0, 1]);
        match (n.first()? & 31 == 7).then(|| sps_in_order(n)).flatten() {
            Some(s) => {
                changed = true;
                out.extend(s);
            }
            None => out.extend(n),
        }
    }
    changed.then_some(out)
}

/// L'immagine contiene parti B, cioè può arrivare fuori ordine?
pub fn has_b(frame: &[u8]) -> bool {
    // basta l'inizio della prima fetta: niente ricerca su tutto il fotogramma
    let mut i = 0;
    while i + 4 < frame.len() {
        if frame[i..i + 3] != [0, 0, 1] {
            i += 1;
            continue;
        }
        let nal = &frame[i + 3..];
        if [1, 2, 5].contains(&(nal[0] & 31)) {
            let raw = unescape(&nal[1..nal.len().min(16)]);
            let mut b = Bits { data: &raw, pos: 0 };
            return b.ue().and_then(|_| b.ue()).is_some_and(|t| t % 5 == 1);
        }
        i += 3;
    }
    false
}

// ------------------------------------------------------------------ decoder stateless

/// Elenchi delle matrici di scala nell'ordine di scansione a zig-zag (tabelle 7-3 e 7-4).
const DEF_4_INTRA: [u8; 16] = [6, 13, 13, 20, 20, 20, 28, 28, 28, 28, 32, 32, 32, 37, 37, 42];
const DEF_4_INTER: [u8; 16] = [10, 14, 14, 20, 20, 20, 24, 24, 24, 24, 27, 27, 27, 30, 30, 34];
const DEF_8_INTRA: [u8; 64] = [
    6, 10, 10, 13, 11, 13, 16, 16, 16, 16, 18, 18, 18, 18, 18, 23, 23, 23, 23, 23, 23, 25, 25, 25, 25, 25, 25, 25, 27, 27, 27, 27,
    27, 27, 27, 27, 29, 29, 29, 29, 29, 29, 29, 31, 31, 31, 31, 31, 31, 33, 33, 33, 33, 33, 36, 36, 36, 36, 38, 38, 38, 40, 40, 42,
];
const DEF_8_INTER: [u8; 64] = [
    9, 13, 13, 15, 13, 15, 17, 17, 17, 17, 19, 19, 19, 19, 19, 21, 21, 21, 21, 21, 21, 22, 22, 22, 22, 22, 22, 22, 24, 24, 24, 24,
    24, 24, 24, 24, 25, 25, 25, 25, 25, 25, 25, 27, 27, 27, 27, 27, 27, 28, 28, 28, 28, 28, 30, 30, 30, 30, 32, 32, 32, 33, 33, 35,
];
/// Posizione (riga per riga) dell'elemento n-esimo della scansione a zig-zag.
const ZIGZAG_4: [usize; 16] = [0, 1, 4, 8, 5, 2, 3, 6, 9, 12, 13, 10, 7, 11, 14, 15];
const ZIGZAG_8: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28,
    35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

/// Un elenco di scala come compare nel flusso.
#[derive(Clone, Debug, PartialEq)]
enum List { Absent, Default, Coded(Vec<u8>) }

fn scaling_list(b: &mut Bits, size: usize) -> Option<List> {
    if b.u(1)? == 0 {
        return Some(List::Absent);
    }
    let (mut last, mut next, mut out) = (8i32, 8i32, Vec::with_capacity(size));
    for j in 0..size {
        if next != 0 {
            next = (last + b.se()? + 256).rem_euclid(256);
            if j == 0 && next == 0 {
                return Some(List::Default);
            }
        }
        let v = if next == 0 { last } else { next };
        out.push(v as u8);
        last = v;
    }
    Some(List::Coded(out))
}

/// Matrici di scala per il kernel: righe normali (non zig-zag), 4×4 Y/Cb/Cr intra poi inter,
/// 8×8 Y intra, Y inter, Cb intra, Cb inter, Cr intra, Cr inter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scaling { pub l4: [[u8; 16]; 6], pub l8: [[u8; 64]; 6] }

/// Risolve gli elenchi (regole di ripiego A per l'SPS, B per il PPS) e li riordina per righe.
fn resolve(lists: &[List], base: Option<&Scaling>) -> Scaling {
    let mut zz4 = [[16u8; 16]; 6];
    let mut zz8 = [[16u8; 64]; 6];
    for i in 0..12 {
        let l = lists.get(i).unwrap_or(&List::Absent);
        if i < 6 {
            zz4[i] = match l {
                List::Coded(v) => v[..16].try_into().unwrap(),
                List::Default => if i < 3 { DEF_4_INTRA } else { DEF_4_INTER },
                List::Absent if i != 0 && i != 3 => zz4[i - 1],
                List::Absent => match base {
                    Some(b) => std::array::from_fn(|k| b.l4[i][ZIGZAG_4[k]]),
                    None => if i == 0 { DEF_4_INTRA } else { DEF_4_INTER },
                },
            };
        } else {
            let k = i - 6;
            zz8[k] = match l {
                List::Coded(v) => v[..64].try_into().unwrap(),
                List::Default => if k % 2 == 0 { DEF_8_INTRA } else { DEF_8_INTER },
                List::Absent if k >= 2 => zz8[k - 2],
                List::Absent => match base {
                    Some(b) => std::array::from_fn(|n| b.l8[k][ZIGZAG_8[n]]),
                    None => if k == 0 { DEF_8_INTRA } else { DEF_8_INTER },
                },
            };
        }
    }
    let mut s = Scaling { l4: [[0; 16]; 6], l8: [[0; 64]; 6] };
    for i in 0..6 {
        for n in 0..16 {
            s.l4[i][ZIGZAG_4[n]] = zz4[i][n];
        }
        for n in 0..64 {
            s.l8[i][ZIGZAG_8[n]] = zz8[i][n];
        }
    }
    s
}

/// Sequence parameter set (7.3.2.1.1), senza VUI.
#[derive(Clone, Debug, PartialEq)]
pub struct Sps {
    pub id: u32,
    pub profile_idc: u32,
    pub constraint_flags: u32,
    pub level_idc: u32,
    pub chroma_format_idc: u32,
    pub separate_colour_plane: bool,
    pub bit_depth_luma_minus8: u32,
    pub bit_depth_chroma_minus8: u32,
    pub qpprime_y_zero_transform_bypass: bool,
    pub log2_max_frame_num_minus4: u32,
    pub poc_type: u32,
    pub log2_max_poc_lsb_minus4: u32,
    pub delta_pic_order_always_zero: bool,
    pub offset_for_non_ref_pic: i32,
    pub offset_for_top_to_bottom_field: i32,
    pub offset_for_ref_frame: Vec<i32>,
    pub max_num_ref_frames: u32,
    pub gaps_in_frame_num_allowed: bool,
    pub width_mbs_minus1: u32,
    pub height_map_units_minus1: u32,
    pub frame_mbs_only: bool,
    pub mb_adaptive_frame_field: bool,
    pub direct_8x8_inference: bool,
    /// Ritaglio in punti: sinistra, destra, alto, basso
    pub crop: [u32; 4],
    /// Matrici dell'SPS (`None` = piatte)
    pub scaling: Option<Scaling>,
    /// Immagini che possono arrivare prima di una da mostrare (VUI, max_num_reorder_frames)
    pub max_num_reorder: Option<u32>,
}

impl Sps {
    pub fn parse(nal: &[u8]) -> Option<Sps> {
        let raw = unescape(nal);
        let mut b = Bits { data: &raw, pos: 8 };
        let profile_idc = b.u(8)?;
        let c = b.u(8)?;
        let constraint_flags = (0..6).fold(0, |f, i| f | (c >> (7 - i) & 1) << i); // bit 0 = constraint_set0
        let level_idc = b.u(8)?;
        let id = b.ue()?;
        let (mut chroma_format_idc, mut separate_colour_plane, mut bd_l, mut bd_c, mut bypass, mut scaling) = (1, false, 0, 0, false, None);
        if [100, 110, 122, 244, 44, 83, 86, 118, 128, 138, 139, 134, 135].contains(&profile_idc) {
            chroma_format_idc = b.ue()?;
            if chroma_format_idc == 3 {
                separate_colour_plane = b.u(1)? == 1;
            }
            (bd_l, bd_c, bypass) = (b.ue()?, b.ue()?, b.u(1)? == 1);
            if b.u(1)? == 1 {
                let n = if chroma_format_idc == 3 { 12 } else { 8 };
                let lists = (0..n).map(|i| scaling_list(&mut b, if i < 6 { 16 } else { 64 })).collect::<Option<Vec<_>>>()?;
                scaling = Some(resolve(&lists, None));
            }
        }
        let log2_max_frame_num_minus4 = b.ue()?;
        let poc_type = b.ue()?;
        let (mut lsb, mut always_zero, mut non_ref, mut t2b, mut cycle) = (0, false, 0, 0, vec![]);
        match poc_type {
            0 => lsb = b.ue()?,
            1 => {
                always_zero = b.u(1)? == 1;
                (non_ref, t2b) = (b.se()?, b.se()?);
                let n = b.ue()?;
                if n > 255 {
                    return None;
                }
                cycle = (0..n).map(|_| b.se()).collect::<Option<_>>()?;
            }
            2 => {}
            _ => return None,
        }
        let max_num_ref_frames = b.ue()?;
        let gaps = b.u(1)? == 1;
        let (w, h) = (b.ue()?, b.ue()?);
        let frame_mbs_only = b.u(1)? == 1;
        let mbaff = !frame_mbs_only && b.u(1)? == 1;
        let direct_8x8 = b.u(1)? == 1;
        let mut crop = [0; 4];
        if b.u(1)? == 1 {
            let c = [b.ue()?, b.ue()?, b.ue()?, b.ue()?];
            let ux = if chroma_format_idc == 1 || chroma_format_idc == 2 { 2 } else { 1 };
            let uy = (if chroma_format_idc == 1 { 2 } else { 1 }) * (2 - frame_mbs_only as u32);
            crop = [c[0] * ux, c[1] * ux, c[2] * uy, c[3] * uy];
        }
        let max_num_reorder = if b.u(1)? == 1 { vui_reorder(&mut b) } else { None };
        Some(Sps {
            max_num_reorder, id, profile_idc, constraint_flags, level_idc, chroma_format_idc, separate_colour_plane,
            bit_depth_luma_minus8: bd_l, bit_depth_chroma_minus8: bd_c, qpprime_y_zero_transform_bypass: bypass,
            log2_max_frame_num_minus4, poc_type, log2_max_poc_lsb_minus4: lsb, delta_pic_order_always_zero: always_zero,
            offset_for_non_ref_pic: non_ref, offset_for_top_to_bottom_field: t2b, offset_for_ref_frame: cycle,
            max_num_ref_frames, gaps_in_frame_num_allowed: gaps, width_mbs_minus1: w, height_map_units_minus1: h,
            frame_mbs_only, mb_adaptive_frame_field: mbaff, direct_8x8_inference: direct_8x8, crop, scaling,
        })
    }
    /// Dimensioni codificate (multipli di 16)
    pub fn coded_size(&self) -> (u32, u32) {
        ((self.width_mbs_minus1 + 1) * 16, (self.height_map_units_minus1 + 1) * 16 * (2 - self.frame_mbs_only as u32))
    }
    fn chroma_array_type(&self) -> u32 {
        if self.separate_colour_plane { 0 } else { self.chroma_format_idc }
    }
}

/// max_num_reorder_frames dalla VUI (E.1.1), se c'è.
fn vui_reorder(b: &mut Bits) -> Option<u32> {
    if b.u(1)? == 1 && b.u(8)? == 255 {
        b.u(32)?;
    }
    if b.u(1)? == 1 {
        b.u(1)?;
    }
    if b.u(1)? == 1 {
        b.u(4)?;
        if b.u(1)? == 1 {
            b.u(24)?;
        }
    }
    if b.u(1)? == 1 {
        (b.ue()?, b.ue()?);
    }
    if b.u(1)? == 1 {
        (b.u(32)?, b.u(32)?, b.u(1)?);
    }
    let mut hrd = false;
    for _ in 0..2 {
        if b.u(1)? == 1 {
            hrd = true;
            let n = b.ue()?.min(31);
            b.u(8)?;
            for _ in 0..=n {
                (b.ue()?, b.ue()?, b.u(1)?);
            }
            b.u(20)?;
        }
    }
    if hrd {
        b.u(1)?;
    }
    b.u(1)?;
    if b.u(1)? == 0 {
        return None;
    }
    (b.u(1)?, b.ue()?, b.ue()?, b.ue()?, b.ue()?);
    b.ue()
}

/// Picture parameter set (7.3.2.2).
#[derive(Clone, Debug, PartialEq)]
pub struct Pps {
    pub id: u32,
    pub sps_id: u32,
    pub entropy_coding_mode: bool,
    pub bottom_field_pic_order_in_frame_present: bool,
    pub num_ref_idx_l0_default_minus1: u32,
    pub num_ref_idx_l1_default_minus1: u32,
    pub weighted_pred: bool,
    pub weighted_bipred_idc: u32,
    pub pic_init_qp_minus26: i32,
    pub pic_init_qs_minus26: i32,
    pub chroma_qp_index_offset: i32,
    pub second_chroma_qp_index_offset: i32,
    pub deblocking_filter_control_present: bool,
    pub constrained_intra_pred: bool,
    pub redundant_pic_cnt_present: bool,
    pub transform_8x8_mode: bool,
    lists: Option<Vec<List>>,
}

impl Pps {
    /// Serve l'SPS a cui si riferisce (per il numero di matrici 8×8).
    pub fn parse(nal: &[u8], sps_of: impl Fn(u32) -> Option<u32>) -> Option<Pps> {
        let raw = unescape(nal);
        let mut b = Bits { data: &raw, pos: 8 };
        let (id, sps_id) = (b.ue()?, b.ue()?);
        let (entropy, bottom) = (b.u(1)? == 1, b.u(1)? == 1);
        if b.ue()? != 0 {
            return None; // gruppi di fette (FMO): solo profilo baseline esteso, mai visti
        }
        let (l0, l1) = (b.ue()?, b.ue()?);
        let (wp, wb) = (b.u(1)? == 1, b.u(2)?);
        let (qp, qs, cq) = (b.se()?, b.se()?, b.se()?);
        let (dbk, cip, rpc) = (b.u(1)? == 1, b.u(1)? == 1, b.u(1)? == 1);
        let (mut t8, mut lists, mut cq2) = (false, None, cq);
        if b.more_data() {
            t8 = b.u(1)? == 1;
            if b.u(1)? == 1 {
                let n = 6 + if sps_of(sps_id)? == 3 { 6 } else { 2 } * t8 as usize;
                lists = Some((0..n).map(|i| scaling_list(&mut b, if i < 6 { 16 } else { 64 })).collect::<Option<Vec<_>>>()?);
            }
            cq2 = b.se()?;
        }
        Some(Pps {
            id, sps_id, entropy_coding_mode: entropy, bottom_field_pic_order_in_frame_present: bottom,
            num_ref_idx_l0_default_minus1: l0, num_ref_idx_l1_default_minus1: l1, weighted_pred: wp, weighted_bipred_idc: wb,
            pic_init_qp_minus26: qp, pic_init_qs_minus26: qs, chroma_qp_index_offset: cq, second_chroma_qp_index_offset: cq2,
            deblocking_filter_control_present: dbk, constrained_intra_pred: cip, redundant_pic_cnt_present: rpc,
            transform_8x8_mode: t8, lists,
        })
    }
    /// Matrici da usare con questo PPS; `None` = piatte (nessuna matrice nell'SPS né nel PPS).
    pub fn scaling(&self, sps: &Sps) -> Option<Scaling> {
        match &self.lists {
            // senza matrici nell'SPS le mancanti seguono la regola A (predefinite), non le piatte
            Some(l) => Some(resolve(l, sps.scaling.as_ref())),
            None => sps.scaling,
        }
    }
}


/// Operazione sui riferimenti (memory_management_control_operation) con i suoi argomenti.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mmco { pub op: u32, pub a: u32, pub b: u32 }

/// Campi dell'intestazione della prima fetta di un'immagine (7.3.3).
#[derive(Clone, Debug, PartialEq)]
pub struct Slice {
    pub nal_ref_idc: u32,
    pub idr: bool,
    pub slice_type: u32,
    pub pps_id: u32,
    pub frame_num: u32,
    pub field_pic: bool,
    pub bottom_field: bool,
    pub idr_pic_id: u32,
    pub poc_lsb: u32,
    pub delta_poc_bottom: i32,
    pub delta_poc: [i32; 2],
    /// Bit occupati dai campi del POC e da dec_ref_pic_marking(), voluti dal kernel
    pub poc_bits: u32,
    pub marking_bits: u32,
    pub long_term_reference: bool,
    pub adaptive_marking: bool,
    pub mmco: Vec<Mmco>,
}

impl Slice {
    pub fn parse(nal: &[u8], sps_by_pps: impl Fn(u32) -> Option<(Sps, Pps)>) -> Option<Slice> {
        let raw = unescape(&nal[..nal.len().min(512)]); // l'intestazione sta all'inizio
        let mut b = Bits { data: &raw, pos: 8 };
        let (nal_ref_idc, idr) = ((nal[0] >> 5 & 3) as u32, nal[0] & 31 == 5);
        b.ue()?; // first_mb_in_slice
        let slice_type = b.ue()? % 5;
        let pps_id = b.ue()?;
        let (sps, pps) = sps_by_pps(pps_id)?;
        if sps.separate_colour_plane {
            b.u(2)?;
        }
        let frame_num = b.u(sps.log2_max_frame_num_minus4 + 4)?;
        let (mut field_pic, mut bottom_field) = (false, false);
        if !sps.frame_mbs_only {
            field_pic = b.u(1)? == 1;
            if field_pic {
                bottom_field = b.u(1)? == 1;
            }
        }
        let idr_pic_id = if idr { b.ue()? } else { 0 };
        let poc_at = b.pos;
        let (mut poc_lsb, mut delta_poc_bottom, mut delta_poc) = (0, 0, [0; 2]);
        if sps.poc_type == 0 {
            poc_lsb = b.u(sps.log2_max_poc_lsb_minus4 + 4)?;
            if pps.bottom_field_pic_order_in_frame_present && !field_pic {
                delta_poc_bottom = b.se()?;
            }
        }
        if sps.poc_type == 1 && !sps.delta_pic_order_always_zero {
            delta_poc[0] = b.se()?;
            if pps.bottom_field_pic_order_in_frame_present && !field_pic {
                delta_poc[1] = b.se()?;
            }
        }
        let poc_bits = (b.pos - poc_at) as u32;
        if pps.redundant_pic_cnt_present {
            b.ue()?;
        }
        if slice_type == 1 {
            b.u(1)?; // direct_spatial_mv_pred
        }
        let (mut l0, mut l1) = (pps.num_ref_idx_l0_default_minus1, pps.num_ref_idx_l1_default_minus1);
        if [0, 1, 3].contains(&slice_type) && b.u(1)? == 1 {
            l0 = b.ue()?;
            if slice_type == 1 {
                l1 = b.ue()?;
            }
        }
        // ref_pic_list_modification()
        if slice_type != 2 && slice_type != 4 {
            for _ in 0..if slice_type == 1 { 2 } else { 1 } {
                if b.u(1)? == 1 {
                    loop {
                        let idc = b.ue()?;
                        if idc == 3 {
                            break;
                        }
                        if idc > 5 {
                            return None;
                        }
                        b.ue()?;
                    }
                }
            }
        }
        // pred_weight_table()
        if (pps.weighted_pred && (slice_type == 0 || slice_type == 3)) || (pps.weighted_bipred_idc == 1 && slice_type == 1) {
            b.ue()?;
            let chroma = sps.chroma_array_type() != 0;
            if chroma {
                b.ue()?;
            }
            for n in [l0, l1].iter().take(if slice_type == 1 { 2 } else { 1 }) {
                for _ in 0..=*n {
                    if b.u(1)? == 1 {
                        (b.se()?, b.se()?);
                    }
                    if chroma && b.u(1)? == 1 {
                        (b.se()?, b.se()?, b.se()?, b.se()?);
                    }
                }
            }
        }
        // dec_ref_pic_marking()
        let mark_at = b.pos;
        let (mut long_term_reference, mut adaptive_marking, mut mmco) = (false, false, vec![]);
        if nal_ref_idc != 0 {
            if idr {
                b.u(1)?; // no_output_of_prior_pics
                long_term_reference = b.u(1)? == 1;
            } else {
                adaptive_marking = b.u(1)? == 1;
                if adaptive_marking {
                    loop {
                        let op = b.ue()?;
                        if op == 0 {
                            break;
                        }
                        if op > 6 || mmco.len() > 64 {
                            return None;
                        }
                        let a = if [1, 2, 3, 4, 6].contains(&op) { b.ue()? } else { 0 };
                        let c = if op == 3 { b.ue()? } else { 0 };
                        mmco.push(Mmco { op, a, b: c });
                    }
                }
            }
        }
        let marking_bits = (b.pos - mark_at) as u32;
        Some(Slice {
            nal_ref_idc, idr, slice_type, pps_id, frame_num, field_pic, bottom_field, idr_pic_id, poc_lsb,
            delta_poc_bottom, delta_poc, poc_bits, marking_bits, long_term_reference, adaptive_marking, mmco,
        })
    }
}

/// Immagine di riferimento tenuta dal decoder.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RefPic {
    /// Etichetta della memoria d'uscita che la contiene
    pub ts: u64,
    pub frame_num: u32,
    /// LongTermFrameIdx per i riferimenti a lungo termine
    pub long_term: Option<u32>,
    pub top: i32,
    pub bottom: i32,
}

/// Ordine delle immagini (8.2.1) e marcatura dei riferimenti (8.2.5), per immagini intere.
#[derive(Default)]
pub struct Refs {
    pub pics: Vec<RefPic>,
    prev_msb: i32,
    prev_lsb: i32,
    prev_frame_num: u32,
    prev_frame_num_offset: i64,
    /// L'immagine precedente (qualsiasi) aveva l'operazione 5
    prev_mmco5: bool,
    /// …e la precedente di riferimento (per il POC di tipo 0)
    prev_ref_mmco5: bool,
    prev_top_after_mmco5: i32,
    max_long_term: Option<u32>,
}

impl Refs {
    /// POC (alto, basso) dell'immagine che sta per essere decodificata.
    pub fn poc(&self, sps: &Sps, s: &Slice) -> (i32, i32) {
        let max_frame_num = 1i64 << (sps.log2_max_frame_num_minus4 + 4);
        let (prev_fn, prev_off) = if self.prev_mmco5 { (0, 0) } else { (self.prev_frame_num, self.prev_frame_num_offset) };
        let frame_num_offset = if s.idr { 0 } else if prev_fn > s.frame_num { prev_off + max_frame_num } else { prev_off };
        match sps.poc_type {
            0 => {
                let (pm, pl) = if s.idr { (0, 0) } else if self.prev_ref_mmco5 { (0, self.prev_top_after_mmco5) } else { (self.prev_msb, self.prev_lsb) };
                let max = 1i32 << (sps.log2_max_poc_lsb_minus4 + 4);
                let lsb = s.poc_lsb as i32;
                let msb = if lsb < pl && pl - lsb >= max / 2 { pm + max } else if lsb > pl && lsb - pl > max / 2 { pm - max } else { pm };
                let top = msb + lsb;
                (top, top + s.delta_poc_bottom)
            }
            1 => {
                let n = sps.offset_for_ref_frame.len() as i64;
                let mut abs = if n != 0 { frame_num_offset + s.frame_num as i64 } else { 0 };
                if s.nal_ref_idc == 0 && abs > 0 {
                    abs -= 1;
                }
                let mut expected = 0i64;
                if abs > 0 {
                    let per_cycle: i64 = sps.offset_for_ref_frame.iter().map(|&v| v as i64).sum();
                    let (cycles, in_cycle) = ((abs - 1) / n, (abs - 1) % n);
                    expected = cycles * per_cycle + sps.offset_for_ref_frame[..=in_cycle as usize].iter().map(|&v| v as i64).sum::<i64>();
                }
                if s.nal_ref_idc == 0 {
                    expected += sps.offset_for_non_ref_pic as i64;
                }
                let top = expected + s.delta_poc[0] as i64;
                (top as i32, (top + sps.offset_for_top_to_bottom_field as i64 + s.delta_poc[1] as i64) as i32)
            }
            _ => {
                let t = if s.idr { 0 } else if s.nal_ref_idc == 0 { 2 * (frame_num_offset + s.frame_num as i64) - 1 } else { 2 * (frame_num_offset + s.frame_num as i64) };
                (t as i32, t as i32)
            }
        }
    }

    /// Dopo la decodifica: aggiorna i riferimenti con l'immagine appena fatta (etichetta `ts`).
    /// Restituisce le etichette delle immagini che non servono più come riferimento.
    pub fn mark(&mut self, sps: &Sps, s: &Slice, ts: u64, poc: (i32, i32)) -> Vec<u64> {
        let max_frame_num = 1i64 << (sps.log2_max_frame_num_minus4 + 4);
        let (prev_fn, prev_off) = if self.prev_mmco5 { (0, 0) } else { (self.prev_frame_num, self.prev_frame_num_offset) };
        let frame_num_offset = if s.idr { 0 } else if prev_fn > s.frame_num { prev_off + max_frame_num } else { prev_off };
        let before: Vec<u64> = self.pics.iter().map(|p| p.ts).collect();
        let (mut top, mut bottom) = poc;
        let mut mmco5 = false;
        let mut cur_long = None;
        if s.nal_ref_idc != 0 {
            let wrap = |f: u32| if f > s.frame_num { f as i64 - max_frame_num } else { f as i64 };
            if s.idr {
                self.pics.clear();
                if s.long_term_reference {
                    (cur_long, self.max_long_term) = (Some(0), Some(0));
                } else {
                    self.max_long_term = None;
                }
            } else if s.adaptive_marking {
                let curr_pic_num = s.frame_num as i64;
                for m in &s.mmco {
                    match m.op {
                        1 => {
                            let x = curr_pic_num - (m.a as i64 + 1);
                            self.pics.retain(|p| p.long_term.is_some() || wrap(p.frame_num) != x);
                        }
                        2 => self.pics.retain(|p| p.long_term != Some(m.a)),
                        3 => {
                            let x = curr_pic_num - (m.a as i64 + 1);
                            self.pics.retain(|p| p.long_term != Some(m.b));
                            if let Some(p) = self.pics.iter_mut().find(|p| p.long_term.is_none() && wrap(p.frame_num) == x) {
                                p.long_term = Some(m.b);
                            }
                        }
                        4 => {
                            self.max_long_term = m.a.checked_sub(1);
                            let max = self.max_long_term;
                            self.pics.retain(|p| p.long_term.is_none_or(|i| max.is_some_and(|m| i <= m)));
                        }
                        5 => {
                            self.pics.clear();
                            self.max_long_term = None;
                            mmco5 = true;
                        }
                        6 => {
                            self.pics.retain(|p| p.long_term != Some(m.a));
                            cur_long = Some(m.a);
                        }
                        _ => {}
                    }
                }
            } else {
                // finestra scorrevole: tolto il riferimento a breve termine più vecchio
                let max = sps.max_num_ref_frames.max(1) as usize;
                while self.pics.len() >= max {
                    let Some(old) = self.pics.iter().enumerate().filter(|(_, p)| p.long_term.is_none()).min_by_key(|(_, p)| wrap(p.frame_num)).map(|(i, _)| i) else { break };
                    self.pics.remove(old);
                }
            }
            if mmco5 {
                let t = top.min(bottom);
                (top, bottom) = (top - t, bottom - t);
            }
            self.pics.push(RefPic { ts, frame_num: if mmco5 { 0 } else { s.frame_num }, long_term: cur_long, top, bottom });
            // stato per il POC dell'immagine di riferimento seguente
            self.prev_msb = top - s.poc_lsb as i32;
            self.prev_lsb = s.poc_lsb as i32;
            self.prev_top_after_mmco5 = top;
            self.prev_ref_mmco5 = mmco5;
        }
        self.prev_mmco5 = mmco5;
        self.prev_frame_num = s.frame_num;
        self.prev_frame_num_offset = frame_num_offset;
        before.into_iter().filter(|t| !self.pics.iter().any(|p| p.ts == *t)).collect()
    }
}

/// Unità NAL di un blocco Annex B (senza codice d'inizio).
pub fn nal_units(data: &[u8]) -> Vec<&[u8]> {
    nals(data).into_iter().filter(|n| !n.is_empty()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Intestazione vera di una Reolink RLC-840A, flusso secondario.
    const REOLINK: [u8; 33] = [0, 0, 0, 1, 0x67, 0x64, 0, 0x33, 0xac, 0x15, 0x14, 0xa0, 0xa0, 0x2f, 0xf9, 0x61, 0, 0, 4, 0xf6, 0, 0, 0x94, 0xd4, 2, 0, 0, 0, 1, 0x68, 0xee, 0x3c, 0xb0];

    #[test]
    fn sps_riscritto() {
        let out = low_delay(&REOLINK).unwrap();
        let (a, b) = (nals(&REOLINK), nals(&out));
        assert_eq!(b.len(), 2);
        assert_eq!(a[1], b[1]); // PPS intatto
        assert_eq!(a[0][..19], b[0][..19]);
        assert!(low_delay(&out).is_none(), "già a posto: non si tocca due volte");
    }

    #[test]
    fn protezione_e_numeri() {
        let raw = [0x67, 0, 0, 1, 0, 0, 0, 3, 5];
        assert_eq!(unescape(&escape(&raw)), raw);
        for v in [0, 1, 2, 7, 15, 300] {
            let mut bits = vec![];
            put_ue(&mut bits, v);
            bits.resize(bits.len().next_multiple_of(8), false);
            let bytes: Vec<u8> = bits.chunks(8).map(|c| c.iter().fold(0, |v, b| v << 1 | *b as u8)).collect();
            assert_eq!(Bits { data: &bytes, pos: 0 }.ue(), Some(v));
        }
        assert!(low_delay(&[0, 0, 1, 0x67, 0x64]).is_none());
    }

    #[test]
    fn sps_completo() {
        let n = nals(&REOLINK);
        let s = Sps::parse(n[0]).unwrap();
        assert_eq!((s.profile_idc, s.level_idc, s.chroma_format_idc, s.frame_mbs_only), (100, 51, 1, true));
        assert_eq!((s.coded_size(), s.crop), ((640, 368), [0, 0, 0, 8]));
        assert_eq!(s.max_num_reorder, None);
        // dopo la riscrittura per il video senza ritardo: 0 immagini da riordinare, il resto uguale
        let out = low_delay(&REOLINK).unwrap();
        let q = Sps::parse(nals(&out)[0]).unwrap();
        assert_eq!(q.max_num_reorder, Some(0));
        assert_eq!(Sps { max_num_reorder: None, ..q }, s);
        let p = Pps::parse(n[1], |_| Some(1)).unwrap();
        assert!(p.entropy_coding_mode && p.transform_8x8_mode && p.scaling(&s).is_none());
    }

    #[test]
    fn matrici_predefinite() {
        // PPS con le matrici dichiarate ma nessun elenco: valgono le predefinite (regola A)
        let all_default = resolve(&[], None);
        assert_eq!(all_default.l4[0][..4], [6, 13, 20, 28]); // prima riga di Default_4x4_Intra
        assert_eq!(all_default.l4[3][0], 10);
        assert_eq!(all_default.l8[1][..3], [9, 13, 15]);
        // ogni posizione della scansione compare una volta sola
        let mut z = ZIGZAG_8;
        z.sort();
        assert!(z.iter().enumerate().all(|(i, &v)| i == v));
    }

    #[test]
    fn tipo_di_immagine() {
        // first_mb 0 («1»), tipo P=5 («00110»), B=6 («00111»), I=7 («0001000»)
        assert!(!has_b(&[0, 0, 0, 1, 0x41, 0b1001_1000, 0, 0]));
        assert!(has_b(&[0, 0, 0, 1, 0x01, 0b1001_1100, 0, 0]));
        assert!(!has_b(&[0, 0, 0, 1, 0x65, 0b1000_1000, 0, 0]));
    }
}
