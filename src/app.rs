//! Central App state machine coordinating the Dynamic Island, panels, popups, and Glass Dock.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use chrono::{Datelike, Local};

use crate::animation::Spring;
use crate::config::{
    self, Config, DockCfg, DockEdge, DockHide, DodgeMode, IdleMode, Rgba, Shape, ThemeColors,
};
use crate::dock::{GlassDock, pin_matches_desktop_app};
use crate::events::{AppEvent, EventSender};
use crate::geometry::{RectF, SizeClass, corner_radius, island_size_dip, shoulder_dip};
use crate::i18n::{self, Lang};
use crate::panels::ai::AiPanel;
use crate::panels::calendar::CalendarPanel;
use crate::panels::clipboard::ClipboardPanel;
use crate::panels::controls::{ControlsPanel, ControlsSnapshot};
use crate::panels::music::MusicPanel;
use crate::panels::notes::NotesPanel;
use crate::panels::notifications::NotificationsPanel;
use crate::panels::screentime::ScreenTimePanel;
use crate::panels::search::SearchPanel;
use crate::panels::settings::SettingsPanel;
use crate::panels::shelf::ShelfPanel;
use crate::panels::taskmgr::{ProcSampler, TaskMgrPanel};
use crate::panels::todo::TodoPanel;
use crate::panels::tools::ToolsPanel;
use crate::panels::wallpapers::WallpapersPanel;
use crate::panels::widgets::WidgetsPanel;
use crate::panels::{Key, Panel, PanelCtx, PanelId, panel_order};
use crate::platform::desktop::{self, DesktopApp};
use crate::platform::{
    DesktopWindowState, DockSurfaceSpec, PlatformHost, PlatformInput, WindowAction, WindowRole,
    dbus, sysbar, sysnotif,
};
use crate::popups::{PopupKind, PopupManager};
use crate::ui::hit::{Action, HitRegion, find_hit};
use crate::ui::icons::{self, Icon};
use crate::ui::painter::{FontWeight, Painter, TextAlign};

pub struct PanelSet {
    pub music: MusicPanel,
    pub search: SearchPanel,
    pub ai: AiPanel,
    pub calendar: CalendarPanel,
    pub todo: TodoPanel,
    pub notes: NotesPanel,
    pub widgets: WidgetsPanel,
    pub wallpapers: WallpapersPanel,
    pub tools: ToolsPanel,
    pub shelf: ShelfPanel,
    pub taskmgr: TaskMgrPanel,
    pub screentime: ScreenTimePanel,
    pub clipboard: ClipboardPanel,
    pub notifications: NotificationsPanel,
    pub controls: ControlsPanel,
    pub settings: SettingsPanel,
}

impl PanelSet {
    pub fn new(cfg: &Config) -> Self {
        Self {
            music: MusicPanel::new(),
            search: SearchPanel::new(),
            ai: AiPanel::new(cfg.ai.providers.clone()),
            calendar: CalendarPanel::new(),
            todo: TodoPanel::new(),
            notes: NotesPanel::new(),
            widgets: WidgetsPanel::new(),
            wallpapers: WallpapersPanel::new(),
            tools: ToolsPanel::default(),
            shelf: ShelfPanel::new(),
            taskmgr: TaskMgrPanel::new(),
            screentime: ScreenTimePanel::new(),
            clipboard: ClipboardPanel::new(),
            notifications: NotificationsPanel::new(),
            controls: ControlsPanel::new(),
            settings: SettingsPanel::default(),
        }
    }

    pub fn get_mut(&mut self, id: PanelId) -> &mut dyn Panel {
        match id {
            PanelId::Music => &mut self.music,
            PanelId::Search => &mut self.search,
            PanelId::Ai => &mut self.ai,
            PanelId::Calendar => &mut self.calendar,
            PanelId::Todo => &mut self.todo,
            PanelId::Notes => &mut self.notes,
            PanelId::Widgets => &mut self.widgets,
            PanelId::Wallpapers => &mut self.wallpapers,
            PanelId::Tools => &mut self.tools,
            PanelId::Shelf => &mut self.shelf,
            PanelId::TaskMgr => &mut self.taskmgr,
            PanelId::ScreenTime => &mut self.screentime,
            PanelId::Clipboard => &mut self.clipboard,
            PanelId::Notifications => &mut self.notifications,
            PanelId::Controls => &mut self.controls,
            PanelId::Settings => &mut self.settings,
        }
    }

    pub fn get(&self, id: PanelId) -> &dyn Panel {
        match id {
            PanelId::Music => &self.music,
            PanelId::Search => &self.search,
            PanelId::Ai => &self.ai,
            PanelId::Calendar => &self.calendar,
            PanelId::Todo => &self.todo,
            PanelId::Notes => &self.notes,
            PanelId::Widgets => &self.widgets,
            PanelId::Wallpapers => &self.wallpapers,
            PanelId::Tools => &self.tools,
            PanelId::Shelf => &self.shelf,
            PanelId::TaskMgr => &self.taskmgr,
            PanelId::ScreenTime => &self.screentime,
            PanelId::Clipboard => &self.clipboard,
            PanelId::Notifications => &self.notifications,
            PanelId::Controls => &self.controls,
            PanelId::Settings => &self.settings,
        }
    }
}

pub struct App {
    pub cfg: Config,
    pub tx: EventSender,
    rx: Receiver<AppEvent>,
    pub panels: PanelSet,
    pub popups: PopupManager,
    pub dock: GlassDock,
    pub desktop_apps: Vec<DesktopApp>,
    pub active_panel: PanelId,
    pub open: bool,
    pub opened_by_click: bool,
    pub hovered: bool,
    hover_enter_at: Option<Instant>,
    hover_leave_at: Option<Instant>,
    dragging_slider: Option<Action>,
    last_island_input_rect: Option<RectF>,
    pub desktop_state: DesktopWindowState,
    pub island_hits: Vec<HitRegion>,
    island_painter: Painter,
    dock_painter: Painter,
    pub width_spring: Spring,
    pub height_spring: Spring,
    pub tab_spring: Spring,
    pub island_dirty: bool,
    pub quit: bool,
    last_minute_drawn: i64,
    last_panel_tick: Instant,
    last_screentime_tick: Instant,
    pending_window_action: Option<WindowAction>,
    taskmgr_active: Arc<AtomicBool>,
    controls_baseline_seen: bool,
    prev_snap: ControlsSnapshot,
    _watcher: Option<config::watch::ConfigWatcher>,
}

impl App {
    pub fn new(
        mut cfg: Config,
        tx: EventSender,
        rx: Receiver<AppEvent>,
        start_settings: bool,
    ) -> Self {
        let desktop_apps = desktop::scan_desktop_apps();
        if !cfg.dock.pins_customized && cfg.dock.pins == DockCfg::default().pins {
            let detected = desktop::detect_system_panel_pins();
            if !detected.is_empty() {
                cfg.dock.pins = detected;
            }
        }
        let mut panels = PanelSet::new(&cfg);
        panels.search.set_apps(desktop_apps.clone());
        panels.search.set_pinned_keys(&cfg.dock.pins);
        panels.settings.sync_from_config(&cfg);

        let mut dock = GlassDock::new();
        dock.sync_pins_and_running(&cfg.dock, &desktop_apps, &[], None);

        let (cw, ch) = island_size_dip(&cfg.island, SizeClass::Collapsed);
        let active_panel = if start_settings {
            PanelId::Settings
        } else {
            panel_order(&cfg.panels)
                .first()
                .copied()
                .unwrap_or(PanelId::Music)
        };
        let watcher = config::watch::ConfigWatcher::start(config::config_path(), tx.clone());
        let now = Instant::now();

        let mut app = Self {
            cfg,
            tx,
            rx,
            panels,
            popups: PopupManager::new(),
            dock,
            desktop_apps,
            active_panel,
            open: start_settings,
            opened_by_click: start_settings,
            hovered: false,
            hover_enter_at: None,
            hover_leave_at: None,
            dragging_slider: None,
            last_island_input_rect: None,
            desktop_state: DesktopWindowState::default(),
            island_hits: Vec::new(),
            island_painter: Painter::new(600, 300, 1.0),
            dock_painter: Painter::new(720, 96, 1.0),
            width_spring: Spring::island(cw),
            height_spring: Spring::island(ch),
            tab_spring: Spring::snappy(0.0),
            island_dirty: true,
            quit: false,
            last_minute_drawn: -1,
            last_panel_tick: now,
            last_screentime_tick: now,
            pending_window_action: None,
            taskmgr_active: Arc::new(AtomicBool::new(false)),
            controls_baseline_seen: false,
            prev_snap: ControlsSnapshot::default(),
            _watcher: watcher,
        };
        if start_settings {
            let (ew, eh) = island_size_dip(&app.cfg.island, SizeClass::Expanded);
            app.width_spring.snap(ew);
            app.height_spring.snap(eh);
        }
        app
    }

