/* Wally · composer: draws the screens of the app with drag and drop.
   Uses the functions of app.js (h, icon, card, modal, busy, GET, POST...).
   The preview (function drawTile) reproduces the proportions of gui/ui/app.slint. */
"use strict";

// --------------------------------------------------------------- widget types

// size = initial size in cells, min = smallest size still readable on the screen
const WIDGETS = {
  panel: { name: t("Panel"), icon: "layers", size: [23, 23], min: [6, 4], help: t("Frame with a title, to group widgets") },
  button: { name: t("Button"), icon: "press", size: [8, 5], min: [4, 4], help: t("Sends a command or opens a tab") },
  switch: { name: t("Switch"), icon: "power", size: [11, 5], min: [6, 4], help: t("On / off") },
  sensor: { name: t("Sensor"), icon: "gauge", size: [10, 5], min: [5, 4], help: t("Shows a value") },
  climate: { name: t("Climate"), icon: "thermo", size: [24, 16], min: [9, 7], help: t("Temperature, mode and fan") },
  lock: { name: t("Lock"), icon: "lock", size: [12, 8], min: [10, 6], help: t("Open / close") },
  camera: { name: t("Camera"), icon: "camera", size: [18, 12], min: [7, 6], help: t("Live video or images at intervals") },
  tabletcam: { name: t("Tablet camera"), icon: "tablet", size: [18, 12], min: [7, 6], help: t("What the camera of this tablet sees") },
};
// ready-made buttons for the tablet: the app runs them without MQTT and always asks for confirmation
const SYSTEM = [
  { system: "reboot", name: t("Restart"), icon: "reboot", help: t("Button that restarts the tablet") },
  { system: "poweroff", name: t("Turn off"), icon: "power", help: t("Button that turns the tablet off") },
];
const GRID = { land: [48, 24], port: [32, 44] };
// as the tablet shows them (gui/src/layout.rs): the preview stays in English like the app
const MODE_LABEL = { auto: "Auto", off: "Off", cool: "Cool", heat: "Heat", dry: "Dry", fan_only: "Fan", heat_cool: "Heat/Cool", low: "Low", medium: "Medium", high: "High" };
const MODE_ICON = { off: "power", cool: "snow", heat: "sun", dry: "drop", fan_only: "fan" };

// MQTT fields to show for each type: [key, label, type, hint]
const TOPIC = "topic", TEXT = "text", NUM = "num", LIST = "list";
const F_AVAIL = [["availability_topic", t("Availability topic"), TOPIC, t("optional")], ["payload_not_available", t("«Not available» value"), TEXT, "offline"]];
/** Buttons of a lock, with the text in the language of the panel. */
const LOCK_BUTTONS = [["open", t("lock|Open")], ["unlock", t("lock|Unlock")], ["lock", t("lock|Lock")]];
const LOCK_DEFAULT = { open: "Open", unlock: "Unlock", lock: "Lock" };
/** Those shown: like `lock_buttons` in layout.rs. */
const lockButtons = (w) => Object.keys(LOCK_DEFAULT).filter((k) => !(w.hide || []).includes(k) && (k !== "open" || (w.bind || {}).payload_open)).map((k) => ((w.labels || {})[k] || "").trim() || LOCK_DEFAULT[k]);
const FIELDS = {
  panel: [], camera: [], tabletcam: [],
  button: [["command_topic", t("Command topic"), TOPIC], ["payload_press", t("Value to send"), TEXT, "PRESS"], ...F_AVAIL],
  switch: [["state_topic", t("State topic"), TOPIC], ["json_key", t("JSON field of the state"), TEXT, t("empty if not JSON")], ["command_topic", t("Command topic"), TOPIC],
    ["payload_on", t("Command to turn on"), TEXT, "ON"], ["payload_off", t("Command to turn off"), TEXT, "OFF"], ["state_on", t("«On» state"), TEXT, t("like the command")], ...F_AVAIL],
  sensor: [["state_topic", t("State topic"), TOPIC], ["json_key", t("JSON field"), TEXT, t("empty if not JSON")], ["unit", t("Unit"), TEXT, "°C, W, %…"], ["precision", t("Decimals"), NUM, t("automatic")],
    ["min", t("Gauge minimum"), NUM, t("no gauge")], ["max", t("Gauge maximum"), NUM, t("no gauge")], ...F_AVAIL],
  lock: [["state_topic", t("State topic"), TOPIC], ["json_key", t("JSON field of the state"), TEXT, t("empty if not JSON")], ["command_topic", t("Command topic"), TOPIC],
    ["payload_lock", t("Command to lock"), TEXT, "LOCK"], ["payload_unlock", t("Command to unlock"), TEXT, "UNLOCK"],
    ["payload_open", t("Command to open the door (latch)"), TEXT, t("empty = no «Open» button")],
    ["state_locked", t("«Locked» state"), TEXT, "LOCKED"], ["state_unlocked", t("«Unlocked» state"), TEXT, "UNLOCKED"], ...F_AVAIL],
  climate: [["current_topic", t("Room temperature"), TOPIC], ["target_state_topic", t("Set temperature (state)"), TOPIC], ["target_command_topic", t("Set temperature (command)"), TOPIC],
    ["min", t("f|Minimum"), NUM, "7"], ["max", t("f|Maximum"), NUM, "35"], ["step", t("Step"), NUM, "0.5".replace(".", DEC)],
    ["mode_state_topic", t("Mode (state)"), TOPIC], ["mode_command_topic", t("Mode (command)"), TOPIC], ["modes", t("Available modes"), LIST, "auto, off, cool, heat"],
    ["fan_state_topic", t("Fan (state)"), TOPIC], ["fan_command_topic", t("Fan (command)"), TOPIC], ["fan_modes", t("Available speeds"), LIST, "auto, low, medium, high"],
    ["action_topic", t("Current activity"), TOPIC, t("optional")], ...F_AVAIL],
};

// --------------------------------------------------------------- state

let HUD_ICONS = null;
// stays in memory when changing page, so unsaved changes are not lost
let DRAFT = null;
/** Names of the cameras of the tablet. */
const TABLET_CAMERAS = { front: t("tabletcam|Front"), rear: t("tabletcam|Rear") };
const CAM_SHOTS = {}; // last test image of each camera, for the preview

const newId = () => "w" + Date.now().toString(36) + Math.random().toString(36).slice(2, 6);
const clone = (o) => JSON.parse(JSON.stringify(o));
const emptyLayout = () => ({ version: 1, title: "HOME", theme: { mode: "dark", accent: "#00e5ff" }, grid: clone(GRID), pages: [{ name: t("Overview"), icon: "home", widgets: [] }] });

function svgEl(tag, attrs, ...children) {
  const e = document.createElementNS("http://www.w3.org/2000/svg", tag);
  for (const [k, v] of Object.entries(attrs || {})) if (v != null) e.setAttribute(k, v);
  children.forEach((c) => c && e.appendChild(c));
  return e;
}
function hudIcon(name, cls = "") {
  return svgEl("svg", { viewBox: "0 0 24 24", class: "i " + cls }, svgEl("path", { d: (HUD_ICONS && HUD_ICONS[name]) || "" }));
}

// --------------------------------------------------------------- preview (like app.slint)

function themeColors(theme) {
  const n = parseInt(theme.accent.slice(1), 16), a = [n >> 16, (n >> 8) & 255, n & 255];
  const rgb = (c, o = 1) => `rgba(${c.map((x) => Math.round(x)).join(",")},${o})`;
  const mul = (k) => a.map((x) => x * k);
  return theme.mode === "light" ? {
    bg: "linear-gradient(180deg,#e0eff7,#f0f7fb 30%,#f0f7fb 70%,#e0eff7)", text: "#08233b", muted: "#547084", accent: rgb(a), accentText: rgb([a[0] * .5, a[1] * .55, a[2] * .6]), amber: "#b06200", green: "#0e8728", track: "#b0c0cb",
    fill: ["rgba(255,255,255,.95)", "rgba(236,246,251,.9)"], on: [rgb(a, .38), rgb(a, .22)], btn: ["#fafdff", "#deebf3"], warm: ["rgba(255,176,32,.38)", "rgba(255,176,32,.22)"], glow: rgb(a, .25),
  } : {
    bg: `linear-gradient(180deg,${rgb(mul(1 / 14))},#01080d 30%,#01080d 70%,${rgb(mul(1 / 14))})`, text: "#f4fbff", muted: "#9fb8c2", accent: rgb(a), accentText: rgb(a), amber: "#ffb020", green: "#2bf53c", track: "#33454e",
    fill: [rgb(mul(.13), .75), "rgba(1,8,13,.8)"], on: [rgb(mul(.36), .92), rgb(mul(.22), .92)], btn: ["rgba(27,50,62,.95)", "rgba(14,28,37,.95)"], warm: ["rgba(92,63,12,.92)", "rgba(56,39,7,.92)"], glow: rgb(a, .45),
  };
}

let gradN = 0;
/** Frame with cut corners. */
function frame(w, hh, kind, C, s) {
  const [cut, m] = kind === "panel" ? [18 * s, 5 * s] : kind === "tile" || kind === "on" ? [13 * s, 5 * s] : [8 * s, 3 * s];
  const poly = (i, c) => `M${i + c} ${i}H${w - i - c}L${w - i} ${i + c}V${hh - i - c}L${w - i - c} ${hh - i}H${i + c}L${i} ${hh - i - c}V${i + c}Z`;
  const fill = { panel: C.fill, tile: C.fill, on: C.on, btn: C.btn, "btn-on": C.on, "btn-warm": C.warm }[kind];
  const strong = kind === "on" || kind.startsWith("btn-");
  const color = kind === "btn-warm" ? C.amber : C.accent, id = "hg" + (++gradN);
  return svgEl("svg", { width: w, height: hh, class: "hud-frame", style: `filter:drop-shadow(0 0 ${(strong ? 5 : 3) * s}px ${C.glow})` },
    svgEl("defs", {}, svgEl("linearGradient", { id, x2: 0, y2: 1 }, svgEl("stop", { offset: 0, "stop-color": fill[0] }), svgEl("stop", { offset: 1, "stop-color": fill[1] }))),
    svgEl("path", { d: poly(m, cut), fill: `url(#${id})`, stroke: color, "stroke-width": (strong ? 2 : 1.3) * s, "stroke-opacity": strong ? 1 : .65 }),
    kind === "panel" ? svgEl("path", { d: poly(m + 6 * s, cut - 2 * s), fill: "none", stroke: color, "stroke-width": 1, "stroke-opacity": .28 }) : null);
}

