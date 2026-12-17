//! Optional Glass Dock: smart pinned & running Linux apps, real XDG icons, magnification lens,
//! hover tooltips, and interactive system tray cluster.

pub mod lens;

use std::collections::HashMap;
use std::path::PathBuf;

use chrono::Local;

use crate::config::{DockCfg, Rgba, ThemeColors};
use crate::dock::lens::Lens;
use crate::geometry::RectF;
use crate::platform::dbus::BatteryInfo;
use crate::platform::desktop::{self, DesktopApp};
use crate::ui::hit::{Action, HitRegion};
use crate::ui::icons::{self, Icon};
use crate::ui::painter::{FontWeight, Painter, TextAlign};

#[derive(Clone, Debug)]
pub struct DockAppItem {
    pub id: String,
    pub name: String,
    pub color: Rgba,
    pub icon: Icon,
    pub icon_rgba: Option<(Vec<u8>, u32, u32)>,
    pub wm_class: Option<String>,
    pub running: bool,
    pub active: bool,
    pub badge_count: u32,
    pub desktop_idx: Option<usize>,
}

pub struct GlassDock {
    pub items: Vec<DockAppItem>,
    pub desktop_apps: Vec<DesktopApp>,
    icon_cache: HashMap<PathBuf, Option<(Vec<u8>, u32, u32)>>,
    pub lens: Lens,
    pub hover_pos: Option<(f32, f32)>,
    pub battery: Option<BatteryInfo>,
    pub mic_muted: bool,
    pub hits: Vec<HitRegion>,
    pub dirty: bool,
    last_centers: Vec<f32>,
}

impl Default for GlassDock {
    fn default() -> Self {
        Self::new()
    }
}