    pub fn spawn_background_workers(&self) {
        self.panels.widgets.spawn_drives_refresh(self.tx.clone());
        dbus::spawn_notification_monitor(self.tx.clone());

        // 1. MPRIS2 background poller (reuses D-Bus connection, fetches art off UI thread)
        let tx_mpris = self.tx.clone();
        std::thread::Builder::new()
            .name("mpris-poll".into())
            .spawn(move || {
                let mut conn = None;
                let mut last_state = None::<dbus::MprisState>;
                let mut last_art_url = String::new();
                loop {
                    let st = dbus::read_mpris_state_with_conn(&mut conn);
                    let changed = last_state.as_ref() != Some(&st);
                    if changed {
                        let art = if !st.art_url.is_empty() && st.art_url != last_art_url {
                            last_art_url = st.art_url.clone();
                            crate::panels::music::load_art_from_url(&st.art_url).map(
                                |(rgba, w, h, accent)| (st.art_url.clone(), rgba, w, h, accent),
                            )
                        } else {
                            None
                        };
                        last_state = Some(st.clone());
                        tx_mpris.send(AppEvent::MprisLoaded { state: st, art });
                    }
                    std::thread::sleep(Duration::from_millis(1200));
                }
            })
            .ok();

        // 2. System controls + battery poller (runs immediately, then every 2.5s)
        let tx_sys = self.tx.clone();
        std::thread::Builder::new()
            .name("sys-poll".into())
            .spawn(move || {
                let mut upower_conn = None;
                let mut check_upower = true;
                let mut last_snap = None::<ControlsSnapshot>;
                loop {
                    let snap = crate::panels::controls::collect_controls_snapshot(
                        &mut upower_conn,
                        &mut check_upower,
                    );
                    if last_snap.as_ref() != Some(&snap) {
                        last_snap = Some(snap.clone());
                        tx_sys.send(AppEvent::ControlsLoaded(snap));
                    }
                    std::thread::sleep(Duration::from_millis(2500));
                }
            })
            .ok();

        // 3. Task Manager /proc sampler (baseline once, then only while TaskMgr panel is open)
        let tx_tm = self.tx.clone();
        let tm_active = Arc::clone(&self.taskmgr_active);
        std::thread::Builder::new()
            .name("taskmgr-poll".into())
            .spawn(move || {
                let mut sampler = ProcSampler::new();
                let _ = sampler.sample(); // prime baseline
                std::thread::sleep(Duration::from_millis(1200));
                let (cpu_frac, mem_frac, procs) = sampler.sample();
                tx_tm.send(AppEvent::TaskMgrSampled {
                    cpu_frac,
                    mem_frac,
                    procs,
                });
                loop {
                    std::thread::sleep(Duration::from_millis(2400));
                    if tm_active.load(Ordering::Relaxed) {
                        let (cpu_frac, mem_frac, procs) = sampler.sample();
                        tx_tm.send(AppEvent::TaskMgrSampled {
                            cpu_frac,
                            mem_frac,
                            procs,
                        });
                    }
                }
            })
            .ok();

        // 4. Clipboard poller with 500ms read timeout
        let tx_clip = self.tx.clone();
        std::thread::Builder::new()
            .name("clip-poll".into())
            .spawn(move || {
                let mut last_clip = String::new();
                loop {
                    std::thread::sleep(Duration::from_millis(3000));
                    if let Some(cur) = crate::panels::clipboard::read_system_clipboard()
                        && !cur.is_empty()
                        && cur != last_clip
                    {
                        last_clip = cur.clone();
                        tx_clip.send(AppEvent::ClipboardUpdated(cur));
                    }
                }
            })
            .ok();
    }

    pub fn current_size_class(&self) -> SizeClass {
        if self.open {
            return SizeClass::Expanded;
        }
        if let Some((kind, _)) = &self.popups.active {
            return kind.size_class();
        }
        if self.cfg.island.hide_in_fullscreen && self.desktop_state.has_fullscreen && !self.hovered
        {
            return SizeClass::Slim;
        }
        if self.desktop_state.has_maximized
            && self.cfg.island.dodge == DodgeMode::Slim
            && !self.hovered
        {
            return SizeClass::Slim;
        }
        let theme = self.cfg.theme_colors();
        let has_music = self.panels.music.live_music(&theme).is_some();
        if has_music && !self.cfg.island.music_line {
            if self.cfg.island.music_title {
                return SizeClass::Music;
            }
            return SizeClass::Collapsed;
        }
        match self.cfg.island.idle {
            IdleMode::Line | IdleMode::Hidden => SizeClass::Slim,
            IdleMode::Clock => SizeClass::Idle,
            IdleMode::Pill => SizeClass::Collapsed,
        }
    }

    fn update_taskmgr_flag(&self) {
        self.taskmgr_active.store(
            self.open && self.active_panel == PanelId::TaskMgr,
            Ordering::Relaxed,
        );
    }

    fn sync_spring_targets(&mut self) {
        let sc = self.current_size_class();
        let (tw, th) = island_size_dip(&self.cfg.island, sc);
        self.width_spring.set_target(tw);
        self.height_spring.set_target(th);
    }

    pub fn set_open(&mut self, next_open: bool) {
        if self.open == next_open {
            return;
        }
        self.open = next_open;
        self.hover_enter_at = None;
        self.hover_leave_at = None;
        if !next_open {
            self.opened_by_click = false;
            self.dragging_slider = None;
        }
        let theme = self.cfg.theme_colors();
        let lang = self.cfg.lang();
        let mut ctx = PanelCtx {
            cfg: &mut self.cfg,
            tx: &self.tx,
            theme: &theme,
            lang,
        };
        if next_open {
            self.panels.get_mut(self.active_panel).on_open(&mut ctx);
        } else {
            self.panels.get_mut(self.active_panel).on_close(&mut ctx);
        }
        self.sync_spring_targets();
        self.update_taskmgr_flag();
        self.island_dirty = true;
    }

    pub fn switch_panel(&mut self, next: PanelId) {
        self.hover_enter_at = None;
        self.hover_leave_at = None;
        if self.active_panel == next && self.open {
            self.island_dirty = true;
            return;
        }
        let theme = self.cfg.theme_colors();
        let lang = self.cfg.lang();
        let mut ctx = PanelCtx {
            cfg: &mut self.cfg,
            tx: &self.tx,
            theme: &theme,
            lang,
        };
        if self.open {
            self.panels.get_mut(self.active_panel).on_close(&mut ctx);
        }
        self.active_panel = next;
        self.open = true;
        self.panels.get_mut(self.active_panel).on_open(&mut ctx);
        self.sync_spring_targets();
        self.update_taskmgr_flag();
        self.island_dirty = true;
    }

    fn open_panel_from_dock(&mut self, next: PanelId) {
        self.opened_by_click = true;
        self.hover_enter_at = None;
        self.hover_leave_at = None;
        self.switch_panel(next);
    }

    pub fn surface_dims_dip(&self) -> (f32, f32) {
        let (ew, eh) = island_size_dip(&self.cfg.island, SizeClass::Expanded);
        (ew + 24.0, eh + 20.0)
    }

