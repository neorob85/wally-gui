# wally-gui — HUD panel for MQTT/Home Assistant (wall-mounted tablet)

> **Since version 0.3.0** the screens are drawn with the web panel's **Composer** and
> discovery no longer runs in the app. See the section «Screens (since 0.3.0)»; where older
> sections say otherwise (automatic tabs, hidden entities, discovery in the app), that section wins.

Interface in English. Rust app + [Slint](https://slint.dev) 1.19 that draws **directly on DRM/KMS** (no display server) and reads the touch with libinput. It runs on postmarketOS (Nura v26.12, armv7, musl).

## Layout

| File | Contents |
|---|---|
| `ui/app.slint` | look of the HUD elements |
| `src/main.rs` | state, element values, commands, layout reload, screenshots |
| `src/layout.rs` | format of `layout.json` (**also used by the web panel**) |
| `src/discovery.rs` | MQTT discovery parser (**used only by the web panel**) |
| `src/hud.rs` | glowing frames and indicators, generated at start-up in the chosen colour; icons |
| `src/mqtt.rs` | MQTT client (rumqttc) in a separate thread |
| `src/paths.rs` | **all the paths** of the files of the app and of the web panel (see `../README.md`) |
| `src/config.rs` | reading of `/var/lib/wally/config/gui.toml` (if missing: default values, without MQTT) |
| `src/cameras.rs` | format of `cameras.json` (**also used by the web panel**) |
| `src/camera.rs` | cameras: RTSP, single HTTP picture, retries, test from the panel |
| `src/capture.rs` | the tablet's cameras (V4L2 and media controller): for now `rockchip-cif` of the Miia MT-101; picture rotation |
| `src/local.rs` | a single reader of the camera, shared between the elements on the screen and the webcam |
| `src/webcam.rs` | format of `webcam.json` (**also used by the web panel**) |
| `src/rtsp.rs` | webcam: RTSP server (TCP and UDP, Digest login), H.264 and AAC compression with `ffmpeg` |
| `src/mfc.rs` | H.264 decoding with the video chip, V4L2: *stateful* decoder (`s5p-mfc` of the SM-T310) or *stateless* (Hantro of the Rockchips, Miia MT-101; request API), chosen by itself |
| `src/ffmpeg.rs`, `src/decoder.rs` | H.264 decoding with the CPU (`ffmpeg` program), on the PC and on tablets without a hardware decoder (Lenovo TB-7305X); `decoder.rs` chooses between the two |
| `src/h264.rs` | H.264 headers: SPS rewritten for video without delay; for stateless decoders SPS, PPS, slices, POC and references |
| `src/ages.rs` | how long a value has been updated or unchanged (times in `/var/lib/wally/state/ages.json`) |
| `src/audio.rs` | ALSA audio output and microphone without libraries, controls taken from the UCM profile |
| `src/screen.rs` | backlight, touches, touch calibration |
| `src/offscreen.rs` | test on the PC without a window (`desktop` feature) |
| `assets/` | icons and fonts, shared with the composer preview |

## Screens (since 0.3.0)

`/var/lib/wally/config/layout.json`, written by the composer: tabs, elements (`panel`, `button`, `switch`,
`sensor`, `climate`, `lock`, `camera`, `tabletcam`), positions and MQTT links. The app checks the file every second and
reloads it without restarting; if it is wrong it keeps the previous one and reports the error to the web panel.

- Positions in cells, separate for landscape (`land`, 48×24) and portrait (`port`, 32×44) screens:
  the same layout adapts to different resolutions.
- The app subscribes **only** to the topics of the layout.
- Default `client_id` (`wally-gui`, or the old `tab3-gui`): the last 6 digits of the MAC address are added, so two tablets do not
  disconnect each other.
- Climate: the «heating on» state appears only if the device has an `action_topic`;
  otherwise the chosen mode is shown.
- Screenshots: creating `/run/wally/shot.request` makes the app write `shot.png` next to it.

To add a kind of element: `KINDS` in `src/layout.rs`, `live_tile` in `src/main.rs`, the drawing in
`ui/app.slint`; in the web panel `WIDGETS`, `FIELDS` and `drawTile` in `web/composer.js`.

### Trying it on the PC

```sh
WALLY_DATA=/tmp/test WALLY_OFFSCREEN=1280x800 wally-gui config.toml   # built with the desktop feature
echo "640 400" > /tmp/test/run/tap         # simulates a touch
touch /tmp/test/run/shot.request           # creates shot.png
```

In the `desktop` build reboot and power-off are disabled. The tablet libraries apply only to
the armv7 target (`.cargo/config.toml`), so on the PC the system ones are used without anything else.

## Building (on the PC)

Prerequisites, once:

```sh
# Rust with the tablet's target
rustup target add armv7-unknown-linux-musleabihf
sudo apt install clang lld pkg-config
```

The tablet libraries (sysroot) are in `../sysroot`: if missing, it is created with
`../tools/prepare-sysroot.sh` (Alpine/postmarketOS v26.12 packages, about 480 MB,
no pmbootstrap needed). See `../README.md`.

Build for the tablet (about 3 minutes the first time, then a few seconds):

```sh
cargo build --release
# → target/armv7-unknown-linux-musleabihf/release/wally-gui  (~11 MB)
```

Trying the interface on the PC in a window (not tried yet):

```sh
cargo run --release --target x86_64-unknown-linux-gnu --no-default-features --features desktop
```

Tests on the PC (they need `libfontconfig-dev`, `libinput-dev` and `libxkbcommon-dev`):

```sh
cargo test --target x86_64-unknown-linux-gnu
```

## Installing and starting on the tablet

It is installed with the package and `setup.sh` (see `../README.md`). Libraries needed on the tablet:

```sh
sudo apk add libinput libxkbcommon fontconfig font-dejavu libgcc
```

For a quick test of a freshly built binary, on a tablet already installed:

```sh
scp target/armv7-unknown-linux-musleabihf/release/wally-gui <tablet>:/tmp/
ssh <tablet> 'sudo rc-service wally-gui stop; sudo -u wally /tmp/wally-gui'
```

## Results of the first test (21/12/2026)

- `Using Software renderer`, `Rendering at 800x1280`: start-up in **0.55 s**.
- RAM: about **10 MB**. CPU at rest: **0%**.
- Touch: works (touches recorded in the log).
- Warning: `Could not prepare the virtual console: Could not open /dev/tty0: Permission denied`. Without access to `tty0` Slint cannot turn off the kernel's text console, which could reappear over the app. To be fixed when the app becomes a service at boot.

## MQTT panel (21/12/2026)

The app sets itself up like Home Assistant:

1. it subscribes to `homeassistant/+/+/config` and `homeassistant/+/+/+/config` (the configurations are *retained*, so they arrive at once);
2. for every configuration it creates the entity (abbreviations such as `stat_t`, `cmd_t`, `~` expanded) and subscribes to the state and availability topics;
3. if a device publishes a new configuration (for example after `homeassistant/status` = `online`) or deletes it (empty payload), the list updates by itself.

Handled components: `switch`, `sensor`, `climate` (temperature ±, mode, fan), `button`, `lock`. `tag`s are ignored.

In the configuration file, `confirm_devices` lists the devices (by start of the name) that ask for confirmation before acting: by default the electrical panel (`EE_`) and the garage (`HK-`). `hide_devices` hides devices.

Discovery tests (run on the tablet; on the PC see «Building»):

```sh
cargo test --release --no-run   # prints the path of the test binary
scp <binary> <tablet>:/tmp/t && ssh <tablet> /tmp/t
```

Measurements: RAM about 11 MB; CPU 0% at rest, peaks of 10-50% on one core when values arrive (software redraw).

## Power-off and reboot

In the composer, under *System*, there are the **Restart** and **Turn off** buttons to put in a tab: both always ask for confirmation. The app runs `sudo -n /usr/sbin/reboot` or `sudo -n /usr/sbin/poweroff`, allowed without a password only for these two commands:

```sh
# /etc/sudoers.d/wally (root:root, 0440), written by setup.sh
wally ALL=(root) NOPASSWD: /usr/sbin/poweroff, /usr/sbin/reboot
```

## Start at boot (OpenRC)

The `webserver/deploy/wally-gui.initd` service is installed by `setup.sh` as `/etc/init.d/wally-gui`:

- it runs as the system user `wally` (font cache in `/var/lib/wally/state/cache`) under `supervise-daemon`, which
  restarts it after 3 s if it ends;
- before starting it creates `/run/wally` and unbinds the kernel's text console (fbcon,
  `/sys/class/vtconsole/vtcon1/bind` = 0); on stop it binds it again;
