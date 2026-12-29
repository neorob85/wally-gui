/* Wally · control panel — JavaScript without dependencies (apart from xterm.js for the terminal) */
"use strict";

// ====================================================================== helpers

const ICONS = {
  camera: "M3 6h12v12H3zM15 10.5l6-3.5v10l-6-3.5z",
  copy: "M9 9h11v11H9zM15 9V4H4v11h5",
  volume: "M4 9.5h3.5L13 5v14l-5.5-4.5H4zM16.5 9.2a4 4 0 0 1 0 5.6M19.2 6.5a8 8 0 0 1 0 11",
  dashboard: "M3 3h7v9H3zM14 3h7v5h-7zM14 12h7v9h-7zM3 16h7v5H3z",
  wifi: "M2 8.8a15 15 0 0 1 20 0M5.2 12.4a10 10 0 0 1 13.6 0M8.6 15.9a5 5 0 0 1 6.8 0M12 19.5h.01",
  monitor: "M3 4h18v12H3zM8 20h8M12 16v4",
  app: "M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z",
  clock: "M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18M12 7v5l3 2",
  shield: "M12 3l8 3v6c0 5-3.5 8-8 9c-4.5-1-8-4-8-9V6zM9 12l2 2l4-4",
  server: "M4 4h16v6H4zM4 14h16v6H4zM8 7h.01M8 17h.01",
  file: "M6 2h9l5 5v15H6zM14 2v6h6M9 13h6M9 17h6",
  update: "M21 12a9 9 0 1 1-2.6-6.4L21 8M21 3v5h-5",
  terminal: "M4 17l6-5l-6-5M12 19h8",
  archive: "M3 4h18v4H3zM5 8v12h14V8M10 12h4",
  power: "M12 3v9M18.4 6.6a9 9 0 1 1-12.8 0",
  reboot: "M3 12a9 9 0 1 0 3-6.7L3 8M3 3v5h5",
  battery: "M3 7h15v10H3zM21 11v2",
  bolt: "M13 2L4 14h7l-1 8l9-12h-7z",
  cpu: "M6 6h12v12H6zM9 9h6v6H9zM9 2v4M15 2v4M9 18v4M15 18v4M2 9h4M2 15h4M18 9h4M18 15h4",
  memory: "M3 7h18v10H3zM7 7v10M11 7v10M15 7v10M3 20h18",
  disk: "M4 5h16v14H4zM4 13h16M8 16h.01",
  thermo: "M14 14.8V4a2 2 0 1 0-4 0v10.8a4 4 0 1 0 4 0z",
  check: "M5 12l5 5L20 7",
  x: "M6 6l12 12M18 6L6 18",
  info: "M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18M12 11v6M12 7.5h.01",
  alert: "M12 3l10 18H2zM12 10v5M12 18h.01",
  plus: "M12 5v14M5 12h14",
  trash: "M4 7h16M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3",
  up: "M12 19V5M6 11l6-6l6 6",
  down: "M12 5v14M6 13l6 6l6-6",
  search: "M11 4a7 7 0 1 0 0 14a7 7 0 1 0 0-14M20 20l-4-4",
  refresh: "M20 11a8 8 0 0 0-14.9-3M4 4v4h4M4 13a8 8 0 0 0 14.9 3M20 20v-4h-4",
  upload: "M12 16V4M6 10l6-6l6 6M4 20h16",
  download: "M12 4v12M6 10l6 6l6-6M4 20h16",
  menu: "M4 6h16M4 12h16M4 18h16",
  lock: "M6 11h12v10H6zM8 11V7a4 4 0 0 1 8 0v4",
  key: "M8 14a4 4 0 1 0 0-8a4 4 0 0 0 0 8zM11 11l9 9M16 16l2-2M19 19l2-2",
  eye: "M2 12s3.5-7 10-7s10 7 10 7s-3.5 7-10 7S2 12 2 12zM12 9a3 3 0 1 0 0 6a3 3 0 1 0 0-6",
  play: "M7 4l13 8l-13 8z",
  stop: "M6 6h12v12H6z",
  tag: "M3 12V3h9l9 9l-9 9zM7.5 7.5h.01",
  layers: "M12 3l9 5l-9 5l-9-5zM3 13l9 5l9-5",
  globe: "M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18M3 12h18M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18",
  sun: "M12 8a4 4 0 1 0 0 8a4 4 0 1 0 0-8M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4",
  rotate: "M4 4v6h6M20 20v-6h-6M5 15a8 8 0 0 0 14 2M19 9A8 8 0 0 0 5 7",
  mqtt: "M4 6a14 14 0 0 1 14 14M4 11a9 9 0 0 1 9 9M4 16a4 4 0 0 1 4 4",
  tablet: "M6 2h12a2 2 0 0 1 2 2v16a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2zM11 18h2",
  undo: "M8 5L4 9l4 4M4 9h10a6 6 0 0 1 0 12H9",
  redo: "M16 5l4 4l-4 4M20 9H10a6 6 0 0 0 0 12h5",
  edit: "M4 20h4L19 9l-4-4L4 16zM14 6l4 4",
};

function icon(name, cls = "") {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("class", "i " + cls);
  const p = document.createElementNS("http://www.w3.org/2000/svg", "path");
  p.setAttribute("d", ICONS[name] || ICONS.info);
  svg.appendChild(p);
  return svg;
}

