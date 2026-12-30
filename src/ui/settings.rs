// SPDX-License-Identifier: GPL-3.0-only
//! Settings (SettingsScreen.kt, PushSettings.kt), opened from the You page: server alerts, push from
//! Crafty through ntfy, player alerts, appearance, the app lock, live stats, and backing up settings.

use std::rc::Rc;

use adw::prelude::*;

use crate::ui::backup_whole;
use crate::data::backup::{self, SettingsBackup};
use crate::data::prefs::{self, ALERT_MODE_MONITOR, ALERT_MODE_PUSH};
use crate::i18n::{f, plural, t};
use crate::rt;
use crate::ui::ctrl::*;
use crate::ui::widgets::*;
use crate::ui::window::Window;

/// The page anew, where it was scrolled to, if it is the one in front.
fn reopen(win: &Window) {
    rebuild_top(win, NAME, page);
}

const NAME: &str = "settings-page";

/// Builds the page in front again, if it is the one named [name]. In one go: a page that goes and one that comes
/// at the same time could leave the page before it on the screen.
pub fn rebuild_top(win: &Window, name: &'static str, page: fn(&Window) -> adw::NavigationPage) {
    let w = win.clone();
    gtk::glib::idle_add_local_once(move || {
        let mut pages: Vec<adw::NavigationPage> = w.nav().navigation_stack().iter::<adw::NavigationPage>().flatten().collect();
        let Some(old) = pages.pop_if(|p| p.widget_name() == name) else { return };
        let at = scroller(old.upcast_ref()).map(|s| s.vadjustment().value());
        let new = page(&w);
        pages.push(new.clone());
        w.nav().replace(&pages);
        crate::ui::release::removed(&old);
        if let (Some(at), Some(s)) = (at, scroller(new.upcast_ref())) {
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(60), move || {
                let a = s.vadjustment();
                a.set_value(at);
                if a.value() + 1.0 >= at {
                    return;
                }
                // Not laid out yet on a slow phone: there again once the page is long enough.
                let (id, was) = (Rc::new(std::cell::RefCell::new(None::<gtk::glib::SignalHandlerId>)), a.value());
                let id2 = id.clone();
                let h = a.connect_changed(move |a| {
                    let moved = (a.value() - was).abs() > 1.0;
                    if !moved && a.upper() - a.page_size() + 1.0 < at {
                        return;
                    }
                    if let Some(h) = id2.take() {
                        a.disconnect(h);
                    }
                    if !moved {
                        let a = a.clone();
                        gtk::glib::idle_add_local_once(move || a.set_value(at));
                    }
                });
                id.replace(Some(h));
            });
        }
    });
}

fn scroller(w: &gtk::Widget) -> Option<gtk::ScrolledWindow> {
    if let Some(s) = w.downcast_ref::<gtk::ScrolledWindow>() {
        return Some(s.clone());
    }
    let mut c = w.first_child();
    while let Some(x) = c {
        if let Some(s) = scroller(&x) {
            return Some(s);
        }
        c = x.next_sibling();
    }
    None
}

fn seconds_label(s: u32) -> String {
    if s >= 60 { plural((s / 60) as i64, "{n} minute", "{n} minutes", &[]) } else { plural(s as i64, "{n} second", "{n} seconds", &[]) }
}

fn set_alerts(win: &Window, on: bool) {
    prefs::update(|p| p.alerts_enabled = on);
    if !on {
        crate::data::snapshots::reset();
    }
    let w = win.clone();
    rt::spawn_local(async move {
        rt::run(crate::data::session::sync_background_copy(on)).await;
        crate::bg::sync();
        if on {
            crate::bg::check_now(None);
        }
        reopen(&w);
    });
}

