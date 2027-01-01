// SPDX-License-Identifier: GPL-3.0-only
//! What one server's page shares between its tabs (ServerDetailViewModel): the server's info, live
//! stats, backups and schedules, and the actions every tab can start.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::prelude::*;
use serde_json::Value;

use crate::api::models::*;
use crate::api::Api;
use crate::i18n::{f, t};
use crate::rt;
use crate::ui::window::Window;

/// Something that loads: the data once it's there, whether it's loading, and the last error.
#[derive(Clone, Debug)]
pub struct Loadable<T> {
    pub data: Option<T>,
    pub loading: bool,
    pub error: Option<String>,
}

impl<T> Default for Loadable<T> {
    fn default() -> Self {
        Self { data: None, loading: false, error: None }
    }
}

/// Under [Saved::TooLong].
pub const TOO_LONG: &str = "This version of Crafty can repeat at most every 59 minutes or 23 hours. The schedule was kept, but it won't run like this.";

pub struct Ctx {
    pub win: Window,
    pub api: Api,
    pub id: String,
    pub name: RefCell<String>,
    /// Name, type (Java/Bedrock) and folder (the root of the file browser).
    pub info: RefCell<Option<ServerSummary>>,
    pub config: RefCell<Option<ServerConfig>>,
    pub fallback_version: RefCell<Option<String>>,
    pub stats: RefCell<Option<ServerStats>>,
    pub stats_error: RefCell<Option<String>>,
    /// Samples of the live stats while the page is open, for the charts when Crafty has no history.
    pub live_samples: RefCell<Vec<HistoryPoint>>,
    pub backups: RefCell<Loadable<Vec<BackupConfig>>>,
    pub tasks: RefCell<Loadable<Vec<ScheduledTask>>>,
    /// Percent of a running backup, from the WebSocket.
    pub backup_percent: Cell<Option<i32>>,
    /// A download to the phone: its name and the bytes so far.
    pub download: RefCell<Option<(String, u64)>>,
    pub download_task: RefCell<Option<rt::TaskGuard>>,
    pub saving: Cell<bool>,
    /// Redraws, per tab, when something above changed. A tab's closure returns false once it's gone.
    listeners: RefCell<Vec<Box<dyn Fn(&str) -> bool>>>,
}

impl Ctx {
    pub fn new(win: &Window, id: &str, name: &str) -> Rc<Self> {
        Rc::new(Self {
            win: win.clone(),
            api: win.api(),
            id: id.to_string(),
            name: RefCell::new(name.to_string()),
            info: RefCell::new(None),
            config: RefCell::new(None),
            fallback_version: RefCell::new(None),
            stats: RefCell::new(None),
            stats_error: RefCell::new(None),
            live_samples: RefCell::new(vec![]),
            backups: RefCell::new(Loadable::default()),
            tasks: RefCell::new(Loadable::default()),
            backup_percent: Cell::new(None),
            download: RefCell::new(None),
            download_task: RefCell::new(None),
            saving: Cell::new(false),
            listeners: RefCell::new(vec![]),
        })
    }

    pub fn version(&self) -> Option<String> {
        self.stats.borrow().as_ref().and_then(|s| s.version.clone()).or_else(|| self.fallback_version.borrow().clone())
    }

    pub fn is_bedrock(&self) -> bool {
        self.info.borrow().as_ref().map(|i| i.is_bedrock()).unwrap_or(false)
    }

    pub fn display_name(&self) -> String {
        self.info.borrow().as_ref().map(|i| i.name.clone()).unwrap_or_else(|| self.name.borrow().clone())
    }

    /// [f] runs with what changed ("stats", "backups", "tasks", "info", "download") until it returns false.
    pub fn listen(&self, f: impl Fn(&str) -> bool + 'static) {
        self.listeners.borrow_mut().push(Box::new(f));
    }

    /// Forgets every listener (the screen closed: they hold its widgets).
    pub fn clear_listeners(&self) {
        self.listeners.borrow_mut().clear();
    }

    pub fn changed(&self, what: &str) {
        let list = std::mem::take(&mut *self.listeners.borrow_mut());
        let kept: Vec<_> = list.into_iter().filter(|f| f(what)).collect();
        let mut cur = self.listeners.borrow_mut();
        let added = std::mem::take(&mut *cur);
        *cur = kept;
        cur.extend(added);
    }

    pub fn toast(&self, text: &str) {
        self.win.toast(text);
    }

    // ---------- Loading ----------

