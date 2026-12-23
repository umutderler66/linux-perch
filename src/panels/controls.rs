//! Quick Controls tab: asynchronous PipeWire/PulseAudio volume, backlight/XRandR brightness,
//! Wi-Fi, Bluetooth, Airplane mode, Night Light, Power Saver, and Do Not Disturb.

use std::collections::HashSet;
use std::fs;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::config::{Rgba, ThemeColors};
use crate::events::{AppEvent, EventSender};
use crate::geometry::RectF;
use crate::i18n::{self, Lang};
use crate::panels::{Panel, PanelCtx, PanelId};
use crate::platform::dbus::{self, BatteryInfo};
use crate::platform::desktop::command_exists;
use crate::ui::hit::{Action, HitRegion};
use crate::ui::icons::{self, Icon};
use crate::ui::painter::{FontWeight, Painter, TextAlign};
use crate::ui::scroll::ScrollState;

const USER_GRACE: Duration = Duration::from_millis(1600);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ControlsSubPage {
    Main,
    Wifi,
    Bluetooth,
}

/// Snapshot collected on a background worker thread (never blocks UI redraws).
#[derive(Clone, Debug, PartialEq)]
pub struct ControlsSnapshot {
    pub volume: f32,
    pub muted: bool,
    pub sink_label: String,
    pub mic_muted: bool,
    pub brightness: f32,
    pub has_brightness: bool,
    pub has_sysfs_backlight: bool,
    pub battery: Option<BatteryInfo>,
    pub wifi_on: bool,
    pub wifi_ssid: String,
    pub bt_on: bool,
    pub airplane: bool,
    pub night_light: bool,
    pub energy_saver: bool,
    pub dnd: Option<bool>,
}

