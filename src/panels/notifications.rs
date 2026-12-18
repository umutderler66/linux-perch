//! Notifications tab: desktop notification feed, unread count badge, and dismiss actions.

use chrono::Local;
use serde::{Deserialize, Serialize};

use crate::config::{self, ThemeColors};
use crate::events::AppEvent;
use crate::geometry::RectF;
use crate::i18n::{self, Lang};
use crate::panels::{Panel, PanelCtx, PanelId, StripIndicator};
use crate::storage;
use crate::ui::hit::{Action, HitRegion};
use crate::ui::icons::{self, Icon};
use crate::ui::painter::{FontWeight, Painter, TextAlign};
use crate::ui::scroll::ScrollState;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NotifItem {
    pub app: String,
    pub title: String,
    pub body: String,
    pub timestamp: i64,
    pub unread: bool,
}

pub struct NotificationsPanel {
    pub items: Vec<NotifItem>,
    pub scroll: ScrollState,
}

impl Default for NotificationsPanel {
    fn default() -> Self {
        Self::new()
    }
}

impl NotificationsPanel {
    pub fn new() -> Self {
        let items: Vec<NotifItem> =
            storage::read_json(&config::data_dir().join("notifications.json"));
        Self {
            items,
            scroll: ScrollState::default(),
        }
    }

    pub fn set_demo_data(&mut self) {
        let now = Local::now().timestamp();
        self.items = vec![
            NotifItem {
                app: "GitHub".into(),
                title: "CI Build Passed".into(),
                body: "linux-perch #42: clippy, 48 tests, and Xvfb smoke green.".into(),
                timestamp: now - 120,
                unread: true,
            },
            NotifItem {
                app: "Thunderbird".into(),
                title: "Release sync tomorrow".into(),
                body: "Let's test Wayland layer-shell scaling on KDE and Hyprland.".into(),
                timestamp: now - 900,
                unread: true,
            },
            NotifItem {
                app: "Signal".into(),
                title: "Mert".into(),
                body: "Linux için Dynamic Island harika görünüyor!".into(),
                timestamp: now - 2400,
                unread: false,
            },
        ];
    }

    pub fn push(&mut self, app: String, title: String, body: String) {
        self.items.insert(
            0,
            NotifItem {
                app,
                title,
                body,
                timestamp: Local::now().timestamp(),
                unread: true,
            },
        );
        self.items.truncate(40);
        self.scroll.reset();
        self.save();
    }

    fn save(&self) {
        let _ =
            storage::write_json_atomic(&config::data_dir().join("notifications.json"), &self.items);
    }

    pub fn unread_count(&self) -> usize {
        self.items.iter().filter(|n| n.unread).count()
    }
}

impl Panel for NotificationsPanel {
    fn id(&self) -> PanelId {
        PanelId::Notifications
    }

    fn on_open(&mut self, _ctx: &mut PanelCtx) {
        let mut changed = false;
        for item in &mut self.items {
            if item.unread {
                item.unread = false;
                changed = true;
            }
        }
        if changed {
            self.save();
        }
    }

