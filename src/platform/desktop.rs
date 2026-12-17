//! XDG .desktop entry scanner, icon resolver, URL/app launcher, and autostart management.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Clone, Debug)]
pub struct DesktopApp {
    pub id: String,
    pub name: String,
    pub generic_name: String,
    pub comment: String,
    pub exec: String,
    pub icon_name: String,
    pub icon_path: Option<PathBuf>,
    pub startup_wm_class: String,
    pub terminal: bool,
}

pub fn detect_desktop_env() -> String {
    if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() {
        return "Hyprland".to_string();
    }
    if std::env::var_os("SWAYSOCK").is_some() {
        return "Sway".to_string();
    }
    std::env::var("XDG_CURRENT_DESKTOP")
        .or_else(|_| std::env::var("DESKTOP_SESSION"))
        .unwrap_or_else(|_| "Unknown".to_string())
}

pub fn command_exists(cmd: &str) -> bool {
    let Some(paths) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&paths).any(|dir| dir.join(cmd).is_file())
}

pub fn desktop_dirs() -> Vec<PathBuf> {
    let mut dirs_list = Vec::new();
    if let Some(home) = dirs::data_local_dir() {
        dirs_list.push(home.join("applications"));
        dirs_list.push(home.join("flatpak/exports/share/applications"));
    }
    dirs_list.push(PathBuf::from("/usr/local/share/applications"));
    dirs_list.push(PathBuf::from("/usr/share/applications"));
    dirs_list.push(PathBuf::from("/var/lib/flatpak/exports/share/applications"));
    dirs_list.push(PathBuf::from("/var/lib/snapd/desktop/applications"));
    dirs_list
}

pub fn scan_desktop_apps() -> Vec<DesktopApp> {
    let mut seen_ids = HashSet::new();
    let mut apps = Vec::new();

    for dir in desktop_dirs() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let id = stem.to_ascii_lowercase();
            if seen_ids.contains(&id) {
                continue;
            }
            if let Some(app) = parse_desktop_file(&path, &id) {
                seen_ids.insert(id);
                apps.push(app);
            }
        }
    }

    apps.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
    });
    apps
}

pub fn parse_desktop_file(path: &Path, id: &str) -> Option<DesktopApp> {
    let content = fs::read_to_string(path).ok()?;
    let mut in_entry = false;
    let mut entry_type = String::new();
    let mut name = String::new();
    let mut generic_name = String::new();
    let mut comment = String::new();
    let mut exec = String::new();
    let mut icon_name = String::new();
    let mut startup_wm_class = String::new();
    let mut no_display = false;
    let mut hidden = false;
    let mut terminal = false;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        match key {
            "Type" => entry_type = val.to_string(),
            "Name" if name.is_empty() => name = val.to_string(),
            "GenericName" if generic_name.is_empty() => generic_name = val.to_string(),
            "Comment" if comment.is_empty() => comment = val.to_string(),
            "Exec" => exec = strip_exec_placeholders(val),
            "Icon" => icon_name = val.to_string(),
            "StartupWMClass" if startup_wm_class.is_empty() => {
                startup_wm_class = val.to_string();
            }
            "NoDisplay" => no_display = val.eq_ignore_ascii_case("true"),
            "Hidden" => hidden = val.eq_ignore_ascii_case("true"),
            "Terminal" => terminal = val.eq_ignore_ascii_case("true"),
            _ => {}
        }
    }

    if entry_type != "Application" || no_display || hidden || name.is_empty() || exec.is_empty() {
        return None;
    }

    let icon_path = resolve_icon_path(&icon_name);
    Some(DesktopApp {
        id: id.to_string(),
        name,
        generic_name,
        comment,
        exec,
        icon_name,
        icon_path,
        startup_wm_class,
        terminal,
    })
}

pub fn strip_exec_placeholders(exec: &str) -> String {
    let mut out = Vec::new();
    for token in exec.split_whitespace() {
        if matches!(
            token,
            "%f" | "%F"
                | "%u"
                | "%U"
                | "%d"
                | "%D"
                | "%n"
                | "%N"
                | "%i"
                | "%c"
                | "%k"
                | "%v"
                | "%m"
        ) {
            continue;
        }
        out.push(token.trim_matches('"'));
    }
    out.join(" ")
}

