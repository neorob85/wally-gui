// tab3-gui: pannello HUD per MQTT / Home Assistant (postmarketOS, Slint su KMS).
//
// Funzionamento:
//  1. legge `layout.json` (accanto a config.toml), creato con il composer del pannello web:
//     schede, elementi, posizioni e topic MQTT;
//  2. si collega al broker e si iscrive SOLO ai topic del layout (nessuna discovery);
//  3. aggiorna gli elementi della scheda aperta quando arrivano nuovi valori;
//  4. i tocchi pubblicano sui topic di comando;
//  5. se `layout.json` cambia, lo ricarica senza riavviarsi.

slint::include_modules!();

mod ages;
mod audio;
mod camera;
mod cameras;
mod config;
mod decoder;
mod ffmpeg;
mod h264;
mod hud;
mod layout;
mod light;
#[cfg(feature = "kms")]
mod mfc;
mod mqtt;
#[cfg(feature = "desktop")]
mod offscreen;
mod screen;

use cameras::{Camera, Cameras};
use layout::{Bind, Layout, Widget};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime};

/// Stato completo, vive nel thread dell'interfaccia.
struct State {
    layout: Option<Layout>,
    layout_error: String,
    values: HashMap<String, String>, // topic → ultimo payload
    connected: bool,
    dirty: bool,                     // valori cambiati: ricalcolare gli elementi
    rebuild: bool,                   // layout, scheda o schermo cambiati: ricostruirli
    page: usize,
    shown: Vec<(Widget, Tile)>,      // elementi della scheda aperta: definizione e parte fissa
    size: (f32, f32),
    broker: String,
    renderer: &'static str,          // "GPU" o "CPU", per il pannello web
    accent: (u8, u8, u8),
    dark: bool,
    gauges: HashMap<i32, Image>,     // indicatori circolari già disegnati
    cameras: Cameras,
    views: Vec<View>,                // telecamere della scheda aperta, nell'ordine di Cams.list
    full: Option<String>,            // id dell'elemento a schermo intero
    muted: bool,
    volumes: Volumes,
    ages: ages::Ages,
    screen_on: bool,
    cams_dirty: bool,                // decidere di nuovo quali telecamere devono funzionare
}

/// Telecamera mostrata da un elemento della scheda aperta.
struct View {
    id: String, // elemento del layout
    bind: Bind,
    camera: Option<Camera>,
    running: Option<(camera::Mode, camera::Stream)>,
    last: Option<i64>, // ora dell'ultima immagine
}

impl State {
    fn value(&self, topic: &str) -> Option<&str> {
        self.values.get(topic).map(|s| s.as_str())
    }

    fn number(&self, topic: &str) -> Option<f64> {
        self.value(topic)?.trim().parse().ok()
    }

    /// Stato dell'elemento, estratto dal JSON se è indicato un campo.
    fn state(&self, b: &Bind) -> Option<String> {
        extract(self.value(&b.state_topic)?, &b.json_key)
    }

    /// Annota l'orario di un valore appena arrivato (o già presente, dopo un cambio di layout).
    fn note(&mut self, topic: &str, retained: bool) {
        let (Some(raw), Some(l)) = (self.values.get(topic), &self.layout) else { return };
        let now = ages::now();
        // più elementi possono usare lo stesso valore: si annota una volta sola
        let mut done = BTreeSet::new();
        for w in l.pages.iter().flat_map(|p| &p.widgets) {
            for (t, k) in age_sources(w).into_iter().filter(|(t, _)| *t == topic) {
                if let (true, Some(v)) = (done.insert(k), extract(raw, k)) {
                    self.ages.receive(ages::key(t, k), &v, retained, ["switch", "lock"].contains(&w.kind.as_str()), now);
                }
            }
        }
    }

    /// Dopo un cambio di layout: si annotano i valori già noti e si dimenticano quelli non più usati.
    fn refresh_ages(&mut self) {
        let Some(l) = &self.layout else { return };
        let widgets = || l.pages.iter().flat_map(|p| &p.widgets);
        let mut keys: BTreeSet<String> = widgets().flat_map(age_sources).map(|(t, k)| ages::key(t, k)).collect();
        keys.extend(widgets().filter(|w| w.kind == "button").map(|w| ages::press_key(&w.id)));
        self.ages.keep(&keys);
        for t in self.values.keys().cloned().collect::<Vec<_>>() {
            self.note(&t, true);
        }
    }

    /// Orario da mostrare: ultimo cambio per gli stati, ultimo aggiornamento per le misure.
    fn age_of(&self, w: &Widget, cam: i32) -> Option<i64> {
        let records = || age_sources(w).into_iter().filter_map(|(t, k)| self.ages.get(&ages::key(t, k)));
        match w.kind.as_str() {
            "switch" | "lock" => records().find_map(|r| r.changed),
            "sensor" | "climate" => records().filter_map(|r| r.updated).max(),
            "button" => self.ages.get(&ages::press_key(&w.id))?.changed,
            "camera" if w.bind.refresh.is_some() => self.views.get(cam as usize)?.last,
            _ => None,
        }
    }

    fn available(&self, w: &Widget) -> bool {
        let b = &w.bind;
        if w.kind == "panel" || w.kind == "camera" || (w.kind == "button" && !["", "mqtt"].contains(&b.action.as_str())) {
            return true; // non dipendono dal broker
        }
        if !self.connected {
            return false;
        }
        b.availability_topic.is_empty()
            || self.value(&b.availability_topic).is_some_and(|v| v != or(&b.payload_not_available, "offline"))
    }

    fn gauge(&mut self, level: i32, s: f32) -> Image {
        let (accent, dark) = (self.accent, self.dark);
        self.gauges.entry(level).or_insert_with(|| hud::gauge(level, accent, dark, s)).clone()
    }

    fn widget(&self, uid: &str) -> Option<&Widget> {
        self.shown.iter().map(|(w, _)| w).find(|w| w.id == uid)
    }
}

/// Valore di un topic, estratto dal JSON se è indicato un campo.
fn extract(raw: &str, json_key: &str) -> Option<String> {
    if json_key.is_empty() {
        return Some(raw.to_string());
    }
    let json: serde_json::Value = serde_json::from_str(raw).ok()?;
    match json_key.split('.').try_fold(&json, |v, k| v.get(k))? {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Null => None,
        v => Some(v.to_string()),
    }
}

