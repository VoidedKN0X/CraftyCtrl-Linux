// SPDX-License-Identifier: GPL-3.0-only
//! A new server (CreateServerScreen.kt): Java (a jar from Crafty's download catalog) or Bedrock, then
//! following Crafty while it downloads the files, starting it if asked, and opening it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gtk::glib;
use serde_json::{Value, json};

use crate::api::Api;
use crate::api::models::ServerSummary;
use crate::i18n::{f, t};
use crate::rt;
use crate::ui::ctrl::*;
use crate::ui::widgets::*;
use crate::ui::window::Window;

const BUCKET: &str = "https://jars.arcadiatech.org";
const DOWNLOAD_TIMEOUT_S: i64 = 10 * 60;
/// Server types offered when Crafty's download list can't be loaded.
const FALLBACK_TYPES: [&str; 4] = ["vanilla", "paper", "purpur", "fabric"];

#[derive(Clone, Copy, PartialEq)]
enum Edition {
    Java,
    Bedrock,
}

/// `^\d+(\.\d+)*([.-][\w.]+)?$`
fn is_version(s: &str) -> bool {
    let b = s.as_bytes();
    let digits = |mut i: usize| {
        let st = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        (i > st).then_some(i)
    };
    let Some(mut i) = digits(0) else { return false };
    let tail_ok = |i: usize| i == b.len() || (matches!(b[i], b'.' | b'-') && i + 1 < b.len() && b[i + 1..].iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_' || *c == b'.'));
    loop {
        if tail_ok(i) {
            return true;
        }
        match (b.get(i) == Some(&b'.')).then(|| digits(i + 1)).flatten() {
            Some(n) => i = n,
            None => return false,
        }
    }
}

/// Newest first, comparing numerically part by part ("1.21.10" > "1.21.9").
fn version_order(a: &String, b: &String) -> std::cmp::Ordering {
    let parts = |s: &str| s.split(['.', '-']).map(|p| p.parse::<i64>().unwrap_or(-1)).collect::<Vec<_>>();
    let (pa, pb) = (parts(a), parts(b));
    for i in 0..pa.len().max(pb.len()) {
        let c = pb.get(i).unwrap_or(&-1).cmp(pa.get(i).unwrap_or(&-1));
        if c.is_ne() {
            return c;
        }
    }
    std::cmp::Ordering::Equal
}

fn find_key<'a>(e: &'a Value, key: &str) -> Option<&'a Value> {
    match e {
        Value::Object(o) => o.get(key).or_else(|| o.values().find_map(|v| find_key(v, key))),
        Value::Array(a) => a.iter().find_map(|v| find_key(v, key)),
        _ => None,
    }
}

fn versions_of(e: &Value) -> Vec<String> {
    let holder = e.get("versions").filter(|_| e.is_object()).unwrap_or(e);
    let mut v: Vec<String> = match holder {
        Value::Object(o) => o.keys().filter(|k| is_version(k)).cloned().collect(),
        Value::Array(a) => a.iter().filter_map(|x| x.as_str()).filter(|s| is_version(s)).map(str::to_string).collect(),
        _ => vec![],
    };
    v.sort_by(version_order);
    v
}

