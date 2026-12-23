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

#[test]
fn empty_focused_inputs_still_request_keyboard() {
    use linux_perch::panels::PanelCtx;
    use linux_perch::panels::calendar::CalendarPanel;
    use linux_perch::panels::clipboard::ClipboardPanel;
    use linux_perch::panels::notes::NotesPanel;
    use linux_perch::panels::search::SearchPanel;
    use linux_perch::panels::todo::TodoPanel;

    let (tx, _rx) = EventSender::channel();
    let mut cfg = Config::default();
    let theme = ThemeColors::preset("midnight");
    let mut ctx = PanelCtx {
        cfg: &mut cfg,
        tx: &tx,
        theme: &theme,
        lang: Lang::En,
    };

    let mut search = SearchPanel::new();
    search.query.clear();
    search.on_open(&mut ctx);
    assert!(search.query.text.is_empty());
    assert!(search.wants_keyboard());

    let mut cal = CalendarPanel::new();
    cal.input.clear();
    cal.on_open(&mut ctx);
    assert!(cal.input.text.is_empty());
    assert!(cal.wants_keyboard());

    let mut todo = TodoPanel::new();
    todo.input.clear();
    todo.on_open(&mut ctx);
    assert!(todo.input.text.is_empty());
    assert!(todo.wants_keyboard());

    let mut notes = NotesPanel::new();
    notes.editor.text.clear();
    notes.on_open(&mut ctx);
    assert!(notes.editor.text.is_empty());
    assert!(notes.wants_keyboard());

    let mut clip = ClipboardPanel::new();
    clip.filter.clear();
    clip.on_open(&mut ctx);
    assert!(clip.filter.text.is_empty());
    assert!(clip.wants_keyboard());

    let (tx2, rx2) = EventSender::channel();
    let mut app = App::new(Config::default(), tx2, rx2, false);
    app.switch_panel(PanelId::Search);
    app.panels.search.query.clear();
    let (_, _, _, want_kb, _) = app.draw_island_frame(1.0, None, None);
    assert!(want_kb);
}

#[test]
fn screentime_format_hm_formats_seconds_minutes_and_hours() {
    use linux_perch::panels::screentime::format_hm;

    assert_eq!(format_hm(45), "45s");
    assert_eq!(format_hm(120), "2m");
    assert_eq!(format_hm(3720), "1h 02m");
}

#[test]
fn calendar_panel_applies_loaded_ics_events() {
    use linux_perch::panels::calendar::parse_ics_events;

    let sample_ics = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nDTSTART:20261220T140000Z\nSUMMARY:Release Review\nEND:VEVENT\nEND:VCALENDAR\n";
    let events = parse_ics_events(sample_ics, 0);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].title, "Release Review");

    let (tx, rx) = EventSender::channel();
    let sender = tx.clone();
    let mut app = App::new(Config::default(), tx, rx, false);
    sender.send(AppEvent::CalendarEventsLoaded(events.clone()));
    app.tick(0.016);

    assert_eq!(app.panels.calendar.feed_events, events);
}

#[test]
fn dock_adds_running_unpinned_apps_and_hides_battery_when_none() {
    use linux_perch::dock::GlassDock;
    use linux_perch::platform::dbus::BatteryInfo;

    let cfg = Config::default();
    let mut dock = GlassDock::new();
    dock.sync_pins_and_running(&cfg.dock, &[], &["gimp".to_string()], Some("gimp"));

    assert!(
        dock.items
            .iter()
            .any(|it| it.id == "gimp" && it.running && it.active),
        "expected running unpinned window 'gimp' in dock items: {:?}",
        dock.items.iter().map(|i| &i.id).collect::<Vec<_>>()
    );

    dock.battery = None;
    let width_no_bat = dock.surface_width_dip(&cfg.dock);
    dock.battery = Some(BatteryInfo {
        percent: 80,
        charging: false,
    });
    let width_with_bat = dock.surface_width_dip(&cfg.dock);

    assert!(
        width_no_bat < width_with_bat,
        "expected width without battery ({width_no_bat}) < width with battery ({width_with_bat})"
    );
}

