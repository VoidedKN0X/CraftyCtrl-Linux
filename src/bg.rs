// SPDX-License-Identifier: GPL-3.0-only
//! CraftyCtrl's own background work (MonitorService.kt, Checker.kt, CheckJob.kt, Alerts.kt, Push.kt,
//! ActionProgress.kt), running while CraftyCtrl runs, also with the window closed (started at login with
//! --background while server alerts are on):
//!
//! - the monitor checks every server every 15 or 30 seconds, or 1 or 5 minutes: a crash is notified at
//!   once, a stop once the server stays down for two checks (a restart passes through one), and player
//!   joins and leaves for the servers you picked;
//! - push from Crafty through ntfy: CraftyCtrl subscribes to its own secret ntfy topic; every webhook
//!   message makes it check with Crafty at once (nothing is notified from what the push says alone). With
//!   "Push only" there is no monitor: pushes and a check every 15 minutes;
//! - the progress notification of a start, stop or backup asked for in the app.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::Duration;

use adw::prelude::*;
use gtk::{gio, glib};
use serde_json::{json, Value};

use crate::api::models::*;
use crate::api::{Api, CraftyError, Token};
use crate::data::{prefs, refused, session, snapshots};
use crate::i18n::{f, plural, t};
use crate::rt;

thread_local! {
    static APP: RefCell<Option<adw::Application>> = const { RefCell::new(None) };
    static HOLD: RefCell<Option<gio::ApplicationHoldGuard>> = const { RefCell::new(None) };
    static CHECKING: Cell<bool> = const { Cell::new(false) };
    static LAST_CHECK: Cell<i64> = const { Cell::new(0) };
    static CONFIRM_AT: Cell<i64> = const { Cell::new(0) };
    static PAUSED: Cell<bool> = const { Cell::new(false) };
    static STATUS_TEXT: RefCell<String> = const { RefCell::new(String::new()) };
    static PUSH_TASK: RefCell<Option<(String, rt::TaskGuard)>> = const { RefCell::new(None) };
    static PUSH_STATUS: RefCell<PushStatus> = const { RefCell::new(PushStatus::Off) };
    static INHIBIT: RefCell<Option<gio::UnixFDList>> = const { RefCell::new(None) };
    static PROGRESS: RefCell<HashMap<String, u64>> = RefCell::new(HashMap::new());
    /// The 5-second tick of the alert checks; only while alerts are on (no wake-ups otherwise).
    static TICKER: RefCell<Option<glib::SourceId>> = const { RefCell::new(None) };
}

fn now_ms() -> i64 {
    glib::real_time() / 1000
}

/// Whether CraftyCtrl has to keep running (and start at login): server alerts are on.
pub fn wanted() -> bool {
    let p = prefs::load();
    p.alerts_enabled && session::active().is_some()
}

pub fn start(app: &adw::Application) {
    APP.with(|a| a.replace(Some(app.clone())));
    sync();
}

/// The alert checks' tick runs only while alerts are on.
fn sync_ticker(on: bool) {
    let old = TICKER.with(|t| if on { None } else { t.borrow_mut().take() });
    if let Some(id) = old {
        id.remove();
    }
    if on && TICKER.with(|t| t.borrow().is_none()) {
        let id = glib::timeout_add_seconds_local(5, || {
            tick();
            glib::ControlFlow::Continue
        });
        TICKER.with(|t| t.replace(Some(id)));
    }
}

/// Keeps the app running with the window closed while alerts are on, and push and the monitor in step
/// with the settings.
pub fn sync() {
    let want = wanted();
    // "Run in the background" off: alerts only while the window is open; nothing keeps CraftyCtrl
    // running or starts it.
    let background = prefs::load().run_in_background;
    // Handed over to NtfyCtrl, only the monitor needs CraftyCtrl running ("Push only" doesn't).
    let resident = want && background && !(crate::ntfyctrl::in_use() && prefs::load().push_only());
    APP.with(|a| {
        let Some(app) = a.borrow().clone() else { return };
        HOLD.with(|h| {
            let mut h = h.borrow_mut();
            if resident && h.is_none() {
                *h = Some(app.hold());
            } else if !resident {
                *h = None;
            }
        });
    });
    if !background {
        crate::ntfyctrl::unregister();
        prefs::set_autostart(false);
    } else if crate::ntfyctrl::in_use() {
        // NtfyCtrl listens to the push topic (and starts CraftyCtrl at login for the monitor).
        prefs::set_autostart(false);
        crate::ntfyctrl::register(&registration(&prefs::load(), want));
    } else {
        crate::ntfyctrl::unregister();
        prefs::set_autostart(want);
    }
    if want {
        PAUSED.with(|p| p.set(false));
    }
    sync_ticker(want);
    sync_push();
    sync_inhibit();
    let p = prefs::load();
    if !want || p.push_only() {
        withdraw("monitor");
        STATUS_TEXT.with(|s| s.borrow_mut().clear());
    }
}

