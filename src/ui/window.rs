// SPDX-License-Identifier: GPL-3.0-only
//! The window (MainActivity.kt, AppRoot): signed in or not, the navigation, toasts, the app lock, and
//! signing out when Crafty says the session expired.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;

use crate::api::{Api, Token};
use crate::data::{lock, session};
use crate::i18n::t;
use crate::rt;

#[derive(Clone)]
pub struct Window(Rc<Inner>);

struct Inner {
    win: adw::ApplicationWindow,
    nav: adw::NavigationView,
    toasts: adw::ToastOverlay,
    /// Called after the lock screen closed, so open screens can refresh.
    on_unlock: RefCell<Vec<Box<dyn Fn() -> bool>>>,
    /// Ends the pause before the keyring is asked again.
    again: RefCell<Option<async_channel::Sender<()>>>,
}

thread_local! {
    static CURRENT: RefCell<Option<Window>> = const { RefCell::new(None) };
}

impl Window {
    pub fn new(app: &adw::Application) -> Self {
        let nav = adw::NavigationView::new();
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&nav));
        let win = adw::ApplicationWindow::builder().application(app).title("CraftyCtrl").default_width(400).default_height(800).width_request(360).height_request(120).build();
        crate::ui::cover::install(&win, &toasts);
        crate::ui::calm::dialogs(&win);
        crate::ui::inview::pages(&win);
        crate::ui::touchtext::install(&win);
        crate::ui::widgets::watch_press(&win);
        crate::rt::watch_touch(&win);
        crate::ui::release::watch(&win, &nav);
        win.connect_close_request(|w| {
            if crate::bg::wanted() {
                // Server alerts keep running; the app locks.
                lock::lock();
                w.set_visible(false);
                gtk::glib::Propagation::Stop
            } else {
                CURRENT.with(|c| c.replace(None));
                gtk::glib::Propagation::Proceed
            }
        });
        win.connect_is_active_notify(|w| {
            if w.is_active()
                && let Some(me) = Window::current()
            {
                me.try_now();
            }
            if !w.is_active() {
                lock::left_app();
            } else {
                if lock::needs_unlock() {
                    if let Some(me) = Window::current() {
                        me.show_lock();
                    }
                }
                crate::data::away::here();
            }
        });
        let this = Self(Rc::new(Inner { win, nav, toasts, on_unlock: RefCell::new(vec![]), again: RefCell::new(None) }));
        CURRENT.with(|c| c.replace(Some(this.clone())));
        // Crafty said the token is no longer valid: back to the sign-in form.
        let (tx, rx) = async_channel::unbounded::<()>();
        session::set_unauthorized_channel(tx);
        let w = this.clone();
        rt::spawn_local(async move {
            while rx.recv().await.is_ok() {
                if session::active().is_some() {
                    w.sign_out(Some(t("Your session expired. Sign in again.").to_string()));
                }
            }
        });
        this
    }

    pub fn current() -> Option<Window> {
        CURRENT.with(|c| c.borrow().clone())
    }
    pub fn present(&self) {
        // Locked before it's on the screen again, not once it is.
        if lock::enabled() && lock::needs_unlock() {
            self.show_lock();
        }
        self.0.win.present();
    }
    pub fn widget(&self) -> &adw::ApplicationWindow {
        &self.0.win
    }
    pub fn nav(&self) -> &adw::NavigationView {
        &self.0.nav
    }
    pub fn push(&self, p: &adw::NavigationPage) {
        self.0.nav.push(p);
    }
    pub fn pop(&self) {
        self.0.nav.pop();
    }
    /// Messages sit above the floating tab bar while the tabs show, not on it.
    fn lift_toasts(&self) {
        if self.0.nav.visible_page().and_then(|p| p.tag()).is_some_and(|t| t == "home") {
            self.0.toasts.add_css_class("above-bar");
        } else {
            self.0.toasts.remove_css_class("above-bar");
        }
    }
    pub fn toast(&self, text: &str) {
        self.lift_toasts();
        let text = text.to_string();
        crate::ui::says::say(&self.0.win, &self.0.toasts, move || message(&text));
    }
    /// A message with a button.
    pub fn toast_action(&self, text: &str, button: &str, on: impl Fn() + 'static) {
        self.lift_toasts();
        let (text, button, on) = (text.to_string(), button.to_string(), Rc::new(on));
        // Shared: when a sheet closes at once, the message is made again on the page, and its button still counts once.
        let done = Rc::new(Cell::new(false));
        crate::ui::says::say(&self.0.win, &self.0.toasts, move || {
            let (toast, on, done) = (adw::Toast::new(""), on.clone(), done.clone());
            toast.set_timeout(8);
            crate::ui::toast_button::set(&toast, &text, &button, move || {
                if !done.replace(true) {
                    on();
                }
            });
            toast
        });
    }
    /// The panel on screen.
    pub fn panel(&self) -> Option<session::Panel> {
        session::active()
    }
    /// The API client the screens use (the token is wiped while locked).
    pub fn api(&self) -> Api {
        Api::new(&self.panel().map(|p| p.url).unwrap_or_default(), Token::Live)
    }

    /// [f] runs after every unlock until it returns false (its screen is gone).
    pub fn on_unlock(&self, f: impl Fn() -> bool + 'static) {
        self.0.on_unlock.borrow_mut().push(Box::new(f));
    }

    // ---------- Pages ----------

    pub fn start(&self) {
        let me = self.clone();
        crate::saved::on_failure(move || {
            let now = me.0.win.is_visible() && !crate::ui::cover::shown(&me.0.win) && !crate::data::lock::needs_unlock();
            if now {
                me.toast(crate::i18n::t("This couldn't be saved. Is this phone's storage full?"));
            }
            now
        });
        if lock::needs_unlock() {
            lock::lock();
        }
        if lock::enabled() && lock::is_locked() {
            self.show_main();
            self.show_lock();
        } else if session::active().is_none() {
            self.show_login(None);
        } else {
            let w = self.clone();
            rt::spawn_local(async move {
                w.load_token(true).await;
                w.show_main();
            });
        }
        tell_unreadable(self.widget());
        crate::saved::later();
    }

    /// Comes back when the keyring has answered. After two seconds without an answer the window says so
    /// ([page]: in the place of what is there, or else below the lock screen's pad); it's asked again after 5
    /// seconds, then ever less often, up to once a minute.
    async fn load_token(&self, page: bool) {
        let waiting = Rc::new(std::cell::Cell::new(true));
        let (w, on) = (self.clone(), waiting.clone());
        gtk::glib::timeout_add_seconds_local_once(2, move || {
            if on.get() && page {
                w.0.nav.replace(&[crate::ui::login::waiting()]);
            } else if on.get() {
                w.toast(t("This phone's keyring isn't answering, and it keeps your sign-in. CraftyCtrl goes on by itself when it answers."));
            }
        });
        let mut pause = 5;
        while let Some(p) = session::active() {
            if let Ok(token) = rt::run(async move { session::token(&p).await }).await {
                session::set_live_token(token);
                break;
            }
            let (tx, rx) = async_channel::bounded::<()>(1);
            self.0.again.replace(Some(tx));
            rt::run(async move { tokio::time::timeout(std::time::Duration::from_secs(pause), rx.recv()).await.is_ok() }).await;
            self.0.again.replace(None);
            pause = (pause * 2).min(60);
        }
        waiting.set(false);
    }

    /// "Try again", or CraftyCtrl came back in front, while the keyring doesn't answer.
    pub fn try_now(&self) {
        if let Some(tx) = self.0.again.borrow().as_ref() {
            crate::data::guard::ask_again();
            let _ = tx.try_send(());
        }
    }

    /// The sign-in form (nobody signed in).
    pub fn show_login(&self, message: Option<String>) {
        self.0.on_unlock.borrow_mut().clear();
        self.0.nav.replace(&[crate::ui::login::page(self, crate::ui::login::For::First, message)]);
    }

    /// The Servers and Host tabs.
    pub fn show_main(&self) {
        self.0.on_unlock.borrow_mut().clear();
        if session::active().is_none() {
            self.show_login(None);
            return;
        }
        self.0.nav.replace(&[crate::ui::home::page(self)]);
        // For checking screens on a device: CRAFTYCTRL_PAGE=you|settings|server:<id>|…
        if let Ok(p) = crate::test_env("CRAFTYCTRL_PAGE") {
            unsafe { std::env::remove_var("CRAFTYCTRL_PAGE") };
            let w = self.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(600), move || crate::ui::you::open_named(&w, &p));
        }
        // For checking layouts on a device: CRAFTYCTRL_WIDTHS=1 prints the widgets that ask for more
        // than a 360 px phone has.
        if crate::test_env("CRAFTYCTRL_WIDTHS").is_ok() {
            let win = self.0.win.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(5000), move || {
                fn walk(w: &gtk::Widget, depth: usize) {
                    let (min, _, _, _) = w.measure(gtk::Orientation::Horizontal, -1);
                    if min <= 300 {
                        return;
                    }
                    eprintln!("{}{} {} {:?}", " ".repeat(depth), w.type_().name(), min, w.css_classes());
                    let mut c = w.first_child();
                    while let Some(ch) = c {
                        let (m, _, _, _) = ch.measure(gtk::Orientation::Horizontal, -1);
                        if m <= 300 {
                            eprintln!("{} - {} {} {:?} {:?}", " ".repeat(depth), ch.type_().name(), m, ch.css_classes(), ch.downcast_ref::<gtk::Label>().map(|l| l.label()));
                        }
                        walk(&ch, depth + 1);
                        c = ch.next_sibling();
                    }
                }
                walk(win.upcast_ref(), 0);
            });
        }
    }

    /// Signs out of the panel on screen, back to the sign-in form with [reason].
    pub fn sign_out(&self, reason: Option<String>) {
        let w = self.clone();
        rt::spawn_local(async move {
            if !rt::run(session::sign_out()).await {
                w.toast(t("Still signed in: this couldn't be saved. Is this phone's storage full?"));
                return;
            }
            crate::data::snapshots::reset();
            crate::bg::sync();
            w.show_login(reason);
        });
    }

    pub fn show_lock(&self) {
        if crate::ui::cover::shown(&self.0.win) {
            return;
        }
        lock::lock();
        crate::ui::lock::lock_screen(self);
    }

    /// After the PIN or fingerprint opened the vault: the token comes back, then the screens carry on.
    pub async fn unlocked(&self) {
        self.load_token(false).await;
        lock::unlocked();
        rt::spawn_local(async {
            rt::run(session::seal_again()).await;
        });
        let list = std::mem::take(&mut *self.0.on_unlock.borrow_mut());
        let kept: Vec<_> = list.into_iter().filter(|f| f()).collect();
        self.0.on_unlock.borrow_mut().extend(kept);
        crate::bg::sync();
        crate::saved::later();
    }
}

