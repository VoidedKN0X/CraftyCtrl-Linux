// SPDX-License-Identifier: GPL-3.0-only
//! The Ctrl / Pulse building blocks (Ctrl.kt, Pulse.kt, Components.kt, Charts.kt): the wordmark, the
//! profile picture, mono labels, the screen header, cards, the accent hero with its ring, metric cards,
//! list rows with a status square, meters, sparkline bars and line charts.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

use crate::i18n::t;
use crate::ui::widgets::*;
use crate::ui::window::Window;

/// "CRAFTY/CTRL" with the slash in the accent colour.
pub fn wordmark(name: &str) -> gtk::Label {
    let l = gtk::Label::new(None);
    l.set_markup(&format!("{}<span foreground=\"#34D399\">/</span>CTRL", glib::markup_escape_text(&name.to_uppercase())));
    l.add_css_class("wordmark");
    l.set_xalign(0.0);
    l
}

/// Section label: mono, upper case, wide tracking, muted.
pub fn ctrl_label(text: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(&text.to_uppercase()));
    l.add_css_class("ctrl-label");
    l.set_xalign(0.0);
    l
}

/// Up to two initials: "alex" -> "AL", "Alex Smith" -> "AS".
pub fn initials_of(name: &str) -> String {
    let words: Vec<&str> = name.split(|c: char| c.is_whitespace() || c == '.' || c == '_' || c == '-').filter(|w| !w.is_empty()).collect();
    let s: String = match words.len() {
        0 => String::new(),
        1 => words[0].chars().take(2).collect(),
        _ => words.iter().take(2).filter_map(|w| w.chars().next()).collect(),
    };
    s.to_uppercase()
}

/// The profile picture at the top right: initials (or the figure), with an accent square while connected.
pub fn avatar_button(win: &Window, on: impl Fn() + 'static) -> gtk::Widget {
    let name = win.panel().and_then(|p| p.username).unwrap_or_default();
    let ini = initials_of(&name);
    let b = gtk::Button::new();
    b.add_css_class("avatar");
    b.set_valign(gtk::Align::Center);
    b.set_tooltip_text(Some(t("You")));
    if ini.is_empty() {
        b.set_icon_name("avatar-default-symbolic");
    } else {
        b.set_label(&ini);
    }
    b.connect_clicked(move |_| on());
    let o = gtk::Overlay::new();
    o.set_child(Some(&b));
    let dot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    dot.add_css_class("avatar-dot");
    dot.set_halign(gtk::Align::End);
    dot.set_valign(gtk::Align::Start);
    dot.set_can_target(false);
    o.add_overlay(&dot);
    o.set_valign(gtk::Align::Center);
    o.upcast()
}

/// A 44 px rounded-square icon button with a hairline border (header actions).
pub fn icon_button(icon: &str, tooltip: &str, on: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::from_icon_name(icon);
    b.add_css_class("icon-square");
    b.set_tooltip_text(Some(tooltip));
    b.set_valign(gtk::Align::Center);
    b.connect_clicked(move |_| on());
    b
}

/// Main-screen top bar: the wordmark on the left, actions and the profile picture on the right.
pub fn main_top_bar(actions: &[gtk::Widget]) -> gtk::Box {
    let b = hbox(8);
    let w = wordmark("Crafty");
    w.set_hexpand(true);
    b.append(&w);
    for a in actions {
        b.append(a);
    }
    b
}

/// The big screen header: an icon and mono status label, the title, and a muted subtitle.
pub struct Header {
    pub root: gtk::Box,
    pub label: gtk::Label,
    pub subtitle: gtk::Label,
}

