/* tab3 · pannello di controllo — JavaScript senza dipendenze (a parte xterm.js per il terminale) */
"use strict";

// ====================================================================== utilità

const ICONS = {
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

/** Crea un elemento: h("div.card#id", {onclick}, figli...) */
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
  const opt = { method, headers: {} };
  if (body !== undefined) {
    opt.headers["Content-Type"] = "application/json";
    opt.body = JSON.stringify(body);
  }
  let res;
  try {
    res = await fetch("/api" + path, opt);
  } catch (e) {
    throw new Error("Tablet non raggiungibile");
  }
  let data = null;
  try { data = await res.json(); } catch (e) { /* risposta vuota */ }
  if (!res.ok) throw new Error((data && data.error) || `Errore ${res.status}`);
  return data;
}
const GET = (p) => api("GET", p);
const POST = (p, b) => api("POST", p, b === undefined ? {} : b);

function toast(msg, kind = "ok") {
  const t = h("div.toast." + kind, icon(kind === "ok" ? "check" : kind === "err" ? "alert" : "info"), h("div", msg));
  document.getElementById("toasts").appendChild(t);
  setTimeout(() => t.remove(), kind === "err" ? 7000 : 3500);
}

/** Esegue un'azione asincrona mostrando lo stato nel pulsante e un messaggio. */
async function busy(btn, fn, okMsg) {
  const old = btn ? Array.from(btn.childNodes) : null;
  if (btn) { btn.disabled = true; btn.replaceChildren(h("span.spin"), h("span", "Attendere…")); }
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

function confirmBox(title, text, okLabel = "Conferma", kind = "danger") {
  return modal({
    title, body: h("div", text), iconName: kind === "danger" ? "alert" : "info", iconKind: kind === "danger" ? "danger" : "",
    actions: [{ label: "Annulla", value: false }, { label: okLabel, kind, value: true }],
  }).then((v) => v === true);
}

const fmtBytes = (b) => {
  if (b == null) return "—";
  const u = ["B", "KB", "MB", "GB", "TB"]; let i = 0;
  while (b >= 1024 && i < u.length - 1) { b /= 1024; i++; }
  return (b >= 100 || i === 0 ? b.toFixed(0) : b.toFixed(1)).replace(".", ",") + " " + u[i];
};
const fmtNum = (n, d = 1) => n == null ? "—" : Number(n).toFixed(d).replace(".", ",");
function fmtUptime(s) {
  s = Math.floor(s || 0);
  const d = Math.floor(s / 86400), hh = Math.floor((s % 86400) / 3600), mm = Math.floor((s % 3600) / 60);
  return (d ? d + " g " : "") + (d || hh ? hh + " h " : "") + mm + " min";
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

// ====================================================================== struttura e navigazione

const PAGES = [
  { group: "Generale" },
  { id: "overview", title: "Panoramica", icon: "dashboard", sub: "Stato del tablet in tempo reale", render: pageOverview },
  { id: "network", title: "Rete", icon: "wifi", sub: "Wi-Fi, indirizzo IP e nome", render: pageNetwork },
  { id: "display", title: "Schermo", icon: "monitor", sub: "Luminosità, spegnimento e rotazione", render: pageDisplay },
  { id: "audio", title: "Audio", icon: "volume", sub: "Livello dell'altoparlante", render: pageAudio },
  { id: "composer", title: "Composer", icon: "layers", sub: "Schermate del tablet: elementi, posizioni e collegamenti MQTT", render: pageComposer },
  { id: "gui", title: "App grafica", icon: "app", sub: "Stato dell'app e broker MQTT", render: pageGui },
  { group: "Sistema" },
  { id: "time", title: "Data e ora", icon: "clock", sub: "Fuso orario e sincronizzazione", render: pageTime },
  { id: "security", title: "Accesso", icon: "shield", sub: "Password e chiavi SSH", render: pageSecurity },
  { id: "services", title: "Servizi", icon: "server", sub: "Servizi OpenRC", render: pageServices },
  { id: "logs", title: "Registri", icon: "file", sub: "Log di sistema e applicazioni", render: pageLogs },
  { group: "Manutenzione" },
  { id: "update", title: "Aggiornamenti", icon: "update", sub: "Firmware: app grafica e pannello web", render: pageUpdate },
  { id: "backup", title: "Backup", icon: "archive", sub: "Esporta e ripristina la configurazione", render: pageBackup },
  { id: "terminal", title: "Terminale", icon: "terminal", sub: "Shell di root sul tablet", render: pageTerminal },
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
  reb.replaceChildren(icon("reboot"), h("span", "Riavvia"));
  reb.onclick = () => powerAction("reboot");
  const off = document.getElementById("btn-poweroff");
  off.replaceChildren(icon("power"), h("span", "Spegni"));
  off.onclick = () => powerAction("poweroff");
  const menu = document.getElementById("menu-btn");
  menu.replaceChildren(icon("menu"));
  menu.onclick = () => document.getElementById("app").classList.toggle("nav-open");
  document.getElementById("backdrop").onclick = () => document.getElementById("app").classList.remove("nav-open");
}

async function powerAction(action) {
  const reboot = action === "reboot";
  const ok = await confirmBox(reboot ? "Riavviare il tablet?" : "Spegnere il tablet?",
    reboot ? "Il pannello tornerà disponibile dopo circa un minuto."
      : "Per riaccenderlo bisognerà premere il tasto di accensione del tablet.",
    reboot ? "Riavvia" : "Spegni");
  if (!ok) return;
  try {
    await POST("/power", { action });
    toast(reboot ? "Riavvio in corso…" : "Spegnimento in corso…", "info");
    if (reboot) waitForTablet();
  } catch (e) { toast(e.message, "err"); }
}

/** Attende che il tablet torni raggiungibile e ricarica la pagina. */
function waitForTablet(expectVersion) {
  const box = h("div", h("div.row", h("span.spin", { style: { color: "var(--accent)" } }), h("span", "In attesa che il tablet torni disponibile…")));
  const back = h("div.modal-back", h("div.modal", h("div.modal-head", h("h3", "Attendere")), h("div.modal-body", box)));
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
  document.title = `${page.title} · tab3`;
  Promise.resolve(page.render(root)).catch((e) => {
    root.replaceChildren(h("div.alert.danger", icon("alert"), h("div", h("b", "Impossibile caricare la pagina. "), e.message)));
  });
}

// pillole in alto (aggiornate ogni 10 s)
async function refreshPills() {
  try {
    const s = await GET("/status");
    document.getElementById("brand-name").textContent = s.hostname || "tab3";
    document.getElementById("foot-version").textContent = `Firmware ${s.firmware}`;
    const b = s.battery || {};
    const pills = [
      h("span.pill", h("span.dot." + (s.gui.running ? (s.gui.connected ? "ok" : "warn") : "danger")),
        s.gui.running ? (s.gui.connected ? "MQTT connesso" : "MQTT non connesso") : "App ferma"),
      b.capacity != null ? h("span.pill", icon(b.status === "Charging" ? "bolt" : "battery"), `${b.capacity}%`) : null,
      s.wifi.ssid ? h("span.pill", rssiBars(s.wifi.rssi), s.wifi.ssid) : h("span.pill", h("span.dot.danger"), "Wi-Fi scollegato"),
    ];
    document.getElementById("topbar-pills").replaceChildren(...pills.filter(Boolean));
  } catch (e) {
    document.getElementById("topbar-pills").replaceChildren(h("span.pill", h("span.dot.danger"), "Tablet non raggiungibile"));
  }
}

// ====================================================================== Panoramica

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
        h("div", h("h2", s.hostname), h("div.meta", `${s.model || "Samsung SM-T310"} · ${s.os} · kernel ${s.kernel}`)),
        h("div.actions",
          h("button.btn", { onclick: (e) => busy(e.currentTarget, () => POST("/gui/restart"), "App grafica riavviata") }, icon("refresh"), "Riavvia app"),
          h("button.btn", { onclick: () => powerAction("reboot") }, icon("reboot"), "Riavvia"),
          h("button.btn.ghost-danger", { onclick: () => powerAction("poweroff") }, icon("power"), "Spegni"))),
      h("div.grid.cols-4",
        stat("cpu", "Processore", fmtNum(s.cpu, 0), "%", `Carico ${s.load.map((l) => fmtNum(l, 2)).join(" · ")} · ${s.cpus} core`, s.cpu, level(s.cpu)),
        stat("memory", "Memoria", fmtBytes(memUsed), "", `su ${fmtBytes(s.mem.total)} · swap ${fmtBytes(s.swap.total - s.swap.free)}`, memPct, level(memPct)),
        stat("disk", "Spazio", fmtBytes(s.disk && s.disk.used), "", `liberi ${fmtBytes(s.disk && s.disk.free)} su ${fmtBytes(s.disk && s.disk.total)}`, diskPct, level(diskPct, 80, 95)),
        stat(charging ? "bolt" : "battery", "Batteria", b.capacity == null ? "—" : b.capacity, b.capacity == null ? "" : "%",
          `${{ Charging: "In carica", Discharging: "In uso", Full: "Carica", "Not charging": "Non in carica" }[b.status] || b.status || ""}${b.voltage ? " · " + fmtNum(b.voltage, 2) + " V" : ""}${b.temp != null ? " · " + fmtNum(b.temp) + " °C" : ""}`,
          b.capacity, batLevel, batLevel === "ok" ? "ok" : batLevel)),
      h("div.grid.cols-3",
        card({ title: "Rete", iconName: "wifi", sub: s.wifi.ssid ? "Connesso" : "Non connesso", iconKind: s.wifi.ssid ? "ok" : "danger" },
          h("dl.kv",
            h("dt", "Rete Wi-Fi"), h("dd", s.wifi.ssid || "—"),
            h("dt", "Indirizzo IP"), h("dd.mono", s.wifi.ip || "—"),
            h("dt", "Segnale"), h("dd", s.wifi.rssi ? h("span.row", rssiBars(s.wifi.rssi), s.wifi.rssi) : "—"))),
        card({ title: "App grafica", iconName: "app", sub: s.gui.running ? "In esecuzione" : "Ferma", iconKind: s.gui.running ? (s.gui.connected ? "ok" : "warn") : "danger" },
          h("dl.kv",
            h("dt", "MQTT"), h("dd", s.gui.connected ? h("span.badge.ok", "connesso") : h("span.badge.danger", "non connesso")),
            h("dt", "Broker"), h("dd.mono", s.gui.broker || "—"),
            h("dt", "Elementi"), h("dd", s.gui.widgets ?? "—"))),
        card({ title: "Sistema", iconName: "info" },
          h("dl.kv",
            h("dt", "Firmware"), h("dd", s.firmware),
            h("dt", "Acceso da"), h("dd", fmtUptime(s.uptime)),
            h("dt", "Ora del tablet"), h("dd", s.now),
            h("dt", "Temperatura CPU"), h("dd", s.cpu_temp != null ? fmtNum(s.cpu_temp) + " °C" : "—"))))));
  };
  render(await GET("/status"));
  every(5000, async () => { try { render(await GET("/status")); } catch (e) { /* riprova */ } });
}

