//! Integration tests covering App state transitions, all 16 panels in EN & TR, popups, desktop parsing, and dock rendering.

use std::fs;

use linux_perch::app::App;
use linux_perch::config::{Config, THEME_PRESETS, ThemeColors};
use linux_perch::events::{AppEvent, EventSender};
use linux_perch::geometry::{RectF, SizeClass};
use linux_perch::i18n::{self, Lang};
use linux_perch::panels::calendar::parse_reminder_text;
use linux_perch::panels::search::eval_expr;
use linux_perch::panels::{Panel, PanelId};
use linux_perch::platform::desktop::parse_desktop_file;
use linux_perch::platform::{PlatformHost, PlatformInput, WindowRole};
use linux_perch::popups::{PopupKind, PopupManager};
use linux_perch::ui::painter::Painter;
use linux_perch::ui::scroll::ScrollState;

#[test]
fn all_panels_render_cleanly_in_english_and_turkish() {
    for lang_code in ["en", "tr"] {
        let mut cfg = Config::default();
        cfg.general.language = lang_code.to_string();
        let (tx, rx) = EventSender::channel();
        let mut app = App::new(cfg, tx, rx, false);
        for &id in PanelId::TABS
            .iter()
            .chain(std::iter::once(&PanelId::Settings))
        {
            app.switch_panel(id);
            let (w, h, input, _kb, bgra) =
                app.draw_island_frame(1.0, Some(SizeClass::Expanded), None);
            assert!(w >= 520 && h >= 240);
            assert!(input.is_some());
            assert_eq!(bgra.len(), (w * h * 4) as usize);
            assert!(bgra.iter().any(|&b| b != 0));
        }
    }
}

#[test]
fn app_click_opens_collapsed_island_and_switches_tabs() {
    let (tx, rx) = EventSender::channel();
    let mut app = App::new(Config::default(), tx, rx, false);
    assert!(!app.open);
    app.handle_input(PlatformInput::ButtonPress {
        role: WindowRole::Island,
        x: 280.0,
        y: 16.0,
        button: 1,
    });
    assert!(app.open);
    app.switch_panel(PanelId::Controls);
    assert_eq!(app.active_panel, PanelId::Controls);
}

#[test]
fn popup_queue_holds_notifications_while_open_and_releases_on_close() {
    let mut popups = PopupManager::new();
    popups.push(
        PopupKind::Notification {
            app: "Mail".into(),
            title: "Subject".into(),
            body: "Hello".into(),
        },
        true, // island open -> queued
    );
    assert!(popups.active.is_none());
    assert_eq!(popups.queue.len(), 1);
    assert!(popups.tick(2000, false));
    assert!(popups.active.is_some());
}

#[test]
fn all_theme_presets_resolve_and_respect_opacity() {
    for preset in THEME_PRESETS {
        let mut cfg = Config::default();
        cfg.theme.preset = preset.to_string();
        let t = ThemeColors::from_config(&cfg);
        assert_eq!(t.text.3, 255);
        let t50 = t.with_opacity(50.0);
        assert!(t50.tint.3 >= 120 && t50.tint.3 <= 135);
    }
}

#[test]
fn i18n_provides_distinct_turkish_months_and_weekdays() {
    assert_eq!(i18n::month_name(Lang::Tr, 1), "Ocak");
    assert_eq!(i18n::month_name(Lang::Tr, 2), "Şubat");
    assert_eq!(i18n::month_name(Lang::Tr, 8), "Ağustos");
    assert_eq!(i18n::month_name(Lang::En, 1), "January");
    assert_eq!(i18n::weekday_short(Lang::Tr, chrono::Weekday::Wed), "Çar");
}

