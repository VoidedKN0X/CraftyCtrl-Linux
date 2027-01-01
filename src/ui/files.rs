// SPDX-License-Identifier: GPL-3.0-only
//! The Stats and Files tabs of a server and the file editor (StatsAndFiles.kt, Charts.kt, and the file
//! logic of ServerDetailViewModel).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

use crate::api::models::*;
use crate::ui::ctrl::BackBar;
use crate::api::CraftyError;
use crate::i18n::{f, t};
use crate::rt;
use crate::ui::ctrl::{card, ctrl_label, error_banner, line_chart, progress, text_above};
use crate::ui::ctx::{Ctx, Loadable};
use crate::ui::widgets::{clear, hbox, label, scrolled, vbox};
use crate::ui::window::Window;

/// A closure that runs [f] with [s] while it still exists (so widgets don't keep their state alive).
pub(crate) fn weak<T: 'static>(s: &Rc<T>, f: impl Fn(&Rc<T>) + 'static) -> impl Fn() + 'static {
    let w = Rc::downgrade(s);
    move || {
        if let Some(s) = w.upgrade() {
            f(&s)
        }
    }
}

/// Keeps [state] alive as long as [w] exists.
pub(crate) fn keep_alive<T: 'static>(w: &impl IsA<gtk::Widget>, state: Rc<T>) {
    w.connect_destroy(move |_| {
        let _ = &state;
    });
}

fn icon_btn(icon: &str, tooltip: &str) -> gtk::Button {
    gtk::Button::builder().icon_name(icon).tooltip_text(tooltip).valign(gtk::Align::Center).css_classes(["flat"]).build()
}

/// An indeterminate bar that moves while it's on screen.
fn pulsing_bar() -> gtk::ProgressBar {
    let bar = progress(0.0, true);
    bar.set_pulse_step(0.08);
    // The timer only exists while the bar can be seen: a bar on a tab that isn't open, or in a window
    // behind another app, must not wake the phone eight times a second.
    crate::ui::ctrl::tick_while_shown(&bar, 120, |b| b.pulse());
    bar
}

// ---------------------------------------------------------------- stats tab

const RANGES: [(i64, Option<i64>); 4] = [(1, Some(3_600_000)), (6, Some(6 * 3_600_000)), (24, Some(24 * 3_600_000)), (0, None)];

fn range_label(hours: i64) -> String {
    if hours == 0 { t("All").to_string() } else { f("{hours} h", &[("hours", &hours)]).replace(' ', "") }
}

struct Stats {
    ctx: Rc<Ctx>,
    history: RefCell<Loadable<Vec<HistoryPoint>>>,
    range: Cell<usize>,
    title: gtk::Label,
    refresh: gtk::Stack,
    top: gtk::Box,
    charts: gtk::Box,
}

/// The Stats tab: Crafty's history (or the live samples) as CPU, memory and player charts.
pub fn stats_tab(ctx: &Rc<Ctx>) -> gtk::Widget {
    let col = vbox(22);
    col.set_margin_start(24);
    col.set_margin_end(24);
    col.set_margin_top(16);
    col.set_margin_bottom(32);
    let head = hbox(8);
    let title = ctrl_label("");
    title.set_hexpand(true);
    title.set_valign(gtk::Align::Center);
    // "Live, seit du diesen Server geöffnet hast" wraps instead of widening the page.
    title.set_wrap(true);
    head.append(&title);
    let refresh = gtk::Stack::new();
    let rbtn = icon_btn("view-refresh-symbolic", t("Refresh"));
    refresh.add_named(&rbtn, Some("button"));
    let spin = adw::Spinner::new();
    spin.set_size_request(20, 20);
    refresh.add_named(&spin, Some("spinner"));
    head.append(&refresh);
    col.append(&head);
    let top = vbox(0);
    col.append(&top);
    let charts = vbox(22);
    col.append(&charts);
    let st = Rc::new(Stats { ctx: ctx.clone(), history: RefCell::new(Loadable::default()), range: Cell::new(1), title, refresh, top, charts });
    let g = weak(&st, |s| s.load());
    rbtn.connect_clicked(move |_| g());
    let sw = scrolled(&col);
    {
        let w = Rc::downgrade(&st);
        ctx.listen(move |what| {
            let Some(s) = w.upgrade() else { return false };
            if what == "stats" {
                s.render_charts();
            }
            true
        });
    }
    // Loads Crafty's history the first time the tab is shown.
    {
        let g = weak(&st, |s| {
            let fresh = {
                let h = s.history.borrow();
                h.data.is_none() && !h.loading && h.error.is_none()
            };
            if fresh {
                s.load();
            }
        });
        sw.connect_map(move |_| g());
    }
    st.render_top();
    st.render_charts();
    keep_alive(&sw, st);
    sw.upcast()
}

impl Stats {
    fn load(self: &Rc<Self>) {
        {
            let mut h = self.history.borrow_mut();
            h.loading = true;
            h.error = None;
        }
        self.render_top();
        let me = self.clone();
        rt::spawn_local(async move {
            let (api, id) = (me.ctx.api.clone(), me.ctx.id.clone());
            let r = rt::run(async move { api.history(&id).await }).await;
            {
                let mut h = me.history.borrow_mut();
                h.loading = false;
                match r {
                    Ok(list) => h.data = Some(list),
                    Err(e) => h.error = Some(e.message),
                }
            }
            me.render_top();
            me.render_charts();
        });
    }

    fn use_history(&self) -> bool {
        self.history.borrow().data.as_ref().map(|d| d.len() >= 2).unwrap_or(false)
    }

    fn render_top(self: &Rc<Self>) {
        let use_history = self.use_history();
        let h = self.history.borrow();
        self.title.set_label(&if use_history { t("History from Crafty") } else { t("Live, since you opened this server") });
        self.refresh.set_visible_child_name(if h.loading { "spinner" } else { "button" });
        clear(&self.top);
        if use_history {
            let items = RANGES.iter().enumerate().map(|(i, (hours, _))| (i, range_label(*hours))).collect();
            let w = Rc::downgrade(self);
            let chips = crate::ui::widgets::chip_row(items, Some(self.range.get()), move |i| {
                if let Some(s) = w.upgrade() {
                    s.range.set(i);
                    s.render_charts();
                }
            });
            self.top.append(&chips);
        } else if let Some(e) = &h.error {
            self.top.append(&label(&f("Crafty didn't return stored history ({error}). Showing live samples instead.", &[("error", e)]), &["dim-label", "caption"]));
        }
        self.top.set_visible(self.top.first_child().is_some());
    }