#[test]
fn settings_panel_toggles_dock_and_hide_system_bar() {
    use linux_perch::config::{self, Shape};
    use linux_perch::geometry::{island_size_dip, shoulder_dip};

    struct ConfigGuard {
        path: std::path::PathBuf,
        prev: Option<Vec<u8>>,
    }
    impl Drop for ConfigGuard {
        fn drop(&mut self) {
            match &self.prev {
                Some(bytes) => {
                    let _ = fs::write(&self.path, bytes);
                }
                None => {
                    let _ = fs::remove_file(&self.path);
                }
            }
        }
    }

    let cfg_path = config::config_path();
    let _guard = ConfigGuard {
        prev: fs::read(&cfg_path).ok(),
        path: cfg_path,
    };

    let (tx, rx) = EventSender::channel();
    let mut app = App::new(Config::default(), tx, rx, true);
    let init_dock = app.cfg.dock.enabled;
    let init_hide_sysbar = app.cfg.dock.hide_system_bar;

    let (surf_w, _, _, _, _) = app.draw_island_frame(1.0, None, None);
    let (ew, _) = island_size_dip(&app.cfg.island, SizeClass::Expanded);
    let sh = shoulder_dip(&app.cfg.island, SizeClass::Expanded);
    let top_y = match app.cfg.island.shape {
        Shape::Hanging => 0.0,
        Shape::Floating => app.cfg.island.top_offset,
    };
    let area_x = (surf_w as f32 - ew) * 0.5 + sh + 16.0;
    let area_y = top_y + 42.0;

    // Click Dock section nav button (index 3)
    app.handle_input(PlatformInput::ButtonPress {
        role: WindowRole::Island,
        x: area_x + 20.0,
        y: area_y + 3.0 * 32.0 + 12.0,
        button: 1,
    });
    assert_eq!(app.panels.settings.section, 3);

    // Redraw to populate Dock section hit regions
    app.draw_island_frame(1.0, None, None);
    let inner_x = area_x + 140.0;
    let inner_y = area_y + 12.0;

    // Click SettingsToggleDock row
    app.handle_input(PlatformInput::ButtonPress {
        role: WindowRole::Island,
        x: inner_x + 80.0,
        y: inner_y + 14.0,
        button: 1,
    });
    assert_eq!(app.cfg.dock.enabled, !init_dock);
    assert_eq!(app.panels.settings.snap.dock_enabled, !init_dock);

    // Click SettingsToggleHideSystemBar row
    app.handle_input(PlatformInput::ButtonPress {
        role: WindowRole::Island,
        x: inner_x + 80.0,
        y: inner_y + 50.0,
        button: 1,
    });
    assert_eq!(app.cfg.dock.hide_system_bar, !init_hide_sysbar);
    assert_eq!(app.panels.settings.snap.hide_system_bar, !init_hide_sysbar);
}

#[test]
fn default_config_starts_with_dock_off_hide_sysbar_on_and_dodge_off() {
    use linux_perch::config::DodgeMode;
    use linux_perch::platform::DesktopWindowState;

    let cfg = Config::default();
    assert!(!cfg.dock.enabled, "Glass Dock must default to OFF");
    assert!(
        cfg.dock.hide_system_bar,
        "hide_system_bar must default to ON when Dock is enabled"
    );
    assert_eq!(
        cfg.island.dodge,
        DodgeMode::Off,
        "Island dodge must default to Off so maximized windows don't collapse it to a 5px sliver"
    );

    let (tx, rx) = EventSender::channel();
    let mut app = App::new(cfg, tx, rx, false);
    assert!(app.dock_spec().is_none());

    app.handle_input(PlatformInput::DesktopState(DesktopWindowState {
        active_app: Some("Firefox".into()),
        has_fullscreen: false,
        has_maximized: true,
        running_classes: vec!["Firefox".into()],
    }));
    assert_ne!(
        app.current_size_class(),
        SizeClass::Slim,
        "Maximized window must not shrink island to Slim under default DodgeMode::Off"
    );
}

