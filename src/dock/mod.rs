//! Optional Glass Dock: smart pinned & running Linux apps, real XDG icons, magnification lens,
//! hover tooltips, and interactive system tray cluster.

pub mod lens;

use std::collections::HashMap;
use std::path::PathBuf;

use chrono::Local;

use crate::config::{DockCfg, DockEdge, Rgba, ThemeColors};
use crate::dock::lens::Lens;
use crate::geometry::RectF;
use crate::i18n::{self, Lang};
use crate::platform::dbus::BatteryInfo;
use crate::platform::desktop::{self, DesktopApp};
use crate::ui::hit::{Action, HitRegion, find_hit};
use crate::ui::icons::{self, Icon};
use crate::ui::painter::{FontWeight, Painter, TextAlign};

const CTX_MENU_W: f32 = 208.0;
const CTX_ROW_H: f32 = 26.0;
const CTX_PAD: f32 = 6.0;
const CTX_GAP: f32 = 8.0;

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
    pub pinned: bool,
    pub pin_key: Option<String>,
    pub badge_count: u32,
    pub desktop_idx: Option<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DockMenuTarget {
    App(usize),
    DockBackground,
}

#[derive(Clone, Debug)]
pub struct DockContextMenu {
    pub target: DockMenuTarget,
    pub anchor_axis: f32,
    pub menu_rect: RectF,
    pub items: Vec<(String, Action, bool)>,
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
    pub context_menu: Option<DockContextMenu>,
    pub menu_hits: Vec<HitRegion>,
    pub dirty: bool,
    last_centers: Vec<f32>,
    last_vertical: bool,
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
            context_menu: None,
            menu_hits: Vec::new(),
            dirty: true,
            last_centers: Vec::new(),
            last_vertical: false,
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
                pinned: true,
                pin_key: Some("files".into()),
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
                pinned: true,
                pin_key: Some("firefox".into()),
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
                pinned: true,
                pin_key: Some("thunderbird".into()),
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
                pinned: true,
                pin_key: Some("spotify".into()),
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
                pinned: true,
                pin_key: Some("wallpapers".into()),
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
                pinned: true,
                pin_key: Some("notes".into()),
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
                pinned: true,
                pin_key: Some("terminal".into()),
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
                pinned: true,
                pin_key: Some("steam".into()),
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
        let mut active_assigned = false;