impl Default for ControlsSnapshot {
    fn default() -> Self {
        Self {
            volume: 0.62,
            muted: false,
            sink_label: "Speakers".into(),
            mic_muted: false,
            brightness: 1.0,
            has_brightness: false,
            has_sysfs_backlight: false,
            battery: None,
            wifi_on: true,
            wifi_ssid: "Wi-Fi".into(),
            bt_on: false,
            airplane: false,
            night_light: false,
            energy_saver: false,
            dnd: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ControlsState {
    pub volume: f32,
    pub muted: bool,
    pub sink_label: String,
    pub mic_muted: bool,
    pub brightness: f32,
    pub has_brightness: bool,
    pub has_sysfs_backlight: bool,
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
            mic_muted: false,
            brightness: 1.0,
            has_brightness: false,
            has_sysfs_backlight: false,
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
    pub wifi_scanning: bool,
    pub bt_scanning: bool,
    pub subpage_scroll: ScrollState,
    vol_track: RectF,
    bright_track: RectF,
    pending_vol: Arc<Mutex<Option<(f32, bool)>>>,
    vol_worker_running: Arc<AtomicBool>,
    pending_bright: Arc<Mutex<Option<(f32, bool)>>>,
    bright_worker_running: Arc<AtomicBool>,
    last_audio_cmd: Instant,
    last_bright_cmd: Instant,
    last_wifi_cmd: Instant,
    last_bt_cmd: Instant,
    last_airplane_cmd: Instant,
    last_night_cmd: Instant,
    last_energy_cmd: Instant,
    last_dnd_cmd: Instant,
}

impl Default for ControlsPanel {
    fn default() -> Self {
        Self::new()
    }
}

impl ControlsPanel {
    pub fn new() -> Self {
        let past = Instant::now() - Duration::from_secs(10);
        Self {
            state: ControlsState::default(),
            subpage: ControlsSubPage::Main,
            page: 0,
            wifi_scanning: false,
            bt_scanning: false,
            subpage_scroll: ScrollState::default(),
            vol_track: RectF::default(),
            bright_track: RectF::default(),
            pending_vol: Arc::new(Mutex::new(None)),
            vol_worker_running: Arc::new(AtomicBool::new(false)),
            pending_bright: Arc::new(Mutex::new(None)),
            bright_worker_running: Arc::new(AtomicBool::new(false)),
            last_audio_cmd: past,
            last_bright_cmd: past,
            last_wifi_cmd: past,
            last_bt_cmd: past,
            last_airplane_cmd: past,
            last_night_cmd: past,
            last_energy_cmd: past,
            last_dnd_cmd: past,
        }
    }

    pub fn set_demo_data(&mut self) {
        self.state = ControlsState {
            volume: 0.62,
            muted: false,
            sink_label: "Speakers".into(),
            mic_muted: false,
            brightness: 0.80,
            has_brightness: true,
            has_sysfs_backlight: true,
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

    pub fn apply_snapshot(&mut self, snap: ControlsSnapshot) {
        if self.last_audio_cmd.elapsed() >= USER_GRACE {
            self.state.volume = snap.volume;
            self.state.muted = snap.muted;
        }
        if !snap.sink_label.is_empty() {
            self.state.sink_label = snap.sink_label;
        }
        self.state.mic_muted = snap.mic_muted;
        if self.last_bright_cmd.elapsed() >= USER_GRACE {
            self.state.brightness = snap.brightness;
        }
        self.state.has_brightness = snap.has_brightness;
        self.state.has_sysfs_backlight = snap.has_sysfs_backlight;
        self.state.battery = snap.battery;
        if self.last_wifi_cmd.elapsed() >= USER_GRACE
            && self.last_airplane_cmd.elapsed() >= USER_GRACE
        {
            self.state.wifi_on = snap.wifi_on;
            self.state.wifi_ssid = snap.wifi_ssid;
        }
        if self.last_bt_cmd.elapsed() >= USER_GRACE
            && self.last_airplane_cmd.elapsed() >= USER_GRACE
        {
            self.state.bt_on = snap.bt_on;
        }
        if self.last_airplane_cmd.elapsed() >= USER_GRACE {
            self.state.airplane = snap.airplane;
        }
        if self.last_night_cmd.elapsed() >= USER_GRACE {
            self.state.night_light = snap.night_light;
        }
        if self.last_energy_cmd.elapsed() >= USER_GRACE {
            self.state.energy_saver = snap.energy_saver;
        }
        if self.last_dnd_cmd.elapsed() >= USER_GRACE
            && let Some(dnd) = snap.dnd
        {
            self.state.dnd = dnd;
        }
    }

    pub fn spawn_refresh(&self, tx: EventSender) {
        std::thread::Builder::new()
            .name("ctrl-refresh".into())
            .spawn(move || {
                let mut conn = None;
                let mut check_upower = true;
                let snap = collect_controls_snapshot(&mut conn, &mut check_upower);
                tx.send(AppEvent::ControlsLoaded(snap));
            })
            .ok();
    }

    fn queue_volume(&self, vol: f32, unmute: bool) {
        if let Ok(mut guard) = self.pending_vol.lock() {
            let prev_unmute = guard.is_some_and(|(_, u)| u);
            *guard = Some((vol, unmute || prev_unmute));
        }
        if self
            .vol_worker_running
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            let pending = Arc::clone(&self.pending_vol);
            let running = Arc::clone(&self.vol_worker_running);
            std::thread::Builder::new()
                .name("ctrl-vol".into())
                .spawn(move || {
                    loop {
                        let next = pending.lock().ok().and_then(|mut g| g.take());
                        let Some((v, need_unmute)) = next else {
                            running.store(false, Ordering::Release);
                            if pending.lock().ok().is_some_and(|g| g.is_some())
                                && running
                                    .compare_exchange(
                                        false,
                                        true,
                                        Ordering::AcqRel,
                                        Ordering::Acquire,
                                    )
                                    .is_ok()
                            {
                                continue;
                            }
                            break;
                        };
                        if need_unmute {
                            apply_audio_mute_sync(false);
                        }
                        apply_audio_volume_sync(v);
                        std::thread::sleep(Duration::from_millis(45));
                    }
                })
                .ok();
        }
    }

    fn queue_brightness(&self, val: f32, has_sysfs: bool) {
        if let Ok(mut guard) = self.pending_bright.lock() {
            *guard = Some((val, has_sysfs));
        }
        if self
            .bright_worker_running
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            let pending = Arc::clone(&self.pending_bright);
            let running = Arc::clone(&self.bright_worker_running);
            std::thread::Builder::new()
                .name("ctrl-bright".into())
                .spawn(move || {
                    loop {
                        let next = pending.lock().ok().and_then(|mut g| g.take());
                        let Some((v, sysfs)) = next else {
                            running.store(false, Ordering::Release);
                            if pending.lock().ok().is_some_and(|g| g.is_some())
                                && running
                                    .compare_exchange(
                                        false,
                                        true,
                                        Ordering::AcqRel,
                                        Ordering::Acquire,
                                    )
                                    .is_ok()
                            {
                                continue;
                            }
                            break;
                        };
                        apply_brightness_sync(v, sysfs);
                        std::thread::sleep(Duration::from_millis(50));
                    }
                })
                .ok();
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

    fn on_open(&mut self, ctx: &mut PanelCtx) {
        self.spawn_refresh(ctx.tx.clone());
    }

    fn on_close(&mut self, _ctx: &mut PanelCtx) {
        self.subpage = ControlsSubPage::Main;
        self.subpage_scroll.reset();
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
        let right_w = area.right() - right_x - 6.0;

        // Responsive vertical heights so bottom footer & row 2 labels stay inside area at all heights
        let foot_h = 24.0;
        let avail_l = (area.h - foot_h - 14.0).max(136.0);
        let vol_h = (avail_l * 0.58).clamp(80.0, 102.0);
        let br_h = (avail_l - vol_h).clamp(56.0, 74.0);
        let card_gap = if area.h < 205.0 { 6.0 } else { 10.0 };

        // Volume card
        let vol_card = RectF::new(area.x, area.y, left_w, vol_h);
        p.fill_rounded_rect(vol_card, 14.0, theme.card_bg);
        let v_circle = RectF::new(vol_card.x + 12.0, vol_card.y + 8.0, 26.0, 26.0);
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
            RectF::new(v_circle.right() + 10.0, vol_card.y + 9.0, 90.0, 22.0),
            i18n::t(lang, "ctrl.volume"),
            13.0,
            FontWeight::Bold,
            theme.text,
            TextAlign::Left,
        );
        p.draw_text(
            RectF::new(vol_card.right() - 56.0, vol_card.y + 10.0, 44.0, 20.0),
            &format!("{}%", (self.state.volume * 100.0).round() as u32),
            12.0,
            FontWeight::Medium,
            theme.subtext,
            TextAlign::Right,
        );
        let vol_track_y = if vol_h < 90.0 {
            vol_card.y + 38.0
        } else {
            vol_card.y + 42.0
        };
        self.vol_track = RectF::new(vol_card.x + 14.0, vol_track_y, vol_card.w - 28.0, 16.0);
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
            RectF::new(
                self.vol_track.x,
                self.vol_track.y - 4.0,
                self.vol_track.w,
                self.vol_track.h + 8.0,
            ),
            Action::CtrlSetVolume(self.state.volume),
        ));

        let sink_h = if vol_h < 90.0 { 20.0 } else { 24.0 };
        let sink_pill = RectF::new(
            vol_card.x + 12.0,
            vol_card.bottom() - sink_h - 6.0,
            vol_card.w - 24.0,
            sink_h,
        );
        p.fill_rounded_rect(sink_pill, 10.0, theme.card_hover.scale_alpha(0.7));
        icons::draw_icon(
            p,
            Icon::Audio,
            RectF::new(sink_pill.x + 8.0, sink_pill.cy() - 7.0, 14.0, 14.0),
            theme.subtext,
        );
        p.draw_text(
            RectF::new(
                sink_pill.x + 28.0,
                sink_pill.y + 1.0,
                sink_pill.w - 36.0,
                sink_pill.h - 2.0,
            ),
            &self.state.sink_label,
            11.0,
            FontWeight::Medium,
            theme.subtext,
            TextAlign::Left,
        );

        // Brightness card
        let br_card = RectF::new(area.x, vol_card.bottom() + card_gap, left_w, br_h);
        if br_card.bottom() <= area.bottom() + 2.0 {
            p.fill_rounded_rect(br_card, 14.0, theme.card_bg);
            let b_circle = RectF::new(br_card.x + 12.0, br_card.y + 8.0, 26.0, 26.0);
            p.fill_rounded_rect(b_circle, 13.0, theme.card_hover);
            icons::draw_icon(p, Icon::Sun, b_circle.inset(5.0), theme.text);
            p.draw_text(
                RectF::new(b_circle.right() + 10.0, br_card.y + 9.0, 96.0, 22.0),
                i18n::t(lang, "ctrl.brightness"),
                13.0,
                FontWeight::Bold,
                theme.text,
                TextAlign::Left,
            );
            p.draw_text(
                RectF::new(br_card.right() - 56.0, br_card.y + 10.0, 44.0, 20.0),
                &format!("{}%", (self.state.brightness * 100.0).round() as u32),
                12.0,
                FontWeight::Medium,
                theme.subtext,
                TextAlign::Right,
            );
            self.bright_track = RectF::new(
                br_card.x + 14.0,
                br_card.bottom() - 22.0,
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
                RectF::new(
                    self.bright_track.x,
                    self.bright_track.y - 4.0,
                    self.bright_track.w,
                    self.bright_track.h + 8.0,
                ),
                Action::CtrlSetBrightness(self.state.brightness),
            ));

            // Bottom status strip (Battery + Settings gear)
            let foot_y = br_card.bottom() + 4.0;
            if foot_y + 22.0 <= area.bottom() + 4.0 {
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
            }
        }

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
        let row_gap = if area.h < 205.0 { 24.0 } else { 28.0 };
        let tile_h = ((area.h - row_gap - 22.0) * 0.5).clamp(56.0, 74.0);

        for (i, (icon, label, active, toggle_act, sub_act)) in tiles.into_iter().enumerate() {
            let col = i % cols;
            let row = i / cols;
            let tx = right_x + col as f32 * (tile_w + t_gap);
            let ty = area.y + row as f32 * (tile_h + row_gap);
            let box_r = RectF::new(tx, ty, tile_w, tile_h);
            if box_r.bottom() + 20.0 > area.bottom() + 4.0 {
                continue;
            }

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
    }

    fn on_action(&mut self, action: &Action, ctx: &mut PanelCtx) -> bool {
        match action {
            Action::CtrlSetVolume(v) => {
                let was_muted = self.state.muted;
                self.state.volume = v.clamp(0.0, 1.0);
                self.state.muted = false;
                self.last_audio_cmd = Instant::now();
                self.queue_volume(self.state.volume, was_muted);
                true
            }
            Action::CtrlToggleMute => {
                self.state.muted = !self.state.muted;
                self.last_audio_cmd = Instant::now();
                set_audio_mute(self.state.muted);
                true
            }
            Action::CtrlSetBrightness(v) => {
                self.state.brightness = v.clamp(0.05, 1.0);
                self.last_bright_cmd = Instant::now();
                self.queue_brightness(self.state.brightness, self.state.has_sysfs_backlight);
                true
            }
            Action::CtrlToggleWifi => {
                self.state.wifi_on = !self.state.wifi_on;
                if self.state.wifi_on {
                    self.state.airplane = false;
                }
                self.last_wifi_cmd = Instant::now();
                set_wifi_enabled(self.state.wifi_on);
                true
            }
            Action::CtrlOpenWifiPage => {
                self.wifi_scanning = true;
                self.subpage = ControlsSubPage::Wifi;
                self.subpage_scroll.reset();
                let tx = ctx.tx.clone();
                std::thread::Builder::new()
                    .name("wifi-scan".into())
                    .spawn(move || {
                        let nets = list_wifi_networks();
                        tx.send(AppEvent::WifiNetworksLoaded(nets));
                    })
                    .ok();
                true
            }
            Action::CtrlConnectWifi(ssid) => {
                connect_wifi(ssid);
                self.state.wifi_ssid = ssid.clone();
                self.state.wifi_on = true;
                self.last_wifi_cmd = Instant::now();
                self.subpage = ControlsSubPage::Main;
                self.subpage_scroll.reset();
                true
            }
            Action::CtrlToggleBluetooth => {
                self.state.bt_on = !self.state.bt_on;
                if self.state.bt_on {
                    self.state.airplane = false;
                }
                self.last_bt_cmd = Instant::now();
                set_bluetooth_powered(self.state.bt_on);
                true
            }
            Action::CtrlOpenBtPage => {
                self.bt_scanning = true;
                self.subpage = ControlsSubPage::Bluetooth;
                self.subpage_scroll.reset();
                let tx = ctx.tx.clone();
                std::thread::Builder::new()
                    .name("bt-scan".into())
                    .spawn(move || {
                        let devs = list_bt_devices();
                        tx.send(AppEvent::BtDevicesLoaded(devs));
                    })
                    .ok();
                true
            }
            Action::CtrlConnectBt(mac) => {
                let already_connected = self
                    .state
                    .bt_devices
                    .iter()
                    .find(|(m, _, _)| m == mac)
                    .is_some_and(|(_, _, c)| *c);
                if already_connected {
                    disconnect_bt(mac);
                } else {
                    connect_bt(mac);
                }
                for (m, _, c) in &mut self.state.bt_devices {
                    if m == mac {
                        *c = !already_connected;
                    }
                }
                self.last_bt_cmd = Instant::now();
                self.subpage = ControlsSubPage::Main;
                self.subpage_scroll.reset();
                true
            }
            Action::CtrlToggleAirplane => {
                self.state.airplane = !self.state.airplane;
                if self.state.airplane {
                    self.state.wifi_on = false;
                    self.state.bt_on = false;
                }
                self.last_airplane_cmd = Instant::now();
                set_airplane(self.state.airplane);
                true
            }
            Action::CtrlToggleNightLight => {
                self.state.night_light = !self.state.night_light;
                self.last_night_cmd = Instant::now();
                set_night_light(self.state.night_light);
                true
            }
            Action::CtrlToggleEnergySaver => {
                self.state.energy_saver = !self.state.energy_saver;
                self.last_energy_cmd = Instant::now();
                set_power_saver(self.state.energy_saver);
                true
            }
            Action::CtrlToggleDnd => {
                self.state.dnd = !self.state.dnd;
                self.last_dnd_cmd = Instant::now();
                set_dnd(self.state.dnd);
                true
            }
            Action::CtrlBackMain => {
                self.subpage = ControlsSubPage::Main;
                self.subpage_scroll.reset();
                true
            }
            _ => false,
        }
    }

    fn on_event(&mut self, event: &AppEvent, ctx: &mut PanelCtx) -> bool {
        match event {
            AppEvent::ControlsRefreshed => {
                self.spawn_refresh(ctx.tx.clone());
                false
            }
            AppEvent::ControlsLoaded(snap) => {
                self.apply_snapshot(snap.clone());
                true
            }
            AppEvent::WifiNetworksLoaded(nets) => {
                self.wifi_scanning = false;
                self.state.wifi_networks = nets.clone();
                true
            }
            AppEvent::BtDevicesLoaded(devs) => {
                self.bt_scanning = false;
                self.state.bt_devices = devs.clone();
                true
            }
            _ => false,
        }
    }

    fn on_wheel(&mut self, delta_y: f32) -> bool {
        if self.subpage != ControlsSubPage::Main {
            return self.subpage_scroll.scroll_by(delta_y);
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

        let (title, ref_action, scanning) = match self.subpage {
            ControlsSubPage::Wifi => (
                i18n::t(lang, "ctrl.wifi"),
                Action::CtrlOpenWifiPage,
                self.wifi_scanning,
            ),
            ControlsSubPage::Bluetooth => (
                i18n::t(lang, "ctrl.bluetooth"),
                Action::CtrlOpenBtPage,
                self.bt_scanning,
            ),
            ControlsSubPage::Main => return,
        };
        p.draw_text(
            RectF::new(back_r.right() + 12.0, area.y + 2.0, 200.0, 22.0),
            title,
            13.5,
            FontWeight::Bold,
            theme.text,
            TextAlign::Left,
        );

        let ref_r = RectF::new(area.right() - 26.0, area.y, 26.0, 26.0);
        p.fill_rounded_rect(
            ref_r,
            8.0,
            if scanning {
                theme.accent.scale_alpha(0.26)
            } else {
                theme.card_bg
            },
        );
        icons::draw_icon(
            p,
            Icon::Refresh,
            ref_r.inset(5.0),
            if scanning { theme.accent } else { theme.text },
        );
        hits.push(HitRegion::new(ref_r, ref_action));

        let list_top = area.y + 36.0;
        let list_area = RectF::new(
            area.x,
            list_top,
            area.w,
            (area.bottom() - list_top).max(0.0),
        );
        let stride = 34.0;

        match self.subpage {
            ControlsSubPage::Wifi => {
                if self.state.wifi_networks.is_empty() {
                    self.subpage_scroll.set_bounds(0.0, list_area.h);
                    let msg = if self.wifi_scanning {
                        i18n::t(lang, "ctrl.scanning")
                    } else {
                        i18n::t(lang, "ctrl.empty")
                    };
                    p.draw_text(
                        RectF::new(area.x, list_top + 24.0, area.w, 22.0),
                        msg,
                        12.0,
                        FontWeight::Regular,
                        theme.subtext,
                        TextAlign::Center,
                    );
                    return;
                }
                let (first, visible) = self.subpage_scroll.list_window(
                    self.state.wifi_networks.len(),
                    stride,
                    list_area.h,
                );
                let row_w = if self.state.wifi_networks.len() > visible {
                    area.w - 8.0
                } else {
                    area.w
                };
                let mut y = list_top;
                for (ssid, active) in self.state.wifi_networks.iter().skip(first).take(visible) {
                    if y + 30.0 > area.bottom() + 1.0 {
                        break;
                    }
                    let row = RectF::new(area.x, y, row_w, 30.0);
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
                        RectF::new(row.x + 34.0, row.y + 5.0, (row.w - 44.0).max(40.0), 20.0),
                        ssid,
                        12.0,
                        FontWeight::Medium,
                        theme.text,
                        TextAlign::Left,
                    );
                    hits.push(HitRegion::new(row, Action::CtrlConnectWifi(ssid.clone())));
                    y += stride;
                }
                self.subpage_scroll.draw_bar(p, list_area, theme.text);
            }
            ControlsSubPage::Bluetooth => {
                if self.state.bt_devices.is_empty() {
                    self.subpage_scroll.set_bounds(0.0, list_area.h);
                    let msg = if self.bt_scanning {
                        i18n::t(lang, "ctrl.scanning")
                    } else {
                        i18n::t(lang, "ctrl.empty")
                    };
                    p.draw_text(
                        RectF::new(area.x, list_top + 24.0, area.w, 22.0),
                        msg,
                        12.0,
                        FontWeight::Regular,
                        theme.subtext,
                        TextAlign::Center,
                    );
                    return;
                }
                let (first, visible) = self.subpage_scroll.list_window(
                    self.state.bt_devices.len(),
                    stride,
                    list_area.h,
                );
                let row_w = if self.state.bt_devices.len() > visible {
                    area.w - 8.0
                } else {
                    area.w
                };
                let mut y = list_top;
                for (mac, name, connected) in self.state.bt_devices.iter().skip(first).take(visible)
                {
                    if y + 30.0 > area.bottom() + 1.0 {
                        break;
                    }
                    let row = RectF::new(area.x, y, row_w, 30.0);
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
                        RectF::new(row.x + 34.0, row.y + 5.0, (row.w - 44.0).max(40.0), 20.0),
                        name,
                        12.0,
                        FontWeight::Medium,
                        theme.text,
                        TextAlign::Left,
                    );
                    hits.push(HitRegion::new(row, Action::CtrlConnectBt(mac.clone())));
                    y += stride;
                }
                self.subpage_scroll.draw_bar(p, list_area, theme.text);
            }
            ControlsSubPage::Main => {}
        }
    }
}

/// Collects system audio, brightness, battery, Wi-Fi, BT, Night Light, power profile, and DND state off the UI thread.
pub fn collect_controls_snapshot(
    upower_conn: &mut Option<zbus::blocking::Connection>,
    check_upower: &mut bool,
) -> ControlsSnapshot {
    let mut snap = ControlsSnapshot::default();
    if let Some((vol, muted, label)) = read_audio_state() {
        snap.volume = vol;
        snap.muted = muted;
        if !label.is_empty() {
            snap.sink_label = label;
        }
    }
    if let Some(mic_muted) = read_mic_muted() {
        snap.mic_muted = mic_muted;
    }
    if let Some(b) = read_sysfs_brightness() {
        snap.brightness = b;
        snap.has_brightness = true;
        snap.has_sysfs_backlight = true;
    } else if std::env::var_os("DISPLAY").is_some()
        && command_exists("xrandr")
        && let Some(b) = read_xrandr_brightness()
    {
        snap.brightness = b;
        snap.has_brightness = true;
        snap.has_sysfs_backlight = false;
    }
    snap.battery = dbus::read_battery_cached(upower_conn, check_upower);
    if let Some((on, ssid)) = read_wifi_status_fast() {
        snap.wifi_on = on;
        snap.wifi_ssid = ssid;
    }
    if let Some((bt_on, airplane)) = read_rfkill_radios() {
        snap.bt_on = bt_on;
        snap.airplane = airplane;
    }
    if let Some(nl) = read_night_light() {
        snap.night_light = nl;
    }
    if let Some(saver) = read_power_saver() {
        snap.energy_saver = saver;
    }
    snap.dnd = read_dnd();
    snap
}

fn spawn_bg(name: &'static str, f: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new().name(name.into()).spawn(f).ok();
}

fn run_quiet(prog: &str, args: &[&str]) {
    let _ = Command::new(prog)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

pub fn read_audio_volume() -> Option<(f32, bool)> {
    read_audio_state().map(|(v, m, _)| (v, m))
}

fn read_audio_state() -> Option<(f32, bool, String)> {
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
            let label = read_wpctl_sink_label().unwrap_or_else(|| "Speakers".to_string());
            return Some((v.clamp(0.0, 1.0), muted, label));
        }
    }
    if command_exists("pactl")
        && let Ok(out) = Command::new("pactl")
            .args(["get-sink-volume", "@DEFAULT_SINK@"])
            .output()
        && out.status.success()
    {
        let txt = String::from_utf8_lossy(&out.stdout);
        let muted = Command::new("pactl")
            .args(["get-sink-mute", "@DEFAULT_SINK@"])
            .output()
            .ok()
            .is_some_and(|o| String::from_utf8_lossy(&o.stdout).contains("yes"));
        for tok in txt.split_whitespace() {
            if let Some(pct_s) = tok.strip_suffix('%')
                && let Ok(p) = pct_s.parse::<f32>()
            {
                return Some(((p / 100.0).clamp(0.0, 1.0), muted, "Audio".into()));
            }
        }
    }
    None
}