impl GlassDock {
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            desktop_apps: Vec::new(),
            icon_cache: HashMap::new(),
            lens: Lens::new(0, 1.38),
            hover_pos: None,
            battery: None,
            mic_muted: false,
            hits: Vec::new(),
            dirty: true,
            last_centers: Vec::new(),
        }
    }

    pub fn set_demo_items(&mut self) {
        self.items = vec![
            DockAppItem {
                id: "files".into(),
                name: "Files".into(),
                color: Rgba(245, 180, 38, 255),
                icon: Icon::Folder,
                icon_rgba: None,
                wm_class: None,
                running: true,
                active: false,
                badge_count: 0,
                desktop_idx: None,
            },
            DockAppItem {
                id: "firefox".into(),
                name: "Browser".into(),
                color: Rgba(56, 134, 248, 255),
                icon: Icon::Globe,
                icon_rgba: None,
                wm_class: None,
                running: true,
                active: true,
                badge_count: 0,
                desktop_idx: None,
            },
            DockAppItem {
                id: "thunderbird".into(),
                name: "Mail".into(),
                color: Rgba(20, 178, 170, 255),
                icon: Icon::Notifications,
                icon_rgba: None,
                wm_class: None,
                running: true,
                active: false,
                badge_count: 3,
                desktop_idx: None,
            },
            DockAppItem {
                id: "spotify".into(),
                name: "Music".into(),
                color: Rgba(242, 114, 82, 255),
                icon: Icon::Music,
                icon_rgba: None,
                wm_class: None,
                running: true,
                active: false,
                badge_count: 0,
                desktop_idx: None,
            },
            DockAppItem {
                id: "wallpapers".into(),
                name: "Photos".into(),
                color: Rgba(168, 85, 247, 255),
                icon: Icon::Image,
                icon_rgba: None,
                wm_class: None,
                running: false,
                active: false,
                badge_count: 0,
                desktop_idx: None,
            },
            DockAppItem {
                id: "notes".into(),
                name: "Notes".into(),
                color: Rgba(124, 134, 152, 255),
                icon: Icon::Notes,
                icon_rgba: None,
                wm_class: None,
                running: false,
                active: false,
                badge_count: 0,
                desktop_idx: None,
            },
            DockAppItem {
                id: "terminal".into(),
                name: "Terminal".into(),
                color: Rgba(44, 54, 72, 255),
                icon: Icon::Terminal,
                icon_rgba: None,
                wm_class: None,
                running: true,
                active: false,
                badge_count: 0,
                desktop_idx: None,
            },
            DockAppItem {
                id: "steam".into(),
                name: "Games".into(),
                color: Rgba(34, 197, 94, 255),
                icon: Icon::Widgets,
                icon_rgba: None,
                wm_class: None,
                running: false,
                active: false,
                badge_count: 0,
                desktop_idx: None,
            },
        ];
        self.lens.resize(self.items.len(), 1.38);
        self.battery = Some(BatteryInfo {
            percent: 84,
            charging: false,
        });
        self.dirty = true;
    }

    fn load_cached_icon(&mut self, path: &PathBuf) -> Option<(Vec<u8>, u32, u32)> {
        if let Some(cached) = self.icon_cache.get(path) {
            return cached.clone();
        }
        let decoded = image::open(path).ok().map(|img| {
            let resized = img.resize_exact(48, 48, image::imageops::FilterType::Triangle);
            (resized.to_rgba8().into_raw(), 48u32, 48u32)
        });
        self.icon_cache.insert(path.clone(), decoded.clone());
        decoded
    }

    pub fn set_desktop_apps(&mut self, apps: &[DesktopApp]) {
        self.desktop_apps = apps.to_vec();
    }

    pub fn sync_pins_and_running(
        &mut self,
        cfg: &DockCfg,
        apps: &[DesktopApp],
        running_classes: &[String],
        active_class: Option<&str>,
    ) {
        if self.desktop_apps.len() != apps.len() {
            self.desktop_apps = apps.to_vec();
        }

        let is_default_preset =
            cfg.pins.as_slice() == ["files", "firefox", "terminal", "code", "spotify"];
        let mut next: Vec<DockAppItem> = Vec::new();
        let mut represented_classes: Vec<String> = Vec::new();
        let mut used_desktop_indices: Vec<usize> = Vec::new();
        let mut matched_default_count = 0usize;

        for (i, pin) in cfg.pins.iter().enumerate() {
            let low = pin.to_ascii_lowercase();
            let builtin = pin_aliases(&low);
            let custom = [low.as_str()];
            let aliases: &[&str] = if builtin.is_empty() { &custom } else { builtin };
            let matched = match_desktop_app(apps, aliases, &used_desktop_indices);

            let matched_cls = running_classes
                .iter()
                .find(|c| class_matches_aliases(c, aliases))
                .cloned();
            let running = matched_cls.is_some();
            let active = active_class.is_some_and(|c| class_matches_aliases(c, aliases));

            if is_default_preset && matched.is_none() && !running {
                continue;
            }
            if is_default_preset {
                matched_default_count += 1;
            }

            if let Some(ref mc) = matched_cls {
                represented_classes.push(mc.to_ascii_lowercase());
            }

            let (name, desktop_idx, icon_rgba, item_id) = match matched {
                Some((idx, a)) => {
                    used_desktop_indices.push(idx);
                    let rgba = a.icon_path.as_ref().and_then(|p| self.load_cached_icon(p));
                    (a.name.clone(), Some(idx), rgba, a.id.clone())
                }
                None => (pin.clone(), None, None, low.clone()),
            };

            next.push(DockAppItem {
                id: item_id,
                name,
                color: app_badge_color(i, &low),
                icon: app_badge_icon(&low),
                icon_rgba,
                wm_class: matched_cls,
                running,
                active,
                badge_count: 0,
                desktop_idx,
            });
        }

        // If default preset had zero matches at all (e.g. minimal headless test with no .desktop files),
        // preserve the configured placeholder pins so widths/layout behave deterministically.
        if is_default_preset && matched_default_count == 0 {
            for (i, pin) in cfg.pins.iter().enumerate() {
                let low = pin.to_ascii_lowercase();
                next.push(DockAppItem {
                    id: low.clone(),
                    name: pin.clone(),
                    color: app_badge_color(i, &low),
                    icon: app_badge_icon(&low),
                    icon_rgba: None,
                    wm_class: None,
                    running: false,
                    active: false,
                    badge_count: 0,
                    desktop_idx: None,
                });
            }
        }

        // Append running windows that are not already pinned
        let mut unpinned_added = 0usize;
        for cls in running_classes {
            if unpinned_added >= 8 {
                break;
            }
            let cls_low = cls.to_ascii_lowercase();
            if represented_classes.iter().any(|r| r == &cls_low)
                || next
                    .iter()
                    .any(|it| cls_low.contains(&it.id) || it.id.contains(&cls_low))
            {
                continue;
            }
            represented_classes.push(cls_low.clone());
            let matched = match_desktop_app(apps, &[cls_low.as_str()], &used_desktop_indices);
            let (name, desktop_idx, icon_rgba) = match matched {
                Some((idx, a)) => {
                    used_desktop_indices.push(idx);
                    let rgba = a.icon_path.as_ref().and_then(|p| self.load_cached_icon(p));
                    (a.name.clone(), Some(idx), rgba)
                }
                None => (cls.clone(), None, None),
            };
            let active = active_class.is_some_and(|a| a.eq_ignore_ascii_case(cls));
            let color_idx = next.len();
            next.push(DockAppItem {
                id: cls_low.clone(),
                name,
                color: app_badge_color(color_idx, &cls_low),
                icon: app_badge_icon(&cls_low),
                icon_rgba,
                wm_class: Some(cls.clone()),
                running: true,
                active,
                badge_count: 0,
                desktop_idx,
            });
            unpinned_added += 1;
        }

        let changed = next.len() != self.items.len()
            || next.iter().zip(&self.items).any(|(a, b)| {
                a.id != b.id
                    || a.running != b.running
                    || a.active != b.active
                    || a.badge_count != b.badge_count
                    || a.wm_class != b.wm_class
            });

        if changed {
            self.items = next;
            self.lens.resize(self.items.len(), cfg.zoom_scale);
            self.dirty = true;
        } else {
            self.lens.resize(self.items.len(), cfg.zoom_scale);
        }
    }

    pub fn surface_width_dip(&self, cfg: &DockCfg) -> f32 {
        let icon_slot = cfg.icon_size + 10.0;
        let left_cluster = 92.0; // Launcher + Search
        let apps_w = self.items.len() as f32 * icon_slot;
        let has_tray =
            cfg.show_clock || (cfg.show_battery && self.battery.is_some()) || cfg.show_mic;
        let right_cluster = if has_tray {
            let mut w = 44.0; // divider + chevron
            if cfg.show_mic {
                w += 24.0;
            }
            if cfg.show_battery && self.battery.is_some() {
                w += 62.0;
            }
            if cfg.show_clock {
                w += 88.0;
            }
            w
        } else {
            16.0
        };
        (left_cluster + apps_w + right_cluster + 24.0).clamp(320.0, 1280.0)
    }

    pub fn surface_height_dip(&self, cfg: &DockCfg) -> f32 {
        (cfg.icon_size + 38.0).max(78.0)
    }

    pub fn tick(&mut self, dt_secs: f32) -> bool {
        if self.last_centers.is_empty() {
            return false;
        }
        let hx = self.hover_pos.map(|(x, _)| x);
        let moved = self.lens.step(hx, &self.last_centers, dt_secs);
        if moved {
            self.dirty = true;
        }
        moved
    }

    pub fn draw(
        &mut self,
        p: &mut Painter,
        surface_rect: RectF,
        cfg: &DockCfg,
        theme: &ThemeColors,
        demo_clock: Option<(&str, &str)>,
    ) -> RectF {
        self.hits.clear();
        self.dirty = false;

        let pill_h = cfg.icon_size + 18.0;
        let pill = RectF::new(
            surface_rect.x + 8.0,
            surface_rect.bottom() - pill_h - 4.0,
            surface_rect.w - 16.0,
            pill_h,
        );

        // Ambient shadow + translucent glass dock pill
        p.fill_rounded_rect(
            RectF::new(pill.x, pill.y + 3.0, pill.w, pill.h),
            18.0,
            Rgba(0, 0, 0, 70),
        );
        p.fill_rounded_rect(pill, 18.0, theme.tint);
        p.stroke_rounded_rect(pill, 18.0, 1.0, theme.border);

        let mut x = pill.x + 14.0;
        let cy = pill.cy();

        // Launcher grid button
        let launch_r = RectF::new(x, cy - 16.0, 32.0, 32.0);
        icons::draw_icon(p, Icon::AppsGrid, launch_r.inset(5.0), theme.accent);
        self.hits
            .push(HitRegion::new(launch_r, Action::DockLauncher));
        x = launch_r.right() + 10.0;

        // Search button
        let search_r = RectF::new(x, cy - 16.0, 32.0, 32.0);
        icons::draw_icon(p, Icon::Search, search_r.inset(5.0), theme.text);
        self.hits.push(HitRegion::new(search_r, Action::DockSearch));
        x = search_r.right() + 14.0;

        // App icons with magnification lens
        let slot_w = cfg.icon_size + 10.0;
        self.last_centers.clear();
        for i in 0..self.items.len() {
            self.last_centers.push(x + i as f32 * slot_w + slot_w * 0.5);
        }

        let mut hovered_tip: Option<(f32, f32, &str)> = None;

        for (i, item) in self.items.iter().enumerate() {
            let zoom = self.lens.scales.get(i).copied().unwrap_or(1.0);
            let s = (cfg.icon_size * 0.84 * zoom).min(pill.h + 8.0);
            let cx = x + i as f32 * slot_w + slot_w * 0.5;
            let icon_y = cy - s * 0.5 - (zoom - 1.0) * 14.0;
            let box_r = RectF::new(cx - s * 0.5, icon_y, s, s);

            if item.active {
                p.fill_rounded_rect(box_r.inset(-4.0), 12.0, theme.card_hover);
            }
            if let Some((rgba, iw, ih)) = &item.icon_rgba {
                p.fill_rounded_rect(box_r, s * 0.24, theme.card_bg);
                p.draw_image_rounded(box_r, s * 0.22, rgba, *iw, *ih);
            } else {
                p.fill_rounded_rect(box_r, s * 0.25, item.color);
                icons::draw_icon(p, item.icon, box_r.inset(s * 0.22), Rgba::WHITE);
            }

            if item.badge_count > 0 {
                let badge = RectF::new(box_r.right() - 8.0, box_r.y - 4.0, 16.0, 16.0);
                p.fill_circle(badge.cx(), badge.cy(), 8.0, Rgba(239, 68, 68, 255));
                p.draw_text(
                    badge,
                    &item.badge_count.min(99).to_string(),
                    9.5,
                    FontWeight::Bold,
                    Rgba::WHITE,
                    TextAlign::Center,
                );
            }

            if item.running || item.active {
                let dot_w = if item.active { 16.0 } else { 7.0 };
                let dot_col = if item.active {
                    theme.accent
                } else {
                    theme.subtext
                };
                p.fill_rounded_rect(
                    RectF::new(cx - dot_w * 0.5, pill.bottom() - 5.5, dot_w, 3.0),
                    1.5,
                    dot_col,
                );
            }

            if let Some((hx, _)) = self.hover_pos
                && (hx - cx).abs() < slot_w * 0.55
            {
                hovered_tip = Some((cx, box_r.y - 4.0, item.name.as_str()));
            }

            self.hits
                .push(HitRegion::new(box_r, Action::DockLaunchApp(i)));
        }

        if let Some((cx, top_y, label)) = hovered_tip {
            let tw = (label.chars().count() as f32 * 6.8 + 16.0).clamp(52.0, 150.0);
            let tip_y = (top_y - 20.0).max(surface_rect.y + 1.0);
            let tip_x =
                (cx - tw * 0.5).clamp(surface_rect.x + 4.0, surface_rect.right() - tw - 4.0);
            let tip_r = RectF::new(tip_x, tip_y, tw, 19.0);
            p.fill_rounded_rect(tip_r, 6.0, Rgba(16, 18, 26, 235));
            p.stroke_rounded_rect(tip_r, 6.0, 1.0, theme.border);
            p.draw_text(
                tip_r,
                label,
                10.0,
                FontWeight::SemiBold,
                Rgba::WHITE,
                TextAlign::Center,
            );
        }

        x += self.items.len() as f32 * slot_w + 10.0;

        // Right tray cluster
        let show_bat = cfg.show_battery && self.battery.is_some();
        if cfg.show_clock || show_bat || cfg.show_mic {
            p.draw_line(x, pill.y + 12.0, x, pill.bottom() - 12.0, 1.0, theme.border);
            x += 12.0;

            let chev_r = RectF::new(x, cy - 12.0, 22.0, 24.0);
            icons::draw_icon(
                p,
                Icon::ChevronUp,
                RectF::new(chev_r.x + 3.0, cy - 8.0, 16.0, 16.0),
                theme.text,
            );
            self.hits
                .push(HitRegion::new(chev_r, Action::DockOpenControls));
            x += 24.0;

            if cfg.show_mic {
                let mic_r = RectF::new(x, cy - 12.0, 22.0, 24.0);
                icons::draw_icon(
                    p,
                    if self.mic_muted {
                        Icon::MicOff
                    } else {
                        Icon::Mic
                    },
                    RectF::new(mic_r.x + 3.0, cy - 8.0, 16.0, 16.0),
                    if self.mic_muted {
                        theme.danger
                    } else {
                        theme.text
                    },
                );
                self.hits.push(HitRegion::new(mic_r, Action::DockToggleMic));
                x += 24.0;
            }

            if show_bat && let Some(bat) = self.battery {
                let bat_r = RectF::new(x, cy - 12.0, 58.0, 24.0);
                icons::draw_icon(
                    p,
                    Icon::Battery,
                    RectF::new(x, cy - 8.0, 18.0, 16.0),
                    if bat.percent <= 20 && !bat.charging {
                        theme.danger
                    } else {
                        theme.text
                    },
                );
                p.draw_text(
                    RectF::new(x + 21.0, cy - 9.0, 36.0, 18.0),
                    &format!("{}%", bat.percent),
                    11.5,
                    FontWeight::SemiBold,
                    theme.text,
                    TextAlign::Left,
                );
                self.hits
                    .push(HitRegion::new(bat_r, Action::DockOpenControls));
                x += 60.0;
            }

            if cfg.show_clock {
                let now = Local::now();
                let time_s = demo_clock
                    .map(|(t, _)| t.to_string())
                    .unwrap_or_else(|| now.format("%H:%M").to_string());
                let date_s = demo_clock
                    .map(|(_, d)| d.to_string())
                    .unwrap_or_else(|| now.format("%d-%m-%Y").to_string());
                let clk_r = RectF::new(
                    x,
                    pill.y + 8.0,
                    (pill.right() - x - 12.0).max(78.0),
                    pill.h - 16.0,
                );
                p.draw_text(
                    RectF::new(clk_r.x, clk_r.y, clk_r.w, clk_r.h * 0.52),
                    &time_s,
                    12.5,
                    FontWeight::Bold,
                    theme.text,
                    TextAlign::Center,
                );
                p.draw_text(
                    RectF::new(clk_r.x, clk_r.y + clk_r.h * 0.52, clk_r.w, clk_r.h * 0.48),
                    &date_s,
                    10.0,
                    FontWeight::Regular,
                    theme.subtext,
                    TextAlign::Center,
                );
                self.hits.push(HitRegion::new(clk_r, Action::DockClock));
            }
        }

        pill
    }

    pub fn launch_item(&self, idx: usize) {
        if let Some(item) = self.items.get(idx)
            && let Some(d_idx) = item.desktop_idx
            && let Some(app) = self.desktop_apps.get(d_idx)
        {
            let _ = desktop::launch_app(app);
        }
    }
}

