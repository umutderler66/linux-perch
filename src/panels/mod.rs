//! Panel trait and PanelId registry for all 15 Dynamic Island tabs plus Settings.

pub mod ai;
pub mod calendar;
pub mod clipboard;
pub mod controls;
pub mod music;
pub mod notes;
pub mod notifications;
pub mod screentime;
pub mod search;
pub mod settings;
pub mod shelf;
pub mod taskmgr;
pub mod todo;
pub mod tools;
pub mod wallpapers;
pub mod widgets;

use crate::config::{Config, Rgba, ThemeColors};
use crate::events::{AppEvent, EventSender};
use crate::geometry::RectF;
use crate::i18n::{self, Lang};
use crate::ui::hit::{Action, HitRegion};
use crate::ui::icons::Icon;
use crate::ui::painter::Painter;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum PanelId {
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
}

impl PanelId {
    pub const TABS: [PanelId; 15] = [
        PanelId::Music,
        PanelId::Search,
        PanelId::Ai,
        PanelId::Calendar,
        PanelId::Todo,
        PanelId::Notes,
        PanelId::Widgets,
        PanelId::Wallpapers,
        PanelId::Tools,
        PanelId::Shelf,
        PanelId::TaskMgr,
        PanelId::ScreenTime,
        PanelId::Clipboard,
        PanelId::Notifications,
        PanelId::Controls,
    ];

    pub fn config_name(self) -> &'static str {
        match self {
            PanelId::Music => "music",
            PanelId::Search => "search",
            PanelId::Ai => "ai",
            PanelId::Calendar => "calendar",
            PanelId::Todo => "todo",
            PanelId::Notes => "notes",
            PanelId::Widgets => "widgets",
            PanelId::Wallpapers => "wallpapers",
            PanelId::Tools => "tools",
            PanelId::Shelf => "shelf",
            PanelId::TaskMgr => "taskmgr",
            PanelId::ScreenTime => "screentime",
            PanelId::Clipboard => "clipboard",
            PanelId::Notifications => "notifications",
            PanelId::Controls => "controls",
            PanelId::Settings => "settings",
        }
    }

    pub fn from_config_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "music" => Some(Self::Music),
            "search" => Some(Self::Search),
            "ai" => Some(Self::Ai),
            "calendar" => Some(Self::Calendar),
            "todo" => Some(Self::Todo),
            "notes" => Some(Self::Notes),
            "widgets" => Some(Self::Widgets),
            "wallpapers" => Some(Self::Wallpapers),
            "tools" => Some(Self::Tools),
            "shelf" => Some(Self::Shelf),
            "taskmgr" => Some(Self::TaskMgr),
            "screentime" => Some(Self::ScreenTime),
            "clipboard" => Some(Self::Clipboard),
            "notifications" => Some(Self::Notifications),
            "controls" => Some(Self::Controls),
            _ => None,
        }
    }

    pub fn title(self, lang: Lang) -> &'static str {
        let key = match self {
            PanelId::Music => "panel.music",
            PanelId::Search => "panel.search",
            PanelId::Ai => "panel.ai",
            PanelId::Calendar => "panel.calendar",
            PanelId::Todo => "panel.todo",
            PanelId::Notes => "panel.notes",
            PanelId::Widgets => "panel.widgets",
            PanelId::Wallpapers => "panel.wallpapers",
            PanelId::Tools => "panel.tools",
            PanelId::Shelf => "panel.shelf",
            PanelId::TaskMgr => "panel.taskmgr",
            PanelId::ScreenTime => "panel.screentime",
            PanelId::Clipboard => "panel.clipboard",
            PanelId::Notifications => "panel.notifications",
            PanelId::Controls => "panel.controls",
            PanelId::Settings => "panel.settings",
        };
        i18n::t(lang, key)
    }

    pub fn icon(self) -> Icon {
        match self {
            PanelId::Music => Icon::Music,
            PanelId::Search => Icon::Search,
            PanelId::Ai => Icon::Ai,
            PanelId::Calendar => Icon::Calendar,
            PanelId::Todo => Icon::Todo,
            PanelId::Notes => Icon::Notes,
            PanelId::Widgets => Icon::Widgets,
            PanelId::Wallpapers => Icon::Wallpapers,
            PanelId::Tools => Icon::Tools,
            PanelId::Shelf => Icon::Shelf,
            PanelId::TaskMgr => Icon::TaskMgr,
            PanelId::ScreenTime => Icon::ScreenTime,
            PanelId::Clipboard => Icon::Clipboard,
            PanelId::Notifications => Icon::Notifications,
            PanelId::Controls => Icon::Controls,
            PanelId::Settings => Icon::Settings,
        }
    }
}

pub fn panel_order(names: &[String]) -> Vec<PanelId> {
    let mut out = Vec::new();
    for id in names.iter().filter_map(|n| PanelId::from_config_name(n)) {
        if !out.contains(&id) {
            out.push(id);
        }
    }
    if out.is_empty() {
        PanelId::TABS.to_vec()
    } else {
        out
    }
}

