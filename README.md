# wall-gui — Wally, display app and web panel for wall-mounted tablets

This folder contains the code of two programs:

- **`wally-gui`**: the full-screen display app (Rust + Slint), in `gui/`;
- **`wally-web`**: the web panel for configuration and updates, in `webserver/`.

Together they make up the "Wally" firmware (up to 0.5.x it was called "tab3"). The same code runs on
several tablets: today the smt310 (Samsung SM-T310), the MT-101 (Miia, RK3066) and the TB-7305X (Lenovo
Tab M7, `~/tb7305x`). The folder does not depend on any of those projects: it also contains the tools and
the libraries needed to build.

Origin: copied on 27/12/2026 from `~/smt310/{gui,webserver}`, version 0.5.11. Since 0.6.0 the name is
Wally, the interface is in English (the web panel also in Italian) and the data live in a single
folder, the same on every tablet.

## Layout

| Path | Contents |
|---|---|
| `gui/` | wally-gui sources (see `gui/README.md`) |
| `webserver/` | wally-web sources (see `webserver/README.md`); `deploy/` has `setup.sh`, the OpenRC services and the udev rule |
| `dist/` | published update package and `manifest.json` |
| `tools/` | `prepare-sysroot.sh`, `apk.static`, the public keys of the packages, the `clang-armv7` and `pkg-config-armv7` commands |
| `sysroot/` | armv7 libraries of the tablet, for building; made with `tools/prepare-sysroot.sh`, not in git |
| `build.sh` | builds everything and creates the package in `dist/` |

The web panel uses five files of the gui (`gui/src/paths.rs`, `cameras.rs`, `discovery.rs`,
`layout.rs`, `webcam.rs`) and its icons and fonts (`gui/assets/`): this is why `gui/` and `webserver/` must stay
next to each other.

## Where the files are on the tablet

All the paths are written in a single file, **`gui/src/paths.rs`**, used by both programs
(and repeated in `deploy/setup.sh` and in the `deploy/*.initd` services). They do not depend on the
name of the tablet's user.

| Path | Contents | Owner |
|---|---|---|
| `/opt/wally/releases/<version>/`, `/opt/wally/current`, `previous` | programs | root |
| `/var/lib/wally/config/` | `gui.toml` (app, including the MQTT password), `layout.json`, `web.toml` (panel) | root, group wally, 0640 (`web.toml` 0600) |
| `/var/lib/wally/secrets/` | `cameras.json` (cameras with passwords), `webcam.json` (the tablet's webcam, with password) | root, group wally, 0640 |
| | `nuki.json` (keys and PIN of the Nuki lock) | root only, 0600 |
| `/var/lib/wally/state/` | app state, devices found, times and volumes; also the font cache (`cache/`) | wally |
| `/run/wally/` | temporary command files between panel and app (screenshots, test pictures…) | wally, 0770 |
| `/var/log/wally/` | `gui.log`, `web.log`, `update.log` | — |

The display app runs as the system user **`wally`** (no password or shell, groups video, input,
audio, render) and can only read the configuration; the web panel runs as root. The `user` user
remains the one for SSH. A panel backup contains everything in `config/` and `secrets/`, except `nuki.json`.

## Building

On the PC, once:

```sh
rustup target add armv7-unknown-linux-musleabihf
sudo apt install clang lld pkg-config
tools/prepare-sysroot.sh            # creates sysroot/ (about 480 MB, needs neither pmbootstrap nor root)
```

Then:

```sh
./build.sh                          # → dist/wally-<version>.tar.gz and dist/manifest.json
```

Or, for a single program: `cd gui && cargo build --release` (or `cd webserver`).

- **Before creating a package, raise the version** in `gui/Cargo.toml` and `webserver/Cargo.toml`.
  Rebuilding a version already published gives a package with a different sha256 and rewrites
  `dist/manifest.json`.
- The sysroot is Alpine/postmarketOS v26.12, like the tablets. For a newer system, change
  `PMOS` and `ALPINE` in `tools/prepare-sysroot.sh`, delete `sysroot/` and run it again.
- Paths are computed from the folder itself, so `wall-gui` can be moved anywhere.
  To use a sysroot that is somewhere else: `WALL_SYSROOT=/path ./build.sh`.

## Installing on a new tablet

Tablet requirements: Alpine or postmarketOS v26.12, armv7, with OpenRC; display through DRM/KMS, touch
through libinput, backlight in `/sys/class/backlight`.

As root, after copying the package to the tablet:

```sh
mkdir /tmp/wally && tar -xzf wally-<version>.tar.gz -C /tmp/wally
sh /tmp/wally/setup.sh
```

`setup.sh` creates the `wally` user and the folders, copies the programs to `/opt/wally`, installs the
`wally-gui` and `wally-web` services, the udev rule and the sudo rule for reboot and power-off, and starts everything.
It can be run again at any time: it does not overwrite the data already there. Then everything is set up from the
web panel, `http://<tablet ip>/`: while `gui.toml` is missing the app starts anyway, without MQTT, and
shows on the screen the address to open. The other things to do by hand (`loopback` service, mesa
packages for the GPU) are in `webserver/README.md`.

## Tablets with the "tab3" version (0.5.x)

They are updated as usual from the panel (package or server). The 0.6 package also contains the copies
`tab3-gui` and `tab3-web`, so that the old update mechanism accepts it. Then the transition is
automatic:

1. 0.6 still starts with the old names and paths (`/opt/tab3`, `/etc/tab3`, user `user`);
2. after 90 s, if it is still the version in use, it runs `setup.sh --migrate`: it copies configuration,
   layout, cameras and state to `/var/lib/wally`, enables `wally-gui` and `wally-web` and disables
   `tab3-gui` and `tab3-web`;
3. if the new services do not work it goes back to tab3 by itself, moves the folder to
   `/var/lib/wally.failed-<date>` and writes `/etc/tab3/migration-failed`, so it does not try again
   (to try again: delete that file and restart `tab3-web`).

The old files (`/etc/tab3`, `/home/user/.config/tab3-gui`, `/home/user/.cache/tab3-gui`, `/opt/tab3`,
`/etc/init.d/tab3-*`) stay where they are, disabled: they can be deleted by hand once everything
works. When no tablet uses 0.5.x any more, packages can be created without the copies:
`TAB3_COPIES=0 ./build.sh`.

## What NOT to put here

Passwords, real configurations (`gui.toml`, `config.toml`, `cameras.json`, `webcam.json`), `wpa_supplicant.conf`,
private keys: they stay on the tablets. Here there is only `gui/config.example.toml`, which contains no
personal data.
