// SPDX-License-Identifier: GPL-3.0-only
//! Plugins & mods (AddonsScreen) and the log files (LogsScreen, LogViewer).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;

use super::{boxed, keep_while_shown, msg, note, retry, Base, Busy};
use crate::api::models::*;
use crate::api::CraftyError;
use crate::i18n::{f, t};
use crate::rt;
use crate::ui::ctrl::*;
use crate::ui::widgets::*;

// ================================================================ plugins & mods

/// A plugin or mod jar; disabled ones are renamed to end in ".disabled" so the server skips them.
#[derive(Clone)]
struct Addon {
    file_name: String,
    folder: String,
    path: String,
}

impl Addon {
    fn enabled(&self) -> bool {
        !self.file_name.to_lowercase().ends_with(".disabled")
    }
    fn name(&self) -> String {
        let n = self.file_name.strip_suffix(".disabled").unwrap_or(&self.file_name);
        n.strip_suffix(".jar").unwrap_or(n).to_string()
    }
}

struct Addons {
    base: Rc<Base>,
    /// Folder name ("plugins" / "mods") to its jars; only folders that exist are listed.
    folders: RefCell<Vec<(String, Vec<Addon>)>>,
    loading: Cell<bool>,
    error: RefCell<Option<String>>,
    busy: RefCell<Option<String>>,
    upload: Cell<Option<f64>>,
    body: gtk::Box,
    indicator: Busy,
}

pub(super) fn addons_page(base: Rc<Base>) -> adw::NavigationPage {
    let body = column();
    let (page, hb) = sub_page(t("Plugins & mods"), None, &scrolled(&body));
    let win = base.win.clone();
    let me = Rc::new_cyclic(|w: &std::rc::Weak<Addons>| {
        let w = w.clone();
        let indicator = Busy::new(&hb, move || {
            if let Some(me) = w.upgrade() {
                me.load();
            }
        });
        Addons { base, folders: RefCell::new(vec![]), loading: Cell::new(true), error: RefCell::new(None), busy: RefCell::new(None), upload: Cell::new(None), body, indicator }
    });
    me.load();
    keep_while_shown(&win, &page, me);
    page
}

