// wally-gui: HUD wall panel for MQTT / Home Assistant (postmarketOS, Slint on KMS).
//
// How it works:
//  1. reads `layout.json` (see `paths`), made with the composer of the web panel:
//     tabs, widgets, positions and MQTT topics;
//  2. connects to the broker and subscribes ONLY to the topics of the layout (no discovery);
//  3. updates the widgets of the open tab when new values arrive;
//  4. touches publish on the command topics;
//  5. if `layout.json` changes, it reloads it without restarting.

slint::include_modules!();

mod ages;
mod audio;
mod camera;
mod cameras;
mod capture;
mod config;
mod decoder;
mod ffmpeg;
mod gc2375h;
mod h264;
mod hud;
mod layout;
mod light;
mod local;
#[cfg(feature = "kms")]
mod mfc;
mod mqtt;
#[cfg(feature = "desktop")]
mod offscreen;
mod paths;
mod radio;
mod rtsp;
mod screen;
mod webcam;

use camera::Source;
use cameras::{Camera, Cameras};
use layout::{Bind, Layout, Widget};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime};

/// Whole state, lives in the interface thread.
struct State {
    layout: Option<Layout>,
    layout_error: String,
    values: HashMap<String, String>, // topic → last payload
    connected: bool,
    dirty: bool,                     // values changed: recompute the widgets
    rebuild: bool,                   // layout, tab or screen changed: rebuild them
    page: usize,
    shown: Vec<(Widget, Tile)>,      // widgets of the open tab: definition and fixed part
    size: (f32, f32),
    broker: String,
    renderer: &'static str,          // "GPU" or "CPU", for the web panel
    accent: (u8, u8, u8),
    dark: bool,
    gauges: HashMap<i32, Image>,     // round gauges already drawn
    cameras: Cameras,
    views: Vec<View>,                // cameras of the open tab, in the order of Cams.list
    full: Option<String>,            // id of the full-screen widget
    muted: bool,
    volumes: Volumes,
    ages: ages::Ages,
    screen_on: bool,
    cams_dirty: bool,                // decide again which cameras must run
}

/// Camera shown by a widget of the open tab.
struct View {
    id: String, // layout widget
    bind: Bind,
    camera: Option<Source>,
    running: Option<(camera::Mode, camera::Stream)>,
    last: Option<i64>, // time of the last picture
}

impl State {
    fn value(&self, topic: &str) -> Option<&str> {
        self.values.get(topic).map(|s| s.as_str())
    }

    fn number(&self, topic: &str) -> Option<f64> {
        self.value(topic)?.trim().parse().ok()
    }

    /// State of the widget, taken from the JSON if a field is given.
    fn state(&self, b: &Bind) -> Option<String> {
        extract(self.value(&b.state_topic)?, &b.json_key)
    }

    /// Notes the time of a value that just arrived (or was already there, after a layout change).
    fn note(&mut self, topic: &str, retained: bool) {
        let (Some(raw), Some(l)) = (self.values.get(topic), &self.layout) else { return };
        let now = ages::now();
        // several widgets can use the same value: it is noted only once
        let mut done = BTreeSet::new();
        for w in l.pages.iter().flat_map(|p| &p.widgets) {
            for (t, k) in age_sources(w).into_iter().filter(|(t, _)| *t == topic) {
                if let (true, Some(v)) = (done.insert(k), extract(raw, k)) {
                    self.ages.receive(ages::key(t, k), &v, retained, ["switch", "lock"].contains(&w.kind.as_str()), now);
                }
            }
        }
    }

    /// After a layout change: notes the values already known and forgets those no longer used.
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

    /// Time to show: last change for states, last update for measurements.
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
        if w.kind == "panel" || w.is_camera() || (w.kind == "button" && !["", "mqtt"].contains(&b.action.as_str())) {
            return true; // they do not depend on the broker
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

/// Value of a topic, taken from the JSON if a field is given.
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

/// Values (topic, JSON field) the time shown by a widget depends on.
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

/// Number with the requested precision.
fn fmt_number(raw: &str, precision: Option<usize>) -> String {
    match (raw.trim().parse::<f64>(), precision) {
        (Ok(x), Some(p)) => format!("{:.*}", p, x),
        (Ok(x), None) => format!("{x}"),
        _ => raw.to_string(),
    }
}

fn strings<'a>(v: impl Iterator<Item = &'a str>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(v.map(SharedString::from).collect::<Vec<_>>()))
}

