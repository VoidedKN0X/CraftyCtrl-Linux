// SPDX-License-Identifier: GPL-3.0-only
//! The management pages of a server (ManageScreens.kt, ToolScreens.kt, ManageViewModels.kt): server.properties
//! here, players and bans, Crafty's server options, plugins & mods and the log files in the submodules.

mod options;
mod players;
mod tools;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use adw::prelude::*;

use crate::api::models::*;
use crate::api::props::{self, PropertiesFile, K, P};
use crate::api::{Api, CraftyError};
use crate::i18n::{f, plural, t};
use crate::rt;
use crate::ui::ctrl::*;
use crate::ui::widgets::*;
use crate::ui::window::Window;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ManagePage {
    Properties,
    Players,
    Options,
    Addons,
    Logs,
}

impl ManagePage {
    pub const ALL: [ManagePage; 5] = [ManagePage::Properties, ManagePage::Players, ManagePage::Options, ManagePage::Addons, ManagePage::Logs];
    pub fn title(&self) -> &'static str {
        match self {
            ManagePage::Properties => t("Server settings"),
            ManagePage::Players => t("Players & bans"),
            ManagePage::Options => t("Server options"),
            ManagePage::Addons => t("Plugins & mods"),
            ManagePage::Logs => t("Logs"),
        }
    }
    pub fn subtitle(&self) -> &'static str {
        match self {
            ManagePage::Properties => t("Everything in server.properties"),
            ManagePage::Players => t("Whitelist, operators and bans"),
            ManagePage::Options => t("Name, memory, auto-start, crash detection"),
            ManagePage::Addons => t("Turn them on or off, add new ones"),
            ManagePage::Logs => t("Browse and search older log files"),
        }
    }
    pub fn icon(&self) -> &'static str {
        match self {
            ManagePage::Properties => "crafty-tune-symbolic",
            ManagePage::Players => "system-users-symbolic",
            ManagePage::Options => "emblem-system-symbolic",
            ManagePage::Addons => "crafty-puzzle-symbolic",
            ManagePage::Logs => "text-x-generic-symbolic",
        }
    }
}

/// Opens [page] for the server [server_id].
pub fn open(win: &Window, page: ManagePage, server_id: &str) {
    let base = Base::new(win, server_id);
    let p = match page {
        ManagePage::Properties => properties_page(base),
        ManagePage::Players => players::page(base),
        ManagePage::Options => options::page(base),
        ManagePage::Addons => tools::addons_page(base),
        ManagePage::Logs => tools::logs_page(base),
    };
    win.push(&p);
}

// ---------------------------------------------------------------- shared bits (ManageBase)

/// The server's folder and type, whether it runs, and the actions every page shares.
pub(crate) struct Base {
    pub win: Window,
    pub api: Api,
    pub id: String,
    pub info: RefCell<Option<ServerSummary>>,
    pub running: Cell<Option<bool>>,
}

impl Base {
    fn new(win: &Window, id: &str) -> Rc<Self> {
        Rc::new(Self { win: win.clone(), api: win.api(), id: id.to_string(), info: RefCell::new(None), running: Cell::new(None) })
    }

    pub fn bedrock(&self) -> bool {
        self.info.borrow().as_ref().map(|i| i.is_bedrock()).unwrap_or(false)
    }

    /// The server's folder on the Crafty host (after [load_info]).
    pub fn folder(&self) -> String {
        self.info.borrow().as_ref().and_then(|i| i.path.clone()).unwrap_or_default()
    }

    /// Loads the server's info once (and whether it runs); returns its folder, or the error to show.
    pub async fn load_info(&self) -> Result<String, String> {
        let (api, id, have) = (self.api.clone(), self.id.clone(), self.info.borrow().clone());
        let (info, running) = rt::run(async move {
            let info = match have {
                Some(i) => Ok(Some(i)),
                None => api.server_info(&id).await,
            };
            let running = api.stats(&id).await.ok().map(|s| s.running);
            (info, running)
        })
        .await;
        self.running.set(running);
        let info = info.map_err(msg)?.ok_or_else(|| t("Couldn't load this server.").to_string())?;
        let path = info.path.clone();
        self.info.replace(Some(info));
        path.ok_or_else(|| t("Crafty didn't say where this server's files are.").to_string())
    }