- log in `/var/log/wally/gui.log`.

The `Could not open /dev/tty0` warning in the log is harmless: the console is already turned off by the service.

## Battery, Wi‑Fi and Bluetooth

In the top bar, updated every 5 s:

- **battery** (from `/sys/class/power_supply`): icon with the percentage inside, **green** at 100%, **orange** while
  charging, **red** if it is not charging. If the kernel lists more than one (TB-7305X, Bluetooth keyboards) the
  tablet's one with the percentage is used, as in the web panel;
- **Wi‑Fi**: four levels (from −55, −65 and −75 dBm upwards, as in the web panel); red and crossed out if not connected,
  absent if the tablet has no Wi‑Fi;
- **Bluetooth**: the icon appears only when at least one device is connected.

Wi‑Fi and Bluetooth are read from the kernel (`src/radio.rs`): the signal with nl80211, the connections opened by BlueZ from
`/sys/class/bluetooth` (entries such as `hci0:11`). No other packages or permissions are needed for the `wally` user.
The signal is asked for the access point in use only: the station list with `brcmfmac` (SM-T310) can stay
empty even with Wi‑Fi connected. To check the values read on a tablet: `<test binary> --ignored --nocapture real_values`.

## Since version 0.2: firmware and web panel

The app is part of the **Wally firmware** together with the web panel (`../webserver`): it is installed and
updated from the **Updates** page of the panel (see `../webserver/README.md`).
The program is in `/opt/wally/current/wally-gui`; the service is `webserver/deploy/wally-gui.initd`.