impl Addons {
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
                    let found = rt::run(async move {
                        let mut found = vec![];
                        for name in ["plugins", "mods"] {
                            let dir = join(&folder, name);
                            let Ok(FileResult::Folder(entries)) = api.browse(&id, &dir).await else { continue };
                            let mut list: Vec<Addon> = entries
                                .into_iter()
                                .filter(|e| {
                                    let l = e.name.to_lowercase();
                                    !e.is_dir && (l.ends_with(".jar") || l.ends_with(".jar.disabled"))
                                })
                                .map(|e| Addon { file_name: e.name, folder: dir.clone(), path: e.path })
                                .collect();
                            list.sort_by_key(|a| a.name().to_lowercase());
                            found.push((name.to_string(), list));
                        }
                        found
                    })
                    .await;
                    me.folders.replace(found);
                }
            }
            me.loading.set(false);
            me.render();
        });
    }

    fn render(self: &Rc<Self>) {
        clear(&self.body);
        self.indicator.set(self.busy.borrow().is_some() || self.upload.get().is_some());
        let w = Rc::downgrade(self);
        if self.loading.get() {
            self.body.append(&spinner());
        }
        if let Some(e) = self.error.borrow().clone() {
            self.body.append(&error_banner(&e, retry(&w, |me| me.load())));
        }
        if let Some(p) = self.upload.get() {
            let b = vbox(6);
            b.append(&label(&f("Uploading… {percent}%", &[("percent", &((p * 100.0) as i32))]), &["caption"]));
            b.append(&progress(p, true));
            self.body.append(&b);
        }
        self.body.append(&note(t("Turning one off renames its .jar to .jar.disabled so the server skips it. Changes apply after a restart.")));
        let folders = self.folders.borrow().clone();
        if !self.loading.get() && self.error.borrow().is_none() && folders.is_empty() {
            let bedrock = self.base.bedrock();
            self.body.append(&label(
                if bedrock {
                    t("Bedrock servers use add-on packs instead of plugins or mods. Manage them in the Files tab.")
                } else {
                    t("This server has no plugins or mods folder. Plugin servers (Paper, Purpur, Spigot) use plugins; Fabric and Forge use mods.")
                },
                &["dim-label"],
            ));
            if !bedrock {
                let row = hbox(8);
                for (folder, text) in [("plugins", t("Add a plugin")), ("mods", t("Add a mod"))] {
                    let w = w.clone();
                    row.append(&pill(text, false, move |_| {
                        if let Some(me) = w.upgrade() {
                            me.pick(folder);
                        }
                    }));
                }
                self.body.append(&row);
            }
        }
        let busy = self.busy.borrow().clone();
        for (folder, list) in folders {
            let head = hbox(8);
            head.set_margin_top(12);
            let l = ctrl_label(&f("{folder} · {count} on", &[("folder", &folder), ("count", &list.iter().filter(|a| a.enabled()).count())]));
            l.set_hexpand(true);
            l.set_valign(gtk::Align::Center);
            head.append(&l);
            let (w2, fo) = (w.clone(), folder.clone());
            let add = button(if folder == "mods" { t("Add mod") } else { t("Add plugin") }, Some("list-add-symbolic"), move |_| {
                if let Some(me) = w2.upgrade() {
                    me.pick(&fo);
                }
            });
            add.add_css_class("flat");
            add.set_sensitive(self.upload.get().is_none());
            head.append(&add);
            self.body.append(&head);
            if list.is_empty() {
                self.body.append(&label(t("Empty."), &["dim-label"]));
                continue;
            }
            let lb = boxed();
            for a in list {
                let r = row(&a.name(), Some(&if a.enabled() { a.file_name.clone() } else { f("Off · {file}", &[("file", &a.file_name)]) }), None);
                if !a.enabled() {
                    r.add_css_class("dim-label");
                }
                let del = gtk::Button::from_icon_name("user-trash-symbolic");
                del.set_tooltip_text(Some(t("Delete")));
                del.add_css_class("flat");
                del.set_valign(gtk::Align::Center);
                del.set_tooltip_text(Some(&f("Remove {name}", &[("name", &a.name())])));
                del.set_sensitive(busy.is_none());
                let (w2, a2) = (w.clone(), a.clone());
                del.connect_clicked(move |_| {
                    if let Some(me) = w2.upgrade() {
                        me.confirm_delete(a2.clone());
                    }
                });
                r.add_suffix(&del);
                if busy.as_deref() == Some(a.path.as_str()) {
                    r.add_suffix(&adw::Spinner::new());
                } else {
                    let sw = gtk::Switch::builder().active(a.enabled()).valign(gtk::Align::Center).sensitive(busy.is_none()).build();
                    let (w2, a2) = (w.clone(), a.clone());
                    sw.connect_active_notify(move |sw| {
                        if let Some(me) = w2.upgrade() {
                            me.set_enabled(a2.clone(), sw.is_active());
                        }
                    });
                    r.add_suffix(&sw);
                }
                lb.append(&r);
            }
            self.body.append(&lb);
        }
    }

    /// Runs a rename or delete for [a], then reloads.
    fn change(self: &Rc<Self>, a: &Addon, done: String, job: impl std::future::Future<Output = Result<(), CraftyError>> + Send + 'static) {
        if self.busy.borrow().is_some() {
            return;
        }
        self.busy.replace(Some(a.path.clone()));
        self.render();
        let me = self.clone();
        rt::spawn_local(async move {
            match rt::run(job).await {
                Ok(()) => me.base.win.toast(&done),
                Err(e) => me.base.win.toast(&msg(e)),
            }
            me.busy.replace(None);
            me.load();
        });
    }

    fn set_enabled(self: &Rc<Self>, a: Addon, on: bool) {
        if a.enabled() == on {
            return;
        }
        let new_name = if on { a.file_name.strip_suffix(".disabled").unwrap_or(&a.file_name).to_string() } else { format!("{}.disabled", a.file_name) };
        let done = if on { f("{name} enabled. Restart the server to apply.", &[("name", &a.name())]) } else { f("{name} disabled. Restart the server to apply.", &[("name", &a.name())]) };
        let (api, id, path) = (self.base.api.clone(), self.base.id.clone(), a.path.clone());
        self.change(&a, done, async move { api.rename_entry(&id, &path, &new_name).await });
    }

    fn confirm_delete(self: &Rc<Self>, a: Addon) {
        let folder = a.folder.rsplit('/').next().unwrap_or(&a.folder).to_string();
        let body = f("Deletes {file} from the {folder} folder. Its config folder stays. To keep it but stop it loading, turn it off instead.", &[("file", &a.file_name), ("folder", &folder)]);
        let w = Rc::downgrade(self);
        confirm(self.base.win.widget(), &f("Remove {name}?", &[("name", &a.name())]), &body, t("Remove"), true, move || {
            if let Some(me) = w.upgrade() {
                let done = f("Removed {name}. Restart the server to apply.", &[("name", &a.name())]);
                let (api, id, path) = (me.base.api.clone(), me.base.id.clone(), a.path.clone());
                me.change(&a, done, async move { api.delete_entry(&id, &path).await });
            }
        });
    }

    /// Picks a jar on the phone and uploads it into [folder] ("plugins" or "mods"), creating it if needed.
    fn pick(self: &Rc<Self>, folder: &str) {
        if self.upload.get().is_some() {
            return;
        }
        let (w, folder) = (Rc::downgrade(self), folder.to_string());
        crate::ui::ctx::open_file(&self.base.win, move |path| {
            let Some(me) = w.upgrade() else { return };
            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if !name.to_lowercase().ends_with(".jar") {
                me.base.win.toast(t("Pick a .jar file."));
                return;
            }
            me.upload.set(Some(0.0));
            me.render();
            let exists = me.folders.borrow().iter().any(|(n, _)| *n == folder);
            let (api, id, root) = (me.base.api.clone(), me.base.id.clone(), me.base.folder());
            let folder = folder.clone();
            let (tx, rx) = async_channel::unbounded::<f64>();
            let me2 = me.clone();
            rt::spawn_local(async move {
                while let Ok(p) = rx.recv().await {
                    me2.upload.set(Some(p));
                    me2.render();
                }
            });
            rt::spawn_local(async move {
                let r = rt::run(async move {
                    if !exists {
                        let _ = api.create_entry(&id, &root, &folder, true).await;
                    }
                    api.upload(&id, &join(&root, &folder), path, move |p| {
                        let _ = tx.try_send(p);
                    })
                    .await
                })
                .await;
                me.upload.set(None);
                match r {
                    Ok(n) => me.base.win.toast(&f("Added {name}. Restart the server to load it.", &[("name", &n.strip_suffix(".jar").unwrap_or(&n))])),
                    Err(e) => me.base.win.toast(&msg(e)),
                }
                me.load();
            });
        });
    }
}

