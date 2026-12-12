//! A ranked list of players: place, title, name (which opens the player), rating, a short line of
//! detail, and score; the account's own row lit. A team battle's teams draw with it too. Arena, Swiss, team-battle and broadcast standings
//! all draw with it, with `widgets::pager` for their pages.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::direction::h_flex;
use kchess_ui::icon;
use kchess_ui::space;
use kchess_ui::theme::font;
use kchess_ui::theme::icon_size;

use crate::theme::{Palette, Tint, radii, tint};
use kchess_ui_data::player_search::player_link;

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
    standings_rows_linked(id, rows, |_| true, palette)
}

/// `standings_rows`, where only the players `linked` says have a profile to open: a name
/// Lichess made up for an anonymous player is plain text.
pub fn standings_rows_linked<'a>(
    id: &'static str,
    rows: &'a [Standing],
    linked: impl Fn(&Standing) -> bool + 'a,
    palette: &'a Palette,
) -> impl Iterator<Item = Div> + 'a {
    rows.iter().enumerate().map(move |(index, row)| {
        h_flex()
            .gap(space::S)
            .px(space::S)
            .py(space::S_NUDGE)
            .rounded(radii::BOX)
            .text_size(font::BODY)
            .when(row.mine, |line| line.bg(tint(palette.primary, Tint::Light)))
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
                    .gap(space::S)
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
                    } else if linked(row) {
                        player_link((id, index), row.name.clone(), palette.primary)
                            .test_support()
                            .into_any_element()
                    } else {
                        div().truncate().child(row.name.clone()).into_any_element()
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
                    .justify_row_end()
                    .gap(space::XXS)
                    .font_weight(FontWeight::MEDIUM)
                    .when(row.hot, |score| {
                        score
                            .text_color(palette.warning)
                            .child(icon("flame").size(icon_size::SMALL))
                    })
                    .child(row.score.clone()),
            )
    })
}
