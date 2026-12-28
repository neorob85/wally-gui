/* Wally · NukiHUB page: Nuki lock and keypad over Bluetooth (server side: src/nuki) */
"use strict";

const nukiDo = (what, body = {}) => POST("/nuki", Object.assign({ do: what }, body));

const NUKI_STATES = {
  1: ["Locked", "ok"], 2: ["Unlocking…", "warn"], 3: ["Unlocked", "warn"], 4: ["Locking…", "warn"], 5: ["Door open", "danger"],
  6: ["Unlocked (Lock 'n' Go)", "warn"], 7: ["Opening…", "danger"], 0: ["To be calibrated", "danger"], 252: ["Calibration", "warn"], 254: ["Motor blocked", "danger"],
};
const NUKI_SOURCES = {
  app: "app", manual: "by hand", button: "button", automatic: "automatic", auto_lock: "auto lock", code: "code",
  fingerprint: "fingerprint", arrow_key: "keypad arrow", keypad: "keypad", homekit: "HomeKit", mqtt: "MQTT", other: "other",
};
const NUKI_BUTTON = ["No action", "Smart", "Unlock", "Lock", "Open door", "Lock 'n' Go", "Show status"];
const NUKI_KEYPAD_ACTION = ["Smart", "Unlock", "Lock", "Open door", "Lock 'n' Go"];

/** Settings shown in the page: key, name, list of values or unit. */
const NUKI_SETTINGS = [
  ["auto_lock", "Auto lock"], ["auto_lock_timeout", "Auto lock time", "s"], ["immediate_auto_lock", "Lock as soon as the door is closed"],
  ["auto_unlatch", "Open the door when unlocking"], ["unlatch_duration", "Opening time", "s"], ["lockngo_timeout", "Lock 'n' Go time", "s"],
  ["single_lock", "Lock with a single turn"], ["auto_unlock_disabled", "Auto unlock turned off"],
  ["night_mode", "Night mode"], ["night_auto_lock", "Night mode: auto lock"], ["night_no_auto_unlock", "Night mode: no auto unlock"],
  ["night_lock_on_start", "Night mode: lock at the start"],
  ["button_enabled", "Button"], ["single_button", "Button pressed once", NUKI_BUTTON], ["double_button", "Button pressed twice", NUKI_BUTTON],
  ["led_enabled", "LED"], ["led_brightness", "LED brightness", "0–5"],
  ["pairing_enabled", "Pairing with the button"], ["auto_update", "Automatic firmware updates"],
];

const NUKI_DAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