// ================================================================ logs

const MAX_LINES: usize = 20_000;

#[derive(Clone)]
struct LogFile {
    name: String,
    path: String,
}

impl LogFile {
    /// Rotated logs are gzipped; Crafty can't show their contents as text.
    fn compressed(&self) -> bool {
        self.name.to_lowercase().ends_with(".gz")
    }
}

struct Logs {
    base: Rc<Base>,
    files: RefCell<Option<Vec<LogFile>>>,
    loading: Cell<bool>,
    error: RefCell<Option<String>>,
    body: gtk::Box,
}

pub(super) fn logs_page(base: Rc<Base>) -> adw::NavigationPage {
    let body = column();
    let (page, hb) = sub_page(t("Logs"), Some(t("logs folder")), &scrolled(&body));
    let win = base.win.clone();
    let me = Rc::new(Logs { base, files: RefCell::new(None), loading: Cell::new(true), error: RefCell::new(None), body });
    let w = Rc::downgrade(&me);
    let b = gtk::Button::from_icon_name("view-refresh-symbolic");
    b.set_tooltip_text(Some(t("Reload")));
    b.add_css_class("icon-square");
    b.set_valign(gtk::Align::Center);
    b.connect_clicked(move |_| {
        if let Some(me) = w.upgrade() {
            me.load();
        }
    });
    hb.pack_end(&b);
    me.load();
    keep_while_shown(&win, &page, me);
    page
}

impl Logs {
    fn load(self: &Rc<Self>) {
        let me = self.clone();
        rt::spawn_local(async move {
            me.loading.set(true);
            me.error.replace(None);
            me.render();
            let r = match me.base.load_info().await {
                Err(e) => Err(e),
                Ok(folder) => {
                    let (api, id) = (me.base.api.clone(), me.base.id.clone());
                    rt::run(async move {
                        match api.browse(&id, &join(&folder, "logs")).await {
                            Ok(FileResult::Folder(entries)) => {
                                let mut list: Vec<LogFile> = entries.into_iter().filter(|e| !e.is_dir).map(|e| LogFile { name: e.name, path: e.path }).collect();
                                // latest.log first, then the newest dated files (their names sort by date).
                                list.sort_by(|a, b| (a.name != "latest.log").cmp(&(b.name != "latest.log")).then(b.name.cmp(&a.name)));
                                Ok(list)
                            }
                            Ok(_) => Err(t("This server has no logs folder.").to_string()),
                            Err(e) => Err(msg(e)),
                        }
                    })
                    .await
                }
            };
            match r {
                Ok(list) => {
                    me.files.replace(Some(list));
                }
                Err(e) => {
                    me.error.replace(Some(e));
                }
            }
            me.loading.set(false);
            me.render();
        });
    }

