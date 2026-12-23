//! Settings tab: interactive in-island preferences with active state indicators saved directly to `config.toml`.

use crate::config::{
    self, Config, DockEdge, DockHide, IdleMode, Rgba, Shape, THEME_PRESETS, ThemeColors,
};
use crate::events::AppEvent;
use crate::geometry::RectF;
use crate::i18n::{self, Lang};
use crate::panels::{Panel, PanelCtx, PanelId};
use crate::platform::desktop;
use crate::ui::hit::{Action, HitRegion};
use crate::ui::painter::{FontWeight, Painter, TextAlign};

pub const ISSUES_URL: &str = "https://github.com/umutderler66/linux-perch/issues/new/choose";

#[derive(Clone, Debug)]
pub struct SettingsSnapshot {
    pub language: String,
    pub autostart: bool,
    pub synced_lyrics: bool,
    pub shape: Shape,
    pub theme_preset: String,
    pub opacity: Option<f32>,
    pub idle: IdleMode,
    pub enabled_panels: Vec<String>,
    pub dock_enabled: bool,
    pub dock_floating: bool,
    pub dock_edge: DockEdge,
    pub dock_hide: DockHide,
    pub hide_system_bar: bool,
    pub suppress_system_popups: bool,
}

impl Default for SettingsSnapshot {
    fn default() -> Self {
        Self::from_cfg(&Config::default())
    }
}

impl SettingsSnapshot {
    pub fn from_cfg(cfg: &Config) -> Self {
        Self {
            language: cfg.general.language.clone(),
            autostart: cfg.general.autostart,
            synced_lyrics: cfg.music.synced_lyrics,
            shape: cfg.island.shape,
            theme_preset: cfg.theme.preset.clone(),
            opacity: cfg.island.opacity,
            idle: cfg.island.idle,
            enabled_panels: cfg.panels.clone(),
            dock_enabled: cfg.dock.enabled,
            dock_floating: cfg.dock.floating,
            dock_edge: cfg.dock.edge,
            dock_hide: cfg.dock.hide,
            hide_system_bar: cfg.dock.hide_system_bar,
            suppress_system_popups: cfg.notifications.suppress_system_popups,
        }
    }
}

#[derive(Default)]
pub struct SettingsPanel {
    pub section: usize, // 0: General, 1: Appearance, 2: Tabs, 3: Dock, 4: About
    pub snap: SettingsSnapshot,
}

impl SettingsPanel {
    pub fn sync_from_config(&mut self, cfg: &Config) {
        self.snap = SettingsSnapshot::from_cfg(cfg);
    }
}

impl Panel for SettingsPanel {
    fn id(&self) -> PanelId {
        PanelId::Settings
    }

