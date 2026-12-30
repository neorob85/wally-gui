# wally-web — to do

Status on 21/12/2026: firmware **0.2.5**. The panel is complete and tested, so what is left is mostly polishing.

## To fix

- [ ] **Timeout of server updates**: the HTTP requests (`ureq` in `src/update.rs`) have no timeout. If the server accepts the connection but does not answer, the check hangs and the page shows "Please wait…" for a long time. Add a timeout, for example 15 s for the manifest and 5 minutes for the package.
- [ ] **System time**: NTP synchronisation is off. Turn it on from the *Date and time* page, or by default, otherwise the clock drifts.

## Possible improvements

- [ ] **Package signing** with Ed25519 (see `docker/server-aggiornamenti.md`, Security section): public key in the firmware, `signature` field in the manifest.
- [ ] **Identification to the server**: `X-Wally-Device: <name>/<version>` header in the update requests, useful for the device register on the server.
- [ ] **Optional login**: today there is none, on purpose, because the network is isolated. If the tablet ended up on a shared network, add a password (at least for terminal, services and updates).
- [ ] **Wi‑Fi**:
  - hidden networks (connecting by typing the name);
  - 802.1X (enterprise) networks, not handled today;
  - network names with two consecutive spaces, which are read wrongly from the output of `iwctl`.
- [ ] **Backup**: user passwords are not included, on purpose. Consider adding to the backup also `/etc/iwd/main.conf` and the udev rule of the MAC address (`/etc/udev/rules.d/70-wlan0-mac.rules`).
- [ ] **Screen page**: update the "on/off" state of the backlight in real time, without reloading the page.

## Documentation

- [ ] **Wiki** page for the web panel and the display app, without touching the Hardware and eMMC pages.

## Since 0.6.0 (Wally)

- [ ] **Try the transition from tab3 on a real tablet** (0.5.x → 0.6.0): update, `setup.sh --migrate` after 90 s, return to tab3 if it fails.
- [ ] **Clean-up of the tab3 files** left after the transition (`/etc/tab3`, `/home/user/.config/tab3-gui`, `/home/user/.cache/tab3-gui`, `/opt/tab3`, `/etc/init.d/tab3-*`): by hand today.
- [ ] **Packages without the tab3-gui and tab3-web copies** (`TAB3_COPIES=0`) when no tablet uses 0.5.x any more; then remove the "legacy" mode from `gui/src/paths.rs`.
- [ ] **Other languages**: add the language to `LANGS` and `DICT` in `web/i18n.js` and to the `tr!` macro in `src/util.rs`.
