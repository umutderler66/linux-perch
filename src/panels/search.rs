//! Search & Application Launcher tab: scrollable `.desktop` app launcher with real cached icons,
//! built-in expression calculator, recent items, home files, and web search.

use std::collections::HashMap;
use std::path::PathBuf;

use crate::config::{self, Rgba, ThemeColors};
use crate::geometry::RectF;
use crate::i18n::{self, Lang};
use crate::panels::{Key, Panel, PanelCtx, PanelId};
use crate::platform::desktop::{self, DesktopApp};
use crate::storage;
use crate::ui::hit::{Action, HitRegion};
use crate::ui::icons::{self, Icon};
use crate::ui::painter::{FontWeight, Painter, TextAlign};
use crate::ui::scroll::ScrollState;
use crate::ui::text_input::TextField;

const ROW_H: f32 = 28.0;
const ROW_GAP: f32 = 3.0;
const ROW_STRIDE: f32 = ROW_H + ROW_GAP;
const DEFAULT_VIEWPORT_H: f32 = 156.0;

type CachedIcon = (Vec<u8>, u32, u32);

pub struct SearchPanel {
    pub query: TextField,
    pub apps: Vec<DesktopApp>,
    pub pinned_keys: Vec<String>,
    pinned_app_indices: Vec<usize>,
    pub recent: Vec<String>,
    pub filtered_indices: Vec<usize>,
    pub file_hits: Vec<PathBuf>,
    pub calc_result: Option<String>,
    pub launcher_mode: bool,
    pub scroll: ScrollState,
    selected_row: usize,
    last_viewport_h: f32,
    icon_cache: HashMap<PathBuf, Option<CachedIcon>>,
}

impl Default for SearchPanel {
    fn default() -> Self {
        Self::new()
    }
}

impl SearchPanel {
    pub fn new() -> Self {
        let recent_path = config::data_dir().join("search.json");
        let recent: Vec<String> = storage::read_json(&recent_path);
        Self {
            query: TextField::new(),
            apps: Vec::new(),
            pinned_keys: Vec::new(),
            pinned_app_indices: Vec::new(),
            recent,
            filtered_indices: Vec::new(),
            file_hits: Vec::new(),
            calc_result: None,
            launcher_mode: false,
            scroll: ScrollState::default(),
            selected_row: 0,
            last_viewport_h: DEFAULT_VIEWPORT_H,
            icon_cache: HashMap::new(),
        }
    }

    pub fn set_apps(&mut self, apps: Vec<DesktopApp>) {
        self.apps = apps;
        self.sync_pinned_matches();
        self.update_results();
    }

    pub fn set_pinned_keys(&mut self, pins: &[String]) {
        self.pinned_keys = pins.to_vec();
        self.sync_pinned_matches();
    }

    fn sync_pinned_matches(&mut self) {
        self.pinned_app_indices = crate::dock::resolve_pin_indices(&self.pinned_keys, &self.apps)
            .into_iter()
            .flatten()
            .collect();
    }

    fn is_app_pinned(&self, app_idx: usize) -> bool {
        self.pinned_app_indices.contains(&app_idx)
    }

    /// Opens the full scrollable Applications Launcher view (e.g. from Glass Dock Start button).
    /// Clears any stale query, ensures `.desktop` apps are populated, resets scroll to top,
    /// and focuses the filter box for instant typing.
    pub fn open_launcher(&mut self) {
        self.query.clear();
        self.query.focused = true;
        self.launcher_mode = true;
        if self.apps.is_empty() {
            self.apps = desktop::scan_desktop_apps();
        }
        self.sync_pinned_matches();
        self.scroll.offset = 0.0;
        self.selected_row = 0;
        self.update_results();
    }

    /// Switches back to normal Search + Calculator mode with focus ready for typing.
    pub fn open_search(&mut self) {
        self.launcher_mode = false;
        self.query.focused = true;
        if self.apps.is_empty() {
            self.apps = desktop::scan_desktop_apps();
        }
        self.sync_pinned_matches();
        self.update_results();
    }