// ====================================================================== Rete

async function pageNetwork(root) {
  const [w, ip, hn] = await Promise.all([GET("/wifi"), GET("/network/ip"), GET("/hostname")]);

  // --- connessione attuale
  const current = card({ title: "Connessione Wi-Fi", iconName: "wifi", iconKind: w.ssid ? "ok" : "danger", sub: w.ssid ? `Connesso a ${w.ssid}` : "Non connesso" },
    h("dl.kv",
      h("dt", "Stato"), h("dd", w.state === "connected" ? h("span.badge.ok", "connesso") : h("span.badge.warn", w.state || "—")),
      h("dt", "Rete"), h("dd", w.ssid || "—"),
      h("dt", "Indirizzo IP"), h("dd.mono", w.ip ? `${w.ip}/${w.prefix}` : "—"),
      h("dt", "Gateway"), h("dd.mono", w.gateway || "—"),
      h("dt", "DNS"), h("dd.mono", (w.dns || []).join(", ") || "—"),
      h("dt", "Segnale"), h("dd", w.rssi ? h("span.row", rssiBars(w.rssi), w.rssi) : "—"),
      h("dt", "Frequenza"), h("dd", w.frequency ? `${(w.frequency / 1000).toFixed(1).replace(".", ",")} GHz · canale ${w.channel}` : "—"),
      h("dt", "Sicurezza"), h("dd", w.security || "—"),
      h("dt", "Velocità"), h("dd", w.bitrate ? `${Math.round(parseInt(w.bitrate) / 1000)} Mbit/s` : "—"),
      h("dt", "MAC"), h("dd.mono", w.mac || "—")));

  // --- reti disponibili
  const scanList = h("div.list", h("div.empty", "Premi «Cerca reti» per vedere le reti disponibili."));
  const scanBtn = h("button.btn.sm", { onclick: () => doScan() }, icon("search"), "Cerca reti");
  async function doScan() {
    const r = await busy(scanBtn, () => POST("/wifi/scan"));
    const nets = r.networks.sort((a, b) => (b.rssi ?? -100) - (a.rssi ?? -100));
    scanList.replaceChildren(...(nets.length ? nets.map((n) => h("div.list-item",
      rssiBars(n.rssi),
      h("div.grow", h("div.title", n.ssid), h("div.sub", `${n.security === "open" ? "Aperta" : n.security.toUpperCase()} · ${n.rssi != null ? n.rssi + " dBm" : ""}`)),
      n.connected ? h("span.badge.ok", "connessa") : n.known ? h("span.badge.accent", "salvata") : null,
      n.connected ? null : h("button.btn.sm", { onclick: () => connectTo(n) }, "Connetti"))) : [h("div.empty", "Nessuna rete trovata")]));
  }
  async function connectTo(n) {
    let pass = "";
    if (n.security !== "open" && !n.known) {
      const pw = input({ type: "password", placeholder: "Password della rete", autocomplete: "off" });
      const res = await modal({
        title: `Connetti a «${n.ssid}»`, iconName: "wifi",
        body: h("div.form", field("Password", pw), h("div.alert.warn", icon("alert"), h("div", "Se il tablet cambia rete, questa pagina non sarà più raggiungibile a questo indirizzo."))),
        actions: [{ label: "Annulla", value: null }, { label: "Connetti", kind: "primary", onclick: () => pw.value.length >= 8 ? pw.value : (toast("La password deve avere almeno 8 caratteri", "err"), false) }],
      });
      if (!res) return;
      pass = res;
    } else if (!(await confirmBox(`Connettere a «${n.ssid}»?`, "Se il tablet cambia rete, questa pagina non sarà più raggiungibile a questo indirizzo.", "Connetti", "primary"))) return;
    try { await POST("/wifi/connect", { ssid: n.ssid, passphrase: pass }); toast("Connessione in corso…", "info"); } catch (e) { toast(e.message, "err"); }
  }

  // --- reti salvate
  const known = card({ title: "Reti salvate", iconName: "key", sub: "Il tablet si collega da solo a queste reti" },
    h("div.list", (w.known || []).length ? w.known.map((k) => h("div.list-item",
      h("div.grow", h("div.title", k.name), h("div.sub", `${k.security}${k.last ? " · ultima connessione " + k.last : ""}`)),
      k.name === w.ssid ? h("span.badge.ok", "in uso") : null,
      h("button.btn.sm.ghost-danger", { onclick: async (e) => {
        if (!(await confirmBox(`Dimenticare «${k.name}»?`, k.name === w.ssid ? "È la rete in uso: il tablet si scollegherà e questa pagina non sarà più raggiungibile." : "Il tablet non si collegherà più da solo a questa rete.", "Dimentica"))) return;
        await busy(e.target.closest("button"), () => POST("/wifi/forget", { ssid: k.name }), "Rete dimenticata");
        route();
      } }, icon("trash"), "Dimentica"))) : h("div.empty", "Nessuna rete salvata")));

  // --- indirizzo IP
  let mode = ip.mode;
  const fAddr = input({ value: ip.address || "", placeholder: "xxx.xxx.xxx.xxx" });
  const fMask = input({ value: ip.netmask || "255.255.255.0" });
  const fGw = input({ value: ip.gateway || "", placeholder: "xxx.xxx.xxx.xxx" });
  const fDns = input({ value: ip.dns || "", placeholder: "xxx.xxx.xxx.xxx, xxx.xxx.xxx.xxx" });
  const setMode = (m) => { mode = m; [fAddr, fMask, fGw].forEach((f) => f.disabled = m !== "static"); };
  setMode(mode);
  const ipCard = card({
    title: "Indirizzo IP", iconName: "globe", sub: ip.ssid ? `Impostazioni per la rete «${ip.ssid}»` : "Nessuna rete connessa",
    foot: [h("span.hint", "Dopo il salvataggio il tablet si riconnette."),
      h("button.btn.primary", { onclick: async (e) => {
        const msg = mode === "static" ? `Il tablet userà l'indirizzo ${fAddr.value}. Se è diverso da quello attuale, apri il pannello al nuovo indirizzo: http://${fAddr.value}/` : "Il tablet chiederà l'indirizzo al router (DHCP): potrebbe cambiare.";
        if (!(await confirmBox("Applicare le impostazioni di rete?", msg, "Applica", "primary"))) return;
        await busy(e.currentTarget, () => POST("/network/ip", { mode, address: fAddr.value.trim(), netmask: fMask.value.trim(), gateway: fGw.value.trim(), dns: fDns.value }), "Impostazioni applicate: riconnessione in corso");
      } }, "Applica")],
  },
  h("div.form",
    field("Modalità", segmented([["dhcp", "Automatico (DHCP)"], ["static", "Statico"]], mode, setMode)),
    h("div.form.cols-2", field("Indirizzo", fAddr), field("Maschera di rete", fMask), field("Gateway", fGw), field("Server DNS", fDns, "Separati da virgola"))));

  // --- nome
  const fHost = input({ value: hn.hostname });
  const hostCard = card({
    title: "Nome del dispositivo", iconName: "tag", sub: "Nome con cui il tablet si presenta in rete",
    foot: [h("button.btn.primary", { onclick: (e) => busy(e.currentTarget, () => POST("/hostname", { hostname: fHost.value }), "Nome aggiornato").then(refreshPills) }, "Salva")],
  }, field("Nome host", fHost, "Solo lettere minuscole, numeri e trattini"));

  root.replaceChildren(h("div.grid.cols-2",
    current,
    card({ title: "Reti disponibili", iconName: "search", actions: scanBtn }, scanList),
    ipCard, h("div.stack", known, hostCard)));
}

