// SPDX-License-Identifier: GPL-3.0-only
//! The management pages of a server (ManageScreens.kt, ToolScreens.kt). (Placeholder.)

use crate::i18n::t;
use crate::ui::window::Window;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ManagePage {
    Properties,
    Players,
    Options,
    Addons,
    Logs,
}

impl ManagePage {
    pub const ALL: [ManagePage; 5] = [ManagePage::Properties, ManagePage::Players, ManagePage::Options, ManagePage::Addons, ManagePage::Logs];
    pub fn title(&self) -> &'static str {
        match self {
            ManagePage::Properties => t("Server settings"),
            ManagePage::Players => t("Players & bans"),
            ManagePage::Options => t("Server options"),
            ManagePage::Addons => t("Plugins & mods"),
            ManagePage::Logs => t("Logs"),
        }
    }
    pub fn subtitle(&self) -> &'static str {
        match self {
            ManagePage::Properties => t("Everything in server.properties"),
            ManagePage::Players => t("Whitelist, operators and bans"),
            ManagePage::Options => t("Name, memory, auto-start, crash detection"),
            ManagePage::Addons => t("Turn them on or off, add new ones"),
            ManagePage::Logs => t("Browse and search older log files"),
        }
    }
    pub fn icon(&self) -> &'static str {
        match self {
            ManagePage::Properties => "crafty-tune-symbolic",
            ManagePage::Players => "system-users-symbolic",
            ManagePage::Options => "emblem-system-symbolic",
            ManagePage::Addons => "crafty-puzzle-symbolic",
            ManagePage::Logs => "text-x-generic-symbolic",
        }
    }
}

/// Opens [page] for the server [server_id].
pub fn open(_win: &Window, _page: ManagePage, _server_id: &str) {}
