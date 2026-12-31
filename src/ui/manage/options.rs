// SPDX-License-Identifier: GPL-3.0-only
//! Server options (ServerOptionsScreen, OptionsViewModel): Crafty's own settings for a server, saved
//! through its API. Memory is set as -Xms / -Xmx in the start command.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use serde_json::{Map, Value};

use super::{digits_only, keep_while_shown, msg, note, retry, Base, Busy};
use crate::api::models::*;
use crate::i18n::{plural, t};
use crate::rt;
use crate::ui::ctrl::*;
use crate::ui::widgets::*;

struct Options {
    base: Rc<Base>,
    config: RefCell<Option<ServerConfig>>,
    loading: Cell<bool>,
    error: RefCell<Option<String>>,
    saving: Cell<bool>,
    body: gtk::Box,
    indicator: Busy,
}

pub(super) fn page(base: Rc<Base>) -> adw::NavigationPage {
    let body = column();
    let (page, hb) = sub_page(t("Server options"), Some(t("Crafty's settings for this server")), &scrolled(&body));
    let win = base.win.clone();
    let me = Rc::new_cyclic(|w: &std::rc::Weak<Options>| {
        let w = w.clone();
        let indicator = Busy::new(&hb, move || {
            if let Some(me) = w.upgrade() {
                me.load();
            }
        });
        Options { base, config: RefCell::new(None), loading: Cell::new(true), error: RefCell::new(None), saving: Cell::new(false), body, indicator }
    });
    me.load();
    keep_while_shown(&win, &page, me);
    page
}

/// The form's fields.
struct Form {
    name: adw::EntryRow,
    auto_start: adw::SwitchRow,
    delay: adw::EntryRow,
    crash: adw::SwitchRow,
    min_mem: adw::EntryRow,
    max_mem: adw::EntryRow,
    mem_note: gtk::Label,
    stop_cmd: adw::EntryRow,
    timeout: adw::EntryRow,
    ip: adw::EntryRow,
    port: adw::EntryRow,
    show_status: adw::SwitchRow,
    count_players: adw::SwitchRow,
    logs_days: adw::EntryRow,
    update_url: adw::EntryRow,
    command: gtk::TextView,
    save: gtk::Button,
    save_label: gtk::Label,
    save_spin: adw::Spinner,
    /// The start command as typed (the field shows it with the memory fields applied).
    typed_command: RefCell<String>,
    /// Set while the code changes fields, so their handlers don't run.
    quiet: Cell<bool>,
}

fn num(e: &adw::EntryRow) -> Option<i64> {
    e.text().trim().parse().ok().filter(|n| *n >= 0)
}

/// Marks a number field that holds no whole number, or that was emptied; true when it's wrong.
fn mark(e: &adw::EntryRow, was: Option<i64>) -> bool {
    let wrong = e.is_visible() && num(e).is_none() && (was.is_some() || !e.text().trim().is_empty());
    if wrong {
        e.add_css_class("error");
        e.set_tooltip_text(Some(t("Enter a whole number")));
    } else {
        e.remove_css_class("error");
        e.set_tooltip_text(None);
    }
    wrong
}

impl Options {
    fn load(self: &Rc<Self>) {
        let me = self.clone();
        rt::spawn_local(async move {
            me.loading.set(true);
            me.error.replace(None);
            me.render();
            let _ = me.base.load_info().await;
            let (api, id) = (me.base.api.clone(), me.base.id.clone());
            match rt::run(async move { api.server_config(&id).await }).await {
                Ok(c) => {
                    me.config.replace(Some(c));
                }
                Err(e) => {
                    me.error.replace(Some(msg(e)));
                }
            }
            me.loading.set(false);
            me.render();
        });
    }

    fn render(self: &Rc<Self>) {
        clear(&self.body);
        self.indicator.set(self.saving.get());
        if self.loading.get() && self.config.borrow().is_none() {
            self.body.append(&spinner());
        }
        if let Some(e) = self.error.borrow().clone() {
            self.body.append(&error_banner(&e, retry(&Rc::downgrade(self), |me| me.load())));
        }
        let Some(c) = self.config.borrow().clone() else { return };
        self.form(c);
    }

