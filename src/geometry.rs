//! Pure island and dock geometry calculations in DIPs and physical pixels.

use std::f32::consts::FRAC_PI_2;

use crate::config::{DockCfg, DockEdge, IslandCfg, Shape};

/// Integer rectangle in physical screen pixels. Right/bottom are exclusive.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct RectI {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl RectI {
    pub fn width(self) -> i32 {
        self.right - self.left
    }

    pub fn height(self) -> i32 {
        self.bottom - self.top
    }

    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }

    pub fn union(self, other: RectI) -> RectI {
        RectI {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }
}

/// Float rectangle in DIPs relative to the surface/window.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectF {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }

    pub fn inset(self, d: f32) -> Self {
        Self {
            x: self.x + d,
            y: self.y + d,
            w: (self.w - 2.0 * d).max(0.0),
            h: (self.h - 2.0 * d).max(0.0),
        }
    }

    pub fn inset_xy(self, dx: f32, dy: f32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            w: (self.w - 2.0 * dx).max(0.0),
            h: (self.h - 2.0 * dy).max(0.0),
        }
    }

    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn cx(self) -> f32 {
        self.x + self.w * 0.5
    }

    pub fn cy(self) -> f32 {
        self.y + self.h * 0.5
    }

    pub fn union(self, other: RectF) -> RectF {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        let right = self.right().max(other.right());
        let bottom = self.bottom().max(other.bottom());
        RectF {
            x,
            y,
            w: (right - x).max(0.0),
            h: (bottom - y).max(0.0),
        }
    }
}

/// Screen edge from which a hanging notch or dock originates.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Edge {
    Top,
    Bottom,
    Left,
    Right,
}

/// Visual size state of the Dynamic Island.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SizeClass {
    Slim,
    Idle,
    Collapsed,
    Music,
    Level,
    Popup,
    Expanded,
}

impl SizeClass {
    pub const ALL: [SizeClass; 7] = [
        SizeClass::Slim,
        SizeClass::Idle,
        SizeClass::Collapsed,
        SizeClass::Music,
        SizeClass::Level,
        SizeClass::Popup,
        SizeClass::Expanded,
    ];

    pub fn is_popup(self) -> bool {
        matches!(self, SizeClass::Level | SizeClass::Popup)
    }
}

pub const LEVEL_SIZE: (f32, f32) = (234.0, 40.0);
pub const POPUP_SIZE: (f32, f32) = (388.0, 62.0);
pub const IDLE_WIDTH: f32 = 184.0;
pub const IDLE_HEIGHT: f32 = 30.0;
pub const MUSIC_TITLE_W: f32 = 156.0;
pub const OPEN_WIDTH_MIN: f32 = 520.0;
pub const SLIM_H_MIN: f32 = 2.0;
pub const SLIM_H_MAX: f32 = 12.0;
pub const SHOULDER_DIP: f32 = 12.0;
const RESERVE_GAP_DIP: f32 = 4.0;

pub fn shoulder_dip(cfg: &IslandCfg, size: SizeClass) -> f32 {
    match (cfg.shape, size) {
        (Shape::Hanging, SizeClass::Slim) | (Shape::Floating, _) => 0.0,
        (Shape::Hanging, _) => SHOULDER_DIP,
    }
}

pub fn island_size_dip(cfg: &IslandCfg, size: SizeClass) -> (f32, f32) {
    match size {
        SizeClass::Slim => (cfg.slim_w, cfg.slim_h.clamp(SLIM_H_MIN, SLIM_H_MAX)),
        SizeClass::Idle => (
            (IDLE_WIDTH + 2.0 * shoulder_dip(cfg, size)).min(cfg.collapsed_w),
            IDLE_HEIGHT.min(cfg.collapsed_h),
        ),
        SizeClass::Collapsed => (cfg.collapsed_w, cfg.collapsed_h),
        SizeClass::Music => (
            (cfg.collapsed_w + MUSIC_TITLE_W).min(cfg.expanded_w.max(OPEN_WIDTH_MIN)),
            cfg.collapsed_h,
        ),
        SizeClass::Level | SizeClass::Popup => {
            let (w, h) = if size == SizeClass::Level {
                LEVEL_SIZE
            } else {
                POPUP_SIZE
            };
            (
                (w + 2.0 * shoulder_dip(cfg, size)).min(cfg.expanded_w.max(OPEN_WIDTH_MIN)),
                h,
            )
        }
        SizeClass::Expanded => (
            cfg.expanded_w.max(OPEN_WIDTH_MIN),
            cfg.expanded_h.max(240.0),
        ),
    }
}

pub fn island_rect(monitor: RectI, scale: f32, cfg: &IslandCfg, size: SizeClass) -> RectI {
    let (w_dip, h_dip) = island_size_dip(cfg, size);
    let w = (w_dip * scale).round() as i32;
    let h = (h_dip * scale).round() as i32;
    let top = match (cfg.shape, size) {
        (_, SizeClass::Slim) | (Shape::Hanging, _) => monitor.top,
        (Shape::Floating, _) => monitor.top + (cfg.top_offset * scale).round() as i32,
    };
    let left = monitor.left + (monitor.width() - w) / 2;
    RectI {
        left,
        top,
        right: left + w,
        bottom: top + h,
    }
}

pub fn frame_rect(monitor: RectI, scale: f32, cfg: &IslandCfg) -> RectI {
    SizeClass::ALL
        .iter()
        .map(|s| island_rect(monitor, scale, cfg, *s))
        .reduce(|a, b| a.union(b))
        .unwrap_or_default()
}