/// Valori (topic, campo JSON) da cui dipende il tempo mostrato da un elemento.
fn age_sources(w: &Widget) -> Vec<(&str, &str)> {
    let b = &w.bind;
    let list: Vec<(&str, &str)> = match w.kind.as_str() {
        "switch" | "lock" | "sensor" => vec![(&b.state_topic, &b.json_key)],
        "climate" => [&b.current_topic, &b.target_state_topic, &b.mode_state_topic, &b.fan_state_topic, &b.action_topic].map(|t| (t.as_str(), "")).to_vec(),
        _ => vec![],
    };
    list.into_iter().filter(|(t, _)| !t.is_empty()).collect()
}

fn or<'a>(s: &'a str, default: &'a str) -> &'a str {
    if s.is_empty() { default } else { s }
}

/// Numero con la virgola italiana e la precisione richiesta.
fn fmt_number(raw: &str, precision: Option<usize>) -> String {
    match (raw.trim().parse::<f64>(), precision) {
        (Ok(x), Some(p)) => format!("{:.*}", p, x).replace('.', ","),
        (Ok(x), None) => format!("{x}").replace('.', ","),
        _ => raw.to_string(),
    }
}

fn strings<'a>(v: impl Iterator<Item = &'a str>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(v.map(SharedString::from).collect::<Vec<_>>()))
}

/// Parte fissa di un elemento: posizione in pixel, titolo, icona, elenco dei modi.
/// `None` se l'elemento non è previsto in questo orientamento.
fn base_tile(w: &Widget, l: &Layout, size: (f32, f32), icons: &hud::Icons) -> Option<Tile> {
    let (sw, sh) = size;
    let s = sw.min(sh) / 800.0;
    let (rect, grid) = if sw >= sh { (w.land?, l.grid.land) } else { (w.port?, l.grid.port) };
    // area utile: sotto la barra superiore (10+76+6) e sopra quella delle schede (6+88+10)
    let (cx, cy) = (10.0 * s, 92.0 * s);
    let (cw, ch) = ((sw - 20.0 * s) / grid[0] as f32, (sh - 196.0 * s) / grid[1] as f32);
    let pad = 3.0 * s;
    let b = &w.bind;
    let icon = or(&w.icon, match w.kind.as_str() {
        "button" => "press",
        "switch" => "power",
        "sensor" => "gauge",
        "climate" => "thermo",
        "camera" => "camera",
        _ => "",
    });
    let has_range = matches!((b.min, b.max), (Some(a), Some(z)) if z > a);
    Some(Tile {
        uid: w.id.as_str().into(),
        kind: w.kind.as_str().into(),
        title: w.title.as_str().into(),
        icon: icons.get(icon),
        x: (cx + rect.x as f32 * cw + pad).round(),
        y: (cy + rect.y as f32 * ch + pad).round(),
        w: (rect.w as f32 * cw - 2.0 * pad).round(),
        h: (rect.h as f32 * ch - 2.0 * pad).round(),
        plain: w.plain,
        bare: w.no_icon,
        confirm: w.confirm || ["reboot", "poweroff"].contains(&b.action.as_str()),
        unit: b.unit.as_str().into(),
        has_target: !b.target_command_topic.is_empty(),
        has_gauge: has_range && ["sensor", "climate"].contains(&w.kind.as_str()),
        modes: strings(b.modes.iter().map(|m| m.as_str())),
        mode_labels: strings(b.modes.iter().map(|m| layout::mode_label(m))),
        mode_icons: ModelRc::new(VecModel::from(b.modes.iter().map(|m| icons.get(layout::mode_icon(m))).collect::<Vec<_>>())),
        fans: strings(b.fan_modes.iter().map(|m| m.as_str())),
        fan_labels: strings(b.fan_modes.iter().map(|m| layout::mode_label(m))),
        live: b.refresh.is_none(),
        ..Default::default()
    })
}

/// Completa un elemento con i valori arrivati via MQTT.
fn live_tile(st: &mut State, i: usize, icons: &hud::Icons) -> Tile {
    let (w, mut t) = st.shown[i].clone();
    let b = &w.bind;
    t.available = st.available(&w);
    let state = st.state(b);
    let mut level_of = None;
    match w.kind.as_str() {
        "switch" => {
            t.on = state.as_deref() == Some(or(&b.state_on, or(&b.payload_on, "ON")));
            t.state = match (t.available, &state) {
                (false, _) => "non disponibile",
                (_, None) => "sconosciuto",
                _ if t.on => "acceso",
                _ => "spento",
            }
            .into();
        }
        "sensor" => {
            t.value = state.as_deref().map(|v| fmt_number(v, b.precision)).unwrap_or_else(|| "—".into()).into();
            level_of = state.and_then(|v| v.trim().parse::<f64>().ok());
        }
        "lock" => {
            t.on = state.as_deref() == Some(or(&b.state_locked, "LOCKED"));
            t.state = match (t.available, state.as_deref()) {
                (false, _) => "non disponibile",
                (_, None) => "sconosciuto",
                _ if t.on => "chiusa",
                (_, Some(s)) if s == or(&b.state_unlocked, "UNLOCKED") => "aperta",
                (_, Some(s)) => s,
            }
            .into();
            if w.icon.is_empty() {
                t.icon = icons.get(if t.on { "lock" } else { "unlock" });
            }
        }
        "climate" => {
            let temp = |topic: &str| st.value(topic).map(|v| fmt_number(v, Some(1))).unwrap_or_else(|| "—".into());
            t.value = temp(&b.current_topic).into();
            t.target = temp(&b.target_state_topic).into();
            let mode = st.value(&b.mode_state_topic).unwrap_or("");
            t.mode = mode.into();
            t.fan = st.value(&b.fan_state_topic).unwrap_or("").into();
            // Se il dispositivo dice cosa sta facendo si mostra quello, altrimenti solo il modo
            // scelto: "riscaldamento attivo" non va dedotto dalle temperature.
            let action = st.value(&b.action_topic).unwrap_or("");
            t.warm = if action.is_empty() { mode == "heat" } else { action == "heating" };
            t.state = match action {
                _ if !t.available => "non disponibile",
                "heating" => "riscaldamento attivo",
                "cooling" => "raffrescamento attivo",
                "drying" => "deumidificazione attiva",
                "fan" => "ventilazione attiva",
                "idle" => "in attesa",
                _ => layout::mode_label(mode),
            }
            .into();
            level_of = st.number(&b.current_topic);
        }
        _ => {}
    }
    if t.has_gauge {
        let (min, max) = (b.min.unwrap_or(0.0), b.max.unwrap_or(1.0));
        let part = level_of.map_or(0.0, |v| ((v - min) / (max - min)).clamp(0.0, 1.0));
        let s = st.size.0.min(st.size.1) / 800.0;
        t.gauge = st.gauge((part * hud::GAUGE_STEPS as f64).round() as i32, s);
    }
    if w.age && t.available && let (Some(at), Some(now)) = (st.age_of(&w, t.cam), ages::now()) {
        match w.kind.as_str() {
            // «acceso da 5 min», sulla riga dello stato
            "switch" | "lock" => t.state = format!("{} da {}", t.state, ages::duration(at, now)).into(),
            "button" => t.age = format!("premuto {}", ages::ago(at, now)).into(),
            _ => t.age = ages::ago(at, now).into(),
        }
    }
    t
}