pub fn resolve_icon_path(icon: &str) -> Option<PathBuf> {
    if icon.is_empty() {
        return None;
    }
    let direct = PathBuf::from(icon);
    if direct.is_absolute() && direct.is_file() {
        return Some(direct);
    }
    let mut bases: Vec<PathBuf> = vec![
        "/usr/share/icons/Yaru/48x48/apps".into(),
        "/usr/share/icons/Yaru/64x64/apps".into(),
        "/usr/share/icons/Yaru/128x128/apps".into(),
        "/usr/share/icons/Yaru/256x256/apps".into(),
        "/usr/share/icons/Yaru/512x512/apps".into(),
        "/usr/share/icons/Papirus/48x48/apps".into(),
        "/usr/share/icons/Papirus/64x64/apps".into(),
        "/usr/share/icons/hicolor/48x48/apps".into(),
        "/usr/share/icons/hicolor/64x64/apps".into(),
        "/usr/share/icons/hicolor/128x128/apps".into(),
        "/usr/share/icons/hicolor/256x256/apps".into(),
        "/usr/share/icons/hicolor/512x512/apps".into(),
        "/usr/share/icons/Adwaita/48x48/apps".into(),
        "/usr/share/icons/breeze/apps/48".into(),
        "/usr/share/pixmaps".into(),
        "/var/lib/snapd/desktop/icons".into(),
        "/var/lib/flatpak/exports/share/icons/hicolor/48x48/apps".into(),
        "/var/lib/flatpak/exports/share/icons/hicolor/64x64/apps".into(),
        "/var/lib/flatpak/exports/share/icons/hicolor/128x128/apps".into(),
    ];
    if let Some(data_dir) = dirs::data_local_dir() {
        bases.push(data_dir.join("icons/hicolor/48x48/apps"));
        bases.push(data_dir.join("icons/hicolor/128x128/apps"));
        bases.push(data_dir.join("flatpak/exports/share/icons/hicolor/48x48/apps"));
        bases.push(data_dir.join("flatpak/exports/share/icons/hicolor/128x128/apps"));
        bases.push(data_dir.join("icons"));
    }
    let has_raster_ext = icon.ends_with(".png") || icon.ends_with(".jpg");
    for base in bases {
        if has_raster_ext {
            let direct_in_base = base.join(icon);
            if direct_in_base.is_file() {
                return Some(direct_in_base);
            }
        }
        for ext in ["png", "jpg"] {
            let p = base.join(format!("{icon}.{ext}"));
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

pub fn launch_app(app: &DesktopApp) -> Result<(), String> {
    let parts: Vec<&str> = app.exec.split_whitespace().collect();
    if parts.is_empty() {
        return Err("empty Exec command".into());
    }
    let mut cmd = if app.terminal {
        let term = [
            "x-terminal-emulator",
            "kitty",
            "alacritty",
            "foot",
            "gnome-terminal",
            "xterm",
        ]
        .into_iter()
        .find(|t| command_exists(t))
        .unwrap_or("xterm");
        let mut c = Command::new(term);
        c.arg("-e").args(&parts);
        c
    } else {
        let mut c = Command::new(parts[0]);
        c.args(&parts[1..]);
        c
    };
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("failed to launch {}: {e}", app.name))
}

pub fn open_target(target: &str) {
    let _ = Command::new("xdg-open")
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

pub fn autostart_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("autostart/linux-perch.desktop")
}

pub fn install_autostart() -> Result<PathBuf, String> {
    install_autostart_with_dock(false)
}

pub fn install_autostart_with_dock(with_dock: bool) -> Result<PathBuf, String> {
    let exe = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "linux-perch".to_string());
    let exec_line = if with_dock {
        format!("{exe} --dock")
    } else {
        exe
    };
    let path = autostart_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
    }
    let content = format!(
        "[Desktop Entry]\nType=Application\nName=LinuxPerch\nComment=Dynamic Island and Glass Dock for Linux\nExec={exec_line}\nTerminal=false\nCategories=Utility;\nX-GNOME-Autostart-enabled=true\n"
    );
    fs::write(&path, content).map_err(|e| format!("write {}: {e}", path.display()))?;
    Ok(path)
}

pub fn uninstall_autostart() -> Result<(), String> {
    let path = autostart_path();
    if path.exists() {
        fs::remove_file(&path).map_err(|e| format!("remove {}: {e}", path.display()))?;
    }
    Ok(())
}

/// Parses `text/uri-list` drop payloads into local filesystem paths.
pub fn parse_uri_list(raw: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("file://") {
            let decoded = percent_decode(rest);
            let p = PathBuf::from(decoded);
            if p.exists() {
                out.push(p);
            }
        }
    }
    out
}

pub fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Ok(s), Some(_)) = (std::str::from_utf8(&bytes[i + 1..i + 3]), Some(()))
            && let Ok(val) = u8::from_str_radix(s, 16)
        {
            out.push(val);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_exec_removes_xdg_field_codes() {
        assert_eq!(
            strip_exec_placeholders("/usr/bin/firefox %u"),
            "/usr/bin/firefox"
        );
        assert_eq!(
            strip_exec_placeholders("code --new-window %F"),
            "code --new-window"
        );
    }

    #[test]
    fn parse_uri_list_decodes_spaces_for_existing_paths() {
        let dir = std::env::temp_dir().join(format!("linux_perch_uri_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let f = dir.join("my file.txt");
        fs::write(&f, "hi").unwrap();
        let encoded = format!("file://{}/my%20file.txt\n# comment\n", dir.display());
        let parsed = parse_uri_list(&encoded);
        assert_eq!(parsed, vec![f]);
        let _ = fs::remove_dir_all(&dir);
    }
}