fn read_wpctl_sink_label() -> Option<String> {
    let out = Command::new("wpctl")
        .args(["inspect", "@DEFAULT_AUDIO_SINK@"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    for key in ["node.nick =", "node.description =", "alsa.card_name ="] {
        for line in text.lines() {
            if let Some(idx) = line.find(key) {
                let raw = line[idx + key.len()..].trim().trim_matches('"');
                if !raw.is_empty() {
                    return Some(raw.to_string());
                }
            }
        }
    }
    None
}

fn read_mic_muted() -> Option<bool> {
    if command_exists("wpctl")
        && let Ok(out) = Command::new("wpctl")
            .args(["get-volume", "@DEFAULT_AUDIO_SOURCE@"])
            .output()
        && out.status.success()
    {
        return Some(String::from_utf8_lossy(&out.stdout).contains("[MUTED]"));
    }
    if command_exists("pactl")
        && let Ok(out) = Command::new("pactl")
            .args(["get-source-mute", "@DEFAULT_SOURCE@"])
            .output()
        && out.status.success()
    {
        return Some(String::from_utf8_lossy(&out.stdout).contains("yes"));
    }
    None
}

fn apply_audio_volume_sync(vol: f32) {
    let v = vol.clamp(0.0, 1.0);
    if command_exists("wpctl") {
        let arg = format!("{v:.2}");
        run_quiet("wpctl", &["set-volume", "@DEFAULT_AUDIO_SINK@", &arg]);
    } else if command_exists("pactl") {
        let pct = format!("{}%", (v * 100.0).round() as u32);
        run_quiet("pactl", &["set-sink-volume", "@DEFAULT_SINK@", &pct]);
    }
}

fn apply_audio_mute_sync(muted: bool) {
    let val = if muted { "1" } else { "0" };
    if command_exists("wpctl") {
        run_quiet("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", val]);
    } else if command_exists("pactl") {
        run_quiet("pactl", &["set-sink-mute", "@DEFAULT_SINK@", val]);
    }
}

pub fn set_audio_volume(vol: f32) {
    spawn_bg("ctrl-vol", move || apply_audio_volume_sync(vol));
}

pub fn set_audio_mute(muted: bool) {
    spawn_bg("ctrl-mute", move || apply_audio_mute_sync(muted));
}

pub fn set_mic_mute(muted: bool) {
    spawn_bg("ctrl-mic", move || {
        let val = if muted { "1" } else { "0" };
        if command_exists("wpctl") {
            run_quiet("wpctl", &["set-mute", "@DEFAULT_AUDIO_SOURCE@", val]);
        } else if command_exists("pactl") {
            run_quiet("pactl", &["set-source-mute", "@DEFAULT_SOURCE@", val]);
        }
    });
}

pub fn read_brightness() -> Option<f32> {
    read_sysfs_brightness()
}

fn read_sysfs_brightness() -> Option<f32> {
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

fn read_xrandr_brightness() -> Option<f32> {
    let out = Command::new("xrandr").arg("--verbose").output().ok()?;
    if !out.status.success() {
        return None;
    }
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        if let Some(rest) = line.trim().strip_prefix("Brightness:")
            && let Ok(v) = rest.trim().parse::<f32>()
        {
            return Some(v.clamp(0.30, 1.0));
        }
    }
    Some(1.0)
}

fn apply_brightness_sync(val: f32, has_sysfs_backlight: bool) {
    if has_sysfs_backlight && command_exists("brightnessctl") {
        let pct = format!("{}%", (val.clamp(0.05, 1.0) * 100.0).round() as u32);
        run_quiet("brightnessctl", &["set", &pct]);
        return;
    }
    if std::env::var_os("DISPLAY").is_some()
        && command_exists("xrandr")
        && let Ok(out) = Command::new("xrandr")
            .arg("--query")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
    {
        let gamma_b = format!("{:.2}", val.clamp(0.30, 1.0));
        let s = String::from_utf8_lossy(&out.stdout);
        for line in s.lines() {
            if let Some((name, rest)) = line.split_once(" connected")
                && !rest.is_empty()
            {
                run_quiet(
                    "xrandr",
                    &["--output", name.trim(), "--brightness", &gamma_b],
                );
            }
        }
    }
}

pub fn set_brightness(val: f32, has_sysfs_backlight: bool) {
    spawn_bg("ctrl-bright", move || {
        apply_brightness_sync(val, has_sysfs_backlight);
    });
}

/// Non-scanning Wi-Fi status check (uses `nmcli dev` instead of slow `nmcli dev wifi list`).
fn read_wifi_status_fast() -> Option<(bool, String)> {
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
            .args(["-t", "-f", "TYPE,STATE,CONNECTION", "dev"])
            .output()
    {
        for line in String::from_utf8_lossy(&act.stdout).lines() {
            let mut parts = line.splitn(3, ':');
            if let (Some(ty), Some(st), Some(conn)) = (parts.next(), parts.next(), parts.next())
                && ty == "wifi"
                && st == "connected"
                && !conn.is_empty()
            {
                ssid = conn.to_string();
                break;
            }
        }
    }
    Some((on, ssid))
}

/// Fast sysfs radio check reading `/sys/class/rfkill` (zero subprocess spawns).
fn read_rfkill_radios() -> Option<(bool, bool)> {
    let entries = fs::read_dir("/sys/class/rfkill").ok()?;
    let mut any_radio = false;
    let mut all_soft_blocked = true;
    let mut bt_on = false;

    for e in entries.flatten() {
        let p = e.path();
        let Ok(ty) = fs::read_to_string(p.join("type")) else {
            continue;
        };
        let Ok(soft) = fs::read_to_string(p.join("soft")) else {
            continue;
        };
        let blocked = soft.trim() == "1";
        any_radio = true;
        if !blocked {
            all_soft_blocked = false;
        }
        if ty.trim() == "bluetooth" && !blocked {
            bt_on = true;
        }
    }
    if !any_radio {
        return None;
    }
    Some((bt_on, all_soft_blocked))
}

fn read_night_light() -> Option<bool> {
    if !command_exists("gsettings") {
        return None;
    }
    let out = Command::new("gsettings")
        .args([
            "get",
            "org.gnome.settings-daemon.plugins.color",
            "night-light-enabled",
        ])
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&out.stdout).trim() == "true")
}

