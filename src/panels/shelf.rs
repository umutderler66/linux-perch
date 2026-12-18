//! File Shelf tab: remembers dropped or picked paths with Copy/Move mode and quick actions.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

use crate::config::{self, Rgba, ThemeColors};
use crate::events::AppEvent;
use crate::geometry::RectF;
use crate::i18n::{self, Lang};
use crate::panels::clipboard::copy_to_system_clipboard;
use crate::panels::{Panel, PanelCtx, PanelId};
use crate::platform::desktop::{self, command_exists};
use crate::storage;
use crate::ui::hit::{Action, HitRegion};
use crate::ui::icons::{self, Icon};
use crate::ui::painter::{FontWeight, Painter, TextAlign};
use crate::ui::scroll::ScrollState;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct ShelfData {
    move_mode: bool,
    paths: Vec<PathBuf>,
}

#[derive(Clone, Debug)]
struct CachedMeta {
    size_str: String,
    is_dir: bool,
}

pub struct ShelfPanel {
    pub move_mode: bool,
    pub paths: Vec<PathBuf>,
    pub scroll: ScrollState,
    meta_cache: HashMap<PathBuf, CachedMeta>,
}

impl Default for ShelfPanel {
    fn default() -> Self {
        Self::new()
    }
}

impl ShelfPanel {
    pub fn new() -> Self {
        let data: ShelfData = storage::read_json(&config::data_dir().join("shelf.json"));
        let mut s = Self {
            move_mode: data.move_mode,
            paths: data.paths,
            scroll: ScrollState::default(),
            meta_cache: HashMap::new(),
        };
        s.refresh_meta_cache();
        s
    }

    pub fn set_demo_data(&mut self) {
        self.paths = vec![
            PathBuf::from("/home/user/Documents/architecture-notes.md"),
            PathBuf::from("/home/user/Pictures/dusk-gradient.png"),
            PathBuf::from("/home/user/Downloads/linux-perch-v1.0.0.tar.gz"),
            PathBuf::from("/home/user/Videos/demo-capture.mp4"),
        ];
        self.meta_cache.clear();
        for p in &self.paths {
            self.meta_cache.insert(
                p.clone(),
                CachedMeta {
                    size_str: "Staged".into(),
                    is_dir: false,
                },
            );
        }
    }

    fn refresh_meta_cache(&mut self) {
        for p in &self.paths {
            if !self.meta_cache.contains_key(p) {
                let meta = match std::fs::metadata(p) {
                    Ok(m) => CachedMeta {
                        size_str: if m.is_dir() {
                            "Folder".into()
                        } else {
                            format_bytes(m.len())
                        },
                        is_dir: m.is_dir(),
                    },
                    Err(_) => CachedMeta {
                        size_str: "Staged".into(),
                        is_dir: false,
                    },
                };
                self.meta_cache.insert(p.clone(), meta);
            }
        }
        self.meta_cache.retain(|k, _| self.paths.contains(k));
    }

    pub fn add_paths(&mut self, dropped: Vec<PathBuf>) {
        for p in dropped {
            if !self.paths.contains(&p) {
                self.paths.insert(0, p);
            }
        }
        self.paths.truncate(24);
        self.scroll.reset();
        self.refresh_meta_cache();
        self.save();
    }

    fn save(&self) {
        let _ = storage::write_json_atomic(
            &config::data_dir().join("shelf.json"),
            &ShelfData {
                move_mode: self.move_mode,
                paths: self.paths.clone(),
            },
        );
    }
}

impl Panel for ShelfPanel {
    fn id(&self) -> PanelId {
        PanelId::Shelf
    }

