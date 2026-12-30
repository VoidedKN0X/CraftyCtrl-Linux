// SPDX-License-Identifier: GPL-3.0-only
//! Sign-in (LoginScreen.kt, SessionViewModel): the panel address, an API key or username and password
//! (with a 2FA code), the plain-HTTP warning, and confirming a self-signed certificate by its fingerprint.
//! Also used to add another panel next to the one that's signed in.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

use crate::api::{self, Api, Token};
use crate::data::{session, trust};
use crate::i18n::{f, t};
use crate::rt;
use crate::ui::ctrl::*;
use crate::ui::widgets::*;
use crate::ui::window::Window;

/// Why the form is shown.
#[derive(Clone, Copy, PartialEq)]
pub enum For {
    /// Nobody is signed in.
    First,
    /// Another panel, next to the one that's signed in.
    Adding,
    /// Crafty refuses the saved login. It stays until another one works.
    Again,
}

struct Form {
    url: adw::EntryRow,
    api_key: adw::PasswordEntryRow,
    username: adw::EntryRow,
    password: adw::PasswordEntryRow,
    totp: adw::EntryRow,
    password_mode: RefCell<bool>,
    error: gtk::Label,
    button: gtk::Button,
    busy: RefCell<bool>,
}

/// Switches to another signed-in panel.
pub fn switch_to(win: &Window, panel: &session::Panel) {
    let (w, p) = (win.clone(), panel.clone());
    rt::spawn_local(async move {
        let token: Result<Option<String>, &'static str> = rt::run(async move {
            // Read first: without an answer from the keyring nothing changes, and nobody is signed out.
            let token = session::token(&p).await.map_err(|()| t("This phone's keyring didn't answer, so nothing was changed. Try again."))?;
            if !session::activate(&p).await {
                return Err(t("This couldn't be saved. Is this phone's storage full?"));
            }
            session::sync_background_copy(crate::data::prefs::load().alerts_enabled).await;
            Ok(token)
        })
        .await;
        let token = match token {
            Ok(token) => token,
            Err(why) => {
                crate::data::guard::ask_again();
                w.toast(why);
                return;
            }
        };
        crate::data::snapshots::reset();
        match token {
            Some(tok) => {
                session::set_live_token(Some(tok));
                crate::bg::sync();
                w.show_main();
            }
            None => {
                let _ = rt::run(session::sign_out()).await;
                w.show_login(Some(t("The saved login for that panel can't be read any more. Sign in again.").into()));
            }
        }
    });
}

/// The keyring doesn't answer: never the sign-in form, as nobody is signed out.
pub fn waiting() -> adw::NavigationPage {
    let again: Rc<dyn Fn()> = Rc::new(|| {
        if let Some(w) = Window::current() {
            w.try_now();
        }
    });
    let p = crate::ui::ctrl::empty_state("system-lock-screen-symbolic", t("Your sign-in can't be read now"), t("This phone's keyring isn't answering, and it keeps your sign-in. You're not signed out: CraftyCtrl goes on by itself when the keyring answers."), Some((t("Try again"), again)));
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&adw::HeaderBar::builder().show_title(false).build());
    tv.set_content(Some(&p));
    adw::NavigationPage::builder().title("CraftyCtrl").child(&tv).build()
}