/// Confronto dei soli campi che possono cambiare, per ridisegnare il meno possibile.
/// (`gauge` dipende da `value`; l'icona cambia solo con `on`.)
fn same_tile(a: &Tile, b: &Tile) -> bool {
    a.on == b.on && a.age == b.age && a.available == b.available && a.value == b.value && a.state == b.state
        && a.target == b.target && a.mode == b.mode && a.fan == b.fan && a.warm == b.warm
}

/// Applica tema e scala: colori, cornici e icone fisse.
fn apply_theme(ui: &AppWindow, st: &mut State, icons: &hud::Icons) {
    let theme = st.layout.as_ref().map(|l| l.theme.clone()).unwrap_or_default();
    let s = st.size.0.min(st.size.1) / 800.0;
    st.accent = layout::parse_color(&theme.accent).unwrap_or((0, 229, 255));
    st.dark = theme.mode != "light";
    st.gauges.clear();
    let rgb = |c: (u8, u8, u8)| slint::Color::from_rgb_u8(c.0, c.1, c.2);
    let a = st.accent;
    let t = ui.global::<Theme>();
    t.set_s(s);
    t.set_accent(rgb(a));
    if st.dark {
        t.set_bg(rgb((1, 8, 13)));
        t.set_bg2(rgb((a.0 / 14, a.1 / 14, a.2 / 14)));
        t.set_text(rgb((244, 251, 255)));
        t.set_muted(rgb((159, 184, 194)));
        t.set_accent_text(rgb(a));
        t.set_amber(rgb(hud::AMBER));
        t.set_track(rgb((51, 69, 78)));
    } else {
        t.set_bg(rgb((240, 247, 251)));
        t.set_bg2(rgb((224, 239, 247)));
        t.set_text(rgb((8, 35, 59)));
        t.set_muted(rgb((84, 112, 132)));
        // sul chiaro il testo colorato va scurito per restare leggibile
        t.set_accent_text(rgb((a.0 / 2, (a.1 as u16 * 55 / 100) as u8, (a.2 as u16 * 60 / 100) as u8)));
        t.set_amber(rgb((176, 98, 0)));
        t.set_track(rgb((176, 192, 203)));
    }
    let f = hud::frames(st.dark, a, s);
    t.set_panel(f.panel);
    t.set_tile(f.tile);
    t.set_tile_on(f.tile_on);
    t.set_button(f.button);
    t.set_button_on(f.button_on);
    t.set_button_warm(f.button_warm);
    t.set_dialog(f.dialog);
    t.set_i_plus(icons.get("plus"));
    t.set_i_minus(icons.get("minus"));
    ui.set_panel_icon(icons.get("home"));
    let c = ui.global::<Cams>();
    c.set_i_volume(icons.get("volume"));
    c.set_i_mute(icons.get("mute"));
}

/// Volumi regolati dallo schermo: elemento → (volume che aveva nel composer, volume scelto).
/// La scelta vale finché nel composer quel volume non viene cambiato.
type Volumes = HashMap<String, (u32, u32)>;

fn volume_of(volumes: &Volumes, v: &View) -> u32 {
    let base = v.bind.volume.unwrap_or(layout::CAMERA_VOLUME);
    volumes.get(&v.id).filter(|(b, _)| *b == base).map_or(base, |(_, x)| *x)
}

/// Un passo di volume: multipli di 10, fra 0 e 100.
fn volume_step(now: u32, up: bool) -> u32 {
    if up { (now / 10 + 1) * 10 } else { now.div_ceil(10).saturating_sub(1) * 10 }.min(100)
}

/// Cambia il volume della telecamera a schermo intero e lo ricorda.
fn change_volume(st: &mut State, up: bool) {
    let Some(v) = st.views.iter().find(|v| Some(&v.id) == st.full.as_ref()) else { return };
    let new = volume_step(volume_of(&st.volumes, v), up);
    st.volumes.insert(v.id.clone(), (v.bind.volume.unwrap_or(layout::CAMERA_VOLUME), new));
    (st.muted, st.cams_dirty) = (false, true);
    if let Err(e) = write_atomic("volumes.json", serde_json::json!(st.volumes).to_string().as_bytes()) {
        eprintln!("volumes.json: {e}");
    }
}

/// Allinea le telecamere agli elementi della scheda aperta. Quelle già in funzione e ancora
/// presenti non si interrompono.
fn rebuild_cameras(st: &mut State, rows: &VecModel<Cam>) {
    let mut old: Vec<(View, Cam)> = std::mem::take(&mut st.views).into_iter().zip(rows.iter()).collect();
    let mut new_rows = vec![];
    for (w, t) in st.shown.iter_mut().filter(|(w, _)| w.kind == "camera") {
        t.cam = new_rows.len() as i32;
        let camera = st.cameras.get(&w.bind.camera).cloned();
        let same = old.iter().position(|(v, _)| v.id == w.id && v.camera == camera && v.bind.audio.is_empty() == w.bind.audio.is_empty());
        let (view, row) = match same.map(|i| old.swap_remove(i)) {
            Some((v, c)) => (View { bind: w.bind.clone(), ..v }, c),
            None => {
                let status = if camera.is_some() { "" } else { "Telecamera da scegliere nel composer" };
                (View { id: w.id.clone(), bind: w.bind.clone(), camera, running: None, last: None }, Cam { status: status.into(), ..Default::default() })
            }
        };
        st.views.push(view);
        new_rows.push(row);
    }
    rows.set_vec(new_rows);
    st.cams_dirty = true;
}