pub fn header(icon: &str, label: &str, title: &str, subtitle: &str) -> Header {
    let root = vbox(6);
    root.set_margin_top(14);
    root.set_margin_bottom(18);
    let top = hbox(8);
    let img = gtk::Image::from_icon_name(icon);
    img.add_css_class("accent-text");
    top.append(&img);
    let l = ctrl_label(label);
    l.add_css_class("accent-text");
    top.append(&l);
    root.append(&top);
    let tl = gtk::Label::new(Some(title));
    tl.add_css_class("header-title");
    tl.set_xalign(0.0);
    tl.set_wrap(true);
    root.append(&tl);
    let sub = gtk::Label::new(Some(subtitle));
    sub.add_css_class("data");
    sub.set_xalign(0.0);
    sub.set_wrap(true);
    sub.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    root.append(&sub);
    Header { root, label: l, subtitle: sub }
}

/// A secondary card: surface fill, hairline border, 22 px corners, an optional mono label on top.
pub fn card(title: Option<&str>) -> gtk::Box {
    let b = vbox(10);
    b.add_css_class("ctrl-card");
    if let Some(t0) = title {
        b.append(&ctrl_label(t0));
    }
    b
}

/// "key ........ value" inside a card.
pub fn stat_row(key: &str, value: &str) -> gtk::Box {
    let b = hbox(12);
    let k = gtk::Label::new(Some(key));
    k.add_css_class("dim-label");
    k.set_xalign(0.0);
    k.set_hexpand(true);
    k.set_wrap(true);
    b.append(&k);
    let v = gtk::Label::new(Some(value));
    v.set_xalign(1.0);
    v.set_wrap(true);
    v.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    v.set_selectable(true);
    v.set_max_width_chars(28);
    v.set_justify(gtk::Justification::Right);
    b.append(&v);
    b
}

/// A 6 px progress bar.
pub fn progress(fraction: f64, accent: bool) -> gtk::ProgressBar {
    let p = gtk::ProgressBar::new();
    p.add_css_class("ctrl-progress");
    if accent {
        p.add_css_class("accent");
    }
    p.set_fraction(fraction.clamp(0.0, 1.0));
    p
}

/// A meter: label, value text on the right, and a bar.
pub fn meter(label: &str, percent: Option<f64>, detail: Option<&str>) -> gtk::Box {
    let b = vbox(6);
    let top = hbox(8);
    let l = gtk::Label::new(Some(label));
    l.set_xalign(0.0);
    l.set_hexpand(true);
    l.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    top.append(&l);
    let txt = detail.map(str::to_string).or_else(|| percent.map(|p| format!("{p:.0} %"))).unwrap_or_else(|| "—".into());
    let d = gtk::Label::new(Some(&txt));
    d.add_css_class("data");
    // A long detail ("187.5 GB sur 476.9 GB · 289.4 GB libres") wraps instead of widening the page.
    d.set_wrap(true);
    d.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    d.set_justify(gtk::Justification::Right);
    d.set_xalign(1.0);
    top.append(&d);
    b.append(&top);
    if let Some(p) = percent {
        b.append(&progress(p / 100.0, false));
    }
    b
}

/// A metric card: mono label, a big value with a muted unit, an optional bar and caption.
pub struct Metric {
    pub root: gtk::Box,
    value: gtk::Label,
    unit: gtk::Label,
    bar: gtk::ProgressBar,
    caption: gtk::Label,
}

impl Metric {
    pub fn set(&self, value: &str, unit: Option<&str>, fraction: Option<f64>, caption: Option<&str>) {
        self.value.set_label(value);
        // The number keeps its room and the unit gives way first; a long one ("187.5 GB") is set a
        // little smaller so two cards still fit side by side on a 360 px phone.
        let n = value.chars().count();
        if n > 6 {
            self.value.add_css_class("long");
        } else {
            self.value.remove_css_class("long");
        }
        self.value.set_width_chars(n.min(9) as i32);
        self.unit.set_label(unit.unwrap_or(""));
        self.unit.set_visible(unit.is_some());
        match fraction {
            Some(f) => {
                self.bar.set_fraction(f.clamp(0.0, 1.0));
                self.bar.set_visible(true);
            }
            None => self.bar.set_visible(false),
        }
        self.caption.set_label(caption.unwrap_or(""));
        self.caption.set_visible(caption.is_some());
    }
}