    /// Whether the server runs right now (None when that can't be told).
    pub async fn check_running(&self) -> Option<bool> {
        let (api, id) = (self.api.clone(), self.id.clone());
        let r = rt::run(async move { api.stats(&id).await.ok().map(|s| s.running) }).await;
        self.running.set(r);
        r
    }

    pub fn restart_server(self: &Rc<Self>) {
        let me = self.clone();
        rt::spawn_local(async move {
            let (api, id) = (me.api.clone(), me.id.clone());
            match rt::run(async move { api.action(&id, "restart_server", None).await }).await {
                Ok(_) => me.win.toast(t("Restarting the server")),
                Err(e) => me.win.toast(&msg(e)),
            }
        });
    }

    /// A toast with a button (the snackbar action on Android).
    pub fn toast_action(&self, text: &str, button: &str, on: impl Fn() + 'static) {
        self.win.toast_action(text, button, on);
    }
}

/// An error's message, or a generic one.
pub(crate) fn msg(e: CraftyError) -> String {
    if e.message.trim().is_empty() { t("Something went wrong.").to_string() } else { e.message }
}

/// Keeps a page's [state] alive while the page is in the navigation stack and drops it once the page is
/// popped. The page's widgets only hold weak links to the state, so nothing is left behind.
pub(crate) fn keep_while_shown<T: 'static>(win: &Window, page: &adw::NavigationPage, state: Rc<T>) {
    let slot = RefCell::new(Some(state));
    let handler: Rc<RefCell<Option<gtk::glib::SignalHandlerId>>> = Rc::new(RefCell::new(None));
    let (h2, pw) = (handler.clone(), page.downgrade());
    let id = win.nav().connect_popped(move |nav, p| {
        let gone = match pw.upgrade() {
            Some(mine) => mine == *p,
            None => true,
        };
        if gone {
            slot.take();
            if let Some(i) = h2.take() {
                nav.disconnect(i);
            }
        }
    });
    handler.replace(Some(id));
}

/// The header's reload button, swapped for a spinner while something is saved or sent.
pub(crate) struct Busy {
    pub stack: gtk::Stack,
}

impl Busy {
    pub fn new(hb: &adw::HeaderBar, on_reload: impl Fn() + 'static) -> Self {
        let b = gtk::Button::from_icon_name("view-refresh-symbolic");
        b.set_tooltip_text(Some(t("Reload")));
        b.add_css_class("icon-square");
        b.set_valign(gtk::Align::Center);
        b.connect_clicked(move |_| on_reload());
        let s = adw::Spinner::new();
        let stack = gtk::Stack::new();
        stack.add_named(&b, Some("reload"));
        stack.add_named(&s, Some("busy"));
        hb.pack_end(&stack);
        Self { stack }
    }
    pub fn set(&self, busy: bool) {
        self.stack.set_visible_child_name(if busy { "busy" } else { "reload" });
    }
}

/// A small muted note.
pub(crate) fn note(text: &str) -> gtk::Label {
    label(text, &["dim-label", "caption"])
}

/// A boxed list of rows.
pub(crate) fn boxed() -> gtk::ListBox {
    let l = gtk::ListBox::new();
    l.add_css_class("boxed-list");
    l.set_selection_mode(gtk::SelectionMode::None);
    l
}

/// What a number field takes while typing. A sign, dot or comma stays (and is marked as wrong where it doesn't
/// belong): dropping it would turn 1.5 into 15.
pub(crate) fn number_char(c: char) -> bool {
    c.is_ascii_digit() || "-.,".contains(c)
}

/// Keeps letters and spaces out of a number field as it's typed.
pub(crate) fn digits_only(e: &impl IsA<gtk::Editable>) {
    e.connect_changed(move |e| {
        let s = e.text();
        let clean: String = s.chars().filter(|c| number_char(*c)).collect();
        if clean != s.as_str() {
            e.set_text(&clean);
        }
    });
}

