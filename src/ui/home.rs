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
        for r in self.render.borrow().iter() {
            r();
        }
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
        let denied = self.host_denied.get();
        rt::spawn_local(async move {
            let api2 = api.clone();
            let host = rt::run(async move { if denied { None } else { Some(api2.host_stats().await) } });
            let api3 = api.clone();
            let servers = rt::run(async move {
                let list = api3.servers().await?;
                let futs: Vec<_> = list.iter().map(|s| api3.stats(&s.id)).collect();
                let stats = futures_util::future::join_all(futs).await;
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
                    me.loading.set(false);
                    me.rerender();
                    if !missing.is_empty() {
                        let api4 = api.clone();
                        let found = rt::run(async move {
                            let futs: Vec<_> = missing.iter().map(|s| api4.version_fallback(&s.id, s.executable.as_deref())).collect();
                            let v = futures_util::future::join_all(futs).await;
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
                Err(e) => me.error.replace(Some(e.message)).map(|_| ()).unwrap_or(()),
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
    stack.add_css_class("blur-source");
    let bar_blur = crate::ui::blurbar::BlurBar::new(&bar, &stack, 999.0, false);
    bar_blur.set_halign(gtk::Align::Center);
    bar_blur.set_valign(gtk::Align::End);
    overlay.add_overlay(&bar_blur);
    // "New server", on the Servers tab.
    let fab = gtk::Button::new();
    fab.set_child(Some(&adw::ButtonContent::builder().icon_name("list-add-symbolic").label(t("New server")).build()));
    fab.add_css_class("fab");
    fab.set_halign(gtk::Align::End);
    fab.set_valign(gtk::Align::End);
    fab.set_margin_end(16);
    // Above the floating tab bar (CtrlBottomBarSpace + 12).
    fab.set_margin_bottom(112);
    {
        let w = win.clone();
        fab.connect_clicked(move |_| crate::ui::create::open(&w));
    }
    overlay.add_overlay(&fab);
    {
        let fab = fab.clone();
        stack.connect_visible_child_name_notify(move |s| fab.set_visible(s.visible_child_name().as_deref() == Some("servers")));
    }
    if let Ok(tab) = std::env::var("CRAFTYCTRL_TAB") {
        stack.set_visible_child_name(&tab);
    }
    if let Some(secs) = std::env::var("CRAFTYCTRL_TEST_FRAMES").ok().and_then(|v| v.parse::<u32>().ok()) {
        let st = stack.clone();
        gtk::glib::timeout_add_seconds_local_once(secs, move || frame_test(st.upcast_ref()));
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
    col.set_margin_bottom(100);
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
        pull_to_refresh(&sw, move || s2.refresh(true));
    }
    let rows: Rc<RefCell<Vec<(String, ListRow)>>> = Rc::new(RefCell::new(vec![]));
    // The ring stays from one refresh to the next, so it moves to the new value instead of starting over.
    let hero = ring_hero(t("Players online"));
    let me = Rc::downgrade(st);
    let render = move || {
        let Some(st) = me.upgrade() else { return };
        let list = st.rows.borrow().clone();
        let err = st.error.borrow().clone();
        hd.label.set_label(&(if err.is_some() && list.is_empty() { t("Panel · unreachable") } else { t("Panel · online") }));
        let mut sub = vec![host.clone()];
        if not_encrypted {
            sub.push(t("Not encrypted (HTTP)").into());
        }
        if !list.is_empty() {
            sub.push(plural(list.len() as i64, "{n} server", "{n} servers", &[]));
        }
        hd.subtitle.set_label(&sub.join(" · "));
        clear(&body);
        if let (Some(e), true) = (&err, list.is_empty()) {
            let s2 = st.clone();
            body.append(&empty_state("network-offline-symbolic", t("Can't reach Crafty"), e, Some((t("Retry"), Rc::new(move || s2.refresh(true))))));
            rows.borrow_mut().clear();
            return;
        }
        if st.loading.get() && list.is_empty() {
            body.append(&spinner());
            return;
        }
        if list.is_empty() {
            body.append(&empty_state("crafty-servers-symbolic", t("No servers yet"), t("This account can't see any servers. Check its role in Crafty, or create one."), None));
            return;
        }
        body.append(&overview(&st, &hero));
        if let Some(e) = err {
            let s2 = st.clone();
            body.append(&error_banner(&e, Some(Rc::new(move || s2.refresh(true)))));
        }
        let head = hbox(8);
        head.set_margin_top(12);
        head.set_margin_bottom(6);
        let l = gtk::Label::new(Some(t("Servers")));
        l.add_css_class("list-head");
        l.set_xalign(0.0);
        l.set_hexpand(true);
        head.append(&l);
        let r = gtk::Label::new(Some(&f("{running} / {total} running", &[("running", &st.running()), ("total", &list.len())]).to_uppercase()));
        r.add_css_class("status-text");
        r.add_css_class("dim-label");
        head.append(&r);
        body.append(&head);
        let list_box = vbox(0);
        let mut cache = rows.borrow_mut();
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
            if let Some(p) = lr.root.parent() {
                if let Ok(b) = p.downcast::<gtk::Box>() {
                    b.remove(&lr.root);
                }
            }
            list_box.append(&lr.root);
            next.push((row.summary.id.clone(), lr));
        }
        *cache = next;
        body.append(&list_box);
    };
    render();
    st.render.borrow_mut().push(Box::new(render));
    sw
}

/// Players online as the ring, then memory and storage.
fn overview(st: &Rc<State>, hero: &RingHero) -> gtk::Box {
    let b = vbox(10);
    b.set_margin_bottom(12);
    let rows = st.rows.borrow();
    let live: Vec<&ServerStats> = rows.iter().filter_map(|r| r.stats.as_ref().filter(|s| s.running)).collect();
    let players: i64 = live.iter().map(|s| s.online.unwrap_or(0)).sum();
    let max: i64 = live.iter().map(|s| s.max.unwrap_or(0)).sum();
    let h = st.host.borrow().clone();
    hero.ring.set(if max > 0 { players as f64 / max as f64 } else { 0.0 }, &players.to_string(), (max > 0).then(|| format!("/{max}")).as_deref());
    hero.set_line(Some(&format!("{} {}/{}", t("Servers running"), live.len(), rows.len())));
    hero.set_sub(h.as_ref().and_then(|h| h.cpu_percent).map(|c| format!("CPU {c:.0}%")).as_deref());
    if let Some(p) = hero.root.parent().and_downcast::<gtk::Box>() {
        p.remove(&hero.root);
    }
    b.append(&hero.root);
    if let Some(h) = h {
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
    }
    b
}

fn host_tab(st: &Rc<State>) -> gtk::ScrolledWindow {
    let col = vbox(0);
    col.set_margin_start(20);
    col.set_margin_end(20);
    col.set_margin_top(8);
    col.set_margin_bottom(100);
    col.append(&top_bar(st, false));
    let host = st.win.panel().map(|p| p.host()).unwrap_or_default();
    let hd = header(t("Host · live"), t("Host"), &host);
    col.append(&hd.root);
    let body = vbox(10);
    col.append(&body);
    let sw = scrolled(&col);
    {
        let s2 = st.clone();
        pull_to_refresh(&sw, move || s2.refresh(true));
    }
    let hero = ring_hero(t("CPU load"));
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
        clear(&body);
        let Some(h) = h else {
            match herr {
                Some(e) => body.append(&empty_state("crafty-host-symbolic", t("Host stats unavailable"), &e, None)),
                None => body.append(&spinner()),
            }
            return;
        };
        // CPU as the ring, then servers running and players online.
        hero.ring.set(h.cpu_percent.unwrap_or(0.0) / 100.0, &h.cpu_percent.map(|c| format!("{c:.0}")).unwrap_or_else(|| "—".into()), h.cpu_percent.map(|_| "%"));
        hero.set_line(h.cpu_cores.map(|c| plural(c, "{n} core", "{n} cores", &[])).as_deref());
        hero.set_sub(None);
        if let Some(p) = hero.root.parent().and_downcast::<gtk::Box>() {
            p.remove(&hero.root);
        }
        body.append(&hero.root);
        let rows = st.rows.borrow().clone();
        let running = st.running();
        let players: i64 = rows.iter().filter_map(|r| r.stats.as_ref().filter(|s| s.running).and_then(|s| s.online)).sum();
        let two = hbox(10);
        two.set_homogeneous(true);
        let m1 = metric(t("Servers running"), false);
        m1.set(&running.to_string(), Some(&format!(" / {}", rows.len())), None, None);
        two.append(&m1.root);
        let m2 = metric(t("Players online"), false);
        m2.set(&players.to_string(), None, None, None);
        two.append(&m2.root);
        body.append(&two);
        let sys = card(Some(t("System")));
        sys.append(&meter("CPU", h.cpu_percent, h.cpu_percent.map(|c| format!("{c:.0} %{}", h.cpu_freq.as_ref().map(|f0| format!(" · {f0}")).unwrap_or_default())).as_deref()));
        sys.append(&meter(t("Memory"), h.mem_percent, used_of(h.mem_used.as_deref(), h.mem_total.as_deref()).as_deref()));
        body.append(&sys);
        if let Some(stt) = h.storage_total() {
            let m = metric(t("Total storage used"), false);
            let mut cap = f("{size} free", &[("size", &size_text(stt.free))]);
            if stt.disks > 1 {
                cap.push_str(&format!(" · {}", plural(stt.disks as i64, "{n} disk", "{n} disks", &[])));
            }
            m.set(&size_text(stt.used), Some(&format!(" / {} · {:.0}%", size_text(stt.total), stt.percent())), Some(stt.percent() / 100.0), Some(&cap));
            body.append(&m.root);
        }
        // Disks, then how much each server's world takes up.
        let mut worlds: Vec<(String, String)> = rows.iter().filter_map(|r| r.stats.as_ref().and_then(|s| s.world_size.clone()).map(|w| (r.summary.name.clone(), w))).collect();
        worlds.sort_by(|a, b| parse_size(&b.1).unwrap_or(0.0).partial_cmp(&parse_size(&a.1).unwrap_or(0.0)).unwrap_or(std::cmp::Ordering::Equal));
        if !h.disks.is_empty() || !worlds.is_empty() {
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
            body.append(&c);
        }
        if let Some(boot) = &h.boot_time {
            let c = card(Some(t("Machine")));
            c.append(&stat_row(t("Up since"), boot.split('.').next().unwrap_or(boot)));
            if let Some(ts) = parse_timestamp(Some(boot)) {
                let days = (gtk::glib::real_time() / 1000 - ts) / 86_400_000;
                c.append(&stat_row(t("Uptime"), &if days > 0 { plural(days, "{n} day", "{n} days", &[]) } else { t("under a day").into() }));
            }
            body.append(&c);
        }
    };
    render();
    st.render.borrow_mut().push(Box::new(render));
    sw
}

/// Broadcast: a chat message ("say") to every running server.
fn broadcast_dialog(st: &Rc<State>) {
    let running = st.running();
    let b = vbox(10);
    b.append(&label(&f("Sends a chat message to every running server ({count} now).", &[("count", &running)]), &["dim-label"]));
    let entry = gtk::Entry::builder().placeholder_text(t("Message")).activates_default(true).build();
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
                    async move { (name, api.send_command(&id, &format!("say {msg}")).await.is_ok()) }
                }).collect();
                futures_util::future::join_all(futs).await.into_iter().filter(|(_, ok)| !ok).map(|(n, _)| n).collect::<Vec<_>>()
            })
            .await;
            win.toast(&if n == 0 {
                t("No servers are running.").to_string()
            } else if failed.is_empty() {
                plural(n as i64, "Sent to {n} server", "Sent to {n} servers", &[])
            } else {
                f("Couldn't send to {servers}", &[("servers", &failed.join(", "))])
            });
        });
    });
    d.present(Some(st.win.widget()));
    entry.grab_focus();
}


