// SPDX-License-Identifier: GPL-3.0-only
//! The panel's users, roles and audit log (PanelScreens.kt, PanelViewModels.kt): who may sign in to
//! Crafty and with which rights, which servers a role reaches, and who did what.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use adw::prelude::*;
use serde_json::{Value, json};

use crate::api::models::*;
use crate::api::{Api, CraftyError};
use crate::i18n::{f, t};
use crate::rt;
use crate::ui::ctrl::*;
use crate::ui::widgets::*;
use crate::ui::window::Window;

fn panel_message(e: &CraftyError) -> String {
    // Crafty answers "not allowed" for these with a 400 and NOT_AUTHORIZED.
    if e.kind == "NOT_AUTHORIZED" || e.code == 403 {
        return t("Crafty doesn't allow this for the account or API key you signed in with.").into();
    }
    if e.message.trim().is_empty() { t("Something went wrong.").into() } else { e.message.clone() }
}

/// The page frame: a spinner in the header (the progress line), a banner slot, a slot for the list.
struct Shell {
    page: adw::NavigationPage,
    hb: adw::HeaderBar,
    spin: adw::Spinner,
    banner: gtk::Box,
    top: gtk::Box,
    body: gtk::Box,
}

fn shell(title: &str) -> Shell {
    let col = column();
    let (banner, top, body) = (vbox(8), vbox(8), vbox(0));
    col.append(&banner);
    col.append(&top);
    col.append(&body);
    let (page, hb) = sub_page(title, None, &scrolled(&col));
    let spin = adw::Spinner::new();
    spin.set_visible(false);
    hb.pack_end(&spin);
    Shell { page, hb, spin, banner, top, body }
}

/// Reloads [load] after every unlock while [page] is still open.
fn reload_on_unlock(win: &Window, page: &adw::NavigationPage, load: impl Fn() + 'static) {
    let weak = page.downgrade();
    // The page keeps the reload; the window's list only a weak reference (release.rs).
    let load = crate::ui::release::tie(page, std::rc::Rc::new(load));
    win.on_unlock(move || {
        let (Some(p), Some(load)) = (weak.upgrade(), load.upgrade()) else { return false };
        if p.parent().is_none() {
            return false;
        }
        load();
        true
    });
}

fn header_button(hb: &adw::HeaderBar, icon: &str, tooltip: &str, on: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::from_icon_name(icon);
    b.set_tooltip_text(Some(tooltip));
    b.add_css_class("icon-square");
    b.set_valign(gtk::Align::Center);
    b.connect_clicked(move |_| on());
    hb.pack_end(&b);
    b
}

/// A CtrlListRow without the mono meta column.
fn plain_row(title: &str, subtitle: &str, status: &str, class: &str, on: impl Fn() + 'static) -> gtk::Button {
    let lr = list_row(on);
    lr.set(title, "", subtitle, status, class);
    if let Some(meta) = lr.root.child().and_then(|b| b.first_child()) {
        meta.set_visible(false);
    }
    lr.root
}

fn muted(text: &str) -> gtk::Label {
    let l = label(text, &["dim-label"]);
    l.set_margin_start(6);
    l.set_margin_top(8);
    l
}

fn caption(text: &str) -> gtk::Label {
    let l = label(text, &["dim-label", "caption"]);
    l.set_margin_start(6);
    l.set_margin_end(6);
    l
}

/// The big save button and the red delete button at the bottom of an editor.
fn editor_buttons(save_text: &str, delete_text: Option<&str>) -> (gtk::Box, gtk::Button, Option<gtk::Button>) {
    let b = vbox(8);
    b.set_margin_top(4);
    let save = gtk::Button::builder().label(save_text).css_classes(["pill", "suggested-action", "big-button"]).build();
    crate::ui::fit::button(&save);
    b.append(&save);
    let del = delete_text.map(|d| {
        let c = adw::ButtonContent::builder().label(d).icon_name("user-trash-symbolic").build();
        let btn = gtk::Button::builder().child(&c).css_classes(["flat", "danger-text"]).build();
        crate::ui::fit::button(&btn);
        b.append(&btn);
        btn
    });
    (b, save, del)
}

fn sheet_column() -> gtk::Box {
    let b = vbox(16);
    b.set_margin_start(12);
    b.set_margin_end(12);
    b.set_margin_top(6);
    b.set_margin_bottom(24);
    b
}