    fn draw(
        &mut self,
        p: &mut Painter,
        area: RectF,
        theme: &ThemeColors,
        lang: Lang,
        hits: &mut Vec<HitRegion>,
    ) {
        // Header row: Copy / Move toggle + Add + Clear
        let mode_r = RectF::new(area.x, area.y, 148.0, 26.0);
        p.fill_rounded_rect(mode_r, 8.0, theme.card_bg);
        let half = mode_r.w * 0.5;
        let copy_pill = RectF::new(mode_r.x + 2.0, mode_r.y + 2.0, half - 2.0, 22.0);
        let move_pill = RectF::new(mode_r.x + half, mode_r.y + 2.0, half - 2.0, 22.0);
        if !self.move_mode {
            p.fill_rounded_rect(copy_pill, 6.0, theme.accent);
        } else {
            p.fill_rounded_rect(move_pill, 6.0, theme.accent);
        }
        p.draw_text(
            copy_pill,
            i18n::t(lang, "shelf.copy"),
            11.0,
            FontWeight::SemiBold,
            if !self.move_mode {
                Rgba(16, 18, 24, 255)
            } else {
                theme.text
            },
            TextAlign::Center,
        );
        p.draw_text(
            move_pill,
            i18n::t(lang, "shelf.move"),
            11.0,
            FontWeight::SemiBold,
            if self.move_mode {
                Rgba(16, 18, 24, 255)
            } else {
                theme.text
            },
            TextAlign::Center,
        );
        hits.push(HitRegion::new(mode_r, Action::ShelfToggleMode));

        let add_r = RectF::new(mode_r.right() + 8.0, area.y, 72.0, 26.0);
        p.fill_rounded_rect(add_r, 8.0, theme.card_bg);
        p.draw_text(
            add_r,
            i18n::t(lang, "shelf.add"),
            11.0,
            FontWeight::SemiBold,
            theme.accent,
            TextAlign::Center,
        );
        hits.push(HitRegion::new(add_r, Action::ShelfPickFiles));

        if !self.paths.is_empty() {
            let clr_r = RectF::new(area.right() - 78.0, area.y, 78.0, 26.0);
            p.fill_rounded_rect(clr_r, 8.0, theme.card_bg);
            p.draw_text(
                clr_r,
                i18n::t(lang, "shelf.clear"),
                11.0,
                FontWeight::Medium,
                theme.subtext,
                TextAlign::Center,
            );
            hits.push(HitRegion::new(clr_r, Action::ShelfClear));
        }

        if self.paths.is_empty() {
            let drop_r = RectF::new(area.x, area.y + 38.0, area.w, (area.h - 42.0).max(60.0));
            self.scroll.set_bounds(0.0, drop_r.h);
            p.fill_rounded_rect(drop_r, 14.0, theme.card_bg);
            p.stroke_rounded_rect(drop_r, 14.0, 1.2, theme.border);
            icons::draw_icon(
                p,
                Icon::Shelf,
                RectF::new(drop_r.cx() - 18.0, drop_r.cy() - 28.0, 36.0, 36.0),
                theme.accent,
            );
            p.draw_text(
                RectF::new(drop_r.x + 16.0, drop_r.cy() + 14.0, drop_r.w - 32.0, 22.0),
                i18n::t(lang, "shelf.empty"),
                12.0,
                FontWeight::Regular,
                theme.subtext,
                TextAlign::Center,
            );
            hits.push(HitRegion::new(drop_r, Action::ShelfPickFiles));
            return;
        }

        let list_top = area.y + 36.0;
        let list_area = RectF::new(
            area.x,
            list_top,
            area.w,
            (area.bottom() - list_top).max(0.0),
        );
        let stride = 38.0;
        let (first, visible) = self
            .scroll
            .list_window(self.paths.len(), stride, list_area.h);
        let has_bar = self.paths.len() > visible;
        let row_w = if has_bar { area.w - 8.0 } else { area.w };

        let mut y = list_top;
        for (idx, path) in self.paths.iter().enumerate().skip(first).take(visible) {
            if y + 33.0 > area.bottom() + 1.0 {
                break;
            }
            let row = RectF::new(area.x, y, row_w, 33.0);
            p.fill_rounded_rect(row, 9.0, theme.card_bg);

            let cached = self.meta_cache.get(path);
            let is_dir = cached.is_some_and(|m| m.is_dir);
            let size_str = cached.map(|m| m.size_str.as_str()).unwrap_or("Staged");

            let icon = file_icon(path, is_dir);
            let badge = RectF::new(row.x + 8.0, row.y + 6.0, 21.0, 21.0);
            p.fill_rounded_rect(badge, 6.0, theme.accent.scale_alpha(0.22));
            icons::draw_icon(p, icon, badge.inset(3.0), theme.accent);

            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("item");
            let text_w = (row.w - 96.0).max(40.0);
            p.draw_text(
                RectF::new(row.x + 36.0, row.y + 3.0, text_w, 16.0),
                name,
                12.0,
                FontWeight::SemiBold,
                theme.text,
                TextAlign::Left,
            );
            p.draw_text(
                RectF::new(row.x + 36.0, row.y + 18.0, text_w, 13.0),
                &format!("{}  •  {}", size_str, path.display()),
                9.5,
                FontWeight::Regular,
                theme.subtext,
                TextAlign::Left,
            );
            hits.push(HitRegion::new(
                RectF::new(row.x, row.y, (row.w - 58.0).max(40.0), row.h),
                Action::ShelfOpenItem(idx),
            ));

            let cp_r = RectF::new(row.right() - 52.0, row.y + 6.0, 21.0, 21.0);
            icons::draw_icon(p, Icon::Copy, cp_r.inset(3.0), theme.subtext);
            hits.push(HitRegion::new(cp_r, Action::ShelfCopyItem(idx)));

            let del_r = RectF::new(row.right() - 26.0, row.y + 6.0, 21.0, 21.0);
            icons::draw_icon(p, Icon::Close, del_r.inset(4.0), theme.subtext);
            hits.push(HitRegion::new(del_r, Action::ShelfRemoveItem(idx)));

            y += stride;
        }
        self.scroll.draw_bar(p, list_area, theme.text);
    }