    fn render_charts(&self) {
        let use_history = self.use_history();
        let source: Vec<HistoryPoint> = if use_history { self.history.borrow().data.clone().unwrap_or_default() } else { self.ctx.live_samples.borrow().clone() };
        let cutoff = RANGES[self.range.get()].1.map(|ms| glib::real_time() / 1000 - ms);
        let filtered: Vec<HistoryPoint> = match cutoff {
            Some(c) if use_history => source.into_iter().filter(|p| p.time >= c).collect(),
            _ => source,
        };
        let points = downsample(&filtered, 240);
        let stats = self.ctx.stats.borrow().clone();
        let span = span_label(&points);
        // CPU is the primary metric (accent); memory and players are the text colour and grey.
        let (cpu_c, mem_c, players_c): (Pick, Pick, Pick) = (|p| p.accent_text, |p| p.text, |p| p.muted);
        clear(&self.charts);
        let pct = |v: f64| format!("{v:.0}%");
        let cur_cpu = stats.as_ref().and_then(|s| s.cpu).map(|c| crate::api::models::decimal(&format!("{c:.1}%"))).unwrap_or_else(|| "—".into());
        self.charts.append(&chart_card("CPU", &cur_cpu, points.iter().map(|p| (p.time, p.cpu)).collect(), cpu_c, None, span.as_deref(), &pct));
        let cur_mem = stats
            .as_ref()
            .map(|s| [s.mem.clone(), s.mem_percent.map(pct)].into_iter().flatten().collect::<Vec<_>>().join(" · "))
            .filter(|x| !x.is_empty())
            .unwrap_or_else(|| "—".into());
        self.charts.append(&chart_card(t("Memory"), &cur_mem, points.iter().map(|p| (p.time, p.mem_percent)).collect(), mem_c, Some(100.0), span.as_deref(), &pct));
        if stats.as_ref().map(|s| s.players_known()) != Some(false) {
            let cur = stats.as_ref().map(|s| players_text(s.online, s.max)).unwrap_or_else(|| "—".into());
            let max = stats.as_ref().and_then(|s| s.max).filter(|m| *m > 0).map(|m| m as f64);
            let vals = points.iter().map(|p| (p.time, p.players.map(|x| x as f64))).collect();
            self.charts.append(&chart_card(t("Players"), &cur, vals, players_c, max, span.as_deref(), &|v| format!("{v:.0}")));
        }
    }
}

fn players_text(online: Option<i64>, max: Option<i64>) -> String {
    match (online, max) {
        (None, _) => "—".into(),
        (Some(o), Some(m)) if m > 0 => format!("{o} / {m}"),
        (Some(o), _) => o.to_string(),
    }
}

/// A chart card: label and current value, the line, then min / avg / max.
/// Picks a chart's colour from the palette (Charts.kt ChartCpu, ChartMem, ChartPlayers).
type Pick = fn(&crate::theme::Palette) -> crate::theme::Rgb;

fn chart_card(title: &str, current: &str, values: Vec<(i64, Option<f64>)>, color: Pick, max: Option<f64>, footer: Option<&str>, fmt: &dyn Fn(f64) -> String) -> gtk::Box {
    let c = card(None);
    let head = hbox(8);
    let l = ctrl_label(title);
    l.set_hexpand(true);
    l.set_valign(gtk::Align::Center);
    head.append(&l);
    let cur = gtk::Label::new(Some(current));
    cur.add_css_class("chart-value");
    head.append(&cur);
    // Large text: the value below its name, both beside each other are wider than the screen then.
    if text_above(125) {
        head.set_orientation(gtk::Orientation::Vertical);
        cur.set_halign(gtk::Align::Start);
    }
    c.append(&head);
    let present: Vec<(i64, f64)> = values.into_iter().filter_map(|(x, v)| v.map(|v| (x, v))).collect();
    if present.len() >= 2 {
        let vals: Vec<f64> = present.iter().map(|p| p.1).collect();
        let (min, maxv) = vals.iter().fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
        let avg = vals.iter().sum::<f64>() / vals.len() as f64;
        let chart = line_chart(present, max, color);
        chart.set_content_height(110);
        c.append(&chart);
        let row = hbox(18);
        if text_above(160) {
            row.set_orientation(gtk::Orientation::Vertical);
            row.set_spacing(2);
        }
        for (tpl, v) in [("min {value}", min), ("avg {value}", avg), ("max {value}", maxv)] {
            row.append(&label(&f(tpl, &[("value", &fmt(v))]), &["data", "mono"]));
        }
        c.append(&row);
    } else {
        let l = label(t("Collecting data…"), &["dim-label", "caption"]);
        l.set_xalign(0.5);
        l.set_size_request(-1, 110);
        c.append(&l);
    }
    if let Some(ft) = footer {
        c.append(&label(ft, &["data"]));
    }
    c
}

fn span_label(points: &[HistoryPoint]) -> Option<String> {
    if points.len() < 2 {
        return None;
    }
    let (a, b) = (points[0].time, points[points.len() - 1].time);
    let fmt = if b - a > 86_400_000 { "%-d %b, %H:%M" } else { "%H:%M" };
    let show = |ms: i64| glib::DateTime::from_unix_local(ms / 1000).ok().map(|d| crate::i18n::format_date(&d, fmt)).unwrap_or_default();
    Some(format!("{} – {}", show(a), show(b)))
}

// ---------------------------------------------------------------- files tab

const EDITABLE_HINT: [&str; 19] = ["properties", "json", "yml", "yaml", "txt", "cfg", "conf", "config", "toml", "ini", "log", "sh", "bat", "mcmeta", "md", "csv", "xml", "js", "lang"];
const BINARY_EXT: [&str; 20] = ["jar", "zip", "gz", "tar", "dat", "dat_old", "mca", "mcr", "png", "jpg", "jpeg", "gif", "db", "sqlite", "exe", "so", "dll", "ldb", "nbt", "bin"];

fn ext_of(name: &str) -> String {
    name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default()
}

fn is_binary(name: &str) -> bool {
    BINARY_EXT.contains(&ext_of(name).as_str())
}