    pub fn load_info(self: &Rc<Self>) {
        let me = self.clone();
        rt::spawn_local(async move {
            let (api, id) = (me.api.clone(), me.id.clone());
            let (info, config, fallback) = rt::run(async move {
                let info = api.server_info(&id).await.ok().flatten();
                let config = api.server_config(&id).await.ok();
                let fb = api.version_fallback(&id, info.as_ref().and_then(|i| i.executable.as_deref())).await;
                (info, config, fb)
            })
            .await;
            if let Some(i) = &info {
                me.name.replace(i.name.clone());
            }
            me.info.replace(info);
            me.config.replace(config);
            me.fallback_version.replace(fallback);
            me.changed("info");
        });
    }

    pub fn load_config(self: &Rc<Self>) {
        let me = self.clone();
        rt::spawn_local(async move {
            let (api, id) = (me.api.clone(), me.id.clone());
            let c = rt::run(async move { api.server_config(&id).await.ok() }).await;
            me.config.replace(c);
            me.changed("info");
        });
    }

    pub fn set_stats(&self, s: ServerStats) {
        let mut samples = self.live_samples.borrow_mut();
        samples.push(HistoryPoint { time: gtk::glib::real_time() / 1000, cpu: s.cpu, mem_percent: s.mem_percent, players: s.online });
        let n = samples.len();
        if n > 200 {
            samples.drain(..n - 200);
        }
        drop(samples);
        self.stats.replace(Some(s));
        self.stats_error.replace(None);
        self.changed("stats");
    }

    pub fn refresh_stats(self: &Rc<Self>) {
        let me = self.clone();
        rt::spawn_local(async move {
            let (api, id) = (me.api.clone(), me.id.clone());
            match rt::run(async move { api.stats(&id).await }).await {
                Ok(s) => me.set_stats(s),
                Err(e) => {
                    me.stats_error.replace(Some(e.message));
                    me.changed("stats");
                }
            }
        });
    }

    pub fn load_backups(self: &Rc<Self>) {
        // Backup schedules are ordinary scheduled tasks, so the backups tab needs those too.
        if self.tasks.borrow().data.is_none() && !self.tasks.borrow().loading {
            self.load_tasks();
        }
        self.backups.borrow_mut().loading = true;
        self.backups.borrow_mut().error = None;
        self.changed("backups");
        let me = self.clone();
        rt::spawn_local(async move {
            let (api, id) = (me.api.clone(), me.id.clone());
            let r = rt::run(async move { api.backups(&id).await }).await;
            {
                let mut b = me.backups.borrow_mut();
                b.loading = false;
                match r {
                    Ok(list) => {
                        b.data = Some(list);
                        b.error = None;
                    }
                    Err(e) => b.error = Some(e.message),
                }
            }
            me.changed("backups");
        });
    }

    pub fn load_tasks(self: &Rc<Self>) {
        self.tasks.borrow_mut().loading = true;
        self.tasks.borrow_mut().error = None;
        self.changed("tasks");
        let me = self.clone();
        rt::spawn_local(async move {
            let (api, id) = (me.api.clone(), me.id.clone());
            let r = rt::run(async move { api.tasks(&id).await }).await;
            {
                let mut b = me.tasks.borrow_mut();
                b.loading = false;
                match r {
                    Ok(list) => {
                        b.data = Some(list);
                        b.error = None;
                    }
                    Err(e) => b.error = Some(e.message),
                }
            }
            me.changed("tasks");
        });
    }

    // ---------- Schedules and backup settings ----------

    /// Creates a task when [existing] is None, otherwise updates it; [done] hears what Crafty has now.
    pub fn save_task(self: &Rc<Self>, existing: Option<String>, fields: Obj, done: impl Fn(Saved) + 'static) {
        if self.saving.replace(true) {
            return;
        }
        let me = self.clone();
        rt::spawn_local(async move {
            let (api, id, ex) = (me.api.clone(), me.id.clone(), existing.clone());
            let r = rt::run(async move { api.save_task(&id, ex.as_deref(), fields).await }).await;
            me.saving.set(false);
            match r {
                Ok(saved) => {
                    match &saved {
                        Saved::Yes => me.toast(if existing.is_none() { t("Schedule created") } else { t("Schedule saved") }),
                        Saved::Unchecked => me.toast(t("Crafty took the change, but the schedule couldn't be read back. Check the list.")),
                        _ => {}
                    }
                    done(saved);
                    me.load_tasks();
                }
                Err(e) => me.toast(&e.message),
            }
        });
    }