pub fn metric(label: &str, accent_bar: bool) -> Metric {
    let root = vbox(8);
    root.add_css_class("ctrl-card");
    root.set_hexpand(true);
    // Long translations ("SERVEURS EN MARCHE") shorten instead of widening the page.
    let l = ctrl_label(label);
    l.set_ellipsize(gtk::pango::EllipsizeMode::End);
    root.append(&l);
    let row = hbox(0);
    let value = gtk::Label::new(None);
    value.add_css_class("metric-value");
    value.add_css_class("mono");
    value.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let unit = gtk::Label::new(None);
    unit.add_css_class("metric-unit");
    unit.set_valign(gtk::Align::End);
    unit.set_margin_bottom(6);
    unit.set_ellipsize(gtk::pango::EllipsizeMode::End);
    row.append(&value);
    row.append(&unit);
    root.append(&row);
    let bar = progress(0.0, accent_bar);
    root.append(&bar);
    let caption = gtk::Label::new(None);
    caption.add_css_class("data");
    caption.set_xalign(0.0);
    caption.set_wrap(true);
    root.append(&caption);
    Metric { root, value, unit, bar, caption }
}

/// The ring of the Pulse hero: lit for [fraction], with the number inside.
pub struct Ring {
    pub root: gtk::Overlay,
    area: gtk::DrawingArea,
    fraction: Rc<Cell<f64>>,
    pub number: gtk::Label,
    pub unit: gtk::Label,
}

impl Ring {
    pub fn set(&self, fraction: f64, value: &str, unit: Option<&str>) {
        self.fraction.set(fraction.clamp(0.0, 1.0));
        self.area.queue_draw();
        self.number.set_label(value);
        self.unit.set_label(unit.unwrap_or(""));
        self.unit.set_visible(unit.is_some());
    }
}

/// [on_hero]: drawn on the accent hero (dark strokes), else on the background (accent strokes).
pub fn ring(size: i32, on_hero: bool) -> Ring {
    let area = gtk::DrawingArea::new();
    area.set_content_width(size);
    area.set_content_height(size);
    let fraction: Rc<Cell<f64>> = Rc::new(Cell::new(0.0));
    let f2 = fraction.clone();
    area.set_draw_func(move |a, cr, w, h| {
        let c = a.color();
        let (r, g, b) = if on_hero { (c.red() as f64, c.green() as f64, c.blue() as f64) } else { (0.204, 0.827, 0.6) };
        let cx = w as f64 / 2.0;
        let cy = h as f64 / 2.0;
        let lw = (w.min(h) as f64 * 0.07).max(6.0);
        let rad = w.min(h) as f64 / 2.0 - lw;
        cr.set_line_width(lw);
        cr.set_line_cap(gtk::cairo::LineCap::Round);
        cr.set_source_rgba(r, g, b, if on_hero { 0.18 } else { 0.16 });
        cr.arc(cx, cy, rad, 0.0, std::f64::consts::TAU);
        let _ = cr.stroke();
        let fr = f2.get();
        if fr > 0.0 {
            cr.set_source_rgba(r, g, b, 1.0);
            let start = -std::f64::consts::FRAC_PI_2;
            cr.arc(cx, cy, rad, start, start + std::f64::consts::TAU * fr.max(0.01));
            let _ = cr.stroke();
        }
    });
    let root = gtk::Overlay::new();
    root.set_child(Some(&area));
    root.set_halign(gtk::Align::Center);
    let inner = hbox(0);
    inner.set_halign(gtk::Align::Center);
    inner.set_valign(gtk::Align::Center);
    let number = gtk::Label::new(None);
    number.add_css_class("hero-number");
    number.add_css_class("mono");
    let unit = gtk::Label::new(None);
    unit.add_css_class("hero-unit");
    unit.set_valign(gtk::Align::End);
    unit.set_margin_bottom(12);
    inner.append(&number);
    inner.append(&unit);
    root.add_overlay(&inner);
    Ring { root, area, fraction, number, unit }
}

