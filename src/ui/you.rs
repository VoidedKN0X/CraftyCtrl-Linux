// SPDX-License-Identifier: GPL-3.0-only
//! The You page (YouScreen.kt), opened from the profile picture: who you're signed in as and on which
//! panel, the panel's users, roles and audit log, the other panels, Settings, signing out, and About.

use adw::prelude::*;

use crate::data::{session, trust};
use crate::i18n::{f, t};
use crate::rt;
use crate::ui::ctrl::*;
use crate::ui::widgets::*;
use crate::ui::window::Window;

const SPONSOR_URL: &str = "https://github.com/sponsors/VoidedKN0X";
const REPO_URL: &str = "https://github.com/VoidedKN0X/CraftyCtrl-Linux";
const ISSUES_URL: &str = "https://github.com/VoidedKN0X/CraftyCtrl-Linux/issues";
const LICENCE_URL: &str = "https://www.gnu.org/licenses/gpl-3.0.html";

/// For checking screens on a device: CRAFTYCTRL_PAGE=you|settings|users|roles|audit|create|add|lockon|server:<id>|manage:<page>:<id>|file:<id>:<path>.
pub fn open_named(w: &Window, name: &str) {
    let mut parts = name.splitn(3, ':');
    match (parts.next().unwrap_or(""), parts.next(), parts.next()) {
        ("settings", _, _) => w.push(&crate::ui::settings::page(w)),
        ("users", _, _) => w.push(&crate::ui::panel::users_page(w)),
        ("roles", _, _) => w.push(&crate::ui::panel::roles_page(w)),
        ("audit", _, _) => w.push(&crate::ui::panel::audit_page(w)),
        ("create", _, _) => crate::ui::create::open(w),
        ("add", _, _) => w.push(&crate::ui::login::page(w, crate::ui::login::For::Adding, None)),
        ("lockon", _, _) => crate::ui::lock::enable(w),
        ("lockoff", _, _) => crate::ui::lock::disable(w),
        ("server", Some(id), _) => crate::ui::server::open(w, id, ""),
        ("manage", Some(p), Some(id)) => {
            let page = match p {
                "properties" => crate::ui::manage::ManagePage::Properties,
                "players" => crate::ui::manage::ManagePage::Players,
                "addons" => crate::ui::manage::ManagePage::Addons,
                "logs" => crate::ui::manage::ManagePage::Logs,
                _ => crate::ui::manage::ManagePage::Options,
            };
            crate::ui::manage::open(w, page, id);
        }
        ("file", Some(id), Some(path)) => w.push(&crate::ui::files::editor_page(w, id, path)),
        _ => w.push(&page(w)),
    }
}

const NAME: &str = "you-page";