pub fn page(win: &Window) -> adw::NavigationPage {
    let p = prefs::load();
    let col = column();

    // ---- Notifications
    let g = group(Some(t("Notifications")), None);
    let w = win.clone();
    g.add(&switch_row(t("Server alerts"), Some(if p.push_only() { t("Get notified when a server stops or crashes, and when players join or leave the servers you pick below. Push only: Crafty's webhooks wake CraftyCtrl through ntfy, with a check every 15 minutes as a fallback and no ongoing notification") } else { t("Get notified when a server stops or crashes, and when players join or leave the servers you pick below, even with the app closed. Shows a quiet ongoing notification while on") }), Some("preferences-system-notifications-symbolic"), p.alerts_enabled, move |on| set_alerts(&w, on)));
    if p.push_enabled {
        let w = win.clone();
        g.add(&choice_row(t("Alerts run as"), vec![(ALERT_MODE_MONITOR.to_string(), t("Foreground monitor").to_string()), (ALERT_MODE_PUSH.to_string(), t("Push only").to_string())], Some(p.alert_mode.clone()), Some("crafty-tune-symbolic"), move |m| {
            prefs::update(|x| x.alert_mode = m.clone());
            crate::bg::sync();
            reopen(&w);
        }));
    }
    if !p.push_only() {
        g.add(&choice_row(t("Check every"), prefs::INTERVAL_CHOICES.iter().map(|s| (*s, seconds_label(*s))).collect(), Some(p.alert_interval_seconds), Some("preferences-system-time-symbolic"), |s| {
            prefs::update(|x| x.alert_interval_seconds = s);
        }));
        g.add(&switch_row(t("Keep checking while the screen is off"), Some(t("Without this, the phone may suspend while the screen is off and checks pause, so alerts can arrive late. Uses more battery")), Some("gnome-power-manager-symbolic"), p.alert_keep_awake, |on| {
            prefs::update(|x| x.alert_keep_awake = on);
            crate::bg::sync();
        }));
    }
    if p.push_enabled {
        let footer = t("Foreground monitor checks your servers every few seconds to minutes, as set below, and shows a quiet ongoing notification; pushes from Crafty start an extra check straight away. Push only runs nothing in the background: each push from Crafty starts a check at once, and a check every 15 minutes catches anything a push missed (player joins and leaves can take up to 15 minutes this way).");
        g.add(&label(footer, &["dim-label", "caption"]));
    }
    col.append(&g);

    // ---- Run in the background (the window closed: alerts, push, NtfyCtrl's wake-ups)
    let g = group(None, Some(t("Off: CraftyCtrl stops when you close it and doesn't start when you log in, so server alerts only come while it's open.")));
    let w = win.clone();
    g.add(&switch_row(t("Run in the background"), Some(t("Keeps CraftyCtrl running after you close it, and starts it when you log in")), Some("preferences-system-time-symbolic"), p.run_in_background, move |on| {
        prefs::update(|x| x.run_in_background = on);
        crate::bg::sync();
        reopen(&w);
    }));
    col.append(&g);

    // ---- Push from Crafty
    col.append(&push_group(win, &p));

    // ---- Player alerts
    col.append(&player_alerts(win, p.alerts_enabled));

    // ---- Appearance
    let g = group(Some(t("Appearance")), None);
    let w = win.clone();
    g.add(&choice_row(t("Theme"), crate::theme::CHOICES.iter().map(|(k, n)| (k.to_string(), t(n).to_string())).collect(), Some(p.theme.clone()), Some("preferences-desktop-appearance-symbolic"), move |c| {
        prefs::update(|x| x.theme = c.clone());
        crate::theme::apply(&c);
        let _ = &w;
    }));
    g.add(&switch_row(t("Colour from wallpaper"), Some(t("Use your wallpaper's colour as the accent instead of this app's own")), Some("preferences-color-symbolic"), p.wallpaper_colour, |on| {
        let p = prefs::update(|x| x.wallpaper_colour = on);
        crate::theme::set_options(p.wallpaper_colour, p.reduce_transparency);
    }));
    g.add(&switch_row(t("Reduce transparency"), Some(t("Solid panels instead of glass, nothing blurred")), Some("view-reveal-symbolic"), p.reduce_transparency, |on| {
        let p = prefs::update(|x| x.reduce_transparency = on);
        crate::theme::set_options(p.wallpaper_colour, p.reduce_transparency);
    }));
    col.append(&g);

    // ---- Privacy and security
    let mut footer = t("CraftyCtrl has no analytics or tracking. It only talks to your own Crafty panel, plus Mojang's player lookup and Crafty's server version list when you use those. With push through ntfy on, it also connects to the ntfy server you chose.").to_string();
    if crate::data::lock::enabled() && p.alerts_enabled {
        footer.push(' ');
        footer.push_str(t("Server alerts are on, so they keep their own copy of your Crafty login in the keyring, to keep working while CraftyCtrl is locked. Turn off server alerts to keep it sealed with your PIN only."));
    }
    let g = group(Some(t("Privacy and security")), Some(&footer));
    let w = win.clone();
    g.add(&switch_row(t("App lock"), Some(t("Ask for an app PIN (and optionally your fingerprint) when opening CraftyCtrl. While locked, your Crafty login stays encrypted with the PIN.")), Some("system-lock-screen-symbolic"), crate::data::lock::enabled(), move |on| {
        let below = w.nav().visible_page();
        if on { crate::ui::lock::enable(&w) } else { crate::ui::lock::disable(&w) }
        // Drawn again when the PIN page has gone and this page is back in sight (done or cancelled).
        if let Some(pin) = w.nav().visible_page().filter(|p| Some(p) != below.as_ref()) {
            let w = w.clone();
            pin.connect_hidden(move |_| {
                if w.nav().visible_page() == below {
                    reopen(&w);
                }
            });
        }
    }));
    if crate::data::lock::enabled() {
        let w = win.clone();
        g.add(&nav_row(t("Change app PIN"), Some(&f("At least {n} digits, separate from your phone's PIN", &[("n", &crate::data::lock::PIN_MIN)])), Some("dialog-password-symbolic"), move || crate::ui::lock::change(&w)));
        let fp = switch_row(t("Unlock with fingerprint"), Some(t("Checked by the phone's fingerprint reader. The PIN is still needed after a restart and every 72 hours.")), Some("auth-fingerprint-symbolic"), p.app_lock_fingerprint, {
            let w = win.clone();
            // (Left without the PIN: the row is right again when this page shows, below.)
            move |on| {
                if on == prefs::load().app_lock_fingerprint {
                    return;
                }
                if !on {
                    rt::spawn_local(async { rt::run(crate::data::lock::disable_fingerprint()).await });
                    return;
                }
                let (w2, stays) = (w.clone(), crate::ui::lock::page_stays(&w));
                crate::ui::lock::before_fingerprint(&w, std::rc::Rc::new(move |at| {
                    if crate::data::lock::locks() != at {
                        return;
                    }
                    let (w, stays) = (w2.clone(), stays.clone());
                    w.toast(t("Touch the fingerprint sensor"));
                    rt::spawn_local(async move {
                        let ok = crate::ui::lock::turn_on_fingerprint(&w, at, stays).await;
                        if crate::data::lock::locks() != at {
                            return;
                        }
                        if !ok {
                            w.toast(t("Couldn't set up fingerprint unlock"));
                        }
                        reopen(&w);
                    });
                }));
            }
        });
        {
            let (fp2, on) = (fp.clone(), p.app_lock_fingerprint);
            rt::spawn_local(async move {
                if !crate::data::fprint::available().await && !on {
                    fp2.set_sensitive(false);
                    fp2.set_subtitle(t("Set up a fingerprint on this phone first"));
                }
            });
        }
        fp.connect_map(|r| r.set_active(prefs::load().app_lock_fingerprint));
        g.add(&fp);
        let labels = [t("As soon as you leave the app"), t("After 1 minute away"), t("After 5 minutes away"), t("After 15 minutes away"), t("After 1 hour away"), t("Only when the app restarts")];
        g.add(&choice_row(t("Lock again"), prefs::LOCK_TIMEOUTS.iter().zip(labels).map(|(v, l)| (*v, l.to_string())).collect(), Some(p.lock_timeout), Some("preferences-system-time-symbolic"), |v| {
            prefs::update(|x| x.lock_timeout = v);
        }));
        g.add(&label(t("Picking a file or opening a link from CraftyCtrl doesn't count as leaving, unless you stay away for more than 5 minutes."), &["dim-label", "caption"]));
    }
    col.append(&g);

    // ---- Live stats
    let g = group(Some(t("Live stats")), Some(t("Only while the app is open. Crafty itself recalculates server stats on its own timer (\"status_update_frequency_seconds\" in Crafty's config.json), so numbers can't change faster than that.")));
    g.add(&choice_row(t("Refresh open screens every"), prefs::LIVE_CHOICES.iter().map(|s| (*s, seconds_label(*s))).collect(), Some(p.live_refresh_seconds), Some("view-refresh-symbolic"), |s| {
        prefs::update(|x| x.live_refresh_seconds = s);
    }));
    col.append(&g);

    // ---- Back up and restore
    col.append(&backup_group(win));
    let page = sub_page(t("Settings"), None, &scrolled(&col)).0;
    page.set_widget_name(NAME);
    page
}

