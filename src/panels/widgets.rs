//! Widgets tab: Open-Meteo weather, mounted Linux drives, and interactive countdown timer.

use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use crate::config::{Rgba, ThemeColors};
use crate::events::{AppEvent, EventSender};
use crate::geometry::RectF;
use crate::i18n::{self, Lang};
use crate::panels::{Panel, PanelCtx, PanelId};
use crate::platform::desktop;
use crate::ui::hit::{Action, HitRegion};
use crate::ui::icons::{self, Icon};
use crate::ui::painter::{FontWeight, Painter, TextAlign};

#[derive(Clone, Debug)]
pub struct WeatherData {
    pub city: String,
    pub temp_c: f32,
    pub wind_kmh: f32,
    pub code: u32,
    pub hi_c: f32,
    pub lo_c: f32,
}

#[derive(Clone, Debug)]
pub struct DriveInfo {
    pub mount: PathBuf,
    pub label: String,
    pub total_bytes: u64,
    pub avail_bytes: u64,
}

pub struct WidgetsPanel {
    pub weather: Option<WeatherData>,
    pub weather_error: Option<String>,
    weather_loading: bool,
    pub drives: Vec<DriveInfo>,
    pub timer_total_secs: u64,
    pub timer_rem_secs: u64,
    pub timer_running: bool,
    timer_last_tick: Option<Instant>,
    timer_finished_event: bool,
}

impl Default for WidgetsPanel {
    fn default() -> Self {
        Self::new()
    }
}

impl WidgetsPanel {
    pub fn new() -> Self {
        Self {
            weather: None,
            weather_error: None,
            weather_loading: false,
            drives: Vec::new(),
            timer_total_secs: 25 * 60,
            timer_rem_secs: 25 * 60,
            timer_running: false,
            timer_last_tick: None,
            timer_finished_event: false,
        }
    }

    pub fn spawn_drives_refresh(&self, tx: EventSender) {
        std::thread::Builder::new()
            .name("drives-poll".into())
            .spawn(move || {
                tx.send(AppEvent::DrivesLoaded(read_mounted_drives()));
            })
            .ok();
    }

    pub fn set_demo_data(&mut self) {
        self.weather = Some(WeatherData {
            city: "Istanbul".into(),
            temp_c: 16.4,
            wind_kmh: 14.0,
            code: 2,
            hi_c: 18.0,
            lo_c: 11.0,
        });
        self.drives = vec![
            DriveInfo {
                mount: PathBuf::from("/"),
                label: "System (/)".into(),
                total_bytes: 512 * 1024 * 1024 * 1024,
                avail_bytes: 218 * 1024 * 1024 * 1024,
            },
            DriveInfo {
                mount: PathBuf::from("/home"),
                label: "Home (/home)".into(),
                total_bytes: 1024 * 1024 * 1024 * 1024,
                avail_bytes: 640 * 1024 * 1024 * 1024,
            },
        ];
        self.timer_total_secs = 25 * 60;
        self.timer_rem_secs = 14 * 60 + 38;
        self.timer_running = true;
    }

    pub fn tick_timer(&mut self, tx: &EventSender) -> bool {
        if !self.timer_running {
            return false;
        }
        let now = Instant::now();
        let last = self.timer_last_tick.get_or_insert(now);
        let elapsed = now.duration_since(*last).as_secs();
        if elapsed == 0 {
            return false;
        }
        *last += Duration::from_secs(elapsed);
        if self.timer_rem_secs > elapsed {
            self.timer_rem_secs -= elapsed;
        } else {
            self.timer_rem_secs = 0;
            self.timer_running = false;
            if !self.timer_finished_event {
                self.timer_finished_event = true;
                tx.send(AppEvent::ReminderFired {
                    title: "Timer finished!".into(),
                });
            }
        }
        true
    }

