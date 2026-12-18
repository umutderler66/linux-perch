//! Screen Time tab: privacy-first local active app duration tracker (14-day retention, batched disk writes).

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use chrono::{Duration as ChronoDuration, Local};
use serde::{Deserialize, Serialize};

use crate::config::{self, Rgba, ThemeColors};
use crate::events::AppEvent;
use crate::geometry::RectF;
use crate::i18n::{self, Lang};
use crate::panels::{Panel, PanelCtx, PanelId};
use crate::storage;
use crate::ui::hit::{Action, HitRegion};
use crate::ui::icons::{self, Icon};
use crate::ui::painter::{FontWeight, Painter, TextAlign};
use crate::ui::scroll::ScrollState;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct ScreenTimeStore {
    /// Map of `YYYY-MM-DD` -> (`app_name` -> `seconds`)
    days: BTreeMap<String, BTreeMap<String, u64>>,
}

pub struct ScreenTimePanel {
    store: ScreenTimeStore,
    pub show_week: bool,
    pub scroll: ScrollState,
    dirty: bool,
    last_flush: Instant,
}

impl Default for ScreenTimePanel {
    fn default() -> Self {
        Self::new()
    }
}

impl ScreenTimePanel {
    pub fn new() -> Self {
        let store: ScreenTimeStore =
            storage::read_json(&config::data_dir().join("screentime.json"));
        Self {
            store,
            show_week: false,
            scroll: ScrollState::default(),
            dirty: false,
            last_flush: Instant::now(),
        }
    }

    pub fn record_seconds(&mut self, app_name: &str, secs: u64) {
        let clean = app_name.trim();
        if clean.is_empty() || secs == 0 {
            return;
        }
        let today = Local::now().date_naive().format("%Y-%m-%d").to_string();
        let day_map = self.store.days.entry(today).or_default();
        *day_map.entry(clean.to_string()).or_insert(0) += secs;

        let cutoff = (Local::now().date_naive() - ChronoDuration::days(14))
            .format("%Y-%m-%d")
            .to_string();
        self.store.days.retain(|d, _| d >= &cutoff);
        self.dirty = true;
    }

    pub fn flush_if_due(&mut self, force: bool) {
        if !self.dirty {
            return;
        }
        if force || self.last_flush.elapsed() >= Duration::from_secs(30) {
            let _ = storage::write_json_atomic(
                &config::data_dir().join("screentime.json"),
                &self.store,
            );
            self.dirty = false;
            self.last_flush = Instant::now();
        }
    }

    pub fn totals(&self) -> Vec<(String, u64)> {
        let mut agg: BTreeMap<String, u64> = BTreeMap::new();
        let today = Local::now().date_naive();
        let start = if self.show_week {
            today - ChronoDuration::days(6)
        } else {
            today
        }
        .format("%Y-%m-%d")
        .to_string();

        for (day, map) in &self.store.days {
            if day >= &start {
                for (app, secs) in map {
                    *agg.entry(app.clone()).or_insert(0) += *secs;
                }
            }
        }
        let mut list: Vec<(String, u64)> = agg.into_iter().collect();
        list.sort_by_key(|a| std::cmp::Reverse(a.1));
        list
    }
}

impl Panel for ScreenTimePanel {
    fn id(&self) -> PanelId {
        PanelId::ScreenTime
    }

