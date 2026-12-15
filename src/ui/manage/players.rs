// SPDX-License-Identifier: GPL-3.0-only
//! Players & bans (PlayersScreen, PlayersViewModel): the whitelist / allowlist, operators and bans. While
//! the server runs, changes go through console commands; while it's stopped, the list files are edited.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;

use super::{boxed, keep_while_shown, msg, note, retry, Base, Busy};
use crate::api::models::*;
use crate::api::props::PropertiesFile;
use crate::api::CraftyError;
use crate::i18n::{f, t};
use crate::rt;
use crate::ui::ctrl::*;
use crate::ui::ctx::Loadable;
use crate::ui::widgets::*;

fn idx(l: PlayerList) -> usize {
    match l {
        PlayerList::Whitelist => 0,
        PlayerList::Ops => 1,
        PlayerList::BannedPlayers => 2,
        PlayerList::BannedIps => 3,
    }
}

fn is_ban(l: PlayerList) -> bool {
    matches!(l, PlayerList::BannedPlayers | PlayerList::BannedIps)
}

struct Players {
    base: Rc<Base>,
    lists: RefCell<[Loadable<Vec<PlayerEntry>>; 4]>,
    load_error: RefCell<Option<String>>,
    busy: Cell<bool>,
    /// white-list / allow-list from server.properties; None if unknown.
    whitelist_on: Cell<Option<bool>>,
    online_mode: Cell<bool>,
    current: Cell<PlayerList>,
    tabs: gtk::Box,
    body: gtk::Box,
    fab: gtk::Button,
    indicator: Busy,
}

pub(super) fn page(base: Rc<Base>) -> adw::NavigationPage {
    let content = vbox(0);
    let tabs = hbox(0);
    tabs.set_margin_start(12);
    tabs.set_margin_end(12);
    tabs.set_margin_top(8);
    content.append(&tabs);
    let body = column();
    body.set_margin_bottom(96);
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&scrolled(&body)));
    overlay.set_vexpand(true);
    let fab = gtk::Button::new();
    fab.add_css_class("fab");
    fab.add_css_class("suggested-action");
    fab.set_halign(gtk::Align::End);
    fab.set_valign(gtk::Align::End);
    fab.set_margin_end(16);
    fab.set_margin_bottom(16);
    overlay.add_overlay(&fab);
    content.append(&overlay);
    let (page, hb) = sub_page(t("Players & bans"), None, &content);
    let win = base.win.clone();
    let me = Rc::new_cyclic(|w: &std::rc::Weak<Players>| {
        let w = w.clone();
        let indicator = Busy::new(&hb, move || {
            if let Some(me) = w.upgrade() {
                me.load_all();
            }
        });
        Players {
            base,
            lists: RefCell::new(std::array::from_fn(|_| Loadable::default())),
            load_error: RefCell::new(None),
            busy: Cell::new(false),
            whitelist_on: Cell::new(None),
            online_mode: Cell::new(true),
            current: Cell::new(PlayerList::Whitelist),
            tabs,
            body,
            fab,
            indicator,
        }
    });
    let w = Rc::downgrade(&me);
    me.fab.connect_clicked(move |_| {
        if let Some(me) = w.upgrade() {
            me.add_dialog(me.current.get());
        }
    });
    me.load_all();
    keep_while_shown(&win, &page, me);
    page
}

impl Players {
    fn set_busy(&self, on: bool) {
        self.busy.set(on);
        self.indicator.set(on);
    }

    fn load_all(self: &Rc<Self>) {
        let me = self.clone();
        rt::spawn_local(async move {
            me.load_error.replace(None);
            let folder = match me.base.load_info().await {
                Ok(f0) => f0,
                Err(e) => {
                    me.load_error.replace(Some(e));
                    me.render();
                    return;
                }
            };
            me.render_tabs();
            // white-list / online-mode from server.properties.
            let (api, id, path) = (me.base.api.clone(), me.base.id.clone(), join(&folder, "server.properties"));
            if let Ok(Some(text)) = rt::run(async move { api.read_text(&id, &path).await }).await {
                let v = PropertiesFile::new(&text).values();
                let get = |k: &str| v.iter().find(|(key, _)| key == k).and_then(|(_, x)| x.trim().parse::<bool>().ok());
                me.whitelist_on.set(get(if me.base.bedrock() { "allow-list" } else { "white-list" }));
                me.online_mode.set(get("online-mode").unwrap_or(true));
            }
            me.render();
            for l in PlayerList::for_server(me.base.bedrock()) {
                rt::spawn_local(me.clone().load(l));
            }
        });
    }