/// Keeps an entry's text to what [clean] allows; returns the cleaned text when it was already clean.
fn filtered(e: &adw::EntryRow, clean: impl Fn(&str) -> String) -> Option<String> {
    let raw = e.text().to_string();
    let c = clean(&raw);
    if c != raw {
        e.set_text(&c);
        e.set_position(-1);
        return None;
    }
    Some(c)
}

/// A delete that only goes ahead after [expected] (a user or role name) was typed, like deleting a server.
fn typed_delete(win: &Window, title: &str, body: &str, expected: &str, on: impl Fn() + 'static) {
    let d = adw::AlertDialog::new(Some(title), Some(body));
    let e = entry_row(&f("Type {name} to confirm", &[("name", &expected)]), "");
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
    list.append(&e);
    d.set_extra_child(Some(&list));
    d.add_responses(&[("cancel", t("Cancel")), ("ok", t("Delete"))]);
    d.set_response_appearance("ok", adw::ResponseAppearance::Destructive);
    d.set_response_enabled("ok", false);
    d.set_default_response(Some("cancel"));
    let (exp, d2) = (expected.to_string(), d.clone());
    e.connect_changed(move |e| d2.set_response_enabled("ok", e.text().trim() == exp));
    d.connect_response(None, move |_, r| {
        if r == "ok" {
            on();
        }
    });
    d.present(Some(win.widget()));
}

// ---------------------------------------------------------------- audit log

struct Audit {
    api: Api,
    sh: Shell,
    entries: RefCell<Vec<AuditEntry>>,
    names: RefCell<HashMap<String, String>>,
    loading: Cell<bool>,
    error: RefCell<Option<String>>,
    search: gtk::SearchEntry,
    refresh: RefCell<Option<gtk::Button>>,
}

/// Crafty's audit log: who did what, on which server and from which address. Read-only, newest first.
pub fn audit_page(win: &Window) -> adw::NavigationPage {
    let sh = shell(t("Audit log"));
    let search = gtk::SearchEntry::builder().placeholder_text(t("Search the log")).visible(false).build();
    crate::ui::hint::fits(&search);
    sh.top.append(&search);
    let me = Rc::new(Audit { api: win.api(), sh, entries: RefCell::default(), names: RefCell::default(), loading: Cell::new(true), error: RefCell::default(), search, refresh: RefCell::default() });
    let m = me.clone();
    let rb = header_button(&me.sh.hb, "view-refresh-symbolic", t("Refresh"), move || m.load());
    me.refresh.replace(Some(rb));
    let m = me.clone();
    me.search.connect_search_changed(move |_| m.render());
    me.load();
    let m = me.clone();
    reload_on_unlock(win, &me.sh.page, move || m.load());
    me.sh.page.clone()
}

impl Audit {
    fn load(self: &Rc<Self>) {
        self.loading.set(true);
        self.error.replace(None);
        self.render();
        let (me, api) = (self.clone(), self.api.clone());
        let need_names = self.names.borrow().is_empty();
        rt::spawn_local(async move {
            let (names, log) = rt::run(async move {
                // Server ids to names, so a line can say which server it was about.
                let names = if need_names { api.servers().await.ok().map(|l| l.into_iter().map(|s| (s.id, s.name)).collect::<HashMap<_, _>>()) } else { None };
                (names, api.audit_log().await)
            })
            .await;
            if let Some(n) = names {
                me.names.replace(n);
            }
            match log {
                Ok(l) => drop(me.entries.replace(l)),
                Err(e) => drop(me.error.replace(Some(panel_message(&e)))),
            }
            me.loading.set(false);
            me.render();
        });
    }

    fn render(self: &Rc<Self>) {
        let loading = self.loading.get();
        self.sh.spin.set_visible(loading);
        if let Some(b) = &*self.refresh.borrow() {
            b.set_sensitive(!loading);
        }
        clear(&self.sh.banner);
        if let Some(e) = self.error.borrow().clone() {
            let m = self.clone();
            self.sh.banner.append(&error_banner(&e, Some(Rc::new(move || m.load()))));
        }
        let all = self.entries.borrow();
        let names = self.names.borrow();
        self.search.set_visible(!all.is_empty());
        let q = self.search.text().trim().to_lowercase();
        let has = |s: &str| s.to_lowercase().contains(&q);
        let shown: Vec<&AuditEntry> = all
            .iter()
            .filter(|e| q.is_empty() || has(&e.message) || has(&e.user) || e.source_ip.as_deref().is_some_and(has) || e.server_id.as_ref().and_then(|id| names.get(id)).is_some_and(|n| has(n)))
            .collect();
        let body = &self.sh.body;
        clear(body);
        if !loading && self.error.borrow().is_none() && shown.is_empty() {
            body.append(&muted(if all.is_empty() { t("The audit log is empty.") } else { t("Nothing in the log matches.") }));
        }
        for e in shown {
            let b = vbox(3);
            b.set_margin_top(10);
            b.set_margin_bottom(10);
            let head: Vec<&str> = [e.time.as_str(), e.user.as_str()].into_iter().filter(|s| !s.trim().is_empty()).collect();
            if !head.is_empty() {
                b.append(&label(&head.join("  ·  "), &["data"]));
            }
            let msg = label(&e.message, &[]);
            msg.set_selectable(true);
            b.append(&msg);
            let server = e.server_id.as_ref().map(|id| names.get(id).cloned().unwrap_or_else(|| id.clone()));
            let place: Vec<String> = server.into_iter().chain(e.source_ip.clone()).collect();
            if !place.is_empty() {
                b.append(&label(&place.join("  ·  "), &["data"]));
            }
            body.append(&b);
        }
    }
}

