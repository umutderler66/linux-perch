//! Music tab: MPRIS2 playback, wavy seek bar, cover art, and LRCLIB synced lyrics (all off UI thread).

use std::collections::HashSet;
use std::time::{Duration, Instant};

use crate::config::{Rgba, ThemeColors};
use crate::events::{AppEvent, EventSender};
use crate::geometry::RectF;
use crate::i18n::{self, Lang};
use crate::panels::{LiveMusic, Panel, PanelCtx, PanelId};
use crate::platform::dbus::{self, MprisState};
use crate::platform::desktop::percent_decode;
use crate::ui::hit::{Action, HitRegion};
use crate::ui::icons::{self, Icon};
use crate::ui::painter::{FontWeight, Painter, TextAlign};

pub struct MusicPanel {
    pub state: MprisState,
    pub art_rgba: Option<(Vec<u8>, u32, u32)>,
    pub art_accent: Option<Rgba>,
    art_loaded_url: String,
    pub lyrics: Vec<(u64, String)>,
    lyrics_key: String,
    lyrics_requested: HashSet<String>,
    lyrics_loading: bool,
    wave_phase: f32,
    seek_track: RectF,
    vol_track: RectF,
    last_seek_cmd: Instant,
    last_vol_cmd: Instant,
}

impl Default for MusicPanel {
    fn default() -> Self {
        Self::new()
    }
}

impl MusicPanel {
    pub fn new() -> Self {
        let past = Instant::now() - Duration::from_secs(10);
        Self {
            state: MprisState::default(),
            art_rgba: None,
            art_accent: None,
            art_loaded_url: String::new(),
            lyrics: Vec::new(),
            lyrics_key: String::new(),
            lyrics_requested: HashSet::new(),
            lyrics_loading: false,
            wave_phase: 0.0,
            seek_track: RectF::default(),
            vol_track: RectF::default(),
            last_seek_cmd: past,
            last_vol_cmd: past,
        }
    }

    pub fn set_demo_state(&mut self, title: &str, artist: &str, album: &str) {
        self.state = MprisState {
            bus_name: Some("org.mpris.MediaPlayer2.demo".into()),
            player_name: "Spotify".into(),
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            art_url: String::new(),
            playing: true,
            length_us: 214_000_000,
            position_us: 83_000_000,
            volume: 0.74,
        };
        let (art, w, h) = generate_sunset_cover(128);
        self.art_rgba = Some((art, w, h));
        self.art_accent = Some(Rgba(244, 154, 118, 255));
        self.lyrics = parse_lrc(
            "[01:18.00] Shadows stretch across the quiet bay\n[01:22.00] And the lights come on below\n[01:27.00] One by one by one",
        );
        self.lyrics_key = format!("{} - {}", title, artist);
    }

    pub fn apply_mpris_state(
        &mut self,
        next: MprisState,
        art: Option<(String, Vec<u8>, u32, u32, Rgba)>,
        tx: &EventSender,
        synced_lyrics: bool,
    ) {
        let changed_track = next.title != self.state.title || next.artist != self.state.artist;
        self.state = next;

        if self.state.art_url.is_empty() {
            if !self.art_loaded_url.is_empty() {
                self.art_loaded_url.clear();
                self.art_rgba = None;
                self.art_accent = None;
            }
        } else if let Some((url, rgba, w, h, accent)) = art
            && url == self.state.art_url
        {
            self.art_loaded_url = url;
            self.art_rgba = Some((rgba, w, h));
            self.art_accent = Some(accent);
        } else if self.state.art_url != self.art_loaded_url {
            self.art_loaded_url = self.state.art_url.clone();
            let url = self.art_loaded_url.clone();
            let tx_art = tx.clone();
            let state_snap = self.state.clone();
            std::thread::Builder::new()
                .name("mpris-art".into())
                .spawn(move || {
                    if let Some((rgba, w, h, accent)) = load_art_from_url(&url) {
                        tx_art.send(AppEvent::MprisLoaded {
                            state: state_snap,
                            art: Some((url, rgba, w, h, accent)),
                        });
                    }
                })
                .ok();
        }

        if synced_lyrics && !self.state.title.is_empty() {
            let key = format!("{} - {}", self.state.title, self.state.artist);
            if changed_track || key != self.lyrics_key {
                self.lyrics_key = key.clone();
                if !self.lyrics_requested.contains(&key) {
                    self.lyrics_requested.insert(key.clone());
                    self.lyrics.clear();
                    self.lyrics_loading = true;
                    spawn_lyrics_fetch(
                        key,
                        self.state.title.clone(),
                        self.state.artist.clone(),
                        tx.clone(),
                    );
                }
            }
        }
    }