/// A retry callback that only holds a weak link to the page's state.
pub(crate) fn retry<T: 'static>(w: &std::rc::Weak<T>, f: impl Fn(&Rc<T>) + 'static) -> Option<Rc<dyn Fn()>> {
    let w = w.clone();
    Some(Rc::new(move || {
        if let Some(me) = w.upgrade() {
            f(&me);
        }
    }))
}

// ================================================================ server.properties (ServerPropertiesScreen)

/// A setting on screen; keys that aren't in the known list are shown as text under "Other".
#[derive(Clone)]
struct Def {
    key: String,
    label: String,
    group: &'static str,
    kind: K,
    default: String,
    help: Option<&'static str>,
    choices: &'static [&'static str],
    min: Option<i64>,
    max: Option<i64>,
}

impl From<&P> for Def {
    fn from(p: &P) -> Self {
        Def { key: p.key.into(), label: p.label.into(), group: p.group, kind: p.kind, default: p.default.into(), help: p.help, choices: p.choices, min: p.min, max: p.max }
    }
}

fn int_error(def: &Def, v: &str) -> Option<String> {
    let Ok(n) = v.trim().parse::<i64>() else { return Some(t("Enter a whole number").into()) };
    if let Some(m) = def.min.filter(|m| n < *m) {
        return Some(f("At least {min}", &[("min", &m)]));
    }
    if let Some(m) = def.max.filter(|m| n > *m) {
        return Some(f("At most {max}", &[("max", &m)]));
    }
    None
}

struct Props {
    base: Rc<Base>,
    page: adw::NavigationPage,
    defs: RefCell<Vec<Def>>,
    file: RefCell<Option<PropertiesFile>>,
    /// Values as stored in the file, unescaped for display.
    original: RefCell<HashMap<String, String>>,
    /// Values the user changed and hasn't saved.
    edits: RefCell<HashMap<String, String>>,
    loading: Cell<bool>,
    saving: Cell<bool>,
    error: RefCell<Option<String>>,
    query: RefCell<String>,
    top: gtk::Box,
    list: gtk::Box,
    search: gtk::SearchEntry,
    bar: gtk::ActionBar,
    bar_sc: gtk::ScrolledWindow,
    bar_label: gtk::Label,
    save: gtk::Button,
    discard: gtk::Button,
    back: gtk::Button,
    busy: Busy,
}