/// The monitor notification's "Turn off".
pub fn turn_alerts_off() {
    prefs::update(|p| p.alerts_enabled = false);
    rt::spawn_local(async {
        rt::run(session::sync_background_copy(false)).await;
    });
    snapshots::reset();
    sync();
}

/// What NtfyCtrl does for CraftyCtrl: the push topic, and with "Push only" the 15-minute check.
fn registration(p: &prefs::Prefs, on: bool) -> crate::ntfyctrl::Registration {
    let push = if p.push_enabled { push_address().and_then(|a| crate::ntfyctrl::split_endpoint(&a)) } else { None };
    crate::ntfyctrl::Registration {
        name: "CraftyCtrl",
        enabled: on,
        topics: push.into_iter().collect(),
        check_every_min: if p.push_only() { 15 } else { 0 },
        first_check_after_s: if p.push_only() { 20 } else { 0 },
        push_min_gap_s: 0,
        extra_checks: vec![],
        // The monitor checks every few seconds to minutes: that stays in CraftyCtrl.
        resident: !p.push_only(),
        background_args: vec!["--background".into()],
        categories: vec![],
        settings_action: String::new(),
    }
}

/// NtfyCtrl woke CraftyCtrl: a push on its topic (as from its own stream: check now, the event says
/// where to look first) or the "Push only" 15-minute check.
pub fn on_wake(trigger: crate::ntfyctrl::Trigger, work: crate::ntfyctrl::Work) {
    let event = match trigger {
        crate::ntfyctrl::Trigger::Push { message, .. } => parse_push(&message.chars().take(64 * 1024).collect::<String>()),
        _ => None,
    };
    check_now_then(event, move || work.finish());
}

fn tick() {
    if !wanted() || PAUSED.with(|p| p.get()) {
        return;
    }
    let p = prefs::load();
    if p.push_only() && crate::ntfyctrl::in_use() {
        // NtfyCtrl runs the 15-minute check.
        return;
    }
    let last = LAST_CHECK.with(|c| c.get());
    let every = if p.push_only() { 15 * 60_000 } else { p.alert_interval_seconds.max(10) as i64 * 1000 };
    let confirm = CONFIRM_AT.with(|c| c.get());
    if now_ms() - last >= every - 2_000 || (confirm > 0 && now_ms() >= confirm) {
        CONFIRM_AT.with(|c| c.set(0));
        check_now(None);
    }
}

// ---------- Notifications ----------

fn send(key: &str, title: &str, body: Option<&str>, priority: gio::NotificationPriority, buttons: &[(&str, &str)]) {
    APP.with(|a| {
        let app_now = a.borrow().clone();
        if let Some(app) = app_now.as_ref() {
            let mut n = crate::ntfyctrl::Note::new(title);
            n.set_body(body);
            n.set_icon(&gio::ThemedIcon::new("com.vknxworks.CraftyCtrl"));
            n.set_priority(priority);
            n.set_default_action("app.show");
            for (label, action) in buttons {
                n.add_button(label, action);
            }
            crate::ntfyctrl::send(app, Some(key), &n);
        }
    });
}

pub fn withdraw(key: &str) {
    APP.with(|a| {
        let app_now = a.borrow().clone();
        if let Some(app) = app_now.as_ref() {
            crate::ntfyctrl::withdraw(app, key);
        }
    });
}

fn server_alert(id: &str, title: &str, text: &str) {
    send(&format!("server:{id}:{}", now_ms()), title, Some(text), gio::NotificationPriority::High, &[]);
}

fn player_alert(server_id: &str, server_name: &str, player: &str, joined: bool, online: Option<i64>) {
    let title = if joined { f("{player} joined {server}", &[("player", &player), ("server", &server_name)]) } else { f("{player} left {server}", &[("player", &player), ("server", &server_name)]) };
    let text = online.map(|n| plural(n, "{n} player online", "{n} players online", &[])).unwrap_or_else(|| server_name.to_string());
    // One notification per player and server: a leave replaces that player's join.
    send(&format!("player:{server_id}:{player}"), &title, Some(&text), gio::NotificationPriority::Normal, &[]);
}

