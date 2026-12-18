//! Clipboard tab: 200-item history, pin/unpin, instant search filter, and non-blocking system clipboard I/O.

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use chrono::Local;
use serde::{Deserialize, Serialize};

use crate::config::{self, ThemeColors};
use crate::events::AppEvent;
use crate::geometry::RectF;
use crate::i18n::{self, Lang};
use crate::panels::{Key, Panel, PanelCtx, PanelId};
use crate::platform::desktop::command_exists;
use crate::storage;
use crate::ui::hit::{Action, HitRegion};
use crate::ui::icons::{self, Icon};
use crate::ui::painter::{FontWeight, Painter, TextAlign};
use crate::ui::scroll::ScrollState;
use crate::ui::text_input::TextField;

static LAST_CLIPBOARD: OnceLock<Mutex<Option<String>>> = OnceLock::new();

fn clipboard_cache() -> &'static Mutex<Option<String>> {
    LAST_CLIPBOARD.get_or_init(|| Mutex::new(None))
}

fn cache_clipboard(text: &str) {
    if let Ok(mut guard) = clipboard_cache().lock() {
        *guard = Some(text.to_string());
    }
}

fn cached_clipboard() -> Option<String> {
    clipboard_cache().lock().ok().and_then(|g| g.clone())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClipEntry {
    pub text: String,
    pub pinned: bool,
    pub timestamp: i64,
}

pub struct ClipboardPanel {
    pub entries: Vec<ClipEntry>,
    pub filter: TextField,
    pub scroll: ScrollState,
    last_copied: Option<(String, Instant)>,
}

impl Default for ClipboardPanel {
    fn default() -> Self {
        Self::new()
    }
}

impl ClipboardPanel {
    pub fn new() -> Self {
        let entries: Vec<ClipEntry> =
            storage::read_json(&config::data_dir().join("clipboard.json"));
        Self {
            entries,
            filter: TextField::new(),
            scroll: ScrollState::default(),
            last_copied: None,
        }
    }

    pub fn set_demo_data(&mut self) {
        let now = Local::now().timestamp();
        self.entries = vec![
            ClipEntry {
                text: "git push -u origin main".into(),
                pinned: true,
                timestamp: now - 120,
            },
            ClipEntry {
                text: "cargo clippy --all-targets -- -D warnings".into(),
                pinned: false,
                timestamp: now - 420,
            },
            ClipEntry {
                text: "https://github.com/umutderler66/linux-perch".into(),
                pinned: false,
                timestamp: now - 900,
            },
            ClipEntry {
                text: "xvfb-run -a -s \"-screen 0 1920x1080x24\" ./target/release/linux-perch --backend x11".into(),
                pinned: false,
                timestamp: now - 1800,
            },
        ];
    }

    pub fn push_clip(&mut self, text: String) {
        let clean = text.trim_end_matches('\0').to_string();
        if clean.trim().is_empty() {
            return;
        }
        cache_clipboard(&clean);
        let was_pinned = self
            .entries
            .iter()
            .find(|e| e.text == clean)
            .is_some_and(|e| e.pinned);
        self.entries.retain(|e| e.text != clean);
        self.entries.insert(
            0,
            ClipEntry {
                text: clean,
                pinned: was_pinned,
                timestamp: Local::now().timestamp(),
            },
        );
        self.sort_pinned_first();
        self.entries.truncate(200);
        self.save();
    }

    fn sort_pinned_first(&mut self) {
        self.entries
            .sort_by(|a, b| b.pinned.cmp(&a.pinned).then(b.timestamp.cmp(&a.timestamp)));
    }

    fn save(&self) {
        let _ =
            storage::write_json_atomic(&config::data_dir().join("clipboard.json"), &self.entries);
    }
}

impl Panel for ClipboardPanel {
    fn id(&self) -> PanelId {
        PanelId::Clipboard
    }

    fn on_open(&mut self, _ctx: &mut PanelCtx) {
        self.filter.focused = true;
    }

    fn on_close(&mut self, _ctx: &mut PanelCtx) {
        self.filter.focused = false;
        self.filter.selected_all = false;
    }

    fn draw(
        &mut self,
        p: &mut Painter,
        area: RectF,
        theme: &ThemeColors,
        lang: Lang,
        hits: &mut Vec<HitRegion>,
    ) {
        // Filter bar + Clear button
        let clr_w = 108.0;
        let filter_r = RectF::new(area.x, area.y, area.w - clr_w - 8.0, 30.0);
        p.fill_rounded_rect(filter_r, 9.0, theme.card_bg);
        p.stroke_rounded_rect(
            filter_r,
            9.0,
            1.0,
            if self.filter.focused {
                theme.accent.scale_alpha(0.7)
            } else {
                theme.border
            },
        );
        icons::draw_icon(
            p,
            Icon::Search,
            RectF::new(filter_r.x + 8.0, filter_r.y + 7.0, 15.0, 15.0),
            theme.subtext,
        );
        let txt_r = RectF::new(filter_r.x + 28.0, filter_r.y + 4.0, filter_r.w - 36.0, 22.0);
        if self.filter.text.is_empty() {
            p.draw_text(
                txt_r,
                i18n::t(lang, "clip.placeholder"),
                11.0,
                FontWeight::Regular,
                theme.subtext,
                TextAlign::Left,
            );
        } else {
            if self.filter.selected_all {
                p.fill_rounded_rect(
                    txt_r.inset_xy(0.0, 2.0),
                    4.0,
                    theme.accent.scale_alpha(0.26),
                );
            }
            p.draw_text(
                txt_r,
                &self.filter.display_with_caret(),
                11.5,
                FontWeight::Medium,
                theme.text,
                TextAlign::Left,
            );
        }
        hits.push(HitRegion::new(filter_r, Action::ClipboardFocusFilter));

        let clr_r = RectF::new(filter_r.right() + 8.0, area.y, clr_w, 30.0);
        p.fill_rounded_rect(clr_r, 9.0, theme.card_bg);
        p.draw_text(
            clr_r,
            i18n::t(lang, "clip.clear"),
            10.5,
            FontWeight::Medium,
            theme.subtext,
            TextAlign::Center,
        );
        hits.push(HitRegion::new(clr_r, Action::ClipboardClearUnpinned));

        let q = self.filter.text.trim().to_lowercase();
        let matches: Vec<(usize, &ClipEntry)> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| q.is_empty() || e.text.to_lowercase().contains(&q))
            .collect();

        let list_top = filter_r.bottom() + 10.0;
        let list_area = RectF::new(
            area.x,
            list_top,
            area.w,
            (area.bottom() - list_top).max(0.0),
        );

        if matches.is_empty() {
            self.scroll.set_bounds(0.0, list_area.h);
            icons::draw_icon(
                p,
                Icon::Clipboard,
                RectF::new(area.cx() - 16.0, area.cy() - 8.0, 32.0, 32.0),
                theme.subtext,
            );
            p.draw_text(
                RectF::new(area.x, area.cy() + 28.0, area.w, 20.0),
                i18n::t(lang, "clip.empty"),
                11.5,
                FontWeight::Regular,
                theme.subtext,
                TextAlign::Center,
            );
            return;
        }

        let stride = 34.0;
        let (first, visible) = self.scroll.list_window(matches.len(), stride, list_area.h);
        let has_bar = matches.len() > visible;
        let row_w = if has_bar { area.w - 8.0 } else { area.w };

        let mut y = list_top;
        for &(idx, item) in matches.iter().skip(first).take(visible) {
            if y + 30.0 > area.bottom() + 1.0 {
                break;
            }
            let row = RectF::new(area.x, y, row_w, 30.0);
            let recently_copied = self
                .last_copied
                .as_ref()
                .is_some_and(|(t, at)| t == &item.text && at.elapsed() < Duration::from_secs(3));
            p.fill_rounded_rect(
                row,
                8.0,
                if recently_copied {
                    theme.accent.scale_alpha(0.18)
                } else {
                    theme.card_bg
                },
            );
            if recently_copied || item.pinned {
                p.stroke_rounded_rect(
                    row,
                    8.0,
                    1.0,
                    if recently_copied {
                        theme.accent.scale_alpha(0.8)
                    } else {
                        theme.accent.scale_alpha(0.45)
                    },
                );
            }
            let one_line = item.text.replace('\n', " ");
            p.draw_text(
                RectF::new(row.x + 10.0, row.y + 5.0, (row.w - 68.0).max(40.0), 20.0),
                &one_line,
                11.5,
                FontWeight::Medium,
                theme.text,
                TextAlign::Left,
            );
            hits.push(HitRegion::new(
                RectF::new(row.x, row.y, (row.w - 54.0).max(40.0), row.h),
                Action::ClipboardSelect(idx),
            ));

            let pin_r = RectF::new(row.right() - 48.0, row.y + 5.0, 20.0, 20.0);
            icons::draw_icon(
                p,
                if recently_copied {
                    Icon::Check
                } else {
                    Icon::Pin
                },
                pin_r.inset(2.0),
                if recently_copied || item.pinned {
                    theme.accent
                } else {
                    theme.subtext
                },
            );
            hits.push(HitRegion::new(pin_r, Action::ClipboardTogglePin(idx)));

            let del_r = RectF::new(row.right() - 24.0, row.y + 5.0, 20.0, 20.0);
            icons::draw_icon(p, Icon::Close, del_r.inset(3.0), theme.subtext);
            hits.push(HitRegion::new(del_r, Action::ClipboardDelete(idx)));

            y += stride;
        }
        self.scroll.draw_bar(p, list_area, theme.text);
    }

    fn on_action(&mut self, action: &Action, _ctx: &mut PanelCtx) -> bool {
        match action {
            Action::ClipboardFocusFilter => {
                self.filter.focused = true;
                true
            }
            Action::ClipboardSelect(idx) => {
                if let Some(item) = self.entries.get(*idx) {
                    copy_to_system_clipboard(&item.text);
                    self.last_copied = Some((item.text.clone(), Instant::now()));
                }
                true
            }
            Action::ClipboardTogglePin(idx) => {
                if let Some(item) = self.entries.get_mut(*idx) {
                    item.pinned = !item.pinned;
                    self.sort_pinned_first();
                    self.save();
                }
                true
            }
            Action::ClipboardDelete(idx) => {
                if *idx < self.entries.len() {
                    self.entries.remove(*idx);
                    self.save();
                }
                true
            }
            Action::ClipboardClearUnpinned => {
                self.entries.retain(|e| e.pinned);
                self.scroll.reset();
                self.save();
                true
            }
            _ => false,
        }
    }

    fn on_event(&mut self, event: &AppEvent, _ctx: &mut PanelCtx) -> bool {
        if let AppEvent::ClipboardUpdated(text) = event {
            self.push_clip(text.clone());
            return true;
        }
        false
    }

    fn on_char(&mut self, ch: char, _ctx: &mut PanelCtx) -> bool {
        self.filter.insert_char(ch);
        self.scroll.reset();
        true
    }

    fn on_key(&mut self, key: Key, _ctx: &mut PanelCtx) -> bool {
        match key {
            Key::Backspace => {
                self.filter.backspace();
                self.scroll.reset();
                true
            }
            Key::Delete => {
                self.filter.delete();
                self.scroll.reset();
                true
            }
            Key::Left => {
                self.filter.move_left();
                true
            }
            Key::Right => {
                self.filter.move_right();
                true
            }
            Key::Home => {
                self.filter.home();
                true
            }
            Key::End => {
                self.filter.end();
                true
            }
            Key::Paste => {
                if let Some(clip) = read_system_clipboard_fast() {
                    self.filter.insert_str(&clip);
                    self.scroll.reset();
                    return true;
                }
                false
            }
            Key::Copy => {
                if !self.filter.text.is_empty() {
                    copy_to_system_clipboard(&self.filter.text);
                    return true;
                }
                false
            }
            Key::SelectAll => {
                self.filter.select_all();
                true
            }
            Key::Escape => {
                self.filter.clear();
                self.scroll.reset();
                true
            }
            _ => false,
        }
    }

    fn on_wheel(&mut self, delta_y: f32) -> bool {
        self.scroll.scroll_by(delta_y)
    }

    fn wants_keyboard(&self) -> bool {
        self.filter.focused
    }

    fn holds_open(&self) -> bool {
        self.filter.focused && !self.filter.text.is_empty()
    }
}

