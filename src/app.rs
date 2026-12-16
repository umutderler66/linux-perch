//! Central App state machine coordinating the Dynamic Island, panels, popups, and Glass Dock.

use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use chrono::Local;

use crate::animation::Spring;
use crate::config::{self, Config, DodgeMode, IdleMode, Rgba, Shape, ThemeColors};
use crate::dock::GlassDock;
use crate::events::{AppEvent, EventSender};
use crate::geometry::{RectF, SizeClass, corner_radius, island_size_dip, shoulder_dip};
use crate::i18n::{self, Lang};
use crate::panels::ai::AiPanel;
use crate::panels::calendar::CalendarPanel;
use crate::panels::clipboard::ClipboardPanel;
use crate::panels::controls::ControlsPanel;
use crate::panels::music::MusicPanel;
use crate::panels::notes::NotesPanel;
use crate::panels::notifications::NotificationsPanel;
use crate::panels::screentime::ScreenTimePanel;
use crate::panels::search::SearchPanel;
use crate::panels::settings::SettingsPanel;
use crate::panels::shelf::ShelfPanel;
use crate::panels::taskmgr::TaskMgrPanel;
use crate::panels::todo::TodoPanel;
use crate::panels::tools::ToolsPanel;
use crate::panels::wallpapers::WallpapersPanel;
use crate::panels::widgets::WidgetsPanel;
use crate::panels::{Key, Panel, PanelCtx, PanelId, panel_order};
use crate::platform::desktop::{self, DesktopApp};
use crate::platform::{DesktopWindowState, PlatformHost, PlatformInput, WindowRole};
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
    pub hovered: bool,
    hover_enter_at: Option<Instant>,
    hover_leave_at: Option<Instant>,
    dragging_slider: Option<Action>,
    pub desktop_state: DesktopWindowState,
    island_hits: Vec<HitRegion>,
    island_painter: Painter,
    dock_painter: Painter,
    pub width_spring: Spring,
    pub height_spring: Spring,
    pub tab_spring: Spring,
    pub island_dirty: bool,
    pub quit: bool,
    last_minute_drawn: i64,
    _watcher: Option<config::watch::ConfigWatcher>,
}

