// SPDX-License-Identifier: GPL-3.0-only
//! The Ctrl Tonal building blocks (Ctrl.kt, Pulse.kt, Island.kt, Series.kt, Charts.kt): the wordmark, the
//! profile picture, labels, the screen header, cards, the hero ring, metric readouts, list rows with a
//! status square, meters, sparkline bars, line charts, the floating tab bar and sub screen top bars.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

use crate::i18n::t;
use crate::ui::widgets::*;
use crate::ui::window::Window;

/// CtrlWordmark: "CraftyCtrl" in the muted tone (titleSmall).
pub fn wordmark(name: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(&format!("{name}Ctrl")));
    l.add_css_class("wordmark");
    l.set_xalign(0.0);
    l
}

/// CtrlLabel: a small muted label (the system font, 11, medium; no capitals since Pulse).
pub fn ctrl_label(text: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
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

/// CtrlAvatar: the profile picture at the top right, a 44 px rounded square with the initials (or the
/// figure), and a small accent square at the corner while connected.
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
    // (Its text, the initial, is its name otherwise.)
    b.reset_relation(gtk::AccessibleRelation::LabelledBy);
    b.update_property(&[gtk::accessible::Property::Label(t("Account and settings"))]);
    b.connect_clicked(move |_| on());
    let o = gtk::Overlay::new();
    o.set_child(Some(&b));
    let dot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    dot.add_css_class("avatar-dot");
    dot.set_halign(gtk::Align::End);
    dot.set_valign(gtk::Align::End);
    dot.set_can_target(false);
    o.add_overlay(&dot);
    o.set_valign(gtk::Align::Center);
    o.upcast()
}

/// CtrlIconButton: a 44 px rounded-square icon button with a thin edge (back, close, header actions).
pub fn icon_button(icon: &str, tooltip: &str, on: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::from_icon_name(icon);
    b.add_css_class("icon-square");
    b.set_tooltip_text(Some(tooltip));
    b.set_valign(gtk::Align::Center);
    b.connect_clicked(move |_| on());
    b
}

/// CtrlMainTopBar: the wordmark on the left, actions and the profile picture on the right, 56 tall.
pub fn main_top_bar(actions: &[gtk::Widget]) -> gtk::Box {
    let b = hbox(10);
    b.set_size_request(-1, 56);
    let w = wordmark("Crafty");
    w.set_hexpand(true);
    b.append(&w);
    for a in actions {
        b.append(a);
    }
    b
}

/// CtrlHeader: a small label over the tab's title (24, semibold) and one muted line of context.
pub struct Header {
    pub root: gtk::Box,
    pub label: gtk::Label,
    pub subtitle: gtk::Label,
}

pub fn header(label: &str, title: &str, subtitle: &str) -> Header {
    let root = vbox(6);
    root.set_margin_top(14);
    root.set_margin_bottom(22);
    let l = ctrl_label(label);
    l.set_ellipsize(gtk::pango::EllipsizeMode::End);
    root.append(&l);
    let tl = gtk::Label::new(Some(title));
    tl.add_css_class("header-title");
    tl.set_xalign(0.0);
    tl.set_ellipsize(gtk::pango::EllipsizeMode::End);
    root.append(&tl);
    let sub = gtk::Label::new(Some(subtitle));
    sub.add_css_class("data");
    sub.set_xalign(0.0);
    sub.set_wrap(true);
    sub.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    root.append(&sub);
    Header { root, label: l, subtitle: sub }
}

/// CtrlCard: a solid rounded block in the surface tone (28 px corners), an optional label on top.
pub fn card(title: Option<&str>) -> gtk::Box {
    let b = vbox(10);
    b.add_css_class("ctrl-card");
    if let Some(t0) = title {
        b.append(&ctrl_label(t0));
    }
    b
}

/// StatRow: the label on the left, the value muted on the right.
pub fn stat_row(key: &str, value: &str) -> gtk::Box {
    let b = hbox(12);
    let k = gtk::Label::new(Some(key));
    k.add_css_class("dim-label");
    k.set_xalign(0.0);
    k.set_hexpand(true);
    k.set_wrap(true);
    b.append(&k);
    let v = gtk::Label::new(Some(value));
    v.add_css_class("data");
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

/// Meter: label, value text on the right, and a bar that turns amber and red as it fills.
pub fn meter(label: &str, percent: Option<f64>, detail: Option<&str>) -> gtk::Box {
    let b = vbox(6);
    let top = hbox(8);
    let l = gtk::Label::new(Some(label));
    l.set_xalign(0.0);
    l.set_hexpand(true);
    if text_above(129) {
        // (Large text: "Arbeitsspeicher" was only "Ar…her".)
        l.set_wrap(true);
        l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        l.set_lines(3);
        l.set_ellipsize(gtk::pango::EllipsizeMode::End);
    } else {
        l.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    }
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
        let bar = progress(p / 100.0, false);
        if p >= 90.0 {
            bar.add_css_class("critical");
        } else if p >= 75.0 {
            bar.add_css_class("warn");
        }
        b.append(&bar);
    }
    b
}