    fn on_action(&mut self, action: &Action, ctx: &mut PanelCtx) -> bool {
        match action {
            Action::ShelfToggleMode => {
                self.move_mode = !self.move_mode;
                self.save();
                true
            }
            Action::ShelfPickFiles => {
                let tx = ctx.tx.clone();
                std::thread::Builder::new()
                    .name("shelf-pick".into())
                    .spawn(move || {
                        let picked = pick_multiple_files();
                        if !picked.is_empty() {
                            tx.send(AppEvent::ShelfFilesPicked(picked));
                        }
                    })
                    .ok();
                true
            }
            Action::ShelfOpenItem(idx) => {
                if let Some(p) = self.paths.get(*idx).cloned() {
                    desktop::open_target(&p.display().to_string());
                    if self.move_mode {
                        self.paths.remove(*idx);
                        self.meta_cache.remove(&p);
                        self.save();
                    }
                }
                true
            }
            Action::ShelfCopyItem(idx) => {
                if let Some(p) = self.paths.get(*idx) {
                    copy_to_system_clipboard(&p.display().to_string());
                }
                true
            }
            Action::ShelfRemoveItem(idx) => {
                if *idx < self.paths.len() {
                    let removed = self.paths.remove(*idx);
                    self.meta_cache.remove(&removed);
                    self.save();
                }
                true
            }
            Action::ShelfClear => {
                self.paths.clear();
                self.meta_cache.clear();
                self.scroll.reset();
                self.save();
                true
            }
            _ => false,
        }
    }

    fn on_event(&mut self, event: &AppEvent, _ctx: &mut PanelCtx) -> bool {
        if let AppEvent::ShelfFilesPicked(paths) = event {
            self.add_paths(paths.clone());
            return true;
        }
        false
    }

    fn on_wheel(&mut self, delta_y: f32) -> bool {
        self.scroll.scroll_by(delta_y)
    }
}

fn pick_multiple_files() -> Vec<PathBuf> {
    if command_exists("zenity")
        && let Ok(out) = Command::new("zenity")
            .args(["--file-selection", "--multiple", "--separator=\n"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
        && out.status.success()
    {
        return String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(PathBuf::from)
            .collect();
    }
    if command_exists("kdialog")
        && let Ok(out) = Command::new("kdialog")
            .args(["--getopenfilename", "--multiple", "--separate-output"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
        && out.status.success()
    {
        return String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(PathBuf::from)
            .collect();
    }
    Vec::new()
}

fn file_icon(path: &std::path::Path, is_dir: bool) -> Icon {
    if is_dir {
        return Icon::Folder;
    }
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif") => Icon::Image,
        Some("mp3" | "wav" | "flac" | "ogg" | "m4a") => Icon::Audio,
        Some("mp4" | "mkv" | "webm" | "mov") => Icon::Video,
        _ => Icon::Doc,
    }
}

fn format_bytes(b: u64) -> String {
    if b < 1024 {
        format!("{b} B")
    } else if b < 1024 * 1024 {
        format!("{:.1} KB", b as f64 / 1024.0)
    } else if b < 1024 * 1024 * 1024 {
        format!("{:.1} MB", b as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", b as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}
