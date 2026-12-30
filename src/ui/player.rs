// SPDX-License-Identifier: GPL-3.0-only
//! The player sheet (PlayerActions.kt): message, game mode, operator, whitelist, kick, ban, clear inventory
//! and kill, for one player or for a name typed in first (Bedrock doesn't report names to Crafty).

use std::rc::Rc;

use adw::prelude::*;

use crate::i18n::{f, t};
use crate::ui::ctrl::ctrl_label;
use crate::ui::ctx::Ctx;
use crate::ui::widgets::*;

/// Minecraft names: letters, digits, underscores and (Bedrock) spaces. Anything else is stripped.
fn clean_name(raw: &str) -> String {
    let s: String = raw.chars().filter(|c| c.is_alphanumeric() || *c == '_' || *c == ' ').collect();
    s.trim().chars().take(32).collect()
}

/// Bedrock gamertags may contain spaces, which commands need quoted.
fn target(name: &str) -> String {
    if name.contains(' ') { format!("\"{name}\"") } else { name.to_string() }
}

/// Strips line breaks so free text can't smuggle in a second console command.
fn one_line(text: &str) -> String {
    text.split(['\r', '\n']).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ").trim().to_string()
}

/// Actions for one player ([fixed_name]), or a name field first when None.
pub fn sheet(ctx: &Rc<Ctx>, fixed_name: Option<String>) {
    let bedrock = ctx.is_bedrock();
    let col = vbox(14);
    col.set_margin_start(20);
    col.set_margin_end(20);
    col.set_margin_top(8);
    col.set_margin_bottom(20);
    let title = fixed_name.clone().unwrap_or_else(|| t("Manage a player").to_string());

    let typed = entry_row(t("Player name"), "");
    if fixed_name.is_none() {
        let g = gtk::ListBox::new();
        g.add_css_class("boxed-list");
        g.set_selection_mode(gtk::SelectionMode::None);
        g.append(&typed);
        col.append(&g);
    }
    // The player's name as it goes into commands.
    let name: Rc<dyn Fn() -> String> = {
        let (fixed, typed) = (fixed_name.clone(), typed.clone());
        Rc::new(move || clean_name(&fixed.clone().unwrap_or_else(|| typed.text().to_string())))
    };
    // Buttons that need a name; they're greyed out until there is one.
    let needs_name: Rc<std::cell::RefCell<Vec<gtk::Widget>>> = Rc::default();

    let d = sheet_dialog(ctx, &title, &col);
    // Runs a command and closes the sheet.
    let run: Rc<dyn Fn(String, String)> = {
        let (ctx, d) = (ctx.clone(), d.clone());
        Rc::new(move |command, done| {
            ctx.player_command(command, done);
            d.close();
        })
    };
    let add_button = |parent: &gtk::FlowBox, text: &str, icon: Option<&str>, on: Box<dyn Fn(String, String)>| {
        let name = name.clone();
        let b = button(text, icon, move |_| {
            let n = name();
            if !n.is_empty() {
                on(n.clone(), target(&n));
            }
        });
        b.add_css_class("chip");
        parent.insert(&b, -1);
        needs_name.borrow_mut().push(b.upcast());
    };

    // Message
    col.append(&ctrl_label(t("Message")));
    let msg_row = hbox(8);
    let message = gtk::Entry::builder().placeholder_text(t("Whisper to this player")).hexpand(true).build();
    crate::ui::hint::fits(&message);
    let send = button(t("Send"), Some("mail-send-symbolic"), |_| {});
    send.add_css_class("flat");
    send.set_sensitive(false);
    msg_row.append(&message);
    msg_row.append(&send);
    col.append(&msg_row);
    let do_send: Rc<dyn Fn()> = {
        let (name, message, run) = (name.clone(), message.clone(), run.clone());
        Rc::new(move || {
            let (n, m) = (name(), one_line(&message.text()));
            if !n.is_empty() && !m.is_empty() {
                run(format!("tell {} {m}", target(&n)), f("Message sent to {name}", &[("name", &n)]));
            }
        })
    };
    let ds = do_send.clone();
    send.connect_clicked(move |_| ds());
    message.connect_activate(move |_| do_send());

    // Game mode
    col.append(&ctrl_label(t("Game mode")));
    let modes = flow();
    for (mode, label0) in [("survival", t("Survival")), ("creative", t("Creative")), ("adventure", t("Adventure")), ("spectator", t("Spectator"))] {
        let run = run.clone();
        add_button(&modes, label0, None, Box::new(move |n, tg| run(format!("gamemode {mode} {tg}"), f("{name} is now in {mode} mode", &[("name", &n), ("mode", &label0)]))));
    }
    col.append(&modes);

    // Permissions
    col.append(&ctrl_label(t("Permissions")));
    let perms = flow();
    let r = run.clone();
    add_button(&perms, t("Make operator"), Some("security-high-symbolic"), Box::new(move |n, tg| r(format!("op {tg}"), f("{name} is now an operator", &[("name", &n)]))));
    let r = run.clone();
    add_button(&perms, t("Remove operator"), Some("security-low-symbolic"), Box::new(move |n, tg| r(format!("deop {tg}"), f("{name} is no longer an operator", &[("name", &n)]))));
    let list_cmd = if bedrock { "allowlist" } else { "whitelist" };
    let r = run.clone();
    add_button(&perms, &f("Add to {list}", &[("list", &list_cmd)]), Some("contact-new-symbolic"), Box::new(move |n, tg| r(format!("{list_cmd} add {tg}"), f("{name} added to the {list}", &[("name", &n), ("list", &list_cmd)]))));
    col.append(&perms);

    // Moderation
    col.append(&ctrl_label(t("Moderation")));
    let reason = gtk::Entry::builder().placeholder_text(t("Reason (optional)")).build();
    crate::ui::hint::fits(&reason);
    col.append(&reason);
    let mods = flow();
    // Asks first, then runs.
    let ask = {
        let (run, parent) = (run.clone(), d.clone());
        move |title: String, body: &'static str, command: String, done: String| {
            let run = run.clone();
            confirm(&parent, &title, body, t("Confirm"), true, move || run(command.clone(), done.clone()));
        }
    };
    let why = {
        let reason = reason.clone();
        move || one_line(&reason.text())
    };
    let (a, w) = (ask.clone(), why.clone());
    add_button(&mods, t("Kick"), Some("system-log-out-symbolic"), Box::new(move |n, tg| a(f("Kick {name}?", &[("name", &n)]), t("They can rejoin straight away."), format!("kick {tg} {}", w()).trim().to_string(), f("Kicked {name}", &[("name", &n)]))));
    if !bedrock {
        let (a, w) = (ask.clone(), why.clone());
        add_button(&mods, t("Ban"), Some("action-unavailable-symbolic"), Box::new(move |n, tg| a(f("Ban {name}?", &[("name", &n)]), t("They won't be able to join until you pardon them from the console."), format!("ban {tg} {}", w()).trim().to_string(), f("Banned {name}", &[("name", &n)]))));
    }
    let a = ask.clone();
    add_button(&mods, t("Clear inventory"), Some("edit-clear-all-symbolic"), Box::new(move |n, tg| a(f("Clear {name}'s inventory?", &[("name", &n)]), t("Everything they're carrying is deleted. This can't be undone."), format!("clear {tg}"), f("Cleared {name}'s inventory", &[("name", &n)]))));
    let a = ask;
    add_button(&mods, t("Kill"), Some("process-stop-symbolic"), Box::new(move |n, tg| a(f("Kill {name}?", &[("name", &n)]), t("They'll respawn and may drop their items."), format!("kill {tg}"), f("Killed {name}", &[("name", &n)]))));
    col.append(&mods);
    if bedrock {
        col.append(&label(t("Bedrock servers have no ban command. Remove players from the allowlist instead."), &["dim-label", "caption"]));
    }

    // Greyed out until there's a name (and a message for Send).
    let update: Rc<dyn Fn()> = {
        let (name, needs, send, message) = (name.clone(), needs_name.clone(), send.clone(), message.clone());
        Rc::new(move || {
            let ready = !name().is_empty();
            for b in needs.borrow().iter() {
                b.set_sensitive(ready);
            }
            send.set_sensitive(ready && !message.text().trim().is_empty());
        })
    };
    let u = update.clone();
    typed.connect_changed(move |_| u());
    let u = update.clone();
    message.connect_changed(move |_| u());
    update();
}

/// The bottom sheet, presented over the window.
fn sheet_dialog(ctx: &Rc<Ctx>, title: &str, content: &gtk::Box) -> adw::Dialog {
    crate::ui::widgets::sheet(ctx.win.widget(), title, content)
}
