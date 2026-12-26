// SPDX-License-Identifier: GPL-3.0-only
//! The schedule editor and the backup settings editor (Editors.kt), as sheets.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;
use serde_json::{Map, Value};

use crate::api::models::{BackupConfig, ScheduledTask, TaskAction};
use crate::i18n::{f, t};
use crate::ui::ctrl::{ctrl_label, text_above};
use crate::ui::ctx::Ctx;
use crate::ui::files::{keep_alive, weak};
use crate::ui::widgets::{chips, clear, hbox, label, sheet, vbox};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Timing {
    Interval,
    Daily,
    Cron,
}

impl Timing {
    fn label(&self) -> String {
        match self {
            Timing::Interval => t("Repeat"),
            Timing::Daily => t("Daily at"),
            Timing::Cron => t("Cron"),
        }
        .to_string()
    }
}

fn unit_label(u: &str) -> String {
    match u {
        "minutes" => t("minutes"),
        "hours" => t("hours"),
        "days" => t("days"),
        _ => u,
    }
    .to_string()
}

/// "03:00": [01]?\d or 2[0-3], a colon, then two digits up to 59.
fn time_ok(s: &str) -> bool {
    let Some((h, m)) = s.split_once(':') else { return false };
    let digits = |x: &str| !x.is_empty() && x.chars().all(|c| c.is_ascii_digit());
    digits(h) && h.len() <= 2 && h.parse::<u32>().map(|v| v <= 23).unwrap_or(false) && digits(m) && m.len() == 2 && m.parse::<u32>().map(|v| v <= 59).unwrap_or(false)
}

/// Five space-separated cron fields of digits and * , - /
fn cron_ok(s: &str) -> bool {
    let fields: Vec<&str> = s.split_whitespace().collect();
    fields.len() == 5 && fields.iter().all(|x| x.chars().all(|c| c.is_ascii_digit() || "*,/-".contains(c)))
}

/// A text row in its own boxed list.
fn field(title: &str, text: &str, mono: bool) -> adw::EntryRow {
    let e = adw::EntryRow::builder().title(title).text(text).build();
    if mono {
        e.add_css_class("mono");
    }
    e
}

/// Keeps only [allow]ed characters, at most [max] of them; digits bring up the number keyboard.
fn limit(e: &adw::EntryRow, max: usize, allow: fn(char) -> bool, digits: bool) {
    if digits {
        e.set_input_purpose(gtk::InputPurpose::Digits);
    }
    e.connect_changed(move |e| {
        let text = e.text();
        let fixed: String = text.chars().filter(|c| allow(*c)).take(max).collect();
        if fixed != text.as_str() {
            e.set_text(&fixed);
        }
    });
}

fn boxed(rows: &[&gtk::Widget]) -> gtk::ListBox {
    let l = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
    for r in rows {
        l.append(*r);
    }
    l
}

fn switch(title: &str, on: bool) -> adw::SwitchRow {
    adw::SwitchRow::builder().title(title).active(on).build()
}

fn content_box() -> gtk::Box {
    let c = vbox(14);
    c.set_margin_start(20);
    c.set_margin_end(20);
    c.set_margin_top(8);
    c.set_margin_bottom(16);
    c
}

/// Cancel and Save at the bottom of a sheet, with an optional Delete on the left. Large text: below each other, Save first.
fn buttons(c: &gtk::Box, delete: bool) -> (gtk::Button, gtk::Button, Option<gtk::Button>) {
    let row = hbox(10);
    let del = delete.then(|| {
        let b = gtk::Button::with_label(t("Delete"));
        b.add_css_class("error-text");
        row.append(&b);
        b
    });
    let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    row.append(&spacer);
    let cancel = gtk::Button::builder().label(t("Cancel")).css_classes(["flat"]).build();
    let save = gtk::Button::builder().label(t("Save")).css_classes(["suggested-action"]).build();
    if text_above(125) {
        row.set_orientation(gtk::Orientation::Vertical);
        row.remove(&spacer);
        row.prepend(&cancel);
        row.prepend(&save);
    } else {
        row.append(&cancel);
        row.append(&save);
    }
    c.append(&row);
    (cancel, save, del)
}

/// Runs [then] once the server page has finished saving (ctx.saving is back to false).
fn after_saving(ctx: &Rc<Ctx>, then: impl Fn() + 'static) {
    let w = Rc::downgrade(ctx);
    glib::timeout_add_local(std::time::Duration::from_millis(150), move || match w.upgrade() {
        Some(c) if c.saving.get() => glib::ControlFlow::Continue,
        _ => {
            then();
            glib::ControlFlow::Break
        }
    });
}

