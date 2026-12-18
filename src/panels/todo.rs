//! Todo tab: task checklist with natural due dates, overdue highlights, and collapsible done list.

use chrono::Local;
use serde::{Deserialize, Serialize};

use crate::config::{self, Rgba, ThemeColors};
use crate::geometry::RectF;
use crate::i18n::{self, Lang};
use crate::panels::calendar::parse_reminder_text;
use crate::panels::clipboard::{copy_to_system_clipboard, read_system_clipboard_fast};
use crate::panels::{Key, Panel, PanelCtx, PanelId};
use crate::storage;
use crate::ui::hit::{Action, HitRegion};
use crate::ui::icons::{self, Icon};
use crate::ui::painter::{FontWeight, Painter, TextAlign};
use crate::ui::scroll::ScrollState;
use crate::ui::text_input::TextField;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TodoItem {
    pub title: String,
    pub due_date: Option<String>, // YYYY-MM-DD
    pub done: bool,
}

enum TodoDisplayRow {
    Active(usize),
    DoneHeader(usize),
    Done(usize),
}

pub struct TodoPanel {
    pub input: TextField,
    pub items: Vec<TodoItem>,
    pub show_done: bool,
    pub scroll: ScrollState,
}

impl Default for TodoPanel {
    fn default() -> Self {
        Self::new()
    }
}

impl TodoPanel {
    pub fn new() -> Self {
        let items: Vec<TodoItem> = storage::read_json(&config::data_dir().join("todo.json"));
        Self {
            input: TextField::new(),
            items,
            show_done: false,
            scroll: ScrollState::default(),
        }
    }

    fn save(&self) {
        let _ = storage::write_json_atomic(&config::data_dir().join("todo.json"), &self.items);
    }

    fn add_task(&mut self) -> bool {
        let raw = self.input.text.trim();
        if raw.is_empty() {
            return false;
        }
        let now = Local::now().naive_local();
        let (title, due_date) = if let Some((clean, dt)) = parse_reminder_text(raw, now, now.date())
        {
            (clean, Some(dt.date().format("%Y-%m-%d").to_string()))
        } else {
            (raw.to_string(), None)
        };
        self.items.insert(
            0,
            TodoItem {
                title,
                due_date,
                done: false,
            },
        );
        self.input.clear();
        self.scroll.reset();
        self.save();
        true
    }
}

impl Panel for TodoPanel {
    fn id(&self) -> PanelId {
        PanelId::Todo
    }

    fn on_open(&mut self, _ctx: &mut PanelCtx) {
        self.input.focused = true;
    }

    fn on_close(&mut self, _ctx: &mut PanelCtx) {
        self.input.focused = false;
        self.input.selected_all = false;
    }