// ---------- Checks ----------

pub struct Summary {
    pub servers: usize,
    pub running: usize,
    pub players: i64,
    pub confirm_soon: bool,
}

enum Alert {
    Server(String, String, String),
    Player(String, String, String, bool, Option<i64>),
}

/// One check of every server (Checker.check): compares with what the last check saw.
async fn check(api: Api, player_servers: Vec<String>) -> Result<(Summary, Vec<Alert>), CraftyError> {
    let servers = api.servers().await?;
    let futs: Vec<_> = servers.iter().map(|s| api.stats(&s.id)).collect();
    let results: Vec<Option<ServerStats>> = crate::rt::join_limited(futs).await.into_iter().map(|r| r.ok()).collect();
    // Without the key, what the last check saw can't be read, and what this one sees isn't written in the open.
    let Ok(key) = snapshots::data_key().await else { return Err(CraftyError::new(0, "KEYRING", t("This phone's keyring isn't answering."))) };
    let stored = snapshots::load(&key);
    let mut changed = vec![];
    let mut alerts = vec![];
    let (mut running, mut players, mut confirm_soon) = (0, 0i64, false);
    for (server, stats) in servers.iter().zip(results) {
        let Some(stats) = stats.filter(|s| s.running_reported) else { continue };
        let before = stored.get(&server.id).cloned();
        let mut now = snapshots::Snapshot { running: stats.running, crashed: stats.crashed, online: stats.online.unwrap_or(stats.players.len() as i64), players: stats.players.clone(), known: stats.players_known(), stopped: 0, was: false };
        if let Some((b, _)) = &before {
            let down = !now.running && !stats.waiting_start && !stats.updating;
            if down {
                now.stopped = b.stopped + 1;
                now.was = if b.stopped == 0 { b.running } else { b.was };
            }
        }
        if now.running {
            running += 1;
        }
        players += now.online;
        let differs = before.as_ref().map(|(b, sealed)| *b != now || !sealed).unwrap_or(true);
        if differs {
            changed.push((server.id.clone(), now.clone()));
        }
        let Some((before, _)) = before else { continue };
        if now.crashed && !before.crashed {
            if snapshots::claim_down(&server.id) {
                alerts.push(Alert::Server(server.id.clone(), f("{server} crashed", &[("server", &server.name)]), t("Crafty detected a crash").into()));
            }
        } else if !now.crashed && now.stopped == 1 && now.was {
            confirm_soon = true;
        } else if !now.crashed && now.stopped == 2 && now.was && snapshots::claim_down(&server.id) {
            alerts.push(Alert::Server(server.id.clone(), f("{server} stopped", &[("server", &server.name)]), t("The server is no longer running.").into()));
        }
        if player_servers.contains(&server.id) && before.running && now.running && before.known && now.known {
            let mut events: Vec<(String, bool)> = vec![];
            let mut already = vec![];
            let delta = if !before.players.is_empty() || !now.players.is_empty() {
                let joined: Vec<String> = now.players.iter().filter(|p| !before.players.contains(p)).cloned().collect();
                let left: Vec<String> = before.players.iter().filter(|p| !now.players.contains(p)).cloned().collect();
                for p in &joined {
                    events.push((p.clone(), true));
                }
                for p in &left {
                    events.push((p.clone(), false));
                }
                already.extend(joined.iter().cloned());
                already.extend(left.iter().cloned());
                (now.online - before.online) - (joined.len() as i64 - left.len() as i64)
            } else {
                now.online - before.online
            };
            if delta != 0 {
                // Names from the console's "joined the game" / "left the game" lines.
                let joined = delta > 0;
                let count = delta.unsigned_abs().min(5) as usize;
                let lines = api.logs(&server.id).await.unwrap_or_default();
                let mut names: Vec<String> = vec![];
                for line in lines.iter().rev().take(200) {
                    let marker = if joined { " joined the game" } else { " left the game" };
                    if let Some(p) = line.find(marker) {
                        let before_m = &line[..p];
                        let name: String = before_m.rsplit(|c: char| c == ' ' || c == ':' || c == ']').next().unwrap_or("").to_string();
                        if !name.is_empty() && name.len() <= 32 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.') && !already.contains(&name) && !names.contains(&name) {
                            names.push(name);
                        }
                    }
                    if names.len() >= count {
                        break;
                    }
                }
                while names.len() < count {
                    names.push(t("A player").into());
                }
                for n in names {
                    events.push((n, joined));
                }
            }
            for (p, joined) in events {
                alerts.push(Alert::Player(server.id.clone(), server.name.clone(), p, joined, Some(now.online)));
            }
        }
    }
    snapshots::store(&key, changed);
    Ok((Summary { servers: servers.len(), running, players, confirm_soon }, alerts))
}