fn close_of(d: &adw::Dialog) -> impl Fn() + 'static {
    let w = d.downgrade();
    move || {
        if let Some(d) = w.upgrade() {
            d.close();
        }
    }
}

// ---------------------------------------------------------------- schedules

struct TaskState {
    name: String,
    action: TaskAction,
    action_id: Option<String>,
    command: String,
    delay: String,
    timing: Timing,
    every: String,
    unit: String,
    at: String,
    cron: String,
}

struct TaskForm {
    ctx: Rc<Ctx>,
    existing: Option<ScheduledTask>,
    unsupported: bool,
    s: RefCell<TaskState>,
    enabled: adw::SwitchRow,
    one_time: adw::SwitchRow,
    action_area: gtk::Box,
    timing_area: gtk::Box,
    error: gtk::Label,
    save: gtk::Button,
    delete: Option<gtk::Button>,
}

/// Opens the schedule editor for [existing], or a new schedule (optionally preset to an action and backup profile id).
pub fn task_editor(ctx: &Rc<Ctx>, existing: Option<ScheduledTask>, preset: Option<(TaskAction, Option<String>)>) {
    let ex = existing.as_ref();
    let timing = match ex {
        Some(e) if e.cron_string.is_some() => Timing::Cron,
        Some(e) if e.interval_type.as_deref() == Some("days") && e.start_time.is_some() => Timing::Daily,
        Some(_) => Timing::Interval,
        None => Timing::Daily,
    };
    let state = TaskState {
        name: ex.map(|e| e.name.clone()).unwrap_or_default(),
        action: ex.and_then(|e| e.kind()).or(preset.as_ref().map(|p| p.0)).unwrap_or(TaskAction::Backup),
        action_id: ex.map(|e| e.action_id.clone()).unwrap_or_else(|| preset.as_ref().and_then(|p| p.1.clone())),
        command: ex.and_then(|e| e.command.clone()).unwrap_or_default(),
        delay: ex.map(|e| e.delay).unwrap_or(0).to_string(),
        timing,
        every: ex.and_then(|e| e.interval).unwrap_or(1).to_string(),
        unit: ex.and_then(|e| e.interval_type.clone()).filter(|u| ["minutes", "hours", "days"].contains(&u.as_str())).unwrap_or_else(|| "hours".into()),
        at: ex.and_then(|e| e.start_time.clone()).unwrap_or_else(|| "03:00".into()),
        cron: ex.and_then(|e| e.cron_string.clone()).unwrap_or_else(|| "0 3 * * *".into()),
    };
    let unsupported = ex.map(|e| e.kind().is_none() || e.interval_type.as_deref() == Some("reaction")).unwrap_or(false);

    let c = content_box();
    let name = field(t("Name"), &state.name, false);
    limit(&name, 64, |_| true, false);
    c.append(&boxed(&[name.upcast_ref()]));

    c.append(&ctrl_label(t("Action")));
    let action_slot = vbox(0);
    action_slot.set_sensitive(preset.is_none());
    c.append(&action_slot);
    let action_area = vbox(10);
    c.append(&action_area);

    c.append(&ctrl_label(t("When")));
    let timing_slot = vbox(0);
    c.append(&timing_slot);
    let timing_area = vbox(8);
    c.append(&timing_area);

    let delay = field(t("Delay before running (seconds)"), &state.delay, false);
    limit(&delay, 5, |c| c.is_ascii_digit(), true);
    c.append(&boxed(&[delay.upcast_ref()]));
    let enabled = switch(t("Enabled"), ex.map(|e| e.enabled).unwrap_or(true));
    let one_time = switch(t("Run once, then delete"), ex.map(|e| e.one_time).unwrap_or(false));
    c.append(&boxed(&[enabled.upcast_ref(), one_time.upcast_ref()]));
    let error = label("", &["error-text", "caption"]);
    c.append(&error);
    let (cancel, save, delete) = buttons(&c, existing.is_some());

    let title = if existing.is_none() { t("New schedule") } else { t("Edit schedule") };
    let d = sheet(ctx.win.widget(), title, &c);
    let close = close_of(&d);
    cancel.connect_clicked(move |_| close());

    let form = Rc::new(TaskForm { ctx: ctx.clone(), existing, unsupported, s: RefCell::new(state), enabled, one_time, action_area, timing_area, error, save: save.clone(), delete: delete.clone() });

    let (action, timing) = (form.s.borrow().action, form.s.borrow().timing);
    let w = Rc::downgrade(&form);
    action_slot.append(&chips(TaskAction::ALL.iter().map(|a| (*a, a.label().to_string())).collect(), Some(action), move |a| {
        if let Some(s) = w.upgrade() {
            s.s.borrow_mut().action = a;
            s.render_action();
        }
    }));
    let w = Rc::downgrade(&form);
    timing_slot.append(&chips([Timing::Interval, Timing::Daily, Timing::Cron].into_iter().map(|x| (x, x.label())).collect(), Some(timing), move |x| {
        if let Some(s) = w.upgrade() {
            s.s.borrow_mut().timing = x;
            s.render_timing();
        }
    }));
    let w = Rc::downgrade(&form);
    name.connect_changed(move |e| {
        if let Some(s) = w.upgrade() {
            s.s.borrow_mut().name = e.text().to_string();
        }
    });
    let w = Rc::downgrade(&form);
    delay.connect_changed(move |e| {
        if let Some(s) = w.upgrade() {
            s.s.borrow_mut().delay = e.text().to_string();
            s.validate();
        }
    });
    let dw = d.downgrade();
    let g = weak(&form, move |s| s.save(dw.clone()));
    save.connect_clicked(move |_| g());
    if let Some(del) = &delete {
        let dw = d.downgrade();
        let g = weak(&form, move |s| s.confirm_delete(dw.clone()));
        del.connect_clicked(move |_| g());
    }
    form.render_action();
    form.render_timing();
    keep_alive(&c, form);
}