// ====================================================================== configurazione dell'app (condivisa)

async function loadGuiConfig() {
  const r = await GET("/gui/config");
  const c = r.config || {};
  c.mqtt = Object.assign({ host: "", port: 1883, username: "", password: "", client_id: "tab3-gui", discovery_prefix: "homeassistant" }, c.mqtt);
  c.ui = Object.assign({ confirm_devices: ["EE_", "HK-"], hide_devices: [], hidden_entities: [], names: {}, tabs_mode: "area", tabs: [], show_other: true }, c.ui);
  c.display = Object.assign({ brightness: 160, auto_brightness: false, auto_min: 20, auto_max: 255, light_dark: 5, light_bright: 300, screen_off_secs: 120, rotation: 0, renderer: "auto" }, c.display);
  c.audio = Object.assign({ gain_db: 12 }, c.audio);
  return c;
}

// Salvataggi che l'app applica da sola, senza riavvio: uno alla volta e partendo dalla
// configurazione attuale, per non annullare modifiche fatte altrove.
let hotQueue = Promise.resolve();
function hotSave(change, msg) {
  hotQueue = hotQueue.then(async () => {
    const c = await loadGuiConfig();
    change(c);
    await POST("/gui/config", { config: c, restart: false });
    toast(msg, "ok");
  }).catch((e) => toast(e.message, "err"));
}