pub fn corner_radius(cfg: &IslandCfg, size: SizeClass, scale: f32) -> f32 {
    let (_, h) = island_size_dip(cfg, size);
    let r = match size {
        SizeClass::Slim | SizeClass::Idle | SizeClass::Collapsed | SizeClass::Music => {
            cfg.radius_collapsed
        }
        SizeClass::Level | SizeClass::Popup | SizeClass::Expanded => cfg.radius_expanded,
    };
    r.min(h * 0.5) * scale
}

pub fn below_top_bar(screen: RectI, work: RectI, clear: i32) -> RectI {
    let held = work.top - screen.top;
    if held > 0 && held <= screen.height() / 4 {
        RectI {
            top: work.top + clear,
            ..screen
        }
    } else {
        screen
    }
}

pub fn reserved_strip(monitor: RectI, scale: f32, cfg: &IslandCfg) -> RectI {
    let closed = island_rect(monitor, scale, cfg, SizeClass::Collapsed);
    RectI {
        bottom: closed.bottom + (RESERVE_GAP_DIP * scale).round() as i32,
        ..monitor
    }
}

/// Concave quarter-circle shoulder points (`s` px square) where a hanging notch joins the screen edge.
pub fn shoulder_points(edge: Edge, s: f32, first: bool) -> Vec<(f32, f32)> {
    const ARC_STEPS: usize = 24;
    let mirror = |x: f32| if first { x } else { s - x };
    let mut pts = vec![(mirror(0.0), 0.0), (mirror(s), 0.0), (mirror(s), s)];
    for i in 1..ARC_STEPS {
        let t = -FRAC_PI_2 * i as f32 / ARC_STEPS as f32;
        pts.push((mirror(s * t.cos()), s + s * t.sin()));
    }
    pts.into_iter()
        .map(|(x, y)| match edge {
            Edge::Top => (x, y),
            Edge::Bottom => (x, s - y),
            Edge::Left => (y, x),
            Edge::Right => (s - y, x),
        })
        .collect()
}

/// Computes the dock screen rectangle for `item_count` icons on the given monitor.
pub fn dock_rect(
    monitor: RectI,
    scale: f32,
    cfg: &DockCfg,
    length_dip: f32,
    thickness_dip: f32,
) -> RectI {
    let margin = if cfg.floating {
        (10.0 * scale).round() as i32
    } else {
        0
    };
    let len = (length_dip * scale).round() as i32;
    let thick = (thickness_dip * scale).round() as i32;

    match cfg.edge {
        DockEdge::Bottom => {
            let left = monitor.left + (monitor.width() - len) / 2;
            let bottom = monitor.bottom - margin;
            RectI {
                left,
                top: bottom - thick,
                right: left + len,
                bottom,
            }
        }
        DockEdge::Top => {
            let left = monitor.left + (monitor.width() - len) / 2;
            let top = monitor.top + margin;
            RectI {
                left,
                top,
                right: left + len,
                bottom: top + thick,
            }
        }
        DockEdge::Left => {
            let top = monitor.top + (monitor.height() - len) / 2;
            let left = monitor.left + margin;
            RectI {
                left,
                top,
                right: left + thick,
                bottom: top + len,
            }
        }
        DockEdge::Right => {
            let top = monitor.top + (monitor.height() - len) / 2;
            let right = monitor.right - margin;
            RectI {
                left: right - thick,
                top,
                right,
                bottom: top + len,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_rect_contains_all_island_sizes_across_scales() {
        let monitor = RectI {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        };
        for shape in [Shape::Hanging, Shape::Floating] {
            let cfg = IslandCfg {
                shape,
                ..IslandCfg::default()
            };
            for scale in [1.0, 1.25, 1.5, 2.0] {
                let frame = frame_rect(monitor, scale, &cfg);
                for size in SizeClass::ALL {
                    let r = island_rect(monitor, scale, &cfg, size);
                    assert_eq!(frame.union(r), frame, "{shape:?} {scale} {size:?}");
                }
            }
        }
    }

    #[test]
    fn slim_height_is_clamped_and_expanded_width_has_minimum() {
        let low = IslandCfg {
            slim_h: 0.2,
            expanded_w: 320.0,
            ..IslandCfg::default()
        };
        assert_eq!(island_size_dip(&low, SizeClass::Slim).1, SLIM_H_MIN);
        assert_eq!(island_size_dip(&low, SizeClass::Expanded).0, OPEN_WIDTH_MIN);

        let high = IslandCfg {
            slim_h: 40.0,
            ..IslandCfg::default()
        };
        assert_eq!(island_size_dip(&high, SizeClass::Slim).1, SLIM_H_MAX);
    }

    #[test]
    fn shoulder_points_mirror_symmetrically() {
        let l = shoulder_points(Edge::Top, 12.0, true);
        let r = shoulder_points(Edge::Top, 12.0, false);
        assert_eq!(l.len(), r.len());
        for (a, b) in l.iter().zip(&r) {
            assert!((a.0 - (12.0 - b.0)).abs() < 1e-4);
            assert!((a.1 - b.1).abs() < 1e-4);
        }
    }

    #[test]
    fn below_top_bar_respects_bar_height_limit() {
        let screen = RectI {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let work = RectI { top: 48, ..screen };
        assert_eq!(below_top_bar(screen, work, 5), RectI { top: 53, ..screen });
        assert_eq!(
            below_top_bar(screen, RectI { top: 600, ..screen }, 5),
            screen
        );
    }

    #[test]
    fn corner_radius_never_exceeds_half_height() {
        let cfg = IslandCfg {
            radius_collapsed: 80.0,
            ..IslandCfg::default()
        };
        assert_eq!(corner_radius(&cfg, SizeClass::Collapsed, 1.0), 17.0);
        assert_eq!(corner_radius(&cfg, SizeClass::Collapsed, 2.0), 34.0);
    }
}