fn push_group(win: &Window, p: &prefs::Prefs) -> adw::PreferencesGroup {
    let g = group(Some(t("Push from Crafty")), Some(t("Crafty's webhooks report starts, stops, kills and crashes the moment they happen. Each push makes CraftyCtrl check your servers straight away, and CraftyCtrl always checks with Crafty before it notifies, so a push that never arrives or a message it can't read doesn't cause wrong alerts. Crafty has no webhook for players, so joins and leaves come from those checks.")));
    let w = win.clone();
    g.add(&switch_row(t("Receive Crafty webhooks"), Some(t("Through your own ntfy server: CraftyCtrl subscribes to a secret topic there")), Some("network-transmit-receive-symbolic"), p.push_enabled, move |on| {
        prefs::update(|x| {
            x.push_enabled = on;
            if on && x.ntfy_topic.is_empty() {
                x.ntfy_topic = crate::bg::new_topic();
            }
            if !on && x.alert_mode == ALERT_MODE_PUSH {
                x.alert_mode = ALERT_MODE_MONITOR.into();
            }
        });
        crate::bg::sync();
        reopen(&w);
    }));
    if !p.push_enabled {
        return g;
    }
    let server = adw::EntryRow::builder().title(t("ntfy server")).text(&p.ntfy_server).show_apply_button(true).build();
    crate::ui::hint::fits(&server);
    server.set_input_purpose(gtk::InputPurpose::Url);
    {
        let w = win.clone();
        server.connect_apply(move |e| {
            let mut v = e.text().trim().trim_end_matches('/').to_string();
            if !v.is_empty() && !v.starts_with("http://") && !v.starts_with("https://") {
                v = format!("https://{v}");
            }
            prefs::update(|x| x.ntfy_server = v.clone());
            crate::bg::sync();
            reopen(&w);
        });
    }
    g.add(&server);
    let Some(addr) = crate::bg::push_address() else {
        g.add(&label(t("Enter your ntfy server (or https://ntfy.sh) to get a push address."), &["dim-label", "caption"]));
        return g;
    };
    let status = match crate::bg::push_status() {
        crate::bg::PushStatus::Connected => None,
        crate::bg::PushStatus::Failed(r) => Some(f("Can't reach the ntfy server ({reason}). CraftyCtrl keeps trying; the background checks keep running.", &[("reason", &r)])),
        _ if !p.alerts_enabled => Some(t("Turn on Server alerts above: push only wakes the alert checks.").to_string()),
        _ => Some(t("Connecting to ntfy…").to_string()),
    };
    if let Some(s) = status {
        g.add(&label(&s, &["dim-label", "caption"]));
    }
    let a2 = addr.clone();
    let w = win.clone();
    let r = action_row(t("Push address"), Some(&addr), Some("edit-copy-symbolic"), move || {
        copy(&a2);
        w.toast(t("Copied"));
    });
    g.add(&r);
    g.add(&label(t("Treat this address like a password: anyone who has it can send pushes to CraftyCtrl. Pushes only make it check your servers, so a stranger can't make it show false alerts."), &["dim-label", "caption"]));
    let b = vbox(8);
    b.set_margin_top(10);
    b.append(&label(t("Set up Crafty"), &["heading"]));
    b.append(&label(t("Adds a webhook named CraftyCtrl to every server, pointing at this push address, for server start, stop, kill and crash. Running it again updates those webhooks instead of adding more. Needs an account that may change the servers' webhooks (Crafty 4.4 or newer)."), &["dim-label", "caption"]));
    let result = label("", &["dim-label", "caption"]);
    result.set_visible(false);
    let setup = gtk::Button::with_label(t("Set up webhooks on all servers"));
    setup.add_css_class("suggested-action");
    {
        let (w, a2, res) = (win.clone(), addr.clone(), result.clone());
        setup.connect_clicked(move |btn| {
            btn.set_sensitive(false);
            let (api, a3, res, btn) = (w.api(), a2.clone(), res.clone(), btn.clone());
            rt::spawn_local(async move {
                let r = rt::run(crate::bg::set_up_webhooks(api, a3)).await;
                res.set_label(&match r {
                    Ok((_, 0, _)) => t("No servers on this panel yet.").to_string(),
                    Ok((d, n, _)) if d == n => f("Webhooks set up on {count} servers.", &[("count", &d)]),
                    Ok((d, n, e)) => f("Webhooks set up on {done} of {total} servers. {error}", &[("done", &d), ("total", &n), ("error", &e.unwrap_or_default())]),
                    Err(e) => f("Couldn't set up the webhooks: {error}", &[("error", &e.message)]),
                });
                res.set_visible(true);
                btn.set_sensitive(true);
            });
        });
    }
    b.append(&setup);
    b.append(&result);
    b.append(&label(t("Or set it up in Crafty yourself"), &["heading"]));
    b.append(&label(t("On each server in Crafty, open the Webhooks tab and add a new webhook with these values. Crafty sends webhooks in Discord's format; CraftyCtrl only needs the line in the message."), &["dim-label", "caption"]));
    let manual = f("Provider:  Discord\nName:      {name}\nURL:       {url}\nEvents:    Server Start, Server Stop, Server Crash, Server Killed\nMessage:   {message}\nEnabled:   on", &[("name", &crate::bg::WEBHOOK_NAME), ("url", &addr), ("message", &crate::bg::BODY_TEMPLATE)]);
    let m = label(&manual, &["code"]);
    m.set_selectable(true);
    m.set_wrap_mode(gtk::pango::WrapMode::Char);
    b.append(&m);
    let w = win.clone();
    let cp = button(t("Copy message"), Some("edit-copy-symbolic"), move |_| {
        copy(crate::bg::BODY_TEMPLATE);
        w.toast(t("Copied"));
    });
    cp.set_halign(gtk::Align::Start);
    b.append(&cp);
    g.add(&b);
    g
}

