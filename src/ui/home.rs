// SPDX-License-Identifier: GPL-3.0-only
//! Home (ServerListScreen.kt): Servers and Host as tabs on the floating tab bar. Live stats come
//! over Crafty's dashboard WebSocket while the list is on screen, with a refresh on a timer as well.
//! Broadcast (a chat message to every running server) and the profile picture sit at the top right.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use adw::prelude::*;

use crate::api::models::*;
use crate::api::socket::SocketEvent;
use crate::api::Api;
use crate::i18n::{f, plural, t};
use crate::rt;
use crate::ui::ctrl::*;
use crate::ui::live::Live;
use crate::ui::widgets::*;
use crate::ui::window::Window;

#[derive(Clone)]
pub struct Row {
    pub summary: ServerSummary,
    pub stats: Option<ServerStats>,
}

struct State {
    win: Window,
    api: Api,
    rows: RefCell<Vec<Row>>,
    loading: Cell<bool>,
    error: RefCell<Option<String>>,
    /// Crafty refuses the login itself.
    denied: Cell<bool>,
    /// The login is gone from the keyring.
    no_login: Cell<bool>,
    host: RefCell<Option<HostStats>>,
    host_error: RefCell<Option<String>>,
    host_denied: Cell<bool>,
    fallback_versions: RefCell<HashMap<String, Option<String>>>,
    live: Rc<Live>,
    last_socket: Cell<i64>,
    last_rest: Cell<i64>,
    refreshing: Cell<bool>,
    render: RefCell<Vec<Box<dyn Fn()>>>,
}

fn now_ms() -> i64 {
    gtk::glib::monotonic_time() / 1000
}

impl State {
    fn rerender(&self) {
        // Taken out while they run: a render may add another one without a panic.
        let list = self.render.take();
        for r in list.iter() {
            r();
        }
        let added = self.render.replace(list);
        self.render.borrow_mut().extend(added);
    }

    fn running(&self) -> usize {
        self.rows.borrow().iter().filter(|r| r.stats.as_ref().map(|s| s.running).unwrap_or(false)).count()
    }

    /// Servers and host side by side. While the socket delivers both, the timer only asks every 15 s.
    fn refresh(self: &Rc<Self>, force: bool) {
        let now = now_ms();
        if !force && self.live.is_open() && now - self.last_socket.get() < 20_000 && now - self.last_rest.get() < 15_000 {
            return;
        }
        if self.refreshing.replace(true) {
            return;
        }
        self.last_rest.set(now);
        let (me, api) = (self.clone(), self.api.clone());
        if force {
            // Asked for by hand: the account may have been given access since.
            self.host_denied.set(false);
        }
        let denied = self.host_denied.get();
        rt::spawn_local(async move {
            let api2 = api.clone();
            let host = rt::run(async move { if denied { None } else { Some(api2.host_stats().await) } });
            let api3 = api.clone();
            let servers = rt::run(async move {
                let list = api3.servers().await?;
                let futs: Vec<_> = list.iter().map(|s| api3.stats(&s.id)).collect();
                let stats = crate::rt::join_limited(futs).await;
                Ok::<_, crate::api::CraftyError>(list.into_iter().zip(stats.into_iter().map(|r| r.ok())).collect::<Vec<_>>())
            });
            let (host, servers) = futures_util::join!(host, servers);
            match host {
                Some(Ok(h)) => {
                    me.host.replace(Some(h));
                    me.host_error.replace(None);
                }
                Some(Err(e)) => {
                    if e.code == 400 || e.code == 403 || e.kind == "HOST_STATS" {
                        me.host_denied.set(true);
                    }
                    me.host_error.replace(Some(e.message));
                }
                None => {}
            }
            match servers {
                Ok(list) => {
                    let missing: Vec<ServerSummary> = {
                        let fb = me.fallback_versions.borrow();
                        list.iter().filter(|(s, st)| st.as_ref().and_then(|x| x.version.clone()).is_none() && !fb.contains_key(&s.id)).map(|(s, _)| s.clone()).collect()
                    };
                    me.set_rows(list);
                    me.error.replace(None);
                    me.denied.set(false);
                    me.no_login.set(false);
                    me.loading.set(false);
                    me.rerender();
                    if !missing.is_empty() {
                        let api4 = api.clone();
                        let found = rt::run(async move {
                            let futs: Vec<_> = missing.iter().map(|s| api4.version_fallback(&s.id, s.executable.as_deref())).collect();
                            let v = crate::rt::join_limited(futs).await;
                            missing.into_iter().map(|s| s.id).zip(v).collect::<Vec<_>>()
                        })
                        .await;
                        {
                            let mut fb = me.fallback_versions.borrow_mut();
                            for (id, v) in found {
                                fb.insert(id, v);
                            }
                        }
                        let rows: Vec<(ServerSummary, Option<ServerStats>)> = me.rows.borrow().iter().map(|r| (r.summary.clone(), r.stats.clone())).collect();
                        me.set_rows(rows);
                    }
                }
                Err(e) => {
                    me.denied.set(e.access_denied());
                    me.no_login.set(e.no_login());
                    me.error.replace(Some(e.message));
                }
            }
            me.loading.set(false);
            me.refreshing.set(false);
            me.rerender();
        });
    }