fn read_with_timeout(prog: &str, args: &[&str], timeout: Duration) -> Option<String> {
    let mut child = Command::new(prog)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return None;
                }
                let mut buf = Vec::new();
                if let Some(mut out) = child.stdout.take() {
                    let _ = out.read_to_end(&mut buf);
                }
                return Some(String::from_utf8_lossy(&buf).into_owned());
            }
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(4));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

fn read_clipboard_with_timeout(timeout: Duration) -> Option<String> {
    if std::env::var_os("WAYLAND_DISPLAY").is_some() && command_exists("wl-paste") {
        let res = read_with_timeout("wl-paste", &["--no-newline"], timeout);
        if let Some(ref s) = res {
            cache_clipboard(s);
        }
        return res;
    }
    if std::env::var_os("DISPLAY").is_some() {
        if command_exists("xclip") {
            let res = read_with_timeout("xclip", &["-o", "-selection", "clipboard"], timeout);
            if let Some(ref s) = res {
                cache_clipboard(s);
            }
            return res;
        }
        if command_exists("xsel") {
            let res = read_with_timeout("xsel", &["-ob"], timeout);
            if let Some(ref s) = res {
                cache_clipboard(s);
            }
            return res;
        }
    }
    None
}

pub fn read_system_clipboard() -> Option<String> {
    read_clipboard_with_timeout(Duration::from_millis(250))
}