/// Fixed part of a widget: position in pixels, title, icon, list of modes.
/// `None` if the widget is not placed in this orientation.
fn base_tile(w: &Widget, l: &Layout, size: (f32, f32), icons: &hud::Icons) -> Option<Tile> {
    let (sw, sh) = size;
    let s = sw.min(sh) / 800.0;
    let (rect, grid) = if sw >= sh { (w.land?, l.grid.land) } else { (w.port?, l.grid.port) };
    // usable area: below the top bar (10+76+6) and above the tab bar (6+88+10)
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
        "tabletcam" => "tablet",
        _ => "",
    });
    let has_range = matches!((b.min, b.max), (Some(a), Some(z)) if z > a);
    Some(Tile {
        uid: w.id.as_str().into(),
        kind: if w.is_camera() { "camera" } else { w.kind.as_str() }.into(),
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
        lock_actions: strings(w.lock_buttons().iter().map(|x| x.0)),
        lock_labels: strings(w.lock_buttons().iter().map(|x| x.1)),
        live: b.refresh.is_none(),
        ..Default::default()
    })
}

/// Completes a widget with the values received over MQTT.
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
                (false, _) => "unavailable",
                (_, None) => "unknown",
                _ if t.on => "on",
                _ => "off",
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
                (false, _) => "unavailable",
                (_, None) => "unknown",
                _ if t.on => "locked",
                (_, Some(s)) if s == or(&b.state_unlocked, "UNLOCKED") => "unlocked",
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
            // If the device says what it is doing that is shown, otherwise only the chosen mode:
            // "heating" must not be guessed from the temperatures.
            let action = st.value(&b.action_topic).unwrap_or("");
            t.warm = if action.is_empty() { mode == "heat" } else { action == "heating" };
            t.state = match action {
                _ if !t.available => "unavailable",
                "heating" => "heating",
                "cooling" => "cooling",
                "drying" => "drying",
                "fan" => "fan running",
                "idle" => "idle",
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
            // «on for 5 min», on the state line
            "switch" | "lock" => t.state = format!("{} for {}", t.state, ages::duration(at, now)).into(),
            "button" => t.age = format!("pressed {}", ages::ago(at, now)).into(),
            _ => t.age = ages::ago(at, now).into(),
        }
    }
    t
}

/// Compares only the fields that can change, to redraw as little as possible.
/// (`gauge` depends on `value`; the icon changes only with `on`.)
fn same_tile(a: &Tile, b: &Tile) -> bool {
    a.on == b.on && a.age == b.age && a.available == b.available && a.value == b.value && a.state == b.state
        && a.target == b.target && a.mode == b.mode && a.fan == b.fan && a.warm == b.warm
}

