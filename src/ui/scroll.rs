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
        self.content_h = if content_h.is_finite() {
            content_h.max(0.0)
        } else {
            0.0
        };
        self.viewport_h = if viewport_h.is_finite() {
            viewport_h.max(0.0)
        } else {
            0.0
        };
        self.clamp();
    }

    pub fn max_offset(&self) -> f32 {
        (self.content_h - self.viewport_h).max(0.0)
    }

    pub fn reset(&mut self) {
        self.offset = 0.0;
    }

    pub fn scroll_by(&mut self, delta: f32) -> bool {
        if !delta.is_finite() {
            return false;
        }
        let prev = self.offset;
        self.offset += delta;
        self.clamp();
        (self.offset - prev).abs() > 0.05
    }

    pub fn clamp(&mut self) {
        let max_off = self.max_offset();
        if !self.offset.is_finite() {
            self.offset = 0.0;
        }
        self.offset = self.offset.clamp(0.0, max_off);
    }

    /// Computes `(first_visible_index, visible_count)` for fixed-stride row lists and updates scroll bounds.
    pub fn list_window(
        &mut self,
        total_items: usize,
        stride: f32,
        viewport_h: f32,
    ) -> (usize, usize) {
        if total_items == 0 || stride <= 0.0 || viewport_h <= 0.0 {
            self.set_bounds(0.0, viewport_h);
            return (0, 0);
        }
        let visible = ((viewport_h + 2.0) / stride).floor().max(1.0) as usize;
        let visible = visible.min(total_items);
        let content_h = total_items as f32 * stride;
        let effective_vp = visible as f32 * stride;
        self.set_bounds(content_h, effective_vp);
        let max_first = total_items.saturating_sub(visible);
        let first = (self.offset / stride).round().max(0.0) as usize;
        (first.min(max_first), visible)
    }

    pub fn draw_bar(&self, p: &mut Painter, area: RectF, color: Rgba) {
        if self.content_h <= self.viewport_h + 1.0 || self.viewport_h <= 4.0 || area.h <= 8.0 {
            return;
        }
        let max_off = self.max_offset();
        let track = RectF::new(
            area.right() - 4.5,
            area.y + 2.0,
            2.5,
            (area.h - 4.0).max(0.0),
        );
        let ratio = (self.viewport_h / self.content_h).clamp(0.12, 1.0);
        let thumb_h = (track.h * ratio).max(18.0).min(track.h);
        let frac = if max_off > 0.0 {
            (self.offset / max_off).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let thumb_y = track.y + (track.h - thumb_h) * frac;
        let thumb = RectF::new(track.x, thumb_y, track.w, thumb_h);
        p.fill_rounded_rect(track, 1.25, color.scale_alpha(0.15));
        p.fill_rounded_rect(thumb, 1.25, color.scale_alpha(0.55));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scroll_state_guards_non_finite_and_computes_list_window() {
        let mut s = ScrollState::default();
        s.set_bounds(f32::NAN, 100.0);
        assert_eq!(s.offset, 0.0);
        assert!(!s.scroll_by(f32::NAN));

        let (first, vis) = s.list_window(10, 30.0, 120.0);
        assert_eq!((first, vis), (0, 4));
        assert!(s.scroll_by(60.0));
        let (first2, vis2) = s.list_window(10, 30.0, 120.0);
        assert_eq!((first2, vis2), (2, 4));
        assert!(s.scroll_by(1000.0));
        let (first3, vis3) = s.list_window(10, 30.0, 120.0);
        assert_eq!((first3, vis3), (6, 4));
    }
}