/// Avvia e ferma le telecamere: a schermo spento nessuna; a schermo intero solo quella, dal vivo.
/// Restituisce se ce n'è almeno una in funzione.
fn sync_cameras(ui: &AppWindow, st: &mut State) -> bool {
    let full = st.full.as_ref().and_then(|id| st.views.iter().position(|v| v.id == *id && v.camera.is_some()));
    if full.is_none() {
        st.full = None;
    }
    let (on, muted) = (st.screen_on, st.muted);
    for (i, v) in st.views.iter_mut().enumerate() {
        let Some(cam) = &v.camera else { continue };
        let tile_mode = v.bind.refresh.map_or(camera::Mode::Live, camera::Mode::Every);
        let mode = match full {
            _ if !on => None,
            Some(f) => (f == i).then_some(camera::Mode::Live),
            None => Some(tile_mode),
        };
        if v.running.as_ref().map(|r| r.0) != mode {
            v.running = None; // prima si libera il decoder
            v.running = mode.map(|m| (m, camera::Stream::start(cam.clone(), m, !v.bind.audio.is_empty())));
        }
        let audible = if full.is_some() { !v.bind.audio.is_empty() && !muted } else { v.bind.audio == "always" };
        if let Some((_, s)) = &v.running {
            s.set_volume(if audible { volume_of(&st.volumes, v) } else { 0 });
        }
    }
    let c = ui.global::<Cams>();
    if let Some(i) = full {
        let title = st.widget(&st.views[i].id).map(|w| w.title.clone()).unwrap_or_default();
        c.set_full_title(title.into());
        c.set_has_audio(!st.views[i].bind.audio.is_empty());
        let volume = volume_of(&st.volumes, &st.views[i]);
        c.set_volume(volume as i32);
        c.set_muted(muted || volume == 0);
    }
    c.set_full(full.map_or(-1, |i| i as i32));
    st.views.iter().any(|v| v.running.is_some())
}

/// Porta sullo schermo le ultime immagini arrivate.
fn show_camera_frames(st: &mut State, rows: &VecModel<Cam>) {
    for (i, v) in st.views.iter_mut().enumerate() {
        let Some((_, s)) = &v.running else { continue };
        let (frame, status) = (s.frame(), s.status());
        if frame.is_none() && status.is_none() {
            continue;
        }
        let Some(mut row) = rows.row_data(i) else { continue };
        if let Some(f) = frame {
            row.picture = Image::from_rgba8_premultiplied(slint::SharedPixelBuffer::clone_from_slice(&f.rgba, f.width, f.height));
            row.ready = true;
            v.last = ages::now();
        }
        if let Some(t) = status {
            // «Collegamento…» sopra un'immagine già presente darebbe solo fastidio
            row.status = if row.ready && t == "Collegamento…" { "" } else { t.as_str() }.into();
        }
        rows.set_row_data(i, row);
    }
}

fn png_rgb(width: u32, height: u32, rgb: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, width, height);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Fast);
    enc.write_header().and_then(|mut w| w.write_image_data(rgb)).map_err(|e| e.to_string())?;
    Ok(out)
}

/// Prova di una telecamera chiesta dal pannello web con il file `cam.request` (la definizione in
/// JSON): in un thread a parte, lascia `cam.png` e poi `cam.json`, oppure `cam.error`.
fn camera_test(request: String) {
    std::thread::spawn(move || {
        let res = serde_json::from_str::<Camera>(&request)
            .map_err(|_| "richiesta non valida".to_string())
            .and_then(|c| c.check().and_then(|_| camera::test(&c)))
            .and_then(|(f, info)| {
                let rgb: Vec<u8> = f.rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
                Ok((png_rgb(f.width, f.height, &rgb)?, info))
            });
        let res = match res {
            Ok((png, info)) => write_atomic("cam.png", &png).and_then(|_| write_atomic("cam.json", info.to_string().as_bytes())),
            Err(e) => write_atomic("cam.error", e.as_bytes()),
        };
        if let Err(e) = res {
            eprintln!("prova della telecamera: {e}");
        }
    });
}

pub fn cache_dir() -> PathBuf {
    std::env::var_os("TAB3_CACHE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| ".".into())).join(".cache/tab3-gui"))
}

/// Scrive un file in modo che chi legge non lo trovi mai a metà.
fn write_atomic(name: &str, data: &[u8]) -> std::io::Result<()> {
    let dir = cache_dir();
    std::fs::create_dir_all(&dir)?;
    let tmp = dir.join(format!("{name}.tmp"));
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, dir.join(name))
}

/// File letto dal pannello web: connessione, schermo ed eventuale errore del layout.
fn write_state_file(st: &State) {
    let pages: Vec<&str> = st.layout.iter().flat_map(|l| &l.pages).map(|p| p.name.as_str()).collect();
    let doc = serde_json::json!({
        "version": env!("CARGO_PKG_VERSION"),
        "connected": st.connected,
        "broker": st.broker,
        "renderer": st.renderer,
        "screen": { "width": st.size.0, "height": st.size.1 },
        "tabs": pages,
        "widgets": st.layout.iter().flat_map(|l| &l.pages).map(|p| p.widgets.len()).sum::<usize>(),
        "topics": st.layout.as_ref().map_or(0, |l| l.topics().len()),
        "layout_error": st.layout_error,
    });
    if let Err(e) = write_atomic("state.json", doc.to_string().as_bytes()) {
        eprintln!("state.json: {e}");
    }
}