pub fn page(win: &Window, why: For, message: Option<String>) -> adw::NavigationPage {
    let adding = why == For::Adding;
    let before = session::active().filter(|_| why == For::Again);
    let col = vbox(16);
    col.set_margin_start(24);
    col.set_margin_end(24);
    col.set_margin_top(32);
    col.set_margin_bottom(32);
    let icon = gtk::Image::from_icon_name("com.vknxworks.CraftyCtrl");
    icon.set_pixel_size(84);
    icon.set_halign(gtk::Align::Start);
    col.append(&icon);
    let head = vbox(4);
    head.append(&wordmark("Crafty"));
    let title = gtk::Label::new(Some("CraftyCtrl"));
    title.add_css_class("header-title");
    title.set_xalign(0.0);
    head.append(&title);
    head.append(&label(t("Connect to your Crafty Controller panel."), &["dim-label"]));
    if why == For::First {
        if let Some(why) = crate::ui::backup_whole::why_empty(&session::path(), false) {
            head.append(&label(why, &["error-text"]));
        }
    }
    col.append(&head);

    let g = adw::PreferencesGroup::new();
    let url = adw::EntryRow::builder().title(t("Panel address")).text(before.as_ref().map_or_else(|| if adding { String::new() } else { session::last_url() }, |p| p.url.clone())).build();
    crate::ui::hint::fits(&url);
    url.set_input_purpose(gtk::InputPurpose::Url);
    url.set_input_hints(gtk::InputHints::NO_SPELLCHECK | gtk::InputHints::LOWERCASE);
    g.add(&url);
    col.append(&g);
    let http_warn = label(t("Not encrypted (HTTP). Your login is sent in the clear. Fine on your home network or a VPN, risky anywhere else."), &["error-text", "caption"]);
    http_warn.set_visible(false);
    col.append(&http_warn);

    // API key or password, as on Android's segmented buttons.
    let seg = hbox(0);
    seg.add_css_class("linked");
    seg.add_css_class("segmented");
    seg.set_homogeneous(true);
    let b_key = gtk::ToggleButton::with_label(t("API key"));
    let b_pw = gtk::ToggleButton::with_label(t("Password"));
    b_pw.set_group(Some(&b_key));
    b_key.set_active(true);
    // (Large text: two lines, rather than a page wider than the screen.)
    crate::ui::fit::button(b_key.upcast_ref());
    crate::ui::fit::button(b_pw.upcast_ref());
    seg.append(&b_key);
    seg.append(&b_pw);
    col.append(&seg);

    let key_box = vbox(8);
    let kg = adw::PreferencesGroup::new();
    let api_key = adw::PasswordEntryRow::builder().title(t("API key")).build();
    crate::ui::hint::fits(&api_key);
    kg.add(&api_key);
    key_box.append(&kg);
    key_box.append(&label(t("In Crafty, open your profile → API Keys → Generate. Give the key only the servers and permissions you want this phone to have."), &["dim-label", "caption"]));
    col.append(&key_box);

    let pw_box = vbox(8);
    let pg = adw::PreferencesGroup::new();
    let username = adw::EntryRow::builder().title(t("Username")).text(if adding { String::new() } else { session::last_username() }).build();
    crate::ui::hint::fits(&username);
    username.set_input_hints(gtk::InputHints::NO_SPELLCHECK | gtk::InputHints::LOWERCASE);
    let password = adw::PasswordEntryRow::builder().title(t("Password")).build();
    crate::ui::hint::fits(&password);
    let totp = crate::ui::widgets::entry_row(t("2FA code (if enabled)"), "");
    totp.set_input_purpose(gtk::InputPurpose::Digits);
    pg.add(&username);
    pg.add(&password);
    pg.add(&totp);
    pw_box.append(&pg);
    pw_box.append(&label(t("Your password isn't stored — only the session token Crafty returns. You'll sign in again when it expires."), &["dim-label", "caption"]));
    pw_box.set_visible(false);
    col.append(&pw_box);

    let error = label(message.as_deref().unwrap_or(""), &[]);
    let err_box = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    err_box.add_css_class("banner-error");
    error.set_hexpand(true);
    err_box.append(&error);
    err_box.set_visible(message.is_some());
    col.append(&err_box);

    let button = gtk::Button::with_label(t("Connect"));
    button.add_css_class("suggested-action");
    button.add_css_class("big-button");
    col.append(&button);

    let form = Rc::new(Form { url: url.clone(), api_key, username, password, totp, password_mode: RefCell::new(false), error: error.clone(), button: button.clone(), busy: RefCell::new(false) });
    let update = {
        let (form, http_warn) = (form.clone(), http_warn.clone());
        Rc::new(move || {
            let u = form.url.text().to_string();
            let normalized = api::normalize_url(&u);
            http_warn.set_visible(!u.trim().is_empty() && trust::is_http(&normalized));
            let ok = !*form.busy.borrow()
                && !u.trim().is_empty()
                && if *form.password_mode.borrow() { !form.username.text().trim().is_empty() && !form.password.text().is_empty() } else { !form.api_key.text().trim().is_empty() };
            form.button.set_sensitive(ok);
        })
    };
    for e in [form.url.clone().upcast::<gtk::Editable>(), form.api_key.clone().upcast(), form.username.clone().upcast(), form.password.clone().upcast()] {
        let u = update.clone();
        e.connect_changed(move |_| u());
    }
    {
        // Only digits, at most 8.
        form.totp.connect_changed(|e| {
            let t0 = e.text().to_string();
            let clean: String = t0.chars().filter(|c| c.is_ascii_digit()).take(8).collect();
            if clean != t0 {
                e.set_text(&clean);
            }
        });
    }
    {
        let (form, u, kb, pb) = (form.clone(), update.clone(), key_box.clone(), pw_box.clone());
        b_pw.connect_toggled(move |b| {
            form.password_mode.replace(b.is_active());
            kb.set_visible(!b.is_active());
            pb.set_visible(b.is_active());
            u();
        });
    }
    let submit: Rc<dyn Fn()> = {
        let (form, w, eb) = (form.clone(), win.clone(), err_box.clone());
        Rc::new(move || submit(&w, &form, &eb))
    };
    {
        let s = submit.clone();
        button.connect_clicked(move |_| s());
    }
    for e in [form.api_key.clone().upcast::<adw::EntryRow>(), form.totp.clone(), form.password.clone().upcast()] {
        let s = submit.clone();
        e.connect_entry_activated(move |_| s());
    }
    update();
    // For checking flows on a device: CRAFTYCTRL_LOGIN="<address> <api key>" fills the form and connects.
    if let Ok(v) = crate::test_env("CRAFTYCTRL_LOGIN") {
        unsafe { std::env::remove_var("CRAFTYCTRL_LOGIN") };
        if let Some((u, k)) = v.split_once(' ') {
            form.url.set_text(u);
            form.api_key.set_text(k);
            let s = submit.clone();
            glib::timeout_add_local_once(std::time::Duration::from_millis(800), move || s());
        }
    }

    if before.is_some_and(|p| p.mode == session::PASSWORD) {
        b_pw.set_active(true);
    }
    if why != For::First {
        let w = win.clone();
        col.append(&flat(t("Cancel"), move |_| w.pop()));
    } else {
        let others = session::others();
        if !others.is_empty() {
            let og = group(Some(t("Panels you are still signed in to")), None);
            for p in others {
                let (w, p2) = (win.clone(), p.clone());
                let sub = p.username.clone().unwrap_or_else(|| t("API key").into());
                og.add(&nav_row(p.url.split("://").nth(1).unwrap_or(&p.url), Some(&sub), Some("network-server-symbolic"), move || switch_to(&w, &p2)));
            }
            col.append(&og);
        }
    }
    let clamp = adw::Clamp::builder().maximum_size(520).child(&col).build();
    let sw = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).child(&clamp).build();
    match why {
        For::First => adw::NavigationPage::builder().title("CraftyCtrl").child(&sw).build(),
        For::Adding => sub_page(t("Add a panel"), None, &sw).0,
        For::Again => sub_page(t("Sign in again"), None, &sw).0,
    }
}