impl TaskForm {
    fn render_action(self: &Rc<Self>) {
        clear(&self.action_area);
        let (action, command, action_id) = {
            let s = self.s.borrow();
            (s.action, s.command.clone(), s.action_id.clone())
        };
        match action {
            TaskAction::Command => {
                let e = field(t("Command, without /"), &command, true);
                let w = Rc::downgrade(self);
                e.connect_changed(move |e| {
                    if let Some(s) = w.upgrade() {
                        s.s.borrow_mut().command = e.text().replace('\n', " ");
                        s.validate();
                    }
                });
                self.action_area.append(&boxed(&[e.upcast_ref()]));
            }
            TaskAction::Backup => {
                let backups = self.ctx.backups.borrow().data.clone().unwrap_or_default();
                if backups.len() > 1 {
                    self.action_area.append(&label(t("Backup profile"), &[]));
                    let selected = backups.iter().find(|b| action_id == b.id || (action_id.is_none() && b.is_default)).map(|b| b.id.clone());
                    let items = backups.iter().map(|b| (b.id.clone(), b.name.clone())).collect();
                    let w = Rc::downgrade(self);
                    self.action_area.append(&chips(items, selected, move |id| {
                        if let Some(s) = w.upgrade() {
                            s.s.borrow_mut().action_id = id;
                        }
                    }));
                }
            }
            _ => {}
        }
        self.action_area.set_visible(self.action_area.first_child().is_some());
        self.validate();
    }

    fn render_timing(self: &Rc<Self>) {
        clear(&self.timing_area);
        let s = self.s.borrow();
        // [set] stores a field's text in the state.
        let bind = |e: &adw::EntryRow, set: fn(&mut TaskState, String)| {
            let w = Rc::downgrade(self);
            e.connect_changed(move |e| {
                if let Some(s) = w.upgrade() {
                    set(&mut s.s.borrow_mut(), e.text().to_string());
                    s.validate();
                }
            });
        };
        match s.timing {
            Timing::Interval => {
                let row = hbox(10);
                row.append(&label(t("Every"), &[]));
                let every = gtk::Entry::builder().text(s.every.as_str()).max_length(4).width_chars(5).input_purpose(gtk::InputPurpose::Digits).build();
                let w = Rc::downgrade(self);
                every.connect_changed(move |e| {
                    let text = e.text();
                    let fixed: String = text.chars().filter(|c| c.is_ascii_digit()).collect();
                    if fixed != text.as_str() {
                        e.set_text(&fixed);
                        return;
                    }
                    if let Some(s) = w.upgrade() {
                        s.s.borrow_mut().every = fixed;
                        s.validate();
                    }
                });
                row.append(&every);
                self.timing_area.append(&row);
                let units = ["minutes", "hours", "days"].iter().map(|u| (u.to_string(), unit_label(u))).collect();
                let w = Rc::downgrade(self);
                self.timing_area.append(&chips(units, Some(s.unit.clone()), move |u| {
                    if let Some(s) = w.upgrade() {
                        s.s.borrow_mut().unit = u;
                    }
                }));
            }
            Timing::Daily => {
                let e = field(t("Time (24-hour, server's clock)"), &s.at, false);
                limit(&e, 5, |c| c.is_ascii_digit() || c == ':', true);
                bind(&e, |st, v| st.at = v);
                self.timing_area.append(&boxed(&[e.upcast_ref()]));
            }
            Timing::Cron => {
                let e = field(t("Cron (min hour day month weekday)"), &s.cron, true);
                limit(&e, 64, |_| true, false);
                bind(&e, |st, v| st.cron = v);
                self.timing_area.append(&boxed(&[e.upcast_ref()]));
                self.timing_area.append(&label(t("Example: 0 3 * * * runs at 03:00 every day"), &["dim-label", "caption"]));
            }
        }
        drop(s);
        self.validate();
    }