/// Reads Crafty's download list ("big bucket"). The format isn't documented, so this looks for the
/// "mc_java_servers" category and reads type names and version keys. Third party: HTTPS only, no token.
async fn load_catalog() -> Vec<(String, Vec<String>)> {
    let Ok(r) = crate::api::third_party().get(format!("{BUCKET}/manifest.json")).header("Accept", "application/json").send().await else { return vec![] };
    if !r.status().is_success() {
        return vec![];
    }
    let Ok(root) = r.json::<Value>().await else { return vec![] };
    let Some(cat) = find_key(&root, "mc_java_servers").and_then(|c| c.as_object()) else { return vec![] };
    let types = cat.get("types").and_then(|t| t.as_object()).unwrap_or(cat);
    let mut out: Vec<(String, Vec<String>)> = types.iter().map(|(k, v)| (k.clone(), versions_of(v))).filter(|(_, v)| !v.is_empty()).collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

fn digits_filter(e: &adw::EntryRow, keep: impl Fn(char) -> bool, max: usize) {
    let raw = e.text().to_string();
    let c: String = raw.chars().filter(|c| keep(*c)).take(max).collect();
    if c != raw {
        e.set_text(&c);
        e.set_position(-1);
    }
}

struct Form {
    win: Window,
    api: Api,
    page: adw::NavigationPage,
    hb: adw::HeaderBar,
    existing: RefCell<Vec<ServerSummary>>,
    catalog: RefCell<Vec<(String, Vec<String>)>>,
    catalog_loading: Cell<bool>,
    edition: Cell<Edition>,
    kind: RefCell<String>,
    stack: gtk::Stack,
    error: gtk::Box,
    name: adw::EntryRow,
    java: gtk::Box,
    cat_spin: adw::Spinner,
    types: gtk::Box,
    version: adw::EntryRow,
    version_menu: gtk::MenuButton,
    version_note: gtk::Label,
    mem_min: adw::EntryRow,
    mem_max: adw::EntryRow,
    port: adw::EntryRow,
    port_note: gtk::Label,
    eula: gtk::CheckButton,
    start_after: adw::SwitchRow,
    problem: gtk::Label,
    create: gtk::Button,
    progress_title: gtk::Label,
    progress_body: gtk::Label,
    done: gtk::Box,
}

pub fn open(win: &Window) {
    let form = build(win);
    win.push(&form.page);
    form.load();
}

fn boxed(row: &impl IsA<gtk::Widget>) -> gtk::ListBox {
    let l = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).hexpand(true).build();
    l.append(row);
    l
}

fn note() -> gtk::Label {
    let l = label("", &["dim-label", "caption"]);
    l.set_margin_start(6);
    l.set_margin_end(6);
    l
}

/// A field with its supporting text right under it.
fn pair(a: &impl IsA<gtk::Widget>, b: &impl IsA<gtk::Widget>) -> gtk::Box {
    let v = vbox(6);
    v.append(a);
    v.append(b);
    v
}