// ---------------------------------------------------------------- users

fn perm_label(p: &str) -> &'static str {
    match p {
        "SERVER_CREATION" => t("Create servers"),
        "USER_CONFIG" => t("Manage users"),
        _ => t("Manage roles"),
    }
}

fn server_perm_label(p: &str) -> &'static str {
    match p {
        "COMMANDS" => t("Commands"),
        "TERMINAL" => t("Terminal"),
        "LOGS" => t("Logs"),
        "SCHEDULE" => t("Schedules"),
        "BACKUP" => t("Backups"),
        "FILES" => t("Files"),
        "CONFIG" => t("Config"),
        _ => t("Players"),
    }
}

/// A limit whose field holds no whole number: the draft can't be saved then (-1 = no limit).
const WRONG: i64 = -2;

/// What the user editor holds while it is open.
#[derive(Clone)]
struct UserDraft {
    /// None for a new user.
    id: Option<String>,
    username: String,
    password: String,
    enabled: bool,
    superuser: bool,
    roles: Vec<String>,
    permissions: Vec<&'static str>,
    /// Per permission, how many servers, users or roles this user may make; -1 = no limit.
    limits: HashMap<&'static str, i64>,
    /// False when Crafty wouldn't say which roles and permissions the user has; those are then left alone.
    details_known: bool,
}

impl UserDraft {
    fn new() -> Self {
        Self { id: None, username: String::new(), password: String::new(), enabled: true, superuser: false, roles: vec![], permissions: vec![], limits: CRAFTY_PERMISSIONS.iter().map(|p| (*p, -1)).collect(), details_known: true }
    }

    /// Why the draft can't be saved yet, or None when it can. Crafty's own rules for names and passwords.
    fn problem(&self) -> Option<&'static str> {
        let name_ok = (3..=20).contains(&self.username.len()) && self.username.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
        if self.id.is_none() && !name_ok {
            Some(t("3 to 20 characters: lower-case letters, digits and _"))
        } else if (self.id.is_none() || !self.password.is_empty()) && self.password.chars().count() < 8 {
            Some(t("At least 8 characters"))
        } else if self.permissions.iter().any(|p| self.limits.get(p) == Some(&WRONG)) {
            Some(t("Enter a whole number"))
        } else {
            None
        }
    }

    fn body(&self) -> Value {
        let mut o = serde_json::Map::new();
        if self.id.is_none() {
            o.insert("username".into(), json!(self.username));
        }
        if !self.password.is_empty() {
            o.insert("password".into(), json!(self.password));
        }
        o.insert("enabled".into(), json!(self.enabled));
        o.insert("superuser".into(), json!(self.superuser));
        if self.details_known {
            let roles: Vec<i64> = self.roles.iter().filter_map(|r| r.parse().ok()).collect();
            o.insert("roles".into(), json!(roles));
            let perms: Vec<Value> = CRAFTY_PERMISSIONS.iter().map(|p| json!({"name": p, "quantity": self.limits.get(p).copied().unwrap_or(-1), "enabled": self.permissions.contains(p)})).collect();
            o.insert("permissions".into(), Value::Array(perms));
        }
        Value::Object(o)
    }
}

/// What the users and roles pages share: the list state, busy, and the open editor.
struct Base {
    win: Window,
    api: Api,
    sh: Shell,
    loading: Cell<bool>,
    error: RefCell<Option<String>>,
    busy: Cell<bool>,
    add: RefCell<Option<gtk::Button>>,
    /// The open editor's buttons, kept in step with [busy].
    on_busy: RefCell<Option<Rc<dyn Fn()>>>,
}