#[test]
fn parse_desktop_file_reads_valid_entry_and_ignores_nodisplay() {
    let dir = std::env::temp_dir().join(format!("linux_perch_desktop_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let valid = dir.join("demo.desktop");
    fs::write(
        &valid,
        "[Desktop Entry]\nType=Application\nName=Demo App\nExec=/usr/bin/demo %U\nIcon=demo\nTerminal=false\n",
    )
    .unwrap();
    let app = parse_desktop_file(&valid, "demo").expect("should parse");
    assert_eq!(app.name, "Demo App");
    assert_eq!(app.exec, "/usr/bin/demo");

    let hidden = dir.join("hidden.desktop");
    fs::write(
        &hidden,
        "[Desktop Entry]\nType=Application\nName=Hidden\nExec=/bin/true\nNoDisplay=true\n",
    )
    .unwrap();
    assert!(parse_desktop_file(&hidden, "hidden").is_none());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn scroll_state_clamps_bounds_and_draws_bar() {
    let mut s = ScrollState::default();
    s.set_bounds(400.0, 100.0);
    assert!(s.scroll_by(120.0));
    assert_eq!(s.offset, 120.0);
    assert!(s.scroll_by(999.0));
    assert_eq!(s.offset, 300.0);
    assert!(!s.scroll_by(10.0));

    let mut p = Painter::new(100, 120, 1.0);
    s.draw_bar(
        &mut p,
        RectF::new(0.0, 0.0, 100.0, 100.0),
        linux_perch::config::Rgba::WHITE,
    );
    assert!(p.pixmap.data().iter().any(|&b| b > 0));
}

#[test]
fn dock_renders_and_updates_lens_on_pointer_move() {
    let mut cfg = Config::default();
    cfg.dock.enabled = true;
    let (tx, rx) = EventSender::channel();
    let mut app = App::new(cfg, tx, rx, false);
    app.dock.set_demo_items();
    let first = app.render_dock(1.0).expect("dock renders");
    assert!(first.0 >= 320 && first.1 >= 60);

    app.handle_input(PlatformInput::PointerMove {
        role: WindowRole::Dock,
        x: 200.0,
        y: 30.0,
    });
    assert!(app.tick(0.016));
}

#[test]
fn app_handles_quit_and_reminder_events() {
    let (tx, rx) = EventSender::channel();
    let sender = tx.clone();
    let mut app = App::new(Config::default(), tx, rx, false);
    sender.send(AppEvent::ReminderFired {
        title: "Standup".into(),
    });
    assert!(app.tick(0.016));
    assert!(app.popups.active.is_some());

    sender.send(AppEvent::Quit);
    app.tick(0.016);
    assert!(app.should_quit());
}

#[test]
fn calculator_and_turkish_weekday_reminder_integration() {
    assert_eq!(eval_expr("sin(0) + cos(0) * 10"), Some(10.0));
    let now = chrono::NaiveDateTime::new(
        chrono::NaiveDate::from_ymd_opt(2026, 12, 16).unwrap(),
        chrono::NaiveTime::from_hms_opt(9, 0, 0).unwrap(),
    );
    let (title, dt) = parse_reminder_text("cuma 10:00 rapor", now, now.date()).unwrap();
    assert_eq!(title, "rapor");
    assert_eq!(
        dt.date(),
        chrono::NaiveDate::from_ymd_opt(2026, 12, 18).unwrap()
    );
}

#[test]
fn dock_width_grows_with_pins_and_enforces_minimum() {
    let mut cfg = Config::default();
    cfg.dock.pins = vec!["firefox".into()];
    let (tx, rx) = EventSender::channel();
    let app_small = App::new(cfg.clone(), tx, rx, false);

    cfg.dock.pins = (0..10).map(|i| format!("app{i}")).collect();
    let (tx2, rx2) = EventSender::channel();
    let app_wide = App::new(cfg, tx2, rx2, false);

    assert!(
        app_wide.dock.surface_width_dip(&app_wide.cfg.dock)
            > app_small.dock.surface_width_dip(&app_small.cfg.dock)
    );
}

#[test]
fn fullscreen_hides_to_slim_and_collapsed_music_expands_width() {
    let (tx, rx) = EventSender::channel();
    let mut app = App::new(Config::default(), tx, rx, false);
    assert_eq!(app.current_size_class(), SizeClass::Idle);

    app.panels.music.set_demo_state("Track", "Artist", "Album");
    assert_eq!(app.current_size_class(), SizeClass::Music);

    app.desktop_state.has_fullscreen = true;
    assert_eq!(app.current_size_class(), SizeClass::Slim);
}

#[test]
fn slider_hit_fractions_clamp_to_unit_interval() {
    let mut controls = linux_perch::panels::controls::ControlsPanel::new();
    let mut p = Painter::new(560, 260, 1.0);
    let mut hits = Vec::new();
    controls.draw(
        &mut p,
        RectF::new(16.0, 42.0, 520.0, 200.0),
        &ThemeColors::preset("midnight"),
        Lang::En,
        &mut hits,
    );
    assert_eq!(controls.volume_fraction_at(0.0), Some(0.0));
    assert_eq!(controls.volume_fraction_at(999.0), Some(1.0));
    assert_eq!(controls.brightness_fraction_at(0.0), Some(0.05));
    assert_eq!(controls.brightness_fraction_at(999.0), Some(1.0));
}