fn show_error(form: &Form, eb: &gtk::Box, text: &str) {
    form.error.set_label(text);
    eb.set_visible(!text.is_empty());
}

fn submit(win: &Window, form: &Rc<Form>, eb: &gtk::Box) {
    if *form.busy.borrow() || !form.button.is_sensitive() {
        return;
    }
    let base = api::normalize_url(&form.url.text());
    // Plain HTTP only after the warning.
    if trust::is_http(&base) && !trust::cleartext_accepted(&base) {
        let (w, form2, eb2, b2) = (win.clone(), form.clone(), eb.clone(), base.clone());
        confirm(win.widget(), t("Use an unencrypted connection?"), &f("{address} uses plain HTTP. CraftyCtrl can connect to it, but then your API key or password, your login token, the console and everything else are sent unencrypted, and anyone on the network can read them. That's fine on your home network or over a VPN, but risky anywhere else. Use https:// if you can.", &[("address", &base)]), t("Use HTTP"), true, move || {
            trust::accept_cleartext(&b2);
            submit(&w, &form2, &eb2);
        });
        return;
    }
    let password_mode = *form.password_mode.borrow();
    let api_key = form.api_key.text().trim().trim_start_matches("Bearer ").trim().to_string();
    let username = form.username.text().trim().to_string();
    let password = form.password.text().to_string();
    let totp = form.totp.text().trim().to_string();
    form.busy.replace(true);
    form.button.set_sensitive(false);
    form.button.set_child(Some(&adw::Spinner::new()));
    show_error(form, eb, "");
    let (w, form, eb) = (win.clone(), form.clone(), eb.clone());
    rt::spawn_local(async move {
        let b2 = base.clone();
        let (u2, p2, t2, k2) = (username.clone(), password.clone(), totp.clone(), api_key.clone());
        let result = rt::run(async move {
            let token = if password_mode { api::login(&b2, &u2, &p2, &t2).await? } else { k2 };
            // Proves the address and token work before saving anything.
            Api::new(&b2, Token::Fixed(token.clone())).servers().await?;
            Ok::<String, api::CraftyError>(token)
        })
        .await;
        let done = |form: &Rc<Form>| {
            form.busy.replace(false);
            form.button.set_label(t("Connect"));
            form.button.set_sensitive(true);
        };
        match result {
            Ok(token) => {
                let panel = session::Panel { url: base.clone(), mode: if password_mode { session::PASSWORD.into() } else { session::API_KEY.into() }, username: password_mode.then(|| username.clone()), sign_in: session::random_uuid() };
                let had_other = session::active().map(|a| a.id() != panel.id()).unwrap_or(false);
                let (p2, tok2) = (panel.clone(), token.clone());
                let saved = rt::run(async move {
                    let r = session::save(&p2, &tok2, true).await;
                    session::sync_background_copy(crate::data::prefs::load().alerts_enabled).await;
                    r
                })
                .await;
                done(&form);
                match saved {
                    Ok(()) => {
                        if had_other {
                            crate::data::snapshots::reset();
                        }
                        session::set_live_token(Some(token));
                        crate::bg::new_login();
                        crate::bg::sync();
                        w.show_main();
                    }
                    Err(e) => show_error(&form, &eb, &e),
                }
            }
            Err(e) => {
                done(&form);
                let msg = if (e.login_refused() || e.code == 403) && !password_mode { t("Crafty rejected that API key.").to_string() } else { e.message.clone() };
                show_error(&form, &eb, &msg);
                // A certificate the phone doesn't trust: read it without sending anything, and let the user
                // confirm it by its fingerprint.
                if e.is_cert() {
                    if let Ok(u) = reqwest::Url::parse(&base) {
                        let (host, port) = (u.host_str().unwrap_or("").to_string(), u.port_or_known_default().unwrap_or(443));
                        let info = rt::run(async move { crate::api::tls::fetch_leaf(&host, port).await }).await;
                        if let Some(info) = info {
                            cert_dialog(&w, &form, &eb, &base, info);
                        }
                    }
                }
            }
        }
    });
}

