//! Headless high-DPI screenshot gallery generator for visual verification and documentation.

use std::path::{Path, PathBuf};

use crate::app::App;
use crate::config::{Config, Rgba, Shape};
use crate::events::EventSender;
use crate::geometry::{RectF, SizeClass};
use crate::panels::PanelId;
use crate::platform::desktop::DesktopApp;
use crate::popups::PopupKind;
use crate::ui::painter::Painter;

const SCALE: f32 = 2.0;

pub fn render_gallery(out_dir: &Path) -> Result<Vec<PathBuf>, String> {
    std::fs::create_dir_all(out_dir).map_err(|e| format!("mkdir {}: {e}", out_dir.display()))?;
    let mut paths = Vec::new();

    // 1. Closed hanging notch
    paths.push(render_island_shot(
        out_dir,
        "closed.png",
        PanelId::Music,
        SizeClass::Idle,
        |_| {},
    )?);

    // 2. Music tab
    paths.push(render_island_shot(
        out_dir,
        "music.png",
        PanelId::Music,
        SizeClass::Expanded,
        |app| {
            app.panels.music.set_demo_state(
                "Evening over the hills",
                "The Paper Lanterns",
                "Horizon",
            );
        },
    )?);

    // 3. Quick Controls tab
    paths.push(render_island_shot(
        out_dir,
        "controls.png",
        PanelId::Controls,
        SizeClass::Expanded,
        |app| {
            app.panels.controls.set_demo_data();
        },
    )?);

    // 4. Calendar tab
    paths.push(render_island_shot(
        out_dir,
        "calendar.png",
        PanelId::Calendar,
        SizeClass::Expanded,
        |app| {
            app.panels.calendar.set_demo_data();
        },
    )?);

    // 5. Search + Calculator tab
    paths.push(render_island_shot(
        out_dir,
        "search.png",
        PanelId::Search,
        SizeClass::Expanded,
        |app| {
            app.panels.search.set_apps(vec![
                demo_app("firefox", "Firefox", "Web Browser"),
                demo_app("kitty", "Kitty", "Terminal Emulator"),
                demo_app("code", "Visual Studio Code", "Code Editor"),
                demo_app("spotify", "Spotify", "Music Player"),
            ]);
            app.panels.search.query.set_text("24 * 60 + 18");
            app.panels.search.update_results();
        },
    )?);

    // 6. Widgets tab
    paths.push(render_island_shot(
        out_dir,
        "widgets.png",
        PanelId::Widgets,
        SizeClass::Expanded,
        |app| {
            app.panels.widgets.set_demo_data();
        },
    )?);

    // 7. Task Manager tab
    paths.push(render_island_shot(
        out_dir,
        "taskmgr.png",
        PanelId::TaskMgr,
        SizeClass::Expanded,
        |app| {
            app.panels.taskmgr.set_demo_data();
        },
    )?);

    // 8. Clipboard tab
    paths.push(render_island_shot(
        out_dir,
        "clipboard.png",
        PanelId::Clipboard,
        SizeClass::Expanded,
        |app| {
            app.panels.clipboard.set_demo_data();
        },
    )?);

    // 9. Notifications tab
    paths.push(render_island_shot(
        out_dir,
        "notifications.png",
        PanelId::Notifications,
        SizeClass::Expanded,
        |app| {
            app.panels.notifications.set_demo_data();
        },
    )?);

    // 10. File Shelf tab
    paths.push(render_island_shot(
        out_dir,
        "shelf.png",
        PanelId::Shelf,
        SizeClass::Expanded,
        |app| {
            app.panels.shelf.set_demo_data();
        },
    )?);

    // 11. Volume OSD Popup
    paths.push(render_island_shot(
        out_dir,
        "popup.png",
        PanelId::Controls,
        SizeClass::Level,
        |app| {
            app.popups.push(
                PopupKind::Volume {
                    level: 0.68,
                    muted: false,
                },
                false,
            );
        },
    )?);

    // 12. Glass Dock
    paths.push(render_dock_shot(out_dir, "dock.png")?);

    Ok(paths)
}

fn demo_app(id: &str, name: &str, generic: &str) -> DesktopApp {
    DesktopApp {
        id: id.into(),
        name: name.into(),
        generic_name: generic.into(),
        comment: String::new(),
        exec: id.into(),
        icon_name: id.into(),
        icon_path: None,
        startup_wm_class: String::new(),
        terminal: false,
    }
}