    pub fn delete_task(self: &Rc<Self>, task: ScheduledTask, done: impl Fn() + 'static) {
        if self.saving.replace(true) {
            return;
        }
        let me = self.clone();
        rt::spawn_local(async move {
            let (api, id) = (me.api.clone(), me.id.clone());
            let r = rt::run(async move { api.delete_task(&id, &task.id).await }).await;
            me.saving.set(false);
            match r {
                Ok(()) => {
                    me.toast(t("Schedule deleted"));
                    done();
                    me.load_tasks();
                }
                Err(e) => me.toast(&e.message),
            }
        });
    }

    pub fn set_task_enabled(self: &Rc<Self>, task: &ScheduledTask, enabled: bool) {
        let swap = |me: &Rc<Self>, v: bool, tid: &str| {
            if let Some(list) = me.tasks.borrow_mut().data.as_mut() {
                for x in list.iter_mut().filter(|x| x.id == tid) {
                    x.enabled = v;
                }
            }
        };
        swap(self, enabled, &task.id);
        let me = self.clone();
        let task = task.clone();
        rt::spawn_local(async move {
            let (api, id, t2) = (me.api.clone(), me.id.clone(), task.clone());
            match rt::run(async move { api.change_task(&id, &t2, move |x| x.enabled = enabled).await }).await {
                Ok(Saved::Yes | Saved::Unchecked) => {}
                Ok(s) => me.not_as_sent(&task.name, &s),
                Err(e) => {
                    swap(&me, !enabled, &task.id);
                    me.changed("tasks");
                    me.toast(&e.message);
                }
            }
        });
    }

    /// Says that a schedule is gone or different from what was sent, and shows the list as Crafty has it.
    fn not_as_sent(self: &Rc<Self>, name: &str, s: &Saved) {
        match s {
            Saved::Gone => self.toast(&f("Crafty couldn't plan \"{name}\" and deleted it. Make it anew with \"New schedule\".", &[("name", &name)])),
            Saved::NotThere => self.toast(t("This schedule isn't in Crafty any more.")),
            Saved::TooLong(_) => self.toast(t(TOO_LONG)),
            _ => self.toast(t("Crafty kept this schedule differently from what was sent. Check it.")),
        }
        self.load_tasks();
    }

    /// Gives a schedule the command it lacks, after a question.
    pub fn repair_task(self: &Rc<Self>, task: &ScheduledTask) {
        let Some(what) = task.kind().filter(|_| task.lacks().is_some()) else { return };
        let (me, task) = (self.clone(), task.clone());
        let args: &[(&str, &dyn std::fmt::Display)] = &[("action", &what.label()), ("schedule", &task.schedule)];
        let body = if task.enabled {
            f("An earlier CraftyCtrl saved this schedule without the command Crafty needs, so nothing ran. Once repaired, Crafty does this from now on: {action}, {schedule}.", args)
        } else {
            f("An earlier CraftyCtrl saved this schedule without the command Crafty needs, so nothing ran. Once repaired, Crafty can do this: {action}, {schedule}. The schedule is off and stays off until you turn it on.", args)
        };
        crate::ui::widgets::confirm(self.win.widget(), &f("Repair \"{name}\"?", &[("name", &task.name)]), &body, t("Repair"), false, move || {
            let (me, task) = (me.clone(), task.clone());
            rt::spawn_local(async move {
                let (api, id, t2) = (me.api.clone(), me.id.clone(), task.clone());
                match rt::run(async move { api.change_task(&id, &t2, |x| if let Some(c) = x.lacks() { x.command = Some(c.into()) }).await }).await {
                    Ok(Saved::Yes) => {
                        me.toast(t("Schedule repaired"));
                        me.load_tasks();
                    }
                    Ok(Saved::Unchecked) => {
                        me.toast(t("Crafty took the change, but the schedule couldn't be read back. Check the list."));
                        me.load_tasks();
                    }
                    Ok(s) => me.not_as_sent(&task.name, &s),
                    Err(e) => me.toast(&e.message),
                }
            });
        });
    }