    fn draw(
        &mut self,
        p: &mut Painter,
        area: RectF,
        theme: &ThemeColors,
        lang: Lang,
        hits: &mut Vec<HitRegion>,
    ) {
        let input_r = RectF::new(area.x, area.y, area.w, 32.0);
        p.fill_rounded_rect(input_r, 10.0, theme.card_bg);
        p.stroke_rounded_rect(
            input_r,
            10.0,
            1.0,
            if self.input.focused {
                theme.accent.scale_alpha(0.75)
            } else {
                theme.border
            },
        );
        icons::draw_icon(
            p,
            Icon::Plus,
            RectF::new(input_r.x + 10.0, input_r.y + 8.0, 16.0, 16.0),
            theme.accent,
        );
        let txt_r = RectF::new(input_r.x + 32.0, input_r.y + 4.0, input_r.w - 42.0, 24.0);
        if self.input.text.is_empty() {
            p.draw_text(
                txt_r,
                i18n::t(lang, "todo.placeholder"),
                11.5,
                FontWeight::Regular,
                theme.subtext,
                TextAlign::Left,
            );
        } else {
            if self.input.selected_all {
                p.fill_rounded_rect(
                    txt_r.inset_xy(0.0, 2.0),
                    4.0,
                    theme.accent.scale_alpha(0.26),
                );
            }
            p.draw_text(
                txt_r,
                &self.input.display_with_caret(),
                12.0,
                FontWeight::Medium,
                theme.text,
                TextAlign::Left,
            );
        }
        hits.push(HitRegion::new(input_r, Action::TodoFocusInput));

        let list_top = input_r.bottom() + 10.0;
        let list_area = RectF::new(
            area.x,
            list_top,
            area.w,
            (area.bottom() - list_top).max(0.0),
        );
        let today_str = Local::now().date_naive().format("%Y-%m-%d").to_string();

        let active_indices: Vec<usize> = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, t)| !t.done)
            .map(|(i, _)| i)
            .collect();
        let done_indices: Vec<usize> = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, t)| t.done)
            .map(|(i, _)| i)
            .collect();

        if active_indices.is_empty() && done_indices.is_empty() {
            self.scroll.set_bounds(0.0, list_area.h);
            p.draw_text(
                RectF::new(area.x, list_top + 36.0, area.w, 24.0),
                i18n::t(lang, "todo.empty"),
                12.0,
                FontWeight::Regular,
                theme.subtext,
                TextAlign::Center,
            );
            return;
        }

        let mut display_rows = Vec::with_capacity(self.items.len() + 1);
        for idx in active_indices {
            display_rows.push(TodoDisplayRow::Active(idx));
        }
        if !done_indices.is_empty() {
            display_rows.push(TodoDisplayRow::DoneHeader(done_indices.len()));
            if self.show_done {
                for idx in done_indices {
                    display_rows.push(TodoDisplayRow::Done(idx));
                }
            }
        }

        let stride = 30.0;
        let (first, visible) = self
            .scroll
            .list_window(display_rows.len(), stride, list_area.h);
        let has_bar = display_rows.len() > visible;
        let row_w = if has_bar { area.w - 8.0 } else { area.w };

        let mut y = list_top;
        for row_kind in display_rows.iter().skip(first).take(visible) {
            if y + 27.0 > area.bottom() + 1.0 {
                break;
            }
            match *row_kind {
                TodoDisplayRow::Active(idx) => {
                    let item = &self.items[idx];
                    let row = RectF::new(area.x, y, row_w, 27.0);
                    p.fill_rounded_rect(row, 8.0, theme.card_bg);
                    let chk = RectF::new(row.x + 8.0, row.y + 5.0, 17.0, 17.0);
                    p.stroke_rounded_rect(chk, 5.0, 1.4, theme.accent);
                    hits.push(HitRegion::new(
                        RectF::new(row.x, row.y, (row.w - 28.0).max(40.0), row.h),
                        Action::TodoToggle(idx),
                    ));

                    let overdue = item.due_date.as_ref().is_some_and(|d| d < &today_str);
                    let title_w = if item.due_date.is_some() {
                        (row.w - 138.0).max(40.0)
                    } else {
                        (row.w - 62.0).max(40.0)
                    };
                    p.draw_text(
                        RectF::new(row.x + 32.0, row.y + 4.0, title_w, 19.0),
                        &item.title,
                        12.0,
                        FontWeight::Medium,
                        theme.text,
                        TextAlign::Left,
                    );
                    if let Some(d) = &item.due_date {
                        let col = if overdue { theme.danger } else { theme.subtext };
                        let label = if overdue {
                            i18n::t(lang, "todo.overdue")
                        } else {
                            d.as_str()
                        };
                        p.draw_text(
                            RectF::new(row.right() - 102.0, row.y + 5.0, 74.0, 17.0),
                            label,
                            10.5,
                            FontWeight::SemiBold,
                            col,
                            TextAlign::Right,
                        );
                    }
                    let del_r = RectF::new(row.right() - 24.0, row.y + 3.0, 20.0, 20.0);
                    icons::draw_icon(p, Icon::Close, del_r.inset(4.0), theme.subtext);
                    hits.push(HitRegion::new(del_r, Action::TodoDelete(idx)));
                }
                TodoDisplayRow::DoneHeader(done_count) => {
                    let hdr_r = RectF::new(area.x, y + 2.0, row_w, 23.0);
                    p.fill_rounded_rect(hdr_r, 6.0, theme.card_bg.scale_alpha(0.6));
                    let chevron = if self.show_done { "▾" } else { "▸" };
                    p.draw_text(
                        RectF::new(hdr_r.x + 10.0, hdr_r.y + 2.0, hdr_r.w - 20.0, 19.0),
                        &format!(
                            "{chevron} {done_count} {}",
                            i18n::t(lang, "todo.done_group")
                        ),
                        11.0,
                        FontWeight::SemiBold,
                        theme.subtext,
                        TextAlign::Left,
                    );
                    hits.push(HitRegion::new(hdr_r, Action::TodoToggleCompletedGroup));
                }
                TodoDisplayRow::Done(idx) => {
                    let item = &self.items[idx];
                    let row = RectF::new(area.x, y + 1.0, row_w, 25.0);
                    p.fill_rounded_rect(row, 7.0, theme.card_bg.scale_alpha(0.55));
                    let chk = RectF::new(row.x + 8.0, row.y + 4.5, 16.0, 16.0);
                    p.fill_rounded_rect(chk, 4.0, theme.accent.scale_alpha(0.7));
                    icons::draw_icon(p, Icon::Check, chk.inset(2.0), Rgba(18, 18, 24, 255));
                    p.draw_text(
                        RectF::new(row.x + 30.0, row.y + 3.0, (row.w - 60.0).max(40.0), 19.0),
                        &item.title,
                        11.5,
                        FontWeight::Regular,
                        theme.subtext,
                        TextAlign::Left,
                    );
                    hits.push(HitRegion::new(
                        RectF::new(row.x, row.y, (row.w - 26.0).max(40.0), row.h),
                        Action::TodoToggle(idx),
                    ));
                    let del_r = RectF::new(row.right() - 22.0, row.y + 3.0, 18.0, 18.0);
                    icons::draw_icon(p, Icon::Close, del_r.inset(3.0), theme.subtext);
                    hits.push(HitRegion::new(del_r, Action::TodoDelete(idx)));
                }
            }
            y += stride;
        }
        self.scroll.draw_bar(p, list_area, theme.text);
    }

    fn on_action(&mut self, action: &Action, _ctx: &mut PanelCtx) -> bool {
        match action {
            Action::TodoFocusInput => {
                self.input.focused = true;
                true
            }
            Action::TodoToggle(idx) => {
                if let Some(item) = self.items.get_mut(*idx) {
                    item.done = !item.done;
                    self.save();
                }
                true
            }
            Action::TodoDelete(idx) => {
                if *idx < self.items.len() {
                    self.items.remove(*idx);
                    self.save();
                }
                true
            }
            Action::TodoToggleCompletedGroup => {
                self.show_done = !self.show_done;
                true
            }
            _ => false,
        }
    }

    fn on_char(&mut self, ch: char, _ctx: &mut PanelCtx) -> bool {
        self.input.insert_char(ch);
        true
    }

    fn on_key(&mut self, key: Key, _ctx: &mut PanelCtx) -> bool {
        match key {
            Key::Backspace => {
                self.input.backspace();
                true
            }
            Key::Delete => {
                self.input.delete();
                true
            }
            Key::Left => {
                self.input.move_left();
                true
            }
            Key::Right => {
                self.input.move_right();
                true
            }
            Key::Home => {
                self.input.home();
                true
            }
            Key::End => {
                self.input.end();
                true
            }
            Key::Paste => {
                if let Some(clip) = read_system_clipboard_fast() {
                    self.input.insert_str(&clip);
                    return true;
                }
                false
            }
            Key::Copy => {
                if !self.input.text.is_empty() {
                    copy_to_system_clipboard(&self.input.text);
                    return true;
                }
                false
            }
            Key::SelectAll => {
                self.input.select_all();
                true
            }
            Key::Escape => {
                self.input.clear();
                true
            }
            Key::Enter => self.add_task(),
            _ => false,
        }
    }

    fn on_wheel(&mut self, delta_y: f32) -> bool {
        self.scroll.scroll_by(delta_y)
    }

    fn wants_keyboard(&self) -> bool {
        self.input.focused
    }

    fn holds_open(&self) -> bool {
        self.input.focused && !self.input.text.is_empty()
    }
}
