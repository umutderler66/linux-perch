//! Configuration model, theme presets, XDG paths, and TOML persistence.

pub mod watch;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::i18n::{self, Lang};

/// An RGBA color serialized as `"#RRGGBB"` or `"#RRGGBBAA"`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Rgba(pub u8, pub u8, pub u8, pub u8);

impl Rgba {
    pub const TRANSPARENT: Rgba = Rgba(0, 0, 0, 0);
    pub const WHITE: Rgba = Rgba(255, 255, 255, 255);
    pub const BLACK: Rgba = Rgba(0, 0, 0, 255);

    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self(r, g, b, a)
    }

    pub fn parse(s: &str) -> Option<Self> {
        let hex = s.trim().strip_prefix('#')?;
        if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
        match hex.len() {
            6 => Some(Self(byte(0)?, byte(2)?, byte(4)?, 0xFF)),
            8 => Some(Self(byte(0)?, byte(2)?, byte(4)?, byte(6)?)),
            _ => None,
        }
    }

    pub fn to_hex(self) -> String {
        if self.3 == 0xFF {
            format!("#{:02X}{:02X}{:02X}", self.0, self.1, self.2)
        } else {
            format!("#{:02X}{:02X}{:02X}{:02X}", self.0, self.1, self.2, self.3)
        }
    }

    pub fn with_alpha(self, a: u8) -> Self {
        Self(self.0, self.1, self.2, a)
    }

    pub fn scale_alpha(self, factor: f32) -> Self {
        let a = (f32::from(self.3) * factor.clamp(0.0, 1.0)).round() as u8;
        Self(self.0, self.1, self.2, a)
    }

    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let mix = |a: u8, b: u8| -> u8 {
            (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8
        };
        Self(
            mix(self.0, other.0),
            mix(self.1, other.1),
            mix(self.2, other.2),
            mix(self.3, other.3),
        )
    }

    pub fn is_dark(self) -> bool {
        let lum =
            0.2126 * f32::from(self.0) + 0.7152 * f32::from(self.1) + 0.0722 * f32::from(self.2);
        lum < 138.0
    }
}