#[test]
fn dock_start_launcher_opens_full_scrollable_app_list_and_stays_open() {
    use linux_perch::platform::desktop::DesktopApp;
    use linux_perch::ui::hit::Action;

    let mut cfg = Config::default();
    cfg.dock.enabled = true;
    cfg.island.collapse_delay_ms = 20;
    let (tx, rx) = EventSender::channel();
    let mut app = App::new(cfg, tx, rx, false);

    // Populate 12 apps in reverse order to verify alphabetical sorting and scrolling beyond 6 rows.
    let apps: Vec<DesktopApp> = (0..12)
        .rev()
        .map(|i| DesktopApp {
            id: format!("app-{i:02}"),
            name: format!("App {i:02}"),
            generic_name: "Utility".into(),
            comment: String::new(),
            exec: "/bin/true".into(),
            icon_name: String::new(),
            icon_path: None,
            startup_wm_class: String::new(),
            terminal: false,
        })
        .collect();
    app.panels.search.set_apps(apps);
    app.panels.search.query.text = "stale query".into();

    // Render dock to populate hit regions and click the Start/Launcher button.
    let _ = app.render_dock(1.0).expect("dock should render");
    let launch_hit = app
        .dock
        .hits
        .iter()
        .find(|h| h.action == Action::DockLauncher)
        .expect("Dock must expose Action::DockLauncher hit")
        .rect;

    app.handle_input(PlatformInput::ButtonPress {
        role: WindowRole::Dock,
        x: launch_hit.cx(),
        y: launch_hit.cy(),
        button: 1,
    });

    assert!(app.open, "Clicking Dock Start must open the island");
    assert_eq!(app.active_panel, PanelId::Search);
    assert!(app.panels.search.launcher_mode);
    assert!(
        app.panels.search.query.text.is_empty(),
        "Dock Launcher must clear stale query text"
    );
    assert_eq!(app.panels.search.filtered_indices.len(), 12);
    let ordered_names: Vec<&str> = app
        .panels
        .search
        .filtered_indices
        .iter()
        .map(|&idx| app.panels.search.apps[idx].name.as_str())
        .collect();
    assert_eq!(ordered_names[0], "App 00");
    assert_eq!(ordered_names[11], "App 11");

    // Must remain open past collapse_delay_ms even while pointer stays down on the dock.
    std::thread::sleep(std::time::Duration::from_millis(45));
    app.tick(0.016);
    assert!(
        app.open,
        "Island opened via Dock Start must not auto-collapse while cursor is on the dock"
    );

    // Draw expanded launcher to update viewport bounds, then scroll down with mouse wheel.
    let _ = app.draw_island_frame(1.0, Some(SizeClass::Expanded), None);
    assert_eq!(app.panels.search.scroll.offset, 0.0);
    app.handle_input(PlatformInput::Scroll {
        role: WindowRole::Island,
        delta_y: 93.0,
    });
    assert!(
        app.panels.search.scroll.offset > 0.0,
        "Mouse wheel must scroll the Launcher app list"
    );
}

#[test]
fn click_to_open_island_does_not_auto_collapse_even_after_prior_leave() {
    let mut cfg = Config::default();
    cfg.island.collapse_delay_ms = 20;
    let (tx, rx) = EventSender::channel();
    let mut app = App::new(cfg, tx, rx, false);
    let (surf_w, _, _, _, _) = app.draw_island_frame(1.0, None, None);
    let cx = surf_w as f32 * 0.5;

    // Simulate stray enter+leave followed by a click on the collapsed pill.
    app.handle_input(PlatformInput::PointerEnter {
        role: WindowRole::Island,
        x: cx,
        y: 16.0,
    });
    app.handle_input(PlatformInput::PointerLeave {
        role: WindowRole::Island,
    });
    app.handle_input(PlatformInput::ButtonPress {
        role: WindowRole::Island,
        x: cx,
        y: 16.0,
        button: 1,
    });
    assert!(app.open);

    std::thread::sleep(std::time::Duration::from_millis(45));
    app.tick(0.016);
    assert!(
        app.open,
        "Clicking collapsed island must keep it open without bouncing shut"
    );

    // Right-click closes it cleanly.
    app.handle_input(PlatformInput::ButtonPress {
        role: WindowRole::Island,
        x: cx,
        y: 16.0,
        button: 3,
    });
    assert!(!app.open);
}