fn player_alerts(win: &Window, alerts_on: bool) -> adw::PreferencesGroup {
    let g = group(Some(t("Player alerts")), Some(if alerts_on { t("Shows the player and server name. Players are noticed by the next check: with the foreground monitor that's within seconds to minutes, push only checks every 15 minutes and after each push.") } else { t("Turn on Server alerts above to get player alerts.") }));
    let holder = vbox(0);
    holder.append(&spinner());
    g.add(&holder);
    let api = win.api();
    rt::spawn_local(async move {
        let r = rt::run(async move { api.servers().await }).await;
        clear(&holder);
        match r {
            Err(e) => holder.append(&label(&e.message, &["dim-label", "caption"])),
            Ok(list) if list.is_empty() => holder.append(&label(t("No servers on this panel yet."), &["dim-label", "caption"])),
            Ok(list) => {
                let lb = gtk::ListBox::new();
                lb.add_css_class("boxed-list");
                lb.set_selection_mode(gtk::SelectionMode::None);
                let sel = prefs::load().player_alert_servers;
                for s in list {
                    let id = s.id.clone();
                    let r = switch_row(&s.name, Some(t("Notify when players join or leave")), Some("system-users-symbolic"), sel.contains(&s.id), move |on| {
                        prefs::update(|x| {
                            x.player_alert_servers.retain(|i| *i != id);
                            if on {
                                x.player_alert_servers.push(id.clone());
                            }
                        });
                    });
                    r.set_sensitive(alerts_on);
                    lb.append(&r);
                }
                holder.append(&lb);
            }
        }
    });
    g
}

