# wally-web — web configuration panel of the Wally tablets

Web server in Rust (axum) that runs **as root** on the tablet and lets you set it up from the browser:
**http://<tablet ip>/** (port in `/var/lib/wally/config/web.toml`). A single program of about
3 MB: the web pages (`web/`) are embedded at build time.

**Language**: the interface is in English or Italian; it is chosen at the bottom of the sidebar and the
choice stays in the browser (the first time, the browser's language is used). The browser sends the language
in the `X-Lang` header and the server's messages also arrive translated. The texts are in English in the
code; the Italian translations are in `web/i18n.js` (browser side) and in the `tr!` macros (server
side, `src/util.rs`).

> ⚠️ **No login**: anyone who can reach the tablet on the network can change its settings and use
> the terminal as root. This is on purpose: the tablet is on a network without outside access.

## Pages

| Page | What it does |
|---|---|
| Overview | CPU, memory, disk, battery, network, state of the app and of MQTT; reboot and power-off |
| Network | Wi‑Fi state, scan and connection, saved networks, DHCP/static IP, DNS, host name |
| Screen | fixed brightness or automatic with the light sensor (applied without restart), automatic power-off, rotation |
| Composer | app screens with drag and drop, search for MQTT devices, real screen |
| MQTT | state of the app, MQTT broker, devices that ask for confirmation |
| Webcam | the tablet's camera and microphone as an RTSP stream: optional login, quality, rotation, test picture |
| NukiHUB | Nuki lock and keypad over Bluetooth, with the entities in Home Assistant |
| Date and time | time zone, NTP (`ntpd` service), manual date and time |
| Access | passwords of `user` (SSH) and `root`, authorised SSH keys of `user` |
| Services | OpenRC services: state, start/stop/restart, start at boot |
| Logs | app, panel, updates, system (`logread`), kernel, packages |
| Updates | firmware by hand (upload) or from the server, return to the previous version |
| Backup | export/restore the configuration as JSON (contains Wi‑Fi and MQTT passwords) |
| Terminal | root shell (xterm.js + WebSocket + pseudo-terminal) |

## Layout

| File | Contents |
|---|---|
| `src/main.rs` | API routes and embedded pages |
| `src/sys.rs` | state, power, name, time, display, passwords, SSH, services, logs, backup |
| `src/wifi.rs` | Wi‑Fi through `iwctl`, static IP in the iwd files, DNS |
| `src/gui.rs` | configuration of the display app (TOML ↔ JSON) |
| `src/cameras_api.rs` | list and test of the cameras; the password is never returned |
| `src/webcam_api.rs` | webcam settings (the stream is made by the app, `gui/src/rtsp.rs`); the password is never returned |
| `src/onvif.rs` | reads the available streams from the camera (only during setup) |
| `src/composer.rs` | layout, device search and topic listening, screenshots |
| `src/nuki/` | NukiHUB: `proto.rs` messages and encryption, `ble.rs` Bluetooth (BlueZ), `mod.rs` connection and API, `ha.rs` MQTT and discovery |
| `src/update.rs` | firmware packages, SHA‑256 check, activation with automatic rollback |
| `src/term.rs` | web terminal |
| `src/util.rs` | atomic file writes, language of the answers (`tr!`) |
| `web/` | `index.html`, `app.css`, `app.js` (no framework), `composer.js`, `nuki.js`, `webcam.js`, `i18n.js` (translations), `vendor/` xterm.js 6.0.0 |
| `deploy/` | `setup.sh` (installation and transition from tab3), OpenRC services `wally-web.initd` and `wally-gui.initd`, udev rule for the backlight |
| `scripts/make-package.sh` | builds app and panel and creates the firmware package |

## Composer (since 0.3.0)

Page `web/composer.js`. Elements or devices are dragged onto the screen, resized and linked
to topics; «Save to the tablet» writes `layout.json` and the app updates by itself. The layout is included in the backup.

- **Search devices**: only when pressed. The panel connects to the broker with its own ID, reads the
  retained configurations, publishes `online` on `homeassistant/status` (not *retained*) and disconnects after 12 s.
  It never publishes `offline`. The result is kept in `/var/lib/wally/state/devices.json`.
- **Changed topics**: if a device declares different data from when it was chosen, the composer offers
  the update and changes nothing without confirmation.
- **Listen to topics**: for devices without discovery, shows the topics passing by for 6 s.
- `src/main.rs` includes `paths.rs`, `layout.rs`, `cameras.rs`, `webcam.rs` and `discovery.rs` from `../gui/src`, and icons and fonts from `../gui/assets`.

Test on the PC: `WALLY_DATA=/test/folder wally-web` puts configuration, data,
temporary files and logs in that folder, and listens only on 127.0.0.1.

## NukiHUB (since 0.7.0)

Port of the part of [Nuki Hub](https://github.com/technyon/nuki_hub) (MIT licence) that handles the
lock and the keypad. Without a paired lock it does nothing and does not use Bluetooth.

- **Pairing**: from the page, with the lock's button. Models up to 4.0 (classic pairing)
  and Ultra/Go/5.0 Pro (with the 6-digit PIN). The tablet registers as a *bridge*; if the
  lock already uses a Nuki Bridge or its own Wi‑Fi/Thread, it registers as an *app*.
- **Security PIN**: needed for keypad, settings and access log. If the lock refuses it, it is not
  tried again, because after a few errors the lock blocks itself.
- **State**: the lock reports changes in its Bluetooth advertisements; in addition it is read every
  30 minutes (configuration every hour). The tablet connects only for the time needed.
- **Door**: a command already sent is never repeated; if the lock cannot be reached within
  20 seconds the command is cancelled; *retained* MQTT commands are ignored.
- **Unlock and Open**: *Unlock* only turns the key; *Open door* also pulls the latch, which is needed if
  there is no handle outside. The lock widget on the tablet has the Open, Unlock and Lock buttons: in the
  composer you choose which ones to show and their text (*Open* only if the device declares
  `payload_open`); in Home Assistant it is the *Open* command of the entity.
- **Times**: the lock keeps them in UTC; page and MQTT use the tablet's time zone.
- **Keypad**: codes (add, edit, days and times, delete), names and deletion of
  fingerprints, settings. NFC keys and new fingerprints can only be added with the Nuki app. The digits of the
  codes never reach the browser, MQTT or the logs.
- **MQTT**: broker and prefix from the *MQTT* page. Topics `wally/<tablet name>/nuki/<data>`, commands in
  `wally/<tablet name>/nuki/set/<data>`, availability in `…/available`. The entities are created by themselves;
  they disappear when a code is deleted or the lock is unpaired.
- **Files**: keys and PIN in `/var/lib/wally/secrets/nuki.json` (root only, **not** in the backup);
  list of the published topics in `/var/lib/wally/state/nuki-topics.json`.
- Test of the connection only, on the tablet, without commands:
  `NUKI=<address> <test program> --ignored --nocapture real_lock`.

> ⚠️ The panel has no login: anyone on the network can open the door from this page.

## Firmware and updates

The "firmware" is made of the display app and the web panel:

```
/opt/wally/releases/<version>/{wally-gui, wally-web, setup.sh, *.initd, 71-backlight.rules, manifest.json}
/opt/wally/current   → releases/<version in use>   (used by both services)
/opt/wally/previous  → previous version
```

**Creating a package** (on the PC): raise `version` in `webserver/Cargo.toml` (and in `gui/Cargo.toml`), then

```sh
webserver/scripts/make-package.sh          # → dist/wally-<version>.tar.gz + dist/manifest.json
```

**By hand**: Updates page → drag the `.tar.gz`.

**From the server**: in the page you set the IP of the server (e.g. `xxx.xxx.xxx.xxx`, which becomes
`http://xxx.xxx.xxx.xxx:8090/wally`; if nothing is found there it also tries `/tab3`) or a full URL.
The server must offer:

```
<base>/manifest.json        {"version":"0.6.0","bundle":"wally-0.6.0.tar.gz","sha256":"<sha256 of the package>"}
<base>/wally-0.6.0.tar.gz
```

It is enough to copy the two files of `dist/` into a folder served over HTTP. With automatic
installation on, the tablet checks every N hours (first check 2 minutes after start-up).

**Update safety**: the package is refused if a SHA‑256 hash does not match.
After activation a separate script (`/run/wally-apply.sh`) runs `setup.sh --refresh` of the new
version (services, udev rule and sudo rule updated) and waits 30 s: if the panel does not answer
with the new version on `127.0.0.1` or the display app does not stay up, it goes back by itself to the
previous version. Log in `/var/log/wally/update.log`.

**Transition from tab3 (0.5.x)**: see `README.md`. The package also contains the copies `tab3-gui` and
`tab3-web` because the 0.5.x tablets check those names; `TAB3_COPIES=0` removes them.

Tests done on 21/12/2026: tampered package refused; 0.2.1 uploaded by hand and activated;
0.2.2 downloaded from a test server and activated; automatic return to the previous version
verified (triggered by the loopback problem, see below).

## First installation on the tablet

As root, with the package unpacked (see `README.md`):

```sh
sh setup.sh                         # wally user, folders, /opt/wally, services, udev, sudo
rc-update add loopback boot        # needed: postmarketOS does not bring up 127.0.0.1 by itself
apk add mesa-dri-gallium mesa-egl mesa-gbm mesa-gles   # GPU for the display app
```

The services are `/etc/init.d/wally-web` (root) and `/etc/init.d/wally-gui` (user `wally`); both
use `/opt/wally/current`.

## Notes

- `lo` (127.0.0.1) was down: postmarketOS did not have the `loopback` service at boot. Added to the `boot` runlevel.
- Logs: `/var/log/wally/web.log` and `gui.log` (rotated at 1 MB when the service starts), `update.log`.
