// SPDX-License-Identifier: GPL-3.0-only
//! The app's settings (AppSettings.kt, ThemePrefs, PulseAccent, Push): a JSON file in ~/.config/craftyctrl.

use serde::{Deserialize, Serialize};

use crate::data::lock;
use crate::intact::{self, State};

/// Lock again after this many seconds away; -1 only when the app restarts.
pub const LOCK_TIMEOUTS: [i64; 6] = [0, 60, 300, 900, 3600, -1];
/// "Refresh open screens every" (seconds).
pub const LIVE_CHOICES: [u32; 4] = [1, 2, 5, 10];
/// "Check every" for the alerts monitor (seconds).
pub const INTERVAL_CHOICES: [u32; 4] = [15, 30, 60, 300];
pub const ALERT_MODE_MONITOR: &str = "monitor";
pub const ALERT_MODE_PUSH: &str = "push";

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// "system", "light", "dark" or "black".
    pub theme: String,
    /// "Colour from wallpaper" (on by default since Ctrl Island): the tones come from the phone's accent
    /// colour instead of CraftyCtrl's mint. A new key, so the old switch (off by default before) doesn't
    /// carry over.
    pub wallpaper_colour: bool,
    /// Solid tab bar instead of glass.
    pub reduce_transparency: bool,
    // App lock
    /// Whether the lock is on is in lock.json since 1.0.24 (lockstate.rs). Written here as well, for an
    /// older version that may be installed again. None: these settings don't say.
    pub app_lock: Option<bool>,
    pub app_lock_fingerprint: bool,
    /// The fingers that were enrolled then (fprint.rs). None: turned on by a version that didn't look.
    pub app_lock_fingers: Option<String>,
    pub lock_timeout: i64,
    /// Kept for settings files from Android; Phosh can't hide windows from screenshots or the app switcher.
    pub hide_screenshots: bool,
    pub hide_recents: bool,
    // Live stats
    pub live_refresh_seconds: u32,
    // Alerts
    pub alerts_enabled: bool,
    /// "Run in the background": CraftyCtrl keeps running after its window closes and starts at login
    /// for server alerts (and NtfyCtrl may wake it). Off: alerts only while it's open.
    pub run_in_background: bool,
    pub alert_interval_seconds: u32,
    /// Keep the phone from suspending while the alerts monitor runs.
    pub alert_keep_awake: bool,
    pub push_enabled: bool,
    pub alert_mode: String,
    /// Servers (by Crafty id) whose player joins and leaves are notified.
    pub player_alert_servers: Vec<String>,
    /// The ntfy server CraftyCtrl subscribes to for push (e.g. https://ntfy.sh).
    pub ntfy_server: String,
    /// The secret topic of CraftyCtrl's push address.
    pub ntfy_topic: String,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            wallpaper_colour: true,
            reduce_transparency: false,
            app_lock: None,
            app_lock_fingerprint: false,
            app_lock_fingers: None,
            lock_timeout: 0,
            hide_screenshots: false,
            hide_recents: false,
            live_refresh_seconds: 2,
            alerts_enabled: false,
            run_in_background: true,
            alert_interval_seconds: 30,
            alert_keep_awake: false,
            push_enabled: false,
            alert_mode: ALERT_MODE_MONITOR.into(),
            player_alert_servers: vec![],
            ntfy_server: String::new(),
            ntfy_topic: String::new(),
        }
    }
}

impl Prefs {
    /// Alerts run without the monitor: push only, with a check every 15 minutes as the fallback.
    pub fn push_only(&self) -> bool {
        self.push_enabled && self.alert_mode == ALERT_MODE_PUSH
    }
}

pub fn path() -> std::path::PathBuf {
    gtk::glib::user_config_dir().join("craftyctrl").join("settings.json")
}

pub fn load() -> Prefs {
    let mut p: Prefs = intact::load(&path());
    if !LOCK_TIMEOUTS.contains(&p.lock_timeout) {
        p.lock_timeout = 0;
    }
    if !LIVE_CHOICES.contains(&p.live_refresh_seconds) {
        p.live_refresh_seconds = 2;
    }
    if !INTERVAL_CHOICES.contains(&p.alert_interval_seconds) {
        p.alert_interval_seconds = 30;
    }
    if p.alert_mode != ALERT_MODE_PUSH {
        p.alert_mode = ALERT_MODE_MONITOR.into();
    }
    p
}

/// The app lock's switch as versions before 1.0.24 kept it here, and how the settings were found.
pub fn lock_switch() -> (bool, State) {
    let (p, state) = intact::load_checked::<Prefs>(&path());
    match p.app_lock {
        Some(on) => (on, state),
        None => (false, if state.suspect() { state } else { State::Missing }),
    }
}

/// Settings that could only partly be read are written again (the file as it was is kept, intact.rs).
pub fn repair() {
    if lock_switch().1 == State::Damaged {
        update(|_| {});
    }
}

pub fn save(p: &Prefs) {
    // While it isn't known whether the lock is on, the switch can't be written either.
    if lock::asking() {
        return;
    }
    let p = &Prefs { app_lock: Some(lock::enabled()), ..p.clone() };
    // (Not written: that is said, saved.rs.)
    crate::saved::tell(crate::data::write_json(&path(), p).then_some(()).ok_or(()));
    set_autostart(p.alerts_enabled && p.run_in_background && !crate::ntfyctrl::in_use());
}

pub fn update(f: impl FnOnce(&mut Prefs)) -> Prefs {
    // One change at a time: two threads would each save what the other hadn't changed yet.
    static CHANGING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = CHANGING.lock();
    let mut p = load();
    f(&mut p);
    save(&p);
    p
}

/// Runs CraftyCtrl at login with --background while server alerts are on.
pub fn set_autostart(on: bool) {
    let dir = gtk::glib::user_config_dir().join("autostart");
    let file = dir.join("com.vknxworks.CraftyCtrl.Background.desktop");
    if !on {
        let _ = std::fs::remove_file(file);
        return;
    }
    let exe = installed_exe("craftyctrl");
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(
        file,
        format!("[Desktop Entry]\nType=Application\nName=CraftyCtrl (server alerts)\nComment=Watches your Crafty servers and tells you when one stops or crashes\nExec={exe} --background\nIcon=com.vknxworks.CraftyCtrl\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n"),
    );
}

/// The path to start this app by (autostart entry): the running binary's, without the " (deleted)"
/// Linux adds to /proc/self/exe while an update replaces the file; if that file is gone, the
/// installed one in ~/.local/bin, or just the program's name.
fn installed_exe(name: &str) -> String {
    let exe = std::env::current_exe().ok().map(|p| p.display().to_string()).unwrap_or_default();
    let exe = exe.trim_end_matches(" (deleted)").to_string();
    let local = gtk::glib::home_dir().join(".local/bin").join(name);
    if !exe.is_empty() && std::path::Path::new(&exe).is_file() {
        exe
    } else if local.is_file() {
        local.display().to_string()
    } else {
        name.to_string()
    }
}