#[test]
fn dock_click_minimizes_active_window_and_activates_inactive_window() {
    use linux_perch::platform::{DesktopWindowState, WindowAction};
    use linux_perch::ui::hit::Action;

    let mut cfg = Config::default();
    cfg.dock.enabled = true;
    cfg.dock.pins = vec![];
    let (tx, rx) = EventSender::channel();
    let mut app = App::new(cfg, tx, rx, false);

    app.handle_input(PlatformInput::DesktopState(DesktopWindowState {
        active_app: Some("DemoClient".into()),
        has_fullscreen: false,
        has_maximized: false,
        running_classes: vec!["DemoClient".into()],
    }));

    let _ = app.render_dock(1.0).expect("dock renders");
    let item_idx = app
        .dock
        .items
        .iter()
        .position(|it| it.wm_class.as_deref() == Some("DemoClient"))
        .expect("DemoClient must appear in dock items");
    assert!(app.dock.items[item_idx].running && app.dock.items[item_idx].active);

    let icon_rect = app
        .dock
        .hits
        .iter()
        .find(|h| h.action == Action::DockLaunchApp(item_idx))
        .expect("Dock item hit region missing")
        .rect;

    // 1. Clicking active running item minimizes it.
    app.handle_input(PlatformInput::ButtonPress {
        role: WindowRole::Dock,
        x: icon_rect.cx(),
        y: icon_rect.cy(),
        button: 1,
    });
    assert_eq!(
        app.take_pending_window_action(),
        Some(WindowAction::Minimize("DemoClient".into()))
    );

    // 2. Clicking the now-inactive item restores/activates it.
    app.handle_input(PlatformInput::ButtonPress {
        role: WindowRole::Dock,
        x: icon_rect.cx(),
        y: icon_rect.cy(),
        button: 1,
    });
    assert_eq!(
        app.take_pending_window_action(),
        Some(WindowAction::Activate("DemoClient".into()))
    );

    // 3. When WM reports minimized window (active_app=None, still running), click emits Activate.
    app.handle_input(PlatformInput::DesktopState(DesktopWindowState {
        active_app: None,
        has_fullscreen: false,
        has_maximized: false,
        running_classes: vec!["DemoClient".into()],
    }));
    let _ = app.render_dock(1.0).expect("dock renders");
    assert!(app.dock.items[item_idx].running && !app.dock.items[item_idx].active);
    app.handle_input(PlatformInput::ButtonPress {
        role: WindowRole::Dock,
        x: icon_rect.cx(),
        y: icon_rect.cy(),
        button: 1,
    });
    assert_eq!(
        app.take_pending_window_action(),
        Some(WindowAction::Activate("DemoClient".into()))
    );
}

static CONFIG_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct IntegrationConfigGuard {
    path: std::path::PathBuf,
    prev: Option<Vec<u8>>,
    _lock: std::sync::MutexGuard<'static, ()>,
}

impl IntegrationConfigGuard {
    fn lock() -> Self {
        let lock = CONFIG_TEST_LOCK
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let path = linux_perch::config::config_path();
        let prev = fs::read(&path).ok();
        Self {
            path,
            prev,
            _lock: lock,
        }
    }
}

impl Drop for IntegrationConfigGuard {
    fn drop(&mut self) {
        match &self.prev {
            Some(bytes) => {
                let _ = fs::write(&self.path, bytes);
            }
            None => {
                let _ = fs::remove_file(&self.path);
            }
        }
    }
}