    fn on_open(&mut self, ctx: &mut PanelCtx) {
        self.sync_from_config(ctx.cfg);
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
            0 => draw_general(p, inner, theme, lang, &self.snap, hits),
            1 => draw_appearance(p, inner, theme, lang, &self.snap, hits),
            2 => draw_tabs_note(p, inner, theme, &self.snap, hits),
            3 => draw_dock(p, inner, theme, lang, &self.snap, hits),
            _ => draw_about(p, inner, theme, lang, hits),
        }
    }

    fn on_action(&mut self, action: &Action, ctx: &mut PanelCtx) -> bool {
        match action {
            Action::SettingsSection(s) => {
                self.section = *s;
                self.sync_from_config(ctx.cfg);
                true
            }
            Action::SettingsSetLang(l) => {
                ctx.cfg.general.language = l.clone();
                self.sync_from_config(ctx.cfg);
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
                self.sync_from_config(ctx.cfg);
                let _ = config::save_config(ctx.cfg);
                true
            }
            Action::SettingsToggleSyncedLyrics => {
                ctx.cfg.music.synced_lyrics = !ctx.cfg.music.synced_lyrics;
                self.sync_from_config(ctx.cfg);
                let _ = config::save_config(ctx.cfg);
                true
            }
            Action::SettingsToggleSuppressSysNotif => {
                ctx.cfg.notifications.suppress_system_popups =
                    !ctx.cfg.notifications.suppress_system_popups;
                self.sync_from_config(ctx.cfg);
                let _ = config::save_config(ctx.cfg);
                ctx.tx.send(AppEvent::SyncSystemNotifications(
                    ctx.cfg.should_suppress_system_notifications(),
                ));
                true
            }
            Action::SettingsSetShape(s) => {
                ctx.cfg.island.shape = *s;
                self.sync_from_config(ctx.cfg);
                let _ = config::save_config(ctx.cfg);
                true
            }
            Action::SettingsSetTheme(t) => {
                ctx.cfg.theme.preset = t.clone();
                self.sync_from_config(ctx.cfg);
                let _ = config::save_config(ctx.cfg);
                true
            }
            Action::SettingsSetOpacity(pct) => {
                ctx.cfg.island.opacity = Some(pct.clamp(20.0, 100.0));
                self.sync_from_config(ctx.cfg);
                let _ = config::save_config(ctx.cfg);
                true
            }
            Action::SettingsSetIdle(mode) => {
                ctx.cfg.island.idle = *mode;
                self.sync_from_config(ctx.cfg);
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
                self.sync_from_config(ctx.cfg);
                let _ = config::save_config(ctx.cfg);
                true
            }
            Action::SettingsToggleDock => {
                ctx.cfg.dock.enabled = !ctx.cfg.dock.enabled;
                self.sync_from_config(ctx.cfg);
                let _ = config::save_config(ctx.cfg);
                ctx.tx.send(AppEvent::SyncSystemBar(
                    ctx.cfg.dock.enabled && ctx.cfg.dock.hide_system_bar,
                ));
                true
            }
            Action::SettingsSetDockEdge(edge) => {
                ctx.cfg.dock.edge = *edge;
                self.sync_from_config(ctx.cfg);
                let _ = config::save_config(ctx.cfg);
                true
            }
            Action::SettingsToggleDockFloating => {
                ctx.cfg.dock.floating = !ctx.cfg.dock.floating;
                self.sync_from_config(ctx.cfg);
                let _ = config::save_config(ctx.cfg);
                true
            }
            Action::SettingsToggleHideSystemBar => {
                ctx.cfg.dock.hide_system_bar = !ctx.cfg.dock.hide_system_bar;
                self.sync_from_config(ctx.cfg);
                let _ = config::save_config(ctx.cfg);
                ctx.tx.send(AppEvent::SyncSystemBar(
                    ctx.cfg.dock.enabled && ctx.cfg.dock.hide_system_bar,
                ));
                true
            }
            Action::SettingsSetDockHide(hide) => {
                ctx.cfg.dock.hide = *hide;
                self.sync_from_config(ctx.cfg);
                let _ = config::save_config(ctx.cfg);
                true
            }
            Action::SettingsReportIssue => {
                desktop::open_target(ISSUES_URL);
                true
            }
            _ => false,
        }
    }
}

fn draw_pill_btn(
    p: &mut Painter,
    rect: RectF,
    label: &str,
    active: bool,
    size: f32,
    theme: &ThemeColors,
) {
    p.fill_rounded_rect(
        rect,
        7.0,
        if active {
            theme.accent
        } else {
            theme.card_hover
        },
    );
    p.draw_text(
        rect,
        label,
        size,
        FontWeight::SemiBold,
        if active {
            Rgba(16, 18, 24, 255)
        } else {
            theme.text
        },
        TextAlign::Center,
    );
}

