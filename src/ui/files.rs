// SPDX-License-Identifier: GPL-3.0-only
//! The Stats and Files tabs of a server and the file editor (StatsAndFiles.kt). (Placeholder.)

use std::rc::Rc;

use crate::ui::ctx::Ctx;
use crate::ui::window::Window;

/// The Stats tab: Crafty's history (or the live samples) as CPU, memory and player charts.
pub fn stats_tab(_ctx: &Rc<Ctx>) -> gtk::Widget {
    gtk::Label::new(Some("Stats")).into()
}

/// The Files tab: the server folder, with upload, new file/folder, rename, move, copy, delete, unzip, download.
pub fn files_tab(_ctx: &Rc<Ctx>) -> gtk::Widget {
    gtk::Label::new(Some("Files")).into()
}

/// The line showing a download to the phone (name, bytes so far, Cancel); hidden when none runs.
pub fn download_progress(_ctx: &Rc<Ctx>) -> gtk::Widget {
    gtk::Box::new(gtk::Orientation::Vertical, 0).into()
}

/// The text editor for one file of the server.
pub fn editor_page(_win: &Window, _server_id: &str, _path: &str) -> adw::NavigationPage {
    adw::NavigationPage::builder().title("Editor").child(&gtk::Label::new(None)).build()
}
