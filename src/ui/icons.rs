//! Pure-Rust crisp vector icon library rendered via `tiny-skia`.

use crate::config::Rgba;
use crate::geometry::RectF;
use crate::ui::painter::Painter;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Icon {
    Music,
    Search,
    Ai,
    Calendar,
    Todo,
    Notes,
    Widgets,
    Wallpapers,
    Tools,
    Shelf,
    TaskMgr,
    ScreenTime,
    Clipboard,
    Notifications,
    Controls,
    Settings,

    Play,
    Pause,
    Prev,
    Next,
    Volume,
    VolumeMute,
    Sun,
    Wifi,
    Bluetooth,
    Airplane,
    NightLight,
    Battery,
    Energy,
    Dnd,
    Mic,
    MicOff,
    Power,

    Plus,
    Close,
    Check,
    Pin,
    Trash,
    Copy,
    Folder,
    File,
    Image,
    Audio,
    Video,
    Doc,
    Camera,
    Convert,
    ChevronRight,
    ChevronLeft,
    ChevronUp,
    Globe,
    Terminal,
    AppsGrid,
    Clock,
    Timer,
    Refresh,
    SunCloud,
    Rain,
    Snow,
}

/// Draws `icon` inside the square `rect` (DIPs) with consistent 1.5–1.8 DIP vector strokes.
pub fn draw_icon(p: &mut Painter, icon: Icon, rect: RectF, color: Rgba) {
    let s = rect.w.min(rect.h);
    if s <= 2.0 || color.3 == 0 {
        return;
    }
    let ox = rect.x + (rect.w - s) * 0.5;
    let oy = rect.y + (rect.h - s) * 0.5;
    let px = |u: f32| ox + u * s;
    let py = |v: f32| oy + v * s;
    let w = (s * 0.085).clamp(1.2, 2.2);

    match icon {
        Icon::Music | Icon::Audio => {
            p.fill_circle(px(0.30), py(0.76), s * 0.12, color);
            p.fill_circle(px(0.72), py(0.68), s * 0.12, color);
            p.draw_line(px(0.40), py(0.74), px(0.40), py(0.24), w, color);
            p.draw_line(px(0.82), py(0.66), px(0.82), py(0.18), w, color);
            p.draw_line(px(0.40), py(0.24), px(0.82), py(0.18), w * 1.3, color);
        }
        Icon::Search => {
            p.stroke_circle(px(0.43), py(0.43), s * 0.25, w, color);
            p.draw_line(px(0.62), py(0.62), px(0.84), py(0.84), w * 1.15, color);
        }
        Icon::Ai => {
            // Four-point sparkle + small secondary star
            let star = [
                (px(0.46), py(0.12)),
                (px(0.55), py(0.39)),
                (px(0.82), py(0.48)),
                (px(0.55), py(0.57)),
                (px(0.46), py(0.84)),
                (px(0.37), py(0.57)),
                (px(0.10), py(0.48)),
                (px(0.37), py(0.39)),
            ];
            p.draw_polyline(&star, w, color, true);
            p.fill_circle(px(0.78), py(0.22), s * 0.07, color);
        }
        Icon::Calendar => {
            p.stroke_rounded_rect(
                RectF::new(px(0.14), py(0.20), s * 0.72, s * 0.66),
                s * 0.12,
                w,
                color,
            );
            p.draw_line(px(0.16), py(0.40), px(0.84), py(0.40), w, color);
            p.draw_line(px(0.33), py(0.12), px(0.33), py(0.26), w, color);
            p.draw_line(px(0.67), py(0.12), px(0.67), py(0.26), w, color);
            p.fill_circle(px(0.36), py(0.58), s * 0.055, color);
            p.fill_circle(px(0.64), py(0.58), s * 0.055, color);
        }
        Icon::Todo => {
            p.stroke_rounded_rect(
                RectF::new(px(0.15), py(0.15), s * 0.70, s * 0.70),
                s * 0.14,
                w,
                color,
            );
            p.draw_polyline(
                &[
                    (px(0.32), py(0.52)),
                    (px(0.45), py(0.65)),
                    (px(0.69), py(0.36)),
                ],
                w,
                color,
                false,
            );
        }
        Icon::Notes => {
            p.stroke_rounded_rect(
                RectF::new(px(0.18), py(0.14), s * 0.64, s * 0.72),
                s * 0.10,
                w,
                color,
            );
            p.draw_line(px(0.32), py(0.36), px(0.68), py(0.36), w, color);
            p.draw_line(px(0.32), py(0.52), px(0.68), py(0.52), w, color);
            p.draw_line(px(0.32), py(0.68), px(0.54), py(0.68), w, color);
        }
        Icon::Widgets | Icon::AppsGrid => {
            let b = s * 0.28;
            let r = s * 0.07;
            p.stroke_rounded_rect(RectF::new(px(0.16), py(0.16), b, b), r, w, color);
            p.stroke_rounded_rect(RectF::new(px(0.56), py(0.16), b, b), r, w, color);
            p.stroke_rounded_rect(RectF::new(px(0.16), py(0.56), b, b), r, w, color);
            p.stroke_rounded_rect(RectF::new(px(0.56), py(0.56), b, b), r, w, color);
        }
        Icon::Wallpapers | Icon::Image => {
            p.stroke_rounded_rect(
                RectF::new(px(0.14), py(0.18), s * 0.72, s * 0.64),
                s * 0.10,
                w,
                color,
            );
            p.fill_circle(px(0.34), py(0.37), s * 0.07, color);
            p.draw_polyline(
                &[
                    (px(0.20), py(0.72)),
                    (px(0.44), py(0.48)),
                    (px(0.60), py(0.62)),
                    (px(0.70), py(0.50)),
                    (px(0.82), py(0.72)),
                ],
                w,
                color,
                false,
            );
        }
        Icon::Tools | Icon::Convert => {
            p.draw_line(px(0.22), py(0.78), px(0.64), py(0.36), w * 1.2, color);
            p.stroke_circle(px(0.70), py(0.30), s * 0.16, w, color);
            p.draw_line(px(0.22), py(0.24), px(0.42), py(0.44), w, color);
            p.draw_line(px(0.56), py(0.58), px(0.78), py(0.80), w, color);
        }
        Icon::Shelf => {
            p.stroke_rounded_rect(
                RectF::new(px(0.15), py(0.20), s * 0.70, s * 0.64),
                s * 0.10,
                w,
                color,
            );
            p.draw_line(px(0.16), py(0.38), px(0.84), py(0.38), w, color);
            p.draw_line(px(0.38), py(0.54), px(0.62), py(0.54), w, color);
        }
        Icon::TaskMgr => {
            p.stroke_rounded_rect(
                RectF::new(px(0.14), py(0.18), s * 0.72, s * 0.64),
                s * 0.10,
                w,
                color,
            );
            p.draw_polyline(
                &[
                    (px(0.22), py(0.52)),
                    (px(0.36), py(0.52)),
                    (px(0.44), py(0.32)),
                    (px(0.55), py(0.68)),
                    (px(0.64), py(0.52)),
                    (px(0.78), py(0.52)),
                ],
                w,
                color,
                false,
            );
        }
        Icon::ScreenTime | Icon::Clock => {
            p.stroke_circle(px(0.50), py(0.50), s * 0.34, w, color);
            p.draw_line(px(0.50), py(0.50), px(0.50), py(0.30), w, color);
            p.draw_line(px(0.50), py(0.50), px(0.66), py(0.56), w, color);
        }
        Icon::Clipboard | Icon::Copy => {
            p.stroke_rounded_rect(
                RectF::new(px(0.22), py(0.22), s * 0.56, s * 0.64),
                s * 0.09,
                w,
                color,
            );
            p.stroke_rounded_rect(
                RectF::new(px(0.36), py(0.13), s * 0.28, s * 0.14),
                s * 0.05,
                w,
                color,
            );
        }
        Icon::Notifications => {
            p.draw_polyline(
                &[
                    (px(0.22), py(0.68)),
                    (px(0.28), py(0.40)),
                    (px(0.35), py(0.24)),
                    (px(0.50), py(0.18)),
                    (px(0.65), py(0.24)),
                    (px(0.72), py(0.40)),
                    (px(0.78), py(0.68)),
                    (px(0.22), py(0.68)),
                ],
                w,
                color,
                false,
            );
            p.fill_circle(px(0.50), py(0.79), s * 0.065, color);
        }
        Icon::Controls => {
            p.draw_line(px(0.18), py(0.32), px(0.82), py(0.32), w, color);
            p.fill_circle(px(0.62), py(0.32), s * 0.09, color);
            p.draw_line(px(0.18), py(0.68), px(0.82), py(0.68), w, color);
            p.fill_circle(px(0.38), py(0.68), s * 0.09, color);
        }
        Icon::Settings => {
            p.stroke_circle(px(0.50), py(0.50), s * 0.16, w, color);
            p.stroke_circle(px(0.50), py(0.50), s * 0.31, w, color.scale_alpha(0.7));
            for i in 0..8 {
                let a = (i as f32) * std::f32::consts::FRAC_PI_4;
                let x1 = px(0.50 + 0.30 * a.cos());
                let y1 = py(0.50 + 0.30 * a.sin());
                let x2 = px(0.50 + 0.40 * a.cos());
                let y2 = py(0.50 + 0.40 * a.sin());
                p.draw_line(x1, y1, x2, y2, w, color);
            }
        }
        Icon::Play => {
            p.fill_polygon(
                &[
                    (px(0.28), py(0.20)),
                    (px(0.80), py(0.50)),
                    (px(0.28), py(0.80)),
                ],
                color,
            );
        }
        Icon::Pause => {
            p.fill_rounded_rect(
                RectF::new(px(0.25), py(0.22), s * 0.17, s * 0.56),
                s * 0.05,
                color,
            );
            p.fill_rounded_rect(
                RectF::new(px(0.58), py(0.22), s * 0.17, s * 0.56),
                s * 0.05,
                color,
            );
        }
        Icon::Prev => {
            p.fill_polygon(
                &[
                    (px(0.78), py(0.24)),
                    (px(0.46), py(0.50)),
                    (px(0.78), py(0.76)),
                ],
                color,
            );
            p.fill_polygon(
                &[
                    (px(0.48), py(0.24)),
                    (px(0.18), py(0.50)),
                    (px(0.48), py(0.76)),
                ],
                color,
            );
        }
        Icon::Next => {
            p.fill_polygon(
                &[
                    (px(0.22), py(0.24)),
                    (px(0.54), py(0.50)),
                    (px(0.22), py(0.76)),
                ],
                color,
            );
            p.fill_polygon(
                &[
                    (px(0.52), py(0.24)),
                    (px(0.82), py(0.50)),
                    (px(0.52), py(0.76)),
                ],
                color,
            );
        }
        Icon::Volume | Icon::VolumeMute => {
            p.fill_polygon(
                &[
                    (px(0.18), py(0.40)),
                    (px(0.32), py(0.40)),
                    (px(0.52), py(0.22)),
                    (px(0.52), py(0.78)),
                    (px(0.32), py(0.60)),
                    (px(0.18), py(0.60)),
                ],
                color,
            );
            if icon == Icon::Volume {
                p.draw_polyline(
                    &[
                        (px(0.64), py(0.38)),
                        (px(0.70), py(0.50)),
                        (px(0.64), py(0.62)),
                    ],
                    w,
                    color,
                    false,
                );
                p.draw_polyline(
                    &[
                        (px(0.76), py(0.28)),
                        (px(0.84), py(0.50)),
                        (px(0.76), py(0.72)),
                    ],
                    w,
                    color,
                    false,
                );
            } else {
                p.draw_line(px(0.65), py(0.36), px(0.84), py(0.64), w, color);
                p.draw_line(px(0.84), py(0.36), px(0.65), py(0.64), w, color);
            }
        }
        Icon::Sun => {
            p.stroke_circle(px(0.50), py(0.50), s * 0.18, w, color);
            for i in 0..8 {
                let a = (i as f32) * std::f32::consts::FRAC_PI_4;
                p.draw_line(
                    px(0.50 + 0.28 * a.cos()),
                    py(0.50 + 0.28 * a.sin()),
                    px(0.50 + 0.39 * a.cos()),
                    py(0.50 + 0.39 * a.sin()),
                    w,
                    color,
                );
            }
        }
        Icon::Wifi => {
            p.fill_circle(px(0.50), py(0.76), s * 0.065, color);
            p.draw_polyline(
                &[
                    (px(0.32), py(0.60)),
                    (px(0.50), py(0.50)),
                    (px(0.68), py(0.60)),
                ],
                w,
                color,
                false,
            );
            p.draw_polyline(
                &[
                    (px(0.18), py(0.44)),
                    (px(0.50), py(0.28)),
                    (px(0.82), py(0.44)),
                ],
                w,
                color,
                false,
            );
        }
        Icon::Bluetooth => {
            p.draw_polyline(
                &[
                    (px(0.32), py(0.32)),
                    (px(0.68), py(0.68)),
                    (px(0.50), py(0.84)),
                    (px(0.50), py(0.16)),
                    (px(0.68), py(0.32)),
                    (px(0.32), py(0.68)),
                ],
                w,
                color,
                false,
            );
        }
        Icon::Airplane => {
            p.draw_line(px(0.50), py(0.16), px(0.50), py(0.82), w * 1.1, color);
            p.draw_line(px(0.18), py(0.48), px(0.82), py(0.48), w * 1.1, color);
            p.draw_line(px(0.36), py(0.78), px(0.64), py(0.78), w, color);
        }
        Icon::NightLight | Icon::Dnd => {
            p.stroke_circle(px(0.50), py(0.50), s * 0.32, w, color);
            if icon == Icon::Dnd {
                p.draw_line(px(0.32), py(0.50), px(0.68), py(0.50), w, color);
            } else {
                p.fill_circle(px(0.60), py(0.42), s * 0.16, color);
            }
        }
        Icon::Battery => {
            p.stroke_rounded_rect(
                RectF::new(px(0.12), py(0.28), s * 0.68, s * 0.44),
                s * 0.08,
                w,
                color,
            );
            p.fill_rounded_rect(
                RectF::new(px(0.21), py(0.37), s * 0.44, s * 0.26),
                s * 0.04,
                color,
            );
            p.fill_rounded_rect(
                RectF::new(px(0.82), py(0.41), s * 0.07, s * 0.18),
                s * 0.03,
                color,
            );
        }
        Icon::Energy => {
            p.draw_polyline(
                &[
                    (px(0.58), py(0.16)),
                    (px(0.28), py(0.54)),
                    (px(0.50), py(0.54)),
                    (px(0.42), py(0.84)),
                    (px(0.72), py(0.46)),
                    (px(0.50), py(0.46)),
                ],
                w,
                color,
                true,
            );
        }
        Icon::Mic | Icon::MicOff => {
            p.stroke_rounded_rect(
                RectF::new(px(0.38), py(0.16), s * 0.24, s * 0.40),
                s * 0.12,
                w,
                color,
            );
            p.draw_polyline(
                &[
                    (px(0.28), py(0.48)),
                    (px(0.34), py(0.66)),
                    (px(0.66), py(0.66)),
                    (px(0.72), py(0.48)),
                ],
                w,
                color,
                false,
            );
            p.draw_line(px(0.50), py(0.66), px(0.50), py(0.84), w, color);
            p.draw_line(px(0.36), py(0.84), px(0.64), py(0.84), w, color);
            if icon == Icon::MicOff {
                p.draw_line(px(0.22), py(0.22), px(0.78), py(0.78), w, color);
            }
        }
        Icon::Power => {
            p.stroke_circle(px(0.50), py(0.54), s * 0.28, w, color);
            p.draw_line(px(0.50), py(0.18), px(0.50), py(0.48), w, color);
        }
        Icon::Plus => {
            p.draw_line(px(0.50), py(0.22), px(0.50), py(0.78), w, color);
            p.draw_line(px(0.22), py(0.50), px(0.78), py(0.50), w, color);
        }
        Icon::Close => {
            p.draw_line(px(0.26), py(0.26), px(0.74), py(0.74), w, color);
            p.draw_line(px(0.74), py(0.26), px(0.26), py(0.74), w, color);
        }
        Icon::Check => {
            p.draw_polyline(
                &[
                    (px(0.22), py(0.52)),
                    (px(0.42), py(0.72)),
                    (px(0.78), py(0.30)),
                ],
                w * 1.15,
                color,
                false,
            );
        }
        Icon::Pin => {
            p.draw_line(px(0.35), py(0.22), px(0.65), py(0.22), w, color);
            p.draw_line(px(0.50), py(0.22), px(0.50), py(0.80), w, color);
            p.draw_line(px(0.30), py(0.52), px(0.70), py(0.52), w, color);
        }
        Icon::Trash => {
            p.draw_line(px(0.22), py(0.26), px(0.78), py(0.26), w, color);
            p.stroke_rounded_rect(
                RectF::new(px(0.28), py(0.26), s * 0.44, s * 0.56),
                s * 0.06,
                w,
                color,
            );
            p.draw_line(px(0.42), py(0.40), px(0.42), py(0.68), w * 0.85, color);
            p.draw_line(px(0.58), py(0.40), px(0.58), py(0.68), w * 0.85, color);
        }
        Icon::Folder => {
            p.draw_polyline(
                &[
                    (px(0.14), py(0.24)),
                    (px(0.42), py(0.24)),
                    (px(0.50), py(0.34)),
                    (px(0.86), py(0.34)),
                    (px(0.86), py(0.78)),
                    (px(0.14), py(0.78)),
                ],
                w,
                color,
                true,
            );
        }
        Icon::File | Icon::Doc => {
            p.stroke_rounded_rect(
                RectF::new(px(0.22), py(0.14), s * 0.56, s * 0.72),
                s * 0.08,
                w,
                color,
            );
            p.draw_line(px(0.34), py(0.42), px(0.66), py(0.42), w, color);
            p.draw_line(px(0.34), py(0.58), px(0.60), py(0.58), w, color);
        }
        Icon::Video => {
            p.stroke_rounded_rect(
                RectF::new(px(0.14), py(0.24), s * 0.52, s * 0.52),
                s * 0.09,
                w,
                color,
            );
            p.draw_polyline(
                &[
                    (px(0.66), py(0.40)),
                    (px(0.86), py(0.28)),
                    (px(0.86), py(0.72)),
                    (px(0.66), py(0.60)),
                ],
                w,
                color,
                true,
            );
        }
        Icon::Camera => {
            p.stroke_rounded_rect(
                RectF::new(px(0.14), py(0.26), s * 0.72, s * 0.54),
                s * 0.10,
                w,
                color,
            );
            p.stroke_circle(px(0.50), py(0.53), s * 0.15, w, color);
        }
        Icon::ChevronRight => {
            p.draw_polyline(
                &[
                    (px(0.36), py(0.24)),
                    (px(0.64), py(0.50)),
                    (px(0.36), py(0.76)),
                ],
                w,
                color,
                false,
            );
        }
        Icon::ChevronLeft => {
            p.draw_polyline(
                &[
                    (px(0.64), py(0.24)),
                    (px(0.36), py(0.50)),
                    (px(0.64), py(0.76)),
                ],
                w,
                color,
                false,
            );
        }
        Icon::ChevronUp => {
            p.draw_polyline(
                &[
                    (px(0.24), py(0.64)),
                    (px(0.50), py(0.36)),
                    (px(0.76), py(0.64)),
                ],
                w,
                color,
                false,
            );
        }
        Icon::Globe => {
            p.stroke_circle(px(0.50), py(0.50), s * 0.34, w, color);
            p.draw_line(px(0.18), py(0.50), px(0.82), py(0.50), w * 0.85, color);
            p.draw_line(px(0.50), py(0.16), px(0.50), py(0.84), w * 0.85, color);
        }
        Icon::Terminal => {
            p.stroke_rounded_rect(
                RectF::new(px(0.14), py(0.20), s * 0.72, s * 0.60),
                s * 0.09,
                w,
                color,
            );
            p.draw_polyline(
                &[
                    (px(0.28), py(0.38)),
                    (px(0.42), py(0.50)),
                    (px(0.28), py(0.62)),
                ],
                w,
                color,
                false,
            );
            p.draw_line(px(0.50), py(0.62), px(0.70), py(0.62), w, color);
        }
        Icon::Timer => {
            p.stroke_circle(px(0.50), py(0.54), s * 0.30, w, color);
            p.draw_line(px(0.40), py(0.16), px(0.60), py(0.16), w, color);
            p.draw_line(px(0.50), py(0.54), px(0.64), py(0.40), w, color);
        }
        Icon::Refresh => {
            p.stroke_circle(px(0.50), py(0.50), s * 0.28, w, color);
            p.fill_polygon(
                &[
                    (px(0.72), py(0.22)),
                    (px(0.84), py(0.42)),
                    (px(0.64), py(0.40)),
                ],
                color,
            );
        }
        Icon::SunCloud | Icon::Rain | Icon::Snow => {
            p.stroke_circle(px(0.36), py(0.36), s * 0.14, w, color);
            p.fill_rounded_rect(
                RectF::new(px(0.24), py(0.46), s * 0.56, s * 0.24),
                s * 0.12,
                color,
            );
            if icon == Icon::Rain {
                p.draw_line(px(0.36), py(0.76), px(0.32), py(0.86), w, color);
                p.draw_line(px(0.54), py(0.76), px(0.50), py(0.86), w, color);
            } else if icon == Icon::Snow {
                p.fill_circle(px(0.38), py(0.80), s * 0.04, color);
                p.fill_circle(px(0.60), py(0.80), s * 0.04, color);
            }
        }
    }
}