// ====================================================================== Schermo

async function pageDisplay(root) {
  const [cfg, d] = await Promise.all([loadGuiConfig(), GET("/display")]);
  const max = d.max || 255;
  const pct = (v) => Math.round(100 * v / max);
  const label = h("span.badge.accent", pct(cfg.display.brightness) + "%");
  let timer = null, told = false;
  const preview = (v) => {
    clearTimeout(timer);
    timer = setTimeout(() => POST("/display", { brightness: v }).then((r) => {
      if (r.off && !told) { told = true; toast("Lo schermo del tablet è spento: toccalo per vedere l'anteprima", "info"); }
    }).catch(() => {}), 120);
  };
  const D = cfg.display;
  // le regolazioni della luminosità si salvano subito; l'anteprima in sospeso non deve arrivare dopo
  const KEYS = ["brightness", "auto_brightness", "auto_min", "auto_max", "light_dark", "light_bright"];
  const keep = () => { clearTimeout(timer); const v = Object.fromEntries(KEYS.map((k) => [k, D[k]])); hotSave((c) => Object.assign(c.display, v), "Luminosità salvata"); };
  const slider = h("input", { type: "range", min: 5, max, value: D.brightness, onchange: keep, oninput: (e) => {
    D.brightness = +e.target.value;
    label.textContent = pct(D.brightness) + "%";
    preview(D.brightness);
  } });
  const ends = h("div.row.muted", h("span", "Minima"), h("span.spacer"), h("span", "Massima"));
  const manual = h("div.form", slider, ends);

  // --- luminosità automatica
  const limit = (key, other, sign) => {
    const val = h("span.badge", pct(D[key]) + "%");
    const show = (k, v) => { D[k] = v; limits[k].val.textContent = pct(v) + "%"; limits[k].el.value = v; };
    const el = h("input", { type: "range", min: 5, max, value: D[key], onchange: keep, oninput: (e) => {
      show(key, +e.target.value);
      if (sign * (D[key] - D[other]) > 0) show(other, D[key]); // il minimo non supera mai il massimo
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
        return toast("Il valore di «Piena luce» deve essere più alto di quello di «Buio»", "err");
      }
      D[key] = v; el.value = v; keep();
    };
    return h("div.stack", { style: { gap: "8px" } }, el, h("button.btn", { type: "button", onclick: () => light == null ? toast("Il sensore non risponde", "err") : set(Math.round(light)) }, "Usa la luce di adesso"));
  };
  const now = h("span.badge.accent", light ?? "—");
  const autoBox = h("div.form",
    field("Luce nella stanza adesso", h("div", now), "Numero grezzo del sensore, non lux: più è alto, più c'è luce"),
    field(h("span", "Luminosità al buio ", limits.auto_min.val), limits.auto_min.el),
    field(h("span", "Luminosità in piena luce ", limits.auto_max.val), limits.auto_max.el),
    h("div.form.cols-2",
      field("Buio: luce fino a", reference("light_dark")),
      field("Piena luce: da", reference("light_bright"))),
    h("div.hint", "Per tararla: di sera, con la stanza come la tieni al buio, premi «Usa la luce di adesso» sotto «Buio»; di giorno fai lo stesso sotto «Piena luce». Tra i due valori la luminosità cambia gradualmente, ignorando le ombre di passaggio."));
  const nowOn = h("dd"), nowValue = h("dd");
  const showNow = (s) => {
    light = s.light;
    now.textContent = light ?? "—";
    nowOn.replaceChildren(s.on ? h("span.badge.ok", "accesa") : h("span.badge", "spenta"));
    nowValue.textContent = `${s.brightness ?? "—"} / ${max}`;
    if (D.auto_brightness) label.textContent = s.on ? pct(s.brightness) + "%" : "schermo spento";
  };
  const showMode = () => {
    manual.style.display = D.auto_brightness ? "none" : "";
    autoBox.style.display = D.auto_brightness ? "" : "none";
    label.textContent = pct(D.brightness) + "%";
  };
  const autoToggle = toggle(D.auto_brightness, "Regola da sola con il sensore di luce", (v) => { D.auto_brightness = v; showMode(); keep(); });
  showMode();
  showNow(d);
  every(1000, () => GET("/display").then(showNow).catch(() => {}));
  const off = select([[0, "Mai"], [30, "30 secondi"], [60, "1 minuto"], [120, "2 minuti"], [300, "5 minuti"], [600, "10 minuti"], [1800, "30 minuti"], [3600, "1 ora"]],
    cfg.display.screen_off_secs, { onchange: (e) => cfg.display.screen_off_secs = +e.target.value });
  const rot = segmented([[0, "0°"], [90, "90°"], [180, "180°"], [270, "270°"]], cfg.display.rotation, (v) => cfg.display.rotation = v);
  const rend = segmented([["auto", "GPU (accelerazione hardware)"], ["software", "Solo CPU"]], cfg.display.renderer, (v) => cfg.display.renderer = v);
  const gui = await GET("/gui/state");
  const active = ((gui.state || {}).renderer) || "—";

  root.replaceChildren(h("div.grid.cols-2",
    card({ title: "Luminosità", iconName: "sun", actions: label, sub: "Si applica subito, senza riavviare l'app" },
      h("div.form", d.light != null || D.auto_brightness ? autoToggle : null, manual, autoBox)),
    card({ title: "Spegnimento automatico", iconName: "power", sub: "Lo schermo si spegne quando non viene toccato" },
      h("div.form", field("Spegni lo schermo dopo", off),
        h("div.alert.info", icon("info"), h("div", "Lo schermo si riaccende toccandolo (il primo tocco non attiva comandi) o premendo il tasto di accensione, che serve anche a spegnerlo subito.")))),
    card({ title: "Rotazione", iconName: "rotate", sub: "Orientamento dell'interfaccia" },
      h("div.form", rot, h("div.hint", "0° = verticale con il tasto Home in basso. A 90° e 270° l'interfaccia diventa orizzontale."))),
    card({ title: "Disegno dell'interfaccia", iconName: "cpu", sub: "Chi disegna lo schermo dell'app" },
      h("div.form", rend,
        h("dl.kv", h("dt", "In uso ora"), h("dd", h("span.badge" + (active === "GPU" ? ".ok" : ""), active))),
        h("div.hint", "GPU: Mali-400 con OpenGL ES 2.0 (driver lima); se non parte, l'app passa da sola al disegno con la CPU."))),
    card({ title: "Schermo", iconName: "monitor" },
      h("dl.kv", h("dt", "Risoluzione"), h("dd", (gui.state || {}).screen ? `${gui.state.screen.width} × ${gui.state.screen.height}` : "—"), h("dt", "Retroilluminazione"), nowOn,
        h("dt", "Valore attuale"), nowValue)),
    h("div.span-all", h("div.row", h("span.spacer"),
      h("button.btn.primary", { onclick: (e) => busy(e.currentTarget, () => POST("/gui/config", { config: cfg }), "Impostazioni salvate: app riavviata") }, icon("check"), "Salva e riavvia l'app")))));
}

// ====================================================================== Audio

async function pageAudio(root) {
  const cfg = await loadGuiConfig();
  const text = (db) => db ? `+${db} dB (${(10 ** (db / 20)).toFixed(1).replace(".", ",")}×)` : "0 dB (nessuno)";
  const label = h("span.badge.accent", text(cfg.audio.gain_db));
  const save = (db) => hotSave((c) => { c.audio.gain_db = db; }, "Guadagno salvato"); // al rilascio del cursore
  const slider = h("input", { type: "range", min: 0, max: 24, step: 1, value: cfg.audio.gain_db,
    oninput: (e) => { label.textContent = text(+e.target.value); }, onchange: (e) => save(+e.target.value) });
  root.replaceChildren(h("div.grid.cols-2",
    card({ title: "Guadagno dell'altoparlante", iconName: "volume", actions: label, sub: "Amplifica l'audio delle telecamere" },
      h("div.form", slider, h("div.row.muted", h("span", "Nessuno"), h("span.spacer"), h("span", "Massimo")),
        h("button.btn", { onclick: () => { slider.value = 12; label.textContent = text(12); save(12); } }, "Ripristina +12 dB"),
        h("div.alert.info", icon("info"), h("div", "Si applica entro un paio di secondi e resta salvato: apri una telecamera a schermo intero sul tablet e regola ascoltando. I pulsanti − e + sul tablet regolano il volume entro questo livello.")),
        h("div.hint", "I suoni più forti vengono limitati per non sovraccaricare gli altoparlanti. Valori alti aumentano anche il fruscio.")))));
}

// ====================================================================== App grafica

async function pageGui(root) {
  const [cfg, st] = await Promise.all([loadGuiConfig(), GET("/gui/state")]);
  const state = st.state || {};
  let dirty = false;
  const saveBar = h("div.savebar", { style: { display: "none" } }, icon("info"), h("div.grow", "Ci sono modifiche non salvate."),
    h("button.btn.sm", { onclick: () => route() }, "Annulla"),
    h("button.btn.sm.primary", { onclick: (e) => save(e.currentTarget) }, "Salva e riavvia l'app"));
  const touch = () => { dirty = true; saveBar.style.display = "flex"; };
  async function save(btn) {
    await busy(btn, () => POST("/gui/config", { config: cfg }), "Configurazione salvata: app riavviata");
    dirty = false; saveBar.style.display = "none";
  }
  window.onbeforeunload = () => dirty ? true : undefined;
  onLeave(() => { window.onbeforeunload = null; });

  // --- stato
  const status = card({ title: "Stato", iconName: "app", iconKind: st.running ? (state.connected ? "ok" : "warn") : "danger",
    actions: h("button.btn.sm", { onclick: (e) => busy(e.currentTarget, () => POST("/gui/restart"), "App riavviata") }, icon("refresh"), "Riavvia app") },
  h("dl.kv",
    h("dt", "App"), h("dd", st.running ? h("span.badge.ok", "in esecuzione") : h("span.badge.danger", "ferma")),
    h("dt", "MQTT"), h("dd", state.connected ? h("span.badge.ok", "connesso") : h("span.badge.danger", "non connesso")),
    h("dt", "Schermo"), h("dd", state.screen ? `${state.screen.width} × ${state.screen.height}` : "—"),
    h("dt", "Schede"), h("dd", (state.tabs || []).join(" · ") || "nessuna"),
    h("dt", "Elementi"), h("dd", `${state.widgets || 0} (${state.topics || 0} topic ascoltati)`)),
  state.layout_error ? h("div.alert.danger.mt", icon("alert"), state.layout_error) : null,
  h("div.mt", h("a", { href: "#/composer" }, "Apri il composer delle schermate")));

  // --- MQTT
  const m = cfg.mqtt;
  const bind = (obj, key, attrs = {}, num = false) => input(Object.assign({ value: obj[key] ?? "", oninput: (e) => { obj[key] = num ? +e.target.value : e.target.value; touch(); } }, attrs));
  const pw = bind(m, "password", { type: "password", autocomplete: "off" });
  const mqtt = card({ title: "Broker MQTT", iconName: "mqtt", sub: "Usato dall'app e dalla ricerca dei dispositivi" },
    h("div.form.cols-2",
      field("Indirizzo", bind(m, "host", { placeholder: "xxx.xxx.xxx.xxx" })),
      field("Porta", bind(m, "port", { type: "number", min: 1, max: 65535 }, true)),
      field("Utente", bind(m, "username", { autocomplete: "off" })),
      field("Password", h("div.input-group", pw, h("button.btn.icon", { type: "button", title: "Mostra", onclick: () => pw.type = pw.type === "password" ? "text" : "password" }, icon("eye")))),
      field("Client ID", bind(m, "client_id"), "Dev'essere diverso per ogni tablet. Con «tab3-gui» si aggiungono da sole le ultime cifre del MAC."),
      field("Prefisso discovery", bind(m, "discovery_prefix"), "Di solito «homeassistant»; serve solo alla ricerca")));

  // --- conferme
  const safety = card({ title: "Conferme", iconName: "shield", sub: "Per gli elementi creati d'ora in poi con il composer" },
    field("Chiedi conferma per i dispositivi che iniziano con", input({ value: cfg.ui.confirm_devices.join(", "), placeholder: "EE_, HK-", oninput: (e) => { cfg.ui.confirm_devices = e.target.value.split(",").map((s) => s.trim()).filter(Boolean); touch(); } }),
      "Separati da virgole. Per pulsanti e serrature la conferma è già attiva in partenza; si cambia elemento per elemento nel composer."));

  root.replaceChildren(h("div.stack", h("div.grid.cols-2", status, mqtt), safety, saveBar));
}

// ====================================================================== Data e ora

async function pageTime(root) {
  const t = await GET("/time");
  const offset = new Date(t.now).getTime() - Date.now();
  const clock = h("div.stat-value");
  const tick = () => { const d = new Date(Date.now() + offset); clock.textContent = d.toLocaleTimeString("it-IT"); clockDate.textContent = d.toLocaleDateString("it-IT", { weekday: "long", day: "numeric", month: "long", year: "numeric" }); };
  const clockDate = h("div.stat-sub");
  tick(); every(1000, tick);

  const zoneList = h("datalist#zones", t.zones.map((z) => h("option", { value: z })));
  const tz = input({ value: t.timezone, list: "zones" });
  let ntp = t.ntp;
  const server = input({ value: t.ntp_server });
  const manual = input({ type: "datetime-local", step: 1, value: t.now.slice(0, 19) });
  const setNtp = (v) => { ntp = v; manual.disabled = v; server.disabled = !v; };
  const ntpToggle = toggle(ntp, "Sincronizza l'ora da Internet (NTP)", setNtp);
  setNtp(ntp);

  root.replaceChildren(h("div.grid.cols-2",
    card({ title: "Ora del tablet", iconName: "clock", sub: t.timezone }, clock, clockDate,
      h("div.hint.mt", t.ntp_running ? "Sincronizzazione NTP attiva" : "Sincronizzazione NTP non attiva")),
    card({ title: "Fuso orario", iconName: "globe", foot: [h("button.btn.primary", { onclick: (e) => busy(e.currentTarget, () => POST("/time", { timezone: tz.value.trim() }), "Fuso orario aggiornato").then(() => route()) }, "Salva")] },
      field("Fuso orario", tz, "Scrivi per cercare, es. «Europe/Rome»"), zoneList),
    card({ title: "Sincronizzazione", iconName: "refresh", cls: ".span-all",
      foot: [h("button.btn.primary", { onclick: (e) => busy(e.currentTarget, () => POST("/time", { ntp, ntp_server: server.value.trim(), datetime: ntp ? null : manual.value }), "Impostazioni dell'ora salvate").then(() => route()) }, "Salva")] },
    h("div.form", ntpToggle,
      h("div.form.cols-2", field("Server NTP", server, "Es. pool.ntp.org o l'IP del router"), field("Data e ora manuali", manual, "Usate solo se la sincronizzazione è disattivata"))))));
}

// ====================================================================== Accesso

async function pageSecurity(root) {
  const k = await GET("/sshkeys");
  const pwCard = (user, title, sub) => {
    const a = input({ type: "password", autocomplete: "new-password" });
    const b = input({ type: "password", autocomplete: "new-password" });
    return card({ title, sub, iconName: "lock",
      foot: [h("button.btn.primary", { onclick: (e) => {
        if (!a.value) return toast("Inserisci la nuova password", "err");
        if (a.value !== b.value) return toast("Le due password non coincidono", "err");
        busy(e.currentTarget, () => POST("/password", { user, password: a.value }), "Password cambiata").then(() => { a.value = b.value = ""; });
      } }, "Cambia password")] },
    h("div.form", field("Nuova password", a), field("Ripeti la password", b)));
  };
  const keys = h("textarea.input", { rows: 8, spellcheck: "false", placeholder: "ssh-ed25519 AAAA… utente@pc" }, k.keys);
  root.replaceChildren(h("div.stack",
    h("div.alert.warn", icon("alert"), h("div", h("b", "Il pannello non ha login. "), "Chiunque raggiunga il tablet in rete può cambiarne le impostazioni e usare il terminale come root. Tieni il tablet su una rete isolata.")),
    h("div.grid.cols-2",
      pwCard("user", "Password di «user»", "Utente usato da SSH, sudo e dall'app grafica"),
      pwCard("root", "Password di «root»", "Amministratore del sistema")),
    card({ title: "Chiavi SSH autorizzate", iconName: "key", sub: "Utente «user» · una chiave pubblica per riga",
      foot: [h("span.hint", "Attenzione: togliendo la tua chiave non potrai più entrare via SSH senza password."),
        h("button.btn.primary", { onclick: (e) => busy(e.currentTarget, () => POST("/sshkeys", { keys: keys.value }), "Chiavi salvate") }, "Salva chiavi")] }, keys)));
}

// ====================================================================== Servizi

async function pageServices(root) {
  const r = await GET("/services");
  const filter = input({ placeholder: "Filtra servizi…", style: { maxWidth: "260px", height: "34px" } });
  let onlyEnabled = true;
  const tbody = h("tbody");
  const CRIT = ["sshd", "iwd", "tab3-web", "udev", "dbus"];
  const STATUS = { started: ["ok", "attivo"], stopped: ["", "fermo"], crashed: ["danger", "in errore"], starting: ["warn", "in avvio"], stopping: ["warn", "in arresto"], inactive: ["", "inattivo"] };
  const act = async (btn, s, a) => {
    if ((a === "stop" || a === "restart") && CRIT.includes(s.name) &&
      !(await confirmBox(`${a === "stop" ? "Fermare" : "Riavviare"} «${s.name}»?`, s.name === "tab3-web" ? "È questo pannello: la pagina smetterà di rispondere." : "È un servizio importante: potresti perdere l'accesso al tablet.", "Procedi"))) return;
    await busy(btn, () => POST(`/services/${s.name}/${a}`), `${s.name}: fatto`);
    if (s.name !== "tab3-web") refresh();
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
            ? [h("button.btn.sm", { onclick: (e) => act(e.currentTarget, s, "restart") }, icon("refresh"), "Riavvia"),
              h("button.btn.sm", { onclick: (e) => act(e.currentTarget, s, "stop") }, icon("stop"), "Ferma")]
            : h("button.btn.sm", { onclick: (e) => act(e.currentTarget, s, "start") }, icon("play"), "Avvia")));
    }));
  };
  async function refresh() { const x = await GET("/services"); r.services = x.services; render(r.services); }
  filter.oninput = () => render(r.services);
  render(r.services);
  root.replaceChildren(card({ title: "Servizi", iconName: "server", sub: "«All'avvio» = servizio nel runlevel default",
    actions: h("div.row", toggle(onlyEnabled, "Solo usati", (v) => { onlyEnabled = v; render(r.services); }), filter) },
  h("div.table-wrap", h("table.table", h("thead", h("tr", h("th", "Servizio"), h("th", "Stato"), h("th", "Runlevel"), h("th", "All'avvio"), h("th", ""))), tbody))));
}