/** Small helper to lay out texts, icons and frames in pixels inside a box. */
function painter(box, C, s) {
  const px = (v) => v + "px";
  return {
    add: (e) => box.appendChild(e),
    frame: (x, y, w, hh, kind) => { const f = frame(w, hh, kind, C, s); f.style.left = px(x); f.style.top = px(y); box.appendChild(f); },
    icon: (name, x, y, size, color) => { const i = hudIcon(name, "hud-i"); Object.assign(i.style, { left: px(x), top: px(y), width: px(size), height: px(size), stroke: color }); box.appendChild(i); },
    rect: (x, y, w, hh, bg, r = 0, o = 1) => box.appendChild(h("div.hud-abs", { style: { left: px(x), top: px(y), width: px(w), height: px(hh), background: bg, borderRadius: px(r), opacity: o } })),
    text: (t, x, y, w, hh, size, { color = C.text, bold = false, align = "center" } = {}) => box.appendChild(h("div.hud-t", {
      style: { left: px(x), top: px(y), width: px(Math.max(0, w)), height: px(hh), lineHeight: px(hh), fontSize: px(size), color, fontWeight: bold ? 700 : 400, textAlign: align } }, t)),
    toggle(on, x, y, hh) {
      const w = hh * 1.85;
      box.appendChild(h("div.hud-abs", { style: { left: px(x), top: px(y), width: px(w), height: px(hh), borderRadius: px(hh / 2), background: on ? C.accent : C.track, border: `${2 * s}px solid ${on ? C.accent : C.muted}` } }));
      const d = hh - 8 * s;
      this.rect(x + (on ? w - d - 4 * s : 4 * s), y + 4 * s, d, d, "#fff", d);
    },
    gauge(x, y, size, part) {
      const g = svgEl("svg", { viewBox: "-50 -50 100 100", class: "hud-frame", style: `left:${x}px;top:${y}px;width:${size}px;height:${size}px` }, svgEl("circle", { r: 49, fill: "none", stroke: C.accent, "stroke-opacity": .35, "stroke-width": .7 }));
      for (let i = 0; i < 20; i++) {
        const p = (deg, r) => { const a = (deg - 150) * Math.PI / 180; return `${(Math.sin(a) * r).toFixed(2)} ${(-Math.cos(a) * r).toFixed(2)}`; };
        const a = i * 15 + 1.2, b = (i + 1) * 15 - 1.2;
        g.appendChild(svgEl("path", { d: `M${p(a, 47)}A47 47 0 0 1 ${p(b, 47)}L${p(b, 37.5)}A37.5 37.5 0 0 0 ${p(a, 37.5)}Z`, fill: C.accent, "fill-opacity": i < part * 20 ? 1 : .22 }));
      }
      box.appendChild(g);
    },
    heading(t, x, y, w) {
      this.rect(x, y + 40 * s, w, 1, C.muted, 0, .6);
      this.rect(x, y + 38 * s, Math.min(56 * s, w * .3), 5 * s, C.accent, 2 * s);
      this.text(t, x + 6 * s, y, w - 12 * s, 36 * s, 25 * s, { bold: true, align: "left" });
    },
  };
}

const clamp = (v, a, b) => Math.min(Math.max(v, a), b);

let measurer = null;
const textWidth = (t, size, bold) => { measurer = measurer || document.createElement("canvas").getContext("2d"); measurer.font = `${bold ? 700 : 400} ${size}px "Wally Sans"`; return measurer.measureText(t).width; };

/** Draws a widget with sample values. W and H in pixels of the tablet screen. */
function drawTile(box, w, W, H, C, s) {
  const p = painter(box, C, s), b = w.bind || {}, title = w.title || "";
  const range = b.min != null && b.max != null && b.max > b.min;
  const ic = w.icon || { button: "press", switch: "power", sensor: "gauge", climate: "thermo", lock: "lock", camera: "camera", tabletcam: "tablet" }[w.type];
  if (w.type === "panel") {
    p.frame(0, 0, W, H, "panel");
    if (title) p.heading(title, 24 * s, 16 * s, W - 48 * s);
  } else if (w.type === "button") {
    const wide = W > H * 1.6, i = Math.min(W * .5, H * (wide ? .5 : .4)), fs = clamp(Math.min(H * .17, W * .12), 17 * s, 30 * s);
    p.frame(0, 0, W, H, "tile");
    const bare = w.no_icon, row = wide || bare, lead = wide && !bare;
    if (!bare) p.icon(ic, wide ? H * .24 : (W - i) / 2, wide ? (H - i) / 2 : H * .16, i, C.accentText);
    const x = lead ? H * .24 + i + 14 * s : 8 * s, age = w.age && !["page", "reboot", "poweroff"].includes(b.action);
    if (age) p.text("pressed 12 s ago", x, row ? H / 2 + fs * .6 - 8 * s : H * .78, W - x - 12 * s, 20 * s, 15 * s, { color: C.muted, align: lead ? "left" : "center" });
    p.text(title, x, row ? (age ? -10 * s : 0) : H * (age ? .56 : .62), W - x - 12 * s, row ? H : H * .26, fs, { bold: true, align: lead ? "left" : "center" });
  } else if (w.type === "switch") {
    const wide = W > H * 1.6, bare = w.no_icon, i = bare ? 0 : Math.min(W * .4, H * (wide ? .4 : w.plain ? .38 : .33)), fs = clamp(Math.min(H * .15, W * (wide ? .068 : .11)), 17 * s, 28 * s), tg = clamp(H * (wide ? .28 : .17), 22 * s, 42 * s);
    const state = w.age ? "on for 12 s" : "on", gap = bare ? 0 : wide ? 12 * s : H * .05;
    p.frame(0, 0, W, H, "on");
    // without the toggle, icon and texts form one block, centred in the tile
    const pw = Math.min(Math.max(textWidth(title, fs, true), textWidth(state, fs * .78)) + 2, W - i - gap - 28 * s);
    const left = w.plain ? (W - i - gap - pw) / 2 : H * .15, top = (H - i - gap - fs * 2.5) / 2;
    if (!bare) p.icon(ic, wide ? left : (W - i) / 2, wide ? (H - i) / 2 : w.plain ? top : H * .09, i, C.accentText);
    const x = wide ? left + i + (bare ? 0 : 12 * s) : 8 * s, tw = wide ? (w.plain ? pw : W - x - tg * 1.85 - 28 * s) : W - 16 * s, align = wide && !w.plain ? "left" : "center";
    p.text(title, x, wide ? H / 2 - fs * 1.35 : w.plain ? top + i + gap : H * (bare ? .2 : .45), tw, fs * 1.35, fs, { bold: true, align });
    if (!w.plain) p.toggle(true, wide ? W - tg * 1.85 - 18 * s : (W - tg * 1.85) / 2, wide ? (H - tg) / 2 : H * (bare ? .43 : .64), tg);
    p.text(state, x, wide ? H / 2 + fs * .05 : w.plain ? top + i + gap + fs * 1.35 : H * (bare ? .68 : .83), tw, fs * 1.15, fs * .78, { color: C.accentText, align });
  } else if (w.type === "sensor") {
    const wide = W > H * 1.35, solo = w.no_icon && !range, row = wide || solo, lift = w.age && row ? 9 * s : 0, ch = H - (w.age && !row ? 22 * s : 0), i = solo ? 0 : range ? Math.min(W * .62, ch * (wide ? .78 : .5)) : Math.min(W * .4, ch * (wide ? .44 : .3));
    const fs = clamp(Math.min(ch * (solo ? .3 : .24), W * (solo ? .17 : .13)), 22 * s, 54 * s), ts = clamp(fs * .55, 16 * s, 24 * s), x = wide && !solo ? H * .14 + i + 12 * s : 8 * s, align = wide && !solo ? "left" : "center";
    p.frame(0, 0, W, H, "tile");
    const ii = range ? i * .42 : i;
    if (range) p.gauge(wide ? H * .14 : (W - i) / 2, wide ? (H - i) / 2 : ch * .06, i, .6);
    if (!w.no_icon) p.icon(ic, wide ? H * .14 + (i - ii) / 2 : (W - ii) / 2, wide ? (H - ii) / 2 : ch * (range ? .06 : .1) + (i - ii) / 2, ii, C.accentText);
    const mid = range ? b.min + (b.max - b.min) * .6 : 21.5;
    const val = mid.toFixed(b.precision ?? (b.unit === "°C" || !range ? 1 : 0)); // the tablet always uses a dot
    p.text(val + (b.unit ? " " + b.unit : ""), x, row ? H / 2 - (fs + ts) * .65 - lift : ch * .58 - fs * .1, W - x - 10 * s, fs * 1.25, fs, { bold: true, align });
    const ny = row ? H / 2 + (fs - ts) * .6 - lift : ch * .8;
    if (w.age) p.text("12 s ago", x, ny + ts * 1.3 - s, W - x - 10 * s, 17 * s, 14 * s, { color: C.muted, align });
    p.text(title, x, ny, W - x - 10 * s, ts * 1.3, ts, { color: C.muted, align });
  } else if (w.type === "lock") {
    const pad = 16 * s, bt = clamp(H * .34, 40 * s, 72 * s), btns = lockButtons(w), n = btns.length, i = Math.min(H - (n ? bt + 3 * pad : 2 * pad), 80 * s), gap = pad * .6, bw = (W - 2 * pad - Math.max(n - 1, 0) * gap) / Math.max(n, 1);
    p.frame(0, 0, W, H, "tile");
    const lx = w.no_icon ? pad * 1.4 : pad * 2 + i;
    if (!w.no_icon) p.icon(ic, pad * 1.4, pad, i, C.accentText);
    p.text(title, lx, pad + i / 2 - 28 * s, W - lx - pad, 30 * s, 24 * s, { bold: true, align: "left" });
    p.text(w.age ? "locked for 12 s" : "locked", lx, pad + i / 2 + 2 * s, W - lx - pad, 26 * s, 20 * s, { color: C.accentText, align: "left" });
    btns.forEach((t, k) => { const x = pad + k * (bw + gap); p.frame(x, H - bt - pad, bw, bt, "btn"); p.text(t, x, H - bt - pad, bw, bt, Math.min(22 * s, bw * .2), { bold: true }); });
  } else if (w.type === "camera" || w.type === "tabletcam") {
    const pad = 10 * s, iw = W - 2 * pad, ih = H - 2 * pad, bar = Math.min(40 * s, H * .24), z = Math.min(iw, ih) * .3, live = b.refresh == null, img = CAM_SHOTS[b.camera];
    p.frame(0, 0, W, H, "tile");
    if (img) p.add(h("img.hud-abs", { src: img, draggable: "false", style: { left: pad + "px", top: pad + "px", width: iw + "px", height: ih + "px", objectFit: "cover", borderRadius: 8 * s + "px" } }));
    else p.icon(ic, (W - z) / 2, pad + (ih - bar - z) / 2, z, C.muted);
    p.rect(pad, H - pad - bar, iw, bar, "rgba(0,0,0,.63)");
    p.text(title, pad + 12 * s, H - pad - bar, iw - (live ? 108 : w.age ? 120 : 24) * s, bar, Math.min(21 * s, bar * .55), { bold: true, align: "left", color: "#fff" });
    if (w.age && !live) p.text("3 s ago", W - pad - 104 * s, H - pad - bar, 92 * s, bar, Math.min(16 * s, bar * .45), { align: "right", color: "#fff" });
    if (live) { p.rect(W - pad - 82 * s, H - pad - bar / 2 - 5 * s, 10 * s, 10 * s, "#ff4d4d", 9); p.text("LIVE", W - pad - 66 * s, H - pad - bar, 56 * s, bar, 17 * s, { bold: true, align: "left", color: "#fff" }); }
  } else if (w.type === "climate") {
    const pad = 20 * s, modes = b.modes || [], fans = b.fan_modes || [], target = !!b.target_command_topic || !b.uid;
    const full = W >= 300 * s && H >= 230 * s, sm = full && modes.length > 0 && H >= 300 * s, sf = full && fans.length > 0 && H >= (sm ? 380 : 300) * s;
    const btn = (x, y, bw, bh, i, t, kind = "btn", fs = 22 * s) => {
      p.frame(x, y, bw, bh, kind);
      const z = Math.min(bh * (t ? .46 : .55), bw * .5);
      if (i) p.icon(i, x + (bw - z) / 2, y + (t ? bh * .12 : (bh - z) / 2), z, kind === "btn-warm" ? C.amber : C.text);
      if (t) p.text(t, x + 4, y + (i ? bh * .6 : 0), bw - 8, i ? bh * .32 : bh, fs, { bold: true });
    };
    p.frame(0, 0, W, H, "panel");
    if (full) {
      const by = 66 * s, bh = H - by - (sm ? 98 * s : 0) - (sf ? 66 * s : 0) - 16 * s, roomy = W >= 520 * s && range, g = Math.min(bh, W * .24);
      const rx = roomy ? W * .52 : pad, rw = W - rx - pad, st = Math.min(bh * .6, 72 * s, rw * .26);
      p.heading(title, pad, 12 * s, W - 2 * pad);
      p.text(roomy ? "Heat" : "Heat · 21.5 °C", W * .5, 14 * s, W * .5 - pad - 4 * s, 32 * s, 19 * s, { color: C.amber, align: "right" });
      if (w.age) p.text("12 s ago", W * .5, 55 * s, W * .5 - pad - 4 * s, 20 * s, 15 * s, { color: C.muted, align: "right" });
      if (roomy) {
        p.gauge(pad, by + (bh - g) / 2, g, .58);
        if (!w.no_icon) p.icon(ic, pad + g * .29, by + (bh - g * .42) / 2, g * .42, C.amber);
        const tx = pad + g + 6 * s, tw = rx - tx - 6 * s;
        p.text("21.5 °C", tx, by + bh / 2 - 34 * s, tw, 44 * s, Math.min(36 * s, tw * .24), { bold: true });
        p.text("room", tx, by + bh / 2 + 12 * s, tw, 24 * s, 18 * s, { color: C.muted });
      }
      if (target) {
        btn(rx, by + (bh - st) / 2, st, st, "minus"); btn(rx + rw - st, by + (bh - st) / 2, st, st, "plus");
        p.text("22.0 °C", rx + st, by, rw - 2 * st, bh - 14 * s, Math.min(46 * s, (rw - 2 * st) * .235), { bold: true });
        p.text("set", rx + st, by + bh / 2 + 18 * s, rw - 2 * st, 24 * s, 17 * s, { color: C.muted });
      }
      const x0 = pad - 4 * s, w0 = W - 2 * x0;
      if (sm) modes.forEach((m, i) => { const bw = w0 / modes.length - 4 * s; btn(x0 + i * w0 / modes.length + 2 * s, H - (sf ? 66 * s : 0) - 104 * s, bw, 90 * s, MODE_ICON[m] || "auto", MODE_LABEL[m] || m, m === "heat" ? "btn-warm" : "btn", Math.min(18 * s, bw * .2)); });
      if (sf) {
        p.text("Fan", x0 + 4 * s, H - 72 * s, 90 * s, 56 * s, 19 * s, { color: C.muted, align: "left" });
        const f0 = w0 - 94 * s;
        fans.forEach((m, i) => { const bw = f0 / fans.length - 4 * s; btn(x0 + 94 * s + i * f0 / fans.length + 2 * s, H - 72 * s, bw, 56 * s, null, MODE_LABEL[m] || m, i === 0 ? "btn-on" : "btn", Math.min(19 * s, bw * .2)); });
      }
    } else {
      const cb = Math.min(H * .3, 60 * s), y = H - cb - 14 * s;
      if (w.age) p.text("12 s ago", 10 * s, H * .22, W - 20 * s, H * .11, Math.min(15 * s, H * .0935), { color: C.muted });
      p.text(title, 10 * s, H * (w.age ? .05 : .08), W - 20 * s, H * .18, Math.min(24 * s, H * .144), { bold: true });
      p.text("21.5 °C", 10 * s, H * (w.age ? .32 : .27), W - 20 * s, H * (w.age ? .26 : .3), Math.min(44 * s, H * (w.age ? .208 : .24), (W - 20 * s) * .2), { bold: true, color: C.amber });
      if (target) {
        btn(14 * s, y, W * .28, cb, "minus"); btn(W * .72 - 14 * s, y, W * .28, cb, "plus");
        p.text("22.0°", W * .3, y, W * .4, cb, Math.min(26 * s, W * .104), { bold: true, color: C.accentText });
      }
    }
  }
}

