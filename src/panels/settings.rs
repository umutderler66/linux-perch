//! Settings tab: interactive in-island preferences saved directly to `config.toml`.

use crate::config::{self, DockEdge, IdleMode, Rgba, Shape, THEME_PRESETS, ThemeColors};
use crate::geometry::RectF;
use crate::i18n::{self, Lang};
use crate::panels::{Panel, PanelCtx, PanelId};
use crate::platform::desktop;
use crate::ui::hit::{Action, HitRegion};
use crate::ui::painter::{FontWeight, Painter, TextAlign};

#[derive(Default)]
pub struct SettingsPanel {
    pub section: usize, // 0: General, 1: Appearance, 2: Tabs, 3: Dock, 4: About
}

impl Panel for SettingsPanel {
    fn id(&self) -> PanelId {
        PanelId::Settings
    }

    fn draw(
        &mut self,
        p: &mut Painter,
        area: RectF,
        theme: &ThemeColors,
        lang: Lang,
        hits: &mut Vec<HitRegion>,
    ) {
        let nav_w = 114.0;
        let nav_items = [
            i18n::t(lang, "set.general"),
            i18n::t(lang, "set.appearance"),
            i18n::t(lang, "set.tabs"),
            i18n::t(lang, "set.dock"),
            i18n::t(lang, "set.about"),
        ];

        for (i, label) in nav_items.into_iter().enumerate() {
            let r = RectF::new(area.x, area.y + i as f32 * 32.0, nav_w, 27.0);
            let active = self.section == i;
            p.fill_rounded_rect(r, 8.0, if active { theme.accent } else { theme.card_bg });
            p.draw_text(
                RectF::new(r.x + 10.0, r.y + 3.0, r.w - 20.0, 21.0),
                label,
                11.5,
                FontWeight::SemiBold,
                if active {
                    Rgba(16, 18, 24, 255)
                } else {
                    theme.text
                },
                TextAlign::Left,
            );
            hits.push(HitRegion::new(r, Action::SettingsSection(i)));
        }

        let body = RectF::new(area.x + nav_w + 14.0, area.y, area.w - nav_w - 14.0, area.h);
        p.fill_rounded_rect(body, 13.0, theme.card_bg);
        p.stroke_rounded_rect(body, 13.0, 1.0, theme.border);
        let inner = body.inset(12.0);

        match self.section {
            0 => draw_general(p, inner, theme, lang, hits),
            1 => draw_appearance(p, inner, theme, lang, hits),
            2 => draw_tabs_note(p, inner, theme, hits),
            3 => draw_dock(p, inner, theme, lang, hits),
            _ => draw_about(p, inner, theme, lang),
        }
    }

    fn on_action(&mut self, action: &Action, ctx: &mut PanelCtx) -> bool {
        match action {
            Action::SettingsSection(s) => {
                self.section = *s;
                true
            }
            Action::SettingsSetLang(l) => {
                ctx.cfg.general.language = l.clone();
                let _ = config::save_config(ctx.cfg);
                true
            }
            Action::SettingsToggleAutostart => {
                ctx.cfg.general.autostart = !ctx.cfg.general.autostart;
                if ctx.cfg.general.autostart {
                    let _ = desktop::install_autostart();
                } else {
                    let _ = desktop::uninstall_autostart();
                }
                let _ = config::save_config(ctx.cfg);
                true
            }
            Action::SettingsToggleSyncedLyrics => {
                ctx.cfg.music.synced_lyrics = !ctx.cfg.music.synced_lyrics;
                let _ = config::save_config(ctx.cfg);
                true
            }
            Action::SettingsSetShape(s) => {
                ctx.cfg.island.shape = *s;
                let _ = config::save_config(ctx.cfg);
                true
            }
            Action::SettingsSetTheme(t) => {
                ctx.cfg.theme.preset = t.clone();
                let _ = config::save_config(ctx.cfg);
                true
            }
            Action::SettingsSetOpacity(pct) => {
                ctx.cfg.island.opacity = Some(pct.clamp(20.0, 100.0));
                let _ = config::save_config(ctx.cfg);
                true
            }
            Action::SettingsSetIdle(mode) => {
                ctx.cfg.island.idle = *mode;
                let _ = config::save_config(ctx.cfg);
                true
            }
            Action::SettingsTogglePanel(id) => {
                let name = id.config_name().to_string();
                if let Some(pos) = ctx.cfg.panels.iter().position(|p| p == &name) {
                    if ctx.cfg.panels.len() > 1 {
                        ctx.cfg.panels.remove(pos);
                    }
                } else {
                    ctx.cfg.panels.push(name);
                }
                let _ = config::save_config(ctx.cfg);
                true
            }
            Action::SettingsToggleDock => {
                ctx.cfg.dock.enabled = !ctx.cfg.dock.enabled;
                let _ = config::save_config(ctx.cfg);
                true
            }
            Action::SettingsSetDockEdge(edge) => {
                ctx.cfg.dock.edge = *edge;
                let _ = config::save_config(ctx.cfg);
                true
            }
            Action::SettingsToggleDockFloating => {
                ctx.cfg.dock.floating = !ctx.cfg.dock.floating;
                let _ = config::save_config(ctx.cfg);
                true
            }
            _ => false,
        }
    }
}

