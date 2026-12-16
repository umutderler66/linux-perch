# Architecture

`linux-perch` is a pure-Rust desktop overlay built with zero GTK, Qt, Electron, or WebView dependencies. A single stripped release binary (~8.4 MB) renders directly to Wayland (`wlr-layer-shell` + `wl_shm`) or X11 (`x11rb` + EWMH + ARGB + XShape) using `tiny-skia` and `cosmic-text`.

## Module Map

| Module | Responsibility |
|---|---|
| `src/main.rs` | CLI parsing (`clap`), Wayland -> X11 auto fallback, headless modes |
| `src/app.rs` | Central `App` state machine (`PlatformHost`), spring transitions, hover/collapse timers, event draining |
| `src/config/` | TOML config (`config.toml`), 8 theme presets, XDG paths, `notify` live hot-reload |
| `src/storage.rs` | Atomic JSON persistence (`.tmp` -> rename) with `.bad` recovery |
| `src/i18n/` | English (`en`) and Turkish (`tr`) strings + system locale detection |
| `src/geometry.rs` | DPI-aware island & dock rectangles, concave shoulder arc geometry |
| `src/animation.rs` | Spring physics, wavy seek bar curve, Catmull-Rom sparkline smoothing |
| `src/ui/` | `Painter` (`tiny-skia` + `cosmic-text`), 50+ procedural vector icons, hit regions, text inputs, scrollbars |
| `src/platform/` | `wayland.rs` (`smithay-client-toolkit`), `x11.rs` (`x11rb`), `dbus.rs` (`zbus` MPRIS2/UPower), `desktop.rs` (`.desktop` scanner & launcher) |
| `src/panels/` | 15 Dynamic Island tabs (`Panel` trait) + interactive `settings.rs` |
| `src/popups.rs` | OSD popups (`Level` and `Popup` size classes) with `can_wait` queue |
| `src/dock/` | Optional Glass Dock (`GlassDock`) + Gaussian hover magnification (`Lens`) |
| `src/shots.rs` | Headless high-DPI gallery renderer (`--screenshots <DIR>`) |

## Rendering & Input Regions

1. Both Wayland and X11 allocate a surface covering the maximum `Expanded` footprint so the surface never resizes or flickers during spring animations.
2. On every frame where the active bounding box changes, `linux-perch` updates the Wayland `wl_surface.set_input_region` or X11 `shape::rectangles(..., SK::INPUT)` to cover only the currently visible pill, making surrounding transparent pixels completely click-through.
3. All background work (MPRIS polling, weather, lyrics, `.ics` sync, clipboard polling, `/proc` sampling) runs off the UI loop and communicates via `EventSender` (`mpsc` + `calloop::ping`).

## Testing Strategy

- **Pure logic tests**: geometry scaling, springs, curves, EN/TR reminder parsing, `.ics` parsing, math expression evaluator, `/proc` parsing, image format conversion, config round-trip, atomic storage recovery.
- **Headless visual verification**: `shots::render_gallery` renders all 12 showcase PNGs at `2.0x` scale and verifies PNG validity; `tests/core_integration.rs` renders every single panel in both English and Turkish.
- **Live X11 E2E smoke test**: `xvfb-run` launches `--backend x11 --dock --smoke-exit-ms 1500` against a real virtual X display server.