#[test]
fn settings_toggle_dock_emits_sync_system_bar_for_enable_and_disable() {
    use linux_perch::panels::PanelCtx;
    use linux_perch::panels::settings::SettingsPanel;
    use linux_perch::ui::hit::Action;

    let _guard = IntegrationConfigGuard::lock();
    let (tx, rx) = EventSender::channel();
    let mut cfg = Config::default();
    let theme = ThemeColors::preset("midnight");
    let mut panel = SettingsPanel::default();
    let mut ctx = PanelCtx {
        cfg: &mut cfg,
        tx: &tx,
        theme: &theme,
        lang: Lang::En,
    };

    assert!(!ctx.cfg.dock.enabled && ctx.cfg.dock.hide_system_bar);
    assert!(panel.on_action(&Action::SettingsToggleDock, &mut ctx));
    assert!(ctx.cfg.dock.enabled);
    assert!(matches!(rx.try_recv(), Ok(AppEvent::SyncSystemBar(true))));

    assert!(panel.on_action(&Action::SettingsToggleDock, &mut ctx));
    assert!(!ctx.cfg.dock.enabled);
    assert!(matches!(rx.try_recv(), Ok(AppEvent::SyncSystemBar(false))));
}

fn sample_desktop_app(
    id: &str,
    name: &str,
    exec: &str,
    wm_class: &str,
) -> linux_perch::platform::desktop::DesktopApp {
    linux_perch::platform::desktop::DesktopApp {
        id: id.into(),
        name: name.into(),
        generic_name: String::new(),
        comment: String::new(),
        exec: exec.into(),
        icon_name: id.into(),
        icon_path: None,
        startup_wm_class: wm_class.into(),
        terminal: false,
    }
}

