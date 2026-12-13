// SPDX-License-Identifier: GPL-3.0-only
//! What the user decided to trust (CleartextPolicy.kt, Tls.kt CertPins): panels that may use plain HTTP
//! after the "unencrypted connection" warning, and the certificate fingerprints confirmed for panels with
//! a self-signed certificate. Kept per panel (host and port) in ~/.config/craftyctrl/trust.json; neither
//! is secret.

use std::collections::BTreeMap;
use std::sync::RwLock;

use serde::{Deserialize, Serialize};

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
struct Trust {
    /// "host:port" of panels the user accepted plain HTTP for.
    cleartext: Vec<String>,
    /// "host:port" -> SHA-256 fingerprint of the confirmed certificate.
    pins: BTreeMap<String, String>,
}

static STORE: RwLock<Option<Trust>> = RwLock::new(None);

fn path() -> std::path::PathBuf {
    gtk::glib::user_config_dir().join("craftyctrl").join("trust.json")
}

fn with<T>(f: impl FnOnce(&mut Trust) -> T, write: bool) -> T {
    let mut g = STORE.write().unwrap();
    if g.is_none() {
        *g = Some(std::fs::read(path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default());
    }
    let out = f(g.as_mut().unwrap());
    if write {
        crate::data::write_json(&path(), g.as_ref().unwrap());
    }
    out
}

fn origin(base: &str) -> Option<(String, bool)> {
    let u = reqwest::Url::parse(base).ok()?;
    Some((format!("{}:{}", u.host_str()?.to_lowercase(), u.port_or_known_default()?), u.scheme() == "https"))
}

pub fn is_http(base: &str) -> bool {
    base.to_lowercase().starts_with("http://")
}

/// True for HTTPS addresses, and for HTTP addresses the user accepted.
pub fn cleartext_accepted(base: &str) -> bool {
    match origin(base) {
        Some((_, true)) => true,
        Some((o, false)) => with(|t| t.cleartext.contains(&o), false),
        None => false,
    }
}

pub fn accept_cleartext(base: &str) {
    if let Some((o, false)) = origin(base) {
        with(
            |t| {
                if !t.cleartext.contains(&o) {
                    t.cleartext.push(o);
                }
            },
            true,
        );
    }
}

pub fn pin_for(base: &str) -> Option<String> {
    let (o, https) = origin(base)?;
    if !https {
        return None;
    }
    with(|t| t.pins.get(&o).cloned(), false)
}

/// The user confirmed [fingerprint] for the panel at [base].
pub fn accept_pin(base: &str, fingerprint: &str) {
    if let Some((o, true)) = origin(base) {
        with(|t| t.pins.insert(o, fingerprint.to_string()), true);
    }
}

/// Back to the normal certificate checks for the panel at [base].
pub fn forget_pin(base: &str) {
    if let Some((o, _)) = origin(base) {
        with(|t| t.pins.remove(&o), true);
    }
}

/// "Forgot PIN?": forget every confirmed certificate and every panel that may use HTTP.
pub fn forget_all() {
    with(|t| *t = Trust::default(), true);
}