impl Base {
    fn new(win: &Window, title: &str) -> Self {
        Self { win: win.clone(), api: win.api(), sh: shell(title), loading: Cell::new(true), error: RefCell::default(), busy: Cell::new(false), add: RefCell::default(), on_busy: RefCell::default() }
    }

    /// The header spinner, the add button and the error banner.
    fn render_top(&self, retry: Rc<dyn Fn()>) {
        let busy = self.busy.get();
        self.sh.spin.set_visible(self.loading.get() || busy);
        if let Some(b) = &*self.add.borrow() {
            b.set_sensitive(!busy);
        }
        clear(&self.sh.banner);
        if let Some(e) = self.error.borrow().clone() {
            self.sh.banner.append(&error_banner(&e, Some(retry)));
        }
    }

    fn editor_busy(&self) {
        let f = self.on_busy.borrow().clone();
        if let Some(f) = f {
            f();
        }
    }

    /// Hooks the editor's buttons and the sheet to [busy]; [valid] says whether the draft can be saved.
    fn hook_editor(self: &Rc<Self>, dlg: &adw::Dialog, save: &gtk::Button, del: &Option<gtk::Button>, valid: impl Fn() -> bool + 'static) -> Rc<dyn Fn()> {
        let (me, save, del, dlg2) = (self.clone(), save.clone(), del.clone(), dlg.clone());
        let update: Rc<dyn Fn()> = Rc::new(move || {
            let busy = me.busy.get();
            save.set_sensitive(!busy && valid());
            if let Some(b) = &del {
                b.set_sensitive(!busy);
            }
            dlg2.set_can_close(!busy);
        });
        self.on_busy.replace(Some(update.clone()));
        let me = self.clone();
        dlg.connect_closed(move |_| drop(me.on_busy.replace(None)));
        update();
        update
    }

    /// Asks for the fingerprint or PIN, then runs [call] with the sheet held open; on success the toast
    /// [done], the sheet closes and [reload] runs.
    fn commit<F>(self: &Rc<Self>, dlg: &adw::Dialog, verify: (String, String), call: F, done: String, reload: Rc<dyn Fn()>)
    where
        F: std::future::Future<Output = Result<(), CraftyError>> + Send + 'static,
    {
        let (me, dlg) = (self.clone(), dlg.clone());
        rt::spawn_local(async move {
            if me.busy.get() || !crate::ui::lock::verify_user(&me.win, &verify.0, &verify.1).await {
                return;
            }
            me.busy.set(true);
            reload_top(&me);
            let r = rt::run(call).await;
            me.busy.set(false);
            reload_top(&me);
            match r {
                Ok(()) => {
                    me.win.toast(&done);
                    dlg.close();
                    reload();
                }
                Err(e) => me.win.toast(&panel_message(&e)),
            }
        });
    }
}

fn reload_top(b: &Rc<Base>) {
    b.sh.spin.set_visible(b.loading.get() || b.busy.get());
    if let Some(a) = &*b.add.borrow() {
        a.set_sensitive(!b.busy.get());
    }
    b.editor_busy();
}

struct Users {
    b: Rc<Base>,
    list: RefCell<Vec<PanelUser>>,
    roles: RefCell<Vec<PanelRole>>,
}

pub fn users_page(win: &Window) -> adw::NavigationPage {
    let me = Rc::new(Users { b: Rc::new(Base::new(win, t("Users"))), list: RefCell::default(), roles: RefCell::default() });
    let m = me.clone();
    let add = header_button(&me.b.sh.hb, "list-add-symbolic", t("Add a user"), move || m.editor(UserDraft::new(), None));
    me.b.add.replace(Some(add));
    me.load();
    let m = me.clone();
    reload_on_unlock(win, &me.b.sh.page, move || m.load());
    me.b.sh.page.clone()
}

impl Users {
    fn load(self: &Rc<Self>) {
        self.b.loading.set(true);
        self.b.error.replace(None);
        self.render();
        let (me, api) = (self.clone(), self.b.api.clone());
        rt::spawn_local(async move {
            // The role list needs the "roles" permission; without it the editor just has no roles to tick.
            let (users, roles) = rt::run(async move { futures_util::join!(api.users(), api.roles()) }).await;
            match users {
                Ok(mut l) => {
                    l.sort_by_key(|u| u.username.to_lowercase());
                    me.list.replace(l);
                }
                Err(e) => drop(me.b.error.replace(Some(panel_message(&e)))),
            }
            if let Ok(mut r) = roles {
                r.sort_by_key(|r| r.name.to_lowercase());
                me.roles.replace(r);
            }
            me.b.loading.set(false);
            me.render();
        });
    }