New in 0.2 (set from the web panel, *MQTT* and *Screen* sections):

- **tabs**: automatic (one per discovery area) or custom (`[[ui.tabs]]`), «Other» tab;
- **hidden entities** (`ui.hidden_entities`) and **custom names** (`ui.names`);
- **screen**: power-off after `display.screen_off_secs` without touches, wake-up on touch (the
  first touch does not trigger commands) or with the power key, which also turns it off at once. Touchscreen and keys are recognised
  from the capabilities declared in `/sys/class/input` (multitouch, power, volume) as well as from the name (since 0.5.13);
  brightness `display.brightness`, rotation `display.rotation` (0/90/180/270);
- file `/var/lib/wally/state/state.json` with entities and MQTT state, read by the web panel.

Backlight permissions: udev rule `webserver/deploy/71-backlight.rules` (group `video`).

### Automatic brightness (since 0.5.8)

`src/light.rs` reads the light sensor (IIO, `cm3323`) every 300 ms, only with the screen on. In `[display]`:
`auto_brightness` (default `false`), `auto_min`/`auto_max` (1–255) and `light_dark`/`light_bright`, that is the raw
readings (not lux) to take as «dark» and «full light». Between the two values the brightness grows by ratios, with an
average of about one second and gradual steps (about 3 seconds in all). When the screen turns on it starts at once from the right value.
It is set from the *Screen* page of the panel and applied without restart; without a sensor `brightness` is used.

## Hardware acceleration (since 0.2.4)

The app uses the **Mali-400** GPU (Mesa `lima` driver, OpenGL ES 2.0) through Slint's **FemtoVG**
renderer; the Exynos display and the GPU are joined by the Mesa `exynos_dri.so` driver (kmsro).
If the GPU does not start, Slint falls back to the software renderer by itself. In the web panel, *Screen* page,
the software renderer can be forced (`display.renderer = "software"`) and the renderer in use can be seen.