/** Creates an element: h("div.card#id", {onclick}, children...) */
function h(spec, attrs, ...children) {
  if (attrs == null || typeof attrs !== "object" || attrs instanceof Node || Array.isArray(attrs)) {
    if (attrs != null) children.unshift(attrs);
    attrs = {};
  }
  const m = spec.match(/^([a-z0-9]+)?((?:[.#][\w-]+)*)$/i);
  const el = document.createElement((m && m[1]) || "div");
  if (m && m[2]) for (const part of m[2].match(/[.#][\w-]+/g)) {
    if (part[0] === ".") el.classList.add(part.slice(1)); else el.id = part.slice(1);
  }
  for (const [k, v] of Object.entries(attrs)) {
    if (v == null || v === false) continue;
    if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
    else if (k === "style" && typeof v === "object") Object.assign(el.style, v);
    else if (k === "value") el.value = v;
    else if (k === "checked") el.checked = !!v;
    else if (k === "html") el.innerHTML = v;
    else el.setAttribute(k, v === true ? "" : v);
  }
  const add = (c) => {
    if (c == null || c === false) return;
    if (Array.isArray(c)) c.forEach(add);
    else el.appendChild(c instanceof Node ? c : document.createTextNode(String(c)));
  };
  children.forEach(add);
  return el;
}

async function api(method, path, body) {
  const opt = { method, headers: { "X-Lang": LANG } };
  if (body !== undefined) {
    opt.headers["Content-Type"] = "application/json";
    opt.body = JSON.stringify(body);
  }
  let res;
  try {
    res = await fetch("/api" + path, opt);
  } catch (e) {
    throw new Error(t("Tablet unreachable"));
  }
  let data = null;
  try { data = await res.json(); } catch (e) { /* empty reply */ }
  if (!res.ok) throw new Error((data && data.error) || t("Error {n}", { n: res.status }));
  return data;
}
const GET = (p) => api("GET", p);
const POST = (p, b) => api("POST", p, b === undefined ? {} : b);

function toast(msg, kind = "ok") {
  const t = h("div.toast." + kind, icon(kind === "ok" ? "check" : kind === "err" ? "alert" : "info"), h("div", msg));
  document.getElementById("toasts").appendChild(t);
  setTimeout(() => t.remove(), kind === "err" ? 7000 : 3500);
}

/** Runs an asynchronous action showing its state in the button and a message. */
async function busy(btn, fn, okMsg) {
  const old = btn ? Array.from(btn.childNodes) : null;
  if (btn) { btn.disabled = true; btn.replaceChildren(h("span.spin"), h("span", t("Please wait…"))); }
  try {
    const r = await fn();
    if (okMsg) toast(okMsg, "ok");
    return r;
  } catch (e) {
    toast(e.message, "err");
    throw e;
  } finally {
    if (btn) { btn.disabled = false; btn.replaceChildren(...old); }
  }
}

function modal({ title, body, actions = [], wide = false, iconName, iconKind = "" }) {
  return new Promise((resolve) => {
    const close = (v) => { back.remove(); document.removeEventListener("keydown", onKey); resolve(v); };
    const onKey = (e) => { if (e.key === "Escape") close(null); };
    const foot = h("div.modal-foot", actions.map((a) =>
      h("button.btn" + (a.kind ? "." + a.kind : ""), { onclick: async () => {
        if (a.onclick) { const r = await a.onclick(); if (r === false) return; close(r === undefined ? a.value : r); }
        else close(a.value);
      } }, a.label)));
    const box = h("div.modal" + (wide ? ".wide" : ""),
      h("div.modal-head", iconName ? h("div.card-icon" + (iconKind ? "." + iconKind : ""), icon(iconName)) : null, h("h3", title)),
      h("div.modal-body", body), foot);
    const back = h("div.modal-back", { onclick: (e) => { if (e.target === back) close(null); } }, box);
    document.getElementById("modal-root").appendChild(back);
    document.addEventListener("keydown", onKey);
    const first = box.querySelector("input, select, textarea");
    if (first) setTimeout(() => first.focus(), 50);
  });
}

function confirmBox(title, text, okLabel = t("Confirm"), kind = "danger") {
  return modal({
    title, body: h("div", text), iconName: kind === "danger" ? "alert" : "info", iconKind: kind === "danger" ? "danger" : "",
    actions: [{ label: t("Cancel"), value: false }, { label: okLabel, kind, value: true }],
  }).then((v) => v === true);
}

const fmtBytes = (b) => {
  if (b == null) return "—";
  const u = ["B", "KB", "MB", "GB", "TB"]; let i = 0;
  while (b >= 1024 && i < u.length - 1) { b /= 1024; i++; }
  return (b >= 100 || i === 0 ? b.toFixed(0) : b.toFixed(1)).replace(".", DEC) + " " + u[i];
};
const fmtNum = (n, d = 1) => n == null ? "—" : Number(n).toFixed(d).replace(".", DEC);
function fmtUptime(s) {
  s = Math.floor(s || 0);
  const d = Math.floor(s / 86400), hh = Math.floor((s % 86400) / 3600), mm = Math.floor((s % 3600) / 60);
  return (d ? d + t(" d ") : "") + (d || hh ? hh + " h " : "") + mm + " min";
}
function rssiBars(rssi) {
  const v = typeof rssi === "string" ? parseFloat(rssi) : rssi;
  const n = v == null || isNaN(v) ? 0 : v >= -55 ? 4 : v >= -65 ? 3 : v >= -75 ? 2 : 1;
  return h("span.signal", [1, 2, 3, 4].map((i) => h("i" + (i <= n ? ".on" : ""))));
}
const level = (pct, warn = 70, danger = 90) => pct >= danger ? "danger" : pct >= warn ? "warn" : "ok";

function card(opts, ...body) {
  const { title, sub, iconName, iconKind, actions, foot, cls = "" } = opts;
  return h("div.card" + cls,
    title ? h("div.card-head",
      iconName ? h("div.card-icon" + (iconKind ? "." + iconKind : ""), icon(iconName)) : null,
      h("div.grow", h("h2", title), sub ? h("div.sub", sub) : null),
      actions || null) : null,
    h("div.card-body", ...body),
    foot ? h("div.card-foot", foot) : null);
}

function field(label, input, help) {
  return h("div.field", h("label", label), input, help ? (help instanceof Node ? help : h("div.help", help)) : null);
}
function input(attrs = {}) { return h("input.input", attrs); }
function toggle(checked, text, onchange) {
  const cb = h("input", { type: "checkbox", checked, onchange: (e) => onchange && onchange(e.target.checked) });
  const el = h("label.switch", cb, h("span.track"), text ? h("span.text", text) : null);
  el.input = cb;
  return el;
}
function segmented(options, value, onchange) {
  const wrap = h("div.segmented");
  const render = () => {
    wrap.replaceChildren(...options.map(([v, label]) =>
      h("button" + (v === value ? ".on" : ""), { type: "button", onclick: () => { value = v; render(); onchange(v); } }, label)));
  };
  render();
  return wrap;
}
function select(options, value, attrs = {}) {
  return h("select.input", attrs, options.map(([v, label]) => h("option", { value: v, selected: String(v) === String(value) }, label)));
}

// ====================================================================== layout and navigation

const PAGES = [
  { group: t("General") },
  { id: "overview", title: t("Overview"), icon: "dashboard", sub: t("Live state of the tablet"), render: pageOverview },
  { id: "network", title: t("Network"), icon: "wifi", sub: t("Wi-Fi, IP address and name"), render: pageNetwork },
  { id: "display", title: t("Screen"), icon: "monitor", sub: t("Brightness, turning off and rotation"), render: pageDisplay },
  { id: "audio", title: t("Audio"), icon: "volume", sub: t("Speaker level"), render: pageAudio },
  { id: "webcam", title: "Webcam", icon: "camera", sub: t("Camera and microphone of the tablet on the network (RTSP)"), render: pageWebcam },
  { id: "composer", title: t("Composer"), icon: "layers", sub: t("Tablet screens: widgets, positions and MQTT bindings"), render: pageComposer },
  { id: "gui", title: "MQTT", icon: "mqtt", sub: t("App state and MQTT broker"), render: pageGui },
  { id: "nuki", title: "NukiHUB", icon: "lock", sub: t("Nuki lock and keypad over Bluetooth, with Home Assistant"), render: pageNuki },
  { group: t("System") },
  { id: "time", title: t("Date and time"), icon: "clock", sub: t("Time zone and synchronisation"), render: pageTime },
  { id: "security", title: t("Access"), icon: "shield", sub: t("Passwords and SSH keys"), render: pageSecurity },
  { id: "services", title: t("Services"), icon: "server", sub: t("OpenRC services"), render: pageServices },
  { id: "logs", title: t("Logs"), icon: "file", sub: t("System and application logs"), render: pageLogs },
  { group: t("Maintenance") },
  { id: "update", title: t("Updates"), icon: "update", sub: t("Firmware: display app and web panel"), render: pageUpdate },
  { id: "backup", title: t("Backup"), icon: "archive", sub: t("Export and restore the configuration"), render: pageBackup },
  { id: "terminal", title: t("Terminal"), icon: "terminal", sub: t("Root shell on the tablet"), render: pageTerminal },
];

let cleanup = [];
const onLeave = (fn) => cleanup.push(fn);
const every = (ms, fn) => { const t = setInterval(fn, ms); onLeave(() => clearInterval(t)); };

function buildNav() {
  const nav = document.getElementById("nav");
  nav.replaceChildren(...PAGES.map((p) => p.group
    ? h("div.nav-group", p.group)
    : h("a", { href: "#/" + p.id, "data-id": p.id }, icon(p.icon), h("span", p.title))));
  const reb = document.getElementById("btn-reboot");
  reb.replaceChildren(icon("reboot"), h("span", t("Restart")));
  reb.onclick = () => powerAction("reboot");
  reb.title = t("Restart the tablet");
  const off = document.getElementById("btn-poweroff");
  off.replaceChildren(icon("power"), h("span", t("Turn off")));
  off.onclick = () => powerAction("poweroff");
  off.title = t("Turn the tablet off");
  const menu = document.getElementById("menu-btn");
  menu.replaceChildren(icon("menu"));
  menu.onclick = () => document.getElementById("app").classList.toggle("nav-open");
  document.getElementById("backdrop").onclick = () => document.getElementById("app").classList.remove("nav-open");
  // interface language: the choice stays in this browser
  const lang = document.getElementById("lang-select");
  lang.replaceChildren(...LANGS.map(([v, label]) => h("option", { value: v, selected: v === LANG }, label)));
  lang.title = t("Language");
  lang.onchange = () => { localStorage.setItem("wally.lang", lang.value); location.reload(); };
  document.documentElement.lang = LANG;
  document.querySelector(".brand-sub").textContent = t("Control panel");
}

async function powerAction(action) {
  const reboot = action === "reboot";
  const ok = await confirmBox(reboot ? t("Restart the tablet?") : t("Turn the tablet off?"),
    reboot ? t("The panel will be available again in about a minute.")
      : t("To turn it back on you will have to press the power key of the tablet."),
    reboot ? t("Restart") : t("Turn off"));
  if (!ok) return;
  try {
    await POST("/power", { action });
    toast(reboot ? t("Restarting…") : t("Turning off…"), "info");
    if (reboot) waitForTablet();
  } catch (e) { toast(e.message, "err"); }
}

/** Waits until the tablet is reachable again and reloads the page. */
function waitForTablet(expectVersion) {
  const box = h("div", h("div.row", h("span.spin", { style: { color: "var(--accent)" } }), h("span", t("Waiting for the tablet to be available again…"))));
  const back = h("div.modal-back", h("div.modal", h("div.modal-head", h("h3", t("Please wait"))), h("div.modal-body", box)));
  document.getElementById("modal-root").appendChild(back);
  let tries = 0;
  setTimeout(function poll() {
    tries++;
    fetch("/api/version", { cache: "no-store" }).then((r) => r.json()).then((v) => {
      if (expectVersion && v.version !== expectVersion && tries < 60) return setTimeout(poll, 3000);
      location.reload();
    }).catch(() => setTimeout(poll, 3000));
  }, 6000);
}

function route() {
  cleanup.forEach((f) => { try { f(); } catch (e) { /* */ } });
  cleanup = [];
  const id = (location.hash.replace(/^#\//, "") || "overview").split("?")[0];
  const page = PAGES.find((p) => p.id === id) || PAGES[1];
  document.querySelectorAll(".nav a").forEach((a) => a.classList.toggle("active", a.dataset.id === page.id));
  document.getElementById("page-title").textContent = page.title;
  document.getElementById("page-sub").textContent = page.sub;
  document.getElementById("app").classList.remove("nav-open");
  const root = document.getElementById("page");
  root.replaceChildren(h("div.grid.cols-3", [1, 2, 3].map(() => h("div.card", h("div.card-body", h("div.skeleton", { style: { width: "60%" } }), h("div.skeleton.mt"), h("div.skeleton.mt", { style: { width: "80%" } }))))));
  document.title = `${page.title} · Wally`;
  Promise.resolve(page.render(root)).catch((e) => {
    root.replaceChildren(h("div.alert.danger", icon("alert"), h("div", h("b", t("Cannot load the page. ")), e.message)));
  });
}

// pills at the top (updated every 10 s)
async function refreshPills() {
  try {
    const s = await GET("/status");
    document.getElementById("brand-name").textContent = s.hostname || "Wally";
    document.getElementById("foot-version").textContent = `Firmware ${s.firmware}`;
    const b = s.battery || {};
    const pills = [
      h("span.pill", h("span.dot." + (s.gui.running ? (s.gui.connected ? "ok" : "warn") : "danger")),
        s.gui.running ? (s.gui.connected ? t("MQTT connected") : t("MQTT not connected")) : t("App stopped")),
      b.capacity != null ? h("span.pill", icon(b.status === "Charging" ? "bolt" : "battery"), `${b.capacity}%`) : null,
      s.wifi.ssid ? h("span.pill", rssiBars(s.wifi.rssi), s.wifi.ssid) : h("span.pill", h("span.dot.danger"), t("Wi-Fi disconnected")),
    ];
    document.getElementById("topbar-pills").replaceChildren(...pills.filter(Boolean));
  } catch (e) {
    document.getElementById("topbar-pills").replaceChildren(h("span.pill", h("span.dot.danger"), t("Tablet unreachable")));
  }
}

// ====================================================================== Overview

async function pageOverview(root) {
  const render = (s) => {
    const memUsed = s.mem.total - s.mem.available, memPct = 100 * memUsed / s.mem.total;
    const diskPct = s.disk ? 100 * s.disk.used / s.disk.total : 0;
    const b = s.battery || {};
    const charging = b.status === "Charging" || b.status === "Full";
    const batLevel = b.capacity == null ? "ok" : b.capacity < 20 ? "danger" : b.capacity < 40 ? "warn" : "ok";
    const stat = (iconName, label, value, unit, sub, barPct, barLevel, iconKind) => h("div.card.stat",
      h("div.stat-top", h("div.card-icon" + (iconKind ? "." + iconKind : ""), icon(iconName)), label),
      h("div.stat-value", value, unit ? h("small", unit) : null),
      barPct != null ? h("div.bar." + barLevel, h("span", { style: { width: Math.min(100, barPct).toFixed(1) + "%" } })) : null,
      h("div.stat-sub", sub));
    root.replaceChildren(h("div.stack",
      h("div.card.hero",
        h("div.hero-device", icon("tablet")),
        h("div", h("h2", s.hostname), h("div.meta", `${s.model || "—"} · ${s.os} · kernel ${s.kernel}`)),
        h("div.actions",
          h("button.btn", { onclick: (e) => busy(e.currentTarget, () => POST("/gui/restart"), t("Display app restarted")) }, icon("refresh"), t("Restart app")),
          h("button.btn", { onclick: () => powerAction("reboot") }, icon("reboot"), t("Restart")),
          h("button.btn.ghost-danger", { onclick: () => powerAction("poweroff") }, icon("power"), t("Turn off")))),
      h("div.grid.cols-4",
        stat("cpu", t("Processor"), fmtNum(s.cpu, 0), "%", t("Load {load} · {n} cores", { load: s.load.map((l) => fmtNum(l, 2)).join(" · "), n: s.cpus }), s.cpu, level(s.cpu)),
        stat("memory", t("Memory"), fmtBytes(memUsed), "", t("of {total} · swap {swap}", { total: fmtBytes(s.mem.total), swap: fmtBytes(s.swap.total - s.swap.free) }), memPct, level(memPct)),
        stat("disk", t("Storage"), fmtBytes(s.disk && s.disk.used), "", t("{free} free of {total}", { free: fmtBytes(s.disk && s.disk.free), total: fmtBytes(s.disk && s.disk.total) }), diskPct, level(diskPct, 80, 95)),
        stat(charging ? "bolt" : "battery", t("Battery"), b.capacity == null ? "—" : b.capacity, b.capacity == null ? "" : "%",
          `${{ Charging: t("Charging"), Discharging: t("In use"), Full: t("Charged"), "Not charging": t("Not charging") }[b.status] || b.status || ""}${b.voltage ? " · " + fmtNum(b.voltage, 2) + " V" : ""}${b.temp != null ? " · " + fmtNum(b.temp) + " °C" : ""}`,
          b.capacity, batLevel, batLevel === "ok" ? "ok" : batLevel)),
      h("div.grid.cols-3",
        card({ title: t("Network"), iconName: "wifi", sub: s.wifi.ssid ? t("Connected") : t("Not connected"), iconKind: s.wifi.ssid ? "ok" : "danger" },
          h("dl.kv",
            h("dt", t("Wi-Fi network")), h("dd", s.wifi.ssid || "—"),
            h("dt", t("IP address")), h("dd.mono", s.wifi.ip || "—"),
            h("dt", t("Signal")), h("dd", s.wifi.rssi ? h("span.row", rssiBars(s.wifi.rssi), s.wifi.rssi) : "—"))),
        card({ title: t("Display app"), iconName: "app", sub: s.gui.running ? t("Running") : t("Stopped"), iconKind: s.gui.running ? (s.gui.connected ? "ok" : "warn") : "danger" },
          h("dl.kv",
            h("dt", "MQTT"), h("dd", s.gui.connected ? h("span.badge.ok", t("connected")) : h("span.badge.danger", t("not connected"))),
            h("dt", "Broker"), h("dd.mono", s.gui.broker || "—"),
            h("dt", t("Widgets")), h("dd", s.gui.widgets ?? "—"))),
        card({ title: t("System"), iconName: "info" },
          h("dl.kv",
            h("dt", "Firmware"), h("dd", s.firmware),
            h("dt", t("Up for")), h("dd", fmtUptime(s.uptime)),
            h("dt", t("Tablet time")), h("dd", s.now),
            h("dt", t("CPU temperature")), h("dd", s.cpu_temp != null ? fmtNum(s.cpu_temp) + " °C" : "—"))))));
  };
  render(await GET("/status"));
  every(5000, async () => { try { render(await GET("/status")); } catch (e) { /* try again */ } });
}

// ====================================================================== Network

async function pageNetwork(root) {
  const [w, ip, hn] = await Promise.all([GET("/wifi"), GET("/network/ip"), GET("/hostname")]);

  // --- current connection
  const current = card({ title: t("Wi-Fi connection"), iconName: "wifi", iconKind: w.ssid ? "ok" : "danger", sub: w.ssid ? t("Connected to {ssid}", { ssid: w.ssid }) : t("Not connected") },
    h("dl.kv",
      h("dt", t("State")), h("dd", w.state === "connected" ? h("span.badge.ok", t("connected")) : h("span.badge.warn", w.state || "—")),
      h("dt", t("Network")), h("dd", w.ssid || "—"),
      h("dt", t("IP address")), h("dd.mono", w.ip ? `${w.ip}/${w.prefix}` : "—"),
      h("dt", "Gateway"), h("dd.mono", w.gateway || "—"),
      h("dt", "DNS"), h("dd.mono", (w.dns || []).join(", ") || "—"),
      h("dt", t("Signal")), h("dd", w.rssi ? h("span.row", rssiBars(w.rssi), w.rssi) : "—"),
      h("dt", t("Frequency")), h("dd", w.frequency ? t("{f} GHz · channel {c}", { f: (w.frequency / 1000).toFixed(1).replace(".", DEC), c: w.channel }) : "—"),
      h("dt", t("Security")), h("dd", w.security || "—"),
      h("dt", t("Speed")), h("dd", w.bitrate ? `${Math.round(parseInt(w.bitrate) / 1000)} Mbit/s` : "—"),
      h("dt", "MAC"), h("dd.mono", w.mac || "—")));

  // --- available networks
  const scanList = h("div.list", h("div.empty", t("Press «Search networks» to see the available networks.")));
  const scanBtn = h("button.btn.sm", { onclick: () => doScan() }, icon("search"), t("Search networks"));
  async function doScan() {
    const r = await busy(scanBtn, () => POST("/wifi/scan"));
    const nets = r.networks.sort((a, b) => (b.rssi ?? -100) - (a.rssi ?? -100));
    scanList.replaceChildren(...(nets.length ? nets.map((n) => h("div.list-item",
      rssiBars(n.rssi),
      h("div.grow", h("div.title", n.ssid), h("div.sub", `${n.security === "open" ? t("Open") : n.security.toUpperCase()} · ${n.rssi != null ? n.rssi + " dBm" : ""}`)),
      n.connected ? h("span.badge.ok", t("f|connected")) : n.known ? h("span.badge.accent", t("saved")) : null,
      n.connected ? null : h("button.btn.sm", { onclick: () => connectTo(n) }, t("Connect")))) : [h("div.empty", t("No network found"))]));
  }
  async function connectTo(n) {
    let pass = "";
    if (n.security !== "open" && !n.known) {
      const pw = input({ type: "password", placeholder: t("Network password"), autocomplete: "off" });
      const res = await modal({
        title: t("Connect to «{ssid}»", { ssid: n.ssid }), iconName: "wifi",
        body: h("div.form", field("Password", pw), h("div.alert.warn", icon("alert"), h("div", t("If the tablet changes network, this page will no longer be reachable at this address.")))),
        actions: [{ label: t("Cancel"), value: null }, { label: t("Connect"), kind: "primary", onclick: () => pw.value.length >= 8 ? pw.value : (toast(t("The password must have at least 8 characters"), "err"), false) }],
      });
      if (!res) return;
      pass = res;
    } else if (!(await confirmBox(t("Connect to «{ssid}»?", { ssid: n.ssid }), t("If the tablet changes network, this page will no longer be reachable at this address."), t("Connect"), "primary"))) return;
    try { await POST("/wifi/connect", { ssid: n.ssid, passphrase: pass }); toast(t("Connecting…"), "info"); } catch (e) { toast(e.message, "err"); }
  }

  // --- saved networks
  const known = card({ title: t("Saved networks"), iconName: "key", sub: t("The tablet connects to these networks by itself") },
    h("div.list", (w.known || []).length ? w.known.map((k) => h("div.list-item",
      h("div.grow", h("div.title", k.name), h("div.sub", `${k.security}${k.last ? t(" · last connection {when}", { when: k.last }) : ""}`)),
      k.name === w.ssid ? h("span.badge.ok", t("in use")) : null,
      h("button.btn.sm.ghost-danger", { onclick: async (e) => {
        if (!(await confirmBox(t("Forget «{name}»?", { name: k.name }), k.name === w.ssid ? t("It is the network in use: the tablet will disconnect and this page will no longer be reachable.") : t("The tablet will no longer connect to this network by itself."), t("Forget")))) return;
        await busy(e.target.closest("button"), () => POST("/wifi/forget", { ssid: k.name }), t("Network forgotten"));
        route();
      } }, icon("trash"), t("Forget")))) : h("div.empty", t("No saved network"))));

  // --- IP address
  let mode = ip.mode;
  const fAddr = input({ value: ip.address || "", placeholder: "xxx.xxx.xxx.xxx" });
  const fMask = input({ value: ip.netmask || "255.255.255.0" });
  const fGw = input({ value: ip.gateway || "", placeholder: "xxx.xxx.xxx.xxx" });
  const fDns = input({ value: ip.dns || "", placeholder: "xxx.xxx.xxx.xxx, xxx.xxx.xxx.xxx" });
  const setMode = (m) => { mode = m; [fAddr, fMask, fGw].forEach((f) => f.disabled = m !== "static"); };
  setMode(mode);
  const ipCard = card({
    title: t("IP address"), iconName: "globe", sub: ip.ssid ? t("Settings for the network «{ssid}»", { ssid: ip.ssid }) : t("No network connected"),
    foot: [h("span.hint", t("After saving, the tablet reconnects.")),
      h("button.btn.primary", { onclick: async (e) => {
        const msg = mode === "static" ? t("The tablet will use the address {a}. If it is different from the current one, open the panel at the new address: http://{a}/", { a: fAddr.value }) : t("The tablet will ask the router for its address (DHCP): it may change.");
        if (!(await confirmBox(t("Apply the network settings?"), msg, t("Apply"), "primary"))) return;
        await busy(e.currentTarget, () => POST("/network/ip", { mode, address: fAddr.value.trim(), netmask: fMask.value.trim(), gateway: fGw.value.trim(), dns: fDns.value }), t("Settings applied: reconnecting"));
      } }, t("Apply"))],
  },
  h("div.form",
    field(t("Mode"), segmented([["dhcp", t("Automatic (DHCP)")], ["static", t("Static")]], mode, setMode)),
    h("div.form.cols-2", field(t("Address"), fAddr), field(t("Netmask"), fMask), field("Gateway", fGw), field(t("DNS servers"), fDns, t("Separated by commas")))));

  // --- name
  const fHost = input({ value: hn.hostname });
  const hostCard = card({
    title: t("Device name"), iconName: "tag", sub: t("Name the tablet uses on the network"),
    foot: [h("button.btn.primary", { onclick: (e) => busy(e.currentTarget, () => POST("/hostname", { hostname: fHost.value }), t("Name updated")).then(refreshPills) }, t("Save"))],
  }, field(t("Host name"), fHost, t("Only lowercase letters, digits and hyphens")));

  root.replaceChildren(h("div.grid.cols-2",
    current,
    card({ title: t("Available networks"), iconName: "search", actions: scanBtn }, scanList),
    ipCard, h("div.stack", known, hostCard)));
}

// ====================================================================== app configuration (shared)

async function loadGuiConfig() {
  const r = await GET("/gui/config");
  const c = r.config || {};
  c.mqtt = Object.assign({ host: "", port: 1883, username: "", password: "", client_id: "wally-gui", discovery_prefix: "homeassistant" }, c.mqtt);
  c.ui = Object.assign({ confirm_devices: ["EE_", "HK-"], hide_devices: [], hidden_entities: [], names: {}, tabs_mode: "area", tabs: [], show_other: true }, c.ui);
  c.display = Object.assign({ brightness: 160, auto_brightness: false, auto_min: 20, auto_max: 255, light_dark: 5, light_bright: 300, screen_off_secs: 120, rotation: 0, renderer: "auto" }, c.display);
  c.audio = Object.assign({ gain_db: 12 }, c.audio);
  return c;
}

// Saves that the app applies by itself, without restarting: one at a time and starting from
// the current configuration, so as not to undo changes made elsewhere.
let hotQueue = Promise.resolve();
function hotSave(change, msg) {
  hotQueue = hotQueue.then(async () => {
    const c = await loadGuiConfig();
    change(c);
    await POST("/gui/config", { config: c, restart: false });
    toast(msg, "ok");
  }).catch((e) => toast(e.message, "err"));
}

// ====================================================================== Screen

async function pageDisplay(root) {
  const [cfg, d] = await Promise.all([loadGuiConfig(), GET("/display")]);
  const max = d.max || 255;
  const pct = (v) => Math.round(100 * v / max);
  const label = h("span.badge.accent", pct(cfg.display.brightness) + "%");
  let timer = null, told = false;
  const preview = (v) => {
    clearTimeout(timer);
    timer = setTimeout(() => POST("/display", { brightness: v }).then((r) => {
      if (r.off && !told) { told = true; toast(t("The tablet screen is off: touch it to see the preview"), "info"); }
    }).catch(() => {}), 120);
  };
  const D = cfg.display;
  // brightness settings are saved at once; the pending preview must not arrive afterwards
  const KEYS = ["brightness", "auto_brightness", "auto_min", "auto_max", "light_dark", "light_bright"];
  const keep = () => { clearTimeout(timer); const v = Object.fromEntries(KEYS.map((k) => [k, D[k]])); hotSave((c) => Object.assign(c.display, v), t("Brightness saved")); };
  const slider = h("input", { type: "range", min: 5, max, value: D.brightness, onchange: keep, oninput: (e) => {
    D.brightness = +e.target.value;
    label.textContent = pct(D.brightness) + "%";
    preview(D.brightness);
  } });
  const ends = h("div.row.muted", h("span", t("f|Minimum")), h("span.spacer"), h("span", t("f|Maximum")));
  const manual = h("div.form", slider, ends);

  // --- automatic brightness
  const limit = (key, other, sign) => {
    const val = h("span.badge", pct(D[key]) + "%");
    const show = (k, v) => { D[k] = v; limits[k].val.textContent = pct(v) + "%"; limits[k].el.value = v; };
    const el = h("input", { type: "range", min: 5, max, value: D[key], onchange: keep, oninput: (e) => {
      show(key, +e.target.value);
      if (sign * (D[key] - D[other]) > 0) show(other, D[key]); // the minimum never exceeds the maximum
      preview(D[key]);
    } });
    return { el, val };
  };
  const limits = { auto_min: limit("auto_min", "auto_max", 1), auto_max: limit("auto_max", "auto_min", -1) };
  let light = d.light;
  const reference = (key) => {
    const el = input({ type: "number", min: 0, step: 1, value: D[key], onchange: () => set(el.value === "" ? NaN : +el.value) });
    const set = (v) => {
      const next = Object.assign({}, D, { [key]: v });
      if (!(v >= 0) || next.light_dark >= next.light_bright) {
        el.value = D[key];
        return toast(t("The «Full light» value must be higher than the «Dark» one"), "err");
      }
      D[key] = v; el.value = v; keep();
    };
    return h("div.stack", { style: { gap: "8px" } }, el, h("button.btn", { type: "button", onclick: () => light == null ? toast(t("The sensor does not answer"), "err") : set(Math.round(light)) }, t("Use the light of right now")));
  };
  const now = h("span.badge.accent", light ?? "—");
  const autoBox = h("div.form",
    field(t("Light in the room now"), h("div", now), t("Raw number of the sensor, not lux: the higher, the more light")),
    field(h("span", t("Brightness in the dark "), limits.auto_min.val), limits.auto_min.el),
    field(h("span", t("Brightness in full light "), limits.auto_max.val), limits.auto_max.el),
    h("div.form.cols-2",
      field(t("Dark: light up to"), reference("light_dark")),
      field(t("Full light: from"), reference("light_bright"))),
    h("div.hint", t("To calibrate it: in the evening, with the room as you keep it in the dark, press «Use the light of right now» under «Dark»; in daytime do the same under «Full light». Between the two values the brightness changes gradually, ignoring passing shadows.")));
  const nowOn = h("dd"), nowValue = h("dd");
  const showNow = (s) => {
    light = s.light;
    now.textContent = light ?? "—";
    nowOn.replaceChildren(s.on ? h("span.badge.ok", t("on")) : h("span.badge", t("off")));
    nowValue.textContent = `${s.brightness ?? "—"} / ${max}`;
    if (D.auto_brightness) label.textContent = s.on ? pct(s.brightness) + "%" : t("screen off");
  };
  const showMode = () => {
    manual.style.display = D.auto_brightness ? "none" : "";
    autoBox.style.display = D.auto_brightness ? "" : "none";
    label.textContent = pct(D.brightness) + "%";
  };
  const autoToggle = toggle(D.auto_brightness, t("Adjust by itself with the light sensor"), (v) => { D.auto_brightness = v; showMode(); keep(); });
  showMode();
  showNow(d);
  every(1000, () => GET("/display").then(showNow).catch(() => {}));
  const off = select([[0, t("Never")], [30, t("30 seconds")], [60, t("1 minute")], [120, t("2 minutes")], [300, t("5 minutes")], [600, t("10 minutes")], [1800, t("30 minutes")], [3600, t("1 hour")]],
    cfg.display.screen_off_secs, { onchange: (e) => cfg.display.screen_off_secs = +e.target.value });
  const rot = segmented([[0, "0°"], [90, "90°"], [180, "180°"], [270, "270°"]], cfg.display.rotation, (v) => cfg.display.rotation = v);
  const rend = segmented([["auto", t("GPU (hardware acceleration)")], ["software", t("CPU only")]], cfg.display.renderer, (v) => cfg.display.renderer = v);
  const gui = await GET("/gui/state");
  const active = ((gui.state || {}).renderer) || "—";

  root.replaceChildren(h("div.grid.cols-2",
    card({ title: t("Brightness"), iconName: "sun", actions: label, sub: t("Applied at once, without restarting the app") },
      h("div.form", d.light != null || D.auto_brightness ? autoToggle : null, manual, autoBox)),
    card({ title: t("Automatic turn-off"), iconName: "power", sub: t("The screen turns off when it is not touched") },
      h("div.form", field(t("Turn the screen off after"), off),
        h("div.alert.info", icon("info"), h("div", t("The screen turns back on when touched (the first touch does not trigger commands) or with the power key, which also turns it off at once."))))),
    card({ title: t("Rotation"), iconName: "rotate", sub: t("Orientation of the interface") },
      h("div.form", rot, h("div.hint", t("0° = the tablet's natural orientation. At 90° and 270° a portrait screen becomes landscape and vice versa.")))),
    card({ title: t("Interface drawing"), iconName: "cpu", sub: t("What draws the screen of the app") },
      h("div.form", rend,
        h("dl.kv", h("dt", t("In use now")), h("dd", h("span.badge" + (active === "GPU" ? ".ok" : ""), active))),
        h("div.hint", t("GPU: OpenGL ES 2.0 (for example Mali-400 with the lima driver); if it does not start, the app switches to drawing with the CPU by itself.")))),
    card({ title: t("Screen"), iconName: "monitor" },
      h("dl.kv", h("dt", t("Resolution")), h("dd", (gui.state || {}).screen ? `${gui.state.screen.width} × ${gui.state.screen.height}` : "—"), h("dt", t("Backlight")), nowOn,
        h("dt", t("Current value")), nowValue)),
    h("div.span-all", h("div.row", h("span.spacer"),
      h("button.btn.primary", { onclick: (e) => busy(e.currentTarget, () => POST("/gui/config", { config: cfg }), t("Settings saved: app restarted")) }, icon("check"), t("Save and restart the app"))))));
}

// ====================================================================== Audio

async function pageAudio(root) {
  const cfg = await loadGuiConfig();
  const text = (db) => db ? `+${db} dB (${(10 ** (db / 20)).toFixed(1).replace(".", DEC)}×)` : t("0 dB (none)");
  const label = h("span.badge.accent", text(cfg.audio.gain_db));
  const save = (db) => hotSave((c) => { c.audio.gain_db = db; }, t("Gain saved")); // when the slider is released
  const slider = h("input", { type: "range", min: 0, max: 24, step: 1, value: cfg.audio.gain_db,
    oninput: (e) => { label.textContent = text(+e.target.value); }, onchange: (e) => save(+e.target.value) });
  root.replaceChildren(h("div.grid.cols-2",
    card({ title: t("Speaker gain"), iconName: "volume", actions: label, sub: t("Amplifies the audio of the cameras") },
      h("div.form", slider, h("div.row.muted", h("span", t("None")), h("span.spacer"), h("span", t("Maximum"))),
        h("button.btn", { onclick: () => { slider.value = 12; label.textContent = text(12); save(12); } }, t("Reset to +12 dB")),
        h("div.alert.info", icon("info"), h("div", t("Applied within a couple of seconds and kept: open a camera in full screen on the tablet and adjust while listening. The − and + buttons on the tablet set the volume within this level."))),
        h("div.hint", t("The loudest sounds are limited so as not to overload the speakers. High values also increase the hiss."))))));
}

// ====================================================================== Display app

async function pageGui(root) {
  const [cfg, st] = await Promise.all([loadGuiConfig(), GET("/gui/state")]);
  const state = st.state || {};
  let dirty = false;
  const saveBar = h("div.savebar", { style: { display: "none" } }, icon("info"), h("div.grow", t("There are unsaved changes.")),
    h("button.btn.sm", { onclick: () => route() }, t("Cancel")),
    h("button.btn.sm.primary", { onclick: (e) => save(e.currentTarget) }, t("Save and restart the app")));
  const touch = () => { dirty = true; saveBar.style.display = "flex"; };
  async function save(btn) {
    await busy(btn, () => POST("/gui/config", { config: cfg }), t("Configuration saved: app restarted"));
    dirty = false; saveBar.style.display = "none";
  }
  window.onbeforeunload = () => dirty ? true : undefined;
  onLeave(() => { window.onbeforeunload = null; });

  // --- state
  const status = card({ title: t("State"), iconName: "app", iconKind: st.running ? (state.connected ? "ok" : "warn") : "danger",
    actions: h("button.btn.sm", { onclick: (e) => busy(e.currentTarget, () => POST("/gui/restart"), t("App restarted")) }, icon("refresh"), t("Restart app")) },
  h("dl.kv",
    h("dt", "App"), h("dd", st.running ? h("span.badge.ok", t("running")) : h("span.badge.danger", t("stopped"))),
    h("dt", "MQTT"), h("dd", state.connected ? h("span.badge.ok", t("connected")) : h("span.badge.danger", t("not connected"))),
    h("dt", t("Screen")), h("dd", state.screen ? `${state.screen.width} × ${state.screen.height}` : "—"),
    h("dt", t("Tabs")), h("dd", (state.tabs || []).join(" · ") || t("none")),
    h("dt", t("Widgets")), h("dd", t("{w} ({n} topics listened to)", { w: state.widgets || 0, n: state.topics || 0 }))),
  state.layout_error ? h("div.alert.danger.mt", icon("alert"), state.layout_error) : null,
  h("div.mt", h("a", { href: "#/composer" }, t("Open the screen composer"))));

  // --- MQTT
  const m = cfg.mqtt;
  const bind = (obj, key, attrs = {}, num = false) => input(Object.assign({ value: obj[key] ?? "", oninput: (e) => { obj[key] = num ? +e.target.value : e.target.value; touch(); } }, attrs));
  const pw = bind(m, "password", { type: "password", autocomplete: "off" });
  const mqtt = card({ title: t("MQTT broker"), iconName: "mqtt", sub: t("Used by the app and by the device search") },
    h("div.form.cols-2",
      field(t("Address"), bind(m, "host", { placeholder: "xxx.xxx.xxx.xxx" })),
      field(t("Port"), bind(m, "port", { type: "number", min: 1, max: 65535 }, true)),
      field(t("User"), bind(m, "username", { autocomplete: "off" })),
      field("Password", h("div.input-group", pw, h("button.btn.icon", { type: "button", title: t("Show"), onclick: () => pw.type = pw.type === "password" ? "text" : "password" }, icon("eye")))),
      field("Client ID", bind(m, "client_id"), t("It must be different for every tablet. With «wally-gui» the last digits of the MAC address are added by themselves.")),
      field(t("Discovery prefix"), bind(m, "discovery_prefix"), t("Usually «homeassistant»; only the search needs it"))));

  // --- confirmations
  const safety = card({ title: t("Confirmations"), iconName: "shield", sub: t("For the widgets created from now on with the composer") },
    field(t("Ask for confirmation for the devices starting with"), input({ value: cfg.ui.confirm_devices.join(", "), placeholder: "EE_, HK-", oninput: (e) => { cfg.ui.confirm_devices = e.target.value.split(",").map((s) => s.trim()).filter(Boolean); touch(); } }),
      t("Separated by commas. For buttons and locks confirmation is already on from the start; it is changed widget by widget in the composer.")));

  root.replaceChildren(h("div.stack", h("div.grid.cols-2", status, mqtt), safety, saveBar));
}

// ====================================================================== Date and time

async function pageTime(root) {
  const tm = await GET("/time");
  const offset = new Date(tm.now).getTime() - Date.now();
  const clock = h("div.stat-value");
  const tick = () => { const d = new Date(Date.now() + offset); clock.textContent = d.toLocaleTimeString(LOCALE); clockDate.textContent = d.toLocaleDateString(LOCALE, { weekday: "long", day: "numeric", month: "long", year: "numeric" }); };
  const clockDate = h("div.stat-sub");
  tick(); every(1000, tick);

  const zoneList = h("datalist#zones", tm.zones.map((z) => h("option", { value: z })));
  const tz = input({ value: tm.timezone, list: "zones" });
  let ntp = tm.ntp;
  const server = input({ value: tm.ntp_server });
  const manual = input({ type: "datetime-local", step: 1, value: tm.now.slice(0, 19) });
  const setNtp = (v) => { ntp = v; manual.disabled = v; server.disabled = !v; };
  const ntpToggle = toggle(ntp, t("Synchronise the time from the Internet (NTP)"), setNtp);
  setNtp(ntp);

  root.replaceChildren(h("div.grid.cols-2",
    card({ title: t("Tablet time"), iconName: "clock", sub: tm.timezone }, clock, clockDate,
      h("div.hint.mt", tm.ntp_running ? t("NTP synchronisation active") : t("NTP synchronisation not active"))),
    card({ title: t("Time zone"), iconName: "globe", foot: [h("button.btn.primary", { onclick: (e) => busy(e.currentTarget, () => POST("/time", { timezone: tz.value.trim() }), t("Time zone updated")).then(() => route()) }, t("Save"))] },
      field(t("Time zone"), tz, t("Type to search, e.g. «Europe/Rome»")), zoneList),
    card({ title: t("Synchronisation"), iconName: "refresh", cls: ".span-all",
      foot: [h("button.btn.primary", { onclick: (e) => busy(e.currentTarget, () => POST("/time", { ntp, ntp_server: server.value.trim(), datetime: ntp ? null : manual.value }), t("Time settings saved")).then(() => route()) }, t("Save"))] },
    h("div.form", ntpToggle,
      h("div.form.cols-2", field(t("NTP server"), server, t("E.g. pool.ntp.org or the IP of the router")), field(t("Manual date and time"), manual, t("Used only if synchronisation is off")))))));
}

// ====================================================================== Access

async function pageSecurity(root) {
  const k = await GET("/sshkeys");
  const pwCard = (user, title, sub) => {
    const a = input({ type: "password", autocomplete: "new-password" });
    const b = input({ type: "password", autocomplete: "new-password" });
    return card({ title, sub, iconName: "lock",
      foot: [h("button.btn.primary", { onclick: (e) => {
        if (!a.value) return toast(t("Type the new password"), "err");
        if (a.value !== b.value) return toast(t("The two passwords do not match"), "err");
        busy(e.currentTarget, () => POST("/password", { user, password: a.value }), t("Password changed")).then(() => { a.value = b.value = ""; });
      } }, t("Change password"))] },
    h("div.form", field(t("New password"), a), field(t("Repeat the password"), b)));
  };
  const keys = h("textarea.input", { rows: 8, spellcheck: "false", placeholder: t("ssh-ed25519 AAAA… user@pc") }, k.keys);
  root.replaceChildren(h("div.stack",
    h("div.alert.warn", icon("alert"), h("div", h("b", t("The panel has no login. ")), t("Anyone who reaches the tablet on the network can change its settings and use the terminal as root. Keep the tablet on an isolated network."))),
    h("div.grid.cols-2",
      pwCard("user", t("Password of «user»"), t("Account used by SSH and sudo")),
      pwCard("root", t("Password of «root»"), t("System administrator"))),
    card({ title: t("Authorised SSH keys"), iconName: "key", sub: t("User «user» · one public key per line"),
      foot: [h("span.hint", t("Careful: removing your key you will no longer be able to log in with SSH without a password.")),
        h("button.btn.primary", { onclick: (e) => busy(e.currentTarget, () => POST("/sshkeys", { keys: keys.value }), t("Keys saved")) }, t("Save keys"))] }, keys)));
}

// ====================================================================== Services

async function pageServices(root) {
  const r = await GET("/services");
  const filter = input({ placeholder: t("Filter services…"), style: { maxWidth: "260px", height: "34px" } });
  let onlyEnabled = true;
  const tbody = h("tbody");
  const CRIT = ["sshd", "iwd", "wally-web", "tab3-web", "udev", "dbus"];
  const STATUS = { started: ["ok", t("svc|running")], stopped: ["", t("svc|stopped")], crashed: ["danger", t("crashed")], starting: ["warn", t("starting")], stopping: ["warn", t("stopping")], inactive: ["", t("inactive")] };
  const SELF = ["wally-web", "tab3-web"]; // this panel
  const act = async (btn, s, a) => {
    if ((a === "stop" || a === "restart") && CRIT.includes(s.name) &&
      !(await confirmBox(t(a === "stop" ? "Stop «{name}»?" : "Restart «{name}»?", { name: s.name }), SELF.includes(s.name) ? t("It is this panel: the page will stop answering.") : t("It is an important service: you could lose access to the tablet."), t("Go ahead")))) return;
    await busy(btn, () => POST(`/services/${s.name}/${a}`), t("{name}: done", { name: s.name }));
    if (!SELF.includes(s.name)) refresh();
  };
  const render = (list) => {
    const q = filter.value.toLowerCase();
    tbody.replaceChildren(...list.filter((s) => (!q || s.name.includes(q)) && (!onlyEnabled || s.runlevels || s.status === "started")).map((s) => {
      const [kind, label] = STATUS[s.status] || ["", s.status];
      const enabled = (s.runlevels || "").split(/\s+/).includes("default");
      return h("tr",
        h("td", h("b", s.name)),
        h("td", h("span.badge" + (kind ? "." + kind : ""), label)),
        h("td.muted", s.runlevels || "—"),
        h("td", toggle(enabled, null, (v) => act(null, s, v ? "enable" : "disable"))),
        h("td.actions",
          s.status === "started"
            ? [h("button.btn.sm", { onclick: (e) => act(e.currentTarget, s, "restart") }, icon("refresh"), t("Restart")),
              h("button.btn.sm", { onclick: (e) => act(e.currentTarget, s, "stop") }, icon("stop"), t("Stop"))]
            : h("button.btn.sm", { onclick: (e) => act(e.currentTarget, s, "start") }, icon("play"), t("Start"))));
    }));
  };
  async function refresh() { const x = await GET("/services"); r.services = x.services; render(r.services); }
  filter.oninput = () => render(r.services);
  render(r.services);
  root.replaceChildren(card({ title: t("Services"), iconName: "server", sub: t("«At boot» = service in the default runlevel"),
    actions: h("div.row", toggle(onlyEnabled, t("Only used"), (v) => { onlyEnabled = v; render(r.services); }), filter) },
  h("div.table-wrap", h("table.table", h("thead", h("tr", h("th", t("Service")), h("th", t("State")), h("th", "Runlevel"), h("th", t("At boot")), h("th", ""))), tbody))));
}

// ====================================================================== Logs

async function pageLogs(root) {
  let source = new URLSearchParams(location.hash.split("?")[1] || "").get("s") || "gui";
  let lines = 300, follow = true, text = "";
  const view = h("pre.log-view");
  const search = input({ placeholder: t("Search in the log…"), style: { maxWidth: "240px", height: "34px" } });
  const esc = (s) => s.replace(/[&<>]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;" }[c]));
  const show = () => {
    const q = search.value.trim();
    view.innerHTML = q ? esc(text).split(esc(q)).join(`<mark>${esc(q)}</mark>`) : esc(text || t("(empty)"));
    if (follow) view.scrollTop = view.scrollHeight;
  };
  const load = async () => { try { text = (await GET(`/logs?source=${source}&lines=${lines}`)).text; show(); } catch (e) { text = e.message; show(); } };
  search.oninput = show;
  const SOURCES = [["gui", t("Display app")], ["web", t("Web panel")], ["update", t("Updates")], ["system", t("System")], ["kernel", "Kernel"], ["apk", t("Packages")]];
  root.replaceChildren(card({ title: t("Logs"), iconName: "file" },
    h("div.row", { style: { marginBottom: "14px" } },
      segmented(SOURCES, source, (v) => { source = v; load(); }),
      h("span.spacer"),
      select([[100, t("100 lines")], [300, t("300 lines")], [1000, t("1000 lines")], [5000, t("5000 lines")]], lines, { style: { width: "130px", height: "34px" }, onchange: (e) => { lines = +e.target.value; load(); } }),
      search,
      toggle(follow, t("Follow"), (v) => { follow = v; }),
      h("button.btn.sm", { onclick: () => {
        const a = h("a", { href: URL.createObjectURL(new Blob([text], { type: "text/plain" })), download: `wally-${source}.log` }); a.click();
      } }, icon("download"), t("Download"))),
    view));
  await load();
  every(4000, () => { if (follow) load(); });
}

// ====================================================================== Updates

async function pageUpdate(root) {
  const u = await GET("/update");
  const s = u.settings;

  // --- version in use
  const verCard = card({ title: t("Version in use"), iconName: "layers", iconKind: "ok" },
    h("div.stat-value", u.current),
    h("div.stat-sub.mt", t("The firmware includes the display app and this web panel.")),
    h("dl.kv.mt",
      h("dt", t("Previous")), h("dd", u.previous || "—"),
      h("dt", t("Installed")), h("dd", h("div.row", (u.releases || []).map((r) => r === u.current ? h("span.badge.ok", r) :
        h("button.btn.sm", { onclick: async (e) => {
          if (!(await confirmBox(t("Switch to version {v}?", { v: r }), t("Display app and web panel will restart; if the version does not start, the tablet goes back to the current one by itself."), t("Activate"), "primary"))) return;
          await busy(e.currentTarget, () => POST("/update/rollback", { version: r }));
          waitForTablet(r);
        } }, t("Activate "), r))))),
    u.previous ? h("div.mt", h("button.btn", { onclick: async (e) => {
      if (!(await confirmBox(t("Go back to version {v}?", { v: u.previous }), t("Display app and web panel will restart."), t("Go back")))) return;
      await busy(e.currentTarget, () => POST("/update/rollback"));
      waitForTablet(u.previous);
    } }, icon("reboot"), t("Back to {v}", { v: u.previous }))) : null);

  // --- manual upload
  const fileIn = h("input", { type: "file", accept: ".tar.gz,.tgz,application/gzip", style: { display: "none" }, onchange: () => fileIn.files[0] && uploadFile(fileIn.files[0]) });
  const prog = h("div.progress-line", { style: { display: "none" } }, h("span"));
  const drop = h("div.dropzone", { onclick: () => fileIn.click(),
    ondragover: (e) => { e.preventDefault(); drop.classList.add("over"); },
    ondragleave: () => drop.classList.remove("over"),
    ondrop: (e) => { e.preventDefault(); drop.classList.remove("over"); if (e.dataTransfer.files[0]) uploadFile(e.dataTransfer.files[0]); } },
  icon("upload"), h("div", h("b", t("Drop the package here")), t(" or click to choose it")), h("div.hint", t("File wally-<version>.tar.gz")));
  function uploadFile(f) {
    if (!/\.(tar\.gz|tgz)$/.test(f.name)) return toast(t("A .tar.gz file is needed"), "err");
    confirmBox(t("Install «{name}»?", { name: f.name }), t("The package is checked, then display app and web panel restart with the new version. If it does not start, the tablet goes back to the current version by itself."), t("Install"), "primary").then((ok) => {
      if (!ok) return;
      const fd = new FormData(); fd.append("file", f);
      const xhr = new XMLHttpRequest();
      prog.style.display = "block";
      xhr.upload.onprogress = (e) => { if (e.lengthComputable) prog.firstChild.style.width = (100 * e.loaded / e.total) + "%"; };
      xhr.onload = () => {
        let r = {}; try { r = JSON.parse(xhr.responseText); } catch (e) { /* */ }
        if (xhr.status === 200) { toast(t("Version {v} installed: activating", { v: r.version }), "ok"); waitForTablet(r.version); }
        else { toast(r.error || t("Installation failed"), "err"); prog.style.display = "none"; }
      };
      xhr.onerror = () => { toast(t("Upload interrupted"), "err"); prog.style.display = "none"; };
      xhr.open("POST", "/api/update/upload"); xhr.setRequestHeader("X-Lang", LANG); xhr.send(fd);
    });
  }
  const manual = card({ title: t("Manual update"), iconName: "upload", sub: t("Upload a package prepared on the PC") }, drop, fileIn, prog,
    h("details.more.mt", h("summary", t("Package format")),
      h("pre", "wally-0.6.0.tar.gz\n├── manifest.json   {\"version\":\"0.6.0\",\"files\":{\"wally-gui\":\"<sha256>\",\"wally-web\":\"<sha256>\",…}}\n├── wally-gui, wally-web\n└── setup.sh, wally-gui.initd, wally-web.initd, 71-backlight.rules\n\n" + t("Made on the PC with: webserver/scripts/crea-pacchetto.sh"))));

  // --- automatic
  const fServer = input({ value: s.update_server, placeholder: "xxx.xxx.xxx.xxx" });
  const urlHint = h("div.help");
  const showUrl = () => {
    const v = fServer.value.trim();
    urlHint.textContent = !v ? t("IP of the server or full URL.") : t("Address used: ") + (v.includes("://") ? v : v.includes(":") || v.includes("/") ? "http://" + v : `http://${v}:8090/wally`) + "/manifest.json";
  };
  fServer.oninput = showUrl; showUrl();
  let auto = s.auto_update;
  const hours = select([[1, t("every hour")], [6, t("every 6 hours")], [12, t("every 12 hours")], [24, t("once a day")], [168, t("once a week")]], s.check_hours);
  const result = h("div.mt");
  const showResult = (avail, err, last) => {
    result.replaceChildren(...[
      err ? h("div.alert.danger", icon("alert"), h("div", h("b", t("Check failed. ")), err)) :
        avail ? h("div.alert.ok", icon("download"), h("div.grow", h("b", t("Version {v} is available", { v: avail.version })), avail.notes ? h("div", avail.notes) : null),
          h("button.btn.sm.primary", { onclick: async (e) => {
            if (!(await confirmBox(t("Install version {v}?", { v: avail.version }), t("Display app and web panel will restart. If the new version does not start, the tablet goes back to the current one by itself."), t("Install"), "primary"))) return;
            const r = await busy(e.currentTarget, () => POST("/update/install"));
            waitForTablet(r.version);
          } }, t("Install"))) :
          last ? h("div.alert.info", icon("check"), h("div", t("The firmware is up to date."))) : null,
      last ? h("div.hint.mt", t("Last check: {when}", { when: last })) : null].filter(Boolean));
  };
  showResult(u.available, u.last_error, u.last_check);
  const autoCard = card({ title: t("Update from the server"), iconName: "update", sub: t("The tablet downloads the package from your server"),
    foot: [
      h("button.btn", { onclick: async (e) => {
        try { const r = await busy(e.currentTarget, () => POST("/update/check")); showResult(r.available, null, new Date().toLocaleString(LOCALE)); }
        catch (err) { showResult(null, err.message, new Date().toLocaleString(LOCALE)); }
      } }, icon("search"), t("Check now")),
      h("button.btn.primary", { onclick: (e) => busy(e.currentTarget, () => POST("/update/settings", { update_server: fServer.value.trim(), auto_update: auto, check_hours: +hours.value, port: s.port }), t("Settings saved")) }, t("Save"))] },
  h("div.form",
    field(t("Update server"), fServer, urlHint),
    toggle(auto, t("Install new versions automatically"), (v) => auto = v),
    field(t("Check frequency"), hours)),
  result);

  // --- log
  const logView = h("pre.log-view", { style: { height: "260px", minHeight: "0" } });
  GET("/logs?source=update&lines=200").then((r) => { logView.textContent = r.text || t("(no update done yet)"); logView.scrollTop = logView.scrollHeight; }).catch(() => {});

  root.replaceChildren(h("div.grid.cols-2", verCard, autoCard, manual,
    card({ title: t("Update log"), iconName: "file" }, logView)));
}

// ====================================================================== Backup

async function pageBackup(root) {
  const fileIn = h("input", { type: "file", accept: ".json,application/json", style: { display: "none" }, onchange: async () => {
    const f = fileIn.files[0]; if (!f) return;
    let doc;
    try { doc = JSON.parse(await f.text()); } catch (e) { return toast(t("Invalid file"), "err"); }
    if (doc.type !== "wally-backup" && doc.type !== "tab3-backup") return toast(t("This is not a Wally backup"), "err");
    const what = [doc.hostname && t("name «{name}»", { name: doc.hostname }), doc.timezone && t("time zone"), doc.gui_config && t("configuration of the display app"), doc.gui_layout && t("screens"), doc.gui_cameras && t("cameras"), doc.webcam && "webcam",
      doc.web_config && t("update settings"), doc.authorized_keys != null && t("SSH keys"), doc.wifi && doc.wifi.length && t("{n} Wi-Fi networks", { n: doc.wifi.length })].filter(Boolean);
    if (!(await confirmBox(t("Restore the backup?"), h("div", h("p", t("Backup of {when} (firmware {fw}). These will be replaced:", { when: doc.created || "?", fw: doc.firmware || "?" })), h("ul", what.map((w) => h("li", w)))), t("Restore")))) return;
    try { const r = await POST("/restore", doc); toast(t("Restored: ") + r.restored.join(", "), "ok"); } catch (e) { toast(e.message, "err"); }
    fileIn.value = "";
  } });
  root.replaceChildren(h("div.grid.cols-2",
    card({ title: t("Export configuration"), iconName: "download", sub: t("A JSON file with all the settings") },
      h("ul.muted", h("li", t("device name and time zone")), h("li", t("configuration of the display app (MQTT broker, screens, cameras)")), h("li", t("update settings")), h("li", t("authorised SSH keys")), h("li", t("saved Wi-Fi networks"))),
      h("div.alert.warn.mt", icon("alert"), h("div", t("The file contains the passwords of the Wi-Fi, of the MQTT broker and of the cameras: keep it in a safe place."))),
      h("div.mt", h("a.btn.primary", { href: "/api/backup" }, icon("download"), t("Download backup")))),
    card({ title: t("Restore"), iconName: "upload", sub: t("Upload a backup exported earlier") },
      h("div.dropzone", { onclick: () => fileIn.click() }, icon("upload"), h("div", h("b", t("Choose a backup file"))), h("div.hint", t("wally-backup-<name>.json"))), fileIn,
      h("div.hint.mt", t("After restoring, the display app is restarted. User passwords are not part of the backup.")))));
}

// ====================================================================== Terminal

function pageTerminal(root) {
  if (!window.Terminal) { root.replaceChildren(h("div.alert.danger", icon("alert"), t("xterm.js not loaded"))); return; }
  let fontSize = +(localStorage.getItem("wally.termFont") || localStorage.getItem("tab3.termFont") || 14);
  const box = h("div.term-wrap");
  const stateBadge = h("span.badge", t("connecting…"));
  const term = new Terminal({
    fontSize, fontFamily: 'ui-monospace, "JetBrains Mono", Menlo, Consolas, monospace', cursorBlink: true, scrollback: 5000,
    theme: { background: "#0b1220", foreground: "#d6deeb", cursor: "#7aa2ff", selectionBackground: "#2b3a55",
      black: "#1e293b", red: "#f87171", green: "#4ade80", yellow: "#facc15", blue: "#60a5fa", magenta: "#c084fc", cyan: "#22d3ee", white: "#e2e8f0" },
  });
  const fit = new FitAddon.FitAddon();
  term.loadAddon(fit);
  let ws = null;
  const send = (o) => { if (ws && ws.readyState === 1) ws.send(JSON.stringify(o)); };
  const resize = () => { try { fit.fit(); send({ t: "r", c: term.cols, r: term.rows }); } catch (e) { /* */ } };
  function connect() {
    if (ws) ws.close();
    ws = new WebSocket((location.protocol === "https:" ? "wss://" : "ws://") + location.host + "/api/terminal");
    ws.binaryType = "arraybuffer";
    ws.onopen = () => { stateBadge.className = "badge ok"; stateBadge.textContent = t("connected"); resize(); term.focus(); };
    ws.onmessage = (e) => term.write(typeof e.data === "string" ? e.data : new Uint8Array(e.data));
    ws.onclose = () => { stateBadge.className = "badge danger"; stateBadge.textContent = t("disconnected"); term.write("\r\n\x1b[90m[" + t("session ended — press «New session»") + "]\x1b[0m\r\n"); };
  }
  term.onData((d) => send({ t: "i", d }));
  const setFont = (d) => { fontSize = Math.max(10, Math.min(24, fontSize + d)); term.options.fontSize = fontSize; localStorage.setItem("wally.termFont", fontSize); resize(); };
  root.replaceChildren(h("div",
    h("div.term-bar",
      h("div.alert.warn", { style: { padding: "8px 12px", flex: "1" } }, icon("alert"), h("div", t("Shell of "), h("b", "root"), t(": the commands have full control of the tablet."))),
      stateBadge,
      h("button.btn.sm", { onclick: () => setFont(-1), title: t("Smaller text") }, "A−"),
      h("button.btn.sm", { onclick: () => setFont(1), title: t("Larger text") }, "A+"),
      h("button.btn.sm", { onclick: () => term.clear() }, t("Clear")),
      h("button.btn.sm.primary", { onclick: () => { term.reset(); connect(); } }, icon("refresh"), t("New session"))),
    box));
  term.open(box);
  const ro = new ResizeObserver(() => resize());
  ro.observe(box);
  connect();
  onLeave(() => { ro.disconnect(); if (ws) ws.close(); term.dispose(); });
}

// ====================================================================== start

buildNav();
window.addEventListener("hashchange", route);
route();
refreshPills();
setInterval(refreshPills, 10000);