    fn render(self: &Rc<Self>) {
        let m = self.clone();
        self.b.render_top(Rc::new(move || m.load()));
        let body = &self.b.sh.body;
        clear(body);
        for u in self.list.borrow().iter() {
            let (m, u2) = (self.clone(), u.clone());
            let status = if u.enabled { t("Enabled") } else { t("Disabled") };
            let sub = if u.superuser { t("Superuser") } else { "" };
            body.append(&plain_row(&u.username, sub, status, if u.enabled { "state-running" } else { "state-stopped" }, move || m.edit(&u2)));
        }
        let foot = caption(t("Without Crafty's \"user config\" permission you only see yourself here."));
        foot.set_margin_top(16);
        body.append(&foot);
    }

    /// Opens the editor for [user], with the roles and permissions Crafty has for them.
    fn edit(self: &Rc<Self>, user: &PanelUser) {
        if self.b.busy.get() {
            return;
        }
        self.b.busy.set(true);
        reload_top(&self.b);
        let (me, api, user) = (self.clone(), self.b.api.clone(), user.clone());
        rt::spawn_local(async move {
            let uid = user.id.clone();
            let (full, perms) = rt::run(async move { futures_util::join!(api.user(&uid), api.user_permissions(&uid)) }).await;
            let (full, perms) = (full.ok(), perms.ok());
            let mut d = UserDraft::new();
            d.id = Some(user.id.clone());
            d.username = user.username.clone();
            d.enabled = full.as_ref().map_or(user.enabled, |f| f.enabled);
            d.superuser = full.as_ref().map_or(user.superuser, |f| f.superuser);
            d.roles = full.as_ref().map(|f| f.roles.clone()).unwrap_or_default();
            d.details_known = full.is_some() && perms.is_some();
            if let Some(p) = perms {
                d.permissions = p.enabled;
                d.limits = p.limits.into_iter().collect();
            }
            me.b.busy.set(false);
            reload_top(&me.b);
            me.editor(d, Some(user));
        });
    }

    fn editor(self: &Rc<Self>, d: UserDraft, existing: Option<PanelUser>) {
        let is_new = d.id.is_none();
        let draft = Rc::new(RefCell::new(d.clone()));
        let col = sheet_column();
        // Set once the buttons exist: checks whether the draft can be saved.
        let check: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::default();
        let recheck = {
            let c = check.clone();
            move || {
                let f = c.borrow().clone();
                if let Some(f) = f {
                    f();
                }
            }
        };

        let g = adw::PreferencesGroup::new();
        if is_new {
            let name = entry_row(t("Username"), "");
            name.set_input_hints(gtk::InputHints::NO_SPELLCHECK | gtk::InputHints::LOWERCASE | gtk::InputHints::NO_EMOJI);
            let (dr, rc) = (draft.clone(), recheck.clone());
            name.connect_changed(move |e| {
                if let Some(v) = filtered(e, |s| s.to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == '_').take(20).collect()) {
                    dr.borrow_mut().username = v;
                    rc();
                }
            });
            g.add(&name);
        }
        let pw = adw::PasswordEntryRow::builder().title(if is_new { t("Password") } else { t("New password") }).build();
        crate::ui::hint::fits(&pw);
        let (dr, rc) = (draft.clone(), recheck.clone());
        pw.connect_changed(move |e| {
            dr.borrow_mut().password = e.text().to_string();
            rc();
        });
        g.add(&pw);
        let rules = vbox(2);
        if is_new {
            rules.append(&caption(t("3 to 20 characters: lower-case letters, digits and _")));
        }
        rules.append(&caption(if is_new { t("At least 8 characters") } else { t("Leave empty to keep the current password. At least 8 characters.") }));
        let top = vbox(6);
        top.append(&g);
        top.append(&rules);
        col.append(&top);

        let sw = adw::PreferencesGroup::new();
        let dr = draft.clone();
        sw.add(&switch_row(t("Can sign in"), Some(t("A disabled user keeps their roles but can't sign in")), None, d.enabled, move |on| dr.borrow_mut().enabled = on));
        let dr = draft.clone();
        sw.add(&switch_row(t("Superuser"), Some(t("Full access to everything in Crafty. Only a superuser can change this.")), None, d.superuser, move |on| dr.borrow_mut().superuser = on));
        col.append(&sw);

