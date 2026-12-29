//! `webcam.json`: how the tablet's own camera and microphone are offered on the network (RTSP).
//!
//! Used both by the display app (see `rtsp`) and by the web panel (which includes it with
//! `#[path]`). It contains a password: the panel never sends it back to the browser.

#![allow(dead_code)] // each program uses only part of the functions

use serde::{Deserialize, Serialize};

// No `Debug`: the password must not end up in the logs by mistake.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct Webcam {
    pub enabled: bool,
    /// "front" or "rear"
    pub camera: String,
    pub width: u32,
    pub height: u32,
    /// at most: in the dark or at high resolution the camera gives fewer
    pub fps: u32,
    /// kbit/s of the video
    pub bitrate: u32,
    /// clockwise degrees: 0, 90, 180, 270
    pub rotation: u32,
    pub mirror: bool,
    pub audio: bool,
    /// amplification of the microphone, in decibels (0–30)
    pub mic_gain: u32,
    pub port: u16,
    /// last part of the address: rtsp://tablet:port/path
    pub path: String,
    /// ask for user and password
    pub login: bool,
    pub user: String,
    pub password: String,
}

impl Default for Webcam {
    fn default() -> Self {
        Webcam {
            enabled: false,
            camera: "front".into(),
            width: 640,
            height: 480,
            fps: 10,
            bitrate: 1000,
            rotation: 0,
            mirror: false,
            audio: true,
            mic_gain: 12,
            port: 8554,
            path: "webcam".into(),
            login: true,
            user: "wally".into(),
            password: String::new(),
        }
    }
}

impl Webcam {
    pub fn parse(text: &str) -> Result<Webcam, String> {
        let w: Webcam = serde_json::from_str(text).map_err(|e| format!("unreadable webcam settings: {e}"))?;
        w.check()?;
        Ok(w)
    }

    pub fn check(&self) -> Result<(), String> {
        let bad = |t: &str| Err(format!("webcam: {t}"));
        if !["front", "rear"].contains(&self.camera.as_str()) {
            return bad("unknown camera");
        }
        if !(160..=2048).contains(&self.width) || !(120..=2048).contains(&self.height) || !self.width.is_multiple_of(2) || !self.height.is_multiple_of(2) {
            return bad("invalid resolution");
        }
        if !(1..=30).contains(&self.fps) || !(100..=8000).contains(&self.bitrate) || self.mic_gain > 30 {
            return bad("invalid quality settings");
        }
        if ![0, 90, 180, 270].contains(&self.rotation) {
            return bad("the rotation can be 0, 90, 180 or 270");
        }
        // the app is not root: it cannot use the ports below 1024
        if self.port < 1024 {
            return bad("the port goes from 1024 to 65535");
        }
        if self.path.is_empty() || self.path.len() > 40 || !self.path.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b)) {
            return bad("the name in the address can only have letters, digits, - and _");
        }
        if self.login {
            if self.user.is_empty() || self.password.is_empty() {
                return bad("user and password are missing");
            }
            if self.user.contains(['"', ':', '\\']) || self.user.chars().chain(self.password.chars()).any(char::is_control) {
                return bad("the user cannot contain \" : or \\");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks() {
        let ok = Webcam { password: "x".into(), ..Default::default() };
        assert!(ok.check().is_ok());
        assert!(Webcam::default().check().is_err()); // the login is on but there is no password
        assert!(Webcam { login: false, ..Default::default() }.check().is_ok());
        assert!(Webcam { port: 554, ..ok.clone() }.check().is_err());
        assert!(Webcam { path: "a/b".into(), ..ok.clone() }.check().is_err());
        assert!(Webcam { rotation: 45, ..ok }.check().is_err());
        assert!(!Webcam::default().enabled); // never on by itself
    }
}