/// Applies theme and scale: colours, frames and fixed icons.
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
        t.set_green(rgb((43, 245, 60)));
        t.set_red(rgb((255, 77, 77)));
        t.set_track(rgb((51, 69, 78)));
    } else {
        t.set_bg(rgb((240, 247, 251)));
        t.set_bg2(rgb((224, 239, 247)));
        t.set_text(rgb((8, 35, 59)));
        t.set_muted(rgb((84, 112, 132)));
        // on a light background coloured text must be darker to stay readable
        t.set_accent_text(rgb((a.0 / 2, (a.1 as u16 * 55 / 100) as u8, (a.2 as u16 * 60 / 100) as u8)));
        t.set_amber(rgb((176, 98, 0)));
        t.set_green(rgb((14, 135, 40)));
        t.set_red(rgb((200, 30, 30)));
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

/// Volumes set on the screen: widget → (volume it had in the composer, chosen volume).
/// The choice lasts until that volume is changed in the composer.
type Volumes = HashMap<String, (u32, u32)>;

fn volume_of(volumes: &Volumes, v: &View) -> u32 {
    let base = v.bind.volume.unwrap_or(layout::CAMERA_VOLUME);
    volumes.get(&v.id).filter(|(b, _)| *b == base).map_or(base, |(_, x)| *x)
}

/// One volume step: multiples of 10, between 0 and 100.
fn volume_step(now: u32, up: bool) -> u32 {
    if up { (now / 10 + 1) * 10 } else { now.div_ceil(10).saturating_sub(1) * 10 }.min(100)
}

/// Changes the volume of the full-screen camera and remembers it.
fn change_volume(st: &mut State, up: bool) {
    let Some(v) = st.views.iter().find(|v| Some(&v.id) == st.full.as_ref()) else { return };
    let new = volume_step(volume_of(&st.volumes, v), up);
    st.volumes.insert(v.id.clone(), (v.bind.volume.unwrap_or(layout::CAMERA_VOLUME), new));
    (st.muted, st.cams_dirty) = (false, true);
    if let Err(e) = write_atomic(&paths::state_dir(), "volumes.json", serde_json::json!(st.volumes).to_string().as_bytes()) {
        eprintln!("volumes.json: {e}");
    }
}

/// Matches the cameras to the widgets of the open tab. Those already running and still
/// there are not interrupted.
fn rebuild_cameras(st: &mut State, rows: &VecModel<Cam>) {
    let mut old: Vec<(View, Cam)> = std::mem::take(&mut st.views).into_iter().zip(rows.iter()).collect();
    let mut new_rows = vec![];
    for (w, t) in st.shown.iter_mut().filter(|(w, _)| w.is_camera()) {
        t.cam = new_rows.len() as i32;
        let camera = match w.kind.as_str() {
            "tabletcam" => (!w.bind.camera.is_empty()).then(|| Source::Tablet(local::View { camera: w.bind.camera.clone(), rotation: w.bind.rotate.unwrap_or(0), mirror: w.bind.mirror })),
            _ => st.cameras.get(&w.bind.camera).cloned().map(Source::Network),
        };
        let same = old.iter().position(|(v, _)| v.id == w.id && v.camera == camera && v.bind.audio.is_empty() == w.bind.audio.is_empty());
        let (view, row) = match same.map(|i| old.swap_remove(i)) {
            Some((v, c)) => (View { bind: w.bind.clone(), ..v }, c),
            None => {
                let status = if camera.is_some() { "" } else { "Choose the camera in the composer" };
                (View { id: w.id.clone(), bind: w.bind.clone(), camera, running: None, last: None }, Cam { status: status.into(), ..Default::default() })
            }
        };
        st.views.push(view);
        new_rows.push(row);
    }
    rows.set_vec(new_rows);
    st.cams_dirty = true;
}

/// Starts and stops the cameras: none with the screen off; in full screen only that one, live.
/// Returns whether at least one is running.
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
            v.running = None; // free the decoder first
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

/// Puts the latest pictures on the screen.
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
            // «Connecting…» over a picture already there would only be annoying
            row.status = if row.ready && t == camera::CONNECTING { "" } else { t.as_str() }.into();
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

/// Picture of the tablet's own camera asked by the web panel with the file `webcam.request`
/// ({"camera", "rotation", "mirror"}); same answers as `camera_test`.
fn webcam_picture(request: String) {
    std::thread::spawn(move || {
        let v: serde_json::Value = serde_json::from_str(&request).unwrap_or_default();
        let view = local::View { camera: v["camera"].as_str().unwrap_or("").into(), rotation: v["rotation"].as_u64().unwrap_or(0) as u32, mirror: v["mirror"] == true };
        answer_test(local::snapshot(&view).map(|f| {
            let info = serde_json::json!({ "width": f.width, "height": f.height });
            (f, info)
        }));
    });
}

/// Camera test asked by the web panel with the file `cam.request` (the JSON definition): in
/// a separate thread, it leaves `cam.png` and then `cam.json`, or `cam.error`.
fn camera_test(request: String) {
    std::thread::spawn(move || {
        let res = serde_json::from_str::<Camera>(&request)
            .map_err(|_| "invalid request".to_string())
            .and_then(|c| c.check().and_then(|_| camera::test(&c)));
        answer_test(res);
    });
}

fn answer_test(res: Result<(decoder::Frame, serde_json::Value), String>) {
    let res = res.and_then(|(f, info)| {
        let rgb: Vec<u8> = f.rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
        Ok((png_rgb(f.width, f.height, &rgb)?, info))
    });
    let res = match res {
        Ok((png, info)) => write_atomic(&paths::run_dir(), "cam.png", &png).and_then(|_| write_atomic(&paths::run_dir(), "cam.json", info.to_string().as_bytes())),
        Err(e) => write_atomic(&paths::run_dir(), "cam.error", e.as_bytes()),
    };
    if let Err(e) = res {
        eprintln!("camera test: {e}");
    }
}

/// File read by the «Webcam» page of the web panel: what the tablet has and what the webcam is doing.
fn webcam_state(status: &rtsp::Status) -> String {
    let cameras: Vec<_> = capture::list().iter().map(|c| serde_json::json!({ "id": c.id, "sensor": c.sensor, "sizes": c.sizes })).collect();
    serde_json::json!({ "cameras": cameras, "microphone": audio::has_microphone(), "status": status }).to_string()
}

/// Writes a file so that readers never find it half written.
fn write_atomic(dir: &Path, name: &str, data: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("{name}.tmp"));
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, dir.join(name))
}