/// CtrlMetricCard: a label, a 30 px value with a muted unit, an optional bar and caption; no box (Pulse).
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
        // A long number ("187.5 GB") is set a little smaller so two cards still fit side by side on
        // a 360 px phone; a unit that doesn't fit next to it (" / 1.0 TB") goes on the next line.
        let n = value.chars().count();
        if n > 4 {
            self.value.add_css_class("long");
        } else {
            self.value.remove_css_class("long");
        }
        // The space before " / 16.0 GB" is the row's own spacing, so a unit that moved to the
        // next line starts at the edge.
        self.unit.set_label(unit.unwrap_or("").trim_start());
        self.unit.set_margin_start(if unit.is_some_and(|u| u.starts_with(' ')) { 5 } else { 0 });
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
    let root = vbox(10);
    root.add_css_class("metric");
    root.set_hexpand(true);
    // Long translations ("SERVEURS EN MARCHE") shorten instead of widening the page.
    let l = ctrl_label(label);
    l.set_ellipsize(gtk::pango::EllipsizeMode::End);
    // (Large text: smaller letters until it's whole. A frame later: the card has its new width by then.)
    super::fit::when_sized(&l, |l, _| {
        l.add_tick_callback(|l, _| {
            let room = l.width();
            if room == 0 {
                return gtk::glib::ControlFlow::Continue;
            }
            l.set_attributes(None);
            l.set_height_request(-1);
            let wide = l.measure(gtk::Orientation::Horizontal, -1).1;
            if wide > room {
                // (As high as before, or the number below stands higher than the one beside it.)
                l.set_height_request(l.measure(gtk::Orientation::Vertical, -1).1);
                let small = gtk::pango::AttrList::new();
                small.insert(gtk::pango::AttrFloat::new_scale(f64::max(room as f64 / wide as f64 * 0.98, 0.65)));
                l.set_attributes(Some(&small));
            }
            gtk::glib::ControlFlow::Break
        });
    });
    root.append(&l);
    // The number and its unit side by side; the unit wraps under the number when the card is too
    // narrow for both ("540.0 GB" over "/ 1.0 TB"), instead of being cut off.
    let row = adw::WrapBox::builder().child_spacing(0).line_spacing(0).valign(gtk::Align::Start).build();
    let value = gtk::Label::new(None);
    value.add_css_class("metric-value");
    // (Very large text: "GB" goes under the number.)
    value.set_wrap(true);
    value.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    value.set_xalign(0.0);
    let unit = gtk::Label::new(None);
    unit.add_css_class("metric-unit");
    unit.set_valign(gtk::Align::End);
    unit.set_margin_bottom(6);
    unit.set_ellipsize(gtk::pango::EllipsizeMode::End);
    row.append(&value);
    row.append(&unit);
    root.append(&row);
    // The bar sits at the card's lower edge, so two cards side by side keep their bars level when
    // only one of them needed the second line.
    let bar = progress(0.0, accent_bar);
    bar.set_vexpand(true);
    bar.set_valign(gtk::Align::End);
    root.append(&bar);
    let caption = gtk::Label::new(None);
    caption.add_css_class("data");
    caption.set_xalign(0.0);
    caption.set_wrap(true);
    root.append(&caption);
    // Set by hand: the bar's wish for spare height stays inside the card and doesn't stretch the page.
    root.set_vexpand(false);
    Metric { root, value, unit, bar, caption }
}

/// CtrlHeroRing: one ring showing [fraction] in the accent, a sweep from the accent to a lighter tint and
/// back, over a soft glow, with the number inside. 236 by 236 with an 18 wide stroke; it fills up
/// over 0.9 s the first time.
pub struct Ring {
    pub root: gtk::Overlay,
    area: gtk::DrawingArea,
    shown: Rc<Cell<f64>>,
    target: Rc<Cell<f64>>,
    from: Rc<Cell<(f64, i64)>>,
    animating: Rc<Cell<bool>>,
    pub number: gtk::Label,
    pub unit: gtk::Label,
    /// The label inside the ring under the number (PulseRingHero), hidden when empty.
    pub label: gtk::Label,
}

const RING_SIZE: i32 = 236;
const RING_STROKE: f64 = 18.0;

