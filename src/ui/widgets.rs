// SPDX-License-Identifier: GPL-3.0-only
//! The Ctrl building blocks (Ctrl.kt, Ui.kt): grouped rows, switches, choices, cards, chips,
//! dialogs and bottom sheets, on libadwaita.

use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

use crate::i18n::t;

thread_local! {
    static WAITING: std::cell::RefCell<Vec<std::rc::Weak<dyn Fn()>>> = const { std::cell::RefCell::new(vec![]) };
    static PRESSED: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
    static ASKS_AGAIN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Sees when a finger or a mouse button goes down on the window and up again, and takes nothing.
pub fn watch_press(win: &impl IsA<gtk::Widget>) {
    use gtk::gdk::EventType::*;
    let c = gtk::EventControllerLegacy::new();
    c.set_propagation_phase(gtk::PropagationPhase::Capture);
    c.connect_event(|_, e| {
        match e.event_type() {
            ButtonPress | TouchBegin => PRESSED.set(Some(std::time::Instant::now())),
            ButtonRelease | TouchEnd | TouchCancel => {
                PRESSED.set(None);
                draw_waiting();
            }
            _ => {}
        }
        glib::Propagation::Proceed
    });
    win.add_controller(c);
}

/// What waited for the finger, once the click itself is dealt with. That takes a moment: a switch slides over
/// first and only then says that it was tapped, and one that is gone by then says nothing. 300 ms are enough for that.
fn draw_waiting() {
    glib::timeout_add_local_once(std::time::Duration::from_millis(300), || {
        for draw in WAITING.with(|l| l.take()) {
            if let Some(draw) = draw.upgrade() {
                after_press(&draw);
            }
        }
    });
}

/// Smaller letters for the lines of a menu that would be wider than the window (large text): their end was off the screen.
pub fn menu_fits(pop: &gtk::Popover) {
    pop.connect_map(|pop| {
        let Some(window) = pop.parent().and_then(|p| p.root()).map(|r| r.width()) else { return };
        let wide = |w: &gtk::Widget| w.measure(gtk::Orientation::Horizontal, -1).1;
        let (mut labels, mut todo) = (Vec::<gtk::Label>::new(), vec![pop.clone().upcast::<gtk::Widget>()]);
        while let Some(w) = todo.pop() {
            let mut c = w.first_child();
            while let Some(x) = c {
                c = x.next_sibling();
                todo.push(x);
            }
            labels.extend(w.downcast::<gtk::Label>());
        }
        labels.iter().for_each(|l| l.set_attributes(None));
        // (What stands beside the longest line: its picture, the edges.)
        let beside = wide(pop.upcast_ref()) - labels.iter().map(|l| wide(l.upcast_ref())).max().unwrap_or(0);
        let room = window - beside - 8;
        for l in labels {
            let w = wide(l.upcast_ref());
            if room > 0 && w > room {
                let small = gtk::pango::AttrList::new();
                small.insert(gtk::pango::AttrFloat::new_scale(f64::max(room as f64 / w as f64 * 0.98, 0.55)));
                l.set_attributes(Some(&small));
            }
        }
    });
}

/// Smaller letters when the widest word of `l` is wider than `room`.
pub fn word_fits(l: &gtk::Label, room: i32) {
    l.set_attributes(None);
    l.set_wrap_mode(gtk::pango::WrapMode::Word);
    let mut scale = 1.0;
    for _ in 0..3 {
        let word = l.measure(gtk::Orientation::Horizontal, -1).0;
        if word <= room || room <= 0 {
            break;
        }
        scale = f64::max(scale * room as f64 / word as f64 * 0.98, 0.65);
        let small = gtk::pango::AttrList::new();
        small.insert(gtk::pango::AttrFloat::new_scale(scale));
        l.set_attributes(Some(&small));
    }
    l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
}

/// The name in the tab bar's pill: smaller letters when the bar, with the icons beside it, would be wider than the window.
pub fn tab_fits(bar: &gtk::Box, name: &gtk::Label) {
    let bar = bar.downgrade();
    crate::ui::fit::when_sized(name, move |l, width| {
        let Some(bar) = bar.upgrade() else { return };
        l.set_attributes(None);
        l.set_ellipsize(gtk::pango::EllipsizeMode::None);
        let wide = |w: &gtk::Widget| w.measure(gtk::Orientation::Horizontal, -1).0;
        word_fits(l, width - 16 - (wide(bar.upcast_ref()) - wide(l.upcast_ref())));
        l.set_ellipsize(gtk::pango::EllipsizeMode::End);
    });
}

/// For a menu: the finger that opened it may have gone up on the menu, and the window never heard of it.
pub fn note_menu(pop: &gtk::Popover) {
    menu_fits(pop);
    pop.connect_unmap(|_| {
        PRESSED.set(None);
        draw_waiting();
    });
}

/// `draw` as [after_press] runs it.
pub fn gently(draw: Rc<dyn Fn()>) -> Rc<dyn Fn()> {
    Rc::new(move || after_press(&draw))
}

/// A finger is on the window. (One that never went up, as far as the window saw, counts for 15 s.)
pub fn pressed() -> bool {
    PRESSED.get().is_some_and(|t| t.elapsed().as_secs() < 15)
}

/// Runs `draw`, which makes a page's cards anew: now, or as soon as no finger is down. (The button under the finger would go
/// with its card, and that tap did nothing.)
pub fn after_press(draw: &Rc<dyn Fn()>) {
    if !pressed() {
        return draw();
    }
    // (Its end missed, and nothing else to ask again: once more when the 15 s are over.)
    if !ASKS_AGAIN.replace(true) {
        glib::timeout_add_local_once(std::time::Duration::from_secs(15), || {
            ASKS_AGAIN.set(false);
            draw_waiting();
        });
    }
    let draw = Rc::downgrade(draw);
    WAITING.with(|l| {
        let mut l = l.borrow_mut();
        if !l.iter().any(|d| d.ptr_eq(&draw)) {
            l.push(draw);
        }
    });
}

pub fn label(text: &str, classes: &[&str]) -> gtk::Label {
    let l = gtk::Label::builder().label(text).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).xalign(0.0).build();
    for c in classes {
        l.add_css_class(c);
    }
    l
}