Packages needed on the tablet (the app is now linked to `libgbm.so.1`):

```sh
sudo apk add mesa-dri-gallium mesa-egl mesa-gbm mesa-gles
```

GPU test: `kmscube -D /dev/dri/card0` (with the app stopped) → «renderer: Mali400», «OpenGL ES 2.0 Mesa 26.3.2».

Measurements with the screen on, no touches, only MQTT updates and clock (60 s each):

| Renderer | CPU (one core) | RAM |
|---|---|---|
| Software | 1.50 % | 11 MB |
| GPU (FemtoVG) | 1.85 % | 55 MB |

At rest the GPU saves nothing: FemtoVG redraws the whole screen at every change, the
software renderer only the changed areas. The advantage is in scrolling, animations and above all
in video (scaling and composition of the frames done by the GPU).

## Rotation and touch (since 0.2.5)

Slint rotates the drawing (`SLINT_KMS_ROTATION`) but not the touch coordinates. So the app sets
in libinput the **calibration matrix** of the touchscreen (function `screen::touch_matrix`), through
`slint::BackendSelector::with_libinput_event_hook` (feature `unstable-libinput-09`, crate `input` 0.10):

| Rotation | Matrix |
|---|---|
| 90° | `0 1 0  -1 0 1` |
| 180° | `-1 0 1  0 -1 1` |
| 270° | `0 -1 1  1 0 0` |

The matrix is applied on the «device added» event, which libinput delivers together with the first
touch after the app starts: that first touch may not be corrected yet. The log shows
`touch: calibration of «MELFAS MMS114 Touchscreen» …`.

## Cameras

Addresses, user and password are in `/var/lib/wally/secrets/cameras.json` (root, group wally, permissions 0640: the app only reads it), separate from the layout.
Each tile chooses: live or one picture every N seconds, audio (never / only full screen / always),
volume and maximum time in full screen. The volume can also be set from the screen: the choice stays in
`/var/lib/wally/state/volumes.json` and holds until it is changed in the composer.
The gain (`[audio] gain_db`, 0–24, default 12) is set from the «Audio» page of the panel and applied
without restart; a limiter keeps the peaks in check. Connections are closed in standby and when changing tab; in full
screen only the enlarged camera stays active.

- **H.264** only: the video chip does not decode H.265. With ONVIF the panel proposes the suitable stream by itself (usually the secondary one).
- After a refused password it waits 2 minutes before trying again, so as not to be locked out by the camera.
- Measurements on the SM-T310, 640×360 at 15 fps: one live video about 85% of one core out of two, two videos about 105%,
  one picture every 5 s about 2%; RAM 55–72 MB.
- With a `perf` file in `/run/wally/` the app writes the drawing speed to the log.
- Video delay: many cameras do not declare that the pictures arrive in order, and the decoder held back 16 of them
  (one second at 15 fps). `src/h264.rs` completes the header and only one stays pending; if B pictures arrive
  it goes back to the original header. `examples/delay_test.rs` measures the delay of decoder, network and camera.
- With the software renderer and the screen at 90° or 270° the screen picture in the panel is not available (limit of Slint 1.19.1).
- Without a hardware decoder (since 0.5.14, Lenovo TB-7305X) the `ffmpeg` package is needed (`apk add ffmpeg`): one process per
  camera. Measurements on the TB-7305X (Cortex-A53 at 950 MHz, one core): 640×360 ~72 pictures per second, 720p ~19, 1080p ~12.
  Use the secondary stream.