    fn draw(
        &mut self,
        p: &mut Painter,
        area: RectF,
        theme: &ThemeColors,
        lang: Lang,
        hits: &mut Vec<HitRegion>,
    ) {
        let today_r = RectF::new(area.x, area.y, 92.0, 24.0);
        let week_r = RectF::new(today_r.right() + 8.0, area.y, 110.0, 24.0);
        p.fill_rounded_rect(
            today_r,
            8.0,
            if !self.show_week {
                theme.accent
            } else {
                theme.card_bg
            },
        );
        p.fill_rounded_rect(
            week_r,
            8.0,
            if self.show_week {
                theme.accent
            } else {
                theme.card_bg
            },
        );
        p.draw_text(
            today_r,
            i18n::t(lang, "screentime.today"),
            11.0,
            FontWeight::SemiBold,
            if !self.show_week {
                Rgba(16, 18, 24, 255)
            } else {
                theme.text
            },
            TextAlign::Center,
        );
        p.draw_text(
            week_r,
            i18n::t(lang, "screentime.week"),
            11.0,
            FontWeight::SemiBold,
            if self.show_week {
                Rgba(16, 18, 24, 255)
            } else {
                theme.text
            },
            TextAlign::Center,
        );
        hits.push(HitRegion::new(today_r, Action::ScreenTimeToday));
        hits.push(HitRegion::new(week_r, Action::ScreenTimeWeek));

        let clr_r = RectF::new(area.right() - 116.0, area.y, 116.0, 24.0);
        p.fill_rounded_rect(clr_r, 8.0, theme.card_bg);
        p.draw_text(
            clr_r,
            i18n::t(lang, "screentime.clear"),
            10.5,
            FontWeight::Medium,
            theme.subtext,
            TextAlign::Center,
        );
        hits.push(HitRegion::new(clr_r, Action::ScreenTimeClear));

        let list = self.totals();
        let total_secs: u64 = list.iter().map(|(_, s)| *s).sum();
        let total_lbl = if lang == Lang::Tr { "Toplam" } else { "Total" };
        p.draw_text(
            RectF::new(area.x, area.y + 34.0, area.w, 22.0),
            &format!("{total_lbl}: {}", format_hm(total_secs)),
            14.0,
            FontWeight::Bold,
            theme.text,
            TextAlign::Left,
        );

        let list_top = area.y + 62.0;
        let list_area = RectF::new(
            area.x,
            list_top,
            area.w,
            (area.bottom() - list_top).max(0.0),
        );

        if list.is_empty() {
            self.scroll.set_bounds(0.0, list_area.h);
            icons::draw_icon(
                p,
                Icon::ScreenTime,
                RectF::new(area.cx() - 18.0, area.cy() - 12.0, 36.0, 36.0),
                theme.subtext,
            );
            p.draw_text(
                RectF::new(area.x, area.cy() + 30.0, area.w, 20.0),
                i18n::t(lang, "screentime.empty"),
                11.5,
                FontWeight::Regular,
                theme.subtext,
                TextAlign::Center,
            );
            return;
        }

        let max_secs = list[0].1.max(1) as f32;
        let stride = 28.0;
        let (first, visible) = self.scroll.list_window(list.len(), stride, list_area.h);
        let has_bar = list.len() > visible;
        let row_w = if has_bar { area.w - 8.0 } else { area.w };

        let mut y = list_top;
        for (app, secs) in list.iter().skip(first).take(visible) {
            if y + 24.0 > area.bottom() + 1.0 {
                break;
            }
            let row = RectF::new(area.x, y, row_w, 24.0);
            p.draw_text(
                RectF::new(row.x, row.y + 2.0, 120.0, 18.0),
                app,
                11.5,
                FontWeight::SemiBold,
                theme.text,
                TextAlign::Left,
            );
            let bar = RectF::new(row.x + 128.0, row.y + 7.0, (row.w - 204.0).max(40.0), 8.0);
            p.draw_progress_bar(bar, *secs as f32 / max_secs, theme.accent, theme.card_bg);
            p.draw_text(
                RectF::new(row.right() - 70.0, row.y + 2.0, 70.0, 18.0),
                &format_hm(*secs),
                11.0,
                FontWeight::Medium,
                theme.subtext,
                TextAlign::Right,
            );
            y += stride;
        }
        self.scroll.draw_bar(p, list_area, theme.text);
    }

    fn on_action(&mut self, action: &Action, _ctx: &mut PanelCtx) -> bool {
        match action {
            Action::ScreenTimeToday => {
                self.show_week = false;
                self.scroll.reset();
                true
            }
            Action::ScreenTimeWeek => {
                self.show_week = true;
                self.scroll.reset();
                true
            }
            Action::ScreenTimeClear => {
                self.store.days.clear();
                self.scroll.reset();
                self.dirty = false;
                let _ = storage::write_json_atomic(
                    &config::data_dir().join("screentime.json"),
                    &self.store,
                );
                true
            }
            _ => false,
        }
    }

    fn on_event(&mut self, event: &AppEvent, _ctx: &mut PanelCtx) -> bool {
        if let AppEvent::ScreenTimeTick { active_app } = event {
            self.record_seconds(active_app, 5);
            return true;
        }
        false
    }

    fn on_wheel(&mut self, delta_y: f32) -> bool {
        self.scroll.scroll_by(delta_y)
    }
}

pub fn format_hm(secs: u64) -> String {
    if secs < 60 {
        return format!("{secs}s");
    }
    let mins = secs / 60;
    if mins < 60 {
        format!("{mins}m")
    } else {
        format!("{}h {:02}m", mins / 60, mins % 60)
    }
}