    fn drain_events(&mut self) -> bool {
        let mut changed = false;
        while let Ok(ev) = self.rx.try_recv() {
            changed = true;
            match &ev {
                AppEvent::Quit => self.quit = true,
                AppEvent::Redraw => self.island_dirty = true,
                AppEvent::ConfigReloaded => {
                    let prev_hide = self.cfg.dock.enabled && self.cfg.dock.hide_system_bar;
                    let prev_suppress = self.cfg.should_suppress_system_notifications();
                    self.cfg = config::load_or_create_config();
                    self.panels.settings.sync_from_config(&self.cfg);
                    self.panels.search.set_pinned_keys(&self.cfg.dock.pins);
                    self.dock.sync_pins_and_running(
                        &self.cfg.dock,
                        &self.desktop_apps,
                        &self.desktop_state.running_classes,
                        self.desktop_state.active_app.as_deref(),
                    );
                    let next_hide = self.cfg.dock.enabled && self.cfg.dock.hide_system_bar;
                    if prev_hide != next_hide {
                        spawn_sysbar_sync(next_hide);
                    }
                    let next_suppress = self.cfg.should_suppress_system_notifications();
                    if prev_suppress != next_suppress {
                        spawn_sysnotif_sync(next_suppress);
                    }
                    self.island_dirty = true;
                    self.dock.dirty = true;
                }
                AppEvent::SyncSystemBar(hide) => {
                    spawn_sysbar_sync(*hide);
                    self.dock.dirty = true;
                }
                AppEvent::SyncSystemNotifications(suppress) => {
                    spawn_sysnotif_sync(*suppress);
                }
                AppEvent::ReminderFired { title } => {
                    if self.cfg.popups.reminders && !self.panels.controls.state.dnd {
                        self.popups.push(
                            PopupKind::Reminder {
                                title: title.clone(),
                            },
                            self.open,
                        );
                        self.island_dirty = true;
                    }
                }
                AppEvent::NotificationAdded { app, title, body } => {
                    if self.cfg.popups.notifications && !self.panels.controls.state.dnd {
                        self.popups.push(
                            PopupKind::Notification {
                                app: app.clone(),
                                title: title.clone(),
                                body: body.clone(),
                            },
                            self.open,
                        );
                    }
                    self.island_dirty = true;
                }
                AppEvent::ControlsLoaded(snap) => {
                    if self.dock.battery != snap.battery || self.dock.mic_muted != snap.mic_muted {
                        self.dock.battery = snap.battery;
                        self.dock.mic_muted = snap.mic_muted;
                        self.dock.dirty = true;
                    }
                    if self.controls_baseline_seen && !self.open {
                        if ((snap.volume - self.prev_snap.volume).abs() > 0.015
                            || snap.muted != self.prev_snap.muted)
                            && self.cfg.popups.volume
                        {
                            self.popups.push(
                                PopupKind::Volume {
                                    level: snap.volume,
                                    muted: snap.muted,
                                },
                                false,
                            );
                            self.island_dirty = true;
                        } else if snap.has_brightness
                            && (snap.brightness - self.prev_snap.brightness).abs() > 0.015
                            && self.cfg.popups.brightness
                        {
                            self.popups.push(
                                PopupKind::Brightness {
                                    level: snap.brightness,
                                },
                                false,
                            );
                            self.island_dirty = true;
                        } else if snap.mic_muted != self.prev_snap.mic_muted && self.cfg.popups.mic
                        {
                            self.popups.push(
                                PopupKind::Mic {
                                    muted: snap.mic_muted,
                                },
                                false,
                            );
                            self.island_dirty = true;
                        } else if let Some(bat) = snap.battery
                            && self
                                .prev_snap
                                .battery
                                .is_some_and(|p| p.charging != bat.charging)
                            && self.cfg.popups.battery
                        {
                            self.popups.push(
                                PopupKind::Battery {
                                    percent: bat.percent,
                                    charging: bat.charging,
                                },
                                false,
                            );
                            self.island_dirty = true;
                        }
                    }
                    self.prev_snap = snap.clone();
                    self.controls_baseline_seen = true;
                }
                AppEvent::FileDropped(paths) => {
                    self.panels.shelf.add_paths(paths.clone());
                    if let Some(first) = paths.first() {
                        self.panels.tools.set_staged_file(first.clone());
                    }
                    self.open_panel_from_dock(PanelId::Shelf);
                }
                _ => {}
            }

            let target_panel: Option<PanelId> = match &ev {
                AppEvent::MprisUpdated
                | AppEvent::MprisLoaded { .. }
                | AppEvent::LyricsFetched { .. } => Some(PanelId::Music),
                AppEvent::WeatherLoaded { .. }
                | AppEvent::WeatherFailed(_)
                | AppEvent::DrivesLoaded(_) => Some(PanelId::Widgets),
                AppEvent::CalendarSynced | AppEvent::CalendarEventsLoaded(_) => {
                    Some(PanelId::Calendar)
                }
                AppEvent::WallpapersFetched { .. } => Some(PanelId::Wallpapers),
                AppEvent::ClipboardUpdated(_) => Some(PanelId::Clipboard),
                AppEvent::NotificationAdded { .. } => Some(PanelId::Notifications),
                AppEvent::ControlsRefreshed
                | AppEvent::ControlsLoaded(_)
                | AppEvent::WifiNetworksLoaded(_)
                | AppEvent::BtDevicesLoaded(_) => Some(PanelId::Controls),
                AppEvent::TaskMgrTick | AppEvent::TaskMgrSampled { .. } => Some(PanelId::TaskMgr),
                AppEvent::ToolsStatus(_) | AppEvent::ToolsFilePicked(_) => Some(PanelId::Tools),
                AppEvent::ShelfFilesPicked(_) => Some(PanelId::Shelf),
                AppEvent::ScreenTimeTick { .. } => Some(PanelId::ScreenTime),
                _ => None,
            };

            if let Some(pid) = target_panel {
                let theme = self.cfg.theme_colors();
                let lang = self.cfg.lang();
                let mut ctx = PanelCtx {
                    cfg: &mut self.cfg,
                    tx: &self.tx,
                    theme: &theme,
                    lang,
                };
                if self.panels.get_mut(pid).on_event(&ev, &mut ctx)
                    && (self.active_panel == pid
                        || matches!(pid, PanelId::Music | PanelId::Notifications))
                {
                    self.island_dirty = true;
                }
            }
        }
        changed
    }

    fn handle_island_action(&mut self, action: Action, click_x: f32) {
        match action {
            Action::SwitchPanel(id) => self.switch_panel(id),
            Action::OpenSettings => self.switch_panel(PanelId::Settings),
            Action::CollapseIsland => self.set_open(false),
            Action::MusicSeek(_) => {
                if let Some(t) = self.panels.music.seek_fraction_at(click_x) {
                    let act = Action::MusicSeek(t);
                    self.dispatch_panel_action(&act);
                    self.dragging_slider = Some(act);
                }
            }
            Action::MusicVolume(_) => {
                if let Some(t) = self.panels.music.volume_fraction_at(click_x) {
                    let act = Action::MusicVolume(t);
                    self.dispatch_panel_action(&act);
                    self.dragging_slider = Some(act);
                }
            }
            Action::CtrlSetVolume(_) => {
                if let Some(t) = self.panels.controls.volume_fraction_at(click_x) {
                    let act = Action::CtrlSetVolume(t);
                    self.dispatch_panel_action(&act);
                    self.dragging_slider = Some(act);
                }
            }
            Action::CtrlSetBrightness(_) => {
                if let Some(t) = self.panels.controls.brightness_fraction_at(click_x) {
                    let act = Action::CtrlSetBrightness(t);
                    self.dispatch_panel_action(&act);
                    self.dragging_slider = Some(act);
                }
            }
            Action::ToolsScreenshotArea
            | Action::ToolsScreenshotWindow
            | Action::ToolsScreenshotFull => {
                self.dispatch_panel_action(&action);
                self.set_open(false);
            }
            Action::SearchToggleDockPin(idx) => {
                self.toggle_desktop_app_pin(idx);
            }
            Action::SettingsImportSystemPins => {
                self.import_system_panel_pins();
            }
            other => {
                self.dispatch_panel_action(&other);
                if matches!(
                    other,
                    Action::SettingsToggleDock
                        | Action::SettingsSetDockEdge(_)
                        | Action::SettingsToggleDockFloating
                        | Action::SettingsToggleHideSystemBar
                        | Action::SettingsSetDockHide(_)
                ) {
                    if matches!(other, Action::SettingsToggleDock) && self.cfg.dock.enabled {
                        self.dock.sync_pins_and_running(
                            &self.cfg.dock,
                            &self.desktop_apps,
                            &self.desktop_state.running_classes,
                            self.desktop_state.active_app.as_deref(),
                        );
                    }
                    self.dock.dirty = true;
                }
            }
        }
    }

