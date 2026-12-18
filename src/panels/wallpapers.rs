//! Wallpapers tab: curated sections, dominant theme color extraction, and native Linux wallpaper setter.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

use crate::config::{self, Backdrop, Rgba, ThemeColors};
use crate::events::{AppEvent, EventSender};
use crate::geometry::RectF;
use crate::i18n::{self, Lang};
use crate::panels::{Panel, PanelCtx, PanelId};
use crate::platform::desktop::command_exists;
use crate::ui::hit::{Action, HitRegion};
use crate::ui::icons::{self, Icon};
use crate::ui::painter::{FontWeight, Painter, TextAlign};

type ThumbCache = Arc<Mutex<HashMap<PathBuf, (Vec<u8>, u32, u32)>>>;

#[derive(Clone)]
pub struct WallpaperEntry {
    pub title: String,
    pub path: PathBuf,
    pub thumb_rgba: Vec<u8>,
    pub thumb_w: u32,
    pub thumb_h: u32,
    pub palette: Option<(Rgba, Rgba)>,
}

pub struct WallpapersPanel {
    pub section: String,
    pub entries: Vec<WallpaperEntry>,
    loading: bool,
    applied_path: Option<PathBuf>,
    thumb_cache: ThumbCache,
    online_by_section: HashMap<String, Vec<WallpaperEntry>>,
}

impl Default for WallpapersPanel {
    fn default() -> Self {
        Self::new()
    }
}

impl WallpapersPanel {
    pub fn new() -> Self {
        let mut s = Self {
            section: "calm".to_string(),
            entries: Vec::new(),
            loading: false,
            applied_path: None,
            thumb_cache: Arc::new(Mutex::new(HashMap::new())),
            online_by_section: HashMap::new(),
        };
        s.load_local_or_procedural();
        s
    }

    fn load_local_or_procedural(&mut self) {
        let dir = config::data_dir().join("wallpapers");
        let palettes = palettes_for_section(&self.section);
        let mut list = Vec::with_capacity(6);
        if let Some(online) = self.online_by_section.get(&self.section) {
            list.extend(online.iter().cloned());
        }
        for (i, (title, c1, c2)) in palettes.into_iter().enumerate() {
            let path = dir.join(format!("{}-{}.png", self.section, i + 1));
            let (rgba, w, h) = make_gradient_thumb(160, 100, c1, c2);
            list.push(WallpaperEntry {
                title: title.to_string(),
                path,
                thumb_rgba: rgba,
                thumb_w: w,
                thumb_h: h,
                palette: Some((c1, c2)),
            });
        }
        list.truncate(6);
        self.entries = list;
    }

    fn fetch_online(&mut self, tx: EventSender) {
        if self.loading {
            return;
        }
        self.loading = true;
        let section = self.section.clone();
        let dir = config::data_dir().join("wallpapers");
        let thumbs = Arc::clone(&self.thumb_cache);
        std::thread::Builder::new()
            .name("wallpapers".into())
            .spawn(move || {
                let _ = std::fs::create_dir_all(&dir);
                let agent: ureq::Agent = ureq::Agent::config_builder()
                    .timeout_global(Some(std::time::Duration::from_secs(6)))
                    .build()
                    .into();
                let mut paths = Vec::new();
                for i in 1..=3 {
                    let seed = format!("linuxperch-{section}-{i}");
                    let url = format!("https://picsum.photos/seed/{seed}/1920/1080");
                    let dest = dir.join(format!("{seed}.jpg"));
                    if !dest.exists()
                        && let Ok(mut resp) = agent.get(&url).call()
                        && let Ok(bytes) = resp.body_mut().read_to_vec()
                    {
                        let _ = std::fs::write(&dest, &bytes);
                    }
                    if dest.exists() {
                        // Decode & resize thumbnail OFF the UI thread!
                        let need_thumb = thumbs.lock().ok().is_none_or(|g| !g.contains_key(&dest));
                        if need_thumb && let Ok(img) = image::open(&dest) {
                            let thumb =
                                img.resize_exact(160, 100, image::imageops::FilterType::Triangle);
                            if let Ok(mut guard) = thumbs.lock() {
                                guard.insert(dest.clone(), (thumb.to_rgba8().into_raw(), 160, 100));
                            }
                        }
                        if thumbs.lock().ok().is_some_and(|g| g.contains_key(&dest)) {
                            paths.push((format!("{section} #{i}"), dest));
                        }
                    }
                }
                tx.send(AppEvent::WallpapersFetched { section, paths });
            })
            .ok();
    }
}