    fn render(self: &Rc<Self>) {
        clear(&self.body);
        if self.loading.get() {
            self.body.append(&spinner());
        }
        if let Some(e) = self.error.borrow().clone() {
            self.body.append(&error_banner(&e, retry(&Rc::downgrade(self), |me| me.load())));
        }
        let Some(list) = self.files.borrow().clone() else { return };
        if list.is_empty() {
            self.body.append(&label(t("No log files yet."), &["dim-label"]));
            return;
        }
        let lb = boxed();
        for file in list {
            let sub = if file.name == "latest.log" {
                t("Current session")
            } else if file.compressed() {
                t("Compressed: download it in the Files tab to read it")
            } else {
                t("Older log")
            };
            let r = if file.compressed() {
                row(&file.name, Some(sub), None)
            } else {
                let (base, f2) = (self.base.clone(), file.clone());
                nav_row(&file.name, Some(sub), None, move || viewer(&base, f2.clone()))
            };
            r.add_css_class("monospace");
            lb.append(&r);
        }
        self.body.append(&lb);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Level {
    All,
    Warn,
    Error,
}

fn is_error(line: &str) -> bool {
    line.contains("ERROR") || line.contains("SEVERE") || line.contains("Exception")
}

fn is_warn(line: &str) -> bool {
    line.contains("WARN")
}

struct Viewer {
    base: Rc<Base>,
    file: LogFile,
    lines: RefCell<Vec<String>>,
    loading: Cell<bool>,
    error: RefCell<Option<String>>,
    query: RefCell<String>,
    level: Cell<Level>,
    count: gtk::Label,
    status: gtk::Box,
    view: gtk::TextView,
    scroller: gtk::ScrolledWindow,
}

/// One log file (LogViewer): search, a level filter, colours, and long-press to copy a line.
fn viewer(base: &Rc<Base>, file: LogFile) {
    let content = vbox(6);
    let search = gtk::SearchEntry::builder().placeholder_text(t("Search this log")).margin_start(12).margin_end(12).margin_top(8).build();
    content.append(&search);
    let filters = hbox(8);
    filters.set_margin_start(12);
    filters.set_margin_end(12);
    let count = label("", &["data"]);
    count.set_valign(gtk::Align::Center);
    let status = vbox(6);
    status.set_margin_start(12);
    status.set_margin_end(12);
    let view = gtk::TextView::builder().editable(false).cursor_visible(false).wrap_mode(gtk::WrapMode::WordChar).top_margin(12).bottom_margin(12).left_margin(12).right_margin(12).build();
    view.add_css_class("console-view");
    let buf = view.buffer();
    for (name, color) in [("error", "#FB7185"), ("warn", "#E5A92E"), ("dim", "#8A8F98")] {
        buf.create_tag(Some(name), &[("foreground", &color)]);
    }
    let scroller = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).child(&view).build();
    let frame = gtk::Frame::builder().child(&scroller).css_classes(["console"]).margin_start(12).margin_end(12).margin_bottom(12).build();
    frame.set_overflow(gtk::Overflow::Hidden);
    let (page, hb) = sub_page(&file.name, None, &content);
    let me = Rc::new(Viewer {
        base: base.clone(),
        file,
        lines: RefCell::new(vec![]),
        loading: Cell::new(true),
        error: RefCell::new(None),
        query: RefCell::new(String::new()),
        level: Cell::new(Level::All),
        count,
        status,
        view,
        scroller,
    });
    let w = Rc::downgrade(&me);
    filters.append(&chip_row(vec![(Level::All, t("All").to_string()), (Level::Warn, t("Warnings").to_string()), (Level::Error, t("Errors").to_string())], Some(Level::All), move |l| {
        if let Some(me) = w.upgrade() {
            me.level.set(l);
            me.show();
        }
    }));
    filters.append(&me.count);
    let fs = gtk::ScrolledWindow::builder().child(&filters).vscrollbar_policy(gtk::PolicyType::Never).hscrollbar_policy(gtk::PolicyType::External).propagate_natural_height(true).build();
    content.append(&fs);
    content.append(&me.status);
    content.append(&frame);
    let w = Rc::downgrade(&me);
    search.connect_search_changed(move |s| {
        if let Some(me) = w.upgrade() {
            me.query.replace(s.text().to_lowercase());
            me.show();
        }
    });
    let w = Rc::downgrade(&me);
    let rb = gtk::Button::from_icon_name("view-refresh-symbolic");
    rb.set_tooltip_text(Some(t("Reload")));
    rb.add_css_class("icon-square");
    rb.set_valign(gtk::Align::Center);
    rb.connect_clicked(move |_| {
        if let Some(me) = w.upgrade() {
            me.load();
        }
    });
    hb.pack_end(&rb);
    // Long-press a line to copy it.
    let press = gtk::GestureLongPress::new();
    let w = Rc::downgrade(&me);
    press.connect_pressed(move |_, x, y| {
        let Some(me) = w.upgrade() else { return };
        let (bx, by) = me.view.window_to_buffer_coords(gtk::TextWindowType::Widget, x as i32, y as i32);
        let Some(start) = me.view.iter_at_location(bx, by) else { return };
        let mut start = start;
        start.set_line_offset(0);
        let mut end = start;
        if !end.ends_line() {
            end.forward_to_line_end();
        }
        let line = me.view.buffer().text(&start, &end, false).to_string();
        if !line.is_empty() {
            copy(&line);
            me.base.win.toast(t("Line copied"));
        }
    });
    me.view.add_controller(press);
    me.load();
    keep_while_shown(&base.win, &page, me);
    base.win.push(&page);
}

impl Viewer {
    fn load(self: &Rc<Self>) {
        let me = self.clone();
        rt::spawn_local(async move {
            me.loading.set(true);
            me.error.replace(None);
            me.lines.borrow_mut().clear();
            me.show();
            let (api, id, path, name) = (me.base.api.clone(), me.base.id.clone(), me.file.path.clone(), me.file.name.clone());
            let r = rt::run(async move {
                match api.read_text(&id, &path).await {
                    Ok(Some(text)) => {
                        // Very long logs are cut to their last lines so the phone stays responsive.
                        let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
                        while lines.last().is_some_and(|l| l.is_empty()) {
                            lines.pop();
                        }
                        let skip = lines.len().saturating_sub(MAX_LINES);
                        Ok(lines.split_off(skip))
                    }
                    Ok(None) => Err(f("Couldn't read {file}.", &[("file", &name)])),
                    Err(e) => Err(msg(e)),
                }
            })
            .await;
            me.loading.set(false);
            match r {
                Ok(l) => {
                    me.lines.replace(l);
                }
                Err(e) => {
                    me.error.replace(Some(e));
                }
            }
            me.show();
        });
    }