    pub fn sync_dock_and_search_pins(&mut self) {
        self.panels.search.set_pinned_keys(&self.cfg.dock.pins);
        self.dock.sync_pins_and_running(
            &self.cfg.dock,
            &self.desktop_apps,
            &self.desktop_state.running_classes,
            self.desktop_state.active_app.as_deref(),
        );
        self.dock.dirty = true;
        self.island_dirty = true;
    }

    pub fn toggle_desktop_app_pin(&mut self, app_idx: usize) {
        let apps = if !self.panels.search.apps.is_empty() {
            &self.panels.search.apps
        } else {
            &self.desktop_apps
        };
        let Some(app) = apps.get(app_idx).cloned() else {
            return;
        };
        let resolved = crate::dock::resolve_pin_indices(&self.cfg.dock.pins, apps);
        let was_pinned = resolved.contains(&Some(app_idx))
            || self
                .cfg
                .dock
                .pins
                .iter()
                .any(|p| p.eq_ignore_ascii_case(&app.id));
        if was_pinned {
            let mut idx = 0usize;
            self.cfg.dock.pins.retain(|p| {
                let matched_here = resolved.get(idx).copied().flatten() == Some(app_idx)
                    || p.eq_ignore_ascii_case(&app.id);
                idx += 1;
                !matched_here
            });
        } else {
            self.cfg.dock.pins.push(app.id.clone());
        }
        self.cfg.dock.pins_customized = true;
        let _ = config::save_config(&self.cfg);
        self.sync_dock_and_search_pins();
    }

    fn pin_dock_item(&mut self, idx: usize) {
        let Some(item) = self.dock.items.get(idx).cloned() else {
            return;
        };
        let key = if let Some(d_idx) = item.desktop_idx
            && let Some(app) = self.dock.desktop_apps.get(d_idx)
        {
            app.id.clone()
        } else if let Some(cls) = item.wm_class.as_ref().filter(|s| !s.is_empty()) {
            cls.to_ascii_lowercase()
        } else {
            item.id.clone()
        };
        if !key.is_empty()
            && !self
                .cfg
                .dock
                .pins
                .iter()
                .any(|p| p.eq_ignore_ascii_case(&key))
        {
            self.cfg.dock.pins.push(key);
            self.cfg.dock.pins_customized = true;
            let _ = config::save_config(&self.cfg);
            self.sync_dock_and_search_pins();
        }
    }

    fn unpin_dock_item(&mut self, idx: usize) {
        let Some(item) = self.dock.items.get(idx).cloned() else {
            return;
        };
        let desktop_app = item
            .desktop_idx
            .and_then(|d| self.dock.desktop_apps.get(d))
            .cloned();
        let before = self.cfg.dock.pins.len();
        self.cfg.dock.pins.retain(|p| {
            if let Some(pk) = &item.pin_key
                && p.eq_ignore_ascii_case(pk)
            {
                return false;
            }
            if let Some(app) = &desktop_app
                && pin_matches_desktop_app(p, app)
            {
                return false;
            }
            !p.eq_ignore_ascii_case(&item.id)
        });
        if self.cfg.dock.pins.len() != before || !self.cfg.dock.pins_customized {
            self.cfg.dock.pins_customized = true;
            let _ = config::save_config(&self.cfg);
            self.sync_dock_and_search_pins();
        }
    }

    fn move_dock_pin(&mut self, idx: usize, delta: isize) {
        let Some(pin_key) = self.dock.items.get(idx).and_then(|it| it.pin_key.clone()) else {
            return;
        };
        let Some(pos) = self
            .cfg
            .dock
            .pins
            .iter()
            .position(|p| p.eq_ignore_ascii_case(&pin_key))
        else {
            return;
        };
        let target_idx = if delta < 0 {
            self.dock
                .items
                .get(idx.saturating_sub(1))
                .and_then(|it| it.pin_key.as_deref())
                .and_then(|prev_key| {
                    self.cfg
                        .dock
                        .pins
                        .iter()
                        .position(|p| p.eq_ignore_ascii_case(prev_key))
                })
        } else {
            self.dock
                .items
                .get(idx + 1)
                .filter(|it| it.pinned)
                .and_then(|it| it.pin_key.as_deref())
                .and_then(|next_key| {
                    self.cfg
                        .dock
                        .pins
                        .iter()
                        .position(|p| p.eq_ignore_ascii_case(next_key))
                })
        };
        let other_pos = target_idx.unwrap_or_else(|| {
            (pos as isize + delta).clamp(0, self.cfg.dock.pins.len() as isize - 1) as usize
        });
        if other_pos != pos {
            self.cfg.dock.pins.swap(pos, other_pos);
            self.cfg.dock.pins_customized = true;
            let _ = config::save_config(&self.cfg);
            self.sync_dock_and_search_pins();
        }
    }

    pub fn import_system_panel_pins(&mut self) {
        let detected = desktop::detect_system_panel_pins();
        if !detected.is_empty() {
            self.cfg.dock.pins = detected;
            self.cfg.dock.pins_customized = false;
            let _ = config::save_config(&self.cfg);
            self.sync_dock_and_search_pins();
        }
    }

    fn handle_dock_context_action(&mut self, action: Action) {
        match action {
            Action::DockCtxActivate(idx) => {
                if let Some(cls) = self.dock.items.get(idx).and_then(|it| it.wm_class.clone()) {
                    self.pending_window_action = Some(WindowAction::Activate(cls));
                    for (i, it) in self.dock.items.iter_mut().enumerate() {
                        it.active = i == idx;
                    }
                    self.dock.dirty = true;
                }
            }
            Action::DockCtxMinimize(idx) => {
                if let Some(cls) = self.dock.items.get(idx).and_then(|it| it.wm_class.clone()) {
                    self.pending_window_action = Some(WindowAction::Minimize(cls));
                    if let Some(it) = self.dock.items.get_mut(idx) {
                        it.active = false;
                    }
                    self.dock.dirty = true;
                }
            }
            Action::DockCtxNewWindow(idx) => {
                self.dock.launch_item(idx);
            }
            Action::DockCtxPin(idx) => {
                self.pin_dock_item(idx);
            }
            Action::DockCtxUnpin(idx) => {
                self.unpin_dock_item(idx);
            }
            Action::DockCtxMovePrev(idx) => {
                self.move_dock_pin(idx, -1);
            }
            Action::DockCtxMoveNext(idx) => {
                self.move_dock_pin(idx, 1);
            }
            Action::DockCtxCloseWindow(idx) => {
                if let Some(cls) = self.dock.items.get(idx).and_then(|it| it.wm_class.clone()) {
                    self.pending_window_action = Some(WindowAction::Close(cls));
                }
            }
            Action::DockLauncher => {
                self.panels.search.open_launcher();
                self.open_panel_from_dock(PanelId::Search);
            }
            Action::DockCtxImportSystemPins => {
                self.import_system_panel_pins();
            }
            Action::DockCtxOpenSettings => {
                self.panels.settings.section = 3;
                self.panels.settings.sync_from_config(&self.cfg);
                self.open_panel_from_dock(PanelId::Settings);
            }
            Action::SettingsToggleDockFloating => {
                self.cfg.dock.floating = !self.cfg.dock.floating;
                self.panels.settings.sync_from_config(&self.cfg);
                let _ = config::save_config(&self.cfg);
                self.dock.dirty = true;
                self.island_dirty = true;
            }
            Action::SettingsToggleDock => {
                self.cfg.dock.enabled = !self.cfg.dock.enabled;
                self.panels.settings.sync_from_config(&self.cfg);
                let _ = config::save_config(&self.cfg);
                self.tx.send(AppEvent::SyncSystemBar(
                    self.cfg.dock.enabled && self.cfg.dock.hide_system_bar,
                ));
                self.dock.dirty = true;
                self.island_dirty = true;
            }
            _ => {}
        }
    }