/// "a/b" relative to "a/c/d" -> "../../b/" (always ends with "/" unless empty).
fn relative_path(from: &str, to: &str) -> String {
    let fp: Vec<&str> = from.trim_end_matches('/').split('/').filter(|x| !x.is_empty()).collect();
    let tp: Vec<&str> = to.trim_end_matches('/').split('/').filter(|x| !x.is_empty()).collect();
    let mut common = 0;
    while common < fp.len() && common < tp.len() && fp[common] == tp[common] {
        common += 1;
    }
    let parts: Vec<&str> = std::iter::repeat_n("..", fp.len() - common).chain(tp[common..].iter().copied()).collect();
    if parts.is_empty() { String::new() } else { parts.join("/") + "/" }
}

/// "config.yml" -> "config (copy).yml", "config (copy 2).yml", ... when the name is taken.
fn unique_name(name: &str, taken: &[String]) -> String {
    if !taken.iter().any(|x| x == name) {
        return name.to_string();
    }
    let dot = name.rfind('.').filter(|i| *i > 0).unwrap_or(name.len());
    let (base, ext) = name.split_at(dot);
    (1..)
        .map(|n| if n == 1 { format!("{base} (copy){ext}") } else { format!("{base} (copy {n}){ext}") })
        .find(|c| !taken.iter().any(|x| x == c))
        .unwrap_or_default()
}

/// Names can't contain path separators or be "." / "..", so nothing lands outside the folder.
fn valid_name(name: &str) -> Option<&'static str> {
    if name.trim().is_empty() {
        Some(t("Enter a name"))
    } else if [".", ".."].contains(&name.trim()) {
        Some(t("That name isn't allowed"))
    } else if name.chars().any(|c| c == '/' || c == '\\' || (c as u32) < 32) {
        Some(t("Names can't contain / or \\"))
    } else if name.chars().count() > 120 {
        Some(t("That name is too long"))
    } else {
        None
    }
}

fn relative_label(path: Option<&str>, root: Option<&str>) -> String {
    let Some(p) = path else { return String::new() };
    let r = root.map(|r| r.trim_end_matches('/')).unwrap_or("");
    if !r.is_empty() && p.starts_with(r) { format!("/{}", p[r.len()..].trim_start_matches('/')) } else { p.to_string() }
}

/// A text field in an alert (NameDialog): [on] gets the trimmed name.
fn name_dialog(parent: &impl IsA<gtk::Widget>, title: &str, hint: &str, initial: &str, confirm: &str, on: impl Fn(String) + 'static) {
    let d = adw::AlertDialog::new(Some(title), None);
    d.add_responses(&[("cancel", t("Cancel")), ("ok", confirm)]);
    d.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    d.set_default_response(Some("ok"));
    d.set_close_response("cancel");
    let entry = adw::EntryRow::builder().title(hint).text(initial).activates_default(true).build();
    crate::ui::hint::fits(&entry);
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
    list.append(&entry);
    let err = label("", &["error-text", "caption"]);
    err.set_visible(false);
    let b = vbox(8);
    b.append(&list);
    b.append(&err);
    d.set_extra_child(Some(&b));
    let check = {
        let dw = d.downgrade();
        move |text: &str| {
            let e = if text.is_empty() { None } else { valid_name(text) };
            err.set_label(e.unwrap_or(""));
            err.set_visible(e.is_some());
            if let Some(d) = dw.upgrade() {
                d.set_response_enabled("ok", valid_name(text).is_none());
            }
        }
    };
    check(initial);
    entry.connect_changed(move |e| check(&e.text()));
    let e2 = entry.clone();
    d.connect_response(None, move |_, r| {
        if r == "ok" && valid_name(&e2.text()).is_none() {
            on(e2.text().trim().to_string());
        }
    });
    d.present(Some(parent));
    entry.grab_focus();
}

fn info_dialog(parent: &impl IsA<gtk::Widget>, title: &str, body: &str) {
    let d = adw::AlertDialog::new(Some(title), Some(body));
    d.add_response("ok", t("OK"));
    d.present(Some(parent));
}

/// A popover menu item: an icon and a label, closing the menu before [on] runs.
fn menu_item(pop: &gtk::Popover, icon: &str, text: &str, enabled: bool, danger: bool, on: impl Fn() + 'static) -> gtk::Button {
    let content = adw::ButtonContent::builder().icon_name(icon).label(text).halign(gtk::Align::Start).build();
    let b = gtk::Button::builder().child(&content).css_classes(["flat"]).sensitive(enabled).build();
    if danger {
        b.add_css_class("error-text");
    }
    let p = pop.downgrade();
    b.connect_clicked(move |_| {
        if let Some(p) = p.upgrade() {
            p.popdown();
        }
        on();
    });
    b
}

/// An item picked with Move or Copy, waiting to be pasted into another folder.
#[derive(Clone)]
struct Clip {
    entry: FileEntry,
    from: String,
    copy: bool,
}

struct Files {
    ctx: Rc<Ctx>,
    path: RefCell<Option<String>>,
    entries: RefCell<Vec<FileEntry>>,
    loading: Cell<bool>,
    error: RefCell<Option<String>>,
    clip: RefCell<Option<Clip>>,
    upload: Cell<Option<f64>>,
    generation: Cell<u32>,
    up: gtk::Button,
    path_label: gtk::Label,
    add: gtk::MenuButton,
    upload_box: gtk::Box,
    upload_label: gtk::Label,
    upload_bar: gtk::ProgressBar,
    loading_bar: gtk::ProgressBar,
    error_box: gtk::Box,
    list: gtk::ListBox,
    empty: gtk::Label,
    clip_bar: gtk::Box,
    clip_title: gtk::Label,
}