pub fn vbox(spacing: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Vertical, spacing)
}

pub fn hbox(spacing: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Horizontal, spacing)
}

/// A page's scrolling column, clamped to a readable width, with room for the tab bar.
pub fn scrolled(child: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    let clamp = adw::Clamp::builder().maximum_size(640).child(child).build();
    gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).child(&clamp).build()
}

pub fn column() -> gtk::Box {
    let b = vbox(12);
    b.set_margin_start(12);
    b.set_margin_end(12);
    b.set_margin_top(8);
    b.set_margin_bottom(24);
    b
}

/// Before a part is built again: without this GTK gives the focus of a tapped button that goes to the first button of
/// the page, and the page jumps there.
pub fn let_go(part: &impl IsA<gtk::Widget>) {
    if let Some(root) = part.root().filter(|r| r.focus().is_some_and(|w| w.is_ancestor(part))) {
        root.set_focus(None::<&gtk::Widget>);
    }
}

pub fn clear(b: &gtk::Box) {
    let_go(b);
    while let Some(c) = b.first_child() {
        b.remove(&c);
        crate::ui::release::removed(&c);
    }
}

/// A short vibration through feedbackd, like Android's haptic feedback. Does nothing without feedbackd.
pub fn haptic(event: &'static str) {
    crate::haptic::haptic(crate::app_id(), event);
}

/// A block of related rows (SettingsKit.Group): a small muted label above a 22 px card.
pub fn group(title: Option<&str>, footer: Option<&str>) -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::new();
    if let Some(t) = title {
        g.set_title(&glib::markup_escape_text(t));
        wrap_title(g.upcast_ref());
    }
    g.add_css_class("ctrl-group");
    if let Some(f) = footer {
        let l = label(f, &["dim-label", "caption"]);
        l.set_margin_top(8);
        l.set_margin_start(6);
        l.set_margin_end(6);
        g.add(&l);
    }
    g
}

