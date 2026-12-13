// SPDX-License-Identifier: GPL-3.0-only
//! The schedule editor and the backup settings editor (Editors.kt). (Placeholder.)

use std::rc::Rc;

use crate::api::models::{BackupConfig, ScheduledTask, TaskAction};
use crate::ui::ctx::Ctx;

/// Opens the schedule editor for [existing], or a new schedule (optionally preset to an action and backup profile id).
pub fn task_editor(_ctx: &Rc<Ctx>, _existing: Option<ScheduledTask>, _preset: Option<(TaskAction, Option<String>)>) {}

/// Opens the settings of a backup profile.
pub fn backup_editor(_ctx: &Rc<Ctx>, _config: BackupConfig) {}