#[test]
fn dock_context_menu_pins_unpins_reorders_closes_and_dismisses() {
    use linux_perch::panels::Key;
    use linux_perch::platform::{DesktopWindowState, WindowAction};
    use linux_perch::ui::hit::Action;

    let _guard = IntegrationConfigGuard::lock();
    let mut cfg = Config::default();
    cfg.dock.enabled = true;
    cfg.dock.pins = vec!["firefox".into(), "terminal".into()];
    cfg.dock.pins_customized = true;

    let apps = vec![
        sample_desktop_app("firefox", "Firefox", "firefox", "firefox"),
        sample_desktop_app(
            "org.gnome.terminal",
            "Terminal",
            "gnome-terminal",
            "gnome-terminal",
        ),
        sample_desktop_app("vlc", "VLC", "vlc", "vlc"),
    ];

    let (tx, rx) = EventSender::channel();
    let mut app = App::new(cfg, tx, rx, false);
    app.desktop_apps = apps.clone();
    app.panels.search.set_apps(apps);
    app.sync_dock_and_search_pins();

    app.handle_input(PlatformInput::DesktopState(DesktopWindowState {
        active_app: Some("firefox".into()),
        has_fullscreen: false,
        has_maximized: false,
        running_classes: vec!["firefox".into(), "vlc".into()],
    }));
    let _ = app.render_dock(1.0).expect("dock renders");

    let vlc_idx = app
        .dock
        .items
        .iter()
        .position(|it| it.wm_class.as_deref() == Some("vlc"))
        .expect("vlc running on dock");
    assert!(!app.dock.items[vlc_idx].pinned);
    let vlc_r = app
        .dock
        .hits
        .iter()
        .find(|h| h.action == Action::DockLaunchApp(vlc_idx))
        .expect("vlc hit")
        .rect;

    // 1. Right-click VLC -> click Pin to Dock
    app.handle_input(PlatformInput::ButtonPress {
        role: WindowRole::Dock,
        x: vlc_r.cx(),
        y: vlc_r.cy(),
        button: 3,
    });
    assert!(app.dock.context_menu.is_some());
    let _ = app.render_dock(1.0);
    let pin_hit = app
        .dock
        .menu_hits
        .iter()
        .find(|h| matches!(h.action, Action::DockCtxPin(_)))
        .expect("Pin option in menu")
        .rect;
    app.handle_input(PlatformInput::ButtonPress {
        role: WindowRole::Dock,
        x: pin_hit.cx(),
        y: pin_hit.cy(),
        button: 1,
    });
    assert!(app.dock.context_menu.is_none());
    assert!(app.cfg.dock.pins.iter().any(|p| p == "vlc"));
    assert_eq!(app.cfg.dock.pins.len(), 3);

    // 2. Right-click pinned VLC -> click Move Left
    let _ = app.render_dock(1.0);
    let vlc_idx = app
        .dock
        .items
        .iter()
        .position(|it| it.pin_key.as_deref() == Some("vlc"))
        .expect("vlc pinned");
    let vlc_r = app
        .dock
        .hits
        .iter()
        .find(|h| h.action == Action::DockLaunchApp(vlc_idx))
        .unwrap()
        .rect;
    app.handle_input(PlatformInput::ButtonPress {
        role: WindowRole::Dock,
        x: vlc_r.cx(),
        y: vlc_r.cy(),
        button: 3,
    });
    let _ = app.render_dock(1.0);
    let move_prev = app
        .dock
        .menu_hits
        .iter()
        .find(|h| matches!(h.action, Action::DockCtxMovePrev(_)))
        .expect("MovePrev option")
        .rect;
    app.handle_input(PlatformInput::ButtonPress {
        role: WindowRole::Dock,
        x: move_prev.cx(),
        y: move_prev.cy(),
        button: 1,
    });
    assert_eq!(app.cfg.dock.pins, vec!["firefox", "vlc", "terminal"]);

    // 3. Right-click VLC at index 1 -> Move Right
    let _ = app.render_dock(1.0);
    let vlc_r = app
        .dock
        .hits
        .iter()
        .find(|h| h.action == Action::DockLaunchApp(1))
        .unwrap()
        .rect;
    app.handle_input(PlatformInput::ButtonPress {
        role: WindowRole::Dock,
        x: vlc_r.cx(),
        y: vlc_r.cy(),
        button: 3,
    });
    let _ = app.render_dock(1.0);
    let move_next = app
        .dock
        .menu_hits
        .iter()
        .find(|h| matches!(h.action, Action::DockCtxMoveNext(_)))
        .expect("MoveNext option")
        .rect;
    app.handle_input(PlatformInput::ButtonPress {
        role: WindowRole::Dock,
        x: move_next.cx(),
        y: move_next.cy(),
        button: 1,
    });
    assert_eq!(app.cfg.dock.pins, vec!["firefox", "terminal", "vlc"]);

    // 4. Right-click VLC -> Close Window
    let _ = app.render_dock(1.0);
    let vlc_r = app
        .dock
        .hits
        .iter()
        .find(|h| h.action == Action::DockLaunchApp(2))
        .unwrap()
        .rect;
    app.handle_input(PlatformInput::ButtonPress {
        role: WindowRole::Dock,
        x: vlc_r.cx(),
        y: vlc_r.cy(),
        button: 3,
    });
    let _ = app.render_dock(1.0);
    let close_hit = app
        .dock
        .menu_hits
        .iter()
        .find(|h| matches!(h.action, Action::DockCtxCloseWindow(_)))
        .expect("CloseWindow option")
        .rect;
    app.handle_input(PlatformInput::ButtonPress {
        role: WindowRole::Dock,
        x: close_hit.cx(),
        y: close_hit.cy(),
        button: 1,
    });
    assert_eq!(
        app.take_pending_window_action(),
        Some(WindowAction::Close("vlc".into()))
    );

    // 5. Right-click VLC -> Unpin from Dock
    let _ = app.render_dock(1.0);
    let vlc_r = app
        .dock
        .hits
        .iter()
        .find(|h| h.action == Action::DockLaunchApp(2))
        .unwrap()
        .rect;
    app.handle_input(PlatformInput::ButtonPress {
        role: WindowRole::Dock,
        x: vlc_r.cx(),
        y: vlc_r.cy(),
        button: 3,
    });
    let _ = app.render_dock(1.0);
    let unpin_hit = app
        .dock
        .menu_hits
        .iter()
        .find(|h| matches!(h.action, Action::DockCtxUnpin(_)))
        .expect("Unpin option")
        .rect;
    app.handle_input(PlatformInput::ButtonPress {
        role: WindowRole::Dock,
        x: unpin_hit.cx(),
        y: unpin_hit.cy(),
        button: 1,
    });
    assert_eq!(app.cfg.dock.pins, vec!["firefox", "terminal"]);

    // 6. Escape dismisses open context menu
    let _ = app.render_dock(1.0);
    app.handle_input(PlatformInput::ButtonPress {
        role: WindowRole::Dock,
        x: 2.0,
        y: 2.0,
        button: 3,
    });
    assert!(app.dock.context_menu.is_some());
    app.handle_input(PlatformInput::Key(Key::Escape));
    assert!(app.dock.context_menu.is_none());

    // 7. Outside left-click dismisses open context menu without activating dock items
    let _ = app.render_dock(1.0);
    app.handle_input(PlatformInput::ButtonPress {
        role: WindowRole::Dock,
        x: 2.0,
        y: 2.0,
        button: 3,
    });
    let _ = app.render_dock(1.0);
    app.handle_input(PlatformInput::ButtonPress {
        role: WindowRole::Dock,
        x: 1.0,
        y: 1.0,
        button: 1,
    });
    assert!(app.dock.context_menu.is_none());
    assert!(app.take_pending_window_action().is_none());
}