    fn set_rows(&self, list: Vec<(ServerSummary, Option<ServerStats>)>) {
        let fb = self.fallback_versions.borrow();
        let rows = list
            .into_iter()
            .map(|(summary, st)| {
                let stats = st.map(|mut s| {
                    if s.version.is_none() {
                        s.version = fb.get(&summary.id).cloned().flatten();
                    }
                    s
                });
                Row { summary, stats }
            })
            .collect();
        self.rows.replace(rows);
    }

    fn on_socket(&self, ev: SocketEvent) {
        let SocketEvent::Event(name, data) = ev else { return };
        match name.as_str() {
            "update_server_status" => {
                let Some(list) = data.as_array() else { return };
                let updates: HashMap<String, Obj> = list.iter().filter_map(|o| o.as_object()).filter_map(|o| s(o, "id").map(|id| (id, o.clone()))).collect();
                if updates.is_empty() {
                    return;
                }
                let mut changed = false;
                {
                    let fb = self.fallback_versions.borrow();
                    for row in self.rows.borrow_mut().iter_mut() {
                        if let Some(o) = updates.get(&row.summary.id) {
                            let mut m = ServerStats::merged(row.stats.as_ref(), o);
                            if m.version.is_none() {
                                m.version = fb.get(&row.summary.id).cloned().flatten();
                            }
                            row.stats = Some(m);
                            changed = true;
                        }
                    }
                }
                if changed {
                    self.last_socket.set(now_ms());
                    self.rerender();
                }
            }
            "update_host_stats" => {
                if self.host_denied.get() {
                    return;
                }
                let Some(o) = data.as_object() else { return };
                let h = HostStats::merged(self.host.borrow().as_ref(), o);
                if h.is_empty() {
                    return;
                }
                self.host.replace(Some(h));
                self.host_error.replace(None);
                self.rerender();
            }
            _ => {}
        }
    }
}

/// "2d 4h", "6h 12m", "8m" since [started].
pub fn uptime_short(started: &str) -> Option<String> {
    let st = parse_timestamp(Some(started))?;
    let mins = ((gtk::glib::real_time() / 1000 - st) / 60_000).max(0);
    let (d, h, m) = (mins / 1440, (mins % 1440) / 60, mins % 60);
    Some(if d > 0 {
        f("{d}d {h}h", &[("d", &d), ("h", &h)])
    } else if h > 0 {
        f("{h}h {m}m", &[("h", &h), ("m", &m)])
    } else {
        f("{m}m", &[("m", &m)])
    })
}

pub fn players_text(online: Option<i64>, max: Option<i64>) -> String {
    match (online, max) {
        (None, _) => "—".into(),
        (Some(o), Some(m)) if m > 0 => format!("{o} / {m}"),
        (Some(o), _) => o.to_string(),
    }
}

fn used_of(used: Option<&str>, total: Option<&str>) -> Option<String> {
    match (used, total) {
        (Some(u), Some(t0)) => Some(f("{used} of {total}", &[("used", &u), ("total", &t0)])),
        (u, t0) => u.or(t0).map(str::to_string),
    }
}

