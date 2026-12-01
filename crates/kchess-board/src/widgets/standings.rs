//! A ranked list of players: place, title, name (which opens the player), rating, a short line of
//! detail, and score; the account's own row lit. A team battle's teams draw with it too. Arena, Swiss, team-battle and broadcast standings
//! all draw with it, with `widgets::pager` for their pages.

use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::icon;

use crate::player_search::player_link;
use crate::theme::{Palette, radii, tint};

/// One player's line in the standings.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Standing {
    pub rank: u32,
    pub title: Option<SharedString>,
    pub name: String,
    pub rating: Option<i64>,
    /// A short line after the name: an arena's score sheet, a Swiss tiebreak, a team.
    pub detail: Option<SharedString>,
    pub score: SharedString,
    /// On a streak (an arena's fire): the score is lit.
    pub hot: bool,
    /// The account's own line.
    pub mine: bool,
    /// A team's line (a team battle's): its name is shown as it is, not as a player to open.
    pub team: bool,
}

/// The standings' rows, each player's name a link that opens them; `id` tells this list's links
/// from another's.
pub fn standings_rows<'a>(
    id: &'static str,
    rows: &'a [Standing],
    palette: &'a Palette,
) -> impl Iterator<Item = Div> + 'a {
    rows.iter().enumerate().map(move |(index, row)| {
        h_flex()
            .gap(px(8.))
            .px(px(8.))
            .py(px(6.))
            .rounded(radii::BOX)
            .text_size(px(13.))
            .when(row.mine, |line| line.bg(tint(palette.primary, 14.)))
            .child(
                div()
                    .w(px(32.))
                    .text_color(palette.text_muted)
                    .child(row.rank.to_string()),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(8.))
                    .children(row.title.clone().map(|title| {
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(palette.primary)
                            .child(title)
                    }))
                    .child(if row.team {
                        div()
                            .id((id, index))
                            .aria_label(row.name.clone())
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(row.name.clone())
                            .test_support()
                            .into_any_element()
                    } else {
                        player_link((id, index), row.name.clone(), palette.primary)
                            .test_support()
                            .into_any_element()
                    })
                    .children(row.rating.map(|rating| {
                        div()
                            .text_color(palette.text_muted)
                            .child(rating.to_string())
                    })),
            )
            .children(row.detail.clone().map(|detail| {
                div()
                    .max_w(px(160.))
                    .truncate()
                    .text_color(palette.text_muted)
                    .child(detail)
            }))
            .child(
                h_flex()
                    .w(px(48.))
                    .justify_end()
                    .gap(px(2.))
                    .font_weight(FontWeight::MEDIUM)
                    .when(row.hot, |score| {
                        score
                            .text_color(palette.warning)
                            .child(icon("flame").size(px(14.)))
                    })
                    .child(row.score.clone()),
            )
    })
}
