//! How long a value has not been updated or has not changed.
//!
//! When connecting, the broker sends again the last values it kept («retained»): they are not
//! real updates. If the value is the one already known the time saved on file is kept; if it is
//! different it changed while the app was stopped, and the moment is unknown: better to show nothing than a false time.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
pub struct Record {
    value: String,
    /// seconds since 1970; missing = unknown
    pub changed: Option<i64>,
    pub updated: Option<i64>,
}

pub struct Ages {
    map: BTreeMap<String, Record>,
    /// to be saved: `Some(true)` = at once, `Some(false)` = whenever
    pending: Option<bool>,
    saved: Instant,
}

/// Current time, if the clock has already been set (at boot it can be stuck on an old date).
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

    /// Value received from the broker. `urgent`: a change must be saved at once (states, not measurements).
    pub fn receive(&mut self, key: String, value: &str, retained: bool, urgent: bool, now: Option<i64>) {
        let known = self.map.contains_key(&key);
        let r = self.map.entry(key).or_default();
        let live = if retained { None } else { now };
        let different = r.value != value;
        if known && !different && retained {
            return;
        }
        if different {
            // the very first value is not a change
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

    /// Forgets what is no longer in the layout.
    pub fn keep(&mut self, keys: &BTreeSet<String>) {
        let n = self.map.len();
        self.map.retain(|k, _| keys.contains(k));
        if self.map.len() != n {
            self.pending = Some(self.pending == Some(true));
        }
    }

    /// Text to save, if it is time: states at once, measurements at most every 30 seconds.
    pub fn to_save(&mut self) -> Option<String> {
        let urgent = self.pending?;
        if !urgent && self.saved.elapsed() < Duration::from_secs(30) {
            return None;
        }
        (self.pending, self.saved) = (None, Instant::now());
        serde_json::to_string(&self.map).ok()
    }
}

/// Short duration: seconds below one minute, then minutes, hours and days.
pub fn duration(from: i64, now: i64) -> String {
    let s = (now - from).max(0);
    let m = s / 60;
    match m {
        0 => format!("{s} s"),
        1..=59 => format!("{m} min"),
        60..=2879 => format!("{} h", m / 60),
        _ => format!("{} d", m / 1440),
    }
}

/// «5 min ago»
pub fn ago(from: i64, now: i64) -> String {
    format!("{} ago", duration(from, now))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times() {
        let mut a = Ages::load(None);
        let k = || "t|".to_string();
        let r = |a: &Ages| a.get("t|").map(|r| (r.changed, r.updated)).unwrap();
        a.receive(k(), "ON", true, true, Some(100)); // retained value: nobody knows when it is from
        assert_eq!(r(&a), (None, None));
        a.receive(k(), "ON", false, true, Some(200)); // repeated live: updated but not changed
        assert_eq!(r(&a), (None, Some(200)));
        a.receive(k(), "OFF", false, true, Some(300));
        assert_eq!(r(&a), (Some(300), Some(300)));
        a.receive(k(), "OFF", false, true, Some(400));
        assert_eq!(r(&a), (Some(300), Some(400)));
        // restart: same value, times kept; different value, times unknown
        let mut b = Ages::load(a.to_save());
        b.receive(k(), "OFF", true, true, Some(500));
        assert_eq!(r(&b), (Some(300), Some(400)));
        b.receive(k(), "ON", true, true, Some(500));
        assert_eq!(r(&b), (None, None));
        // clock not set yet
        b.receive(k(), "OFF", false, true, None);
        assert_eq!(r(&b), (None, None));
        b.keep(&BTreeSet::new());
        assert!(b.get("t|").is_none());
    }

    #[test]
    fn texts() {
        assert_eq!([59, 60, 3599, 3600, 172_799, 172_800].map(|s| ago(0, s)), ["59 s ago", "1 min ago", "59 min ago", "1 h ago", "47 h ago", "2 d ago"]);
        assert_eq!(ago(100, 50), "0 s ago");
    }
}
