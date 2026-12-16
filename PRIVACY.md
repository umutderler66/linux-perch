# Privacy Policy

`linux-perch` collects **zero telemetry**, **zero analytics**, and requires **no account**.

## Local Storage

All user configuration and state remain strictly on your Linux machine under XDG directories:

| Data | Location | Notes |
|---|---|---|
| Configuration | `~/.config/linux-perch/config.toml` | Hot-reloaded; edited locally |
| Notes | `~/.local/share/linux-perch/notes.json` | Auto-saved locally |
| Reminders | `~/.local/share/linux-perch/reminders.json` | Purged 7 days after firing |
| Todo list | `~/.local/share/linux-perch/todo.json` | Local only |
| Clipboard history | `~/.local/share/linux-perch/clipboard.json` | Up to 200 items |
| Notifications | `~/.local/share/linux-perch/notifications.json` | Local feed |
| File shelf | `~/.local/share/linux-perch/shelf.json` | Stores file paths only |
| Screen time | `~/.local/share/linux-perch/screentime.json` | App class & seconds only; 14-day retention |
| Wallpapers cache | `~/.local/share/linux-perch/wallpapers/` | Only when fetched manually |

## Optional Network Requests

Network calls happen **only** when you explicitly trigger or enable a feature:

| Feature | Host | When | What is sent |
|---|---|---|---|
| Weather widget | `geocoding-api.open-meteo.com`, `api.open-meteo.com` | Opening Widgets or pressing Refresh | Configured city name & resolved coordinates |
| Synced lyrics (off by default) | `lrclib.net` | Only if `music.synced_lyrics = true` while a track plays | Track title & artist |
| Wallpapers refresh | `picsum.photos` | Pressing Refresh in Wallpapers tab | Section keyword |
| Calendar feeds | User-configured `.ics` URLs | Every 30 min if `[calendar] ics_feeds` is populated | HTTP GET to your URL |
| Web search / AI shortcuts | Your default browser via `xdg-open` | Only when you click an AI card or Web Search row | Opens URL in your browser |