/// A long heading goes over two lines (GTK's own cuts it off with "…").
fn wrap_title(w: &gtk::Widget) {
    let mut c = w.first_child();
    while let Some(ch) = c {
        match ch.downcast_ref::<gtk::Label>() {
            Some(l) if l.has_css_class("heading") => {
                l.set_ellipsize(gtk::pango::EllipsizeMode::None);
                l.set_wrap(true);
                l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
            }
            Some(_) => {}
            None => wrap_title(&ch),
        }
        c = ch.next_sibling();
    }
}

/// A row's icon in its small rounded tile (GroupRow: 36, corners 12, the raised tone).
pub fn row_tile(name: &str) -> gtk::Image {
    let i = gtk::Image::from_icon_name(name);
    i.add_css_class("row-tile");
    i.set_valign(gtk::Align::Center);
    i
}

fn icon(row: &adw::ActionRow, name: Option<&str>, class: Option<&str>) {
    if let Some(n) = name {
        let i = row_tile(n);
        if let Some(c) = class {
            i.add_css_class(c);
        }
        row.add_prefix(&i);
    }
}

/// A row: title, subtitle, optional icon; [on] makes it tappable (with a chevron when [chevron]).
pub fn row(title: &str, subtitle: Option<&str>, icon_name: Option<&str>) -> adw::ActionRow {
    let r = adw::ActionRow::builder().title(glib::markup_escape_text(title)).use_markup(true).build();
    r.set_title_lines(0);
    if let Some(s) = subtitle.filter(|s| !s.is_empty()) {
        r.set_subtitle(&glib::markup_escape_text(s));
        r.set_subtitle_lines(0);
    }
    icon(&r, icon_name, None);
    r
}

pub fn row_tinted(title: &str, subtitle: Option<&str>, icon_name: &str, class: &str) -> adw::ActionRow {
    let r = row(title, subtitle, None);
    icon(&r, Some(icon_name), Some(class));
    r
}

pub fn nav_row(title: &str, subtitle: Option<&str>, icon_name: Option<&str>, on: impl Fn() + 'static) -> adw::ActionRow {
    let r = row(title, subtitle, icon_name);
    r.set_activatable(true);
    r.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    r.connect_activated(move |_| on());
    r
}

pub fn action_row(title: &str, subtitle: Option<&str>, icon_name: Option<&str>, on: impl Fn() + 'static) -> adw::ActionRow {
    let r = row(title, subtitle, icon_name);
    r.set_activatable(true);
    r.connect_activated(move |_| on());
    r
}

pub fn danger_row(title: &str, subtitle: Option<&str>, icon_name: &str, on: impl Fn() + 'static) -> adw::ActionRow {
    let r = row_tinted(title, subtitle, icon_name, "error");
    r.add_css_class("error");
    r.set_activatable(true);
    r.connect_activated(move |_| on());
    r
}

/// A switch row that only calls [on] when the user flips it (not when set from code).
pub fn switch_row(title: &str, subtitle: Option<&str>, icon_name: Option<&str>, active: bool, on: impl Fn(bool) + 'static) -> adw::SwitchRow {
    let r = adw::SwitchRow::builder().title(glib::markup_escape_text(title)).active(active).build();
    r.set_title_lines(0);
    if let Some(s) = subtitle.filter(|s| !s.is_empty()) {
        r.set_subtitle(&glib::markup_escape_text(s));
        r.set_subtitle_lines(0);
    }
    if let Some(n) = icon_name {
        r.add_prefix(&row_tile(n));
    }
    r.connect_active_notify(move |r| {
        if r.widget_name() != "quiet" {
            // A light tick when flipped, like the system switches (islandToggle).
            haptic(if r.is_active() { crate::haptic::ON } else { crate::haptic::OFF });
            on(r.is_active());
        }
    });
    r
}

