//! English translation strings.

pub fn lookup(key: &str) -> Option<&'static str> {
    Some(match key {
        // Panels
        "panel.music" => "Music",
        "panel.search" => "Search",
        "panel.ai" => "AI",
        "panel.calendar" => "Calendar",
        "panel.todo" => "Todo",
        "panel.notes" => "Notes",
        "panel.widgets" => "Widgets",
        "panel.wallpapers" => "Wallpapers",
        "panel.tools" => "Tools",
        "panel.shelf" => "File shelf",
        "panel.taskmgr" => "Task Manager",
        "panel.screentime" => "Screen time",
        "panel.clipboard" => "Clipboard",
        "panel.notifications" => "Notifications",
        "panel.controls" => "Quick Controls",
        "panel.settings" => "Settings",

        // Music
        "music.nothing" => "Nothing playing",
        "music.hint" => "Play something in Spotify, Firefox, or any MPRIS player",
        "music.lyrics_off" => "Synced lyrics are off (enable in Settings)",
        "music.lyrics_wait" => "Looking for synced lyrics…",
        "music.lyrics_none" => "No synced lyrics found",

        // Search
        "search.placeholder" => "Search apps, calculate (e.g. 24*7), or type web query…",
        "search.launcher_placeholder" => "Filter applications…",
        "search.recent" => "Recent",
        "search.apps" => "Applications",
        "search.all_apps" => "All Applications",
        "search.files" => "Files",
        "search.calc" => "Result",
        "search.web" => "Search the web for",
        "search.empty" => "No matches found",

        // AI
        "ai.subtitle" => "Open your favorite AI assistant in one click",

        // Calendar
        "cal.placeholder" => "e.g. call mum 6pm, tea in 5 min",
        "cal.understood" => "Scheduled for",
        "cal.empty" => "No reminders or events on this day",
        "cal.reminders" => "Reminders",
        "cal.events" => "Calendar Events",

        // Todo
        "todo.placeholder" => "Add a task (e.g. pay rent friday)…",
        "todo.done_group" => "done",
        "todo.empty" => "All caught up! Add a task above.",
        "todo.overdue" => "Overdue",

        // Notes
        "notes.placeholder" => "Jot down quick notes — saved automatically…",
        "notes.clear" => "Clear",
        "notes.copy" => "Copy",
        "notes.chars" => "chars",

        // Widgets
        "widgets.weather" => "Weather",
        "widgets.drives" => "Drives",
        "widgets.timer" => "Timer",
        "widgets.wind" => "Wind",
        "widgets.free" => "free",
        "widgets.start" => "Start",
        "widgets.pause" => "Pause",
        "widgets.reset" => "Reset",

        // Wallpapers
        "wall.calm" => "Calm",
        "wall.nature" => "Nature",
        "wall.space" => "Space",
        "wall.minimal" => "Minimal",
        "wall.daily" => "Daily",
        "wall.apply" => "Apply",
        "wall.loading" => "Fetching wallpapers…",

        // Tools
        "tools.screenshot" => "Screenshot",
        "tools.area" => "Area",
        "tools.window" => "Window",
        "tools.fullscreen" => "Full Screen",
        "tools.convert" => "Local Converter",
        "tools.pick_file" => "Drop or pick a file to convert locally",
        "tools.pick_btn" => "Pick file",
        "tools.converted" => "Saved next to original",

        // File Shelf
        "shelf.copy" => "Copy",
        "shelf.move" => "Move",
        "shelf.add" => "+ Add",
        "shelf.empty" => "Drop files onto the island or click + Add",
        "shelf.clear" => "Clear",

        // Task Manager
        "taskmgr.cpu" => "CPU",
        "taskmgr.mem" => "Memory",
        "taskmgr.end" => "End",
        "taskmgr.sort_cpu" => "Sort: CPU",
        "taskmgr.sort_mem" => "Sort: RAM",

        // Screen time
        "screentime.today" => "Today",
        "screentime.week" => "Last 7 days",
        "screentime.clear" => "Clear history",
        "screentime.empty" => "No app usage recorded yet",

        // Clipboard
        "clip.placeholder" => "Filter clipboard history…",
        "clip.empty" => "Clipboard history is empty",
        "clip.pinned" => "Pinned",
        "clip.clear" => "Clear unpinned",

        // Notifications
        "notif.empty" => "No notifications",
        "notif.clear_all" => "Clear all",

        // Quick Controls
        "ctrl.volume" => "Volume",
        "ctrl.brightness" => "Brightness",
        "ctrl.wifi" => "Wi-Fi",
        "ctrl.bluetooth" => "Bluetooth",
        "ctrl.airplane" => "Airplane",
        "ctrl.nightlight" => "Night Light",
        "ctrl.energy" => "Power Saver",
        "ctrl.dnd" => "Do Not Disturb",
        "ctrl.dock" => "Glass Dock",
        "ctrl.back" => "Back",
        "ctrl.on" => "On",
        "ctrl.off" => "Off",
        "ctrl.unavailable" => "Unavailable",
        "ctrl.scanning" => "Scanning…",
        "ctrl.empty" => "Nothing found",

        // Popups
        "popup.volume" => "Volume",
        "popup.muted" => "Muted",
        "popup.brightness" => "Brightness",
        "popup.mic_on" => "Mic On",
        "popup.mic_off" => "Mic Muted",
        "popup.caps_on" => "Caps Lock On",
        "popup.caps_off" => "Caps Lock Off",
        "popup.reminder" => "Reminder",
        "popup.timer_done" => "Timer finished!",

        // Settings
        "set.general" => "General",
        "set.appearance" => "Appearance",
        "set.tabs" => "Tabs",
        "set.dock" => "Dock",
        "set.about" => "About",
        "set.language" => "Language",
        "set.autostart" => "Start at login",
        "set.shape" => "Island shape",
        "set.shape_hanging" => "Hanging notch",
        "set.shape_floating" => "Floating pill",
        "set.theme" => "Theme",
        "set.opacity" => "Opacity",
        "set.idle" => "Closed display",
        "set.dock_enable" => "Glass Dock",
        "set.dock_edge" => "Dock edge",
        "set.dock_floating" => "Floating dock",
        "set.hide_sysbar" => "Hide system bars",
        "set.dock_hide" => "Auto-hide dock",
        "set.dock_import" => "Import panel pins",
        "set.suppress_sys_notif" => "Hide system notification popups",
        "set.version" => "Version",
        "set.developer" => "Developer",
        "set.data_dir" => "Config & data stored locally",
        "set.report_issue" => "Report Issue",

        // Dock Context Menu
        "dock.ctx.open" => "Open",
        "dock.ctx.new_window" => "New Window",
        "dock.ctx.bring_front" => "Bring to Front",
        "dock.ctx.minimize" => "Minimize",
        "dock.ctx.pin" => "Pin to Dock",
        "dock.ctx.unpin" => "Unpin from Dock",
        "dock.ctx.move_left" => "Move Left",
        "dock.ctx.move_right" => "Move Right",
        "dock.ctx.move_up" => "Move Up",
        "dock.ctx.move_down" => "Move Down",
        "dock.ctx.close" => "Close Window",
        "dock.ctx.add_app" => "Add App…",
        "dock.ctx.import_pins" => "Import from System Panel",
        "dock.ctx.settings" => "Dock Settings",
        "dock.ctx.floating" => "Toggle Floating",
        "dock.ctx.disable" => "Turn Off Dock",
        _ => return None,
    })
}