/// Immagine PNG dello schermo, chiesta dal pannello web con il file `shot.request`.
fn screenshot(ui: &AppWindow, renderer: &str) -> Result<Vec<u8>, String> {
    // Slint 1.19.1: con il renderer software e lo schermo di traverso take_snapshot va in panic
    if renderer == "CPU" && matches!(std::env::var("SLINT_KMS_ROTATION").as_deref(), Ok("90" | "270")) {
        return Err("non disponibile con lo schermo ruotato di 90° o 270° e il renderer software".into());
    }
    let veil = ui.get_screen_off();
    ui.set_screen_off(false); // a schermo spento si vedrebbe solo il velo nero
    let shot = ui.window().take_snapshot();
    ui.set_screen_off(veil);
    let buf = shot.map_err(|e| e.to_string())?;
    let rgb: Vec<u8> = buf.as_slice().iter().flat_map(|p| [p.r, p.g, p.b]).collect();
    png_rgb(buf.width(), buf.height(), &rgb)
}

/// Sceglie backend, renderer e calibrazione del touch.
fn select_backend(cfg: &config::Config) {
    #[cfg(feature = "desktop")]
    if let Ok(size) = std::env::var("TAB3_OFFSCREEN") {
        offscreen::install(&size);
        return;
    }
    #[cfg(feature = "kms")]
    select_kms(cfg);
    let _ = cfg;
}