- Tests on the tablet: `examples/mfc_test.rs` (decoding) and `examples/audio_test.rs` (speaker).
- Stateless decoder (26/12, Miia MT-101, RK3066): the kernel does not parse the stream, so `h264.rs`
  passes it SPS, PPS, the slice fields, the picture order (POC, types 0/1/2) and the
  reference list (sliding window and MMCO operations). Tested bit by bit against
  ffmpeg (`mfc_test video.h264 0 all.rgba`) with baseline, main with 4 slices, high with CABAC and
  8×8, B pictures with pyramid and MMCO, default and explicit scaling matrices, 720p and 1080p.
  Not handled: interlaced (field) video and FMO. Speed on the RK3066: 640×360 ~70/s,
  1280×720 ~25/s, 1920×1080 ~11/s, limited by the NV12→RGBA conversion on the CPU, not by the
  decoder. B pictures are reordered according to `max_num_reorder_frames` of the VUI.

## Tablet camera and webcam (since 0.8.0)

`tabletcam` element («Tablet camera» in the composer): `bind.camera` = `front` or `rear`, `rotate`
(0/90/180/270, clockwise) and `mirror`. On the PC (`desktop` feature) there are two fake cameras.

The **webcam** offers camera and microphone as an RTSP stream, `rtsp://<tablet>:8554/webcam`, H.264 (baseline,
a full picture every 2 s) and mono AAC at 16 kHz. It is set up from the «Webcam» page of the panel, which writes
`/var/lib/wally/secrets/webcam.json`; the app reads it again without restarting. **It is off until it is turned on.**
The state (for the panel) is in `/run/wally/webcam.json`.

- **Login**: Digest, or none if it is turned off in the page. RTSP is not encrypted: video and audio travel
  in clear even with the password. Do not open the port on the router.
- The web panel has no login: anyone on the network can change these settings or take a picture.
- Camera, microphone and `ffmpeg` are on only while someone is watching, plus 8 s; meanwhile the top bar shows a
  red camera. The `ffmpeg` package is needed (the panel can install it). At most 6 connections.
- The two sensors of the MT-101 share the bus: **one at a time** works. The webcam has priority; an
  element with the other camera says that it is in use.
- If the settings are wrong the webcam turns off, instead of keeping the previous ones as layout and cameras do.
- The first second of audio is muted: the WM8960 input settles with a loud pop.
- Another Wally can show this webcam as a normal RTSP camera.
- Why not the video chip: with the current kernel the RK3066 one only compresses JPEG.

Measurements on the MT-101 (two Cortex-A9, 29/12/2026, in the evening with artificial light), CPU in percent of one core:

| Webcam | Pictures/s | app | video | audio |
|---|---|---|---|---|
| front 640×480, 10/s | 10 | 18% | 69% | 10% |
| rear 800×600, 12/s | 7–8 (camera limit in low light) | 57% | 120% | 12% |
| rear 1600×1200 | 2 | 55% | 122% | 16% |

The element on the screen alone, without webcam: about 40% of one core.

### Lenovo TB-7305X (since 0.8.1)

Two GC2375H, `tb7305x-cam` driver (modules of the port, not of this project). The kernel gives the raw picture of the
sensor, 1600×1200 at 10 bits; colours, white balance and exposure are done by `src/gc2375h.rs`, which produces
800×600 or 400×300, at most about 18 pictures per second. Here too **one camera at a time** works.
Exposure is in steps of 10 ms, against the flicker of 50 Hz lamps.

### Samsung SM-T310 (since 0.8.2)

Sony ISX012 (rear) and SiliconFile SR130PC20 (front), with the kernel drivers of
[samsung-smt310-linux-alpine](https://github.com/neorob85/samsung-smt310-linux-alpine) (Linux 7.2.9). Both
have their own ISP and already give the finished picture. The kernel uses the Exynos camera interface
(`s5p-fimc-md`): for each sensor `src/capture.rs` follows the link sensor → MIPI receiver (`s5p-mipi-csis.N`)
→ `FIMC.N` → `fimc.N.capture`, enables it and sets the same format on all the pieces; FIMC converts to NV12 by itself.
Front or rear is told by the device tree (`orientation`) if present, otherwise by the sensor name (`sr130pc20` is
the front one). Resolutions: rear from 320×240 to 1280×720 (800×480 if none is asked), front from 320×240
to 640×480. Each sensor has its own path, but Wally still uses **one at a time**.