/// The Files tab: the server folder, with upload, new file/folder, rename, move, copy, delete, unzip, download.
pub fn files_tab(ctx: &Rc<Ctx>) -> gtk::Widget {
    let root = vbox(0);
    let bar = hbox(0);
    bar.set_margin_start(8);
    bar.set_margin_end(8);
    bar.set_margin_top(6);
    let home = icon_btn("go-home-symbolic", t("Server folder"));
    let up = icon_btn("go-up-symbolic", t("Up one folder"));
    let path_label = label("", &["data"]);
    path_label.set_wrap(false);
    path_label.set_ellipsize(gtk::pango::EllipsizeMode::Start);
    path_label.set_hexpand(true);
    path_label.set_margin_start(4);
    let refresh = icon_btn("view-refresh-symbolic", t("Refresh"));
    let add = gtk::MenuButton::builder().icon_name("list-add-symbolic").tooltip_text(t("Add")).valign(gtk::Align::Center).build();
    bar.append(&home);
    bar.append(&up);
    bar.append(&path_label);
    bar.append(&refresh);
    bar.append(&add);
    root.append(&bar);

    let upload_box = vbox(4);
    upload_box.set_margin_start(16);
    upload_box.set_margin_end(16);
    upload_box.set_margin_top(6);
    upload_box.set_margin_bottom(6);
    let upload_label = label("", &["caption"]);
    let upload_bar = progress(0.0, true);
    upload_box.append(&upload_label);
    upload_box.append(&upload_bar);
    root.append(&upload_box);
    root.append(&download_progress(ctx));
    let loading_bar = pulsing_bar();
    loading_bar.set_margin_start(12);
    loading_bar.set_margin_end(12);
    loading_bar.set_margin_top(4);
    root.append(&loading_bar);
    let error_box = vbox(0);
    error_box.set_margin_start(12);
    error_box.set_margin_end(12);
    error_box.set_margin_top(12);
    root.append(&error_box);

    let col = vbox(0);
    col.set_margin_start(12);
    col.set_margin_end(12);
    col.set_margin_top(8);
    col.set_margin_bottom(24);
    let empty = label(t("This folder is empty."), &["dim-label"]);
    empty.set_margin_start(8);
    empty.set_margin_top(12);
    col.append(&empty);
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
    col.append(&list);
    root.append(&scrolled(&col));

    let clip_bar = hbox(8);
    clip_bar.add_css_class("ctrl-card");
    clip_bar.set_margin_start(8);
    clip_bar.set_margin_end(8);
    clip_bar.set_margin_bottom(8);
    let texts = vbox(2);
    texts.set_hexpand(true);
    let clip_title = label("", &["heading"]);
    clip_title.set_wrap(false);
    clip_title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    texts.append(&clip_title);
    texts.append(&label(t("Open the destination folder, then paste"), &["dim-label", "caption"]));
    clip_bar.append(&texts);
    let clip_cancel = gtk::Button::builder().label(t("Cancel")).css_classes(["flat"]).valign(gtk::Align::Center).build();
    let paste = gtk::Button::builder().label(t("Paste here")).valign(gtk::Align::Center).build();
    clip_bar.append(&clip_cancel);
    clip_bar.append(&paste);
    root.append(&clip_bar);

    let st = Rc::new(Files {
        ctx: ctx.clone(),
        path: RefCell::new(None),
        entries: RefCell::new(vec![]),
        loading: Cell::new(false),
        error: RefCell::new(None),
        clip: RefCell::new(None),
        upload: Cell::new(None),
        generation: Cell::new(0),
        up: up.clone(),
        path_label,
        add: add.clone(),
        upload_box,
        upload_label,
        upload_bar,
        loading_bar,
        error_box,
        list,
        empty,
        clip_bar,
        clip_title,
    });

    // New file / New folder / Upload file.
    let pop = gtk::Popover::new();
    crate::ui::widgets::note_menu(&pop);
    pop.add_css_class("menu");
    let items = vbox(0);
    items.append(&menu_item(&pop, "document-new-symbolic", t("New file"), true, false, weak(&st, |s| s.new_entry_dialog(false))));
    items.append(&menu_item(&pop, "folder-new-symbolic", t("New folder"), true, false, weak(&st, |s| s.new_entry_dialog(true))));
    items.append(&menu_item(&pop, "document-send-symbolic", t("Upload file"), true, false, weak(&st, |s| s.pick_upload())));
    crate::ui::menus::fill(&pop, &items);
    add.set_popover(Some(&pop));

    let g = weak(&st, |s| s.open_folder(None));
    home.connect_clicked(move |_| g());
    let g = weak(&st, |s| s.open_folder(s.parent_path()));
    up.connect_clicked(move |_| g());
    let g = weak(&st, |s| {
        let p = s.path.borrow().clone();
        s.open_folder(p)
    });
    refresh.connect_clicked(move |_| g());
    let g = weak(&st, |s| {
        s.clip.replace(None);
        s.render();
    });
    clip_cancel.connect_clicked(move |_| g());
    let g = weak(&st, |s| s.paste_here());
    paste.connect_clicked(move |_| g());

    {
        let w = Rc::downgrade(&st);
        ctx.listen(move |what| {
            let Some(s) = w.upgrade() else { return false };
            if what == "info" && s.path.borrow().is_none() && s.error.borrow().is_none() {
                s.open_folder(None);
            }
            true
        });
    }
    if ctx.info.borrow().is_some() {
        st.open_folder(None);
    } else {
        // The server's folder comes with its info, which the server page is loading.
        st.loading.set(true);
        st.render();
    }
    st.render_list();
    keep_alive(&root, st);
    root.upcast()
}

impl Files {
    fn root_path(&self) -> Option<String> {
        self.ctx.info.borrow().as_ref().and_then(|i| i.path.clone())
    }

    fn root_trim(&self) -> Option<String> {
        self.root_path().map(|r| r.trim_end_matches('/').to_string())
    }

    /// Strictly inside the server's folder (never the folder itself, nothing with "..").
    fn inside_server(&self, path: &str) -> bool {
        let Some(root) = self.root_trim() else { return false };
        // "root/../other" starts with the root but points outside it.
        if has_dot_segment(path.strip_prefix(root.as_str()).unwrap_or(path)) {
            return false;
        }
        path.starts_with(&format!("{root}/")) && path.trim_end_matches('/') != root
    }

    /// The server's own folder or anything inside it (where new files and uploads may go).
    fn in_server_folder(&self, path: &str) -> bool {
        match self.root_trim() {
            Some(root) => path.trim_end_matches('/') == root || self.inside_server(path),
            None => false,
        }
    }

    /// Parent of the current folder, or None at the server's root.
    fn parent_path(&self) -> Option<String> {
        let current = self.path.borrow().as_ref()?.trim_end_matches('/').to_string();
        let root = self.root_trim()?;
        if current == root || !current.starts_with(&format!("{root}/")) {
            return None;
        }
        let parent = current.rsplit_once('/').map(|(p, _)| p.to_string()).unwrap_or(current);
        Some(if parent.len() < root.len() { root } else { parent })
    }