impl Panel for WallpapersPanel {
    fn id(&self) -> PanelId {
        PanelId::Wallpapers
    }

    fn draw(
        &mut self,
        p: &mut Painter,
        area: RectF,
        theme: &ThemeColors,
        lang: Lang,
        hits: &mut Vec<HitRegion>,
    ) {
        // Section pills
        let sections = [
            ("calm", i18n::t(lang, "wall.calm")),
            ("nature", i18n::t(lang, "wall.nature")),
            ("space", i18n::t(lang, "wall.space")),
            ("minimal", i18n::t(lang, "wall.minimal")),
            ("daily", i18n::t(lang, "wall.daily")),
        ];
        let mut sx = area.x;
        let pill_w = ((area.w - 34.0 - 4.0 * 6.0) / 5.0).clamp(58.0, 72.0);
        for (id, label) in sections {
            let r = RectF::new(sx, area.y, pill_w, 24.0);
            let active = self.section == id;
            p.fill_rounded_rect(r, 8.0, if active { theme.accent } else { theme.card_bg });
            p.draw_text(
                r,
                label,
                11.0,
                FontWeight::SemiBold,
                if active {
                    Rgba(16, 18, 24, 255)
                } else {
                    theme.text
                },
                TextAlign::Center,
            );
            hits.push(HitRegion::new(r, Action::WallpaperSection(id.to_string())));
            sx += pill_w + 6.0;
        }

        let ref_r = RectF::new(area.right() - 26.0, area.y, 26.0, 24.0);
        p.fill_rounded_rect(
            ref_r,
            8.0,
            if self.loading {
                theme.accent.scale_alpha(0.28)
            } else {
                theme.card_bg
            },
        );
        icons::draw_icon(
            p,
            Icon::Refresh,
            ref_r.inset(5.0),
            if self.loading {
                theme.accent
            } else {
                theme.text
            },
        );
        hits.push(HitRegion::new(ref_r, Action::WallpaperRefresh));

        let cols = 3usize;
        let gap = 10.0;
        let card_w = (area.w - gap * (cols as f32 - 1.0)) / cols as f32;
        let top_y = area.y + 34.0;
        let card_h = ((area.bottom() - top_y - gap) * 0.5).clamp(58.0, 82.0);

        for (i, w) in self.entries.iter().take(6).enumerate() {
            let col = i % cols;
            let row = i / cols;
            let card = RectF::new(
                area.x + col as f32 * (card_w + gap),
                top_y + row as f32 * (card_h + gap),
                card_w,
                card_h,
            );
            if card.bottom() > area.bottom() + 2.0 {
                continue;
            }
            p.draw_image_rounded(card, 11.0, &w.thumb_rgba, w.thumb_w, w.thumb_h);
            let is_applied = self.applied_path.as_ref() == Some(&w.path);
            p.stroke_rounded_rect(
                card,
                11.0,
                if is_applied { 2.0 } else { 1.0 },
                if is_applied {
                    theme.accent
                } else {
                    theme.border
                },
            );
            let bar = RectF::new(card.x + 6.0, card.bottom() - 21.0, card.w - 12.0, 16.0);
            p.fill_rounded_rect(bar, 6.0, Rgba(12, 12, 18, 175));
            p.draw_text(
                bar,
                &w.title,
                10.0,
                FontWeight::SemiBold,
                Rgba::WHITE,
                TextAlign::Center,
            );
            hits.push(HitRegion::new(card, Action::WallpaperApply(w.path.clone())));
        }
    }

    fn on_action(&mut self, action: &Action, ctx: &mut PanelCtx) -> bool {
        match action {
            Action::WallpaperSection(sec) => {
                self.section = sec.clone();
                self.load_local_or_procedural();
                true
            }
            Action::WallpaperRefresh => {
                self.fetch_online(ctx.tx.clone());
                true
            }
            Action::WallpaperApply(path) => {
                if let Some(entry) = self.entries.iter().find(|e| &e.path == path) {
                    let colors = extract_theme_from_rgba(&entry.thumb_rgba);
                    config::set_wallpaper_theme(colors);
                    self.applied_path = Some(path.clone());
                    let dest = path.clone();
                    let palette = entry.palette;
                    std::thread::Builder::new()
                        .name("wall-apply".into())
                        .spawn(move || {
                            if let Some((c1, c2)) = palette
                                && !dest.exists()
                            {
                                let (rgba, w, h) = make_gradient_thumb(1920, 1080, c1, c2);
                                let _ = save_rgba_png(&dest, &rgba, w, h);
                            }
                            apply_linux_wallpaper(&dest);
                        })
                        .ok();
                }
                true
            }
            _ => false,
        }
    }

