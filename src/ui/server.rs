// SPDX-License-Identifier: GPL-3.0-only
//! One server's page (ServerDetailScreen.kt): Overview, Console, Stats, Files, Backups and Schedules on the
//! floating tab bar, with the menu for the management pages, updating the server software, cloning and
//! deleting. Live stats and the console come over Crafty's WebSocket while the page is on screen.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, glib};

use crate::api::models::*;
use crate::api::socket::SocketEvent;
use crate::i18n::{f, plural, t};
use crate::rt;
use crate::ui::ctrl::*;
use crate::ui::ctx::Ctx;
use crate::ui::home::{players_text, uptime_short};
use crate::ui::live::Live;
use crate::ui::manage::ManagePage;
use crate::ui::widgets::*;
use crate::ui::window::Window;

// ---------------------------------------------------------------- power actions

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Power {
    Start,
    Restart,
    Stop,
    Kill,
}

impl Power {
    fn api(&self) -> &'static str {
        match self {
            Power::Start => "start_server",
            Power::Restart => "restart_server",
            Power::Stop => "stop_server",
            Power::Kill => "kill_server",
        }
    }
    fn label(&self) -> &'static str {
        match self {
            Power::Start => t("Start"),
            Power::Restart => t("Restart"),
            Power::Stop => t("Stop"),
            Power::Kill => t("Kill"),
        }
    }
    fn confirm(&self) -> Option<&'static str> {
        match self {
            Power::Start => None,
            Power::Restart => Some(t("Players will be disconnected while the server restarts.")),
            Power::Stop => Some(t("Sends the server's stop command. Players will be disconnected.")),
            Power::Kill => Some(t("Force-kills the process without saving. Use only if the server is stuck.")),
        }
    }
    fn icon(&self) -> &'static str {
        match self {
            Power::Start => "media-playback-start-symbolic",
            Power::Restart => "system-reboot-symbolic",
            Power::Stop => "media-playback-stop-symbolic",
            Power::Kill => "process-stop-symbolic",
        }
    }
}

// ---------------------------------------------------------------- warned restarts and stops

/// A delayed restart or stop with chat warnings counting down to it. It runs outside the page, so leaving
/// the page doesn't cancel it.
#[derive(Clone)]
pub struct Countdown {
    pub action: Power,
    pub ends_at: i64,
    cancelled: Rc<Cell<bool>>,
}

thread_local! {
    static COUNTDOWNS: RefCell<HashMap<String, Countdown>> = RefCell::new(HashMap::new());
}

fn now_ms() -> i64 {
    glib::real_time() / 1000
}

fn human(s: i64) -> String {
    if s >= 60 && s % 60 == 0 {
        plural(s / 60, "{n} minute", "{n} minutes", &[])
    } else if s > 60 {
        f("{m} min {s} s", &[("m", &(s / 60)), ("s", &(s % 60))])
    } else {
        plural(s, "{n} second", "{n} seconds", &[])
    }
}

fn countdown_for(id: &str) -> Option<Countdown> {
    COUNTDOWNS.with(|c| c.borrow().get(id).cloned())
}

fn start_countdown(ctx: &Rc<Ctx>, action: Power, seconds: i64, note: Option<String>) {
    cancel_countdown(ctx, false);
    let restart = action == Power::Restart;
    let ends_at = now_ms() + seconds * 1000;
    let cancelled = Rc::new(Cell::new(false));
    COUNTDOWNS.with(|c| c.borrow_mut().insert(ctx.id.clone(), Countdown { action, ends_at, cancelled: cancelled.clone() }));
    let (api, id, win) = (ctx.api.clone(), ctx.id.clone(), ctx.win.clone());
    let say = {
        let (api, id) = (api.clone(), id.clone());
        move |text: String| {
            let (api, id) = (api.clone(), id.clone());
            async move {
                let _ = rt::run(async move { api.send_command(&id, &format!("say {text}")).await }).await;
            }
        }
    };
    let c2 = ctx.clone();
    rt::spawn_local(async move {
        let msg = |n: i64| if restart { f("Server restarting in {time}.", &[("time", &human(n))]) } else { f("Server shutting down in {time}.", &[("time", &human(n))]) };
        let extra = note.filter(|n| !n.trim().is_empty()).map(|n| format!(" {n}")).unwrap_or_default();
        say(format!("{}{extra}", msg(seconds))).await;
        for m in [1800, 900, 600, 300, 120, 60, 30, 10, 5, 4, 3, 2, 1].into_iter().filter(|m| *m < seconds) {
            let wait = (ends_at - m * 1000) - now_ms();
            if wait > 0 {
                glib::timeout_future(std::time::Duration::from_millis(wait as u64)).await;
            }
            if cancelled.get() {
                return;
            }
            say(msg(m)).await;
        }
        let wait = ends_at - now_ms();
        if wait > 0 {
            glib::timeout_future(std::time::Duration::from_millis(wait as u64)).await;
        }
        if cancelled.get() {
            return;
        }
        let id2 = id.clone();
        let r = rt::run(async move { api.action(&id2, action.api(), None).await }).await;
        COUNTDOWNS.with(|c| c.borrow_mut().remove(&id));
        c2.changed("countdown");
        if let Err(e) = r {
            win.toast(&e.message);
        }
    });
    ctx.toast(&f("Players warned: {action} in {time}", &[("action", &action.label().to_lowercase()), ("time", &human(seconds))]));
    ctx.changed("countdown");
}

fn cancel_countdown(ctx: &Rc<Ctx>, announce: bool) {
    let Some(c) = COUNTDOWNS.with(|m| m.borrow_mut().remove(&ctx.id)) else { return };
    c.cancelled.set(true);
    if announce {
        let text = if c.action == Power::Restart { t("The restart was cancelled.") } else { t("The shutdown was cancelled.") };
        let (api, id) = (ctx.api.clone(), ctx.id.clone());
        rt::spawn_local(async move {
            let _ = rt::run(async move { api.send_command(&id, &format!("say {text}")).await }).await;
        });
        ctx.toast(t("Cancelled"));
    }
    ctx.changed("countdown");
}

// ---------------------------------------------------------------- the page

struct Page {
    ctx: Rc<Ctx>,
    live: Rc<Live>,
    pending: Cell<Option<Power>>,
    console: RefCell<Vec<String>>,
    pending_lines: RefCell<Vec<String>>,
    flush_posted: Cell<bool>,
    console_live: Cell<bool>,
    console_wanted: Cell<bool>,
    console_error: RefCell<Option<String>>,
    recent: RefCell<Vec<String>>,
    sending: Cell<bool>,
    stats_live: Cell<bool>,
    last_socket_stats: Cell<i64>,
    last_rest_stats: Cell<i64>,
    backup_in_flight: RefCell<Option<String>>,
    managing: Cell<bool>,
}

const DEFAULT_BACKUP: &str = "__default__";
const MAX_CONSOLE: usize = 1000;

impl Page {
    fn refresh_stats(self: &Rc<Self>, force: bool) {
        let now = now_ms();
        if !force && self.stats_live.get() && now - self.last_socket_stats.get() < 20_000 && now - self.last_rest_stats.get() < 15_000 {
            return;
        }
        self.last_rest_stats.set(now);
        self.ctx.refresh_stats();
    }

    fn refresh_logs(self: &Rc<Self>) {
        let me = self.clone();
        rt::spawn_local(async move {
            let (api, id) = (me.ctx.api.clone(), me.ctx.id.clone());
            match rt::run(async move { api.logs(&id).await }).await {
                Ok(lines) => {
                    let n = lines.len();
                    let keep = if n > MAX_CONSOLE { lines[n - MAX_CONSOLE..].to_vec() } else { lines };
                    if *me.console.borrow() != keep {
                        me.console.replace(keep);
                        me.pending_lines.borrow_mut().clear();
                        me.ctx.changed("console-reset");
                    }
                    if me.console_error.replace(None).is_some() {
                        me.ctx.changed("console-error");
                    }
                }
                Err(e) => {
                    me.console_error.replace(Some(e.message));
                    me.ctx.changed("console-error");
                }
            }
        });
    }

