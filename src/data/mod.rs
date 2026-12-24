// SPDX-License-Identifier: GPL-3.0-only
pub mod away;
pub mod backup;
#[cfg(test)]
pub mod fake_keyring;
pub mod guard;
pub mod lock;
pub mod prefs;
pub mod reset;
pub mod session;
pub mod snapshots;
pub mod trust;

/// Writes [value] as JSON next to a temporary file first, so a crash never leaves half a file.
pub fn write_json<T: serde::Serialize>(path: &std::path::Path, value: &T) {
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(j) = serde_json::to_vec_pretty(value) {
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, j).is_ok() {
            let _ = std::fs::rename(tmp, path);
        }
    }
}