    /// The form for [c] (OptionsForm); it's rebuilt after a save or reload.
    fn form(self: &Rc<Self>, c: ServerConfig) {
        let bedrock = self.base.bedrock();
        let (min0, max0) = memory_of(c.execution_command.as_deref());
        let numrow = |title: &str, v: Option<i64>| {
            let e = entry_row(title, &v.map(|x| x.to_string()).unwrap_or_default());
            e.set_input_purpose(gtk::InputPurpose::Digits);
            digits_only(&e);
            e
        };
        let sw = |title: &str, sub: &str, on: bool| switch_row(title, Some(sub), None, on, |_| {});
        let (cmd_frame, command) = text_area(c.execution_command.as_deref().unwrap_or(""), true, 3);
        let save_label = gtk::Label::new(None);
        let save_spin = adw::Spinner::new();
        save_spin.set_visible(false);
        let sb = hbox(8);
        sb.set_halign(gtk::Align::Center);
        sb.append(&save_spin);
        sb.append(&save_label);
        let save = gtk::Button::builder().child(&sb).css_classes(["pill", "suggested-action"]).build();
        let form = Rc::new(Form {
            name: entry_row(t("Server name"), &c.name),
            auto_start: sw(t("Start with Crafty"), t("Starts this server when Crafty starts."), c.auto_start),
            delay: numrow(t("Start delay (seconds)"), c.auto_start_delay),
            crash: sw(t("Crash detection"), t("Crafty restarts the server if it crashes."), c.crash_detection),
            min_mem: numrow(t("Min (MB)"), min0),
            max_mem: numrow(t("Max (MB)"), max0),
            mem_note: note(""),
            stop_cmd: entry_row(t("Stop command"), c.stop_command.as_deref().unwrap_or("")),
            timeout: numrow(t("Shutdown timeout (seconds)"), c.shutdown_timeout),
            ip: entry_row(t("Address Crafty checks"), c.server_ip.as_deref().unwrap_or("")),
            port: numrow(t("Port"), c.server_port),
            show_status: sw(t("Show on status page"), t("List this server on Crafty's public status page."), c.show_status.unwrap_or(true)),
            count_players: sw(t("Count players"), t("Include its players in Crafty's totals."), c.count_players.unwrap_or(true)),
            logs_days: numrow(t("Delete logs after (days)"), c.logs_delete_after),
            update_url: entry_row(t("Server jar update URL"), c.update_url.as_deref().unwrap_or("")),
            command,
            save,
            save_label,
            save_spin,
            typed_command: RefCell::new(c.execution_command.clone().unwrap_or_default()),
            quiet: Cell::new(false),
        });
        let has_memory = !bedrock && can_set_memory(c.execution_command.as_deref());

        let general = group(Some(t("General")), None);
        general.add(&form.name);
        general.add(&form.auto_start);
        general.add(&form.delay);
        general.add(&form.crash);
        self.body.append(&general);

        if has_memory {
            let g = group(Some(t("Memory")), None);
            g.add(&form.min_mem);
            g.add(&form.max_mem);
            form.mem_note.set_margin_top(8);
            form.mem_note.set_margin_start(6);
            g.add(&form.mem_note);
            self.body.append(&g);
        }

        let stopping = group(Some(t("Stopping")), None);
        stopping.add(&form.stop_cmd);
        stopping.add(&form.timeout);
        self.body.append(&stopping);

        let net = group(Some(t("Network")), None);
        net.add(&form.ip);
        net.add(&form.port);
        let n = note(t("Where Crafty pings the server for players and version. It doesn't change the game port; set that in Server settings too."));
        n.set_margin_top(8);
        n.set_margin_start(6);
        n.set_margin_bottom(8);
        net.add(&n);
        if c.show_status.is_some() {
            net.add(&form.show_status);
        }
        if c.count_players.is_some() {
            net.add(&form.count_players);
        }
        self.body.append(&net);

        let maint = group(Some(t("Maintenance")), Some(t("Used by Update server software. Point it at the new jar's download link.")));
        maint.add(&form.logs_days);
        maint.add(&form.update_url);
        self.body.append(&maint);

        let cmd = vbox(8);
        cmd.append(&ctrl_label(t("Start command")));
        cmd.append(&cmd_frame);
        cmd.append(&note(t("Advanced. Crafty may only let admins change this.")));
        self.body.append(&cmd);
        form.save.set_margin_top(8);
        self.body.append(&form.save);

        // Everything recomputes after any change.
        let update: Rc<dyn Fn()> = {
            let (w, form, c) = (Rc::downgrade(self), form.clone(), c.clone());
            Rc::new(move || {
                if form.quiet.get() {
                    return;
                }
                if let Some(me) = w.upgrade() {
                    me.recompute(&form, &c, has_memory, false);
                }
            })
        };
        for e in [&form.name, &form.delay, &form.min_mem, &form.max_mem, &form.stop_cmd, &form.timeout, &form.ip, &form.port, &form.logs_days, &form.update_url] {
            let u = update.clone();
            e.connect_changed(move |_| u());
        }
        for s in [&form.auto_start, &form.crash, &form.show_status, &form.count_players] {
            let u = update.clone();
            s.connect_active_notify(move |_| u());
        }
        {
            // A hand edit of the command wins; the memory fields follow whatever it now says.
            let (f2, u) = (form.clone(), update.clone());
            // The buffer isn't a widget (release.rs doesn't drop its handlers): drop them with the view.
            crate::ui::release::on_close(&form.command, { let b: gtk::glib::Object = form.command.buffer().upcast(); move || unsafe { gtk::glib::gobject_ffi::g_signal_handlers_destroy(b.as_ptr()) } });
            form.command.buffer().connect_changed(move |_| {
                if f2.quiet.get() {
                    return;
                }
                let text = text_of(&f2.command);
                let (lo, hi) = memory_of(Some(&text));
                f2.typed_command.replace(text);
                f2.quiet.set(true);
                f2.min_mem.set_text(&lo.map(|x| x.to_string()).unwrap_or_default());
                f2.max_mem.set_text(&hi.map(|x| x.to_string()).unwrap_or_default());
                f2.quiet.set(false);
                u();
            });
        }
        let (w, f2, c2) = (Rc::downgrade(self), form.clone(), c.clone());
        form.save.connect_clicked(move |_| {
            if let Some(me) = w.upgrade() {
                me.recompute(&f2, &c2, has_memory, true);
            }
        });
        self.recompute(&form, &c, has_memory, false);
    }

