//! Pure-Rust vector and text renderer powered by `tiny-skia` and `cosmic-text`.

use std::fs::File;
use std::io::BufWriter;
use std::path::Path as FsPath;

use cosmic_text::{
    Align, Attrs, Buffer, Color as TextColor, Ellipsize, EllipsizeHeightLimit, Family, FontSystem,
    Metrics, Shaping, SwashCache, SwashContent, Weight, Wrap,
};
use tiny_skia::{
    Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Mask, Paint, Path,
    PathBuilder, Pixmap, PixmapPaint, Point, SpreadMode, Stroke, Transform,
};

use crate::animation::{smooth, wave_points};
use crate::config::{Rgba, Shape, ThemeColors};
use crate::geometry::{Edge, RectF, shoulder_points};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FontWeight {
    Regular,
    Medium,
    SemiBold,
    Bold,
}

impl FontWeight {
    fn to_cosmic(self) -> Weight {
        match self {
            FontWeight::Regular | FontWeight::Medium => Weight::NORMAL,
            FontWeight::SemiBold | FontWeight::Bold => Weight::BOLD,
        }
    }
}

pub struct Painter {
    pub pixmap: Pixmap,
    pub scale: f32,
    font_system: FontSystem,
    swash_cache: SwashCache,
    sans_family: Option<String>,
}

fn resolve_default_sans_family(font_system: &FontSystem) -> Option<String> {
    const PREFERRED_SANS: &[&str] = &[
        "Ubuntu",
        "Inter",
        "Noto Sans",
        "DejaVu Sans",
        "Liberation Sans",
        "Cantarell",
        "Roboto",
        "FreeSans",
    ];
    for &candidate in PREFERRED_SANS {
        if let Some(matched) = font_system.db().faces().find_map(|face| {
            face.families
                .iter()
                .find(|(fam, _)| fam.eq_ignore_ascii_case(candidate))
                .map(|(fam, _)| fam.clone())
        }) {
            return Some(matched);
        }
    }
    font_system
        .db()
        .faces()
        .find_map(|face| face.families.first().map(|(fam, _)| fam.clone()))
}

impl Painter {
    pub fn new(width_px: u32, height_px: u32, scale: f32) -> Self {
        let w = width_px.max(1);
        let h = height_px.max(1);
        let mut font_system = FontSystem::new();
        let sans_family = resolve_default_sans_family(&font_system);
        if let Some(ref family) = sans_family {
            font_system.db_mut().set_sans_serif_family(family.clone());
        }
        Self {
            pixmap: Pixmap::new(w, h).expect("create tiny-skia pixmap"),
            scale: scale.max(0.5),
            font_system,
            swash_cache: SwashCache::new(),
            sans_family,
        }
    }

    pub fn begin_frame(&mut self, width_px: u32, height_px: u32, scale: f32) {
        let w = width_px.max(1);
        let h = height_px.max(1);
        self.scale = scale.max(0.5);
        if self.pixmap.width() != w || self.pixmap.height() != h {
            self.pixmap = Pixmap::new(w, h).expect("resize tiny-skia pixmap");
        } else {
            self.pixmap.fill(Color::TRANSPARENT);
        }
    }

    pub fn width_dip(&self) -> f32 {
        self.pixmap.width() as f32 / self.scale
    }

    pub fn height_dip(&self) -> f32 {
        self.pixmap.height() as f32 / self.scale
    }

    #[inline]
    fn px(&self, v: f32) -> f32 {
        v * self.scale
    }

    fn skia_color(c: Rgba) -> Color {
        Color::from_rgba8(c.0, c.1, c.2, c.3)
    }