    fn fetch_weather(&mut self, city: &str, tx: EventSender) {
        if self.weather_loading {
            return;
        }
        self.weather_loading = true;
        self.weather_error = None;
        let city = city.to_string();
        std::thread::Builder::new()
            .name("weather".into())
            .spawn(move || match query_open_meteo(&city) {
                Ok(w) => tx.send(AppEvent::WeatherLoaded {
                    city: w.city,
                    temp_c: w.temp_c,
                    wind_kmh: w.wind_kmh,
                    code: w.code,
                    hi_c: w.hi_c,
                    lo_c: w.lo_c,
                }),
                Err(e) => tx.send(AppEvent::WeatherFailed(e)),
            })
            .ok();
    }
}

impl Panel for WidgetsPanel {
    fn id(&self) -> PanelId {
        PanelId::Widgets
    }

    fn on_open(&mut self, ctx: &mut PanelCtx) {
        self.spawn_drives_refresh(ctx.tx.clone());
        if self.weather.is_none() {
            self.fetch_weather(&ctx.cfg.weather.city, ctx.tx.clone());
        }
    }

    fn draw(
        &mut self,
        p: &mut Painter,
        area: RectF,
        theme: &ThemeColors,
        lang: Lang,
        hits: &mut Vec<HitRegion>,
    ) {
        let col_gap = 12.0;
        let left_w = (area.w - col_gap) * 0.48;
        let right_w = area.w - col_gap - left_w;

        // Top-left: Weather card
        let weather_r = RectF::new(area.x, area.y, left_w, 102.0);
        p.fill_rounded_rect(weather_r, 14.0, theme.card_bg);
        p.stroke_rounded_rect(weather_r, 14.0, 1.0, theme.border);
        let ref_r = RectF::new(weather_r.right() - 28.0, weather_r.y + 8.0, 20.0, 20.0);
        icons::draw_icon(p, Icon::Refresh, ref_r.inset(2.0), theme.subtext);
        hits.push(HitRegion::new(ref_r, Action::WidgetsRefreshWeather));

        if let Some(w) = &self.weather {
            let icon = weather_icon(w.code);
            icons::draw_icon(
                p,
                icon,
                RectF::new(weather_r.x + 12.0, weather_r.y + 12.0, 32.0, 32.0),
                theme.accent,
            );
            p.draw_text(
                RectF::new(
                    weather_r.x + 50.0,
                    weather_r.y + 10.0,
                    weather_r.w - 84.0,
                    20.0,
                ),
                &w.city,
                13.0,
                FontWeight::SemiBold,
                theme.text,
                TextAlign::Left,
            );
            p.draw_text(
                RectF::new(weather_r.x + 50.0, weather_r.y + 32.0, 110.0, 28.0),
                &format!("{:.0}°C", w.temp_c),
                22.0,
                FontWeight::Bold,
                theme.text,
                TextAlign::Left,
            );
            p.draw_text(
                RectF::new(
                    weather_r.x + 14.0,
                    weather_r.y + 72.0,
                    weather_r.w - 28.0,
                    18.0,
                ),
                &format!(
                    "H:{:.0}° L:{:.0}°  •  {} {:.0} km/h",
                    w.hi_c,
                    w.lo_c,
                    i18n::t(lang, "widgets.wind"),
                    w.wind_kmh
                ),
                10.5,
                FontWeight::Regular,
                theme.subtext,
                TextAlign::Left,
            );
        } else {
            p.draw_text(
                RectF::new(weather_r.x + 14.0, weather_r.y + 12.0, 150.0, 20.0),
                i18n::t(lang, "widgets.weather"),
                13.0,
                FontWeight::SemiBold,
                theme.text,
                TextAlign::Left,
            );
            p.draw_text(
                RectF::new(
                    weather_r.x + 14.0,
                    weather_r.y + 44.0,
                    weather_r.w - 28.0,
                    22.0,
                ),
                if self.weather_loading {
                    "…"
                } else {
                    self.weather_error.as_deref().unwrap_or("Offline")
                },
                11.5,
                FontWeight::Regular,
                theme.subtext,
                TextAlign::Left,
            );
        }

        // Bottom-left: Timer card
        let timer_r = RectF::new(
            area.x,
            weather_r.bottom() + 10.0,
            left_w,
            area.bottom() - weather_r.bottom() - 10.0,
        );
        p.fill_rounded_rect(timer_r, 14.0, theme.card_bg);
        p.stroke_rounded_rect(timer_r, 14.0, 1.0, theme.border);
        icons::draw_icon(
            p,
            Icon::Timer,
            RectF::new(timer_r.x + 12.0, timer_r.y + 10.0, 16.0, 16.0),
            theme.accent,
        );
        p.draw_text(
            RectF::new(timer_r.x + 32.0, timer_r.y + 9.0, 80.0, 18.0),
            i18n::t(lang, "widgets.timer"),
            11.5,
            FontWeight::SemiBold,
            theme.subtext,
            TextAlign::Left,
        );
        p.draw_text(
            RectF::new(timer_r.x + 14.0, timer_r.y + 28.0, 106.0, 32.0),
            &format!(
                "{:02}:{:02}",
                self.timer_rem_secs / 60,
                self.timer_rem_secs % 60
            ),
            22.0,
            FontWeight::Bold,
            theme.text,
            TextAlign::Left,
        );

        let toggle_r = RectF::new(timer_r.right() - 78.0, timer_r.y + 28.0, 66.0, 26.0);
        p.fill_rounded_rect(toggle_r, 8.0, theme.accent);
        p.draw_text(
            toggle_r,
            if self.timer_running {
                i18n::t(lang, "widgets.pause")
            } else {
                i18n::t(lang, "widgets.start")
            },
            11.0,
            FontWeight::Bold,
            Rgba(16, 18, 24, 255),
            TextAlign::Center,
        );
        hits.push(HitRegion::new(toggle_r, Action::WidgetsTimerToggle));

        // Preset pills
        let presets = [(60u64, "1m"), (300, "5m"), (900, "15m"), (1500, "25m")];
        let mut px = timer_r.x + 12.0;
        let py = timer_r.bottom() - 26.0;
        for (secs, lbl) in presets {
            let pr = RectF::new(px, py, 36.0, 18.0);
            let active = self.timer_total_secs == secs;
            p.fill_rounded_rect(
                pr,
                6.0,
                if active {
                    theme.accent.scale_alpha(0.32)
                } else {
                    theme.card_hover
                },
            );
            p.draw_text(
                pr,
                lbl,
                10.0,
                FontWeight::SemiBold,
                theme.text,
                TextAlign::Center,
            );
            hits.push(HitRegion::new(pr, Action::WidgetsTimerPreset(secs)));
            px += 40.0;
        }
        let reset_r = RectF::new(timer_r.right() - 56.0, py, 44.0, 18.0);
        p.fill_rounded_rect(reset_r, 6.0, theme.card_hover);
        p.draw_text(
            reset_r,
            i18n::t(lang, "widgets.reset"),
            9.5,
            FontWeight::Medium,
            theme.subtext,
            TextAlign::Center,
        );
        hits.push(HitRegion::new(reset_r, Action::WidgetsTimerReset));

        // Right column: Drives
        let drives_r = RectF::new(area.x + left_w + col_gap, area.y, right_w, area.h);
        p.fill_rounded_rect(drives_r, 14.0, theme.card_bg);
        p.stroke_rounded_rect(drives_r, 14.0, 1.0, theme.border);
        p.draw_text(
            RectF::new(
                drives_r.x + 14.0,
                drives_r.y + 10.0,
                drives_r.w - 28.0,
                18.0,
            ),
            i18n::t(lang, "widgets.drives"),
            12.0,
            FontWeight::SemiBold,
            theme.subtext,
            TextAlign::Left,
        );

        let mut dy = drives_r.y + 34.0;
        for d in self.drives.iter().take(4) {
            if dy + 42.0 > drives_r.bottom() {
                break;
            }
            let row = RectF::new(drives_r.x + 10.0, dy, drives_r.w - 20.0, 38.0);
            p.fill_rounded_rect(row, 9.0, theme.card_hover.scale_alpha(0.6));
            icons::draw_icon(
                p,
                Icon::Folder,
                RectF::new(row.x + 8.0, row.y + 10.0, 18.0, 18.0),
                theme.accent,
            );
            p.draw_text(
                RectF::new(row.x + 32.0, row.y + 4.0, row.w * 0.45, 16.0),
                &d.label,
                11.5,
                FontWeight::SemiBold,
                theme.text,
                TextAlign::Left,
            );
            let avail_gb = d.avail_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
            let total_gb = d.total_bytes.max(1) as f64 / (1024.0 * 1024.0 * 1024.0);
            let used_frac = ((d.total_bytes.saturating_sub(d.avail_bytes)) as f64
                / d.total_bytes.max(1) as f64) as f32;
            p.draw_text(
                RectF::new(row.x + row.w * 0.48, row.y + 4.0, row.w * 0.48, 16.0),
                &format!(
                    "{avail_gb:.0}/{total_gb:.0} GB {}",
                    i18n::t(lang, "widgets.free")
                ),
                10.0,
                FontWeight::Regular,
                theme.subtext,
                TextAlign::Right,
            );
            p.draw_progress_bar(
                RectF::new(row.x + 32.0, row.y + 24.0, row.w - 42.0, 6.0),
                used_frac,
                if used_frac > 0.88 {
                    theme.warning
                } else {
                    theme.accent
                },
                theme.card_bg,
            );
            hits.push(HitRegion::new(
                row,
                Action::WidgetsOpenDrive(d.mount.clone()),
            ));
            dy += 44.0;
        }
    }