impl Ring {
    pub fn set(&self, fraction: f64, value: &str, unit: Option<&str>) {
        let f = fraction.clamp(0.0, 1.0);
        if (self.target.get() - f).abs() > 1e-6 {
            self.target.set(f);
            if (self.shown.get() - f).abs() < 0.004 || !self.area.is_mapped() {
                // Too small to see, or off screen: no animation (and no frames) for it.
                self.shown.set(f);
                self.area.queue_draw();
            } else if self.shown.get() > 0.0 {
                // It fills up once; a new load every few seconds is drawn at once. Moving there frame by
                // frame kept the screen drawing for a good part of the time.
                self.from.set((f, glib::monotonic_time()));
                self.shown.set(f);
                self.area.queue_draw();
            } else {
                self.from.set((self.shown.get(), glib::monotonic_time()));
                // One animation at a time: a running one just heads for the new value.
                if !self.animating.replace(true) {
                    let (area, shown, target, from, animating) = (self.area.downgrade(), self.shown.clone(), self.target.clone(), self.from.clone(), self.animating.clone());
                    // From a timer, about 14 pictures a second: a tick callback runs the window's frame
                    // clock at the screen's full rate for as long as it lasts.
                    glib::timeout_add_local(std::time::Duration::from_millis(70), move || {
                        let Some(area) = area.upgrade() else { return glib::ControlFlow::Break };
                        let (start, t0) = from.get();
                        let p = ((glib::monotonic_time() - t0) as f64 / 900_000.0).min(1.0);
                        shown.set(start + (target.get() - start) * (1.0 - (1.0 - p).powi(3)));
                        area.queue_draw();
                        if p >= 1.0 {
                            animating.set(false);
                            return glib::ControlFlow::Break;
                        }
                        glib::ControlFlow::Continue
                    });
                }
            }
        }
        self.number.set_label(value);
        // The number shrinks to fit inside the ring when it is long.
        if value.chars().count() + unit.map(|u| u.chars().count()).unwrap_or(0) > 6 {
            self.number.add_css_class("small");
        } else {
            self.number.remove_css_class("small");
        }
        self.unit.set_label(unit.unwrap_or(""));
        self.unit.set_visible(unit.is_some());
        // (Large text: the ring stays as big as it is.)
        inside(&[&self.number, &self.unit], RING_SIZE - 72);
    }
}

/// Labels in a place that doesn't grow with the text (in a ring): together no wider than `room`.
fn inside(labels: &[&gtk::Label], room: i32) {
    let width = |l: &&gtk::Label| l.measure(gtk::Orientation::Horizontal, -1).1;
    labels.iter().for_each(|l| l.set_attributes(None));
    let all: i32 = labels.iter().filter(|l| l.is_visible()).map(width).sum();
    if all > room {
        let small = gtk::pango::AttrList::new();
        small.insert(gtk::pango::AttrFloat::new_scale(room as f64 / all as f64 * 0.97));
        labels.iter().for_each(|l| l.set_attributes(Some(&small)));
    }
}