/// A choice from a list (GroupChoice): shows the current one, picks from a popover list.
pub fn choice_row<T: Clone + PartialEq + 'static>(title: &str, options: Vec<(T, String)>, selected: Option<T>, icon_name: Option<&str>, on: impl Fn(T) + 'static) -> adw::ComboRow {
    let names: Vec<&str> = options.iter().map(|(_, n)| n.as_str()).collect();
    let model = gtk::StringList::new(&names);
    let r = adw::ComboRow::builder().title(title).use_markup(false).model(&model).build();
    r.set_title_lines(0);
    if let Some(n) = icon_name {
        r.add_prefix(&row_tile(n));
    }
    let idx = selected.and_then(|s| options.iter().position(|(v, _)| *v == s)).unwrap_or(gtk::INVALID_LIST_POSITION as usize);
    r.set_selected(idx as u32);
    // Large text, or long words: the value goes under the title. Beside it, it was cut ("30 s…", "As soon as you leave th…").
    let long = title.chars().count() + options.iter().map(|(_, n)| n.chars().count()).max().unwrap_or(0) > 30;
    if long || super::ctrl::text_above(129) {
        // (The menu keeps the row's usual lines: without a list factory it would take the empty one too.)
        let lines = r.factory();
        r.set_list_factory(lines.as_ref());
        r.set_factory(Some(&gtk::SignalListItemFactory::new()));
        let show = |r: &adw::ComboRow| r.set_subtitle(&r.selected_item().and_downcast::<gtk::StringObject>().map(|s| s.string().to_string()).unwrap_or_default());
        show(&r);
        r.connect_selected_item_notify(show);
    }
    r.connect_selected_notify(move |r| {
        if let Some((v, _)) = options.get(r.selected() as usize) {
            on(v.clone());
        }
    });
    r
}

/// A row of filter chips (toggle buttons), one selected.
pub fn chips<T: Clone + PartialEq + 'static>(items: Vec<(T, String)>, selected: Option<T>, on: impl Fn(T) + 'static) -> gtk::ScrolledWindow {
    let b = chip_row(items, selected, on);
    gtk::ScrolledWindow::builder().child(&b).vscrollbar_policy(gtk::PolicyType::Never).hscrollbar_policy(gtk::PolicyType::External).propagate_natural_height(true).hexpand(true).build()
}

/// The chips without their own scrolling.
pub fn chip_row<T: Clone + PartialEq + 'static>(items: Vec<(T, String)>, selected: Option<T>, on: impl Fn(T) + 'static) -> gtk::Box {
    let b = hbox(8);
    let on = Rc::new(on);
    let mut first: Option<gtk::ToggleButton> = None;
    for (v, name) in items {
        let tb = gtk::ToggleButton::builder().label(&name).css_classes(["chip"]).build();
        if let Some(f) = &first {
            tb.set_group(Some(f));
        } else {
            first = Some(tb.clone());
        }
        tb.set_active(selected.as_ref() == Some(&v));
        let on = on.clone();
        tb.connect_toggled(move |b| {
            if b.is_active() {
                on(v.clone());
            }
        });
        b.append(&tb);
    }
    b
}

pub fn pill(text: &str, suggested: bool, on: impl Fn(&gtk::Button) + 'static) -> gtk::Button {
    let b = gtk::Button::builder().label(text).css_classes(["pill"]).build();
    if suggested {
        b.add_css_class("suggested-action");
    }
    b.connect_clicked(on);
    b
}

pub fn button(text: &str, icon_name: Option<&str>, on: impl Fn(&gtk::Button) + 'static) -> gtk::Button {
    let b = match icon_name {
        Some(i) => {
            // Icon and words as in a ButtonContent, but the words may take a second line: at a large
            // text size a long label ("Manage a player by name…") otherwise makes the whole page wider
            // than the phone.
            let c = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).spacing(6).halign(gtk::Align::Center).build();
            c.append(&gtk::Image::from_icon_name(i));
            c.append(&gtk::Label::builder().label(text).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).lines(2).ellipsize(gtk::pango::EllipsizeMode::End).justify(gtk::Justification::Center).build());
            let b = gtk::Button::builder().child(&c).build();
            b.add_css_class("image-text-button");
            b.update_property(&[gtk::accessible::Property::Label(text)]);
            b
        }
        None => gtk::Button::with_label(text),
    };
    b.connect_clicked(on);
    b
}