    fn on_socket(self: &Rc<Self>, ev: SocketEvent) {
        match ev {
            SocketEvent::Open => {
                if self.console_wanted.get() {
                    self.console_live.set(true);
                    self.refresh_logs();
                }
                self.ctx.changed("live");
            }
            SocketEvent::Closed(_) => {
                self.console_live.set(false);
                self.stats_live.set(false);
                self.ctx.changed("live");
            }
            SocketEvent::Line(line) => {
                if !self.console_wanted.get() {
                    return;
                }
                self.pending_lines.borrow_mut().push(line);
                // Busy servers print hundreds of lines a second: show them together a few times a second.
                if !self.flush_posted.replace(true) {
                    let me = self.clone();
                    glib::timeout_add_local_once(std::time::Duration::from_millis(50), move || {
                        me.flush_posted.set(false);
                        let new: Vec<String> = std::mem::take(&mut *me.pending_lines.borrow_mut());
                        if new.is_empty() {
                            return;
                        }
                        {
                            let mut c = me.console.borrow_mut();
                            c.extend(new);
                            let n = c.len();
                            if n > MAX_CONSOLE {
                                c.drain(..n - MAX_CONSOLE);
                            }
                        }
                        me.ctx.changed("console-append");
                    });
                }
            }
            SocketEvent::Event(name, data) => {
                let Some(o) = data.as_object() else { return };
                match name.as_str() {
                    "update_server_details" => {
                        let s = ServerStats::merged(self.ctx.stats.borrow().as_ref(), o);
                        self.last_socket_stats.set(now_ms());
                        self.stats_live.set(true);
                        self.ctx.set_stats(s);
                    }
                    "backup_status" => {
                        let p = o.get("percent").and_then(|p| p.as_f64().or_else(|| p.as_str().and_then(|x| x.parse().ok())));
                        let Some(p) = p else { return };
                        self.ctx.backup_percent.set(if p >= 100.0 { None } else { Some(p.clamp(0.0, 100.0) as i32) });
                        self.ctx.changed("backup-percent");
                        // A finished (or failed) backup changed the profile's status and the list of archives.
                        if p >= 100.0 && self.ctx.backups.borrow().data.is_some() {
                            let ctx = self.ctx.clone();
                            glib::timeout_add_local_once(std::time::Duration::from_secs(2), move || ctx.load_backups());
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    fn run_action(self: &Rc<Self>, action: Power, skip_eula: bool) {
        if self.pending.get().is_some() {
            return;
        }
        self.pending.set(Some(action));
        if action == Power::Restart {
            // Easter egg: a restart hisses like a creeper.
            self.ctx.toast(t("Ssss… 💥"));
        }
        self.ctx.changed("pending");
        let me = self.clone();
        rt::spawn_local(async move {
            let ctx = me.ctx.clone();
            let info = ctx.info.borrow().clone();
            let (api, id) = (ctx.api.clone(), ctx.id.clone());
            // A Java server without an accepted EULA silently refuses to start, so ask first.
            if action == Power::Start && !skip_eula {
                if let Some(i) = info.as_ref().filter(|i| !i.is_bedrock()) {
                    if let Some(path) = i.path.clone() {
                        let (a2, id2) = (api.clone(), id.clone());
                        if rt::run(async move { a2.eula_accepted(&id2, &path).await }).await == Some(false) {
                            me.pending.set(None);
                            ctx.changed("pending");
                            me.eula_dialog();
                            return;
                        }
                    }
                }
            }
            let (a2, id2) = (api.clone(), id.clone());
            match rt::run(async move { a2.action(&id2, action.api(), None).await }).await {
                Ok(_) => {
                    ctx.toast(&f("{action} sent", &[("action", &action.label())]));
                    let kind = match action {
                        Power::Start => Some(crate::bg::Kind::Start),
                        Power::Stop => Some(crate::bg::Kind::Stop),
                        _ => None,
                    };
                    if let Some(k) = kind {
                        crate::bg::watch(api.clone(), id.clone(), ctx.display_name(), k, None);
                    }
                    glib::timeout_future(std::time::Duration::from_millis(1500)).await;
                    me.refresh_stats(true);
                }
                Err(e) => ctx.toast(&e.message),
            }
            me.pending.set(None);
            ctx.changed("pending");
        });
    }

    fn eula_dialog(self: &Rc<Self>) {
        let d = adw::AlertDialog::new(Some(t("Accept the Minecraft EULA?")), Some(t("This server won't start until its EULA is accepted. Accepting writes eula=true to the server's eula.txt, the same as accepting it in Crafty's web panel.")));
        d.connect_map(|d| crate::ui::widgets::whole_buttons(d.upcast_ref()));
        d.add_responses(&[("read", t("Read EULA")), ("cancel", t("Cancel")), ("accept", t("Accept & start"))]);
        d.set_response_appearance("accept", adw::ResponseAppearance::Suggested);
        d.set_close_response("cancel");
        let me = self.clone();
        d.connect_response(None, move |_, r| match r {
            "read" => open_uri(me.ctx.win.widget(), "https://aka.ms/MinecraftEULA"),
            "accept" => {
                let me = me.clone();
                rt::spawn_local(async move {
                    let path = me.ctx.info.borrow().as_ref().and_then(|i| i.path.clone());
                    let Some(path) = path else { return };
                    let (api, id) = (me.ctx.api.clone(), me.ctx.id.clone());
                    match rt::run(async move { api.accept_eula(&id, &path).await }).await {
                        Ok(()) => me.run_action(Power::Start, true),
                        Err(e) => me.ctx.toast(&f("Couldn't write eula.txt: {error}", &[("error", &e.message)])),
                    }
                });
            }
            _ => {}
        });
        d.present(Some(self.ctx.win.widget()));
    }

    fn send_command(self: &Rc<Self>, entry: &gtk::Entry) {
        let command = entry.text().trim().trim_start_matches('/').trim().to_string();
        if command.is_empty() || self.sending.replace(true) {
            return;
        }
        self.ctx.changed("sending");
        let (me, entry) = (self.clone(), entry.clone());
        rt::spawn_local(async move {
            let (api, id, c2) = (me.ctx.api.clone(), me.ctx.id.clone(), command.clone());
            match rt::run(async move { api.send_command(&id, &c2).await }).await {
                Ok(()) => {
                    // Only a command Crafty accepted clears the field.
                    entry.set_text("");
                    {
                        let mut r = me.recent.borrow_mut();
                        r.retain(|x| *x != command);
                        r.insert(0, command);
                        r.truncate(8);
                    }
                    me.ctx.changed("recent");
                    if !me.console_live.get() {
                        glib::timeout_future(std::time::Duration::from_millis(600)).await;
                        me.refresh_logs();
                    }
                }
                Err(e) => me.ctx.toast(&e.message),
            }
            me.sending.set(false);
            me.ctx.changed("sending");
        });
    }

    fn run_backup(self: &Rc<Self>, config: Option<BackupConfig>) {
        if self.backup_in_flight.borrow().is_some() {
            return;
        }
        self.backup_in_flight.replace(Some(config.as_ref().and_then(|c| c.id.clone()).unwrap_or_else(|| DEFAULT_BACKUP.into())));
        self.ctx.changed("backups");
        let me = self.clone();
        rt::spawn_local(async move {
            let ctx = me.ctx.clone();
            let (api, id, bid) = (ctx.api.clone(), ctx.id.clone(), config.as_ref().and_then(|c| c.id.clone()));
            let b2 = bid.clone();
            let r = rt::run(async move {
                match api.action(&id, "backup_server", b2.as_deref()).await {
                    // Older Crafty versions don't take a backup id: the plain action instead.
                    Err(e) if b2.is_some() && [400, 404, 405].contains(&e.code) => api.action(&id, "backup_server", None).await,
                    other => other,
                }
            })
            .await;
            match r {
                Ok(_) => {
                    ctx.toast(&f("Backup started: {name}", &[("name", &config.as_ref().map(|c| c.name.clone()).unwrap_or_else(|| t("default").into()))]));
                    crate::bg::watch(ctx.api.clone(), ctx.id.clone(), ctx.display_name(), crate::bg::Kind::Backup, bid);
                }
                Err(e) => ctx.toast(&e.message),
            }
            me.backup_in_flight.replace(None);
            ctx.changed("backups");
        });
    }

    /// Stops the server and waits up to a minute for it to go down.
    async fn stop_and_wait(ctx: &Rc<Ctx>) -> Result<(), crate::api::CraftyError> {
        let (api, id) = (ctx.api.clone(), ctx.id.clone());
        rt::run(async move {
            if api.stats(&id).await?.running {
                api.action(&id, "stop_server", None).await?;
                for _ in 0..30 {
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                    if api.stats(&id).await.map(|s| !s.running).unwrap_or(false) {
                        return Ok(());
                    }
                }
                return Err(crate::api::CraftyError::new(0, "STILL_RUNNING", t("The server didn't stop within a minute. Try again, or kill it first.")));
            }
            Ok(())
        })
        .await
    }
}

/// Opens the page of the server [id].
pub fn open(win: &Window, id: &str, name: &str) {
    win.push(&page(win, id, name));
}

/// Plays the creeper (EasterEgg.kt): a long-press buzz, 2.2 s on screen, then a 0.5 s fade.
fn fire_egg(egg: &gtk::DrawingArea) {
    haptic(crate::haptic::FIRM);
    egg.set_opacity(1.0);
    egg.set_visible(true);
    let e2 = egg.clone();
    glib::timeout_add_local_once(std::time::Duration::from_millis(2200), move || {
        let start = glib::monotonic_time();
        e2.add_tick_callback(move |w, _| {
            let p = ((glib::monotonic_time() - start) as f64 / 500_000.0).min(1.0);
            w.set_opacity(1.0 - p);
            if p >= 1.0 {
                w.set_visible(false);
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
    });
}

fn creeper(egg: &gtk::DrawingArea) {
    egg.set_draw_func(|_, cr, w, h| {
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.6);
        let _ = cr.paint();
        let rows = ["........", ".XX..XX.", ".XX..XX.", "...XX...", "..XXXX..", "..XXXX..", "..X..X..", "........"];
        let cell = (w.min(h) as f64 - 128.0).max(64.0) / 8.0;
        let (left, top) = ((w as f64 - cell * 8.0) / 2.0, (h as f64 - cell * 8.0) / 2.0);
        for (y, r) in rows.iter().enumerate() {
            for (x, ch) in r.chars().enumerate() {
                let (rr, gg, bb) = if ch == 'X' { (0.043, 0.059, 0.043) } else if (x * 7 + y * 3) % 5 == 0 { (0.298, 0.686, 0.314) } else { (0.4, 0.733, 0.416) };
                cr.set_source_rgb(rr, gg, bb);
                cr.rectangle(left + x as f64 * cell, top + y as f64 * cell, cell + 1.0, cell + 1.0);
                let _ = cr.fill();
            }
        }
    });
}

pub fn page(win: &Window, id: &str, name: &str) -> adw::NavigationPage {
    let ctx = Ctx::new(win, id, name);
    let pg = Rc::new(Page {
        live: Live::new(ctx.api.clone(), Some(id.to_string())),
        ctx: ctx.clone(),
        pending: Cell::new(None),
        console: RefCell::new(vec![]),
        pending_lines: RefCell::new(vec![]),
        flush_posted: Cell::new(false),
        console_live: Cell::new(false),
        console_wanted: Cell::new(false),
        console_error: RefCell::new(None),
        recent: RefCell::new(vec![]),
        sending: Cell::new(false),
        stats_live: Cell::new(false),
        last_socket_stats: Cell::new(0),
        last_rest_stats: Cell::new(0),
        backup_in_flight: RefCell::new(None),
        managing: Cell::new(false),
    });
    {
        let w = Rc::downgrade(&pg);
        pg.live.set_handler(move |ev| {
            if let Some(p) = w.upgrade() {
                p.on_socket(ev);
            }
        });
    }
    ctx.load_info();

    // Header: the name (tap it seven times for the easter egg) with type and version under it, and the menu.
    let bar = BackBar::new(if name.trim().is_empty() { t("Server") } else { name }, None, None);
    let hb = bar.hb.clone();
    let menu_btn = gtk::MenuButton::builder().icon_name("view-more-symbolic").tooltip_text(t("More")).css_classes(["icon-square"]).valign(gtk::Align::Center).build();
    hb.pack_end(&menu_btn);
    let egg = gtk::DrawingArea::new();
    egg.set_visible(false);
    egg.set_can_target(false);
    creeper(&egg);
    {
        let taps = Rc::new(Cell::new((0u32, 0i64)));
        let click = gtk::GestureClick::new();
        let egg2 = egg.clone();
        click.connect_released(move |_, _, _, _| {
            let (n, last) = taps.get();
            let now = now_ms();
            let n = if now - last <= 600 { n + 1 } else { 1 };
            if n >= 7 {
                taps.set((0, now));
                fire_egg(&egg2);
            } else {
                taps.set((n, now));
            }
        });
        bar.title.add_controller(click);
        // For checking on a device: CRAFTYCTRL_EGG=1 plays the creeper once the page is open.
        if crate::test_env("CRAFTYCTRL_EGG").is_ok() {
            unsafe { std::env::remove_var("CRAFTYCTRL_EGG") };
            let e2 = egg.clone();
            glib::timeout_add_local_once(std::time::Duration::from_millis(1500), move || fire_egg(&e2));
        }
    }
    {
        let (bar, c2) = (bar.clone(), ctx.clone());
        ctx.listen(move |what| {
            if what == "info" || what == "stats" {
                bar.set_title(&c2.display_name());
                let sub: Vec<String> = [c2.info.borrow().as_ref().and_then(|i| pretty_type(&i.kind)), c2.version()].into_iter().flatten().collect();
                bar.set_subtitle(&sub.join(" · "));
            }
            true
        });
    }
    menu_btn.set_popover(Some(&menu(&pg)));

    // The six tabs on the floating tab bar.
    let stack = adw::ViewStack::new();
    // (Each tab as large as it needs to be, not as the largest of them.)
    stack.set_hhomogeneous(false);
    stack.set_vhomogeneous(false);
    let tabs: [(&str, &str, &str, gtk::Widget); 6] = [
        ("overview", t("Overview"), "crafty-dashboard-symbolic", overview_tab(&pg)),
        ("console", t("Console"), "utilities-terminal-symbolic", console_tab(&pg)),
        ("stats", t("Stats"), "crafty-chart-symbolic", crate::ui::files::stats_tab(&ctx)),
        ("files", t("Files"), "folder-open-symbolic", crate::ui::files::files_tab(&ctx)),
        ("backups", t("Backups"), "crafty-backup-symbolic", backups_tab(&pg)),
        ("schedules", t("Schedules"), "alarm-symbolic", schedules_tab(&pg)),
    ];
    let mut names = vec![];
    for (name, title, icon, w) in tabs {
        w.add_css_class("tab-content");
        stack.add_titled_with_icon(&w, Some(name), title, icon);
        names.push((name, title, icon));
    }
    let tabbar = tab_bar(&stack, &names);
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&stack));
    // Frosted like the home screen's (ServerDetailScreen.kt): the tab under the bar is blurred.
    let bar_blur = crate::ui::blurbar::BlurBar::new(&tabbar, &stack, 999.0, false);
    bar_blur.set_halign(gtk::Align::Center);
    bar_blur.set_valign(gtk::Align::End);
    overlay.add_overlay(&bar_blur);
    overlay.add_overlay(&egg);
    // The console streams only while its tab shows; the stats while the page is on screen.
    {
        let p2 = pg.clone();
        stack.connect_visible_child_name_notify(move |s| {
            let on = s.visible_child_name().as_deref() == Some("console");
            p2.console_wanted.set(on);
            if on {
                p2.console_live.set(p2.live.is_open());
                p2.refresh_logs();
            } else {
                p2.console_live.set(false);
            }
            p2.ctx.changed("live");
        });
    }
    if let Ok(tab) = crate::test_env("CRAFTYCTRL_SERVER_TAB") {
        stack.set_visible_child_name(&tab);
    }
    // For checking screens on a device: CRAFTYCTRL_PENDING=restart|stop|kill shows the buttons as
    // they are while that action runs (test builds only).
    if let Ok(a) = crate::test_env("CRAFTYCTRL_PENDING") {
        pg.pending.set(match a.as_str() {
            "restart" => Some(Power::Restart),
            "stop" => Some(Power::Stop),
            "kill" => Some(Power::Kill),
            _ => None,
        });
    }
    // Sideways with the keyboard open: no room for the tab bar.
    let (body, low) = steps(&overlay, 320, LOWEST);
    if let Ok(c) = adw::BreakpointCondition::parse(TYPING) {
        let b = adw::Breakpoint::new(c);
        b.add_setter(&bar_blur, "visible", Some(&false.to_value()));
        low.add_breakpoint(b);
    }
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&hb);
    tv.set_content(Some(&body));
    let page = adw::NavigationPage::builder().title(if name.is_empty() { "CraftyCtrl" } else { name }).child(&tv).build();
    {
        let p2 = pg.clone();
        page.connect_shown(move |_| {
            p2.live.start();
            p2.refresh_stats(true);
        });
        let p3 = pg.clone();
        page.connect_hidden(move |_| p3.live.stop());
        // Behind another app: no socket, no work; back in front: connect and look again.
        let p5 = Rc::downgrade(&pg);
        crate::ui::ctrl::live_only_on_screen(pg.ctx.win.widget(), &page, &pg.live, move || {
            if let Some(p) = p5.upgrade() {
                p.refresh_stats(true);
            }
        });
        // Closed: what the page's parts registered on its shared state held the page (release.rs).
        let p4 = pg.clone();
        crate::ui::release::on_close(&page, move || {
            p4.live.stop();
            p4.live.clear_handler();
            p4.ctx.clear_listeners();
        });
    }
    {
        let p2 = pg.clone();
        poll_while_visible(&overlay, refresh_ms, move || p2.refresh_stats(false));
        let (p3, st2, p4) = (pg.clone(), stack.clone(), pg.clone());
        // The console polls the log while it isn't live (and slowly while it is, to stay right).
        poll_while_visible(
            &overlay,
            move || if p4.console_live.get() { 15_000 } else { refresh_ms().min(2_000) },
            move || {
                if st2.visible_child_name().as_deref() == Some("console") {
                    p3.refresh_logs();
                }
            },
        );
    }
    {
        let w = Rc::downgrade(&pg);
        win.on_unlock(move || match w.upgrade() {
            Some(p) => {
                p.live.start();
                p.refresh_stats(true);
                true
            }
            None => false,
        });
    }
    page
}

fn menu(pg: &Rc<Page>) -> gtk::Popover {
    let pop = gtk::Popover::new();
    crate::ui::widgets::note_menu(&pop);
    let b = vbox(2);
    let add = |label: &str, icon: &str, danger: bool, on: Box<dyn Fn()>| {
        let c = adw::ButtonContent::builder().label(label).icon_name(icon).halign(gtk::Align::Start).build();
        let btn = gtk::Button::builder().child(&c).css_classes(["flat"]).build();
        if danger {
            btn.add_css_class("danger-text");
        }
        let p2 = pop.clone();
        btn.connect_clicked(move |_| {
            p2.popdown();
            on();
        });
        b.append(&btn);
        btn
    };
    for p in ManagePage::ALL {
        let (w, id) = (pg.ctx.win.clone(), pg.ctx.id.clone());
        add(p.title(), p.icon(), false, Box::new(move || crate::ui::manage::open(&w, p, &id)));
    }
    b.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    let p2 = pg.clone();
    let update = add(t("Update server software"), "software-update-available-symbolic", false, Box::new(move || {
        p2.ctx.load_config();
        update_dialog(&p2);
    }));
    {
        let (u, c2) = (update.clone(), pg.ctx.clone());
        pg.ctx.listen(move |what| {
            if what == "info" {
                u.set_sensitive(!c2.is_bedrock());
            }
            true
        });
    }
    let p2 = pg.clone();
    add(t("Clone server"), "edit-copy-symbolic", false, Box::new(move || clone_dialog(&p2)));
    b.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    let p2 = pg.clone();
    add(t("Delete server"), "user-trash-symbolic", true, Box::new(move || delete_dialog(&p2)));
    crate::ui::menus::fill(&pop, &b);
    pop
}

fn update_dialog(pg: &Rc<Page>) {
    let url = pg.ctx.config.borrow().as_ref().and_then(|c| c.update_url.clone());
    let body = match &url {
        None => t("This server has no update URL set, so Crafty has nothing to download. Add the new jar's download link in Server options first.").to_string(),
        Some(u) => f("Crafty downloads the server jar again from:\n{url}\n\nThe server is stopped first and the old jar is replaced. Back up the world before a big version jump.", &[("url", u)]),
    };
    let d = adw::AlertDialog::new(Some(t("Update server software?")), Some(&body));
    d.connect_map(|d| crate::ui::widgets::whole_buttons(d.upcast_ref()));
    d.add_response("cancel", t("Cancel"));
    match url {
        None => d.add_response("options", t("Open Server options")),
        Some(_) => d.add_response("update", t("Update")),
    }
    d.set_close_response("cancel");
    let p2 = pg.clone();
    d.connect_response(None, move |_, r| match r {
        "options" => crate::ui::manage::open(&p2.ctx.win, ManagePage::Options, &p2.ctx.id),
        "update" => {
            let p3 = p2.clone();
            rt::spawn_local(async move {
                let ctx = p3.ctx.clone();
                if !crate::ui::lock::verify_user(&ctx.win, &f("Update {server}", &[("server", &ctx.display_name())]), t("The server is stopped first")).await || p3.managing.replace(true) {
                    return;
                }
                let r = async {
                    Page::stop_and_wait(&ctx).await?;
                    let (api, id) = (ctx.api.clone(), ctx.id.clone());
                    rt::run(async move { api.action(&id, "update_executable", None).await }).await
                }
                .await;
                match r {
                    Ok(_) => {
                        ctx.toast(t("Update started. Crafty downloads the new server jar; start the server when it's done."));
                        glib::timeout_future(std::time::Duration::from_millis(1500)).await;
                        p3.refresh_stats(true);
                    }
                    Err(e) => ctx.toast(&e.message),
                }
                p3.managing.set(false);
            });
        }
        _ => {}
    });
    d.present(Some(pg.ctx.win.widget()));
}

fn clone_dialog(pg: &Rc<Page>) {
    let d = adw::AlertDialog::new(Some(t("Clone this server?")), Some(t("Crafty copies the whole server folder (world, configs, jar) and its settings into a new server. Large worlds take a while and use the same disk space again.")));
    d.add_responses(&[("cancel", t("Cancel")), ("clone", t("Clone"))]);
    d.set_response_appearance("clone", adw::ResponseAppearance::Suggested);
    d.set_close_response("cancel");
    let p2 = pg.clone();
    d.connect_response(Some("clone"), move |_, _| {
        if p2.managing.replace(true) {
            return;
        }
        let p3 = p2.clone();
        p3.ctx.toast(t("Clone server"));
        rt::spawn_local(async move {
            let ctx = p3.ctx.clone();
            let (api, id) = (ctx.api.clone(), ctx.id.clone());
            let r = rt::run(async move {
                let v = api.action(&id, "clone_server", None).await?;
                let d = v.get("data").and_then(|d| d.as_object()).cloned();
                let new_id = d.as_ref().and_then(|d| s(d, "new_server_id").or_else(|| s(d, "new_server_uuid")));
                let name = match &new_id {
                    Some(n) => api.server_info(n).await.ok().flatten().map(|i| i.name),
                    None => None,
                };
                Ok::<_, crate::api::CraftyError>((new_id, name))
            })
            .await;
            p3.managing.set(false);
            match r {
                Ok((None, _)) => ctx.toast(t("Clone started. It appears in the server list when Crafty is done.")),
                Ok((Some(nid), name)) => {
                    let name = name.unwrap_or_else(|| f("Copy of {server}", &[("server", &ctx.display_name())]));
                    let w = ctx.win.clone();
                    w.pop();
                    open(&w, &nid, &name);
                }
                Err(e) => ctx.toast(&e.message),
            }
        });
    });
    d.present(Some(pg.ctx.win.widget()));
}

fn delete_dialog(pg: &Rc<Page>) {
    let name = pg.ctx.display_name();
    let running = pg.ctx.stats.borrow().as_ref().map(|s| s.running).unwrap_or(false);
    let b = vbox(12);
    let files = check(t("Also delete its files"));
    files.set_active(true);
    b.append(&files);
    let note = label(t("The server folder (world, configs, server jar) is permanently deleted."), &["dim-label", "caption"]);
    b.append(&note);
    {
        let note = note.clone();
        files.connect_toggled(move |c| note.set_label(if c.is_active() { t("The server folder (world, configs, server jar) is permanently deleted.") } else { t("Files stay on the Crafty machine; only the server entry is removed.") }));
    }
    b.append(&label(t("Type the server name to confirm"), &["caption"]));
    let entry = gtk::Entry::builder().placeholder_text(&name).build();
    crate::ui::hint::fits(&entry);
    b.append(&entry);
    let d = adw::AlertDialog::new(Some(&f("Delete {server}?", &[("server", &name)])), Some(if running { t("The server is removed from Crafty (it will be stopped first). This can't be undone.") } else { t("The server is removed from Crafty. This can't be undone.") }));
    d.connect_map(|d| crate::ui::widgets::whole_buttons(d.upcast_ref()));
    d.set_extra_child(Some(&b));
    d.add_responses(&[("cancel", t("Cancel")), ("delete", t("Delete server"))]);
    d.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
    d.set_response_enabled("delete", false);
    d.set_close_response("cancel");
    {
        let (d2, n2) = (d.clone(), name.clone());
        entry.connect_changed(move |e| d2.set_response_enabled("delete", !n2.trim().is_empty() && e.text().trim() == n2.trim()));
    }
    let (p2, files2) = (pg.clone(), files.clone());
    d.connect_response(Some("delete"), move |_, _| {
        let (p3, del_files) = (p2.clone(), files2.is_active());
        rt::spawn_local(async move {
            let ctx = p3.ctx.clone();
            if !crate::ui::lock::verify_user(&ctx.win, &f("Delete {server}", &[("server", &ctx.display_name())]), t("Confirm it's you")).await {
                return;
            }
            let (api, id) = (ctx.api.clone(), ctx.id.clone());
            let running = ctx.stats.borrow().as_ref().map(|s| s.running).unwrap_or(false);
            let r = rt::run(async move {
                // Stop it first so Crafty isn't removing a server that still has files open.
                if running {
                    let _ = api.action(&id, "stop_server", None).await;
                    for _ in 0..30 {
                        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                        if !api.stats(&id).await.map(|s| s.running).unwrap_or(false) {
                            break;
                        }
                    }
                }
                api.delete_server(&id, del_files).await
            })
            .await;
            match r {
                Ok(()) => {
                    if let Some(h) = ctx.win.nav().find_page("home") {
                        ctx.win.nav().pop_to_page(&h);
                    }
                }
                Err(e) => ctx.toast(&e.message),
            }
        });
    });
    d.present(Some(pg.ctx.win.widget()));
}

// ---------------------------------------------------------------- overview

fn overview_tab(pg: &Rc<Page>) -> gtk::Widget {
    let col = vbox(14);
    col.set_margin_start(16);
    col.set_margin_end(16);
    col.set_margin_top(12);
    col.set_margin_bottom(92);
    let top = vbox(14);
    col.append(&top);
    // The manage list doesn't change: built once.
    let ml = ctrl_label(t("Manage"));
    ml.set_margin_start(4);
    ml.set_margin_top(8);
    col.append(&ml);
    let lb = gtk::ListBox::new();
    lb.add_css_class("boxed-list");
    lb.set_selection_mode(gtk::SelectionMode::None);
    for p in ManagePage::ALL {
        let (w, id) = (pg.ctx.win.clone(), pg.ctx.id.clone());
        lb.append(&nav_row(p.title(), Some(p.subtitle()), Some(p.icon()), move || crate::ui::manage::open(&w, p, &id)));
    }
    col.append(&lb);
    let sw = scrolled(&col);
    {
        let p2 = pg.clone();
        crate::ui::pull::on_pull(&sw, move || p2.refresh_stats(true));
    }
    // The ring stays from one refresh to the next, so it moves to the new value instead of starting over.
    let ring = ring(true);
    let weak = Rc::downgrade(pg);
    let render = move || {
        let Some(pg) = weak.upgrade() else { return };
        let ctx = &pg.ctx;
        clear(&top);
        let s = ctx.stats.borrow().clone();
        if let Some(e) = ctx.stats_error.borrow().clone() {
            top.append(&error_banner(&e, None));
        }
        if s.is_none() && ctx.stats_error.borrow().is_none() {
            top.append(&spinner());
        }
        if let Some(s) = &s {
            top.append(&status_hero(s, &ctx.live_samples.borrow(), &ring));
        }
        // Countdown, then the power buttons.
        let c = card(None);
        if let Some(cd) = countdown_for(&ctx.id) {
            c.append(&countdown_banner(&pg, &cd));
        }
        c.append(&power_controls(&pg, s.as_ref().map(|x| x.state())));
        top.append(&c);
        if let Some(s) = s.as_ref().filter(|s| s.running) {
            let pc = card(Some(t("Players")));
            if s.players_known() {
                pc.append(&stat_row(t("Online"), &players_text(s.online, s.max)));
            }
            if !s.players.is_empty() {
                let fl = flow();
                for name in &s.players {
                    let b = gtk::Button::new();
                    b.set_child(Some(&adw::ButtonContent::builder().icon_name("avatar-default-symbolic").label(name).build()));
                    b.add_css_class("suggestion");
                    let (c2, n2) = (ctx.clone(), name.clone());
                    b.connect_clicked(move |_| crate::ui::player::sheet(&c2, Some(n2.clone())));
                    fl.insert(&b, -1);
                }
                pc.append(&fl);
            } else if s.online.unwrap_or(0) > 0 {
                pc.append(&label(t("This server doesn't share player names with Crafty."), &["dim-label", "caption"]));
            }
            let c2 = ctx.clone();
            pc.append(&button(t("Manage a player by name…"), Some("system-users-symbolic"), move |_| crate::ui::player::sheet(&c2, None)));
            top.append(&pc);
        }
        if let Some(s) = &s {
            // Only facts Crafty actually reported.
            let facts: Vec<(&str, String)> = [
                ctx.version().map(|v| (t("Version"), v)),
                s.port.map(|p| (t("Port"), p.to_string())),
                s.world_name.clone().map(|w| (t("World"), w)),
                s.world_size.clone().map(|w| (t("World size"), w)),
                s.mem.clone().map(|m| (t("Memory"), m)),
            ]
            .into_iter()
            .flatten()
            .collect();
            if !facts.is_empty() {
                let dc = card(Some(t("Details")));
                for (k, v) in facts {
                    dc.append(&stat_row(k, &v));
                }
                top.append(&dc);
            }
        }
    };
    render();
    // The tab keeps its render; the listener and the countdown's tick hold it weakly (release.rs).
    let render = crate::ui::release::tie(&sw, gently(Rc::new(render)));
    // The countdown ticks once a second, only while one runs (no wake-ups otherwise).
    let ticking = Rc::new(Cell::new(false));
    let tick: Rc<dyn Fn()> = {
        let (r, c2, ticking) = (render.clone(), pg.ctx.clone(), ticking.clone());
        Rc::new(move || {
            if ticking.replace(true) {
                return;
            }
            let (r, c2, ticking) = (r.clone(), c2.clone(), ticking.clone());
            glib::timeout_add_local(std::time::Duration::from_secs(1), move || {
                let Some(r) = r.upgrade().filter(|_| countdown_for(&c2.id).is_some()) else {
                    ticking.set(false);
                    return glib::ControlFlow::Break;
                };
                r();
                glib::ControlFlow::Continue
            });
        })
    };
    if countdown_for(&pg.ctx.id).is_some() {
        tick();
    }
    {
        let (r, alive) = (render.clone(), sw.downgrade());
        pg.ctx.listen(move |what| {
            let (Some(_), Some(r)) = (alive.upgrade(), r.upgrade()) else { return false };
            if matches!(what, "stats" | "info" | "pending" | "countdown") {
                r();
            }
            if what == "countdown" {
                tick();
            }
            true
        });
    }
    sw.upcast()
}

/// The server's hero (StatusHero): its state and uptime as a label row, players online (or CPU) in the
/// ring, the CPU bars, then CPU and memory.
fn status_hero(s: &ServerStats, samples: &[HistoryPoint], r: &Ring) -> gtk::Box {
    let b = vbox(10);
    let state = s.state();
    let detail: Option<String> = match state {
        ServerState::Running => s.started.as_deref().and_then(uptime_short).map(|u| f("Up {time}", &[("time", &u)])),
        ServerState::Crashed => Some(t("Crafty detected a crash").into()),
        ServerState::Starting => Some(t("Coming up…").into()),
        ServerState::Updating => Some(t("Updating the server jar…").into()),
        ServerState::Stopped => Some(t("Not running").into()),
    };
    let live = s.running || state == ServerState::Starting;
    if live {
        let show_players = s.players_known();
        let h = hero(&format!("{} · {}", state.label(), if show_players { t("Players") } else { "CPU" }), detail.as_deref());
        if let Some(p) = r.root.parent().and_downcast::<gtk::Box>() {
            p.remove(&r.root);
        }
        if show_players {
            let max = s.max.unwrap_or(0);
            r.set(if max > 0 { s.online.unwrap_or(0) as f64 / max as f64 } else { 0.0 }, &s.online.unwrap_or(0).to_string(), s.max.filter(|m| *m > 0).map(|m| format!(" / {m}")).as_deref());
        } else {
            r.set(s.cpu.unwrap_or(0.0) / 100.0, &s.cpu.map(|c| format!("{c:.0}")).unwrap_or_else(|| "—".into()), s.cpu.map(|_| "%"));
        }
        h.body.append(&r.root);
        let cpu: Vec<f32> = samples.iter().filter_map(|p| p.cpu.map(|c| c as f32)).collect();
        if cpu.len() >= 2 {
            h.body.append(&bars(Rc::new(RefCell::new(cpu)), 100.0, 24, 34));
        }
        if let Some(d) = &s.description {
            let l = label(d, &["caption"]);
            l.set_lines(2);
            l.set_ellipsize(gtk::pango::EllipsizeMode::End);
            h.body.append(&l);
        }
        b.append(&h.root);
        let row = hbox(10);
        row.set_homogeneous(true);
        let m1 = metric("CPU", true);
        m1.set(&s.cpu.map(|c| format!("{c:.0}")).unwrap_or_else(|| "—".into()), s.cpu.map(|_| "%"), s.cpu.map(|c| c / 100.0), None);
        row.append(&m1.root);
        let m2 = metric(t("Memory"), false);
        let (val, unit) = match &s.mem {
            Some(m) => {
                let mut p = m.splitn(2, ' ');
                (p.next().unwrap_or("").to_string(), p.next().map(|u| format!(" {u}")))
            }
            None => (s.mem_percent.map(|p| format!("{p:.0}")).unwrap_or_else(|| "—".into()), s.mem_percent.map(|_| "%".to_string())),
        };
        m2.set(&val, unit.as_deref(), s.mem_percent.map(|p| p / 100.0), None);
        row.append(&m2.root);
        b.append(&row);
    } else {
        // Not running: no hero, just the state in a plain card.
        let c = card(None);
        c.append(&ctrl_label(t("Status")));
        let row = hbox(8);
        let l = gtk::Label::new(Some(state.label()));
        l.add_css_class("metric-value");
        l.add_css_class(ServerState::class(Some(state)));
        l.set_xalign(0.0);
        l.set_hexpand(true);
        row.append(&l);
        let sq = square(ServerState::class(Some(state)));
        sq.add_css_class("big");
        row.append(&sq);
        c.append(&row);
        if let Some(d) = detail {
            c.append(&label(&d, &["data"]));
        }
        if let Some(d) = &s.description {
            let l = label(d, &["dim-label", "caption"]);
            l.set_lines(2);
            l.set_ellipsize(gtk::pango::EllipsizeMode::End);
            c.append(&l);
        }
        b.append(&c);
    }
    b
}

fn countdown_banner(pg: &Rc<Page>, c: &Countdown) -> gtk::Box {
    let b = vbox(4);
    let row = hbox(10);
    row.append(&square("state-running"));
    let left = ((c.ends_at - now_ms()) / 1000).max(0);
    let l = gtk::Label::new(Some(&format!("{}{}:{:02}", if c.action == Power::Restart { t("Restarting in ") } else { t("Stopping in ") }, left / 60, left % 60)));
    l.add_css_class("mono");
    l.set_hexpand(true);
    l.set_xalign(0.0);
    row.append(&l);
    let p2 = pg.clone();
    row.append(&flat(t("Cancel"), move |_| cancel_countdown(&p2.ctx, true)));
    b.append(&row);
    b.append(&label(t("Players get chat warnings as it counts down. Keep the app open until it's done."), &["dim-label", "caption"]));
    b
}

fn power_controls(pg: &Rc<Page>, state: Option<ServerState>) -> gtk::Widget {
    let pending = pg.pending.get();
    let idle = pending.is_none();
    let live = matches!(state, Some(ServerState::Running) | Some(ServerState::Starting));
    let longest = [Power::Restart, Power::Stop, Power::Kill].iter().map(|a| a.label().chars().count()).max().unwrap_or(0);
    let make = |a: Power| {
        // The series' secondary button (CtrlSecondaryButton): an outlined control on the card, the
        // icon beside the word. A long word ("Beenden erzwingen") goes onto a second line before
        // it is ever cut.
        let c = hbox(6);
        c.set_halign(gtk::Align::Center);
        c.set_valign(gtk::Align::Center);
        if pending == Some(a) {
            let sp = adw::Spinner::new();
            sp.set_size_request(16, 16);
            sp.set_valign(gtk::Align::Center);
            c.append(&sp);
        } else {
            let i = gtk::Image::from_icon_name(a.icon());
            i.set_pixel_size(18);
            c.append(&i);
        }
        let l = gtk::Label::builder().label(a.label()).wrap(true).wrap_mode(gtk::pango::WrapMode::Word).lines(2).ellipsize(gtk::pango::EllipsizeMode::End).justify(gtk::Justification::Center).xalign(0.5).build();
        l.add_css_class("power-label");
        // Longer words get a slightly smaller size before they take a second line (the Android
        // app's stepped text size); a word is never broken.
        l.add_css_class(match longest {
            0..=7 => "size-l",
            8..=10 => "size-m",
            _ => "size-s",
        });
        c.append(&l);
        let b = gtk::Button::builder().child(&c).hexpand(true).sensitive(idle).tooltip_text(a.label()).build();
        b.add_css_class("power-button");
        if a == Power::Kill {
            b.add_css_class("danger");
        }
        let p2 = pg.clone();
        b.connect_clicked(move |_| {
            if a.confirm().is_some() {
                power_dialog(&p2, a);
            } else {
                p2.run_action(a, false);
            }
        });
        b
    };
    if live {
        let row = hbox(6);
        // Three equal buttons while the words are short (English); with longer ones each gets
        // room in proportion to its word, so none wraps where another has space left.
        let actions = [Power::Restart, Power::Stop, Power::Kill];
        row.set_homogeneous(actions.iter().all(|a| a.label().chars().count() <= 7));
        row.append(&make(Power::Restart));
        row.append(&make(Power::Stop));
        row.append(&make(Power::Kill));
        row.upcast()
    } else if state == Some(ServerState::Updating) {
        make(Power::Kill).upcast()
    } else {
        let c = hbox(8);
        c.set_halign(gtk::Align::Center);
        if pending == Some(Power::Start) {
            c.append(&adw::Spinner::new());
        } else {
            c.append(&gtk::Image::from_icon_name("media-playback-start-symbolic"));
        }
        c.append(&gtk::Label::new(Some(t("Start server"))));
        let b = gtk::Button::builder().child(&c).sensitive(idle && state.is_some()).build();
        b.add_css_class("suggested-action");
        b.add_css_class("big-button");
        let p2 = pg.clone();
        b.connect_clicked(move |_| p2.run_action(Power::Start, false));
        b.upcast()
    }
}

/// Confirmation for restart, stop and kill; restart and stop can warn players first.
fn power_dialog(pg: &Rc<Page>, action: Power) {
    let name = pg.ctx.display_name();
    let can_warn = matches!(action, Power::Restart | Power::Stop);
    let d = adw::AlertDialog::new(Some(&format!("{} {}?", action.label(), if name.trim().is_empty() { "server".to_string() } else { name.clone() })), action.confirm());
    d.add_responses(&[("cancel", t("Cancel")), ("go", action.label())]);
    d.set_response_appearance("go", if matches!(action, Power::Kill | Power::Stop) { adw::ResponseAppearance::Destructive } else { adw::ResponseAppearance::Suggested });
    d.set_close_response("cancel");
    let b = vbox(12);
    let delay = Rc::new(Cell::new(0i64));
    let note = gtk::Entry::builder().placeholder_text(t("e.g. Updating plugins")).build();
    crate::ui::hint::fits(&note);
    if can_warn {
        b.append(&label(t("When"), &["heading"]));
        let note_box = vbox(6);
        let mut items = vec![(0i64, t("Now").to_string())];
        items.extend([1i64, 5, 10].iter().map(|m| (m * 60, f("{n} min", &[("n", m)]))));
        let (d2, nb, dl) = (d.clone(), note_box.clone(), delay.clone());
        let label_now = action.label();
        b.append(&chip_row(items, Some(0), move |v| {
            dl.set(v);
            nb.set_visible(v > 0);
            d2.set_response_label("go", &if v > 0 { f("Warn & {action}", &[("action", &label_now.to_lowercase())]) } else { label_now.to_string() });
        }));
        note_box.append(&label(t("Reason (optional)"), &["caption"]));
        note_box.append(&note);
        note_box.append(&label(t("Players are warned in chat at the start and as it counts down."), &["dim-label", "caption"]));
        note_box.set_visible(false);
        b.append(&note_box);
    }
    b.append(&label(t("You'll confirm with your fingerprint or app PIN when one is set up."), &["dim-label", "caption"]));
    d.set_extra_child(Some(&b));
    let (p2, n2) = (pg.clone(), note.clone());
    d.connect_response(Some("go"), move |_, _| {
        let (p3, secs, reason) = (p2.clone(), delay.get(), n2.text().trim().to_string());
        rt::spawn_local(async move {
            let title = format!("{} {}", action.label(), p3.ctx.display_name());
            let subtitle = if secs > 0 { f("After a {time} warning", &[("time", &human(secs))]) } else { t("Confirm it's you").to_string() };
            if !crate::ui::lock::verify_user(&p3.ctx.win, &title, &subtitle).await {
                return;
            }
            if secs > 0 {
                start_countdown(&p3.ctx, action, secs, (!reason.is_empty()).then_some(reason));
            } else {
                p3.run_action(action, false);
            }
        });
    });
    d.present(Some(pg.ctx.win.widget()));
}

// ---------------------------------------------------------------- console

const PRESETS: [&str; 6] = ["list", "save-all", "say ", "weather clear", "time set day", "whitelist list"];

fn is_error(l: &str) -> bool {
    l.contains("ERROR") || l.contains("SEVERE") || l.contains("Exception")
}
fn is_warn(l: &str) -> bool {
    l.contains("WARN")
}

/// The phone on its side with the keyboard open, and the least the page can be then.
const TYPING: &str = "max-height: 190px";
const LOWEST: i32 = 80;

/// `next` is `prev` without some of its oldest lines and with new ones at the end: how many characters go from the front of
/// the text, and which line is the first new one. (Characters: a text view also ends its lines at a lone \r.)
fn grown(prev: &[String], next: &[String]) -> Option<(usize, usize)> {
    let k = (0..prev.len()).find(|&k| next.starts_with(&prev[k..]))?;
    Some((prev[..k].iter().map(|l| l.chars().count() + 1).sum(), prev.len() - k))
}

fn console_tab(pg: &Rc<Page>) -> gtk::Widget {
    let col = vbox(8);
    col.set_margin_bottom(84);
    // LIVE badge, Follow, levels, search.
    let top = hbox(6);
    top.set_margin_start(12);
    top.set_margin_end(12);
    top.set_margin_top(8);
    let chips_box = hbox(6);
    let badge_sq = square("state-stopped");
    let badge = gtk::Label::new(Some(t("POLLING")));
    badge.add_css_class("status-text");
    badge.add_css_class("state-stopped");
    let bb = hbox(6);
    bb.append(&badge_sq);
    bb.append(&badge);
    bb.set_valign(gtk::Align::Center);
    chips_box.append(&bb);
    let follow = gtk::ToggleButton::with_label(t("Follow"));
    follow.add_css_class("chip");
    follow.set_active(true);
    chips_box.append(&follow);
    let level = Rc::new(Cell::new(0u8));
    let on_level: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    {
        let (l2, cb) = (level.clone(), on_level.clone());
        chips_box.append(&chip_row(vec![(0u8, t("All").to_string()), (1, t("Warnings").to_string()), (2, t("Errors").to_string())], Some(0), move |v| {
            l2.set(v);
            if let Some(f0) = cb.borrow().clone() {
                f0();
            }
        }));
    }
    let csw = gtk::ScrolledWindow::builder().child(&chips_box).vscrollbar_policy(gtk::PolicyType::Never).hscrollbar_policy(gtk::PolicyType::External).hexpand(true).build();
    top.append(&csw);
    let search_btn = gtk::ToggleButton::new();
    search_btn.set_icon_name("edit-find-symbolic");
    search_btn.set_tooltip_text(Some(t("Search")));
    search_btn.add_css_class("flat");
    top.append(&search_btn);
    col.append(&top);
    let search = gtk::SearchEntry::builder().placeholder_text(t("Search the console")).margin_start(12).margin_end(12).visible(false).build();
    crate::ui::hint::fits(&search);
    col.append(&search);
    let count = label("", &["dim-label", "caption"]);
    count.set_margin_start(16);
    count.set_visible(false);
    col.append(&count);
    let err = vbox(0);
    err.set_margin_start(12);
    err.set_margin_end(12);
    col.append(&err);

    // The console itself: black in both themes, like the log viewer and the editor.
    let tv = gtk::TextView::builder().editable(false).cursor_visible(false).wrap_mode(gtk::WrapMode::WordChar).top_margin(12).bottom_margin(12).left_margin(12).right_margin(12).build();
    tv.add_css_class("console-view");
    let buf = tv.buffer();
    let tag_err = buf.create_tag(Some("error"), &[("foreground", &"#FB7185")]).unwrap();
    let tag_warn = buf.create_tag(Some("warn"), &[("foreground", &"#E5A92E")]).unwrap();
    let tag_dim = buf.create_tag(Some("dim"), &[("foreground", &"#8E929B")]).unwrap();
    let csw2 = gtk::ScrolledWindow::builder().child(&tv).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build();
    let frame = gtk::Frame::builder().child(&csw2).css_classes(["console"]).margin_start(12).margin_end(12).build();
    frame.set_overflow(gtk::Overflow::Hidden);
    col.append(&frame);
    let hint = label(t("Long-press a line to copy it."), &["dim-label", "caption"]);
    hint.set_margin_start(16);
    col.append(&hint);
    // Suggestions: player names completing the word being typed, else recent and preset commands.
    let sugg_box = hbox(8);
    let ssw = gtk::ScrolledWindow::builder().child(&sugg_box).vscrollbar_policy(gtk::PolicyType::Never).hscrollbar_policy(gtk::PolicyType::External).margin_start(12).margin_end(12).build();
    col.append(&ssw);
    let input_row = hbox(8);
    input_row.set_margin_start(12);
    input_row.set_margin_end(12);
    let entry = gtk::Entry::builder().placeholder_text(t("Command, without /")).hexpand(true).build();
    crate::ui::hint::fits(&entry);
    entry.add_css_class("mono");
    entry.set_input_hints(gtk::InputHints::NO_SPELLCHECK | gtk::InputHints::LOWERCASE);
    let send = gtk::Button::from_icon_name("mail-send-symbolic");
    send.add_css_class("suggested-action");
    send.add_css_class("send-button");
    send.set_tooltip_text(Some(t("Send")));
    send.set_sensitive(false);
    input_row.append(&entry);
    input_row.append(&send);
    col.append(&input_row);

    let shown: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(vec![]));
    let fill: Rc<dyn Fn()> = {
        let (pg, buf, shown, level, search, follow, count, tv) = (Rc::downgrade(pg), buf.clone(), shown.clone(), level.clone(), search.clone(), follow.clone(), count.clone(), tv.clone());
        Rc::new(move || {
            let Some(pg) = pg.upgrade() else { return };
            let q = if search.is_visible() { search.text().to_lowercase() } else { String::new() };
            let lv = level.get();
            let keep = |l: &String| (lv == 0 || (lv == 2 && is_error(l)) || (lv == 1 && (is_warn(l) || is_error(l)))) && (q.is_empty() || l.to_lowercase().contains(&q));
            let all = pg.console.borrow();
            let next: Vec<String> = all.iter().filter(|l| keep(l)).cloned().collect();
            let prev = shown.borrow().clone();
            // The same log with new lines at its end, and perhaps the oldest ones gone: only that changes, so that
            // the place someone reads at stays.
            let same = if q.is_empty() && lv == 0 { grown(&prev, &next) } else { None };
            // (The text is always exactly the lines with a newline between them: `grown` counts on it.)
            let add = |i: usize, l: &str| {
                let mut end = buf.end_iter();
                if i > 0 {
                    buf.insert(&mut end, "\n");
                }
                let tag = if is_error(l) { Some(&tag_err) } else if is_warn(l) { Some(&tag_warn) } else if l.starts_with("[Crafty]") || l.starts_with("Crafty") { Some(&tag_dim) } else { None };
                match tag {
                    Some(tg) => buf.insert_with_tags(&mut end, l, &[tg]),
                    None => buf.insert(&mut end, l),
                }
            };
            match same {
                Some((chars, from)) => {
                    if chars > 0 {
                        buf.delete(&mut buf.start_iter(), &mut buf.iter_at_offset(chars as i32));
                    }
                    for (i, l) in next.iter().enumerate().skip(from) {
                        add(i, l);
                    }
                }
                None => {
                    buf.set_text("");
                    for (i, l) in next.iter().enumerate() {
                        add(i, l);
                    }
                    if next.is_empty() && !all.is_empty() {
                        buf.insert_with_tags(&mut buf.end_iter(), t("No lines match."), &[&tag_dim]);
                    }
                }
            }
            count.set_label(&f("{shown} of {total} lines", &[("shown", &next.len()), ("total", &all.len())]));
            shown.replace(next);
            if follow.is_active() {
                let tv2 = tv.clone();
                glib::idle_add_local_once(move || {
                    let mut end = tv2.buffer().end_iter();
                    tv2.scroll_to_iter(&mut end, 0.0, false, 0.0, 1.0);
                });
            }
        })
    };
    {
        let f2 = fill.clone();
        on_level.replace(Some(Rc::new(move || f2())));
    }
    {
        let f2 = fill.clone();
        search.connect_search_changed(move |_| f2());
    }
    {
        let (f2, c2, s2) = (fill.clone(), count.clone(), search.clone());
        search_btn.connect_toggled(move |b| {
            s2.set_visible(b.is_active());
            c2.set_visible(b.is_active());
            if b.is_active() {
                s2.grab_focus();
            } else {
                s2.set_text("");
            }
            f2();
        });
    }
    {
        let f2 = fill.clone();
        follow.connect_toggled(move |b| {
            if b.is_active() {
                f2();
            }
        });
    }
    // Scrolling up to read pauses following; tap Follow to resume.
    {
        let fo = follow.clone();
        let adj = csw2.vadjustment();
        let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
        scroll.connect_scroll(move |_, _, dy| {
            if dy < 0.0 && adj.value() + adj.page_size() < adj.upper() - 4.0 {
                fo.set_active(false);
            }
            glib::Propagation::Proceed
        });
        tv.add_controller(scroll);
        let fo2 = follow.clone();
        let drag = gtk::GestureDrag::new();
        drag.connect_drag_update(move |_, _, dy| {
            if dy > 12.0 {
                fo2.set_active(false);
            }
        });
        tv.add_controller(drag);
        // (By finger the list takes the drag for its scrolling before that one has seen 12 px.)
        let (fo3, from) = (follow.clone(), Cell::new(0.0));
        let touch = gtk::EventControllerLegacy::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
        touch.connect_event(move |_, e| {
            let y = e.position().map_or(0.0, |p| p.1);
            match e.event_type() {
                gdk::EventType::TouchBegin => from.set(y),
                gdk::EventType::TouchUpdate if y - from.get() > 12.0 => fo3.set_active(false),
                _ => {}
            }
            glib::Propagation::Proceed
        });
        csw2.add_controller(touch);
    }
    // Long-press a line to copy it.
    {
        let (tv2, w) = (tv.clone(), pg.ctx.win.clone());
        let lp = gtk::GestureLongPress::new();
        lp.connect_pressed(move |_, x, y| {
            if let Some(line) = pressed_line(&tv2, x, y) {
                crate::haptic::haptic(crate::app_id(), crate::haptic::FIRM);
                copy(&line);
                w.toast(t("Line copied"));
            }
        });
        tv.add_controller(lp);
    }
    // Suggestions follow the typed text.
    let render_sugg: Rc<dyn Fn()> = {
        let (pg, sb, entry) = (Rc::downgrade(pg), sugg_box.clone(), entry.clone());
        Rc::new(move || {
            let Some(pg) = pg.upgrade() else { return };
            clear(&sb);
            let input = entry.text().to_string();
            let last = input.rsplit(' ').next().unwrap_or("").to_lowercase();
            let players: Vec<String> = if input.contains(' ') {
                pg.ctx.stats.borrow().as_ref().map(|s| s.players.iter().filter(|p| p.to_lowercase().starts_with(&last) && p.to_lowercase() != last).cloned().collect()).unwrap_or_default()
            } else {
                vec![]
            };
            if !players.is_empty() {
                for name in players {
                    let b = gtk::Button::new();
                    b.set_child(Some(&adw::ButtonContent::builder().icon_name("avatar-default-symbolic").label(&name).build()));
                    b.add_css_class("suggestion");
                    let e2 = entry.clone();
                    b.connect_clicked(move |_| {
                        let cur = e2.text().to_string();
                        let base = cur.rsplit_once(' ').map(|(a, _)| a).unwrap_or("");
                        e2.set_text(&format!("{base} {name} "));
                        e2.set_position(-1);
                    });
                    sb.append(&b);
                }
            } else {
                let mut chips: Vec<String> = pg.recent.borrow().clone();
                for p in PRESETS {
                    if !chips.iter().any(|c| c == p) {
                        chips.push(p.to_string());
                    }
                }
                for cmd in chips {
                    let b = gtk::Button::with_label(cmd.trim());
                    b.add_css_class("suggestion");
                    let e2 = entry.clone();
                    b.connect_clicked(move |_| {
                        e2.set_text(&cmd);
                        e2.grab_focus();
                        e2.set_position(-1);
                    });
                    sb.append(&b);
                }
            }
        })
    };
    render_sugg();
    {
        let (rs, sb, p2) = (render_sugg.clone(), send.clone(), pg.clone());
        entry.connect_changed(move |e| {
            sb.set_sensitive(!e.text().trim().is_empty() && !p2.sending.get());
            rs();
        });
    }
    // For checking flows on a device: CRAFTYCTRL_TYPE=<command> sends it once the console shows.
    if let Ok(cmd) = crate::test_env("CRAFTYCTRL_TYPE") {
        unsafe { std::env::remove_var("CRAFTYCTRL_TYPE") };
        let (p2, e2) = (pg.clone(), entry.clone());
        glib::timeout_add_local_once(std::time::Duration::from_secs(4), move || {
            e2.set_text(&cmd);
            p2.send_command(&e2);
        });
    }
    {
        let (p2, e2) = (pg.clone(), entry.clone());
        send.connect_clicked(move |_| p2.send_command(&e2));
        let p3 = pg.clone();
        entry.connect_activate(move |e| p3.send_command(e));
    }
    {
        let (fill, badge, bsq, err2, rs, send2, entry2, alive) = (fill.clone(), badge.clone(), badge_sq.clone(), err.clone(), gently(render_sugg.clone()), send.clone(), entry.clone(), col.downgrade());
        let pgw = Rc::downgrade(pg);
        pg.ctx.listen(move |what| {
            let (Some(_), Some(pg)) = (alive.upgrade(), pgw.upgrade()) else { return false };
            match what {
                "console-append" | "console-reset" => fill(),
                "live" | "console-error" => {
                    let live = pg.console_live.get();
                    badge.set_label(if live { t("LIVE") } else { t("POLLING") });
                    badge.set_tooltip_text(Some(if live { t("Live console: lines arrive as they are printed") } else { t("Live console unavailable: refreshing the log every few seconds and reconnecting") }));
                    for c in ["state-running", "state-stopped"] {
                        badge.remove_css_class(c);
                        bsq.remove_css_class(c);
                    }
                    let c = if live { "state-running" } else { "state-stopped" };
                    badge.add_css_class(c);
                    bsq.add_css_class(c);
                    clear(&err2);
                    if let Some(e) = pg.console_error.borrow().clone() {
                        err2.append(&error_banner(&e, None));
                    }
                }
                "recent" | "stats" => rs(),
                "sending" => send2.set_sensitive(!entry2.text().trim().is_empty() && !pg.sending.get()),
                _ => {}
            }
            true
        });
    }
    // The phone on its side: the field for a command stays on the screen, the hint and the suggestions make room;
    // in large text the row above the console too. With the keyboard open there is still less (the tab bar is away
    // then, see page()), in the end only the field.
    let (tab, bin) = steps(&col, 320, LOWEST);
    let (hint, ssw, top, frame): (gtk::Widget, gtk::Widget, gtk::Widget, gtk::Widget) = (hint.upcast(), ssw.upcast(), top.upcast(), frame.upcast());
    for (when, away, margin) in [
        ("max-height: 330px", vec![&hint, &ssw], 84),
        ("max-height: 200sp", vec![&hint, &ssw, &top], 84),
        (TYPING, vec![&hint, &ssw, &top], 8),
        ("max-height: 130px", vec![&hint, &ssw, &top, &frame], 8),
    ] {
        let Ok(c) = adw::BreakpointCondition::parse(when) else { continue };
        let low = adw::Breakpoint::new(c);
        for w in away {
            low.add_setter(w, "visible", Some(&false.to_value()));
        }
        low.add_setter(&col, "margin-bottom", Some(&margin.to_value()));
        bin.add_breakpoint(low);
    }
    tab.upcast()
}

// ---------------------------------------------------------------- backups

fn tab_header(title: &str, loading: bool, on_refresh: impl Fn() + 'static) -> gtk::Box {
    let b = hbox(8);
    let l = ctrl_label(title);
    l.set_hexpand(true);
    b.append(&l);
    if loading {
        b.append(&adw::Spinner::new());
    } else {
        let r = gtk::Button::from_icon_name("view-refresh-symbolic");
        r.add_css_class("flat");
        r.set_tooltip_text(Some(t("Refresh")));
        r.connect_clicked(move |_| on_refresh());
        b.append(&r);
    }
    b
}

fn empty_card(title: &str, body: &str, action: Option<(&str, bool, Box<dyn Fn()>)>) -> gtk::Box {
    let c = card(None);
    c.append(&label(title, &["heading"]));
    c.append(&label(body, &["dim-label", "caption"]));
    if let Some((text, busy, on)) = action {
        let b = gtk::Button::with_label(text);
        b.set_sensitive(!busy);
        b.set_halign(gtk::Align::Start);
        crate::ui::fit::button(&b);
        b.connect_clicked(move |_| on());
        c.append(&b);
    }
    c
}

fn backups_tab(pg: &Rc<Page>) -> gtk::Widget {
    let col = vbox(12);
    col.set_margin_start(16);
    col.set_margin_end(16);
    col.set_margin_top(16);
    col.set_margin_bottom(92);
    let body = vbox(12);
    col.append(&body);
    // The download line keeps its own widget (it follows "download" itself).
    col.append(&crate::ui::files::download_progress(&pg.ctx));
    col.append(&label(t("Backups run on the Crafty host. To save an archive on this phone, open Restore a backup and pick it."), &["dim-label", "caption"]));
    let sw = scrolled(&col);
    let weak = Rc::downgrade(pg);
    let render = move || {
        let Some(pg) = weak.upgrade() else { return };
        let ctx = pg.ctx.clone();
        clear(&body);
        let state = ctx.backups.borrow().clone();
        {
            let c2 = ctx.clone();
            body.append(&tab_header(t("Backup profiles"), state.loading, move || {
                c2.load_backups();
                c2.load_tasks();
            }));
        }
        if let Some(e) = &state.error {
            let c2 = ctx.clone();
            body.append(&error_banner(e, Some(Rc::new(move || c2.load_backups()))));
        }
        if let Some(p) = ctx.backup_percent.get() {
            let pb = vbox(6);
            let l = ctrl_label(&f("Backup running: {percent}%", &[("percent", &p)]));
            l.add_css_class("accent-text");
            pb.append(&l);
            pb.append(&progress(p as f64 / 100.0, true));
            body.append(&pb);
        }
        let Some(list) = state.data else { return };
        if list.is_empty() {
            let p2 = pg.clone();
            body.append(&empty_card(t("No backup profiles found"), t("You can still trigger the server's default backup."), Some((t("Back up now"), pg.backup_in_flight.borrow().is_some(), Box::new(move || p2.run_backup(None))))));
        }
        let tasks = ctx.tasks.borrow().clone();
        let backup_tasks: Vec<ScheduledTask> = tasks.data.clone().unwrap_or_default().into_iter().filter(|t0| t0.kind() == Some(TaskAction::Backup)).collect();
        for b in list {
            // A backup task names its profile by id; tasks without one run the default profile.
            let mine: Vec<ScheduledTask> = backup_tasks.iter().filter(|t0| t0.action_id == b.id || (t0.action_id.is_none() && b.is_default)).cloned().collect();
            body.append(&backup_card(&pg, &b, mine, tasks.loading, tasks.error.clone()));
        }
    };
    render();
    let render = gently(Rc::new(render));
    {
        let (r, alive) = (render.clone(), sw.downgrade());
        pg.ctx.listen(move |what| {
            if alive.upgrade().is_none() {
                return false;
            }
            if matches!(what, "backups" | "tasks" | "backup-percent") {
                r();
            }
            true
        });
    }
    // Loaded the first time the tab shows.
    {
        let c2 = pg.ctx.clone();
        sw.connect_map(move |_| {
            if c2.backups.borrow().data.is_none() && !c2.backups.borrow().loading {
                c2.load_backups();
            }
        });
    }
    sw.upcast()
}

fn backup_card(pg: &Rc<Page>, b: &BackupConfig, schedules: Vec<ScheduledTask>, loading: bool, error: Option<String>) -> gtk::Box {
    let ctx = pg.ctx.clone();
    let c = card(None);
    let head = hbox(10);
    let ic = gtk::Image::from_icon_name("crafty-backup-symbolic");
    ic.add_css_class("accent-text");
    head.append(&ic);
    let n = gtk::Label::new(Some(&b.name));
    n.add_css_class("heading");
    n.set_xalign(0.0);
    n.set_hexpand(true);
    // Large text: the name takes more lines, each value stands below its name and the two buttons below each other.
    let large = text_above(125);
    if large {
        n.set_wrap(true);
        n.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    } else {
        n.set_ellipsize(gtk::pango::EllipsizeMode::End);
    }
    head.append(&n);
    if b.is_default {
        let d = gtk::Label::new(Some(t("Default")));
        d.add_css_class("badge");
        d.set_valign(gtk::Align::Center);
        head.append(&d);
    }
    c.append(&head);
    let grid = gtk::Grid::builder().column_spacing(12).row_spacing(4).build();
    let mut row = 0;
    for (k, v) in &b.details {
        let kl = label(k, &["dim-label", "caption"]);
        let vl = label(v, &["caption"]);
        vl.set_hexpand(true);
        if large {
            grid.attach(&kl, 0, row, 1, 1);
            grid.attach(&vl, 0, row + 1, 1, 1);
            row += 2;
            continue;
        }
        kl.set_width_chars(14);
        grid.attach(&kl, 0, row, 1, 1);
        grid.attach(&vl, 1, row, 1, 1);
        row += 1;
    }
    if let Some(status) = &b.status {
        grid.attach(&label(t("Last result"), &["dim-label", "caption"]), 0, row, 1, 1);
        let text = [Some(status.clone()), b.status_message.clone()].into_iter().flatten().collect::<Vec<_>>().join(" · ");
        let vl = label(&text, &["caption"]);
        if b.failed() {
            vl.add_css_class("error-text");
        }
        let (col, line) = if large { (0, row + 1) } else { (1, row) };
        grid.attach(&vl, col, line, 1, 1);
    }
    c.append(&grid);
    c.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    c.append(&label(t("Schedule"), &["heading"]));
    if !schedules.is_empty() {
        for t0 in schedules {
            let r = hbox(8);
            let ic = gtk::Image::from_icon_name("alarm-symbolic");
            if t0.enabled {
                ic.add_css_class("accent-text");
            }
            r.append(&ic);
            let txt = vbox(0);
            txt.set_hexpand(true);
            txt.append(&label(&t0.schedule, &[]));
            if t0.name != t0.action_label {
                txt.append(&label(&t0.name, &["dim-label", "caption"]));
            }
            let click = gtk::GestureClick::new();
            {
                let (c2, t1) = (ctx.clone(), t0.clone());
                click.connect_released(move |_, _, _, _| crate::ui::editors::task_editor(&c2, Some(t1.clone()), None));
            }
            txt.add_controller(click);
            r.append(&doesnt_run(&ctx, &t0, txt));
            let sw = gtk::Switch::builder().active(t0.enabled).valign(gtk::Align::Center).build();
            let (c2, t1) = (ctx.clone(), t0.clone());
            sw.connect_state_set(move |_, on| {
                c2.set_task_enabled(&t1, on);
                glib::Propagation::Proceed
            });
            r.append(&sw);
            c.append(&r);
        }
    } else if loading {
        c.append(&label(t("Loading schedule…"), &["dim-label", "caption"]));
    } else if let Some(e) = error {
        c.append(&label(&f("Couldn't load schedules: {error}", &[("error", &e)]), &["error-text", "caption"]));
    } else {
        c.append(&label(t("Not scheduled yet."), &["dim-label", "caption"]));
    }
    let two = hbox(8);
    if large {
        two.set_orientation(gtk::Orientation::Vertical);
    } else {
        two.set_homogeneous(true);
    }
    let (c2, bid) = (ctx.clone(), b.id.clone());
    two.append(&button(t("Add schedule"), Some("list-add-symbolic"), move |_| crate::ui::editors::task_editor(&c2, None, Some((TaskAction::Backup, bid.clone())))));
    let (c2, b2) = (ctx.clone(), b.clone());
    two.append(&button(t("Settings"), Some("document-edit-symbolic"), move |_| crate::ui::editors::backup_editor(&c2, b2.clone())));
    c.append(&two);
    let (p2, b2) = (pg.clone(), b.clone());
    c.append(&button(t("Restore a backup…"), Some("crafty-backup-symbolic"), move |_| restore_dialog(&p2, &b2)));
    let in_flight = pg.backup_in_flight.borrow().clone();
    let busy = in_flight.as_deref() == Some(b.id.as_deref().unwrap_or(DEFAULT_BACKUP));
    let rc = hbox(8);
    rc.set_halign(gtk::Align::Center);
    if busy {
        rc.append(&adw::Spinner::new());
    }
    rc.append(&gtk::Label::new(Some(t("Back up now"))));
    let run = gtk::Button::builder().child(&rc).sensitive(in_flight.is_none()).build();
    crate::ui::fit::button(&run);
    let (p2, b2) = (pg.clone(), b.clone());
    run.connect_clicked(move |_| p2.run_backup(Some(b2.clone())));
    c.append(&run);
    c
}

fn restore_dialog(pg: &Rc<Page>, config: &BackupConfig) {
    let ctx = pg.ctx.clone();
    let b = vbox(10);
    let list_box = vbox(4);
    b.append(&list_box);
    let picked: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let typed = gtk::Entry::builder().placeholder_text(t("Backup file name")).visible(false).build();
    crate::ui::hint::fits(&typed);
    b.append(&typed);
    // Save the picked archive on the phone instead of restoring it (Crafty 4.4+).
    let download = gtk::Button::new();
    download.set_child(Some(&adw::ButtonContent::builder().icon_name("folder-download-symbolic").label(t("Download the picked backup to this phone")).build()));
    crate::ui::fit::button(&download);
    download.add_css_class("flat");
    download.set_visible(config.id.is_some());
    download.set_sensitive(false);
    b.append(&download);
    let in_place = check(t("Restore in place"));
    in_place.set_active(true);
    b.append(&in_place);
    let ip_note = label(t("Backup files overwrite the current ones; files not in the backup stay."), &["dim-label", "caption"]);
    b.append(&ip_note);
    {
        let n2 = ip_note.clone();
        in_place.connect_toggled(move |c| n2.set_label(if c.is_active() { t("Backup files overwrite the current ones; files not in the backup stay.") } else { t("The server folder is cleared first, so it ends up exactly like the backup.") }));
    }
    let running = ctx.stats.borrow().as_ref().map(|s| s.running).unwrap_or(false);
    b.append(&label(if running { t("The server is stopped first. Everything since this backup is lost. Type RESTORE to confirm.") } else { t("Everything since this backup is lost. Type RESTORE to confirm.") }, &["error-text", "caption"]));
    let confirm_e = gtk::Entry::builder().placeholder_text("RESTORE").build();
    crate::ui::hint::fits(&confirm_e);
    b.append(&confirm_e);
    let d = adw::AlertDialog::new(Some(&f("Restore from {name}", &[("name", &config.name)])), None);
    let sw = gtk::ScrolledWindow::builder().child(&b).propagate_natural_height(true).max_content_height(420).hscrollbar_policy(gtk::PolicyType::Never).build();
    d.set_extra_child(Some(&sw));
    d.add_responses(&[("cancel", t("Cancel")), ("restore", t("Restore"))]);
    d.set_response_appearance("restore", adw::ResponseAppearance::Destructive);
    d.set_response_enabled("restore", false);
    d.set_close_response("cancel");
    let name_now: Rc<dyn Fn() -> String> = {
        let (picked, typed) = (picked.clone(), typed.clone());
        Rc::new(move || picked.borrow().clone().unwrap_or_else(|| typed.text().trim().to_string()))
    };
    let update: Rc<dyn Fn()> = {
        let (d2, ce, dl, nn) = (d.clone(), confirm_e.clone(), download.clone(), name_now.clone());
        Rc::new(move || {
            let n = nn();
            d2.set_response_enabled("restore", !n.is_empty() && ce.text().trim().eq_ignore_ascii_case("restore"));
            dl.set_sensitive(!n.is_empty());
        })
    };
    {
        let u = update.clone();
        confirm_e.connect_changed(move |_| u());
        let u = update.clone();
        typed.connect_changed(move |_| u());
    }
    // The archives, or a field for the name when Crafty can't list them.
    list_box.append(&spinner());
    {
        let (lb, picked, typed, u, c2, cfg) = (list_box.clone(), picked.clone(), typed.clone(), update.clone(), ctx.clone(), config.clone());
        rt::spawn_local(async move {
            let (api, id) = (c2.api.clone(), c2.id.clone());
            let (bid, loc) = (cfg.id.clone(), cfg.location.clone());
            let files = rt::run(async move { api.backup_files(&id, bid.as_deref(), loc.as_deref()).await }).await.ok().flatten().unwrap_or_default();
            clear(&lb);
            if files.is_empty() {
                lb.append(&label(t("Crafty doesn't list backup files through its API, so type the archive's file name (see the Backups page in the web panel, e.g. 2026-10-14_03-00-00.zip)."), &["dim-label", "caption"]));
                typed.set_visible(true);
                return;
            }
            lb.append(&label(t("Pick a backup"), &["heading"]));
            let mut first: Option<gtk::CheckButton> = None;
            for fname in files.into_iter().take(30) {
                let r = check(&fname);
                if let Some(fb) = &first {
                    r.set_group(Some(fb));
                } else {
                    first = Some(r.clone());
                }
                let (p2, u2) = (picked.clone(), u.clone());
                r.connect_toggled(move |c| {
                    if c.is_active() {
                        p2.replace(Some(fname.clone()));
                        u2();
                    }
                });
                lb.append(&r);
            }
        });
    }
    {
        let (c2, cfg, nn, d2) = (ctx.clone(), config.clone(), name_now.clone(), d.clone());
        download.connect_clicked(move |_| {
            let name = nn();
            let Some(bid) = cfg.id.clone() else {
                c2.toast(t("Downloading a backup needs Crafty 4.4 or newer"));
                return;
            };
            let (c3, n2, d3) = (c2.clone(), name.clone(), d2.clone());
            crate::ui::ctx::save_as(&c2.win, &name, move |path| {
                c3.start_download(n2.clone(), None, Some((bid.clone(), n2.clone())), path);
                d3.close();
            });
        });
    }
    let (p2, cfg, ip) = (pg.clone(), config.clone(), in_place.clone());
    d.connect_response(Some("restore"), move |_, _| {
        let (p3, cfg, name, in_place) = (p2.clone(), cfg.clone(), name_now(), ip.is_active());
        rt::spawn_local(async move {
            let ctx = p3.ctx.clone();
            if !crate::ui::lock::verify_user(&ctx.win, &f("Restore {name}", &[("name", &name)]), t("The server is stopped first")).await || p3.managing.replace(true) {
                return;
            }
            let r = async {
                Page::stop_and_wait(&ctx).await?;
                let (api, id, n2) = (ctx.api.clone(), ctx.id.clone(), name.trim().to_string());
                rt::run(async move { api.restore_backup(&id, cfg.id.as_deref(), &n2, in_place).await }).await
            }
            .await;
            p3.managing.set(false);
            match r {
                Ok(()) => {
                    ctx.toast(&f("Restoring {name}. Start the server when Crafty is done.", &[("name", &name)]));
                    glib::timeout_future(std::time::Duration::from_millis(1500)).await;
                    p3.refresh_stats(true);
                }
                Err(e) => ctx.toast(&e.message),
            }
        });
    });
    d.present(Some(ctx.win.widget()));
}

// ---------------------------------------------------------------- schedules

fn schedules_tab(pg: &Rc<Page>) -> gtk::Widget {
    let col = vbox(12);
    col.set_margin_start(16);
    col.set_margin_end(16);
    col.set_margin_top(16);
    col.set_margin_bottom(92);
    let sw = scrolled(&col);
    let weak = Rc::downgrade(pg);
    let render = move || {
        let Some(pg) = weak.upgrade() else { return };
        let ctx = pg.ctx.clone();
        clear(&col);
        let state = ctx.tasks.borrow().clone();
        {
            let c2 = ctx.clone();
            col.append(&tab_header(t("Scheduled tasks"), state.loading, move || c2.load_tasks()));
        }
        let c2 = ctx.clone();
        col.append(&button(t("New schedule"), Some("list-add-symbolic"), move |_| crate::ui::editors::task_editor(&c2, None, None)));
        if let Some(e) = &state.error {
            let c2 = ctx.clone();
            col.append(&error_banner(e, Some(Rc::new(move || c2.load_tasks()))));
        }
        let Some(list) = state.data else { return };
        if list.is_empty() {
            col.append(&empty_card(t("No scheduled tasks"), t("Tap New schedule to restart, back up, or run a command automatically."), None));
        }
        for t0 in list {
            let c = card(None);
            let r = hbox(12);
            let ic = gtk::Image::from_icon_name("alarm-symbolic");
            if t0.enabled {
                ic.add_css_class("accent-text");
            }
            r.append(&ic);
            let txt = vbox(2);
            txt.set_hexpand(true);
            txt.append(&label(&t0.name, &["heading"]));
            txt.append(&label(&t0.schedule, &["dim-label", "caption"]));
            let wl = label(&what_runs(&t0), &["dim-label", "caption"]);
            if what_runs(&t0) != t0.action_label {
                wl.add_css_class("mono");
            }
            wl.set_wrap(true);
            wl.set_wrap_mode(gtk::pango::WrapMode::WordChar);
            wl.set_lines(3);
            wl.set_ellipsize(gtk::pango::EllipsizeMode::End);
            txt.append(&wl);
            let click = gtk::GestureClick::new();
            {
                let (c2, t1) = (ctx.clone(), t0.clone());
                click.connect_released(move |_, _, _, _| crate::ui::editors::task_editor(&c2, Some(t1.clone()), None));
            }
            txt.add_controller(click);
            r.append(&doesnt_run(&ctx, &t0, txt));
            let run = gtk::Button::from_icon_name("media-playback-start-symbolic");
            run.add_css_class("flat");
            run.set_valign(gtk::Align::Center);
            run.set_tooltip_text(Some(t("Run now")));
            {
                let (p2, t1) = (pg.clone(), t0.clone());
                run.connect_clicked(move |_| run_now_dialog(&p2, &t1));
            }
            r.append(&run);
            let sw = gtk::Switch::builder().active(t0.enabled).valign(gtk::Align::Center).build();
            let (c2, t1) = (ctx.clone(), t0.clone());
            sw.connect_state_set(move |_, on| {
                c2.set_task_enabled(&t1, on);
                glib::Propagation::Proceed
            });
            r.append(&sw);
            c.append(&r);
            col.append(&c);
        }
    };
    render();
    let render = gently(Rc::new(render));
    {
        let (r, alive) = (render.clone(), sw.downgrade());
        pg.ctx.listen(move |what| {
            if alive.upgrade().is_none() {
                return false;
            }
            // With the backup profiles it shows which schedules lost theirs.
            if what == "tasks" || what == "backups" {
                r();
            }
            true
        });
    }
    {
        let c2 = pg.ctx.clone();
        sw.connect_map(move |_| {
            if c2.tasks.borrow().data.is_none() && !c2.tasks.borrow().loading {
                c2.load_tasks();
            }
            // The editor offers backup profiles, so have them ready.
            if c2.backups.borrow().data.is_none() && !c2.backups.borrow().loading {
                c2.load_backups();
            }
        });
    }
    sw.upcast()
}

/// "Console command: say hi", or just "Backup": what Crafty calls that one itself says nothing more.
fn what_runs(task: &ScheduledTask) -> String {
    let own = task.command.as_ref().filter(|_| task.kind().is_none_or(|k| k.runs().is_none()));
    own.map(|c| format!("{}: {c}", task.action_label)).unwrap_or_else(|| task.action_label.clone())
}

/// The lines of a schedule; under them, when Crafty does nothing for it, why, and the button that helps.
fn doesnt_run(ctx: &Rc<Ctx>, task: &ScheduledTask, lines: gtk::Box) -> gtk::Box {
    let lost = task.lost_profile(ctx.backups.borrow().data.as_deref().unwrap_or_default());
    let (why, title) = if lost {
        (t("Doesn't run: its backup profile is gone."), t("Edit schedule"))
    } else if task.lacks().is_some() {
        (t("Doesn't run: Crafty got no command with it."), t("Repair"))
    } else {
        return lines;
    };
    lines.append(&label(why, &["error-text", "caption"]));
    let (c2, t1) = (ctx.clone(), task.clone());
    let b = button(title, None, move |_| if lost { crate::ui::editors::task_editor(&c2, Some(t1.clone()), None) } else { c2.repair_task(&t1) });
    crate::ui::fit::button(&b);
    b.set_halign(gtk::Align::Start);
    // (Not in [lines]: a tap there opens the editor.)
    let all = vbox(8);
    all.set_hexpand(true);
    all.append(&lines);
    all.append(&b);
    all
}

fn run_now_dialog(pg: &Rc<Page>, task: &ScheduledTask) {
    let body = what_runs(task);
    let d = adw::AlertDialog::new(Some(&f("Run {task} now?", &[("task", &task.name)])), Some(&body));
    d.connect_map(|d| crate::ui::widgets::whole_buttons(d.upcast_ref()));
    d.add_responses(&[("cancel", t("Cancel")), ("run", t("Run now"))]);
    d.set_response_appearance("run", adw::ResponseAppearance::Suggested);
    d.set_close_response("cancel");
    let (p2, t1) = (pg.clone(), task.clone());
    d.connect_response(Some("run"), move |_, _| {
        let (p3, task) = (p2.clone(), t1.clone());
        rt::spawn_local(async move {
            let ctx = p3.ctx.clone();
            let (api, id, t2) = (ctx.api.clone(), ctx.id.clone(), task.clone());
            let r = rt::run(async move {
                // Crafty runs the command of a schedule; without one it would say "ok" and do nothing.
                let r = if t2.lacks().is_some() { Err(crate::api::CraftyError::new(404, "NO_COMMAND", "")) } else { api.run_task(&id, &t2.id).await };
                match r {
                    // Older Crafty without a "run" call: the same action sent directly.
                    Err(e) if e.code == 404 || e.code == 405 => match t2.kind() {
                        Some(TaskAction::Command) => match &t2.command {
                            Some(c) => api.send_command(&id, c).await,
                            None => Err(e),
                        },
                        Some(TaskAction::Backup) => api.action(&id, "backup_server", t2.action_id.as_deref()).await.map(|_| ()),
                        Some(TaskAction::Start) => api.action(&id, "start_server", None).await.map(|_| ()),
                        Some(TaskAction::Stop) => api.action(&id, "stop_server", None).await.map(|_| ()),
                        Some(TaskAction::Restart) => api.action(&id, "restart_server", None).await.map(|_| ()),
                        None => Err(e),
                    },
                    other => other,
                }
            })
            .await;
            match r {
                Ok(()) => {
                    ctx.toast(&f("Ran {task}", &[("task", &task.name)]));
                    glib::timeout_future(std::time::Duration::from_millis(1200)).await;
                    p3.refresh_stats(true);
                }
                Err(e) => ctx.toast(&e.message),
            }
        });
    });
    d.present(Some(pg.ctx.win.widget()));
}

#[cfg(test)]
mod tests {
    use super::grown;

    /// The console's text after many steps of a log is always exactly its lines, each on its own line.
    #[test]
    fn console_text_is_its_lines() {
        let mut n = 7u64;
        let mut pick = |of: usize| {
            n = n.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (n >> 33) as usize % of
        };
        let some = ["", "a", "a", "50%\r60%\r", "é\u{2029}x", "[Crafty] Done"];
        let (mut shown, mut text, mut kept) = (Vec::<String>::new(), String::new(), 0);
        for step in 0..3000 {
            let mut next = shown.clone();
            if step % 50 == 49 {
                next.clear();
            }
            next.drain(..pick(4).min(next.len()));
            for _ in 0..pick(5) {
                next.push(some[pick(some.len())].to_string());
            }
            match grown(&shown, &next) {
                Some((chars, from)) => {
                    kept += 1;
                    text = text.chars().skip(chars).collect();
                    for (i, l) in next.iter().enumerate().skip(from) {
                        text.push_str(if i > 0 { "\n" } else { "" });
                        text.push_str(l);
                    }
                }
                None => text = next.join("\n"),
            }
            assert_eq!(text, next.join("\n"), "step {step}");
            shown = next;
        }
        assert!(kept > 2000, "{kept}");
    }
}
