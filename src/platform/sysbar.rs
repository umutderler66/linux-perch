//! Safe hiding and restoration of native desktop bars (Ubuntu/GNOME Dock & optional Hide Top Bar,
//! XFCE all panels, Cinnamon, MATE, KDE Plasma) when the Glass Dock is active.
//! Persists a backup file so bars recover cleanly on runtime toggle-off, exit, or after crashes.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::config;
use crate::platform::desktop::{command_exists, detect_desktop_env};
use crate::storage;

const GNOME_DOCK_EXTENSIONS: [&str; 4] = [
    "ubuntu-dock@ubuntu.com",
    "dash-to-dock@micxgx.gmail.com",
    "dash-to-panel@jderose9.github.com",
    "dash2dock-lite@icedman.github.com",
];

const GNOME_TOPBAR_HIDE_EXTENSIONS: [&str; 1] = ["hidetopbar@mathieu.bidon.ca"];

static SYSBAR_LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SystemBarBackup {
    /// GNOME dock/panel extensions disabled while Glass Dock is active.
    pub gnome_disabled_extensions: Vec<String>,
    /// GNOME top-bar-hiding extensions enabled while Glass Dock is active.
    pub gnome_enabled_extensions: Vec<String>,
    /// Legacy XFCE single-panel backup (retained to restore older backup files cleanly).
    pub xfce_panel_autohide: Option<String>,
    /// Per-panel XFCE autohide backups: `(panel_id, previous_value_if_present)`.
    pub xfce_panels_autohide: Vec<(String, Option<String>)>,
    /// Cinnamon `org.cinnamon panels-autohide` previous value.
    pub cinnamon_panels_autohide: Option<String>,
    /// MATE panel toplevel IDs whose `auto-hide` was switched from `false` to `true`.
    pub mate_autohide_toplevels: Vec<String>,
    /// KDE Plasma panel hiding backups: `(panel_id, previous_hiding_mode)`.
    pub kde_panels_hiding: Vec<(String, String)>,
}

impl SystemBarBackup {
    pub fn is_empty(&self) -> bool {
        self.gnome_disabled_extensions.is_empty()
            && self.gnome_enabled_extensions.is_empty()
            && self.xfce_panel_autohide.is_none()
            && self.xfce_panels_autohide.is_empty()
            && self.cinnamon_panels_autohide.is_none()
            && self.mate_autohide_toplevels.is_empty()
            && self.kde_panels_hiding.is_empty()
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

/// Filters installed GNOME extensions to known top-bar-hiding extensions that are not yet enabled.
pub fn filter_gnome_topbar_extensions<'a>(
    installed: impl IntoIterator<Item = &'a str>,
    enabled: &[String],
) -> Vec<String> {
    installed
        .into_iter()
        .map(str::trim)
        .filter(|ext| {
            GNOME_TOPBAR_HIDE_EXTENSIONS.contains(ext) && !enabled.iter().any(|e| e == ext)
        })
        .map(ToString::to_string)
        .collect()
}

/// Enables Cinnamon autohide tokens on all panels: `['1:false', '2:intel']` -> `['1:true', '2:true']`.
fn cinnamon_enable_autohide(current: &str) -> Option<String> {
    let next = current
        .replace(":false", ":true")
        .replace(":intel", ":true");
    (next != current).then_some(next)
}

/// Extracts numeric panel IDs from `xfconf-query -c xfce4-panel -p /panels` output.
pub fn parse_xfce_panel_ids(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && line.chars().all(|c| c.is_ascii_digit()))
        .map(ToString::to_string)
        .collect()
}

/// Parses a GSettings string array such as `['top', 'bottom']` into safe identifier strings.
pub fn parse_gsettings_str_list(raw: &str) -> Vec<String> {
    let trimmed = raw.trim().trim_start_matches('@');
    let Some(start) = trimmed.find('[') else {
        return Vec::new();
    };
    let Some(end) = trimmed.rfind(']') else {
        return Vec::new();
    };
    if end <= start {
        return Vec::new();
    }
    trimmed[start + 1..end]
        .split(',')
        .map(|tok| tok.trim().trim_matches('\'').trim_matches('"').trim())
        .filter(|id| {
            !id.is_empty()
                && id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        })
        .map(ToString::to_string)
        .collect()
}

/// Parses `panel_id:hiding_mode` lines returned from KDE Plasma's `evaluateScript`.
pub fn parse_kde_panels(stdout: &str) -> Vec<(String, String)> {
    stdout
        .lines()
        .filter_map(|line| {
            let (id, mode) = line.trim().split_once(':')?;
            let id = id.trim();
            let mode = mode.trim();
            if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            if !matches!(
                mode,
                "none" | "autohide" | "dodgewindows" | "windowsgobelow" | "windowscover"
            ) {
                return None;
            }
            Some((id.to_string(), mode.to_string()))
        })
        .collect()
}