    async fn load(self: Rc<Self>, list: PlayerList) {
        let bedrock = self.base.bedrock();
        let Some(name) = list.file_name(bedrock) else { return };
        {
            let mut ls = self.lists.borrow_mut();
            ls[idx(list)].loading = true;
            ls[idx(list)].error = None;
        }
        self.render();
        let (api, id, path) = (self.base.api.clone(), self.base.id.clone(), join(&self.base.folder(), name));
        let r = rt::run(async move { api.read_text(&id, &path).await }).await;
        {
            let mut ls = self.lists.borrow_mut();
            let st = &mut ls[idx(list)];
            st.loading = false;
            match r.map(|text| parse_player_list(&text.unwrap_or_default(), list, bedrock)) {
                Ok(Some(v)) => {
                    st.data = Some(v);
                    st.error = None;
                }
                Ok(None) => st.error = Some(f("{file} isn't valid JSON, so the app won't change it. Fix it in the Files tab.", &[("file", &name)])),
                Err(e) => st.error = Some(msg(e)),
            }
        }
        self.render();
    }

    fn render_tabs(self: &Rc<Self>) {
        clear(&self.tabs);
        let bedrock = self.base.bedrock();
        let lists = PlayerList::for_server(bedrock);
        if !lists.contains(&self.current.get()) {
            self.current.set(lists[0]);
        }
        if lists.len() > 1 {
            let w = Rc::downgrade(self);
            let items = lists.iter().map(|l| (*l, l.title(bedrock).to_string())).collect();
            self.tabs.append(&chips(items, Some(self.current.get()), move |l| {
                if let Some(me) = w.upgrade() {
                    me.current.set(l);
                    me.render();
                }
            }));
        }
    }

    fn render(self: &Rc<Self>) {
        clear(&self.body);
        let bedrock = self.base.bedrock();
        let current = self.current.get();
        self.fab.set_child(Some(&adw::ButtonContent::builder().icon_name("list-add-symbolic").label(match current {
            PlayerList::BannedIps => t("Ban an IP"),
            PlayerList::BannedPlayers => t("Ban a player"),
            _ => t("Add"),
        }).build()));
        if let Some(e) = self.load_error.borrow().clone() {
            self.body.append(&error_banner(&e, retry(&Rc::downgrade(self), |me| me.load_all())));
            self.fab.set_visible(false);
            return;
        }
        self.fab.set_visible(self.base.info.borrow().is_some());
        self.body.append(&note(match self.base.running.get() {
            Some(true) => t("The server is running, so changes are sent as console commands and apply right away."),
            Some(false) => t("The server is stopped, so the app edits the list file directly. It applies on the next start."),
            None => t("Changes apply through the console while the server runs, or to the list file while it's stopped."),
        }));
        if current == PlayerList::Whitelist {
            let g = boxed();
            let w = Rc::downgrade(self);
            let sw = switch_row(if bedrock { t("Allowlist on") } else { t("Whitelist on") }, Some(t("Only listed players can join.")), None, self.whitelist_on.get() == Some(true), move |on| {
                if let Some(me) = w.upgrade() {
                    me.set_whitelist(on);
                }
            });
            sw.set_sensitive(self.whitelist_on.get().is_some() && !self.busy.get());
            g.append(&sw);
            self.body.append(&g);
        }
        let st = self.lists.borrow()[idx(current)].clone();
        if st.loading && st.data.is_none() {
            self.body.append(&spinner());
        }
        if let Some(e) = &st.error {
            self.body.append(&error_banner(e, None));
        }
        match &st.data {
            Some(v) if v.is_empty() => {
                let l = label(t("Nobody here yet."), &["dim-label"]);
                l.set_margin_top(12);
                self.body.append(&l);
            }
            Some(v) => {
                let lb = boxed();
                for e in v {
                    let icon = match current {
                        PlayerList::BannedIps => "network-workgroup-symbolic",
                        PlayerList::Ops => "security-high-symbolic",
                        _ => "avatar-default-symbolic",
                    };
                    let id = e.id.clone().filter(|_| e.name.is_some() || e.ip.is_some());
                    let sub: Vec<String> = [e.detail.clone(), id].into_iter().flatten().collect();
                    let r = row_tinted(&e.label(), Some(&sub.join("\n")), icon, "accent-text");
                    let rm = gtk::Button::from_icon_name("list-remove-symbolic");
                    rm.set_tooltip_text(Some(t("Remove")));
                    rm.add_css_class("flat");
                    rm.set_valign(gtk::Align::Center);
                    rm.set_tooltip_text(Some(&f("Remove {name}", &[("name", &e.label())])));
                    rm.set_sensitive(!self.busy.get());
                    let (w, entry) = (Rc::downgrade(self), e.clone());
                    rm.connect_clicked(move |_| {
                        if let Some(me) = w.upgrade() {
                            me.remove_dialog(current, entry.clone());
                        }
                    });
                    r.add_suffix(&rm);
                    lb.append(&r);
                }
                self.body.append(&lb);
            }
            None => {}
        }
    }