    /// Opens [path], or the server's root folder when None.
    fn open_folder(self: &Rc<Self>, path: Option<String>) {
        let target = path.unwrap_or_else(|| self.root_path().unwrap_or_default());
        self.loading.set(true);
        self.error.replace(None);
        self.render();
        let generation = self.generation.get() + 1;
        self.generation.set(generation);
        let me = self.clone();
        rt::spawn_local(async move {
            let (api, id, t2) = (me.ctx.api.clone(), me.ctx.id.clone(), target.clone());
            let r = rt::run(async move { api.browse(&id, &t2).await }).await;
            if me.generation.get() != generation {
                return;
            }
            me.loading.set(false);
            match r {
                Ok(FileResult::Folder(entries)) => {
                    me.path.replace(Some(target));
                    me.entries.replace(entries);
                    me.render_list();
                }
                Ok(FileResult::Text(_)) => {
                    me.error.replace(Some(t("That's a file, not a folder.").into()));
                }
                Err(e) => {
                    me.error.replace(Some(e.message));
                }
            }
            me.render();
        });
    }

    fn render(self: &Rc<Self>) {
        let path = self.path.borrow().clone();
        self.up.set_sensitive(self.parent_path().is_some());
        self.path_label.set_label(&relative_label(path.as_deref(), self.root_path().as_deref()));
        self.add.set_sensitive(path.is_some() && self.upload.get().is_none());
        self.render_upload();
        self.loading_bar.set_visible(self.loading.get());
        clear(&self.error_box);
        let error = self.error.borrow().clone();
        if let Some(e) = &error {
            let retry: Rc<dyn Fn()> = Rc::new(weak(self, |s| {
                let p = s.path.borrow().clone();
                s.open_folder(p);
            }));
            self.error_box.append(&error_banner(e, Some(retry)));
        }
        self.error_box.set_visible(error.is_some());
        self.empty.set_visible(self.entries.borrow().is_empty() && !self.loading.get() && error.is_none());
        match self.clip.borrow().as_ref() {
            Some(c) => {
                self.clip_title.set_label(&format!("{}{}", if c.copy { t("Copying ") } else { t("Moving ") }, c.entry.name));
                self.clip_bar.set_visible(true);
            }
            None => self.clip_bar.set_visible(false),
        }
    }

    fn render_upload(&self) {
        match self.upload.get() {
            Some(p) => {
                self.upload_label.set_label(&f("Uploading… {percent}%", &[("percent", &((p * 100.0) as i32))]));
                self.upload_bar.set_fraction(p);
                self.upload_box.set_visible(true);
            }
            None => self.upload_box.set_visible(false),
        }
    }

    fn render_list(self: &Rc<Self>) {
        self.list.remove_all();
        for e in self.entries.borrow().iter() {
            self.list.append(&self.entry_row(e));
        }
        self.list.set_visible(!self.entries.borrow().is_empty());
    }

    fn entry_row(self: &Rc<Self>, e: &FileEntry) -> adw::ActionRow {
        let r = adw::ActionRow::builder().use_markup(false).title(e.name.as_str()).activatable(true).build();
        r.set_title_lines(1);
        let ext = ext_of(&e.name);
        let icon = gtk::Image::from_icon_name(if e.is_dir { "folder-symbolic" } else { "text-x-generic-symbolic" });
        if e.is_dir {
            icon.add_css_class("accent");
        } else if !EDITABLE_HINT.contains(&ext.as_str()) {
            icon.add_css_class("dim-label");
        }
        r.add_prefix(&icon);
        let more = icon_btn("view-more-symbolic", &f("More for {name}", &[("name", &e.name)]));
        let (w, e2) = (Rc::downgrade(self), e.clone());
        more.connect_clicked(move |b| {
            if let Some(s) = w.upgrade() {
                s.row_menu(b, &e2);
            }
        });
        r.add_suffix(&more);
        let (w, e2) = (Rc::downgrade(self), e.clone());
        r.connect_activated(move |_| {
            let Some(s) = w.upgrade() else { return };
            if e2.is_dir {
                s.open_folder(Some(e2.path.clone()));
            } else if is_binary(&e2.name) {
                info_dialog(s.ctx.win.widget(), &f("Can't edit {name}", &[("name", &e2.name)]), t("This looks like a binary file (world data, an archive or a program). Editing it as text would corrupt it."));
            } else {
                s.ctx.win.push(&editor_page(&s.ctx.win, &s.ctx.id, &e2.path));
            }
        });
        r
    }

    fn row_menu(self: &Rc<Self>, anchor: &gtk::Button, e: &FileEntry) {
        let pop = gtk::Popover::new();
        crate::ui::widgets::note_menu(&pop);
        pop.add_css_class("menu");
        let b = vbox(0);
        let item = |icon: &str, text: &str, enabled: bool, danger: bool, run: fn(&Rc<Files>, &FileEntry)| {
            let (w, e2) = (Rc::downgrade(self), e.clone());
            b.append(&menu_item(&pop, icon, text, enabled, danger, move || {
                if let Some(s) = w.upgrade() {
                    run(&s, &e2)
                }
            }));
        };
        item("document-edit-symbolic", t("Rename"), true, false, |s, e| {
            let (w, e2) = (Rc::downgrade(s), e.clone());
            name_dialog(s.ctx.win.widget(), &f("Rename {name}", &[("name", &e.name)]), t("New name"), &e.name, t("Rename"), move |n| {
                if let Some(s) = w.upgrade() {
                    if n != e2.name {
                        s.rename_entry(&e2, n);
                    }
                }
            });
        });
        item("edit-cut-symbolic", t("Move…"), true, false, |s, e| s.start_clip(e, false));
        // Crafty has no copy command; the app copies text files by reading and re-saving them.
        let copyable = !e.is_dir && e.can_open != Some(false) && !is_binary(&e.name);
        item("edit-copy-symbolic", if copyable { t("Copy…") } else { t("Copy (text files only)") }, copyable, false, |s, e| s.start_clip(e, true));
        item("folder-download-symbolic", if e.is_dir { t("Download as zip") } else { t("Download to phone") }, self.ctx.download.borrow().is_none(), false, |s, e| s.download(e));
        if !e.is_dir && e.name.to_lowercase().ends_with(".zip") {
            item("package-x-generic-symbolic", t("Extract here"), true, false, |s, e| s.unzip(e));
        }
        item("user-trash-symbolic", t("Delete"), true, true, |s, e| {
            let body = if e.is_dir { t("This folder and everything inside it will be permanently deleted. This can't be undone.") } else { t("This file will be permanently deleted. This can't be undone.") };
            let (w, e2) = (Rc::downgrade(s), e.clone());
            crate::ui::widgets::confirm(s.ctx.win.widget(), &f("Delete {name}?", &[("name", &e.name)]), body, t("Delete"), true, move || {
                if let Some(s) = w.upgrade() {
                    s.delete_entry(&e2);
                }
            });
        });
        crate::ui::menus::fill(&pop, &b);
        pop.set_parent(anchor);
        pop.connect_closed(|p| {
            let p = p.clone();
            glib::idle_add_local_once(move || p.unparent());
        });
        pop.popup();
    }