    fn dispatch_panel_action(&mut self, action: &Action) {
        let theme = self.cfg.theme_colors();
        let lang = self.cfg.lang();
        let mut ctx = PanelCtx {
            cfg: &mut self.cfg,
            tx: &self.tx,
            theme: &theme,
            lang,
        };
        if self
            .panels
            .get_mut(self.active_panel)
            .on_action(action, &mut ctx)
        {
            self.island_dirty = true;
        }
    }

    /// Computes a stable input hit-region in DIPs for the target island state so the X11/Wayland
    /// input shape does not churn 60x/sec during spring animations and remains easy to hover/click.
    pub fn target_input_rect_dip(&self, sc: SizeClass, hidden_oled: bool) -> RectF {
        let (surf_w, surf_h) = self.surface_dims_dip();
        if self.is_island_hidden_fullscreen() {
            return RectF::new((surf_w - 160.0) * 0.5, 0.0, 160.0, 8.0);
        }
        if hidden_oled {
            return RectF::new((surf_w - 172.0) * 0.5, 0.0, 172.0, 14.0);
        }
        let (tw, th) = island_size_dip(&self.cfg.island, sc);
        let top_y = match (self.cfg.island.shape, sc) {
            (_, SizeClass::Slim) | (Shape::Hanging, _) => 0.0,
            (Shape::Floating, _) => self.cfg.island.top_offset,
        };
        if sc == SizeClass::Expanded {
            let x = ((surf_w - tw) * 0.5 - 6.0).max(0.0);
            let w = (tw + 12.0).min(surf_w - x);
            let h = (top_y + th + 8.0).min(surf_h);
            RectF::new(x, 0.0, w, h)
        } else {
            let w = (tw.max(168.0) + 16.0).min(surf_w);
            let x = ((surf_w - w) * 0.5).max(0.0);
            let h = (top_y + th + 8.0).max(34.0).min(surf_h);
            RectF::new(x, 0.0, w, h)
        }
    }

    /// Renders the island into `self.island_painter` and returns `(w_px, h_px, input_rect_dip, want_kb, bgra)`.
    pub fn draw_island_frame(
        &mut self,
        scale: f32,
        override_size: Option<SizeClass>,
        demo_clock: Option<(&str, &str)>,
    ) -> (u32, u32, Option<RectF>, bool, Vec<u8>) {
        self.island_dirty = false;
        self.island_hits.clear();

        let (surf_w, surf_h) = self.surface_dims_dip();
        let w_px = (surf_w * scale).round() as u32;
        let h_px = (surf_h * scale).round() as u32;
        self.island_painter.begin_frame(w_px, h_px, scale);

        let sc = override_size.unwrap_or_else(|| self.current_size_class());
        let (target_w, target_h) = if let Some(ov) = override_size {
            island_size_dip(&self.cfg.island, ov)
        } else {
            (self.width_spring.value, self.height_spring.value)
        };
        let top_y = match (self.cfg.island.shape, sc) {
            (_, SizeClass::Slim) | (Shape::Hanging, _) => 0.0,
            (Shape::Floating, _) => self.cfg.island.top_offset,
        };
        let rect = RectF::new((surf_w - target_w) * 0.5, top_y, target_w, target_h);
        let sh = shoulder_dip(&self.cfg.island, sc);
        let rad = corner_radius(&self.cfg.island, sc, 1.0);
        let theme = self.cfg.theme_colors();
        let lang = self.cfg.lang();

        let hidden_oled = !self.open
            && self.popups.active.is_none()
            && !self.hovered
            && self.cfg.island.idle == IdleMode::Hidden
            && override_size.is_none();

        if !hidden_oled {
            self.island_painter
                .draw_island_shell(rect, self.cfg.island.shape, rad, sh, &theme);

            if sc == SizeClass::Expanded {
                self.draw_expanded_contents(rect, sh, &theme, lang);
            } else if sc.is_popup() {
                self.popups
                    .draw(&mut self.island_painter, rect, &theme, lang);
            } else if sc != SizeClass::Slim {
                self.draw_collapsed_contents(rect, sh, &theme, lang, demo_clock);
            }
        }

        let input_rect = self.target_input_rect_dip(sc, hidden_oled);
        self.last_island_input_rect = Some(input_rect);
        let want_kb = self.open && self.panels.get(self.active_panel).wants_keyboard();
        let bgra = self.island_painter.to_bgra_premul();
        (w_px, h_px, Some(input_rect), want_kb, bgra)
    }

    fn draw_collapsed_contents(
        &mut self,
        rect: RectF,
        sh: f32,
        theme: &ThemeColors,
        lang: Lang,
        demo_clock: Option<(&str, &str)>,
    ) {
        let inner = RectF::new(
            rect.x + sh + 10.0,
            rect.y + 3.0,
            rect.w - 2.0 * sh - 20.0,
            rect.h - 6.0,
        );
        if let Some(live) = self.panels.music.live_music(theme) {
            let art_s = (inner.h - 2.0).max(16.0);
            let art_r = RectF::new(inner.x, inner.cy() - art_s * 0.5, art_s, art_s);
            if let Some((rgba, aw, ah)) = &live.art_rgba {
                self.island_painter
                    .draw_image_rounded(art_r, 6.0, rgba, *aw, *ah);
            } else {
                self.island_painter
                    .fill_rounded_rect(art_r, 6.0, live.color.scale_alpha(0.3));
                icons::draw_icon(
                    &mut self.island_painter,
                    Icon::Music,
                    art_r.inset(3.0),
                    live.color,
                );
            }
            let title_x = art_r.right() + 8.0;
            let right_w = 56.0;
            let text_w = (inner.right() - right_w - title_x - 4.0).max(20.0);
            self.island_painter.draw_text(
                RectF::new(title_x, inner.y, text_w, inner.h),
                &format!("{} — {}", live.title, live.artist),
                11.0,
                FontWeight::SemiBold,
                theme.text,
                TextAlign::Left,
            );
            let now = Local::now();
            let t_str = demo_clock
                .map(|(t, _)| t.to_string())
                .unwrap_or_else(|| now.format("%H:%M").to_string());
            self.island_painter.draw_text(
                RectF::new(inner.right() - right_w, inner.y, right_w, inner.h),
                &t_str,
                11.0,
                FontWeight::Bold,
                live.color,
                TextAlign::Right,
            );
            return;
        }

        if let Some(cd) = self.panels.widgets.countdown() {
            icons::draw_icon(
                &mut self.island_painter,
                Icon::Timer,
                RectF::new(inner.x + 2.0, inner.cy() - 7.0, 14.0, 14.0),
                theme.accent,
            );
            self.island_painter.draw_text(
                RectF::new(inner.x + 20.0, inner.y, inner.w - 24.0, inner.h),
                &cd,
                11.5,
                FontWeight::Bold,
                theme.text,
                TextAlign::Center,
            );
            return;
        }

        let now = Local::now();
        let (time_s, date_s) = match demo_clock {
            Some((t, d)) => (t.to_string(), d.to_string()),
            None => (
                now.format("%H:%M").to_string(),
                format!(
                    "{} {} {}",
                    i18n::weekday_short(lang, now.weekday()),
                    now.format("%d"),
                    i18n::month_name(lang, now.month())
                        .chars()
                        .take(3)
                        .collect::<String>()
                ),
            ),
        };
        let badge = self.panels.notifications.strip_indicator(theme);
        let right_pad = if badge.is_some() { 26.0 } else { 0.0 };
        let avail_w = inner.w - right_pad;
        let time_w = avail_w * 0.40;
        let date_w = avail_w - time_w - 6.0;
        self.island_painter.draw_text(
            RectF::new(inner.x, inner.y, time_w, inner.h),
            &time_s,
            11.5,
            FontWeight::Bold,
            theme.text,
            TextAlign::Right,
        );
        self.island_painter.draw_text(
            RectF::new(inner.x + time_w + 6.0, inner.y, date_w, inner.h),
            &date_s,
            11.0,
            FontWeight::Regular,
            theme.subtext,
            TextAlign::Left,
        );
        if let Some(ind) = badge
            && let Some(cnt) = ind.badge
        {
            let br = RectF::new(inner.right() - 18.0, inner.cy() - 8.0, 18.0, 16.0);
            self.island_painter.fill_rounded_rect(br, 8.0, theme.accent);
            self.island_painter.draw_text(
                br,
                &cnt,
                9.5,
                FontWeight::Bold,
                Rgba(16, 18, 24, 255),
                TextAlign::Center,
            );
        }
    }