    pub fn update_results(&mut self) {
        let q_raw = self.query.text.trim();
        let q = q_raw.to_lowercase();
        self.calc_result = if q_raw.is_empty() {
            None
        } else {
            eval_expr(q_raw).map(format_number)
        };

        if q.is_empty() {
            let mut all_alpha: Vec<usize> = (0..self.apps.len()).collect();
            all_alpha.sort_by(|&a, &b| {
                self.apps[a]
                    .name
                    .to_lowercase()
                    .cmp(&self.apps[b].name.to_lowercase())
            });

            if self.launcher_mode {
                self.filtered_indices = all_alpha;
            } else {
                let mut combined = Vec::with_capacity(self.apps.len());
                for id in &self.recent {
                    if let Some(pos) = self.apps.iter().position(|a| &a.id == id)
                        && !combined.contains(&pos)
                    {
                        combined.push(pos);
                    }
                }
                for idx in all_alpha {
                    if !combined.contains(&idx) {
                        combined.push(idx);
                    }
                }
                self.filtered_indices = combined;
            }
            self.file_hits.clear();
        } else {
            let mut scored: Vec<(i32, usize)> = self
                .apps
                .iter()
                .enumerate()
                .filter_map(|(i, app)| {
                    let name = app.name.to_lowercase();
                    let generic = app.generic_name.to_lowercase();
                    let id = app.id.to_lowercase();
                    let comment = app.comment.to_lowercase();
                    let exec = app.exec.to_lowercase();
                    let score = if name.starts_with(&q) {
                        100
                    } else if name.split_whitespace().any(|w| w.starts_with(&q)) {
                        85
                    } else if name.contains(&q) {
                        70
                    } else if generic.contains(&q) || id.contains(&q) {
                        45
                    } else if comment.contains(&q) || exec.contains(&q) {
                        30
                    } else {
                        return None;
                    };
                    Some((score, i))
                })
                .collect();
            scored.sort_by(|a, b| {
                b.0.cmp(&a.0).then_with(|| {
                    self.apps[a.1]
                        .name
                        .to_lowercase()
                        .cmp(&self.apps[b.1].name.to_lowercase())
                })
            });
            self.filtered_indices = scored.into_iter().map(|(_, i)| i).collect();
            self.file_hits = if self.calc_result.is_none() && q.chars().count() >= 2 {
                quick_home_files(&q, 3)
            } else {
                Vec::new()
            };
        }
        self.selected_row = 0;
        self.scroll.offset = 0.0;
        self.sync_scroll_bounds();
    }

    fn total_rows(&self) -> usize {
        let has_web = usize::from(!self.query.text.trim().is_empty());
        self.filtered_indices.len() + self.file_hits.len() + has_web
    }

    fn visible_rows_for(&self, viewport_h: f32) -> usize {
        ((viewport_h + ROW_GAP) / ROW_STRIDE).floor().max(1.0) as usize
    }

    fn sync_scroll_bounds(&mut self) {
        let total = self.total_rows();
        let vis = self.visible_rows_for(self.last_viewport_h);
        if total <= vis {
            self.scroll
                .set_bounds(self.last_viewport_h, self.last_viewport_h);
        } else {
            let max_first = total - vis;
            let content_h = self.last_viewport_h + max_first as f32 * ROW_STRIDE;
            self.scroll.set_bounds(content_h, self.last_viewport_h);
        }
    }

    fn first_visible_row(&self, total: usize, vis: usize) -> usize {
        if total <= vis {
            return 0;
        }
        let max_first = total - vis;
        ((self.scroll.offset / ROW_STRIDE).round() as isize).clamp(0, max_first as isize) as usize
    }

    fn ensure_selected_visible(&mut self) {
        let total = self.total_rows();
        let vis = self.visible_rows_for(self.last_viewport_h);
        if total <= vis {
            self.scroll.offset = 0.0;
            return;
        }
        let first = self.first_visible_row(total, vis);
        if self.selected_row < first {
            self.scroll.offset = self.selected_row as f32 * ROW_STRIDE;
        } else if self.selected_row >= first + vis {
            let next_first = self.selected_row + 1 - vis;
            self.scroll.offset = next_first as f32 * ROW_STRIDE;
        }
        self.scroll.clamp();
    }