pub fn page(win: &Window) -> adw::NavigationPage {
    let col = column();
    let Some(panel) = win.panel() else { return sub_page(t("Profile"), None, &scrolled(&col)).0 };
    let host = panel.host();
    let username = panel.username.clone().filter(|u| !u.trim().is_empty());

    // Account: the accent picture, who you are, and the panel address in mono.
    let head = hbox(16);
    head.set_margin_start(8);
    head.set_margin_bottom(8);
    let tile = gtk::Label::builder().label(username.as_deref().map(initials_of).unwrap_or_else(|| "◆".into())).css_classes(["avatar-tile"]).valign(gtk::Align::Center).build();
    head.append(&tile);
    let info = vbox(4);
    info.set_valign(gtk::Align::Center);
    let name = label(username.as_deref().unwrap_or(t("API key")), &["title-2"]);
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    name.set_wrap(false);
    info.append(&name);
    info.append(&label(&host, &["data"]));
    info.append(&label(if panel.mode == session::API_KEY { t("Signed in with a Crafty API key") } else { t("Signed in with your Crafty username and password") }, &["dim-label", "caption"]));
    head.append(&info);
    col.append(&head);

    let g = group(Some(t("Crafty panel")), None);
    let http = trust::is_http(&panel.url);
    let mut sub = vec![];
    if panel.url.split("://").nth(1) != Some(host.as_str()) {
        sub.push(panel.url.clone());
    }
    if http {
        sub.push(t("Not encrypted (HTTP)").to_string());
    }
    let r = if http { row_tinted(&host, Some(&sub.join(" · ")), "channel-insecure-symbolic", "error-text") } else { row(&host, Some(&sub.join(" · ")), Some("crafty-servers-symbolic")) };
    g.add(&r);
    // A self-signed certificate that was confirmed by its fingerprint when signing in.
    if let Some(pin) = trust::pin_for(&panel.url) {
        g.add(&row(t("Certificate confirmed by fingerprint"), Some(&pin), Some("channel-secure-symbolic")));
    }
    col.append(&g);

    // Panel-wide things; Crafty decides who may open them.
    let g = group(Some(t("Manage the panel")), None);
    let w = win.clone();
    g.add(&nav_row(t("Users"), Some(t("Who can sign in to Crafty, their roles and permissions")), Some("avatar-default-symbolic"), move || w.push(&crate::ui::panel::users_page(&w))));
    let w = win.clone();
    g.add(&nav_row(t("Roles"), Some(t("Which servers a group of users can reach, and what they may do there")), Some("system-users-symbolic"), move || w.push(&crate::ui::panel::roles_page(&w))));
    let w = win.clone();
    g.add(&nav_row(t("Audit log"), Some(t("Who did what in Crafty, and from where")), Some("document-open-recent-symbolic"), move || w.push(&crate::ui::panel::audit_page(&w))));
    col.append(&g);

    // The other panels CraftyCtrl is signed in to: tap one to switch to it.
    let g = group(Some(t("Other panels")), Some(t("CraftyCtrl stays signed in to every panel here; tap one to switch to it. Server alerts and push only watch the panel that is on screen.")));
    for p in session::others() {
        let shown = p.url.split("://").nth(1).unwrap_or(&p.url).to_string();
        let (w, p2) = (win.clone(), p.clone());
        let r = action_row(&shown, Some(p.username.as_deref().unwrap_or(t("API key"))), Some("crafty-servers-symbolic"), move || crate::ui::login::switch_to(&w, &p2));
        let rm = gtk::Button::from_icon_name("system-log-out-symbolic");
        rm.add_css_class("flat");
        rm.set_valign(gtk::Align::Center);
        rm.set_tooltip_text(Some(t("Remove this panel")));
        let (w, p2) = (win.clone(), p.clone());
        rm.connect_clicked(move |_| {
            let (w2, p3) = (w.clone(), p2.clone());
            let shown = p2.url.split("://").nth(1).unwrap_or(&p2.url).to_string();
            confirm(w.widget(), t("Remove this panel?"), &f("CraftyCtrl forgets its login for {panel} on this phone. The panel itself isn't touched.", &[("panel", &shown)]), t("Remove this panel"), true, move || {
                let (w3, p4) = (w2.clone(), p3.clone());
                rt::spawn_local(async move {
                    if !rt::run(async move { session::remove_other(&p4).await }).await {
                        w3.toast(t("This couldn't be saved. Is this phone's storage full?"));
                        return;
                    }
                    crate::ui::settings::rebuild_top(&w3, NAME, page);
                });
            });
        });
        r.add_suffix(&rm);
        g.add(&r);
    }
    let w = win.clone();
    g.add(&nav_row(t("Add a panel"), Some(t("Sign in to another Crafty panel, or to this one as another user")), Some("list-add-symbolic"), move || w.push(&crate::ui::login::page(&w, crate::ui::login::For::Adding, None))));
    col.append(&g);

    let g = group(None, None);
    let w = win.clone();
    g.add(&nav_row(t("Settings"), Some(t("Appearance, notifications, privacy and security, live stats")), Some("emblem-system-symbolic"), move || w.push(&crate::ui::settings::page(&w))));
    let w = win.clone();
    g.add(&danger_row(t("Sign out"), None, "system-log-out-symbolic", move || {
        let w2 = w.clone();
        confirm(w.widget(), t("Sign out of Crafty?"), t("CraftyCtrl forgets your login on this phone, and server alerts stop until you sign in again. The panel address and username stay filled in for next time. Your servers on Crafty aren't touched."), t("Sign out"), true, move || w2.sign_out(None));
    }));
    col.append(&g);

    let g = group(Some(t("About")), None);
    for (title, sub, icon, url) in [
        (t("Report a bug"), t("Found a problem or have an idea? Open an issue on GitHub"), "dialog-warning-symbolic", ISSUES_URL),
        (t("Source code"), "github.com/VoidedKN0X/CraftyCtrl-Linux", "text-x-generic-symbolic", REPO_URL),
        (t("Licence"), t("GNU General Public License v3.0"), "x-office-document-symbolic", LICENCE_URL),
    ] {
        let w = win.clone();
        g.add(&nav_row(title, Some(sub), Some(icon), move || open_uri(w.widget(), url)));
    }
    col.append(&g);
    let w = win.clone();
    let support = gtk::Button::new();
    support.set_child(Some(&adw::ButtonContent::builder().icon_name("emblem-favorite-symbolic").label(t("Support CraftyCtrl")).halign(gtk::Align::Center).build()));
    support.add_css_class("suggested-action");
    support.add_css_class("big-button");
    support.set_margin_top(8);
    support.connect_clicked(move |_| open_uri(w.widget(), SPONSOR_URL));
    col.append(&support);
    let v = label(&f("CraftyCtrl {version} · VKNXWorks", &[("version", &env!("CARGO_PKG_VERSION"))]), &["dim-label", "caption"]);
    v.set_halign(gtk::Align::Center);
    v.set_justify(gtk::Justification::Center);
    v.set_margin_top(8);
    col.append(&v);
    let b = label(&t("Google-free · Telemetry-free · ARM64").to_uppercase(), &["footer-badges"]);
    // (Its whole width, the text in the middle: an own width would be the narrowest one, in two lines.)
    b.set_xalign(0.5);
    b.set_justify(gtk::Justification::Center);
    col.append(&b);
    let page = sub_page(t("Profile"), None, &scrolled(&col)).0;
    page.set_widget_name(NAME);
    page
}
