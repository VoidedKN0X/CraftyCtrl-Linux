// SPDX-License-Identifier: GPL-3.0-only
use crate::ui::window::Window;
pub fn page(win: &Window) -> adw::NavigationPage { crate::ui::ctrl::sub_page("Settings", None, &gtk::Label::new(None)).0 }