/// The hero card: accent fill, near-black content, a mono label row on top.
#[allow(dead_code)]
pub struct Hero {
    pub root: gtk::Box,
    pub label: gtk::Label,
    pub trailing: gtk::Label,
    pub body: gtk::Box,
}

pub fn hero(label: &str, trailing: Option<&str>) -> Hero {
    let root = vbox(10);
    root.add_css_class("ctrl-hero");
    let top = hbox(8);
    let l = ctrl_label(label);
    l.set_hexpand(true);
    // Long translations ("EN MARCHE · JOUEURS" next to "ACTIF 3 H") must not widen the page.
    l.set_ellipsize(gtk::pango::EllipsizeMode::End);
    top.append(&l);
    let tr = ctrl_label(trailing.unwrap_or(""));
    tr.set_xalign(1.0);
    top.append(&tr);
    root.append(&top);
    let body = vbox(8);
    root.append(&body);
    Hero { root, label: l, trailing: tr, body }
}

/// The Pulse ring hero of the home tabs: the number in a ring, a line and a sub line under it.
#[allow(dead_code)]
pub struct RingHero {
    pub root: gtk::Box,
    pub ring: Ring,
    pub label: gtk::Label,
    pub line: gtk::Label,
    pub sub: gtk::Label,
}

pub fn ring_hero(label: &str) -> RingHero {
    let root = vbox(10);
    root.add_css_class("ctrl-card");
    let l = ctrl_label(label);
    root.append(&l);
    let r = ring(170, false);
    root.append(&r.root);
    let line = gtk::Label::new(None);
    line.add_css_class("mono");
    line.set_halign(gtk::Align::Center);
    root.append(&line);
    let sub = gtk::Label::new(None);
    sub.add_css_class("data");
    sub.set_halign(gtk::Align::Center);
    root.append(&sub);
    RingHero { root, ring: r, label: l, line, sub }
}

/// Sparkline bars: the newest [count] values, scaled to [max].
pub fn bars(values: Rc<RefCell<Vec<f32>>>, max: f32, count: usize, height: i32) -> gtk::DrawingArea {
    let a = gtk::DrawingArea::new();
    a.set_content_height(height);
    a.set_hexpand(true);
    a.set_draw_func(move |a, cr, w, h| {
        let c = a.color();
        let v = values.borrow();
        let shown: Vec<f32> = v.iter().rev().take(count).rev().copied().collect();
        if shown.is_empty() {
            return;
        }
        let gap = 3.0;
        let bw = ((w as f64 - gap * (count as f64 - 1.0)) / count as f64).max(1.0);
        let offset = count - shown.len();
        for (i, val) in shown.iter().enumerate() {
            let frac = (*val / max).clamp(0.03, 1.0) as f64;
            let bh = h as f64 * frac;
            let x = (offset + i) as f64 * (bw + gap);
            let alpha = if i + 6 >= shown.len() { 1.0 } else { 0.45 };
            cr.set_source_rgba(c.red() as f64, c.green() as f64, c.blue() as f64, alpha);
            cr.rectangle(x, h as f64 - bh, bw, bh);
            let _ = cr.fill();
        }
    });
    a
}