fn find_kde_qdbus() -> Option<&'static str> {
    ["qdbus6", "qdbus", "qdbus-qt5"]
        .into_iter()
        .find(|cmd| command_exists(cmd))
}

fn run_kde_script(qdbus: &str, script: &str) -> Option<String> {
    let out = Command::new(qdbus)
        .args([
            "org.kde.plasmashell",
            "/PlasmaShell",
            "org.kde.PlasmaShell.evaluateScript",
            script,
        ])
        .output()
        .ok()?;
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        None
    }
}

/// Hides the desktop's native dock/panels and records the prior state to disk.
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

    // 1. Ubuntu / GNOME Shell: disable dock/panel extensions & optionally enable installed hidetopbar
    if (de.contains("gnome") || de.contains("ubuntu")) && command_exists("gnome-extensions") {
        let enabled_list: Vec<String> = Command::new("gnome-extensions")
            .args(["list", "--enabled"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .map(|l| l.trim().to_string())
                    .filter(|l| !l.is_empty())
                    .collect()
            })
            .unwrap_or_default();

        let targets = filter_gnome_dock_extensions(enabled_list.iter().map(String::as_str));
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

        if let Ok(out) = Command::new("gnome-extensions").args(["list"]).output()
            && out.status.success()
        {
            let installed_stdout = String::from_utf8_lossy(&out.stdout);
            let topbar_exts =
                filter_gnome_topbar_extensions(installed_stdout.lines(), &enabled_list);
            for ext in topbar_exts {
                if let Ok(st) = Command::new("gnome-extensions")
                    .args(["enable", &ext])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    && st.success()
                {
                    backup.gnome_enabled_extensions.push(ext);
                }
            }
        }
    }

    // 2. XFCE: auto-hide all panels (covers both top and bottom panels)
    if de.contains("xfce") && command_exists("xfconf-query") {
        let panel_ids = Command::new("xfconf-query")
            .args(["-c", "xfce4-panel", "-p", "/panels"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| parse_xfce_panel_ids(&String::from_utf8_lossy(&o.stdout)))
            .filter(|ids| !ids.is_empty())
            .unwrap_or_else(|| vec!["1".to_string()]);

        for id in panel_ids {
            let prop = format!("/panels/panel-{id}/autohide-behavior");
            match Command::new("xfconf-query")
                .args(["-c", "xfce4-panel", "-p", &prop])
                .output()
            {
                Ok(out) if out.status.success() => {
                    let prev = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if prev != "2" && !prev.is_empty() {
                        let st = Command::new("xfconf-query")
                            .args(["-c", "xfce4-panel", "-p", &prop, "-s", "2"])
                            .stdout(Stdio::null())
                            .stderr(Stdio::null())
                            .status();
                        if st.is_ok_and(|s| s.success()) {
                            backup.xfce_panels_autohide.push((id, Some(prev)));
                        }
                    }
                }
                _ => {
                    let st = Command::new("xfconf-query")
                        .args([
                            "-c",
                            "xfce4-panel",
                            "-p",
                            &prop,
                            "-n",
                            "-t",
                            "int",
                            "-s",
                            "2",
                        ])
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status();
                    if st.is_ok_and(|s| s.success()) {
                        backup.xfce_panels_autohide.push((id, None));
                    }
                }
            }
        }
    }

    // 3. Cinnamon: auto-hide all panels (top/bottom/side)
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

    // 4. MATE: auto-hide all toplevel panels (top/bottom)
    if de.contains("mate")
        && command_exists("gsettings")
        && let Ok(out) = Command::new("gsettings")
            .args(["get", "org.mate.panel", "toplevel-id-list"])
            .output()
        && out.status.success()
    {
        let ids = parse_gsettings_str_list(&String::from_utf8_lossy(&out.stdout));
        for id in ids {
            let schema_path = format!("org.mate.panel.toplevel:/org/mate/panel/toplevels/{id}/");
            if let Ok(cur) = Command::new("gsettings")
                .args(["get", &schema_path, "auto-hide"])
                .output()
                && cur.status.success()
                && String::from_utf8_lossy(&cur.stdout).trim() == "false"
            {
                let st = Command::new("gsettings")
                    .args(["set", &schema_path, "auto-hide", "true"])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
                if st.is_ok_and(|s| s.success()) {
                    backup.mate_autohide_toplevels.push(id);
                }
            }
        }
    }

    // 5. KDE Plasma: auto-hide panels and record each panel's prior hiding mode by ID
    if (de.contains("kde") || de.contains("plasma"))
        && let Some(qdbus) = find_kde_qdbus()
        && let Some(stdout) = run_kde_script(
            qdbus,
            "panels().forEach(function(p){ print(p.id + ':' + p.hiding); });",
        )
    {
        let to_hide: Vec<(String, String)> = parse_kde_panels(&stdout)
            .into_iter()
            .filter(|(_, mode)| mode != "autohide")
            .collect();
        if !to_hide.is_empty() {
            let id_list = to_hide
                .iter()
                .map(|(id, _)| id.as_str())
                .collect::<Vec<_>>()
                .join(",");
            let script = format!(
                "var ids=[{id_list}]; panels().forEach(function(p){{ if(ids.indexOf(p.id)!==-1){{ p.hiding='autohide'; }} }});"
            );
            if run_kde_script(qdbus, &script).is_some() {
                backup.kde_panels_hiding = to_hide;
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
        for ext in &backup.gnome_enabled_extensions {
            if let Ok(st) = Command::new("gnome-extensions")
                .args(["disable", ext])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                && st.success()
            {
                restored = true;
            }
        }
    }

    if command_exists("xfconf-query") {
        if let Some(prev) = &backup.xfce_panel_autohide {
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
        for (id, prev_opt) in &backup.xfce_panels_autohide {
            let prop = format!("/panels/panel-{id}/autohide-behavior");
            let val = prev_opt.as_deref().unwrap_or("0");
            let _ = Command::new("xfconf-query")
                .args(["-c", "xfce4-panel", "-p", &prop, "-s", val])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            restored = true;
        }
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

    if !backup.mate_autohide_toplevels.is_empty() && command_exists("gsettings") {
        for id in &backup.mate_autohide_toplevels {
            let schema_path = format!("org.mate.panel.toplevel:/org/mate/panel/toplevels/{id}/");
            let _ = Command::new("gsettings")
                .args(["set", &schema_path, "auto-hide", "false"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            restored = true;
        }
    }

    if !backup.kde_panels_hiding.is_empty()
        && let Some(qdbus) = find_kde_qdbus()
    {
        let mut clauses = String::new();
        for (id, prev) in &backup.kde_panels_hiding {
            clauses.push_str(&format!("if(p.id=={id}){{ p.hiding='{prev}'; }}"));
        }
        let script = format!("panels().forEach(function(p){{ {clauses} }});");
        if run_kde_script(qdbus, &script).is_some() {
            restored = true;
        }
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
        if should_hide {
            if let Err(e) = hide_system_bar() {
                log::warn!("Failed to hide system bar: {e}");
            }
            self.active = true;
        } else {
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
    fn filters_known_gnome_dock_and_topbar_extensions_safely() {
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

        let installed = [
            "ubuntu-dock@ubuntu.com",
            "hidetopbar@mathieu.bidon.ca",
            "ding@rastersoft.com",
        ];
        let enabled_vec: Vec<String> = enabled.iter().map(|s| (*s).to_string()).collect();
        assert_eq!(
            filter_gnome_topbar_extensions(installed, &enabled_vec),
            vec!["hidetopbar@mathieu.bidon.ca".to_string()]
        );
        // Do not claim hidetopbar if the user already enabled it
        let mut already_on = enabled_vec;
        already_on.push("hidetopbar@mathieu.bidon.ca".to_string());
        assert!(filter_gnome_topbar_extensions(installed, &already_on).is_empty());
    }

    #[test]
    fn parses_xfce_cinnamon_mate_and_kde_panel_outputs() {
        assert_eq!(
            parse_xfce_panel_ids("Value is an array with 2 items:\n\n0\n1\n"),
            vec!["0".to_string(), "1".to_string()]
        );
        assert_eq!(
            cinnamon_enable_autohide("['1:false', '2:intel']"),
            Some("['1:true', '2:true']".to_string())
        );
        assert_eq!(cinnamon_enable_autohide("['1:true']"), None);
        assert_eq!(
            parse_gsettings_str_list("['top', 'bottom']"),
            vec!["top".to_string(), "bottom".to_string()]
        );
        assert_eq!(
            parse_kde_panels("1:none\n2:autohide\n3:dodgewindows\ninvalid:bad\n"),
            vec![
                ("1".to_string(), "none".to_string()),
                ("2".to_string(), "autohide".to_string()),
                ("3".to_string(), "dodgewindows".to_string()),
            ]
        );
    }

    #[test]
    fn system_bar_backup_round_trips_json() {
        let orig = SystemBarBackup {
            gnome_disabled_extensions: vec!["ubuntu-dock@ubuntu.com".into()],
            gnome_enabled_extensions: vec!["hidetopbar@mathieu.bidon.ca".into()],
            xfce_panel_autohide: None,
            xfce_panels_autohide: vec![("0".into(), Some("0".into())), ("1".into(), None)],
            cinnamon_panels_autohide: Some("['1:false']".into()),
            mate_autohide_toplevels: vec!["top".into(), "bottom".into()],
            kde_panels_hiding: vec![("1".into(), "none".into())],
        };
        let raw = serde_json::to_string(&orig).unwrap();
        let decoded: SystemBarBackup = serde_json::from_str(&raw).unwrap();
        assert_eq!(decoded, orig);
        assert!(!decoded.is_empty());
        assert!(SystemBarBackup::default().is_empty());
    }
}