/// Says once what of the app's own files couldn't be read.
pub fn tell_unreadable(win: &impl IsA<gtk::Widget>) {
    // Behind the app lock the note stays where it is: unlocking calls this again.
    if win.as_ref().downcast_ref::<adw::ApplicationWindow>().is_some_and(crate::ui::cover::shown) {
        return;
    }
    crate::ui::unreadable::tell(win, &[
        (crate::data::prefs::path(), t("Settings: some are back to what they were at the start. Check them.")),
        (session::path(), t("Panels: some may be missing. Sign in to them again.")),
        (crate::data::trust::path(), t("Confirmed certificates: CraftyCtrl may ask you about them again.")),
        (crate::data::snapshots::path(), t("Server alerts: what the last check saw is gone, so a change since then may not be notified.")),
        (lock::lost_file(), t("App lock: what it saved was damaged, so the lock is off now. Set a PIN again.")),
    ]);
}

/// A message: long text on several lines, never wider than the screen.
fn message(text: &str) -> adw::Toast {
    // A long text wraps instead of being cut off at the edge of the message. A short one stays whole (the message would break its only word).
    let toast = adw::Toast::new("");
    // Fewer characters a line when the text is large, or the message is measured wider than the
    // screen, too low for its lines, and the first and last line are cut off.
    let chars = (30.0 * 98304.0 / gtk::Settings::default().map_or(98304, |s| s.gtk_xft_dpi()).max(98304) as f64) as i32;
    let label = gtk::Label::builder().label(text).wrap(text.chars().count() as i32 > chars).wrap_mode(gtk::pango::WrapMode::WordChar).max_width_chars(chars).justify(gtk::Justification::Center).build();
    toast.set_custom_title(Some(&label));
    toast.set_timeout(4);
    toast
}