fn read_power_saver() -> Option<bool> {
    if !command_exists("powerprofilesctl") {
        return None;
    }
    let out = Command::new("powerprofilesctl").arg("get").output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).trim() == "power-saver")
}

fn read_dnd() -> Option<bool> {
    if crate::platform::sysnotif::is_suppressing_gnome_banners() {
        return None;
    }
    if !command_exists("gsettings") {
        return None;
    }
    let out = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.notifications", "show-banners"])
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&out.stdout).trim() == "false")
}

fn set_wifi_enabled(on: bool) {
    spawn_bg("ctrl-wifi", move || {
        if command_exists("nmcli") {
            run_quiet("nmcli", &["radio", "wifi", if on { "on" } else { "off" }]);
        }
    });
}

fn list_wifi_networks() -> Vec<(String, bool)> {
    if !command_exists("nmcli") {
        return Vec::new();
    }
    let Ok(out) = Command::new("nmcli")
        .args(["-t", "-f", "ACTIVE,SSID", "dev", "wifi", "list"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    let mut list: Vec<(String, bool)> = Vec::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        if let Some((act, ssid)) = line.split_once(':')
            && !ssid.is_empty()
        {
            let is_active = act == "yes";
            if let Some(existing) = list.iter_mut().find(|(s, _)| s == ssid) {
                if is_active {
                    existing.1 = true;
                }
            } else {
                list.push((ssid.to_string(), is_active));
            }
        }
    }
    list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    list.truncate(24);
    list
}

fn connect_wifi(ssid: &str) {
    let target = ssid.to_string();
    spawn_bg("ctrl-wifi-conn", move || {
        if command_exists("nmcli") {
            run_quiet("nmcli", &["dev", "wifi", "connect", &target]);
        }
    });
}

fn set_bluetooth_powered(on: bool) {
    spawn_bg("ctrl-bt", move || {
        if command_exists("bluetoothctl") {
            run_quiet("bluetoothctl", &["power", if on { "on" } else { "off" }]);
        }
    });
}

fn list_bt_devices() -> Vec<(String, String, bool)> {
    if !command_exists("bluetoothctl") {
        return Vec::new();
    }
    let connected_macs: HashSet<String> = Command::new("bluetoothctl")
        .args(["devices", "Connected"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .filter_map(|l| {
                    l.strip_prefix("Device ")?
                        .split_once(' ')
                        .map(|(m, _)| m.to_string())
                })
                .collect()
        })
        .unwrap_or_default();

    let Ok(out) = Command::new("bluetoothctl")
        .arg("devices")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    let mut list: Vec<(String, String, bool)> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| {
            let rest = line.strip_prefix("Device ")?;
            let (mac, name) = rest.split_once(' ')?;
            let connected = connected_macs.contains(mac);
            Some((mac.to_string(), name.to_string(), connected))
        })
        .collect();
    list.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.1.cmp(&b.1)));
    list.truncate(24);
    list
}