    pub fn save_backup(self: &Rc<Self>, config: BackupConfig, fields: Value, done: impl Fn() + 'static) {
        if self.saving.replace(true) {
            return;
        }
        let me = self.clone();
        rt::spawn_local(async move {
            let (api, id) = (me.api.clone(), me.id.clone());
            let r = rt::run(async move { api.update_backup(&id, config.id.as_deref(), fields).await }).await;
            me.saving.set(false);
            match r {
                Ok(()) => {
                    me.toast(t("Backup settings saved"));
                    done();
                    me.load_backups();
                }
                Err(e) => me.toast(&e.message),
            }
        });
    }

    /// Runs a console command for a player action and reports [done].
    pub fn player_command(self: &Rc<Self>, command: String, done: String) {
        let me = self.clone();
        rt::spawn_local(async move {
            let (api, id) = (me.api.clone(), me.id.clone());
            match rt::run(async move { api.send_command(&id, &command).await }).await {
                Ok(()) => {
                    me.toast(&done);
                    gtk::glib::timeout_future(std::time::Duration::from_millis(1200)).await;
                    me.refresh_stats();
                }
                Err(e) => me.toast(&e.message),
            }
        });
    }

    // ---------- Downloads to the phone ----------

    /// Saves a file (a folder comes as a zip) or a backup archive to [dest] on the phone, one at a time.
    /// [backup]: (backup profile id, archive name) instead of a path in the server folder.
    pub fn start_download(self: &Rc<Self>, name: String, path: Option<String>, backup: Option<(String, String)>, dest: std::path::PathBuf) {
        if self.download.borrow().is_some() {
            self.toast(t("Another download is still running"));
            return;
        }
        self.download.replace(Some((name.clone(), 0)));
        self.changed("download");
        let (tx, rx) = async_channel::unbounded::<u64>();
        let (api, id) = (self.api.clone(), self.id.clone());
        let (rtx, rrx) = async_channel::bounded::<Result<(), crate::api::CraftyError>>(1);
        let handle = rt::rt().spawn(async move {
            let progress = move |n: u64| {
                let _ = tx.try_send(n);
            };
            let r = match (path, backup) {
                (Some(p), _) => api.download_file(&id, &p, dest, progress).await,
                (None, Some((bid, file))) => api.download_backup(&id, &bid, &file, dest, progress).await,
                _ => Ok(()),
            };
            let _ = rtx.send(r).await;
        });
        self.download_task.replace(Some(rt::TaskGuard::from_handle(handle)));
        let me = self.clone();
        rt::spawn_local(async move {
            while let Ok(n) = rx.recv().await {
                if let Some(d) = me.download.borrow_mut().as_mut() {
                    d.1 = n;
                }
                me.changed("download");
            }
        });
        let me = self.clone();
        rt::spawn_local(async move {
            let r = rrx.recv().await;
            me.download.replace(None);
            me.download_task.replace(None);
            me.changed("download");
            match r {
                Ok(Ok(())) => me.toast(&f("Saved {name} on this phone", &[("name", &name)])),
                Ok(Err(e)) if e.code == 404 || e.code == 405 => me.toast(t("This Crafty version doesn't offer downloads through its API")),
                Ok(Err(e)) => me.toast(&e.message),
                Err(_) => {}
            }
        });
    }

    pub fn cancel_download(&self) {
        // Dropping the task stops the transfer; the half-written file is removed by the client.
        self.download_task.replace(None);
        self.download.replace(None);
        self.changed("download");
        self.toast(t("Cancelled"));
    }
}

/// Asks where to save [name] on the phone (Android's "save as" screen), then calls [then] with the path.
pub fn save_as(win: &Window, name: &str, then: impl Fn(std::path::PathBuf) + 'static) {
    crate::data::lock::expect_return();
    let d = gtk::FileDialog::builder().initial_name(name).modal(true).build();
    if let Some(dir) = gtk::glib::user_special_dir(gtk::glib::UserDirectory::Downloads) {
        d.set_initial_folder(Some(&gtk::gio::File::for_path(dir)));
    }
    d.save(Some(win.widget()), gtk::gio::Cancellable::NONE, move |r| {
        if let Ok(file) = r {
            if let Some(p) = file.path() {
                then(p);
            }
        }
    });
}

/// Picks a file on the phone to upload (Android's file picker), then calls [then] with the path.
pub fn open_file(win: &Window, then: impl Fn(std::path::PathBuf) + 'static) {
    crate::data::lock::expect_return();
    let d = gtk::FileDialog::builder().modal(true).build();
    d.open(Some(win.widget()), gtk::gio::Cancellable::NONE, move |r| {
        if let Ok(file) = r {
            if let Some(p) = file.path() {
                then(p);
            }
        }
    });
}