        if !d.details_known {
            col.append(&caption(t("Crafty didn't say which roles and permissions this user has, so they are left as they are.")));
        } else {
            let pg = group(Some(t("Panel permissions")), Some(t("Leave the number empty for no limit.")));
            for p in CRAFTY_PERMISSIONS {
                let on = d.permissions.contains(&p);
                let limit = d.limits.get(p).copied().unwrap_or(-1);
                let lr = entry_row(t("How many they may make"), &if limit < 0 { String::new() } else { limit.to_string() });
                lr.set_input_purpose(gtk::InputPurpose::Digits);
                lr.set_tooltip_text(Some(t("No limit")));
                lr.set_visible(on);
                let (dr, lr2, rc) = (draft.clone(), lr.clone(), recheck.clone());
                pg.add(&switch_row(perm_label(p), None, None, on, move |now| {
                    let mut d = dr.borrow_mut();
                    d.permissions.retain(|x| *x != p);
                    if now {
                        d.permissions.push(p);
                    }
                    lr2.set_visible(now);
                    drop(d);
                    rc();
                }));
                let (dr, rc) = (draft.clone(), recheck.clone());
                lr.connect_changed(move |e| {
                    if let Some(v) = filtered(e, |s| s.chars().filter(|c| crate::ui::manage::number_char(*c)).take(6).collect()) {
                        let n = if v.is_empty() { -1 } else { v.parse::<u32>().map_or(WRONG, i64::from) };
                        if n == WRONG { e.add_css_class("error") } else { e.remove_css_class("error") }
                        dr.borrow_mut().limits.insert(p, n);
                        rc();
                    }
                });
                pg.add(&lr);
            }
            col.append(&pg);
            let roles = self.roles.borrow();
            if !roles.is_empty() {
                let rg = group(Some(t("Roles")), None);
                for r in roles.iter() {
                    let (dr, rid) = (draft.clone(), r.id.clone());
                    rg.add(&switch_row(&r.name, None, None, d.roles.contains(&r.id), move |now| {
                        let mut d = dr.borrow_mut();
                        d.roles.retain(|x| *x != rid);
                        if now {
                            d.roles.push(rid.clone());
                        }
                    }));
                }
                col.append(&rg);
            }
        }

        let (buttons, save, del) = editor_buttons(if is_new { t("Create user") } else { t("Save") }, existing.as_ref().map(|_| t("Delete this user")));
        col.append(&buttons);
        let title = if is_new { t("Add a user").to_string() } else { d.username.clone() };
        let dlg = sheet(self.b.win.widget(), &title, &col);
        let dr = draft.clone();
        let update = self.b.hook_editor(&dlg, &save, &del, move || dr.borrow().problem().is_none());
        check.replace(Some(update));

        let (me, dr, dlg2) = (self.clone(), draft.clone(), dlg.clone());
        save.connect_clicked(move |_| {
            let d = dr.borrow().clone();
            if d.problem().is_some() {
                return;
            }
            let (api, body, id) = (me.b.api.clone(), d.body(), d.id.clone());
            let call = async move {
                match id {
                    None => api.create_user(body).await.map(|_| ()),
                    Some(id) => api.update_user(&id, body).await,
                }
            };
            let done = if d.id.is_none() { f("Created {name}", &[("name", &d.username)]) } else { f("Saved {name}", &[("name", &d.username)]) };
            let m = me.clone();
            // Changing who may sign in, and with which rights, asks for your fingerprint or screen lock first.
            me.b.commit(&dlg2, (t("Save this user").into(), d.username.clone()), call, done, Rc::new(move || m.load()));
        });

        if let (Some(del), Some(user)) = (del, existing) {
            let (me, dlg) = (self.clone(), dlg.clone());
            del.connect_clicked(move |_| {
                let title = f("Delete {name}?", &[("name", &user.username)]);
                let (win, expected) = (me.b.win.clone(), user.username.clone());
                let (me, dlg, user, title2) = (me.clone(), dlg.clone(), user.clone(), title.clone());
                typed_delete(&win, &title, t("The user, their API keys and their two-factor setup are deleted from Crafty for good. This can't be undone."), &expected, move || {
                    let (api, uid) = (me.b.api.clone(), user.id.clone());
                    let m = me.clone();
                    let done = f("Deleted {name}", &[("name", &user.username)]);
                    me.b.commit(&dlg, (title2.clone(), String::new()), async move { api.delete_user(&uid).await }, done, Rc::new(move || m.load()));
                });
            });
        }
    }
}

// ---------------------------------------------------------------- roles

