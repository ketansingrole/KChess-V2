//! Drawing the page: its filters, the headline, the breakdowns in columns, and what it shows
//! with no games.

use super::*;
use crate::figures::{balance, best_and_weakest, columns, record, result_parts};
use crate::sections::{
    endgame_parts, openings_card, result_rows, section, structure_parts, tactic_parts, time_use,
};

/// A headline figure: its name, value and a line under it.
pub(crate) fn figure(label: &str, value: String, sub: Option<String>, palette: &Palette) -> Div {
    // The figures share their card's width rather than bunching at its left.
    widgets::stat_tile(
        label.to_string(),
        value,
        sub.map(IntoElement::into_any_element),
        widgets::StatSize::Figure,
        palette,
    )
    .flex_1()
    .min_w(px(140.))
}

fn headline(report: &InsightsReport, palette: &Palette) -> Div {
    let total = report.total as f64;
    let (win, draw, loss) = record(&report.record);
    let score = if total > 0. {
        (100. * (win + draw / 2.) / total).round()
    } else {
        0.
    };
    let current = report.streaks.current;
    let now = if current > 0 {
        format!(
            "{} in a row now",
            widgets::format_counted(current as f64, "win", "wins")
        )
    } else if current < 0 {
        format!(
            "{} {} in a row now",
            -current,
            if current == -1 { "loss" } else { "losses" }
        )
    } else {
        "No streak now".into()
    };
    let accuracy = report.accuracy.as_ref().map(|accuracy| {
        let games = accuracy.games as f64;
        let mut sub = format!(
            "{} reviewed {}",
            widgets::format_count(games),
            if games == 1. { "game" } else { "games" }
        );
        if let Some(acpl) = accuracy.acpl {
            sub.push_str(&format!(" · ACPL {}", acpl.round()));
        }
        let average = accuracy
            .average
            .map_or("–".into(), |average| format!("{average:.1}%"));
        (average, sub)
    });
    // In a card as every page's content is: drawn bare on the page, the figures and the
    // breakdowns under them looked like another app's.
    widgets::card(palette).child(
        h_flex()
            .flex_wrap()
            .items_start()
            .gap(px(32.))
            .child(figure(
                "Games",
                widgets::format_count(total),
                Some(format!(
                    "{} won · {} drawn · {} lost",
                    widgets::format_count(win),
                    widgets::format_count(draw),
                    widgets::format_count(loss)
                )),
                palette,
            ))
            .child(figure("Score", format!("{score}%"), None, palette))
            .child(figure(
                "Streaks",
                format!(
                    "{} / {}",
                    report.streaks.longest_win, report.streaks.longest_loss
                ),
                Some(now),
                palette,
            ))
            .children(
                accuracy.map(|(average, sub)| figure("Accuracy", average, Some(sub), palette)),
            ),
    )
}

/// No saved online games: ways to get some.
fn no_games(palette: &Palette) -> AnyElement {
    widgets::card(palette)
        .child(
            widgets::empty_state(
                icon("chart-pie"),
                "No saved online games to explore",
                None,
                palette,
            )
            .child(
                h_flex()
                    .justify_center()
                    .gap(px(8.))
                    .mt(px(8.))
                    .child(
                        Button::new("insights-follow")
                            .primary()
                            .icon(icon("user-plus"))
                            .label("Follow a player")
                            .on_click(|_, window, cx| {
                                kchess_ui_nav::shell::open(Page::Friends, window, cx)
                            }),
                    )
                    .child(
                        Button::new("insights-analyse")
                            .outline()
                            .label("Analyse a PGN")
                            .on_click(|_, window, cx| {
                                kchess_ui_nav::shell::open(Page::Analysis, window, cx)
                            }),
                    ),
            ),
        )
        .into_any_element()
}

/// No finished games match the filters: where to sync more.
fn no_match(palette: &Palette) -> AnyElement {
    widgets::card(palette)
        .child(
            widgets::empty_state(
                icon("chart-pie"),
                "No finished games match",
                Some("Sync games from History, or widen the filters".into()),
                palette,
            )
            .child(
                h_flex().justify_center().mt(px(8.)).child(
                    Button::new("insights-history")
                        .outline()
                        .label("Open history")
                        .on_click(|_, window, cx| follow(Link::LichessGames, window, cx)),
                ),
            ),
        )
        .into_any_element()
}