fn server_row(row: &Row, lr: &ListRow) {
    let s = row.stats.as_ref();
    let live = s.map(|x| matches!(x.state(), ServerState::Running | ServerState::Starting)).unwrap_or(false);
    let mut meta: Vec<String> = vec![];
    if let Some(v) = s.and_then(|x| x.version.clone()).or_else(|| pretty_type(&row.summary.kind)) {
        meta.push(v);
    }
    match s {
        None => meta.push(t("Stats unavailable").into()),
        Some(x) if live && x.players_known() => meta.push(format!("{} {}", t("Players"), players_text(x.online, x.max))),
        Some(x) if live => {
            if let Some(c) = x.cpu {
                meta.push(format!("CPU {c:.0}%"));
            }
        }
        _ => {}
    }
    if live {
        if let Some(m) = s.and_then(|x| x.mem.clone()) {
            meta.push(m.replace(' ', ""));
        }
    }
    let port = row.summary.port.map(|p| format!(":{p}")).unwrap_or_else(|| row.summary.id.chars().take(4).collect());
    let state = s.map(|x| x.state());
    lr.set(&row.summary.name, &port, &meta.join(" · "), state.map(|x| x.label()).unwrap_or(t("Unknown")), ServerState::class(state));
}

pub fn page(win: &Window) -> adw::NavigationPage {
    let api = win.api();
    let st = Rc::new(State {
        win: win.clone(),
        live: Live::new(api.clone(), None),
        api,
        rows: RefCell::new(vec![]),
        loading: Cell::new(true),
        error: RefCell::new(None),
        denied: Cell::new(false),
        no_login: Cell::new(false),
        host: RefCell::new(None),
        host_error: RefCell::new(None),
        host_denied: Cell::new(false),
        fallback_versions: RefCell::new(HashMap::new()),
        last_socket: Cell::new(0),
        last_rest: Cell::new(0),
        refreshing: Cell::new(false),
        render: RefCell::new(vec![]),
    });
    {
        let w = Rc::downgrade(&st);
        st.live.set_handler(move |ev| {
            if let Some(me) = w.upgrade() {
                me.on_socket(ev);
            }
        });
    }
    let stack = adw::ViewStack::new();
    // (Each tab as wide as it needs to be, not as the widest of them.)
    stack.set_hhomogeneous(false);
    stack.set_vhomogeneous(false);
    let servers = servers_tab(&st);
    servers.add_css_class("tab-content");
    stack.add_titled_with_icon(&servers, Some("servers"), t("Servers"), "crafty-servers-symbolic");
    let host = host_tab(&st);
    host.add_css_class("tab-content");
    stack.add_titled_with_icon(&host, Some("host"), t("Host"), "crafty-host-symbolic");

    let bar = tab_bar(&stack, &[("servers", t("Servers"), "crafty-servers-symbolic"), ("host", t("Host"), "crafty-host-symbolic")]);
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&stack));
    // The bar floats over the list with the list blurred behind it (blurbar.rs), like Android's Haze
    // on the server list (ServerListScreen.kt).
    let bar_blur = crate::ui::blurbar::BlurBar::new(&bar, &stack, 999.0, false);
    bar_blur.set_halign(gtk::Align::Center);
    bar_blur.set_valign(gtk::Align::End);
    overlay.add_overlay(&bar_blur);
    crate::ui::room::bar(win.widget(), &bar_blur);
    if let Ok(tab) = crate::test_env("CRAFTYCTRL_TAB") {
        stack.set_visible_child_name(&tab);
    }
    // CRAFTYCTRL_TEST_FRAMES=12 (testhooks builds): after 12 s, scrolls the open tab's list for 4 s and prints
    // the frame times.
    #[cfg(feature = "testhooks")]
    crate::ui::frametest::schedule(&stack, "CRAFTYCTRL_TEST_FRAMES");
    // CRAFTYCTRL_TEST_SOAK=<secs> (testhooks builds): every few seconds the next tab or screen, for long runs.
    #[cfg(feature = "testhooks")]
    {
        use crate::ui::soak::Step;
        let mut steps: Vec<Step> = vec![];
        for tab in ["servers", "host"] {
            let s = stack.clone();
            steps.push((tab, std::rc::Rc::new(move || s.set_visible_child_name(tab))));
        }
        for p in ["you", "settings", "users", "roles", "audit", "server:00000001-0000-4000-8000-000000000000", "manage:properties:00000001-0000-4000-8000-000000000000", "manage:players:00000001-0000-4000-8000-000000000000", "manage:logs:00000001-0000-4000-8000-000000000000"] {
            let w = win.clone();
            steps.push((p, std::rc::Rc::new(move || crate::ui::you::open_named(&w, p))));
        }
        crate::ui::soak::start(win.widget(), "CRAFTYCTRL_TEST_SOAK", "CRAFTYCTRL_TEST_FONT", steps);
    }
    let page = adw::NavigationPage::builder().title("CraftyCtrl").tag("home").child(&overlay).build();
    // Live stats while the list is on screen.
    {
        let s2 = st.clone();
        page.connect_shown(move |_| {
            s2.live.start();
            s2.refresh(true);
        });
        let s3 = st.clone();
        page.connect_hidden(move |_| s3.live.stop());
    }
    {
        let s2 = st.clone();
        poll_while_visible(&overlay, || refresh_ms().max(3000), move || s2.refresh(false));
    }
    {
        let s2 = Rc::downgrade(&st);
        crate::ui::ctrl::live_only_on_screen(win.widget(), &overlay, &st.live, move || {
            if let Some(s) = s2.upgrade() {
                s.refresh(true);
            }
        });
    }
    {
        let s2 = Rc::downgrade(&st);
        win.on_unlock(move || match s2.upgrade() {
            Some(s) => {
                s.live.start();
                s.refresh(true);
                true
            }
            None => false,
        });
    }
    st.live.start();
    st.refresh(true);
    page
}

