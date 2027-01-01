// SPDX-License-Identifier: GPL-3.0-only
//! The schedule editor and the backup settings editor (Editors.kt), as sheets.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;
use serde_json::{Map, Value};

use crate::api::models::{BackupConfig, Saved, ScheduledTask, TaskAction};
use crate::i18n::{f, t};
use crate::ui::ctrl::{ctrl_label, text_above};
use crate::ui::ctx::Ctx;
use crate::ui::files::{keep_alive, weak};
use crate::ui::manage::number_char;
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

/// Crafty's own "start_time", two digits for the hour: "03:00".
fn time_of(s: &str) -> String {
    format!("{:0>5}", s.trim())
}

/// One cron field as Crafty's planner takes it: digits and * , - / within [lo]..=[hi].
fn cron_part(s: &str, lo: u32, hi: u32) -> bool {
    s.split(',').all(|p| {
        let (range, step) = p.split_once('/').map_or((p, None), |(r, n)| (r, Some(n)));
        let num = |x: &str| x.parse::<u32>().ok().filter(|n| x.bytes().all(|c| c.is_ascii_digit()) && (lo..=hi).contains(n));
        let (from, to) = match range.split_once('-') {
            _ if range == "*" => (lo, hi),
            Some((a, b)) => match (num(a), num(b)) {
                (Some(a), Some(b)) if a <= b => (a, b),
                _ => return false,
            },
            None => match num(range) {
                Some(n) => (n, if step.is_some() { hi } else { n }),
                None => return false,
            },
        };
        step.is_none_or(|n| n.bytes().all(|c| c.is_ascii_digit()) && n.parse::<u32>().is_ok_and(|n| n > 0 && n <= to - from))
    })
}

/// What is wrong with five cron fields: Crafty throws a schedule away that it can't plan.
fn cron_error(s: &str) -> Option<&'static str> {
    let fields: Vec<&str> = s.split_whitespace().collect();
    if fields.len() != 5 || !fields.iter().zip([(0, 59), (0, 23), (1, 31), (1, 12)]).all(|(f, (lo, hi))| cron_part(f, lo, hi)) {
        Some(t("Cron needs 5 fields, e.g. 0 3 * * *"))
    } else if !cron_part(fields[4], 0, 6) {
        Some(t("Crafty counts weekdays from 0 (Monday) to 6 (Sunday)"))
    } else {
        None
    }
}

/// A text row in its own boxed list.
fn field(title: &str, text: &str, mono: bool) -> adw::EntryRow {
    let e = crate::ui::widgets::entry_row(title, text);
    if mono {
        e.add_css_class("mono");
    }
    e
}

