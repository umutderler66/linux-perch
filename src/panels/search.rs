//! Search tab: fuzzy .desktop app launcher, built-in expression calculator, recent items, and web search.

use std::path::PathBuf;

use crate::config::{self, ThemeColors};
use crate::geometry::RectF;
use crate::i18n::{self, Lang};
use crate::panels::{Key, Panel, PanelCtx, PanelId};
use crate::platform::desktop::{self, DesktopApp};
use crate::storage;
use crate::ui::hit::{Action, HitRegion};
use crate::ui::icons::{self, Icon};
use crate::ui::painter::{FontWeight, Painter, TextAlign};
use crate::ui::text_input::TextField;

pub struct SearchPanel {
    pub query: TextField,
    pub apps: Vec<DesktopApp>,
    pub recent: Vec<String>,
    pub filtered_indices: Vec<usize>,
    pub file_hits: Vec<PathBuf>,
    pub calc_result: Option<String>,
    selected_row: usize,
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
            recent,
            filtered_indices: Vec::new(),
            file_hits: Vec::new(),
            calc_result: None,
            selected_row: 0,
        }
    }

    pub fn set_apps(&mut self, apps: Vec<DesktopApp>) {
        self.apps = apps;
        self.update_results();
    }

    pub fn update_results(&mut self) {
        let q = self.query.text.trim().to_ascii_lowercase();
        self.calc_result = if q.is_empty() {
            None
        } else {
            eval_expr(&q).map(format_number)
        };

        if q.is_empty() {
            let mut rec_idx = Vec::new();
            for id in &self.recent {
                if let Some(pos) = self.apps.iter().position(|a| &a.id == id) {
                    rec_idx.push(pos);
                }
            }
            if rec_idx.is_empty() {
                self.filtered_indices = (0..self.apps.len().min(6)).collect();
            } else {
                self.filtered_indices = rec_idx.into_iter().take(6).collect();
            }
            self.file_hits.clear();
        } else {
            let mut scored: Vec<(i32, usize)> = self
                .apps
                .iter()
                .enumerate()
                .filter_map(|(i, app)| {
                    let name = app.name.to_ascii_lowercase();
                    let generic = app.generic_name.to_ascii_lowercase();
                    let score = if name.starts_with(&q) {
                        100
                    } else if name.contains(&q) {
                        70
                    } else if generic.contains(&q) || app.id.contains(&q) {
                        40
                    } else {
                        return None;
                    };
                    Some((score, i))
                })
                .collect();
            scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
            self.filtered_indices = scored.into_iter().take(5).map(|(_, i)| i).collect();
            self.file_hits = quick_home_files(&q, 2);
        }
        self.selected_row = 0;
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
    }

    fn draw(
        &mut self,
        p: &mut Painter,
        area: RectF,
        theme: &ThemeColors,
        lang: Lang,
        hits: &mut Vec<HitRegion>,
    ) {
        // Search box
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
        icons::draw_icon(
            p,
            Icon::Search,
            RectF::new(box_r.x + 10.0, box_r.y + 8.0, 18.0, 18.0),
            theme.subtext,
        );
        let txt_r = RectF::new(box_r.x + 34.0, box_r.y + 4.0, box_r.w - 44.0, 26.0);
        if self.query.text.is_empty() {
            p.draw_text(
                txt_r,
                i18n::t(lang, "search.placeholder"),
                12.0,
                FontWeight::Regular,
                theme.subtext,
                TextAlign::Left,
            );
        } else {
            let shown = if self.query.focused {
                format!("{}|", self.query.text)
            } else {
                self.query.text.clone()
            };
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

        let mut y = box_r.bottom() + 10.0;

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

        // Section label
        let header = if self.query.text.trim().is_empty() {
            i18n::t(lang, "search.recent")
        } else {
            i18n::t(lang, "search.apps")
        };
        if !self.filtered_indices.is_empty() {
            p.draw_text(
                RectF::new(area.x + 2.0, y, area.w, 16.0),
                header,
                10.5,
                FontWeight::SemiBold,
                theme.subtext,
                TextAlign::Left,
            );
            y += 18.0;
        }

        for (row_idx, &app_idx) in self.filtered_indices.iter().enumerate() {
            if y + 28.0 > area.bottom() {
                break;
            }
            let app = &self.apps[app_idx];
            let row = RectF::new(area.x, y, area.w, 28.0);
            let bg = if row_idx == self.selected_row {
                theme.card_hover
            } else {
                theme.card_bg
            };
            p.fill_rounded_rect(row, 8.0, bg);
            let icon_r = RectF::new(row.x + 8.0, row.y + 5.0, 18.0, 18.0);
            p.fill_rounded_rect(icon_r, 5.0, theme.accent.scale_alpha(0.28));
            icons::draw_icon(p, Icon::AppsGrid, icon_r.inset(3.0), theme.accent);
            p.draw_text(
                RectF::new(row.x + 34.0, row.y + 4.0, row.w * 0.48, 20.0),
                &app.name,
                12.5,
                FontWeight::SemiBold,
                theme.text,
                TextAlign::Left,
            );
            if !app.generic_name.is_empty() {
                p.draw_text(
                    RectF::new(row.x + row.w * 0.54, row.y + 5.0, row.w * 0.43, 18.0),
                    &app.generic_name,
                    11.0,
                    FontWeight::Regular,
                    theme.subtext,
                    TextAlign::Right,
                );
            }
            hits.push(HitRegion::new(row, Action::SearchLaunchDesktop(app_idx)));
            y += 31.0;
        }

        // File matches
        for path in &self.file_hits {
            if y + 26.0 > area.bottom() {
                break;
            }
            let row = RectF::new(area.x, y, area.w, 25.0);
            p.fill_rounded_rect(row, 7.0, theme.card_bg);
            icons::draw_icon(
                p,
                Icon::File,
                RectF::new(row.x + 8.0, row.y + 4.0, 16.0, 16.0),
                theme.subtext,
            );
            let label = path.file_name().and_then(|s| s.to_str()).unwrap_or("file");
            p.draw_text(
                RectF::new(row.x + 30.0, row.y + 3.0, row.w - 40.0, 19.0),
                label,
                11.5,
                FontWeight::Regular,
                theme.text,
                TextAlign::Left,
            );
            hits.push(HitRegion::new(row, Action::SearchOpenFile(path.clone())));
            y += 28.0;
        }

        // Web search fallback row
        let q = self.query.text.trim();
        if !q.is_empty() && y + 26.0 <= area.bottom() {
            let web_r = RectF::new(area.x, y, area.w, 26.0);
            p.fill_rounded_rect(web_r, 8.0, theme.card_bg);
            icons::draw_icon(
                p,
                Icon::Globe,
                RectF::new(web_r.x + 8.0, web_r.y + 5.0, 16.0, 16.0),
                theme.accent,
            );
            p.draw_text(
                RectF::new(web_r.x + 30.0, web_r.y + 4.0, web_r.w - 40.0, 18.0),
                &format!("{} \"{q}\"", i18n::t(lang, "search.web")),
                11.5,
                FontWeight::Medium,
                theme.text,
                TextAlign::Left,
            );
            hits.push(HitRegion::new(web_r, Action::SearchWeb(q.to_string())));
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
                self.selected_row = self.selected_row.saturating_sub(1);
                true
            }
            Key::Down => {
                if self.selected_row + 1 < self.filtered_indices.len() {
                    self.selected_row += 1;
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
            Key::SelectAll | Key::Escape => {
                self.query.clear();
                self.update_results();
                true
            }
            _ => false,
        }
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

    #[test]
    fn expr_calculator_handles_precedence_and_functions() {
        assert_eq!(eval_expr("2 + 3 * 4"), Some(14.0));
        assert_eq!(eval_expr("(2 + 3) * 4"), Some(20.0));
        assert_eq!(eval_expr("sqrt(144) + 2^3"), Some(20.0));
        assert_eq!(eval_expr("42"), None);
        assert_eq!(eval_expr("10 / 0"), None);
    }
}