    /// Works out the errors, the final start command and the changed fields; saves them when [save].
    fn recompute(self: &Rc<Self>, form: &Rc<Form>, c: &ServerConfig, has_memory: bool, save: bool) {
        form.delay.set_visible(form.auto_start.is_active());
        let command = form.typed_command.borrow().clone();
        let (min_n, max_n) = (num(&form.min_mem), num(&form.max_mem));
        // Compared with what the command (possibly hand-edited) currently says.
        let mem_changed = (min_n, max_n) != memory_of(Some(&command));
        let mem_error = match (min_n, max_n) {
            _ if !has_memory || !mem_changed => None,
            (Some(lo), Some(_)) if lo < 128 => Some(t("Minimum must be at least 128 MB")),
            (Some(lo), Some(hi)) if hi < lo => Some(t("Maximum must be at least the minimum")),
            (Some(_), Some(_)) => None,
            _ => Some(t("Enter both values in MB")),
        };
        let port_text = form.port.text();
        let port_error = match port_text.trim().parse::<i64>() {
            _ if port_text.trim().is_empty() && c.server_port.is_none() => None,
            Err(_) => Some(t("Enter a number")),
            Ok(p) if !(1..=65535).contains(&p) => Some("1–65535"),
            Ok(_) => None,
        };
        form.mem_note.set_label(mem_error.unwrap_or(t("Sets -Xms and -Xmx in the start command. Restart the server to apply.")));
        if mem_error.is_some() { form.mem_note.add_css_class("error-text") } else { form.mem_note.remove_css_class("error-text") }
        if port_error.is_some() { form.port.add_css_class("error") } else { form.port.remove_css_class("error") }
        if let Some(e) = port_error {
            form.port.set_tooltip_text(Some(e));
        }
        let wrong = [(&form.delay, c.auto_start_delay), (&form.timeout, c.shutdown_timeout), (&form.logs_days, c.logs_delete_after)].map(|(e, was)| mark(e, was)).contains(&true);

        // The start command with the memory fields applied, shown in its field.
        let final_cmd = match (min_n, max_n) {
            (Some(lo), Some(hi)) if has_memory && mem_changed && mem_error.is_none() => with_memory(&command, lo, hi),
            _ => command.clone(),
        };
        if text_of(&form.command) != final_cmd {
            form.quiet.set(true);
            form.command.buffer().set_text(&final_cmd);
            form.quiet.set(false);
        }

        let mut m = Map::new();
        let name = form.name.text().trim().to_string();
        if name != c.name && !name.is_empty() {
            m.insert("server_name".into(), name.into());
        }
        if form.auto_start.is_active() != c.auto_start {
            m.insert("auto_start".into(), form.auto_start.is_active().into());
        }
        if let Some(d) = num(&form.delay).filter(|d| Some(*d) != c.auto_start_delay) {
            m.insert("auto_start_delay".into(), d.into());
        }
        if form.crash.is_active() != c.crash_detection {
            m.insert("crash_detection".into(), form.crash.is_active().into());
        }
        if final_cmd != c.execution_command.clone().unwrap_or_default() && !final_cmd.trim().is_empty() {
            m.insert("execution_command".into(), final_cmd.clone().into());
        }
        let stop = form.stop_cmd.text().to_string();
        if stop != c.stop_command.clone().unwrap_or_default() && !stop.trim().is_empty() {
            m.insert("stop_command".into(), stop.into());
        }
        if let Some(v) = num(&form.timeout).filter(|v| Some(*v) != c.shutdown_timeout) {
            m.insert("shutdown_timeout".into(), v.into());
        }
        if let Some(v) = num(&form.logs_days).filter(|v| Some(*v) != c.logs_delete_after) {
            m.insert("logs_delete_after".into(), v.into());
        }
        if let Some(v) = num(&form.port).filter(|v| Some(*v) != c.server_port && port_error.is_none()) {
            m.insert("server_port".into(), v.into());
        }
        let ip = form.ip.text().trim().to_string();
        if !ip.is_empty() && ip != c.server_ip.clone().unwrap_or_default() {
            m.insert("server_ip".into(), ip.into());
        }
        let url = form.update_url.text().trim().to_string();
        if url != c.update_url.clone().unwrap_or_default() {
            m.insert("executable_update_url".into(), url.into());
        }
        if c.show_status.is_some_and(|v| v != form.show_status.is_active()) {
            m.insert("show_status".into(), form.show_status.is_active().into());
        }
        if c.count_players.is_some_and(|v| v != form.count_players.is_active()) {
            m.insert("count_players".into(), form.count_players.is_active().into());
        }

        let saving = self.saving.get();
        let can_save = !m.is_empty() && mem_error.is_none() && port_error.is_none() && !wrong && !saving;
        form.save.set_sensitive(can_save);
        form.save_spin.set_visible(saving);
        form.save_label.set_label(&if m.is_empty() { t("No changes").to_string() } else { plural(m.len() as i64, "Save {n} change", "Save {n} changes", &[]) });
        if save && can_save {
            self.save(Value::Object(m), form.clone(), c.clone(), has_memory);
        }
    }

    fn save(self: &Rc<Self>, fields: Value, form: Rc<Form>, c: ServerConfig, has_memory: bool) {
        self.saving.set(true);
        self.indicator.set(true);
        self.recompute(&form, &c, has_memory, false);
        let me = self.clone();
        rt::spawn_local(async move {
            let (api, id) = (me.base.api.clone(), me.base.id.clone());
            let r = rt::run(async move {
                api.update_server(&id, fields).await?;
                Ok::<_, crate::api::CraftyError>(api.server_config(&id).await.ok())
            })
            .await;
            me.saving.set(false);
            match r {
                Ok(fresh) => {
                    me.base.win.toast(t("Server options saved"));
                    if fresh.is_some() {
                        me.config.replace(fresh);
                    }
                    me.render();
                }
                Err(e) => {
                    me.base.win.toast(&msg(e));
                    me.indicator.set(false);
                    me.recompute(&form, &c, has_memory, false);
                }
            }
        });
    }
}