async function pageNuki(root) {
  let s = await GET("/nuki");
  const parts = new Map();   // name → { el, key }: a part is drawn again only when its data change
  const stack = h("div.stack");
  root.replaceChildren(stack);

  const act = async (btn, what, body, msg) => { await busy(btn, () => nukiDo(what, body), msg).catch(() => {}); await refresh(true); };

  function part(name, data, draw, force) {
    let p = parts.get(name);
    if (!p) { p = { el: h("div"), key: null }; parts.set(name, p); stack.append(p.el); }
    const key = JSON.stringify(data);
    const typing = p.el.contains(document.activeElement) && /INPUT|SELECT/.test(document.activeElement.tagName) && document.activeElement.type !== "checkbox";
    if (key === p.key || (typing && !force)) return;
    p.key = key;
    const el = draw();
    p.el.style.display = el ? "" : "none";
    p.el.replaceChildren(...(el ? [el] : []));
  }

  function draw(force) {
    const paired = s.paired;
    part("warning", [s.bluetooth, paired, s.error, s.pairing], () =>
      !s.bluetooth ? h("div.alert.warn", icon("alert"), t("This tablet has no working Bluetooth: NukiHUB cannot reach the lock."))
        : s.error && !s.pairing ? h("div.alert.danger", icon("alert"), h("div", s.error.charAt(0).toUpperCase() + s.error.slice(1))) : null, force);
    part("pair", [paired, s.pairing, s.bluetooth], () => paired || !s.bluetooth ? null : pairCard(), force);
    part("state", paired && [s.state, s.trigger, s.device, s.voltage, s.rssi, s.reachable, s.mqtt, s.busy, s.updated], () => paired ? stateCards() : null, force);
    part("pin", [paired, s.pin], () => paired && s.pin !== "ok" ? pinCard() : null, force);
    const ready = paired && s.pin === "ok";
    part("keypad", ready && [s.device, s.keypad], () => ready && s.device && s.device.keypad ? keypadCard() : null, force);
    part("settings", ready && s.settings, () => ready && Object.keys(s.settings).length ? settingsCard() : null, force);
    part("log", ready && s.log, () => ready ? logCard() : null, force);
    part("connection", [paired, s.pin], () => paired ? connectionCard() : null, force);
  }

  async function refresh(force) {
    try { s = await GET("/nuki"); } catch (e) { return; }
    if (stack.isConnected) draw(force);
  }

  // --- pairing
  function pairCard() {
    if (s.pairing) return card({ title: t("Pairing in progress"), iconName: "lock", iconKind: "warn", sub: t("Two minutes at most") },
      h("div.alert.info", h("span.spin"), h("div", t("Hold down the button of the lock for about 5 seconds, until its LED ring stays on. Keep the tablet within a few metres."))),
      h("div.row.mt", h("button.btn", { onclick: (e) => act(e.currentTarget, "pair_cancel", {}) }, icon("x"), t("Cancel"))));
    let app = false;
    const pin = input({ inputmode: "numeric", maxlength: 6, autocomplete: "off", placeholder: "123456" });
    return card({ title: t("Pair the lock"), iconName: "lock", sub: t("The tablet becomes one of the devices allowed to use the Nuki lock") },
      h("ol.steps",
        h("li", t("In the Nuki app, open the settings of the lock → Features & Configuration → Button and LED, and turn on Bluetooth pairing.")),
        h("li", t("Only for Smart Lock Ultra, Go and 5.0 Pro: enter the 6-digit PIN of the lock here.")),
        h("li", t("Press «Start pairing», then hold down the button of the lock for about 5 seconds."))),
      h("div.form.cols-2",
        field(t("6-digit PIN (Ultra, Go, 5.0 Pro)"), pin, t("Leave it empty for the models up to 4.0")),
        field(t("Other connections"), toggle(false, t("The lock also uses a Nuki Bridge or its own Wi-Fi/Thread"), (v) => { app = v; }),
          t("Turn it on only in that case: otherwise the battery of the lock lasts less"))),
      h("div.row.mt", h("button.btn.primary", { onclick: (e) => act(e.currentTarget, "pair", { pin: pin.value.trim(), bridge: !app }) }, icon("play"), t("Start pairing"))));
  }

  // --- state and commands
  function stateCards() {
    const st = s.state, d = s.device;
    if (!st) return card({ title: "Nuki", iconName: "lock" }, h("div.alert.info", h("span.spin"), t("Reading the lock…")));
    const [name, kind] = NUKI_STATES[st.state] || ["Unknown", "danger"];
    const door = { 2: ["Closed", "ok"], 3: ["Open", "warn"] }[st.door];
    const send = (action, msg) => (e) => act(e.currentTarget, "door", { action }, msg);
    const open = async (e) => {
      const btn = e.currentTarget;
      if (await confirmBox(t("Open the door?"), t("The lock pulls back the latch: the door can be opened from outside."), t("Open door"))) act(btn, "door", { action: "unlatch" }, t("Command sent"));
    };
    return h("div.grid.cols-2",
      card({ title: (d && d.name) || "Nuki", iconName: "lock", iconKind: s.reachable ? kind : "danger",
        sub: s.reachable ? t("Last action: {how}", { how: t("nuki|" + (NUKI_SOURCES[s.trigger] || "other")) }) : t("Not reachable"),
        actions: h("button.btn.sm", { onclick: (e) => act(e.currentTarget, "refresh", {}) }, icon("refresh"), t("Refresh")) },
      h("div.stat-value", t("nuki|" + name)),
      h("div.row.mt.wrap",
        h("button.btn.primary", { disabled: s.busy, onclick: send("lock", t("Command sent")) }, icon("lock"), t("nuki|Lock")),
        h("button.btn", { disabled: s.busy, onclick: send("unlock", t("Command sent")) }, icon("key"), t("nuki|Unlock")),
        h("button.btn.ghost-danger", { disabled: s.busy, onclick: open }, icon("up"), t("nuki|Open door")),
        h("button.btn", { disabled: s.busy, onclick: send("lockngo", t("Command sent")) }, icon("clock"), "Lock 'n' Go"))),
      card({ title: t("Device"), iconName: "info", sub: d ? `Nuki_${d.id}` : "" },
        h("dl.kv",
          h("dt", t("Door")), h("dd", door ? h("span.badge." + door[1], t("nuki|" + door[0])) : t("no sensor")),
          h("dt", t("Battery")), h("dd", (st.battery != null ? st.battery + "%" : "") + (s.voltage ? ` · ${fmtNum(s.voltage, 2)} V ` : " "), st.battery_critical ? h("span.badge.danger", t("low")) : null, st.battery_charging ? h("span.badge.ok", t("Charging")) : null),
          h("dt", t("Bluetooth signal")), h("dd", s.rssi != null ? [rssiBars(s.rssi + 15), ` ${s.rssi} dBm`] : "—"),
          h("dt", "Firmware"), h("dd", d ? d.firmware : "—"),
          h("dt", "Home Assistant"), h("dd", s.mqtt ? h("span.badge.ok", t("entities published")) : h("span.badge.danger", t("MQTT not connected"))),
          h("dt", t("Read at")), h("dd", s.updated ? new Date(s.updated * 1000).toLocaleTimeString(LOCALE) : "—"))));
  }

  // --- PIN
  function pinCard() {
    const pin = input({ type: "password", inputmode: "numeric", maxlength: 6, autocomplete: "off" });
    return card({ title: t("Security PIN of the lock"), iconName: "shield", iconKind: "warn", sub: t("It is the one chosen in the Nuki app: keypad, settings and access log need it") },
      s.pin === "wrong" ? h("div.alert.danger", icon("alert"), t("The saved PIN is no longer accepted. It is not tried again: after a few errors the lock blocks itself.")) : null,
      h("div.row.mt", pin, h("button.btn.primary", { onclick: (e) => act(e.currentTarget, "pin", { pin: pin.value.trim() }, t("PIN accepted")) }, t("Check and save"))));
  }

  // --- keypad
  function keypadCard() {
    const k = s.keypad, codes = k.codes || [];
    const pad = (n) => String(n).padStart(2, "0");
    const limits = (c) => {
      if (!c.limited) return t("always");
      const days = c.weekdays ? NUKI_DAYS.filter((_, i) => c.weekdays & (64 >> i)).map((d) => t("day|" + d)).join(" ") : "";
      const hours = c.from_time.concat(c.until_time).some(Boolean) ? `${c.from_time.map(pad).join(":")}–${c.until_time.map(pad).join(":")}` : "";
      const dates = c.from || c.until ? `${c.from.slice(0, 16) || "…"} → ${c.until.slice(0, 16) || "…"}` : "";
      return [days, hours, dates].filter(Boolean).join(" · ") || t("always");
    };
    const remove = async (e, what, id, name) => {
      const btn = e.currentTarget;
      if (await confirmBox(t("Delete «{n}»?", { n: name }), t("It will no longer open the door."), t("Delete"))) act(btn, what, { id }, t("Deleted"));
    };
    const rename = async (f) => {
      const name = input({ value: f.name, maxlength: 20 });
      const v = await modal({ title: t("Rename the fingerprint"), iconName: "edit", body: field(t("Name"), name), actions: [{ label: t("Cancel"), value: null }, { label: t("Save"), kind: "primary", onclick: () => name.value.trim() }] });
      if (v) act(null, "finger_rename", { id: f.id, name: v }, t("Saved"));
    };
    const c = k.config, info = k.info;
    const set = (key) => (value) => act(null, "keypad", { key, value }, t("Saved"));
    return card({ title: "Keypad", iconName: "app", sub: info ? `${fmtNum(info.voltage, 2)} V · ${info.temperature} °C · firmware ${info.firmware}` : (s.device.keypad2 ? "Keypad 2" : "Keypad 1"),
      actions: h("button.btn.sm.primary", { onclick: () => editCode(null) }, icon("plus"), t("New code")) },
      codes.length ? h("div.table-wrap", h("table.table", h("thead", h("tr", h("th", t("Code")), h("th", t("Valid")), h("th", t("Last used")), h("th", t("Enabled")), h("th"))),
        h("tbody", codes.map((c) => h("tr",
          h("td", h("b", c.name || c.id)), h("td", limits(c)), h("td", c.last_used ? `${c.last_used.slice(0, 16)} (${c.count})` : "—"),
          h("td", toggle(c.enabled, "", (on) => act(null, "code_enable", { id: c.id, on }, on ? t("Code enabled") : t("Code disabled")))),
          h("td.actions", h("button.btn.sm", { onclick: () => editCode(c) }, icon("edit")), h("button.btn.sm.ghost-danger", { onclick: (e) => remove(e, "code_delete", c.id, c.name) }, icon("trash")))))))) :
        h("div.hint", t("No codes on the keypad.")),
      k.fingers.length ? [h("h3.mt", t("Fingerprints")), h("div.list", k.fingers.map((f) => h("div.list-item",
        h("div.grow", h("div.title", f.name || t("no name")), h("div.sub", t("linked to the code {n}", { n: (codes.find((c) => c.id === f.code_id) || {}).name || f.code_id }))),
        h("button.btn.sm", { onclick: () => rename(f) }, icon("edit")),
        h("button.btn.sm.ghost-danger", { onclick: (e) => remove(e, "finger_delete", f.id, f.name) }, icon("trash")))))] : null,
      c ? [h("h3.mt", t("Keypad settings")), h("div.form.cols-2",
        field(t("LED brightness"), select([0, 1, 2, 3, 4, 5].map((v) => [v, v]), c.led_brightness, { onchange: (e) => set("led_brightness")(+e.target.value) })),
        field(t("Action of the keypad"), select(NUKI_KEYPAD_ACTION.map((n, i) => [i, t("nuki|" + n)]), c.lock_action, { onchange: (e) => set("lock_action")(+e.target.value) })),
        c.nfc_mode != null ? field(t("NFC mode"), input({ type: "number", min: 0, max: 254, value: c.nfc_mode, onchange: (e) => set("nfc_mode")(+e.target.value) }), t("Number used by the keypad: Nuki does not document its values. Change it only if you know what it does.")) : null,
        c.theft_detection != null ? field(t("Theft detection"), toggle(!!c.theft_detection, t("Warn if the keypad is moved"), (v) => set("theft_detection")(v ? 1 : 0))) : null)] : null,
      h("div.hint.mt", t("NFC keys and new fingerprints can only be added with the Nuki app.")));
  }

  async function editCode(c) {
    const v = c ? JSON.parse(JSON.stringify(c)) : { id: 0, name: "", enabled: true, limited: false, from: "", until: "", weekdays: 0, from_time: [0, 0], until_time: [0, 0] };
    const time = (a) => a.map((n) => String(n).padStart(2, "0")).join(":");
    const name = input({ value: v.name, maxlength: 20 });
    const digits = input({ inputmode: "numeric", maxlength: 6, autocomplete: "off", placeholder: c ? t("unchanged") : "" });
    const from = input({ type: "datetime-local", value: v.from.slice(0, 16).replace(" ", "T") }), until = input({ type: "datetime-local", value: v.until.slice(0, 16).replace(" ", "T") });
    const h1 = input({ type: "time", value: time(v.from_time) }), h2 = input({ type: "time", value: time(v.until_time) });
    const days = h("div.row.wrap", NUKI_DAYS.map((d, i) => toggle(!!(v.weekdays & (64 >> i)), t("day|" + d), (on) => { v.weekdays = on ? v.weekdays | (64 >> i) : v.weekdays & ~(64 >> i); })));
    const box = h("div.form", { style: { display: v.limited ? "" : "none" } }, field(t("Days"), days, t("None = every day")),
      h("div.form.cols-2", field(t("From (time)"), h1), field(t("To (time)"), h2), field(t("From (date)"), from), field(t("To (date)"), until)));
    const alert = h("div.alert.danger", { style: { display: "none" } });
    const send = async () => {
      const hm = (x) => (x.value || "00:00").split(":").slice(0, 2).map(Number);
      const code = Object.assign(v, { name: name.value.trim(), code: +digits.value || 0, from: v.limited ? from.value : "", until: v.limited ? until.value : "", from_time: hm(h1), until_time: hm(h2) });
      try { await nukiDo(c ? "code_update" : "code_add", { code }); } catch (e) { alert.textContent = e.message; alert.style.display = ""; return false; }
      toast(t("Code saved"));
      return true;
    };
    await modal({ title: c ? t("Edit the code") : t("New code"), iconName: "key", body: h("div.form", alert,
      field(t("Name"), name), field(t("6 digits"), digits, t("From 1 to 9, without zeros; it cannot start with 12")),
      toggle(v.limited, t("Only on certain days or times"), (on) => { v.limited = on; box.style.display = on ? "" : "none"; }), box),
    actions: [{ label: t("Cancel"), value: null }, { label: t("Save"), kind: "primary", onclick: send }] });
    refresh(true);
  }

  // --- settings of the lock
  function settingsCard() {
    const set = (key) => (value) => act(null, "setting", { key, value }, t("Saved"));
    const rows = NUKI_SETTINGS.filter(([k]) => s.settings[k]).map(([k, name, type]) => {
      const { value, max } = s.settings[k];
      const label = t("nuki|" + name);
      if (Array.isArray(type)) return field(label, select(type.map((n, i) => [i, t("nuki|" + n)]), value, { onchange: (e) => set(k)(+e.target.value) }));
      if (max === 1) return h("div.field", toggle(!!value, label, (v) => set(k)(v ? 1 : 0)));
      return field(label + (type === "s" ? " (s)" : ""), input({ type: "number", min: 0, max, value, onchange: (e) => set(k)(+e.target.value) }));
    });
    return card({ title: t("Settings of the lock"), iconName: "monitor", sub: t("Every change is saved in the lock straight away") }, h("div.form.cols-2", rows));
  }

  // --- access log
  function logCard() {
    const action = (e) => e.kind === "door" ? [t("nuki|Door opened"), t("nuki|Door closed"), t("nuki|Sensor blocked")][e.action] || "—"
      : e.kind === "keypad_error" ? t("Keypad error") : e.kind === "theft" ? t("Keypad moved")
        : { 1: t("nuki|Unlock"), 2: t("nuki|Lock"), 3: t("nuki|Open door"), 4: "Lock 'n' Go", 5: "Lock 'n' Go", 6: t("nuki|Lock") }[e.action] || "—";
    const list = s.log.filter((e) => e.kind !== "other");
    return card({ title: t("Access log"), iconName: "file", sub: t("Kept by the lock: the last 20 entries") },
      list.length ? h("div.table-wrap", h("table.table", h("tbody", list.map((e) => h("tr",
        h("td", e.time.slice(0, 16)), h("td", action(e)), h("td", e.name || "—"), h("td", e.source ? t("nuki|" + NUKI_SOURCES[e.source]) : ""),
        h("td", e.kind === "lock_action" || e.kind === "keypad_action" ? (e.result === 0 ? h("span.badge.ok", t("done")) : h("span.badge.danger", t("refused"))) : "")))))) : h("div.hint", t("No entries.")));
  }

  function connectionCard() {
    return card({ title: t("Pairing"), iconName: "shield", sub: t("Keys and PIN stay on this tablet and are not in the backup") },
      h("button.btn.ghost-danger", { onclick: async (e) => {
        const btn = e.currentTarget;
        if (await confirmBox(t("Unpair the lock?"), t("The tablet forgets the lock and the entities disappear from Home Assistant. Then also delete «Wally» from the users in the Nuki app."), t("Unpair"))) act(btn, "unpair", {}, t("Lock unpaired"));
      } }, icon("trash"), t("Unpair the lock")));
  }

  draw(true);
  every(2000, () => refresh(false));
}
