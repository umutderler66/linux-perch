//! Native Linux platform integrations: Wayland, X11, D-Bus (MPRIS2/UPower), and XDG desktop.

pub mod dbus;
pub mod desktop;
pub mod sysbar;
pub mod sysnotif;
pub mod wayland;
pub mod x11;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::config::{DockEdge, Rgba};
use crate::geometry::{RectF, RectI};
use crate::panels::Key;

static SHUTDOWN_REQUESTED: AtomicBool = AtomicBool::new(false);

extern "C" fn handle_shutdown_signal(_sig: i32) {
    SHUTDOWN_REQUESTED.store(true, Ordering::SeqCst);
}

/// Registers SIGINT/SIGTERM/SIGHUP handlers so the loop can exit gracefully and restore the system bar.
pub fn install_signal_handlers() {
    unsafe extern "C" {
        fn signal(sig: i32, handler: extern "C" fn(i32)) -> usize;
    }
    const SIGHUP: i32 = 1;
    const SIGINT: i32 = 2;
    const SIGTERM: i32 = 15;
    // SAFETY: `handle_shutdown_signal` only performs an atomic store, which is async-signal-safe.
    unsafe {
        signal(SIGHUP, handle_shutdown_signal);
        signal(SIGINT, handle_shutdown_signal);
        signal(SIGTERM, handle_shutdown_signal);
    }
}