    fn on_action(&mut self, action: &Action, ctx: &mut PanelCtx) -> bool {
        match action {
            Action::WidgetsOpenDrive(path) => {
                desktop::open_target(&path.display().to_string());
                true
            }
            Action::WidgetsTimerPreset(secs) => {
                self.timer_total_secs = *secs;
                self.timer_rem_secs = *secs;
                self.timer_running = false;
                self.timer_finished_event = false;
                true
            }
            Action::WidgetsTimerToggle => {
                self.timer_running = !self.timer_running;
                if self.timer_running {
                    if self.timer_rem_secs == 0 {
                        self.timer_rem_secs = self.timer_total_secs;
                    }
                    self.timer_last_tick = Some(Instant::now());
                    self.timer_finished_event = false;
                }
                true
            }
            Action::WidgetsTimerReset => {
                self.timer_running = false;
                self.timer_rem_secs = self.timer_total_secs;
                self.timer_finished_event = false;
                true
            }
            Action::WidgetsRefreshWeather => {
                self.fetch_weather(&ctx.cfg.weather.city, ctx.tx.clone());
                true
            }
            _ => false,
        }
    }

    fn on_event(&mut self, event: &AppEvent, _ctx: &mut PanelCtx) -> bool {
        match event {
            AppEvent::DrivesLoaded(drives) => {
                self.drives = drives.clone();
                true
            }
            AppEvent::WeatherLoaded {
                city,
                temp_c,
                wind_kmh,
                code,
                hi_c,
                lo_c,
            } => {
                self.weather_loading = false;
                self.weather = Some(WeatherData {
                    city: city.clone(),
                    temp_c: *temp_c,
                    wind_kmh: *wind_kmh,
                    code: *code,
                    hi_c: *hi_c,
                    lo_c: *lo_c,
                });
                true
            }
            AppEvent::WeatherFailed(e) => {
                self.weather_loading = false;
                self.weather_error = Some(e.clone());
                true
            }
            _ => false,
        }
    }

