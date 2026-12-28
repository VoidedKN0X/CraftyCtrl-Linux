// SPDX-License-Identifier: GPL-3.0-only
//! CraftyCtrl for Linux phones: manage your Minecraft servers on Crafty Controller 4, on GTK4/libadwaita.

mod plain;
mod api;
mod bg;
mod ntfyctrl;
mod data;
mod haptic;
mod i18n;
// (Shared by the Ctrl apps: not every app uses all of it.)
#[allow(dead_code)]
mod intact;
mod rt;
mod saved;
mod theme;
mod ui;

use adw::prelude::*;
use gtk::{gio, glib};

pub const APP_ID: &str = "com.vknxworks.CraftyCtrl";

/// The app id: a test instance (CRAFTYCTRL_TEST=1) has its own, so it never talks to the user's running
/// CraftyCtrl and keeps its own keyring items.
pub fn app_id() -> &'static str {
    if test_mode() { "com.vknxworks.CraftyCtrl.Test" } else { APP_ID }
}

pub fn test_mode() -> bool {
    if !cfg!(any(test, feature = "testhooks")) {
        return false;
    }
    static T: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *T.get_or_init(|| crate::test_env("CRAFTYCTRL_TEST").map(|v| !v.is_empty() && v != "0").unwrap_or(false))
}


/// Test runs only (the `testhooks` feature, and unit tests): an environment hook. Release builds
/// never read these (and don't contain their names).
#[allow(dead_code)]
pub fn test_env(name: &str) -> Result<String, std::env::VarError> {
    if cfg!(any(test, feature = "testhooks")) { std::env::var(name) } else { Err(std::env::VarError::NotPresent) }
}

/// [test_env] for `var_os`.
#[allow(dead_code)]
pub fn test_env_os(name: &str) -> Option<std::ffi::OsString> {
    if cfg!(any(test, feature = "testhooks")) { std::env::var_os(name) } else { None }
}

/// What the keyring said about the app lock.
pub fn lock_settled(s: data::lock::Settled) {
    use data::lock::Settled;
    match (s, ui::window::Window::current()) {
        (Settled::Nothing, _) => {}
        (Settled::TurnedOn, Some(w)) => {
            if !ui::lock::answered(&w) {
                w.show_lock();
            }
        }
        (Settled::TurnedOn, None) => data::lock::lock(),
        (Settled::Open, Some(w)) => {
            ui::lock::answered(&w);
            // (The lock's file may have turned out to be damaged only now.)
            if data::lock::lost() {
                ui::window::tell_unreadable(w.widget());
            }
        }
        (Settled::Open, None) => {}
    }
}

fn main() -> glib::ExitCode {
    // The main thread owns the main context from here on: a thread that is ready before run() starts would take it otherwise, and the app wouldn't open.
    let context = gtk::glib::MainContext::default();
    let _main = context.acquire();
    data::guard::harden_process();
    let _ = rt::rt();
    // How the lock's file is, before anything is written.
    data::lock::init();
    data::refused::keep_in(gtk::glib::user_data_dir().join("craftyctrl/refused"));
    // "Forgot PIN?" that was cut off is finished before anything shows.
    data::reset::finish();
    // The app lock's state in the keyring and in the app's files are brought in line, off the start
    // path (it asks the keyring). A lock that was taken off by deleting a file comes back on.
    std::thread::spawn(|| {
        let settled = data::lock::reconcile();
        gtk::glib::MainContext::default().invoke(move || {
            data::prefs::repair();
            lock_settled(settled);
        });
    });
    gio::resources_register_include!("craftyctrl.gresource").expect("bundled resources");
    let app = adw::Application::builder().application_id(app_id()).flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE).build();
    app.connect_startup(|app| {
        // The phone locks its screen or goes to sleep: CraftyCtrl locks with it.
        data::guard::on_screen_lock(|| {
            if data::lock::enabled() {
                match ui::window::Window::current() {
                    Some(w) => w.show_lock(),
                    None => data::lock::lock(),
                }
            }
        });
        if let Some(display) = gtk::gdk::Display::default() {
            gtk::IconTheme::for_display(&display).add_resource_path("/com/vknxworks/CraftyCtrl/icons");
        }
        let p = data::prefs::load();
        // Test hooks: CRAFTYCTRL_TEST_FONT=1.25 (or CTRL_FONT_SCALE) scales every text like the phone's text size setting.
        #[cfg(feature = "testhooks")]
        ui::soak::font("CRAFTYCTRL_TEST_FONT");
        theme::init("/com/vknxworks/CraftyCtrl", &p.theme, p.wallpaper_colour, p.reduce_transparency);
        let quit = gio::SimpleAction::new("quit", None);
        let a = app.clone();
        quit.connect_activate(move |_, _| a.quit());
        app.add_action(&quit);
        let show = gio::SimpleAction::new("show", None);
        let a = app.clone();
        show.connect_activate(move |_, _| activate(&a, true));
        app.add_action(&show);
        // The monitor notification's "Turn off" button.
        let off = gio::SimpleAction::new("alerts-off", None);
        off.connect_activate(|_, _| bg::turn_alerts_off());
        app.add_action(&off);
        // NtfyCtrl wakes CraftyCtrl for a push or a due check (see ntfyctrl.rs).
        ntfyctrl::install_action(app, bg::on_wake);
        bg::start(app);
    });
    // --background: started at login for server alerts, without a window.
    app.connect_command_line(|app, cl| {
        let args: Vec<String> = cl.arguments().iter().map(|a| a.to_string_lossy().to_string()).collect();
        let background = args.iter().any(|a| a == "--background");
        activate(app, !background);
        glib::ExitCode::SUCCESS
    });
    let args: Vec<String> = std::env::args().collect();
    app.run_with_args(&args)
}

fn activate(app: &adw::Application, show: bool) {
    if let Some(w) = ui::window::Window::current() {
        if show {
            w.present();
        }
        return;
    }
    if !show {
        // Background only: no window until CraftyCtrl is opened.
        return;
    }
    // (The saved login may go out once more.)
    bg::window_opens();
    let win = ui::window::Window::new(app);
    win.present();
    win.start();
}