fn draw_general(
    p: &mut Painter,
    inner: RectF,
    theme: &ThemeColors,
    lang: Lang,
    hits: &mut Vec<HitRegion>,
) {
    p.draw_text(
        RectF::new(inner.x, inner.y, 140.0, 22.0),
        i18n::t(lang, "set.language"),
        12.0,
        FontWeight::SemiBold,
        theme.text,
        TextAlign::Left,
    );
    for (i, (code, label)) in [("auto", "Auto"), ("en", "English"), ("tr", "Türkçe")]
        .into_iter()
        .enumerate()
    {
        let r = RectF::new(inner.x + i as f32 * 88.0, inner.y + 26.0, 80.0, 26.0);
        p.fill_rounded_rect(r, 8.0, theme.card_hover);
        p.draw_text(
            r,
            label,
            11.0,
            FontWeight::SemiBold,
            theme.text,
            TextAlign::Center,
        );
        hits.push(HitRegion::new(r, Action::SettingsSetLang(code.to_string())));
    }

    let auto_r = RectF::new(inner.x, inner.y + 68.0, inner.w, 30.0);
    p.fill_rounded_rect(auto_r, 8.0, theme.card_hover.scale_alpha(0.65));
    p.draw_text(
        RectF::new(auto_r.x + 10.0, auto_r.y + 5.0, auto_r.w - 20.0, 20.0),
        i18n::t(lang, "set.autostart"),
        11.5,
        FontWeight::Medium,
        theme.text,
        TextAlign::Left,
    );
    hits.push(HitRegion::new(auto_r, Action::SettingsToggleAutostart));

    let lyr_r = RectF::new(inner.x, inner.y + 108.0, inner.w, 30.0);
    p.fill_rounded_rect(lyr_r, 8.0, theme.card_hover.scale_alpha(0.65));
    p.draw_text(
        RectF::new(lyr_r.x + 10.0, lyr_r.y + 5.0, lyr_r.w - 20.0, 20.0),
        "LRCLIB Synced Lyrics",
        11.5,
        FontWeight::Medium,
        theme.text,
        TextAlign::Left,
    );
    hits.push(HitRegion::new(lyr_r, Action::SettingsToggleSyncedLyrics));
}

fn draw_appearance(
    p: &mut Painter,
    inner: RectF,
    theme: &ThemeColors,
    lang: Lang,
    hits: &mut Vec<HitRegion>,
) {
    p.draw_text(
        RectF::new(inner.x, inner.y, inner.w, 20.0),
        i18n::t(lang, "set.shape"),
        11.5,
        FontWeight::SemiBold,
        theme.subtext,
        TextAlign::Left,
    );
    let hang_r = RectF::new(inner.x, inner.y + 22.0, 140.0, 26.0);
    let float_r = RectF::new(hang_r.right() + 8.0, inner.y + 22.0, 140.0, 26.0);
    p.fill_rounded_rect(hang_r, 8.0, theme.card_hover);
    p.fill_rounded_rect(float_r, 8.0, theme.card_hover);
    p.draw_text(
        hang_r,
        i18n::t(lang, "set.shape_hanging"),
        11.0,
        FontWeight::SemiBold,
        theme.text,
        TextAlign::Center,
    );
    p.draw_text(
        float_r,
        i18n::t(lang, "set.shape_floating"),
        11.0,
        FontWeight::SemiBold,
        theme.text,
        TextAlign::Center,
    );
    hits.push(HitRegion::new(
        hang_r,
        Action::SettingsSetShape(Shape::Hanging),
    ));
    hits.push(HitRegion::new(
        float_r,
        Action::SettingsSetShape(Shape::Floating),
    ));

    p.draw_text(
        RectF::new(inner.x, inner.y + 58.0, inner.w, 18.0),
        i18n::t(lang, "set.theme"),
        11.5,
        FontWeight::SemiBold,
        theme.subtext,
        TextAlign::Left,
    );
    for (i, preset) in THEME_PRESETS.iter().enumerate() {
        let col = i % 4;
        let row = i / 4;
        let r = RectF::new(
            inner.x + col as f32 * 92.0,
            inner.y + 80.0 + row as f32 * 28.0,
            84.0,
            23.0,
        );
        p.fill_rounded_rect(r, 7.0, theme.card_hover);
        p.draw_text(
            r,
            preset,
            10.5,
            FontWeight::Medium,
            theme.text,
            TextAlign::Center,
        );
        hits.push(HitRegion::new(
            r,
            Action::SettingsSetTheme((*preset).to_string()),
        ));
    }

    p.draw_text(
        RectF::new(inner.x, inner.y + 142.0, inner.w, 18.0),
        i18n::t(lang, "set.idle"),
        11.0,
        FontWeight::SemiBold,
        theme.subtext,
        TextAlign::Left,
    );
    for (i, (m, lbl)) in [
        (IdleMode::Clock, "Clock"),
        (IdleMode::Line, "Line"),
        (IdleMode::Pill, "Pill"),
        (IdleMode::Hidden, "Hidden"),
    ]
    .into_iter()
    .enumerate()
    {
        let r = RectF::new(inner.x + i as f32 * 82.0, inner.y + 162.0, 76.0, 22.0);
        p.fill_rounded_rect(r, 6.0, theme.card_hover);
        p.draw_text(
            r,
            lbl,
            10.5,
            FontWeight::Medium,
            theme.text,
            TextAlign::Center,
        );
        hits.push(HitRegion::new(r, Action::SettingsSetIdle(m)));
    }
}