fn render_island_shot(
    out_dir: &Path,
    filename: &str,
    panel: PanelId,
    size_class: SizeClass,
    setup: impl FnOnce(&mut App),
) -> Result<PathBuf, String> {
    let mut cfg = Config::default();
    cfg.island.shape = Shape::Hanging;
    let (tx, rx) = EventSender::channel();
    let mut app = App::new(cfg, tx, rx, false);
    app.active_panel = panel;
    app.open = size_class == SizeClass::Expanded;
    setup(&mut app);

    let (iw, ih, _, _, bgra) =
        app.draw_island_frame(SCALE, Some(size_class), Some(("18:44", "Wed 16 Dec")));
    let bg_w = (iw as f32 / SCALE).ceil() + 60.0;
    let bg_h = match size_class {
        SizeClass::Idle | SizeClass::Level => 96.0,
        _ => (ih as f32 / SCALE).ceil() + 26.0,
    };
    let mut canvas = Painter::new((bg_w * SCALE) as u32, (bg_h * SCALE) as u32, SCALE);
    draw_dusk_wallpaper(&mut canvas, bg_w, bg_h);

    let rgba_overlay = bgra_to_straight_rgba(&bgra);
    canvas.draw_image_rounded(
        RectF::new(
            (bg_w - iw as f32 / SCALE) * 0.5,
            0.0,
            iw as f32 / SCALE,
            ih as f32 / SCALE,
        ),
        0.0,
        &rgba_overlay,
        iw,
        ih,
    );

    let dest = out_dir.join(filename);
    canvas.save_png(&dest)?;
    Ok(dest)
}

fn render_dock_shot(out_dir: &Path, filename: &str) -> Result<PathBuf, String> {
    let mut cfg = Config::default();
    cfg.dock.enabled = true;
    let (tx, rx) = EventSender::channel();
    let mut app = App::new(cfg, tx, rx, false);
    app.dock.set_demo_items();

    let dw = app.dock.surface_width_dip(&app.cfg.dock);
    let dh = app.dock.surface_height_dip(&app.cfg.dock);
    let mut dp = Painter::new((dw * SCALE) as u32, (dh * SCALE) as u32, SCALE);
    let theme = app.cfg.theme_colors();
    app.dock.draw(
        &mut dp,
        RectF::new(0.0, 0.0, dw, dh),
        &app.cfg.dock,
        &theme,
        Some(("18:44", "16-12-2026")),
    );
    let dock_rgba = bgra_to_straight_rgba(&dp.to_bgra_premul());

    let bg_w = dw + 60.0;
    let bg_h = dh + 32.0;
    let mut canvas = Painter::new((bg_w * SCALE) as u32, (bg_h * SCALE) as u32, SCALE);
    draw_dusk_wallpaper(&mut canvas, bg_w, bg_h);
    canvas.draw_image_rounded(
        RectF::new(30.0, 16.0, dw, dh),
        0.0,
        &dock_rgba,
        dp.pixmap.width(),
        dp.pixmap.height(),
    );

    let dest = out_dir.join(filename);
    canvas.save_png(&dest)?;
    Ok(dest)
}

fn draw_dusk_wallpaper(p: &mut Painter, w: f32, h: f32) {
    p.fill_diagonal_gradient(
        RectF::new(0.0, 0.0, w, h),
        Rgba(48, 36, 86, 255),
        Rgba(104, 62, 114, 255),
        Rgba(214, 134, 146, 255),
    );
    // Subtle rolling hill silhouette at the bottom
    let mut pts = Vec::with_capacity(44);
    pts.push((0.0, h));
    for i in 0..=40 {
        let fx = i as f32 / 40.0;
        let x = fx * w;
        let y = h - 18.0 - 10.0 * (fx * 4.5 + 0.6).sin();
        pts.push((x, y));
    }
    pts.push((w, h));
    p.fill_polygon(&pts, Rgba(34, 24, 58, 120));
}

fn bgra_to_straight_rgba(bgra: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; bgra.len()];
    for (s, d) in bgra
        .as_chunks::<4>()
        .0
        .iter()
        .zip(out.as_chunks_mut::<4>().0.iter_mut())
    {
        let a = s[3];
        if a == 0 {
            continue;
        }
        if a == 255 {
            d[0] = s[2];
            d[1] = s[1];
            d[2] = s[0];
            d[3] = 255;
        } else {
            let af = 255.0 / f32::from(a);
            d[0] = (f32::from(s[2]) * af).round().min(255.0) as u8;
            d[1] = (f32::from(s[1]) * af).round().min(255.0) as u8;
            d[2] = (f32::from(s[0]) * af).round().min(255.0) as u8;
            d[3] = a;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gallery_renders_non_empty_valid_pngs() {
        let dir = std::env::temp_dir().join(format!("linux_perch_shots_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let paths = render_gallery(&dir).expect("render gallery");
        assert_eq!(paths.len(), 12);
        for path in &paths {
            let meta = std::fs::metadata(path).expect("shot file exists");
            assert!(
                meta.len() > 2000,
                "{} is too small: {}",
                path.display(),
                meta.len()
            );
            let decoded = image::open(path).expect("valid png");
            assert!(decoded.width() >= 200);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