// ====================================================================== Registri

async function pageLogs(root) {
  let source = new URLSearchParams(location.hash.split("?")[1] || "").get("s") || "gui";
  let lines = 300, follow = true, text = "";
  const view = h("pre.log-view");
  const search = input({ placeholder: "Cerca nel log…", style: { maxWidth: "240px", height: "34px" } });
  const esc = (s) => s.replace(/[&<>]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;" }[c]));
  const show = () => {
    const q = search.value.trim();
    view.innerHTML = q ? esc(text).split(esc(q)).join(`<mark>${esc(q)}</mark>`) : esc(text || "(vuoto)");
    if (follow) view.scrollTop = view.scrollHeight;
  };
  const load = async () => { try { text = (await GET(`/logs?source=${source}&lines=${lines}`)).text; show(); } catch (e) { text = e.message; show(); } };
  search.oninput = show;
  const SOURCES = [["gui", "App grafica"], ["web", "Pannello web"], ["update", "Aggiornamenti"], ["system", "Sistema"], ["kernel", "Kernel"], ["apk", "Pacchetti"]];
  root.replaceChildren(card({ title: "Registri", iconName: "file" },
    h("div.row", { style: { marginBottom: "14px" } },
      segmented(SOURCES, source, (v) => { source = v; load(); }),
      h("span.spacer"),
      select([[100, "100 righe"], [300, "300 righe"], [1000, "1000 righe"], [5000, "5000 righe"]], lines, { style: { width: "130px", height: "34px" }, onchange: (e) => { lines = +e.target.value; load(); } }),
      search,
      toggle(follow, "Segui", (v) => { follow = v; }),
      h("button.btn.sm", { onclick: () => {
        const a = h("a", { href: URL.createObjectURL(new Blob([text], { type: "text/plain" })), download: `tab3-${source}.log` }); a.click();
      } }, icon("download"), "Scarica")),
    view));
  await load();
  every(4000, () => { if (follow) load(); });
}

// ====================================================================== Aggiornamenti

async function pageUpdate(root) {
  const u = await GET("/update");
  const s = u.settings;

  // --- versione in uso
  const verCard = card({ title: "Versione in uso", iconName: "layers", iconKind: "ok" },
    h("div.stat-value", u.current),
    h("div.stat-sub.mt", "Il firmware comprende l'app grafica e questo pannello web."),
    h("dl.kv.mt",
      h("dt", "Precedente"), h("dd", u.previous || "—"),
      h("dt", "Installate"), h("dd", h("div.row", (u.releases || []).map((r) => r === u.current ? h("span.badge.ok", r) :
        h("button.btn.sm", { onclick: async (e) => {
          if (!(await confirmBox(`Passare alla versione ${r}?`, "App grafica e pannello web verranno riavviati; se la versione non parte, il tablet torna da solo a quella attuale.", "Attiva", "primary"))) return;
          await busy(e.currentTarget, () => POST("/update/rollback", { version: r }));
          waitForTablet(r);
        } }, "Attiva ", r))))),
    u.previous ? h("div.mt", h("button.btn", { onclick: async (e) => {
      if (!(await confirmBox(`Tornare alla versione ${u.previous}?`, "App grafica e pannello web verranno riavviati.", "Torna indietro"))) return;
      await busy(e.currentTarget, () => POST("/update/rollback"));
      waitForTablet(u.previous);
    } }, icon("reboot"), `Torna alla ${u.previous}`)) : null);

  // --- caricamento manuale
  const fileIn = h("input", { type: "file", accept: ".tar.gz,.tgz,application/gzip", style: { display: "none" }, onchange: () => fileIn.files[0] && uploadFile(fileIn.files[0]) });
  const prog = h("div.progress-line", { style: { display: "none" } }, h("span"));
  const drop = h("div.dropzone", { onclick: () => fileIn.click(),
    ondragover: (e) => { e.preventDefault(); drop.classList.add("over"); },
    ondragleave: () => drop.classList.remove("over"),
    ondrop: (e) => { e.preventDefault(); drop.classList.remove("over"); if (e.dataTransfer.files[0]) uploadFile(e.dataTransfer.files[0]); } },
  icon("upload"), h("div", h("b", "Trascina qui il pacchetto"), " oppure fai clic per sceglierlo"), h("div.hint", "File tab3-<versione>.tar.gz"));
  function uploadFile(f) {
    if (!/\.(tar\.gz|tgz)$/.test(f.name)) return toast("Serve un file .tar.gz", "err");
    confirmBox(`Installare «${f.name}»?`, "Il pacchetto viene verificato, poi app grafica e pannello web si riavviano con la nuova versione. Se non parte, il tablet torna da solo alla versione attuale.", "Installa", "primary").then((ok) => {
      if (!ok) return;
      const fd = new FormData(); fd.append("file", f);
      const xhr = new XMLHttpRequest();
      prog.style.display = "block";
      xhr.upload.onprogress = (e) => { if (e.lengthComputable) prog.firstChild.style.width = (100 * e.loaded / e.total) + "%"; };
      xhr.onload = () => {
        let r = {}; try { r = JSON.parse(xhr.responseText); } catch (e) { /* */ }
        if (xhr.status === 200) { toast(`Versione ${r.version} installata: attivazione in corso`, "ok"); waitForTablet(r.version); }
        else { toast(r.error || "Installazione fallita", "err"); prog.style.display = "none"; }
      };
      xhr.onerror = () => { toast("Caricamento interrotto", "err"); prog.style.display = "none"; };
      xhr.open("POST", "/api/update/upload"); xhr.send(fd);
    });
  }
  const manual = card({ title: "Aggiornamento manuale", iconName: "upload", sub: "Carica un pacchetto preparato sul PC" }, drop, fileIn, prog,
    h("details.more.mt", h("summary", "Formato del pacchetto"),
      h("pre", "tab3-0.3.0.tar.gz\n├── manifest.json   {\"version\":\"0.3.0\",\"files\":{\"tab3-gui\":\"<sha256>\",\"tab3-web\":\"<sha256>\"}}\n├── tab3-gui\n└── tab3-web\n\nSi crea sul PC con: webserver/scripts/crea-pacchetto.sh")));

  // --- automatico
  const fServer = input({ value: s.update_server, placeholder: "xxx.xxx.xxx.xxx" });
  const urlHint = h("div.help");
  const showUrl = () => {
    const v = fServer.value.trim();
    urlHint.textContent = !v ? "IP del server oppure URL completo." : "Indirizzo usato: " + (v.includes("://") ? v : v.includes(":") || v.includes("/") ? "http://" + v : `http://${v}:8090/tab3`) + "/manifest.json";
  };
  fServer.oninput = showUrl; showUrl();
  let auto = s.auto_update;
  const hours = select([[1, "ogni ora"], [6, "ogni 6 ore"], [12, "ogni 12 ore"], [24, "una volta al giorno"], [168, "una volta a settimana"]], s.check_hours);
  const result = h("div.mt");
  const showResult = (avail, err, last) => {
    result.replaceChildren(...[
      err ? h("div.alert.danger", icon("alert"), h("div", h("b", "Controllo non riuscito. "), err)) :
        avail ? h("div.alert.ok", icon("download"), h("div.grow", h("b", `Disponibile la versione ${avail.version}`), avail.notes ? h("div", avail.notes) : null),
          h("button.btn.sm.primary", { onclick: async (e) => {
            if (!(await confirmBox(`Installare la versione ${avail.version}?`, "App grafica e pannello web si riavvieranno. Se la nuova versione non parte, il tablet torna da solo a quella attuale.", "Installa", "primary"))) return;
            const r = await busy(e.currentTarget, () => POST("/update/install"));
            waitForTablet(r.version);
          } }, "Installa")) :
          last ? h("div.alert.info", icon("check"), h("div", "Il firmware è aggiornato.")) : null,
      last ? h("div.hint.mt", `Ultimo controllo: ${last}`) : null].filter(Boolean));
  };
  showResult(u.available, u.last_error, u.last_check);
  const autoCard = card({ title: "Aggiornamento dal server", iconName: "update", sub: "Il tablet scarica il pacchetto dal tuo server",
    foot: [
      h("button.btn", { onclick: async (e) => {
        try { const r = await busy(e.currentTarget, () => POST("/update/check")); showResult(r.available, null, new Date().toLocaleString("it-IT")); }
        catch (err) { showResult(null, err.message, new Date().toLocaleString("it-IT")); }
      } }, icon("search"), "Controlla ora"),
      h("button.btn.primary", { onclick: (e) => busy(e.currentTarget, () => POST("/update/settings", { update_server: fServer.value.trim(), auto_update: auto, check_hours: +hours.value, port: s.port }), "Impostazioni salvate") }, "Salva")] },
  h("div.form",
    field("Server degli aggiornamenti", fServer, urlHint),
    toggle(auto, "Installa automaticamente le nuove versioni", (v) => auto = v),
    field("Frequenza del controllo", hours)),
  result);

  // --- registro
  const logView = h("pre.log-view", { style: { height: "260px", minHeight: "0" } });
  GET("/logs?source=update&lines=200").then((r) => { logView.textContent = r.text || "(nessun aggiornamento eseguito)"; logView.scrollTop = logView.scrollHeight; }).catch(() => {});

  root.replaceChildren(h("div.grid.cols-2", verCard, autoCard, manual,
    card({ title: "Registro degli aggiornamenti", iconName: "file" }, logView)));
}

// ====================================================================== Backup

async function pageBackup(root) {
  const fileIn = h("input", { type: "file", accept: ".json,application/json", style: { display: "none" }, onchange: async () => {
    const f = fileIn.files[0]; if (!f) return;
    let doc;
    try { doc = JSON.parse(await f.text()); } catch (e) { return toast("File non valido", "err"); }
    if (doc.type !== "tab3-backup") return toast("Non è un backup di tab3", "err");
    const what = [doc.hostname && `nome «${doc.hostname}»`, doc.timezone && "fuso orario", doc.gui_config && "configurazione dell'app grafica",
      doc.web_config && "impostazioni degli aggiornamenti", doc.authorized_keys != null && "chiavi SSH", doc.wifi && doc.wifi.length && `${doc.wifi.length} reti Wi-Fi`].filter(Boolean);
    if (!(await confirmBox("Ripristinare il backup?", h("div", h("p", `Backup del ${doc.created || "?"} (firmware ${doc.firmware || "?"}). Verranno sostituiti:`), h("ul", what.map((w) => h("li", w)))), "Ripristina"))) return;
    try { const r = await POST("/restore", doc); toast("Ripristinato: " + r.restored.join(", "), "ok"); } catch (e) { toast(e.message, "err"); }
    fileIn.value = "";
  } });
  root.replaceChildren(h("div.grid.cols-2",
    card({ title: "Esporta configurazione", iconName: "download", sub: "Un file JSON con tutte le impostazioni" },
      h("ul.muted", h("li", "nome del dispositivo e fuso orario"), h("li", "configurazione dell'app grafica (broker MQTT, schede, nomi)"), h("li", "impostazioni degli aggiornamenti"), h("li", "chiavi SSH autorizzate"), h("li", "reti Wi-Fi salvate")),
      h("div.alert.warn.mt", icon("alert"), h("div", "Il file contiene le password del Wi-Fi e del broker MQTT: conservalo in un posto sicuro.")),
      h("div.mt", h("a.btn.primary", { href: "/api/backup" }, icon("download"), "Scarica backup"))),
    card({ title: "Ripristina", iconName: "upload", sub: "Carica un backup esportato in precedenza" },
      h("div.dropzone", { onclick: () => fileIn.click() }, icon("upload"), h("div", h("b", "Scegli un file di backup")), h("div.hint", "tab3-backup-<nome>.json")), fileIn,
      h("div.hint.mt", "Dopo il ripristino l'app grafica viene riavviata. Le password degli utenti non fanno parte del backup."))));
}

// ====================================================================== Terminale

function pageTerminal(root) {
  if (!window.Terminal) { root.replaceChildren(h("div.alert.danger", icon("alert"), "xterm.js non caricato")); return; }
  let fontSize = +(localStorage.getItem("tab3.termFont") || 14);
  const box = h("div.term-wrap");
  const stateBadge = h("span.badge", "connessione…");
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
    ws.onopen = () => { stateBadge.className = "badge ok"; stateBadge.textContent = "connesso"; resize(); term.focus(); };
    ws.onmessage = (e) => term.write(typeof e.data === "string" ? e.data : new Uint8Array(e.data));
    ws.onclose = () => { stateBadge.className = "badge danger"; stateBadge.textContent = "disconnesso"; term.write("\r\n\x1b[90m[sessione terminata — premi «Nuova sessione»]\x1b[0m\r\n"); };
  }
  term.onData((d) => send({ t: "i", d }));
  const setFont = (d) => { fontSize = Math.max(10, Math.min(24, fontSize + d)); term.options.fontSize = fontSize; localStorage.setItem("tab3.termFont", fontSize); resize(); };
  root.replaceChildren(h("div",
    h("div.term-bar",
      h("div.alert.warn", { style: { padding: "8px 12px", flex: "1" } }, icon("alert"), h("div", "Shell di ", h("b", "root"), ": i comandi hanno pieno controllo del tablet.")),
      stateBadge,
      h("button.btn.sm", { onclick: () => setFont(-1), title: "Testo più piccolo" }, "A−"),
      h("button.btn.sm", { onclick: () => setFont(1), title: "Testo più grande" }, "A+"),
      h("button.btn.sm", { onclick: () => term.clear() }, "Pulisci"),
      h("button.btn.sm.primary", { onclick: () => { term.reset(); connect(); } }, icon("refresh"), "Nuova sessione")),
    box));
  term.open(box);
  const ro = new ResizeObserver(() => resize());
  ro.observe(box);
  connect();
  onLeave(() => { ro.disconnect(); if (ws) ws.close(); term.dispose(); });
}

// ====================================================================== avvio

buildNav();
window.addEventListener("hashchange", route);
route();
refreshPills();
setInterval(refreshPills, 10000);