pub fn shutdown_requested() -> bool {
    SHUTDOWN_REQUESTED.load(Ordering::SeqCst)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WindowRole {
    Island,
    Dock,
}

#[derive(Clone, Debug)]
pub struct MonitorInfo {
    pub name: String,
    pub rect: RectI,
    pub scale: f32,
}

impl Default for MonitorInfo {
    fn default() -> Self {
        Self {
            name: "default".to_string(),
            rect: RectI {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            },
            scale: 1.0,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DesktopWindowState {
    pub active_app: Option<String>,
    pub has_fullscreen: bool,
    pub has_maximized: bool,
    pub running_classes: Vec<String>,
}

#[derive(Clone, Debug)]
pub enum PlatformInput {
    PointerEnter {
        role: WindowRole,
        x: f32,
        y: f32,
    },
    PointerLeave {
        role: WindowRole,
    },
    PointerMove {
        role: WindowRole,
        x: f32,
        y: f32,
    },
    ButtonPress {
        role: WindowRole,
        x: f32,
        y: f32,
        button: u32,
    },
    ButtonRelease {
        role: WindowRole,
        x: f32,
        y: f32,
        button: u32,
    },
    Scroll {
        role: WindowRole,
        delta_y: f32,
    },
    Char(char),
    Key(Key),
    DropFiles(Vec<PathBuf>),
    DesktopState(DesktopWindowState),
    MonitorChanged(MonitorInfo),
}

#[derive(Clone, Debug)]
pub struct RenderTarget<'a> {
    pub role: WindowRole,
    pub width_px: u32,
    pub height_px: u32,
    pub scale: f32,
    pub input_rect_dip: Option<RectF>,
    pub keyboard_focus: bool,
    pub visible: bool,
    pub bgra_premul: &'a [u8],
}

#[derive(Clone, Debug, PartialEq)]
pub struct DockSurfaceSpec {
    pub edge: DockEdge,
    pub width_dip: f32,
    pub height_dip: f32,
    pub exclusive_zone_dip: f32,
    pub floating: bool,
    pub reserve_space: bool,
    pub auto_hide: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WindowAction {
    Activate(String),
    Minimize(String),
    Close(String),
}

pub trait PlatformHost {
    fn handle_input(&mut self, input: PlatformInput);
    fn tick(&mut self, dt_secs: f32) -> bool;
    fn island_needs_redraw(&self) -> bool;
    fn dock_needs_redraw(&self) -> bool;
    fn render_island(&mut self, scale: f32) -> (u32, u32, Option<RectF>, bool, Vec<u8>);
    fn render_dock(&mut self, scale: f32) -> Option<(u32, u32, Option<RectF>, Vec<u8>)>;
    fn should_quit(&self) -> bool;

    fn dock_spec(&self) -> Option<DockSurfaceSpec> {
        None
    }

    fn dock_visible(&self) -> bool {
        true
    }

    fn take_pending_window_action(&mut self) -> Option<WindowAction> {
        self.take_pending_activate().map(WindowAction::Activate)
    }

    fn take_pending_activate(&mut self) -> Option<String> {
        None
    }

    fn is_island_hidden_fullscreen(&self) -> bool {
        false
    }

    fn on_shutdown(&mut self) {}
}

pub fn check_env_report() -> String {
    let mut lines = Vec::new();
    let wayland_disp = std::env::var("WAYLAND_DISPLAY").unwrap_or_default();
    let x11_disp = std::env::var("DISPLAY").unwrap_or_default();
    let de = desktop::detect_desktop_env();
    lines.push(format!("linux-perch v{}", env!("CARGO_PKG_VERSION")));
    lines.push(format!("Desktop environment : {de}"));
    lines.push(format!(
        "Wayland display     : {}",
        if wayland_disp.is_empty() {
            "not set"
        } else {
            &wayland_disp
        }
    ));
    lines.push(format!(
        "X11 display         : {}",
        if x11_disp.is_empty() {
            "not set"
        } else {
            &x11_disp
        }
    ));

    let mpris = dbus::list_mpris_players();
    lines.push(format!(
        "MPRIS players       : {}",
        if mpris.is_empty() {
            "none active".to_string()
        } else {
            mpris.join(", ")
        }
    ));

    let bat = dbus::read_battery();
    lines.push(format!(
        "Battery             : {}",
        match bat {
            Some(b) => format!(
                "{}% ({})",
                b.percent,
                if b.charging {
                    "charging"
                } else {
                    "discharging"
                }
            ),
            None => "no battery detected".to_string(),
        }
    ));

    let tools = [
        "wpctl",
        "pactl",
        "brightnessctl",
        "xrandr",
        "nmcli",
        "bluetoothctl",
        "rfkill",
        "powerprofilesctl",
        "gnome-extensions",
        "gsettings",
        "wl-paste",
        "xclip",
        "grim",
        "slurp",
        "gnome-screenshot",
        "scrot",
        "import",
        "zenity",
        "kdialog",
        "ffmpeg",
        "libreoffice",
    ];
    let found: Vec<&str> = tools
        .into_iter()
        .filter(|t| desktop::command_exists(t))
        .collect();
    lines.push(format!(
        "System utilities    : {}",
        if found.is_empty() {
            "none".into()
        } else {
            found.join(", ")
        }
    ));
    lines.join("\n")
}

/// Generates a crisp 24x24 deterministic monogram icon for apps lacking an icon file.
pub fn fallback_app_icon(name: &str, size: u32) -> Vec<u8> {
    let palette = [
        Rgba(59, 130, 246, 255),
        Rgba(16, 185, 129, 255),
        Rgba(249, 115, 22, 255),
        Rgba(168, 85, 247, 255),
        Rgba(236, 72, 153, 255),
        Rgba(20, 184, 166, 255),
    ];
    let hash = name.bytes().fold(0usize, |acc, b| {
        acc.wrapping_mul(31).wrapping_add(b as usize)
    });
    let bg = palette[hash % palette.len()];
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let s = size as f32;
    let r = s * 0.25;
    for y in 0..size {
        for x in 0..size {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let dx = (r - fx).max(fx - (s - r)).max(0.0);
            let dy = (r - fy).max(fy - (s - r)).max(0.0);
            let inside = dx * dx + dy * dy <= r * r;
            let idx = ((y * size + x) * 4) as usize;
            if inside {
                let shade = 1.0 - 0.18 * (fy / s);
                rgba[idx] = (f32::from(bg.0) * shade).round() as u8;
                rgba[idx + 1] = (f32::from(bg.1) * shade).round() as u8;
                rgba[idx + 2] = (f32::from(bg.2) * shade).round() as u8;
                rgba[idx + 3] = 255;
            }
        }
    }
    rgba
}

pub fn sleep_frame_budget(elapsed: Duration, target_hz: u64) {
    let budget = Duration::from_millis(1000 / target_hz.max(1));
    if let Some(rem) = budget.checked_sub(elapsed) {
        std::thread::sleep(rem);
    }
}