#[test]
fn launcher_pin_button_toggles_dock_pins_live_and_keeps_island_open() {
    use linux_perch::ui::hit::Action;

    let _guard = IntegrationConfigGuard::lock();
    let mut cfg = Config::default();
    cfg.dock.enabled = true;
    cfg.dock.pins = vec![];
    cfg.dock.pins_customized = true;

    let apps = vec![
        sample_desktop_app("firefox", "Firefox", "firefox", "firefox"),
        sample_desktop_app(
            "org.gnome.terminal",
            "Terminal",
            "gnome-terminal",
            "gnome-terminal",
        ),
    ];
    let (tx, rx) = EventSender::channel();
    let mut app = App::new(cfg, tx, rx, false);
    app.desktop_apps = apps.clone();
    app.panels.search.set_apps(apps);
    app.sync_dock_and_search_pins();

    let _ = app.render_dock(1.0).expect("dock renders");
    let launch_btn = app
        .dock
        .hits
        .iter()
        .find(|h| h.action == Action::DockLauncher)
        .expect("DockLauncher button")
        .rect;
    app.handle_input(PlatformInput::ButtonPress {
        role: WindowRole::Dock,
        x: launch_btn.cx(),
        y: launch_btn.cy(),
        button: 1,
    });
    assert!(app.open);
    assert_eq!(app.active_panel, PanelId::Search);
    assert!(app.panels.search.launcher_mode);

    let _ = app.draw_island_frame(1.0, Some(SizeClass::Expanded), None);
    let pin_btn = app
        .island_hits
        .iter()
        .find(|h| h.action == Action::SearchToggleDockPin(0))
        .expect("SearchToggleDockPin hit")
        .rect;
    app.handle_input(PlatformInput::ButtonPress {
        role: WindowRole::Island,
        x: pin_btn.cx(),
        y: pin_btn.cy(),
        button: 1,
    });
    assert!(app.open);
    assert!(app.cfg.dock.pins.contains(&"firefox".to_string()));
    assert!(
        app.dock
            .items
            .iter()
            .any(|it| it.pinned && it.id == "firefox")
    );

    // Clicking again unpins live while keeping Island open
    let _ = app.draw_island_frame(1.0, Some(SizeClass::Expanded), None);
    let pin_btn = app
        .island_hits
        .iter()
        .find(|h| h.action == Action::SearchToggleDockPin(0))
        .expect("SearchToggleDockPin hit")
        .rect;
    app.handle_input(PlatformInput::ButtonPress {
        role: WindowRole::Island,
        x: pin_btn.cx(),
        y: pin_btn.cy(),
        button: 1,
    });
    assert!(app.open);
    assert!(!app.cfg.dock.pins.contains(&"firefox".to_string()));
    assert!(
        !app.dock
            .items
            .iter()
            .any(|it| it.pinned && it.id == "firefox")
    );
}

