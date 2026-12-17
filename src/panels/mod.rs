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
}