fn properties_page(base: Rc<Base>) -> adw::NavigationPage {
    let content = vbox(0);
    let top = vbox(8);
    top.set_margin_start(12);
    top.set_margin_end(12);
    top.set_margin_top(8);
    content.append(&top);
    let search = gtk::SearchEntry::builder().placeholder_text(t("Search settings")).margin_start(12).margin_end(12).margin_top(4).margin_bottom(4).visible(false).build();
    crate::ui::hint::fits(&search);
    // (On its side with the keyboard open the field you type in needs the place.)
    let search_room = vbox(0);
    search_room.append(&search);
    crate::ui::room::only_with(base.win.widget(), &search_room);
    content.append(&search_room);
    let list = column();
    content.append(&scrolled(&list));
    let bar = gtk::ActionBar::new();
    let bar_label = label("", &[]);
    bar_label.set_hexpand(true);
    let save = gtk::Button::with_label(t("Save"));
    save.add_css_class("suggested-action");
    let discard = gtk::Button::with_label(t("Discard"));
    discard.add_css_class("flat");
    // Large text: the buttons below the text, and very large, below each other too, where there is no room for them side by side.
    let bar_row = adw::WrapBox::builder().child_spacing(6).line_spacing(6).align(1.0).build();
    let buttons = adw::WrapBox::builder().child_spacing(6).line_spacing(6).align(1.0).build();
    bar_label.set_wrap(true);
    bar_label.set_natural_wrap_mode(gtk::NaturalWrapMode::None);
    bar_row.set_hexpand(true);
    buttons.set_halign(gtk::Align::End);
    buttons.set_valign(gtk::Align::Center);
    buttons.append(&discard);
    buttons.append(&save);
    bar_row.append(&bar_label);
    bar_row.append(&buttons);
    bar.pack_start(&bar_row);
    bar.set_revealed(false);
    // (Large text: the bar alone is as high as half a phone on its side. There it scrolls, and while the keyboard leaves no
    // room for it, the field you type in has it.)
    let bar_sc = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).propagate_natural_height(true).child(&bar).visible(false).build();
    let bar_room = vbox(0);
    bar_room.append(&bar_sc);
    content.append(&bar_room);
    crate::ui::room::only_with(base.win.widget(), &bar_room);

    // One back button, which asks about unsaved changes first.
    let title = BackBar::new(t("Server settings"), Some("server.properties"), Some(Box::new(|| {})));
    crate::ui::room::only_with(base.win.widget(), &title.subtitle);
    let (hb, back) = (title.hb.clone(), title.back.clone());
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&hb);
    tv.set_content(Some(&content));
    let page = adw::NavigationPage::builder().title(t("Server settings")).child(&tv).build();
    let win = base.win.clone();
    let me = Rc::new_cyclic(|w: &std::rc::Weak<Props>| {
        let w = w.clone();
        let busy = Busy::new(&hb, move || {
            if let Some(me) = w.upgrade() {
                me.load();
            }
        });
        Props {
            base,
            page: page.clone(),
            defs: RefCell::new(vec![]),
            file: RefCell::new(None),
            original: RefCell::new(HashMap::new()),
            edits: RefCell::new(HashMap::new()),
            loading: Cell::new(true),
            saving: Cell::new(false),
            error: RefCell::new(None),
            query: RefCell::new(String::new()),
            top,
            list,
            search,
            bar,
            bar_sc,
            bar_label,
            save,
            discard,
            back,
            busy,
        }
    });
    let w = Rc::downgrade(&me);
    me.search.connect_search_changed(move |s| {
        if let Some(me) = w.upgrade() {
            me.query.replace(s.text().trim().to_lowercase());
            me.render();
        }
    });
    let w = Rc::downgrade(&me);
    me.save.connect_clicked(move |_| {
        if let Some(me) = w.upgrade() {
            me.save();
        }
    });
    let w = Rc::downgrade(&me);
    me.discard.connect_clicked(move |_| {
        if let Some(me) = w.upgrade() {
            me.edits.borrow_mut().clear();
            me.render();
        }
    });
    let w = Rc::downgrade(&me);
    me.back.connect_clicked(move |_| {
        if let Some(me) = w.upgrade() {
            if me.changed_count() > 0 {
                me.confirm_leave();
            } else {
                me.base.win.pop();
            }
        }
    });
    me.load();
    keep_while_shown(&win, &page, me);
    page
}

impl Props {
    fn value(&self, def: &Def) -> String {
        self.edits.borrow().get(&def.key).cloned().or_else(|| self.original.borrow().get(&def.key).cloned()).unwrap_or_else(|| def.default.clone())
    }
    fn changed(&self, key: &str) -> bool {
        self.edits.borrow().get(key).is_some_and(|v| self.original.borrow().get(key) != Some(v))
    }
    fn changed_count(&self) -> usize {
        self.edits.borrow().keys().filter(|k| self.changed(k)).count()
    }
    fn invalid_count(&self) -> usize {
        self.defs.borrow().iter().filter(|d| d.kind == K::Int && self.changed(&d.key) && int_error(d, &self.value(d)).is_some()).count()
    }