    fn load_cached_icon(&mut self, path: &PathBuf) -> Option<CachedIcon> {
        if let Some(cached) = self.icon_cache.get(path) {
            return cached.clone();
        }
        let decoded = image::open(path).ok().map(|img| {
            let resized = img.resize_exact(36, 36, image::imageops::FilterType::Triangle);
            (resized.to_rgba8().into_raw(), 36u32, 36u32)
        });
        self.icon_cache.insert(path.clone(), decoded.clone());
        decoded
    }

    fn record_launch(&mut self, id: &str) {
        self.recent.retain(|x| x != id);
        self.recent.insert(0, id.to_string());
        self.recent.truncate(10);
        let _ = storage::write_json_atomic(&config::data_dir().join("search.json"), &self.recent);
    }
}

impl Panel for SearchPanel {
    fn id(&self) -> PanelId {
        PanelId::Search
    }

    fn on_open(&mut self, _ctx: &mut PanelCtx) {
        self.query.focused = true;
        if self.apps.is_empty() {
            self.apps = desktop::scan_desktop_apps();
        }
        self.update_results();
    }

    fn on_close(&mut self, _ctx: &mut PanelCtx) {
        self.query.focused = false;
        self.launcher_mode = false;
    }

    fn draw(
        &mut self,
        p: &mut Painter,
        area: RectF,
        theme: &ThemeColors,
        lang: Lang,
        hits: &mut Vec<HitRegion>,
    ) {
        // Search / filter box
        let box_r = RectF::new(area.x, area.y, area.w, 34.0);
        p.fill_rounded_rect(box_r, 11.0, theme.card_bg);
        p.stroke_rounded_rect(
            box_r,
            11.0,
            1.0,
            if self.query.focused {
                theme.accent.scale_alpha(0.75)
            } else {
                theme.border
            },
        );
        let lead_icon = if self.launcher_mode && self.query.text.is_empty() {
            Icon::AppsGrid
        } else {
            Icon::Search
        };
        let lead_col = if self.launcher_mode && self.query.text.is_empty() {
            theme.accent
        } else {
            theme.subtext
        };
        icons::draw_icon(
            p,
            lead_icon,
            RectF::new(box_r.x + 10.0, box_r.y + 8.0, 18.0, 18.0),
            lead_col,
        );
        let txt_r = RectF::new(box_r.x + 34.0, box_r.y + 4.0, box_r.w - 44.0, 26.0);
        if self.query.text.is_empty() {
            let placeholder_key = if self.launcher_mode {
                "search.launcher_placeholder"
            } else {
                "search.placeholder"
            };
            p.draw_text(
                txt_r,
                i18n::t(lang, placeholder_key),
                12.0,
                FontWeight::Regular,
                theme.subtext,
                TextAlign::Left,
            );
        } else {
            let shown = self.query.display_with_caret();
            p.draw_text(
                txt_r,
                &shown,
                13.0,
                FontWeight::Medium,
                theme.text,
                TextAlign::Left,
            );
        }
        hits.push(HitRegion::new(box_r, Action::SearchFocus));

        let mut y = box_r.bottom() + 8.0;

        // Calculator result banner if valid expression
        if let Some(res) = &self.calc_result {
            let calc_r = RectF::new(area.x, y, area.w, 34.0);
            p.fill_rounded_rect(calc_r, 10.0, theme.accent.scale_alpha(0.22));
            p.stroke_rounded_rect(calc_r, 10.0, 1.0, theme.accent.scale_alpha(0.5));
            p.draw_text(
                RectF::new(calc_r.x + 12.0, calc_r.y + 7.0, 90.0, 20.0),
                i18n::t(lang, "search.calc"),
                11.5,
                FontWeight::Medium,
                theme.accent,
                TextAlign::Left,
            );
            p.draw_text(
                RectF::new(calc_r.x + 100.0, calc_r.y + 5.0, calc_r.w - 114.0, 24.0),
                &format!("= {res}"),
                15.0,
                FontWeight::Bold,
                theme.text,
                TextAlign::Right,
            );
            hits.push(HitRegion::new(calc_r, Action::SearchCopyCalc(res.clone())));
            y += 40.0;
        }

        let q_trimmed = self.query.text.trim().to_string();
        let app_count = self.filtered_indices.len();
        let file_count = self.file_hits.len();
        let total = self.total_rows();

        // Section label (with total count and scroll position indicator when scrollable)
        let header = if q_trimmed.is_empty() {
            if self.launcher_mode || self.recent.is_empty() {
                format!("{} ({app_count})", i18n::t(lang, "search.all_apps"))
            } else {
                format!(
                    "{} · {} ({app_count})",
                    i18n::t(lang, "search.recent"),
                    i18n::t(lang, "search.all_apps")
                )
            }
        } else if app_count > 0 {
            format!("{} ({app_count})", i18n::t(lang, "search.apps"))
        } else if file_count > 0 {
            format!("{} ({file_count})", i18n::t(lang, "search.files"))
        } else {
            String::new()
        };

        let header_y = y;
        if !header.is_empty() {
            y += 18.0;
        }

        let list_area = RectF::new(area.x, y, area.w, (area.bottom() - y).max(0.0));
        self.last_viewport_h = list_area.h.max(ROW_H);
        self.sync_scroll_bounds();

        let vis = self.visible_rows_for(list_area.h);
        let first = self.first_visible_row(total, vis);
        let end = (first + vis).min(total);
        let needs_scrollbar = total > vis;

        if !header.is_empty() {
            p.draw_text(
                RectF::new(area.x + 2.0, header_y, area.w * 0.72, 16.0),
                &header,
                10.5,
                FontWeight::SemiBold,
                theme.subtext,
                TextAlign::Left,
            );
            if needs_scrollbar {
                let range_lbl = format!("{}-{end} / {total}", first + 1);
                p.draw_text(
                    RectF::new(area.x + area.w * 0.72, header_y, area.w * 0.28 - 4.0, 16.0),
                    &range_lbl,
                    10.0,
                    FontWeight::Regular,
                    theme.subtext,
                    TextAlign::Right,
                );
            }
        }

        if total == 0 {
            p.draw_text(
                RectF::new(list_area.x, list_area.y + 20.0, list_area.w, 24.0),
                i18n::t(lang, "search.empty"),
                12.0,
                FontWeight::Regular,
                theme.subtext,
                TextAlign::Center,
            );
            return;
        }

        // Lazily decode & cache icons ONLY for the visible app rows in the current viewport
        let mut visible_icons: Vec<(usize, Option<CachedIcon>)> = Vec::new();
        for row_idx in first..end {
            if let Some(&app_idx) = self.filtered_indices.get(row_idx) {
                let icon_path = self.apps[app_idx].icon_path.clone();
                let decoded = icon_path.as_ref().and_then(|ip| self.load_cached_icon(ip));
                visible_icons.push((row_idx, decoded));
            }
        }

        let row_w = if needs_scrollbar {
            (list_area.w - 8.0).max(120.0)
        } else {
            list_area.w
        };

        for row_idx in first..end {
            let row_y = list_area.y + (row_idx - first) as f32 * ROW_STRIDE;
            if row_y + ROW_H > area.bottom() + 0.5 {
                break;
            }
            let row = RectF::new(list_area.x, row_y, row_w, ROW_H);
            let bg = if row_idx == self.selected_row {
                theme.card_hover
            } else {
                theme.card_bg
            };
            p.fill_rounded_rect(row, 8.0, bg);

            if row_idx < app_count {
                let app_idx = self.filtered_indices[row_idx];
                let app = &self.apps[app_idx];
                let icon_r = RectF::new(row.x + 7.0, row.y + 4.0, 20.0, 20.0);
                let cached_rgba = visible_icons
                    .iter()
                    .find(|(ri, _)| *ri == row_idx)
                    .and_then(|(_, img)| img.as_ref());

                if let Some((rgba, iw, ih)) = cached_rgba {
                    p.fill_rounded_rect(icon_r, 5.5, theme.card_bg);
                    p.draw_image_rounded(icon_r, 5.0, rgba, *iw, *ih);
                } else {
                    let badge_color = crate::dock::app_badge_color(app_idx, &app.id);
                    let badge_icon = crate::dock::app_badge_icon(&app.id);
                    p.fill_rounded_rect(icon_r, 5.5, badge_color);
                    if badge_icon == Icon::AppsGrid {
                        let initial = app
                            .name
                            .chars()
                            .find(|c| c.is_alphanumeric())
                            .map(|c| c.to_uppercase().to_string())
                            .unwrap_or_else(|| "?".to_string());
                        p.draw_text(
                            icon_r,
                            &initial,
                            11.0,
                            FontWeight::Bold,
                            Rgba::WHITE,
                            TextAlign::Center,
                        );
                    } else {
                        icons::draw_icon(p, badge_icon, icon_r.inset(3.5), Rgba::WHITE);
                    }
                }

                let subtitle = if !app.generic_name.is_empty() {
                    app.generic_name.as_str()
                } else {
                    app.comment.as_str()
                };
                let pin_r = RectF::new(row.right() - 26.0, row.y + 4.0, 22.0, 20.0);
                let text_right = pin_r.x - 6.0;
                let text_avail = (text_right - (row.x + 34.0)).max(40.0);
                let name_w = if subtitle.is_empty() {
                    text_avail
                } else {
                    text_avail * 0.54
                };
                p.draw_text(
                    RectF::new(row.x + 34.0, row.y + 4.0, name_w, 20.0),
                    &app.name,
                    12.5,
                    FontWeight::SemiBold,
                    theme.text,
                    TextAlign::Left,
                );
                if !subtitle.is_empty() {
                    let sub_x = row.x + 34.0 + name_w + 6.0;
                    let sub_w = (text_right - sub_x).max(0.0);
                    if sub_w > 24.0 {
                        p.draw_text(
                            RectF::new(sub_x, row.y + 5.0, sub_w, 18.0),
                            subtitle,
                            11.0,
                            FontWeight::Regular,
                            theme.subtext,
                            TextAlign::Right,
                        );
                    }
                }
                let pinned = self.is_app_pinned(app_idx);
                p.fill_rounded_rect(
                    pin_r,
                    6.0,
                    if pinned {
                        theme.accent.scale_alpha(0.28)
                    } else {
                        theme.card_hover
                    },
                );
                p.stroke_rounded_rect(
                    pin_r,
                    6.0,
                    1.0,
                    if pinned { theme.accent } else { theme.border },
                );
                p.draw_text(
                    pin_r,
                    if pinned { "✓" } else { "+" },
                    11.5,
                    FontWeight::Bold,
                    if pinned { theme.accent } else { theme.text },
                    TextAlign::Center,
                );
                hits.push(HitRegion::new(row, Action::SearchLaunchDesktop(app_idx)));
                hits.push(HitRegion::new(pin_r, Action::SearchToggleDockPin(app_idx)));
            } else if row_idx < app_count + file_count {
                let path = &self.file_hits[row_idx - app_count];
                icons::draw_icon(
                    p,
                    Icon::File,
                    RectF::new(row.x + 8.0, row.y + 6.0, 16.0, 16.0),
                    theme.subtext,
                );
                let label = path.file_name().and_then(|s| s.to_str()).unwrap_or("file");
                p.draw_text(
                    RectF::new(row.x + 32.0, row.y + 4.0, row.w - 42.0, 20.0),
                    label,
                    11.5,
                    FontWeight::Regular,
                    theme.text,
                    TextAlign::Left,
                );
                hits.push(HitRegion::new(row, Action::SearchOpenFile(path.clone())));
            } else if !q_trimmed.is_empty() {
                icons::draw_icon(
                    p,
                    Icon::Globe,
                    RectF::new(row.x + 8.0, row.y + 6.0, 16.0, 16.0),
                    theme.accent,
                );
                p.draw_text(
                    RectF::new(row.x + 32.0, row.y + 4.0, row.w - 42.0, 20.0),
                    &format!("{} \"{q_trimmed}\"", i18n::t(lang, "search.web")),
                    11.5,
                    FontWeight::Medium,
                    theme.text,
                    TextAlign::Left,
                );
                hits.push(HitRegion::new(row, Action::SearchWeb(q_trimmed.clone())));
            }
        }

        if needs_scrollbar {
            self.scroll.draw_bar(p, list_area, theme.subtext);
        }
    }