    pub fn spawn_poll(&self, tx: EventSender) {
        let cached_url = self.art_loaded_url.clone();
        std::thread::Builder::new()
            .name("mpris-oneshot".into())
            .spawn(move || {
                let mut conn = None;
                let state = dbus::read_mpris_state_with_conn(&mut conn);
                let art = if !state.art_url.is_empty() && state.art_url != cached_url {
                    load_art_from_url(&state.art_url)
                        .map(|(rgba, w, h, accent)| (state.art_url.clone(), rgba, w, h, accent))
                } else {
                    None
                };
                tx.send(AppEvent::MprisLoaded { state, art });
            })
            .ok();
    }

    pub fn advance_playback(&mut self, dt_secs: f32) {
        if self.state.playing && self.state.length_us > 0 {
            let delta_us = (f64::from(dt_secs) * 1_000_000.0).round() as i64;
            self.state.position_us =
                (self.state.position_us + delta_us).clamp(0, self.state.length_us);
        }
    }

    fn current_lyric_pair(&self) -> Option<(&str, &str)> {
        if self.lyrics.is_empty() {
            return None;
        }
        let pos_ms = (self.state.position_us.max(0) / 1000) as u64;
        let idx = self
            .lyrics
            .partition_point(|(t, _)| *t <= pos_ms)
            .saturating_sub(1);
        let cur = self.lyrics.get(idx).map(|(_, s)| s.as_str()).unwrap_or("");
        let next = self
            .lyrics
            .get(idx + 1)
            .map(|(_, s)| s.as_str())
            .unwrap_or("");
        Some((cur, next))
    }
}

impl Panel for MusicPanel {
    fn id(&self) -> PanelId {
        PanelId::Music
    }

    fn on_open(&mut self, ctx: &mut PanelCtx) {
        self.spawn_poll(ctx.tx.clone());
    }