    fn draw_expanded_contents(&mut self, rect: RectF, sh: f32, theme: &ThemeColors, lang: Lang) {
        if rect.h < 42.0 || rect.w < 220.0 {
            return;
        }
        if self.active_panel == PanelId::Settings {
            self.panels.settings.sync_from_config(&self.cfg);
        }
        let tabs = panel_order(&self.cfg.panels);
        let body_x = rect.x + sh + 12.0;
        let body_w = (rect.w - 2.0 * sh - 24.0).max(200.0);

        // Top tab bar (centered icons + settings gear on right)
        let tab_count = tabs.len() + 1; // + Settings
        let slot_w = (body_w / tab_count as f32).min(31.0);
        let row_w = slot_w * tab_count as f32;
        let start_x = body_x + (body_w - row_w) * 0.5;
        let tab_y = rect.y + 8.0;

        for (i, id) in tabs.iter().enumerate() {
            let r = RectF::new(start_x + i as f32 * slot_w, tab_y, slot_w, 26.0);
            let active = *id == self.active_panel;
            icons::draw_icon(
                &mut self.island_painter,
                id.icon(),
                RectF::new(r.cx() - 8.0, r.y + 3.0, 16.0, 16.0),
                if active { theme.text } else { theme.subtext },
            );
            if active {
                self.island_painter
                    .fill_circle(r.cx(), r.bottom() - 1.5, 2.2, theme.text);
            }
            self.island_hits
                .push(HitRegion::new(r, Action::SwitchPanel(*id)));
        }

        // Settings icon at end of tab strip
        let set_r = RectF::new(start_x + tabs.len() as f32 * slot_w, tab_y, slot_w, 26.0);
        let set_active = self.active_panel == PanelId::Settings;
        icons::draw_icon(
            &mut self.island_painter,
            Icon::Settings,
            RectF::new(set_r.cx() - 8.0, set_r.y + 3.0, 16.0, 16.0),
            if set_active {
                theme.text
            } else {
                theme.subtext
            },
        );
        if set_active {
            self.island_painter
                .fill_circle(set_r.cx(), set_r.bottom() - 1.5, 2.2, theme.text);
        }
        self.island_hits
            .push(HitRegion::new(set_r, Action::OpenSettings));

        // Panel content area (wait until shell height is large enough to avoid painting past border)
        let content_h = rect.bottom() - rect.y - 54.0;
        if content_h < 108.0 {
            return;
        }
        let content_area = RectF::new(body_x + 4.0, rect.y + 42.0, body_w - 8.0, content_h);
        self.panels.get_mut(self.active_panel).draw(
            &mut self.island_painter,
            content_area,
            theme,
            lang,
            &mut self.island_hits,
        );
    }
}

fn spawn_sysbar_sync(hide: bool) {
    std::thread::Builder::new()
        .name("sysbar-sync".into())
        .spawn(move || {
            if hide {
                let _ = sysbar::hide_system_bar();
            } else {
                let _ = sysbar::restore_system_bar();
            }
        })
        .ok();
}

fn spawn_sysnotif_sync(suppress: bool) {
    std::thread::Builder::new()
        .name("sysnotif-sync".into())
        .spawn(move || {
            if suppress {
                let _ = sysnotif::suppress_system_notifications();
            } else {
                let _ = sysnotif::restore_system_notifications();
            }
        })
        .ok();
}