    fn new_entry_dialog(self: &Rc<Self>, folder: bool) {
        let w = Rc::downgrade(self);
        let (title, hint) = if folder { (t("New folder"), t("Folder name")) } else { (t("New file"), t("File name, e.g. notes.txt")) };
        name_dialog(self.ctx.win.widget(), title, hint, "", t("Create"), move |n| {
            if let Some(s) = w.upgrade() {
                s.create_entry(n, folder);
            }
        });
    }

    /// Runs [job] on Tokio; on success shows its message and reopens [folder] after [delay_ms].
    fn act<Fut>(self: &Rc<Self>, folder: String, delay_ms: u64, clear_clip: bool, job: impl FnOnce(crate::api::Api, String) -> Fut + 'static)
    where
        Fut: std::future::Future<Output = Result<String, CraftyError>> + Send + 'static,
    {
        let me = self.clone();
        rt::spawn_local(async move {
            let fut = job(me.ctx.api.clone(), me.ctx.id.clone());
            match rt::run(fut).await {
                Ok(msg) => {
                    me.ctx.toast(&msg);
                    if clear_clip {
                        me.clip.replace(None);
                    }
                    if delay_ms > 0 {
                        glib::timeout_future(std::time::Duration::from_millis(delay_ms)).await;
                    }
                    me.open_folder(Some(folder));
                }
                Err(e) => me.ctx.toast(&e.message),
            }
        });
    }

    fn create_entry(self: &Rc<Self>, name: String, directory: bool) {
        let Some(folder) = self.path.borrow().clone() else { return };
        if !self.in_server_folder(&folder) {
            return;
        }
        if !is_safe_entry_name(name.trim()) {
            self.ctx.toast(t("Use a plain name, without / or \\."));
            return;
        }
        let f2 = folder.clone();
        self.act(folder, 0, false, move |api, id| async move {
            api.create_entry(&id, &f2, &name, directory).await?;
            Ok(if directory { t("Folder created") } else { t("File created") }.to_string())
        });
    }

    fn start_clip(self: &Rc<Self>, entry: &FileEntry, copy: bool) {
        let Some(folder) = self.path.borrow().clone() else { return };
        self.clip.replace(Some(Clip { entry: entry.clone(), from: folder, copy }));
        self.render();
    }

    fn rename_entry(self: &Rc<Self>, entry: &FileEntry, new_name: String) {
        let Some(folder) = self.path.borrow().clone() else { return };
        if !self.inside_server(&entry.path) {
            return;
        }
        // A rename stays in the same folder: a name with a separator or ".." would move the item elsewhere.
        if !is_safe_entry_name(new_name.trim()) {
            self.ctx.toast(t("Use a plain name, without / or \\."));
            return;
        }
        let path = entry.path.clone();
        self.act(folder, 0, false, move |api, id| async move {
            api.rename_entry(&id, &path, &new_name).await?;
            Ok(f("Renamed to {name}", &[("name", &new_name)]))
        });
    }

    /// Pastes the clipped item into the folder that's open now.
    fn paste_here(self: &Rc<Self>) {
        let Some(c) = self.clip.borrow().clone() else { return };
        let Some(dest) = self.path.borrow().clone() else { return };
        let Some(root) = self.root_trim() else { return };
        if !self.inside_server(&c.entry.path) || !(dest.trim_end_matches('/') == root || self.inside_server(&dest)) {
            return;
        }
        if c.copy {
            let taken: Vec<String> = self.entries.borrow().iter().map(|e| e.name.clone()).collect();
            let target = unique_name(&c.entry.name, &taken);
            let (d2, src) = (dest.clone(), c.entry.path.clone());
            self.act(dest, 0, true, move |api, id| async move {
                let text = match api.browse(&id, &src).await? {
                    FileResult::Text(x) => x,
                    FileResult::Folder(_) => return Err(CraftyError::new(0, "FOLDER", t("Folders can't be copied."))),
                };
                api.create_entry(&id, &d2, &target, false).await?;
                api.save_file(&id, &join(&d2, &target), &text).await?;
                Ok(f("Copied to {name}", &[("name", &target)]))
            });
        } else {
            let dest_trim = dest.trim_end_matches('/');
            let src_trim = c.entry.path.trim_end_matches('/');
            if dest_trim == c.from.trim_end_matches('/') {
                self.ctx.toast(t("It's already in this folder."));
                return;
            }
            if c.entry.is_dir && (dest_trim == src_trim || dest_trim.starts_with(&format!("{src_trim}/"))) {
                self.ctx.toast(t("A folder can't be moved into itself."));
                return;
            }
            if self.entries.borrow().iter().any(|e| e.name == c.entry.name) {
                self.ctx.toast(&f("This folder already has an item called {name}.", &[("name", &c.entry.name)]));
                return;
            }
            let new_name = relative_path(&c.from, &dest) + &c.entry.name;
            self.act(dest, 0, true, move |api, id| async move {
                api.rename_entry(&id, &c.entry.path, &new_name).await?;
                Ok(f("Moved {name}", &[("name", &c.entry.name)]))
            });
        }
    }

    fn delete_entry(self: &Rc<Self>, entry: &FileEntry) {
        let Some(folder) = self.path.borrow().clone() else { return };
        // Never delete the server's own folder or anything outside it.
        if !self.inside_server(&entry.path) {
            self.ctx.toast(t("That item isn't inside this server's folder."));
            return;
        }
        let e2 = entry.clone();
        self.act(folder, 0, false, move |api, id| async move {
            api.delete_entry(&id, &e2.path).await?;
            Ok(f("Deleted {name}", &[("name", &e2.name)]))
        });
    }

    fn unzip(self: &Rc<Self>, entry: &FileEntry) {
        let Some(folder) = self.path.borrow().clone() else { return };
        if !self.inside_server(&entry.path) {
            return;
        }
        self.ctx.toast(&f("Extracting {name}…", &[("name", &entry.name)]));
        let e2 = entry.clone();
        self.act(folder, 800, false, move |api, id| async move {
            api.unzip(&id, &e2.path).await?;
            Ok(f("Extracted {name}", &[("name", &e2.name)]))
        });
    }

    /// Saves a file (or a folder, which Crafty zips first) from the server's folder onto the phone.
    fn download(self: &Rc<Self>, entry: &FileEntry) {
        if !self.inside_server(&entry.path) {
            return;
        }
        let name = if entry.is_dir { format!("{}.zip", entry.name) } else { entry.name.clone() };
        let (ctx, e2) = (self.ctx.clone(), entry.clone());
        crate::ui::ctx::save_as(&self.ctx.win, &name, move |dest| ctx.start_download(e2.name.clone(), Some(e2.path.clone()), None, dest));
    }

    fn pick_upload(self: &Rc<Self>) {
        let w = Rc::downgrade(self);
        crate::ui::ctx::open_file(&self.ctx.win, move |p| {
            if let Some(s) = w.upgrade() {
                s.upload(p);
            }
        });
    }

    /// Uploads a picked file into the open folder.
    fn upload(self: &Rc<Self>, local: std::path::PathBuf) {
        let Some(folder) = self.path.borrow().clone() else { return };
        if self.upload.get().is_some() || !self.in_server_folder(&folder) {
            return;
        }
        self.upload.set(Some(0.0));
        self.render();
        let (tx, rx) = async_channel::unbounded::<f64>();
        let me = self.clone();
        rt::spawn_local(async move {
            while let Ok(p) = rx.recv().await {
                if me.upload.get().is_some() {
                    me.upload.set(Some(p));
                    me.render_upload();
                }
            }
        });
        let me = self.clone();
        rt::spawn_local(async move {
            let (api, id, f2) = (me.ctx.api.clone(), me.ctx.id.clone(), folder.clone());
            let r = rt::run(async move {
                api.upload(&id, &f2, local, move |p| {
                    let _ = tx.try_send(p);
                })
                .await
            })
            .await;
            me.upload.set(None);
            me.render();
            match r {
                Ok(name) => {
                    me.ctx.toast(&f("Uploaded {name}", &[("name", &name)]));
                    me.open_folder(Some(folder));
                }
                Err(e) => {
                    me.ctx.toast(&e.message);
                    if e.kind == crate::api::NO_ANSWER {
                        me.open_folder(Some(folder));
                    }
                }
            }
        });
    }
}

/// The line showing a download to the phone (name, bytes so far, Cancel); hidden when none runs.
pub fn download_progress(ctx: &Rc<Ctx>) -> gtk::Widget {
    let b = vbox(4);
    b.set_margin_start(16);
    b.set_margin_end(16);
    b.set_margin_top(6);
    b.set_margin_bottom(6);
    let top = hbox(8);
    let l = label("", &["caption"]);
    l.set_wrap(false);
    l.set_ellipsize(gtk::pango::EllipsizeMode::End);
    l.set_hexpand(true);
    top.append(&l);
    let cancel = gtk::Button::builder().label(t("Cancel")).css_classes(["flat"]).valign(gtk::Align::Center).build();
    let g = weak(ctx, |c| c.cancel_download());
    cancel.connect_clicked(move |_| g());
    top.append(&cancel);
    b.append(&top);
    // Crafty doesn't say how big a download is, so the bar can't show a percentage.
    b.append(&pulsing_bar());
    let update = {
        let (bw, lw) = (b.downgrade(), l.downgrade());
        move |ctx: &Ctx| -> bool {
            let (Some(b), Some(l)) = (bw.upgrade(), lw.upgrade()) else { return false };
            match ctx.download.borrow().as_ref() {
                Some((name, bytes)) => {
                    l.set_label(&f("Downloading {name} · {size}", &[("name", name), ("size", &glib::format_size(*bytes))]));
                    b.set_visible(true);
                }
                None => b.set_visible(false),
            }
            true
        }
    };
    update(ctx);
    let w = Rc::downgrade(ctx);
    ctx.listen(move |what| {
        let Some(c) = w.upgrade() else { return false };
        if what == "download" { update(&c) } else { true }
    });
    b.upcast()
}

// ---------------------------------------------------------------- file editor

const MAX_EDIT_CHARS: usize = 512 * 1024;

struct Editor {
    win: Window,
    api: crate::api::Api,
    id: String,
    path: String,
    name: String,
    page: glib::WeakRef<adw::NavigationPage>,
    title: BackBar,
    content: gtk::Stack,
    error_box: gtk::Box,
    buffer: gtk::TextBuffer,
    save: gtk::Stack,
    save_btn: gtk::Button,
    loaded: Cell<bool>,
}

/// The text editor for one file of the server.
pub fn editor_page(win: &Window, server_id: &str, path: &str) -> adw::NavigationPage {
    let name = path.rsplit('/').next().unwrap_or(path).to_string();
    let tv = adw::ToolbarView::new();
    // The back button asks about unsaved changes first.
    let title = BackBar::new(&name, Some(path), Some(Box::new(|| {})));
    let hb = title.hb.clone();
    let back = title.back.clone();
    let save = gtk::Stack::new();
    let save_btn = icon_btn("document-save-symbolic", t("Save"));
    save_btn.remove_css_class("flat");
    save_btn.add_css_class("icon-square");
    save_btn.set_sensitive(false);
    save.add_named(&save_btn, Some("button"));
    let spin = adw::Spinner::new();
    spin.set_size_request(22, 22);
    save.add_named(&spin, Some("spinner"));
    hb.pack_end(&save);
    let wrap = gtk::ToggleButton::builder().label(t("Wrap")).css_classes(["chip"]).valign(gtk::Align::Center).build();
    // Large text: above the file's text. In the head it left one letter of the file's name.
    let large = crate::ui::ctrl::text_above(130);
    if large {
        title.title.set_lines(3);
    } else {
        hb.pack_end(&wrap);
    }
    tv.add_top_bar(&hb);

    let content = gtk::Stack::new();
    content.add_named(&crate::ui::widgets::spinner(), Some("loading"));
    let error_box = vbox(0);
    error_box.set_margin_start(16);
    error_box.set_margin_end(16);
    error_box.set_margin_top(16);
    error_box.set_valign(gtk::Align::Start);
    content.add_named(&error_box, Some("error"));
    let view = gtk::TextView::builder().monospace(true).top_margin(12).bottom_margin(12).left_margin(12).right_margin(12).wrap_mode(gtk::WrapMode::None).build();
    view.add_css_class("editor");
    view.set_input_hints(gtk::InputHints::NO_SPELLCHECK);
    let sw = gtk::ScrolledWindow::builder().child(&view).vexpand(true).hexpand(true).build();
    sw.add_css_class("editor");
    if large {
        let col = vbox(8);
        wrap.set_halign(gtk::Align::End);
        wrap.set_margin_top(8);
        wrap.set_margin_end(16);
        col.append(&wrap);
        col.append(&sw);
        content.add_named(&col, Some("edit"));
    } else {
        content.add_named(&sw, Some("edit"));
    }
    tv.set_content(Some(&content));
    let page = adw::NavigationPage::builder().title(&name).child(&tv).build();

    let st = Rc::new(Editor {
        win: win.clone(),
        api: win.api(),
        id: server_id.to_string(),
        path: path.to_string(),
        name,
        page: page.downgrade(),
        title,
        content,
        error_box,
        buffer: view.buffer(),
        save,
        save_btn: save_btn.clone(),
        loaded: Cell::new(false),
    });
    wrap.connect_toggled(move |b| view.set_wrap_mode(if b.is_active() { gtk::WrapMode::WordChar } else { gtk::WrapMode::None }));
    let g = weak(&st, |s| s.leave());
    back.connect_clicked(move |_| g());
    let g = weak(&st, |s| s.save());
    save_btn.connect_clicked(move |_| g());
    let g = weak(&st, |s| s.dirty_changed());
    st.buffer.connect_modified_changed(move |_| g());
    // Ctrl+S saves.
    let sc = gtk::ShortcutController::new();
    let g = weak(&st, |s| {
        if s.dirty() {
            s.save()
        }
    });
    sc.add_shortcut(gtk::Shortcut::new(
        gtk::ShortcutTrigger::parse_string("<Control>s"),
        Some(gtk::CallbackAction::new(move |_, _| {
            g();
            glib::Propagation::Stop
        })),
    ));
    page.add_controller(sc);
    st.load();
    keep_alive(&tv, st);
    page
}

impl Editor {
    fn dirty(&self) -> bool {
        self.loaded.get() && self.buffer.is_modified()
    }