    fn paint_solid(c: Rgba) -> Paint<'static> {
        let mut p = Paint::default();
        p.set_color_rgba8(c.0, c.1, c.2, c.3);
        p.anti_alias = true;
        p
    }

    pub fn fill_rect(&mut self, rect: RectF, color: Rgba) {
        if rect.w <= 0.0 || rect.h <= 0.0 || color.3 == 0 {
            return;
        }
        let Some(r) = tiny_skia::Rect::from_xywh(
            self.px(rect.x),
            self.px(rect.y),
            self.px(rect.w),
            self.px(rect.h),
        ) else {
            return;
        };
        self.pixmap
            .fill_rect(r, &Self::paint_solid(color), Transform::identity(), None);
    }

    pub fn fill_vertical_gradient(&mut self, rect: RectF, top: Rgba, bottom: Rgba) {
        let Some(r) = tiny_skia::Rect::from_xywh(
            self.px(rect.x),
            self.px(rect.y),
            self.px(rect.w),
            self.px(rect.h),
        ) else {
            return;
        };
        let stops = vec![
            GradientStop::new(0.0, Self::skia_color(top)),
            GradientStop::new(1.0, Self::skia_color(bottom)),
        ];
        if let Some(shader) = LinearGradient::new(
            Point::from_xy(r.left(), r.top()),
            Point::from_xy(r.left(), r.bottom()),
            stops,
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            let paint = Paint {
                shader,
                anti_alias: true,
                ..Paint::default()
            };
            self.pixmap
                .fill_rect(r, &paint, Transform::identity(), None);
        }
    }

    pub fn fill_diagonal_gradient(&mut self, rect: RectF, tl: Rgba, mid: Rgba, br: Rgba) {
        let Some(r) = tiny_skia::Rect::from_xywh(
            self.px(rect.x),
            self.px(rect.y),
            self.px(rect.w),
            self.px(rect.h),
        ) else {
            return;
        };
        let stops = vec![
            GradientStop::new(0.0, Self::skia_color(tl)),
            GradientStop::new(0.5, Self::skia_color(mid)),
            GradientStop::new(1.0, Self::skia_color(br)),
        ];
        if let Some(shader) = LinearGradient::new(
            Point::from_xy(r.left(), r.top()),
            Point::from_xy(r.right(), r.bottom()),
            stops,
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            let paint = Paint {
                shader,
                anti_alias: true,
                ..Paint::default()
            };
            self.pixmap
                .fill_rect(r, &paint, Transform::identity(), None);
        }
    }

    pub fn fill_rounded_rect(&mut self, rect: RectF, radius_dip: f32, color: Rgba) {
        if color.3 == 0 {
            return;
        }
        if let Some(path) = self.rounded_rect_path(rect, radius_dip) {
            self.pixmap.fill_path(
                &path,
                &Self::paint_solid(color),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    pub fn stroke_rounded_rect(
        &mut self,
        rect: RectF,
        radius_dip: f32,
        width_dip: f32,
        color: Rgba,
    ) {
        if color.3 == 0 || width_dip <= 0.0 {
            return;
        }
        let inset = width_dip * 0.5;
        let inner = rect.inset(inset);
        if let Some(path) = self.rounded_rect_path(inner, (radius_dip - inset).max(0.0)) {
            let stroke = Stroke {
                width: self.px(width_dip).max(1.0),
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Stroke::default()
            };
            self.pixmap.stroke_path(
                &path,
                &Self::paint_solid(color),
                &stroke,
                Transform::identity(),
                None,
            );
        }
    }

    pub fn fill_circle(&mut self, cx: f32, cy: f32, radius_dip: f32, color: Rgba) {
        if radius_dip <= 0.0 || color.3 == 0 {
            return;
        }
        if let Some(path) = PathBuilder::from_circle(self.px(cx), self.px(cy), self.px(radius_dip))
        {
            self.pixmap.fill_path(
                &path,
                &Self::paint_solid(color),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    pub fn stroke_circle(
        &mut self,
        cx: f32,
        cy: f32,
        radius_dip: f32,
        width_dip: f32,
        color: Rgba,
    ) {
        if radius_dip <= 0.0 || color.3 == 0 {
            return;
        }
        if let Some(path) = PathBuilder::from_circle(self.px(cx), self.px(cy), self.px(radius_dip))
        {
            let stroke = Stroke {
                width: self.px(width_dip).max(1.0),
                ..Stroke::default()
            };
            self.pixmap.stroke_path(
                &path,
                &Self::paint_solid(color),
                &stroke,
                Transform::identity(),
                None,
            );
        }
    }

    pub fn draw_line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, width_dip: f32, color: Rgba) {
        if color.3 == 0 {
            return;
        }
        let mut pb = PathBuilder::new();
        pb.move_to(self.px(x1), self.px(y1));
        pb.line_to(self.px(x2), self.px(y2));
        if let Some(path) = pb.finish() {
            let stroke = Stroke {
                width: self.px(width_dip).max(1.0),
                line_cap: LineCap::Round,
                ..Stroke::default()
            };
            self.pixmap.stroke_path(
                &path,
                &Self::paint_solid(color),
                &stroke,
                Transform::identity(),
                None,
            );
        }
    }

    pub fn draw_polyline(&mut self, pts: &[(f32, f32)], width_dip: f32, color: Rgba, closed: bool) {
        if pts.len() < 2 || color.3 == 0 {
            return;
        }
        let mut pb = PathBuilder::new();
        pb.move_to(self.px(pts[0].0), self.px(pts[0].1));
        for &(x, y) in &pts[1..] {
            pb.line_to(self.px(x), self.px(y));
        }
        if closed {
            pb.close();
        }
        if let Some(path) = pb.finish() {
            let stroke = Stroke {
                width: self.px(width_dip).max(1.0),
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Stroke::default()
            };
            self.pixmap.stroke_path(
                &path,
                &Self::paint_solid(color),
                &stroke,
                Transform::identity(),
                None,
            );
        }
    }

    pub fn fill_polygon(&mut self, pts: &[(f32, f32)], color: Rgba) {
        if pts.len() < 3 || color.3 == 0 {
            return;
        }
        let mut pb = PathBuilder::new();
        pb.move_to(self.px(pts[0].0), self.px(pts[0].1));
        for &(x, y) in &pts[1..] {
            pb.line_to(self.px(x), self.px(y));
        }
        pb.close();
        if let Some(path) = pb.finish() {
            self.pixmap.fill_path(
                &path,
                &Self::paint_solid(color),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    /// Draws the Dynamic Island shell (either hanging notch with concave shoulders or floating pill).
    pub fn draw_island_shell(
        &mut self,
        rect: RectF,
        shape: Shape,
        radius_dip: f32,
        shoulder_dip: f32,
        theme: &ThemeColors,
    ) {
        // Subtle ambient shadow matching the island's exact silhouette
        if rect.h > 10.0 {
            for i in 1..=3 {
                let spread = i as f32 * 1.4;
                let alpha = (20 / i as u8).max(4);
                let shadow_path = match shape {
                    Shape::Floating => self.rounded_rect_path(
                        RectF::new(
                            rect.x - spread * 0.4,
                            rect.y + spread * 0.7,
                            rect.w + spread * 0.8,
                            rect.h + spread * 0.5,
                        ),
                        radius_dip + spread * 0.5,
                    ),
                    Shape::Hanging if shoulder_dip > 0.5 => self.hanging_notch_path(
                        RectF::new(
                            rect.x - spread * 0.35,
                            rect.y,
                            rect.w + spread * 0.7,
                            rect.h + spread * 0.8,
                        ),
                        radius_dip + spread * 0.4,
                        shoulder_dip,
                    ),
                    Shape::Hanging => self.rounded_rect_path(
                        RectF::new(
                            rect.x - spread * 0.35,
                            rect.y,
                            rect.w + spread * 0.7,
                            rect.h + spread * 0.8,
                        ),
                        radius_dip + spread * 0.4,
                    ),
                };
                if let Some(sp) = shadow_path {
                    self.pixmap.fill_path(
                        &sp,
                        &Self::paint_solid(Rgba(0, 0, 0, alpha)),
                        FillRule::Winding,
                        Transform::identity(),
                        None,
                    );
                }
            }
        }

        let path = match shape {
            Shape::Floating => self.rounded_rect_path(rect, radius_dip),
            Shape::Hanging if shoulder_dip > 0.5 => {
                self.hanging_notch_path(rect, radius_dip, shoulder_dip)
            }
            Shape::Hanging => self.rounded_rect_path(rect, radius_dip),
        };

        let Some(path) = path else {
            return;
        };

        // Main dark translucent fill
        self.pixmap.fill_path(
            &path,
            &Self::paint_solid(theme.tint),
            FillRule::Winding,
            Transform::identity(),
            None,
        );

        // Subtle vertical gloss highlight at top for glass depth
        if rect.h > 16.0 {
            let gloss_h = (rect.h * 0.35).min(48.0);
            let mut mask = Mask::new(self.pixmap.width(), self.pixmap.height()).unwrap();
            mask.fill_path(&path, FillRule::Winding, true, Transform::identity());
            let stops = vec![
                GradientStop::new(0.0, Color::from_rgba8(255, 255, 255, 16)),
                GradientStop::new(1.0, Color::from_rgba8(255, 255, 255, 0)),
            ];
            if let Some(shader) = LinearGradient::new(
                Point::from_xy(0.0, self.px(rect.y)),
                Point::from_xy(0.0, self.px(rect.y + gloss_h)),
                stops,
                SpreadMode::Pad,
                Transform::identity(),
            ) && let Some(gr) = tiny_skia::Rect::from_xywh(
                self.px(rect.x),
                self.px(rect.y),
                self.px(rect.w),
                self.px(gloss_h),
            ) {
                let paint = Paint {
                    shader,
                    anti_alias: true,
                    ..Paint::default()
                };
                self.pixmap
                    .fill_rect(gr, &paint, Transform::identity(), Some(&mask));
            }
        }

        // Crisp 1px specular border
        let stroke = Stroke {
            width: (1.0 * self.scale).max(1.0),
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        self.pixmap.stroke_path(
            &path,
            &Self::paint_solid(theme.border),
            &stroke,
            Transform::identity(),
            None,
        );
    }

    /// Draws a slider track, active fill, and white thumb knob.
    pub fn draw_slider(&mut self, track: RectF, value: f32, active: Rgba, track_bg: Rgba) {
        let t = value.clamp(0.0, 1.0);
        let h = track.h.clamp(3.0, 8.0);
        let cy = track.cy();
        let bar = RectF::new(track.x, cy - h * 0.5, track.w, h);
        self.fill_rounded_rect(bar, h * 0.5, track_bg);

        let fill_w = (bar.w * t).max(h);
        let fill = RectF::new(bar.x, bar.y, fill_w.min(bar.w), h);
        self.fill_rounded_rect(fill, h * 0.5, active);

        let thumb_x = bar.x + bar.w * t;
        let thumb_r = (h * 1.15).max(5.5);
        self.fill_circle(thumb_x, cy + 0.6, thumb_r + 1.0, Rgba(0, 0, 0, 55));
        self.fill_circle(thumb_x, cy, thumb_r, Rgba::WHITE);
    }

    /// Draws the animated wavy seek bar from the Music tab.
    pub fn draw_wavy_seek(
        &mut self,
        track: RectF,
        progress: f32,
        phase: f32,
        playing: bool,
        accent: Rgba,
        track_bg: Rgba,
    ) {
        let t = progress.clamp(0.0, 1.0);
        let cy = track.cy();
        let thumb_x = track.x + track.w * t;

        // Remaining flat track
        self.draw_line(thumb_x, cy, track.right(), cy, 2.2, track_bg);

        // Played wavy segment
        let amp = if playing { 2.6 } else { 0.0 };
        let pts = wave_points(track.x, thumb_x, cy, amp, 18.0, phase, 10.0);
        if pts.len() >= 2 {
            self.draw_polyline(&pts, 2.4, accent, false);
        }

        // Pill playhead thumb
        self.fill_rounded_rect(
            RectF::new(thumb_x - 1.75, cy - 6.5, 3.5, 13.0),
            1.75,
            Rgba::WHITE,
        );
    }

    /// Draws a smooth Catmull-Rom area sparkline graph.
    pub fn draw_sparkline(&mut self, rect: RectF, values: &[f32], color: Rgba) {
        if values.len() < 2 || rect.w <= 4.0 || rect.h <= 4.0 {
            return;
        }
        let smoothed = smooth(values, 4);
        let n = smoothed.len();
        let mut pts = Vec::with_capacity(n);
        for (i, v) in smoothed.iter().enumerate() {
            let x = rect.x + (i as f32 / (n - 1) as f32) * rect.w;
            let y = rect.bottom() - v.clamp(0.0, 1.0) * (rect.h - 4.0) - 2.0;
            pts.push((x, y));
        }

        // Fill translucent area under curve
        let mut pb = PathBuilder::new();
        pb.move_to(self.px(pts[0].0), self.px(rect.bottom()));
        for &(x, y) in &pts {
            pb.line_to(self.px(x), self.px(y));
        }
        pb.line_to(self.px(pts.last().unwrap().0), self.px(rect.bottom()));
        pb.close();
        if let Some(area_path) = pb.finish() {
            let stops = vec![
                GradientStop::new(0.0, Self::skia_color(color.scale_alpha(0.35))),
                GradientStop::new(1.0, Self::skia_color(color.scale_alpha(0.03))),
            ];
            if let Some(shader) = LinearGradient::new(
                Point::from_xy(0.0, self.px(rect.y)),
                Point::from_xy(0.0, self.px(rect.bottom())),
                stops,
                SpreadMode::Pad,
                Transform::identity(),
            ) {
                let paint = Paint {
                    shader,
                    anti_alias: true,
                    ..Paint::default()
                };
                self.pixmap.fill_path(
                    &area_path,
                    &paint,
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
        }

        self.draw_polyline(&pts, 1.8, color, false);
    }

    pub fn draw_progress_bar(&mut self, rect: RectF, fraction: f32, fill: Rgba, bg: Rgba) {
        let r = rect.h * 0.5;
        self.fill_rounded_rect(rect, r, bg);
        let w = (rect.w * fraction.clamp(0.0, 1.0)).max(if fraction > 0.0 { rect.h } else { 0.0 });
        if w > 0.0 {
            self.fill_rounded_rect(RectF::new(rect.x, rect.y, w.min(rect.w), rect.h), r, fill);
        }
    }

    /// Draws an RGBA8888 image scaled into `rect` with rounded corner clipping.
    pub fn draw_image_rounded(
        &mut self,
        rect: RectF,
        radius_dip: f32,
        rgba: &[u8],
        img_w: u32,
        img_h: u32,
    ) {
        if img_w == 0 || img_h == 0 || rgba.len() < (img_w * img_h * 4) as usize {
            return;
        }
        let Some(mut src) = Pixmap::new(img_w, img_h) else {
            return;
        };
        let dst = src.data_mut();
        for (s, d) in rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(dst.as_chunks_mut::<4>().0.iter_mut())
        {
            let a = u16::from(s[3]);
            d[0] = ((u16::from(s[0]) * a + 127) / 255) as u8;
            d[1] = ((u16::from(s[1]) * a + 127) / 255) as u8;
            d[2] = ((u16::from(s[2]) * a + 127) / 255) as u8;
            d[3] = s[3];
        }

        let Some(clip_path) = self.rounded_rect_path(rect, radius_dip) else {
            return;
        };
        let mut mask = Mask::new(self.pixmap.width(), self.pixmap.height()).unwrap();
        mask.fill_path(&clip_path, FillRule::Winding, true, Transform::identity());

        let sx = self.px(rect.w) / img_w as f32;
        let sy = self.px(rect.h) / img_h as f32;
        let xform = Transform::from_scale(sx, sy).post_translate(self.px(rect.x), self.px(rect.y));
        let paint = PixmapPaint {
            quality: tiny_skia::FilterQuality::Bilinear,
            ..PixmapPaint::default()
        };
        self.pixmap
            .draw_pixmap(0, 0, src.as_ref(), &paint, xform, Some(&mask));
    }

    /// Draws single-line text with ellipsis and vertical centering inside `rect`.
    pub fn draw_text(
        &mut self,
        rect: RectF,
        text: &str,
        size_dip: f32,
        weight: FontWeight,
        color: Rgba,
        align: TextAlign,
    ) {
        if text.is_empty() || rect.w <= 1.0 || rect.h <= 1.0 || color.3 == 0 {
            return;
        }
        let font_px = self.px(size_dip).max(6.0);
        let line_h = (font_px * 1.25).round().max(font_px + 2.0);
        let metrics = Metrics::new(font_px, line_h);
        let mut buffer = Buffer::new(&mut self.font_system, metrics);
        let w_px = self.px(rect.w);
        let h_px = self.px(rect.h);
        let cosmic_align = match align {
            TextAlign::Left => Align::Left,
            TextAlign::Center => Align::Center,
            TextAlign::Right => Align::Right,
        };

        {
            let mut borrowed = buffer.borrow_with(&mut self.font_system);
            borrowed.set_wrap(Wrap::None);
            borrowed.set_ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(1)));
            borrowed.set_size(Some(w_px), Some(h_px.max(line_h)));
            let attrs = Attrs::new()
                .family(
                    self.sans_family
                        .as_deref()
                        .map(Family::Name)
                        .unwrap_or(Family::SansSerif),
                )
                .weight(weight.to_cosmic());
            borrowed.set_text(text, &attrs, Shaping::Advanced, Some(cosmic_align));
            borrowed.shape_until_scroll(false);
        }

        let base_x = self.px(rect.x);
        let base_y = self.px(rect.y) + ((h_px - line_h) * 0.5);
        self.blit_text_buffer(&mut buffer, base_x, base_y, color, Some(rect));
    }

    /// Draws wrapped multi-line text inside `rect`.
    pub fn draw_text_wrapped(
        &mut self,
        rect: RectF,
        text: &str,
        size_dip: f32,
        weight: FontWeight,
        color: Rgba,
        align: TextAlign,
    ) {
        if text.is_empty() || rect.w <= 1.0 || rect.h <= 1.0 || color.3 == 0 {
            return;
        }
        let font_px = self.px(size_dip).max(6.0);
        let line_h = (font_px * 1.32).round().max(font_px + 2.0);
        let metrics = Metrics::new(font_px, line_h);
        let mut buffer = Buffer::new(&mut self.font_system, metrics);
        let w_px = self.px(rect.w);
        let h_px = self.px(rect.h);
        let cosmic_align = match align {
            TextAlign::Left => Align::Left,
            TextAlign::Center => Align::Center,
            TextAlign::Right => Align::Right,
        };

        {
            let mut borrowed = buffer.borrow_with(&mut self.font_system);
            borrowed.set_wrap(Wrap::WordOrGlyph);
            borrowed.set_ellipsize(Ellipsize::End(EllipsizeHeightLimit::Height(h_px)));
            borrowed.set_size(Some(w_px), Some(h_px));
            let attrs = Attrs::new()
                .family(
                    self.sans_family
                        .as_deref()
                        .map(Family::Name)
                        .unwrap_or(Family::SansSerif),
                )
                .weight(weight.to_cosmic());
            borrowed.set_text(text, &attrs, Shaping::Advanced, Some(cosmic_align));
            borrowed.shape_until_scroll(false);
        }

        self.blit_text_buffer(
            &mut buffer,
            self.px(rect.x),
            self.px(rect.y),
            color,
            Some(rect),
        );
    }

    /// Measures single-line text width in DIPs.
    pub fn measure_text_width(&mut self, text: &str, size_dip: f32, weight: FontWeight) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let font_px = self.px(size_dip).max(6.0);
        let metrics = Metrics::new(font_px, font_px * 1.25);
        let mut buffer = Buffer::new(&mut self.font_system, metrics);
        {
            let mut borrowed = buffer.borrow_with(&mut self.font_system);
            borrowed.set_wrap(Wrap::None);
            borrowed.set_size(None, None);
            let attrs = Attrs::new()
                .family(
                    self.sans_family
                        .as_deref()
                        .map(Family::Name)
                        .unwrap_or(Family::SansSerif),
                )
                .weight(weight.to_cosmic());
            borrowed.set_text(text, &attrs, Shaping::Advanced, None);
            borrowed.shape_until_scroll(false);
        }
        let max_w = buffer
            .layout_runs()
            .map(|r| r.line_w)
            .fold(0.0_f32, f32::max);
        max_w / self.scale
    }

    fn blit_text_buffer(
        &mut self,
        buffer: &mut Buffer,
        offset_x: f32,
        offset_y: f32,
        color: Rgba,
        clip_dip: Option<RectF>,
    ) {
        let pw = self.pixmap.width() as i32;
        let ph = self.pixmap.height() as i32;
        let (clip_l, clip_t, clip_r, clip_b) = match clip_dip {
            Some(c) => (
                (self.px(c.x).floor() as i32).max(0),
                (self.px(c.y).floor() as i32).max(0),
                (self.px(c.right()).ceil() as i32).min(pw),
                (self.px(c.bottom()).ceil() as i32).min(ph),
            ),
            None => (0, 0, pw, ph),
        };
        if clip_l >= clip_r || clip_t >= clip_b {
            return;
        }

        let base = TextColor::rgba(color.0, color.1, color.2, color.3);
        let data = self.pixmap.data_mut();

        for run in buffer.layout_runs() {
            for glyph in run.glyphs {
                let physical = glyph.physical((offset_x, offset_y + run.line_y), 1.0);
                let gcolor = glyph.color_opt.unwrap_or(base);
                let Some(img) = self
                    .swash_cache
                    .get_image(&mut self.font_system, physical.cache_key)
                    .as_ref()
                else {
                    continue;
                };
                let gx = physical.x + img.placement.left;
                let gy = physical.y - img.placement.top;
                let gw = img.placement.width as i32;
                let gh = img.placement.height as i32;
                if gw <= 0 || gh <= 0 {
                    continue;
                }

                match img.content {
                    SwashContent::Mask => {
                        let [sr, sg, sb, sa_base] = gcolor.as_rgba();
                        let mut i = 0usize;
                        for dy in 0..gh {
                            let py = gy + dy;
                            if py < clip_t || py >= clip_b {
                                i += gw as usize;
                                continue;
                            }
                            for dx in 0..gw {
                                let cov = img.data[i];
                                i += 1;
                                if cov == 0 {
                                    continue;
                                }
                                let px = gx + dx;
                                if px < clip_l || px >= clip_r {
                                    continue;
                                }
                                let sa = (u16::from(sa_base) * u16::from(cov) + 127) / 255;
                                blend_premul_pixel(
                                    data,
                                    pw as usize,
                                    px as usize,
                                    py as usize,
                                    [sr, sg, sb, sa as u8],
                                );
                            }
                        }
                    }
                    SwashContent::Color => {
                        let mut i = 0usize;
                        for dy in 0..gh {
                            let py = gy + dy;
                            if py < clip_t || py >= clip_b {
                                i += (gw as usize) * 4;
                                continue;
                            }
                            for dx in 0..gw {
                                let sr = img.data[i];
                                let sg = img.data[i + 1];
                                let sb = img.data[i + 2];
                                let sa = img.data[i + 3];
                                i += 4;
                                if sa == 0 {
                                    continue;
                                }
                                let px = gx + dx;
                                if px < clip_l || px >= clip_r {
                                    continue;
                                }
                                blend_premul_pixel(
                                    data,
                                    pw as usize,
                                    px as usize,
                                    py as usize,
                                    [sr, sg, sb, sa],
                                );
                            }
                        }
                    }
                    SwashContent::SubpixelMask => {
                        let [sr, sg, sb, sa_base] = gcolor.as_rgba();
                        let mut i = 0usize;
                        for dy in 0..gh {
                            let py = gy + dy;
                            if py < clip_t || py >= clip_b {
                                i += (gw as usize) * 3;
                                continue;
                            }
                            for dx in 0..gw {
                                let cov = ((u16::from(img.data[i])
                                    + u16::from(img.data[i + 1])
                                    + u16::from(img.data[i + 2]))
                                    / 3) as u8;
                                i += 3;
                                if cov == 0 {
                                    continue;
                                }
                                let px = gx + dx;
                                if px < clip_l || px >= clip_r {
                                    continue;
                                }
                                let sa = (u16::from(sa_base) * u16::from(cov) + 127) / 255;
                                blend_premul_pixel(
                                    data,
                                    pw as usize,
                                    px as usize,
                                    py as usize,
                                    [sr, sg, sb, sa as u8],
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    fn rounded_rect_path(&self, rect: RectF, radius_dip: f32) -> Option<Path> {
        if rect.w <= 0.0 || rect.h <= 0.0 {
            return None;
        }
        let x = self.px(rect.x);
        let y = self.px(rect.y);
        let w = self.px(rect.w);
        let h = self.px(rect.h);
        let r = self.px(radius_dip).min(w * 0.5).min(h * 0.5).max(0.0);
        if r <= 0.25 {
            return tiny_skia::Rect::from_xywh(x, y, w, h).map(PathBuilder::from_rect);
        }
        const K: f32 = 0.552_284_8;
        let c = r * K;
        let mut pb = PathBuilder::new();
        pb.move_to(x + r, y);
        pb.line_to(x + w - r, y);
        pb.cubic_to(x + w - r + c, y, x + w, y + r - c, x + w, y + r);
        pb.line_to(x + w, y + h - r);
        pb.cubic_to(x + w, y + h - r + c, x + w - r + c, y + h, x + w - r, y + h);
        pb.line_to(x + r, y + h);
        pb.cubic_to(x + r - c, y + h, x, y + h - r + c, x, y + h - r);
        pb.line_to(x, y + r);
        pb.cubic_to(x, y + r - c, x + r - c, y, x + r, y);
        pb.close();
        pb.finish()
    }

    fn hanging_notch_path(&self, rect: RectF, radius_dip: f32, shoulder_dip: f32) -> Option<Path> {
        if rect.w <= shoulder_dip * 2.0 + 2.0 || rect.h <= 2.0 {
            return self.rounded_rect_path(rect, radius_dip);
        }
        let x = self.px(rect.x);
        let y = self.px(rect.y);
        let w = self.px(rect.w);
        let h = self.px(rect.h);
        let sh = self.px(shoulder_dip).min(h * 0.45);
        let r = self
            .px(radius_dip)
            .min((w - 2.0 * sh) * 0.5)
            .min(h * 0.5)
            .max(0.0);
        const K: f32 = 0.552_284_8;
        let c = r * K;

        let left_arc = shoulder_points(Edge::Top, sh, true);
        let right_arc = shoulder_points(Edge::Top, sh, false);

        let mut pb = PathBuilder::new();
        // Start at top-left corner and follow left concave shoulder down to (x + sh, y + sh)
        pb.move_to(x, y);
        for &(lx, ly) in left_arc.iter().skip(3).rev() {
            pb.line_to(x + lx, y + ly);
        }
        pb.line_to(x + sh, y + sh);

        // Left wall down to bottom-left corner
        pb.line_to(x + sh, y + h - r);
        pb.cubic_to(
            x + sh,
            y + h - r + c,
            x + sh + r - c,
            y + h,
            x + sh + r,
            y + h,
        );

        // Bottom edge
        pb.line_to(x + w - sh - r, y + h);
        pb.cubic_to(
            x + w - sh - r + c,
            y + h,
            x + w - sh,
            y + h - r + c,
            x + w - sh,
            y + h - r,
        );

        // Right wall up to right concave shoulder
        pb.line_to(x + w - sh, y + sh);
        for &(rx, ry) in right_arc.iter().skip(3) {
            pb.line_to(x + w - sh + rx, y + ry);
        }
        pb.line_to(x + w, y);
        pb.close();
        pb.finish()
    }

    /// Converts premultiplied RGBA8888 pixmap pixels to premultiplied BGRA8888 (`ARGB8888` little-endian)
    /// for Wayland `wl_shm` and X11 32-bit `put_image`.
    pub fn to_bgra_premul(&self) -> Vec<u8> {
        rgba_to_bgra_premul(self.pixmap.data())
    }

    /// Writes the current pixmap as an un-premultiplied RGBA PNG file.
    pub fn save_png(&self, path: &FsPath) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
        }
        let file = File::create(path).map_err(|e| format!("create {}: {e}", path.display()))?;
        let w = BufWriter::new(file);
        let mut encoder = png::Encoder::new(w, self.pixmap.width(), self.pixmap.height());
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| format!("png header: {e}"))?;

        let raw = self.pixmap.data();
        let mut straight = vec![0u8; raw.len()];
        for (src, dst) in raw
            .as_chunks::<4>()
            .0
            .iter()
            .zip(straight.as_chunks_mut::<4>().0.iter_mut())
        {
            let a = src[3];
            if a == 0 {
                continue;
            }
            if a == 255 {
                dst.copy_from_slice(src);
            } else {
                let af = 255.0 / f32::from(a);
                dst[0] = (f32::from(src[0]) * af).round().min(255.0) as u8;
                dst[1] = (f32::from(src[1]) * af).round().min(255.0) as u8;
                dst[2] = (f32::from(src[2]) * af).round().min(255.0) as u8;
                dst[3] = a;
            }
        }
        writer
            .write_image_data(&straight)
            .map_err(|e| format!("png write: {e}"))
    }
}

#[inline]
fn blend_premul_pixel(
    data: &mut [u8],
    stride_px: usize,
    px: usize,
    py: usize,
    [sr, sg, sb, sa]: [u8; 4],
) {
    let idx = (py * stride_px + px) * 4;
    let a = u16::from(sa);
    let src_r = (u16::from(sr) * a + 127) / 255;
    let src_g = (u16::from(sg) * a + 127) / 255;
    let src_b = (u16::from(sb) * a + 127) / 255;
    let inv = 255 - a;

    data[idx] = (src_r + (u16::from(data[idx]) * inv + 127) / 255).min(255) as u8;
    data[idx + 1] = (src_g + (u16::from(data[idx + 1]) * inv + 127) / 255).min(255) as u8;
    data[idx + 2] = (src_b + (u16::from(data[idx + 2]) * inv + 127) / 255).min(255) as u8;
    data[idx + 3] = (a + (u16::from(data[idx + 3]) * inv + 127) / 255).min(255) as u8;
}

/// Converts RGBA8888 pixels to BGRA8888 pixels.
pub fn rgba_to_bgra_premul(rgba: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; rgba.len()];
    for (s, d) in rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(out.as_chunks_mut::<4>().0.iter_mut())
    {
        d[0] = s[2];
        d[1] = s[1];
        d[2] = s[0];
        d[3] = s[3];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgba_to_bgra_swaps_red_and_blue_channels() {
        let input = [10, 20, 30, 200, 255, 0, 128, 255];
        assert_eq!(
            rgba_to_bgra_premul(&input),
            vec![30, 20, 10, 200, 128, 0, 255, 255]
        );
    }

    #[test]
    fn painter_draws_island_and_turkish_text_non_empty() {
        let mut p = Painter::new(420, 140, 1.0);
        let theme = ThemeColors::preset("midnight");
        p.draw_island_shell(
            RectF::new(10.0, 0.0, 400.0, 120.0),
            Shape::Hanging,
            24.0,
            12.0,
            &theme,
        );
        p.draw_text(
            RectF::new(30.0, 24.0, 360.0, 32.0),
            "Günaydın Türkçe çğışöü ÇĞİŞÖÜ",
            15.0,
            FontWeight::SemiBold,
            Rgba::WHITE,
            TextAlign::Center,
        );
        let non_zero = p.pixmap.data().iter().filter(|&&b| b > 0).count();
        assert!(non_zero > 5000);
    }
}