/// A check box whose words take more lines when they don't fit on one (a CheckButton's own label can't).
pub fn check(text: &str) -> gtk::CheckButton {
    let l = gtk::Label::builder().label(text).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).natural_wrap_mode(gtk::NaturalWrapMode::None).xalign(0.0).build();
    let c = gtk::CheckButton::builder().child(&l).build();
    c.update_property(&[gtk::accessible::Property::Label(text)]);
    c
}

pub fn flat(text: &str, on: impl Fn(&gtk::Button) + 'static) -> gtk::Button {
    let b = gtk::Button::builder().label(text).css_classes(["flat"]).build();
    b.connect_clicked(on);
    b
}

/// A box of buttons that wraps to the next line.
pub fn flow() -> gtk::FlowBox {
    gtk::FlowBox::builder().selection_mode(gtk::SelectionMode::None).column_spacing(8).row_spacing(8).homogeneous(false).max_children_per_line(4).build()
}

pub fn spinner() -> adw::Spinner {
    let s = adw::Spinner::new();
    s.set_size_request(32, 32);
    s.set_halign(gtk::Align::Center);
    s.set_margin_top(32);
    s
}

/// The buttons of a question show their whole text, on two lines when it's long in large text.
pub fn whole_buttons(w: &gtk::Widget) {
    if let Some(l) = w.downcast_ref::<gtk::Button>().and_then(|b| b.child()).and_downcast::<gtk::Label>() {
        l.set_ellipsize(gtk::pango::EllipsizeMode::None);
        l.set_wrap(true);
        l.set_justify(gtk::Justification::Center);
        // (The dialog counts with one line: the room for a second one is asked for when its width is known.)
        l.add_tick_callback(|l, _| {
            if l.width() == 0 {
                return gtk::glib::ControlFlow::Continue;
            }
            l.set_height_request(-1); // (what was asked for a longer text)
            l.set_height_request(l.measure(gtk::Orientation::Vertical, l.width()).1);
            gtk::glib::ControlFlow::Break
        });
        return;
    }
    let mut c = w.first_child();
    while let Some(ch) = c {
        whole_buttons(&ch);
        c = ch.next_sibling();
    }
}

/// A confirmation dialog (ConfirmDialog in Ui.kt).
pub fn confirm(parent: &impl IsA<gtk::Widget>, title: &str, body: &str, confirm_label: &str, danger: bool, on: impl Fn() + 'static) {
    let d = adw::AlertDialog::new(Some(title), Some(body));
    d.connect_map(|d| whole_buttons(d.upcast_ref()));
    d.add_responses(&[("cancel", t("Cancel")), ("ok", confirm_label)]);
    d.set_response_appearance("ok", if danger { adw::ResponseAppearance::Destructive } else { adw::ResponseAppearance::Suggested });
    d.set_default_response(Some("cancel"));
    d.connect_response(None, move |_, r| {
        if r == "ok" {
            on();
        }
    });
    d.present(Some(parent));
    auto_respond(&d);
}

/// A bottom sheet on the phone (CtrlSheet): a dialog with a title and scrolling content.
pub fn sheet(parent: &impl IsA<gtk::Widget>, title: &str, content: &impl IsA<gtk::Widget>) -> adw::Dialog {
    let tv = adw::ToolbarView::new();
    let hb = adw::HeaderBar::new();
    hb.set_title_widget(Some(&adw::WindowTitle::new(title, "")));
    tv.add_top_bar(&hb);
    let s = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).propagate_natural_height(true).child(content).build();
    tv.set_content(Some(&s));
    let d = adw::Dialog::builder().child(&tv).build();
    crate::ui::sheet::follow(&d, 480);
    crate::ui::says::says(&d);
    d.present(Some(parent));
    d
}

pub fn entry_row(title: &str, text: &str) -> adw::EntryRow {
    let e = adw::EntryRow::builder().title(title).text(text).build();
    crate::ui::hint::fits(&e);
    if crate::ui::ctrl::text_above(130) {
        long_name(&e, title);
    }
    e
}