    fn draw(
        &mut self,
        p: &mut Painter,
        area: RectF,
        theme: &ThemeColors,
        lang: Lang,
        hits: &mut Vec<HitRegion>,
    ) {
        if self.state.playing {
            self.wave_phase = (self.wave_phase + 0.16) % std::f32::consts::TAU;
        }

        if self.state.title.is_empty() {
            let art_r = RectF::new(area.cx() - 26.0, area.y + 34.0, 52.0, 52.0);
            p.fill_rounded_rect(art_r, 14.0, theme.card_bg);
            icons::draw_icon(p, Icon::Music, art_r.inset(12.0), theme.subtext);
            p.draw_text(
                RectF::new(area.x + 16.0, area.y + 100.0, area.w - 32.0, 24.0),
                i18n::t(lang, "music.nothing"),
                15.0,
                FontWeight::SemiBold,
                theme.text,
                TextAlign::Center,
            );
            p.draw_text(
                RectF::new(area.x + 16.0, area.y + 128.0, area.w - 32.0, 22.0),
                i18n::t(lang, "music.hint"),
                11.5,
                FontWeight::Regular,
                theme.subtext,
                TextAlign::Center,
            );
            return;
        }

        let accent = self.art_accent.unwrap_or(theme.accent);

        // Cover art
        let art = RectF::new(area.x + 4.0, area.y + 6.0, 82.0, 82.0);
        if let Some((rgba, w, h)) = &self.art_rgba {
            p.draw_image_rounded(art, 14.0, rgba, *w, *h);
        } else {
            p.fill_rounded_rect(art, 14.0, theme.card_bg);
            icons::draw_icon(p, Icon::Music, art.inset(20.0), accent);
        }
        // Small player badge at bottom-right of cover art
        let badge = RectF::new(art.right() - 22.0, art.bottom() - 22.0, 24.0, 24.0);
        p.fill_rounded_rect(badge, 7.0, theme.tint.with_alpha(245));
        p.fill_rounded_rect(badge.inset(2.0), 5.5, accent);
        icons::draw_icon(p, Icon::Music, badge.inset(5.0), Rgba(18, 18, 22, 255));

        // Title & artist
        let text_x = art.right() + 14.0;
        let ctrl_w = 136.0;
        let text_w = (area.right() - ctrl_w - text_x - 8.0).max(80.0);
        p.draw_text(
            RectF::new(text_x, art.y + 12.0, text_w, 24.0),
            &self.state.title,
            16.0,
            FontWeight::Bold,
            theme.text,
            TextAlign::Left,
        );
        p.draw_text(
            RectF::new(text_x, art.y + 38.0, text_w, 20.0),
            if self.state.artist.is_empty() {
                &self.state.player_name
            } else {
                &self.state.artist
            },
            13.0,
            FontWeight::Medium,
            accent,
            TextAlign::Left,
        );

        // Transport controls (Prev / PlayPause / Next)
        let ctrl_x = area.right() - ctrl_w;
        let prev_r = RectF::new(ctrl_x, art.y + 8.0, 36.0, 36.0);
        let play_r = RectF::new(ctrl_x + 44.0, art.y + 4.0, 44.0, 44.0);
        let next_r = RectF::new(ctrl_x + 94.0, art.y + 8.0, 36.0, 36.0);
        p.fill_rounded_rect(play_r, 22.0, theme.card_bg);
        icons::draw_icon(p, Icon::Prev, prev_r.inset(7.0), theme.text);
        icons::draw_icon(
            p,
            if self.state.playing {
                Icon::Pause
            } else {
                Icon::Play
            },
            play_r.inset(10.0),
            theme.text,
        );
        icons::draw_icon(p, Icon::Next, next_r.inset(7.0), theme.text);
        hits.push(HitRegion::new(prev_r, Action::MusicPrev));
        hits.push(HitRegion::new(play_r, Action::MusicPlayPause));
        hits.push(HitRegion::new(next_r, Action::MusicNext));

        // Volume row below transport controls
        let vol_icon = RectF::new(ctrl_x + 4.0, art.y + 56.0, 18.0, 18.0);
        icons::draw_icon(p, Icon::Volume, vol_icon, theme.subtext);
        self.vol_track = RectF::new(vol_icon.right() + 6.0, art.y + 57.0, 102.0, 16.0);
        p.draw_slider(
            self.vol_track,
            self.state.volume as f32,
            accent,
            theme.card_hover,
        );
        hits.push(HitRegion::new(
            self.vol_track,
            Action::MusicVolume(self.state.volume as f32),
        ));

        // Wavy seek bar
        let len_us = self.state.length_us.max(1);
        let pos_us = self.state.position_us.clamp(0, len_us);
        let prog = pos_us as f32 / len_us as f32;
        self.seek_track = RectF::new(area.x + 6.0, art.bottom() + 18.0, area.w - 12.0, 18.0);
        p.draw_wavy_seek(
            self.seek_track,
            prog,
            self.wave_phase,
            self.state.playing,
            accent,
            theme.card_hover,
        );
        hits.push(HitRegion::new(self.seek_track, Action::MusicSeek(prog)));

        // Time stamps
        let pos_sec = pos_us / 1_000_000;
        let rem_sec = (len_us - pos_us) / 1_000_000;
        p.draw_text(
            RectF::new(
                self.seek_track.x,
                self.seek_track.bottom() + 2.0,
                70.0,
                16.0,
            ),
            &format!("{}:{:02}", pos_sec / 60, pos_sec % 60),
            11.0,
            FontWeight::Medium,
            theme.subtext,
            TextAlign::Left,
        );
        p.draw_text(
            RectF::new(
                self.seek_track.right() - 70.0,
                self.seek_track.bottom() + 2.0,
                70.0,
                16.0,
            ),
            &format!("-{}:{:02}", rem_sec / 60, rem_sec % 60),
            11.0,
            FontWeight::Medium,
            theme.subtext,
            TextAlign::Right,
        );

        // Lyrics area
        let lyrics_y = self.seek_track.bottom() + 22.0;
        if let Some((cur, next)) = self.current_lyric_pair() {
            p.draw_text(
                RectF::new(area.x + 12.0, lyrics_y, area.w - 24.0, 22.0),
                cur,
                13.5,
                FontWeight::Bold,
                theme.text,
                TextAlign::Center,
            );
            if !next.is_empty() {
                p.draw_text(
                    RectF::new(area.x + 12.0, lyrics_y + 22.0, area.w - 24.0, 18.0),
                    next,
                    11.5,
                    FontWeight::Regular,
                    theme.subtext,
                    TextAlign::Center,
                );
            }
        } else if self.lyrics_loading {
            p.draw_text(
                RectF::new(area.x + 12.0, lyrics_y + 8.0, area.w - 24.0, 20.0),
                i18n::t(lang, "music.lyrics_wait"),
                11.5,
                FontWeight::Regular,
                theme.subtext,
                TextAlign::Center,
            );
        } else {
            let toggle_r = RectF::new(area.cx() - 160.0, lyrics_y + 6.0, 320.0, 22.0);
            p.draw_text(
                toggle_r,
                i18n::t(lang, "music.lyrics_off"),
                11.0,
                FontWeight::Regular,
                theme.subtext,
                TextAlign::Center,
            );
            hits.push(HitRegion::new(toggle_r, Action::MusicToggleLyrics));
        }
    }

