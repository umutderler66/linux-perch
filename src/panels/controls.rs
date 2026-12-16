//! Quick Controls tab: PipeWire/PulseAudio volume, backlight brightness, Wi-Fi, Bluetooth,
//! Airplane mode, Night Light, Power Saver, and Do Not Disturb.

use std::fs;
use std::process::Command;

use crate::config::{Rgba, ThemeColors};
use crate::events::AppEvent;
use crate::geometry::RectF;
use crate::i18n::{self, Lang};
use crate::panels::{Panel, PanelCtx, PanelId};
use crate::platform::dbus::{self, BatteryInfo};
use crate::platform::desktop::command_exists;
use crate::ui::hit::{Action, HitRegion};
use crate::ui::icons::{self, Icon};
use crate::ui::painter::{FontWeight, Painter, TextAlign};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ControlsSubPage {
    Main,
    Wifi,
    Bluetooth,
}

#[derive(Clone, Debug)]
pub struct ControlsState {
    pub volume: f32,
    pub muted: bool,
    pub sink_label: String,
    pub brightness: f32,
    pub has_brightness: bool,
    pub battery: Option<BatteryInfo>,
    pub wifi_on: bool,
    pub wifi_ssid: String,
    pub wifi_networks: Vec<(String, bool)>,
    pub bt_on: bool,
    pub bt_devices: Vec<(String, String, bool)>,
    pub airplane: bool,
    pub night_light: bool,
    pub energy_saver: bool,
    pub dnd: bool,
}

impl Default for ControlsState {
    fn default() -> Self {
        Self {
            volume: 0.62,
            muted: false,
            sink_label: "Speakers".into(),
            brightness: 0.80,
            has_brightness: false,
            battery: None,
            wifi_on: true,
            wifi_ssid: "Wi-Fi".into(),
            wifi_networks: Vec::new(),
            bt_on: false,
            bt_devices: Vec::new(),
            airplane: false,
            night_light: false,
            energy_saver: false,
            dnd: false,
        }
    }
}

pub struct ControlsPanel {
    pub state: ControlsState,
    pub subpage: ControlsSubPage,
    pub page: usize,
    vol_track: RectF,
    bright_track: RectF,
}

impl Default for ControlsPanel {
    fn default() -> Self {
        Self::new()
    }
}

impl ControlsPanel {
    pub fn new() -> Self {
        Self {
            state: ControlsState::default(),
            subpage: ControlsSubPage::Main,
            page: 0,
            vol_track: RectF::default(),
            bright_track: RectF::default(),
        }
    }

    pub fn set_demo_data(&mut self) {
        self.state = ControlsState {
            volume: 0.62,
            muted: false,
            sink_label: "Speakers".into(),
            brightness: 0.80,
            has_brightness: true,
            battery: Some(BatteryInfo {
                percent: 84,
                charging: false,
            }),
            wifi_on: true,
            wifi_ssid: "Home".into(),
            wifi_networks: vec![
                ("Home".into(), true),
                ("Studio-5G".into(), false),
                ("Guest".into(), false),
            ],
            bt_on: true,
            bt_devices: vec![("XX:XX".into(), "Headphones".into(), true)],
            airplane: false,
            night_light: false,
            energy_saver: false,
            dnd: false,
        };
    }

    pub fn refresh_now(&mut self) {
        if let Some((vol, muted)) = read_audio_volume() {
            self.state.volume = vol;
            self.state.muted = muted;
        }
        if let Some(b) = read_brightness() {
            self.state.brightness = b;
            self.state.has_brightness = true;
        }
        self.state.battery = dbus::read_battery();
        if let Some((on, ssid)) = read_wifi_status() {
            self.state.wifi_on = on;
            self.state.wifi_ssid = ssid;
        }
        if let Some(bt) = read_bluetooth_powered() {
            self.state.bt_on = bt;
        }
    }