    fn tick_ms(&self) -> Option<u32> {
        if self.timer_running { Some(500) } else { None }
    }

    fn countdown(&self) -> Option<String> {
        if self.timer_running {
            Some(format!(
                "{:02}:{:02}",
                self.timer_rem_secs / 60,
                self.timer_rem_secs % 60
            ))
        } else {
            None
        }
    }
}

fn weather_icon(code: u32) -> Icon {
    match code {
        0 => Icon::Sun,
        51..=67 | 80..=82 => Icon::Rain,
        71..=77 | 85..=86 => Icon::Snow,
        _ => Icon::SunCloud,
    }
}

fn query_open_meteo(city: &str) -> Result<WeatherData, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(5)))
        .build()
        .into();
    let geo_url = format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={}&count=1&format=json",
        city.replace(' ', "+")
    );
    let mut geo_resp = agent
        .get(&geo_url)
        .call()
        .map_err(|_| "Offline".to_string())?;
    let geo_body = geo_resp
        .body_mut()
        .read_to_string()
        .map_err(|_| "Parse".to_string())?;
    let geo_json: serde_json::Value =
        serde_json::from_str(&geo_body).map_err(|_| "JSON".to_string())?;
    let first = geo_json
        .get("results")
        .and_then(|r| r.as_array())
        .and_then(|a| a.first())
        .ok_or_else(|| "City not found".to_string())?;
    let lat = first
        .get("latitude")
        .and_then(|v| v.as_f64())
        .unwrap_or(41.01);
    let lon = first
        .get("longitude")
        .and_then(|v| v.as_f64())
        .unwrap_or(28.97);
    let resolved_name = first
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or(city)
        .to_string();

    let wx_url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&current=temperature_2m,weather_code,wind_speed_10m&daily=temperature_2m_max,temperature_2m_min&timezone=auto"
    );
    let mut wx_resp = agent
        .get(&wx_url)
        .call()
        .map_err(|_| "Offline".to_string())?;
    let wx_body = wx_resp
        .body_mut()
        .read_to_string()
        .map_err(|_| "Parse".to_string())?;
    let wx: serde_json::Value = serde_json::from_str(&wx_body).map_err(|_| "JSON".to_string())?;

    let cur = wx.get("current").ok_or_else(|| "No weather".to_string())?;
    let daily = wx.get("daily");
    Ok(WeatherData {
        city: resolved_name,
        temp_c: cur
            .get("temperature_2m")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0) as f32,
        wind_kmh: cur
            .get("wind_speed_10m")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0) as f32,
        code: cur
            .get("weather_code")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32,
        hi_c: daily
            .and_then(|d| d.get("temperature_2m_max"))
            .and_then(|a| a.as_array())
            .and_then(|a| a.first())
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0) as f32,
        lo_c: daily
            .and_then(|d| d.get("temperature_2m_min"))
            .and_then(|a| a.as_array())
            .and_then(|a| a.first())
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0) as f32,
    })
}

pub fn read_mounted_drives() -> Vec<DriveInfo> {
    let Ok(out) = Command::new("df")
        .args([
            "-B1",
            "--output=target,size,avail",
            "-x",
            "tmpfs",
            "-x",
            "devtmpfs",
            "-x",
            "squashfs",
            "-x",
            "overlay",
        ])
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut drives = Vec::new();
    for line in text.lines().skip(1) {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 3 {
            continue;
        }
        let mount = parts[0];
        if mount.starts_with("/snap") || mount.starts_with("/boot") || mount.starts_with("/sys") {
            continue;
        }
        if let (Ok(total), Ok(avail)) = (parts[1].parse::<u64>(), parts[2].parse::<u64>()) {
            if total < 100 * 1024 * 1024 {
                continue;
            }
            let label = if mount == "/" {
                "/".to_string()
            } else {
                PathBuf::from(mount)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(mount)
                    .to_string()
            };
            drives.push(DriveInfo {
                mount: PathBuf::from(mount),
                label,
                total_bytes: total,
                avail_bytes: avail,
            });
        }
    }
    drives
}