    fn add_dialog(self: &Rc<Self>, list: PlayerList) {
        let bedrock = self.base.bedrock();
        let ban = is_ban(list);
        let title = match list {
            PlayerList::Whitelist if bedrock => t("Add to allowlist"),
            PlayerList::Whitelist => t("Add to whitelist"),
            PlayerList::Ops => t("Make operator"),
            PlayerList::BannedPlayers => t("Ban a player"),
            PlayerList::BannedIps => t("Ban an IP address"),
        };
        let d = adw::AlertDialog::new(Some(title), None);
        let g = boxed();
        let name = entry_row(
            if list == PlayerList::BannedIps {
                t("IP address")
            } else if bedrock {
                t("Gamertag")
            } else {
                t("Player name")
            },
            "",
        );
        g.append(&name);
        let reason = entry_row(t("Reason (optional)"), "");
        if ban {
            g.append(&reason);
        }
        let b = vbox(10);
        b.append(&g);
        if list == PlayerList::Ops && !bedrock {
            b.append(&note(t("Operators get permission level 4 (full access).")));
        }
        d.set_extra_child(Some(&b));
        d.add_responses(&[("cancel", t("Cancel")), ("ok", if ban { t("Ban") } else { t("Add") })]);
        d.set_response_appearance("ok", if ban { adw::ResponseAppearance::Destructive } else { adw::ResponseAppearance::Suggested });
        d.set_response_enabled("ok", false);
        d.set_default_response(Some("ok"));
        let d2 = d.clone();
        name.connect_changed(move |e| d2.set_response_enabled("ok", !e.text().trim().is_empty()));
        let w = Rc::downgrade(self);
        d.connect_response(None, move |_, r| {
            if let (Some(me), "ok") = (w.upgrade(), r) {
                me.add(list, name.text().trim().to_string(), reason.text().trim().to_string());
            }
        });
        d.present(Some(self.base.win.widget()));
    }

    fn remove_dialog(self: &Rc<Self>, list: PlayerList, e: PlayerEntry) {
        let bedrock = self.base.bedrock();
        let label0 = e.label();
        let title = match list {
            PlayerList::Whitelist => f("Remove {name} from the {list}?", &[("name", &label0), ("list", &list.sentence_title(bedrock))]),
            PlayerList::Ops => f("Remove operator rights from {name}?", &[("name", &label0)]),
            _ => f("Unban {name}?", &[("name", &label0)]),
        };
        let w = Rc::downgrade(self);
        confirm(self.base.win.widget(), &title, "", if is_ban(list) { t("Unban") } else { t("Remove") }, false, move || {
            if let Some(me) = w.upgrade() {
                me.remove(list, e.clone());
            }
        });
    }

