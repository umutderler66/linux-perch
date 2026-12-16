//! AI shortcuts tab: one-click launchers for ChatGPT, Claude, Gemini, Ollama, and custom providers.

use crate::config::{AiProviderCfg, ThemeColors};
use crate::geometry::RectF;
use crate::i18n::{self, Lang};
use crate::panels::{Panel, PanelCtx, PanelId};
use crate::platform::desktop;
use crate::ui::hit::{Action, HitRegion};
use crate::ui::painter::{FontWeight, Painter, TextAlign};

#[derive(Default)]
pub struct AiPanel {
    providers: Vec<AiProviderCfg>,
}

impl AiPanel {
    pub fn new(providers: Vec<AiProviderCfg>) -> Self {
        Self { providers }
    }
}

impl Panel for AiPanel {
    fn id(&self) -> PanelId {
        PanelId::Ai
    }

    fn on_open(&mut self, ctx: &mut PanelCtx) {
        self.providers = ctx.cfg.ai.providers.clone();
    }

    fn draw(
        &mut self,
        p: &mut Painter,
        area: RectF,
        theme: &ThemeColors,
        lang: Lang,
        hits: &mut Vec<HitRegion>,
    ) {
        p.draw_text(
            RectF::new(area.x, area.y, area.w, 18.0),
            i18n::t(lang, "ai.subtitle"),
            11.5,
            FontWeight::Medium,
            theme.subtext,
            TextAlign::Left,
        );

        let cols = 4usize;
        let gap = 10.0;
        let card_w = (area.w - gap * (cols as f32 - 1.0)) / cols as f32;
        let card_h = 76.0;
        let start_y = area.y + 26.0;

        for (i, item) in self.providers.iter().take(8).enumerate() {
            let col = i % cols;
            let row = i / cols;
            let card = RectF::new(
                area.x + col as f32 * (card_w + gap),
                start_y + row as f32 * (card_h + gap),
                card_w,
                card_h,
            );
            p.fill_rounded_rect(card, 13.0, theme.card_bg);
            p.stroke_rounded_rect(card, 13.0, 1.0, theme.border);

            let badge_r = RectF::new(card.cx() - 16.0, card.y + 12.0, 32.0, 32.0);
            p.fill_rounded_rect(badge_r, 10.0, item.color);
            p.draw_text(
                badge_r,
                &item.badge,
                12.5,
                FontWeight::Bold,
                crate::config::Rgba::WHITE,
                TextAlign::Center,
            );
            p.draw_text(
                RectF::new(card.x + 6.0, badge_r.bottom() + 6.0, card.w - 12.0, 20.0),
                &item.name,
                11.5,
                FontWeight::SemiBold,
                theme.text,
                TextAlign::Center,
            );
            hits.push(HitRegion::new(card, Action::AiOpen(item.url.clone())));
        }
    }

    fn on_action(&mut self, action: &Action, _ctx: &mut PanelCtx) -> bool {
        if let Action::AiOpen(url) = action {
            desktop::open_target(url);
            return true;
        }
        false
    }
}