/// Live indicator shown on the collapsed pill (music playing, unread count).
#[derive(Clone, Debug, PartialEq)]
pub struct StripIndicator {
    pub icon: Icon,
    pub color: Rgba,
    pub badge: Option<String>,
}

/// Live track metadata for the collapsed music pill.
#[derive(Clone, Debug)]
pub struct LiveMusic {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub color: Rgba,
    pub art_rgba: Option<(Vec<u8>, u32, u32)>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    Backspace,
    Delete,
    Enter,
    Escape,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    Tab,
    Paste,
    Copy,
    SelectAll,
}

pub struct PanelCtx<'a> {
    pub cfg: &'a mut Config,
    pub tx: &'a EventSender,
    pub theme: &'a ThemeColors,
    pub lang: Lang,
}

pub trait Panel {
    fn id(&self) -> PanelId;
    fn on_open(&mut self, _ctx: &mut PanelCtx) {}
    fn on_close(&mut self, _ctx: &mut PanelCtx) {}
    fn draw(
        &mut self,
        p: &mut Painter,
        area: RectF,
        theme: &ThemeColors,
        lang: Lang,
        hits: &mut Vec<HitRegion>,
    );
    fn on_action(&mut self, action: &Action, ctx: &mut PanelCtx) -> bool;
    fn on_event(&mut self, _event: &AppEvent, _ctx: &mut PanelCtx) -> bool {
        false
    }
    fn on_char(&mut self, _ch: char, _ctx: &mut PanelCtx) -> bool {
        false
    }
    fn on_key(&mut self, _key: Key, _ctx: &mut PanelCtx) -> bool {
        false
    }
    fn on_wheel(&mut self, _delta_y: f32) -> bool {
        false
    }
    fn tick_ms(&self) -> Option<u32> {
        None
    }
    fn wants_keyboard(&self) -> bool {
        false
    }
    fn holds_open(&self) -> bool {
        false
    }
    fn strip_indicator(&self, _theme: &ThemeColors) -> Option<StripIndicator> {
        None
    }
    fn live_music(&self, _theme: &ThemeColors) -> Option<LiveMusic> {
        None
    }
    fn countdown(&self) -> Option<String> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_order_filters_invalid_and_dupes() {
        let names = ["music", "bogus", "controls", "music"]
            .iter()
            .map(|s| (*s).to_string())
            .collect::<Vec<_>>();
        assert_eq!(panel_order(&names), vec![PanelId::Music, PanelId::Controls]);
    }