fn top_bar(st: &Rc<State>, broadcast: bool) -> gtk::Box {
    let mut actions: Vec<gtk::Widget> = vec![];
    if broadcast {
        let s2 = st.clone();
        actions.push(icon_button("crafty-broadcast-symbolic", t("Broadcast"), move || broadcast_dialog(&s2)).upcast());
        // "New server" sits here, not on a floating button: that one covered the servers' state in
        // the list (and stayed on the "Can't reach Crafty" page).
        let w = st.win.clone();
        actions.push(icon_button("list-add-symbolic", t("New server"), move || crate::ui::create::open(&w)).upcast());
    }
    let w = st.win.clone();
    actions.push(avatar_button(&st.win, move || w.push(&crate::ui::you::page(&w))));
    main_top_bar(&actions)
}

fn servers_tab(st: &Rc<State>) -> gtk::ScrolledWindow {
    let col = vbox(0);
    col.set_margin_start(20);
    col.set_margin_end(20);
    col.set_margin_top(8);
    col.set_margin_bottom(84);
    col.append(&top_bar(st, true));
    let host = st.win.panel().map(|p| p.host()).unwrap_or_default();
    let not_encrypted = crate::data::trust::is_http(&st.api.base_url);
    let hd = header(t("Panel · online"), t("Servers"), &host);
    col.append(&hd.root);
    let body = vbox(10);
    col.append(&body);
    let sw = scrolled(&col);
    {
        let s2 = st.clone();
        crate::ui::pull::on_pull(&sw, move || s2.refresh(true));
    }
    let rows: Rc<RefCell<Vec<(String, ListRow)>>> = Rc::new(RefCell::new(vec![]));
    // The ring stays from one refresh to the next, so it moves to the new value instead of starting over.
    let hero = ring_hero(t("Players online"));
    // The rows stay where they are from one refresh to the next: taking them out and putting them back
    // lost a tap that was going on just then, and laid the whole page out again every time.
    let (above, list_box) = (vbox(10), vbox(0));
    let (figures, problem) = (Slot::new(), Slot::new());
    let top = vbox(10);
    top.set_margin_bottom(12);
    top.append(&hero.root);
    top.append(&figures.root);
    above.append(&top);
    above.append(&problem.root);
    let head = hbox(8);
    head.set_margin_top(12);
    head.set_margin_bottom(6);
    let l = gtk::Label::new(Some(t("Servers")));
    l.add_css_class("list-head");
    l.set_xalign(0.0);
    l.set_hexpand(true);
    head.append(&l);
    let running = gtk::Label::new(None);
    running.add_css_class("status-text");
    running.add_css_class("dim-label");
    // (Large text: two lines, rather than a page wider than the screen.)
    running.set_wrap(true);
    running.set_natural_wrap_mode(gtk::NaturalWrapMode::None);
    running.set_xalign(1.0);
    running.set_justify(gtk::Justification::Right);
    head.append(&running);
    above.append(&head);
    let me = Rc::downgrade(st);
    let render = move || {
        let Some(st) = me.upgrade() else { return };
        let list = st.rows.borrow().clone();
        let err = st.error.borrow().clone();
        // (A refusal is an answer: the panel is there.)
        hd.label.set_label(&(if err.is_some() && list.is_empty() && !st.denied.get() { t("Panel · unreachable") } else { t("Panel · online") }));
        let mut sub = vec![host.clone()];
        if not_encrypted {
            sub.push(t("Not encrypted (HTTP)").into());
        }
        if !list.is_empty() {
            sub.push(plural(list.len() as i64, "{n} server", "{n} servers", &[]));
        }
        hd.subtitle.set_label(&sub.join(" · "));
        if list.is_empty() {
            // Kept for the next list, so not handed to `clear`.
            if above.parent().is_some() {
                body.remove(&above);
                body.remove(&list_box);
                clear(&list_box);
                rows.borrow_mut().clear();
            }
            clear(&body);
        }
        if let (Some(e), true) = (&err, list.is_empty()) {
            let s2 = st.clone();
            let (denied, no_login) = (st.denied.get(), st.no_login.get());
            let state = empty_state("network-offline-symbolic", if no_login { t("Sign in again") } else if denied { t("Crafty refuses the sign-in") } else { t("Can't reach Crafty") }, e, Some((t("Retry"), Rc::new(move || s2.refresh(true)))));
            let state = as_tall_as_text(state); // (its last button was out of sight in large text)
            if denied || no_login {
                // Inside the state, under "Retry": below it the two lay over each other at large text.
                let both = vbox(10);
                if let Some(retry) = state.child() {
                    state.set_child(gtk::Widget::NONE);
                    both.append(&retry);
                }
                both.append(&sign_in_again(&st.win));
                state.set_child(Some(&both));
            }
            body.append(&state);
            rows.borrow_mut().clear();
            return;
        }
        if st.loading.get() && list.is_empty() {
            body.append(&spinner());
            return;
        }
        if list.is_empty() {
            body.append(&as_tall_as_text(empty_state("crafty-servers-symbolic", t("No servers yet"), t("This account can't see any servers. Check its role in Crafty, or create one."), None)));
            return;
        }
        if above.parent().is_none() {
            clear(&body);
            body.append(&above);
            body.append(&list_box);
        }
        overview(&st, &hero, &figures);
        let denied = st.denied.get() || st.no_login.get();
        problem.show(format!("{denied} {}", err.as_deref().unwrap_or("")), |b| {
            if let Some(e) = &err {
                let s2 = st.clone();
                b.append(&error_banner(e, Some(Rc::new(move || s2.refresh(true)))));
                if denied {
                    b.append(&sign_in_again(&st.win));
                }
            }
        });
        running.set_label(&f("{running} / {total} running", &[("running", &st.running()), ("total", &list.len())]).to_uppercase());
        let mut cache = rows.borrow_mut();
        if cache.len() == list.len() && cache.iter().zip(&list).all(|((id, _), row)| *id == row.summary.id) {
            for ((_, lr), row) in cache.iter().zip(&list) {
                server_row(row, lr);
            }
            return;
        }
        clear(&list_box);
        let mut next = vec![];
        for row in &list {
            let lr = match cache.iter().position(|(id, _)| *id == row.summary.id) {
                Some(i) => cache.remove(i).1,
                None => {
                    let (w, id, name) = (st.win.clone(), row.summary.id.clone(), row.summary.name.clone());
                    list_row(move || crate::ui::server::open(&w, &id, &name))
                }
            };
            server_row(row, &lr);
            list_box.append(&lr.root);
            next.push((row.summary.id.clone(), lr));
        }
        *cache = next;
    };
    render_when_seen(st, &sw, render);
    sw
}

