// SPDX-License-Identifier: GPL-3.0-only
//! What the last alert check saw per server (Checker.kt's alert_state, DataAtRest.kt): running or not,
//! crashed, and the names of the players online. Sealed at rest (AES-256-GCM, "CRAFTYCTRL-REST1:") with a
//! data key of its own kept in the keyring, so it works while CraftyCtrl is locked. A snapshot that can't
//! be opened counts as "never seen".

use std::collections::{BTreeMap, HashMap};

use base64::Engine;
use serde::{Deserialize, Serialize};

const SEALED: &str = "CRAFTYCTRL-REST1:";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Snapshot {
    pub running: bool,
    pub crashed: bool,
    pub online: i64,
    pub players: Vec<String>,
    pub known: bool,
    pub stopped: i64,
    pub was: bool,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct State {
    /// Server id -> sealed snapshot.
    servers: BTreeMap<String, String>,
    /// Server id -> when a stop or crash was last notified (ms), so it's never notified twice.
    down_alerted: BTreeMap<String, i64>,
}

fn path() -> std::path::PathBuf {
    gtk::glib::user_data_dir().join("craftyctrl").join("alert_state.json")
}

fn read() -> State {
    std::fs::read(path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// The data key, made once and kept in the keyring. Never replaced while one exists. Err: the keyring
/// didn't answer.
pub async fn data_key() -> Result<[u8; 32], ()> {
    use crate::data::guard::{Secret, keyring};
    let read = |v: Vec<u8>| <[u8; 32]>::try_from(&v[..]).map_err(|_| ());
    if let Some(v) = keyring(crate::app_id(), "data-key", Secret::Get).await? {
        return read(v);
    }
    use rand::RngCore;
    let mut k = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut k);
    keyring(crate::app_id(), "data-key", Secret::PutNew { label: "CraftyCtrl alert state key".into(), value: k.to_vec() }).await?;
    // Only a key that reads back is used.
    read(keyring(crate::app_id(), "data-key", Secret::Get).await?.ok_or(())?)
}

fn seal(key: Option<&[u8; 32]>, plain: &str) -> String {
    match key {
        Some(k) => format!("{SEALED}{}", base64::engine::general_purpose::STANDARD.encode(crate::data::lock::seal_bytes(k, plain.as_bytes()))),
        None => plain.to_string(),
    }
}

fn open(key: Option<&[u8; 32]>, stored: &str) -> Option<String> {
    match stored.strip_prefix(SEALED) {
        Some(b) => {
            let raw = base64::engine::general_purpose::STANDARD.decode(b).ok()?;
            String::from_utf8(crate::data::lock::open_bytes(key?, &raw)?).ok()
        }
        None => Some(stored.to_string()),
    }
}

pub fn any_sealed() -> bool {
    read().servers.values().any(|s| s.starts_with(SEALED))
}

/// Every snapshot, opened ([key] from [data_key]).
pub fn load(key: Option<&[u8; 32]>) -> HashMap<String, (Snapshot, bool)> {
    read()
        .servers
        .iter()
        .filter_map(|(id, stored)| {
            let plain = open(key, stored)?;
            let snap = serde_json::from_str(&plain).ok()?;
            Some((id.clone(), (snap, stored.starts_with(SEALED))))
        })
        .collect()
}

/// Saves the snapshots that changed (a sealed copy differs every time it's made, so unchanged ones stay).
pub fn store(key: Option<&[u8; 32]>, changed: Vec<(String, Snapshot)>) {
    if changed.is_empty() {
        return;
    }
    let mut s = read();
    for (id, snap) in changed {
        s.servers.insert(id, seal(key, &serde_json::to_string(&snap).unwrap_or_default()));
    }
    crate::data::write_json(&path(), &s);
}

/// Claims the right to notify that [id] went down: false when it was notified in the last 10 minutes.
pub fn claim_down(id: &str) -> bool {
    let mut s = read();
    let now = gtk::glib::real_time() / 1000;
    let last = s.down_alerted.get(id).copied().unwrap_or(0);
    if (0..10 * 60_000).contains(&(now - last)) {
        return false;
    }
    s.down_alerted.insert(id.to_string(), now);
    crate::data::write_json(&path(), &s);
    true
}

/// Forgets what earlier checks saw (signing out, switching panels, alerts off).
pub fn reset() {
    let _ = std::fs::remove_file(path());
}