/// A line chart of [points] (time, value), 0..[max] (None: scaled to the data), with a faint grid.
pub fn line_chart(points: Vec<(i64, f64)>, max: Option<f64>, color: (f64, f64, f64)) -> gtk::DrawingArea {
    let a = gtk::DrawingArea::new();
    a.set_content_height(150);
    a.set_hexpand(true);
    a.set_draw_func(move |a, cr, w, h| {
        let fg = a.color();
        let (w, h) = (w as f64, h as f64);
        cr.set_source_rgba(fg.red() as f64, fg.green() as f64, fg.blue() as f64, 0.10);
        cr.set_line_width(1.0);
        for i in 0..=4 {
            let y = (h - 1.0) * i as f64 / 4.0 + 0.5;
            cr.move_to(0.0, y);
            cr.line_to(w, y);
        }
        let _ = cr.stroke();
        if points.len() < 2 {
            return;
        }
        let t0 = points.first().unwrap().0 as f64;
        let t1 = points.last().unwrap().0 as f64;
        let span = (t1 - t0).max(1.0);
        let top = max.unwrap_or_else(|| points.iter().map(|p| p.1).fold(1.0, f64::max) * 1.15).max(1.0);
        let xy = |p: &(i64, f64)| ((p.0 as f64 - t0) / span * w, h - (p.1 / top).clamp(0.0, 1.0) * (h - 4.0) - 2.0);
        cr.set_source_rgba(color.0, color.1, color.2, 0.18);
        let (x0, _) = xy(&points[0]);
        cr.move_to(x0, h);
        for p in &points {
            let (x, y) = xy(p);
            cr.line_to(x, y);
        }
        let (xl, _) = xy(points.last().unwrap());
        cr.line_to(xl, h);
        cr.close_path();
        let _ = cr.fill();
        cr.set_source_rgb(color.0, color.1, color.2);
        cr.set_line_width(2.0);
        cr.set_line_join(gtk::cairo::LineJoin::Round);
        for (i, p) in points.iter().enumerate() {
            let (x, y) = xy(p);
            if i == 0 { cr.move_to(x, y) } else { cr.line_to(x, y) }
        }
        let _ = cr.stroke();
    });
    a
}

/// A status square (8 px, 2 px corners) in the state's colour.
pub fn square(class: &str) -> gtk::Box {
    let s = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    s.add_css_class("square");
    s.add_css_class(class);
    s.set_valign(gtk::Align::Center);
    s
}

/// A plain list row: mono meta, the title and a line under it, then a mono status with its square.
pub struct ListRow {
    pub root: gtk::Button,
    title: gtk::Label,
    meta: gtk::Label,
    subtitle: gtk::Label,
    status: gtk::Label,
    sq: gtk::Box,
    class: RefCell<String>,
}

impl ListRow {
    pub fn set(&self, title: &str, meta: &str, subtitle: &str, status: &str, class: &str) {
        self.title.set_label(title);
        self.meta.set_label(meta);
        self.subtitle.set_label(subtitle);
        self.subtitle.set_visible(!subtitle.is_empty());
        self.status.set_label(&status.to_uppercase());
        let old = self.class.replace(class.to_string());
        if old != class {
            if !old.is_empty() {
                self.status.remove_css_class(&old);
                self.sq.remove_css_class(&old);
            }
            self.status.add_css_class(class);
            self.sq.add_css_class(class);
        }
    }
}

pub fn list_row(on: impl Fn() + 'static) -> ListRow {
    let root = gtk::Button::new();
    root.add_css_class("flat");
    root.add_css_class("ctrl-row");
    let b = hbox(12);
    let meta = gtk::Label::new(None);
    meta.add_css_class("data");
    meta.set_width_chars(6);
    meta.set_xalign(0.0);
    meta.set_valign(gtk::Align::Start);
    meta.set_margin_top(3);
    b.append(&meta);
    let mid = vbox(2);
    mid.set_hexpand(true);
    let title = gtk::Label::new(None);
    title.add_css_class("ctrl-row-title");
    title.set_xalign(0.0);
    title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    mid.append(&title);
    let subtitle = gtk::Label::new(None);
    subtitle.add_css_class("data");
    subtitle.set_xalign(0.0);
    subtitle.set_wrap(true);
    mid.append(&subtitle);
    b.append(&mid);
    let right = hbox(6);
    right.set_valign(gtk::Align::Start);
    right.set_margin_top(4);
    let status = gtk::Label::new(None);
    status.add_css_class("status-text");
    let sq = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    sq.add_css_class("square");
    sq.set_valign(gtk::Align::Center);
    right.append(&status);
    right.append(&sq);
    b.append(&right);
    root.set_child(Some(&b));
    root.connect_clicked(move |_| on());
    ListRow { root, title, meta, subtitle, status, sq, class: RefCell::new(String::new()) }
}