    fn on_action(&mut self, action: &Action, _ctx: &mut PanelCtx) -> bool {
        match action {
            Action::SearchFocus => {
                self.query.focused = true;
                true
            }
            Action::SearchLaunchDesktop(idx) => {
                if let Some(app) = self.apps.get(*idx).cloned() {
                    self.record_launch(&app.id);
                    let _ = desktop::launch_app(&app);
                }
                true
            }
            Action::SearchOpenFile(p) => {
                desktop::open_target(&p.display().to_string());
                true
            }
            Action::SearchWeb(q) => {
                let encoded: String = q
                    .bytes()
                    .map(|b| match b {
                        b' ' => "+".to_string(),
                        b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' => (b as char).to_string(),
                        _ => format!("%{b:02X}"),
                    })
                    .collect();
                desktop::open_target(&format!("https://www.google.com/search?q={encoded}"));
                true
            }
            Action::SearchCopyCalc(val) => {
                crate::panels::clipboard::copy_to_system_clipboard(val);
                true
            }
            _ => false,
        }
    }

    fn on_char(&mut self, ch: char, _ctx: &mut PanelCtx) -> bool {
        self.query.insert_char(ch);
        self.update_results();
        true
    }

    fn on_key(&mut self, key: Key, _ctx: &mut PanelCtx) -> bool {
        match key {
            Key::Backspace => {
                self.query.backspace();
                self.update_results();
                true
            }
            Key::Delete => {
                self.query.delete();
                self.update_results();
                true
            }
            Key::Left => {
                self.query.move_left();
                true
            }
            Key::Right => {
                self.query.move_right();
                true
            }
            Key::Home => {
                self.query.home();
                true
            }
            Key::End => {
                self.query.end();
                true
            }
            Key::Up => {
                if self.selected_row > 0 {
                    self.selected_row -= 1;
                    self.ensure_selected_visible();
                }
                true
            }
            Key::Down => {
                if self.selected_row + 1 < self.total_rows() {
                    self.selected_row += 1;
                    self.ensure_selected_visible();
                }
                true
            }
            Key::Enter => {
                if let Some(&idx) = self.filtered_indices.get(self.selected_row)
                    && let Some(app) = self.apps.get(idx).cloned()
                {
                    self.record_launch(&app.id);
                    let _ = desktop::launch_app(&app);
                    return true;
                }
                if let Some(ref val) = self.calc_result {
                    crate::panels::clipboard::copy_to_system_clipboard(val);
                    return true;
                }
                let file_idx = self
                    .selected_row
                    .saturating_sub(self.filtered_indices.len());
                if self.selected_row >= self.filtered_indices.len()
                    && let Some(path) = self.file_hits.get(file_idx)
                {
                    desktop::open_target(&path.display().to_string());
                    return true;
                }
                let q = self.query.text.trim();
                if !q.is_empty() {
                    let encoded: String = q
                        .bytes()
                        .map(|b| match b {
                            b' ' => "+".to_string(),
                            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' => (b as char).to_string(),
                            _ => format!("%{b:02X}"),
                        })
                        .collect();
                    desktop::open_target(&format!("https://www.google.com/search?q={encoded}"));
                    return true;
                }
                false
            }
            Key::Paste => {
                if let Some(clip) = crate::panels::clipboard::read_system_clipboard() {
                    self.query.insert_str(&clip);
                    self.update_results();
                    return true;
                }
                false
            }
            Key::SelectAll => {
                self.query.select_all();
                true
            }
            Key::Escape => {
                self.query.clear();
                self.update_results();
                true
            }
            _ => false,
        }
    }

