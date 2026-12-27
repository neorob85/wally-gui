//! `cameras.json`: indirizzi e credenziali delle telecamere, separati dal layout.
//!
//! Usato sia dall'app grafica sia dal pannello web (che lo include con `#[path]`). Contiene
//! password: il file è leggibile solo dall'utente dell'app e il pannello non le rimanda mai al browser.

#![allow(dead_code)] // ciascun programma usa solo una parte delle funzioni

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

// Niente `Debug`: la password non deve finire per sbaglio nei log.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq)]
#[serde(default)]
pub struct Camera {
    pub id: String,
    pub name: String,
    /// flusso video H.264, es. rtsp://xxx.xxx.xxx.xxx:554/h264Preview_01_sub
    pub stream: String,
    /// immagine singola JPEG via HTTP (facoltativa); {user} e {password} vengono sostituiti
    pub snapshot: String,
    pub user: String,
    pub password: String,
    /// indirizzo ONVIF con cui è stata configurata (facoltativo): serve solo al pannello
    pub onvif: String,
}

#[derive(Serialize, Deserialize, Clone, Default, PartialEq)]
pub struct Cameras {
    #[serde(default)]
    pub cameras: Vec<Camera>,
}

impl Camera {
    pub fn check(&self) -> Result<(), String> {
        let who = if self.name.trim().is_empty() { "telecamera senza nome".to_string() } else { format!("telecamera «{}»", self.name) };
        if self.id.is_empty() || self.name.trim().is_empty() {
            return Err(format!("{who}: manca il nome"));
        }
        for (url, scheme, what) in [(&self.stream, "rtsp://", "l'indirizzo del video"), (&self.snapshot, "http://", "l'indirizzo dell'immagine")] {
            if url.is_empty() && scheme == "http://" {
                continue;
            }
            let Some(rest) = url.strip_prefix(scheme) else {
                return Err(format!("{who}: {what} deve iniziare con {scheme}"));
            };
            let host = rest.split(['/', '?']).next().unwrap_or("");
            if host.is_empty() || url.contains(|c: char| c.is_whitespace() || c == '\\' || c == '#') {
                return Err(format!("{who}: {what} non è valido"));
            }
            if host.contains('@') {
                return Err(format!("{who}: utente e password vanno nei loro campi, non nell'indirizzo"));
            }
        }
        Ok(())
    }
}

impl Cameras {
    pub fn parse(text: &str) -> Result<Cameras, String> {
        let c: Cameras = serde_json::from_str(text).map_err(|e| format!("elenco delle telecamere non leggibile: {e}"))?;
        c.check()?;
        Ok(c)
    }

    pub fn check(&self) -> Result<(), String> {
        let mut ids = BTreeSet::new();
        for c in &self.cameras {
            c.check()?;
            if !ids.insert(&c.id) {
                return Err(format!("telecamera «{}»: identificativo doppio", c.name));
            }
        }
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<&Camera> {
        self.cameras.iter().find(|c| c.id == id)
    }
}

/// Codifica un testo per usarlo in un indirizzo.
pub fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cam(stream: &str, snapshot: &str) -> Camera {
        Camera { id: "c1".into(), name: "Ingresso".into(), stream: stream.into(), snapshot: snapshot.into(), ..Default::default() }
    }

    #[test]
    fn indirizzi() {
        assert!(cam("rtsp://xxx.xxx.xxx.xxx:554/sub", "").check().is_ok());
        assert!(cam("rtsp://xxx.xxx.xxx.xxx/sub", "http://xxx.xxx.xxx.xxx/cgi-bin/api.cgi?user={user}").check().is_ok());
        assert!(cam("", "").check().is_err());
        assert!(cam("http://xxx.xxx.xxx.xxx/sub", "").check().is_err());
        assert!(cam("rtsp://admin:segreta@xxx.xxx.xxx.xxx/sub", "").check().is_err());
        assert!(cam("rtsp://", "").check().is_err());
        assert_eq!(encode("a&b c%é"), "a%26b%20c%25%C3%A9");
    }
}
