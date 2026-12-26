// SPDX-License-Identifier: GPL-3.0-only
pub mod away;
pub mod backup;
#[cfg(test)]
pub mod fake_keyring;
pub mod fprint;
pub mod guard;
pub mod kept_copies;
pub mod lock;
// (Shared as well.)
#[allow(dead_code)]
pub mod lockstate;
pub(crate) use crate::intact;
pub mod prefs;
pub mod refused;
pub mod reset;
pub mod save_as;
pub mod session;
pub mod snapshots;
pub mod trust;

/// Writes [value] as JSON (intact.rs: never over a file that couldn't be read and kept). False: it isn't on disk.
#[must_use]
pub fn write_json<T: serde::Serialize>(path: &std::path::Path, value: &T) -> bool {
    serde_json::to_vec_pretty(value).is_ok_and(|j| crate::intact::write(path, &j).is_ok())
}
