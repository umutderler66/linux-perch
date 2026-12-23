<div align="center">

# linux-perch

**A lightweight Dynamic Island and optional glass dock for Linux (Wayland & X11). Pure Rust, zero GTK/WebView.**

[![CI](https://github.com/umutderler66/linux-perch/actions/workflows/ci.yml/badge.svg)](https://github.com/umutderler66/linux-perch/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
![Pure Rust](https://img.shields.io/badge/Rust-Pure%20Rust-orange)
![Wayland & X11](https://img.shields.io/badge/Display-Wayland%20%7C%20X11-2be4ea)

[English](README.md) · [Türkçe](README.tr.md)

<br>

![Closed Dynamic Island](docs/screenshots/closed.png)

</div>

`linux-perch` sits cleanly at the top edge of your Linux desktop as a compact hanging notch (or floating pill) showing the time, date, or currently playing track. Hover or click to expand into 15 built-in panels — music with wavy seek & synced lyrics, app/math search, AI shortcuts, calendar & natural-language reminders, todos, notes, weather/drives/timer, wallpapers, screenshots & local converter, file shelf, `/proc` task manager, screen time, clipboard history, notifications, and quick system controls — plus an optional **Glass Dock**.

- **Pure Rust & tiny.** Compiles to a single ~8.4 MB stripped release binary with zero GTK, Qt, Electron, or WebView runtime dependencies (`tiny-skia` + `cosmic-text` + `smithay-client-toolkit` + `x11rb` + `zbus`).
- **Dual Wayland + X11.** Automatically uses `zwlr_layer_shell_v1` on Wayland compositors and falls back transparently to X11 (EWMH + ARGB + XShape click-through).
- **Private by design.** No account, no telemetry. All data stays locally in `~/.config/linux-perch/` and `~/.local/share/linux-perch/`.
- **Bilingual (EN / TR).** Automatic locale detection and live switching between English and Türkçe, including natural-language reminders in both languages.

---

## Showcase

| | |
|---|---|
| **Music (MPRIS2 + LRCLIB)** — album art, wavy animated seek bar, volume, and optional synced lyrics.<br>![Music](docs/screenshots/music.png) | **Quick Controls** — PipeWire/PulseAudio volume, backlight brightness, battery, Wi-Fi, Bluetooth, Airplane, Night Light, Power Saver, DND.<br>![Controls](docs/screenshots/controls.png) |
| **Calendar & Reminders** — natural-language reminders in EN & TR (`"call mum 6pm"`, `"yarın 14:30 toplantı"`, `"10 dk sonra çay"`) + `.ics` feeds.<br>![Calendar](docs/screenshots/calendar.png) | **Search & Calculator** — `.desktop` fuzzy app launcher, built-in math evaluator (`sqrt`, `sin`, `cos`, `^`), home files, web query.<br>![Search](docs/screenshots/search.png) |
| **Widgets** — Open-Meteo weather, mounted drives, and countdown timer with live collapsed pill indicator.<br>![Widgets](docs/screenshots/widgets.png) | **Task Manager (`/proc`)** — zero-dependency CPU & RAM Catmull-Rom sparklines, sortable process list, and `SIGTERM` end task.<br>![Task Manager](docs/screenshots/taskmgr.png) |
| **Clipboard History** — up to 200 items via `wl-paste`/`xclip`/`xsel`, pin/unpin, instant search filter.<br>![Clipboard](docs/screenshots/clipboard.png) | **Notifications** — unified feed with unread badge count; automatically suppresses duplicate native desktop popups (GNOME, KDE, XFCE, Cinnamon, MATE, Dunst, SwayNC, Mako) and restores them on exit (toggle in **Settings → General** or `--keep-system-notifications`).<br>![Notifications](docs/screenshots/notifications.png) |
| **File Shelf** — drag-and-drop paths via Wayland `wl_data_device`, Copy/Move mode toggle.<br>![File Shelf](docs/screenshots/shelf.png) | **OSD Popups** — compact volume, brightness, mic, Caps Lock, battery, and reminder pills.<br>![OSD Popup](docs/screenshots/popup.png) |

### Optional Glass Dock (Off by Default)

`linux-perch` installs and starts with **Glass Dock off by default** so your existing desktop bar stays untouched. Toggle Glass Dock **ON / OFF anytime** directly inside the Island (**Settings → Dock**), set `[dock] enabled = true` in `config.toml`, or launch with `--dock`.

When Glass Dock is enabled, `linux-perch` **automatically hides your native desktop bar(s)** (Ubuntu/GNOME Dock, Dash to Dock, Dash to Panel, optional Hide Top Bar extension, and XFCE/Cinnamon/MATE/KDE panels) and **automatically restores them** the moment you toggle Glass Dock off or exit `linux-perch` (pass `--keep-system-bar` to keep both visible). On first run it **automatically imports pinned apps from your active desktop panel** (or anytime via **Settings → Dock → Import panel pins**). Click the **Start** grid icon on the dock to add/remove apps in the Launcher (`+` / `✓`), left-click an active running app icon to minimize/restore it, or **right-click** any icon or the dock background for quick actions (New Window, Minimize/Bring to Front, Pin/Unpin, Reorder, Close Window, and Dock Settings).

![Glass Dock](docs/screenshots/dock.png)

---

## Desktop & Compositor Support

| Environment | Protocol | Status | Notes |
|---|---|---|---|
| **Hyprland, Sway, Niri, River, Wayfire** | Wayland (`wlr-layer-shell`) | Full support | Overlay/Top layers, click-through `wl_surface` input region, exclusive zone |
| **KDE Plasma 6 (Wayland)** | Wayland (`wlr-layer-shell`) | Full support | Supports `zwlr_layer_shell_v1` natively |
| **COSMIC** | Wayland (`wlr-layer-shell`) | Full support | Native layer-shell support |
| **i3, bspwm, Openbox, XFCE, Cinnamon, MATE, KDE X11, Ubuntu X11** | X11 (`x11rb` + EWMH + XShape) | Full support | ARGB transparency, XRandR primary monitor, XShape click-through, fullscreen/maximize dodge |
| **GNOME Wayland (Mutter)** | XWayland fallback | Fallback | GNOME Mutter does not implement `zwlr_layer_shell_v1`; `--backend auto` falls back cleanly to XWayland/X11 |

---

## Installation

### Automatic One-Command Install

`./install.sh` automatically installs required system packages (`apt`, `dnf`, `pacman`, `zypper`), sets up Rust (`rustup default stable`) if missing, builds the release binary, installs `~/.local/bin/linux-perch` + `.desktop` entry, and adds `~/.local/bin` to your shell `PATH`. Glass Dock starts **off by default** and can be toggled on anytime from **Settings → Dock** (which automatically hides your native desktop bar and restores it when turned off):

```bash
git clone https://github.com/umutderler66/linux-perch.git
cd linux-perch
./install.sh --run                    # install and launch Dynamic Island (Glass Dock off by default)
./install.sh --autostart --run        # install, autostart on login, and launch immediately
./install.sh --systemd                # or install/enable as a systemd --user service
```

### Common Commands & Useful Options

```bash
# Update from GitHub, rebuild, and restart
cd ~/linux-perch && git pull && ./install.sh --run

# Optional: install and start with Glass Dock enabled immediately (auto-hides native bar)
./install.sh --dock --run

# Optional: autostart on login with Glass Dock enabled
./install.sh --dock --autostart --run

# Try Glass Dock without hiding your native Ubuntu/desktop dock/panel
linux-perch --dock --keep-system-bar

# Manually restore a previously hidden native desktop dock/bar
linux-perch --restore-system-bar

# Uninstall linux-perch completely and restore the native desktop bar
./install.sh --uninstall
```

### Manual Cargo Build

```bash
sudo apt-get update && sudo apt-get install -y build-essential pkg-config libxkbcommon-dev libwayland-dev curl xclip scrot
cargo build --release
./target/release/linux-perch
```

---

## CLI Flags

| Flag | Description |
|---|---|
| `--backend auto\|wayland\|x11\|headless` | Force a display backend (`auto` tries Wayland first, then X11) |
| `--dock` / `--no-dock` | Override `[dock] enabled` for this session |
| `--keep-system-bar` / `--hide-system-bar` | Keep or force-hide the desktop's native dock/panel while Glass Dock is active |
| `--restore-system-bar` | Restore any previously hidden native desktop dock/panel and exit |
| `--keep-system-notifications` | Keep native desktop notification popups visible even while Island notifications are active |
| `--restore-system-notifications` | Restore any previously suppressed native notification popups and exit |
| `--settings` | Launch expanded directly on the Settings tab |
| `--check-env` | Print diagnostics (DE, Wayland/X11, MPRIS players, battery, CLI utilities) |
| `--print-default-config` | Print default `config.toml` |
| `--screenshots <DIR>` | Render all 12 showcase PNGs headlessly into `<DIR>` |
| `--install-autostart` / `--uninstall-autostart` | Manage `~/.config/autostart/linux-perch.desktop` (combine with `--dock` to autostart Glass Dock) |
| `--smoke-exit-ms <MS>` | Clean timed exit for headless/Xvfb CI smoke tests |

---

## What Goes Online

`linux-perch` makes **zero** background requests by default. External hosts are contacted only when you invoke or enable a specific feature (details in [PRIVACY.md](PRIVACY.md)):

| Feature | Service | Trigger |
|---|---|---|
| Weather widget | Open-Meteo (`open-meteo.com`) | Opening Widgets or clicking Refresh |
| Synced lyrics (off by default) | LRCLIB (`lrclib.net`) | Enabling `music.synced_lyrics = true` |
| Wallpapers Refresh | Picsum (`picsum.photos`) | Clicking Refresh inside Wallpapers |
| Calendar Feeds | Your `.ics` link | Populating `[calendar] ics_feeds` |

---

## Reporting Issues & Support

Found a bug or experiencing an issue? Open a report on the [GitHub Issues](https://github.com/umutderler66/linux-perch/issues/new/choose) page.

When reporting a bug, please run the diagnostic command below and paste its output into your issue (along with any relevant errors from `/tmp/linux-perch.log`):

```bash
linux-perch --check-env
```

---

## Developer, Attribution & License

- **Developer:** [umutderler66](https://github.com/umutderler66)
- **Inspiration:** [Rover1218/PixelPerch](https://github.com/Rover1218/PixelPerch) (MIT) — clean-room native Linux implementation.
- **License:** MIT — see [LICENSE](LICENSE) and [NOTICE.md](NOTICE.md).