/// File read by the web panel: connection, screen and layout error if any.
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
    if let Err(e) = write_atomic(&paths::state_dir(), "state.json", doc.to_string().as_bytes()) {
        eprintln!("state.json: {e}");
    }
}

/// PNG picture of the screen, asked by the web panel with the file `shot.request`.
fn screenshot(ui: &AppWindow, renderer: &str) -> Result<Vec<u8>, String> {
    // Slint 1.19.1: with the software renderer and the screen sideways take_snapshot panics
    if renderer == "CPU" && matches!(std::env::var("SLINT_KMS_ROTATION").as_deref(), Ok("90" | "270")) {
        return Err("not available with the screen rotated by 90° or 270° and the software renderer".into());
    }
    let veil = ui.get_screen_off();
    ui.set_screen_off(false); // with the screen off only the black veil would be visible
    let shot = ui.window().take_snapshot();
    ui.set_screen_off(veil);
    let buf = shot.map_err(|e| e.to_string())?;
    let rgb: Vec<u8> = buf.as_slice().iter().flat_map(|p| [p.r, p.g, p.b]).collect();
    png_rgb(buf.width(), buf.height(), &rgb)
}

/// Chooses backend, renderer and touch calibration.
fn select_backend(cfg: &config::Config) {
    #[cfg(feature = "desktop")]
    if let Ok(size) = std::env::var("WALLY_OFFSCREEN") {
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
        // read by the linuxkms backend when the window is created (no other thread is running)
        unsafe { std::env::set_var("SLINT_KMS_ROTATION", cfg.display.rotation.to_string()) };
    }
    // Renderer: without instructions Slint tries the GPU (FemtoVG on OpenGL ES 2.0, Mali-400/lima)
    // and, if that fails, switches to software by itself.
    println!("requested renderer: {}", cfg.display.renderer);
    let mut selector = slint::BackendSelector::new().backend_name("linuxkms".into());
    if cfg.display.renderer == "software" {
        selector = selector.renderer_name("software".into());
    }
    // Slint rotates the drawing but not the touch: the matching calibration matrix is applied
    // to libinput as soon as the touch screen is added.
    if let Some(matrix) = screen::touch_matrix(cfg.display.rotation) {
        selector = selector.with_libinput_event_hook(move |event| {
            if let input::Event::Device(input::event::DeviceEvent::Added(added)) = event {
                use input::event::EventTrait;
                let mut dev = added.device();
                if dev.config_calibration_has_matrix() {
                    let res = dev.config_calibration_set_matrix(matrix);
                    println!("touch: calibration of «{}» for the rotation → {:?}", dev.name(), res);
                }
            }
            false // the event goes on to Slint as usual
        });
    }
    if let Err(e) = selector.select() {
        eprintln!("backend selection: {e}");
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cfg = config::Config::load().map_err(|e| format!("unreadable configuration: {e}"))?;
    select_backend(&cfg);
    let ui = AppWindow::new()?;
    // The "rendering notifier" exists only with the OpenGL renderers: if it can be set, the GPU is used.
    // It also measures the times: with the file `perf` in the run folder (see `paths`), every 5 seconds
    // the log gets how many times and how long the screen was redrawn.
    let perf_file = paths::run_dir().join("perf");
    let (mut begin, mut since, mut n, mut busy) = (Instant::now(), Instant::now(), 0u32, Duration::ZERO);
    let notifier = move |s: slint::RenderingState, _: &slint::GraphicsAPI| match s {
        slint::RenderingState::BeforeRendering => begin = Instant::now(),
        slint::RenderingState::AfterRendering => {
            (n, busy) = (n + 1, busy + begin.elapsed());
            if since.elapsed() >= Duration::from_secs(5) {
                if perf_file.exists() {
                    println!("drawing: {:.1} per second, {:.1} ms each", n as f32 / since.elapsed().as_secs_f32(), busy.as_secs_f32() * 1000.0 / n as f32);
                }
                (since, n, busy) = (Instant::now(), 0, Duration::ZERO);
            }
        }
        _ => {}
    };
    let renderer = if ui.window().set_rendering_notifier(notifier).is_ok() { "GPU" } else { "CPU" };
    println!("renderer in use: {renderer}");

    // Screen: off after inactivity, back on with a touch or the power key.
    // During tests on a PC backlight and input devices are not touched.
    let on_tablet = cfg!(feature = "kms");
    let backlight = if on_tablet { screen::Backlight::find() } else { screen::Backlight::none() };
    let (input_tx, input_rx) = mpsc::channel::<screen::Input>();
    if on_tablet {
        screen::watch_input(input_tx);
    }
    let sensor = if on_tablet { light::Sensor::find() } else { light::Sensor::none() };
    let mut display = cfg.display.clone();
    let mut dimmer = light::Dimmer::default();
    // right brightness now: from the sensor, or the fixed one (also if the sensor does not answer)
    let brightness_now = |sensor: &light::Sensor, dimmer: &mut light::Dimmer, d: &config::DisplayConfig| match sensor.read() {
        Some(raw) if d.auto_brightness => dimmer.jump(raw, d),
        _ => d.brightness,
    };
    let screen_off_after = if on_tablet { cfg.display.screen_off_secs } else { 0 };
    backlight.on(brightness_now(&sensor, &mut dimmer, &display));
    let mut last_activity = Instant::now();

    // MQTT messages (separate thread) → channel → handled in the interface thread
    let (tx, rx) = mpsc::channel::<mqtt::Msg>();
    let configured = cfg.mqtt.configured();
    if configured {
        println!("MQTT: {} as «{}»", cfg.mqtt.broker(), cfg.mqtt.client_id);
    } else {
        println!("MQTT: not configured, waiting for the web panel");
    }
    let client = mqtt::Mqtt::start(&cfg.mqtt, move |m| {
        let _ = tx.send(m);
    });

    let icons = Rc::new(hud::Icons::load());
    let bar_icons = icons.clone();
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
        broker: cfg.mqtt.broker(),
        renderer,
        accent: (0, 229, 255),
        dark: true,
        gauges: HashMap::new(),
        cameras: Cameras::default(),
        views: vec![],
        full: None,
        muted: false,
        volumes: std::fs::read_to_string(paths::state_dir().join("volumes.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default(),
        ages: ages::Ages::load(std::fs::read_to_string(paths::state_dir().join("ages.json")).ok()),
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
                change_volume(&mut st, true); // at volume zero the speaker turns it back on
            } else {
                (st.muted, st.cams_dirty) = (!st.muted, true);
            }
        }
    });
    ui.global::<Cams>().on_change_volume({
        let state = state.clone();
        move |d| change_volume(&mut state.borrow_mut(), d > 0)
    });
    // Camera pictures: this timer runs only while one of them is running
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

    // --- commands from the interface -------------------------------------------------------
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
                // audio comes back at every opening: muting lasts only for that time
                "camera" => (st.full, st.muted, st.cams_dirty) = (Some(w.id.clone()), false, true),
                "switch" if arg == "on" => send(&b.command_topic, or(&b.payload_on, "ON")),
                "switch" => send(&b.command_topic, or(&b.payload_off, "OFF")),
                "lock" => send(&b.command_topic, or(&b.payload_lock, "LOCK")),
                "unlock" => send(&b.command_topic, or(&b.payload_unlock, "UNLOCK")),
                // turns the key and pulls the latch; never replaced by another command
                "open" if !b.payload_open.is_empty() => send(&b.command_topic, &b.payload_open),
                "mode" => send(&b.mode_command_topic, &arg),
                "fan" => send(&b.fan_command_topic, &arg),
                "step" => {
                    let (min, max, step) = (b.min.unwrap_or(7.0), b.max.unwrap_or(35.0), b.step.unwrap_or(0.5));
                    if min > max || b.target_command_topic.is_empty() {
                        return;
                    }
                    // Without knowing the set temperature nothing is sent: it could be a random
                    // value.
                    let Some(current) = st.number(&b.target_state_topic) else { return };
                    let dir = if arg == "1" { 1.0 } else { -1.0 };
                    let payload = format!("{:.1}", (current + step * dir).clamp(min, max));
                    send(&b.target_command_topic, &payload);
                    // optimistic update: the device will confirm on the state topic
                    st.values.insert(b.target_state_topic.clone(), payload);
                    st.dirty = true;
                }
                _ => {}
            }
        }
    });

    // --- handling messages and updating the widgets (every 150 ms) -----------------------
    let layout_path = paths::layout();
    let cameras_path = paths::cameras();
    // only audio and brightness are read again from the configuration file: the rest needs a restart of the app
    let config_path = config::path();
    let mut config_seen: Option<Option<(SystemTime, u64)>> = None;
    let mut cameras_seen: Option<Option<(SystemTime, u64)>> = None;
    let mut layout_seen: Option<Option<(SystemTime, u64)>> = None;
    let webcam_path = paths::webcam();
    let mut webcam_seen: Option<Option<(SystemTime, u64)>> = None;
    let webcam = rtsp::Control::start();
    let mut webcam_written = String::new();
    ui.set_webcam_icon(icons.get("camera"));
    let mut last_slow: Option<Instant> = None;
    let (mut light_read, mut light_ok) = (Instant::now(), false);
    let mut theme_key = None;
    let mut state_changed = true;
    let mut setup_ip: Option<String> = None; // address shown in the notice of a new tablet
    let weak = ui.as_weak();
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(150), move || {
        let Some(ui) = weak.upgrade() else { return };
        let mut st = state.borrow_mut();
        while let Ok(msg) = rx.try_recv() {
            match msg {
                mqtt::Msg::Connected => {
                    println!("MQTT connected");
                    (st.connected, st.dirty, state_changed) = (true, true, true);
                    ui.set_connected(true);
                }
                mqtt::Msg::Disconnected(err) => {
                    if st.connected {
                        eprintln!("MQTT disconnected: {err}");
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

        // --- screen ---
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
        // While watching a camera in full screen the screen stays on longer; when the time is up
        // the app goes back to the tab anyway.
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

        // --- once per second: new layout? screenshot request? ---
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
                            println!("layout: {} tabs, {} topics", l.pages.len(), topics.len());
                            st.values.retain(|t, _| topics.contains(t));
                            client.set_topics(topics);
                            st.layout = Some(l);
                            st.refresh_ages();
                            st.layout_error.clear();
                        }
                        // with a wrong layout the previous one is kept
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
                        println!("audio gain: {} dB", c.audio.gain_db);
                        audio::set_gain_db(c.audio.gain_db);
                        // written again anyway: a preview may have been left by the panel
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
                    Err(e) => eprintln!("{e}"), // the previous list is kept
                }
                st.rebuild = true;
            }
            let seen = std::fs::metadata(&webcam_path).ok().and_then(|m| Some((m.modified().ok()?, m.len())));
            if webcam_seen != Some(seen) {
                webcam_seen = Some(seen);
                match std::fs::read_to_string(&webcam_path).map_err(|e| e.to_string()).and_then(|t| webcam::Webcam::parse(&t)) {
                    Ok(w) => webcam.set(Some(w)),
                    Err(_) if seen.is_none() => webcam.set(None),
                    // unlike the others, wrong settings turn it off: it must not stay open by mistake
                    Err(e) => {
                        eprintln!("{e}");
                        webcam.set(None);
                    }
                }
            }
            let status = webcam.status();
            ui.set_webcam(status.active);
            let text = webcam_state(&status);
            if text != webcam_written {
                match write_atomic(&paths::run_dir(), "webcam.json", text.as_bytes()) {
                    Ok(()) => webcam_written = text,
                    Err(e) => eprintln!("webcam.json: {e}"),
                }
            }
            let request = paths::run_dir().join("webcam.request");
            if let Ok(text) = std::fs::read_to_string(&request) {
                let _ = std::fs::remove_file(&request);
                webcam_picture(text);
            }
            // new tablet: the notice follows the address (cable first, then Wi-Fi)
            if !configured && st.layout.is_none() {
                let ip = panel_ip();
                if setup_ip != ip {
                    (setup_ip, st.rebuild) = (ip, true);
                }
            }
            // the times shown move by themselves; only those whose text changes are redrawn
            if st.shown.iter().any(|(w, _)| w.age) {
                st.dirty = true;
            }
            if let Some(text) = st.ages.to_save() && let Err(e) = write_atomic(&paths::state_dir(), "ages.json", text.as_bytes()) {
                eprintln!("ages.json: {e}");
            }
            let request = paths::run_dir().join("cam.request");
            if let Ok(text) = std::fs::read_to_string(&request) {
                let _ = std::fs::remove_file(&request);
                camera_test(text);
            }
            let request = paths::run_dir().join("shot.request");
            if request.exists() {
                let _ = std::fs::remove_file(&request);
                let res = match screenshot(&ui, renderer) {
                    Ok(png) => write_atomic(&paths::run_dir(), "shot.png", &png),
                    Err(e) => write_atomic(&paths::run_dir(), "shot.error", e.as_bytes()),
                };
                if let Err(e) = res {
                    eprintln!("screenshot: {e}");
                }
            }
        }

        // --- screen size and theme ---
        let phys = ui.window().size();
        let scale = ui.window().scale_factor().max(0.1);
        let size = (phys.width as f32 / scale, phys.height as f32 / scale);
        if size.0 < 100.0 || size.1 < 100.0 {
            return; // window not ready yet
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
                    shown.sort_by_key(|(w, _)| w.kind != "panel"); // frames stay below
                }
            }
            let empty = tabs.is_empty();
            ui.set_panel_title(or(&title, "HOME").into());
            ui.set_message(match (&st.layout_error, empty) {
                (e, true) if !e.is_empty() => format!("Invalid layout.\n{e}").into(),
                (_, true) if !configured => setup_notice(setup_ip.as_deref()).into(),
                (_, true) => "No screen configured.\nOpen the web panel of the tablet, «Composer» page.".into(),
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

    // --- clock, battery and connections ---------------------------------------------------------------
    let weak = ui.as_weak();
    let broker = (cfg.mqtt.host.clone(), cfg.mqtt.port);
    let radio = radio::watch(Duration::from_secs(5));
    ui.set_bluetooth_icon(bar_icons.get("bluetooth"));
    let tick = move || {
        let Some(ui) = weak.upgrade() else { return };
        let links = *radio.lock().unwrap();
        if ui.get_wifi() != links.wifi {
            ui.set_wifi_icon(bar_icons.wifi(links.wifi));
            ui.set_wifi(links.wifi);
        }
        ui.set_bluetooth(links.bluetooth);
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

/// Turns the tablet off and restarts it (sudo rule in /etc/sudoers.d/wally, see deploy/setup.sh).
fn system_action(action: &str) {
    println!("system action: {action}");
    if !cfg!(feature = "kms") {
        return; // tests on a PC: do not turn the computer off!
    }
    let cmd = format!("/usr/sbin/{action}");
    if let Err(e) = std::process::Command::new("sudo").args(["-n", &cmd]).spawn() {
        eprintln!("cannot run {cmd}: {e}");
    }
}

/// IP address of the tablet on the network it reaches the broker from. «Connecting» a UDP socket
/// sends nothing: the system only chooses the interface, whose address is read.
/// If the broker is given by name a dummy address is used (default network): resolving the
/// name could block the interface.
fn local_ip(broker: &(String, u16)) -> Option<String> {
    let target: std::net::Ipv4Addr = broker.0.parse().ok().filter(|ip: &std::net::Ipv4Addr| !ip.is_loopback()).unwrap_or([192, 0, 2, 1].into());
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect((target, broker.1)).ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_unspecified()).then(|| ip.to_string())
}

/// Notice of a tablet just installed, with nothing configured yet.
fn setup_notice(ip: Option<&str>) -> String {
    match ip {
        Some(ip) => format!("Welcome to Wally.\nOpen http://{ip} in the browser of a computer or phone on the same network, then set up the «Network» and «MQTT» pages."),
        None => "Welcome to Wally.\nThis tablet has no network yet: connect it, then its address will appear here.".into(),
    }
}

/// Address for opening the web panel: the one of the default route, otherwise that of any connected
/// network (for example the USB cable, which has no gateway).
fn panel_ip() -> Option<String> {
    let dummy = (String::new(), 9);
    local_ip(&dummy).or_else(|| {
        let table = std::fs::read_to_string("/proc/net/route").ok()?;
        route_networks(&table).into_iter().find_map(|net| local_ip(&((net | std::net::Ipv4Addr::new(0, 0, 0, 1)).to_string(), 9)))
    })
}

/// Networks in /proc/net/route, except the default route (addresses are in hexadecimal, in the byte order
/// of the processor: little endian on all the tablets).
fn route_networks(table: &str) -> Vec<std::net::Ipv4Addr> {
    let hex = |f: Option<&str>| u32::from_str_radix(f?, 16).ok().map(|n| std::net::Ipv4Addr::from(n.to_le_bytes()));
    table.lines().skip(1).filter_map(|l| hex(l.split_whitespace().nth(1))).filter(|n| !n.is_unspecified()).collect()
}

/// Local time and date (busybox `date` follows /etc/localtime).
fn local_now() -> (String, String) {
    let out = std::process::Command::new("date").arg("+%H:%M %u %d %m").output().ok();
    let text = out.and_then(|o| String::from_utf8(o.stdout).ok()).unwrap_or_default();
    let f: Vec<&str> = text.split_whitespace().collect();
    let [clock, day, date, month] = f[..] else { return ("--:--".into(), String::new()) };
    let pick = |names: &[&'static str], n: &str| n.parse::<usize>().ok().and_then(|i| names.get(i.wrapping_sub(1)).copied()).unwrap_or("");
    let day = pick(&["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"], day);
    let month = pick(
        &["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"],
        month,
    );
    (clock.to_string(), format!("{day} {} {month}", date.trim_start_matches('0')))
}

/// Battery percentage and charging state from /sys/class/power_supply
/// (on the SM-T310: `max170xx_battery`). Returns -1 if there is no battery.
fn battery() -> (i32, bool) {
    battery_in("/sys/class/power_supply".as_ref())
}

/// Skips the batteries without a percentage (on the TB-7305X the charger chip adds one) and those of
/// Bluetooth devices (scope "Device").
fn battery_in(root: &std::path::Path) -> (i32, bool) {
    let Ok(dir) = std::fs::read_dir(root) else { return (-1, false) };
    for d in dir.flatten() {
        let p = d.path();
        let read = |f: &str| std::fs::read_to_string(p.join(f)).map(|s| s.trim().to_string()).unwrap_or_default();
        if read("type") == "Battery" && read("scope") != "Device" {
            let Ok(pct) = read("capacity").parse() else { continue };
            let status = read("status");
            return (pct, status == "Charging" || status == "Full");
        }
    }
    (-1, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes a fake /sys/class/power_supply: (name, [(file, value)]).
    fn supplies(test: &str, list: &[(&str, &[(&str, &str)])]) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("wally-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (name, files) in list {
            std::fs::create_dir_all(root.join(name)).unwrap();
            for (f, v) in *files {
                std::fs::write(root.join(name).join(f), format!("{v}\n")).unwrap();
            }
        }
        root
    }

    #[test]
    fn battery_with_percentage_wins() {
        let real: &[(&str, &str)] = &[("type", "Battery"), ("capacity", "86"), ("status", "Charging")];
        let empty: &[(&str, &str)] = &[("type", "Battery")];
        let keyboard: &[(&str, &str)] = &[("type", "Battery"), ("scope", "Device"), ("capacity", "12")];
        for (i, (a, b)) in [("battery", "bq256xx-battery"), ("bq256xx-battery", "battery")].into_iter().enumerate() {
            let root = supplies(&format!("gui{i}"), &[(a, real), (b, empty), ("hid-battery", keyboard)]);
            assert_eq!(battery_in(&root), (86, true));
            std::fs::remove_dir_all(&root).unwrap();
        }
    }

    #[test]
    fn networks_of_the_route_table() {
        let table = "Iface\tDestination\tGateway\tFlags\nwlan0\t00000000\t0101A8C0\t0003\nusb0\t002A10AC\t00000000\t0001\n";
        assert_eq!(route_networks(table), [std::net::Ipv4Addr::new(172, 16, 42, 0)]);
        assert!(setup_notice(Some("xxx.xxx.xxx.xxx")).contains("http://xxx.xxx.xxx.xxx "));
    }

    #[test]
    fn volume() {
        assert_eq!([0, 5, 80, 85, 100].map(|v| volume_step(v, true)), [10, 10, 90, 90, 100]);
        assert_eq!([0, 5, 80, 85, 100].map(|v| volume_step(v, false)), [0, 0, 70, 80, 90]);
        let mut v = View { id: "a".into(), bind: Bind { volume: Some(60), ..Default::default() }, camera: None, running: None, last: None };
        let chosen = Volumes::from([("a".to_string(), (60, 30))]);
        assert_eq!(volume_of(&chosen, &v), 30);
        v.bind.volume = Some(90); // changed in the composer
        assert_eq!(volume_of(&chosen, &v), 90);
    }
}
