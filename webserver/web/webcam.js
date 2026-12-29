/* Wally · Webcam page: camera and microphone of the tablet as an RTSP stream (server side:
   src/webcam_api.rs; the stream itself is made by the display app, gui/src/rtsp.rs) */
"use strict";

async function pageWebcam(root) {
  let s = await GET("/webcam");
  const own = (s.state || {}).cameras || [], c = s.config;
  if (!own.length) {
    root.replaceChildren(h("div.alert.info", icon("info"), h("div", s.running
      ? t("This tablet has no camera that Wally can use.") : t("The display app is not running: start it to see the cameras of the tablet."))));
    return;
  }
  if (!own.some((x) => x.id === c.camera)) c.camera = own[0].id;
  const cam = () => own.find((x) => x.id === c.camera);
  const fixSize = () => { if (!cam().sizes.some(([w, hh]) => w === c.width && hh === c.height)) [c.width, c.height] = cam().sizes.filter(([w]) => w <= 800).pop() || cam().sizes[0]; };
  fixSize();
  const saved = JSON.stringify(c);
  const pw = input({ type: "password", autocomplete: "new-password", placeholder: s.has_password ? t("unchanged") : "", oninput: () => touch() });
  let dirty = false;

  const saveBar = h("div.savebar", { style: { display: "none" } }, icon("info"), h("div.grow", t("There are unsaved changes.")),
    h("button.btn.sm", { onclick: () => route() }, t("Cancel")),
    h("button.btn.sm.primary", { onclick: (e) => save(e.currentTarget) }, t("Save")));
  const touch = () => { dirty = JSON.stringify(c) !== saved || !!pw.value; saveBar.style.display = dirty ? "flex" : "none"; };
  const set = (k, v) => { c[k] = v; touch(); };
  window.onbeforeunload = () => dirty ? true : undefined;
  onLeave(() => { window.onbeforeunload = null; });

  async function save(btn) {
    if (c.enabled && !c.login && !await confirmBox(t("Webcam without login?"),
      c.audio ? t("Anyone on the network will be able to see and hear the room at any time.") : t("Anyone on the network will be able to see the room at any time."), t("Save anyway"))) return;
    const ok = await busy(btn, () => POST("/webcam", Object.assign({}, c, { password: pw.value, keep_password: !pw.value && s.has_password })), t("Webcam settings saved")).then(() => true, () => false);
    if (ok) { dirty = false; route(); }
  }

  // --- state and address
  const badge = h("span.badge"), info = h("div");
  const url = () => `rtsp://${c.login ? `${encodeURIComponent(c.user)}:PASSWORD@` : ""}${location.hostname}:${c.port}/${c.path}`;
  const addr = h("input.input", { readonly: true, spellcheck: "false", onclick: (e) => e.target.select() });
  const copy = h("button.btn.icon", { title: t("Copy the address"), onclick: () => {
    addr.select();
    // navigator.clipboard exists only over https
    if (document.execCommand("copy")) toast(t("Address copied"));
  } }, icon("copy"));
  function drawState() {
    const st = (s.state || {}).status || {}, on = s.config.enabled;
    const [kind, text] = !s.running ? ["danger", t("App stopped")] : !on ? ["", t("webcam|Off")] : st.error ? ["danger", t("Error")]
      : st.clients ? ["danger", t("webcam|Live")] : st.listening ? ["ok", t("Ready")] : ["warn", t("Starting…")];
    badge.className = "badge" + (kind ? " " + kind : "");
    badge.textContent = text;
    info.replaceChildren(...[
      s.running && !s.ffmpeg ? h("div.alert.warn", icon("alert"), h("div", t("The «ffmpeg» package, which compresses audio and video, is missing on this tablet. "),
        h("button.btn.sm", { onclick: (e) => busy(e.currentTarget, () => POST("/webcam/ffmpeg"), t("Package installed")).then(refresh, () => {}) }, icon("download"), t("Install it")))) : null,
      on && st.error ? h("div.alert.danger", icon("alert"), h("div", t(st.error))) : null,
      on && st.audio_error ? h("div.alert.warn", icon("alert"), h("div", t("No audio: ") + st.audio_error)) : null,
      on && s.running ? h("dl.kv", h("dt", t("Watching now")), h("dd", String(st.clients || 0)),
        h("dt", t("Camera")), h("dd", st.active ? t("webcam|On") : t("Off, nobody is asking for it")),
        ...(st.active && st.fps ? [h("dt", t("Stream")), h("dd", t("{fps} images per second, {k} kbit/s", { fps: fmtNum(st.fps), k: st.kbps }))] : [])) : null,
    ].filter(Boolean));
  }
  async function refresh() {
    try { const n = await GET("/webcam"); s = n; } catch (e) { return; }
    if (info.isConnected) drawState();
  }
  every(3000, refresh);

  // --- picture
  const shot = h("div", h("div.hint", t("Take a picture to check framing and rotation.")));
  async function take(btn) {
    try {
      const r = await busy(btn, () => POST("/webcam/picture", { camera: c.camera, rotation: c.rotation, mirror: c.mirror }));
      shot.replaceChildren(h("img.cmp-shot", { src: r.image }));
    } catch (e) { shot.replaceChildren(h("div.alert.warn", icon("alert"), h("div", t(e.message)))); }
  }

  const videoBox = h("div.form"), accessBox = h("div.form"), audioBox = h("div.form");
  function drawVideo() {
    const heavy = c.width > 800;
    videoBox.replaceChildren(...[
      own.length > 1 ? field(t("Camera"), segmented(own.map((x) => [x.id, TABLET_CAMERAS[x.id]]), c.camera, (v) => { c.camera = v; fixSize(); touch(); drawVideo(); })) : null,
      h("div.form.cols-2",
        field(t("Resolution"), select(cam().sizes.map(([w, hh]) => [`${w}x${hh}`, `${w} × ${hh}`]), `${c.width}x${c.height}`, { onchange: (e) => { [c.width, c.height] = e.target.value.split("x").map(Number); touch(); drawVideo(); } })),
        field(t("Images per second, at most"), select([5, 8, 10, 12, 15, 20, 25].map((n) => [n, n]), c.fps, { onchange: (e) => set("fps", +e.target.value) }))),
      heavy ? h("div.alert.warn", icon("alert"), h("div", t("At this resolution there are only a few images per second and the tablet works at full load while somebody is watching: the interface may slow down."))) : null,
      field(t("Quality"), select([[500, t("Low (500 kbit/s)")], [1000, t("Medium (1000 kbit/s)")], [2000, t("High (2000 kbit/s)")], [4000, t("Very high (4000 kbit/s)")]], c.bitrate, { onchange: (e) => set("bitrate", +e.target.value) })),
      field(t("Rotation"), segmented([[0, "0°"], [90, "90°"], [180, "180°"], [270, "270°"]], c.rotation, (v) => set("rotation", v))),
      toggle(c.mirror, t("Like a mirror"), (v) => set("mirror", v)),
      h("button.btn", { onclick: (e) => take(e.currentTarget) }, icon("eye"), t("Take a picture")), shot].filter(Boolean));
  }
  function drawAudio() {
    const mic = (s.state || {}).microphone, label = h("span.badge.accent", `+${c.mic_gain} dB`);
    audioBox.replaceChildren(...(mic ? [
      toggle(c.audio, t("Send the audio of the microphone"), (v) => { set("audio", v); drawAudio(); }),
      c.audio ? field(h("span", t("Amplification "), label), h("input", { type: "range", min: 0, max: 30, step: 2, value: c.mic_gain, oninput: (e) => { label.textContent = `+${e.target.value} dB`; set("mic_gain", +e.target.value); } }),
        t("Raise it if the voices are too quiet; lower it if they are distorted.")) : null].filter(Boolean)
      : [h("div.hint", t("This tablet has no microphone: only the video is sent."))]));
  }
  function drawAccess() {
    addr.value = url();
    accessBox.replaceChildren(...[
      toggle(c.login, t("Ask for user and password"), (v) => { set("login", v); drawAccess(); }),
      c.login ? h("div.form.cols-2", field(t("User"), input({ value: c.user, autocomplete: "off", spellcheck: "false", oninput: (e) => { set("user", e.target.value.trim()); addr.value = url(); } })), field("Password", pw))
        : h("div.alert.warn", icon("alert"), h("div", t("Without login anyone on the network can watch and listen, without anything to type. Use it only on a network you trust, and never open this port on the router."))),
      h("div.form.cols-2",
        field(t("Port"), input({ type: "number", min: 1024, max: 65535, value: c.port, oninput: (e) => { set("port", Math.round(+e.target.value) || 0); addr.value = url(); } })),
        field(t("Name in the address"), input({ value: c.path, spellcheck: "false", maxlength: 40, oninput: (e) => { set("path", e.target.value.trim()); addr.value = url(); } }))),
      field(t("Address"), h("div.input-group", addr, copy), c.login ? t("In place of PASSWORD write the password you chose; many programs ask for it by themselves.") : null)].filter(Boolean));
  }
  drawState(); drawVideo(); drawAudio(); drawAccess();
  root.replaceChildren(saveBar, h("div.grid.cols-2",
    card({ title: "Webcam", iconName: "camera", actions: badge, sub: t("The tablet as a network camera: VLC, Home Assistant, video recorders") },
      h("div.form", toggle(c.enabled, t("Webcam on"), (v) => set("enabled", v)), info,
        h("div.alert.info", icon("info"), h("div", t("Camera and microphone turn on only when somebody connects; meanwhile a red camera appears in the top bar of the tablet, except in full screen. It works with the screen off too."))))),
    card({ title: t("Access"), iconName: "key", sub: t("Who can watch, and at which address") }, accessBox),
    card({ title: "Video", iconName: "monitor", sub: "H.264" }, videoBox),
    card({ title: "Audio", iconName: "volume", sub: "AAC" }, audioBox)));
}