pub fn pin_aliases(low: &str) -> &[&str] {
    match low {
        "files" => &[
            "org.gnome.nautilus",
            "nautilus",
            "dolphin",
            "thunar",
            "nemo",
            "pcmanfm",
            "files",
        ],
        "firefox" | "browser" => &[
            "firefox",
            "google-chrome",
            "chrome",
            "chromium",
            "brave-browser",
            "brave",
            "vivaldi",
            "zen",
        ],
        "terminal" => &[
            "org.gnome.terminal",
            "gnome-terminal",
            "kgx",
            "konsole",
            "kitty",
            "alacritty",
            "foot",
            "xfce4-terminal",
            "xterm",
        ],
        "code" => &[
            "code",
            "codium",
            "org.gnome.texteditor",
            "gnome-text-editor",
            "gedit",
            "kate",
        ],
        "spotify" | "music" => &["spotify", "rhythmbox", "vlc", "amberol", "elisa"],
        _ => &[],
    }
}

fn match_desktop_app<'a>(
    apps: &'a [DesktopApp],
    aliases: &[&str],
    used_indices: &[usize],
) -> Option<(usize, &'a DesktopApp)> {
    for alias in aliases {
        // Pass 1: exact ID or reverse-DNS leaf match
        if let Some(found) = apps.iter().enumerate().find(|(idx, a)| {
            !used_indices.contains(idx)
                && (a.id == *alias || a.id.rsplit('.').next() == Some(*alias))
        }) {
            return Some(found);
        }
        // Pass 2: segment or whole-word name match (avoids e.g. "code" matching "codeberg")
        let suffix = format!(".{alias}");
        if let Some(found) = apps.iter().enumerate().find(|(idx, a)| {
            !used_indices.contains(idx)
                && (a.id.ends_with(&suffix)
                    || a.id.split(['.', '-', '_']).any(|seg| seg == *alias)
                    || a.name.eq_ignore_ascii_case(alias)
                    || a.name
                        .to_ascii_lowercase()
                        .split_whitespace()
                        .any(|w| w == *alias))
        }) {
            return Some(found);
        }
    }
    None
}