/// Large text: a field's name that doesn't fit on its line stands above the field, whole ("Shutdown timeout (…" said
/// too little, and the row itself has room for one line only).
fn long_name(e: &adw::EntryRow, title: &str) {
    let l = e.create_pango_layout(Some(title));
    if l.pixel_size().0 <= 240 {
        return; // (the name's room on an upright phone)
    }
    let Some(field) = e.child() else { return };
    e.set_child(gtk::Widget::NONE);
    e.set_title("");
    let name = label(title, &["dim-label"]);
    // (For a screen reader the name still belongs to the field.)
    if let Some(text) = e.delegate().and_downcast::<gtk::Text>() {
        text.update_relation(&[gtk::accessible::Relation::LabelledBy(&[name.upcast_ref()])]);
    }
    name.set_margin_top(10);
    name.set_margin_start(12);
    name.set_margin_end(12);
    let b = gtk::Box::new(gtk::Orientation::Vertical, 0);
    field.set_margin_start(12); // (the margins the row itself gives it)
    field.set_margin_end(12);
    b.set_margin_bottom(6);
    b.append(&name);
    b.append(&field);
    e.set_child(Some(&b));
}

/// A multi-line text field with a title and a note below (the DNS server lists, client IDs).
pub fn text_area(text: &str, mono: bool, min_lines: i32) -> (gtk::Frame, gtk::TextView) {
    let tv = gtk::TextView::builder().wrap_mode(gtk::WrapMode::WordChar).top_margin(10).bottom_margin(10).left_margin(12).right_margin(12).accepts_tab(false).build();
    tv.buffer().set_text(text);
    if mono {
        tv.add_css_class("mono");
    }
    tv.set_input_hints(gtk::InputHints::NO_SPELLCHECK | gtk::InputHints::LOWERCASE);
    tv.set_size_request(-1, min_lines * 22 + 20);
    let fr = gtk::Frame::builder().child(&tv).css_classes(["card"]).build();
    follows_width(&tv);
    follows_cursor(&tv);
    (fr, tv)
}

pub fn text_of(tv: &gtk::TextView) -> String {
    let b = tv.buffer();
    b.text(&b.start_iter(), &b.end_iter(), false).to_string()
}

/// Opens a link in the browser (doesn't count as leaving for the app lock).
pub fn open_uri(parent: &impl IsA<gtk::Window>, uri: &str) {
    crate::data::lock::expect_return();
    gtk::UriLauncher::new(uri).launch(Some(parent), gtk::gio::Cancellable::NONE, |_| {});
}

pub fn copy(text: &str) {
    if let Some(d) = gtk::gdk::Display::default() {
        d.clipboard().set_text(text);
    }
}

/// The line of [view] at a press, also right of its text; None below the last line or on an empty one.
pub fn pressed_line(view: &gtk::TextView, x: f64, y: f64) -> Option<String> {
    let (_, by) = view.window_to_buffer_coords(gtk::TextWindowType::Widget, x as i32, y as i32);
    let (start, _) = view.line_at_y(by);
    let (top, height) = view.line_yrange(&start);
    if !(top..top + height).contains(&by) {
        return None;
    }
    let mut end = start;
    if !end.ends_line() {
        end.forward_to_line_end();
    }
    Some(view.buffer().text(&start, &end, false).to_string()).filter(|l| !l.trim().is_empty())
}

/// For checking flows on a device: CRAFTYCTRL_AUTO=ok answers the next dialog with "ok" after 3 seconds.
pub fn auto_respond(d: &adw::AlertDialog) {
    if crate::test_env("CRAFTYCTRL_AUTO").as_deref() != Ok("ok") {
        return;
    }
    unsafe { std::env::remove_var("CRAFTYCTRL_AUTO") };
    let d = d.clone();
    glib::timeout_add_local_once(std::time::Duration::from_secs(3), move || {
        d.emit_by_name::<()>("response", &[&"ok"]);
        d.close();
    });
}

/// A text view knows how tall its text is only once it has its width, and what it stands in doesn't ask again: after the
/// screen was turned, the last lines of a text were gone or had a gap below them. So it asks when its width changes.
pub fn follows_width(view: &gtk::TextView) {
    use gtk::prelude::*;
    let Some(a) = view.hadjustment() else { return };
    let (width, view) = (std::cell::Cell::new(0.0), view.downgrade());
    a.connect_page_size_notify(move |a| {
        let before = width.replace(a.page_size());
        if let (Some(v), true) = (view.upgrade(), before != a.page_size()) {
            // (After this layout.)
            v.add_tick_callback(|v, _| {
                v.queue_resize();
                gtk::glib::ControlFlow::Break
            });
        }
    });
}