    pub fn volume_fraction_at(&self, x: f32) -> Option<f32> {
        if self.vol_track.w > 1.0 {
            Some(((x - self.vol_track.x) / self.vol_track.w).clamp(0.0, 1.0))
        } else {
            None
        }
    }

    pub fn brightness_fraction_at(&self, x: f32) -> Option<f32> {
        if self.bright_track.w > 1.0 {
            Some(((x - self.bright_track.x) / self.bright_track.w).clamp(0.05, 1.0))
        } else {
            None
        }
    }
}

impl Panel for ControlsPanel {
    fn id(&self) -> PanelId {
        PanelId::Controls
    }

    fn on_open(&mut self, _ctx: &mut PanelCtx) {
        self.refresh_now();
    }

    fn draw(
        &mut self,
        p: &mut Painter,
        area: RectF,
        theme: &ThemeColors,
        lang: Lang,
        hits: &mut Vec<HitRegion>,
    ) {
        if self.subpage != ControlsSubPage::Main {
            self.draw_subpage(p, area, theme, lang, hits);
            return;
        }

        let col_gap = 14.0;
        let left_w = (area.w * 0.43).max(200.0);
        let right_x = area.x + left_w + col_gap;
        let right_w = area.right() - right_x - 14.0;

        // Volume card
        let vol_card = RectF::new(area.x, area.y, left_w, 102.0);
        p.fill_rounded_rect(vol_card, 14.0, theme.card_bg);
        let v_circle = RectF::new(vol_card.x + 12.0, vol_card.y + 10.0, 26.0, 26.0);
        p.fill_rounded_rect(v_circle, 13.0, theme.card_hover);
        icons::draw_icon(
            p,
            if self.state.muted {
                Icon::VolumeMute
            } else {
                Icon::Volume
            },
            v_circle.inset(5.0),
            theme.text,
        );
        hits.push(HitRegion::new(v_circle, Action::CtrlToggleMute));
        p.draw_text(
            RectF::new(v_circle.right() + 10.0, vol_card.y + 11.0, 90.0, 22.0),
            i18n::t(lang, "ctrl.volume"),
            13.0,
            FontWeight::Bold,
            theme.text,
            TextAlign::Left,
        );
        p.draw_text(
            RectF::new(vol_card.right() - 56.0, vol_card.y + 12.0, 44.0, 20.0),
            &format!("{}%", (self.state.volume * 100.0).round() as u32),
            12.0,
            FontWeight::Medium,
            theme.subtext,
            TextAlign::Right,
        );
        self.vol_track = RectF::new(
            vol_card.x + 14.0,
            vol_card.y + 42.0,
            vol_card.w - 28.0,
            16.0,
        );
        p.draw_slider(
            self.vol_track,
            if self.state.muted {
                0.0
            } else {
                self.state.volume
            },
            theme.accent,
            theme.card_hover,
        );
        hits.push(HitRegion::new(
            self.vol_track,
            Action::CtrlSetVolume(self.state.volume),
        ));

        let sink_pill = RectF::new(
            vol_card.x + 12.0,
            vol_card.bottom() - 32.0,
            vol_card.w - 24.0,
            24.0,
        );
        p.fill_rounded_rect(sink_pill, 10.0, theme.card_hover.scale_alpha(0.7));
        icons::draw_icon(
            p,
            Icon::Audio,
            RectF::new(sink_pill.x + 8.0, sink_pill.y + 5.0, 14.0, 14.0),
            theme.subtext,
        );
        p.draw_text(
            RectF::new(
                sink_pill.x + 28.0,
                sink_pill.y + 2.0,
                sink_pill.w - 36.0,
                20.0,
            ),
            &self.state.sink_label,
            11.0,
            FontWeight::Medium,
            theme.subtext,
            TextAlign::Left,
        );

        // Brightness card
        let br_card = RectF::new(area.x, vol_card.bottom() + 10.0, left_w, 74.0);
        p.fill_rounded_rect(br_card, 14.0, theme.card_bg);
        let b_circle = RectF::new(br_card.x + 12.0, br_card.y + 10.0, 26.0, 26.0);
        p.fill_rounded_rect(b_circle, 13.0, theme.card_hover);
        icons::draw_icon(p, Icon::Sun, b_circle.inset(5.0), theme.text);
        p.draw_text(
            RectF::new(b_circle.right() + 10.0, br_card.y + 11.0, 96.0, 22.0),
            i18n::t(lang, "ctrl.brightness"),
            13.0,
            FontWeight::Bold,
            theme.text,
            TextAlign::Left,
        );
        p.draw_text(
            RectF::new(br_card.right() - 56.0, br_card.y + 12.0, 44.0, 20.0),
            &format!("{}%", (self.state.brightness * 100.0).round() as u32),
            12.0,
            FontWeight::Medium,
            theme.subtext,
            TextAlign::Right,
        );
        self.bright_track = RectF::new(
            br_card.x + 14.0,
            br_card.bottom() - 26.0,
            br_card.w - 28.0,
            16.0,
        );
        p.draw_slider(
            self.bright_track,
            self.state.brightness,
            theme.accent,
            theme.card_hover,
        );
        hits.push(HitRegion::new(
            self.bright_track,
            Action::CtrlSetBrightness(self.state.brightness),
        ));

        // Bottom status strip (Battery + Settings gear)
        let foot_y = br_card.bottom() + 6.0;
        if let Some(bat) = self.state.battery {
            icons::draw_icon(
                p,
                Icon::Battery,
                RectF::new(area.x + 6.0, foot_y + 2.0, 18.0, 18.0),
                if bat.percent <= 20 && !bat.charging {
                    theme.danger
                } else {
                    theme.text
                },
            );
            p.draw_text(
                RectF::new(area.x + 28.0, foot_y + 1.0, 70.0, 20.0),
                &format!("{}%", bat.percent),
                12.0,
                FontWeight::Bold,
                theme.text,
                TextAlign::Left,
            );
        }
        let gear_r = RectF::new(vol_card.right() - 24.0, foot_y, 22.0, 22.0);
        icons::draw_icon(p, Icon::Settings, gear_r.inset(2.0), theme.subtext);
        hits.push(HitRegion::new(gear_r, Action::OpenSettings));

        // Right 3x2 quick toggle tile grid
        let tiles = [
            (
                Icon::Wifi,
                if self.state.wifi_on && !self.state.wifi_ssid.is_empty() {
                    self.state.wifi_ssid.as_str()
                } else {
                    i18n::t(lang, "ctrl.wifi")
                },
                self.state.wifi_on,
                Action::CtrlToggleWifi,
                Some(Action::CtrlOpenWifiPage),
            ),
            (
                Icon::Bluetooth,
                i18n::t(lang, "ctrl.bluetooth"),
                self.state.bt_on,
                Action::CtrlToggleBluetooth,
                Some(Action::CtrlOpenBtPage),
            ),
            (
                Icon::Airplane,
                i18n::t(lang, "ctrl.airplane"),
                self.state.airplane,
                Action::CtrlToggleAirplane,
                None,
            ),
            (
                Icon::NightLight,
                i18n::t(lang, "ctrl.nightlight"),
                self.state.night_light,
                Action::CtrlToggleNightLight,
                None,
            ),
            (
                Icon::Energy,
                i18n::t(lang, "ctrl.energy"),
                self.state.energy_saver,
                Action::CtrlToggleEnergySaver,
                None,
            ),
            (
                Icon::Dnd,
                i18n::t(lang, "ctrl.dnd"),
                self.state.dnd,
                Action::CtrlToggleDnd,
                None,
            ),
        ];

        let cols = 3usize;
        let t_gap = 10.0;
        let tile_w = (right_w - t_gap * 2.0) / cols as f32;
        let tile_h = 74.0;
        let row_gap = 28.0;

        for (i, (icon, label, active, toggle_act, sub_act)) in tiles.into_iter().enumerate() {
            let col = i % cols;
            let row = i / cols;
            let tx = right_x + col as f32 * (tile_w + t_gap);
            let ty = area.y + row as f32 * (tile_h + row_gap);
            let box_r = RectF::new(tx, ty, tile_w, tile_h);

            p.fill_rounded_rect(
                box_r,
                14.0,
                if active { theme.accent } else { theme.card_bg },
            );
            let fg = if active {
                Rgba(16, 18, 24, 255)
            } else {
                theme.text
            };

            if let Some(sub) = sub_act {
                let left_r = RectF::new(box_r.x, box_r.y, box_r.w * 0.56, box_r.h);
                let right_r = RectF::new(left_r.right(), box_r.y, box_r.w * 0.44, box_r.h);
                p.draw_line(
                    left_r.right(),
                    box_r.y + 12.0,
                    left_r.right(),
                    box_r.bottom() - 12.0,
                    1.0,
                    fg.scale_alpha(0.28),
                );
                icons::draw_icon(
                    p,
                    icon,
                    RectF::new(left_r.cx() - 10.0, left_r.cy() - 10.0, 20.0, 20.0),
                    fg,
                );
                icons::draw_icon(
                    p,
                    Icon::ChevronRight,
                    RectF::new(right_r.cx() - 7.0, right_r.cy() - 7.0, 14.0, 14.0),
                    fg,
                );
                hits.push(HitRegion::new(left_r, toggle_act));
                hits.push(HitRegion::new(right_r, sub));
            } else {
                icons::draw_icon(
                    p,
                    icon,
                    RectF::new(box_r.cx() - 11.0, box_r.cy() - 11.0, 22.0, 22.0),
                    fg,
                );
                hits.push(HitRegion::new(box_r, toggle_act));
            }

            p.draw_text(
                RectF::new(box_r.x - 8.0, box_r.bottom() + 4.0, box_r.w + 16.0, 18.0),
                label,
                10.5,
                FontWeight::Regular,
                theme.text,
                TextAlign::Center,
            );
        }

        // Page dots
        let dot_x = area.right() - 4.0;
        p.fill_circle(dot_x, area.cy() - 8.0, 3.0, Rgba::WHITE);
        p.fill_circle(dot_x, area.cy() + 6.0, 3.0, theme.subtext.scale_alpha(0.5));
    }