/// [big]: HeroNumber (64, bold) as on a server's page; else PulseRingHero's 56 with a label inside.
pub fn ring(big: bool) -> Ring {
    let area = gtk::DrawingArea::new();
    area.set_content_width(RING_SIZE);
    area.set_content_height(RING_SIZE);
    let shown: Rc<Cell<f64>> = Rc::new(Cell::new(0.0));
    let sh = shown.clone();
    let sg = shown.clone();
    area.set_draw_func(move |_, cr, w, h| {
        let pal = crate::theme::palette();
        let size = w.min(h) as f64;
        let (cx, cy) = (w as f64 / 2.0, h as f64 / 2.0);
        let r = size / 2.0 - (RING_STROKE / 2.0 + 8.0);
        let set = |c: crate::theme::Rgb, a: f64| cr.set_source_rgba(c.0 as f64, c.1 as f64, c.2 as f64, a);
        set(pal.ring_track, 1.0);
        cr.set_line_width(RING_STROKE);
        cr.arc(cx, cy, r, 0.0, std::f64::consts::TAU);
        let _ = cr.stroke();
        let sweep = sh.get() * std::f64::consts::TAU;
        if sweep <= 0.0 {
            return;
        }
        let start = -std::f64::consts::FRAC_PI_2;
        let light = pal.accent.lerp(crate::theme::Rgb(1.0, 1.0, 1.0), 0.45);
        // Drawn in short pieces so the colour runs along the ring: accent, lighter halfway round, accent.
        cr.set_line_width(RING_STROKE);
        let n = ((sweep / std::f64::consts::TAU) * 120.0).ceil().max(1.0) as usize;
        for i in 0..n {
            let a0 = start + sweep * i as f64 / n as f64;
            let a1 = start + sweep * (i + 1) as f64 / n as f64;
            let pos = ((a0 + a1) / 2.0 - start) / std::f64::consts::TAU;
            let f = 1.0 - (pos * 2.0 - 1.0).abs();
            set(pal.accent.lerp(light, f as f32), 1.0);
            cr.set_line_cap(if i > 0 && i + 1 < n { gtk::cairo::LineCap::Butt } else { gtk::cairo::LineCap::Round });
            cr.arc(cx, cy, r, a0, a1 + 0.002);
            let _ = cr.stroke();
        }
    });
    // The palette changed (light/dark, accent): draw again.
    let weak = area.downgrade();
    crate::theme::on_change(move || {
        let Some(a) = weak.upgrade() else { return false };
        a.queue_draw();
        true
    });
    let root = gtk::Overlay::new();
    // The glow (CtrlHeroRing): the lit arc at 55% (35% in light mode) under the ring, blurred 14 like
    // Compose's blur(14.dp) (glow.rs).
    let glow = crate::ui::glow::Glow::new(&crate::ui::flat::Flat::new(&area), 14.0, move |cr, w, h| {
        let sweep = sg.get() * std::f64::consts::TAU;
        if sweep <= 0.0 {
            return;
        }
        let pal = crate::theme::palette();
        let c = pal.accent;
        let stroke = RING_STROKE as f64;
        let r = w.min(h) as f64 / 2.0 - (stroke / 2.0 + 8.0);
        let start = -std::f64::consts::FRAC_PI_2;
        cr.set_source_rgba(c.0 as f64, c.1 as f64, c.2 as f64, if pal.dark { 0.55 } else { 0.35 });
        cr.set_line_width(stroke);
        cr.set_line_cap(gtk::cairo::LineCap::Round);
        cr.arc(w as f64 / 2.0, h as f64 / 2.0, r, start, start + sweep);
        let _ = cr.stroke();
    });
    root.set_child(Some(&glow));
    root.set_halign(gtk::Align::Center);
    let inner = vbox(0);
    inner.set_halign(gtk::Align::Center);
    inner.set_valign(gtk::Align::Center);
    inner.set_margin_start(36);
    inner.set_margin_end(36);
    let row = hbox(0);
    row.set_halign(gtk::Align::Center);
    let number = gtk::Label::new(None);
    number.add_css_class(if big { "hero-number" } else { "ring-number" });
    let unit = gtk::Label::new(None);
    unit.add_css_class(if big { "hero-unit" } else { "ring-unit" });
    unit.set_valign(gtk::Align::End);
    unit.set_margin_bottom(if big { 10 } else { 8 });
    row.append(&number);
    row.append(&unit);
    inner.append(&row);
    let label = gtk::Label::new(None);
    label.add_css_class("ring-label");
    label.set_justify(gtk::Justification::Center);
    label.set_wrap(true);
    label.set_lines(2);
    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    label.set_max_width_chars(14);
    label.set_visible(false);
    inner.append(&label);
    root.add_overlay(&inner);
    Ring { root, area, shown, target: Rc::new(Cell::new(0.0)), from: Rc::new(Cell::new((0.0, 0))), animating: Rc::new(Cell::new(false)), number, unit, label }
}

/// CtrlHeroCard: no box, a label row (semibold, in the text colour) over the content.
#[allow(dead_code)]
pub struct Hero {
    pub root: gtk::Box,
    pub label: gtk::Label,
    pub trailing: gtk::Label,
    pub body: gtk::Box,
}

pub fn hero(label: &str, trailing: Option<&str>) -> Hero {
    let root = vbox(14);
    root.add_css_class("ctrl-hero");
    let top = hbox(8);
    let l = ctrl_label(label);
    l.add_css_class("strong");
    l.set_hexpand(true);
    // Long translations ("En marche · Joueurs" next to "Actif 3 h") must not widen the page.
    l.set_ellipsize(gtk::pango::EllipsizeMode::End);
    top.append(&l);
    let tr = ctrl_label(trailing.unwrap_or(""));
    tr.add_css_class("strong");
    tr.set_xalign(1.0);
    top.append(&tr);
    root.append(&top);
    let body = vbox(14);
    root.append(&body);
    Hero { root, label: l, trailing: tr, body }
}

/// PulseRingHero: the ring with a big number and its label inside, then a line and a quieter sub line
/// under it, straight on the background.
#[allow(dead_code)]
pub struct RingHero {
    pub root: gtk::Box,
    pub ring: Ring,
    pub line: gtk::Label,
    pub sub: gtk::Label,
}

impl RingHero {
    pub fn set_line(&self, text: Option<&str>) {
        self.line.set_label(text.unwrap_or(""));
        self.line.set_visible(text.is_some());
    }
    pub fn set_sub(&self, text: Option<&str>) {
        self.sub.set_label(text.unwrap_or(""));
        self.sub.set_visible(text.is_some());
    }
}

pub fn ring_hero(label: &str) -> RingHero {
    let root = vbox(0);
    root.add_css_class("ring-hero");
    let r = ring(false);
    r.label.set_label(label);
    r.label.set_visible(true);
    root.append(&r.root);
    let line = gtk::Label::new(None);
    line.add_css_class("ring-line");
    line.set_justify(gtk::Justification::Center);
    line.set_wrap(true);
    line.set_margin_top(10);
    root.append(&line);
    let sub = gtk::Label::new(None);
    sub.add_css_class("ring-sub");
    sub.set_justify(gtk::Justification::Center);
    sub.set_wrap(true);
    root.append(&sub);
    RingHero { root, ring: r, line, sub }
}