/// Scrolls the first long list under `root` for 4 s, one step a frame (as a fling does), and prints
/// the frame times, with or without blur (CTRL_BLUR=0). Test hook: CRAFTYCTRL_TEST_FRAMES=<seconds>.
fn frame_test(root: &gtk::Widget) {
    fn find(w: &gtk::Widget) -> Option<gtk::ScrolledWindow> {
        if let Some(sw) = w.downcast_ref::<gtk::ScrolledWindow>() {
            let a = sw.vadjustment();
            if sw.is_mapped() && a.upper() > a.page_size() + 10.0 {
                return Some(sw.clone());
            }
        }
        let mut c = w.first_child();
        while let Some(ch) = c {
            if let Some(s) = find(&ch) {
                return Some(s);
            }
            c = ch.next_sibling();
        }
        None
    }
    let Some(sw) = find(root) else {
        eprintln!("TEST frames: no list to scroll");
        return;
    };
    let Some(clock) = sw.frame_clock() else { return };
    let times = std::rc::Rc::new(std::cell::RefCell::new(Vec::<i64>::new()));
    let start = clock.frame_time();
    let t2 = times.clone();
    let handler = clock.connect_after_paint(move |c| t2.borrow_mut().push(c.frame_time()));
    let handler = std::rc::Rc::new(std::cell::RefCell::new(Some(handler)));
    let c2 = clock.clone();
    sw.add_tick_callback(move |sw, c| {
        let a = sw.vadjustment();
        let elapsed = (c.frame_time() - start) as f64 / 1_000_000.0;
        // Down and back up at about 1500 px/s (a brisk fling).
        let span = (a.upper() - a.page_size()).max(1.0);
        let pos = (elapsed * 1500.0) % (2.0 * span);
        a.set_value(if pos > span { 2.0 * span - pos } else { pos });
        if elapsed < 4.0 {
            return gtk::glib::ControlFlow::Continue;
        }
        if let Some(h) = handler.borrow_mut().take() {
            c2.disconnect(h);
        }
        let t = times.borrow();
        let mut d: Vec<f64> = t.windows(2).map(|w| (w[1] - w[0]) as f64 / 1000.0).collect();
        d.sort_by(|a, b| a.partial_cmp(b).unwrap());
        if d.is_empty() {
            eprintln!("TEST frames: none");
        } else {
            let n = d.len();
            let mean = d.iter().sum::<f64>() / n as f64;
            eprintln!(
                "TEST frames: blur={} radius={} frames={} mean={:.1}ms median={:.1}ms p95={:.1}ms max={:.1}ms fps={:.1} over16.7ms={} over33ms={}",
                crate::ui::blurbar::enabled(),
                std::env::var("CTRL_BLUR_RADIUS").unwrap_or_else(|_| crate::ui::blurbar::RADIUS.to_string()),
                n + 1,
                mean,
                d[n / 2],
                d[(n * 95 / 100).min(n - 1)],
                d[n - 1],
                1000.0 / mean,
                d.iter().filter(|x| **x > 17.5).count(),
                d.iter().filter(|x| **x > 34.0).count()
            );
        }
        gtk::glib::ControlFlow::Break
    });
}