fn draw_toggle_row(
    p: &mut Painter,
    rect: RectF,
    label: &str,
    on: bool,
    theme: &ThemeColors,
    lang: Lang,
) {
    let y_off = ((rect.h - 20.0) * 0.5).max(2.0);
    p.fill_rounded_rect(rect, 8.0, theme.card_hover.scale_alpha(0.65));
    p.draw_text(
        RectF::new(rect.x + 10.0, rect.y + y_off, rect.w - 72.0, 20.0),
        label,
        11.5,
        FontWeight::Medium,
        theme.text,
        TextAlign::Left,
    );
    let badge = RectF::new(rect.right() - 56.0, rect.y + y_off, 48.0, 20.0);
    p.fill_rounded_rect(badge, 6.0, if on { theme.accent } else { theme.card_bg });
    p.draw_text(
        badge,
        if on {
            i18n::t(lang, "ctrl.on")
        } else {
            i18n::t(lang, "ctrl.off")
        },
        10.0,
        FontWeight::Bold,
        if on {
            Rgba(16, 18, 24, 255)
        } else {
            theme.subtext
        },
        TextAlign::Center,
    );
}

fn draw_general(
    p: &mut Painter,
    inner: RectF,
    theme: &ThemeColors,
    lang: Lang,
    snap: &SettingsSnapshot,
    hits: &mut Vec<HitRegion>,
) {
    p.draw_text(
        RectF::new(inner.x, inner.y, 140.0, 18.0),
        i18n::t(lang, "set.language"),
        11.5,
        FontWeight::SemiBold,
        theme.text,
        TextAlign::Left,
    );
    for (i, (code, label)) in [("auto", "Auto"), ("en", "English"), ("tr", "Türkçe")]
        .into_iter()
        .enumerate()
    {
        let r = RectF::new(inner.x + i as f32 * 88.0, inner.y + 22.0, 80.0, 24.0);
        let active = snap.language.eq_ignore_ascii_case(code);
        draw_pill_btn(p, r, label, active, 11.0, theme);
        hits.push(HitRegion::new(r, Action::SettingsSetLang(code.to_string())));
    }

    let auto_r = RectF::new(inner.x, inner.y + 54.0, inner.w, 28.0);
    draw_toggle_row(
        p,
        auto_r,
        i18n::t(lang, "set.autostart"),
        snap.autostart,
        theme,
        lang,
    );
    hits.push(HitRegion::new(auto_r, Action::SettingsToggleAutostart));

    let notif_r = RectF::new(inner.x, inner.y + 88.0, inner.w, 28.0);
    if notif_r.bottom() <= inner.bottom() + 2.0 {
        draw_toggle_row(
            p,
            notif_r,
            i18n::t(lang, "set.suppress_sys_notif"),
            snap.suppress_system_popups,
            theme,
            lang,
        );
        hits.push(HitRegion::new(
            notif_r,
            Action::SettingsToggleSuppressSysNotif,
        ));
    }

    let lyr_r = RectF::new(inner.x, inner.y + 122.0, inner.w, 28.0);
    if lyr_r.bottom() <= inner.bottom() + 2.0 {
        draw_toggle_row(
            p,
            lyr_r,
            "LRCLIB Synced Lyrics",
            snap.synced_lyrics,
            theme,
            lang,
        );
        hits.push(HitRegion::new(lyr_r, Action::SettingsToggleSyncedLyrics));
    }

    let dock_r = RectF::new(inner.x, inner.y + 156.0, inner.w, 28.0);
    if dock_r.bottom() <= inner.bottom() + 2.0 {
        draw_toggle_row(
            p,
            dock_r,
            i18n::t(lang, "set.dock_enable"),
            snap.dock_enabled,
            theme,
            lang,
        );
        hits.push(HitRegion::new(dock_r, Action::SettingsToggleDock));
    }
}