/// What the role editor holds while it is open.
#[derive(Clone)]
struct RoleDraft {
    /// None for a new role.
    id: Option<String>,
    name: String,
    mfa_required: bool,
    /// Server id to what the role may do there; a server that isn't in the map isn't part of the role.
    servers: HashMap<String, Vec<&'static str>>,
    /// False when Crafty wouldn't say which servers the role has (only a superuser may ask); they're then left alone.
    servers_known: bool,
}

impl RoleDraft {
    fn body(&self) -> Value {
        let mut o = serde_json::Map::new();
        o.insert("name".into(), json!(self.name.trim()));
        o.insert("mfa_required".into(), json!(self.mfa_required));
        if self.servers_known {
            let s: Vec<Value> = self.servers.iter().map(|(id, p)| json!({"server_id": id, "permissions": RoleServer::mask_of(p)})).collect();
            o.insert("servers".into(), Value::Array(s));
        }
        Value::Object(o)
    }
}

struct Roles {
    b: Rc<Base>,
    list: RefCell<Vec<PanelRole>>,
    servers: RefCell<Vec<ServerSummary>>,
}

pub fn roles_page(win: &Window) -> adw::NavigationPage {
    let me = Rc::new(Roles { b: Rc::new(Base::new(win, t("Roles"))), list: RefCell::default(), servers: RefCell::default() });
    let m = me.clone();
    let add = header_button(&me.b.sh.hb, "list-add-symbolic", t("Add a role"), move || {
        m.editor(RoleDraft { id: None, name: String::new(), mfa_required: false, servers: HashMap::new(), servers_known: true }, None)
    });
    me.b.add.replace(Some(add));
    me.load();
    let m = me.clone();
    reload_on_unlock(win, &me.b.sh.page, move || m.load());
    me.b.sh.page.clone()
}

impl Roles {
    fn load(self: &Rc<Self>) {
        self.b.loading.set(true);
        self.b.error.replace(None);
        self.render();
        let (me, api) = (self.clone(), self.b.api.clone());
        rt::spawn_local(async move {
            let (roles, servers) = rt::run(async move { futures_util::join!(api.roles(), api.servers()) }).await;
            match roles {
                Ok(mut l) => {
                    l.sort_by_key(|r| r.name.to_lowercase());
                    me.list.replace(l);
                }
                Err(e) => drop(me.b.error.replace(Some(panel_message(&e)))),
            }
            if let Ok(mut s) = servers {
                s.sort_by_key(|s| s.name.to_lowercase());
                me.servers.replace(s);
            }
            me.b.loading.set(false);
            me.render();
        });
    }

    fn render(self: &Rc<Self>) {
        let m = self.clone();
        self.b.render_top(Rc::new(move || m.load()));
        let body = &self.b.sh.body;
        clear(body);
        let list = self.list.borrow();
        if !self.b.loading.get() && self.b.error.borrow().is_none() && list.is_empty() {
            body.append(&muted(t("No roles yet.")));
        }
        for r in list.iter() {
            let (m, r2) = (self.clone(), r.clone());
            body.append(&plain_row(&r.name, if r.mfa_required { t("Two-factor sign-in required") } else { "" }, "", "", move || m.edit(&r2)));
        }
        let foot = caption(t("A role gives the users who have it access to the servers you pick."));
        foot.set_margin_top(16);
        body.append(&foot);
    }

    fn edit(self: &Rc<Self>, role: &PanelRole) {
        if self.b.busy.get() {
            return;
        }
        self.b.busy.set(true);
        reload_top(&self.b);
        let (me, api, role) = (self.clone(), self.b.api.clone(), role.clone());
        rt::spawn_local(async move {
            let rid = role.id.clone();
            let list = rt::run(async move { api.role_servers(&rid).await }).await.ok();
            let d = RoleDraft {
                id: Some(role.id.clone()),
                name: role.name.clone(),
                mfa_required: role.mfa_required,
                servers_known: list.is_some(),
                servers: list.unwrap_or_default().into_iter().map(|s| (s.server_id, s.permissions)).collect(),
            };
            me.b.busy.set(false);
            reload_top(&me.b);
            me.editor(d, Some(role));
        });
    }