impl App {
    pub fn new(cfg: Config, tx: EventSender, rx: Receiver<AppEvent>, start_settings: bool) -> Self {
        let desktop_apps = desktop::scan_desktop_apps();
        let mut panels = PanelSet::new(&cfg);
        panels.search.set_apps(desktop_apps.clone());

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
            hovered: false,
            hover_enter_at: None,
            hover_leave_at: None,
            dragging_slider: None,
            desktop_state: DesktopWindowState::default(),
            island_hits: Vec::new(),
            island_painter: Painter::new(600, 300, 1.0),
            dock_painter: Painter::new(720, 80, 1.0),
            width_spring: Spring::island(cw),
            height_spring: Spring::island(ch),
            tab_spring: Spring::snappy(0.0),
            island_dirty: true,
            quit: false,
            last_minute_drawn: -1,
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
        let tx = self.tx.clone();
        std::thread::Builder::new()
            .name("bg-poll".into())
            .spawn(move || {
                let mut tick_count = 0u64;
                let mut last_clip = String::new();
                loop {
                    std::thread::sleep(Duration::from_millis(1200));
                    tick_count += 1;
                    tx.send(AppEvent::MprisUpdated);
                    if tick_count.is_multiple_of(2) {
                        tx.send(AppEvent::ControlsRefreshed);
                        tx.send(AppEvent::TaskMgrTick);
                    }
                    if tick_count.is_multiple_of(3)
                        && let Some(cur) = crate::panels::clipboard::read_system_clipboard()
                        && !cur.is_empty()
                        && cur != last_clip
                    {
                        last_clip = cur.clone();
                        tx.send(AppEvent::ClipboardUpdated(cur));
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

    pub fn set_open(&mut self, next_open: bool) {
        if self.open == next_open {
            return;
        }
        self.open = next_open;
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
        self.island_dirty = true;
    }

    pub fn switch_panel(&mut self, next: PanelId) {
        if self.active_panel == next && self.open {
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
        self.island_dirty = true;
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
                AppEvent::ConfigReloaded => {
                    self.cfg = config::load_or_create_config();
                    self.dock.sync_pins_and_running(
                        &self.cfg.dock,
                        &self.desktop_apps,
                        &self.desktop_state.running_classes,
                        self.desktop_state.active_app.as_deref(),
                    );
                }
                AppEvent::ReminderFired { title } => {
                    if self.cfg.popups.reminders {
                        self.popups.push(
                            PopupKind::Reminder {
                                title: title.clone(),
                            },
                            self.open,
                        );
                    }
                }
                AppEvent::NotificationAdded { app, title, body } => {
                    if self.cfg.popups.notifications {
                        self.popups.push(
                            PopupKind::Notification {
                                app: app.clone(),
                                title: title.clone(),
                                body: body.clone(),
                            },
                            self.open,
                        );
                    }
                }
                AppEvent::FileDropped(paths) => {
                    self.panels.shelf.add_paths(paths.clone());
                    if let Some(first) = paths.first() {
                        self.panels.tools.set_staged_file(first.clone());
                    }
                    self.switch_panel(PanelId::Shelf);
                }
                _ => {}
            }

            let theme = self.cfg.theme_colors();
            let lang = self.cfg.lang();
            let mut ctx = PanelCtx {
                cfg: &mut self.cfg,
                tx: &self.tx,
                theme: &theme,
                lang,
            };
            for id in PanelId::TABS {
                if self.panels.get_mut(id).on_event(&ev, &mut ctx) {
                    self.island_dirty = true;
                }
            }
            if self.panels.settings.on_event(&ev, &mut ctx) {
                self.island_dirty = true;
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
            other => {
                self.dispatch_panel_action(&other);
            }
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

        // Hide completely in OLED IdleMode::Hidden unless hovered/open/popup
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

        let input_rect = Some(RectF::new(
            (rect.x - 4.0).max(0.0),
            0.0,
            rect.w + 8.0,
            (rect.bottom() + 6.0).max(18.0),
        ));
        let want_kb = self.open && self.panels.get(self.active_panel).holds_open();
        let bgra = self.island_painter.to_bgra_premul();
        (w_px, h_px, input_rect, want_kb, bgra)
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

        // Panel content area
        let content_area = RectF::new(
            body_x + 4.0,
            rect.y + 42.0,
            body_w - 8.0,
            (rect.bottom() - rect.y - 54.0).max(120.0),
        );
        self.panels.get_mut(self.active_panel).draw(
            &mut self.island_painter,
            content_area,
            theme,
            lang,
            &mut self.island_hits,
        );
    }
}

use chrono::Datelike;

impl PlatformHost for App {
    fn handle_input(&mut self, input: PlatformInput) {
        match input {
            PlatformInput::PointerEnter { role, x, y } => match role {
                WindowRole::Island => {
                    self.hovered = true;
                    self.hover_enter_at = Some(Instant::now());
                    self.hover_leave_at = None;
                    let _ = (x, y);
                }
                WindowRole::Dock => {
                    self.dock.hover_pos = Some((x, y));
                    self.dock.dirty = true;
                }
            },
            PlatformInput::PointerLeave { role } => match role {
                WindowRole::Island => {
                    self.hovered = false;
                    self.hover_enter_at = None;
                    self.hover_leave_at = Some(Instant::now());
                    self.dragging_slider = None;
                }
                WindowRole::Dock => {
                    self.dock.hover_pos = None;
                    self.dock.dirty = true;
                }
            },
            PlatformInput::PointerMove { role, x, y } => match role {
                WindowRole::Island => {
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
                    if button == 1 {
                        if !self.open {
                            self.set_open(true);
                        } else if let Some(hit) = find_hit(&self.island_hits, x, y).cloned() {
                            self.handle_island_action(hit.action, x);
                        }
                    } else if button == 3 && self.open {
                        self.set_open(false);
                    }
                }
                WindowRole::Dock => {
                    if button == 1
                        && let Some(hit) = find_hit(&self.dock.hits, x, y).cloned()
                    {
                        match hit.action {
                            Action::DockLauncher | Action::DockSearch => {
                                self.switch_panel(PanelId::Search);
                            }
                            Action::DockClock => {
                                self.switch_panel(PanelId::Calendar);
                            }
                            Action::DockLaunchApp(idx) => {
                                self.dock.launch_item(idx);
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
                self.switch_panel(PanelId::Shelf);
            }
            PlatformInput::DesktopState(ws) => {
                if let Some(app_cls) = &ws.active_app {
                    self.panels.screentime.record_seconds(app_cls, 1);
                }
                self.dock.sync_pins_and_running(
                    &self.cfg.dock,
                    &self.desktop_apps,
                    &ws.running_classes,
                    ws.active_app.as_deref(),
                );
                self.desktop_state = ws;
                self.island_dirty = true;
            }
            PlatformInput::MonitorChanged(_) => {
                self.island_dirty = true;
                self.dock.dirty = true;
            }
        }
    }

    fn tick(&mut self, dt_secs: f32) -> bool {
        let mut changed = self.drain_events();

        // Hover expand / collapse timers
        if !self.open
            && let Some(t0) = self.hover_enter_at
            && t0.elapsed() >= Duration::from_millis(u64::from(self.cfg.island.hover_delay_ms))
        {
            self.hover_enter_at = None;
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
            changed = true;
        }
        if self.panels.widgets.tick_timer(&self.tx) {
            changed = true;
        }
        self.panels.calendar.check_due_reminders(&self.tx);

        // Refresh clock every minute
        let min = Local::now().timestamp() / 60;
        if min != self.last_minute_drawn {
            self.last_minute_drawn = min;
            changed = true;
            self.dock.dirty = true;
        }

        let sc = self.current_size_class();
        let (tw, th) = island_size_dip(&self.cfg.island, sc);
        self.width_spring.set_target(tw);
        self.height_spring.set_target(th);
        if self.width_spring.step(dt_secs) || self.height_spring.step(dt_secs) {
            self.island_dirty = true;
            changed = true;
        }
        if self.tab_spring.step(dt_secs) {
            self.island_dirty = true;
            changed = true;
        }
        if self.open && self.panels.get(self.active_panel).tick_ms().is_some() {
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
}