    fn error(&self) -> Option<&'static str> {
        let s = self.s.borrow();
        if self.unsupported {
            Some(t("This task type can only be edited in the web panel."))
        } else if s.action == TaskAction::Command && s.command.trim().is_empty() {
            Some(t("Enter the command to run"))
        } else if s.timing == Timing::Interval && s.every.parse::<i64>().unwrap_or(0) < 1 {
            Some(t("Repeat interval must be at least 1"))
        } else if s.timing == Timing::Daily && !time_ok(s.at.trim()) {
            Some(t("Use 24-hour time, e.g. 03:00"))
        } else if s.timing == Timing::Cron && !cron_ok(&s.cron) {
            Some(t("Cron needs 5 fields, e.g. 0 3 * * *"))
        } else if s.delay.parse::<i64>().unwrap_or(-1) < 0 {
            Some(t("Delay must be 0 or more seconds"))
        } else {
            None
        }
    }

    fn validate(&self) {
        let e = self.error();
        self.error.set_label(e.unwrap_or(""));
        self.error.set_visible(e.is_some());
        let busy = self.ctx.saving.get();
        self.save.set_sensitive(e.is_none() && !busy);
        if let Some(d) = &self.delete {
            d.set_sensitive(!busy);
        }
    }

    fn build(&self) -> Value {
        let s = self.s.borrow();
        let mut m = Map::new();
        let name = s.name.trim();
        m.insert("name".into(), (if name.is_empty() { s.action.label() } else { name }).into());
        m.insert("enabled".into(), self.enabled.is_active().into());
        m.insert("action".into(), s.action.api().into());
        // The backup config to run; other actions don't take one.
        if s.action == TaskAction::Backup {
            if let Some(id) = &s.action_id {
                m.insert("action_id".into(), id.clone().into());
            }
        }
        let command = if s.action == TaskAction::Command { s.command.trim().strip_prefix('/').unwrap_or(s.command.trim()).to_string() } else { String::new() };
        m.insert("command".into(), command.into());
        m.insert("one_time".into(), self.one_time.is_active().into());
        m.insert("delay".into(), s.delay.parse::<i64>().unwrap_or(0).into());
        match s.timing {
            Timing::Interval => {
                m.insert("interval".into(), s.every.parse::<i64>().unwrap_or(1).into());
                m.insert("interval_type".into(), s.unit.clone().into());
                m.insert("cron_string".into(), "".into());
            }
            Timing::Daily => {
                m.insert("interval".into(), 1.into());
                m.insert("interval_type".into(), "days".into());
                m.insert("start_time".into(), format!("{:0>5}", s.at.trim()).into());
                m.insert("cron_string".into(), "".into());
            }
            Timing::Cron => {
                m.insert("interval_type".into(), "".into());
                m.insert("cron_string".into(), s.cron.split_whitespace().collect::<Vec<_>>().join(" ").into());
            }
        }
        Value::Object(m)
    }

    fn save(self: &Rc<Self>, d: glib::WeakRef<adw::Dialog>) {
        if self.error().is_some() {
            return;
        }
        let fields = self.build();
        self.ctx.save_task(self.existing.clone(), fields, move || {
            if let Some(d) = d.upgrade() {
                d.close();
            }
        });
        self.validate();
        let g = weak(self, |s| s.validate());
        after_saving(&self.ctx, g);
    }

    fn confirm_delete(self: &Rc<Self>, d: glib::WeakRef<adw::Dialog>) {
        let Some(task) = self.existing.clone() else { return };
        let me = self.clone();
        crate::ui::widgets::confirm(self.ctx.win.widget(), t("Delete this schedule?"), &f("\"{name}\" will stop running. This can't be undone.", &[("name", &task.name)]), t("Delete"), true, move || {
            let d = d.clone();
            me.ctx.delete_task(task.clone(), move || {
                if let Some(d) = d.upgrade() {
                    d.close();
                }
            });
            me.validate();
            let g = weak(&me, |s| s.validate());
            after_saving(&me.ctx, g);
        });
    }
}