    #[test]
    fn audited_panels_keep_hit_regions_in_bounds_and_idle_tick_none() {
        use crate::panels::ai::AiPanel;
        use crate::panels::calendar::CalendarPanel;
        use crate::panels::clipboard::ClipboardPanel;
        use crate::panels::controls::{ControlsPanel, ControlsSubPage};
        use crate::panels::music::MusicPanel;
        use crate::panels::notes::NotesPanel;
        use crate::panels::notifications::NotificationsPanel;
        use crate::panels::screentime::ScreenTimePanel;
        use crate::panels::shelf::ShelfPanel;
        use crate::panels::taskmgr::TaskMgrPanel;
        use crate::panels::todo::{TodoItem, TodoPanel};
        use crate::panels::tools::ToolsPanel;
        use crate::panels::wallpapers::WallpapersPanel;
        use crate::panels::widgets::WidgetsPanel;

        let cfg = Config::default();
        let theme = ThemeColors::preset("midnight");
        let mut music = MusicPanel::new();
        assert_eq!(music.tick_ms(), None);
        music.set_demo_state("Track", "Artist", "Album");
        music.state.playing = false;
        assert_eq!(music.tick_ms(), None);

        let mut cal = CalendarPanel::new();
        // August 2026 has 6 rows (starts Saturday, 31 days)
        cal.year = 2026;
        cal.month = 8;
        cal.selected_day = 31;
        cal.set_demo_data();
        cal.year = 2026;
        cal.month = 8;

        let mut todo = TodoPanel::new();
        todo.items = (0..8)
            .map(|i| TodoItem {
                title: format!("Görev {i}"),
                due_date: Some("2026-12-20".into()),
                done: i >= 6,
            })
            .collect();
        todo.show_done = true;

        let mut notes = NotesPanel::new();
        notes.editor.set_text("Satır 1\nSatır 2\nSatır 3");
        assert!(!notes.holds_open());

        let mut widgets = WidgetsPanel::new();
        widgets.set_demo_data();
        widgets.timer_running = false;
        assert_eq!(widgets.tick_ms(), None);

        let mut ctrl = ControlsPanel::new();
        ctrl.set_demo_data();

        let mut clip = ClipboardPanel::new();
        clip.set_demo_data();

        let mut notif = NotificationsPanel::new();
        notif.set_demo_data();

        let mut shelf = ShelfPanel::new();
        shelf.set_demo_data();

        let mut tm = TaskMgrPanel::new();
        tm.set_demo_data();

        let mut st = ScreenTimePanel::new();
        st.record_seconds("firefox", 1200);
        st.record_seconds("kitty", 600);

        let mut panels: Vec<Box<dyn Panel>> = vec![
            Box::new(music),
            Box::new(AiPanel::new(cfg.ai.providers.clone())),
            Box::new(cal),
            Box::new(todo),
            Box::new(notes),
            Box::new(widgets),
            Box::new(WallpapersPanel::new()),
            Box::new(ToolsPanel::default()),
            Box::new(shelf),
            Box::new(tm),
            Box::new(st),
            Box::new(clip),
            Box::new(notif),
            Box::new(ctrl),
        ];

        for (w, h) in [(524.0, 220.0), (464.0, 186.0), (524.0, 110.0)] {
            let area = RectF::new(16.0, 42.0, w, h);
            let mut painter = Painter::new(600, 300, 1.0);
            for lang in [Lang::En, Lang::Tr] {
                for panel in &mut panels {
                    assert_eq!(
                        panel.tick_ms(),
                        None,
                        "idle panel {:?} should not request redraw ticks",
                        panel.id()
                    );
                    let mut hits = Vec::new();
                    panel.draw(&mut painter, area, &theme, lang, &mut hits);
                    assert!(
                        !hits.is_empty(),
                        "panel {:?} emitted no interactive hit regions",
                        panel.id()
                    );
                    for hit in &hits {
                        assert!(
                            hit.rect.w >= 14.0 && hit.rect.h >= 14.0,
                            "tiny hit {:?} on {:?}: {:?}",
                            hit.action,
                            panel.id(),
                            hit.rect
                        );
                        assert!(
                            hit.rect.x >= area.x - 4.0
                                && hit.rect.y >= area.y - 5.0
                                && hit.rect.right() <= area.right() + 4.0
                                && hit.rect.bottom() <= area.bottom() + 6.0,
                            "clipped hit {:?} on {:?} ({w}x{h}): {:?} outside {:?}",
                            hit.action,
                            panel.id(),
                            hit.rect,
                            area
                        );
                    }
                }
            }
        }

        // Verify Controls subpages emit Back + Refresh + list hits inside bounds
        let mut ctrl_sub = ControlsPanel::new();
        ctrl_sub.set_demo_data();
        let area = RectF::new(16.0, 42.0, 524.0, 220.0);
        let mut painter = Painter::new(600, 300, 1.0);
        for sub in [ControlsSubPage::Wifi, ControlsSubPage::Bluetooth] {
            ctrl_sub.subpage = sub;
            let mut hits = Vec::new();
            ctrl_sub.draw(&mut painter, area, &theme, Lang::Tr, &mut hits);
            assert!(hits.iter().any(|h| h.action == Action::CtrlBackMain));
            for hit in &hits {
                assert!(
                    hit.rect.x >= area.x - 2.0
                        && hit.rect.y >= area.y - 2.0
                        && hit.rect.right() <= area.right() + 2.0
                        && hit.rect.bottom() <= area.bottom() + 2.0,
                    "clipped subpage hit {:?}: {:?}",
                    hit.action,
                    hit.rect
                );
            }
        }
    }

    #[test]
    fn controls_grace_prevents_stale_poll_bounce_and_notes_select_all_preserves_text() {
        use crate::panels::controls::{ControlsPanel, ControlsSnapshot};
        use crate::panels::notes::NotesPanel;
        use crate::panels::tools::ToolsPanel;

        let (tx, _rx) = EventSender::channel();
        let mut cfg = Config::default();
        let theme = ThemeColors::preset("midnight");
        let mut ctx = PanelCtx {
            cfg: &mut cfg,
            tx: &tx,
            theme: &theme,
            lang: Lang::Tr,
        };

        // Controls user toggle must not be immediately reverted by an in-flight stale snapshot
        let mut ctrl = ControlsPanel::new();
        ctrl.state.dnd = false;
        assert!(ctrl.on_action(&Action::CtrlToggleDnd, &mut ctx));
        assert!(ctrl.state.dnd);
        let stale = ControlsSnapshot {
            dnd: Some(false),
            ..ControlsSnapshot::default()
        };
        ctrl.apply_snapshot(stale);
        assert!(ctrl.state.dnd, "stale snapshot reverted recent DND toggle");

        // Notes Ctrl+A must select all rather than erasing text
        let mut notes = NotesPanel::new();
        notes.editor.set_text("Önemli not");
        notes.editor.focused = true;
        assert!(notes.on_key(Key::SelectAll, &mut ctx));
        assert_eq!(notes.editor.text, "Önemli not");
        assert!(notes.editor.selected_all);

        // Tools clicking format button without staged file returns true with feedback status
        let mut tools = ToolsPanel::default();
        assert!(tools.on_action(&Action::ToolsConvertFormat("png".into()), &mut ctx));
        assert!(tools.status.is_some());
    }
}