fn build(win: &Window) -> Rc<Form> {
    let col = column();
    col.set_spacing(16);
    let error = vbox(0);
    col.append(&error);

    // Edition
    col.append(&ctrl_label(t("Edition")));
    let tg = adw::ToggleGroup::builder().homogeneous(true).build();
    for (n, icon) in [("Java", "crafty-servers-symbolic"), ("Bedrock", "phone-symbolic")] {
        let c = adw::ButtonContent::builder().label(n).icon_name(icon).build();
        tg.add(adw::Toggle::builder().name(n).child(&c).build());
    }
    tg.set_active(0);
    col.append(&tg);

    let name = entry_row(t("Server name"), "");
    col.append(&boxed(&name));

    // Java: software, version, memory
    let java = vbox(16);
    java.append(&ctrl_label(t("Server software")));
    let cat_spin = adw::Spinner::new();
    cat_spin.set_halign(gtk::Align::Start);
    java.append(&cat_spin);
    let types = vbox(0);
    java.append(&types);
    let version = entry_row(t("Minecraft version"), "");
    version.set_tooltip_text(Some(t("e.g. 1.21.4")));
    version.set_input_hints(gtk::InputHints::NO_SPELLCHECK);
    let version_menu = gtk::MenuButton::builder().icon_name("pan-down-symbolic").tooltip_text(t("Choose a version")).valign(gtk::Align::Center).css_classes(["flat"]).build();
    version.add_suffix(&version_menu);
    let version_note = note();
    java.append(&pair(&boxed(&version), &version_note));
    java.append(&ctrl_label(t("Memory (GB)")));
    let mem = hbox(12);
    mem.set_homogeneous(true);
    let mem_min = entry_row(t("Minimum"), "2");
    let mem_max = entry_row(t("Maximum"), "4");
    for e in [&mem_min, &mem_max] {
        e.set_input_purpose(gtk::InputPurpose::Number);
        mem.append(&boxed(e));
    }
    java.append(&mem);
    col.append(&java);

    let port = entry_row(t("Game port"), "");
    port.set_input_purpose(gtk::InputPurpose::Digits);
    let port_note = note();
    col.append(&pair(&boxed(&port), &port_note));

    // EULA and start
    let eg = adw::PreferencesGroup::new();
    let eula = gtk::CheckButton::builder().valign(gtk::Align::Center).build();
    let er = row(t("I agree to the Minecraft EULA"), None, None);
    er.add_prefix(&eula);
    er.set_activatable_widget(Some(&eula));
    let read = gtk::Button::builder().label(t("Read")).css_classes(["flat"]).valign(gtk::Align::Center).build();
    let w = win.clone();
    read.connect_clicked(move |_| open_uri(w.widget(), "https://www.minecraft.net/eula"));
    er.add_suffix(&read);
    eg.add(&er);
    let start_after = adw::SwitchRow::builder().title(t("Start the server when it's ready")).active(true).build();
    eg.add(&start_after);
    col.append(&eg);

    let problem = label("", &["dim-label", "caption"]);
    col.append(&problem);
    let create = gtk::Button::builder().label(t("Create server")).css_classes(["pill", "suggested-action", "big-button"]).build();
    col.append(&create);
    col.append(&label(t("Needs an API key or account with permission to create servers in Crafty."), &["dim-label", "caption"]));

    // Progress and done
    let progress = vbox(12);
    progress.set_valign(gtk::Align::Center);
    progress.set_vexpand(true);
    progress.set_margin_start(32);
    progress.set_margin_end(32);
    let sp = adw::Spinner::new();
    sp.set_size_request(48, 48);
    sp.set_halign(gtk::Align::Center);
    progress.append(&sp);
    let progress_title = gtk::Label::builder().css_classes(["title-2"]).wrap(true).justify(gtk::Justification::Center).build();
    let progress_body = gtk::Label::builder().css_classes(["dim-label"]).wrap(true).justify(gtk::Justification::Center).build();
    progress.append(&progress_title);
    progress.append(&progress_body);
    let done = vbox(12);
    done.set_valign(gtk::Align::Center);
    done.set_vexpand(true);
    done.set_margin_start(32);
    done.set_margin_end(32);

    let stack = gtk::Stack::builder().transition_type(gtk::StackTransitionType::Crossfade).build();
    stack.add_named(&scrolled(&col), Some("form"));
    stack.add_named(&adw::Clamp::builder().maximum_size(480).child(&progress).build(), Some("progress"));
    stack.add_named(&adw::Clamp::builder().maximum_size(480).child(&done).build(), Some("done"));
    let (page, hb) = sub_page(t("New server"), None, &stack);

    let form = Rc::new(Form {
        win: win.clone(),
        api: win.api(),
        page,
        hb,
        existing: RefCell::default(),
        catalog: RefCell::default(),
        catalog_loading: Cell::new(true),
        edition: Cell::new(Edition::Java),
        kind: RefCell::new("paper".into()),
        stack,
        error,
        name,
        java,
        cat_spin,
        types,
        version,
        version_menu,
        version_note,
        mem_min,
        mem_max,
        port,
        port_note,
        eula,
        start_after,
        problem,
        create,
        progress_title,
        progress_body,
        done,
    });

    let fm = form.clone();
    tg.connect_active_notify(move |g| {
        fm.edition.set(if g.active() == 1 { Edition::Bedrock } else { Edition::Java });
        fm.java.set_visible(fm.edition.get() == Edition::Java);
        fm.suggest_port();
        fm.validate();
    });
    let fm = form.clone();
    form.name.connect_changed(move |e| {
        let raw = e.text().to_string();
        if raw.chars().count() > 48 {
            e.set_text(&raw.chars().take(48).collect::<String>());
            e.set_position(-1);
        }
        fm.validate();
    });
    let fm = form.clone();
    form.version.connect_changed(move |e| {
        let raw = e.text().to_string();
        let c: String = raw.trim().chars().take(32).collect();
        if c != raw {
            e.set_text(&c);
            e.set_position(-1);
        }
        fm.validate();
    });
    for e in [&form.mem_min, &form.mem_max] {
        let fm = form.clone();
        e.connect_changed(move |e| {
            digits_filter(e, |c| c.is_ascii_digit() || c == '.' || c == ',', 5);
            fm.validate();
        });
    }
    let fm = form.clone();
    form.port.connect_changed(move |e| {
        digits_filter(e, |c| c.is_ascii_digit(), 5);
        fm.validate();
    });
    let fm = form.clone();
    form.eula.connect_toggled(move |_| fm.validate());
    let fm = form.clone();
    form.create.connect_clicked(move |_| fm.submit());
    form.render_types();
    form.suggest_port();
    form.validate();
    form
}