/// What the file is made of, each with what is said when some of it couldn't be read.
fn made_of() -> [(std::path::PathBuf, &'static str); 1] {
    [(crate::data::prefs::path(), t("Settings: some are back to what they were at the start. Check them."))]
}

/// False, with the reason shown, while something of it can't be opened.
fn can(win: &Window, title: &str) -> bool {
    backup_whole::can(win.widget(), title, &made_of(), false)
}

fn backup_group(win: &Window) -> adw::PreferencesGroup {
    let g = group(Some(t("Back up and restore")), Some(t("The file holds CraftyCtrl's settings only: no login, API key, panel address, PIN or push address. Reading a file never turns off the app lock or a \"hide\" switch, and never changes alerts, certificates or plain HTTP.")));
    let w = win.clone();
    g.add(&nav_row(t("Save settings to a file"), Some(t("Refresh and alert timing, player alerts and the hide switches")), Some("document-save-symbolic"), move || {
        if !can(&w, t("No file was written")) {
            return;
        }
        let w2 = w.clone();
        crate::ui::ctx::save_as(&w, "craftyctrl-settings.json", move |path| {
            let text = SettingsBackup::current().to_json();
            if !can(&w2, t("No file was written")) {
                return;
            }
            let ok = crate::data::save_as::write(&path, text.as_bytes()).is_ok();
            if ok && backup_whole::said_missing(w2.widget(), &made_of()) {
                return;
            }
            w2.toast(if ok { t("Settings saved to the file") } else { t("Couldn't write the settings file") });
        });
    }));
    let w = win.clone();
    g.add(&nav_row(t("Read settings from a file"), Some(t("Shows what would change and asks before replacing anything")), Some("document-open-symbolic"), move || {
        if !can(&w, t("Nothing was restored")) {
            return;
        }
        let w2 = w.clone();
        crate::ui::ctx::open_file(&w, move |path| {
            let text = std::fs::metadata(&path).ok().filter(|m| m.len() as usize <= backup::MAX_BYTES).and_then(|_| std::fs::read_to_string(&path).ok());
            let Some(incoming) = text.as_deref().and_then(SettingsBackup::parse) else {
                w2.toast(t("That isn't a CraftyCtrl settings file"));
                return;
            };
            let changes = incoming.changes_from(&SettingsBackup::current());
            if changes.is_empty() {
                w2.toast(t("Your settings are already the same as in that file"));
                return;
            }
            let mut body = t("Reading this file changes:").to_string();
            for c in changes {
                let line = match c.key {
                    backup::K_LIVE => f("Refresh open screens: every {from} s becomes every {to} s", &[("from", &c.from), ("to", &c.to)]),
                    backup::K_INTERVAL => f("Alert check: every {from} s becomes every {to} s", &[("from", &c.from), ("to", &c.to)]),
                    backup::K_SCREENSHOTS => t("Hide in screenshots is switched on").into(),
                    backup::K_RECENTS => t("Hide in recent apps is switched on").into(),
                    _ => f("Player alerts: {from} servers becomes {to} servers", &[("from", &c.from), ("to", &c.to)]),
                };
                body.push_str(&format!("\n• {line}"));
            }
            let w3 = w2.clone();
            let inc = Rc::new(incoming);
            confirm(w2.widget(), t("Replace these settings?"), &body, t("Replace"), false, move || {
                inc.apply();
                w3.toast(t("Settings replaced"));
                reopen(&w3);
            });
        });
    }));
    g
}

/// Theme names picked at run time from theme::CHOICES, listed here so scripts/i18n.py finds them.
#[allow(dead_code)]
fn i18n_keys() -> [&'static str; 4] {
    [t("System"), t("Light"), t("Dark"), t("Black")]
}