        for (i, pin) in cfg.pins.iter().enumerate() {
            let low = pin.to_ascii_lowercase();
            let builtin = pin_aliases(&low);
            let mut alias_buf: Vec<&str> = Vec::with_capacity(4);
            let aliases: &[&str] = if !builtin.is_empty() {
                builtin
            } else {
                alias_buf.push(low.as_str());
                if let Some((head, tail)) = low.split_once('_') {
                    if tail.len() >= 2 && tail != low {
                        alias_buf.push(tail);
                    }
                    if head.len() >= 2 && head != low && head != tail {
                        alias_buf.push(head);
                    }
                }
                &alias_buf
            };
            let matched = match_desktop_app(apps, aliases, &used_desktop_indices);
            let extra_wm = matched
                .map(|(_, a)| a.startup_wm_class.as_str())
                .unwrap_or("");
            let matches_pin = |c: &str| match matched {
                Some((_, app)) => desktop_app_matches_class(app, c, aliases),
                None => class_matches_aliases(c, aliases),
            };

            let active_matches = if !active_assigned {
                active_class.filter(|ac| matches_pin(ac))
            } else {
                None
            };
            let matched_cls = active_matches
                .and_then(|ac| running_classes.iter().find(|c| c.eq_ignore_ascii_case(ac)))
                .or_else(|| running_classes.iter().find(|c| matches_pin(c)))
                .cloned()
                .or_else(|| active_matches.map(ToString::to_string));
            let running = matched_cls.is_some();
            let active = active_matches.is_some() && running;
            if active {
                active_assigned = true;
            }

            if is_default_preset && matched.is_none() && !running {
                continue;
            }
            if is_default_preset {
                matched_default_count += 1;
            }

            for rc in running_classes {
                if matches_pin(rc) {
                    let rc_low = rc.to_ascii_lowercase();
                    if !represented_classes.contains(&rc_low) {
                        represented_classes.push(rc_low);
                    }
                }
            }
            if let Some(ref mc) = matched_cls {
                let mc_low = mc.to_ascii_lowercase();
                if !represented_classes.contains(&mc_low) {
                    represented_classes.push(mc_low);
                }
            }
            if !extra_wm.is_empty() {
                let ew_low = extra_wm.to_ascii_lowercase();
                if !represented_classes.contains(&ew_low) {
                    represented_classes.push(ew_low);
                }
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
                pinned: true,
                pin_key: Some(pin.clone()),
                badge_count: 0,
                desktop_idx,
            });
        }

        // If default preset had zero matches at all (e.g. minimal headless test with no .desktop files),
        // preserve the configured placeholder pins unless the user has customized dock pins.
        if !cfg.pins_customized && is_default_preset && matched_default_count == 0 {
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
                    pinned: true,
                    pin_key: Some(pin.clone()),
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
                || next.iter().any(|it| {
                    it.id.eq_ignore_ascii_case(&cls_low)
                        || it
                            .wm_class
                            .as_deref()
                            .is_some_and(|w| w.eq_ignore_ascii_case(cls))
                })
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
            let active =
                !active_assigned && active_class.is_some_and(|a| a.eq_ignore_ascii_case(cls));
            if active {
                active_assigned = true;
            }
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
                pinned: false,
                pin_key: None,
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
                    || a.pinned != b.pinned
                    || a.pin_key != b.pin_key
                    || a.badge_count != b.badge_count
                    || a.wm_class != b.wm_class
            });

        if changed {
            self.items = next;
            self.lens.resize(self.items.len(), cfg.zoom_scale);
            self.context_menu = None;
            self.menu_hits.clear();
            self.dirty = true;
        } else {
            self.lens.resize(self.items.len(), cfg.zoom_scale);
        }
    }

    pub fn is_vertical(cfg: &DockCfg) -> bool {
        matches!(cfg.edge, DockEdge::Left | DockEdge::Right)
    }

    pub fn close_context_menu(&mut self) -> bool {
        if self.context_menu.is_some() {
            self.context_menu = None;
            self.menu_hits.clear();
            self.dirty = true;
            true
        } else {
            false
        }
    }

    pub fn open_context_menu(&mut self, x: f32, y: f32, cfg: &DockCfg, lang: Lang) {
        let vertical = Self::is_vertical(cfg);
        let anchor_axis = if vertical { y } else { x };
        let clicked_app = find_hit(&self.hits, x, y).and_then(|hit| match hit.action {
            Action::DockLaunchApp(idx) if idx < self.items.len() => Some(idx),
            _ => None,
        });

        let (target, items) = if let Some(idx) = clicked_app {
            let item = &self.items[idx];
            let mut list: Vec<(String, Action, bool)> = Vec::new();
            if item.running {
                if item.active {
                    list.push((
                        i18n::t(lang, "dock.ctx.minimize").to_string(),
                        Action::DockCtxMinimize(idx),
                        false,
                    ));
                } else {
                    list.push((
                        i18n::t(lang, "dock.ctx.bring_front").to_string(),
                        Action::DockCtxActivate(idx),
                        false,
                    ));
                }
            }
            if item.desktop_idx.is_some() {
                let lbl = if item.running {
                    i18n::t(lang, "dock.ctx.new_window")
                } else {
                    i18n::t(lang, "dock.ctx.open")
                };
                list.push((lbl.to_string(), Action::DockCtxNewWindow(idx), false));
            }
            if item.pinned {
                list.push((
                    i18n::t(lang, "dock.ctx.unpin").to_string(),
                    Action::DockCtxUnpin(idx),
                    false,
                ));
                let pinned_count = self.items.iter().filter(|it| it.pinned).count();
                if idx > 0 {
                    let move_lbl = if vertical {
                        i18n::t(lang, "dock.ctx.move_up")
                    } else {
                        i18n::t(lang, "dock.ctx.move_left")
                    };
                    list.push((move_lbl.to_string(), Action::DockCtxMovePrev(idx), false));
                }
                if idx + 1 < pinned_count {
                    let move_lbl = if vertical {
                        i18n::t(lang, "dock.ctx.move_down")
                    } else {
                        i18n::t(lang, "dock.ctx.move_right")
                    };
                    list.push((move_lbl.to_string(), Action::DockCtxMoveNext(idx), false));
                }
            } else if item.desktop_idx.is_some() || item.wm_class.is_some() {
                list.push((
                    i18n::t(lang, "dock.ctx.pin").to_string(),
                    Action::DockCtxPin(idx),
                    false,
                ));
            }
            if item.running {
                list.push((
                    i18n::t(lang, "dock.ctx.close").to_string(),
                    Action::DockCtxCloseWindow(idx),
                    true,
                ));
            }
            (DockMenuTarget::App(idx), list)
        } else {
            let list = vec![
                (
                    i18n::t(lang, "dock.ctx.add_app").to_string(),
                    Action::DockLauncher,
                    false,
                ),
                (
                    i18n::t(lang, "dock.ctx.import_pins").to_string(),
                    Action::DockCtxImportSystemPins,
                    false,
                ),
                (
                    i18n::t(lang, "dock.ctx.settings").to_string(),
                    Action::DockCtxOpenSettings,
                    false,
                ),
                (
                    i18n::t(lang, "dock.ctx.floating").to_string(),
                    Action::SettingsToggleDockFloating,
                    false,
                ),
                (
                    i18n::t(lang, "dock.ctx.disable").to_string(),
                    Action::SettingsToggleDock,
                    true,
                ),
            ];
            (DockMenuTarget::DockBackground, list)
        };

        self.hover_pos = None;
        self.context_menu = Some(DockContextMenu {
            target,
            anchor_axis,
            menu_rect: RectF::default(),
            items,
        });
        self.menu_hits.clear();
        self.dirty = true;
    }

    fn context_menu_size(&self) -> Option<(f32, f32)> {
        self.context_menu
            .as_ref()
            .filter(|m| !m.items.is_empty())
            .map(|m| {
                let h = m.items.len() as f32 * CTX_ROW_H + CTX_PAD * 2.0;
                (CTX_MENU_W, h)
            })
    }

    pub fn base_surface_width_dip(&self, cfg: &DockCfg) -> f32 {
        if Self::is_vertical(cfg) {
            return (cfg.icon_size + 32.0).max(74.0);
        }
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

    pub fn base_surface_height_dip(&self, cfg: &DockCfg) -> f32 {
        if Self::is_vertical(cfg) {
            let slot_h = cfg.icon_size + 8.0;
            let top_cluster = 88.0;
            let apps_h = self.items.len() as f32 * slot_h;
            let has_tray =
                cfg.show_clock || (cfg.show_battery && self.battery.is_some()) || cfg.show_mic;
            let bottom_cluster = if has_tray {
                let mut h = 38.0; // divider + chevron
                if cfg.show_mic {
                    h += 28.0;
                }
                if cfg.show_battery && self.battery.is_some() {
                    h += 30.0;
                }
                if cfg.show_clock {
                    h += 42.0;
                }
                h
            } else {
                16.0
            };
            return (top_cluster + apps_h + bottom_cluster + 20.0).clamp(280.0, 960.0);
        }
        (cfg.icon_size + 38.0).max(78.0)
    }

    pub fn surface_width_dip(&self, cfg: &DockCfg) -> f32 {
        let base = self.base_surface_width_dip(cfg);
        if let Some((mw, _)) = self.context_menu_size() {
            if Self::is_vertical(cfg) {
                base + mw + CTX_GAP + 6.0
            } else {
                base.max(mw + 24.0)
            }
        } else {
            base
        }
    }

    pub fn surface_height_dip(&self, cfg: &DockCfg) -> f32 {
        let base = self.base_surface_height_dip(cfg);
        if let Some((_, mh)) = self.context_menu_size() {
            if Self::is_vertical(cfg) {
                base.max(mh + 24.0)
            } else {
                base + mh + CTX_GAP + 6.0
            }
        } else {
            base
        }
    }

    pub fn tick(&mut self, dt_secs: f32) -> bool {
        if self.last_centers.is_empty() {
            return false;
        }
        let hover_axis = if self.context_menu.is_some() {
            None
        } else {
            self.hover_pos
                .map(|(x, y)| if self.last_vertical { y } else { x })
        };
        let moved = self.lens.step(hover_axis, &self.last_centers, dt_secs);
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
        self.menu_hits.clear();
        self.dirty = false;
        self.last_vertical = Self::is_vertical(cfg);

        if self.last_vertical {
            return self.draw_vertical(p, surface_rect, cfg, theme, demo_clock);
        }

        let pill_h = cfg.icon_size + 18.0;
        let pill_w = (self.base_surface_width_dip(cfg).min(surface_rect.w) - 16.0).max(200.0);
        let pill_x = surface_rect.x + (surface_rect.w - pill_w) * 0.5;
        let pill_y = if cfg.edge == DockEdge::Top {
            surface_rect.y + 4.0
        } else {
            surface_rect.bottom() - pill_h - 4.0
        };
        let pill = RectF::new(pill_x, pill_y, pill_w, pill_h);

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
        if self.context_menu.is_none()
            && self
                .hover_pos
                .is_some_and(|(hx, hy)| launch_r.contains(hx, hy))
        {
            p.fill_rounded_rect(launch_r, 9.0, theme.card_hover);
        }
        icons::draw_icon(p, Icon::AppsGrid, launch_r.inset(5.0), theme.accent);
        self.hits
            .push(HitRegion::new(launch_r, Action::DockLauncher));
        x = launch_r.right() + 10.0;

        // Search button
        let search_r = RectF::new(x, cy - 16.0, 32.0, 32.0);
        if self.context_menu.is_none()
            && self
                .hover_pos
                .is_some_and(|(hx, hy)| search_r.contains(hx, hy))
        {
            p.fill_rounded_rect(search_r, 9.0, theme.card_hover);
        }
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
            let lift = (zoom - 1.0) * 14.0 * if cfg.edge == DockEdge::Top { -1.0 } else { 1.0 };
            let icon_y = cy - s * 0.5 - lift;
            let box_r = RectF::new(cx - s * 0.5, icon_y, s, s);

            draw_dock_item_graphic(p, box_r, s, item, theme);

            if item.running || item.active {
                let dot_w = if item.active { 16.0 } else { 7.0 };
                let dot_col = if item.active {
                    theme.accent
                } else {
                    theme.subtext
                };
                let dot_y = if cfg.edge == DockEdge::Top {
                    pill.y + 2.5
                } else {
                    pill.bottom() - 5.5
                };
                p.fill_rounded_rect(
                    RectF::new(cx - dot_w * 0.5, dot_y, dot_w, 3.0),
                    1.5,
                    dot_col,
                );
            }

            if self.context_menu.is_none()
                && let Some((hx, _)) = self.hover_pos
                && (hx - cx).abs() < slot_w * 0.55
            {
                let anchor_y = if cfg.edge == DockEdge::Top {
                    box_r.bottom() + 4.0
                } else {
                    box_r.y - 4.0
                };
                hovered_tip = Some((cx, anchor_y, item.name.as_str()));
            }

            self.hits
                .push(HitRegion::new(box_r, Action::DockLaunchApp(i)));
        }

        if let Some((cx, anchor_y, label)) = hovered_tip {
            let tw = (label.chars().count() as f32 * 6.8 + 16.0).clamp(52.0, 150.0);
            let tip_y = if cfg.edge == DockEdge::Top {
                anchor_y.min(surface_rect.bottom() - 20.0)
            } else {
                (anchor_y - 20.0).max(surface_rect.y + 1.0)
            };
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

        if let Some(menu_r) = self.draw_context_menu(p, surface_rect, pill, cfg, theme) {
            pill.union(menu_r)
        } else {
            pill
        }
    }

    fn draw_vertical(
        &mut self,
        p: &mut Painter,
        surface_rect: RectF,
        cfg: &DockCfg,
        theme: &ThemeColors,
        demo_clock: Option<(&str, &str)>,
    ) -> RectF {
        let is_left = cfg.edge == DockEdge::Left;
        let pill_w = (cfg.icon_size + 18.0).max(58.0);
        let pill_x = if is_left {
            surface_rect.x + 4.0
        } else {
            surface_rect.right() - pill_w - 4.0
        };
        let pill_h = (self.base_surface_height_dip(cfg) - 16.0)
            .min(surface_rect.h - 16.0)
            .max(200.0);
        let pill_y = surface_rect.y + (surface_rect.h - pill_h) * 0.5;
        let pill = RectF::new(pill_x, pill_y, pill_w, pill_h);

        let shadow_dx = if is_left { 2.0 } else { -2.0 };
        p.fill_rounded_rect(
            RectF::new(pill.x + shadow_dx, pill.y + 2.0, pill.w, pill.h),
            18.0,
            Rgba(0, 0, 0, 70),
        );
        p.fill_rounded_rect(pill, 18.0, theme.tint);
        p.stroke_rounded_rect(pill, 18.0, 1.0, theme.border);

        let cx = pill.cx();
        let mut y = pill.y + 12.0;

        let launch_r = RectF::new(cx - 16.0, y, 32.0, 32.0);
        if self.context_menu.is_none()
            && self
                .hover_pos
                .is_some_and(|(hx, hy)| launch_r.contains(hx, hy))
        {
            p.fill_rounded_rect(launch_r, 9.0, theme.card_hover);
        }
        icons::draw_icon(p, Icon::AppsGrid, launch_r.inset(5.0), theme.accent);
        self.hits
            .push(HitRegion::new(launch_r, Action::DockLauncher));
        y += 38.0;

        let search_r = RectF::new(cx - 16.0, y, 32.0, 32.0);
        if self.context_menu.is_none()
            && self
                .hover_pos
                .is_some_and(|(hx, hy)| search_r.contains(hx, hy))
        {
            p.fill_rounded_rect(search_r, 9.0, theme.card_hover);
        }
        icons::draw_icon(p, Icon::Search, search_r.inset(5.0), theme.text);
        self.hits.push(HitRegion::new(search_r, Action::DockSearch));
        y += 40.0;

        let show_bat = cfg.show_battery && self.battery.is_some();
        let has_tray = cfg.show_clock || show_bat || cfg.show_mic;
        let mut tray_h = 0.0;
        if has_tray {
            tray_h += 38.0;
            if cfg.show_mic {
                tray_h += 28.0;
            }
            if show_bat {
                tray_h += 30.0;
            }
            if cfg.show_clock {
                tray_h += 40.0;
            }
        }

        let base_slot = cfg.icon_size + 8.0;
        let avail_apps = (pill.bottom() - 10.0 - y - tray_h).max(40.0);
        let slot_h = if self.items.is_empty() {
            base_slot
        } else {
            base_slot.min((avail_apps / self.items.len() as f32).max(32.0))
        };

        self.last_centers.clear();
        for i in 0..self.items.len() {
            self.last_centers.push(y + i as f32 * slot_h + slot_h * 0.5);
        }

        let mut hovered_tip: Option<(f32, &str)> = None;

        for (i, item) in self.items.iter().enumerate() {
            let zoom = self.lens.scales.get(i).copied().unwrap_or(1.0);
            let s = (cfg.icon_size * 0.80 * zoom)
                .min(pill.w - 6.0)
                .min(slot_h * 1.10);
            let cy_i = y + i as f32 * slot_h + slot_h * 0.5;
            let nudge = (zoom - 1.0) * 6.0 * if is_left { 1.0 } else { -1.0 };
            let box_r = RectF::new(cx + nudge - s * 0.5, cy_i - s * 0.5, s, s);

            draw_dock_item_graphic(p, box_r, s, item, theme);

            if item.running || item.active {
                let dot_h = if item.active { 16.0 } else { 7.0 };
                let dot_col = if item.active {
                    theme.accent
                } else {
                    theme.subtext
                };
                let dot_x = if is_left {
                    pill.x + 2.5
                } else {
                    pill.right() - 5.5
                };
                p.fill_rounded_rect(
                    RectF::new(dot_x, cy_i - dot_h * 0.5, 3.0, dot_h),
                    1.5,
                    dot_col,
                );
            }

            if self.context_menu.is_none()
                && let Some((_, hy)) = self.hover_pos
                && (hy - cy_i).abs() < slot_h * 0.55
            {
                hovered_tip = Some((box_r.bottom() + 2.0, item.name.as_str()));
            }

            self.hits
                .push(HitRegion::new(box_r, Action::DockLaunchApp(i)));
        }

        if let Some((tip_y, label)) = hovered_tip {
            let max_w = (pill.w - 4.0).max(46.0);
            let tw = (label.chars().count() as f32 * 6.5 + 12.0).clamp(44.0, max_w);
            let ty = tip_y.clamp(pill.y + 2.0, pill.bottom() - 21.0);
            let tx = (cx - tw * 0.5).clamp(pill.x + 2.0, pill.right() - tw - 2.0);
            let tip_r = RectF::new(tx, ty, tw, 19.0);
            p.fill_rounded_rect(tip_r, 6.0, Rgba(16, 18, 26, 235));
            p.stroke_rounded_rect(tip_r, 6.0, 1.0, theme.border);
            p.draw_text(
                tip_r,
                label,
                9.5,
                FontWeight::SemiBold,
                Rgba::WHITE,
                TextAlign::Center,
            );
        }

        y += self.items.len() as f32 * slot_h + 6.0;

        if has_tray {
            p.draw_line(pill.x + 12.0, y, pill.right() - 12.0, y, 1.0, theme.border);
            y += 8.0;

            let chev_r = RectF::new(cx - 12.0, y, 24.0, 22.0);
            icons::draw_icon(
                p,
                Icon::ChevronUp,
                RectF::new(cx - 8.0, y + 3.0, 16.0, 16.0),
                theme.text,
            );
            self.hits
                .push(HitRegion::new(chev_r, Action::DockOpenControls));
            y += 26.0;

            if cfg.show_mic {
                let mic_r = RectF::new(cx - 12.0, y, 24.0, 22.0);
                icons::draw_icon(
                    p,
                    if self.mic_muted {
                        Icon::MicOff
                    } else {
                        Icon::Mic
                    },
                    RectF::new(cx - 8.0, y + 3.0, 16.0, 16.0),
                    if self.mic_muted {
                        theme.danger
                    } else {
                        theme.text
                    },
                );
                self.hits.push(HitRegion::new(mic_r, Action::DockToggleMic));
                y += 28.0;
            }

            if show_bat && let Some(bat) = self.battery {
                let bat_r = RectF::new(pill.x + 4.0, y, pill.w - 8.0, 24.0);
                icons::draw_icon(
                    p,
                    Icon::Battery,
                    RectF::new(pill.x + 7.0, y + 4.0, 15.0, 16.0),
                    if bat.percent <= 20 && !bat.charging {
                        theme.danger
                    } else {
                        theme.text
                    },
                );
                p.draw_text(
                    RectF::new(pill.x + 23.0, y + 3.0, pill.w - 26.0, 18.0),
                    &format!("{}%", bat.percent),
                    10.0,
                    FontWeight::SemiBold,
                    theme.text,
                    TextAlign::Left,
                );
                self.hits
                    .push(HitRegion::new(bat_r, Action::DockOpenControls));
                y += 28.0;
            }

            if cfg.show_clock {
                let now = Local::now();
                let time_s = demo_clock
                    .map(|(t, _)| t.to_string())
                    .unwrap_or_else(|| now.format("%H:%M").to_string());
                let date_s = demo_clock
                    .map(|(_, d)| d.to_string())
                    .unwrap_or_else(|| now.format("%d.%m").to_string());
                let clk_r = RectF::new(pill.x + 3.0, y, pill.w - 6.0, 34.0);
                p.draw_text(
                    RectF::new(clk_r.x, clk_r.y, clk_r.w, 18.0),
                    &time_s,
                    11.5,
                    FontWeight::Bold,
                    theme.text,
                    TextAlign::Center,
                );
                p.draw_text(
                    RectF::new(clk_r.x, clk_r.y + 18.0, clk_r.w, 15.0),
                    &date_s,
                    9.5,
                    FontWeight::Regular,
                    theme.subtext,
                    TextAlign::Center,
                );
                self.hits.push(HitRegion::new(clk_r, Action::DockClock));
            }
        }

        if let Some(menu_r) = self.draw_context_menu(p, surface_rect, pill, cfg, theme) {
            pill.union(menu_r)
        } else {
            pill
        }
    }

    fn draw_context_menu(
        &mut self,
        p: &mut Painter,
        surface_rect: RectF,
        pill: RectF,
        cfg: &DockCfg,
        theme: &ThemeColors,
    ) -> Option<RectF> {
        let menu = self.context_menu.as_mut()?;
        if menu.items.is_empty() {
            return None;
        }
        let mw = CTX_MENU_W;
        let mh = menu.items.len() as f32 * CTX_ROW_H + CTX_PAD * 2.0;

        let (mx, my) = match cfg.edge {
            DockEdge::Bottom => {
                let x_max = (surface_rect.right() - mw - 6.0).max(surface_rect.x + 6.0);
                let mx = (menu.anchor_axis - mw * 0.5).clamp(surface_rect.x + 6.0, x_max);
                let my = (pill.y - mh - CTX_GAP).max(surface_rect.y + 4.0);
                (mx, my)
            }
            DockEdge::Top => {
                let x_max = (surface_rect.right() - mw - 6.0).max(surface_rect.x + 6.0);
                let mx = (menu.anchor_axis - mw * 0.5).clamp(surface_rect.x + 6.0, x_max);
                let y_max = (surface_rect.bottom() - mh - 4.0).max(surface_rect.y + 4.0);
                let my = (pill.bottom() + CTX_GAP).min(y_max);
                (mx, my)
            }
            DockEdge::Left => {
                let x_max = (surface_rect.right() - mw - 4.0).max(surface_rect.x + 4.0);
                let mx = (pill.right() + CTX_GAP).min(x_max);
                let y_max = (surface_rect.bottom() - mh - 6.0).max(surface_rect.y + 6.0);
                let my = (menu.anchor_axis - mh * 0.5).clamp(surface_rect.y + 6.0, y_max);
                (mx, my)
            }
            DockEdge::Right => {
                let mx = (pill.x - mw - CTX_GAP).max(surface_rect.x + 4.0);
                let y_max = (surface_rect.bottom() - mh - 6.0).max(surface_rect.y + 6.0);
                let my = (menu.anchor_axis - mh * 0.5).clamp(surface_rect.y + 6.0, y_max);
                (mx, my)
            }
        };

        let menu_rect = RectF::new(mx, my, mw, mh);
        menu.menu_rect = menu_rect;

        // Soft drop shadow + dark translucent menu container
        p.fill_rounded_rect(
            RectF::new(menu_rect.x, menu_rect.y + 3.0, menu_rect.w, menu_rect.h),
            12.0,
            Rgba(0, 0, 0, 96),
        );
        p.fill_rounded_rect(menu_rect, 12.0, Rgba(18, 21, 30, 244));
        p.stroke_rounded_rect(menu_rect, 12.0, 1.0, theme.border);

        for (i, (label, action, danger)) in menu.items.iter().enumerate() {
            let row_r = RectF::new(
                menu_rect.x + 4.0,
                menu_rect.y + CTX_PAD + i as f32 * CTX_ROW_H,
                menu_rect.w - 8.0,
                CTX_ROW_H,
            );
            let hovered = self
                .hover_pos
                .is_some_and(|(hx, hy)| row_r.contains(hx, hy));
            if hovered {
                let hover_bg = if *danger {
                    theme.danger.scale_alpha(0.22)
                } else {
                    theme.card_hover
                };
                p.fill_rounded_rect(row_r, 7.0, hover_bg);
            }
            let text_col = if *danger { theme.danger } else { theme.text };
            p.draw_text(
                RectF::new(row_r.x + 10.0, row_r.y, row_r.w - 18.0, row_r.h),
                label,
                11.5,
                FontWeight::Medium,
                text_col,
                TextAlign::Left,
            );
            self.menu_hits.push(HitRegion::new(row_r, action.clone()));
        }

        Some(menu_rect)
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

fn draw_dock_item_graphic(
    p: &mut Painter,
    box_r: RectF,
    s: f32,
    item: &DockAppItem,
    theme: &ThemeColors,
) {
    if item.active {
        p.fill_rounded_rect(box_r.inset(-4.0), 12.0, theme.card_hover);
    }
    if let Some((rgba, iw, ih)) = &item.icon_rgba {
        p.fill_rounded_rect(box_r, s * 0.24, theme.card_bg);
        p.draw_image_rounded(box_r, s * 0.22, rgba, *iw, *ih);
    } else {
        p.fill_rounded_rect(box_r, s * 0.25, item.color);
        if item.icon == Icon::AppsGrid {
            let initial = item
                .name
                .chars()
                .find(|c| c.is_alphanumeric())
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_else(|| "?".to_string());
            p.draw_text(
                box_r,
                &initial,
                (s * 0.48).max(12.0),
                FontWeight::Bold,
                Rgba::WHITE,
                TextAlign::Center,
            );
        } else {
            icons::draw_icon(p, item.icon, box_r.inset(s * 0.22), Rgba::WHITE);
        }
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

pub fn pin_matches_desktop_app(pin: &str, app: &DesktopApp) -> bool {
    let low = pin.to_ascii_lowercase();
    let builtin = pin_aliases(&low);
    if !builtin.is_empty() {
        return builtin.iter().any(|a| alias_matches_desktop_app(app, a));
    }
    if alias_matches_desktop_app(app, &low) {
        return true;
    }
    if let Some((head, tail)) = low.split_once('_') {
        if tail.len() >= 2 && tail != low && alias_matches_desktop_app(app, tail) {
            return true;
        }
        if head.len() >= 2 && head != low && head != tail && alias_matches_desktop_app(app, head) {
            return true;
        }
    }
    false
}

pub fn resolve_pin_indices(pins: &[String], apps: &[DesktopApp]) -> Vec<Option<usize>> {
    let mut used = Vec::new();
    let mut out = Vec::with_capacity(pins.len());
    for pin in pins {
        let low = pin.to_ascii_lowercase();
        let builtin = pin_aliases(&low);
        let mut alias_buf: Vec<&str> = Vec::with_capacity(4);
        let aliases: &[&str] = if !builtin.is_empty() {
            builtin
        } else {
            alias_buf.push(low.as_str());
            if let Some((head, tail)) = low.split_once('_') {
                if tail.len() >= 2 && tail != low {
                    alias_buf.push(tail);
                }
                if head.len() >= 2 && head != low && head != tail {
                    alias_buf.push(head);
                }
            }
            &alias_buf
        };
        let matched = match_desktop_app(apps, aliases, &used).map(|(idx, _)| idx);
        if let Some(idx) = matched {
            used.push(idx);
        }
        out.push(matched);
    }
    out
}

fn match_desktop_app<'a>(
    apps: &'a [DesktopApp],
    aliases: &[&str],
    used_indices: &[usize],
) -> Option<(usize, &'a DesktopApp)> {
    for alias in aliases {
        // Pass 1: exact ID, reverse-DNS leaf, or StartupWMClass match
        if let Some(found) = apps.iter().enumerate().find(|(idx, a)| {
            !used_indices.contains(idx)
                && (a.id == *alias
                    || a.id.rsplit('.').next() == Some(*alias)
                    || (!a.startup_wm_class.is_empty()
                        && a.startup_wm_class.eq_ignore_ascii_case(alias)))
        }) {
            return Some(found);
        }
        // Pass 2: segment or whole-word name match (avoids e.g. "code" matching "codeberg")
        let suffix = format!(".{alias}");
        if let Some(found) = apps.iter().enumerate().find(|(idx, a)| {
            if used_indices.contains(idx) {
                return false;
            }
            let exec_bin = std::path::Path::new(a.exec.split_whitespace().next().unwrap_or(""))
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("");
            a.id.ends_with(&suffix)
                || a.id.split(['.', '-', '_']).any(|seg| seg == *alias)
                || (!a.startup_wm_class.is_empty()
                    && a.startup_wm_class
                        .to_ascii_lowercase()
                        .split(['.', '-', '_', ' '])
                        .any(|seg| seg == *alias))
                || exec_bin.eq_ignore_ascii_case(alias)
                || a.name.eq_ignore_ascii_case(alias)
                || a.name
                    .to_ascii_lowercase()
                    .split_whitespace()
                    .any(|w| w == *alias)
        }) {
            return Some(found);
        }
    }
    None
}

fn alias_matches_desktop_app(app: &DesktopApp, alias: &str) -> bool {
    let exec_bin = std::path::Path::new(app.exec.split_whitespace().next().unwrap_or(""))
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    let suffix = format!(".{alias}");
    app.id == alias
        || app.id.rsplit('.').next() == Some(alias)
        || app.id.ends_with(&suffix)
        || app.id.split(['.', '-', '_']).any(|seg| seg == alias)
        || (!app.startup_wm_class.is_empty()
            && (app.startup_wm_class.eq_ignore_ascii_case(alias)
                || app
                    .startup_wm_class
                    .to_ascii_lowercase()
                    .split(['.', '-', '_', ' '])
                    .any(|seg| seg == alias)))
        || exec_bin.eq_ignore_ascii_case(alias)
        || app.name.eq_ignore_ascii_case(alias)
        || app
            .name
            .to_ascii_lowercase()
            .split_whitespace()
            .any(|w| w == alias)
}

fn desktop_app_matches_class(app: &DesktopApp, wm_class: &str, aliases: &[&str]) -> bool {
    let c = wm_class.to_ascii_lowercase();
    if !app.startup_wm_class.is_empty() {
        let swm = app.startup_wm_class.to_ascii_lowercase();
        if c == swm || c.split(['.', '-', '_', ' ']).any(|seg| seg == swm) {
            return true;
        }
    }
    if c == app.id {
        return true;
    }
    if let Some(leaf) = app.id.rsplit('.').next()
        && leaf.len() >= 3
        && !matches!(leaf, "app" | "client" | "desktop" | "gui")
        && class_matches_aliases(wm_class, &[leaf])
    {
        return true;
    }
    if let Some(exec_bin) = std::path::Path::new(app.exec.split_whitespace().next().unwrap_or(""))
        .file_name()
        .and_then(|s| s.to_str())
    {
        let bin = exec_bin.to_ascii_lowercase();
        if bin.len() >= 3
            && !matches!(bin.as_str(), "env" | "sh" | "bash" | "flatpak" | "snap")
            && class_matches_aliases(wm_class, &[bin.as_str()])
        {
            return true;
        }
    }
    aliases
        .iter()
        .filter(|alias| alias_matches_desktop_app(app, alias))
        .any(|alias| class_matches_aliases(wm_class, &[*alias]))
}

fn class_matches_aliases(wm_class: &str, aliases: &[&str]) -> bool {
    let c = wm_class.to_ascii_lowercase();
    aliases.iter().any(|a| {
        c == *a
            || c.split(['.', '-', '_', ' ']).any(|seg| seg == *a)
            || (a.len() >= 5 && c.contains(a))
    })
}

pub(crate) fn app_badge_color(idx: usize, id: &str) -> Rgba {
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
        Rgba(236, 72, 153, 255),
        Rgba(249, 115, 22, 255),
        Rgba(59, 130, 246, 255),
        Rgba(139, 92, 246, 255),
        Rgba(16, 185, 129, 255),
        Rgba(239, 68, 68, 255),
    ];
    let hash = id.bytes().fold(idx as u64 ^ 0xcbf2_9ce4, |h, b| {
        h.wrapping_mul(0x0100_0000_01b3) ^ u64::from(b)
    });
    palette[(hash as usize) % palette.len()]
}

pub(crate) fn app_badge_icon(id: &str) -> Icon {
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
            startup_wm_class: String::new(),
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

    #[test]
    fn startup_wm_class_matches_desktop_app_and_running_window() {
        let code_snap = DesktopApp {
            id: "code_code".into(),
            name: "Visual Studio Code".into(),
            generic_name: "Text Editor".into(),
            comment: String::new(),
            exec: "code".into(),
            icon_name: "vscode".into(),
            icon_path: None,
            startup_wm_class: "Code".into(),
            terminal: false,
        };
        let mut dock = GlassDock::new();
        let cfg = DockCfg {
            pins: vec!["code".into()],
            ..Default::default()
        };
        dock.sync_pins_and_running(&cfg, &[code_snap], &["Code".into()], Some("Code"));

        assert_eq!(dock.items.len(), 1);
        assert_eq!(dock.items[0].id, "code_code");
        assert!(dock.items[0].running);
        assert!(dock.items[0].active);
    }

    #[test]
    fn active_window_tracking_is_exclusive_and_clears_when_minimized() {
        let firefox = DesktopApp {
            id: "firefox".into(),
            name: "Firefox".into(),
            generic_name: "Web Browser".into(),
            comment: String::new(),
            exec: "/usr/bin/firefox".into(),
            icon_name: "firefox".into(),
            icon_path: None,
            startup_wm_class: "firefox".into(),
            terminal: false,
        };
        let chrome = DesktopApp {
            id: "google-chrome".into(),
            name: "Google Chrome".into(),
            generic_name: "Web Browser".into(),
            comment: String::new(),
            exec: "/usr/bin/google-chrome-stable".into(),
            icon_name: "google-chrome".into(),
            icon_path: None,
            startup_wm_class: "Google-chrome".into(),
            terminal: false,
        };
        let apps = [firefox, chrome];
        let cfg = DockCfg::default();
        let mut dock = GlassDock::new();

        // Both Firefox (pinned) and Chrome (unpinned) running; Chrome is active.
        dock.sync_pins_and_running(
            &cfg,
            &apps,
            &["firefox".into(), "Google-chrome".into()],
            Some("Google-chrome"),
        );
        let active_items: Vec<&DockAppItem> = dock.items.iter().filter(|i| i.active).collect();
        assert_eq!(active_items.len(), 1);
        assert_eq!(active_items[0].wm_class.as_deref(), Some("Google-chrome"));
        let ff = dock.items.iter().find(|i| i.id == "firefox").unwrap();
        assert!(ff.running);
        assert!(!ff.active);
        assert_eq!(ff.wm_class.as_deref(), Some("firefox"));

        // When Chrome is minimized (no active window), it stays running with active=false
        dock.sync_pins_and_running(
            &cfg,
            &apps,
            &["firefox".into(), "Google-chrome".into()],
            None,
        );
        assert!(dock.items.iter().all(|i| !i.active));
        let gc = dock
            .items
            .iter()
            .find(|i| i.wm_class.as_deref() == Some("Google-chrome"))
            .unwrap();
        assert!(gc.running);
        assert!(!gc.active);
    }

    #[test]
    fn vertical_left_and_right_dock_geometry() {
        let mut dock = GlassDock::new();
        dock.set_demo_items();

        let mut cfg = DockCfg {
            edge: DockEdge::Right,
            ..Default::default()
        };
        assert!(GlassDock::is_vertical(&cfg));

        let w = dock.surface_width_dip(&cfg);
        let h = dock.surface_height_dip(&cfg);
        assert!((74.0..100.0).contains(&w), "unexpected vertical width: {w}");
        assert!(h > 250.0, "unexpected vertical height: {h}");

        let theme = ThemeColors::preset("midnight");
        let mut painter = Painter::new(w.ceil() as u32, h.ceil() as u32, 1.0);
        let pill_r = dock.draw(&mut painter, RectF::new(0.0, 0.0, w, h), &cfg, &theme, None);
        assert!(dock.last_vertical);
        assert!(pill_r.right() > w - 10.0);
        assert!(!dock.hits.is_empty());

        cfg.edge = DockEdge::Left;
        let pill_l = dock.draw(&mut painter, RectF::new(0.0, 0.0, w, h), &cfg, &theme, None);
        assert!(pill_l.x < 10.0);
    }

    #[test]
    fn snap_style_pin_matches_desktop_app() {
        let firefox = DesktopApp {
            id: "firefox_firefox".into(),
            name: "Firefox".into(),
            generic_name: "Web Browser".into(),
            comment: String::new(),
            exec: "/snap/bin/firefox %u".into(),
            icon_name: "firefox".into(),
            icon_path: None,
            startup_wm_class: "firefox".into(),
            terminal: false,
        };
        assert!(pin_matches_desktop_app("firefox_firefox", &firefox));

        let firefox_deb = DesktopApp {
            id: "firefox".into(),
            ..firefox.clone()
        };
        assert!(pin_matches_desktop_app("firefox_firefox", &firefox_deb));

        let mut dock = GlassDock::new();
        let cfg = DockCfg {
            pins: vec!["firefox_firefox".into()],
            pins_customized: true,
            ..Default::default()
        };
        dock.sync_pins_and_running(&cfg, &[firefox], &["firefox".into()], Some("firefox"));
        assert_eq!(dock.items.len(), 1);
        assert!(dock.items[0].pinned);
        assert!(dock.items[0].running);
        assert!(dock.items[0].active);
        assert_eq!(dock.items[0].pin_key.as_deref(), Some("firefox_firefox"));
    }

    #[test]
    fn dock_context_menu_positions_cleanly_on_all_four_edges_without_stretching_pill() {
        let theme = ThemeColors::preset("midnight");
        for edge in [
            DockEdge::Bottom,
            DockEdge::Top,
            DockEdge::Left,
            DockEdge::Right,
        ] {
            let mut dock = GlassDock::new();
            dock.set_demo_items();
            let cfg = DockCfg {
                edge,
                ..Default::default()
            };
            let w0 = dock.surface_width_dip(&cfg);
            let h0 = dock.surface_height_dip(&cfg);
            let mut p0 = Painter::new(w0.ceil() as u32, h0.ceil() as u32, 1.0);
            let pill0 = dock.draw(&mut p0, RectF::new(0.0, 0.0, w0, h0), &cfg, &theme, None);

            let first_icon = dock
                .hits
                .iter()
                .find(|h| matches!(h.action, Action::DockLaunchApp(0)))
                .expect("first dock icon hit")
                .rect;
            dock.open_context_menu(first_icon.cx(), first_icon.cy(), &cfg, Lang::Tr);

            let w1 = dock.surface_width_dip(&cfg);
            let h1 = dock.surface_height_dip(&cfg);
            let mut p1 = Painter::new(w1.ceil() as u32, h1.ceil() as u32, 1.0);
            let _union = dock.draw(&mut p1, RectF::new(0.0, 0.0, w1, h1), &cfg, &theme, None);

            let menu = dock.context_menu.as_ref().expect("context menu open");
            assert!(menu.menu_rect.x >= 0.0 && menu.menu_rect.right() <= w1);
            assert!(menu.menu_rect.y >= 0.0 && menu.menu_rect.bottom() <= h1);
            assert!(!dock.menu_hits.is_empty());

            match edge {
                DockEdge::Bottom => assert!(menu.menu_rect.bottom() <= h1 - pill0.h - 4.0),
                DockEdge::Top => assert!(menu.menu_rect.y >= pill0.bottom()),
                DockEdge::Left => assert!(menu.menu_rect.x >= pill0.right()),
                DockEdge::Right => assert!(menu.menu_rect.right() <= w1 - pill0.w - 4.0),
            }
        }
    }

    #[test]
    fn dock_context_menu_items_reflect_pinned_running_and_active_state() {
        let mut dock = GlassDock::new();
        let cfg = DockCfg {
            pins: vec!["firefox".into(), "terminal".into()],
            pins_customized: true,
            ..Default::default()
        };
        let apps = vec![
            DesktopApp {
                id: "firefox".into(),
                name: "Firefox".into(),
                generic_name: String::new(),
                comment: String::new(),
                exec: "firefox".into(),
                icon_name: "firefox".into(),
                icon_path: None,
                startup_wm_class: "firefox".into(),
                terminal: false,
            },
            DesktopApp {
                id: "org.gnome.terminal".into(),
                name: "Terminal".into(),
                generic_name: String::new(),
                comment: String::new(),
                exec: "gnome-terminal".into(),
                icon_name: "utilities-terminal".into(),
                icon_path: None,
                startup_wm_class: "gnome-terminal".into(),
                terminal: true,
            },
        ];
        dock.sync_pins_and_running(
            &cfg,
            &apps,
            &["firefox".into(), "vlc".into()],
            Some("firefox"),
        );

        let theme = ThemeColors::preset("midnight");
        let w = dock.surface_width_dip(&cfg);
        let h = dock.surface_height_dip(&cfg);
        let mut p = Painter::new(w.ceil() as u32, h.ceil() as u32, 1.0);
        let _ = dock.draw(&mut p, RectF::new(0.0, 0.0, w, h), &cfg, &theme, None);

        // Index 0: pinned + running + active Firefox -> Minimize, New Window, Unpin, Move Right, Close
        let r0 = dock
            .hits
            .iter()
            .find(|h| matches!(h.action, Action::DockLaunchApp(0)))
            .unwrap()
            .rect;
        dock.open_context_menu(r0.cx(), r0.cy(), &cfg, Lang::En);
        let actions0: Vec<Action> = dock
            .context_menu
            .as_ref()
            .unwrap()
            .items
            .iter()
            .map(|(_, a, _)| a.clone())
            .collect();
        assert!(actions0.contains(&Action::DockCtxMinimize(0)));
        assert!(actions0.contains(&Action::DockCtxNewWindow(0)));
        assert!(actions0.contains(&Action::DockCtxUnpin(0)));
        assert!(actions0.contains(&Action::DockCtxMoveNext(0)));
        assert!(actions0.contains(&Action::DockCtxCloseWindow(0)));

        // Index 2: unpinned running VLC -> Pin + Close
        let r2 = dock
            .hits
            .iter()
            .find(|h| matches!(h.action, Action::DockLaunchApp(2)))
            .unwrap()
            .rect;
        dock.open_context_menu(r2.cx(), r2.cy(), &cfg, Lang::En);
        let actions2: Vec<Action> = dock
            .context_menu
            .as_ref()
            .unwrap()
            .items
            .iter()
            .map(|(_, a, _)| a.clone())
            .collect();
        assert!(actions2.contains(&Action::DockCtxPin(2)));
        assert!(actions2.contains(&Action::DockCtxCloseWindow(2)));

        // Background click -> Add App, Import from system panel, Settings, Floating, Turn off Dock
        dock.open_context_menu(2.0, 2.0, &cfg, Lang::En);
        let bg_actions: Vec<Action> = dock
            .context_menu
            .as_ref()
            .unwrap()
            .items
            .iter()
            .map(|(_, a, _)| a.clone())
            .collect();
        assert!(bg_actions.contains(&Action::DockLauncher));
        assert!(bg_actions.contains(&Action::DockCtxImportSystemPins));
        assert!(bg_actions.contains(&Action::DockCtxOpenSettings));
        assert!(bg_actions.contains(&Action::SettingsToggleDock));
    }

    #[test]
    fn resolve_pin_indices_assigns_unique_app_without_colliding_siblings() {
        let app = |id: &str, name: &str, exec: &str| DesktopApp {
            id: id.into(),
            name: name.into(),
            generic_name: String::new(),
            comment: String::new(),
            exec: exec.into(),
            icon_name: id.into(),
            icon_path: None,
            startup_wm_class: String::new(),
            terminal: false,
        };
        let apps = vec![
            app("org.codeberg.dnkl.foot", "Foot", "foot"),
            app("org.codeberg.dnkl.footclient", "Foot Client", "footclient"),
            app(
                "org.codeberg.dnkl.foot-server",
                "Foot Server",
                "foot --server",
            ),
        ];
        let resolved = resolve_pin_indices(&["foot".into()], &apps);
        assert_eq!(resolved, vec![Some(0)]);
    }
}
