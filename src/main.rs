// SPDX-License-Identifier: GPL-3.0-only
//! CraftyCtrl for Linux phones: manage your Minecraft servers on Crafty Controller 4, on GTK4/libadwaita.

mod api;
mod bg;
mod ntfyctrl;
mod data;
mod i18n;
mod rt;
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
    static T: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *T.get_or_init(|| std::env::var("CRAFTYCTRL_TEST").map(|v| !v.is_empty() && v != "0").unwrap_or(false))
}

fn main() -> glib::ExitCode {
    let _ = rt::rt();
    gio::resources_register_include!("craftyctrl.gresource").expect("bundled resources");
    let app = adw::Application::builder().application_id(app_id()).flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE).build();
    app.connect_startup(|app| {
        if let Some(display) = gtk::gdk::Display::default() {
            gtk::IconTheme::for_display(&display).add_resource_path("/com/vknxworks/CraftyCtrl/icons");
        }
        let p = data::prefs::load();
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
    let win = ui::window::Window::new(app);
    win.present();
    win.start();
}