    fn on_action(&mut self, action: &Action, ctx: &mut PanelCtx) -> bool {
        match action {
            Action::CtrlSetVolume(v) => {
                self.state.volume = v.clamp(0.0, 1.0);
                self.state.muted = false;
                set_audio_volume(self.state.volume);
                true
            }
            Action::CtrlToggleMute => {
                self.state.muted = !self.state.muted;
                set_audio_mute(self.state.muted);
                true
            }
            Action::CtrlSetBrightness(v) => {
                self.state.brightness = v.clamp(0.05, 1.0);
                set_brightness(self.state.brightness);
                true
            }
            Action::CtrlToggleWifi => {
                self.state.wifi_on = !self.state.wifi_on;
                set_wifi_enabled(self.state.wifi_on);
                true
            }
            Action::CtrlOpenWifiPage => {
                self.state.wifi_networks = list_wifi_networks();
                self.subpage = ControlsSubPage::Wifi;
                true
            }
            Action::CtrlConnectWifi(ssid) => {
                connect_wifi(ssid);
                self.state.wifi_ssid = ssid.clone();
                self.subpage = ControlsSubPage::Main;
                true
            }
            Action::CtrlToggleBluetooth => {
                self.state.bt_on = !self.state.bt_on;
                set_bluetooth_powered(self.state.bt_on);
                true
            }
            Action::CtrlOpenBtPage => {
                self.state.bt_devices = list_bt_devices();
                self.subpage = ControlsSubPage::Bluetooth;
                true
            }
            Action::CtrlConnectBt(mac) => {
                connect_bt(mac);
                self.subpage = ControlsSubPage::Main;
                true
            }
            Action::CtrlToggleAirplane => {
                self.state.airplane = !self.state.airplane;
                set_airplane(self.state.airplane);
                true
            }
            Action::CtrlToggleNightLight => {
                self.state.night_light = !self.state.night_light;
                set_night_light(self.state.night_light);
                true
            }
            Action::CtrlToggleEnergySaver => {
                self.state.energy_saver = !self.state.energy_saver;
                set_power_saver(self.state.energy_saver);
                true
            }
            Action::CtrlToggleDnd => {
                self.state.dnd = !self.state.dnd;
                let _ = ctx;
                true
            }
            Action::CtrlBackMain => {
                self.subpage = ControlsSubPage::Main;
                true
            }
            _ => false,
        }
    }

