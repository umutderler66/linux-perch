//! Safe, crash-recoverable suppression and restoration of native desktop notification popups
//! (GNOME/Ubuntu, KDE Plasma via D-Bus Inhibit, XFCE, Cinnamon, MATE, Dunst, SwayNC, and Mako)
//! while Dynamic Island notifications are active.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::Value;

use crate::config;
use crate::platform::desktop::{command_exists, detect_desktop_env};
use crate::storage;

static SYSNOTIF_LOCK: Mutex<()> = Mutex::new(());
static SUPPRESSING_GNOME_BANNERS: AtomicBool = AtomicBool::new(false);
static KDE_INHIBIT_HANDLE: Mutex<Option<(Connection, u32)>> = Mutex::new(None);

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SystemNotifBackup {
    /// GNOME `org.gnome.desktop.notifications show-banners` previous value (`Some(true)` if we disabled it).
    pub gnome_show_banners: Option<bool>,
    /// True if we enabled XFCE `xfce4-notifyd /do-not-disturb`.
    pub xfce_dnd_suppressed: bool,
    /// Previous XFCE `xfce4-notifyd /do-not-disturb` value if the property existed.
    pub xfce_dnd_prev: Option<String>,
    /// Cinnamon `org.cinnamon.desktop.notifications display-notifications` previous value.
    pub cinnamon_display_notifications: Option<bool>,
    /// MATE `org.mate.NotificationDaemon do-not-disturb` previous value.
    pub mate_dnd: Option<bool>,
    /// Dunst `is-paused` previous value (`Some(false)` if we paused it).
    pub dunst_paused: Option<bool>,
    /// SwayNC DND previous value (`Some(false)` if we enabled DND).
    pub swaync_dnd: Option<bool>,
    /// Mako `do-not-disturb` mode flag (`true` if we added it).
    pub mako_dnd: bool,
}

impl SystemNotifBackup {
    pub fn is_empty(&self) -> bool {
        self.gnome_show_banners.is_none()
            && !self.xfce_dnd_suppressed
            && self.cinnamon_display_notifications.is_none()
            && self.mate_dnd.is_none()
            && self.dunst_paused.is_none()
            && self.swaync_dnd.is_none()
            && !self.mako_dnd
    }
}

pub fn backup_path() -> PathBuf {
    config::data_dir().join("system_notif_state.json")
}

/// Returns true while linux-perch itself is suppressing GNOME notification banners so
/// `ControlsPanel` does not confuse banner suppression with the Island's own Do Not Disturb mode.
pub fn is_suppressing_gnome_banners() -> bool {
    SUPPRESSING_GNOME_BANNERS.load(Ordering::SeqCst)
}

/// Parses `"true"` / `"false"` style outputs from `gsettings`, `dunstctl`, `swaync-client`, or `xfconf-query`.
pub fn parse_bool_output(raw: &str) -> Option<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

/// Returns true if `makoctl mode` output already contains `do-not-disturb` on its own line.
pub fn mako_has_dnd_mode(stdout: &str) -> bool {
    stdout.lines().any(|line| line.trim() == "do-not-disturb")
}

fn read_cmd_stdout(cmd: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(cmd)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        None
    }
}