/// Renders a tab now, after every answer while it is on screen, and when it comes back on screen.
fn render_when_seen(st: &Rc<State>, sw: &gtk::ScrolledWindow, render: impl Fn() + 'static) {
    render();
    let render = gently(Rc::new(render));
    let (r, weak) = (render.clone(), sw.downgrade());
    st.render.borrow_mut().push(Box::new(move || {
        if weak.upgrade().is_some_and(|w| w.is_mapped()) {
            r();
        }
    }));
    sw.connect_map(move |_| render());
}

/// A part of a page that is only built again when what it shows (`key`) has changed. Taking a whole
/// page apart every few seconds, for one new figure, laid it out and drew it again each time.
struct Slot {
    root: gtk::Box,
    key: RefCell<Option<String>>,
}

impl Slot {
    fn new() -> Slot {
        Slot { root: vbox(10), key: RefCell::new(None) }
    }

    fn show(&self, key: String, build: impl FnOnce(&gtk::Box)) {
        if self.key.borrow().as_ref() == Some(&key) {
            return;
        }
        clear(&self.root);
        build(&self.root);
        self.root.set_visible(self.root.first_child().is_some());
        self.key.replace(Some(key));
    }
}

/// Players online as the ring, then memory and storage (in `slot`, under the ring).
fn overview(st: &Rc<State>, hero: &RingHero, slot: &Slot) {
    let rows = st.rows.borrow();
    let live: Vec<&ServerStats> = rows.iter().filter_map(|r| r.stats.as_ref().filter(|s| s.running)).collect();
    let players: i64 = live.iter().map(|s| s.online.unwrap_or(0)).sum();
    let max: i64 = live.iter().map(|s| s.max.unwrap_or(0)).sum();
    let h = st.host.borrow().clone();
    hero.ring.set(if max > 0 { players as f64 / max as f64 } else { 0.0 }, &players.to_string(), (max > 0).then(|| format!("/{max}")).as_deref());
    hero.set_line(Some(&format!("{} {}/{}", t("Servers running"), live.len(), rows.len())));
    hero.set_sub(h.as_ref().and_then(|h| h.cpu_percent).map(|c| format!("CPU {c:.0}%")).as_deref());
    slot.show(format!("{h:?}", h = h.as_ref().map(|h| (h.mem_percent.map(|p| p.round()), &h.mem_used, &h.mem_total, &h.disks))), |b| {
        let Some(h) = h else { return };
        if h.mem_percent.is_some() || !h.disks.is_empty() {
            let row = hbox(10);
            row.set_homogeneous(true);
            if let Some(mp) = h.mem_percent {
                let m = metric(t("Memory"), false);
                let unit = h.mem_total.as_ref().map(|t0| format!(" / {t0}")).or_else(|| h.mem_used.is_none().then(|| "%".to_string()));
                m.set(&h.mem_used.clone().unwrap_or_else(|| format!("{mp:.0}")), unit.as_deref(), Some(mp / 100.0), None);
                row.append(&m.root);
            }
            if let Some(stt) = h.storage_total() {
                let m = metric(t("Storage"), false);
                m.set(&size_text(stt.used), Some(&format!(" / {}", size_text(stt.total))), Some(stt.percent() / 100.0), None);
                row.append(&m.root);
            } else if let Some(d) = h.disks.first() {
                let m = metric(t("Storage"), false);
                let unit = d.total.as_ref().map(|t0| format!(" / {t0}")).or_else(|| (d.used.is_none() && d.percent.is_some()).then(|| "%".to_string()));
                m.set(&d.used.clone().or_else(|| d.percent.map(|p| format!("{p:.0}"))).unwrap_or_else(|| "—".into()), unit.as_deref(), d.percent.map(|p| p / 100.0), None);
                row.append(&m.root);
            }
            b.append(&row);
        }
    });
}