    fn dirty_changed(&self) {
        let d = self.dirty();
        self.title.set_title(&if d { format!("{} •", self.name) } else { self.name.clone() });
        self.save_btn.set_sensitive(d);
        // The back gesture and Escape would skip the unsaved-changes question.
        if let Some(p) = self.page.upgrade() {
            p.set_can_pop(!d);
        }
    }

    fn text(&self) -> String {
        self.buffer.text(&self.buffer.start_iter(), &self.buffer.end_iter(), false).to_string()
    }

    fn load(self: &Rc<Self>) {
        self.content.set_visible_child_name("loading");
        let me = self.clone();
        rt::spawn_local(async move {
            let (api, id, path) = (me.api.clone(), me.id.clone(), me.path.clone());
            let r = rt::run(async move { api.browse(&id, &path).await }).await;
            let error = match r {
                Ok(FileResult::Text(c)) => {
                    let n = c.chars().count();
                    if n > MAX_EDIT_CHARS {
                        Some(f("This file is too large to edit on a phone ({size} KB).", &[("size", &(n / 1024))]))
                    } else {
                        me.buffer.set_text(&c);
                        me.buffer.place_cursor(&me.buffer.start_iter());
                        me.buffer.set_modified(false);
                        me.loaded.set(true);
                        // For checking flows on a device: CRAFTYCTRL_TYPE=<text> adds a line and saves.
                        if let Ok(extra) = crate::test_env("CRAFTYCTRL_TYPE") {
                            unsafe { std::env::remove_var("CRAFTYCTRL_TYPE") };
                            me.buffer.insert(&mut me.buffer.end_iter(), &format!("{extra}\n"));
                            let m2 = me.clone();
                            gtk::glib::timeout_add_local_once(std::time::Duration::from_secs(1), move || m2.save());
                        }
                        None
                    }
                }
                Ok(FileResult::Folder(_)) => Some(t("Crafty returned a folder listing instead of the file's text.").to_string()),
                Err(e) => Some(if e.message.is_empty() { t("Couldn't open the file.").to_string() } else { e.message }),
            };
            match error {
                Some(e) => {
                    clear(&me.error_box);
                    let retry: Rc<dyn Fn()> = Rc::new(weak(&me, |s| s.load()));
                    me.error_box.append(&error_banner(&e, Some(retry)));
                    me.content.set_visible_child_name("error");
                }
                None => me.content.set_visible_child_name("edit"),
            }
            me.dirty_changed();
        });
    }

