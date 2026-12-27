//! Grafica HUD generata una volta sola all'avvio (o quando cambia il tema).
//!
//! I bordi luminosi con gli angoli tagliati sono immagini piccole, divise in 9 parti: gli angoli
//! restano intatti e i lati si allungano. Per la GPU costano come un'immagine qualsiasi, senza
//! sfocature da ricalcolare a ogni fotogramma.

use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use std::collections::HashMap;

type Rgb = (u8, u8, u8);

/// Come disegnare una cornice. Le misure sono in pixel per uno schermo con lato corto di 800.
struct Frame {
    cut: f32,          // taglio degli angoli
    margin: f32,       // spazio per l'alone esterno
    line: f32,         // spessore del bordo
    line_alpha: f32,   // opacità del bordo sui lati (agli angoli è piena)
    glow: f32,         // intensità dell'alone
    glow_size: f32,
    double: bool,      // seconda linea interna, più tenue
    color: Rgb,
    fill_top: (Rgb, f32),
    fill_bottom: (Rgb, f32),
}

/// Distanza (negativa all'interno) da un rettangolo centrato nell'origine con angoli tagliati.
fn chamfer_box(x: f32, y: f32, half: f32, cut: f32) -> f32 {
    let (mut px, mut py) = (x.abs() - half, y.abs() - half);
    if py > px {
        std::mem::swap(&mut px, &mut py);
    }
    py += cut;
    let k = 1.0 - std::f32::consts::SQRT_2;
    if py < 0.0 && py + px * k < 0.0 {
        px
    } else if px < py {
        (px + py) * std::f32::consts::FRAC_1_SQRT_2
    } else {
        (px * px + py * py).sqrt()
    }
}

/// Sovrappone un colore (con opacità `a`) a un pixel con alfa premoltiplicato.
fn over(dst: &mut [f32; 4], c: Rgb, a: f32) {
    let a = a.clamp(0.0, 1.0);
    for (d, s) in dst.iter_mut().zip([c.0, c.1, c.2]) {
        *d = s as f32 / 255.0 * a + *d * (1.0 - a);
    }
    dst[3] = a + dst[3] * (1.0 - a);
}

fn pixels(w: u32, h: u32, f: impl Fn(f32, f32) -> [f32; 4]) -> Image {
    let mut buf = SharedPixelBuffer::<Rgba8Pixel>::new(w, h);
    for (i, p) in buf.make_mut_slice().iter_mut().enumerate() {
        let c = f((i as u32 % w) as f32 + 0.5, (i as u32 / w) as f32 + 0.5);
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        *p = Rgba8Pixel::new(q(c[0]), q(c[1]), q(c[2]), q(c[3]));
    }
    Image::from_rgba8_premultiplied(buf)
}

impl Frame {
    fn render(&self, s: f32) -> Image {
        // il bordo della divisione in 9 parti comprende alone, taglio e un tratto di lato
        let edge = ((self.margin + self.cut) * s + 4.0).ceil();
        let size = edge * 2.0 + 8.0;
        let half = size / 2.0 - self.margin * s;
        let line = (self.line * s).max(1.0);
        let mut img = pixels(size as u32, size as u32, |x, y| {
            let (cx, cy) = (x - size / 2.0, y - size / 2.0);
            let d = chamfer_box(cx, cy, half, self.cut * s);
            let inside = (0.5 - d).clamp(0.0, 1.0);
            let t = y / size;
            let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t) as u8;
            let (ct, cb) = (self.fill_top.0, self.fill_bottom.0);
            let mut px = [0.0; 4];
            over(&mut px, (mix(ct.0, cb.0), mix(ct.1, cb.1), mix(ct.2, cb.2)), inside * (self.fill_top.1 + (self.fill_bottom.1 - self.fill_top.1) * t));
            // alone: sfuma verso l'interno e, più corto, verso l'esterno
            let r = self.glow_size * s;
            let fade_out = (1.0 - d.max(0.0) / (self.margin * s).max(1.0)).clamp(0.0, 1.0);
            let g = if d < 0.0 { (d / r).exp() } else { (-d / (r * 0.4)).exp() * fade_out };
            over(&mut px, self.color, g * self.glow);
            // il bordo è più luminoso vicino agli angoli
            let corner = ((cx.abs().min(cy.abs()) - (half - self.cut * s - 4.0)) / 4.0).clamp(0.0, 1.0);
            let a = self.line_alpha + (1.0 - self.line_alpha) * corner;
            over(&mut px, self.color, (0.5 + line / 2.0 - (d + line / 2.0).abs()).clamp(0.0, 1.0) * a);
            if self.double {
                over(&mut px, self.color, (1.0 - (d + 6.0 * s).abs()).clamp(0.0, 1.0) * 0.28);
            }
            px
        });
        let e = edge as u16;
        img.set_nine_slice_edges(e, e, e, e);
        img
    }
}

pub struct Frames {
    pub panel: Image,
    pub tile: Image,
    pub tile_on: Image,
    pub button: Image,
    pub button_on: Image,
    pub button_warm: Image,
    pub dialog: Image,
}

pub const AMBER: Rgb = (255, 176, 32);