fn host_tab(st: &Rc<State>) -> gtk::ScrolledWindow {
    let col = vbox(0);
    col.set_margin_start(20);
    col.set_margin_end(20);
    col.set_margin_top(8);
    col.set_margin_bottom(84);
    col.append(&top_bar(st, false));
    let host = st.win.panel().map(|p| p.host()).unwrap_or_default();
    let hd = header(t("Host · live"), t("Host"), &host);
    col.append(&hd.root);
    let body = vbox(10);
    col.append(&body);
    let sw = scrolled(&col);
    {
        let s2 = st.clone();
        crate::ui::pull::on_pull(&sw, move || s2.refresh(true));
    }
    let hero = ring_hero(t("CPU load"));
    let content = vbox(10);
    content.append(&hero.root);
    let two = hbox(10);
    two.set_homogeneous(true);
    let (on, players) = (metric(t("Servers running"), false), metric(t("Players online"), false));
    two.append(&on.root);
    two.append(&players.root);
    content.append(&two);
    let (system, total, storage, machine) = (Slot::new(), Slot::new(), Slot::new(), Slot::new());
    for s in [&system, &total, &storage, &machine] {
        content.append(&s.root);
    }
    let me = Rc::downgrade(st);
    let render = move || {
        let Some(st) = me.upgrade() else { return };
        let h = st.host.borrow().clone();
        let herr = st.host_error.borrow().clone();
        let sub = match (&h, &herr) {
            (Some(_), Some(_)) => t("Offline · showing last data").to_string(),
            (None, Some(_)) => host.clone(),
            (None, None) => t("Loading…").to_string(),
            (Some(h), None) => {
                let mut v = vec![host.clone()];
                if let Some(c) = h.cpu_cores {
                    v.push(plural(c, "{n} core", "{n} cores", &[]));
                }
                v.push(t("live").into());
                v.join(" · ")
            }
        };
        hd.subtitle.set_label(&sub);
        if h.is_some() && herr.is_some() {
            hd.subtitle.add_css_class("error-text");
        } else {
            hd.subtitle.remove_css_class("error-text");
        }
        let Some(h) = h else {
            // Kept for the next answer, so not handed to `clear`.
            if content.parent().is_some() {
                body.remove(&content);
            }
            clear(&body);
            match herr {
                Some(e) => body.append(&as_tall_as_text(empty_state("crafty-host-symbolic", t("Host stats unavailable"), &e, None))),
                None => body.append(&spinner()),
            }
            return;
        };
        if content.parent().is_none() {
            clear(&body);
            body.append(&content);
        }
        // CPU as the ring, then servers running and players online.
        hero.ring.set(h.cpu_percent.unwrap_or(0.0) / 100.0, &h.cpu_percent.map(|c| format!("{c:.0}")).unwrap_or_else(|| "—".into()), h.cpu_percent.map(|_| "%"));
        hero.set_line(h.cpu_cores.map(|c| plural(c, "{n} core", "{n} cores", &[])).as_deref());
        hero.set_sub(None);
        let rows = st.rows.borrow().clone();
        let running = st.running();
        let online: i64 = rows.iter().filter_map(|r| r.stats.as_ref().filter(|s| s.running).and_then(|s| s.online)).sum();
        on.set(&running.to_string(), Some(&format!(" / {}", rows.len())), None, None);
        players.set(&online.to_string(), None, None, None);
        let cpu = h.cpu_percent.map(|c| format!("{c:.0} %{}", h.cpu_freq.as_ref().map(|f0| format!(" · {f0}")).unwrap_or_default()));
        let mem = used_of(h.mem_used.as_deref(), h.mem_total.as_deref());
        system.show(format!("{:?}", (&cpu, &mem, h.mem_percent.map(|p| p.round()))), |b| {
            let sys = card(Some(t("System")));
            sys.append(&meter("CPU", h.cpu_percent, cpu.as_deref()));
            sys.append(&meter(t("Memory"), h.mem_percent, mem.as_deref()));
            b.append(&sys);
        });
        total.show(format!("{:?}", h.disks), |b| {
            let Some(stt) = h.storage_total() else { return };
            let m = metric(t("Total storage used"), false);
            let mut cap = f("{size} free", &[("size", &size_text(stt.free))]);
            if stt.disks > 1 {
                cap.push_str(&format!(" · {}", plural(stt.disks as i64, "{n} disk", "{n} disks", &[])));
            }
            m.set(&size_text(stt.used), Some(&format!(" / {} · {:.0}%", size_text(stt.total), stt.percent())), Some(stt.percent() / 100.0), Some(&cap));
            b.append(&m.root);
        });
        // Disks, then how much each server's world takes up.
        let mut worlds: Vec<(String, String)> = rows.iter().filter_map(|r| r.stats.as_ref().and_then(|s| s.world_size.clone()).map(|w| (r.summary.name.clone(), w))).collect();
        worlds.sort_by(|a, b| parse_size(&b.1).unwrap_or(0.0).partial_cmp(&parse_size(&a.1).unwrap_or(0.0)).unwrap_or(std::cmp::Ordering::Equal));
        storage.show(format!("{:?}", (&h.disks, &worlds)), |b| {
            if h.disks.is_empty() && worlds.is_empty() {
                return;
            }
            let c = card(Some(t("Storage")));
            for d in &h.disks {
                let mut parts = vec![];
                if let Some(u) = used_of(d.used.as_deref(), d.total.as_deref()) {
                    parts.push(u);
                }
                if let Some(fr) = &d.free {
                    parts.push(f("{size} free", &[("size", fr)]));
                }
                let detail = (!parts.is_empty()).then(|| parts.join(" · "));
                if d.percent.is_some() {
                    c.append(&meter(&d.mount, d.percent, detail.as_deref()));
                } else {
                    c.append(&stat_row(&d.mount, detail.as_deref().unwrap_or("—")));
                }
            }
            if !worlds.is_empty() {
                let l = gtk::Label::new(Some(t("Worlds")));
                l.add_css_class("heading");
                l.set_xalign(0.0);
                l.set_margin_top(4);
                c.append(&l);
                for (n, s0) in &worlds {
                    c.append(&stat_row(n, s0));
                }
                let sizes: Vec<Option<f64>> = worlds.iter().map(|w| parse_size(&w.1)).collect();
                if worlds.len() > 1 && sizes.iter().all(|x| x.is_some()) {
                    c.append(&stat_row(t("Total"), &size_text(sizes.iter().map(|x| x.unwrap()).sum())));
                }
            }
            b.append(&c);
        });
        let days = h.boot_time.as_ref().and_then(|b| parse_timestamp(Some(b))).map(|ts| (gtk::glib::real_time() / 1000 - ts) / 86_400_000);
        machine.show(format!("{:?}", (&h.boot_time, days)), |b| {
            let Some(boot) = &h.boot_time else { return };
            let c = card(Some(t("Machine")));
            c.append(&stat_row(t("Up since"), boot.split('.').next().unwrap_or(boot)));
            if let Some(days) = days {
                c.append(&stat_row(t("Uptime"), &if days > 0 { plural(days, "{n} day", "{n} days", &[]) } else { t("under a day").into() }));
            }
            b.append(&c);
        });
    };
    render_when_seen(st, &sw, render);
    sw
}