impl Serialize for Rgba {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for Rgba {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Rgba::parse(&s).ok_or_else(|| {
            serde::de::Error::custom(format!(
                "invalid colour {s:?}, expected \"#RRGGBB\" or \"#RRGGBBAA\""
            ))
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    #[default]
    Hanging,
    Floating,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum IdleMode {
    #[default]
    Clock,
    Line,
    Pill,
    Hidden,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DodgeMode {
    Slim,
    #[default]
    Off,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Backdrop {
    #[default]
    Glass,
    Solid,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DockEdge {
    #[default]
    Bottom,
    Top,
    Left,
    Right,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DockHide {
    Auto,
    OnMaximize,
    #[default]
    Never,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SortBy {
    #[default]
    Cpu,
    Memory,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum BackendChoice {
    #[default]
    Auto,
    Wayland,
    X11,
    Headless,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralCfg {
    /// `"auto"` (follows system locale), `"en"`, or `"tr"`.
    pub language: String,
    pub autostart: bool,
    pub check_updates: bool,
    pub backend: BackendChoice,
}

impl Default for GeneralCfg {
    fn default() -> Self {
        Self {
            language: "auto".to_string(),
            autostart: false,
            check_updates: true,
            backend: BackendChoice::Auto,
        }
    }
}

/// Island geometry and behavior settings in DIPs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct IslandCfg {
    pub shape: Shape,
    pub collapsed_w: f32,
    pub collapsed_h: f32,
    pub expanded_w: f32,
    pub expanded_h: f32,
    pub radius_collapsed: f32,
    pub radius_expanded: f32,
    pub top_offset: f32,
    pub hover_delay_ms: u32,
    pub collapse_delay_ms: u32,
    pub hide_in_fullscreen: bool,
    pub dodge: DodgeMode,
    pub idle: IdleMode,
    pub slim_w: f32,
    pub slim_h: f32,
    pub opacity: Option<f32>,
    pub music_title: bool,
    pub music_line: bool,
    pub reserve: bool,
}

impl Default for IslandCfg {
    fn default() -> Self {
        Self {
            shape: Shape::Hanging,
            collapsed_w: 220.0,
            collapsed_h: 34.0,
            expanded_w: 580.0,
            expanded_h: 274.0,
            radius_collapsed: 17.0,
            radius_expanded: 28.0,
            top_offset: 8.0,
            hover_delay_ms: 220,
            collapse_delay_ms: 380,
            hide_in_fullscreen: true,
            dodge: DodgeMode::Off,
            idle: IdleMode::Clock,
            slim_w: 120.0,
            slim_h: 5.0,
            opacity: None,
            music_title: true,
            music_line: false,
            reserve: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeCfg {
    /// Built-in preset: `midnight`, `obsidian`, `frost`, `rose`, `forest`, `ocean`, `oled`, `wallpaper`.
    pub preset: String,
    pub backdrop: Option<Backdrop>,
    pub tint: Option<Rgba>,
    pub text: Option<Rgba>,
    pub subtext: Option<Rgba>,
    pub accent: Option<Rgba>,
}

impl Default for ThemeCfg {
    fn default() -> Self {
        Self {
            preset: "midnight".to_string(),
            backdrop: None,
            tint: None,
            text: None,
            subtext: None,
            accent: None,
        }
    }
}

/// Resolved palette used by the vector UI renderer.
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeColors {
    pub backdrop: Backdrop,
    pub tint: Rgba,
    pub card_bg: Rgba,
    pub card_hover: Rgba,
    pub border: Rgba,
    pub text: Rgba,
    pub subtext: Rgba,
    pub accent: Rgba,
    pub danger: Rgba,
    pub success: Rgba,
    pub warning: Rgba,
}

pub const OPACITY_MIN: f32 = 20.0;
pub const THEME_PRESETS: [&str; 8] = [
    "midnight",
    "obsidian",
    "frost",
    "rose",
    "forest",
    "ocean",
    "oled",
    "wallpaper",
];

static WALLPAPER_THEME: OnceLock<Mutex<Option<ThemeColors>>> = OnceLock::new();

pub fn set_wallpaper_theme(colors: ThemeColors) {
    let lock = WALLPAPER_THEME.get_or_init(|| Mutex::new(None));
    if let Ok(mut guard) = lock.lock() {
        *guard = Some(colors);
    }
}

pub fn wallpaper_theme() -> Option<ThemeColors> {
    WALLPAPER_THEME
        .get_or_init(|| Mutex::new(None))
        .lock()
        .ok()
        .and_then(|g| g.clone())
}

impl ThemeColors {
    pub fn preset(name: &str) -> Self {
        match name.to_ascii_lowercase().as_str() {
            "obsidian" => Self {
                backdrop: Backdrop::Glass,
                tint: Rgba(18, 18, 22, 232),
                card_bg: Rgba(255, 255, 255, 18),
                card_hover: Rgba(255, 255, 255, 30),
                border: Rgba(255, 255, 255, 34),
                text: Rgba(255, 255, 255, 255),
                subtext: Rgba(210, 214, 224, 175),
                accent: Rgba(56, 189, 248, 255),
                danger: Rgba(248, 113, 113, 255),
                success: Rgba(74, 222, 128, 255),
                warning: Rgba(251, 191, 36, 255),
            },
            "frost" => Self {
                backdrop: Backdrop::Glass,
                tint: Rgba(236, 240, 248, 214),
                card_bg: Rgba(15, 23, 42, 18),
                card_hover: Rgba(15, 23, 42, 30),
                border: Rgba(15, 23, 42, 28),
                text: Rgba(18, 22, 32, 255),
                subtext: Rgba(64, 72, 92, 195),
                accent: Rgba(14, 165, 233, 255),
                danger: Rgba(220, 38, 38, 255),
                success: Rgba(22, 163, 74, 255),
                warning: Rgba(217, 119, 6, 255),
            },
            "rose" => Self {
                backdrop: Backdrop::Glass,
                tint: Rgba(38, 22, 34, 220),
                card_bg: Rgba(255, 228, 238, 20),
                card_hover: Rgba(255, 228, 238, 34),
                border: Rgba(255, 205, 222, 36),
                text: Rgba(255, 244, 248, 255),
                subtext: Rgba(235, 194, 212, 185),
                accent: Rgba(251, 113, 133, 255),
                danger: Rgba(244, 63, 94, 255),
                success: Rgba(74, 222, 128, 255),
                warning: Rgba(251, 191, 36, 255),
            },
            "forest" => Self {
                backdrop: Backdrop::Glass,
                tint: Rgba(20, 34, 28, 222),
                card_bg: Rgba(226, 255, 240, 18),
                card_hover: Rgba(226, 255, 240, 32),
                border: Rgba(187, 247, 208, 34),
                text: Rgba(240, 253, 244, 255),
                subtext: Rgba(184, 218, 198, 185),
                accent: Rgba(52, 211, 153, 255),
                danger: Rgba(248, 113, 113, 255),
                success: Rgba(74, 222, 128, 255),
                warning: Rgba(251, 191, 36, 255),
            },
            "ocean" => Self {
                backdrop: Backdrop::Glass,
                tint: Rgba(18, 30, 48, 222),
                card_bg: Rgba(224, 242, 254, 18),
                card_hover: Rgba(224, 242, 254, 32),
                border: Rgba(186, 230, 253, 36),
                text: Rgba(240, 249, 255, 255),
                subtext: Rgba(182, 212, 236, 185),
                accent: Rgba(34, 211, 238, 255),
                danger: Rgba(248, 113, 113, 255),
                success: Rgba(74, 222, 128, 255),
                warning: Rgba(251, 191, 36, 255),
            },
            "oled" => Self {
                backdrop: Backdrop::Solid,
                tint: Rgba(4, 4, 6, 255),
                card_bg: Rgba(255, 255, 255, 16),
                card_hover: Rgba(255, 255, 255, 28),
                border: Rgba(255, 255, 255, 28),
                text: Rgba(255, 255, 255, 255),
                subtext: Rgba(180, 184, 196, 180),
                accent: Rgba(43, 228, 234, 255),
                danger: Rgba(248, 113, 113, 255),
                success: Rgba(74, 222, 128, 255),
                warning: Rgba(251, 191, 36, 255),
            },
            "wallpaper" => wallpaper_theme().unwrap_or_else(|| Self::preset("midnight")),
            // Default: "midnight" — rich dark dusk-plum translucent glass
            _ => Self {
                backdrop: Backdrop::Glass,
                tint: Rgba(34, 29, 46, 218),
                card_bg: Rgba(255, 255, 255, 20),
                card_hover: Rgba(255, 255, 255, 34),
                border: Rgba(255, 255, 255, 38),
                text: Rgba(255, 255, 255, 255),
                subtext: Rgba(225, 222, 238, 175),
                accent: Rgba(43, 228, 234, 255),
                danger: Rgba(248, 113, 113, 255),
                success: Rgba(74, 222, 128, 255),
                warning: Rgba(251, 191, 36, 255),
            },
        }
    }

    pub fn with_opacity(mut self, percent: f32) -> Self {
        let a = (percent.clamp(OPACITY_MIN, 100.0) * 2.55).round() as u8;
        self.tint = self.tint.with_alpha(a);
        self.backdrop = if a == 255 {
            Backdrop::Solid
        } else {
            Backdrop::Glass
        };
        self
    }

    pub fn from_config(cfg: &Config) -> Self {
        let mut t = Self::preset(&cfg.theme.preset);
        if let Some(b) = cfg.theme.backdrop {
            t.backdrop = b;
        }
        if let Some(c) = cfg.theme.tint {
            t.tint = c;
            if c.is_dark() {
                t.card_bg = Rgba(255, 255, 255, 20);
                t.card_hover = Rgba(255, 255, 255, 34);
                t.border = Rgba(255, 255, 255, 36);
            } else {
                t.card_bg = Rgba(15, 23, 42, 18);
                t.card_hover = Rgba(15, 23, 42, 30);
                t.border = Rgba(15, 23, 42, 28);
            }
        }
        if let Some(c) = cfg.theme.text {
            t.text = c;
        }
        if let Some(c) = cfg.theme.subtext {
            t.subtext = c;
        }
        if let Some(c) = cfg.theme.accent {
            t.accent = c;
        }
        if let Some(opacity) = cfg.island.opacity {
            t = t.with_opacity(opacity);
        }
        t
    }
}

pub const DEFAULT_PANELS: [&str; 15] = [
    "music",
    "search",
    "ai",
    "calendar",
    "todo",
    "notes",
    "widgets",
    "wallpapers",
    "tools",
    "shelf",
    "taskmgr",
    "screentime",
    "clipboard",
    "notifications",
    "controls",
];

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DockCfg {
    pub enabled: bool,
    pub edge: DockEdge,
    pub floating: bool,
    pub hide: DockHide,
    #[serde(default = "default_true")]
    pub hide_system_bar: bool,
    pub icon_size: f32,
    pub zoom_scale: f32,
    pub show_clock: bool,
    pub show_battery: bool,
    pub show_mic: bool,
    pub pins: Vec<String>,
    #[serde(default)]
    pub pins_customized: bool,
}

impl Default for DockCfg {
    fn default() -> Self {
        Self {
            enabled: false,
            edge: DockEdge::Bottom,
            floating: true,
            hide: DockHide::Never,
            hide_system_bar: true,
            icon_size: 40.0,
            zoom_scale: 1.38,
            show_clock: true,
            show_battery: true,
            show_mic: true,
            pins: vec![
                "files".to_string(),
                "firefox".to_string(),
                "terminal".to_string(),
                "code".to_string(),
                "spotify".to_string(),
            ],
            pins_customized: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PopupsCfg {
    pub volume: bool,
    pub brightness: bool,
    pub mic: bool,
    pub capslock: bool,
    pub battery: bool,
    pub notifications: bool,
    pub reminders: bool,
    pub duration_ms: u32,
}

impl Default for PopupsCfg {
    fn default() -> Self {
        Self {
            volume: true,
            brightness: true,
            mic: true,
            capslock: true,
            battery: true,
            notifications: true,
            reminders: true,
            duration_ms: 2200,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherCfg {
    pub city: String,
    pub celsius: bool,
}

impl Default for WeatherCfg {
    fn default() -> Self {
        Self {
            city: "Istanbul".to_string(),
            celsius: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AiProviderCfg {
    pub name: String,
    pub url: String,
    pub badge: String,
    pub color: Rgba,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiCfg {
    pub providers: Vec<AiProviderCfg>,
}

impl Default for AiCfg {
    fn default() -> Self {
        Self {
            providers: vec![
                AiProviderCfg {
                    name: "ChatGPT".to_string(),
                    url: "https://chatgpt.com".to_string(),
                    badge: "GP".to_string(),
                    color: Rgba(16, 163, 127, 255),
                },
                AiProviderCfg {
                    name: "Claude".to_string(),
                    url: "https://claude.ai".to_string(),
                    badge: "CL".to_string(),
                    color: Rgba(217, 119, 87, 255),
                },
                AiProviderCfg {
                    name: "Gemini".to_string(),
                    url: "https://gemini.google.com".to_string(),
                    badge: "GE".to_string(),
                    color: Rgba(79, 140, 255, 255),
                },
                AiProviderCfg {
                    name: "Perplexity".to_string(),
                    url: "https://www.perplexity.ai".to_string(),
                    badge: "PX".to_string(),
                    color: Rgba(32, 178, 170, 255),
                },
                AiProviderCfg {
                    name: "DeepSeek".to_string(),
                    url: "https://chat.deepseek.com".to_string(),
                    badge: "DS".to_string(),
                    color: Rgba(77, 107, 254, 255),
                },
                AiProviderCfg {
                    name: "Mistral".to_string(),
                    url: "https://chat.mistral.ai".to_string(),
                    badge: "MS".to_string(),
                    color: Rgba(249, 115, 22, 255),
                },
                AiProviderCfg {
                    name: "Grok".to_string(),
                    url: "https://grok.com".to_string(),
                    badge: "GK".to_string(),
                    color: Rgba(148, 163, 184, 255),
                },
                AiProviderCfg {
                    name: "Ollama".to_string(),
                    url: "http://127.0.0.1:11434".to_string(),
                    badge: "OL".to_string(),
                    color: Rgba(168, 85, 247, 255),
                },
            ],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CalendarCfg {
    pub ics_feeds: Vec<String>,
    pub advance_notice_min: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MusicCfg {
    pub synced_lyrics: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotificationsCfg {
    pub claim_daemon: bool,
    #[serde(default = "default_true")]
    pub suppress_system_popups: bool,
}

impl Default for NotificationsCfg {
    fn default() -> Self {
        Self {
            claim_daemon: false,
            suppress_system_popups: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub general: GeneralCfg,
    pub island: IslandCfg,
    pub theme: ThemeCfg,
    pub panels: Vec<String>,
    pub dock: DockCfg,
    pub popups: PopupsCfg,
    pub weather: WeatherCfg,
    pub ai: AiCfg,
    pub calendar: CalendarCfg,
    pub music: MusicCfg,
    pub notifications: NotificationsCfg,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            general: GeneralCfg::default(),
            island: IslandCfg::default(),
            theme: ThemeCfg::default(),
            panels: DEFAULT_PANELS.iter().map(|s| (*s).to_string()).collect(),
            dock: DockCfg::default(),
            popups: PopupsCfg::default(),
            weather: WeatherCfg::default(),
            ai: AiCfg::default(),
            calendar: CalendarCfg {
                ics_feeds: Vec::new(),
                advance_notice_min: 10,
            },
            music: MusicCfg::default(),
            notifications: NotificationsCfg::default(),
        }
    }
}

impl Config {
    pub fn lang(&self) -> Lang {
        i18n::resolve_lang(&self.general.language)
    }

    pub fn should_suppress_system_notifications(&self) -> bool {
        self.popups.notifications && self.notifications.suppress_system_popups
    }

    pub fn theme_colors(&self) -> ThemeColors {
        ThemeColors::from_config(self)
    }
}

pub fn config_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("LINUX_PERCH_CONFIG_DIR") {
        let pb = PathBuf::from(p);
        if !pb.as_os_str().is_empty() {
            return pb;
        }
    }
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("linux-perch")
}

pub fn data_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("LINUX_PERCH_DATA_DIR") {
        let pb = PathBuf::from(p);
        if !pb.as_os_str().is_empty() {
            return pb;
        }
    }
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("linux-perch")
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.toml")
}

pub fn load_config_from(path: &Path) -> Result<Config, String> {
    if !path.exists() {
        return Ok(Config::default());
    }
    let text =
        fs::read_to_string(path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    toml::from_str::<Config>(&text).map_err(|e| format!("invalid TOML in {}: {e}", path.display()))
}

pub fn load_or_create_config() -> Config {
    let path = config_path();
    match load_config_from(&path) {
        Ok(cfg) => {
            if !path.exists() {
                let _ = save_config_to(&path, &cfg);
            }
            cfg
        }
        Err(err) => {
            log::warn!("{err}; falling back to defaults");
            Config::default()
        }
    }
}

pub fn save_config(cfg: &Config) -> Result<(), String> {
    save_config_to(&config_path(), cfg)
}

pub fn save_config_to(path: &Path, cfg: &Config) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
    }
    let content = toml::to_string_pretty(cfg).map_err(|e| format!("serialize config: {e}"))?;
    let tmp = path.with_extension("toml.tmp");
    fs::write(&tmp, content).map_err(|e| format!("write {}: {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| format!("rename {}: {e}", path.display()))?;
    Ok(())
}

pub fn default_toml_string() -> String {
    toml::to_string_pretty(&Config::default()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgba_parses_rgb_and_rgba_hex() {
        assert_eq!(Rgba::parse("#2BE4EA"), Some(Rgba(0x2B, 0xE4, 0xEA, 0xFF)));
        assert_eq!(Rgba::parse("#1C1C1E80"), Some(Rgba(0x1C, 0x1C, 0x1E, 0x80)));
        assert_eq!(Rgba::parse("123456"), None);
        assert_eq!(Rgba::parse("#GGGGGG"), None);
        assert_eq!(Rgba(10, 20, 30, 255).to_hex(), "#0A141E");
        assert_eq!(Rgba(10, 20, 30, 128).to_hex(), "#0A141E80");
    }

    #[test]
    fn default_config_round_trips_through_toml() {
        let cfg = Config::default();
        let raw = toml::to_string_pretty(&cfg).expect("serialize");
        let parsed: Config = toml::from_str(&raw).expect("deserialize");
        assert_eq!(parsed, cfg);
        assert_eq!(parsed.panels.len(), 15);
    }

    #[test]
    fn empty_toml_uses_defaults() {
        let parsed: Config = toml::from_str("").expect("empty toml");
        assert_eq!(parsed, Config::default());
        assert!(!parsed.dock.enabled);
        assert!(parsed.dock.hide_system_bar);
        assert!(parsed.notifications.suppress_system_popups);
        assert_eq!(parsed.island.dodge, DodgeMode::Off);
    }

    #[test]
    fn theme_opacity_clamps_to_minimum() {
        let t = ThemeColors::preset("midnight").with_opacity(5.0);
        assert_eq!(t.tint.3, (OPACITY_MIN * 2.55).round() as u8);
        assert_eq!(t.backdrop, Backdrop::Glass);

        let solid = ThemeColors::preset("midnight").with_opacity(100.0);
        assert_eq!(solid.tint.3, 255);
        assert_eq!(solid.backdrop, Backdrop::Solid);
    }
}