    fn draw(
        &mut self,
        p: &mut Painter,
        area: RectF,
        theme: &ThemeColors,
        lang: Lang,
        hits: &mut Vec<HitRegion>,
    ) {
        if self.items.is_empty() {
            self.scroll.set_bounds(0.0, area.h);
            icons::draw_icon(
                p,
                Icon::Notifications,
                RectF::new(area.cx() - 18.0, area.cy() - 24.0, 36.0, 36.0),
                theme.subtext,
            );
            p.draw_text(
                RectF::new(area.x, area.cy() + 18.0, area.w, 22.0),
                i18n::t(lang, "notif.empty"),
                12.5,
                FontWeight::Regular,
                theme.subtext,
                TextAlign::Center,
            );
            return;
        }

        p.draw_text(
            RectF::new(area.x + 2.0, area.y + 1.0, area.w - 120.0, 20.0),
            &format!(
                "{} ({})",
                i18n::t(lang, "panel.notifications"),
                self.items.len()
            ),
            11.5,
            FontWeight::SemiBold,
            theme.subtext,
            TextAlign::Left,
        );

        let clr_r = RectF::new(area.right() - 108.0, area.y, 108.0, 22.0);
        p.fill_rounded_rect(clr_r, 7.0, theme.card_bg);
        p.draw_text(
            clr_r,
            i18n::t(lang, "notif.clear_all"),
            10.5,
            FontWeight::Medium,
            theme.subtext,
            TextAlign::Center,
        );
        hits.push(HitRegion::new(clr_r, Action::NotifClearAll));

        let now = Local::now().timestamp();
        let list_top = area.y + 28.0;
        let list_area = RectF::new(
            area.x,
            list_top,
            area.w,
            (area.bottom() - list_top).max(0.0),
        );
        let stride = 46.0;
        let (first, visible) = self
            .scroll
            .list_window(self.items.len(), stride, list_area.h);
        let has_bar = self.items.len() > visible;
        let row_w = if has_bar { area.w - 8.0 } else { area.w };

        let mut y = list_top;
        for (idx, item) in self.items.iter().enumerate().skip(first).take(visible) {
            if y + 42.0 > area.bottom() + 1.0 {
                break;
            }
            let card = RectF::new(area.x, y, row_w, 42.0);
            p.fill_rounded_rect(card, 10.0, theme.card_bg);
            p.stroke_rounded_rect(card, 10.0, 1.0, theme.border);

            let badge = RectF::new(card.x + 10.0, card.y + 10.0, 22.0, 22.0);
            p.fill_rounded_rect(badge, 6.0, theme.accent.scale_alpha(0.24));
            icons::draw_icon(p, Icon::Notifications, badge.inset(3.0), theme.accent);

            let ago = format_ago(now - item.timestamp, lang);
            p.draw_text(
                RectF::new(
                    card.x + 40.0,
                    card.y + 5.0,
                    (card.w - 130.0).max(40.0),
                    16.0,
                ),
                &format!("{}  •  {}", item.app, item.title),
                11.5,
                FontWeight::SemiBold,
                theme.text,
                TextAlign::Left,
            );
            p.draw_text(
                RectF::new(card.right() - 86.0, card.y + 5.0, 56.0, 16.0),
                &ago,
                10.0,
                FontWeight::Regular,
                theme.subtext,
                TextAlign::Right,
            );
            p.draw_text(
                RectF::new(
                    card.x + 40.0,
                    card.y + 21.0,
                    (card.w - 72.0).max(40.0),
                    16.0,
                ),
                &item.body,
                10.5,
                FontWeight::Regular,
                theme.subtext,
                TextAlign::Left,
            );

            let del_r = RectF::new(card.right() - 24.0, card.y + 11.0, 18.0, 18.0);
            icons::draw_icon(p, Icon::Close, del_r.inset(3.0), theme.subtext);
            hits.push(HitRegion::new(del_r, Action::NotifDismiss(idx)));
            y += stride;
        }
        self.scroll.draw_bar(p, list_area, theme.text);
    }

    fn on_action(&mut self, action: &Action, _ctx: &mut PanelCtx) -> bool {
        match action {
            Action::NotifDismiss(idx) => {
                if *idx < self.items.len() {
                    self.items.remove(*idx);
                    self.save();
                }
                true
            }
            Action::NotifClearAll => {
                self.items.clear();
                self.scroll.reset();
                self.save();
                true
            }
            _ => false,
        }
    }

    fn on_event(&mut self, event: &AppEvent, _ctx: &mut PanelCtx) -> bool {
        if let AppEvent::NotificationAdded { app, title, body } = event {
            self.push(app.clone(), title.clone(), body.clone());
            return true;
        }
        false
    }

    fn on_wheel(&mut self, delta_y: f32) -> bool {
        self.scroll.scroll_by(delta_y)
    }

    fn strip_indicator(&self, theme: &ThemeColors) -> Option<StripIndicator> {
        let count = self.unread_count();
        if count > 0 {
            Some(StripIndicator {
                icon: Icon::Notifications,
                color: theme.accent,
                badge: Some(count.min(99).to_string()),
            })
        } else {
            None
        }
    }
}

fn format_ago(secs: i64, lang: Lang) -> String {
    let s = secs.max(0);
    if s < 60 {
        if lang == Lang::Tr {
            "şimdi".into()
        } else {
            "now".into()
        }
    } else if s < 3600 {
        if lang == Lang::Tr {
            format!("{}dk", s / 60)
        } else {
            format!("{}m", s / 60)
        }
    } else if s < 86_400 {
        if lang == Lang::Tr {
            format!("{}sa", s / 3600)
        } else {
            format!("{}h", s / 3600)
        }
    } else if lang == Lang::Tr {
        format!("{}g", s / 86_400)
    } else {
        format!("{}d", s / 86_400)
    }
}