    fn on_wheel(&mut self, delta_y: f32) -> bool {
        self.sync_scroll_bounds();
        self.scroll.scroll_by(delta_y)
    }

    fn wants_keyboard(&self) -> bool {
        self.query.focused
    }

    fn holds_open(&self) -> bool {
        self.query.focused && !self.query.text.is_empty()
    }
}

fn quick_home_files(query: &str, max_items: usize) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Some(home) = dirs::home_dir() else {
        return out;
    };
    for sub in ["", "Desktop", "Documents", "Downloads"] {
        let dir = if sub.is_empty() {
            home.clone()
        } else {
            home.join(sub)
        };
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for e in entries.flatten().take(150) {
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            if name.starts_with('.') {
                continue;
            }
            if name.contains(query) {
                out.push(e.path());
                if out.len() >= max_items {
                    return out;
                }
            }
        }
    }
    out
}

/// Safe recursive-descent math expression evaluator (`+ - * / % ^ ( ) sqrt sin cos pi`).
pub fn eval_expr(input: &str) -> Option<f64> {
    let s = input.trim();
    if s.is_empty() || s.parse::<f64>().is_ok() {
        // Don't show calculator banner for a plain number without operators
        return None;
    }
    let mut p = ExprParser {
        bytes: s.as_bytes(),
        pos: 0,
    };
    let val = p.parse_expr()?;
    p.skip_ws();
    if p.pos != p.bytes.len() || !val.is_finite() {
        return None;
    }
    Some(val)
}

