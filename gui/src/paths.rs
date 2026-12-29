//! Where Wally keeps its files, and how its services and its user are called.
//!
//! This file is used by TWO programs: the display app (`wally-gui`) and the web panel
//! (`wally-web`, which includes it with `#[path]`). It must therefore not depend on other modules.
//!
//! ```text
//! /var/lib/wally/config/    gui.toml, web.toml, layout.json         root:wally 0640
//! /var/lib/wally/secrets/   cameras.json, webcam.json               root:wally 0640
//!                           nuki.json (NukiHUB: keys of the lock)   root:root  0600
//! /var/lib/wally/state/     state.json, ages.json, volumes.json,    wally:wally
//!                           devices.json (data that rebuilds itself)
//! /run/wally/               request files exchanged by the two programs (RAM, emptied at boot)
//! /var/log/wally/           gui.log, web.log, update.log
//! /opt/wally/               releases/<version>, current, previous (the programs)
//! ```
//!
//! The app runs as the system user `wally`, the web panel as root. Nothing depends on the name
//! of the tablet's login user.
//!
//! Tests on a PC: `WALLY_DATA=/some/folder` puts config/, secrets/, state/, run/ and log/ in
//! that folder.
//!
//! Before 0.6.0 the firmware was called "tab3" and kept its files in /home/user/.config/tab3-gui,
//! /home/user/.cache/tab3-gui and /etc/tab3 (services tab3-gui and tab3-web, user `user`). A tablet
//! updated from one of those versions keeps the old paths and names ("legacy") until the web
//! panel moves it to the new ones with deploy/setup.sh; the move is complete when
//! /var/lib/wally/config exists.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const DATA: &str = "/var/lib/wally";
pub const RUN: &str = "/run/wally";
pub const LOG: &str = "/var/log/wally";
pub const OPT: &str = "/opt/wally";
pub const USER: &str = "wally";
pub const GUI_SERVICE: &str = "wally-gui";
pub const WEB_SERVICE: &str = "wally-web";

/// Paths and names of the "tab3" installations (before 0.6.0).
pub mod old {
    pub const CONFIG: &str = "/home/user/.config/tab3-gui";
    pub const CACHE: &str = "/home/user/.cache/tab3-gui";
    pub const ETC: &str = "/etc/tab3";
    pub const OPT: &str = "/opt/tab3";
    pub const USER: &str = "user";
    pub const GUI_SERVICE: &str = "tab3-gui";
    pub const WEB_SERVICE: &str = "tab3-web";
}

/// Folder that replaces all the others during tests on a PC (`WALLY_DATA`).
pub fn test_root() -> Option<PathBuf> {
    std::env::var_os("WALLY_DATA").filter(|r| !r.is_empty()).map(PathBuf::from)
}

/// True on a "tab3" installation that has not been moved to the new paths yet.
pub fn legacy() -> bool {
    static LEGACY: OnceLock<bool> = OnceLock::new();
    *LEGACY.get_or_init(|| test_root().is_none() && !Path::new(DATA).join("config").is_dir() && Path::new(old::OPT).join("current").exists())
}

fn data() -> PathBuf {
    test_root().unwrap_or_else(|| DATA.into())
}

/// Configuration of the display app (MQTT broker, screen...).
pub fn gui_config() -> PathBuf {
    if legacy() { Path::new(old::CONFIG).join("config.toml") } else { data().join("config/gui.toml") }
}

/// Settings of the web panel (port, update server).
pub fn web_config() -> PathBuf {
    if legacy() { Path::new(old::ETC).join("web.toml") } else { data().join("config/web.toml") }
}

/// Screens of the app, made with the composer.
pub fn layout() -> PathBuf {
    if legacy() { Path::new(old::CONFIG).join("layout.json") } else { data().join("config/layout.json") }
}

/// Addresses and passwords of the cameras.
pub fn cameras() -> PathBuf {
    if legacy() { Path::new(old::CONFIG).join("cameras.json") } else { data().join("secrets/cameras.json") }
}

/// Webcam: RTSP stream of the tablet's own camera, with its password.
pub fn webcam() -> PathBuf {
    if legacy() { Path::new(old::CONFIG).join("webcam.json") } else { data().join("secrets/webcam.json") }
}

/// NukiHUB (web panel): keys and PIN of the lock, only for root.
pub fn nuki() -> PathBuf {
    if legacy() { Path::new(old::ETC).join("nuki.json") } else { data().join("secrets/nuki.json") }
}

/// NukiHUB: MQTT topics left on the broker, to be able to remove them.
pub fn nuki_topics() -> PathBuf {
    if legacy() { Path::new(old::ETC).join("nuki-topics.json") } else { data().join("state/nuki-topics.json") }
}

/// Data written by the app that rebuilds itself: state, value ages, camera volumes.
pub fn state_dir() -> PathBuf {
    if legacy() { old::CACHE.into() } else { data().join("state") }
}

/// MQTT connection and screen state, written by the app and read by the web panel.
pub fn gui_state() -> PathBuf {
    state_dir().join("state.json")
}

/// Result of the last MQTT device search (web panel).
pub fn devices() -> PathBuf {
    if legacy() { Path::new(old::ETC).join("devices.json") } else { data().join("state/devices.json") }
}

/// Temporary files exchanged by the two programs: screenshot and camera test requests and their
/// answers, state of the webcam (`webcam.json`), `tap` and `perf` for tests.
pub fn run_dir() -> PathBuf {
    match test_root() {
        Some(root) => root.join("run"),
        None if legacy() => old::CACHE.into(),
        None => RUN.into(),
    }
}

/// Log of a program: `gui`, `web` or `update`.
pub fn log(name: &str) -> PathBuf {
    match test_root() {
        Some(root) => root.join(format!("log/{name}.log")),
        None if legacy() => format!("/var/log/tab3-{name}.log").into(),
        None => Path::new(LOG).join(format!("{name}.log")),
    }
}

/// Folder of the installed versions.
pub fn opt() -> &'static str {
    if legacy() { old::OPT } else { OPT }
}

/// OpenRC service of the app; it is also the name of its program (for `pidof`).
pub fn gui_service() -> &'static str {
    if legacy() { old::GUI_SERVICE } else { GUI_SERVICE }
}

/// OpenRC service of the web panel; it is also the name of its program.
pub fn web_service() -> &'static str {
    if legacy() { old::WEB_SERVICE } else { WEB_SERVICE }
}

/// User that runs the app.
pub fn gui_user() -> &'static str {
    if legacy() { old::USER } else { USER }
}
