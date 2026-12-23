//! Hit testing regions and UI actions dispatched by panels and the dock.

use std::path::PathBuf;

use crate::config::{DockEdge, DockHide, IdleMode, Shape};
use crate::geometry::RectF;
use crate::panels::PanelId;

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    // Island & navigation
    SwitchPanel(PanelId),
    OpenSettings,
    CollapseIsland,

    // Music
    MusicPrev,
    MusicPlayPause,
    MusicNext,
    MusicSeek(f32),
    MusicVolume(f32),
    MusicToggleLyrics,

    // Search
    SearchFocus,
    SearchLaunchDesktop(usize),
    SearchToggleDockPin(usize),
    SearchLaunchRecent(usize),
    SearchOpenFile(PathBuf),
    SearchWeb(String),
    SearchCopyCalc(String),

    // AI
    AiOpen(String),

    // Calendar & Reminders
    CalPrevMonth,
    CalNextMonth,
    CalSelectDay(u32),
    CalFocusInput,
    CalDeleteReminder(usize),

    // Todo
    TodoFocusInput,
    TodoToggle(usize),
    TodoDelete(usize),
    TodoToggleCompletedGroup,

    // Notes
    NotesFocus,
    NotesClear,
    NotesCopy,

    // Widgets
    WidgetsOpenDrive(PathBuf),
    WidgetsTimerPreset(u64),
    WidgetsTimerToggle,
    WidgetsTimerReset,
    WidgetsRefreshWeather,

    // Wallpapers
    WallpaperSection(String),
    WallpaperApply(PathBuf),
    WallpaperRefresh,

    // Tools
    ToolsScreenshotArea,
    ToolsScreenshotWindow,
    ToolsScreenshotFull,
    ToolsPickFile,
    ToolsConvertFormat(String),

    // Shelf
    ShelfToggleMode,
    ShelfPickFiles,
    ShelfOpenItem(usize),
    ShelfCopyItem(usize),
    ShelfRemoveItem(usize),
    ShelfClear,

    // Task Manager
    TaskMgrSortCpu,
    TaskMgrSortMem,
    TaskMgrEndPid(u32),

    // Screen Time
    ScreenTimeToday,
    ScreenTimeWeek,
    ScreenTimeClear,

    // Clipboard
    ClipboardFocusFilter,
    ClipboardSelect(usize),
    ClipboardTogglePin(usize),
    ClipboardDelete(usize),
    ClipboardClearUnpinned,

    // Notifications
    NotifDismiss(usize),
    NotifClearAll,

    // Quick Controls
    CtrlSetVolume(f32),
    CtrlToggleMute,
    CtrlSelectSink(String),
    CtrlSetBrightness(f32),
    CtrlToggleWifi,
    CtrlOpenWifiPage,
    CtrlConnectWifi(String),
    CtrlToggleBluetooth,
    CtrlOpenBtPage,
    CtrlConnectBt(String),
    CtrlToggleAirplane,
    CtrlToggleNightLight,
    CtrlToggleEnergySaver,
    CtrlToggleDnd,
    CtrlBackMain,
    CtrlControlsPage(usize),

    // Settings
    SettingsSection(usize),
    SettingsSetLang(String),
    SettingsToggleAutostart,
    SettingsSetShape(Shape),
    SettingsSetTheme(String),
    SettingsSetOpacity(f32),
    SettingsSetIdle(IdleMode),
    SettingsTogglePanel(PanelId),
    SettingsToggleDock,
    SettingsSetDockEdge(DockEdge),
    SettingsToggleDockFloating,
    SettingsToggleHideSystemBar,
    SettingsSetDockHide(DockHide),
    SettingsImportSystemPins,
    SettingsToggleSyncedLyrics,
    SettingsToggleSuppressSysNotif,
    SettingsReportIssue,

    // Dock
    DockLauncher,
    DockSearch,
    DockLaunchApp(usize),
    DockClock,
    DockOpenControls,
    DockToggleMic,
    DockCtxActivate(usize),
    DockCtxMinimize(usize),
    DockCtxNewWindow(usize),
    DockCtxPin(usize),
    DockCtxUnpin(usize),
    DockCtxMovePrev(usize),
    DockCtxMoveNext(usize),
    DockCtxCloseWindow(usize),
    DockCtxImportSystemPins,
    DockCtxOpenSettings,
}

#[derive(Clone, Debug)]
pub struct HitRegion {
    pub rect: RectF,
    pub action: Action,
    pub tooltip: Option<String>,
}

impl HitRegion {
    pub fn new(rect: RectF, action: Action) -> Self {
        Self {
            rect,
            action,
            tooltip: None,
        }
    }

    pub fn with_tooltip(rect: RectF, action: Action, tip: impl Into<String>) -> Self {
        Self {
            rect,
            action,
            tooltip: Some(tip.into()),
        }
    }
}

pub fn find_hit(hits: &[HitRegion], x: f32, y: f32) -> Option<&HitRegion> {
    hits.iter().rev().find(|h| h.rect.contains(x, y))
}