    fn on_action(&mut self, action: &Action, ctx: &mut PanelCtx) -> bool {
        let Some(bus) = self.state.bus_name.clone() else {
            if matches!(action, Action::MusicToggleLyrics) {
                ctx.cfg.music.synced_lyrics = !ctx.cfg.music.synced_lyrics;
                let _ = crate::config::save_config(ctx.cfg);
                return true;
            }
            return false;
        };
        match action {
            Action::MusicPrev => {
                dbus::spawn_mpris_call(bus, "Previous");
                self.spawn_poll(ctx.tx.clone());
                true
            }
            Action::MusicPlayPause => {
                dbus::spawn_mpris_call(bus, "PlayPause");
                self.state.playing = !self.state.playing;
                true
            }
            Action::MusicNext => {
                dbus::spawn_mpris_call(bus, "Next");
                self.spawn_poll(ctx.tx.clone());
                true
            }
            Action::MusicSeek(t) => {
                let target_us =
                    ((self.state.length_us.max(0) as f64) * f64::from(*t)).round() as i64;
                self.state.position_us = target_us;
                if self.last_seek_cmd.elapsed() >= Duration::from_millis(60) {
                    self.last_seek_cmd = Instant::now();
                    dbus::spawn_mpris_set_position(bus, target_us);
                }
                true
            }
            Action::MusicVolume(v) => {
                self.state.volume = f64::from(*v);
                if self.last_vol_cmd.elapsed() >= Duration::from_millis(60) {
                    self.last_vol_cmd = Instant::now();
                    dbus::spawn_mpris_set_volume(bus, f64::from(*v));
                }
                true
            }
            Action::MusicToggleLyrics => {
                ctx.cfg.music.synced_lyrics = !ctx.cfg.music.synced_lyrics;
                let _ = crate::config::save_config(ctx.cfg);
                if ctx.cfg.music.synced_lyrics {
                    self.lyrics_requested.clear();
                    self.spawn_poll(ctx.tx.clone());
                }
                true
            }
            _ => false,
        }
    }