fn cert_dialog(win: &Window, form: &Rc<Form>, eb: &gtk::Box, base: &str, info: crate::api::tls::CertInfo) {
    let old = trust::pin_for(base);
    let replaces = old.map(|o| !o.eq_ignore_ascii_case(&info.fingerprint)).unwrap_or(false);
    let b = vbox(10);
    b.append(&label(&if replaces { f("{host} now shows another certificate than the one you confirmed. That happens when Crafty made a new one, but it could also be someone else answering in its place. Only continue if the fingerprint below is the one of your own panel.", &[("host", &info.host)]) } else { f("Your phone doesn't trust the certificate of {host}. That is normal for the certificate Crafty makes for itself, but it could also be someone else answering in its place. Only continue if the fingerprint below is the one of your own panel.", &[("host", &info.host)]) }, &[]));
    b.append(&label(&f("Issued to: {subject}", &[("subject", &info.subject)]), &["caption"]));
    if !info.valid_until.is_empty() {
        b.append(&label(&f("Valid until: {date}", &[("date", &info.valid_until)]), &["caption"]));
    }
    b.append(&label(t("SHA-256 fingerprint"), &["heading"]));
    let fp = label(&info.fingerprint, &["mono", "caption"]);
    fp.set_selectable(true);
    b.append(&fp);
    b.append(&label(t("Compare it on the computer that runs Crafty: openssl x509 -in app/config/web/certs/commander.cert.pem -noout -fingerprint -sha256, or open the panel in a browser and look at the certificate's details."), &["caption", "dim-label"]));
    let d = adw::AlertDialog::new(Some(if replaces { t("The certificate changed") } else { t("Check this certificate") }), None);
    d.connect_map(|d| crate::ui::widgets::whole_buttons(d.upcast_ref()));
    d.set_extra_child(Some(&b));
    d.add_responses(&[("cancel", t("Cancel")), ("trust", t("Trust this certificate"))]);
    d.set_response_appearance("trust", adw::ResponseAppearance::Destructive);
    d.set_default_response(Some("cancel"));
    let (w, form, eb, base) = (win.clone(), form.clone(), eb.clone(), base.to_string());
    d.connect_response(None, move |_, r| {
        if r != "trust" {
            return;
        }
        trust::accept_pin(&base, &info.fingerprint);
        submit(&w, &form, &eb);
    });
    d.present(Some(win.widget()));
    auto_respond_named(&d, "trust");
}

/// For checking flows on a device: CRAFTYCTRL_AUTO=<response> answers the next such dialog.
fn auto_respond_named(d: &adw::AlertDialog, response: &'static str) {
    if crate::test_env("CRAFTYCTRL_AUTO").as_deref() != Ok(response) {
        return;
    }
    unsafe { std::env::remove_var("CRAFTYCTRL_AUTO") };
    let d = d.clone();
    glib::timeout_add_local_once(std::time::Duration::from_secs(3), move || {
        d.emit_by_name::<()>("response", &[&response]);
        d.close();
    });
}