/// An error banner with an optional Retry.
pub fn error_banner(text: &str, retry: Option<Rc<dyn Fn()>>) -> gtk::Box {
    let b = hbox(8);
    b.add_css_class("banner-error");
    let l = label(text, &[]);
    l.set_hexpand(true);
    b.append(&l);
    if let Some(r) = retry {
        let btn = gtk::Button::with_label(t("Retry"));
        btn.add_css_class("flat");
        btn.set_valign(gtk::Align::Center);
        btn.connect_clicked(move |_| r());
        b.append(&btn);
    }
    b
}

/// An empty or error state in the middle of a tab: icon, title, text and an optional button.
pub fn empty_state(icon: &str, title: &str, body: &str, action: Option<(&str, Rc<dyn Fn()>)>) -> adw::StatusPage {
    let p = adw::StatusPage::builder().icon_name(icon).title(title).description(glib::markup_escape_text(body)).build();
    p.add_css_class("compact");
    if let Some((text, on)) = action {
        let b = gtk::Button::with_label(text);
        b.add_css_class("pill");
        b.add_css_class("suggested-action");
        b.set_halign(gtk::Align::Center);
        b.connect_clicked(move |_| on());
        p.set_child(Some(&b));
    }
    p
}

/// Runs [f] every [ms] while [widget] is on screen and the window is shown; stops when the widget is gone.
pub fn poll_while_visible(widget: &impl IsA<gtk::Widget>, ms: impl Fn() -> u64 + 'static, f: impl Fn() + 'static) {
    let f: Rc<dyn Fn()> = Rc::new(f);
    let ms: Rc<dyn Fn() -> u64> = Rc::new(ms);
    fn schedule(weak: glib::WeakRef<gtk::Widget>, ms: Rc<dyn Fn() -> u64>, f: Rc<dyn Fn()>) {
        let wait = ms();
        glib::timeout_add_local_once(std::time::Duration::from_millis(wait), move || {
            let Some(w) = weak.upgrade() else { return };
            let shown = w.is_mapped() && w.root().map(|r| r.is_visible()).unwrap_or(false) && !crate::data::lock::is_locked();
            if shown {
                f();
            }
            schedule(weak, ms, f);
        });
    }
    let w: gtk::Widget = widget.clone().upcast();
    schedule(w.downgrade(), ms, f);
}

/// The live refresh interval for open screens (Settings › Live stats).
pub fn refresh_ms() -> u64 {
    crate::data::prefs::load().live_refresh_seconds as u64 * 1000
}

/// "Pull to refresh" for a scrolled list: dragging past the top calls [f].
pub fn pull_to_refresh(sw: &gtk::ScrolledWindow, f: impl Fn() + 'static) {
    sw.connect_edge_overshot(move |_, pos| {
        if pos == gtk::PositionType::Top {
            f();
        }
    });
}

/// A pushed page with a back button and a title (CtrlTopBar).
pub fn sub_page(title: &str, subtitle: Option<&str>, child: &impl IsA<gtk::Widget>) -> (adw::NavigationPage, adw::HeaderBar) {
    let tv = adw::ToolbarView::new();
    let hb = adw::HeaderBar::new();
    let wt = adw::WindowTitle::new(title, subtitle.unwrap_or(""));
    hb.set_title_widget(Some(&wt));
    tv.add_top_bar(&hb);
    tv.set_content(Some(child));
    (adw::NavigationPage::builder().title(title).child(&tv).build(), hb)
}

