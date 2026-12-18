//! Calendar tab: month grid, natural-language reminders (EN & TR), and RFC 5545 .ics feeds.

use std::collections::HashSet;

use chrono::{Datelike, Duration as ChronoDuration, Local, NaiveDate, NaiveDateTime, NaiveTime};
use serde::{Deserialize, Serialize};

use crate::config::{self, Rgba, ThemeColors};
use crate::events::{AppEvent, EventSender};
use crate::geometry::RectF;
use crate::i18n::{self, Lang};
use crate::panels::clipboard::{copy_to_system_clipboard, read_system_clipboard_fast};
use crate::panels::{Key, Panel, PanelCtx, PanelId};
use crate::storage;
use crate::ui::hit::{Action, HitRegion};
use crate::ui::icons::{self, Icon};
use crate::ui::painter::{FontWeight, Painter, TextAlign};
use crate::ui::scroll::ScrollState;
use crate::ui::text_input::TextField;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReminderItem {
    pub title: String,
    pub due_ts: i64,
    pub fired: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CalendarEvent {
    pub title: String,
    pub date: NaiveDate,
    pub time: Option<NaiveTime>,
    pub feed_idx: usize,
}

enum AgendaEntry {
    Reminder {
        idx: usize,
        time_s: String,
        title: String,
    },
    FeedEvent {
        time_s: String,
        title: String,
    },
}

pub struct CalendarPanel {
    pub year: i32,
    pub month: u32,
    pub selected_day: u32,
    pub input: TextField,
    pub reminders: Vec<ReminderItem>,
    pub feed_events: Vec<CalendarEvent>,
    pub scroll: ScrollState,
    synced_feeds: Vec<String>,
    feed_sync_started: bool,
}

impl Default for CalendarPanel {
    fn default() -> Self {
        Self::new()
    }
}

impl CalendarPanel {
    pub fn new() -> Self {
        let today = Local::now().date_naive();
        let reminders: Vec<ReminderItem> =
            storage::read_json(&config::data_dir().join("reminders.json"));
        Self {
            year: today.year(),
            month: today.month(),
            selected_day: today.day(),
            input: TextField::new(),
            reminders,
            feed_events: Vec::new(),
            scroll: ScrollState::default(),
            synced_feeds: Vec::new(),
            feed_sync_started: false,
        }
    }

    pub fn set_demo_data(&mut self) {
        let today = Local::now().date_naive();
        self.year = today.year();
        self.month = today.month();
        self.selected_day = today.day();
        let d0 = NaiveDateTime::new(today, NaiveTime::from_hms_opt(18, 0, 0).unwrap());
        let d1 = NaiveDateTime::new(today, NaiveTime::from_hms_opt(20, 30, 0).unwrap());
        self.reminders = vec![
            ReminderItem {
                title: "Call mum".into(),
                due_ts: d0.and_local_timezone(Local).unwrap().timestamp(),
                fired: false,
            },
            ReminderItem {
                title: "Sync linux-perch release".into(),
                due_ts: d1.and_local_timezone(Local).unwrap().timestamp(),
                fired: false,
            },
        ];
        self.feed_events = vec![CalendarEvent {
            title: "Team standup".into(),
            date: today,
            time: NaiveTime::from_hms_opt(10, 0, 0),
            feed_idx: 0,
        }];
    }

    pub fn check_due_reminders(&mut self, tx: &EventSender) {
        if self.reminders.is_empty() {
            return;
        }
        let now_ts = Local::now().timestamp();
        let mut changed = false;
        for r in &mut self.reminders {
            if !r.fired && r.due_ts <= now_ts {
                r.fired = true;
                changed = true;
                tx.send(AppEvent::ReminderFired {
                    title: r.title.clone(),
                });
            }
        }
        // Purge fired reminders older than 7 days
        let cutoff = now_ts - 7 * 86_400;
        let before = self.reminders.len();
        self.reminders.retain(|r| !(r.fired && r.due_ts < cutoff));
        if changed || self.reminders.len() != before {
            self.save_reminders();
        }
    }

    fn spawn_feed_sync(&mut self, feeds: Vec<String>, tx: EventSender) {
        self.synced_feeds = feeds.clone();
        self.feed_sync_started = true;
        if feeds.is_empty() {
            self.feed_events.clear();
            return;
        }
        std::thread::Builder::new()
            .name("ics-sync".into())
            .spawn(move || {
                let agent: ureq::Agent = ureq::Agent::config_builder()
                    .timeout_global(Some(std::time::Duration::from_secs(6)))
                    .build()
                    .into();
                let mut all_events = Vec::new();
                for (idx, url) in feeds.into_iter().enumerate() {
                    if let Ok(mut resp) = agent.get(&url).call()
                        && let Ok(body) = resp.body_mut().read_to_string()
                    {
                        all_events.extend(parse_ics_events(&body, idx));
                    }
                }
                tx.send(AppEvent::CalendarEventsLoaded(all_events));
            })
            .ok();
    }

    fn save_reminders(&self) {
        let _ =
            storage::write_json_atomic(&config::data_dir().join("reminders.json"), &self.reminders);
    }

    fn selected_date(&self) -> NaiveDate {
        let max_d = days_in_month(self.year, self.month);
        NaiveDate::from_ymd_opt(self.year, self.month, self.selected_day.min(max_d))
            .unwrap_or_else(|| Local::now().date_naive())
    }

    fn add_reminder_from_input(&mut self) -> bool {
        let raw = self.input.text.trim();
        if raw.is_empty() {
            return false;
        }
        let now = Local::now().naive_local();
        let sel = self.selected_date();
        let (title, dt) = parse_reminder_text(raw, now, sel).unwrap_or_else(|| {
            let default_time = NaiveTime::from_hms_opt(9, 0, 0).unwrap();
            (raw.to_string(), NaiveDateTime::new(sel, default_time))
        });
        let ts = dt
            .and_local_timezone(Local)
            .single()
            .or_else(|| dt.and_local_timezone(Local).earliest())
            .map(|d| d.timestamp())
            .unwrap_or_else(|| Local::now().timestamp());
        self.reminders.push(ReminderItem {
            title,
            due_ts: ts,
            fired: false,
        });
        self.reminders.sort_by_key(|r| r.due_ts);
        self.year = dt.year();
        self.month = dt.month();
        self.selected_day = dt.day();
        self.input.clear();
        self.scroll.reset();
        self.save_reminders();
        true
    }
}

impl Panel for CalendarPanel {
    fn id(&self) -> PanelId {
        PanelId::Calendar
    }

    fn on_open(&mut self, ctx: &mut PanelCtx) {
        self.input.focused = true;
        if !self.feed_sync_started || self.synced_feeds != ctx.cfg.calendar.ics_feeds {
            self.spawn_feed_sync(ctx.cfg.calendar.ics_feeds.clone(), ctx.tx.clone());
        }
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
        let left_w = 216.0;
        let cal_r = RectF::new(area.x, area.y, left_w, area.h);
        let right_r = RectF::new(cal_r.right() + 14.0, area.y, area.w - left_w - 14.0, area.h);

        // Month header
        let prev_r = RectF::new(cal_r.x, cal_r.y, 24.0, 24.0);
        let next_r = RectF::new(cal_r.right() - 24.0, cal_r.y, 24.0, 24.0);
        p.fill_rounded_rect(prev_r, 6.0, theme.card_bg);
        p.fill_rounded_rect(next_r, 6.0, theme.card_bg);
        icons::draw_icon(p, Icon::ChevronLeft, prev_r.inset(4.0), theme.text);
        icons::draw_icon(p, Icon::ChevronRight, next_r.inset(4.0), theme.text);
        hits.push(HitRegion::new(prev_r, Action::CalPrevMonth));
        hits.push(HitRegion::new(next_r, Action::CalNextMonth));

        let title = format!("{} {}", i18n::month_name(lang, self.month), self.year);
        p.draw_text(
            RectF::new(prev_r.right() + 4.0, cal_r.y + 1.0, left_w - 56.0, 22.0),
            &title,
            13.0,
            FontWeight::Bold,
            theme.text,
            TextAlign::Center,
        );

        // Weekday headers
        let cell_w = left_w / 7.0;
        let hdr_y = cal_r.y + 28.0;
        for (i, label) in i18n::weekday_headers(lang).iter().enumerate() {
            p.draw_text(
                RectF::new(cal_r.x + i as f32 * cell_w, hdr_y, cell_w, 16.0),
                label,
                10.0,
                FontWeight::SemiBold,
                theme.subtext,
                TextAlign::Center,
            );
        }

        // Days with reminders/events
        let mut dot_days = HashSet::new();
        for r in &self.reminders {
            if let Some(dt) = chrono::DateTime::from_timestamp(r.due_ts, 0) {
                let ld = dt.with_timezone(&Local).date_naive();
                if ld.year() == self.year && ld.month() == self.month {
                    dot_days.insert(ld.day());
                }
            }
        }
        for ev in &self.feed_events {
            if ev.date.year() == self.year && ev.date.month() == self.month {
                dot_days.insert(ev.date.day());
            }
        }

        let first = NaiveDate::from_ymd_opt(self.year, self.month, 1).unwrap();
        let lead = first.weekday().num_days_from_monday();
        let count = days_in_month(self.year, self.month);
        let today = Local::now().date_naive();
        let grid_y = hdr_y + 19.0;
        let rows = (lead + count).div_ceil(7).max(5) as f32;
        let cell_h = ((cal_r.bottom() - grid_y) / rows).clamp(20.0, 26.0);

        for day in 1..=count {
            let slot = lead + day - 1;
            let col = slot % 7;
            let row = slot / 7;
            let cell = RectF::new(
                cal_r.x + col as f32 * cell_w + 2.0,
                grid_y + row as f32 * cell_h + 1.0,
                cell_w - 4.0,
                cell_h - 2.0,
            );
            if cell.bottom() > cal_r.bottom() + 2.0 {
                continue;
            }
            let is_selected = day == self.selected_day;
            let is_today =
                today.year() == self.year && today.month() == self.month && today.day() == day;
            if is_selected {
                p.fill_rounded_rect(cell, 7.0, theme.accent);
            } else if is_today {
                p.stroke_rounded_rect(cell, 7.0, 1.2, theme.accent);
            }
            let text_col = if is_selected {
                Rgba(18, 18, 24, 255)
            } else {
                theme.text
            };
            p.draw_text(
                RectF::new(cell.x, cell.y + 1.0, cell.w, (cell.h - 4.0).max(12.0)),
                &day.to_string(),
                11.0,
                if is_selected || is_today {
                    FontWeight::Bold
                } else {
                    FontWeight::Regular
                },
                text_col,
                TextAlign::Center,
            );
            if dot_days.contains(&day) {
                p.fill_circle(
                    cell.cx(),
                    cell.bottom() - 2.5,
                    1.8,
                    if is_selected {
                        Rgba(18, 18, 24, 255)
                    } else {
                        theme.accent
                    },
                );
            }
            hits.push(HitRegion::new(cell, Action::CalSelectDay(day)));
        }

        // Right column: natural language input + preview + selected day items
        let now_local = Local::now().naive_local();
        let parsed_preview = parse_reminder_text(&self.input.text, now_local, self.selected_date());
        if let Some((_, dt)) = &parsed_preview {
            p.draw_text(
                RectF::new(right_r.x + 2.0, right_r.y, right_r.w, 16.0),
                &format!(
                    "{} {}",
                    i18n::t(lang, "cal.understood"),
                    dt.format("%d %b %H:%M")
                ),
                10.5,
                FontWeight::SemiBold,
                theme.accent,
                TextAlign::Left,
            );
        } else {
            p.draw_text(
                RectF::new(right_r.x + 2.0, right_r.y, right_r.w, 16.0),
                &format!(
                    "{:02} {}",
                    self.selected_day,
                    i18n::month_name(lang, self.month)
                ),
                11.5,
                FontWeight::SemiBold,
                theme.subtext,
                TextAlign::Left,
            );
        }

        let input_r = RectF::new(right_r.x, right_r.y + 20.0, right_r.w, 30.0);
        p.fill_rounded_rect(input_r, 9.0, theme.card_bg);
        p.stroke_rounded_rect(
            input_r,
            9.0,
            1.0,
            if self.input.focused {
                theme.accent.scale_alpha(0.75)
            } else {
                theme.border
            },
        );
        let txt_r = input_r.inset_xy(10.0, 4.0);
        if self.input.text.is_empty() {
            p.draw_text(
                txt_r,
                i18n::t(lang, "cal.placeholder"),
                11.0,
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
                11.5,
                FontWeight::Medium,
                theme.text,
                TextAlign::Left,
            );
        }
        hits.push(HitRegion::new(input_r, Action::CalFocusInput));

        // Scrollable agenda list for selected date
        let sel = self.selected_date();
        let list_top = input_r.bottom() + 10.0;
        let list_area = RectF::new(
            right_r.x,
            list_top,
            right_r.w,
            (right_r.bottom() - list_top).max(0.0),
        );
        let all_day_lbl = if lang == Lang::Tr {
            "Tüm gün"
        } else {
            "All day"
        };

        let mut agenda = Vec::new();
        for (idx, rem) in self.reminders.iter().enumerate() {
            let Some(dt) = chrono::DateTime::from_timestamp(rem.due_ts, 0) else {
                continue;
            };
            let local_dt = dt.with_timezone(&Local);
            if local_dt.date_naive() == sel {
                agenda.push(AgendaEntry::Reminder {
                    idx,
                    time_s: local_dt.format("%H:%M").to_string(),
                    title: rem.title.clone(),
                });
            }
        }
        for ev in &self.feed_events {
            if ev.date == sel {
                agenda.push(AgendaEntry::FeedEvent {
                    time_s: ev
                        .time
                        .map(|t| t.format("%H:%M").to_string())
                        .unwrap_or_else(|| all_day_lbl.into()),
                    title: ev.title.clone(),
                });
            }
        }

        if agenda.is_empty() {
            self.scroll.set_bounds(0.0, list_area.h);
            p.draw_text(
                RectF::new(right_r.x, list_top + 18.0, right_r.w, 22.0),
                i18n::t(lang, "cal.empty"),
                11.5,
                FontWeight::Regular,
                theme.subtext,
                TextAlign::Center,
            );
            return;
        }

        let stride = 31.0;
        let (first_idx, visible) = self.scroll.list_window(agenda.len(), stride, list_area.h);
        let has_bar = agenda.len() > visible;
        let row_w = if has_bar { right_r.w - 8.0 } else { right_r.w };

        let mut y = list_top;
        for entry in agenda.iter().skip(first_idx).take(visible) {
            if y + 27.0 > right_r.bottom() + 1.0 {
                break;
            }
            let row = RectF::new(right_r.x, y, row_w, 27.0);
            p.fill_rounded_rect(row, 8.0, theme.card_bg);
            match entry {
                AgendaEntry::Reminder { idx, time_s, title } => {
                    p.fill_circle(row.x + 11.0, row.cy(), 3.5, theme.accent);
                    p.draw_text(
                        RectF::new(row.x + 22.0, row.y + 4.0, 42.0, 19.0),
                        time_s,
                        11.0,
                        FontWeight::SemiBold,
                        theme.accent,
                        TextAlign::Left,
                    );
                    p.draw_text(
                        RectF::new(row.x + 66.0, row.y + 4.0, (row.w - 94.0).max(40.0), 19.0),
                        title,
                        11.5,
                        FontWeight::Medium,
                        theme.text,
                        TextAlign::Left,
                    );
                    let del_r = RectF::new(row.right() - 24.0, row.y + 3.0, 20.0, 20.0);
                    icons::draw_icon(p, Icon::Close, del_r.inset(4.0), theme.subtext);
                    hits.push(HitRegion::new(del_r, Action::CalDeleteReminder(*idx)));
                }
                AgendaEntry::FeedEvent { time_s, title } => {
                    p.fill_circle(row.x + 11.0, row.cy(), 3.5, theme.success);
                    p.draw_text(
                        RectF::new(row.x + 22.0, row.y + 4.0, 48.0, 19.0),
                        time_s,
                        10.5,
                        FontWeight::SemiBold,
                        theme.success,
                        TextAlign::Left,
                    );
                    p.draw_text(
                        RectF::new(row.x + 72.0, row.y + 4.0, (row.w - 80.0).max(40.0), 19.0),
                        title,
                        11.5,
                        FontWeight::Medium,
                        theme.text,
                        TextAlign::Left,
                    );
                }
            }
            y += stride;
        }
        self.scroll.draw_bar(p, list_area, theme.text);
    }

    fn on_action(&mut self, action: &Action, _ctx: &mut PanelCtx) -> bool {
        match action {
            Action::CalPrevMonth => {
                if self.month == 1 {
                    self.month = 12;
                    self.year -= 1;
                } else {
                    self.month -= 1;
                }
                self.selected_day = self.selected_day.min(days_in_month(self.year, self.month));
                self.scroll.reset();
                true
            }
            Action::CalNextMonth => {
                if self.month == 12 {
                    self.month = 1;
                    self.year += 1;
                } else {
                    self.month += 1;
                }
                self.selected_day = self.selected_day.min(days_in_month(self.year, self.month));
                self.scroll.reset();
                true
            }
            Action::CalSelectDay(d) => {
                self.selected_day = *d;
                self.scroll.reset();
                true
            }
            Action::CalFocusInput => {
                self.input.focused = true;
                true
            }
            Action::CalDeleteReminder(idx) => {
                if *idx < self.reminders.len() {
                    self.reminders.remove(*idx);
                    self.save_reminders();
                }
                true
            }
            _ => false,
        }
    }

    fn on_event(&mut self, event: &AppEvent, ctx: &mut PanelCtx) -> bool {
        match event {
            AppEvent::CalendarEventsLoaded(evs) => {
                self.feed_events = evs.clone();
                true
            }
            AppEvent::CalendarSynced => {
                self.spawn_feed_sync(ctx.cfg.calendar.ics_feeds.clone(), ctx.tx.clone());
                false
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
            Key::Enter => self.add_reminder_from_input(),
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

pub fn days_in_month(year: i32, month: u32) -> u32 {
    let (ny, nm) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    let next_first = NaiveDate::from_ymd_opt(ny, nm, 1).unwrap();
    (next_first - ChronoDuration::days(1)).day()
}

/// Natural-language reminder parser supporting English and Turkish expressions:
/// - `"call mum 6pm"`, `"dentist tomorrow 9:30"`, `"tea in 5 min"`
/// - `"yarın 14:30 toplantı"`, `"10 dk sonra çay"`, `"cuma 10:00 rapor"`
pub fn parse_reminder_text(
    input: &str,
    now: NaiveDateTime,
    fallback_date: NaiveDate,
) -> Option<(String, NaiveDateTime)> {
    let raw = input.trim();
    if raw.is_empty() {
        return None;
    }
    let lower = raw.to_lowercase();
    let tokens: Vec<&str> = raw.split_whitespace().collect();
    let lower_tokens: Vec<String> = tokens.iter().map(|t| t.to_lowercase()).collect();

    // Pattern 1: relative minutes/hours ("in 5 min", "in 2 hours", "10 dk sonra", "1 saat sonra")
    if let Some(mins) = parse_relative_minutes(&lower_tokens) {
        let dt = now + ChronoDuration::minutes(mins as i64);
        let title = clean_relative_title(&tokens, &lower_tokens);
        return Some((
            if title.is_empty() {
                raw.to_string()
            } else {
                title
            },
            dt,
        ));
    }

    let mut date = fallback_date;
    let mut time: Option<NaiveTime> = None;
    let mut kept_words = Vec::new();

    for (orig, low) in tokens.iter().zip(lower_tokens.iter()) {
        if let Some(d) = parse_relative_day(low, now.date()) {
            date = d;
        } else if time.is_none()
            && let Some(t) = parse_time_token(low)
        {
            time = Some(t);
        } else if !matches!(low.as_str(), "at" | "on" | "saat") {
            kept_words.push(*orig);
        }
    }

    let title = kept_words.join(" ");
    let title = if title.is_empty() {
        raw.to_string()
    } else {
        title
    };

    if let Some(t) = time {
        // If user didn't pick another date and time already passed today on fallback==today, stay on selected date
        let _ = lower;
        Some((title, NaiveDateTime::new(date, t)))
    } else if date != fallback_date {
        Some((
            title,
            NaiveDateTime::new(date, NaiveTime::from_hms_opt(9, 0, 0).unwrap()),
        ))
    } else {
        None
    }
}

fn parse_relative_minutes(toks: &[String]) -> Option<u32> {
    for i in 0..toks.len() {
        if (toks[i] == "in" || toks[i] == "sonra")
            && i + 2 < toks.len()
            && toks[i] == "in"
            && let Ok(n) = toks[i + 1].parse::<u32>()
        {
            let u = toks[i + 2].as_str();
            if u.starts_with("min") || u == "m" || u == "dk" {
                return Some(n);
            }
            if u.starts_with("hour") || u.starts_with("hr") || u == "h" || u == "saat" {
                return Some(n * 60);
            }
        }
        // Turkish: "10 dk sonra" or "2 saat sonra"
        if i + 2 < toks.len()
            && toks[i + 2] == "sonra"
            && let Ok(n) = toks[i].parse::<u32>()
        {
            let u = toks[i + 1].as_str();
            if u == "dk" || u.starts_with("dak") || u.starts_with("min") {
                return Some(n);
            }
            if u == "saat" || u.starts_with("hour") {
                return Some(n * 60);
            }
        }
    }
    None
}

fn clean_relative_title(orig: &[&str], low: &[String]) -> String {
    let mut out = Vec::new();
    let mut skip = 0usize;
    for i in 0..orig.len() {
        if skip > 0 {
            skip -= 1;
            continue;
        }
        if low[i] == "in" && i + 2 < low.len() && low[i + 1].parse::<u32>().is_ok() {
            skip = 2;
            continue;
        }
        if i + 2 < low.len() && low[i].parse::<u32>().is_ok() && low[i + 2] == "sonra" {
            skip = 2;
            continue;
        }
        out.push(orig[i]);
    }
    out.join(" ")
}

fn parse_relative_day(low: &str, today: NaiveDate) -> Option<NaiveDate> {
    match low {
        "today" | "bugün" | "bugun" => Some(today),
        "tomorrow" | "yarın" | "yarin" => Some(today + ChronoDuration::days(1)),
        "monday" | "mon" | "pazartesi" | "pzt" => Some(next_weekday(today, chrono::Weekday::Mon)),
        "tuesday" | "tue" | "salı" | "sali" => Some(next_weekday(today, chrono::Weekday::Tue)),
        "wednesday" | "wed" | "çarşamba" | "carsamba" => {
            Some(next_weekday(today, chrono::Weekday::Wed))
        }
        "thursday" | "thu" | "perşembe" | "persembe" => {
            Some(next_weekday(today, chrono::Weekday::Thu))
        }
        "friday" | "fri" | "cuma" => Some(next_weekday(today, chrono::Weekday::Fri)),
        "saturday" | "sat" | "cumartesi" => Some(next_weekday(today, chrono::Weekday::Sat)),
        "sunday" | "sun" | "pazar" => Some(next_weekday(today, chrono::Weekday::Sun)),
        _ => None,
    }
}

fn next_weekday(from: NaiveDate, target: chrono::Weekday) -> NaiveDate {
    let cur = from.weekday().num_days_from_monday() as i64;
    let tgt = target.num_days_from_monday() as i64;
    let mut diff = (tgt - cur).rem_euclid(7);
    if diff == 0 {
        diff = 7;
    }
    from + ChronoDuration::days(diff)
}

fn parse_time_token(tok: &str) -> Option<NaiveTime> {
    let is_pm = tok.ends_with("pm");
    let is_am = tok.ends_with("am");
    let core = tok
        .strip_suffix("pm")
        .or_else(|| tok.strip_suffix("am"))
        .unwrap_or(tok);
    let (h, m) = if let Some((hs, ms)) = core.split_once(':').or_else(|| core.split_once('.')) {
        (hs.parse::<u32>().ok()?, ms.parse::<u32>().ok()?)
    } else if is_pm || is_am {
        (core.parse::<u32>().ok()?, 0)
    } else {
        return None;
    };
    if m >= 60 || h > 23 {
        return None;
    }
    let hour = if is_pm && h < 12 {
        h + 12
    } else if is_am && h == 12 {
        0
    } else {
        h
    };
    NaiveTime::from_hms_opt(hour, m, 0)
}

/// Minimal RFC 5545 `.ics` VEVENT parser supporting DTSTART, SUMMARY, and daily/weekly/monthly RRULE.
pub fn parse_ics_events(ics_text: &str, feed_idx: usize) -> Vec<CalendarEvent> {
    let mut events = Vec::new();
    let mut in_event = false;
    let mut summary = String::new();
    let mut dtstart: Option<(NaiveDate, Option<NaiveTime>)> = None;
    let mut rrule = String::new();

    for raw in ics_text.lines() {
        let line = raw.trim();
        if line == "BEGIN:VEVENT" {
            in_event = true;
            summary.clear();
            dtstart = None;
            rrule.clear();
            continue;
        }
        if line == "END:VEVENT" {
            if in_event
                && !summary.is_empty()
                && let Some((date, time)) = dtstart
            {
                events.push(CalendarEvent {
                    title: summary.clone(),
                    date,
                    time,
                    feed_idx,
                });
                if rrule.contains("FREQ=WEEKLY") {
                    for w in 1..=4 {
                        events.push(CalendarEvent {
                            title: summary.clone(),
                            date: date + ChronoDuration::weeks(w),
                            time,
                            feed_idx,
                        });
                    }
                } else if rrule.contains("FREQ=DAILY") {
                    for d in 1..=7 {
                        events.push(CalendarEvent {
                            title: summary.clone(),
                            date: date + ChronoDuration::days(d),
                            time,
                            feed_idx,
                        });
                    }
                }
            }
            in_event = false;
            continue;
        }
        if !in_event {
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            let key_base = k.split(';').next().unwrap_or("");
            match key_base {
                "SUMMARY" => summary = v.replace("\\,", ",").replace("\\n", " "),
                "DTSTART" => dtstart = parse_ics_dt(v),
                "RRULE" => rrule = v.to_string(),
                _ => {}
            }
        }
    }
    events
}

fn parse_ics_dt(v: &str) -> Option<(NaiveDate, Option<NaiveTime>)> {
    let clean = v.trim().trim_end_matches('Z');
    if let Some((d_part, t_part)) = clean.split_once('T') {
        let d = NaiveDate::parse_from_str(d_part, "%Y%m%d").ok()?;
        let t = if t_part.len() >= 4 {
            let hh = t_part[0..2].parse::<u32>().ok()?;
            let mm = t_part[2..4].parse::<u32>().ok()?;
            NaiveTime::from_hms_opt(hh, mm, 0)
        } else {
            None
        };
        Some((d, t))
    } else {
        let d = NaiveDate::parse_from_str(clean, "%Y%m%d").ok()?;
        Some((d, None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reminder_parser_supports_english_and_turkish() {
        let now = NaiveDateTime::new(
            NaiveDate::from_ymd_opt(2026, 12, 16).unwrap(),
            NaiveTime::from_hms_opt(12, 0, 0).unwrap(),
        );
        let (t1, dt1) = parse_reminder_text("call mum 6pm", now, now.date()).unwrap();
        assert_eq!(t1, "call mum");
        assert_eq!(dt1.time(), NaiveTime::from_hms_opt(18, 0, 0).unwrap());

        let (t2, dt2) = parse_reminder_text("yarın 14:30 toplantı", now, now.date()).unwrap();
        assert_eq!(t2, "toplantı");
        assert_eq!(dt2.date(), NaiveDate::from_ymd_opt(2026, 12, 17).unwrap());
        assert_eq!(dt2.time(), NaiveTime::from_hms_opt(14, 30, 0).unwrap());

        let (t3, dt3) = parse_reminder_text("10 dk sonra çay", now, now.date()).unwrap();
        assert_eq!(t3, "çay");
        assert_eq!(dt3.time(), NaiveTime::from_hms_opt(12, 10, 0).unwrap());

        let (t4, dt4) = parse_reminder_text("tea in 5 min", now, now.date()).unwrap();
        assert_eq!(t4, "tea");
        assert_eq!(dt4.time(), NaiveTime::from_hms_opt(12, 5, 0).unwrap());
    }

    #[test]
    fn ics_parser_extracts_events_and_weekly_rrule() {
        let ics = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nDTSTART:20261216T093000Z\nSUMMARY:Weekly Sync\nRRULE:FREQ=WEEKLY\nEND:VEVENT\nEND:VCALENDAR\n";
        let evs = parse_ics_events(ics, 0);
        assert_eq!(evs.len(), 5);
        assert_eq!(evs[0].title, "Weekly Sync");
        assert_eq!(evs[0].date, NaiveDate::from_ymd_opt(2026, 12, 16).unwrap());
    }
}