impl PlatformHost for App {
    fn handle_input(&mut self, input: PlatformInput) {
        match input {
            PlatformInput::PointerEnter { role, x, y } => match role {
                WindowRole::Island => {
                    let was_hovered = self.hovered;
                    self.hovered = true;
                    self.hover_leave_at = None;
                    if !self.open {
                        if self.hover_enter_at.is_none() {
                            self.hover_enter_at = Some(Instant::now());
                        }
                        if !was_hovered {
                            self.island_dirty = true;
                        }
                    }
                    let _ = (x, y);
                }
                WindowRole::Dock => {
                    self.dock.hover_pos = Some((x, y));
                    self.dock.dirty = true;
                }
            },
            PlatformInput::PointerLeave { role } => match role {
                WindowRole::Island => {
                    let was_hovered = self.hovered;
                    self.hovered = false;
                    self.hover_enter_at = None;
                    self.dragging_slider = None;
                    if self.open {
                        self.hover_leave_at = Some(Instant::now());
                    } else {
                        self.hover_leave_at = None;
                        if was_hovered {
                            self.island_dirty = true;
                        }
                    }
                }
                WindowRole::Dock => {
                    self.dock.hover_pos = None;
                    self.dock.dirty = true;
                }
            },
            PlatformInput::PointerMove { role, x, y } => match role {
                WindowRole::Island => {
                    let inside = self.last_island_input_rect.is_none_or(|r| r.contains(x, y));
                    if inside && !self.hovered {
                        self.hovered = true;
                        self.hover_leave_at = None;
                        if !self.open && self.hover_enter_at.is_none() {
                            self.hover_enter_at = Some(Instant::now());
                            self.island_dirty = true;
                        }
                    }
                    if let Some(drag) = &self.dragging_slider {
                        let next_act = match drag {
                            Action::MusicSeek(_) => {
                                self.panels.music.seek_fraction_at(x).map(Action::MusicSeek)
                            }
                            Action::MusicVolume(_) => self
                                .panels
                                .music
                                .volume_fraction_at(x)
                                .map(Action::MusicVolume),
                            Action::CtrlSetVolume(_) => self
                                .panels
                                .controls
                                .volume_fraction_at(x)
                                .map(Action::CtrlSetVolume),
                            Action::CtrlSetBrightness(_) => self
                                .panels
                                .controls
                                .brightness_fraction_at(x)
                                .map(Action::CtrlSetBrightness),
                            _ => None,
                        };
                        if let Some(a) = next_act {
                            self.dispatch_panel_action(&a);
                        }
                    }
                }
                WindowRole::Dock => {
                    self.dock.hover_pos = Some((x, y));
                    self.dock.dirty = true;
                }
            },
            PlatformInput::ButtonPress { role, x, y, button } => match role {
                WindowRole::Island => {
                    self.dock.close_context_menu();
                    if button == 1 {
                        self.hovered = true;
                        self.hover_enter_at = None;
                        self.hover_leave_at = None;
                        if !self.open {
                            self.opened_by_click = true;
                            self.set_open(true);
                        } else if let Some(hit) = find_hit(&self.island_hits, x, y).cloned() {
                            self.handle_island_action(hit.action, x);
                        }
                    } else if button == 3 && self.open {
                        self.set_open(false);
                    }
                }
                WindowRole::Dock => {
                    if button == 3 {
                        self.dock
                            .open_context_menu(x, y, &self.cfg.dock, self.cfg.lang());
                        return;
                    }
                    if button == 1 && self.dock.context_menu.is_some() {
                        let menu_hit = find_hit(&self.dock.menu_hits, x, y).cloned();
                        self.dock.close_context_menu();
                        if let Some(hit) = menu_hit {
                            self.handle_dock_context_action(hit.action);
                        }
                        return;
                    }
                    if button == 1
                        && let Some(hit) = find_hit(&self.dock.hits, x, y).cloned()
                    {
                        match hit.action {
                            Action::DockLauncher => {
                                self.panels.search.open_launcher();
                                self.open_panel_from_dock(PanelId::Search);
                            }
                            Action::DockSearch => {
                                self.panels.search.open_search();
                                self.open_panel_from_dock(PanelId::Search);
                            }
                            Action::DockClock => {
                                self.open_panel_from_dock(PanelId::Calendar);
                            }
                            Action::DockOpenControls => {
                                self.open_panel_from_dock(PanelId::Controls);
                            }
                            Action::DockToggleMic => {
                                self.dock.mic_muted = !self.dock.mic_muted;
                                self.panels.controls.state.mic_muted = self.dock.mic_muted;
                                crate::panels::controls::set_mic_mute(self.dock.mic_muted);
                                self.dock.dirty = true;
                                if !self.open && self.cfg.popups.mic {
                                    self.popups.push(
                                        PopupKind::Mic {
                                            muted: self.dock.mic_muted,
                                        },
                                        false,
                                    );
                                    self.island_dirty = true;
                                }
                            }
                            Action::DockLaunchApp(idx) => {
                                if let Some(item) = self.dock.items.get(idx)
                                    && item.running
                                    && let Some(cls) = item.wm_class.clone()
                                {
                                    if item.active {
                                        self.pending_window_action =
                                            Some(WindowAction::Minimize(cls));
                                        if let Some(it) = self.dock.items.get_mut(idx) {
                                            it.active = false;
                                        }
                                    } else {
                                        self.pending_window_action =
                                            Some(WindowAction::Activate(cls));
                                        for (i, it) in self.dock.items.iter_mut().enumerate() {
                                            it.active = i == idx;
                                        }
                                    }
                                    self.dock.dirty = true;
                                } else {
                                    self.dock.launch_item(idx);
                                }
                            }
                            _ => {}
                        }
                    }
                }
            },
            PlatformInput::ButtonRelease {
                role: WindowRole::Island,
                ..
            } => {
                self.dragging_slider = None;
            }
            PlatformInput::ButtonRelease { .. } => {}
            PlatformInput::Scroll {
                role: WindowRole::Island,
                delta_y,
            } => {
                if self.panels.get_mut(self.active_panel).on_wheel(delta_y) {
                    self.island_dirty = true;
                }
            }
            PlatformInput::Scroll { .. } => {}
            PlatformInput::Char(ch) => {
                let theme = self.cfg.theme_colors();
                let lang = self.cfg.lang();
                let mut ctx = PanelCtx {
                    cfg: &mut self.cfg,
                    tx: &self.tx,
                    theme: &theme,
                    lang,
                };
                if self.panels.get_mut(self.active_panel).on_char(ch, &mut ctx) {
                    self.island_dirty = true;
                }
            }
            PlatformInput::Key(key) => {
                if key == Key::Escape && self.dock.close_context_menu() {
                    return;
                }
                if key == Key::Escape
                    && self.open
                    && !self.panels.get(self.active_panel).holds_open()
                {
                    self.set_open(false);
                    return;
                }
                let theme = self.cfg.theme_colors();
                let lang = self.cfg.lang();
                let mut ctx = PanelCtx {
                    cfg: &mut self.cfg,
                    tx: &self.tx,
                    theme: &theme,
                    lang,
                };
                if self.panels.get_mut(self.active_panel).on_key(key, &mut ctx) {
                    self.island_dirty = true;
                }
            }
            PlatformInput::DropFiles(paths) => {
                self.panels.shelf.add_paths(paths);
                self.open_panel_from_dock(PanelId::Shelf);
            }
            PlatformInput::DesktopState(ws) => {
                let prev_full = self.desktop_state.has_fullscreen;
                let prev_max = self.desktop_state.has_maximized;
                if ws.active_app != self.desktop_state.active_app {
                    self.dock.close_context_menu();
                }
                self.dock.sync_pins_and_running(
                    &self.cfg.dock,
                    &self.desktop_apps,
                    &ws.running_classes,
                    ws.active_app.as_deref(),
                );
                self.desktop_state = ws;
                if prev_full != self.desktop_state.has_fullscreen
                    || prev_max != self.desktop_state.has_maximized
                {
                    self.island_dirty = true;
                    self.dock.dirty = true;
                }
            }
            PlatformInput::MonitorChanged(_) => {
                self.island_dirty = true;
                self.dock.dirty = true;
            }
        }
    }

    fn tick(&mut self, dt_secs: f32) -> bool {
        let mut changed = self.drain_events();

        // Accurate wall-clock screen time recording + batched disk flushes
        if self.last_screentime_tick.elapsed() >= Duration::from_secs(1) {
            let secs = self.last_screentime_tick.elapsed().as_secs();
            self.last_screentime_tick += Duration::from_secs(secs);
            if let Some(ref active_app) = self.desktop_state.active_app {
                self.panels.screentime.record_seconds(active_app, secs);
            }
            self.panels.screentime.flush_if_due(false);
            self.panels.notes.flush_if_due(false);
        }

        // Interpolate active track progress smoothly between 1.2s MPRIS polls
        self.panels.music.advance_playback(dt_secs);

        // Hover expand / collapse timers
        if !self.open
            && let Some(t0) = self.hover_enter_at
            && t0.elapsed() >= Duration::from_millis(u64::from(self.cfg.island.hover_delay_ms))
        {
            self.hover_enter_at = None;
            self.opened_by_click = false;
            self.set_open(true);
            changed = true;
        }
        if self.open
            && !self.hovered
            && !self.panels.get(self.active_panel).holds_open()
            && self.dragging_slider.is_none()
            && let Some(t0) = self.hover_leave_at
            && t0.elapsed() >= Duration::from_millis(u64::from(self.cfg.island.collapse_delay_ms))
        {
            self.hover_leave_at = None;
            self.set_open(false);
            changed = true;
        }

        if self.popups.tick(self.cfg.popups.duration_ms, self.open) {
            self.island_dirty = true;
            changed = true;
        }
        if self.panels.widgets.tick_timer(&self.tx) {
            self.island_dirty = true;
            changed = true;
        }
        self.panels.calendar.check_due_reminders(&self.tx);

        // Refresh clock every minute
        let min = Local::now().timestamp() / 60;
        if min != self.last_minute_drawn {
            self.last_minute_drawn = min;
            self.island_dirty = true;
            self.dock.dirty = true;
            changed = true;
        }

        self.sync_spring_targets();
        let w_anim = self.width_spring.step(dt_secs);
        let h_anim = self.height_spring.step(dt_secs);
        if w_anim || h_anim {
            self.island_dirty = true;
            changed = true;
        }
        if self.tab_spring.step(dt_secs) {
            self.island_dirty = true;
            changed = true;
        }
        if self.open
            && let Some(interval_ms) = self.panels.get(self.active_panel).tick_ms()
            && self.last_panel_tick.elapsed() >= Duration::from_millis(u64::from(interval_ms))
        {
            self.last_panel_tick = Instant::now();
            self.island_dirty = true;
            changed = true;
        }
        if self.cfg.dock.enabled && self.dock.tick(dt_secs) {
            changed = true;
        }
        changed
    }

    fn island_needs_redraw(&self) -> bool {
        self.island_dirty
    }