/// Low-latency clipboard read for interactive Ctrl+V paste on the UI thread, falling back to cached text.
pub fn read_system_clipboard_fast() -> Option<String> {
    read_clipboard_with_timeout(Duration::from_millis(100)).or_else(cached_clipboard)
}

pub fn copy_to_system_clipboard(text: &str) {
    cache_clipboard(text);
    let payload = text.to_string();
    std::thread::Builder::new()
        .name("clip-copy".into())
        .spawn(move || {
            let run_pipe = |cmd: &str, args: &[&str]| -> bool {
                if !command_exists(cmd) {
                    return false;
                }
                if let Ok(mut child) = Command::new(cmd)
                    .args(args)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                {
                    if let Some(mut stdin) = child.stdin.take() {
                        let _ = stdin.write_all(payload.as_bytes());
                    }
                    let start = Instant::now();
                    while start.elapsed() < Duration::from_millis(1500) {
                        match child.try_wait() {
                            Ok(Some(_)) | Err(_) => break,
                            Ok(None) => std::thread::sleep(Duration::from_millis(15)),
                        }
                    }
                    return true;
                }
                false
            };
            if std::env::var_os("WAYLAND_DISPLAY").is_some() && run_pipe("wl-copy", &[]) {
                return;
            }
            if std::env::var_os("DISPLAY").is_some() {
                if run_pipe("xclip", &["-selection", "clipboard"]) {
                    return;
                }
                let _ = run_pipe("xsel", &["-ib"]);
            }
        })
        .ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_scrolls_and_filters_turkish_unicode() {
        let mut p = ClipboardPanel::new();
        p.entries.clear();
        for i in 0..12 {
            p.entries.push(ClipEntry {
                text: format!("Öğe {i} Şifre"),
                pinned: i == 0,
                timestamp: 1000 + i as i64,
            });
        }
        let mut painter = Painter::new(540, 220, 1.0);
        let mut hits = Vec::new();
        p.draw(
            &mut painter,
            RectF::new(0.0, 0.0, 520.0, 200.0),
            &ThemeColors::preset("midnight"),
            Lang::Tr,
            &mut hits,
        );
        assert!(p.on_wheel(68.0));
        assert!(p.scroll.offset > 0.0);

        p.filter.set_text("şifre");
        hits.clear();
        p.draw(
            &mut painter,
            RectF::new(0.0, 0.0, 520.0, 200.0),
            &ThemeColors::preset("midnight"),
            Lang::Tr,
            &mut hits,
        );
        assert!(
            hits.iter()
                .any(|h| matches!(h.action, Action::ClipboardSelect(_)))
        );
    }
}