impl Form {
    fn load(self: &Rc<Self>) {
        let (me, api) = (self.clone(), self.api.clone());
        rt::spawn_local(async move {
            let list = rt::run(async move { api.servers().await.unwrap_or_default() }).await;
            me.existing.replace(list);
            me.suggest_port();
            me.validate();
        });
        let me = self.clone();
        rt::spawn_local(async move {
            let cat = rt::run(load_catalog()).await;
            me.catalog.replace(cat);
            me.catalog_loading.set(false);
            me.render_types();
            me.validate();
        });
    }

    fn versions(&self) -> Vec<String> {
        let k = self.kind.borrow();
        self.catalog.borrow().iter().find(|(n, _)| *n == *k).map(|(_, v)| v.clone()).unwrap_or_default()
    }

    /// Fills in a free port once the existing servers are known, unless the user typed one.
    fn suggest_port(&self) {
        let cur = self.port.text();
        if !(cur.is_empty() || cur == "25565" || cur == "19132") {
            return;
        }
        let java = self.edition.get() == Edition::Java;
        let used: Vec<i64> = self.existing.borrow().iter().filter_map(|s| s.port).collect();
        let mut p: i64 = if java { 25565 } else { 19132 };
        while used.contains(&p) {
            p += if java { 1 } else { 2 }; // Bedrock also uses port+1 for IPv6
        }
        self.port.set_text(&p.to_string());
    }

    /// The type chips and the version list for the chosen type.
    fn render_types(self: &Rc<Self>) {
        self.cat_spin.set_visible(self.catalog_loading.get());
        clear(&self.types);
        let names: Vec<String> = {
            let c = self.catalog.borrow();
            if c.is_empty() { FALLBACK_TYPES.iter().map(|s| s.to_string()).collect() } else { c.iter().map(|(n, _)| n.clone()).collect() }
        };
        let fl = flow();
        let cur = self.kind.borrow().clone();
        let mut first: Option<gtk::ToggleButton> = None;
        for n in names {
            let tb = gtk::ToggleButton::builder().label(capitalize(&n)).css_classes(["chip"]).active(n == cur).build();
            match &first {
                Some(f) => tb.set_group(Some(f)),
                None => first = Some(tb.clone()),
            }
            let me = self.clone();
            tb.connect_toggled(move |b| {
                if b.is_active() {
                    me.kind.replace(n.clone());
                    me.render_versions();
                }
            });
            fl.insert(&tb, -1);
        }
        self.types.append(&fl);
        self.render_versions();
    }