    fn load(self: &Rc<Self>) {
        let me = self.clone();
        rt::spawn_local(async move {
            me.loading.set(true);
            me.error.replace(None);
            me.render();
            match me.base.load_info().await {
                Err(e) => {
                    me.error.replace(Some(e));
                }
                Ok(folder) => {
                    let (api, id) = (me.base.api.clone(), me.base.id.clone());
                    match rt::run(async move { api.read_text(&id, &join(&folder, "server.properties")).await }).await {
                        Ok(Some(text)) => me.take_file(PropertiesFile::new(&text)),
                        Ok(None) => {
                            me.error.replace(Some(t("This server has no server.properties yet. Start it once and the server creates one.").into()));
                        }
                        Err(e) => {
                            me.error.replace(Some(msg(e)));
                        }
                    }
                }
            }
            me.loading.set(false);
            me.render();
        });
    }

    fn take_file(&self, file: PropertiesFile) {
        let bedrock = self.base.bedrock();
        let all = if bedrock { props::bedrock() } else { props::java() };
        self.defs.replace(all.iter().map(Def::from).collect());
        self.original.replace(file.values().into_iter().map(|(k, v)| if bedrock { (k, v) } else { (k, props::unescape(&v)) }).collect());
        self.edits.borrow_mut().clear();
        self.file.replace(Some(file));
    }