fn draw_appearance(
    p: &mut Painter,
    inner: RectF,
    theme: &ThemeColors,
    lang: Lang,
    snap: &SettingsSnapshot,
    hits: &mut Vec<HitRegion>,
) {
    p.draw_text(
        RectF::new(inner.x, inner.y, inner.w, 18.0),
        i18n::t(lang, "set.shape"),
        11.0,
        FontWeight::SemiBold,
        theme.subtext,
        TextAlign::Left,
    );
    let hang_r = RectF::new(inner.x, inner.y + 20.0, 140.0, 24.0);
    let float_r = RectF::new(hang_r.right() + 8.0, inner.y + 20.0, 140.0, 24.0);
    draw_pill_btn(
        p,
        hang_r,
        i18n::t(lang, "set.shape_hanging"),
        snap.shape == Shape::Hanging,
        10.5,
        theme,
    );
    draw_pill_btn(
        p,
        float_r,
        i18n::t(lang, "set.shape_floating"),
        snap.shape == Shape::Floating,
        10.5,
        theme,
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
        RectF::new(inner.x, inner.y + 50.0, inner.w, 16.0),
        i18n::t(lang, "set.theme"),
        11.0,
        FontWeight::SemiBold,
        theme.subtext,
        TextAlign::Left,
    );
    for (i, preset) in THEME_PRESETS.iter().enumerate() {
        let col = i % 4;
        let row = i / 4;
        let r = RectF::new(
            inner.x + col as f32 * 92.0,
            inner.y + 68.0 + row as f32 * 25.0,
            84.0,
            21.0,
        );
        if r.bottom() > inner.bottom() + 2.0 {
            continue;
        }
        let active = snap.theme_preset.eq_ignore_ascii_case(preset);
        draw_pill_btn(p, r, preset, active, 10.0, theme);
        hits.push(HitRegion::new(
            r,
            Action::SettingsSetTheme((*preset).to_string()),
        ));
    }

    if inner.y + 160.0 <= inner.bottom() + 2.0 {
        p.draw_text(
            RectF::new(inner.x, inner.y + 122.0, 180.0, 16.0),
            i18n::t(lang, "set.idle"),
            10.5,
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
            let r = RectF::new(inner.x + i as f32 * 82.0, inner.y + 140.0, 76.0, 20.0);
            draw_pill_btn(p, r, lbl, snap.idle == m, 10.0, theme);
            hits.push(HitRegion::new(r, Action::SettingsSetIdle(m)));
        }
    }

    if inner.y + 186.0 <= inner.bottom() + 2.0 {
        p.draw_text(
            RectF::new(inner.x, inner.y + 166.0, 90.0, 20.0),
            i18n::t(lang, "set.opacity"),
            10.5,
            FontWeight::SemiBold,
            theme.subtext,
            TextAlign::Left,
        );
        for (i, pct) in [60.0f32, 80.0, 90.0, 100.0].into_iter().enumerate() {
            let r = RectF::new(
                inner.x + 92.0 + i as f32 * 56.0,
                inner.y + 166.0,
                50.0,
                20.0,
            );
            let active = snap.opacity.is_some_and(|o| (o - pct).abs() < 2.0);
            draw_pill_btn(p, r, &format!("{pct:.0}%"), active, 10.0, theme);
            hits.push(HitRegion::new(r, Action::SettingsSetOpacity(pct)));
        }
    }
}