    fn on_event(&mut self, event: &AppEvent, _ctx: &mut PanelCtx) -> bool {
        if let AppEvent::WallpapersFetched { section, paths } = event {
            self.loading = false;
            let mut fetched = Vec::new();
            if let Ok(guard) = self.thumb_cache.lock() {
                for (title, path) in paths {
                    if let Some((rgba, w, h)) = guard.get(path) {
                        fetched.push(WallpaperEntry {
                            title: title.clone(),
                            path: path.clone(),
                            thumb_rgba: rgba.clone(),
                            thumb_w: *w,
                            thumb_h: *h,
                            palette: None,
                        });
                    }
                }
            }
            if !fetched.is_empty() {
                self.online_by_section.insert(section.clone(), fetched);
            }
            if *section == self.section {
                self.load_local_or_procedural();
                return true;
            }
            return true;
        }
        false
    }
}

fn palettes_for_section(sec: &str) -> [(&'static str, Rgba, Rgba); 6] {
    match sec {
        "nature" => [
            (
                "Alpine Moss",
                Rgba(16, 48, 34, 255),
                Rgba(88, 178, 122, 255),
            ),
            (
                "Misty Fjord",
                Rgba(22, 52, 66, 255),
                Rgba(92, 168, 174, 255),
            ),
            (
                "Amber Autumn",
                Rgba(62, 30, 18, 255),
                Rgba(218, 134, 64, 255),
            ),
            (
                "Cedar Canopy",
                Rgba(18, 42, 24, 255),
                Rgba(108, 164, 92, 255),
            ),
            (
                "Glacier Dawn",
                Rgba(28, 44, 68, 255),
                Rgba(148, 198, 224, 255),
            ),
            (
                "Meadow Dusk",
                Rgba(34, 48, 36, 255),
                Rgba(166, 172, 98, 255),
            ),
        ],
        "space" => [
            (
                "Orion Nebula",
                Rgba(14, 14, 38, 255),
                Rgba(134, 64, 214, 255),
            ),
            (
                "Event Horizon",
                Rgba(8, 10, 22, 255),
                Rgba(38, 122, 214, 255),
            ),
            ("Supernova", Rgba(36, 12, 34, 255), Rgba(236, 92, 118, 255)),
            (
                "Cyan Pulsar",
                Rgba(10, 24, 42, 255),
                Rgba(38, 218, 228, 255),
            ),
            (
                "Crimson Titan",
                Rgba(28, 14, 22, 255),
                Rgba(198, 86, 62, 255),
            ),
            ("Andromeda", Rgba(16, 18, 46, 255), Rgba(114, 142, 242, 255)),
        ],
        "minimal" => [
            ("Obsidian Ash", Rgba(18, 18, 22, 255), Rgba(46, 48, 58, 255)),
            ("Slate Silk", Rgba(28, 34, 44, 255), Rgba(74, 88, 112, 255)),
            (
                "Warm Charcoal",
                Rgba(30, 26, 26, 255),
                Rgba(82, 72, 68, 255),
            ),
            ("Midnight Ink", Rgba(12, 16, 28, 255), Rgba(36, 54, 88, 255)),
            ("Sandstone", Rgba(44, 38, 34, 255), Rgba(112, 98, 86, 255)),
            ("Graphite", Rgba(24, 26, 30, 255), Rgba(64, 70, 82, 255)),
        ],
        "daily" => [
            (
                "Sunrise Gold",
                Rgba(64, 32, 46, 255),
                Rgba(246, 174, 96, 255),
            ),
            (
                "Bosphorus Blue",
                Rgba(18, 36, 66, 255),
                Rgba(56, 184, 214, 255),
            ),
            (
                "Sakura Breeze",
                Rgba(58, 28, 52, 255),
                Rgba(242, 152, 188, 255),
            ),
            (
                "Emerald Tide",
                Rgba(16, 46, 44, 255),
                Rgba(48, 204, 168, 255),
            ),
            (
                "Twilight Plum",
                Rgba(38, 22, 54, 255),
                Rgba(184, 108, 222, 255),
            ),
            (
                "Cobalt Wave",
                Rgba(20, 28, 62, 255),
                Rgba(92, 146, 246, 255),
            ),
        ],
        _ => [
            (
                "Dusk Ridge",
                Rgba(58, 36, 84, 255),
                Rgba(210, 120, 134, 255),
            ),
            (
                "Nordic Mist",
                Rgba(24, 48, 68, 255),
                Rgba(74, 158, 178, 255),
            ),
            (
                "Deep Nebula",
                Rgba(18, 20, 44, 255),
                Rgba(114, 72, 208, 255),
            ),
            (
                "Pine Valley",
                Rgba(18, 44, 34, 255),
                Rgba(78, 176, 128, 255),
            ),
            (
                "Solar Ember",
                Rgba(46, 22, 28, 255),
                Rgba(234, 126, 86, 255),
            ),
            (
                "Slate Horizon",
                Rgba(30, 36, 48, 255),
                Rgba(96, 126, 168, 255),
            ),
        ],
    }
}

pub fn extract_theme_from_rgba(rgba: &[u8]) -> ThemeColors {
    let mut r_sum = 0u64;
    let mut g_sum = 0u64;
    let mut b_sum = 0u64;
    let mut cnt = 0u64;
    for px in rgba.as_chunks::<4>().0.iter().step_by(4) {
        r_sum += u64::from(px[0]);
        g_sum += u64::from(px[1]);
        b_sum += u64::from(px[2]);
        cnt += 1;
    }
    let cnt = cnt.max(1);
    let r = (r_sum / cnt) as u8;
    let g = (g_sum / cnt) as u8;
    let b = (b_sum / cnt) as u8;
    let tint = Rgba((r / 3).max(16), (g / 3).max(16), (b / 3).max(20), 220);
    let accent = Rgba(r.max(90), g.max(90), b.max(110), 255);
    ThemeColors {
        backdrop: Backdrop::Glass,
        tint,
        card_bg: Rgba(255, 255, 255, 20),
        card_hover: Rgba(255, 255, 255, 34),
        border: Rgba(255, 255, 255, 38),
        text: Rgba::WHITE,
        subtext: Rgba(225, 225, 238, 175),
        accent,
        danger: Rgba(248, 113, 113, 255),
        success: Rgba(74, 222, 128, 255),
        warning: Rgba(251, 191, 36, 255),
    }
}

fn apply_linux_wallpaper(path: &Path) {
    let p = path.display().to_string();
    if command_exists("swww") {
        let _ = Command::new("swww")
            .args(["img", &p])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    } else if command_exists("plasma-apply-wallpaperimage") {
        let _ = Command::new("plasma-apply-wallpaperimage")
            .arg(&p)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    } else if command_exists("gsettings") {
        let uri = format!("file://{p}");
        let _ = Command::new("gsettings")
            .args(["set", "org.gnome.desktop.background", "picture-uri", &uri])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        let _ = Command::new("gsettings")
            .args([
                "set",
                "org.gnome.desktop.background",
                "picture-uri-dark",
                &uri,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    } else if command_exists("feh") {
        let _ = Command::new("feh")
            .args(["--bg-fill", &p])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }
}

fn make_gradient_thumb(w: u32, h: u32, c1: Rgba, c2: Rgba) -> (Vec<u8>, u32, u32) {
    let mut out = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        let fy = y as f32 / h as f32;
        for x in 0..w {
            let fx = x as f32 / w as f32;
            let t = (fx * 0.45 + fy * 0.55).clamp(0.0, 1.0);
            let mix = c1.lerp(c2, t);
            let idx = ((y * w + x) * 4) as usize;
            out[idx] = mix.0;
            out[idx + 1] = mix.1;
            out[idx + 2] = mix.2;
            out[idx + 3] = 255;
        }
    }
    (out, w, h)
}

fn save_rgba_png(path: &Path, rgba: &[u8], w: u32, h: u32) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let img = image::RgbaImage::from_raw(w, h, rgba.to_vec()).ok_or("bad raw image")?;
    img.save(path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_theme_produces_dark_readable_tint() {
        let (rgba, _, _) =
            make_gradient_thumb(32, 32, Rgba(220, 120, 80, 255), Rgba(180, 90, 210, 255));
        let theme = extract_theme_from_rgba(&rgba);
        assert!(theme.tint.is_dark());
        assert_eq!(theme.text, Rgba::WHITE);
    }
}