    /// Applies [change] to the list file as it is on the server right now, never to a stale or partial copy,
    /// so a failed read can't wipe the list. Runs on Tokio.
    async fn edit_file(api: crate::api::Api, id: String, folder: String, name: &'static str, loaded_nonempty: bool, list: PlayerList, bedrock: bool, change: impl FnOnce(Vec<PlayerEntry>) -> Result<Vec<PlayerEntry>, CraftyError>) -> Result<(), CraftyError> {
        let text = api.read_text(&id, &join(&folder, name)).await?;
        if text.is_none() && loaded_nonempty {
            return Err(CraftyError::new(0, "READ_FAILED", f("Couldn't read {file} just now. Nothing was changed.", &[("file", &name)])));
        }
        let fresh = parse_player_list(text.as_deref().unwrap_or(""), list, bedrock).ok_or_else(|| CraftyError::new(0, "BAD_FILE", f("{file} isn't valid JSON, so the app won't change it.", &[("file", &name)])))?;
        let out = change(fresh)?;
        api.write_text(&id, &folder, name, &render_player_list(&out), text.is_some()).await
    }

    /// The list must have loaded before its file is changed. Returns (file name, loaded and not empty).
    fn check_loaded(&self, list: PlayerList) -> Result<(&'static str, bool), String> {
        let bedrock = self.base.bedrock();
        let name = list.file_name(bedrock).ok_or_else(|| t("Something went wrong.").to_string())?;
        let ls = self.lists.borrow();
        let st = &ls[idx(list)];
        match &st.data {
            Some(d) if st.error.is_none() => Ok((name, !d.is_empty())),
            _ => Err(f("The {list} hasn't loaded, so it can't be changed safely. Reload and try again.", &[("list", &list.sentence_title(bedrock))])),
        }
    }

    fn add(self: &Rc<Self>, list: PlayerList, name: String, reason: String) {
        if name.is_empty() || self.busy.get() {
            return;
        }
        let exists = self.lists.borrow()[idx(list)].data.as_ref().is_some_and(|v| v.iter().any(|e| e.label().eq_ignore_ascii_case(&name)));
        if exists {
            self.base.win.toast(&f("{name} is already on the list.", &[("name", &name)]));
            return;
        }
        self.set_busy(true);
        self.render();
        let me = self.clone();
        rt::spawn_local(async move {
            let bedrock = me.base.bedrock();
            let running = me.base.check_running().await;
            let (api, id, folder, online) = (me.base.api.clone(), me.base.id.clone(), me.base.folder(), me.online_mode.get());
            let r: Result<String, CraftyError> = if running == Some(true) {
                // A running server owns these files; the console applies it now and saves it.
                let cmd = list_command(list, bedrock, true, &name, Some(&reason));
                rt::run(async move {
                    api.send_command(&id, &cmd).await?;
                    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
                    Ok(t("Sent to the server").to_string())
                })
                .await
            } else {
                match me.check_loaded(list) {
                    Err(e) => Err(CraftyError::new(0, "NOT_LOADED", e)),
                    Ok((file, nonempty)) => {
                        let n2 = name.clone();
                        rt::run(async move {
                            let uuid = match list {
                                PlayerList::BannedIps => None,
                                PlayerList::Ops if bedrock => return Err(CraftyError::new(0, "NEEDS_RUNNING", t("Bedrock operators are stored by Xbox ID. Start the server to op someone by name."))),
                                _ if bedrock => None,
                                // Java needs a UUID to list a player in the files; online servers use the Mojang account's.
                                _ if !online => Some(offline_uuid(&n2)),
                                _ => Some(crate::api::mojang_uuid(&n2).await?.ok_or_else(|| CraftyError::new(0, "NO_PLAYER", f("There's no Minecraft account named {name}.", &[("name", &n2)])))?),
                            };
                            let n3 = n2.clone();
                            Self::edit_file(api, id, folder, file, nonempty, list, bedrock, move |fresh| {
                                if fresh.iter().any(|e| e.label().eq_ignore_ascii_case(&n3)) {
                                    return Ok(fresh);
                                }
                                let entry = new_player_entry(list, bedrock, &n3, uuid.as_deref(), Some(&reason)).map_err(|e| CraftyError::new(0, "NEW_ENTRY", e))?;
                                Ok(fresh.into_iter().chain(std::iter::once(entry)).collect())
                            })
                            .await?;
                            Ok(f("Added {name}. It takes effect when the server starts.", &[("name", &n2)]))
                        })
                        .await
                    }
                }
            };
            match r {
                Ok(m) => me.base.win.toast(&m),
                Err(e) => me.base.win.toast(&msg(e)),
            }
            me.set_busy(false);
            me.clone().load(list).await;
        });
    }