// ---------------------------------------------------------------- backup settings

/// Opens the settings of a backup profile (location and exclusions stay in the web panel).
pub fn backup_editor(ctx: &Rc<Ctx>, config: BackupConfig) {
    let c = content_box();
    let name = field(t("Name"), &config.name, false);
    limit(&name, 64, |_| true, false);
    let keep = field(t("Backups to keep"), &config.max_backups.map(|x| x.to_string()).unwrap_or_else(|| "0".into()), false);
    limit(&keep, 4, |c| c.is_ascii_digit(), true);
    c.append(&boxed(&[name.upcast_ref(), keep.upcast_ref()]));
    c.append(&label(t("Older backups are deleted beyond this. 0 keeps them all."), &["dim-label", "caption"]));
    let compress = switch(t("Compress backups"), config.compress);
    let shutdown = switch(t("Stop the server while backing up"), config.shutdown);
    c.append(&boxed(&[compress.upcast_ref(), shutdown.upcast_ref()]));
    let before = field(t("Console command before backup"), &config.before, true);
    let after = field(t("Console command after backup"), &config.after, true);
    c.append(&boxed(&[before.upcast_ref(), after.upcast_ref()]));
    c.append(&label(t("Backup location and excluded folders can be changed in the Crafty web panel."), &["dim-label", "caption"]));
    let error = label("", &["error-text", "caption"]);
    c.append(&error);
    let (cancel, save, _) = buttons(&c, false);
    let d = sheet(ctx.win.widget(), t("Backup settings"), &c);
    let close = close_of(&d);
    cancel.connect_clicked(move |_| close());

    let problem = {
        let (name, keep) = (name.downgrade(), keep.downgrade());
        move || -> Option<&'static str> {
            let (Some(name), Some(keep)) = (name.upgrade(), keep.upgrade()) else { return None };
            if name.text().trim().chars().count() < 3 {
                Some(t("Name needs at least 3 characters"))
            } else if keep.text().parse::<i64>().is_err() {
                Some(t("Enter how many backups to keep (0 = keep all)"))
            } else {
                None
            }
        }
    };
    let validate: Rc<dyn Fn()> = {
        let (problem, error, save, ctx) = (problem.clone(), error.downgrade(), save.downgrade(), Rc::downgrade(ctx));
        Rc::new(move || {
            let (Some(error), Some(save), Some(ctx)) = (error.upgrade(), save.upgrade(), ctx.upgrade()) else { return };
            let e = problem();
            error.set_label(e.unwrap_or(""));
            error.set_visible(e.is_some());
            save.set_sensitive(e.is_none() && !ctx.saving.get());
        })
    };
    validate();
    for e in [&name, &keep] {
        let v = validate.clone();
        e.connect_changed(move |_| v());
    }
    let (ctx2, dw) = (ctx.clone(), d.downgrade());
    save.connect_clicked(move |_| {
        if problem().is_some() {
            return;
        }
        let one = |e: &adw::EntryRow| {
            let s = e.text().trim().to_string();
            s.strip_prefix('/').map(str::to_string).unwrap_or(s)
        };
        let mut m = Map::new();
        m.insert("backup_name".into(), name.text().trim().into());
        m.insert("max_backups".into(), keep.text().parse::<i64>().unwrap_or(0).into());
        m.insert("compress".into(), compress.is_active().into());
        m.insert("shutdown".into(), shutdown.is_active().into());
        m.insert("before".into(), one(&before).into());
        m.insert("after".into(), one(&after).into());
        let dw = dw.clone();
        ctx2.save_backup(config.clone(), Value::Object(m), move || {
            if let Some(d) = dw.upgrade() {
                d.close();
            }
        });
        validate();
        let v = validate.clone();
        after_saving(&ctx2, move || v());
    });
}

#[cfg(test)]
mod tests {
    use super::{cron_ok, time_ok};

    #[test]
    fn times_and_cron() {
        for ok in ["0:00", "03:00", "23:59"] {
            assert!(time_ok(ok), "{ok}");
        }
        for bad in ["", "24:00", "3", "3:5", "03:60", "+3:00", "003:00", "03:00:00"] {
            assert!(!time_ok(bad), "{bad}");
        }
        for ok in ["* * * * *", "*/5 0-6 1,15 * 0", " 0  4 * * 1 "] {
            assert!(cron_ok(ok), "{ok}");
        }
        for bad in ["", "* * * *", "* * * * * *", "@daily x x x x", "0 4 * * MON;rm"] {
            assert!(!cron_ok(bad), "{bad}");
        }
    }
}