fn format_number(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 && v.abs() < 1e14 {
        format!("{}", v.round() as i64)
    } else {
        let s = format!("{v:.6}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

struct ExprParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl ExprParser<'_> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn parse_expr(&mut self) -> Option<f64> {
        let mut lhs = self.parse_term()?;
        while let Some(op) = self.peek() {
            match op {
                b'+' => {
                    self.pos += 1;
                    lhs += self.parse_term()?;
                }
                b'-' => {
                    self.pos += 1;
                    lhs -= self.parse_term()?;
                }
                _ => break,
            }
        }
        Some(lhs)
    }

    fn parse_term(&mut self) -> Option<f64> {
        let mut lhs = self.parse_power()?;
        while let Some(op) = self.peek() {
            match op {
                b'*' => {
                    self.pos += 1;
                    lhs *= self.parse_power()?;
                }
                b'/' => {
                    self.pos += 1;
                    let rhs = self.parse_power()?;
                    if rhs == 0.0 {
                        return None;
                    }
                    lhs /= rhs;
                }
                b'%' => {
                    self.pos += 1;
                    let rhs = self.parse_power()?;
                    if rhs == 0.0 {
                        return None;
                    }
                    lhs %= rhs;
                }
                _ => break,
            }
        }
        Some(lhs)
    }

    fn parse_power(&mut self) -> Option<f64> {
        let base = self.parse_unary()?;
        if self.peek() == Some(b'^') {
            self.pos += 1;
            let exp = self.parse_power()?;
            Some(base.powf(exp))
        } else {
            Some(base)
        }
    }

    fn parse_unary(&mut self) -> Option<f64> {
        match self.peek()? {
            b'-' => {
                self.pos += 1;
                Some(-self.parse_unary()?)
            }
            b'+' => {
                self.pos += 1;
                self.parse_unary()
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Option<f64> {
        match self.peek()? {
            b'(' => {
                self.pos += 1;
                let v = self.parse_expr()?;
                if self.peek()? != b')' {
                    return None;
                }
                self.pos += 1;
                Some(v)
            }
            b'0'..=b'9' | b'.' => {
                let start = self.pos;
                while self.pos < self.bytes.len()
                    && (self.bytes[self.pos].is_ascii_digit() || self.bytes[self.pos] == b'.')
                {
                    self.pos += 1;
                }
                std::str::from_utf8(&self.bytes[start..self.pos])
                    .ok()?
                    .parse::<f64>()
                    .ok()
            }
            b'a'..=b'z' | b'A'..=b'Z' => {
                let start = self.pos;
                while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_alphabetic() {
                    self.pos += 1;
                }
                let ident = std::str::from_utf8(&self.bytes[start..self.pos])
                    .ok()?
                    .to_ascii_lowercase();
                if ident == "pi" {
                    return Some(std::f64::consts::PI);
                }
                if ident == "e" {
                    return Some(std::f64::consts::E);
                }
                if self.peek()? != b'(' {
                    return None;
                }
                self.pos += 1;
                let arg = self.parse_expr()?;
                if self.peek()? != b')' {
                    return None;
                }
                self.pos += 1;
                match ident.as_str() {
                    "sqrt" => (arg >= 0.0).then(|| arg.sqrt()),
                    "sin" => Some(arg.sin()),
                    "cos" => Some(arg.cos()),
                    "tan" => Some(arg.tan()),
                    "abs" => Some(arg.abs()),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::events::EventSender;

    fn sample_apps(count: usize) -> Vec<DesktopApp> {
        // Deliberately unsorted input order to verify alphabetical sorting in launcher mode
        (0..count)
            .rev()
            .map(|i| DesktopApp {
                id: format!("app-{i:02}"),
                name: format!("App {:02}", i + 1),
                generic_name: format!("Utility {}", i + 1),
                comment: String::new(),
                exec: format!("/usr/bin/app-{i:02}"),
                icon_name: format!("app-{i:02}"),
                icon_path: None,
                startup_wm_class: String::new(),
                terminal: false,
            })
            .collect()
    }

    #[test]
    fn expr_calculator_handles_precedence_and_functions() {
        assert_eq!(eval_expr("2 + 3 * 4"), Some(14.0));
        assert_eq!(eval_expr("24*7"), Some(168.0));
        assert_eq!(eval_expr("(2 + 3) * 4"), Some(20.0));
        assert_eq!(eval_expr("sqrt(144) + 2^3"), Some(20.0));
        assert_eq!(eval_expr("42"), None);
        assert_eq!(eval_expr("10 / 0"), None);
    }

    #[test]
    fn open_launcher_clears_stale_query_and_lists_all_apps_alphabetically_with_scroll() {
        let mut panel = SearchPanel::new();
        panel.set_apps(sample_apps(14));
        panel.query.set_text("24*7");
        panel.update_results();
        assert_eq!(panel.calc_result.as_deref(), Some("168"));
        assert!(panel.filtered_indices.is_empty());

        panel.open_launcher();
        assert!(panel.launcher_mode);
        assert!(panel.query.text.is_empty());
        assert!(panel.query.focused);
        assert_eq!(panel.calc_result, None);
        assert_eq!(panel.filtered_indices.len(), 14);
        assert_eq!(panel.apps[panel.filtered_indices[0]].name, "App 01");
        assert_eq!(panel.apps[panel.filtered_indices[13]].name, "App 14");

        let theme = ThemeColors::preset("midnight");
        let area = RectF::new(16.0, 42.0, 524.0, 220.0);
        let mut painter = Painter::new(580, 280, 1.0);
        let mut hits_top = Vec::new();
        panel.draw(&mut painter, area, &theme, Lang::Tr, &mut hits_top);
        let top_app_hits: Vec<usize> = hits_top
            .iter()
            .filter_map(|h| match h.action {
                Action::SearchLaunchDesktop(i) => {
                    assert!(h.rect.bottom() <= area.bottom() + 0.5);
                    Some(i)
                }
                _ => None,
            })
            .collect();
        assert!(!top_app_hits.is_empty());
        assert_eq!(panel.apps[top_app_hits[0]].name, "App 01");

        // Scroll down with mouse wheel and ensure later apps appear within bounds
        assert!(panel.on_wheel(360.0));
        assert!(panel.scroll.offset > 0.0);
        let mut hits_bottom = Vec::new();
        panel.draw(&mut painter, area, &theme, Lang::Tr, &mut hits_bottom);
        let bottom_app_hits: Vec<usize> = hits_bottom
            .iter()
            .filter_map(|h| match h.action {
                Action::SearchLaunchDesktop(i) => {
                    assert!(h.rect.bottom() <= area.bottom() + 0.5);
                    Some(i)
                }
                _ => None,
            })
            .collect();
        assert_eq!(panel.apps[*bottom_app_hits.last().unwrap()].name, "App 14");
    }

    #[test]
    fn keyboard_navigation_scrolls_selected_row_into_view() {
        let mut panel = SearchPanel::new();
        panel.set_apps(sample_apps(12));
        panel.open_launcher();

        let (tx, _rx) = EventSender::channel();
        let mut cfg = Config::default();
        let theme = ThemeColors::preset("midnight");
        let mut ctx = PanelCtx {
            cfg: &mut cfg,
            tx: &tx,
            theme: &theme,
            lang: Lang::En,
        };

        for _ in 0..8 {
            assert!(panel.on_key(Key::Down, &mut ctx));
        }
        assert_eq!(panel.selected_row, 8);
        assert!(panel.scroll.offset > 0.0);

        for _ in 0..8 {
            assert!(panel.on_key(Key::Up, &mut ctx));
        }
        assert_eq!(panel.selected_row, 0);
        assert_eq!(panel.scroll.offset, 0.0);
    }
}
