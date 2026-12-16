//! Scroll state and translucent scrollbar helpers.

use crate::config::Rgba;
use crate::geometry::RectF;
use crate::ui::painter::Painter;

#[derive(Clone, Copy, Debug, Default)]
pub struct ScrollState {
    pub offset: f32,
    pub content_h: f32,
    pub viewport_h: f32,
}

impl ScrollState {
    pub fn set_bounds(&mut self, content_h: f32, viewport_h: f32) {
        self.content_h = content_h.max(0.0);
        self.viewport_h = viewport_h.max(0.0);
        self.clamp();
    }

    pub fn scroll_by(&mut self, delta: f32) -> bool {
        let prev = self.offset;
        self.offset += delta;
        self.clamp();
        (self.offset - prev).abs() > 0.05
    }

    pub fn clamp(&mut self) {
        let max_off = (self.content_h - self.viewport_h).max(0.0);
        self.offset = self.offset.clamp(0.0, max_off);
    }

    pub fn draw_bar(&self, p: &mut Painter, area: RectF, color: Rgba) {
        if self.content_h <= self.viewport_h + 1.0 || self.viewport_h <= 4.0 {
            return;
        }
        let max_off = self.content_h - self.viewport_h;
        let ratio = (self.viewport_h / self.content_h).clamp(0.12, 1.0);
        let thumb_h = (area.h * ratio).max(18.0);
        let frac = if max_off > 0.0 {
            self.offset / max_off
        } else {
            0.0
        };
        let thumb_y = area.y + (area.h - thumb_h) * frac;
        let track = RectF::new(area.right() - 4.5, area.y + 2.0, 2.5, area.h - 4.0);
        let thumb = RectF::new(track.x, thumb_y, track.w, thumb_h);
        p.fill_rounded_rect(track, 1.25, color.scale_alpha(0.15));
        p.fill_rounded_rect(thumb, 1.25, color.scale_alpha(0.55));
    }
}