#[test]
fn dock_context_menu_opens_dock_settings_section() {
    use linux_perch::ui::hit::Action;

    let mut cfg = Config::default();
    cfg.dock.enabled = true;
    let (tx, rx) = EventSender::channel();
    let mut app = App::new(cfg, tx, rx, false);
    let _ = app.render_dock(1.0).expect("dock renders");

    app.handle_input(PlatformInput::ButtonPress {
        role: WindowRole::Dock,
        x: 2.0,
        y: 2.0,
        button: 3,
    });
    let _ = app.render_dock(1.0);
    let settings_hit = app
        .dock
        .menu_hits
        .iter()
        .find(|h| h.action == Action::DockCtxOpenSettings)
        .expect("DockCtxOpenSettings hit")
        .rect;
    app.handle_input(PlatformInput::ButtonPress {
        role: WindowRole::Dock,
        x: settings_hit.cx(),
        y: settings_hit.cy(),
        button: 1,
    });
    assert!(app.dock.context_menu.is_none());
    assert!(app.open);
    assert_eq!(app.active_panel, PanelId::Settings);
    assert_eq!(app.panels.settings.section, 3);
}

#[test]
fn default_config_suppresses_system_notifications_and_settings_toggle_emits_event() {
    use linux_perch::panels::PanelCtx;
    use linux_perch::panels::settings::SettingsPanel;
    use linux_perch::ui::hit::Action;

    let _guard = IntegrationConfigGuard::lock();
    let (tx, rx) = EventSender::channel();
    let mut cfg = Config::default();
    assert!(cfg.notifications.suppress_system_popups);
    assert!(cfg.should_suppress_system_notifications());

    let theme = ThemeColors::preset("midnight");
    let mut panel = SettingsPanel::default();
    let mut ctx = PanelCtx {
        cfg: &mut cfg,
        tx: &tx,
        theme: &theme,
        lang: Lang::Tr,
    };

    assert!(panel.on_action(&Action::SettingsToggleSuppressSysNotif, &mut ctx));
    assert!(!ctx.cfg.notifications.suppress_system_popups);
    assert!(!ctx.cfg.should_suppress_system_notifications());
    assert!(matches!(
        rx.try_recv(),
        Ok(AppEvent::SyncSystemNotifications(false))
    ));

    assert!(panel.on_action(&Action::SettingsToggleSuppressSysNotif, &mut ctx));
    assert!(ctx.cfg.notifications.suppress_system_popups);
    assert!(ctx.cfg.should_suppress_system_notifications());
    assert!(matches!(
        rx.try_recv(),
        Ok(AppEvent::SyncSystemNotifications(true))
    ));
}

#[test]
fn controls_dnd_persists_when_snapshot_dnd_is_none_during_sysnotif_suppression() {
    use linux_perch::panels::controls::{ControlsPanel, ControlsSnapshot};

    let mut ctrl = ControlsPanel::new();
    ctrl.state.dnd = false;
    ctrl.apply_snapshot(ControlsSnapshot {
        dnd: None,
        ..ControlsSnapshot::default()
    });
    assert!(!ctrl.state.dnd);

    ctrl.state.dnd = true;
    ctrl.apply_snapshot(ControlsSnapshot {
        dnd: None,
        ..ControlsSnapshot::default()
    });
    assert!(ctrl.state.dnd);
}

#[test]
fn notification_event_shows_island_popup_only_when_island_dnd_off() {
    let (tx, rx) = EventSender::channel();
    let mut app = App::new(Config::default(), tx.clone(), rx, false);
    assert!(!app.panels.controls.state.dnd);

    tx.send(AppEvent::NotificationAdded {
        app: "Signal".into(),
        title: "Test".into(),
        body: "Ada bildirimi".into(),
    });
    assert!(app.tick(0.016));
    assert!(matches!(
        app.popups.active,
        Some((PopupKind::Notification { .. }, _))
    ));

    app.popups.active = None;
    app.panels.controls.state.dnd = true;
    tx.send(AppEvent::NotificationAdded {
        app: "Signal".into(),
        title: "Test 2".into(),
        body: "DND açık".into(),
    });
    assert!(app.tick(0.016));
    assert!(app.popups.active.is_none());
}