fn draw_tabs_note(
    p: &mut Painter,
    inner: RectF,
    theme: &ThemeColors,
    snap: &SettingsSnapshot,
    hits: &mut Vec<HitRegion>,
) {
    for (i, id) in PanelId::TABS.iter().enumerate() {
        let col = i % 3;
        let row = i / 3;
        let r = RectF::new(
            inner.x + col as f32 * 124.0,
            inner.y + row as f32 * 34.0,
            116.0,
            28.0,
        );
        if r.bottom() > inner.bottom() + 2.0 {
            continue;
        }
        let enabled = snap.enabled_panels.iter().any(|n| n == id.config_name());
        p.fill_rounded_rect(
            r,
            7.0,
            if enabled {
                theme.accent.scale_alpha(0.30)
            } else {
                theme.card_bg
            },
        );
        if enabled {
            p.stroke_rounded_rect(r, 7.0, 1.0, theme.accent.scale_alpha(0.65));
        }
        p.draw_text(
            r,
            id.config_name(),
            11.0,
            FontWeight::Medium,
            if enabled { theme.text } else { theme.subtext },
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
    snap: &SettingsSnapshot,
    hits: &mut Vec<HitRegion>,
) {
    let half_w = ((inner.w - 8.0) * 0.5).max(120.0);
    let toggle_r = RectF::new(inner.x, inner.y, half_w, 28.0);
    draw_toggle_row(
        p,
        toggle_r,
        i18n::t(lang, "set.dock_enable"),
        snap.dock_enabled,
        theme,
        lang,
    );
    hits.push(HitRegion::new(toggle_r, Action::SettingsToggleDock));

    let float_r = RectF::new(
        toggle_r.right() + 8.0,
        inner.y,
        (inner.w - half_w - 8.0).max(120.0),
        28.0,
    );
    draw_toggle_row(
        p,
        float_r,
        i18n::t(lang, "set.dock_floating"),
        snap.dock_floating,
        theme,
        lang,
    );
    hits.push(HitRegion::new(float_r, Action::SettingsToggleDockFloating));

    let sysbar_r = RectF::new(inner.x, inner.y + 36.0, inner.w, 28.0);
    draw_toggle_row(
        p,
        sysbar_r,
        i18n::t(lang, "set.hide_sysbar"),
        snap.hide_system_bar,
        theme,
        lang,
    );
    hits.push(HitRegion::new(
        sysbar_r,
        Action::SettingsToggleHideSystemBar,
    ));

    if inner.y + 116.0 <= inner.bottom() + 2.0 {
        p.draw_text(
            RectF::new(inner.x, inner.y + 72.0, inner.w, 16.0),
            i18n::t(lang, "set.dock_edge"),
            11.0,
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
            let r = RectF::new(inner.x + i as f32 * 86.0, inner.y + 92.0, 78.0, 24.0);
            draw_pill_btn(p, r, lbl, snap.dock_edge == edge, 10.5, theme);
            hits.push(HitRegion::new(r, Action::SettingsSetDockEdge(edge)));
        }
    }

    if inner.y + 170.0 <= inner.bottom() + 2.0 {
        p.draw_text(
            RectF::new(inner.x, inner.y + 126.0, inner.w, 16.0),
            i18n::t(lang, "set.dock_hide"),
            11.0,
            FontWeight::SemiBold,
            theme.subtext,
            TextAlign::Left,
        );
        for (i, (hide_m, lbl)) in [
            (DockHide::Never, "Never"),
            (DockHide::OnMaximize, "On Max"),
            (DockHide::Auto, "Auto"),
        ]
        .into_iter()
        .enumerate()
        {
            let r = RectF::new(inner.x + i as f32 * 64.0, inner.y + 146.0, 60.0, 24.0);
            draw_pill_btn(p, r, lbl, snap.dock_hide == hide_m, 10.0, theme);
            hits.push(HitRegion::new(r, Action::SettingsSetDockHide(hide_m)));
        }
        let import_x = inner.x + 196.0;
        let import_w = (inner.right() - import_x).max(96.0);
        let import_r = RectF::new(import_x, inner.y + 146.0, import_w, 24.0);
        draw_pill_btn(
            p,
            import_r,
            i18n::t(lang, "set.dock_import"),
            false,
            10.0,
            theme,
        );
        hits.push(HitRegion::new(import_r, Action::SettingsImportSystemPins));
    }
}

fn draw_about(
    p: &mut Painter,
    inner: RectF,
    theme: &ThemeColors,
    lang: Lang,
    hits: &mut Vec<HitRegion>,
) {
    p.draw_text(
        RectF::new(inner.x, inner.y, inner.w, 22.0),
        &format!("linux-perch v{}", env!("CARGO_PKG_VERSION")),
        16.0,
        FontWeight::Bold,
        theme.text,
        TextAlign::Left,
    );
    p.draw_text(
        RectF::new(inner.x, inner.y + 24.0, inner.w, 18.0),
        "Pure-Rust Dynamic Island & Glass Dock for Linux (Wayland + X11)",
        11.0,
        FontWeight::Regular,
        theme.subtext,
        TextAlign::Left,
    );
    p.draw_text(
        RectF::new(inner.x, inner.y + 48.0, inner.w, 16.0),
        i18n::t(lang, "set.developer"),
        11.0,
        FontWeight::SemiBold,
        theme.accent,
        TextAlign::Left,
    );
    p.draw_text(
        RectF::new(inner.x, inner.y + 66.0, inner.w, 18.0),
        "umutderler66  •  github.com/umutderler66/linux-perch",
        11.5,
        FontWeight::Medium,
        theme.text,
        TextAlign::Left,
    );
    if inner.y + 128.0 <= inner.bottom() + 2.0 {
        p.draw_text(
            RectF::new(inner.x, inner.y + 92.0, inner.w, 16.0),
            i18n::t(lang, "set.data_dir"),
            11.0,
            FontWeight::SemiBold,
            theme.accent,
            TextAlign::Left,
        );
        p.draw_text(
            RectF::new(inner.x, inner.y + 110.0, inner.w, 18.0),
            &config::config_path().display().to_string(),
            10.5,
            FontWeight::Regular,
            theme.subtext,
            TextAlign::Left,
        );
    }
    if inner.y + 154.0 <= inner.bottom() + 2.0 {
        p.draw_text(
            RectF::new(inner.x, inner.y + 136.0, inner.w, 18.0),
            "MIT License • Inspired by Rover1218/PixelPerch",
            10.5,
            FontWeight::Regular,
            theme.subtext,
            TextAlign::Left,
        );
    }
    let report_r = RectF::new(inner.x, inner.y + 162.0, 126.0, 26.0);
    if report_r.bottom() <= inner.bottom() + 2.0 {
        draw_pill_btn(
            p,
            report_r,
            i18n::t(lang, "set.report_issue"),
            true,
            11.0,
            theme,
        );
        hits.push(HitRegion::new(report_r, Action::SettingsReportIssue));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn about_panel_emits_report_issue_hit_inside_bounds() {
        assert_eq!(
            ISSUES_URL,
            "https://github.com/umutderler66/linux-perch/issues/new/choose"
        );
        let theme = ThemeColors::preset("midnight");
        let area = RectF::new(16.0, 42.0, 520.0, 220.0);
        for lang in [Lang::En, Lang::Tr] {
            let mut panel = SettingsPanel {
                section: 4,
                ..SettingsPanel::default()
            };
            let mut p = Painter::new(560, 280, 1.0);
            let mut hits = Vec::new();
            panel.draw(&mut p, area, &theme, lang, &mut hits);
            let hit = hits
                .iter()
                .find(|h| h.action == Action::SettingsReportIssue)
                .expect("expected SettingsReportIssue hit region");
            assert!(hit.rect.bottom() <= area.bottom());
        }
    }

    #[test]
    fn dock_and_general_settings_hits_stay_within_bounds() {
        let theme = ThemeColors::preset("midnight");
        let area = RectF::new(16.0, 42.0, 520.0, 220.0);
        for lang in [Lang::En, Lang::Tr] {
            for section in 0..=4 {
                let mut panel = SettingsPanel {
                    section,
                    ..SettingsPanel::default()
                };
                let mut p = Painter::new(560, 280, 1.0);
                let mut hits = Vec::new();
                panel.draw(&mut p, area, &theme, lang, &mut hits);
                for h in &hits {
                    assert!(
                        h.rect.x >= area.x
                            && h.rect.right() <= area.right()
                            && h.rect.y >= area.y
                            && h.rect.bottom() <= area.bottom(),
                        "lang {lang:?} section {section} hit {:?} out of bounds {:?}",
                        h.action,
                        h.rect
                    );
                }
                if section == 0 || section == 3 {
                    assert!(
                        hits.iter().any(|h| h.action == Action::SettingsToggleDock),
                        "section {section} should expose SettingsToggleDock"
                    );
                }
                if section == 0 {
                    assert!(
                        hits.iter()
                            .any(|h| h.action == Action::SettingsToggleSuppressSysNotif),
                        "section 0 should expose SettingsToggleSuppressSysNotif"
                    );
                }
            }
        }
    }
}