    fn on_event(&mut self, event: &AppEvent, _ctx: &mut PanelCtx) -> bool {
        if matches!(event, AppEvent::ControlsRefreshed) {
            self.refresh_now();
            return true;
        }
        false
    }
}

impl ControlsPanel {
    fn draw_subpage(
        &mut self,
        p: &mut Painter,
        area: RectF,
        theme: &ThemeColors,
        lang: Lang,
        hits: &mut Vec<HitRegion>,
    ) {
        let back_r = RectF::new(area.x, area.y, 76.0, 26.0);
        p.fill_rounded_rect(back_r, 8.0, theme.card_bg);
        icons::draw_icon(
            p,
            Icon::ChevronLeft,
            RectF::new(back_r.x + 6.0, back_r.y + 5.0, 16.0, 16.0),
            theme.text,
        );
        p.draw_text(
            RectF::new(back_r.x + 24.0, back_r.y + 2.0, 48.0, 22.0),
            i18n::t(lang, "ctrl.back"),
            11.5,
            FontWeight::SemiBold,
            theme.text,
            TextAlign::Left,
        );
        hits.push(HitRegion::new(back_r, Action::CtrlBackMain));

        let title = match self.subpage {
            ControlsSubPage::Wifi => i18n::t(lang, "ctrl.wifi"),
            ControlsSubPage::Bluetooth => i18n::t(lang, "ctrl.bluetooth"),
            ControlsSubPage::Main => "",
        };
        p.draw_text(
            RectF::new(back_r.right() + 12.0, area.y + 2.0, 200.0, 22.0),
            title,
            13.5,
            FontWeight::Bold,
            theme.text,
            TextAlign::Left,
        );

        let mut y = area.y + 38.0;
        match self.subpage {
            ControlsSubPage::Wifi => {
                for (ssid, active) in &self.state.wifi_networks {
                    if y + 32.0 > area.bottom() {
                        break;
                    }
                    let row = RectF::new(area.x, y, area.w, 30.0);
                    p.fill_rounded_rect(
                        row,
                        9.0,
                        if *active {
                            theme.accent.scale_alpha(0.24)
                        } else {
                            theme.card_bg
                        },
                    );
                    icons::draw_icon(
                        p,
                        Icon::Wifi,
                        RectF::new(row.x + 10.0, row.y + 7.0, 16.0, 16.0),
                        if *active { theme.accent } else { theme.subtext },
                    );
                    p.draw_text(
                        RectF::new(row.x + 34.0, row.y + 5.0, row.w - 44.0, 20.0),
                        ssid,
                        12.0,
                        FontWeight::Medium,
                        theme.text,
                        TextAlign::Left,
                    );
                    hits.push(HitRegion::new(row, Action::CtrlConnectWifi(ssid.clone())));
                    y += 34.0;
                }
            }
            ControlsSubPage::Bluetooth => {
                for (mac, name, connected) in &self.state.bt_devices {
                    if y + 32.0 > area.bottom() {
                        break;
                    }
                    let row = RectF::new(area.x, y, area.w, 30.0);
                    p.fill_rounded_rect(
                        row,
                        9.0,
                        if *connected {
                            theme.accent.scale_alpha(0.24)
                        } else {
                            theme.card_bg
                        },
                    );
                    icons::draw_icon(
                        p,
                        Icon::Bluetooth,
                        RectF::new(row.x + 10.0, row.y + 7.0, 16.0, 16.0),
                        if *connected {
                            theme.accent
                        } else {
                            theme.subtext
                        },
                    );
                    p.draw_text(
                        RectF::new(row.x + 34.0, row.y + 5.0, row.w - 44.0, 20.0),
                        name,
                        12.0,
                        FontWeight::Medium,
                        theme.text,
                        TextAlign::Left,
                    );
                    hits.push(HitRegion::new(row, Action::CtrlConnectBt(mac.clone())));
                    y += 34.0;
                }
            }
            ControlsSubPage::Main => {}
        }
    }
}