#[cfg(feature = "kms")]
fn select_kms(cfg: &config::Config) {
    if cfg.display.rotation != 0 {
        // letto dal backend linuxkms alla creazione della finestra (nessun altro thread è attivo)
        unsafe { std::env::set_var("SLINT_KMS_ROTATION", cfg.display.rotation.to_string()) };
    }
    // Renderer: senza indicazioni Slint prova la GPU (FemtoVG su OpenGL ES 2.0, Mali-400/lima)
    // e, se non riesce, passa da solo al software.
    println!("renderer richiesto: {}", cfg.display.renderer);
    let mut selector = slint::BackendSelector::new().backend_name("linuxkms".into());
    if cfg.display.renderer == "software" {
        selector = selector.renderer_name("software".into());
    }
    // Slint ruota il disegno ma non il touch: si applica a libinput la matrice di calibrazione
    // corrispondente, appena il touchscreen viene aggiunto.
    if let Some(matrix) = screen::touch_matrix(cfg.display.rotation) {
        selector = selector.with_libinput_event_hook(move |event| {
            if let input::Event::Device(input::event::DeviceEvent::Added(added)) = event {
                use input::event::EventTrait;
                let mut dev = added.device();
                if dev.config_calibration_has_matrix() {
                    let res = dev.config_calibration_set_matrix(matrix);
                    println!("touch: calibrazione di «{}» per la rotazione → {:?}", dev.name(), res);
                }
            }
            false // l'evento prosegue normalmente verso Slint
        });
    }
    if let Err(e) = selector.select() {
        eprintln!("selezione del backend: {e}");
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cfg = config::Config::load().map_err(|e| format!("configurazione non leggibile: {e}"))?;
    select_backend(&cfg);
    let ui = AppWindow::new()?;
    // Il "rendering notifier" esiste solo con i renderer OpenGL: se si può impostare, si usa la GPU.
    // Serve anche a misurare i tempi: con il file `perf` nella cartella della cache, ogni 5 secondi
    // si scrive nel log quante volte e in quanto tempo si è ridisegnato lo schermo.
    let perf_file = cache_dir().join("perf");
    let (mut begin, mut since, mut n, mut busy) = (Instant::now(), Instant::now(), 0u32, Duration::ZERO);
    let notifier = move |s: slint::RenderingState, _: &slint::GraphicsAPI| match s {
        slint::RenderingState::BeforeRendering => begin = Instant::now(),
        slint::RenderingState::AfterRendering => {
            (n, busy) = (n + 1, busy + begin.elapsed());
            if since.elapsed() >= Duration::from_secs(5) {
                if perf_file.exists() {
                    println!("disegno: {:.1} al secondo, {:.1} ms ciascuno", n as f32 / since.elapsed().as_secs_f32(), busy.as_secs_f32() * 1000.0 / n as f32);
                }
                (since, n, busy) = (Instant::now(), 0, Duration::ZERO);
            }
        }
        _ => {}
    };
    let renderer = if ui.window().set_rendering_notifier(notifier).is_ok() { "GPU" } else { "CPU" };
    println!("renderer in uso: {renderer}");

    // Schermo: spegnimento per inattività, riaccensione con tocco o tasto di accensione.
    // Nelle prove sul PC non si toccano retroilluminazione e dispositivi di input.
    let on_tablet = cfg!(feature = "kms");
    let backlight = if on_tablet { screen::Backlight::find() } else { screen::Backlight::none() };
    let (input_tx, input_rx) = mpsc::channel::<screen::Input>();
    if on_tablet {
        screen::watch_input(input_tx);
    }
    let sensor = if on_tablet { light::Sensor::find() } else { light::Sensor::none() };
    let mut display = cfg.display.clone();
    let mut dimmer = light::Dimmer::default();
    // luminosità giusta adesso: dal sensore, oppure quella fissa (anche se il sensore non risponde)
    let brightness_now = |sensor: &light::Sensor, dimmer: &mut light::Dimmer, d: &config::DisplayConfig| match sensor.read() {
        Some(raw) if d.auto_brightness => dimmer.jump(raw, d),
        _ => d.brightness,
    };
    let screen_off_after = if on_tablet { cfg.display.screen_off_secs } else { 0 };
    backlight.on(brightness_now(&sensor, &mut dimmer, &display));
    let mut last_activity = Instant::now();

    // Messaggi MQTT (thread separato) → canale → elaborati nel thread dell'interfaccia
    let (tx, rx) = mpsc::channel::<mqtt::Msg>();
    println!("MQTT: {}:{} come «{}»", cfg.mqtt.host, cfg.mqtt.port, cfg.mqtt.client_id);
    let client = mqtt::Mqtt::start(&cfg.mqtt, move |m| {
        let _ = tx.send(m);
    });

    let icons = Rc::new(hud::Icons::load());
    let state = Rc::new(RefCell::new(State {
        layout: None,
        layout_error: String::new(),
        values: HashMap::new(),
        connected: false,
        dirty: true,
        rebuild: true,
        page: 0,
        shown: vec![],
        size: (0.0, 0.0),
        broker: format!("{}:{}", cfg.mqtt.host, cfg.mqtt.port),
        renderer,
        accent: (0, 229, 255),
        dark: true,
        gauges: HashMap::new(),
        cameras: Cameras::default(),
        views: vec![],
        full: None,
        muted: false,
        volumes: std::fs::read_to_string(cache_dir().join("volumes.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default(),
        ages: ages::Ages::load(std::fs::read_to_string(cache_dir().join("ages.json")).ok()),
        screen_on: true,
        cams_dirty: false,
    }));
    let cams = Rc::new(VecModel::<Cam>::default());
    ui.global::<Cams>().set_list(ModelRc::from(cams.clone()));
    ui.global::<Cams>().on_close({
        let state = state.clone();
        move || {
            let mut st = state.borrow_mut();
            (st.full, st.cams_dirty) = (None, true);
        }
    });
    ui.global::<Cams>().on_toggle_audio({
        let state = state.clone();
        move || {
            let mut st = state.borrow_mut();
            let silent = st.views.iter().any(|v| Some(&v.id) == st.full.as_ref() && volume_of(&st.volumes, v) == 0);
            if silent {
                change_volume(&mut st, true); // a volume zero l'altoparlante lo riaccende
            } else {
                (st.muted, st.cams_dirty) = (!st.muted, true);
            }
        }
    });
    ui.global::<Cams>().on_change_volume({
        let state = state.clone();
        move |d| change_volume(&mut state.borrow_mut(), d > 0)
    });
    // Immagini delle telecamere: questo timer gira solo quando ce n'è una in funzione
    let frames = Rc::new(slint::Timer::default());
    frames.start(slint::TimerMode::Repeated, Duration::from_millis(30), {
        let (state, cams) = (state.clone(), cams.clone());
        move || show_camera_frames(&mut state.borrow_mut(), &cams)
    });
    frames.stop();
    let tiles = Rc::new(VecModel::<Tile>::default());
    ui.set_tiles(ModelRc::from(tiles.clone()));

    ui.on_tab_selected({
        let state = state.clone();
        move |i| {
            let mut st = state.borrow_mut();
            st.page = i.max(0) as usize;
            st.rebuild = true;
        }
    });

    // --- comandi dall'interfaccia -------------------------------------------------------
    ui.global::<Act>().on_run({
        let (state, client) = (state.clone(), client.clone());
        move |action, uid, arg| {
            let mut st = state.borrow_mut();
            let Some(w) = st.widget(&uid).cloned() else { return };
            let b = &w.bind;
            let send = |topic: &str, payload: &str| {
                if !topic.is_empty() {
                    client.publish(topic, payload);
                }
            };
            match action.as_str() {
                "button" => match b.action.as_str() {
                    "page" => {
                        let target = st.layout.as_ref().and_then(|l| l.pages.iter().position(|p| p.name == b.page));
                        if let Some(i) = target {
                            st.page = i;
                            st.rebuild = true;
                        }
                    }
                    a @ ("reboot" | "poweroff") => system_action(a),
                    _ => {
                        send(&b.command_topic, or(&b.payload_press, "PRESS"));
                        st.ages.press(ages::press_key(&w.id), ages::now());
                        st.dirty = true;
                    }
                },
                // l'audio si riaccende a ogni apertura: l'eventuale muto vale solo per quella volta
                "camera" => (st.full, st.muted, st.cams_dirty) = (Some(w.id.clone()), false, true),
                "switch" if arg == "on" => send(&b.command_topic, or(&b.payload_on, "ON")),
                "switch" => send(&b.command_topic, or(&b.payload_off, "OFF")),
                "lock" => send(&b.command_topic, or(&b.payload_lock, "LOCK")),
                "unlock" => send(&b.command_topic, or(&b.payload_unlock, "UNLOCK")),
                "mode" => send(&b.mode_command_topic, &arg),
                "fan" => send(&b.fan_command_topic, &arg),
                "step" => {
                    let (min, max, step) = (b.min.unwrap_or(7.0), b.max.unwrap_or(35.0), b.step.unwrap_or(0.5));
                    if min > max || b.target_command_topic.is_empty() {
                        return;
                    }
                    // Senza sapere la temperatura impostata non si manda nulla: si rischierebbe
                    // un valore a caso.
                    let Some(current) = st.number(&b.target_state_topic) else { return };
                    let dir = if arg == "1" { 1.0 } else { -1.0 };
                    let payload = format!("{:.1}", (current + step * dir).clamp(min, max));
                    send(&b.target_command_topic, &payload);
                    // aggiornamento ottimistico: il dispositivo confermerà sul topic di stato
                    st.values.insert(b.target_state_topic.clone(), payload);
                    st.dirty = true;
                }
                _ => {}
            }
        }
    });

    // --- elaborazione dei messaggi e aggiornamento degli elementi (ogni 150 ms) ---------
    let layout_path = config::path().with_file_name("layout.json");
    let cameras_path = config::path().with_file_name("cameras.json");
    // dal file di configurazione si rileggono solo audio e luminosità: il resto richiede il riavvio dell'app
    let config_path = config::path();
    let mut config_seen: Option<Option<(SystemTime, u64)>> = None;
    let mut cameras_seen: Option<Option<(SystemTime, u64)>> = None;
    let mut layout_seen: Option<Option<(SystemTime, u64)>> = None;
    let mut last_slow: Option<Instant> = None;
    let (mut light_read, mut light_ok) = (Instant::now(), false);
    let mut theme_key = None;
    let mut state_changed = true;
    let weak = ui.as_weak();
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(150), move || {
        let Some(ui) = weak.upgrade() else { return };
        let mut st = state.borrow_mut();
        while let Ok(msg) = rx.try_recv() {
            match msg {
                mqtt::Msg::Connected => {
                    println!("MQTT connesso");
                    (st.connected, st.dirty, state_changed) = (true, true, true);
                    ui.set_connected(true);
                }
                mqtt::Msg::Disconnected(err) => {
                    if st.connected {
                        eprintln!("MQTT disconnesso: {err}");
                        (st.connected, st.dirty, state_changed) = (false, true, true);
                        ui.set_connected(false);
                    }
                }
                mqtt::Msg::Publish(topic, payload, retained) => {
                    st.values.insert(topic.clone(), payload);
                    st.note(&topic, retained);
                    st.dirty = true;
                }
            }
        }

        // --- schermo ---
        while let Ok(ev) = input_rx.try_recv() {
            last_activity = Instant::now();
            match ev {
                screen::Input::Activity if st.screen_on => {}
                screen::Input::Activity => {
                    (st.screen_on, st.cams_dirty) = (true, true);
                    backlight.on(brightness_now(&sensor, &mut dimmer, &display));
                }
                screen::Input::PowerKey => {
                    (st.screen_on, st.cams_dirty) = (!st.screen_on, true);
                    if st.screen_on { backlight.on(brightness_now(&sensor, &mut dimmer, &display)) } else { backlight.off() }
                }
            }
        }
        // Guardando una telecamera a schermo intero lo schermo resta acceso più a lungo; allo
        // scadere del tempo si torna comunque alla scheda.
        let idle = last_activity.elapsed();
        let awake = st.full.as_ref().and_then(|id| st.views.iter().find(|v| v.id == *id)).map(|v| v.bind.awake.unwrap_or(layout::CAMERA_AWAKE).max(screen_off_after));
        if awake.is_some_and(|s| s > 0 && idle > Duration::from_secs(s as u64)) {
            (st.full, st.cams_dirty) = (None, true);
        } else if awake.is_none() && st.screen_on && screen_off_after > 0 && idle > Duration::from_secs(screen_off_after as u64) {
            (st.screen_on, st.cams_dirty) = (false, true);
            backlight.off();
        }
        ui.set_screen_off(!st.screen_on);
        if st.screen_on && display.auto_brightness {
            if light_read.elapsed() >= Duration::from_millis(290) {
                light_read = Instant::now();
                light_ok = sensor.read().inspect(|raw| dimmer.sample(*raw, &display)).is_some();
            }
            if let Some(b) = dimmer.step().filter(|_| light_ok) {
                backlight.on(b);
            }
        }

        // --- una volta al secondo: layout nuovo? richiesta di screenshot? ---
        if last_slow.is_none_or(|t| t.elapsed() >= Duration::from_secs(1)) {
            last_slow = Some(Instant::now());
            let seen = std::fs::metadata(&layout_path).ok().and_then(|m| Some((m.modified().ok()?, m.len())));
            if layout_seen != Some(seen) {
                layout_seen = Some(seen);
                state_changed = true;
                match std::fs::read_to_string(&layout_path) {
                    Ok(text) => match Layout::parse(&text) {
                        Ok(l) => {
                            let topics = l.topics();
                            println!("layout: {} schede, {} topic", l.pages.len(), topics.len());
                            st.values.retain(|t, _| topics.contains(t));
                            client.set_topics(topics);
                            st.layout = Some(l);
                            st.refresh_ages();
                            st.layout_error.clear();
                        }
                        // con un layout sbagliato si tiene quello precedente
                        Err(e) => {
                            eprintln!("{e}");
                            st.layout_error = e;
                        }
                    },
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                        st.layout = None;
                        st.layout_error.clear();
                        client.set_topics(Default::default());
                    }
                    Err(e) => st.layout_error = e.to_string(),
                }
                st.rebuild = true;
            }
            let seen = std::fs::metadata(&config_path).ok().and_then(|m| Some((m.modified().ok()?, m.len())));
            if config_seen != Some(seen) {
                config_seen = Some(seen);
                match config::Config::load() {
                    Ok(c) => {
                        println!("guadagno audio: {} dB", c.audio.gain_db);
                        audio::set_gain_db(c.audio.gain_db);
                        // si riscrive comunque: dal pannello può essere rimasta un'anteprima
                        display = c.display;
                        if st.screen_on {
                            backlight.on(brightness_now(&sensor, &mut dimmer, &display));
                        }
                    }
                    Err(e) => eprintln!("{e}"),
                }
            }
            let seen = std::fs::metadata(&cameras_path).ok().and_then(|m| Some((m.modified().ok()?, m.len())));
            if cameras_seen != Some(seen) {
                cameras_seen = Some(seen);
                match std::fs::read_to_string(&cameras_path).map_err(|e| e.to_string()).and_then(|t| Cameras::parse(&t)) {
                    Ok(c) => st.cameras = c,
                    Err(_) if seen.is_none() => st.cameras = Cameras::default(),
                    Err(e) => eprintln!("{e}"), // si tiene l'elenco precedente
                }
                st.rebuild = true;
            }
            // i tempi mostrati scorrono da soli; si ridisegna solo chi cambia testo
            if st.shown.iter().any(|(w, _)| w.age) {
                st.dirty = true;
            }
            if let Some(text) = st.ages.to_save() && let Err(e) = write_atomic("ages.json", text.as_bytes()) {
                eprintln!("ages.json: {e}");
            }
            let request = cache_dir().join("cam.request");
            if let Ok(text) = std::fs::read_to_string(&request) {
                let _ = std::fs::remove_file(&request);
                camera_test(text);
            }
            let request = cache_dir().join("shot.request");
            if request.exists() {
                let _ = std::fs::remove_file(&request);
                let res = match screenshot(&ui, renderer) {
                    Ok(png) => write_atomic("shot.png", &png),
                    Err(e) => write_atomic("shot.error", e.as_bytes()),
                };
                if let Err(e) = res {
                    eprintln!("screenshot: {e}");
                }
            }
        }

        // --- dimensioni dello schermo e tema ---
        let phys = ui.window().size();
        let scale = ui.window().scale_factor().max(0.1);
        let size = (phys.width as f32 / scale, phys.height as f32 / scale);
        if size.0 < 100.0 || size.1 < 100.0 {
            return; // finestra non ancora pronta
        }
        if size != st.size {
            st.size = size;
            st.rebuild = true;
            state_changed = true;
        }
        let key = (st.layout.as_ref().map(|l| l.theme.clone()), size);
        if theme_key.as_ref() != Some(&key) {
            theme_key = Some(key);
            apply_theme(&ui, &mut st, &icons);
            st.rebuild = true;
        }

        if state_changed {
            state_changed = false;
            write_state_file(&st);
        }

        if st.rebuild {
            st.rebuild = false;
            st.dirty = false;
            let mut shown = vec![];
            let mut tabs = vec![];
            let mut title = String::new();
            if let Some(l) = st.layout.clone() {
                st.page = st.page.min(l.pages.len().saturating_sub(1));
                title = l.title.clone();
                tabs = l.pages.iter().map(|p| Tab { name: p.name.as_str().into(), icon: icons.get(or(&p.icon, "layers")) }).collect();
                if let Some(p) = l.pages.get(st.page) {
                    shown = p.widgets.iter().filter_map(|w| Some((w.clone(), base_tile(w, &l, size, &icons)?))).collect();
                    shown.sort_by_key(|(w, _)| w.kind != "panel"); // i riquadri stanno sotto
                }
            }
            let empty = tabs.is_empty();
            ui.set_panel_title(or(&title, "CASA").into());
            ui.set_message(match (&st.layout_error, empty) {
                (e, true) if !e.is_empty() => format!("Layout non valido.\n{e}").into(),
                (_, true) => "Nessuna schermata configurata.\nApri il pannello web del tablet, pagina «Composer».".into(),
                _ => "".into(),
            });
            ui.set_tabs(ModelRc::new(VecModel::from(tabs)));
            ui.set_current_tab(st.page as i32);
            st.shown = shown;
            rebuild_cameras(&mut st, &cams);
            let all: Vec<Tile> = (0..st.shown.len()).map(|i| live_tile(&mut st, i, &icons)).collect();
            tiles.set_vec(all);
        } else if st.dirty {
            st.dirty = false;
            for i in 0..st.shown.len() {
                let t = live_tile(&mut st, i, &icons);
                if !tiles.row_data(i).is_some_and(|old| same_tile(&old, &t)) {
                    tiles.set_row_data(i, t);
                }
            }
        }
        if st.cams_dirty {
            st.cams_dirty = false;
            if sync_cameras(&ui, &mut st) { frames.restart() } else { frames.stop() }
        }
    });

    // --- orologio e batteria ---------------------------------------------------------------
    let weak = ui.as_weak();
    let broker = (cfg.mqtt.host.clone(), cfg.mqtt.port);
    let tick = move || {
        let Some(ui) = weak.upgrade() else { return };
        let (clock, date) = local_now();
        ui.set_clock(clock.into());
        ui.set_date(date.into());
        let (pct, charging) = battery();
        ui.set_battery(pct);
        ui.set_charging(charging);
        ui.set_ip(local_ip(&broker).unwrap_or_default().into());
    };
    tick();
    let clock_timer = slint::Timer::default();
    clock_timer.start(slint::TimerMode::Repeated, Duration::from_secs(5), tick);

    ui.run()?;
    Ok(())
}

/// Spegnimento e riavvio del tablet (regola sudo in /etc/sudoers.d/tab3-gui).
fn system_action(action: &str) {
    println!("azione di sistema: {action}");
    if !cfg!(feature = "kms") {
        return; // prove sul PC: non si spegne il computer!
    }
    let cmd = format!("/usr/sbin/{action}");
    if let Err(e) = std::process::Command::new("sudo").args(["-n", &cmd]).spawn() {
        eprintln!("impossibile eseguire {cmd}: {e}");
    }
}

/// Indirizzo IP del tablet sulla rete da cui raggiunge il broker. «Collegare» un socket UDP non
/// invia nulla: il sistema sceglie solo l'interfaccia, di cui si legge l'indirizzo.
/// Se il broker è indicato con un nome si usa un indirizzo fittizio (rete predefinita): risolvere
/// il nome potrebbe bloccare l'interfaccia.
fn local_ip(broker: &(String, u16)) -> Option<String> {
    let target: std::net::Ipv4Addr = broker.0.parse().ok().filter(|ip: &std::net::Ipv4Addr| !ip.is_loopback()).unwrap_or([192, 0, 2, 1].into());
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect((target, broker.1)).ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_unspecified()).then(|| ip.to_string())
}