fn class_matches_aliases(wm_class: &str, aliases: &[&str]) -> bool {
    let c = wm_class.to_ascii_lowercase();
    aliases.iter().any(|a| {
        c == *a
            || c.split(['.', '-', '_', ' ']).any(|seg| seg == *a)
            || (a.len() >= 5 && c.contains(a))
    })
}

fn app_badge_color(idx: usize, id: &str) -> Rgba {
    if id.contains("file") || id.contains("nautilus") || id.contains("dolphin") {
        return Rgba(245, 180, 38, 255);
    }
    if id.contains("firefox") || id.contains("chrom") || id.contains("brave") {
        return Rgba(56, 134, 248, 255);
    }
    if id.contains("spotify") || id.contains("music") || id.contains("vlc") {
        return Rgba(242, 114, 82, 255);
    }
    if id.contains("term")
        || id.contains("kitty")
        || id.contains("alacritty")
        || id.contains("foot")
    {
        return Rgba(44, 54, 72, 255);
    }
    if id.contains("code") {
        return Rgba(14, 165, 233, 255);
    }
    let palette = [
        Rgba(168, 85, 247, 255),
        Rgba(20, 178, 170, 255),
        Rgba(34, 197, 94, 255),
        Rgba(236, 72, 153, 255),
    ];
    palette[idx % palette.len()]
}