    fn update_bar(&self) {
        let n = self.changed_count();
        let bad = self.invalid_count();
        let dirty = n > 0;
        let came = dirty && !self.bar_sc.is_visible();
        self.bar_sc.set_visible(dirty);
        self.bar.set_revealed(dirty);
        if came {
            // The list is lower now: the field you type in may lie behind the bar.
            // (Once more when the bar has its whole height: in large text its words take two lines.)
            for ms in [50, 350] {
                let list = self.list.downgrade();
                gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(ms), move || {
                    let Some(list) = list.upgrade() else { return };
                    let field = list.root().and_then(|r| r.focus()).filter(|f| f.is_ancestor(&list));
                    if let (Some(f), Some(v)) = (field, list.ancestor(gtk::Viewport::static_type()).and_downcast::<gtk::Viewport>()) {
                        v.scroll_to(&f, None);
                    }
                });
            }
        }
        if bad > 0 {
            self.bar_label.set_label(&plural(bad as i64, "Fix {n} invalid value", "Fix {n} invalid values", &[]));
            self.bar_label.add_css_class("error-text");
        } else {
            self.bar_label.set_label(&plural(n as i64, "{n} unsaved change", "{n} unsaved changes", &[]));
            self.bar_label.remove_css_class("error-text");
        }
        self.save.set_sensitive(!self.saving.get() && bad == 0);
        self.discard.set_sensitive(!self.saving.get());
        // The back gesture and Escape would skip the question about unsaved changes.
        self.page.set_can_pop(!dirty);
    }

    fn confirm_leave(self: &Rc<Self>) {
        let d = adw::AlertDialog::new(Some(t("Discard changes?")), Some(t("Your changes to server.properties haven't been saved.")));
        d.connect_map(|d| crate::ui::widgets::whole_buttons(d.upcast_ref()));
        d.add_responses(&[("keep", t("Keep editing")), ("discard", t("Discard"))]);
        d.set_response_appearance("discard", adw::ResponseAppearance::Destructive);
        d.set_default_response(Some("keep"));
        let w = Rc::downgrade(self);
        d.connect_response(None, move |_, r| {
            if let (Some(me), "discard") = (w.upgrade(), r) {
                me.edits.borrow_mut().clear();
                me.page.set_can_pop(true);
                me.base.win.pop();
            }
        });
        d.present(Some(self.base.win.widget()));
    }

    fn render(self: &Rc<Self>) {
        clear(&self.top);
        clear(&self.list);
        self.busy.set(self.saving.get());
        if let Some(e) = self.error.borrow().clone() {
            self.top.append(&error_banner(&e, retry(&Rc::downgrade(self), |me| me.load())));
        }
        let has = !self.original.borrow().is_empty();
        let show = (self.error.borrow().is_none() && !self.loading.get()) || has;
        self.search.set_visible(show);
        if self.loading.get() && !has {
            self.list.append(&spinner());
        }
        if show {
            self.list.append(&note(if self.base.bedrock() {
                t("Bedrock server. Settings marked \"not in file\" use the server's default until you change them.")
            } else {
                t("Settings marked \"not in file\" use the default. Some only exist in older or newer Minecraft versions.")
            }));
            let q = self.query.borrow().clone();
            let matches = |key: &str, label: &str| q.is_empty() || key.to_lowercase().contains(&q) || label.to_lowercase().contains(&q);
            let mut shown: Vec<Def> = self.defs.borrow().iter().filter(|d| matches(&d.key, &d.label)).cloned().collect();
            let mut other: Vec<String> = {
                let defs = self.defs.borrow();
                self.original.borrow().keys().filter(|k| !defs.iter().any(|d| d.key == **k)).cloned().collect()
            };
            other.sort();
            for k in other.into_iter().filter(|k| matches(k, k)) {
                shown.push(Def { label: k.clone(), key: k, group: "other", kind: K::Text, default: String::new(), help: None, choices: &[], min: None, max: None });
            }
            let mut any = false;
            for (group, title) in props::groups() {
                let defs: Vec<&Def> = shown.iter().filter(|d| d.group == group).collect();
                if defs.is_empty() {
                    continue;
                }
                any = true;
                let l = ctrl_label(title);
                l.set_margin_top(10);
                self.list.append(&l);
                let lb = boxed();
                for d in defs {
                    lb.append(&self.prop_row(d));
                }
                self.list.append(&lb);
            }
            if !any && !self.loading.get() {
                self.list.append(&label(&f("No settings match \"{query}\".", &[("query", &self.search.text())]), &["dim-label"]));
            }
        }
        self.update_bar();
    }

    /// One setting (PropertyRow): its label, the key (and whether it's in the file), the field and its help.
    fn prop_row(self: &Rc<Self>, def: &Def) -> gtk::ListBoxRow {
        let row = gtk::ListBoxRow::builder().activatable(false).selectable(false).build();
        let b = vbox(6);
        b.set_margin_start(14);
        b.set_margin_end(14);
        b.set_margin_top(10);
        b.set_margin_bottom(10);
        row.set_child(Some(&b));
        let in_file = self.original.borrow().contains_key(&def.key);
        let value = self.value(def);

        let head = hbox(8);
        // The accent square marks a changed setting (Android tints the card).
        let mark = square("state-running");
        let titles = vbox(2);
        titles.set_hexpand(true);
        let caption = label("", &["data"]);
        titles.append(&label(&def.label, &[]));
        titles.append(&caption);
        head.append(&mark);
        head.append(&titles);
        b.append(&head);
        let err = label("", &["error-text", "caption"]);

        // Updates the marker, the caption and the error after a change.
        let refresh: Rc<dyn Fn()> = {
            let (w, d, mark, caption, err) = (Rc::downgrade(self), def.clone(), mark.clone(), caption.clone(), err.clone());
            Rc::new(move || {
                let Some(me) = w.upgrade() else { return };
                let changed = me.changed(&d.key);
                mark.set_visible(changed);
                caption.set_label(&if !in_file && !changed { f("{key} · not in file", &[("key", &d.key)]) } else { d.key.clone() });
                let e = if d.kind == K::Int { int_error(&d, &me.value(&d)) } else { None };
                err.set_label(e.as_deref().unwrap_or(""));
                err.set_visible(e.is_some());
            })
        };
        let set: Rc<dyn Fn(String)> = {
            let (w, key, refresh) = (Rc::downgrade(self), def.key.clone(), refresh.clone());
            Rc::new(move |v: String| {
                let Some(me) = w.upgrade() else { return };
                me.edits.borrow_mut().insert(key.clone(), v);
                refresh();
                me.update_bar();
            })
        };

        match def.kind {
            K::Bool => {
                let sw = gtk::Switch::builder().active(value.trim().eq_ignore_ascii_case("true")).valign(gtk::Align::Center).build();
                let s = set.clone();
                sw.connect_active_notify(move |sw| s(sw.is_active().to_string()));
                head.append(&sw);
            }
            K::Choice => {
                let mut choices: Vec<String> = def.choices.iter().map(|c| c.to_string()).collect();
                // Keep whatever the file has, even if it's not one of the usual choices.
                if !value.trim().is_empty() && !choices.contains(&value) {
                    choices.push(value.clone());
                }
                let names: Vec<&str> = choices.iter().map(String::as_str).collect();
                let dd = gtk::DropDown::from_strings(&names);
                dd.set_selected(choices.iter().position(|c| *c == value).map(|i| i as u32).unwrap_or(gtk::INVALID_LIST_POSITION));
                let s = set.clone();
                dd.connect_selected_notify(move |dd| {
                    if let Some(c) = choices.get(dd.selected() as usize) {
                        s(c.clone());
                    }
                });
                b.append(&dd);
            }
            K::Secret => {
                let e = gtk::PasswordEntry::builder().show_peek_icon(true).text(&value).build();
                let s = set.clone();
                e.connect_changed(move |e| s(e.text().to_string()));
                b.append(&e);
            }
            K::Int => {
                let e = gtk::Entry::builder().text(&value).input_purpose(gtk::InputPurpose::Number).build();
                digits_only(&e);
                let s = set.clone();
                e.connect_changed(move |e| s(e.text().to_string()));
                b.append(&e);
            }
            K::Text if def.key == "motd" || def.key == "generator-settings" => {
                let (fr, tv) = text_area(&value, false, 2);
                let s = set.clone();
                // The buffer isn't a widget (release.rs doesn't drop its handlers): drop them with the view.
                crate::ui::release::on_close(&tv, { let b: gtk::glib::Object = tv.buffer().upcast(); move || unsafe { gtk::glib::gobject_ffi::g_signal_handlers_destroy(b.as_ptr()) } });
                tv.buffer().connect_changed(move |buf| s(buf.text(&buf.start_iter(), &buf.end_iter(), false).to_string()));
                b.append(&fr);
            }
            K::Text => {
                let e = gtk::Entry::builder().text(&value).build();
                let s = set.clone();
                e.connect_changed(move |e| s(e.text().to_string()));
                b.append(&e);
            }
        }
        b.append(&err);
        if let Some(h) = def.help {
            b.append(&note(h));
        }
        refresh();
        row
    }

    /// Writes only the changed keys back, keeping comments and order.
    fn save(self: &Rc<Self>) {
        if self.saving.get() || self.file.borrow().is_none() {
            return;
        }
        let bedrock = self.base.bedrock();
        let mut changes: Vec<(String, String)> = self
            .edits
            .borrow()
            .iter()
            .filter(|(k, _)| self.changed(k))
            .map(|(k, v)| (k.clone(), if bedrock { v.replace('\n', " ") } else { props::escape(v) }))
            .collect();
        changes.sort();
        if changes.is_empty() {
            return;
        }
        self.saving.set(true);
        self.update_bar();
        self.busy.set(true);
        let me = self.clone();
        rt::spawn_local(async move {
            let (api, id, folder) = (me.base.api.clone(), me.base.id.clone(), me.base.folder());
            let r = rt::run(async move {
                let path = join(&folder, "server.properties");
                // Re-read first so changes made since opening (e.g. by the server) aren't overwritten.
                let latest = api.read_text(&id, &path).await?.ok_or_else(|| CraftyError::new(0, "READ_FAILED", t("Couldn't read server.properties just now. Nothing was changed.")))?;
                let text = PropertiesFile::new(&latest).render(&changes);
                api.save_file(&id, &path, &text).await?;
                Ok::<_, CraftyError>(text)
            })
            .await;
            let running = if r.is_ok() { me.base.check_running().await } else { None };
            me.saving.set(false);
            match r {
                Ok(text) => {
                    me.take_file(PropertiesFile::new(&text));
                    if running == Some(true) {
                        let b = me.base.clone();
                        me.base.toast_action(t("Saved. Restart the server to apply."), t("Restart"), move || b.restart_server());
                    } else {
                        me.base.win.toast(t("Saved. It applies when the server starts."));
                    }
                }
                Err(e) => me.base.win.toast(&msg(e)),
            }
            me.render();
        });
    }
}