fn connect_bt(mac: &str) {
    let target = mac.to_string();
    spawn_bg("ctrl-bt-conn", move || {
        if command_exists("bluetoothctl") {
            run_quiet("bluetoothctl", &["connect", &target]);
        }
    });
}

fn disconnect_bt(mac: &str) {
    let target = mac.to_string();
    spawn_bg("ctrl-bt-disc", move || {
        if command_exists("bluetoothctl") {
            run_quiet("bluetoothctl", &["disconnect", &target]);
        }
    });
}

fn set_airplane(on: bool) {
    spawn_bg("ctrl-airplane", move || {
        if command_exists("rfkill") {
            run_quiet("rfkill", &[if on { "block" } else { "unblock" }, "all"]);
        }
    });
}

fn set_night_light(on: bool) {
    spawn_bg("ctrl-night", move || {
        if command_exists("gsettings") {
            run_quiet(
                "gsettings",
                &[
                    "set",
                    "org.gnome.settings-daemon.plugins.color",
                    "night-light-enabled",
                    if on { "true" } else { "false" },
                ],
            );
        } else if command_exists("redshift") {
            if on {
                run_quiet("redshift", &["-O", "4200"]);
            } else {
                run_quiet("redshift", &["-x"]);
            }
        }
    });
}

fn set_power_saver(on: bool) {
    spawn_bg("ctrl-power", move || {
        if command_exists("powerprofilesctl") {
            run_quiet(
                "powerprofilesctl",
                &["set", if on { "power-saver" } else { "balanced" }],
            );
        }
    });
}

fn set_dnd(on: bool) {
    if crate::platform::sysnotif::is_suppressing_gnome_banners() {
        return;
    }
    spawn_bg("ctrl-dnd", move || {
        if command_exists("gsettings") {
            run_quiet(
                "gsettings",
                &[
                    "set",
                    "org.gnome.desktop.notifications",
                    "show-banners",
                    if on { "false" } else { "true" },
                ],
            );
        }
    });
}