fn draw_tabs_note(p: &mut Painter, inner: RectF, theme: &ThemeColors, hits: &mut Vec<HitRegion>) {
    for (i, id) in PanelId::TABS.iter().enumerate() {
        let col = i % 3;
        let row = i / 3;
        let r = RectF::new(
            inner.x + col as f32 * 124.0,
            inner.y + row as f32 * 34.0,
            116.0,
            28.0,
        );
        p.fill_rounded_rect(r, 7.0, theme.card_hover);
        p.draw_text(
            r,
            id.config_name(),
            11.0,
            FontWeight::Medium,
            theme.text,
            TextAlign::Center,
        );
        hits.push(HitRegion::new(r, Action::SettingsTogglePanel(*id)));
    }
}

fn draw_dock(
    p: &mut Painter,
    inner: RectF,
    theme: &ThemeColors,
    lang: Lang,
    hits: &mut Vec<HitRegion>,
) {
    let toggle_r = RectF::new(inner.x, inner.y, 170.0, 30.0);
    p.fill_rounded_rect(toggle_r, 8.0, theme.accent);
    p.draw_text(
        toggle_r,
        i18n::t(lang, "set.dock_enable"),
        11.5,
        FontWeight::Bold,
        Rgba(16, 18, 24, 255),
        TextAlign::Center,
    );
    hits.push(HitRegion::new(toggle_r, Action::SettingsToggleDock));

    let float_r = RectF::new(toggle_r.right() + 10.0, inner.y, 140.0, 30.0);
    p.fill_rounded_rect(float_r, 8.0, theme.card_hover);
    p.draw_text(
        float_r,
        i18n::t(lang, "set.dock_floating"),
        11.0,
        FontWeight::SemiBold,
        theme.text,
        TextAlign::Center,
    );
    hits.push(HitRegion::new(float_r, Action::SettingsToggleDockFloating));

    p.draw_text(
        RectF::new(inner.x, inner.y + 46.0, inner.w, 18.0),
        i18n::t(lang, "set.dock_edge"),
        11.5,
        FontWeight::SemiBold,
        theme.subtext,
        TextAlign::Left,
    );
    for (i, (edge, lbl)) in [
        (DockEdge::Bottom, "Bottom"),
        (DockEdge::Top, "Top"),
        (DockEdge::Left, "Left"),
        (DockEdge::Right, "Right"),
    ]
    .into_iter()
    .enumerate()
    {
        let r = RectF::new(inner.x + i as f32 * 86.0, inner.y + 70.0, 78.0, 26.0);
        p.fill_rounded_rect(r, 7.0, theme.card_hover);
        p.draw_text(
            r,
            lbl,
            11.0,
            FontWeight::Medium,
            theme.text,
            TextAlign::Center,
        );
        hits.push(HitRegion::new(r, Action::SettingsSetDockEdge(edge)));
    }
}

fn draw_about(p: &mut Painter, inner: RectF, theme: &ThemeColors, lang: Lang) {
    p.draw_text(
        RectF::new(inner.x, inner.y, inner.w, 24.0),
        &format!("linux-perch v{}", env!("CARGO_PKG_VERSION")),
        16.0,
        FontWeight::Bold,
        theme.text,
        TextAlign::Left,
    );
    p.draw_text(
        RectF::new(inner.x, inner.y + 28.0, inner.w, 20.0),
        "Pure-Rust Dynamic Island & Glass Dock for Linux (Wayland + X11)",
        11.5,
        FontWeight::Regular,
        theme.subtext,
        TextAlign::Left,
    );
    p.draw_text(
        RectF::new(inner.x, inner.y + 62.0, inner.w, 18.0),
        i18n::t(lang, "set.data_dir"),
        11.0,
        FontWeight::SemiBold,
        theme.accent,
        TextAlign::Left,
    );
    p.draw_text(
        RectF::new(inner.x, inner.y + 84.0, inner.w, 20.0),
        &config::config_path().display().to_string(),
        10.5,
        FontWeight::Regular,
        theme.subtext,
        TextAlign::Left,
    );
    p.draw_text(
        RectF::new(inner.x, inner.y + 114.0, inner.w, 20.0),
        "MIT License • Inspired by Rover1218/PixelPerch",
        10.5,
        FontWeight::Regular,
        theme.subtext,
        TextAlign::Left,
    );
}
