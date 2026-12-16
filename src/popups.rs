//! Brief OSD popups shown in the island for volume, brightness, mic, Caps Lock, reminders, and notifications.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::config::ThemeColors;
use crate::geometry::{RectF, SizeClass};
use crate::i18n::{self, Lang};
use crate::ui::icons::{self, Icon};
use crate::ui::painter::{FontWeight, Painter, TextAlign};

#[derive(Clone, Debug, PartialEq)]
pub enum PopupKind {
    Volume {
        level: f32,
        muted: bool,
    },
    Brightness {
        level: f32,
    },
    Mic {
        muted: bool,
    },
    CapsLock {
        on: bool,
    },
    Battery {
        percent: u8,
        charging: bool,
    },
    Reminder {
        title: String,
    },
    Notification {
        app: String,
        title: String,
        body: String,
    },
}

impl PopupKind {
    pub fn size_class(&self) -> SizeClass {
        match self {
            PopupKind::Volume { .. }
            | PopupKind::Brightness { .. }
            | PopupKind::Mic { .. }
            | PopupKind::CapsLock { .. }
            | PopupKind::Battery { .. } => SizeClass::Level,
            PopupKind::Reminder { .. } | PopupKind::Notification { .. } => SizeClass::Popup,
        }
    }

    pub fn can_wait(&self) -> bool {
        matches!(
            self,
            PopupKind::Reminder { .. } | PopupKind::Notification { .. }
        )
    }
}

pub struct PopupManager {
    pub active: Option<(PopupKind, Instant)>,
    pub queue: VecDeque<PopupKind>,
}

impl Default for PopupManager {
    fn default() -> Self {
        Self::new()
    }
}

impl PopupManager {
    pub fn new() -> Self {
        Self {
            active: None,
            queue: VecDeque::new(),
        }
    }

    pub fn push(&mut self, kind: PopupKind, island_busy: bool) {
        if island_busy {
            if kind.can_wait() && self.queue.len() < 4 {
                self.queue.push_back(kind);
            }
            return;
        }
        self.active = Some((kind, Instant::now()));
    }

    pub fn tick(&mut self, duration_ms: u32, island_busy: bool) -> bool {
        if let Some((_, started)) = &self.active
            && started.elapsed() >= Duration::from_millis(u64::from(duration_ms))
        {
            self.active = None;
            return true;
        }
        if self.active.is_none()
            && !island_busy
            && let Some(next) = self.queue.pop_front()
        {
            self.active = Some((next, Instant::now()));
            return true;
        }
        false
    }