pub fn read_audio_volume() -> Option<(f32, bool)> {
    if command_exists("wpctl")
        && let Ok(out) = Command::new("wpctl")
            .args(["get-volume", "@DEFAULT_AUDIO_SINK@"])
            .output()
        && out.status.success()
    {
        let txt = String::from_utf8_lossy(&out.stdout);
        let muted = txt.contains("[MUTED]");
        if let Some(val_s) = txt.split_whitespace().nth(1)
            && let Ok(v) = val_s.parse::<f32>()
        {
            return Some((v.clamp(0.0, 1.0), muted));
        }
    }
    if command_exists("pactl")
        && let Ok(out) = Command::new("pactl")
            .args(["get-sink-volume", "@DEFAULT_SINK@"])
            .output()
        && out.status.success()
    {
        let txt = String::from_utf8_lossy(&out.stdout);
        for tok in txt.split_whitespace() {
            if let Some(pct_s) = tok.strip_suffix('%')
                && let Ok(p) = pct_s.parse::<f32>()
            {
                return Some(((p / 100.0).clamp(0.0, 1.0), false));
            }
        }
    }
    None
}

pub fn set_audio_volume(vol: f32) {
    let v = vol.clamp(0.0, 1.0);
    if command_exists("wpctl") {
        let _ = Command::new("wpctl")
            .args(["set-volume", "@DEFAULT_AUDIO_SINK@", &format!("{v:.2}")])
            .spawn();
    } else if command_exists("pactl") {
        let pct = (v * 100.0).round() as u32;
        let _ = Command::new("pactl")
            .args(["set-sink-volume", "@DEFAULT_SINK@", &format!("{pct}%")])
            .spawn();
    }
}