    fn save(self: &Rc<Self>) {
        if self.save.visible_child_name().as_deref() == Some("spinner") {
            return;
        }
        self.save.set_visible_child_name("spinner");
        let text = self.text();
        let me = self.clone();
        rt::spawn_local(async move {
            let (api, id, path, t2) = (me.api.clone(), me.id.clone(), me.path.clone(), text.clone());
            let r = rt::run(async move { api.save_file(&id, &path, &t2).await }).await;
            me.save.set_visible_child_name("button");
            match r {
                Ok(()) => {
                    // Edits made while saving stay unsaved.
                    if me.text() == text {
                        me.buffer.set_modified(false);
                    }
                    me.win.toast(t("Saved. Most settings apply after a server restart."));
                }
                Err(e) => me.win.toast(if e.message.is_empty() { t("Couldn't save.") } else { &e.message }),
            }
        });
    }

    fn leave(self: &Rc<Self>) {
        if !self.dirty() {
            self.win.pop();
            return;
        }
        let d = adw::AlertDialog::new(Some(t("Discard changes?")), Some(&f("You have unsaved edits to {name}.", &[("name", &self.name)])));
        d.connect_map(|d| crate::ui::widgets::whole_buttons(d.upcast_ref()));
        d.add_responses(&[("keep", t("Keep editing")), ("discard", t("Discard"))]);
        d.set_response_appearance("discard", adw::ResponseAppearance::Destructive);
        d.set_default_response(Some("keep"));
        d.set_close_response("keep");
        let w = Rc::downgrade(self);
        d.connect_response(None, move |_, r| {
            if r == "discard" {
                if let Some(s) = w.upgrade() {
                    s.buffer.set_modified(false);
                    s.win.pop();
                }
            }
        });
        d.present(Some(self.win.widget()));
    }
}
