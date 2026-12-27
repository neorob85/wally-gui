//! `cameras.json`: addresses and credentials of the cameras, kept apart from the layout.
//!
//! Used both by the display app and by the web panel (which includes it with `#[path]`). It contains
//! passwords: only the app user can read the file and the panel never sends them back to the browser.

#![allow(dead_code)] // each program uses only part of the functions

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

// No `Debug`: the password must not end up in the logs by mistake.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq)]
#[serde(default)]
pub struct Camera {
    pub id: String,
    pub name: String,
    /// H.264 video stream, e.g. rtsp://xxx.xxx.xxx.xxx:554/h264Preview_01_sub
    pub stream: String,
    /// single JPEG picture over HTTP (optional); {user} and {password} are replaced
    pub snapshot: String,
    pub user: String,
    pub password: String,
    /// ONVIF address it was configured with (optional): only the panel needs it
    pub onvif: String,
}

#[derive(Serialize, Deserialize, Clone, Default, PartialEq)]
pub struct Cameras {
    #[serde(default)]
    pub cameras: Vec<Camera>,
}

impl Camera {
    pub fn check(&self) -> Result<(), String> {
        let who = if self.name.trim().is_empty() { "camera without a name".to_string() } else { format!("camera «{}»", self.name) };
        if self.id.is_empty() || self.name.trim().is_empty() {
            return Err(format!("{who}: the name is missing"));
        }
        for (url, scheme, what) in [(&self.stream, "rtsp://", "the video address"), (&self.snapshot, "http://", "the picture address")] {
            if url.is_empty() && scheme == "http://" {
                continue;
            }
            let Some(rest) = url.strip_prefix(scheme) else {
                return Err(format!("{who}: {what} must start with {scheme}"));
            };
            let host = rest.split(['/', '?']).next().unwrap_or("");
            if host.is_empty() || url.contains(|c: char| c.is_whitespace() || c == '\\' || c == '#') {
                return Err(format!("{who}: {what} is not valid"));
            }
            if host.contains('@') {
                return Err(format!("{who}: user and password go in their own fields, not in the address"));
            }
        }
        Ok(())
    }
}

impl Cameras {
    pub fn parse(text: &str) -> Result<Cameras, String> {
        let c: Cameras = serde_json::from_str(text).map_err(|e| format!("unreadable camera list: {e}"))?;
        c.check()?;
        Ok(c)
    }

    pub fn check(&self) -> Result<(), String> {
        let mut ids = BTreeSet::new();
        for c in &self.cameras {
            c.check()?;
            if !ids.insert(&c.id) {
                return Err(format!("camera «{}»: duplicate identifier", c.name));
            }
        }
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<&Camera> {
        self.cameras.iter().find(|c| c.id == id)
    }
}

/// Encodes a text to use it in an address.
pub fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cam(stream: &str, snapshot: &str) -> Camera {
        Camera { id: "c1".into(), name: "Entrance".into(), stream: stream.into(), snapshot: snapshot.into(), ..Default::default() }
    }

    #[test]
    fn addresses() {
        assert!(cam("rtsp://xxx.xxx.xxx.xxx:554/sub", "").check().is_ok());
        assert!(cam("rtsp://xxx.xxx.xxx.xxx/sub", "http://xxx.xxx.xxx.xxx/cgi-bin/api.cgi?user={user}").check().is_ok());
        assert!(cam("", "").check().is_err());
        assert!(cam("http://xxx.xxx.xxx.xxx/sub", "").check().is_err());
        assert!(cam("rtsp://admin:secret@xxx.xxx.xxx.xxx/sub", "").check().is_err());
        assert!(cam("rtsp://", "").check().is_err());
        assert_eq!(encode("a&b c%é"), "a%26b%20c%25%C3%A9");
    }
}