/// Ora e data locali (busybox `date` rispetta /etc/localtime).
fn local_now() -> (String, String) {
    let out = std::process::Command::new("date").arg("+%H:%M %u %d %m").output().ok();
    let text = out.and_then(|o| String::from_utf8(o.stdout).ok()).unwrap_or_default();
    let f: Vec<&str> = text.split_whitespace().collect();
    let [clock, day, date, month] = f[..] else { return ("--:--".into(), String::new()) };
    let pick = |names: &[&'static str], n: &str| n.parse::<usize>().ok().and_then(|i| names.get(i.wrapping_sub(1)).copied()).unwrap_or("");
    let day = pick(&["Lunedì", "Martedì", "Mercoledì", "Giovedì", "Venerdì", "Sabato", "Domenica"], day);
    let month = pick(
        &["gennaio", "febbraio", "marzo", "aprile", "maggio", "giugno", "luglio", "agosto", "settembre", "ottobre", "novembre", "dicembre"],
        month,
    );
    (clock.to_string(), format!("{day} {} {month}", date.trim_start_matches('0')))
}

/// Percentuale della batteria e stato di carica da /sys/class/power_supply
/// (sul SM-T310: `max170xx_battery`). Restituisce -1 se non c'è una batteria.
fn battery() -> (i32, bool) {
    let Ok(dir) = std::fs::read_dir("/sys/class/power_supply") else { return (-1, false) };
    for d in dir.flatten() {
        let p = d.path();
        let read = |f: &str| std::fs::read_to_string(p.join(f)).map(|s| s.trim().to_string()).unwrap_or_default();
        if read("type") == "Battery" {
            let pct = read("capacity").parse().unwrap_or(-1);
            let status = read("status");
            return (pct, status == "Charging" || status == "Full");
        }
    }
    (-1, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume() {
        assert_eq!([0, 5, 80, 85, 100].map(|v| volume_step(v, true)), [10, 10, 90, 90, 100]);
        assert_eq!([0, 5, 80, 85, 100].map(|v| volume_step(v, false)), [0, 0, 70, 80, 90]);
        let mut v = View { id: "a".into(), bind: Bind { volume: Some(60), ..Default::default() }, camera: None, running: None, last: None };
        let chosen = Volumes::from([("a".to_string(), (60, 30))]);
        assert_eq!(volume_of(&chosen, &v), 30);
        v.bind.volume = Some(90); // cambiato nel composer
        assert_eq!(volume_of(&chosen, &v), 90);
    }
}