fn run_quiet(cmd: &str, args: &[&str]) -> bool {
    Command::new(cmd)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn acquire_kde_inhibit() -> Option<(Connection, u32)> {
    let conn = Connection::session().ok()?;
    let proxy = Proxy::new(
        &conn,
        "org.freedesktop.Notifications",
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
    )
    .ok()?;
    let hints: HashMap<&str, Value<'_>> = HashMap::new();
    let cookie: u32 = proxy
        .call(
            "Inhibit",
            &(
                "linux-perch",
                "Dynamic Island handles notification popups",
                hints,
            ),
        )
        .ok()?;
    Some((conn, cookie))
}

fn release_kde_inhibit() {
    let handle = KDE_INHIBIT_HANDLE.lock().ok().and_then(|mut g| g.take());
    if let Some((conn, cookie)) = handle {
        if let Ok(proxy) = Proxy::new(
            &conn,
            "org.freedesktop.Notifications",
            "/org/freedesktop/Notifications",
            "org.freedesktop.Notifications",
        ) {
            let _: Result<(), _> = proxy.call("UnInhibit", &(cookie,));
        }
        drop(conn);
        log::info!("KDE Plasma notification inhibit released cleanly");
    }
}

/// Suppresses the active desktop's native notification popups and persists prior state for safe recovery.
/// Returns `Ok(true)` if suppression was newly activated.
pub fn suppress_system_notifications() -> Result<bool, String> {
    let _guard = SYSNOTIF_LOCK
        .lock()
        .map_err(|_| "sysnotif mutex poisoned")?;
    let path = backup_path();
    if path.exists() {
        let existing: SystemNotifBackup = storage::read_json(&path);
        if !existing.is_empty() {
            SUPPRESSING_GNOME_BANNERS
                .store(existing.gnome_show_banners == Some(true), Ordering::SeqCst);
            return Ok(false);
        }
    }

    let de = detect_desktop_env().to_ascii_lowercase();
    let mut backup = SystemNotifBackup::default();
    let mut kde_inhibited = false;

    // 1. GNOME / Ubuntu
    if (de.contains("gnome") || de.contains("ubuntu")) && command_exists("gsettings") {
        if let Some(raw) = read_cmd_stdout(
            "gsettings",
            &["get", "org.gnome.desktop.notifications", "show-banners"],
        ) && parse_bool_output(&raw) == Some(true)
        {
            backup.gnome_show_banners = Some(true);
            storage::write_json_atomic(&path, &backup)?;
            SUPPRESSING_GNOME_BANNERS.store(true, Ordering::SeqCst);
            if !run_quiet(
                "gsettings",
                &[
                    "set",
                    "org.gnome.desktop.notifications",
                    "show-banners",
                    "false",
                ],
            ) {
                SUPPRESSING_GNOME_BANNERS.store(false, Ordering::SeqCst);
                backup.gnome_show_banners = None;
                let _ = fs::remove_file(&path);
            }
        }
    } else if de.contains("kde") || de.contains("plasma") {
        // 2. KDE Plasma via org.freedesktop.Notifications.Inhibit (releases automatically on crash)
        let already_held = KDE_INHIBIT_HANDLE.lock().ok().is_some_and(|g| g.is_some());
        if already_held {
            return Ok(false);
        }
        if let Some(handle) = acquire_kde_inhibit() {
            if let Ok(mut guard) = KDE_INHIBIT_HANDLE.lock() {
                *guard = Some(handle);
            }
            kde_inhibited = true;
            log::info!("KDE Plasma notification popups inhibited cleanly");
        }
    } else if de.contains("xfce") && command_exists("xfconf-query") {
        // 3. XFCE xfce4-notifyd
        let prev = read_cmd_stdout(
            "xfconf-query",
            &["-c", "xfce4-notifyd", "-p", "/do-not-disturb"],
        );
        let already_dnd = prev.as_deref().and_then(parse_bool_output) == Some(true);
        if !already_dnd {
            backup.xfce_dnd_suppressed = true;
            backup.xfce_dnd_prev = prev.map(|s| s.trim().to_string());
            storage::write_json_atomic(&path, &backup)?;
            if !run_quiet(
                "xfconf-query",
                &[
                    "-c",
                    "xfce4-notifyd",
                    "-p",
                    "/do-not-disturb",
                    "-n",
                    "-t",
                    "bool",
                    "-s",
                    "true",
                ],
            ) {
                backup.xfce_dnd_suppressed = false;
                backup.xfce_dnd_prev = None;
                let _ = fs::remove_file(&path);
            }
        }
    } else if de.contains("cinnamon") && command_exists("gsettings") {
        // 4. Cinnamon
        if let Some(raw) = read_cmd_stdout(
            "gsettings",
            &[
                "get",
                "org.cinnamon.desktop.notifications",
                "display-notifications",
            ],
        ) && parse_bool_output(&raw) == Some(true)
        {
            backup.cinnamon_display_notifications = Some(true);
            storage::write_json_atomic(&path, &backup)?;
            if !run_quiet(
                "gsettings",
                &[
                    "set",
                    "org.cinnamon.desktop.notifications",
                    "display-notifications",
                    "false",
                ],
            ) {
                backup.cinnamon_display_notifications = None;
                let _ = fs::remove_file(&path);
            }
        }
    } else if de.contains("mate")
        && command_exists("gsettings")
        && let Some(raw) = read_cmd_stdout(
            "gsettings",
            &["get", "org.mate.NotificationDaemon", "do-not-disturb"],
        )
        && parse_bool_output(&raw) == Some(false)
    {
        // 5. MATE
        backup.mate_dnd = Some(false);
        storage::write_json_atomic(&path, &backup)?;
        if !run_quiet(
            "gsettings",
            &[
                "set",
                "org.mate.NotificationDaemon",
                "do-not-disturb",
                "true",
            ],
        ) {
            backup.mate_dnd = None;
            let _ = fs::remove_file(&path);
        }
    }

    // 6. Standalone notification daemons (Dunst, SwayNC, Mako) when no DE rule matched
    if backup.is_empty() && !kde_inhibited {
        if command_exists("dunstctl")
            && let Some(raw) = read_cmd_stdout("dunstctl", &["is-paused"])
            && parse_bool_output(&raw) == Some(false)
        {
            backup.dunst_paused = Some(false);
            storage::write_json_atomic(&path, &backup)?;
            if !run_quiet("dunstctl", &["set-paused", "true"]) {
                backup.dunst_paused = None;
                let _ = fs::remove_file(&path);
            }
        } else if command_exists("swaync-client")
            && let Some(raw) = read_cmd_stdout("swaync-client", &["--skip-wait", "-D"])
            && parse_bool_output(&raw) == Some(false)
        {
            backup.swaync_dnd = Some(false);
            storage::write_json_atomic(&path, &backup)?;
            if !run_quiet("swaync-client", &["--skip-wait", "-dn"]) {
                backup.swaync_dnd = None;
                let _ = fs::remove_file(&path);
            }
        } else if command_exists("makoctl")
            && let Some(raw) = read_cmd_stdout("makoctl", &["mode"])
            && !mako_has_dnd_mode(&raw)
        {
            backup.mako_dnd = true;
            storage::write_json_atomic(&path, &backup)?;
            if !run_quiet("makoctl", &["mode", "-a", "do-not-disturb"]) {
                backup.mako_dnd = false;
                let _ = fs::remove_file(&path);
            }
        }
    }

    if !backup.is_empty() {
        storage::write_json_atomic(&path, &backup)?;
        log::info!("Native desktop notification popups suppressed cleanly");
        return Ok(true);
    }

    Ok(kde_inhibited)
}

/// Restores any native desktop notification popup state previously suppressed by linux-perch.
/// Returns `Ok(true)` if any notification setting or inhibit handle was restored.
pub fn restore_system_notifications() -> Result<bool, String> {
    let _guard = SYSNOTIF_LOCK
        .lock()
        .map_err(|_| "sysnotif mutex poisoned")?;

    let mut restored = false;
    if KDE_INHIBIT_HANDLE.lock().ok().is_some_and(|g| g.is_some()) {
        release_kde_inhibit();
        restored = true;
    }

    SUPPRESSING_GNOME_BANNERS.store(false, Ordering::SeqCst);

    let path = backup_path();
    if !path.exists() {
        return Ok(restored);
    }

    let backup: SystemNotifBackup = storage::read_json(&path);
    if backup.gnome_show_banners == Some(true) && command_exists("gsettings") {
        let _ = run_quiet(
            "gsettings",
            &[
                "set",
                "org.gnome.desktop.notifications",
                "show-banners",
                "true",
            ],
        );
        restored = true;
    }

    if backup.xfce_dnd_suppressed && command_exists("xfconf-query") {
        let val = backup.xfce_dnd_prev.as_deref().unwrap_or("false");
        let _ = run_quiet(
            "xfconf-query",
            &["-c", "xfce4-notifyd", "-p", "/do-not-disturb", "-s", val],
        );
        restored = true;
    }

    if backup.cinnamon_display_notifications == Some(true) && command_exists("gsettings") {
        let _ = run_quiet(
            "gsettings",
            &[
                "set",
                "org.cinnamon.desktop.notifications",
                "display-notifications",
                "true",
            ],
        );
        restored = true;
    }

    if backup.mate_dnd == Some(false) && command_exists("gsettings") {
        let _ = run_quiet(
            "gsettings",
            &[
                "set",
                "org.mate.NotificationDaemon",
                "do-not-disturb",
                "false",
            ],
        );
        restored = true;
    }

    if backup.dunst_paused == Some(false) && command_exists("dunstctl") {
        let _ = run_quiet("dunstctl", &["set-paused", "false"]);
        restored = true;
    }

    if backup.swaync_dnd == Some(false) && command_exists("swaync-client") {
        let _ = run_quiet("swaync-client", &["--skip-wait", "-df"]);
        restored = true;
    }

    if backup.mako_dnd && command_exists("makoctl") {
        let _ = run_quiet("makoctl", &["mode", "-r", "do-not-disturb"]);
        restored = true;
    }

    let _ = fs::remove_file(&path);
    if restored {
        log::info!("Native desktop notification popups restored cleanly");
    }
    Ok(restored)
}

/// RAII guard that ensures native desktop notification popups are restored when dropped.
pub struct SystemNotifGuard {
    active: bool,
}

impl Default for SystemNotifGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemNotifGuard {
    pub fn new() -> Self {
        Self { active: false }
    }

    pub fn sync(&mut self, should_suppress: bool) {
        if should_suppress {
            if let Err(e) = suppress_system_notifications() {
                log::warn!("Failed to suppress system notification popups: {e}");
            }
            self.active = true;
        } else {
            let _ = restore_system_notifications();
            self.active = false;
        }
    }
}

impl Drop for SystemNotifGuard {
    fn drop(&mut self) {
        let _ = restore_system_notifications();
        self.active = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_notif_backup_round_trips_json_and_tracks_empty() {
        assert!(SystemNotifBackup::default().is_empty());

        let orig = SystemNotifBackup {
            gnome_show_banners: Some(true),
            xfce_dnd_suppressed: true,
            xfce_dnd_prev: None,
            cinnamon_display_notifications: Some(true),
            mate_dnd: Some(false),
            dunst_paused: Some(false),
            swaync_dnd: Some(false),
            mako_dnd: true,
        };
        let raw = serde_json::to_string(&orig).unwrap();
        let decoded: SystemNotifBackup = serde_json::from_str(&raw).unwrap();
        assert_eq!(decoded, orig);
        assert!(!decoded.is_empty());

        let xfce_only = SystemNotifBackup {
            xfce_dnd_suppressed: true,
            xfce_dnd_prev: None,
            ..SystemNotifBackup::default()
        };
        let xfce_decoded: SystemNotifBackup =
            serde_json::from_str(&serde_json::to_string(&xfce_only).unwrap()).unwrap();
        assert_eq!(xfce_decoded, xfce_only);
        assert!(!xfce_decoded.is_empty());
    }

    #[test]
    fn parses_desktop_notification_toggle_outputs() {
        assert_eq!(parse_bool_output("true\n"), Some(true));
        assert_eq!(parse_bool_output(" FALSE "), Some(false));
        assert_eq!(parse_bool_output("unknown"), None);
        assert!(mako_has_dnd_mode("default\ndo-not-disturb\n"));
        assert!(!mako_has_dnd_mode("default\naway\n"));
        assert!(!mako_has_dnd_mode("do-not-disturb-custom\n"));
    }

    #[test]
    fn gnome_suppression_flag_toggles_cleanly() {
        let prev = is_suppressing_gnome_banners();
        SUPPRESSING_GNOME_BANNERS.store(true, Ordering::SeqCst);
        assert!(is_suppressing_gnome_banners());
        SUPPRESSING_GNOME_BANNERS.store(false, Ordering::SeqCst);
        assert!(!is_suppressing_gnome_banners());
        SUPPRESSING_GNOME_BANNERS.store(prev, Ordering::SeqCst);
    }
}