    fn editor(self: &Rc<Self>, d: RoleDraft, existing: Option<PanelRole>) {
        let is_new = d.id.is_none();
        let draft = Rc::new(RefCell::new(d.clone()));
        let col = sheet_column();

        let g = adw::PreferencesGroup::new();
        let name = entry_row(t("Role name"), &d.name);
        g.add(&name);
        col.append(&g);
        let mg = adw::PreferencesGroup::new();
        let dr = draft.clone();
        mg.add(&switch_row(t("Two-factor sign-in required"), Some(t("Users with this role must have two-factor sign-in set up")), None, d.mfa_required, move |on| dr.borrow_mut().mfa_required = on));
        col.append(&mg);

        let servers = self.servers.borrow();
        if !d.servers_known {
            col.append(&caption(t("Crafty only tells a superuser which servers a role has, so the servers are left as they are.")));
        } else if !servers.is_empty() {
            let sg = group(Some(t("Servers")), Some(t("Switch a server on to add it to the role, then pick what the role may do there.")));
            for s in servers.iter() {
                let perms = d.servers.get(&s.id).cloned();
                let fl = flow();
                fl.set_margin_start(12);
                fl.set_margin_end(12);
                fl.set_margin_top(6);
                fl.set_margin_bottom(6);
                let mut chips = vec![];
                for p in SERVER_PERMISSIONS {
                    let tb = gtk::ToggleButton::builder().label(server_perm_label(p)).css_classes(["chip"]).active(perms.as_ref().is_some_and(|l| l.contains(&p))).build();
                    let (dr, sid) = (draft.clone(), s.id.clone());
                    tb.connect_toggled(move |b| {
                        let mut d = dr.borrow_mut();
                        if let Some(list) = d.servers.get_mut(&sid) {
                            list.retain(|x| *x != p);
                            if b.is_active() {
                                list.push(p);
                            }
                        }
                    });
                    fl.insert(&tb, -1);
                    chips.push(tb);
                }
                let row = adw::PreferencesRow::builder().activatable(false).child(&fl).visible(perms.is_some()).build();
                let (dr, sid, row2) = (draft.clone(), s.id.clone(), row.clone());
                sg.add(&switch_row(&s.name, None, None, perms.is_some(), move |now| {
                    if now {
                        // A server switched on starts with nothing ticked.
                        for c in &chips {
                            c.set_active(false);
                        }
                        dr.borrow_mut().servers.insert(sid.clone(), vec![]);
                    } else {
                        dr.borrow_mut().servers.remove(&sid);
                    }
                    row2.set_visible(now);
                }));
                sg.add(&row);
            }
            col.append(&sg);
        }
        drop(servers);

        let (buttons, save, del) = editor_buttons(if is_new { t("Create role") } else { t("Save") }, existing.as_ref().map(|_| t("Delete this role")));
        col.append(&buttons);
        let dlg = sheet(self.b.win.widget(), if is_new { t("Add a role") } else { t("Edit role") }, &col);
        let dr = draft.clone();
        let update = self.b.hook_editor(&dlg, &save, &del, move || !dr.borrow().name.trim().is_empty());
        let dr = draft.clone();
        name.connect_changed(move |e| {
            if let Some(v) = filtered(e, |s| s.chars().take(60).collect()) {
                dr.borrow_mut().name = v;
                update();
            }
        });

        let (me, dr, dlg2) = (self.clone(), draft.clone(), dlg.clone());
        save.connect_clicked(move |_| {
            let d = dr.borrow().clone();
            let name = d.name.trim().to_string();
            if name.is_empty() {
                return;
            }
            let (api, body, id) = (me.b.api.clone(), d.body(), d.id.clone());
            let call = async move {
                match id {
                    None => api.create_role(body).await,
                    Some(id) => api.update_role(&id, body).await,
                }
            };
            let done = if d.id.is_none() { f("Created {name}", &[("name", &name)]) } else { f("Saved {name}", &[("name", &name)]) };
            let m = me.clone();
            // Changing what a role may do on your servers asks for your fingerprint or screen lock first.
            me.b.commit(&dlg2, (t("Save this role").into(), d.name.clone()), call, done, Rc::new(move || m.load()));
        });

        if let (Some(del), Some(role)) = (del, existing) {
            let (me, dlg) = (self.clone(), dlg.clone());
            del.connect_clicked(move |_| {
                let title = f("Delete {name}?", &[("name", &role.name)]);
                let (win, expected) = (me.b.win.clone(), role.name.clone());
                let (me, dlg, role, title2) = (me.clone(), dlg.clone(), role.clone(), title.clone());
                typed_delete(&win, &title, t("Users who have this role lose the access it gave them. This can't be undone."), &expected, move || {
                    let (api, rid) = (me.b.api.clone(), role.id.clone());
                    let m = me.clone();
                    let done = f("Deleted {name}", &[("name", &role.name)]);
                    me.b.commit(&dlg, (title2.clone(), String::new()), async move { api.delete_role(&rid).await }, done, Rc::new(move || m.load()));
                });
            });
        }
    }
}
