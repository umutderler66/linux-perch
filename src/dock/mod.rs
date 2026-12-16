//! Optional Glass Dock: pinned & running Linux apps, unread badges, magnification lens, and system tray cluster.

pub mod lens;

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
    pub running: bool,
    pub active: bool,
    pub badge_count: u32,
    pub desktop_idx: Option<usize>,
}

pub struct GlassDock {
    pub items: Vec<DockAppItem>,
    pub desktop_apps: Vec<DesktopApp>,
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

    pub fn sync_pins_and_running(
        &mut self,
        cfg: &DockCfg,
        apps: &[DesktopApp],
        running_classes: &[String],
        active_class: Option<&str>,
    ) {
        self.desktop_apps = apps.to_vec();
        let mut next = Vec::new();
        for (i, pin) in cfg.pins.iter().enumerate() {
            let low = pin.to_ascii_lowercase();
            let matched = apps
                .iter()
                .enumerate()
                .find(|(_, a)| a.id.contains(&low) || a.name.to_ascii_lowercase().contains(&low));
            let running = running_classes
                .iter()
                .any(|c| c.to_ascii_lowercase().contains(&low));
            let active = active_class.is_some_and(|c| c.to_ascii_lowercase().contains(&low));
            let (name, desktop_idx) = match matched {
                Some((idx, a)) => (a.name.clone(), Some(idx)),
                None => (pin.clone(), None),
            };
            next.push(DockAppItem {
                id: low.clone(),
                name,
                color: app_badge_color(i, &low),
                icon: app_badge_icon(&low),
                running,
                active,
                badge_count: 0,
                desktop_idx,
            });
        }
        self.items = next;
        self.lens.resize(self.items.len(), cfg.zoom_scale);
        self.dirty = true;
    }

    pub fn surface_width_dip(&self, cfg: &DockCfg) -> f32 {
        let icon_slot = cfg.icon_size + 10.0;
        let left_cluster = 92.0; // Launcher + Search
        let apps_w = self.items.len() as f32 * icon_slot;
        let right_cluster = if cfg.show_clock || cfg.show_battery || cfg.show_mic {
            216.0
        } else {
            16.0
        };
        (left_cluster + apps_w + right_cluster + 24.0).clamp(320.0, 1280.0)
    }

    pub fn surface_height_dip(&self, cfg: &DockCfg) -> f32 {
        (cfg.icon_size + 28.0).max(66.0)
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

        for (i, item) in self.items.iter().enumerate() {
            let zoom = self.lens.scales.get(i).copied().unwrap_or(1.0);
            let s = (cfg.icon_size * 0.84 * zoom).min(pill.h + 8.0);
            let cx = x + i as f32 * slot_w + slot_w * 0.5;
            let icon_y = cy - s * 0.5 - (zoom - 1.0) * 14.0;
            let box_r = RectF::new(cx - s * 0.5, icon_y, s, s);

            if item.active {
                p.fill_rounded_rect(box_r.inset(-4.0), 12.0, theme.card_hover);
            }
            p.fill_rounded_rect(box_r, s * 0.25, item.color);
            icons::draw_icon(p, item.icon, box_r.inset(s * 0.22), Rgba::WHITE);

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

            self.hits
                .push(HitRegion::new(box_r, Action::DockLaunchApp(i)));
        }

        x += self.items.len() as f32 * slot_w + 10.0;

        // Right tray cluster
        if cfg.show_clock || cfg.show_battery || cfg.show_mic {
            p.draw_line(x, pill.y + 12.0, x, pill.bottom() - 12.0, 1.0, theme.border);
            x += 14.0;

            icons::draw_icon(
                p,
                Icon::ChevronUp,
                RectF::new(x, cy - 8.0, 16.0, 16.0),
                theme.text,
            );
            x += 24.0;

            if cfg.show_mic {
                icons::draw_icon(
                    p,
                    if self.mic_muted {
                        Icon::MicOff
                    } else {
                        Icon::Mic
                    },
                    RectF::new(x, cy - 8.0, 16.0, 16.0),
                    if self.mic_muted {
                        theme.danger
                    } else {
                        theme.text
                    },
                );
                x += 24.0;
            }

            if cfg.show_battery {
                let pct = self.battery.map(|b| b.percent).unwrap_or(100);
                icons::draw_icon(
                    p,
                    Icon::Battery,
                    RectF::new(x, cy - 8.0, 18.0, 16.0),
                    theme.text,
                );
                p.draw_text(
                    RectF::new(x + 21.0, cy - 9.0, 36.0, 18.0),
                    &format!("{pct}%"),
                    11.5,
                    FontWeight::SemiBold,
                    theme.text,
                    TextAlign::Left,
                );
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

fn app_badge_color(idx: usize, id: &str) -> Rgba {
    if id.contains("file") || id.contains("nautilus") || id.contains("dolphin") {
        return Rgba(245, 180, 38, 255);
    }
    if id.contains("firefox") || id.contains("chrom") || id.contains("brave") {
        return Rgba(56, 134, 248, 255);
    }
    if id.contains("spotify") || id.contains("music") {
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
    } else if id.contains("spotify") || id.contains("music") {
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