    fn render_versions(self: &Rc<Self>) {
        let versions = self.versions();
        if !versions.is_empty() && !versions.iter().any(|v| *v == self.version.text()) {
            self.version.set_text(&versions[0]);
        }
        self.version_menu.set_visible(!versions.is_empty());
        self.version_note.set_label(if versions.is_empty() && !self.catalog_loading.get() { t("Couldn't load the version list, so type the exact version.") } else { t("Pick from the list or type a version.") });
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["navigation-sidebar"]).build();
        for v in versions.iter().take(60) {
            let r = gtk::ListBoxRow::builder().child(&gtk::Label::builder().label(v).xalign(0.0).build()).build();
            r.set_widget_name(v);
            list.append(&r);
        }
        let pop = gtk::Popover::builder().child(&gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).max_content_height(360).propagate_natural_height(true).child(&list).build()).build();
        let (me, p2) = (self.clone(), pop.clone());
        list.connect_row_activated(move |_, r| {
            me.version.set_text(&r.widget_name());
            p2.popdown();
        });
        // The old menu's buttons hold this screen: it goes (release.rs).
        if let Some(old) = self.version_menu.popover() {
            self.version_menu.set_popover(None::<&gtk::Popover>);
            crate::ui::release::removed(&old);
        }
        self.version_menu.set_popover(Some(&pop));
        self.validate();
    }

    fn gb(s: &str) -> Option<f64> {
        s.replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite())
    }

    /// What still keeps the form from being sent, or None.
    fn problem(&self) -> Option<&'static str> {
        let name = self.name.text().trim().to_string();
        let port = self.port.text().parse::<i64>().ok();
        let java = self.edition.get() == Edition::Java;
        let (min, max) = (Self::gb(&self.mem_min.text()), Self::gb(&self.mem_max.text()));
        if name.chars().count() < 2 {
            Some(t("Give the server a name"))
        } else if self.existing.borrow().iter().any(|s| s.name.to_lowercase() == name.to_lowercase()) {
            Some(t("A server with that name already exists"))
        } else if !port.is_some_and(|p| (1024..=65535).contains(&p)) {
            Some(t("Port must be between 1024 and 65535"))
        } else if java && self.version.text().trim().is_empty() {
            Some(t("Choose a version"))
        } else if java && !matches!((min, max), (Some(a), Some(b)) if a > 0.0 && b >= a) {
            Some(t("Memory: max must be at least min, and both above 0"))
        } else if !self.eula.is_active() {
            Some(t("Accept the Minecraft EULA to continue"))
        } else {
            None
        }
    }

    fn validate(&self) {
        let port = self.port.text().parse::<i64>().ok();
        let taken = port.is_some() && self.existing.borrow().iter().any(|s| s.port == port);
        self.port_note.set_label(if taken {
            t("Another server already uses this port.")
        } else if self.edition.get() == Edition::Bedrock {
            t("Crafty checks this port. If you change it, set the same server-port in server.properties after creating.")
        } else {
            t("Suggested: the first port none of your servers use.")
        });
        if taken {
            self.port_note.add_css_class("error");
            self.port.add_css_class("error");
        } else {
            self.port_note.remove_css_class("error");
            self.port.remove_css_class("error");
        }
        let p = self.problem();
        self.problem.set_label(p.unwrap_or(""));
        self.problem.set_visible(p.is_some());
        self.create.set_sensitive(p.is_none());
    }

    fn body(&self) -> Value {
        let name = self.name.text().trim().to_string();
        let port: i64 = self.port.text().parse().unwrap_or(0);
        let gb = |s: &str| {
            let v = Self::gb(s).unwrap_or(0.0);
            if v.fract() == 0.0 { json!(v as i64) } else { json!(v) }
        };
        match self.edition.get() {
            Edition::Java => json!({
                "name": name,
                "monitoring_type": "minecraft_java",
                "minecraft_java_monitoring_data": {"host": "127.0.0.1", "port": port},
                "create_type": "minecraft_java",
                "minecraft_java_create_data": {
                    "create_type": "download_jar",
                    "download_jar_create_data": {
                        "category": "mc_java_servers",
                        "type": *self.kind.borrow(),
                        "version": self.version.text().trim(),
                        "mem_min": gb(&self.mem_min.text()),
                        "mem_max": gb(&self.mem_max.text()),
                        "server_properties_port": port,
                    }
                }
            }),
            Edition::Bedrock => json!({
                "name": name,
                "monitoring_type": "minecraft_bedrock",
                "minecraft_bedrock_monitoring_data": {"host": "127.0.0.1", "port": port},
                "create_type": "minecraft_bedrock",
                "minecraft_bedrock_create_data": {
                    "create_type": "download_exe",
                    "download_exe_create_data": {"agree_to_eula": true}
                }
            }),
        }
    }

    fn set_busy(&self, busy: bool) {
        // Leaving mid-creation is fine for Crafty, but the page waits while busy, as on Android.
        self.page.set_can_pop(!busy);
        self.hb.set_show_back_button(!busy);
    }

    fn progress(&self, title: &str, body: Option<&str>) {
        self.progress_title.set_label(title);
        self.progress_body.set_label(body.unwrap_or(""));
        self.progress_body.set_visible(body.is_some());
        self.stack.set_visible_child_name("progress");
    }

    fn show_error(self: &Rc<Self>, text: &str) {
        clear(&self.error);
        let me = self.clone();
        self.error.append(&error_banner(text, Some(Rc::new(move || clear(&me.error)))));
    }

    fn submit(self: &Rc<Self>) {
        if self.problem().is_some() || self.stack.visible_child_name().as_deref() != Some("form") {
            return;
        }
        clear(&self.error);
        let body = self.body();
        let name = self.name.text().trim().to_string();
        let start_after = self.start_after.is_active();
        let me = self.clone();
        self.set_busy(true);
        self.progress(t("Creating the server…"), None);
        rt::spawn_local(async move {
            let api = me.api.clone();
            let created = rt::run(async move { api.create_server(body).await }).await;
            let id = match created {
                Ok(id) => id,
                Err(e) => {
                    me.set_busy(false);
                    me.stack.set_visible_child_name("form");
                    me.show_error(if e.message.trim().is_empty() { t("Crafty couldn't create the server.") } else { &e.message });
                    return;
                }
            };
            // Crafty downloads the server files in the background; wait until it's done.
            let started = glib::monotonic_time() / 1_000_000;
            let mut ready = false;
            loop {
                let secs = glib::monotonic_time() / 1_000_000 - started;
                if secs >= DOWNLOAD_TIMEOUT_S {
                    break;
                }
                if me.page.parent().is_none() {
                    return; // signed out or the page is gone
                }
                me.progress(t("Downloading server files…"), Some(&f("Crafty is fetching the server software. This usually takes under a minute ({seconds}s so far).", &[("seconds", &secs)])));
                let (api, id2) = (me.api.clone(), id.clone());
                let s = rt::run(async move { api.stats(&id2).await }).await;
                if let Ok(s) = s {
                    if !s.importing && !s.updating {
                        ready = true;
                        break;
                    }
                }
                glib::timeout_future(Duration::from_secs(2)).await;
            }
            if !ready {
                return me.show_done(&id, &name, false, Some(t("Crafty is still preparing the server. Start it from its page once it's ready.").into()));
            }
            if !start_after {
                return me.show_done(&id, &name, false, None);
            }
            me.progress(t("Starting the server…"), None);
            let (api, id2) = (me.api.clone(), id.clone());
            let r = rt::run(async move {
                // The user accepted the EULA in the form; Java servers need it written to eula.txt.
                if let Ok(Some(info)) = api.server_info(&id2).await {
                    if let (Some(path), false) = (info.path.as_deref(), info.is_bedrock()) {
                        api.accept_eula(&id2, path).await?;
                    }
                }
                api.action(&id2, "start_server", None).await.map(|_| ())
            })
            .await;
            match r {
                Ok(()) => me.show_done(&id, &name, true, None),
                Err(e) if e.kind == crate::api::NO_ANSWER => me.show_done(&id, &name, false, Some(e.message)),
                Err(e) => me.show_done(&id, &name, false, Some(f("Created, but starting failed: {error}", &[("error", &e.message)]))),
            }
        });
    }

    fn show_done(self: &Rc<Self>, id: &str, name: &str, started: bool, note: Option<String>) {
        self.set_busy(false);
        let d = &self.done;
        clear(d);
        let icon = gtk::Image::from_icon_name("object-select-symbolic");
        icon.set_pixel_size(56);
        icon.add_css_class("accent");
        d.append(&icon);
        let title = if started { f("{name} is starting", &[("name", &name)]) } else { f("{name} was created", &[("name", &name)]) };
        d.append(&gtk::Label::builder().label(&title).css_classes(["title-2"]).wrap(true).justify(gtk::Justification::Center).build());
        if let Some(n) = note {
            d.append(&gtk::Label::builder().label(&n).css_classes(["dim-label"]).wrap(true).justify(gtk::Justification::Center).build());
        }
        let open = gtk::Button::builder().label(t("Open server")).css_classes(["pill", "suggested-action"]).margin_top(12).build();
        let (w, id, name) = (self.win.clone(), id.to_string(), name.to_string());
        open.connect_clicked(move |_| {
            if !w.nav().pop_to_tag("home") {
                w.pop();
            }
            crate::ui::server::open(&w, &id, &name);
        });
        d.append(&open);
        let back = gtk::Button::builder().label(t("Back to servers")).css_classes(["flat"]).halign(gtk::Align::Center).build();
        let w = self.win.clone();
        back.connect_clicked(move |_| w.pop());
        d.append(&back);
        self.stack.set_visible_child_name("done");
    }
}
