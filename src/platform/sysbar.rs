//! Safe hiding and restoration of native desktop bars (Ubuntu Dock, Dash to Dock, XFCE, Cinnamon)
//! when the Glass Dock is active. Persists a backup file so bars recover cleanly even after crashes.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::config;
use crate::platform::desktop::{command_exists, detect_desktop_env};
use crate::storage;

const GNOME_DOCK_EXTENSIONS: [&str; 3] = [
    "ubuntu-dock@ubuntu.com",
    "dash-to-dock@micxgx.gmail.com",
    "dash-to-panel@jderose9.github.com",
];

static SYSBAR_LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SystemBarBackup {
    pub gnome_disabled_extensions: Vec<String>,
    pub xfce_panel_autohide: Option<String>,
    pub cinnamon_panels_autohide: Option<String>,
}

impl SystemBarBackup {
    pub fn is_empty(&self) -> bool {
        self.gnome_disabled_extensions.is_empty()
            && self.xfce_panel_autohide.is_none()
            && self.cinnamon_panels_autohide.is_none()
    }
}

pub fn backup_path() -> PathBuf {
    config::data_dir().join("system_bar_state.json")
}

/// Filters enabled GNOME extension IDs to the known dock/panel extensions we should hide.
pub fn filter_gnome_dock_extensions<'a>(enabled: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    enabled
        .into_iter()
        .map(str::trim)
        .filter(|ext| GNOME_DOCK_EXTENSIONS.contains(ext))
        .map(ToString::to_string)
        .collect()
}

/// Enables Cinnamon autohide tokens like `['1:false']` -> `['1:intel']`.
fn cinnamon_enable_autohide(current: &str) -> Option<String> {
    if !current.contains("false") {
        return None;
    }
    Some(current.replace(":false", ":intel"))
}

/// Hides the desktop's native dock/bottom bar and records the prior state to disk.
/// Returns `Ok(true)` if any bar was newly hidden.
pub fn hide_system_bar() -> Result<bool, String> {
    let _guard = SYSBAR_LOCK.lock().map_err(|_| "sysbar mutex poisoned")?;
    let path = backup_path();
    if path.exists() {
        let existing: SystemBarBackup = storage::read_json(&path);
        if !existing.is_empty() {
            return Ok(false);
        }
    }

    let de = detect_desktop_env().to_ascii_lowercase();
    let mut backup = SystemBarBackup::default();

    if (de.contains("gnome") || de.contains("ubuntu"))
        && command_exists("gnome-extensions")
        && let Ok(out) = Command::new("gnome-extensions")
            .args(["list", "--enabled"])
            .output()
        && out.status.success()
    {
        let stdout = String::from_utf8_lossy(&out.stdout);
        let targets = filter_gnome_dock_extensions(stdout.lines());
        for ext in targets {
            if let Ok(st) = Command::new("gnome-extensions")
                .args(["disable", &ext])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                && st.success()
            {
                backup.gnome_disabled_extensions.push(ext);
            }
        }
    }

    if de.contains("xfce")
        && command_exists("xfconf-query")
        && let Ok(out) = Command::new("xfconf-query")
            .args([
                "-c",
                "xfce4-panel",
                "-p",
                "/panels/panel-1/autohide-behavior",
            ])
            .output()
        && out.status.success()
    {
        let prev = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if prev != "2" && !prev.is_empty() {
            let st = Command::new("xfconf-query")
                .args([
                    "-c",
                    "xfce4-panel",
                    "-p",
                    "/panels/panel-1/autohide-behavior",
                    "-s",
                    "2",
                ])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            if st.is_ok_and(|s| s.success()) {
                backup.xfce_panel_autohide = Some(prev);
            }
        }
    }

    if de.contains("cinnamon")
        && command_exists("gsettings")
        && let Ok(out) = Command::new("gsettings")
            .args(["get", "org.cinnamon", "panels-autohide"])
            .output()
        && out.status.success()
    {
        let prev = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if let Some(next) = cinnamon_enable_autohide(&prev) {
            let st = Command::new("gsettings")
                .args(["set", "org.cinnamon", "panels-autohide", &next])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            if st.is_ok_and(|s| s.success()) {
                backup.cinnamon_panels_autohide = Some(prev);
            }
        }
    }

    if backup.is_empty() {
        return Ok(false);
    }

    storage::write_json_atomic(&path, &backup)?;
    log::info!("Native desktop dock/bar hidden cleanly");
    Ok(true)
}

/// Restores any previously hidden native desktop dock/bar from disk backup and removes the backup file.
/// Returns `Ok(true)` if any backed-up bar was restored.
pub fn restore_system_bar() -> Result<bool, String> {
    let _guard = SYSBAR_LOCK.lock().map_err(|_| "sysbar mutex poisoned")?;
    let path = backup_path();
    if !path.exists() {
        return Ok(false);
    }

    let backup: SystemBarBackup = storage::read_json(&path);
    let mut restored = false;

    if command_exists("gnome-extensions") {
        for ext in &backup.gnome_disabled_extensions {
            if let Ok(st) = Command::new("gnome-extensions")
                .args(["enable", ext])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                && st.success()
            {
                restored = true;
            }
        }
    }

    if let Some(prev) = &backup.xfce_panel_autohide
        && command_exists("xfconf-query")
    {
        let _ = Command::new("xfconf-query")
            .args([
                "-c",
                "xfce4-panel",
                "-p",
                "/panels/panel-1/autohide-behavior",
                "-s",
                prev,
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        restored = true;
    }

    if let Some(prev) = &backup.cinnamon_panels_autohide
        && command_exists("gsettings")
    {
        let _ = Command::new("gsettings")
            .args(["set", "org.cinnamon", "panels-autohide", prev])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        restored = true;
    }

    let _ = fs::remove_file(&path);
    if restored {
        log::info!("Native desktop dock/bar restored cleanly");
    }
    Ok(restored)
}

/// RAII guard that ensures the native system bar is restored when dropped.
pub struct SystemBarGuard {
    active: bool,
}

impl Default for SystemBarGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemBarGuard {
    pub fn new() -> Self {
        Self { active: false }
    }

    pub fn sync(&mut self, should_hide: bool) {
        if should_hide && !self.active {
            if let Err(e) = hide_system_bar() {
                log::warn!("Failed to hide system bar: {e}");
            }
            self.active = true;
        } else if !should_hide {
            let _ = restore_system_bar();
            self.active = false;
        }
    }
}

impl Drop for SystemBarGuard {
    fn drop(&mut self) {
        let _ = restore_system_bar();
        self.active = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_known_gnome_dock_extensions_only() {
        let enabled = [
            "ubuntu-appindicators@ubuntu.com",
            "ubuntu-dock@ubuntu.com",
            "tiling-assistant@ubuntu.com",
            "dash-to-panel@jderose9.github.com",
        ];
        assert_eq!(
            filter_gnome_dock_extensions(enabled),
            vec![
                "ubuntu-dock@ubuntu.com".to_string(),
                "dash-to-panel@jderose9.github.com".to_string(),
            ]
        );
    }

    #[test]
    fn system_bar_backup_round_trips_json() {
        let orig = SystemBarBackup {
            gnome_disabled_extensions: vec!["ubuntu-dock@ubuntu.com".into()],
            xfce_panel_autohide: Some("0".into()),
            cinnamon_panels_autohide: None,
        };
        let raw = serde_json::to_string(&orig).unwrap();
        let decoded: SystemBarBackup = serde_json::from_str(&raw).unwrap();
        assert_eq!(decoded, orig);
        assert!(!decoded.is_empty());
        assert!(SystemBarBackup::default().is_empty());
    }
}