/// Broadcast: a chat message ("say") to every running server.
fn broadcast_dialog(st: &Rc<State>) {
    let running = st.running();
    let b = vbox(10);
    b.append(&label(&f("Sends a chat message to every running server ({count} now).", &[("count", &running)]), &["dim-label"]));
    let entry = gtk::Entry::builder().placeholder_text(t("Message")).activates_default(true).build();
    crate::ui::hint::fits(&entry);
    b.append(&entry);
    let d = adw::AlertDialog::new(Some(t("Broadcast")), None);
    d.set_extra_child(Some(&b));
    d.add_responses(&[("cancel", t("Cancel")), ("send", t("Send"))]);
    d.set_response_appearance("send", adw::ResponseAppearance::Suggested);
    d.set_default_response(Some("send"));
    d.set_response_enabled("send", false);
    {
        let d2 = d.clone();
        entry.connect_changed(move |e| d2.set_response_enabled("send", !e.text().trim().is_empty() && running > 0));
    }
    let (s2, e2) = (st.clone(), entry.clone());
    d.connect_response(Some("send"), move |_, _| {
        let msg = e2.text().trim().replace('\n', " ");
        if msg.is_empty() {
            return;
        }
        let targets: Vec<Row> = s2.rows.borrow().iter().filter(|r| r.stats.as_ref().map(|x| x.running).unwrap_or(false)).cloned().collect();
        let (api, win) = (s2.api.clone(), s2.win.clone());
        rt::spawn_local(async move {
            let n = targets.len();
            let failed = rt::run(async move {
                let futs: Vec<_> = targets.iter().map(|r| {
                    let api = api.clone();
                    let msg = msg.clone();
                    let (id, name) = (r.summary.id.clone(), r.summary.name.clone());
                    async move { (name, api.send_command(&id, &format!("say {msg}")).await.err()) }
                }).collect();
                crate::rt::join_limited(futs).await.into_iter().filter_map(|(n, e)| e.map(|e| (n, e))).collect::<Vec<_>>()
            })
            .await;
            win.toast(&if n == 0 {
                t("No servers are running.").to_string()
            } else if failed.is_empty() {
                plural(n as i64, "Sent to {n} server", "Sent to {n} servers", &[])
            } else {
                // Sent, but without an answer: that isn't the same as not sent.
                let names = |unsure: bool| failed.iter().filter(|(_, e)| (e.kind == crate::api::NO_ANSWER) == unsure).map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", ");
                let (not_sent, unsure) = (names(false), names(true));
                let mut said = vec![];
                if !not_sent.is_empty() {
                    said.push(f("Couldn't send to {servers}", &[("servers", &not_sent)]));
                }
                if let Some((_, e)) = failed.iter().find(|(_, e)| e.kind == crate::api::NO_ANSWER) {
                    said.push(format!("{unsure}: {}", e.message));
                }
                said.join("\n")
            });
        });
    });
    d.present(Some(st.win.widget()));
    entry.grab_focus();
}