    fn on_event(&mut self, event: &AppEvent, ctx: &mut PanelCtx) -> bool {
        match event {
            AppEvent::MprisUpdated => {
                self.spawn_poll(ctx.tx.clone());
                false
            }
            AppEvent::MprisLoaded { state, art } => {
                self.apply_mpris_state(
                    state.clone(),
                    art.clone(),
                    ctx.tx,
                    ctx.cfg.music.synced_lyrics,
                );
                true
            }
            AppEvent::LyricsFetched { track_key, lines } => {
                if *track_key == self.lyrics_key {
                    self.lyrics = lines.clone();
                    self.lyrics_loading = false;
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    fn tick_ms(&self) -> Option<u32> {
        if self.state.playing { Some(45) } else { None }
    }

    fn live_music(&self, theme: &ThemeColors) -> Option<LiveMusic> {
        if self.state.title.is_empty() {
            return None;
        }
        Some(LiveMusic {
            title: self.state.title.clone(),
            artist: self.state.artist.clone(),
            playing: self.state.playing,
            color: self.art_accent.unwrap_or(theme.accent),
            art_rgba: self.art_rgba.clone(),
        })
    }
}

impl MusicPanel {
    pub fn seek_fraction_at(&self, x: f32) -> Option<f32> {
        if self.seek_track.w > 1.0
            && (self.seek_track.y - 6.0..=self.seek_track.bottom() + 6.0)
                .contains(&self.seek_track.cy())
        {
            return Some(((x - self.seek_track.x) / self.seek_track.w).clamp(0.0, 1.0));
        }
        None
    }

    pub fn volume_fraction_at(&self, x: f32) -> Option<f32> {
        if self.vol_track.w > 1.0 {
            return Some(((x - self.vol_track.x) / self.vol_track.w).clamp(0.0, 1.0));
        }
        None
    }
}

/// Parses standard LRC `[mm:ss.xx] line` synced lyrics into sorted `(ms, text)` tuples.
pub fn parse_lrc(raw: &str) -> Vec<(u64, String)> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix('[') else {
            continue;
        };
        let Some((ts, text)) = rest.split_once(']') else {
            continue;
        };
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        if let Some((min_s, sec_s)) = ts.split_once(':')
            && let (Ok(min), Ok(sec)) = (min_s.trim().parse::<u64>(), sec_s.trim().parse::<f64>())
        {
            let ms = min * 60_000 + (sec * 1000.0).round() as u64;
            out.push((ms, text.to_string()));
        }
    }
    out.sort_by_key(|(ms, _)| *ms);
    out
}

fn http_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(4)))
        .build()
        .into()
}

fn spawn_lyrics_fetch(key: String, title: String, artist: String, tx: EventSender) {
    std::thread::Builder::new()
        .name("lrclib".into())
        .spawn(move || {
            let url = format!(
                "https://lrclib.net/api/get?track_name={}&artist_name={}",
                url_encode(&title),
                url_encode(&artist)
            );
            let mut lines = Vec::new();
            let agent = http_agent();
            if let Ok(mut resp) = agent.get(&url).call()
                && let Ok(body) = resp.body_mut().read_to_string()
                && let Ok(json) = serde_json::from_str::<serde_json::Value>(&body)
                && let Some(synced) = json.get("syncedLyrics").and_then(|v| v.as_str())
            {
                lines = parse_lrc(synced);
            }
            tx.send(AppEvent::LyricsFetched {
                track_key: key,
                lines,
            });
        })
        .ok();
}

fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn load_art_from_url(url: &str) -> Option<(Vec<u8>, u32, u32, Rgba)> {
    let bytes = if let Some(path) = url.strip_prefix("file://") {
        std::fs::read(percent_decode(path)).ok()?
    } else if url.starts_with("http://") || url.starts_with("https://") {
        let agent = http_agent();
        let mut resp = agent.get(url).call().ok()?;
        resp.body_mut().read_to_vec().ok()?
    } else {
        return None;
    };
    let img = image::load_from_memory(&bytes).ok()?;
    let small = img.resize_exact(128, 128, image::imageops::FilterType::Triangle);
    let rgba = small.to_rgba8();
    let accent = average_accent(rgba.as_raw());
    Some((rgba.into_raw(), 128, 128, accent))
}

fn average_accent(rgba: &[u8]) -> Rgba {
    let mut r_sum = 0u64;
    let mut g_sum = 0u64;
    let mut b_sum = 0u64;
    let mut cnt = 0u64;
    for px in rgba.as_chunks::<4>().0.iter().step_by(4) {
        if px[3] > 200 {
            r_sum += u64::from(px[0]);
            g_sum += u64::from(px[1]);
            b_sum += u64::from(px[2]);
            cnt += 1;
        }
    }
    if cnt == 0 {
        return Rgba(43, 228, 234, 255);
    }
    Rgba(
        (r_sum / cnt).clamp(90, 255) as u8,
        (g_sum / cnt).clamp(90, 255) as u8,
        (b_sum / cnt).clamp(90, 255) as u8,
        255,
    )
}

/// Generates a smooth procedural sunset album cover for headless screenshots and offline preview.
pub fn generate_sunset_cover(size: u32) -> (Vec<u8>, u32, u32) {
    let mut out = vec![0u8; (size * size * 4) as usize];
    let s = size as f32;
    for y in 0..size {
        let fy = y as f32 / s;
        for x in 0..size {
            let fx = x as f32 / s;
            let dx = fx - 0.42;
            let dy = fy - 0.36;
            let sun = (dx * dx + dy * dy).sqrt();
            let mut r = 68.0 + (1.0 - fy) * 165.0 + (0.6 - fx) * 45.0;
            let mut g = 45.0 + fy * 70.0 + (1.0 - fy) * 82.0;
            let mut b = 96.0 + (1.0 - fy) * 48.0;
            if sun < 0.17 {
                let k = ((0.17 - sun) / 0.17).clamp(0.0, 1.0);
                r = r * (1.0 - k) + 255.0 * k;
                g = g * (1.0 - k) + 236.0 * k;
                b = b * (1.0 - k) + 175.0 * k;
            }
            // Layered dusk hills
            let h1 = 0.64 + 0.06 * (fx * 5.2).sin();
            let h2 = 0.78 + 0.05 * (fx * 4.1 + 1.2).cos();
            if fy > h2 {
                r = 32.0;
                g = 24.0;
                b = 54.0;
            } else if fy > h1 {
                r = 66.0;
                g = 40.0;
                b = 76.0;
            }
            let idx = ((y * size + x) * 4) as usize;
            out[idx] = r.clamp(0.0, 255.0) as u8;
            out[idx + 1] = g.clamp(0.0, 255.0) as u8;
            out[idx + 2] = b.clamp(0.0, 255.0) as u8;
            out[idx + 3] = 255;
        }
    }
    (out, size, size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_lrc_handles_sorted_timestamps() {
        let lrc = "[00:45.50] Second\n[00:12.25] First\n[ar:Artist]\n";
        let parsed = parse_lrc(lrc);
        assert_eq!(
            parsed,
            vec![
                (12_250, "First".to_string()),
                (45_500, "Second".to_string())
            ]
        );
    }
}
