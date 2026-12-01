//! The bots online on Lichess, each challenged as a player is, with the form's game.

use gpui_kit::component::button::Button;
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_app::loading::Loading;
use kchess_contracts::calls;
use kchess_contracts::types::OnlineBot;

use super::OnlinePage;
use crate::assets::icon;
use crate::core::AppCore;
use crate::pages::players::player_link;
use crate::theme::Palette;
use crate::widgets;

/// How many bots show until the rest are asked for.
const SHOWN: usize = 8;

/// The bots online, as last read.
#[derive(Default)]
pub(super) struct Bots {
    list: Vec<OnlineBot>,
    loading: Loading,
    /// Every bot shows, not only the first few.
    all: bool,
}

/// "Blitz 1342 · Rapid 1560 · Classical 1693", the speeds the bot has a rating in.
pub(super) fn ratings(bot: &OnlineBot) -> String {
    [
        ("Blitz", bot.blitz),
        ("Rapid", bot.rapid),
        ("Classical", bot.classical),
    ]
    .into_iter()
    .filter_map(|(speed, rating)| rating.map(|rating| format!("{speed} {rating}")))
    .collect::<Vec<_>>()
    .join(" · ")
}

impl OnlinePage {
    /// Read the bots online afresh.
    pub(super) fn load_bots(&mut self, cx: &mut Context<Self>) {
        let request = cx.global::<AppCore>().request(calls::OnlineBots {});
        self.bots.loading.load(
            cx,
            "online-game",
            |page| &mut page.bots.loading,
            request,
            |page, answer, _| {
                if let Ok(list) = answer {
                    page.bots.list = list;
                }
            },
        );
    }

    pub(super) fn bot_list(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let bots = &self.bots;
        let shown = if bots.all { bots.list.len() } else { SHOWN };
        let mut card = widgets::card(palette)
            .gap(px(8.))
            .child(widgets::heading("Bots", palette));
        if let Some(error) = bots.loading.error().cloned() {
            return card.child(widgets::retry_line(
                "online-bots-retry",
                error,
                palette.error,
                cx.listener(|page, _, _, cx| page.load_bots(cx)),
            ));
        }
        if bots.list.is_empty() {
            return card.child(if bots.loading.busy() {
                widgets::loading_rows("online-bots-loading", "Loading bots…", 3, palette)
                    .into_any_element()
            } else {
                widgets::hint("No bots online", palette).into_any_element()
            });
        }
        for (index, bot) in bots.list.iter().take(shown).enumerate() {
            let name = bot.username.clone();
            card = card.child(
                h_flex()
                    .gap(px(8.))
                    .py(px(6.))
                    .border_t_1()
                    .border_color(palette.border)
                    .text_size(px(13.))
                    .child(icon("bot").size(px(16.)).flex_none())
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                h_flex()
                                    .gap(px(4.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .children(bot.title.clone())
                                    .child(player_link(
                                        ("online-bot", index),
                                        bot.username.clone(),
                                        palette.primary,
                                    )),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(palette.text_muted)
                                    .child(ratings(bot)),
                            ),
                    )
                    .child(
                        Button::new(("online-bot-challenge", index))
                            .small()
                            .outline()
                            .icon(icon("swords"))
                            .label("Challenge")
                            .on_click(cx.listener(move |page, _, window, cx| {
                                page.challenge(&name, window, cx)
                            })),
                    ),
            );
        }
        card.when(bots.list.len() > SHOWN, |card| {
            card.child(
                widgets::text_button("online-bots-all")
                    .label(if bots.all { "Show fewer" } else { "Show all" })
                    .on_click(cx.listener(|page, _, _, cx| {
                        page.bots.all = !page.bots.all;
                        cx.notify();
                    })),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::ratings;
    use kchess_contracts::types::OnlineBot;

    #[test]
    fn a_bots_ratings_name_their_speeds() {
        let bot = OnlineBot {
            username: "maia1".into(),
            title: Some("BOT".into()),
            blitz: Some(1342),
            rapid: None,
            classical: Some(1693),
        };
        assert_eq!(ratings(&bot), "Blitz 1342 · Classical 1693");
    }
}