    fn dock_needs_redraw(&self) -> bool {
        self.cfg.dock.enabled && self.dock.dirty
    }

    fn render_island(&mut self, scale: f32) -> (u32, u32, Option<RectF>, bool, Vec<u8>) {
        self.draw_island_frame(scale, None, None)
    }

    fn render_dock(&mut self, scale: f32) -> Option<(u32, u32, Option<RectF>, Vec<u8>)> {
        if !self.cfg.dock.enabled {
            return None;
        }
        let w_dip = self.dock.surface_width_dip(&self.cfg.dock);
        let h_dip = self.dock.surface_height_dip(&self.cfg.dock);
        let w_px = (w_dip * scale).round() as u32;
        let h_px = (h_dip * scale).round() as u32;
        self.dock_painter.begin_frame(w_px, h_px, scale);
        let theme = self.cfg.theme_colors();
        let pill = self.dock.draw(
            &mut self.dock_painter,
            RectF::new(0.0, 0.0, w_dip, h_dip),
            &self.cfg.dock,
            &theme,
            None,
        );
        let bgra = self.dock_painter.to_bgra_premul();
        Some((w_px, h_px, Some(pill), bgra))
    }

    fn should_quit(&self) -> bool {
        self.quit
    }

    fn dock_spec(&self) -> Option<DockSurfaceSpec> {
        if !self.cfg.dock.enabled {
            return None;
        }
        let exclusive_zone_dip = match self.cfg.dock.edge {
            DockEdge::Bottom | DockEdge::Top => self.dock.base_surface_height_dip(&self.cfg.dock),
            DockEdge::Left | DockEdge::Right => self.dock.base_surface_width_dip(&self.cfg.dock),
        };
        Some(DockSurfaceSpec {
            edge: self.cfg.dock.edge,
            width_dip: self.dock.surface_width_dip(&self.cfg.dock),
            height_dip: self.dock.surface_height_dip(&self.cfg.dock),
            exclusive_zone_dip,
            floating: self.cfg.dock.floating,
            reserve_space: self.cfg.dock.hide == DockHide::Never,
            auto_hide: matches!(self.cfg.dock.hide, DockHide::Auto | DockHide::OnMaximize),
        })
    }

    fn dock_visible(&self) -> bool {
        if !self.cfg.dock.enabled || self.desktop_state.has_fullscreen {
            return false;
        }
        match self.cfg.dock.hide {
            DockHide::Never => true,
            DockHide::OnMaximize => !self.desktop_state.has_maximized,
            DockHide::Auto => {
                self.open
                    || self.dock.hover_pos.is_some()
                    || self.dock.context_menu.is_some()
                    || self.desktop_state.active_app.is_none()
            }
        }
    }

    fn take_pending_window_action(&mut self) -> Option<WindowAction> {
        self.pending_window_action.take()
    }

    fn take_pending_activate(&mut self) -> Option<String> {
        match self.pending_window_action.take() {
            Some(WindowAction::Activate(cls)) => Some(cls),
            other => {
                self.pending_window_action = other;
                None
            }
        }
    }

    fn is_island_hidden_fullscreen(&self) -> bool {
        !self.open
            && !self.hovered
            && self.popups.active.is_none()
            && self.cfg.island.hide_in_fullscreen
            && self.desktop_state.has_fullscreen
    }

    fn on_shutdown(&mut self) {
        self.panels.screentime.flush_if_due(true);
        self.panels.notes.flush_if_due(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn click_open_does_not_bounce_shut_after_prior_leave() {
        let mut cfg = Config::default();
        cfg.island.collapse_delay_ms = 0;
        let (tx, rx) = EventSender::channel();
        let mut app = App::new(cfg, tx, rx, false);

        // Simulate prior pointer enter & leave while closed
        app.handle_input(PlatformInput::PointerEnter {
            role: WindowRole::Island,
            x: 300.0,
            y: 12.0,
        });
        app.handle_input(PlatformInput::PointerLeave {
            role: WindowRole::Island,
        });
        assert!(!app.hovered);

        // Click collapsed island directly without another PointerEnter
        app.handle_input(PlatformInput::ButtonPress {
            role: WindowRole::Island,
            x: 300.0,
            y: 12.0,
            button: 1,
        });
        assert!(app.open);
        assert!(app.opened_by_click);

        for _ in 0..10 {
            app.tick(0.016);
        }
        assert!(app.open, "click-opened island must not bounce shut");

        // Moving pointer away after open closes cleanly once collapse_delay_ms elapses
        app.handle_input(PlatformInput::PointerLeave {
            role: WindowRole::Island,
        });
        app.tick(0.016);
        assert!(!app.open);
    }

    #[test]
    fn dock_launcher_keeps_island_open_with_cursor_on_dock() {
        let mut cfg = Config::default();
        cfg.dock.enabled = true;
        cfg.island.collapse_delay_ms = 0;
        let (tx, rx) = EventSender::channel();
        let mut app = App::new(cfg, tx, rx, false);

        // Leave island earlier so any stale timer bug would trigger
        app.handle_input(PlatformInput::PointerLeave {
            role: WindowRole::Island,
        });
        let _ = app.render_dock(1.0);
        let launcher_hit = app
            .dock
            .hits
            .iter()
            .find(|h| h.action == Action::DockLauncher)
            .expect("dock launcher hit")
            .rect;

        app.handle_input(PlatformInput::ButtonPress {
            role: WindowRole::Dock,
            x: launcher_hit.cx(),
            y: launcher_hit.cy(),
            button: 1,
        });
        assert!(app.open);
        assert_eq!(app.active_panel, PanelId::Search);
        assert!(!app.hovered);

        for _ in 0..10 {
            app.tick(0.016);
        }
        assert!(
            app.open,
            "dock-opened island must remain open while cursor is on dock"
        );
    }

    #[test]
    fn dock_click_minimizes_active_window_and_activates_inactive_window() {
        let mut cfg = Config::default();
        cfg.dock.enabled = true;
        let (tx, rx) = EventSender::channel();
        let mut app = App::new(cfg, tx, rx, false);

        app.handle_input(PlatformInput::DesktopState(DesktopWindowState {
            active_app: Some("xterm".into()),
            has_fullscreen: false,
            has_maximized: false,
            running_classes: vec!["xterm".into()],
        }));
        let _ = app.render_dock(1.0);
        let idx = app
            .dock
            .items
            .iter()
            .position(|it| it.running && it.active)
            .expect("active running dock item");
        let hit = app
            .dock
            .hits
            .iter()
            .find(|h| h.action == Action::DockLaunchApp(idx))
            .expect("dock app hit")
            .rect;

        // First click on already-active window -> Minimize
        app.handle_input(PlatformInput::ButtonPress {
            role: WindowRole::Dock,
            x: hit.cx(),
            y: hit.cy(),
            button: 1,
        });
        assert_eq!(
            app.take_pending_window_action(),
            Some(WindowAction::Minimize("xterm".into()))
        );

        // Second click on now-inactive window -> Activate
        app.handle_input(PlatformInput::ButtonPress {
            role: WindowRole::Dock,
            x: hit.cx(),
            y: hit.cy(),
            button: 1,
        });
        assert_eq!(
            app.take_pending_window_action(),
            Some(WindowAction::Activate("xterm".into()))
        );
    }

    #[test]
    fn target_input_rect_is_stable_while_open_and_generous_when_slim() {
        let (tx, rx) = EventSender::channel();
        let mut app = App::new(Config::default(), tx, rx, false);

        let slim_rect = app.target_input_rect_dip(SizeClass::Slim, false);
        assert!(slim_rect.h >= 34.0);

        app.set_open(true);
        let (_, _, first_in, _, _) = app.draw_island_frame(1.0, None, None);
        app.tick(0.016);
        let (_, _, second_in, _, _) = app.draw_island_frame(1.0, None, None);
        assert_eq!(
            first_in, second_in,
            "input_rect must stay constant across expansion frames"
        );
        assert!(first_in.unwrap().h >= app.cfg.island.expanded_h);
    }
}
