// SPDX-License-Identifier: GPL-3.0-only
//! CraftyCtrl's own settings as a small JSON file (SettingsBackup.kt), the same format as the Android app.
//! Only settings: never a login, panel address, PIN, push address or confirmed certificate. Reading a file
//! never turns off anything that protects you: the two "hide" switches can be turned on but not off, and
//! the app lock, alerts and push are never touched.

use serde_json::{json, Value};

pub const K_LIVE: &str = "live_refresh_seconds";
pub const K_INTERVAL: &str = "alert_interval_seconds";
pub const K_SCREENSHOTS: &str = "hide_screenshots";
pub const K_RECENTS: &str = "hide_recents";
pub const K_PLAYERS: &str = "player_alert_servers";
pub const MAX_BYTES: usize = 256 * 1024;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SettingsBackup {
    pub live: Option<u32>,
    pub interval: Option<u32>,
    pub screenshots: Option<bool>,
    pub recents: Option<bool>,
    pub players: Option<Vec<String>>,
}

pub struct Change {
    pub key: &'static str,
    pub from: String,
    pub to: String,
}

impl SettingsBackup {
    pub fn current() -> Self {
        let p = crate::data::prefs::load();
        Self { live: Some(p.live_refresh_seconds), interval: Some(p.alert_interval_seconds), screenshots: Some(p.hide_screenshots), recents: Some(p.hide_recents), players: Some(p.player_alert_servers) }
    }

    pub fn to_json(&self) -> String {
        let mut s = serde_json::Map::new();
        if let Some(v) = self.live {
            s.insert(K_LIVE.into(), v.into());
        }
        if let Some(v) = self.interval {
            s.insert(K_INTERVAL.into(), v.into());
        }
        if let Some(v) = self.screenshots {
            s.insert(K_SCREENSHOTS.into(), v.into());
        }
        if let Some(v) = self.recents {
            s.insert(K_RECENTS.into(), v.into());
        }
        if let Some(v) = &self.players {
            let mut l = v.clone();
            l.sort();
            s.insert(K_PLAYERS.into(), json!(l));
        }
        serde_json::to_string(&json!({"app": "CraftyCtrl", "kind": "settings", "version": 1, "settings": s})).unwrap_or_default()
    }

    pub fn parse(text: &str) -> Option<Self> {
        let root: Value = serde_json::from_str(text).ok()?;
        if root.get("app")?.as_str()? != "CraftyCtrl" || root.get("kind")?.as_str()? != "settings" {
            return None;
        }
        let version = root.get("version")?.as_i64()?;
        if !(1..=1).contains(&version) {
            return None;
        }
        let s = root.get("settings")?.as_object()?;
        let int = |k: &str| s.get(k).and_then(|v| v.as_u64()).and_then(|v| u32::try_from(v).ok());
        let boolean = |k: &str| s.get(k).and_then(|v| v.as_bool());
        let id_ok = |x: &str| !x.is_empty() && x.len() <= 64 && x.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        let players = s.get(K_PLAYERS).and_then(|v| v.as_array()).map(|a| {
            let mut out: Vec<String> = vec![];
            for x in a.iter().filter_map(|e| e.as_str()).filter(|x| id_ok(x)).take(500) {
                if !out.iter().any(|o| o == x) {
                    out.push(x.to_string());
                }
            }
            out
        });
        Some(Self {
            live: int(K_LIVE).filter(|v| crate::data::prefs::LIVE_CHOICES.contains(v)),
            interval: int(K_INTERVAL).filter(|v| crate::data::prefs::INTERVAL_CHOICES.contains(v)),
            screenshots: boolean(K_SCREENSHOTS),
            recents: boolean(K_RECENTS),
            players,
        })
    }

    /// What applying this file on top of [current] would change.
    pub fn changes_from(&self, cur: &SettingsBackup) -> Vec<Change> {
        let mut out = vec![];
        if let Some(v) = self.live.filter(|v| Some(*v) != cur.live) {
            out.push(Change { key: K_LIVE, from: cur.live.unwrap_or(0).to_string(), to: v.to_string() });
        }
        if let Some(v) = self.interval.filter(|v| Some(*v) != cur.interval) {
            out.push(Change { key: K_INTERVAL, from: cur.interval.unwrap_or(0).to_string(), to: v.to_string() });
        }
        if self.screenshots == Some(true) && cur.screenshots != Some(true) {
            out.push(Change { key: K_SCREENSHOTS, from: "false".into(), to: "true".into() });
        }
        if self.recents == Some(true) && cur.recents != Some(true) {
            out.push(Change { key: K_RECENTS, from: "false".into(), to: "true".into() });
        }
        if let Some(p) = &self.players {
            let mut a = p.clone();
            a.sort();
            let mut b = cur.players.clone().unwrap_or_default();
            b.sort();
            if a != b {
                out.push(Change { key: K_PLAYERS, from: b.len().to_string(), to: a.len().to_string() });
            }
        }
        out
    }

    /// Applies exactly the changes [changes_from] lists.
    pub fn apply(&self) {
        let cur = Self::current();
        let changes = self.changes_from(&cur);
        crate::data::prefs::update(|p| {
            for c in &changes {
                match c.key {
                    K_LIVE => p.live_refresh_seconds = self.live.unwrap_or(p.live_refresh_seconds),
                    K_INTERVAL => p.alert_interval_seconds = self.interval.unwrap_or(p.alert_interval_seconds),
                    K_SCREENSHOTS => p.hide_screenshots = true,
                    K_RECENTS => p.hide_recents = true,
                    _ => p.player_alert_servers = self.players.clone().unwrap_or_default(),
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(settings: &str) -> String {
        format!(r#"{{"app":"CraftyCtrl","kind":"settings","version":1,"settings":{settings}}}"#)
    }

    #[test]
    fn there_and_back() {
        let b = SettingsBackup { live: Some(5), interval: Some(60), screenshots: Some(true), recents: Some(false), players: Some(vec!["b-2".into(), "a-1".into()]) };
        let back = SettingsBackup::parse(&b.to_json()).unwrap();
        assert!(back.changes_from(&b).is_empty());
        assert_eq!(back.players, Some(vec!["a-1".into(), "b-2".into()]));
    }

    #[test]
    fn never_switches_protection_off() {
        let on = SettingsBackup { screenshots: Some(true), recents: Some(true), ..Default::default() };
        let off = SettingsBackup::parse(&file(r#"{"hide_screenshots":false,"hide_recents":false}"#)).unwrap();
        assert!(off.changes_from(&on).is_empty());
        assert_eq!(on.changes_from(&off).len(), 2);
    }

    #[test]
    fn odd_files() {
        for bad in ["", "[]", "{}", r#"{"app":"Other","kind":"settings","version":1,"settings":{}}"#, r#"{"app":"CraftyCtrl","kind":"settings","version":2,"settings":{}}"#] {
            assert!(SettingsBackup::parse(bad).is_none(), "{bad}");
        }
        let b = SettingsBackup::parse(&file(r#"{"live_refresh_seconds":0,"alert_interval_seconds":4294967311,"player_alert_servers":["ok-1","ok-1","../x","",5]}"#)).unwrap();
        assert_eq!((b.live, b.interval), (None, None));
        assert_eq!(b.players, Some(vec!["ok-1".into()]));
    }
}