/// HeroBars: the newest [count] values as bars scaled to [max], in the text colour; the newest four at
/// full strength, empty slots as faint stubs.
pub fn bars(values: Rc<RefCell<Vec<f32>>>, max: f32, count: usize, height: i32) -> gtk::DrawingArea {
    let a = gtk::DrawingArea::new();
    a.set_content_height(height);
    a.set_hexpand(true);
    a.set_draw_func(move |_, cr, w, h| {
        let c = crate::theme::palette().text;
        let v = values.borrow();
        let shown: Vec<f32> = v.iter().rev().take(count).rev().copied().collect();
        let gap = 4.0;
        let bw = ((w as f64 - gap * (count as f64 - 1.0)) / count as f64).max(1.0);
        let offset = count - shown.len();
        let bar = |x: f64, bh: f64, alpha: f64| {
            cr.set_source_rgba(c.0 as f64, c.1 as f64, c.2 as f64, alpha);
            let r = 2.0f64.min(bw / 2.0).min(bh / 2.0);
            let (y, x1, y1) = (h as f64 - bh, x + bw, h as f64);
            cr.new_sub_path();
            cr.arc(x1 - r, y + r, r, -std::f64::consts::FRAC_PI_2, 0.0);
            cr.arc(x1 - r, y1 - r, r, 0.0, std::f64::consts::FRAC_PI_2);
            cr.arc(x + r, y1 - r, r, std::f64::consts::FRAC_PI_2, std::f64::consts::PI);
            cr.arc(x + r, y + r, r, std::f64::consts::PI, 1.5 * std::f64::consts::PI);
            cr.close_path();
            let _ = cr.fill();
        };
        for i in 0..offset {
            bar(i as f64 * (bw + gap), h as f64 * 0.06, 0.18);
        }
        for (i, val) in shown.iter().enumerate() {
            let frac = (*val / max).clamp(0.06, 1.0) as f64;
            let alpha = if i + 4 >= shown.len() { 1.0 } else { 0.55 };
            bar((offset + i) as f64 * (bw + gap), h as f64 * frac, alpha);
        }
    });
    a
}
/// LineChart: one series of [points] (time, value), 0..[max] (None: scaled to the data), over a baseline
/// and three faint grid lines, with a fill fading down from the line. [color] picks the series' colour
/// from the palette in use when it's drawn.
pub fn line_chart(points: Vec<(i64, f64)>, max: Option<f64>, color: fn(&crate::theme::Palette) -> crate::theme::Rgb) -> gtk::DrawingArea {
    let a = gtk::DrawingArea::new();
    a.set_content_height(150);
    a.set_hexpand(true);
    a.set_draw_func(move |_, cr, w, h| {
        let pal = crate::theme::palette();
        let c = color(&pal);
        let (r, g, b) = (c.0 as f64, c.1 as f64, c.2 as f64);
        let grid = pal.ring_track;
        let (w, h) = (w as f64, h as f64);
        cr.set_source_rgb(grid.0 as f64, grid.1 as f64, grid.2 as f64);
        cr.set_line_width(1.0);
        cr.move_to(0.0, h - 0.5);
        cr.line_to(w, h - 0.5);
        for i in 1..=3 {
            let y = (h * i as f64 / 4.0).floor() + 0.5;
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
        let xy = |p: &(i64, f64)| ((p.0 as f64 - t0) / span * w, h - (p.1 / top).clamp(0.0, 1.0) * (h - 2.0) - 1.0);
        let fill = gtk::cairo::LinearGradient::new(0.0, 0.0, 0.0, h);
        fill.add_color_stop_rgba(0.0, r, g, b, 0.28);
        fill.add_color_stop_rgba(1.0, r, g, b, 0.0);
        let _ = cr.set_source(&fill);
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
        cr.set_source_rgb(r, g, b);
        cr.set_line_width(2.0);
        cr.set_line_join(gtk::cairo::LineJoin::Round);
        cr.set_line_cap(gtk::cairo::LineCap::Round);
        for (i, p) in points.iter().enumerate() {
            let (x, y) = xy(p);
            if i == 0 { cr.move_to(x, y) } else { cr.line_to(x, y) }
        }
        let _ = cr.stroke();
    });
    let weak = a.downgrade();
    crate::theme::on_change(move || {
        let Some(a) = weak.upgrade() else { return false };
        a.queue_draw();
        true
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
    let b = hbox(14);
    let meta = gtk::Label::new(None);
    meta.add_css_class("data");
    meta.set_width_chars(5);
    meta.set_max_width_chars(9);
    meta.set_ellipsize(gtk::pango::EllipsizeMode::End);
    meta.set_xalign(0.0);
    meta.set_valign(gtk::Align::Center);
    b.append(&meta);
    let mid = vbox(2);
    mid.set_hexpand(true);
    let title = gtk::Label::new(None);
    title.add_css_class("ctrl-row-title");
    title.set_xalign(0.0);
    title.set_wrap(true); // (A name is there to its end: at a large text size four letters were left of it.)
    title.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    mid.append(&title);
    let subtitle = gtk::Label::new(None);
    subtitle.add_css_class("data");
    subtitle.set_xalign(0.0);
    subtitle.set_wrap(true);
    subtitle.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    mid.append(&subtitle);
    mid.set_valign(gtk::Align::Center);
    b.append(&mid);
    let right = hbox(14);
    right.set_valign(gtk::Align::Center);
    let status = gtk::Label::new(None);
    status.add_css_class("status-text");
    let sq = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    sq.add_css_class("square");
    sq.set_valign(gtk::Align::Center);
    right.append(&status);
    right.append(&sq);
    if text_above(130) {
        right.set_halign(gtk::Align::Start); // Under the name: beside it the name had no room.
        mid.append(&right);
    } else {
        b.append(&right);
    }
    root.set_child(Some(&b));
    root.connect_clicked(move |_| on());
    ListRow { root, title, meta, subtitle, status, sq, class: RefCell::new(String::new()) }
}

/// An error banner with an optional Retry.
pub fn error_banner(text: &str, retry: Option<Rc<dyn Fn()>>) -> gtk::Box {
    let b = hbox(8);
    b.add_css_class("banner-error");
    if text_above(130) {
        b.set_orientation(gtk::Orientation::Vertical); // (Beside the button the text had one syllable a line.)
    }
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

/// Text larger than `percent` of the normal size (the phone's setting).
pub fn text_above(percent: i32) -> bool {
    gtk::Settings::default().map_or(98304, |s| s.gtk_xft_dpi()) > 98304 * percent / 100
}

/// An [empty_state] for a page that scrolls: as tall as its text. By itself it would shrink to its icon when there is little height.
pub fn as_tall_as_text(p: adw::StatusPage) -> adw::StatusPage {
    if let Some(inner) = p.first_child().and_downcast::<gtk::ScrolledWindow>() {
        inner.set_vscrollbar_policy(gtk::PolicyType::Never);
    }
    p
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

/// Under the message that Crafty refuses the saved login: to put another one in its place.
pub fn sign_in_again(win: &Window) -> gtk::Button {
    let w = win.clone();
    let b = flat(t("Sign in again"), move |_| w.push(&crate::ui::login::page(&w, crate::ui::login::For::Again, None)));
    b.set_halign(gtk::Align::Center);
    b
}

/// Runs [f] every [ms] while [widget] is on screen and the window is shown; stops when the widget is gone.
pub fn poll_while_visible(widget: &impl IsA<gtk::Widget>, ms: impl Fn() -> u64 + 'static, f: impl Fn() + 'static) {
    // The widget keeps [f] (it often holds the widget's screen); the timer only weakly, so a closed
    // screen goes and its timer stops (release.rs).
    let f = crate::ui::release::tie(widget, Rc::new(f) as Rc<dyn Fn()>);
    let ms = crate::ui::release::tie(widget, Rc::new(ms) as Rc<dyn Fn() -> u64>);
    fn schedule(weak: glib::WeakRef<gtk::Widget>, ms: std::rc::Weak<dyn Fn() -> u64>, f: std::rc::Weak<dyn Fn()>) {
        let Some(wait) = ms.upgrade().map(|ms| ms()) else { return };
        glib::timeout_add_local_once(std::time::Duration::from_millis(wait), move || {
            let (Some(w), Some(run)) = (weak.upgrade(), f.upgrade()) else { return };
            // Behind another app (the compositor says the window isn't shown) nothing is asked either.
            let covered = w.root().and_downcast::<gtk::Window>().is_some_and(|x| x.is_suspended());
            let shown = w.is_mapped() && w.root().map(|r| r.is_visible()).unwrap_or(false) && !covered && !crate::data::lock::is_locked();
            if shown {
                run();
            }
            // Behind another app the timer itself rests too; it starts again when the window is back.
            if covered {
                if let Some(win) = w.root().and_downcast::<gtk::Window>() {
                    drop((w, run));
                    let id = std::rc::Rc::new(std::cell::RefCell::new(None::<glib::SignalHandlerId>));
                    let id2 = id.clone();
                    let h = win.connect_suspended_notify(move |x| {
                        if !x.is_suspended() {
                            if let Some(h) = id2.take() {
                                x.disconnect(h);
                                schedule(weak.clone(), ms.clone(), f.clone());
                            }
                        }
                    });
                    id.replace(Some(h));
                    return;
                }
            }
            drop((w, run));
            schedule(weak, ms, f);
        });
    }
    let w: gtk::Widget = widget.clone().upcast();
    schedule(w.downgrade(), ms, f);
}

/// Calls [f] every [ms] milliseconds while `widget` is on screen (mapped, in a window that isn't behind
/// another app). The timer is made when the widget appears and ends by itself when it is gone or covered.
pub fn tick_while_shown<W: IsA<gtk::Widget>>(widget: &W, ms: u64, f: impl Fn(&W) + 'static) {
    let f = Rc::new(f);
    let running = Rc::new(std::cell::Cell::new(false));
    let start = {
        let (weak, f, running) = (widget.downgrade(), f.clone(), running.clone());
        Rc::new(move || {
            if running.replace(true) {
                return;
            }
            let (weak, f, running) = (weak.clone(), f.clone(), running.clone());
            glib::timeout_add_local(std::time::Duration::from_millis(ms), move || {
                let shown = weak.upgrade().filter(|w| w.is_mapped() && !w.root().and_downcast::<gtk::Window>().is_some_and(|x| x.is_suspended()));
                match shown {
                    Some(w) => {
                        f(&w);
                        glib::ControlFlow::Continue
                    }
                    None => {
                        running.set(false);
                        glib::ControlFlow::Break
                    }
                }
            });
        })
    };
    let s = start.clone();
    widget.connect_map(move |w| {
        s();
        // Back from behind another app: the timer ended there, so start it again.
        if let Some(win) = w.root().and_downcast::<gtk::Window>() {
            let (s2, ww) = (s.clone(), w.downgrade());
            let id = win.connect_suspended_notify(move |x| {
                if !x.is_suspended() && ww.upgrade().is_some_and(|w| w.is_mapped()) {
                    s2();
                }
            });
            let (win, id) = (win.downgrade(), std::cell::RefCell::new(Some(id)));
            w.connect_unmap(move |_| {
                if let (Some(win), Some(id)) = (win.upgrade(), id.take()) {
                    win.disconnect(id);
                }
            });
        }
    });
    if widget.is_mapped() {
        start();
    }
}

/// Closes a screen's live socket while CraftyCtrl is behind another app (the window is suspended) and
/// opens it again, with [on_back] for a fresh look, when it is in front again and `widget` is still on
/// screen. So a covered window holds no connection and does no work.
pub fn live_only_on_screen(win: &adw::ApplicationWindow, widget: &impl IsA<gtk::Widget>, live: &Rc<crate::ui::live::Live>, on_back: impl Fn() + 'static) {
    let (lw, ww) = (Rc::downgrade(live), widget.clone().upcast::<gtk::Widget>().downgrade());
    let id = win.connect_suspended_notify(move |w| {
        let (Some(live), Some(widget)) = (lw.upgrade(), ww.upgrade()) else { return };
        if w.is_suspended() {
            live.stop();
        } else if widget.is_mapped() && !crate::data::lock::is_locked() {
            live.start();
            on_back();
        }
    });
    let (win, id) = (win.downgrade(), std::cell::RefCell::new(Some(id)));
    widget.connect_destroy(move |_| {
        if let (Some(w), Some(id)) = (win.upgrade(), id.take()) {
            w.disconnect(id);
        }
    });
}

/// The live refresh interval for open screens (Settings › Live stats).
pub fn refresh_ms() -> u64 {
    crate::data::prefs::load().live_refresh_seconds as u64 * 1000
}

/// A sub screen's top bar (CtrlTopBar): a 44 px square back button with a thin edge, then the title in
/// bold on the left with an optional muted line under it, and actions on the right (pack_end).
#[derive(Clone)]
pub struct BackBar {
    pub hb: adw::HeaderBar,
    pub back: gtk::Button,
    pub title: gtk::Label,
    pub subtitle: gtk::Label,
}

impl BackBar {
    /// [on_back]: None goes back a page (navigation.pop).
    pub fn new(title: &str, subtitle: Option<&str>, on_back: Option<Box<dyn Fn()>>) -> BackBar {
        let hb = adw::HeaderBar::builder().show_back_button(false).show_start_title_buttons(false).show_end_title_buttons(false).css_classes(["ctrl-backbar"]).build();
        hb.set_title_widget(Some(&gtk::Box::new(gtk::Orientation::Horizontal, 0)));
        let back = gtk::Button::builder().icon_name("go-previous-symbolic").tooltip_text(t("Back")).css_classes(["icon-square", "back-button"]).valign(gtk::Align::Center).build();
        match on_back {
            Some(f) => {
                back.connect_clicked(move |_| f());
            }
            None => back.set_action_name(Some("navigation.pop")),
        }
        hb.pack_start(&back);
        let tl = gtk::Label::builder().xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).natural_wrap_mode(gtk::NaturalWrapMode::None).lines(2).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["back-title"]).build();
        let sl = gtk::Label::builder().xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).natural_wrap_mode(gtk::NaturalWrapMode::None).lines(2).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["back-sub"]).build();
        let tb = vbox(0);
        tb.set_valign(gtk::Align::Center);
        tb.append(&tl);
        tb.append(&sl);
        hb.pack_start(&super::title_slot::Slot::around(&tb));
        let me = BackBar { hb, back, title: tl, subtitle: sl };
        me.set_title(title);
        me.set_subtitle(subtitle.unwrap_or(""));
        me
    }

    pub fn set_title(&self, text: &str) {
        self.title.set_label(text);
        self.title.set_visible(!text.is_empty());
    }

    pub fn set_subtitle(&self, text: &str) {
        self.subtitle.set_label(text);
        self.subtitle.set_visible(!text.is_empty());
    }
}

/// A pushed page with the CtrlTopBar; actions go on the returned header bar (pack_end).
pub fn sub_page(title: &str, subtitle: Option<&str>, child: &impl IsA<gtk::Widget>) -> (adw::NavigationPage, adw::HeaderBar) {
    let tv = adw::ToolbarView::new();
    let bar = BackBar::new(title, subtitle, None);
    tv.add_top_bar(&bar.hb);
    tv.set_content(Some(child));
    (adw::NavigationPage::builder().title(title).child(&tv).build(), bar.hb)
}

/// The floating tab bar (CtrlBottomBar): a pill only as wide as its tabs, centred, in the see-through
/// bar tone with a thin edge and a soft shadow. The selected tab is a soft pill of a deeper accent tone
/// with its icon and name; the others show just their icon. A light tick when the tab changes.
pub fn tab_bar(stack: &adw::ViewStack, tabs: &[(&'static str, &'static str, &'static str)]) -> gtk::Box {
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, if tabs.len() > 3 { 0 } else { 2 });
    bar.add_css_class("ctrl-tabbar");
    if tabs.len() > 3 {
        bar.add_css_class("many");
    }
    bar.set_halign(gtk::Align::Center);
    bar.set_valign(gtk::Align::End);
    let mut parts: Vec<(&'static str, gtk::Button, gtk::Image, gtk::Label)> = vec![];
    for (name, title, icon_name) in tabs {
        let img = gtk::Image::from_icon_name(icon_name);
        let label = gtk::Label::builder().label(*title).css_classes(["ctrl-tab-label"]).ellipsize(gtk::pango::EllipsizeMode::End).build();
        if tabs.len() > 3 {
            label.set_max_width_chars(8);
        }
        let inner = gtk::Box::new(gtk::Orientation::Horizontal, if tabs.len() > 3 { 6 } else { 8 });
        inner.set_halign(gtk::Align::Center);
        inner.append(&img);
        inner.append(&label);
        let b = gtk::Button::builder().child(&inner).css_classes(["ctrl-tab"]).tooltip_text(*title).build();
        b.update_property(&[gtk::accessible::Property::Label(title)]);
        let (st, n) = (stack.clone(), *name);
        b.connect_clicked(move |_| {
            if st.visible_child_name().as_deref() != Some(n) {
                haptic(crate::haptic::TOUCH);
            } else if let Some(page) = st.visible_child() {
                // A tap on the tab that is already open goes back to the top of its list.
                to_top(&page);
            }
            st.set_visible_child_name(n);
        });
        bar.append(&b);
        parts.push((name, b, img, label));
    }
    let update = move |st: &adw::ViewStack| {
        let cur = st.visible_child_name();
        for (name, b, img, label) in &parts {
            let sel = cur.as_deref() == Some(*name);
            if sel {
                b.add_css_class("selected");
            } else {
                b.remove_css_class("selected");
            }
            img.set_pixel_size(if sel { 18 } else { 20 });
            label.set_visible(sel);
            b.set_has_tooltip(!sel);
        }
    };
    update(stack);
    stack.connect_visible_child_name_notify(update);
    bar
}

/// Scrolls the tab's main list back to its top (a tap on the tab that is already open): the first
/// scrolled list on screen under `page` that isn't at its top. Animated over a quarter of a second;
/// at once when animations are off or the way is long. At the top already: nothing happens.
fn to_top(page: &gtk::Widget) {
    let mut queue = std::collections::VecDeque::from([page.clone()]);
    while let Some(w) = queue.pop_front() {
        if !w.is_mapped() {
            continue;
        }
        if let Some(sc) = w.downcast_ref::<gtk::ScrolledWindow>() {
            let adj = sc.vadjustment();
            let from = adj.value();
            if from > adj.lower() {
                let animate = gtk::Settings::default().is_none_or(|s| s.is_gtk_enable_animations()) && from - adj.lower() < 20.0 * adj.page_size().max(1.0);
                if animate {
                    let (a2, to) = (adj.clone(), adj.lower());
                    let target = adw::CallbackAnimationTarget::new(move |v| a2.set_value(v));
                    adw::TimedAnimation::builder().widget(sc).value_from(from).value_to(to).duration(250).easing(adw::Easing::EaseOutCubic).target(&target).build().play();
                } else {
                    adj.set_value(adj.lower());
                }
                return;
            }
        }
        let mut c = w.first_child();
        while let Some(x) = c {
            c = x.next_sibling();
            queue.push_back(x);
        }
    }
}