fn app_badge_icon(id: &str) -> Icon {
    if id.contains("file") || id.contains("nautilus") || id.contains("dolphin") {
        Icon::Folder
    } else if id.contains("firefox") || id.contains("chrom") || id.contains("brave") {
        Icon::Globe
    } else if id.contains("spotify") || id.contains("music") || id.contains("vlc") {
        Icon::Music
    } else if id.contains("term")
        || id.contains("kitty")
        || id.contains("alacritty")
        || id.contains("foot")
    {
        Icon::Terminal
    } else {
        Icon::AppsGrid
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn foot_desktop_matches_terminal_once_without_matching_code() {
        let foot = DesktopApp {
            id: "org.codeberg.dnkl.foot".into(),
            name: "Foot".into(),
            generic_name: "Terminal".into(),
            comment: String::new(),
            exec: "foot".into(),
            icon_name: "foot".into(),
            icon_path: None,
            terminal: false,
        };
        let mut dock = GlassDock::new();
        let cfg = DockCfg::default();
        dock.sync_pins_and_running(&cfg, &[foot], &[], None);

        let foot_matches: Vec<&DockAppItem> = dock
            .items
            .iter()
            .filter(|item| item.id == "org.codeberg.dnkl.foot")
            .collect();
        assert_eq!(foot_matches.len(), 1);
        assert_eq!(dock.items.len(), 1);
    }
}