// --------------------------------------------------------------- page

async function pageComposer(root) {
  const [cfg, st, saved, cam, webcam] = await Promise.all([loadGuiConfig(), GET("/gui/state"), GET("/gui/layout"), GET("/gui/cameras"), GET("/webcam"),
    // the fonts are needed at once: the texts to centre are measured with them
    document.fonts.load('700 20px "Wally Sans"').catch(() => {}), document.fonts.load('400 20px "Wally Sans"').catch(() => {}),
    HUD_ICONS ? null : fetch("hud/icons.json").then((r) => r.json()).then((j) => { HUD_ICONS = j; })]);
  const screen = (st.state && st.state.screen) || {};
  const big = Math.max(screen.width || 0, screen.height || 0) || 1280, small = Math.min(screen.width || 0, screen.height || 0) || 800;

  if (!DRAFT || !DRAFT.dirty) DRAFT = { layout: Object.assign(emptyLayout(), saved.layout), // fills in the missing fields
    revision: saved.revision, dirty: false, undo: [], redo: [], page: DRAFT ? DRAFT.page : 0, orient: DRAFT ? DRAFT.orient : (screen.height > screen.width ? "port" : "land") };
  const D = DRAFT;
  let devices = saved.devices || { entities: [], ignored: {}, time: "" };
  let heard = [];              // topics listened to
  const own = (webcam.state || {}).cameras || [];   // cameras of the tablet itself
  let cameras = cam.cameras;   // without passwords: the tablet never sends them back
  let sel = null;              // id of the selected widget
  let scale = 1;

  const ip = /^[\d.]+$/.test(location.hostname) ? location.hostname : "xxx.xxx.xxx.xxx"; // only for the preview
  document.fonts.load("700 28px 'Wally Sans'").then(() => renderScreen()).catch(() => {}); // the title must be measured with the right font

  root.classList.add("wide");
  window.onbeforeunload = () => D.dirty ? true : undefined;
  onLeave(() => { root.classList.remove("wide"); window.onbeforeunload = null; });

  // --- data access
  const L = () => D.layout;
  const page = () => { D.page = clamp(D.page, 0, Math.max(0, L().pages.length - 1)); return L().pages[D.page]; };
  const grid = (o = D.orient) => L().grid[o];
  const widget = (id = sel) => page() && page().widgets.find((w) => w.id === id);
  const dims = () => D.orient === "land" ? [big, small] : [small, big];

  // --- undo / redo: a copy of the layout is kept before every change
  let lastKey = null;
  function change(fn, key = null) {
    // consecutive changes to the same field (key) count as one
    if (!key || key !== lastKey) { D.undo.push(JSON.stringify(L())); if (D.undo.length > 100) D.undo.shift(); }
    lastKey = key; D.redo = []; D.dirty = true;
    fn();
    bar();
  }
  function step(from, to) {
    if (!from.length) return;
    to.push(JSON.stringify(L())); D.layout = JSON.parse(from.pop()); D.dirty = true; lastKey = null;
    if (!widget()) sel = null;
    renderAll();
  }

  // --- positions
  const overlap = (a, b) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
  const inside = (a, b) => a.x >= b.x && a.y >= b.y && a.x + a.w <= b.x + b.w && a.y + a.h <= b.y + b.h;
  const fits = (r, o = D.orient) => r.x >= 0 && r.y >= 0 && r.x + r.w <= grid(o)[0] && r.y + r.h <= grid(o)[1];
  /** Free if it fits in the screen and does not cover other widgets (panels may stay underneath). */
  function free(pg, type, r, o = D.orient, skip = []) {
    return fits(r, o) && !pg.widgets.some((w) => w[o] && !skip.includes(w.id) && (w.type === "panel") === (type === "panel") && overlap(w[o], r));
  }
  function firstFree(pg, type, [w, hh], o) {
    const [gw, gh] = grid(o); w = Math.min(w, gw); hh = Math.min(hh, gh);
    for (let y = 0; y + hh <= gh; y++) for (let x = 0; x + w <= gw; x++) if (free(pg, type, { x, y, w, h: hh }, o)) return { x, y, w, h: hh };
    return null;
  }
  /** Like firstFree, but shrinks down to the minimum size if needed. */
  function place(pg, type, o) {
    const { size, min } = WIDGETS[type];
    for (const k of [1, .75, .5, 0]) {
      const r = firstFree(pg, type, size.map((v, i) => Math.max(min[i], Math.round(v * k))), o);
      if (r) return r;
    }
    return null;
  }

  // --- creation
  const needsConfirm = (e) => e.kind !== "sensor" && e.kind !== "climate" && (e.kind === "button" || e.kind === "lock" || (cfg.ui.confirm_devices || []).some((x) => x && e.device.startsWith(x)));
  function guessIcon(e) {
    const t = `${e.name} ${e.device} ${e.bind.unit || ""}`.toLowerCase();
    const rules = [["luce|lamp|light", "lamp"], ["pompa|circolatore|flow", "pump"], ["umid|%", "drop"], ["energ|kwh", "chart"], ["power|current|volt|frequen|potenza| w$| kw$| a$", "bolt"], ["temp|°c", "thermo"], ["riavvia|restart|reboot", "reboot"], ["garage", "garage"], ["ventil|fan ", "fan"], ["ore|hour", "clock"]];
    if (e.kind === "climate" || e.kind === "lock") return "";
    const r = rules.find(([re]) => new RegExp(re).test(t));
    return r ? r[1] : e.kind === "switch" ? "plug" : "";
  }
  const titleOf = (e) => (cfg.ui.names || {})[e.uid] || (["Fancoil", "Lock", "Relay", "Riavvia", "Restart"].includes(e.name) ? e.device.replace(/^EE_/, "").replace(/_[a-z0-9]{8}$/, "").replace(/_/g, " ").trim() : e.name);
  function bindTo(w, e) {
    w.bind = clone(e.bind); w.disc = clone(e.bind);
    if (!w.title || w.title === WIDGETS[w.type].name) w.title = titleOf(e);
    if (!w.icon) w.icon = guessIcon(e);
    if (needsConfirm(e)) w.confirm = true;
    if (w.type === "lock" && !w.labels && LANG !== "en") w.labels = Object.fromEntries(LOCK_BUTTONS);
  }
  function make(type, e) {
    const w = { id: newId(), type, title: e ? "" : WIDGETS[type].name, icon: "", confirm: false, bind: {} };
    if (type === "camera") {
      const c = e || (cameras.length === 1 ? cameras[0] : null);
      if (c) { w.title = c.name; w.bind.camera = c.id; }
      w.bind.audio = "full";
    } else if (type === "tabletcam") {
      if (own.length) Object.assign(w.bind, own.some((c) => c.id === "front") ? { camera: "front", mirror: true } : { camera: own[0].id });
    } else if (e && e.system) Object.assign(w, { title: e.name, icon: e.icon, confirm: true, bind: { action: e.system } });
    else if (e) bindTo(w, e);
    return w;
  }
  function addWidget(type, e, at) {
    const pg = page(), other = D.orient === "land" ? "port" : "land";
    const r = at || place(pg, type, D.orient);
    if (!r) return toast(t("There is no room in this tab: free some space or create another one"), "err");
    const w = make(type, e);
    w[D.orient] = r;
    const o = place(pg, type, other);
    if (o) w[other] = o;
    change(() => pg.widgets.push(w));
    sel = w.id;
    renderAll();
    if (!o) toast(t("There is no room in the other orientation: the widget will not be shown there"), "info");
  }

  // ------------------------------------------------------------- structure
  const elBar = h("div.cmp-bar"), elPages = h("div.cmp-pages"), elPalette = h("div.cmp-side"), elProps = h("div.cmp-side.cmp-props");
  const elStage = h("div.cmp-stage"), elScreen = h("div.cmp-screen"), elHidden = h("div.cmp-hidden");
  const topics = h("datalist#cmp-topics");
  elStage.appendChild(elScreen);
  root.replaceChildren(h("div.cmp", elBar, elPages, h("div.cmp-body", elPalette, h("div.cmp-center", elStage, elHidden), elProps), topics));

  // ------------------------------------------------------------- toolbar
  // Title and colour are created only once: recreating them while typing would lose the cursor.
  const group = () => h("div", { style: { display: "contents" } });
  const barLeft = group(), barMode = group(), barRight = group();
  const barTitle = input({ title: t("Title at the top left"), style: { width: "130px", height: "36px" }, oninput: (e) => { change(() => L().title = e.target.value, "title"); renderScreen(); } });
  const barColor = h("input.cmp-color", { type: "color", title: t("Colour of the borders"), oninput: (e) => { change(() => L().theme.accent = e.target.value, "accent"); renderScreen(); } });
  elBar.replaceChildren(barLeft, barTitle, barMode, barColor, barRight);
  function bar() {
    const b = (ic, title, fn, off) => h("button.btn.icon", { title, disabled: off, onclick: fn }, icon(ic));
    const theme = L().theme;
    barLeft.replaceChildren(
      segmented([["land", t("Landscape")], ["port", t("Portrait")]], D.orient, (v) => { D.orient = v; renderAll(); }),
      b("undo", t("Undo (Ctrl+Z)"), () => step(D.undo, D.redo), !D.undo.length),
      b("redo", t("Redo (Ctrl+Y)"), () => step(D.redo, D.undo), !D.redo.length));
    if (barTitle.value !== L().title) barTitle.value = L().title;
    barMode.replaceChildren(segmented([["dark", t("Dark")], ["light", t("Light")]], theme.mode, (v) => { change(() => theme.mode = v); renderScreen(); }));
    if (barColor.value !== theme.accent) barColor.value = theme.accent;
    barRight.replaceChildren(...[
      h("span.spacer"),
      h("button.btn", { onclick: (e) => shot(e.currentTarget), title: t("Real image of the tablet screen") }, icon("tablet"), t("Real screen")),
      D.dirty ? h("button.btn", { onclick: discard }, t("Discard changes")) : null,
      h("button.btn.primary", { disabled: !D.dirty, onclick: (e) => save(e.currentTarget) }, icon("check"), D.dirty ? t("Save to the tablet") : t("Saved"))].filter(Boolean));
  }
  async function save(btn) {
    const send = (force) => busy(btn, () => fetch("/api/gui/layout", { method: "POST", headers: { "Content-Type": "application/json", "X-Lang": LANG }, body: JSON.stringify({ layout: L(), revision: force ? undefined : D.revision }) })
      .catch(() => { throw new Error(t("Tablet unreachable")); })
      .then(async (r) => { const j = await r.json(); if (r.status === 409) return { conflict: true }; if (!r.ok) throw new Error(j.error); return j; }));
    let r = await send(false);
    if (r.conflict) {
      if (!await confirmBox(t("Layout changed elsewhere"), t("Another window saved a different layout after you opened this page. Do you want to replace it with yours?"), t("Replace"))) return;
      r = await send(true);
    }
    D.revision = r.revision; D.dirty = false; bar();
    toast(t("Saved: the tablet updates by itself"));
  }
  async function discard() {
    if (!await confirmBox(t("Discard the changes?"), t("You go back to the last layout saved on the tablet."), t("Discard"))) return;
    DRAFT = null; route();
  }
  async function shot(btn) {
    const url = await busy(btn, async () => {
      const r = await fetch("/api/gui/screenshot", { method: "POST", headers: { "X-Lang": LANG } });
      if (!r.ok) throw new Error((await r.json()).error);
      return URL.createObjectURL(await r.blob());
    });
    await modal({ title: t("Tablet screen"), wide: true, iconName: "tablet", body: h("div", h("img.cmp-shot", { src: url }), D.dirty ? h("div.hint", t("Changes not saved yet are not shown.")) : null), actions: [{ label: t("Close"), kind: "primary" }] });
    URL.revokeObjectURL(url);
  }

  // ------------------------------------------------------------- tabs
  function renderPages() {
    elPages.replaceChildren(
      ...L().pages.map((p, i) => h("button.cmp-tab" + (i === D.page ? ".on" : ""), { onclick: () => { D.page = i; sel = null; renderAll(); } }, hudIcon(p.icon || "layers"), p.name)),
      h("button.btn.sm", { onclick: () => { change(() => L().pages.push({ name: uniqueName(t("Tab")), icon: "layers", widgets: [] })); D.page = L().pages.length - 1; sel = null; renderAll(); } }, icon("plus"), t("Tab")),
      h("span.spacer"),
      h("button.btn.sm", { onclick: autoCreate, title: t("One tab for each area, with all the devices found") }, icon("app"), t("Create from devices")));
  }
  function uniqueName(base) {
    const names = L().pages.map((p) => p.name);
    let n = base, i = 2;
    while (names.includes(n)) n = `${base} ${i++}`;
    return n;
  }
  async function autoCreate() {
    const list = devices.entities.filter((e) => e.online !== false);
    if (!list.length) return toast(t("First press «Search devices»"), "err");
    const empty = L().pages.every((p) => !p.widgets.length);
    if (!empty && !await confirmBox(t("Create the tabs from the devices?"), t("New tabs will be added, one for each area. The existing ones do not change."), t("Add"), "primary")) return;
    const order = ["climate", "lock", "switch", "button", "sensor"], areas = {}, other = t("Other");
    list.forEach((e) => (areas[e.area || other] = areas[e.area || other] || []).push(e));
    let missing = 0;
    change(() => {
      if (empty) L().pages = [];
      for (const area of Object.keys(areas).sort()) {
        let pg = null;
        const add = () => { pg = { name: uniqueName(area), icon: "layers", widgets: [] }; L().pages.push(pg); };
        for (const e of areas[area].sort((a, b) => order.indexOf(a.kind) - order.indexOf(b.kind) || (a.device + a.name).localeCompare(b.device + b.name))) {
          if (!pg) add();
          // it must fit in both orientations, otherwise another tab is opened
          let r = ["land", "port"].map((o) => firstFree(pg, e.kind, WIDGETS[e.kind].size, o));
          if (r.includes(null)) {
            if (L().pages.length >= 24) { missing++; continue; }
            add(); r = ["land", "port"].map((o) => firstFree(pg, e.kind, WIDGETS[e.kind].size, o));
          }
          pg.widgets.push(Object.assign(make(e.kind, e), { land: r[0], port: r[1] }));
        }
      }
    });
    D.page = empty ? 0 : D.page; sel = null; renderAll();
    toast(missing ? t("Tabs created; {n} devices did not fit", { n: missing }) : t("Tabs created: now you can arrange them"), "info");
  }

  // ------------------------------------------------------------- left column
  const search = input({ placeholder: t("Filter…"), style: { height: "34px" }, oninput: () => renderDevices() });
  const devList = h("div.cmp-devs");
  function renderPalette() {
    elPalette.replaceChildren(
      h("h3", t("Widgets")), h("div.hint", t("Drag them onto the screen, or tap them to add them")),
      h("div.cmp-pal", Object.entries(WIDGETS).filter(([t]) => t !== "tabletcam" || own.length).map(([t, d]) => dragSource(h("div.cmp-item", { title: d.help }, hudIcon(d.icon), d.name), t))),
      h("h3", t("System")),
      h("div.cmp-pal", SYSTEM.map((d) => dragSource(h("div.cmp-item", { title: d.help }, hudIcon(d.icon), d.name), "button", d))),
      h("h3", t("Cameras")),
      ...cameras.map((c) => dragSource(h("div.cmp-dev", { title: t("Drag it onto the screen") }, h("span.grow", c.name),
        h("button.btn.icon.sm", { title: t("Edit"), onpointerdown: (e) => e.stopPropagation(), onclick: () => editCamera(c) }, icon("edit"))), "camera", c)),
      h("button.btn.sm", { onclick: () => editCamera(null) }, icon("plus"), t("Add camera")),
      h("h3", t("Devices")),
      h("button.btn.sm", { onclick: (e) => scan(e.currentTarget) }, icon("search"), t("Search devices")),
      h("div.hint", devices.time ? t("Last search: {when} · {n} entities", { when: devices.time, n: devices.entities.length }) : t("No search done yet")),
      ...(saved.devices_old ? [h("div.alert.warn", icon("alert"), t("This list was made by an earlier version: search again before adding devices, or some commands will be missing."))] : []),
      search, devList);
    renderDevices();
    fillTopics();
  }
  function renderDevices() {
    const q = search.value.toLowerCase(), used = new Set(L().pages.flatMap((p) => p.widgets.map((w) => w.bind && w.bind.uid))), by = {};
    devices.entities.filter((e) => !q || `${e.name} ${e.device} ${e.area}`.toLowerCase().includes(q)).forEach((e) => (by[e.device] = by[e.device] || []).push(e));
    devList.replaceChildren(...Object.keys(by).sort().map((d) => h("div", h("h4", d, by[d][0].area ? ` · ${by[d][0].area}` : "", by[d][0].online === false ? h("span.badge.warn", t("not answering")) : null),
      by[d].map((e) => dragSource(h("div.cmp-dev" + (used.has(e.uid) ? ".used" : ""), { title: used.has(e.uid) ? t("Already used in the layout") : e.model }, h("span.kind." + e.kind, WIDGETS[e.kind].name), e.name), e.kind, e)))));
  }
  function fillTopics() {
    const set = new Set(heard.map((t) => t.topic));
    devices.entities.forEach((e) => Object.entries(e.bind).forEach(([k, v]) => { if (k.endsWith("_topic")) set.add(v); }));
    topics.replaceChildren(...[...set].sort().map((t) => h("option", { value: t })));
  }
  async function scan(btn) {
    const r = await busy(btn, () => POST("/gui/discover"));
    devices = r; saved.devices_old = false;
    renderPalette(); renderProps();
    const ign = Object.entries(r.ignored).map(([k, n]) => `${n} ${k}`).join(", ");
    toast(t("Found {n} entities", { n: r.entities.length }) + (ign ? t(". Types not handled yet: {list}", { list: ign }) : ""));
    await compare();
  }
  /** Compares what the devices declare now with what they declared when they were chosen. */
  async function compare() {
    const now = Object.fromEntries(devices.entities.map((e) => [e.uid, e])), diffs = [];
    L().pages.forEach((p) => p.widgets.forEach((w) => {
      const e = w.disc && now[w.disc.uid];
      if (!e) return;
      const keys = [...new Set([...Object.keys(w.disc), ...Object.keys(e.bind)])].filter((k) => JSON.stringify(w.disc[k]) !== JSON.stringify(e.bind[k]));
      if (keys.length) diffs.push({ p, w, e, keys });
    }));
    if (!diffs.length) return;
    const show = (v) => v == null ? "—" : String(v);
    const ok = await modal({ title: diffs.length === 1 ? t("1 widget to update") : t("{n} widgets to update", { n: diffs.length }), wide: true, iconName: "refresh",
      body: h("div", h("p", t("These devices now declare different data. The fields you changed by hand, if they are not in the list, stay as they are.")),
        diffs.map(({ p, w, e, keys }) => h("div.mt", h("b", `${p.name} · ${w.title}`), keys.map((k) => h("div.mono", `${k}: ${show(w.disc[k])} → ${show(e.bind[k])}`))))),
      actions: [{ label: t("Leave as it is"), value: false }, { label: t("Update"), kind: "primary", value: true }] });
    if (!ok) return;
    change(() => diffs.forEach(({ w, e, keys }) => {
      keys.forEach((k) => { if (e.bind[k] === undefined) delete w.bind[k]; else w.bind[k] = clone(e.bind[k]); });
      w.disc = clone(e.bind);
    }));
    renderAll();
    toast(t("Updated: remember to save"), "info");
  }

  // ------------------------------------------------------------- screen
  const cell = () => { const [W, H] = dims(), s = small / 800, [gw, gh] = grid(); return { s, x0: 10 * s, y0: 92 * s, cw: (W - 20 * s) / gw, ch: (H - 196 * s) / gh }; };
  function position(el, r) {
    const { s, x0, y0, cw, ch } = cell(), pad = 3 * s;
    const box = [x0 + r.x * cw + pad, y0 + r.y * ch + pad, r.w * cw - 2 * pad, r.h * ch - 2 * pad];
    ["left", "top", "width", "height"].forEach((k, i) => { el.style[k] = box[i] + "px"; });
    return box;
  }
  function renderScreen() {
    const [W, H] = dims(), { s, x0, y0, cw, ch } = cell(), C = themeColors(L().theme), pg = page();
    const avail = Math.max(300, elStage.clientWidth - 2);
    scale = Math.min(avail / W, Math.max(420, window.innerHeight - 250) / H, 1.25);
    elStage.style.height = H * scale + "px";
    Object.assign(elScreen.style, { width: W + "px", height: H + "px", transform: `scale(${scale})`, left: Math.max(0, (avail - W * scale) / 2) + "px", background: C.bg, fontFamily: "'Wally Sans'" });
    elScreen.replaceChildren();
    const p = painter(elScreen, C, s);
    // top bar
    p.frame(10 * s, 10 * s, W - 20 * s, 76 * s, "panel");
    p.rect(10 * s + (W - 20 * s) * .26, 77 * s, (W - 20 * s) * .48, 4 * s, C.accent, 2 * s);
    p.icon("home", 36 * s, 27 * s, 40 * s, C.accentText);
    p.rect(90 * s, 30 * s, 1, 34 * s, C.muted);
    const title = h("div.hud-t", { style: { left: 106 * s + "px", top: 10 * s + "px", maxWidth: W * (W < 1000 * s ? .2 : .3) + "px", height: 72 * s + "px", lineHeight: 72 * s + "px", fontSize: 28 * s + "px", fontWeight: 700, color: C.text } }, L().title || "HOME");
    elScreen.appendChild(title);
    const ipX = 106 * s + title.offsetWidth + 14 * s;
    p.rect(ipX, 30 * s, 1, 34 * s, C.muted);
    p.text(ip, ipX + 14 * s, 10 * s, 170 * s, 72 * s, (W < 1000 * s ? 18 : 20) * s, { color: C.muted, align: "left" });
    // from the right, with sample values: connection, battery, Wi-Fi, Bluetooth, clock
    const gap = (W < 1000 * s ? 10 : 14) * s, onlineW = textWidth("Online", 20 * s) + 2;
    let x = W - 36 * s - onlineW;
    p.text("Online", x, 10 * s, onlineW, 72 * s, 20 * s);
    p.rect(x -= gap + 14 * s, 39 * s, 14 * s, 14 * s, "#2bf53c", 9);
    x -= gap + 62 * s;
    p.rect(x, 31 * s, 56 * s, 30 * s, C.green, 6 * s);
    p.rect(x + 2 * s, 33 * s, 52 * s, 26 * s, L().theme.mode === "light" ? "#f4f9fc" : "#020f16", 4 * s);
    p.rect(x + 4 * s, 35 * s, 48 * s, 22 * s, C.green, 3 * s, .4);
    p.rect(x + 57 * s, 40 * s, 4 * s, 12 * s, C.green, 1 * s);
    p.text("100%", x, 31 * s, 56 * s, 30 * s, 17 * s, { bold: true });
    p.icon("wifi", x -= gap + 30 * s, 31 * s, 30 * s, C.text);
    p.icon("bluetooth", x -= gap + 30 * s, 31 * s, 30 * s, C.accentText);
    const clockW = textWidth("18:42", 34 * s, true) + 2;
    p.text("18:42", x - gap - clockW, 10 * s, clockW, 72 * s, 34 * s, { bold: true });
    // grid
    const gridEl = h("div.cmp-grid", { style: { left: x0 + "px", top: y0 + "px", width: W - 2 * x0 + "px", height: H - 196 * s + "px", backgroundSize: `${cw}px ${ch}px`, color: C.muted } });
    gridEl.style.setProperty("--grid-line", 1 / scale + "px"); // always one pixel, even with the preview scaled down
    elScreen.appendChild(gridEl);
    // widgets: panels first
    [...pg.widgets].sort((a, b) => (b.type === "panel") - (a.type === "panel")).forEach((w) => {
      if (!w[D.orient]) return;
      const el = h("div.cmp-w" + (w.id === sel ? ".sel" : ""), { "data-id": w.id });
      const [, , bw, bh] = position(el, w[D.orient]);
      drawTile(el, w, bw, bh, C, s);
      if (problem(w)) el.appendChild(h("div.cmp-warn", { title: problem(w) }, "!"));
      if (w.id === sel) el.appendChild(h("div.cmp-handle", { title: t("Resize") }));
      el.addEventListener("pointerdown", (e) => startMove(e, w, e.target.classList.contains("cmp-handle")));
      elScreen.appendChild(el);
    });
    if (!pg.widgets.length) elScreen.appendChild(h("div.cmp-empty", { style: { color: C.muted, fontSize: 24 * s + "px" } }, t("Empty tab: drag a widget or a device here")));
    // tab bar
    const n = L().pages.length, tw = Math.max((W - 40 * s) / n, 190 * s), y = H - 98 * s;
    p.frame(10 * s, y, W - 20 * s, 88 * s, "panel");
    const nav = h("div.hud-abs", { style: { left: 20 * s + "px", top: y + "px", width: W - 40 * s + "px", height: 88 * s + "px", overflow: "hidden" } });
    elScreen.appendChild(nav);
    const q = painter(nav, C, s);
    L().pages.forEach((g, i) => {
      const on = i === D.page, col = on ? C.accentText : C.text;
      q.icon(g.icon || "layers", i * tw + 16 * s, 25 * s, 38 * s, col);
      q.text(g.name, i * tw + 64 * s, 0, tw - 72 * s, 88 * s, 22 * s, { color: col, bold: on, align: "left" });
      if (i) q.rect(i * tw, 24 * s, 1, 40 * s, C.muted, 0, .7);
      if (on) q.rect(i * tw + 14 * s, 76 * s, tw - 28 * s, 5 * s, C.accent, 2 * s);
    });
    // widgets not shown in this orientation
    const off = pg.widgets.filter((w) => !w[D.orient]);
    elHidden.replaceChildren(...(off.length ? [h("span", t("Not shown in this orientation:")), ...off.map((w) => h("button.btn.sm", { onclick: () => {
      const r = place(pg, w.type, D.orient);
      if (!r) return toast(t("There is no room in this tab"), "err");
      change(() => w[D.orient] = r); sel = w.id; renderAll();
    } }, icon("plus"), w.title || WIDGETS[w.type].name))] : []));
  }
  // ------------------------------------------------------------- cameras
  /** Window to add or edit a camera; returns its id. */
  async function editCamera(old) {
    const c = Object.assign({ id: "cam" + Date.now().toString(36), name: "", stream: "", snapshot: "", user: "admin" }, old);
    const ipOf = (u) => ((u || "").match(/^rtsp:\/\/([^:/]+)/) || [])[1] || "";
    let type = !old || c.onvif ? "onvif" : "rtsp", flows = null;   // flows: answer of the camera
    const name = input({ value: c.name, placeholder: t("Entrance") }), addr = input({ value: c.onvif || ipOf(c.stream), placeholder: "xxx.xxx.xxx.xxx", spellcheck: "false" });
    const user = input({ value: c.user, autocomplete: "off", spellcheck: "false" });
    const pw = input({ type: "password", autocomplete: "new-password", placeholder: old && old.has_password ? t("unchanged") : "" });
    const stream = input({ value: c.stream, placeholder: "rtsp://xxx.xxx.xxx.xxx:554/stream2", spellcheck: "false" });
    const snap = input({ value: c.snapshot, placeholder: t("http://… (optional)"), spellcheck: "false" });
    const result = h("div"), where = h("div.form"), flowBox = h("div.form");
    const label = (p) => `${p.codec} ${p.width}×${p.height}` + (p.fps ? ` · ${p.fps} fps` : "") + (p.audio ? " · audio" : "") + (p.usable ? "" : t(" (the tablet cannot show it)"));
    const pick = (i) => { stream.value = flows.profiles[i].stream; snap.value = flows.profiles[i].snapshot; };
    const drawFlows = () => {
      if (type !== "onvif") return flowBox.replaceChildren();
      const sel = flows && select(flows.profiles.map((p, i) => [i, label(p)]), flows.profiles.findIndex((p) => p.stream === stream.value), { onchange: (e) => pick(+e.target.value) });
      if (sel) flows.profiles.forEach((p, i) => { sel.options[i].disabled = !p.usable; });
      flowBox.replaceChildren(sel ? field(t("Video stream"), sel, t("The recommended one is already chosen: a bigger one tires the tablet."))
        : stream.value ? h("div.hint", t("Stream in use: ") + stream.value) : "",
        h("button.btn", { onclick: (e) => connect(e.currentTarget).catch((x) => result.replaceChildren(h("div.alert.warn", icon("alert"), x.message))) }, icon("search"), flows || stream.value ? t("Read the streams again") : t("Read the streams")));
    };
    const draw = () => {
      where.replaceChildren(...(type === "onvif"
        ? [field(t("IP address"), addr, t("ONVIF must be on in the settings of the camera. The port is found by itself; to give it: xxx.xxx.xxx.xxx:8000."))]
        : [field(t("Video (RTSP, H.264)"), stream, t("Without user and password. The secondary, low-resolution stream is better.")), field(t("Single image (JPEG)"), snap, t("{user} and {password} are replaced. If it is missing, the image is taken from the video.", { user: "{user}", password: "{password}" }))]));
      drawFlows();
    };
    const keep = () => !!old && !pw.value && old.has_password;
    // changing the address, the streams already read are no longer valid
    addr.addEventListener("input", () => { flows = null; stream.value = ""; snap.value = ""; drawFlows(); });
    /** Asks the camera for its streams and picks the recommended one (or keeps the one in use). */
    const connect = async (btn) => {
      const ip = addr.value.trim();
      if (!ip) throw new Error(t("Type the IP address of the camera"));
      result.replaceChildren(h("div.hint", t("Asking the camera for its streams…")));
      const r = await busy(btn, () => POST("/gui/cameras/onvif", { id: c.id, address: ip, user: user.value.trim(), password: pw.value, keep_password: keep() }));
      if (addr.value.trim() !== ip) return;   // address changed in the meantime
      result.replaceChildren();
      flows = r;
      const cur = r.profiles.findIndex((p) => p.usable && p.stream === stream.value), i = cur >= 0 ? cur : r.preferred;
      if (i == null) { drawFlows(); throw new Error(t("The camera has no H.264 streams up to 1920×1080: turn one on in its settings (usually the secondary one).")); }
      pick(i); drawFlows();
    };
    const value = async (btn) => {
      if (!name.value.trim()) throw new Error(t("Type a name for the camera"));
      if (type === "onvif" && !stream.value) await connect(btn);
      if (type === "onvif" && !stream.value) throw new Error(t("First read the streams of the camera"));
      return { id: c.id, name: name.value.trim(), user: user.value.trim(), password: pw.value, keep_password: keep(),
        stream: stream.value.trim(), snapshot: snap.value.trim(), onvif: type === "onvif" ? addr.value.trim() : "" };
    };
    const tryIt = async (btn) => {
      try {
        const v = await value(btn);
        result.replaceChildren(h("div.hint", t("The tablet connects to the camera, it may take a few seconds…")));
        const r = await busy(btn, () => POST("/gui/cameras/test", v));
        CAM_SHOTS[c.id] = r.image;
        result.replaceChildren(h("img.cmp-shot", { src: r.image }), h("div.hint", t("Video {v} · Audio {a} · Single image: {s}", { v: r.video, a: r.audio || t("audio|none"), s: r.snapshot })));
        renderScreen();
      } catch (e) { result.replaceChildren(h("div.alert.warn", icon("alert"), e.message)); }
    };
    const store = async (list) => { cameras = (await POST("/gui/cameras", { cameras: list })).cameras; };
    const others = () => cameras.filter((x) => x.id !== c.id).map((x) => Object.assign({ keep_password: true }, x));
    const fail = (e) => { toast(e.message, "err"); return false; };
    draw();
    const done = await modal({ title: old ? t("Camera «{name}»", { name: c.name }) : t("New camera"), wide: true, iconName: "monitor",
      body: h("div.form", segmented([["onvif", "ONVIF"], ["rtsp", t("Other (RTSP)")]], type, (v) => { type = v; draw(); }), field(t("Name"), name), where, h("div.form.cols-2", field(t("User"), user), field("Password", pw, t("Stays on the tablet"))), flowBox,
      h("button.btn", { onclick: (e) => tryIt(e.currentTarget) }, icon("eye"), t("Try")), result),
      actions: [
        ...(old ? [{ label: t("Delete"), kind: "ghost-danger", onclick: async () => {
          if (!await confirmBox(t("Delete the camera?"), t("The widgets showing it will stay empty."), t("Delete"))) return false;
          try { await store(others()); delete CAM_SHOTS[c.id]; return "deleted"; } catch (e) { return fail(e); }
        } }] : []),
        { label: t("Cancel"), value: null },
        { label: t("Save"), kind: "primary", onclick: async () => {
          try {
            const v = await value(null), list = others(), at = cameras.findIndex((x) => x.id === c.id);
            list.splice(at < 0 ? list.length : at, 0, v);
            await store(list); toast(t("Camera saved")); return "saved";
          } catch (e) { return fail(e); }
        } }] });
    renderAll();
    return done === "saved" ? c.id : null;
  }
  function cameraProps(w, b) {
    const set = (k, v) => { change(() => { if (v == null || v === "") delete b[k]; else b[k] = v; }, w.id + k); renderScreen(); };
    const num = (k, def, min, max) => input({ type: "number", min, max, value: b[k] ?? def, onchange: (e) => { const n = clamp(Math.round(+e.target.value || def), min, max); e.target.value = n; set(k, n); } });
    const cur = cameras.find((c) => c.id === b.camera);
    const vol = h("input", { type: "range", min: 5, max: 100, step: 5, value: b.volume ?? 80, oninput: (e) => set("volume", +e.target.value) });
    return [
      field(t("Camera"), h("div.input-group", select([["", t("— choose —")], ...cameras.map((c) => [c.id, c.name])], cur ? b.camera : "", { onchange: (e) => {
        const c = cameras.find((x) => x.id === e.target.value);
        change(() => { if (c && (!w.title || w.title === WIDGETS.camera.name || (cur && w.title === cur.name))) w.title = c.name; if (c) b.camera = c.id; else delete b.camera; }); renderAll();
      } }), h("button.btn.icon", { title: cur ? t("Edit the camera") : t("Add a camera"), onclick: async () => {
        const id = await editCamera(cur || null);
        if (id && !cur) { change(() => { b.camera = id; w.title = cameras.find((c) => c.id === id).name; }); renderAll(); }
      } }, icon(cur ? "edit" : "plus")))),
      problem(w) ? h("div.alert.warn", icon("alert"), problem(w)) : null,
      field(t("In the tile"), segmented([["live", t("Live")], ["every", t("At intervals")]], b.refresh == null ? "live" : "every", (v) => { change(() => { if (v === "live") delete b.refresh; else { b.refresh = 10; if (b.audio === "always") b.audio = "full"; } }); renderScreen(); renderProps(); })),
      b.refresh != null ? field(t("New image every (seconds)"), num("refresh", 10, 1, 3600)) : null,
      h("div.hint", t("Tapping the tile always opens the live video in full screen.")),
      field("Audio", select([["", t("Never")], ["full", t("Only in full screen")], ...(b.refresh == null ? [["always", t("Always, also in the tile")]] : [])], b.audio || "", { onchange: (e) => { set("audio", e.target.value); renderProps(); } })),
      b.audio ? field(t("Volume"), vol) : null,
      field(t("In full screen it stays on for (seconds)"), num("awake", 120, 10, 3600), t("Without touching the screen; then it goes back to the tab.")),
    ];
  }

  function tabletcamProps(w, b) {
    const set = (k, v) => { change(() => { if (v) b[k] = v; else delete b[k]; }, w.id + k); renderScreen(); renderProps(); };
    return [
      problem(w) ? h("div.alert.warn", icon("alert"), problem(w)) : null,
      own.length ? field(t("Camera"), segmented(own.map((c) => [c.id, TABLET_CAMERAS[c.id]]), b.camera, (v) => {
        change(() => { b.camera = v; if (v === "front") b.mirror = true; else delete b.mirror; }); renderScreen(); renderProps();
      })) : null,
      field(t("Rotation"), segmented([[0, "0°"], [90, "90°"], [180, "180°"], [270, "270°"]], b.rotate || 0, (v) => set("rotate", v))),
      toggle(b.mirror, t("Like a mirror"), (v) => set("mirror", v)),
      h("div.hint", t("Tapping the tile opens it in full screen.")),
      own.length > 1 ? h("div.hint", t("Only one camera at a time can work: while the webcam is sending the other one, this widget says so.")) : null,
      field(t("In full screen it stays on for (seconds)"), input({ type: "number", min: 10, max: 3600, value: b.awake ?? 120, onchange: (e) => { const n = clamp(Math.round(+e.target.value || 120), 10, 3600); e.target.value = n; change(() => b.awake = n, w.id + "awake"); } }), t("Without touching the screen; then it goes back to the tab.")),
    ];
  }

  /** What is missing for the widget to work. */
  function problem(w) {
    const b = w.bind || {};
    if (w.type === "panel") return "";
    if (w.type === "camera") return cameras.some((c) => c.id === b.camera) ? "" : t("Choose or add a camera");
    if (w.type === "tabletcam") return own.some((c) => c.id === b.camera) ? "" : t("This tablet does not have this camera");
    if (w.type === "button") {
      if (b.action === "page") return L().pages.some((p) => p.name === b.page) ? "" : t("The tab to open is missing");
      if (b.action === "reboot" || b.action === "poweroff") return "";
      return b.command_topic ? "" : t("The command topic is missing");
    }
    if (w.type === "climate") return b.current_topic || b.target_state_topic ? "" : t("The temperature topics are missing");
    if (!b.state_topic) return t("The state topic is missing");
    return w.type !== "sensor" && !b.command_topic ? t("The command topic is missing") : "";
  }

  // ------------------------------------------------------------- dragging
  const toCell = (e) => { const r = elScreen.getBoundingClientRect(), c = cell(); return [((e.clientX - r.left) / scale - c.x0) / c.cw, ((e.clientY - r.top) / scale - c.y0) / c.ch]; };
  /** Follows the pointer until it is released; Esc cancels. */
  function track(move, end) {
    const stop = (ok) => (e) => {
      window.removeEventListener("pointermove", move); window.removeEventListener("pointerup", up); window.removeEventListener("pointercancel", cancel); window.removeEventListener("keydown", key, true);
      end(ok, e);
    };
    const up = stop(true), cancel = stop(false), key = (e) => { if (e.key === "Escape") { e.stopPropagation(); cancel(e); } };
    window.addEventListener("pointermove", move); window.addEventListener("pointerup", up); window.addEventListener("pointercancel", cancel); window.addEventListener("keydown", key, true);
  }
  function startMove(e, w, resize) {
    if (e.button) return;
    e.preventDefault(); e.stopPropagation();
    if (document.activeElement) document.activeElement.blur();
    if (sel !== w.id) { sel = w.id; lastKey = null; renderScreen(); renderProps(); }
    const o = D.orient, pg = page(), [sx, sy] = toCell(e), start = clone(w[o]);
    // moving a panel also moves the widgets it contains
    const group = w.type === "panel" && !resize ? pg.widgets.filter((x) => x.id === w.id || (x.type !== "panel" && x[o] && inside(x[o], start))) : [w];
    const from = group.map((x) => clone(x[o])), ids = group.map((x) => x.id);
    let next = from, good = true, moved = false;
    track((ev) => {
      const [cx, cy] = toCell(ev), dx = Math.round(cx - sx), dy = Math.round(cy - sy), [gw, gh] = grid(), min = WIDGETS[w.type].min;
      if (resize) next = [{ x: start.x, y: start.y, w: clamp(start.w + dx, min[0], gw - start.x), h: clamp(start.h + dy, min[1], gh - start.y) }];
      else {
        const mx = clamp(dx, -start.x, gw - start.x - start.w), my = clamp(dy, -start.y, gh - start.y - start.h);
        next = from.map((r) => ({ x: r.x + mx, y: r.y + my, w: r.w, h: r.h }));
      }
      moved = JSON.stringify(next) !== JSON.stringify(from);
      good = group.every((x, i) => free(pg, x.type, next[i], o, ids));
      group.forEach((x, i) => { const el = elScreen.querySelector(`[data-id="${x.id}"]`); if (el) { position(el, next[i]); el.classList.toggle("bad", !good); el.classList.add("drag"); } });
    }, (ok) => {
      if (ok && moved && good) change(() => group.forEach((x, i) => x[o] = next[i]));
      else if (ok && moved) toast(t("There is already another widget there"), "err");
      renderScreen(); renderProps();
    });
  }
  /** Makes an entry of the left column draggable (a simple tap = adds it). */
  function dragSource(el, type, entity) {
    el.addEventListener("pointerdown", (e) => {
      if (e.button) return;
      e.preventDefault();
      const ghost = h("div.cmp-w.drag.ghost"), size = WIDGETS[type].size.map((v, i) => Math.min(v, grid()[i]));
      let r = null, far = false, good = false;
      track((ev) => {
        far = far || Math.hypot(ev.clientX - e.clientX, ev.clientY - e.clientY) > 6;
        if (!far) return;
        const [cx, cy] = toCell(ev), [gw, gh] = grid();
        if (cx < 0 || cy < 0 || cx > gw || cy > gh) { r = null; ghost.remove(); return; }
        r = { x: clamp(Math.round(cx - size[0] / 2), 0, gw - size[0]), y: clamp(Math.round(cy - size[1] / 2), 0, gh - size[1]), w: size[0], h: size[1] };
        good = free(page(), type, r);
        if (!ghost.parentNode) elScreen.appendChild(ghost);
        ghost.classList.toggle("bad", !good);
        position(ghost, r);
      }, (ok) => {
        ghost.remove();
        if (!ok) return;
        if (!far) addWidget(type, entity);
        else if (r && good) addWidget(type, entity, r);
        else if (r) toast(t("There is already another widget there"), "err");
      });
    });
    return el;
  }
  elStage.addEventListener("pointerdown", (e) => { if (e.target.closest(".cmp-w")) return; if (sel) { sel = null; renderScreen(); renderProps(); } });

  // ------------------------------------------------------------- properties
  async function pickIcon(cur) {
    return modal({ title: t("Choose the icon"), iconName: "app", wide: true, actions: [{ label: t("Cancel") }],
      body: h("div.cmp-icons", Object.keys(HUD_ICONS).map((n) => h("button" + (n === cur ? ".on" : ""), { title: n, onclick: (e) => { chosen = n; e.currentTarget.closest(".modal").querySelector(".modal-foot .btn").click(); } }, hudIcon(n)))) });
  }
  let chosen = null;
  const iconField = (obj, def) => h("button.btn", { onclick: async () => { chosen = null; await pickIcon(obj.icon); if (chosen) { change(() => obj.icon = chosen); renderAll(); } } }, hudIcon(obj.icon || def), t("Change icon"));

  function renderProps() {
    const w = widget();
    if (!w) return renderPageProps();
    const b = w.bind = w.bind || {}, T = WIDGETS[w.type], o = D.orient;
    const upd = (key) => { renderScreen(); if (key === "title") return; };
    const setBind = (k, v) => { change(() => { if (v === "" || v == null || (Array.isArray(v) && !v.length)) delete b[k]; else b[k] = v; }, w.id + k); upd(); };
    const mk = ([k, label, type, ph]) => {
      if (type === NUM) return field(label, input({ type: "number", step: "any", value: b[k] ?? "", placeholder: ph || "", oninput: (e) => { const n = parseFloat(e.target.value); setBind(k, isNaN(n) ? null : k === "precision" ? clamp(Math.round(n), 0, 6) : n); } }));
      if (type === LIST) return field(label, input({ value: (b[k] || []).join(", "), placeholder: ph || "", oninput: (e) => setBind(k, e.target.value.split(",").map((x) => x.trim()).filter(Boolean)) }));
      const inp = input({ value: b[k] ?? "", placeholder: ph || "", list: type === TOPIC ? "cmp-topics" : null, spellcheck: "false", oninput: (e) => setBind(k, type === TOPIC ? e.target.value.trim() : e.target.value) });
      return field(label, type === TOPIC ? h("div.input-group", inp, h("button.btn.icon", { title: t("Listen to the passing topics"), onclick: () => listen((t) => { inp.value = t; setBind(k, t); }) }, icon("mqtt"))) : inp);
    };
    const setFlag = (x, k, v) => { if (v) x[k] = true; else delete x[k]; };
    /** Button that copies an option to all the widgets of the same type; absent if they are already equal. */
    const sameForAll = (k, text) => {
      const all = L().pages.flatMap((p) => p.widgets).filter((x) => x.type === w.type);
      return all.some((x) => !x[k] !== !w[k]) ? h("button.btn.sm", { onclick: () => { change(() => all.forEach((x) => setFlag(x, k, w[k]))); renderAll(); toast(t("Applied in all the tabs: remember to save")); } }, text) : null;
    };
    const parts = [h("h3", T.name), field(t("Title"), input({ value: w.title, oninput: (e) => { change(() => w.title = e.target.value, w.id + "title"); upd("title"); } }))];
    const hasIcon = w.type !== "panel" && !["camera", "tabletcam"].includes(w.type) && (w.type !== "climate" || (b.min != null && b.max != null));
    if (w.type !== "panel" && !w.no_icon) parts.push(field(t("Icon"), iconField(w, T.icon)));
    if (hasIcon) parts.push(toggle(!w.no_icon, t("Show the icon"), (v) => { change(() => setFlag(w, "no_icon", !v)); renderScreen(); renderProps(); }), sameForAll("no_icon", t("Apply to all similar ones")));
    if (w.type === "button") {
      parts.push(field(t("When pressed"), select([["", t("Sends an MQTT command")], ["page", t("Opens a tab")], ["reboot", t("Restarts the tablet")], ["poweroff", t("Turns the tablet off")]], b.action === "mqtt" ? "" : b.action || "", { onchange: (e) => { setBind("action", e.target.value); renderProps(); } })));
      if (b.action === "page") parts.push(field(t("Tab to open"), select([["", "—"], ...L().pages.map((p) => [p.name, p.name])], b.page || "", { onchange: (e) => setBind("page", e.target.value) })));
    }
    if (["button", "switch", "lock"].includes(w.type)) parts.push(b.action === "reboot" || b.action === "poweroff" ? h("div.hint", t("Always asks for confirmation.")) : toggle(w.confirm, t("Ask for confirmation"), (v) => change(() => w.confirm = v)));
    if (w.type === "lock") {
      parts.push(h("h3", t("Buttons")), ...LOCK_BUTTONS.map(([k, name]) => {
        const no = k === "open" && !b.payload_open, hidden = (w.hide || []).includes(k);
        return h("div.field", toggle(!hidden && !no, name, (v) => {
          change(() => { w.hide = (w.hide || []).filter((x) => x !== k).concat(v ? [] : [k]); if (!w.hide.length) delete w.hide; });
          renderScreen(); renderProps();
        }), hidden || no ? null : input({ value: (w.labels || {})[k] || "", placeholder: LOCK_DEFAULT[k], maxlength: 20, title: t("Text of the button"), oninput: (e) => {
          change(() => { w.labels = Object.assign({}, w.labels, { [k]: e.target.value }); if (!e.target.value) delete w.labels[k]; if (!Object.keys(w.labels).length) delete w.labels; }, w.id + k);
          renderScreen();
        } }));
      }));
      if (!b.payload_open) parts.push(h("div.hint", t("«Open» also pulls the latch: it needs a lock that has this command. If yours has it, press «Search devices» and choose it again.")));
    }
    if (w.type === "switch") {
      parts.push(field(t("Look"), segmented([["toggle", t("With toggle")], ["plain", t("Background only")]], w.plain ? "plain" : "toggle", (v) => { change(() => setFlag(w, "plain", v === "plain")); renderScreen(); renderProps(); }),
        t("«Background only»: when on, the tile becomes lighter. It can always be tapped anywhere.")), sameForAll("plain", t("Apply to all the switches")));
    }
    const AGE = { switch: t("Show how long it has been in this state"), lock: t("Show how long it has been in this state"), button: t("Show when it was pressed"), sensor: t("Show how long ago it was updated"), climate: t("Show how long ago it was updated"), camera: t("Show how old the image is") }[w.type];
    if (AGE && !(w.type === "camera" && b.refresh == null) && !["page", "reboot", "poweroff"].includes(b.action)) {
      parts.push(toggle(w.age, AGE, (v) => { change(() => setFlag(w, "age", v)); renderScreen(); renderProps(); }),
        w.age && w.type !== "camera" ? h("div.hint", w.type === "button" ? t("Only the presses made on this tablet count.") : ["switch", "lock"].includes(w.type) ? t("The time appears from the first change of state the tablet receives.") : t("The time appears from the first update the tablet receives.")) : null,
        sameForAll("age", t("Apply to all similar ones")));
    }
    if (w.type === "camera") parts.push(...cameraProps(w, b));
    else if (w.type === "tabletcam") parts.push(...tabletcamProps(w, b));
    else if (w.type !== "panel" && !["page", "reboot", "poweroff"].includes(b.action)) {
      const e = devices.entities.find((x) => x.uid === b.uid);
      parts.push(h("h3", t("MQTT binding")),
        h("div.cmp-dev-now", b.uid ? h("div", h("b", b.device || b.uid), h("div.hint", e ? e.name : "")) : h("div.hint", t("No device: choose one or fill in the fields")),
          h("button.btn.sm", { onclick: () => pickDevice(w) }, icon("search"), t("Choose"))),
        problem(w) ? h("div.alert.warn", icon("alert"), problem(w)) : null,
        h("details.more", { open: !b.uid }, h("summary", t("Topics and commands")), h("div.form.mt", FIELDS[w.type].map(mk))));
    }
    const pos = (k, label) => field(label, input({ type: "number", min: 0, value: w[o][k], onchange: (e) => {
      const r = Object.assign({}, w[o], { [k]: Math.round(+e.target.value) || 0 }), min = T.min;
      r.w = Math.max(r.w, min[0]); r.h = Math.max(r.h, min[1]);
      if (free(page(), w.type, r, o, [w.id])) { change(() => w[o] = r); renderScreen(); } else toast(t("Position taken or outside the screen"), "err");
      renderProps();
    } }));
    if (w[o]) parts.push(h("h3", o === "land" ? t("Position (landscape)") : t("Position (portrait)")), h("div.cmp-pos", pos("x", "X"), pos("y", "Y"), pos("w", t("Width")), pos("h", t("Height"))));
    parts.push(h("div.row.mt",
      h("button.btn.sm", { onclick: () => duplicate(w) }, icon("plus"), t("Duplicate")),
      w[o] ? h("button.btn.sm", { title: t("It stays in the other orientation"), onclick: () => { change(() => delete w[o]); sel = null; renderAll(); } }, icon("eye"), t("Hide here")) : null,
      h("button.btn.sm.ghost-danger", { onclick: remove }, icon("trash"), t("Delete"))));
    elProps.replaceChildren(...parts.filter(Boolean));
  }
  function renderPageProps() {
    const pg = page(), i = D.page, pages = L().pages;
    const shift = (d) => { const j = i + d; if (j < 0 || j >= pages.length) return; change(() => { [pages[i], pages[j]] = [pages[j], pages[i]]; }); D.page = j; renderAll(); };
    elProps.replaceChildren(h("h3", t("Tab")),
      field(t("Name"), input({ value: pg.name, onchange: (e) => {
        const name = e.target.value.trim(), old = pg.name;
        if (!name || name === old) { e.target.value = old; return; }
        if (pages.some((p) => p !== pg && p.name === name)) { e.target.value = old; return toast(t("There is already a tab with this name"), "err"); }
        // the buttons that open it must follow the new name too
        change(() => { pg.name = name; pages.forEach((p) => p.widgets.forEach((w) => { if (w.bind && w.bind.action === "page" && w.bind.page === old) w.bind.page = name; })); });
        renderPages(); renderScreen();
      } })),
      field(t("Icon"), iconField(pg, "layers")),
      h("div.row", h("button.btn.sm", { onclick: () => shift(-1), disabled: i === 0 }, t("← Move")), h("button.btn.sm", { onclick: () => shift(1), disabled: i === pages.length - 1 }, t("Move →")),
        h("button.btn.sm.ghost-danger", { disabled: pages.length < 2, onclick: async () => {
          if (pg.widgets.length && !await confirmBox(t("Delete the tab «{name}»?", { name: pg.name }), t("It contains {n} widgets. It can be undone as long as you stay on this page.", { n: pg.widgets.length }), t("Delete"))) return;
          change(() => pages.splice(i, 1)); renderAll();
        } }, icon("trash"), t("Delete"))),
      h("div.hint.mt", t("Select a widget to edit it. Arrows = move, Del = delete, Ctrl+D = duplicate.")));
  }
  function remove() { const w = widget(); if (!w) return; change(() => page().widgets.splice(page().widgets.indexOf(w), 1)); sel = null; renderAll(); }
  function duplicate(w) {
    const pg = page(), c = Object.assign(clone(w), { id: newId() });
    let any = false;
    ["land", "port"].forEach((o) => { if (!w[o]) return; const r = firstFree(pg, w.type, [w[o].w, w[o].h], o); if (r) { c[o] = r; any = any || o === D.orient; } else delete c[o]; });
    if (!any) return toast(t("There is no room for a copy"), "err");
    change(() => pg.widgets.push(c)); sel = c.id; renderAll();
  }
  async function pickDevice(w) {
    const list = devices.entities.filter((e) => e.kind === w.type);
    const q = input({ placeholder: t("Search…") }), box = h("div.cmp-pick");
    let pick = null;
    const draw = () => box.replaceChildren(...list.filter((e) => `${e.name} ${e.device} ${e.area}`.toLowerCase().includes(q.value.toLowerCase())).map((e) =>
      h("div.list-item", { onclick: (ev) => { pick = e; ev.currentTarget.closest(".modal").querySelector(".modal-foot .btn").click(); } }, h("div.grow", h("div.title", e.name), h("div.sub", [e.device, e.area, e.model].filter(Boolean).join(" · "))), e.online === false ? h("span.badge.warn", t("not answering")) : null)));
    q.oninput = draw; draw();
    if (!list.length) box.replaceChildren(h("div.empty", t("No device of this type. Press «Search devices» in the left column.")));
    await modal({ title: t("Device for «{name}»", { name: w.title }), wide: true, iconName: "search", body: h("div", q, box), actions: [{ label: t("Cancel") }] });
    if (pick) { change(() => bindTo(w, pick)); renderAll(); }
  }
  async function listen(use) {
    const filter = input({ value: "#", spellcheck: "false" }), box = h("div.cmp-pick");
    let picked = null;
    const draw = () => box.replaceChildren(...heard.map((t) => h("div.list-item", { onclick: (ev) => { picked = t.topic; ev.currentTarget.closest(".modal").querySelector(".modal-foot .btn").click(); } }, h("div.grow", h("div.title.mono", t.topic), h("div.sub.mono", t.value)))));
    draw();
    const go = h("button.btn.primary", { onclick: (e) => busy(e.currentTarget, async () => {
      const r = await POST("/gui/listen", { filter: filter.value, seconds: 6 });
      heard = r.topics; draw(); fillTopics();
      if (!heard.length) box.replaceChildren(h("div.empty", t("No message: try operating the device while listening")));
    }).catch(() => {}) }, icon("mqtt"), t("Listen for 6 seconds"));
    await modal({ title: t("Passing topics"), wide: true, iconName: "mqtt", body: h("div", h("div.input-group", filter, go), h("div.hint.mt", t("# = all; for example «home/#» only those starting with home/. Click a topic to use it.")), box), actions: [{ label: t("Close") }] });
    if (picked) use(picked);
  }

  // ------------------------------------------------------------- keyboard
  const onKey = (e) => {
    if (document.querySelector(".modal-back") || /^(INPUT|TEXTAREA|SELECT)$/.test((document.activeElement || {}).tagName)) return;
    const ctrl = e.ctrlKey || e.metaKey, k = e.key.toLowerCase(), w = widget();
    const arrow = { arrowleft: [-1, 0], arrowright: [1, 0], arrowup: [0, -1], arrowdown: [0, 1] }[k];
    if (ctrl && k === "z" && !e.shiftKey) step(D.undo, D.redo);
    else if (ctrl && (k === "y" || k === "z")) step(D.redo, D.undo);
    else if (ctrl && k === "d" && w) duplicate(w);
    else if ((k === "delete" || k === "backspace") && w) remove();
    else if (arrow && w && w[D.orient] && !ctrl) {
      const r = Object.assign({}, w[D.orient]); r.x += arrow[0]; r.y += arrow[1];
      if (free(page(), w.type, r, D.orient, [w.id])) { change(() => w[D.orient] = r, w.id + "move"); renderScreen(); renderProps(); }
    } else return;
    e.preventDefault();
  };
  document.addEventListener("keydown", onKey);
  let width = 0;
  const ro = new ResizeObserver(() => { if (elStage.clientWidth !== width) { width = elStage.clientWidth; renderScreen(); } });
  ro.observe(elStage);
  onLeave(() => { document.removeEventListener("keydown", onKey); ro.disconnect(); });

  function renderAll() { bar(); renderPages(); renderPalette(); renderScreen(); renderProps(); }
  renderAll();
}
