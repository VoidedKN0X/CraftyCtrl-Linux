// SPDX-License-Identifier: GPL-3.0-only
//! The panel's users, roles and audit log (PanelScreens.kt). (Placeholder.)

use crate::ui::window::Window;

pub fn users_page(_win: &Window) -> adw::NavigationPage {
    adw::NavigationPage::builder().title("Users").child(&gtk::Label::new(None)).build()
}
pub fn roles_page(_win: &Window) -> adw::NavigationPage {
    adw::NavigationPage::builder().title("Roles").child(&gtk::Label::new(None)).build()
}
pub fn audit_page(_win: &Window) -> adw::NavigationPage {
    adw::NavigationPage::builder().title("Audit log").child(&gtk::Label::new(None)).build()
}