    pub fn draw(&self, p: &mut Painter, rect: RectF, theme: &ThemeColors, lang: Lang) {
        let Some((kind, _)) = &self.active else {
            return;
        };
        let inner = rect.inset_xy(18.0, 8.0);
        match kind {
            PopupKind::Volume { level, muted } => {
                let ic = if *muted {
                    Icon::VolumeMute
                } else {
                    Icon::Volume
                };
                icons::draw_icon(
                    p,
                    ic,
                    RectF::new(inner.x, inner.cy() - 9.0, 18.0, 18.0),
                    theme.accent,
                );
                let label = if *muted {
                    i18n::t(lang, "popup.muted").to_string()
                } else {
                    format!("{}%", (*level * 100.0).round() as u32)
                };
                p.draw_progress_bar(
                    RectF::new(inner.x + 26.0, inner.cy() - 3.0, inner.w - 72.0, 6.0),
                    if *muted { 0.0 } else { *level },
                    theme.accent,
                    theme.card_hover,
                );
                p.draw_text(
                    RectF::new(inner.right() - 40.0, inner.cy() - 9.0, 40.0, 18.0),
                    &label,
                    11.0,
                    FontWeight::Bold,
                    theme.text,
                    TextAlign::Right,
                );
            }
            PopupKind::Brightness { level } => {
                icons::draw_icon(
                    p,
                    Icon::Sun,
                    RectF::new(inner.x, inner.cy() - 9.0, 18.0, 18.0),
                    theme.accent,
                );
                p.draw_progress_bar(
                    RectF::new(inner.x + 26.0, inner.cy() - 3.0, inner.w - 72.0, 6.0),
                    *level,
                    theme.accent,
                    theme.card_hover,
                );
                p.draw_text(
                    RectF::new(inner.right() - 40.0, inner.cy() - 9.0, 40.0, 18.0),
                    &format!("{}%", (*level * 100.0).round() as u32),
                    11.0,
                    FontWeight::Bold,
                    theme.text,
                    TextAlign::Right,
                );
            }
            PopupKind::Mic { muted } => {
                let ic = if *muted { Icon::MicOff } else { Icon::Mic };
                let lbl = if *muted {
                    i18n::t(lang, "popup.mic_off")
                } else {
                    i18n::t(lang, "popup.mic_on")
                };
                icons::draw_icon(
                    p,
                    ic,
                    RectF::new(inner.x + 8.0, inner.cy() - 9.0, 18.0, 18.0),
                    if *muted { theme.danger } else { theme.accent },
                );
                p.draw_text(
                    RectF::new(inner.x + 34.0, inner.cy() - 10.0, inner.w - 42.0, 20.0),
                    lbl,
                    12.0,
                    FontWeight::SemiBold,
                    theme.text,
                    TextAlign::Left,
                );
            }
            PopupKind::CapsLock { on } => {
                let lbl = if *on {
                    i18n::t(lang, "popup.caps_on")
                } else {
                    i18n::t(lang, "popup.caps_off")
                };
                p.draw_text(
                    inner,
                    lbl,
                    12.0,
                    FontWeight::SemiBold,
                    if *on { theme.accent } else { theme.text },
                    TextAlign::Center,
                );
            }
            PopupKind::Battery { percent, charging } => {
                icons::draw_icon(
                    p,
                    Icon::Battery,
                    RectF::new(inner.x + 6.0, inner.cy() - 9.0, 18.0, 18.0),
                    if *charging {
                        theme.success
                    } else {
                        theme.accent
                    },
                );
                p.draw_text(
                    RectF::new(inner.x + 32.0, inner.cy() - 10.0, inner.w - 40.0, 20.0),
                    &format!("{}% {}", percent, if *charging { "⚡" } else { "" }),
                    12.0,
                    FontWeight::Bold,
                    theme.text,
                    TextAlign::Left,
                );
            }
            PopupKind::Reminder { title } => {
                let badge = RectF::new(inner.x, inner.cy() - 15.0, 30.0, 30.0);
                p.fill_rounded_rect(badge, 9.0, theme.accent.scale_alpha(0.24));
                icons::draw_icon(p, Icon::Calendar, badge.inset(6.0), theme.accent);
                p.draw_text(
                    RectF::new(badge.right() + 10.0, inner.y + 3.0, inner.w - 46.0, 16.0),
                    i18n::t(lang, "popup.reminder"),
                    10.5,
                    FontWeight::SemiBold,
                    theme.accent,
                    TextAlign::Left,
                );
                p.draw_text(
                    RectF::new(badge.right() + 10.0, inner.y + 20.0, inner.w - 46.0, 20.0),
                    title,
                    12.5,
                    FontWeight::Bold,
                    theme.text,
                    TextAlign::Left,
                );
            }
            PopupKind::Notification { app, title, body } => {
                let badge = RectF::new(inner.x, inner.cy() - 15.0, 30.0, 30.0);
                p.fill_rounded_rect(badge, 9.0, theme.accent.scale_alpha(0.24));
                icons::draw_icon(p, Icon::Notifications, badge.inset(6.0), theme.accent);
                p.draw_text(
                    RectF::new(badge.right() + 10.0, inner.y + 3.0, inner.w - 46.0, 16.0),
                    &format!("{app}  •  {title}"),
                    11.5,
                    FontWeight::Bold,
                    theme.text,
                    TextAlign::Left,
                );
                p.draw_text(
                    RectF::new(badge.right() + 10.0, inner.y + 21.0, inner.w - 46.0, 18.0),
                    body,
                    10.5,
                    FontWeight::Regular,
                    theme.subtext,
                    TextAlign::Left,
                );
            }
        }
    }
}