impl Render for InsightsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let offered = self.offered.len();
        let filters = self.render_filters(offered);
        let report = self.report.clone();
        let total = report.as_ref().map_or(0., |report| report.total as f64);
        // The filters keep the top line, over the headline: beside it, they went under it once
        // it loaded wide, and back up when a filter matched nothing, under the pointer that chose
        // it. Filters wait for games to filter.
        let header = v_flex()
            .gap(px(16.))
            .when(offered > 0, |header| header.child(filters))
            .children(
                report
                    .as_ref()
                    .filter(|_| total > 0. && self.loading.error().is_none())
                    .map(|report| headline(report, &palette)),
            );
        let body: AnyElement = if offered == 0 {
            no_games(&palette)
        } else if let Some(error) = self.loading.error().cloned() {
            widgets::card(&palette)
                .gap(px(12.))
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(palette.error)
                        .child(error),
                )
                .child(
                    h_flex().child(
                        widgets::try_again("insights-retry")
                            .on_click(cx.listener(|this, _, _, cx| this.load(cx))),
                    ),
                )
                .into_any_element()
        } else if self.loading.busy() && report.is_none() {
            widgets::loading_cards(
                "insights-loading",
                "Loading insights…",
                columns(self.area.size_in(window).width),
                &palette,
            )
            .into_any_element()
        } else if report.is_some() && total <= 0. && self.player_database().is_some() {
            // A downloaded player's games come from the Database page, not History.
            widgets::card(&palette)
                .child(widgets::empty_state(
                    icon("chart-pie"),
                    "No finished games match",
                    None,
                    &palette,
                ))
                .into_any_element()
        } else if report.is_some() && total <= 0. {
            no_match(&palette)
        } else if let Some(report) = self.report.clone() {
            // A structure's games open in Your games, or in the downloaded player's database.
            let own = match self.player_database() {
                Some(database) => Some(database.to_string()),
                None => cx
                    .global::<GameDbHandle>()
                    .0
                    .read(cx)
                    .databases(cx)
                    .iter()
                    .find(|database| database.source == DatabaseSource::Own)
                    .map(|database| database.id.clone()),
            };
            let query = self.query(cx);
            self.breakdowns(
                &report,
                &query,
                own.as_deref(),
                self.area.size_in(window).width,
                &palette,
            )
            .into_any_element()
        } else {
            div().into_any_element()
        };
        div()
            .id("insights-page")
            .track_focus(&self.focus)
            .size_full()
            .overflow_y_scroll()
            .child(
                v_flex()
                    .gap(px(16.))
                    .px(side_padding(window))
                    .pt(PAGE_TOP)
                    .pb(PAGE_BOTTOM)
                    .child(header)
                    // Measured for the breakdowns' column count (`columns: 3 300px`).
                    .child(div().relative().child(self.area.probe(cx)).child(body)),
            )
    }
}

impl InsightsPage {
    /// The account, speed, period, rated and variant filters.
    fn render_filters(&self, offered: usize) -> Div {
        h_flex()
            .gap(px(8.))
            .flex_wrap()
            .when(offered > 1, |row| {
                row.child(
                    div()
                        .w(px(180.))
                        .child(Select::new(&self.account_select).accessibility_label("Account")),
                )
            })
            .child(
                div()
                    .w(px(170.))
                    .child(Select::new(&self.speed).accessibility_label("Speed")),
            )
            .child(
                div()
                    .w(px(150.))
                    .child(Select::new(&self.period).accessibility_label("Period")),
            )
            .child(
                div()
                    .w(px(170.))
                    .child(Select::new(&self.rated).accessibility_label("Rated or casual")),
            )
            // Only for an account with variant games.
            .when(self.variant_keys.len() > 1, |row| {
                row.child(
                    div()
                        .w(px(160.))
                        .child(Select::new(&self.variant).accessibility_label("Variant")),
                )
            })
    }

    /// The report's breakdowns; `own` is Your games, where a pawn structure's games open.
    fn breakdowns(
        &self,
        report: &InsightsReport,
        query: &InsightsQuery,
        own: Option<&str>,
        width: Pixels,
        palette: &Palette,
    ) -> Div {
        // A downloaded player's report is theirs, not yours.
        let theirs = self.player_database().is_some();
        let parts = result_parts(report);
        // Without clocked games there is nothing to break down by clock.
        let parts: Vec<(&'static str, Vec<AnyElement>)> = parts
            .into_iter()
            .filter(|(title, rows)| *title != "By clock" || !rows.is_empty())
            .map(|(title, rows)| (title, result_rows(rows, palette)))
            .chain(tactic_parts(
                report.tactics.as_ref(),
                (!theirs).then_some(query),
                palette,
            ))
            .chain(endgame_parts(report.endgames.as_ref(), theirs, palette))
            .chain(structure_parts(
                report.structures.as_ref(),
                own,
                kchess_domain::chesscom::username_of(&report.account).unwrap_or(&report.account),
                theirs,
                palette,
            ))
            .collect();
        let openings = &report.by_opening;
        let best = best_and_weakest(openings);
        // Each section's height for balancing: its title and a row per entry.
        let heights: Vec<f32> = parts
            .iter()
            .map(|(_, rows)| 70. + rows.len() as f32 * 34. + 16.)
            .collect();
        let columns = columns(width);
        let mut starts = balance(&heights, columns);
        starts.push(parts.len());
        let mut parts = parts.into_iter();
        let column_list: Vec<Div> = starts
            .windows(2)
            .map(|range| {
                v_flex().flex_1().min_w_0().gap(px(16.)).children(
                    parts
                        .by_ref()
                        .take(range[1] - range[0])
                        .map(|(title, rows)| section(title, rows, palette)),
                )
            })
            .collect();
        v_flex()
            .gap(px(16.))
            .child(h_flex().items_start().gap(px(16.)).children(column_list))
            .children(time_use(report.time_use.as_ref(), theirs, palette))
            .child(openings_card(openings, best, palette))
    }
}