/// A push said something happened to [event.server]: only notify when Crafty confirms it.
async fn handle_event(api: &Api, event: &PushEvent) -> Option<Alert> {
    let id = event.server_id.clone()?;
    let server = api.servers().await.ok()?.into_iter().find(|s| s.id == id)?;
    match event.event.as_str() {
        "crash_detected" => {
            let st = api.stats(&id).await.ok()?;
            (st.running_reported && (st.crashed || !st.running) && snapshots::claim_down(&id)).then(|| Alert::Server(id.clone(), f("{server} crashed", &[("server", &server.name)]), t("Crafty detected a crash").into()))
        }
        "stop_server" | "kill" => {
            // A restart sends a stop too: wait, and only alert when it stays down.
            tokio::time::sleep(Duration::from_secs(20)).await;
            let st = api.stats(&id).await.ok()?;
            if st.running_reported && !st.running && !st.waiting_start && !st.updating && snapshots::claim_down(&id) {
                let title = if event.event == "kill" { f("{server} was killed", &[("server", &server.name)]) } else { f("{server} stopped", &[("server", &server.name)]) };
                Some(Alert::Server(id.clone(), title, t("The server is no longer running.").into()))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Checks now (the timer, a push, or the settings). [event] is what a push said happened.
pub fn check_now(event: Option<PushEvent>) {
    check_now_then(event, || {});
}

/// Under this name refused.rs keeps that "Crafty refuses the sign-in" was said. It doesn't stop the checks: they find out when
/// it's over.
fn denied_key(p: &session::Panel) -> String {
    format!("{}|denied", p.id())
}

fn denied_said(p: &session::Panel) -> bool {
    refused::is(&denied_key(p), &p.sign_in)
}

/// Another login is saved: that Crafty refused the one before says nothing about it.
pub fn new_login() {
    withdraw("denied");
    withdraw("paused");
}

/// The saved login may go out once more; what was said stays said until a check worked again.
pub fn window_opens() {
    let said = session::active().filter(denied_said);
    refused::start_anew();
    if let Some(p) = said {
        refused::remember(&denied_key(&p), &p.sign_in);
    }
}

/// `check_now`, then `done` (also when there was nothing to check).
fn check_now_then(event: Option<PushEvent>, done: impl FnOnce() + 'static) {
    if !wanted() {
        done();
        return;
    }
    // Crafty signed this phone out, maybe in a process before this one: nothing goes out until someone signs in again.
    if session::active().is_some_and(|p| refused::is(&p.id(), &p.sign_in)) {
        PAUSED.with(|x| x.set(true));
        done();
        return;
    }
    if CHECKING.with(|c| c.replace(true)) {
        done();
        return;
    }
    LAST_CHECK.with(|c| c.set(now_ms()));
    rt::spawn_local(async move {
        let p = prefs::load();
        let result = rt::run(async move {
            let token = session::background_token().await;
            let Some(panel) = session::active() else { return None };
            let token = token?;
            let api = Api::new(&panel.url, Token::Fixed(token));
            let mut pre = None;
            if let Some(ev) = &event {
                pre = handle_event(&api, ev).await;
            }
            let result = check(api, p.player_alert_servers.clone()).await;
            if result.as_ref().is_err_and(|e| e.login_refused()) {
                refused::remember(&panel.id(), &panel.sign_in);
            }
            // Said once, until a check works again.
            let denied = match &result {
                Err(e) if e.access_denied() && !denied_said(&panel) => Some(true),
                Ok(_) if denied_said(&panel) => Some(false),
                _ => None,
            };
            match denied {
                Some(true) => refused::remember(&denied_key(&panel), &panel.sign_in),
                Some(false) => refused::forget(&denied_key(&panel)),
                None => {}
            }
            Some((result, pre, denied))
        })
        .await;
        CHECKING.with(|c| c.set(false));
        // Done once the notifications below are handed on.
        let _done = Finally(Some(Box::new(done)));
        let Some((result, pre, denied)) = result else { return };
        if denied == Some(true) {
            send("denied", t("Crafty refuses the sign-in"), Some(t("No server alerts meanwhile. Open the app to look.")), gio::NotificationPriority::High, &[]);
        } else if denied == Some(false) {
            withdraw("denied");
        }
        if let Some(Alert::Server(id, title, text)) = pre {
            server_alert(&id, &title, &text);
        }
        let p = prefs::load();
        match result {
            Ok((summary, alerts)) => {
                for a in alerts {
                    match a {
                        Alert::Server(id, title, text) => server_alert(&id, &title, &text),
                        Alert::Player(id, name, player, joined, online) => player_alert(&id, &name, &player, joined, online),
                    }
                }
                if summary.confirm_soon {
                    CONFIRM_AT.with(|c| c.set(now_ms() + 60_000));
                }
                if !p.push_only() {
                    let text = f(
                        "Watching {servers} · {running} · {players}",
                        &[("servers", &plural(summary.servers as i64, "{n} server", "{n} servers", &[])), ("running", &f("{n} running", &[("n", &summary.running)])), ("players", &plural(summary.players, "{n} player online", "{n} players online", &[]))],
                    );
                    status(&text);
                }
            }
            Err(e) if e.login_refused() => {
                // Crafty signed this phone out: alerts pause until someone signs in again.
                PAUSED.with(|x| x.set(true));
                withdraw("monitor");
                send("paused", t("Server alerts paused"), Some(t("Crafty signed this phone out. Open the app to sign in again.")), gio::NotificationPriority::High, &[]);
            }
            Err(e) => {
                if !p.push_only() {
                    // (A silent keyring says nothing about the panel.)
                    let said = if e.kind == "KEYRING" { e.message } else if e.access_denied() { t("Crafty refuses the sign-in").into() } else { f("Can't reach Crafty: {error}", &[("error", &e.message)]) };
                    status(&said);
                }
            }
        }
    });
}

/// Runs its function when dropped (at every way out of a check).
struct Finally(Option<Box<dyn FnOnce()>>);

impl Drop for Finally {
    fn drop(&mut self) {
        if let Some(f) = self.0.take() {
            f();
        }
    }
}

/// The monitor's quiet notification; only posted again when its text changes.
fn status(text: &str) {
    // While CraftyCtrl is on screen there's no need for it (and Phosh would show it as a banner).
    if crate::ui::window::Window::current().map(|w| w.widget().is_visible()).unwrap_or(false) {
        withdraw("monitor");
        STATUS_TEXT.with(|s| s.borrow_mut().clear());
        return;
    }
    let same = STATUS_TEXT.with(|s| *s.borrow() == text);
    if same {
        return;
    }
    STATUS_TEXT.with(|s| s.replace(text.to_string()));
    send("monitor", t("Server alerts on"), Some(text), gio::NotificationPriority::Low, &[(t("Turn off"), "app.alerts-off")]);
}

// ---------- Keep checking while the screen is off ----------

/// While the monitor runs with "Keep checking while the screen is off", logind is asked not to suspend.
fn sync_inhibit() {
    let p = prefs::load();
    let want = wanted() && !p.push_only() && p.alert_keep_awake;
    let have = INHIBIT.with(|i| i.borrow().is_some());
    if want == have {
        return;
    }
    if !want {
        INHIBIT.with(|i| i.replace(None));
        return;
    }
    rt::spawn_local(async {
        let Ok(conn) = gio::bus_get_future(gio::BusType::System).await else { return };
        let args = ("sleep", "CraftyCtrl", "Checking your Crafty servers for server alerts", "block").to_variant();
        let r = conn
            .call_with_unix_fd_list_future(Some("org.freedesktop.login1"), "/org/freedesktop/login1", "org.freedesktop.login1.Manager", "Inhibit", Some(&args), None, gio::DBusCallFlags::NONE, 5000, gio::UnixFDList::NONE)
            .await;
        if let Ok((_, Some(fds))) = r {
            INHIBIT.with(|i| i.replace(Some(fds)));
        }
    });
}

// ---------- Push through ntfy ----------

/// What a push said happened. [event] is Crafty's event name (start_server, stop_server, ...).
#[derive(Clone, Debug)]
pub struct PushEvent {
    pub event: String,
    pub server_id: Option<String>,
}

/// The webhook message Crafty sends (rendered with Jinja inside its Discord-style JSON).
pub const BODY_TEMPLATE: &str = "CRAFTYCTRL|{{ event_type }}|{{ server_id }}|{{ server_name }}";
pub const WEBHOOK_NAME: &str = "CraftyCtrl";
const TRIGGERS: [&str; 4] = ["start_server", "stop_server", "crash_detected", "kill"];
const BASIC_TRIGGERS: [&str; 2] = ["start_server", "stop_server"];

/// Finds CraftyCtrl's line in any string of a JSON body, or in plain text.
pub fn parse_push(content: &str) -> Option<PushEvent> {
    fn strings(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::String(s) => out.push(s.clone()),
            Value::Array(a) => a.iter().for_each(|x| strings(x, out)),
            Value::Object(o) => o.values().for_each(|x| strings(x, out)),
            _ => {}
        }
    }
    let mut texts = vec![];
    match serde_json::from_str::<Value>(content) {
        Ok(v) => strings(&v, &mut texts),
        Err(_) => texts.push(content.to_string()),
    }
    for t0 in texts {
        let Some(p) = t0.find("CRAFTYCTRL|") else { continue };
        let mut parts = t0[p + 11..].splitn(3, '|');
        let event = parts.next().unwrap_or("");
        let id = parts.next().unwrap_or("");
        if event.is_empty() || event.len() > 40 || !event.chars().all(|c| c.is_ascii_alphabetic() || c == '_') {
            continue;
        }
        if id.len() > 64 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            continue;
        }
        return Some(PushEvent { event: event.to_lowercase(), server_id: (!id.is_empty()).then(|| id.to_string()) });
    }
    None
}

/// The push address (treat it like a password): the ntfy server and CraftyCtrl's secret topic.
pub fn push_address() -> Option<String> {
    let p = prefs::load();
    (!p.ntfy_server.trim().is_empty() && !p.ntfy_topic.is_empty()).then(|| format!("{}/{}", p.ntfy_server.trim().trim_end_matches('/'), p.ntfy_topic))
}

pub fn new_topic() -> String {
    use rand::Rng;
    let chars: Vec<char> = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789".chars().collect();
    let mut r = rand::thread_rng();
    format!("craftyctrl{}", (0..20).map(|_| chars[r.gen_range(0..chars.len())]).collect::<String>())
}

#[derive(Clone, Debug, PartialEq)]
pub enum PushStatus {
    Off,
    Connecting,
    Connected,
    Failed(String),
}

pub fn push_status() -> PushStatus {
    if crate::ntfyctrl::in_use() {
        // NtfyCtrl holds the stream: its state, in the same words.
        let p = prefs::load();
        let Some((server, topic)) = push_address().and_then(|a| crate::ntfyctrl::split_endpoint(&a)).filter(|_| p.push_enabled && wanted()) else { return PushStatus::Off };
        return match crate::ntfyctrl::stream_state(&server, &topic).as_deref() {
            Some("connected") => PushStatus::Connected,
            Some("waiting") | Some("failed") => PushStatus::Failed("unreachable".into()),
            _ => PushStatus::Connecting,
        };
    }
    PUSH_STATUS.with(|s| s.borrow().clone())
}

fn sync_push() {
    let p = prefs::load();
    let want = if p.push_enabled && wanted() && !crate::ntfyctrl::in_use() { push_address() } else { None };
    let current = PUSH_TASK.with(|t0| t0.borrow().as_ref().map(|(a, _)| a.clone()));
    if want == current {
        return;
    }
    PUSH_TASK.with(|t0| t0.replace(None));
    let Some(addr) = want else {
        PUSH_STATUS.with(|s| s.replace(PushStatus::Off));
        return;
    };
    PUSH_STATUS.with(|s| s.replace(PushStatus::Connecting));
    let (tx, rx) = async_channel::unbounded::<Result<Option<String>, String>>();
    let url = format!("{addr}/json");
    let handle = rt::rt().spawn(async move {
        let http = reqwest::Client::builder().referer(false).connect_timeout(Duration::from_secs(15)).user_agent(concat!("CraftyCtrl/", env!("CARGO_PKG_VERSION"))).use_preconfigured_tls(crate::api::tls::config(None)).build();
        let Ok(http) = http else { return };
        let mut wait = 5u64;
        loop {
            match http.get(&url).send().await {
                Ok(resp) if resp.status().is_success() => {
                    let _ = tx.send(Ok(None)).await;
                    wait = 5;
                    use futures_util::StreamExt;
                    let mut stream = resp.bytes_stream();
                    let mut buf = Vec::new();
                    while let Ok(Some(chunk)) = tokio::time::timeout(Duration::from_secs(120), stream.next()).await {
                        let Ok(chunk) = chunk else { break };
                        buf.extend_from_slice(&chunk);
                        while let Some(pos) = buf.iter().position(|b| *b == b'\n') {
                            let line: Vec<u8> = buf.drain(..=pos).collect();
                            if let Ok(v) = serde_json::from_slice::<Value>(&line) {
                                if v.get("event").and_then(|e| e.as_str()) == Some("message") {
                                    let msg = v.get("message").and_then(|m| m.as_str()).unwrap_or("").chars().take(64 * 1024).collect::<String>();
                                    let _ = tx.send(Ok(Some(msg))).await;
                                }
                            }
                        }
                    }
                }
                Ok(resp) => {
                    let _ = tx.send(Err(resp.status().to_string())).await;
                }
                Err(e) => {
                    let _ = tx.send(Err(crate::plain::error(&e))).await;
                }
            }
            tokio::time::sleep(Duration::from_secs(wait)).await;
            wait = (wait * 2).min(300);
        }
    });
    PUSH_TASK.with(|t0| t0.replace(Some((addr, rt::TaskGuard::from_handle(handle)))));
    rt::spawn_local(async move {
        while let Ok(m) = rx.recv().await {
            match m {
                Ok(None) => {
                    PUSH_STATUS.with(|s| s.replace(PushStatus::Connected));
                }
                Ok(Some(msg)) => {
                    PUSH_STATUS.with(|s| s.replace(PushStatus::Connected));
                    // Whatever arrived, check the servers now; the event only says where to look first.
                    check_now(parse_push(&msg));
                }
                Err(e) => {
                    PUSH_STATUS.with(|s| s.replace(PushStatus::Failed(e)));
                }
            }
        }
    });
}

fn webhook_fields(endpoint: &str, triggers: &[&str]) -> Value {
    json!({"webhook_type": "Discord", "name": WEBHOOK_NAME, "url": endpoint, "bot_name": WEBHOOK_NAME, "trigger": triggers, "body": BODY_TEMPLATE, "enabled": true})
}

/// Creates CraftyCtrl's webhook on every server, or updates the one it made before. (done, total, first error)
pub async fn set_up_webhooks(api: Api, endpoint: String) -> Result<(usize, usize, Option<String>), CraftyError> {
    let servers = api.servers().await?;
    let mut done = 0;
    let mut error = None;
    for s in &servers {
        let existing = api.webhooks(&s.id).await.unwrap_or_default().into_iter().find(|(_, o)| crate::api::models::s(o, "name").as_deref() == Some(WEBHOOK_NAME)).and_then(|(id, _)| id);
        let put = |fields: Value| {
            let (api, sid, hid) = (api.clone(), s.id.clone(), existing.clone());
            async move {
                match hid {
                    Some(h) => api.update_webhook(&sid, &h, fields).await,
                    None => api.create_webhook(&sid, fields).await,
                }
            }
        };
        let r = match put(webhook_fields(&endpoint, &TRIGGERS)).await {
            Err(e) if e.code == 400 => put(webhook_fields(&endpoint, &BASIC_TRIGGERS)).await,
            other => other,
        };
        match r {
            Ok(()) => done += 1,
            Err(e) => {
                if error.is_none() {
                    error = Some(e.message);
                }
            }
        }
    }
    Ok((done, servers.len(), error))
}

// ---------- Start, stop and backup progress ----------

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Start,
    Stop,
    Backup,
}

/// Follows [kind] on the server until it's done, failed or the time limit passed, as a notification.
pub fn watch(api: Api, server_id: String, name: String, kind: Kind, backup_id: Option<String>) {
    let key = format!("progress:{server_id}:{}", if kind == Kind::Backup { "backup" } else { "power" });
    let generation = PROGRESS.with(|p| {
        let mut m = p.borrow_mut();
        let g = m.get(&key).copied().unwrap_or(0) + 1;
        m.insert(key.clone(), g);
        g
    });
    let alive = {
        let key = key.clone();
        move || PROGRESS.with(|p| p.borrow().get(&key).copied() == Some(generation))
    };
    let post = {
        let key = key.clone();
        move |title: &str, text: Option<&str>| send(&key, title, text, gio::NotificationPriority::Low, &[])
    };
    rt::spawn_local(async move {
        if kind != Kind::Backup {
            let start = kind == Kind::Start;
            post(&if start { f("Starting {server}…", &[("server", &name)]) } else { f("Stopping {server}…", &[("server", &name)]) }, None);
            let deadline = now_ms() + 5 * 60_000;
            glib::timeout_future(Duration::from_millis(1500)).await;
            while now_ms() < deadline {
                if !alive() {
                    return;
                }
                let (a, id) = (api.clone(), server_id.clone());
                if let Ok(st) = rt::run(async move { a.stats(&id).await }).await {
                    if st.crashed {
                        post(&f("{server} crashed", &[("server", &name)]), None);
                        return;
                    }
                    let done = if start { st.running && !st.waiting_start } else { !st.running && !st.waiting_start };
                    if done {
                        post(&if start { f("{server} is running", &[("server", &name)]) } else { f("{server} has stopped", &[("server", &name)]) }, None);
                        return;
                    }
                }
                glib::timeout_future(Duration::from_secs(2)).await;
            }
            post(&if start { f("{server} is still starting", &[("server", &name)]) } else { f("{server} is still stopping", &[("server", &name)]) }, Some(t("Open CraftyCtrl to see how it went.")));
            return;
        }
        // A backup: the percent comes over the server page's WebSocket.
        let profile = |api: Api, id: String, bid: Option<String>| async move {
            rt::run(async move {
                let list = api.backups(&id).await.ok()?;
                list.iter().find(|b| bid.is_some() && b.id == bid).or_else(|| list.iter().find(|b| b.is_default)).cloned().or_else(|| (list.len() == 1).then(|| list[0].clone()))
            })
            .await
        };
        let failed_before = profile(api.clone(), server_id.clone(), backup_id.clone()).await.map(|b| b.failed()).unwrap_or(false);
        let working = f("Backing up {server}…", &[("server", &name)]);
        post(&working, None);
        let percent: std::rc::Rc<Cell<Option<i32>>> = std::rc::Rc::new(Cell::new(None));
        let finished = std::rc::Rc::new(Cell::new(false));
        let live = crate::ui::live::Live::new(api.clone(), Some(server_id.clone()));
        {
            let (percent, finished) = (percent.clone(), finished.clone());
            live.set_handler(move |ev| {
                if let crate::api::socket::SocketEvent::Event(name, data) = ev {
                    if name == "backup_status" {
                        if let Some(p) = data.get("percent").and_then(|p| p.as_f64().or_else(|| p.as_str().and_then(|x| x.parse().ok()))) {
                            percent.set(Some(p.clamp(0.0, 100.0) as i32));
                            if p >= 100.0 {
                                finished.set(true);
                            }
                        }
                    }
                }
            });
        }
        live.start();
        let deadline = now_ms() + 60 * 60_000;
        let mut shown: Option<i32> = None;
        let mut saw = false;
        let mut quiet = 0;
        while now_ms() < deadline && !finished.get() {
            if !alive() {
                return;
            }
            glib::timeout_future(Duration::from_secs(2)).await;
            if let Some(p) = percent.get() {
                if Some(p) != shown && !finished.get() {
                    shown = Some(p);
                    saw = true;
                    post(&working, Some(&format!("{p}%")));
                }
            }
            if !saw {
                quiet += 1;
                if quiet >= 30 && quiet % 15 == 0 && !failed_before && profile(api.clone(), server_id.clone(), backup_id.clone()).await.map(|b| b.failed()).unwrap_or(false) {
                    finished.set(true);
                }
            }
        }
        live.stop();
        if !finished.get() {
            post(&f("The backup of {server} is still running", &[("server", &name)]), Some(t("Open CraftyCtrl to see how it went.")));
            return;
        }
        glib::timeout_future(Duration::from_secs(2)).await;
        match profile(api.clone(), server_id.clone(), backup_id.clone()).await.filter(|b| b.failed()) {
            Some(b) => post(&f("The backup of {server} failed", &[("server", &name)]), b.status_message.as_deref()),
            None => post(&f("The backup of {server} is finished", &[("server", &name)]), None),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::parse_push;

    #[test]
    fn reads_craftys_push() {
        let id = "0f8fad5b-d9cb-469f-a165-70867728950e";
        for text in [format!("CRAFTYCTRL|crash_detected|{id}|My | server"), format!(r#"{{"username":"x","embeds":[{{"description":"CRAFTYCTRL|Crash_Detected|{id}|My server"}}]}}"#)] {
            let e = parse_push(&text).unwrap();
            assert_eq!((e.event.as_str(), e.server_id.as_deref()), ("crash_detected", Some(id)));
        }
        assert_eq!(parse_push("CRAFTYCTRL|kill||").unwrap().server_id, None);
        for bad in ["", "hello", "CRAFTYCTRL|", "CRAFTYCTRL|stop server|x|y", "CRAFTYCTRL|kill|../../x|y"] {
            assert!(parse_push(bad).is_none(), "{bad}");
        }
    }
}
