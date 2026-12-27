//! Da quanto tempo un valore non si aggiorna o non cambia.
//!
//! Quando ci si collega, il broker rimanda gli ultimi valori conservati («retained»): non sono
//! aggiornamenti veri. Se il valore è quello già noto si tiene l'orario salvato su file; se è diverso è
//! cambiato mentre l'app era ferma, e il momento non si conosce: meglio non mostrare nulla che un tempo falso.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
pub struct Record {
    value: String,
    /// secondi dal 1970; assente = non si sa
    pub changed: Option<i64>,
    pub updated: Option<i64>,
}

pub struct Ages {
    map: BTreeMap<String, Record>,
    /// da salvare: `Some(true)` = subito, `Some(false)` = con calma
    pending: Option<bool>,
    saved: Instant,
}

/// Ora attuale, se l'orologio è già stato regolato (all'avvio può essere fermo a una data vecchia).
pub fn now() -> Option<i64> {
    let t = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs() as i64;
    (t > 1_750_000_000).then_some(t)
}

pub fn key(topic: &str, json_key: &str) -> String {
    format!("{topic}|{json_key}")
}

pub fn press_key(widget: &str) -> String {
    format!("press|{widget}")
}

impl Ages {
    pub fn load(text: Option<String>) -> Ages {
        Ages { map: text.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default(), pending: None, saved: Instant::now() }
    }

    pub fn get(&self, key: &str) -> Option<&Record> {
        self.map.get(key)
    }

    /// Valore arrivato dal broker. `urgent`: un cambio va salvato subito (stati, non misure).
    pub fn receive(&mut self, key: String, value: &str, retained: bool, urgent: bool, now: Option<i64>) {
        let known = self.map.contains_key(&key);
        let r = self.map.entry(key).or_default();
        let live = if retained { None } else { now };
        let different = r.value != value;
        if known && !different && retained {
            return;
        }
        if different {
            // il primo valore in assoluto non è un cambio
            r.changed = if known { live } else { None };
            r.value = value.into();
        }
        r.updated = live;
        self.pending = Some(self.pending == Some(true) || (urgent && different));
    }

    pub fn press(&mut self, key: String, now: Option<i64>) {
        self.map.insert(key, Record { value: String::new(), changed: now, updated: now });
        self.pending = Some(true);
    }

    /// Dimentica ciò che non è più nel layout.
    pub fn keep(&mut self, keys: &BTreeSet<String>) {
        let n = self.map.len();
        self.map.retain(|k, _| keys.contains(k));
        if self.map.len() != n {
            self.pending = Some(self.pending == Some(true));
        }
    }

    /// Testo da salvare, se è il momento: gli stati subito, le misure al massimo ogni 30 secondi.
    pub fn to_save(&mut self) -> Option<String> {
        let urgent = self.pending?;
        if !urgent && self.saved.elapsed() < Duration::from_secs(30) {
            return None;
        }
        (self.pending, self.saved) = (None, Instant::now());
        serde_json::to_string(&self.map).ok()
    }
}

/// Durata in breve: secondi sotto il minuto, poi minuti, ore e giorni.
pub fn duration(from: i64, now: i64) -> String {
    let s = (now - from).max(0);
    let m = s / 60;
    match m {
        0 => format!("{s} s"),
        1..=59 => format!("{m} min"),
        60..=2879 => format!("{} h", m / 60),
        _ => format!("{} g", m / 1440),
    }
}

/// «5 min fa»
pub fn ago(from: i64, now: i64) -> String {
    format!("{} fa", duration(from, now))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orari() {
        let mut a = Ages::load(None);
        let k = || "t|".to_string();
        let r = |a: &Ages| a.get("t|").map(|r| (r.changed, r.updated)).unwrap();
        a.receive(k(), "ON", true, true, Some(100)); // valore conservato: non si sa di quando sia
        assert_eq!(r(&a), (None, None));
        a.receive(k(), "ON", false, true, Some(200)); // ripetuto dal vivo: aggiornato ma non cambiato
        assert_eq!(r(&a), (None, Some(200)));
        a.receive(k(), "OFF", false, true, Some(300));
        assert_eq!(r(&a), (Some(300), Some(300)));
        a.receive(k(), "OFF", false, true, Some(400));
        assert_eq!(r(&a), (Some(300), Some(400)));
        // riavvio: stesso valore, orari conservati; valore diverso, orari sconosciuti
        let mut b = Ages::load(a.to_save());
        b.receive(k(), "OFF", true, true, Some(500));
        assert_eq!(r(&b), (Some(300), Some(400)));
        b.receive(k(), "ON", true, true, Some(500));
        assert_eq!(r(&b), (None, None));
        // orologio non ancora regolato
        b.receive(k(), "OFF", false, true, None);
        assert_eq!(r(&b), (None, None));
        b.keep(&BTreeSet::new());
        assert!(b.get("t|").is_none());
    }

    #[test]
    fn testi() {
        assert_eq!([59, 60, 3599, 3600, 172_799, 172_800].map(|s| ago(0, s)), ["59 s fa", "1 min fa", "59 min fa", "1 h fa", "47 h fa", "2 g fa"]);
        assert_eq!(ago(100, 50), "0 s fa");
    }
}