pub fn frames(dark: bool, accent: Rgb, s: f32) -> Frames {
    let shade = |c: Rgb, k: f32| ((c.0 as f32 * k) as u8, (c.1 as f32 * k) as u8, (c.2 as f32 * k) as u8);
    let white = (255, 255, 255);
    // tinta di fondo: nero-blu o bianco, appena colorata dal colore scelto
    let (top, bottom, solid) = if dark {
        ((shade(accent, 0.13), 0.75), ((1, 8, 13), 0.80), ((2, 14, 20), 1.0))
    } else {
        ((white, 0.95), ((236, 246, 251), 0.90), (white, 1.0))
    };
    let glow = if dark { 1.0 } else { 0.55 };
    let panel = Frame {
        cut: 18.0, margin: 5.0, line: 1.4, line_alpha: 0.55, glow: 0.20 * glow, glow_size: 9.0, double: true,
        color: accent, fill_top: top, fill_bottom: bottom,
    };
    let tile = |color, fill_top, fill_bottom, line, line_alpha, g| Frame {
        cut: 13.0, margin: 5.0, line, line_alpha, glow: g * glow, glow_size: 10.0, double: false, color, fill_top, fill_bottom,
    };
    let button = |color, fill_top, fill_bottom, line_alpha, g| Frame {
        cut: 8.0, margin: 3.0, line: 1.4, line_alpha, glow: g * glow, glow_size: 6.0, double: false, color, fill_top, fill_bottom,
    };
    let lit = |c: Rgb| if dark { ((shade(c, 0.36), 0.92), (shade(c, 0.22), 0.92)) } else { ((c, 0.38), (c, 0.22)) };
    let (on_t, on_b) = lit(accent);
    let (warm_t, warm_b) = lit(AMBER);
    let (btn_t, btn_b) = if dark { (((27, 50, 62), 0.95), ((14, 28, 37), 0.95)) } else { (((250, 253, 255), 1.0), ((222, 235, 243), 1.0)) };
    Frames {
        panel: panel.render(s),
        tile: tile(accent, top, bottom, 1.2, 0.45, 0.16).render(s),
        tile_on: tile(accent, on_t, on_b, 2.0, 0.90, 0.40).render(s),
        button: button(accent, btn_t, btn_b, 0.45, 0.08).render(s),
        button_on: button(accent, on_t, on_b, 0.95, 0.35).render(s),
        button_warm: button(AMBER, warm_t, warm_b, 0.95, 0.30).render(s),
        dialog: Frame { fill_top: solid, fill_bottom: solid, ..panel }.render(s),
    }
}

/// Numero di segmenti dell'indicatore circolare.
pub const GAUGE_STEPS: i32 = 20;

/// Indicatore circolare a segmenti, con i primi `level` accesi (da in basso a sinistra).
pub fn gauge(level: i32, accent: Rgb, dark: bool, s: f32) -> Image {
    let size = (170.0 * s).round();
    let (r_out, r_in) = (size * 0.47, size * 0.375);
    let off = if dark { 0.20 } else { 0.25 };
    pixels(size as u32, size as u32, |x, y| {
        let (dx, dy) = (x - size / 2.0, y - size / 2.0);
        let r = (dx * dx + dy * dy).sqrt();
        // angolo da 0 a 300°, partendo da in basso a sinistra in senso orario
        let deg = (dx.atan2(-dy).to_degrees() + 150.0).rem_euclid(360.0);
        let mut px = [0.0; 4];
        // cerchio sottile esterno
        over(&mut px, accent, (1.0 - (r - size * 0.49).abs()).clamp(0.0, 1.0) * 0.35);
        if deg <= 300.0 {
            let step = 300.0 / GAUGE_STEPS as f32;
            let i = (deg / step) as i32;
            let in_step = (deg - i as f32 * step).min((i + 1) as f32 * step - deg); // gradi dal bordo del segmento
            let side = in_step.to_radians() * r - 1.5 * s;
            let ring = (r_out - r).min(r - r_in);
            let a = (side.min(ring) + 0.5).clamp(0.0, 1.0);
            over(&mut px, accent, a * if i < level { 1.0 } else { off });
        }
        px
    })
}

/// Icone condivise con il composer del pannello web (assets/icons.json), tratto bianco da colorare.
pub struct Icons {
    paths: HashMap<String, String>,
    cache: std::cell::RefCell<HashMap<String, Image>>,
}

impl Icons {
    pub fn load() -> Icons {
        let paths = serde_json::from_str(include_str!("../assets/icons.json")).expect("icons.json");
        Icons { paths, cache: Default::default() }
    }

    /// Icona per nome; vuota se il nome non esiste.
    pub fn get(&self, name: &str) -> Image {
        let Some(d) = self.paths.get(name) else { return Image::default() };
        self.cache
            .borrow_mut()
            .entry(name.to_string())
            .or_insert_with(|| {
                let svg = format!(
                    r##"<svg xmlns="http://www.w3.org/2000/svg" width="96" height="96" viewBox="0 0 24 24"><path d="{d}" fill="none" stroke="#fff" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>"##
                );
                Image::load_from_svg_data(svg.as_bytes()).unwrap_or_default()
            })
            .clone()
    }
}