    fn remove(self: &Rc<Self>, list: PlayerList, entry: PlayerEntry) {
        if self.busy.get() {
            return;
        }
        self.set_busy(true);
        self.render();
        let me = self.clone();
        rt::spawn_local(async move {
            let bedrock = me.base.bedrock();
            let running = me.base.check_running().await;
            let (api, id, folder) = (me.base.api.clone(), me.base.id.clone(), me.base.folder());
            let who = if list == PlayerList::BannedIps { entry.ip.clone() } else { entry.name.clone() };
            let r: Result<String, CraftyError> = match who {
                Some(who) if running == Some(true) => {
                    let cmd = list_command(list, bedrock, false, &who, None);
                    rt::run(async move {
                        api.send_command(&id, &cmd).await?;
                        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
                        Ok(t("Sent to the server").to_string())
                    })
                    .await
                }
                _ => match me.check_loaded(list) {
                    Err(e) => Err(CraftyError::new(0, "NOT_LOADED", e)),
                    Ok((file, nonempty)) => {
                        let raw = entry.raw.clone();
                        rt::run(async move { Self::edit_file(api, id, folder, file, nonempty, list, bedrock, move |fresh| Ok(fresh.into_iter().filter(|e| e.raw != raw).collect())).await })
                            .await
                            .map(|_| if running == Some(true) { t("Removed. Restart the server to apply it.").to_string() } else { f("Removed {name}", &[("name", &entry.label())]) })
                    }
                },
            };
            match r {
                Ok(m) => me.base.win.toast(&m),
                Err(e) => me.base.win.toast(&msg(e)),
            }
            me.set_busy(false);
            me.clone().load(list).await;
        });
    }

    fn set_whitelist(self: &Rc<Self>, on: bool) {
        if self.busy.get() {
            return;
        }
        self.set_busy(true);
        let me = self.clone();
        rt::spawn_local(async move {
            let bedrock = me.base.bedrock();
            let running = me.base.check_running().await;
            let (api, id, folder) = (me.base.api.clone(), me.base.id.clone(), me.base.folder());
            let r = rt::run(async move {
                if running == Some(true) {
                    api.send_command(&id, &format!("{} {}", if bedrock { "allowlist" } else { "whitelist" }, if on { "on" } else { "off" })).await?;
                }
                // Java saves this itself when running; Bedrock and stopped servers need the file changed.
                if running != Some(true) || bedrock {
                    let path = join(&folder, "server.properties");
                    let text = api.read_text(&id, &path).await?.ok_or_else(|| CraftyError::new(0, "NO_PROPS", t("This server has no server.properties yet.")))?;
                    let key = if bedrock { "allow-list" } else { "white-list" };
                    api.save_file(&id, &path, &PropertiesFile::new(&text).render(&[(key.to_string(), on.to_string())])).await?;
                }
                Ok::<_, CraftyError>(())
            })
            .await;
            match r {
                Ok(()) => {
                    me.whitelist_on.set(Some(on));
                    me.base.win.toast(match (bedrock, on) {
                        (true, true) => t("Allowlist on"),
                        (true, false) => t("Allowlist off"),
                        (false, true) => t("Whitelist on"),
                        (false, false) => t("Whitelist off"),
                    });
                }
                Err(e) => me.base.win.toast(&msg(e)),
            }
            me.set_busy(false);
            me.render();
        });
    }
}