/// A text view without a scroller of its own only knows its own lines: while you type past the edge, its page stays where it
/// is and you no longer see what you write. So after each change you make, the page follows the line with the cursor, if that
/// is out of sight or under the floating tab bar.
pub fn follows_cursor(view: &gtk::TextView) {
    use gtk::prelude::*;
    let (view, asked) = (view.downgrade(), std::rc::Rc::new(std::cell::Cell::new(false)));
    let Some(buffer) = view.upgrade().map(|v| v.buffer()) else { return };
    // (Typing, Enter, deleting and pasting; not a text the app puts in.)
    buffer.connect_end_user_action(move |_| {
        let Some(v) = view.upgrade().filter(|v| v.has_focus() && !asked.replace(true)) else { return };
        // The text, and with it the page, gets its new height in the frames after this.
        let (asked, height, frames) = (asked.clone(), std::cell::Cell::new(-1.0), std::cell::Cell::new(0));
        v.add_tick_callback(move |v, _| {
            frames.set(frames.get() + 1);
            let page = v.ancestor(gtk::ScrolledWindow::static_type()).and_downcast::<gtk::ScrolledWindow>();
            let upper = page.as_ref().map_or(0.0, |p| p.vadjustment().upper());
            if frames.get() < 3 || (height.replace(upper) != upper && frames.get() < 12) {
                return gtk::glib::ControlFlow::Continue;
            }
            asked.set(false);
            if let Some(page) = page {
                line_in_sight(v, &page);
            }
            gtk::glib::ControlFlow::Break
        });
    });
}

fn line_in_sight(v: &gtk::TextView, page: &gtk::ScrolledWindow) {
    use gtk::prelude::*;
    let line = v.cursor_locations(None).0;
    let (x, y) = v.buffer_to_window_coords(gtk::TextWindowType::Widget, line.x(), line.y());
    let at = |w: &gtk::Widget, x: i32, y: i32| v.compute_point(w, &gtk::graphene::Point::new(x as f32, y as f32));
    let Some(top) = at(page.upcast_ref(), x, y).map(|p| f64::from(p.y())) else { return };
    let (a, bottom) = (page.vadjustment(), top + f64::from(line.height()));
    let room = a.page_size();
    // The tab bar lies over the middle of the end of the page.
    let covered = || {
        let root = v.root()?.upcast::<gtk::Widget>();
        let p = at(&root, v.width() / 2, y + line.height() / 2)?;
        let on = root.pick(f64::from(p.x()), f64::from(p.y()), gtk::PickFlags::INSENSITIVE)?;
        Some(on != *v.upcast_ref::<gtk::Widget>() && !on.is_ancestor(v) && !v.is_ancestor(&on))
    };
    let by = if top < 0.0 {
        top - 8.0
    } else if bottom > room {
        bottom + 8.0 - room
    } else if top > room / 2.0 && covered().unwrap_or(false) {
        (bottom + 96.0 - room).clamp(0.0, top)
    } else {
        return;
    };
    a.set_value(a.value() + by);
}

/// Size steps ([adw::Breakpoint]) for a page that leave the focus where it is: add them to the bin, and put the overlay
/// where the page would be. A BreakpointBin hides what stands in it for a moment at every step, and a text field loses the
/// focus then: the on-screen keyboard closed as soon as it opened. So the bin stands empty behind the page and only
/// measures. The page can get as small as `width` x `height`, whatever it asks for: the steps have to make it fit.
pub fn steps(page: &impl gtk::prelude::IsA<gtk::Widget>, width: i32, height: i32) -> (gtk::Overlay, adw::BreakpointBin) {
    use gtk::prelude::*;
    let bin = adw::BreakpointBin::builder().width_request(width).height_request(height).child(&gtk::Box::default()).build();
    let over = gtk::Overlay::builder().child(&bin).build();
    over.add_overlay(page);
    (over, bin)
}
