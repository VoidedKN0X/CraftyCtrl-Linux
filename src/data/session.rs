// SPDX-License-Identifier: GPL-3.0-only
//! Who is signed in (CredentialStore.kt). The panel on screen and the other panels CraftyCtrl is signed in
//! to are plain JSON in ~/.config/craftyctrl/panels.json; their tokens live in the keyring (oo7), and with
//! the app lock on they are also sealed with the lock's key. Passwords are never stored: a password
//! sign-in only keeps the token Crafty hands back.
//!
//! With the app lock and server alerts both on, the alerts get their own copy of the active panel's token
//! (keyring only), so they keep working while CraftyCtrl is locked.

use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use super::guard::Secret;

pub const API_KEY: &str = "API_KEY";
pub const PASSWORD: &str = "PASSWORD";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Panel {
    pub url: String,
    /// API_KEY or PASSWORD.
    pub mode: String,
    pub username: Option<String>,
    /// A new random number with every login that is saved: what a refusal is kept for (refused.rs). Nothing of the token.
    pub sign_in: String,
}

impl Panel {
    /// The same address signed in to as two users counts as two panels.
    pub fn id(&self) -> String {
        format!("{}|{}|{}", self.url, self.mode, self.username.clone().unwrap_or_default())
    }
    pub fn host(&self) -> String {
        reqwest::Url::parse(&self.url).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_else(|| self.url.clone())
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Stored {
    active: Option<Panel>,
    others: Vec<Panel>,
    last_url: String,
    last_username: String,
}

pub fn path() -> std::path::PathBuf {
    gtk::glib::user_config_dir().join("craftyctrl").join("panels.json")
}

fn read() -> Stored {
    read_from(&path())
}

fn read_from(path: &std::path::Path) -> Stored {
    let mut s: Stored = crate::intact::load(path);
    // (Of a damaged row there may be too little left to be a panel.)
    s.active = s.active.filter(|p| !p.url.is_empty());
    s.others.retain(|p| !p.url.is_empty());
    s
}

/// False: not on disk (a full phone), so nothing changed.
#[must_use]
fn write(s: &Stored) -> bool {
    crate::data::write_json(&path(), s)
}

// ---------- The token on screen ----------

static LIVE: Mutex<Option<String>> = Mutex::new(None);
static UNAUTHORIZED: Mutex<Option<async_channel::Sender<()>>> = Mutex::new(None);

/// The token the screens use; None while CraftyCtrl is locked.
pub fn live_token() -> Option<String> {
    LIVE.lock().unwrap().clone()
}

pub fn set_live_token(t: Option<String>) {
    *LIVE.lock().unwrap() = t;
}

/// The window signs out when Crafty says the session expired.
pub fn set_unauthorized_channel(tx: async_channel::Sender<()>) {
    *UNAUTHORIZED.lock().unwrap() = Some(tx);
}

pub fn report_unauthorized() {
    if let Some(tx) = UNAUTHORIZED.lock().unwrap().as_ref() {
        let _ = tx.try_send(());
    }
}

pub fn random_uuid() -> String {
    use rand::RngCore;
    let mut b = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut b);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h = hex::encode(b);
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

// ---------- Panels ----------

/// The panel on screen, or None when signed out. Works while locked.
pub fn active() -> Option<Panel> {
    read().active
}

/// The other panels CraftyCtrl is signed in to, in the order they were added.
pub fn others() -> Vec<Panel> {
    read().others
}

pub fn last_url() -> String {
    read().last_url
}

pub fn last_username() -> String {
    read().last_username
}

// ---------- The keyring ----------

async fn ask(kind: &str, panel: &str, what: Secret) -> Result<Option<Vec<u8>>, ()> {
    #[cfg(test)]
    return super::fake_keyring::ask(kind, panel, what);
    #[cfg(not(test))]
    super::guard::keyring_of(crate::app_id(), kind, Some(("panel", panel)), what).await
}

/// Ok(None): there is none. Err: the keyring didn't answer, so that isn't known.
async fn get_secret(kind: &str, panel: &str) -> Result<Option<String>, ()> {
    Ok(ask(kind, panel, Secret::Get).await?.and_then(|b| String::from_utf8(b).ok()))
}

async fn put_secret(kind: &str, panel: &Panel, value: &str) -> bool {
    ask(kind, &panel.id(), Secret::Put { label: format!("CraftyCtrl: {}", panel.host()), value: value.as_bytes().to_vec() }).await.is_ok()
}

async fn delete_secret(kind: &str, panel: &str) {
    let _ = ask(kind, panel, Secret::Delete).await;
}

fn open(stored: &str) -> Option<String> {
    if crate::data::lock::is_sealed(stored) { crate::data::lock::open(stored) } else { Some(stored.to_string()) }
}

/// The token as it's stored for [panel]: sealed with the lock while it's on.
fn wrap(token: &str) -> Option<String> {
    if crate::data::lock::enabled() { crate::data::lock::seal(token) } else { Some(token.to_string()) }
}

/// The token of [panel]; Ok(None) when there is none, or while it's sealed and CraftyCtrl is locked.
/// Err: the keyring didn't answer.
pub async fn token(panel: &Panel) -> Result<Option<String>, ()> {
    Ok(get_secret("token", &panel.id()).await?.and_then(|s| open(&s)))
}

/// The token for server alerts, which run with the window closed or locked.
pub async fn background_token() -> Option<String> {
    let p = active()?;
    let stored = get_secret("token", &p.id()).await.ok()??;
    if !crate::data::lock::is_sealed(&stored) {
        return Some(stored);
    }
    match open(&stored) {
        Some(t) => Some(t),
        None => get_secret("token-bg", &p.id()).await.ok()?,
    }
}

/// Signs [panel] in with [token]. A panel that was waiting with the others is replaced; when another panel
/// was on screen, it joins the others ([stash]).
pub async fn save(panel: &Panel, token: &str, stash: bool) -> Result<(), String> {
    let _one = SEALING.lock().await;
    let Some(value) = wrap(token) else { return Err(crate::i18n::t("Unlock CraftyCtrl first").into()) };
    let mut s = read();
    let known = s.active.iter().chain(&s.others).any(|p| p.id() == panel.id());
    let mut stashed = None;
    if stash && let Some(a) = s.active.take() && a.id() != panel.id() {
        s.others.retain(|o| o.id() != a.id());
        stashed = Some(a.id());
        s.others.push(a);
    }
    s.others.retain(|o| o.id() != panel.id());
    if !put_secret("token", panel, &value).await {
        return Err(crate::i18n::t("Couldn't save the login in the keyring.").into());
    }
    s.active = Some(panel.clone());
    s.last_url = panel.url.clone();
    s.last_username = panel.username.clone().unwrap_or_default();
    if !write(&s) {
        if !known {
            delete_secret("token", &panel.id()).await;
        }
        return Err(crate::i18n::t("This couldn't be saved. Is this phone's storage full?").into());
    }
    if let Some(a) = stashed {
        delete_secret("token-bg", &a).await;
    }
    Ok(())
}

/// Server alerts need the token while locked: with the lock and alerts both on, they get a keyring-only
/// copy; otherwise it's deleted. Only changes it while the token can be read.
pub async fn sync_background_copy(alerts_on: bool) {
    let Some(p) = active() else { return };
    if crate::data::lock::enabled() && alerts_on {
        if let Ok(Some(t)) = token(&p).await {
            put_secret("token-bg", &p, &t).await;
        }
    } else {
        delete_secret("token-bg", &p.id()).await;
    }
}

/// Makes [panel] the active one; the one that was active joins the others. False: not on disk, or it
/// isn't one of them; nothing changed.
#[must_use]
pub async fn activate(panel: &Panel) -> bool {
    let mut s = read();
    if !s.others.iter().any(|o| o.id() == panel.id()) {
        return false;
    }
    s.others.retain(|o| o.id() != panel.id());
    let before = s.active.take();
    if let Some(a) = &before {
        s.others.push(a.clone());
    }
    s.active = Some(panel.clone());
    s.last_url = panel.url.clone();
    s.last_username = panel.username.clone().unwrap_or_default();
    if !write(&s) {
        return false;
    }
    if let Some(a) = before {
        delete_secret("token-bg", &a.id()).await;
    }
    true
}

/// Forgets one of the other panels (its token is deleted from this phone). False: not on disk, so it stays.
#[must_use]
pub async fn remove_other(panel: &Panel) -> bool {
    let mut s = read();
    s.others.retain(|o| o.id() != panel.id());
    if !copies_gone(&s) || !write(&s) {
        return false;
    }
    delete_secret("token", &panel.id()).await;
    super::refused::forget(&panel.id());
    super::refused::forget(&format!("{}|denied", panel.id()));
    if !uses_address(&panel.url) {
        crate::data::trust::forget_pin(&panel.url);
    }
    forget_copies(&s);
    true
}

/// Before the last panel goes: what was kept of a damaged list may still hold it. False: some of that is still there.
fn copies_gone(s: &Stored) -> bool {
    s.active.is_some() || !s.others.is_empty() || crate::data::kept_copies::delete(&path())
}

/// The last panel is gone: so are the copies of files that couldn't be read.
fn forget_copies(s: &Stored) {
    if s.active.is_none() && s.others.is_empty() {
        for p in [path(), crate::data::snapshots::path()] {
            p.parent().map(crate::intact::forget);
        }
    }
}

pub fn uses_address(url: &str) -> bool {
    let s = read();
    s.active.as_ref().map(|a| a.url == url).unwrap_or(false) || s.others.iter().any(|o| o.url == url)
}

/// Signs out of the active panel: its token goes, the address and user name stay to fill in the form.
/// False: not on disk (a full phone), so still signed in.
#[must_use]
pub async fn sign_out() -> bool {
    let mut s = read();
    let gone = s.active.take();
    if !copies_gone(&s) || !write(&s) {
        return false;
    }
    if let Some(a) = gone {
        delete_secret("token", &a.id()).await;
        delete_secret("token-bg", &a.id()).await;
        super::refused::forget(&a.id());
        super::refused::forget(&format!("{}|denied", a.id()));
    }
    set_live_token(None);
    forget_copies(&s);
    true
}

/// One at a time: sealing the saved tokens, turning the lock on or off, and saving a new one.
pub static SEALING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// After an unlock: a token that is saved without the lock is sealed again (the lock came on while it was being
/// turned off, or the keyring didn't answer when it was turned on).
pub async fn seal_again() -> bool {
    let _one = SEALING.lock().await;
    !crate::data::lock::enabled() || apply_sealing(true).await
}

/// Seals or unseals every saved token to match [seal] (only while the vault is open). False when one
/// of them couldn't be read or written: that one is still as it was, so the lock must not go.
#[must_use]
pub async fn apply_sealing(seal: bool) -> bool {
    let s = read();
    let all = apply_to(&s, seal).await;
    // (Signed out meanwhile: it doesn't come back.)
    let now = read();
    for p in s.active.iter().chain(&s.others).filter(|p| !now.active.iter().chain(&now.others).any(|x| x.id() == p.id())) {
        delete_secret("token", &p.id()).await;
    }
    all
}

async fn apply_to(s: &Stored, seal: bool) -> bool {
    let mut all = true;
    for p in s.active.iter().chain(s.others.iter()) {
        let stored = match get_secret("token", &p.id()).await {
            Ok(Some(s)) => s,
            Ok(None) => continue,
            Err(()) => {
                all = false;
                continue;
            }
        };
        if crate::data::lock::is_sealed(&stored) == seal {
            continue;
        }
        let Some(clear) = open(&stored) else {
            // Sealed by a lock that is gone: nothing opens it any more.
            all &= crate::data::lock::is_open();
            continue;
        };
        let value = if seal { crate::data::lock::seal(&clear) } else { Some(clear) };
        all &= match value {
            Some(v) => put_secret("token", p, &v).await && get_secret("token", &p.id()).await == Ok(Some(v)),
            None => false,
        };
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::fake_keyring::with;

    #[test]
    fn a_damaged_row_is_no_panel() {
        let d = std::env::temp_dir().join(format!("craftyctrl-panels-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("panels.json");
        std::fs::write(&p, r#"{"active":{"url":5,"mode":"API_KEY"},"others":[{"url":"https://panel.example.org","mode":"API_KEY"},7]}"#).unwrap();
        let s = read_from(&p);
        assert!(s.active.is_none());
        assert_eq!(s.others.iter().map(|p| p.url.as_str()).collect::<Vec<_>>(), ["https://panel.example.org"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[tokio::test]
    async fn a_silent_keyring_is_not_signed_out() {
        let p: Panel = serde_json::from_str(r#"{"url":"https://panel.example.org","username":"alice"}"#).unwrap();
        assert_eq!(token(&p).await, Ok(None));
        assert!(put_secret("token", &p, "token-1").await);
        with(|k| (k.silent, k.writes) = (true, 0));
        assert_eq!(token(&p).await, Err(()));
        assert!(!put_secret("token", &p, "token-2").await);
        with(|k| k.silent = false);
        assert_eq!(token(&p).await, Ok(Some("token-1".into())));
        assert_eq!(with(|k| k.writes), 0);
    }

    /// Two panels, the tokens of both saved as they are, and the lock open with a key: sealed again, once, and only then.
    #[tokio::test]
    async fn the_unlock_seals_what_was_left_open() {
        let ps: Vec<Panel> = ["alice", "beth"].iter().map(|u| serde_json::from_str(&format!(r#"{{"url":"https://panel.example.org","username":"{u}"}}"#)).unwrap()).collect();
        for p in &ps {
            assert!(put_secret("token", p, "token-1").await);
        }
        let s = Stored { active: Some(ps[0].clone()), others: vec![ps[1].clone()], ..Default::default() };
        crate::data::lock::set_key(Some([7; 32]));
        assert!(apply_to(&s, true).await);
        for p in &ps {
            let v = get_secret("token", &p.id()).await.unwrap().unwrap();
            assert!(crate::data::lock::is_sealed(&v));
            assert_eq!(token(p).await, Ok(Some("token-1".into())));
        }
        with(|k| k.writes = 0);
        assert!(apply_to(&s, true).await);
        assert_eq!(with(|k| k.writes), 0, "nothing to do when all are sealed");
        crate::data::lock::set_key(None);
        assert!(!apply_to(&s, false).await, "without the key none can be opened, and the lock must stay");
    }
}