pub fn set_audio_mute(muted: bool) {
    let val = if muted { "1" } else { "0" };
    if command_exists("wpctl") {
        let _ = Command::new("wpctl")
            .args(["set-mute", "@DEFAULT_AUDIO_SINK@", val])
            .spawn();
    } else if command_exists("pactl") {
        let _ = Command::new("pactl")
            .args(["set-sink-mute", "@DEFAULT_SINK@", val])
            .spawn();
    }
}

pub fn read_brightness() -> Option<f32> {
    if let Ok(entries) = fs::read_dir("/sys/class/backlight") {
        for e in entries.flatten() {
            let p = e.path();
            if let (Ok(cur), Ok(max)) = (
                fs::read_to_string(p.join("brightness")),
                fs::read_to_string(p.join("max_brightness")),
            ) && let (Ok(c), Ok(m)) = (cur.trim().parse::<f32>(), max.trim().parse::<f32>())
                && m > 0.0
            {
                return Some((c / m).clamp(0.05, 1.0));
            }
        }
    }
    None
}

pub fn set_brightness(val: f32) {
    if command_exists("brightnessctl") {
        let pct = (val.clamp(0.05, 1.0) * 100.0).round() as u32;
        let _ = Command::new("brightnessctl")
            .args(["set", &format!("{pct}%")])
            .spawn();
    }
}