fn time_field(at: &str, bind: &dyn Fn(&adw::EntryRow, fn(&mut TaskState, String))) -> adw::EntryRow {
    let e = field(t("Time (24-hour, server's clock)"), at, false);
    limit(&e, 5, |c| c.is_ascii_digit() || c == ':', true);
    bind(&e, |st, v| st.at = v);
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

#[derive(Clone, PartialEq)]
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

impl TaskState {
    /// What the page opens with.
    fn of(ex: Option<&ScheduledTask>, preset: Option<&(TaskAction, Option<String>)>) -> Self {
        let timing = match ex {
            Some(e) if e.cron_string.is_some() => Timing::Cron,
            Some(e) if e.interval_type.as_deref() == Some("days") && e.interval == Some(1) => Timing::Daily,
            Some(_) => Timing::Interval,
            None => Timing::Daily,
        };
        TaskState {
            name: ex.map(|e| e.name.clone()).unwrap_or_default(),
            action: ex.and_then(|e| e.kind()).or(preset.map(|p| p.0)).unwrap_or(TaskAction::Backup),
            action_id: ex.map(|e| e.action_id.clone()).unwrap_or_else(|| preset.and_then(|p| p.1.clone())),
            // For the others it is only what Crafty runs.
            command: ex.filter(|e| e.kind() == Some(TaskAction::Command)).and_then(|e| e.command.clone()).unwrap_or_default(),
            delay: ex.map(|e| e.delay).unwrap_or(0).to_string(),
            timing,
            every: ex.and_then(|e| e.interval).unwrap_or(1).to_string(),
            unit: ex.and_then(|e| e.interval_type.clone()).filter(|u| ["minutes", "hours", "days"].contains(&u.as_str())).unwrap_or_else(|| "hours".into()),
            // Only the days use it; for the others Crafty keeps a "00:00" nobody chose.
            at: ex.filter(|e| e.interval_type.as_deref() == Some("days")).map(|e| e.start_time.clone().unwrap_or_else(|| "00:00".into())).unwrap_or_else(|| "03:00".into()),
            cron: ex.and_then(|e| e.cron_string.clone()).unwrap_or_else(|| "0 3 * * *".into()),
        }
    }

    /// When it runs, as it opened.
    fn same_timing(&self, o: &TaskState) -> bool {
        (self.timing, &self.every, &self.unit, &self.at, &self.cron) == (o.timing, &o.every, &o.unit, &o.at, &o.cron)
    }

    /// Everything Crafty schedules from, also what this page doesn't show ([ScheduledTask::whole]).
    fn fields(&self, opened: &TaskState, existing: Option<&ScheduledTask>, enabled: bool, one_time: bool) -> Map<String, Value> {
        let s = self;
        let mut m = existing.cloned().unwrap_or_default().whole();
        let name = s.name.trim();
        m.insert("name".into(), (if name.is_empty() { s.action.label() } else { name }).into());
        m.insert("enabled".into(), enabled.into());
        m.insert("action".into(), s.action.api().into());
        // The backup config to run; other actions don't take one.
        if s.action == TaskAction::Backup {
            if let Some(id) = &s.action_id {
                m.insert("action_id".into(), id.clone().into());
            }
        }
        match s.action.runs() {
            Some(c) => m.insert("command".into(), c.into()),
            None if existing.is_some() && (s.action, &s.command) == (opened.action, &opened.command) => None,
            None => {
                let typed = s.command.trim();
                m.insert("command".into(), typed.strip_prefix('/').unwrap_or(typed).into())
            }
        };
        m.insert("one_time".into(), one_time.into());
        m.insert("delay".into(), s.delay.parse::<i64>().unwrap_or(0).into());
        match s.timing {
            _ if existing.is_some() && s.same_timing(opened) => {}
            Timing::Interval => {
                if s.unit == "days" {
                    m.insert("start_time".into(), time_of(&s.at).into());
                }
                m.insert("interval".into(), s.every.parse::<i64>().unwrap_or(1).into());
                m.insert("interval_type".into(), s.unit.clone().into());
                m.insert("cron_string".into(), "".into());
            }
            Timing::Daily => {
                m.insert("interval".into(), 1.into());
                m.insert("interval_type".into(), "days".into());
                m.insert("start_time".into(), time_of(&s.at).into());
                m.insert("cron_string".into(), "".into());
            }
            Timing::Cron => {
                m.insert("interval_type".into(), "".into());
                m.insert("cron_string".into(), s.cron.split_whitespace().collect::<Vec<_>>().join(" ").into());
            }
        }
        m
    }
}

struct TaskForm {
    ctx: Rc<Ctx>,
    /// The schedule as Crafty has it; None for a new one, and when it turned out to be gone.
    existing: RefCell<Option<ScheduledTask>>,
    /// The fields as they opened: what wasn't touched goes back as Crafty had it.
    opened: RefCell<TaskState>,
    /// What became of the last save, when that isn't what was asked; shown until the next one.
    outcome: RefCell<Option<String>>,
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
    let state = TaskState::of(ex, preset.as_ref());
    let unsupported = ex.map(|e| e.kind().is_none() || e.interval_type.as_deref() == Some("reaction")).unwrap_or(false);

    let lacks = ex.is_some_and(|e| e.lacks().is_some());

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
    limit(&delay, 5, number_char, true);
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

    let form = Rc::new(TaskForm { ctx: ctx.clone(), existing: RefCell::new(existing), opened: RefCell::new(state.clone()), outcome: RefCell::new(lacks.then(|| t("This schedule doesn't run: Crafty got no command with it. Saving repairs that.").into())), unsupported, s: RefCell::new(state), enabled, one_time, action_area, timing_area, error, save: save.clone(), delete: delete.clone() });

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
                if backups.len() > 1 || self.lost_profile() {
                    self.action_area.append(&label(t("Backup profile"), &[]));
                    let selected = backups.iter().find(|b| action_id == b.id || (action_id.is_none() && b.is_default)).map(|b| b.id.clone());
                    let items = backups.iter().map(|b| (b.id.clone(), b.name.clone())).collect();
                    let w = Rc::downgrade(self);
                    self.action_area.append(&chips(items, selected, move |id| {
                        if let Some(s) = w.upgrade() {
                            s.s.borrow_mut().action_id = id;
                            s.validate();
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
                let every = gtk::Entry::builder().text(s.every.as_str()).max_length(6).width_chars(6).input_purpose(gtk::InputPurpose::Digits).build();
                let w = Rc::downgrade(self);
                every.connect_changed(move |e| {
                    let text = e.text();
                    let fixed: String = text.chars().filter(|c| number_char(*c)).collect();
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
                        s.render_timing();
                    }
                }));
                if s.unit == "days" {
                    self.timing_area.append(&boxed(&[time_field(&s.at, &bind).upcast_ref()]));
                }
            }
            Timing::Daily => {
                self.timing_area.append(&boxed(&[time_field(&s.at, &bind).upcast_ref()]));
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

    /// The chosen backup profile isn't one of the server's any more.
    fn lost_profile(&self) -> bool {
        let s = self.s.borrow();
        let task = ScheduledTask { action: s.action.api().into(), action_id: s.action_id.clone(), ..Default::default() };
        task.lost_profile(self.ctx.backups.borrow().data.as_deref().unwrap_or_default())
    }

    fn error(&self) -> Option<&'static str> {
        let lost = self.lost_profile();
        let s = self.s.borrow();
        if self.unsupported {
            Some(t("This task type can only be edited in the web panel."))
        } else if s.action == TaskAction::Command && s.command.trim().is_empty() {
            Some(t("Enter the command to run"))
        } else if lost {
            Some(t("The backup profile of this schedule is gone. Choose another one."))
        } else if s.timing == Timing::Interval && s.every.parse::<i64>().unwrap_or(0) < 1 {
            Some(t("Repeat interval must be at least 1"))
        } else if s.timing == Timing::Interval && s.unit == "days" && s.every.parse::<i64>().unwrap_or(0) > 30 {
            Some(t("Crafty can repeat at most every 30 days"))
        } else if (s.timing == Timing::Daily || s.timing == Timing::Interval && s.unit == "days") && !time_ok(s.at.trim()) {
            Some(t("Use 24-hour time, e.g. 03:00"))
        } else if let Some(e) = cron_error(&s.cron).filter(|_| s.timing == Timing::Cron && !(self.existing.borrow().is_some() && s.same_timing(&self.opened.borrow()))) {
            Some(e)
        } else if s.delay.parse::<i64>().unwrap_or(-1) < 0 {
            Some(t("Delay must be 0 or more seconds"))
        } else {
            None
        }
    }

    fn validate(&self) {
        let e = self.error();
        let said = self.outcome.borrow().clone();
        self.error.set_label(e.or(said.as_deref()).unwrap_or(""));
        self.error.set_visible(e.is_some() || said.is_some());
        let busy = self.ctx.saving.get();
        self.save.set_sensitive(e.is_none() && !busy);
        if let Some(d) = &self.delete {
            d.set_sensitive(!busy);
            d.set_visible(self.existing.borrow().is_some());
        }
    }

    fn build(&self) -> Map<String, Value> {
        self.s.borrow().fields(&self.opened.borrow(), self.existing.borrow().as_ref(), self.enabled.is_active(), self.one_time.is_active())
    }

    fn save(self: &Rc<Self>, d: glib::WeakRef<adw::Dialog>) {
        if self.error().is_some() {
            return;
        }
        let fields = self.build();
        let id = self.existing.borrow().as_ref().map(|x| x.id.clone());
        self.outcome.take();
        let w = Rc::downgrade(self);
        self.ctx.save_task(id, fields, move |saved| {
            let Some(me) = w.upgrade() else { return };
            let said = match saved {
                Saved::Yes | Saved::Unchecked => {
                    if let Some(d) = d.upgrade() {
                        d.close();
                    }
                    return;
                }
                // The page keeps what was entered; the next Save makes the schedule anew.
                Saved::Gone => {
                    me.existing.take();
                    t("Crafty couldn't plan this schedule and deleted it. Nothing will run. Check when it should run; \"Save\" makes it anew.")
                }
                Saved::NotThere => {
                    me.existing.take();
                    t("This schedule isn't in Crafty any more. \"Save\" makes it anew.")
                }
                Saved::Differs => t("Crafty kept this schedule differently from what was sent. Check it."),
                // The next Save goes to this one, not to a second.
                Saved::TooLong(made) => {
                    if let Some(x) = made {
                        me.opened.replace(TaskState::of(Some(&x), None));
                        me.existing.replace(Some(*x));
                    }
                    t(crate::ui::ctx::TOO_LONG)
                }
            };
            me.outcome.replace(Some(said.into()));
            me.validate();
        });
        self.validate();
        let g = weak(self, |s| s.validate());
        after_saving(&self.ctx, g);
    }

    fn confirm_delete(self: &Rc<Self>, d: glib::WeakRef<adw::Dialog>) {
        let Some(task) = self.existing.borrow().clone() else { return };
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
    limit(&keep, 4, number_char, true);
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
            } else if keep.text().parse::<u32>().is_err() {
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
    use super::{cron_error, time_ok};

    #[test]
    fn times_and_cron() {
        for ok in ["0:00", "03:00", "23:59"] {
            assert!(time_ok(ok), "{ok}");
        }
        for bad in ["", "24:00", "3", "3:5", "03:60", "+3:00", "003:00", "03:00:00"] {
            assert!(!time_ok(bad), "{bad}");
        }
        for ok in ["* * * * *", "*/5 0-6 1,15 * 0", " 0  4 * * 1 "] {
            assert!(cron_error(ok).is_none(), "{ok}");
        }
        for bad in ["", "* * * *", "* * * * * *", "@daily x x x x", "0 4 * * MON;rm"] {
            assert!(cron_error(bad).is_some(), "{bad}");
        }
    }
}

#[cfg(test)]
mod schedule_tests {
    use super::*;

    fn task(json: &str) -> ScheduledTask {
        ScheduledTask::from(serde_json::from_str::<Value>(json).unwrap().as_object().unwrap()).unwrap()
    }

    fn all() -> Vec<ScheduledTask> {
        let row = |rest: &str| task(&format!(r#"{{"schedule_id":7,"name":"Night","enabled":true,"one_time":false,"delay":0,"parent":null,{rest}}}"#));
        vec![
            row(r#""action":"backup","command":"backup_server","action_id":"b1","interval":3,"interval_type":"days","start_time":"04:00","cron_string":"""#),
            row(r#""action":"backup","command":"backup_server","interval":1,"interval_type":"days","start_time":"4:05","cron_string":"""#),
            row(r#""action":"restart","command":"restart_server","interval":90,"interval_type":"minutes","start_time":"02:30","cron_string":"""#),
            row(r#""action":"command","command":"/say hi ","interval":6,"interval_type":"hours","start_time":"00:00","cron_string":"""#),
            row(r#""action":"stop","command":"stop_server","interval":1,"interval_type":"","start_time":"00:00","cron_string":"0 3 * * mon-fri""#),
        ]
    }

    #[test]
    fn saved_untouched_it_stays_what_it_was() {
        for e in all() {
            let s = TaskState::of(Some(&e), None);
            assert_eq!(s.fields(&s, Some(&e), e.enabled, e.one_time), e.whole(), "{e:?}");
        }
        // Every third day is not "every day".
        assert!(TaskState::of(Some(&all()[0]), None).timing == Timing::Interval);
        assert!(TaskState::of(Some(&all()[1]), None).timing == Timing::Daily);
    }

    #[test]
    fn everything_crafty_schedules_from_is_sent() {
        let keys = ["action", "command", "cron_string", "delay", "enabled", "interval", "interval_type", "name", "one_time", "parent", "start_time"];
        for e in all().iter().map(Some).chain([None]) {
            let opened = TaskState::of(e, None);
            for timing in [Timing::Interval, Timing::Daily, Timing::Cron] {
                for unit in ["minutes", "hours", "days"] {
                    let now = TaskState { timing, unit: unit.into(), name: "Other".into(), ..opened.clone() };
                    let m = now.fields(&opened, e, true, false);
                    for k in keys {
                        assert!(m.contains_key(k), "{k}");
                    }
                    assert!(m["start_time"].as_str().is_some_and(time_ok) && m["interval"].as_i64().is_some_and(|n| n > 0));
                    assert_eq!(m["cron_string"] == "", timing != Timing::Cron);
                }
            }
        }
    }

    #[test]
    fn a_server_action_is_sent_as_what_crafty_runs() {
        let opened = TaskState::of(None, None);
        for (a, c) in [(TaskAction::Backup, "backup_server"), (TaskAction::Restart, "restart_server"), (TaskAction::Start, "start_server"), (TaskAction::Stop, "stop_server")] {
            assert_eq!(TaskState { action: a, ..opened.clone() }.fields(&opened, None, true, false)["command"], c);
        }
        let say = TaskState { action: TaskAction::Command, command: " /say hi".into(), ..opened.clone() };
        assert_eq!(say.fields(&opened, None, true, false)["command"], "say hi");
        // One made by CraftyCtrl up to 1.0.39.
        let old = task(r#"{"schedule_id":7,"name":"N","enabled":true,"action":"backup","command":"","interval":1,"interval_type":"days","start_time":"03:00"}"#);
        assert_eq!(old.lacks(), Some("backup_server"));
        assert!(all().iter().all(|e| e.lacks().is_none()));
    }

    #[test]
    fn only_a_cron_line_crafty_can_plan() {
        for ok in ["0 3 * * *", "*/15 0-6/2 1,15 * 0-4", "5/10 23 31 12 6"] {
            assert!(cron_error(ok).is_none(), "{ok}");
        }
        let days = cron_error("0 3 * * 7");
        assert!(days.is_some() && days == cron_error("0 3 * * 5-7") && days != cron_error("0 3 * *"));
        for bad in ["", "0 3 * *", "60 3 * * *", "0 24 * * *", "0 3 0 * *", "*/60 * * * *", "0 5-3 * * *", "0 3 * */0 *", "+1 3 * * *", "0 3 , * *"] {
            assert!(cron_error(bad).is_some(), "{bad}");
        }
    }

    #[test]
    fn a_reaction_keeps_its_parent() {
        let e = task(r#"{"schedule_id":8,"name":"After","enabled":true,"action":"start","command":"start_server","interval":1,"interval_type":"reaction","start_time":"00:00","parent":7}"#);
        assert_eq!(e.whole()["parent"], 7);
    }
}