    /// Fills the view with the lines that pass the filter, scrolled to the end where the newest are.
    fn show(self: &Rc<Self>) {
        clear(&self.status);
        if self.loading.get() {
            self.status.append(&adw::Spinner::new());
        }
        if let Some(e) = self.error.borrow().clone() {
            self.status.append(&error_banner(&e, None));
        }
        let all = self.lines.borrow();
        if all.len() >= MAX_LINES {
            self.status.append(&label(&f("Showing the last {count} lines.", &[("count", &MAX_LINES)]), &["data"]));
        }
        self.status.set_visible(self.status.first_child().is_some());
        let q = self.query.borrow().clone();
        let level = self.level.get();
        let shown: Vec<&String> = all
            .iter()
            .filter(|l| match level {
                Level::All => true,
                Level::Error => is_error(l),
                Level::Warn => is_warn(l) || is_error(l),
            })
            .filter(|l| q.is_empty() || l.to_lowercase().contains(&q))
            .collect();
        self.count.set_label(&f("{shown} of {total} lines", &[("shown", &shown.len()), ("total", &all.len())]));
        let buf = self.view.buffer();
        buf.set_text("");
        let mut end = buf.end_iter();
        if shown.is_empty() && !all.is_empty() {
            buf.insert_with_tags_by_name(&mut end, t("No lines match."), &["dim"]);
        }
        for (i, l) in shown.iter().enumerate() {
            let text = if i + 1 < shown.len() { format!("{l}\n") } else { l.to_string() };
            let tag = if is_error(l) {
                Some("error")
            } else if is_warn(l) {
                Some("warn")
            } else if l.starts_with("[Crafty]") || l.starts_with("Crafty") {
                Some("dim")
            } else {
                None
            };
            match tag {
                Some(tg) => buf.insert_with_tags_by_name(&mut end, &text, &[tg]),
                None => buf.insert(&mut end, &text),
            }
        }
        // Open at the end, where the newest lines are.
        let sc = self.scroller.clone();
        gtk::glib::idle_add_local_once(move || {
            let a = sc.vadjustment();
            a.set_value(a.upper());
        });
    }
}