fn read_wifi_status() -> Option<(bool, String)> {
    if !command_exists("nmcli") {
        return None;
    }
    let radio = Command::new("nmcli")
        .args(["radio", "wifi"])
        .output()
        .ok()?;
    let on = String::from_utf8_lossy(&radio.stdout).trim() == "enabled";
    let mut ssid = "Wi-Fi".to_string();
    if on
        && let Ok(act) = Command::new("nmcli")
            .args(["-t", "-f", "ACTIVE,SSID", "dev", "wifi"])
            .output()
    {
        for line in String::from_utf8_lossy(&act.stdout).lines() {
            if let Some(name) = line.strip_prefix("yes:")
                && !name.is_empty()
            {
                ssid = name.to_string();
                break;
            }
        }
    }
    Some((on, ssid))
}

fn set_wifi_enabled(on: bool) {
    if command_exists("nmcli") {
        let _ = Command::new("nmcli")
            .args(["radio", "wifi", if on { "on" } else { "off" }])
            .spawn();
    }
}

fn list_wifi_networks() -> Vec<(String, bool)> {
    if !command_exists("nmcli") {
        return Vec::new();
    }
    let Ok(out) = Command::new("nmcli")
        .args(["-t", "-f", "ACTIVE,SSID", "dev", "wifi", "list"])
        .output()
    else {
        return Vec::new();
    };
    let mut list = Vec::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        if let Some((act, ssid)) = line.split_once(':')
            && !ssid.is_empty()
        {
            list.push((ssid.to_string(), act == "yes"));
        }
    }
    list.truncate(6);
    list
}

fn connect_wifi(ssid: &str) {
    if command_exists("nmcli") {
        let _ = Command::new("nmcli")
            .args(["dev", "wifi", "connect", ssid])
            .spawn();
    }
}

fn read_bluetooth_powered() -> Option<bool> {
    if !command_exists("bluetoothctl") {
        return None;
    }
    let out = Command::new("bluetoothctl").arg("show").output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).contains("Powered: yes"))
}

fn set_bluetooth_powered(on: bool) {
    if command_exists("bluetoothctl") {
        let _ = Command::new("bluetoothctl")
            .args(["power", if on { "on" } else { "off" }])
            .spawn();
    }
}

fn list_bt_devices() -> Vec<(String, String, bool)> {
    if !command_exists("bluetoothctl") {
        return Vec::new();
    }
    let Ok(out) = Command::new("bluetoothctl").arg("devices").output() else {
        return Vec::new();
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| {
            let rest = line.strip_prefix("Device ")?;
            let (mac, name) = rest.split_once(' ')?;
            Some((mac.to_string(), name.to_string(), false))
        })
        .take(6)
        .collect()
}

fn connect_bt(mac: &str) {
    if command_exists("bluetoothctl") {
        let _ = Command::new("bluetoothctl").args(["connect", mac]).spawn();
    }
}

fn set_airplane(on: bool) {
    if command_exists("rfkill") {
        let _ = Command::new("rfkill")
            .args([if on { "block" } else { "unblock" }, "all"])
            .spawn();
    }
}

fn set_night_light(on: bool) {
    if command_exists("gsettings") {
        let _ = Command::new("gsettings")
            .args([
                "set",
                "org.gnome.settings-daemon.plugins.color",
                "night-light-enabled",
                if on { "true" } else { "false" },
            ])
            .spawn();
    } else if command_exists("redshift") {
        if on {
            let _ = Command::new("redshift").args(["-O", "4200"]).spawn();
        } else {
            let _ = Command::new("redshift").arg("-x").spawn();
        }
    }
}

fn set_power_saver(on: bool) {
    if command_exists("powerprofilesctl") {
        let _ = Command::new("powerprofilesctl")
            .args(["set", if on { "power-saver" } else { "balanced" }])
            .spawn();
    }
}
