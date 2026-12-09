//! An event's table from the database shown (a game's menu → Event table): the standings of the
//! edition the game was played in, with each player's result against each other beside them while
//! there are at most `CROSSTABLE` players. A result opens its game on the analysis board, a player
//! their report.

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::{WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::{DatabaseId, GameDbGameId};
use kchess_contracts::types::{GameDbEventPlayer, GameDbEventReport, GameDbEventResult};
use kchess_ui::space;
use kchess_ui::type_scale;

use crate::DatabasePage;
use crate::core::AppCore;
use crate::loading::Loading;
use crate::theme::{Palette, radii};
use crate::widgets::{self, KeyboardFocus as _, Pressable as _};

/// The most players whose results are shown each against each.
pub(crate) const CROSSTABLE: usize = 16;
const PLACE: Pixels = px(28.);
const NAME: Pixels = px(168.);
const NUMBER: Pixels = px(48.);
const CELL: Pixels = px(26.);
const GAP: Pixels = px(2.);
/// Between the ratings and the crosstable.
const APART: Pixels = px(8.);

/// Whether an event of `players` players shows each one's result against each other.
fn crosstable(players: usize) -> bool {
    (2..=CROSSTABLE).contains(&players)
}

/// The dialog's width for an event of `players` players: the crosstable's, or the standings'.
fn width(players: usize) -> Pixels {
    let columns = if crosstable(players) {
        // Rating, the grid, then Points, SB and Perf.
        (PLACE + NAME + NUMBER * 4. + APART) + (CELL + GAP) * players as f32
    } else {
        PLACE + NAME + NUMBER * 5.
    };
    // The gaps between the columns, the rows' padding and the dialog's.
    (columns + GAP * 6. + px(56.)).max(px(560.))
}

/// Half points as a score: 5 is "2½", 1 "½".
pub(crate) fn points(halves: u32) -> String {
    match (halves / 2, halves % 2) {
        (0, 1) => "½".to_string(),
        (whole, 1) => format!("{whole}½"),
        (whole, _) => whole.to_string(),
    }
}

/// A Sonneborn–Berger score in quarter points: 11 is "2¾".
pub(crate) fn quarters(quarters: u32) -> String {
    let whole = quarters / 4;
    let part = ["", "¼", "½", "¾"][(quarters % 4) as usize];
    match (whole, part) {
        (0, "") => "0".to_string(),
        (0, part) => part.to_string(),
        (whole, part) => format!("{whole}{part}"),
    }
}

/// A result as a crosstable shows it.
fn mark(result: &GameDbEventResult) -> &'static str {
    match result.half_points {
        2 => "1",
        1 => "½",
        _ => "0",
    }
}

/// "Hastings ENG · 2023.12.28–2024.01.03 · 45 games · 10 players".
fn summary(report: &GameDbEventReport) -> String {
    let dates = match (&report.first_date, &report.last_date) {
        (Some(first), Some(last)) if first != last => Some(format!("{first}–{last}")),
        (Some(date), _) | (_, Some(date)) => Some(date.clone()),
        _ => None,
    };
    [
        report.site.clone(),
        dates,
        Some(widgets::format_counted(
            report.games as f64,
            "game",
            "games",
        )),
        Some(widgets::format_counted(
            report.players.len() as f64,
            "player",
            "players",
        )),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<String>>()
    .join(" · ")
}

/// Opens the table of game `game`'s event from database `database` of `page`.
pub(crate) fn open(
    page: WeakEntity<DatabasePage>,
    database: String,
    game: u64,
    event: String,
    window: &mut Window,
    cx: &mut App,
) {
    let title = SharedString::from(event);
    let table = cx.new(|cx| EventTable::new(page, database, game, cx));
    widgets::open_dialog(window, cx, move |dialog, _, cx| {
        let players = table
            .read(cx)
            .report
            .as_ref()
            .map_or(0, |report| report.players.len());
        dialog
            .title(title.clone())
            .w(width(players))
            .child(table.clone())
    });
}

pub(crate) struct EventTable {
    /// The scroll of the list inside it, kept to the list (`widgets::nested_scroll`).
    list_scroll: widgets::NestedScroll,
    page: WeakEntity<DatabasePage>,
    database: String,
    report: Option<GameDbEventReport>,
    loading: Loading,
}

impl EventTable {
    fn new(
        page: WeakEntity<DatabasePage>,
        database: String,
        game: u64,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = EventTable {
            list_scroll: widgets::NestedScroll::new(),
            page,
            database: database.clone(),
            report: None,
            loading: Loading::default(),
        };
        let request = cx.global::<AppCore>().lookup(calls::GameDbEvent {
            database: DatabaseId(database),
            game: GameDbGameId(game),
        });
        this.loading.load(
            cx,
            "database",
            |this| &mut this.loading,
            request,
            |this, answer, _| this.report = answer.ok(),
        );
        this
    }

    fn about(&self, name: String, window: &mut Window, cx: &mut App) {
        let (page, database) = (self.page.clone(), self.database.clone());
        window.close_dialog(cx);
        crate::report::open(page, database, name, window, cx);
    }

    fn open_game(
        &self,
        game: u64,
        white: String,
        black: String,
        window: &mut Window,
        cx: &mut App,
    ) {
        window.close_dialog(cx);
        crate::open_game_by_id(self.database.clone(), game, white, black, window, cx);
    }

    /// A player's name and place, which opens their report.
    fn player_cell(
        &self,
        place: usize,
        player: &GameDbEventPlayer,
        label: String,
        cx: &Context<Self>,
        palette: &Palette,
    ) -> impl IntoElement + use<> {
        let name = player.name.clone();
        h_flex()
            .id(("event-player", place))
            .test_support()
            .role(Role::Button)
            .keyboard_focus(palette.primary)
            .aria_label(label)
            .w(PLACE + NAME)
            .flex_none()
            .gap(space::XS)
            .px(space::XS)
            .py(space::XS)
            .rounded(radii::BOX)
            .cursor_pointer()
            .pressable(palette)
            .on_click(cx.listener(move |this, _, window, cx| this.about(name.clone(), window, cx)))
            .child(
                div()
                    .w(PLACE - px(4.))
                    .flex_none()
                    .text_color(palette.text_muted)
                    .child(format!("{}", place + 1)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(player.name.clone()),
            )
    }

    /// The standings, with each player's result against each other while they are few enough.
    fn table(&self, report: &GameDbEventReport, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let muted = palette.text_muted;
        let count = report.players.len();
        let grid = crosstable(count);
        let number = |text: SharedString| div().w(NUMBER).flex_none().text_right().child(text);
        let header = h_flex()
            .gap(GAP)
            .px(space::XS)
            .text_color(muted)
            .child(div().w(PLACE + NAME).flex_none().child("Player"))
            .child(number(SharedString::new_static("Rating")))
            .when(grid, |row| {
                row.child(div().w(APART).flex_none())
                    .children((1..=count).map(|column| {
                        div()
                            .w(CELL)
                            .flex_none()
                            .text_center()
                            .child(column.to_string())
                    }))
            })
            .child(number(SharedString::new_static("Points")))
            .when(!grid, |row| {
                row.child(number(SharedString::new_static("W–D–L")))
            })
            .child(number(SharedString::new_static("SB")))
            .child(number(SharedString::new_static("Perf.")));
        let rows = report.players.iter().enumerate().map(|(place, player)| {
            let label = format!(
                "{}. {}, {} points, won {}, drew {}, lost {}",
                place + 1,
                player.name,
                points(player.half_points),
                player.wins,
                player.draws,
                player.losses
            );
            let optional = |value: Option<u32>| -> SharedString {
                value
                    .map(|value| value.to_string())
                    .unwrap_or_default()
                    .into()
            };
            let record = format!("{}–{}–{}", player.wins, player.draws, player.losses);
            h_flex()
                .gap(GAP)
                .child(self.player_cell(place, player, label, cx, palette))
                .child(number(optional(player.rating)).text_color(muted))
                .when(grid, |row| {
                    row.child(div().w(APART).flex_none()).children(
                        (0..count).map(|opponent| self.cell(report, place, opponent, cx, palette)),
                    )
                })
                .child(number(points(player.half_points).into()))
                .when(!grid, |row| {
                    row.child(number(record.into()).text_color(muted))
                })
                .child(number(quarters(player.tiebreak_quarters).into()).text_color(muted))
                .child(number(optional(player.performance)).text_color(muted))
        });
        v_flex()
            .gap(space::XXS)
            .text_size(type_scale::CALLOUT)
            .child(header)
            .children(rows)
    }

    /// Player `place`'s results against player `opponent`, each opening its game.
    fn cell(
        &self,
        report: &GameDbEventReport,
        place: usize,
        opponent: usize,
        cx: &Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let cell = div()
            .w(CELL)
            .flex_none()
            .h(px(24.))
            .rounded(radii::BOX)
            .flex()
            .justify_center()
            .items_center();
        if opponent == place {
            return cell.bg(palette.accented).into_any_element();
        }
        let player = &report.players[place];
        let other = report.players[opponent].name.clone();
        let results = player
            .results
            .iter()
            .filter(|result| result.opponent as usize == opponent)
            .map(|result| {
                let (white, black) = if result.white {
                    (player.name.clone(), other.clone())
                } else {
                    (other.clone(), player.name.clone())
                };
                let game = result.game;
                let label = format!(
                    "{} against {}{}: {}",
                    player.name,
                    other,
                    result
                        .round
                        .as_deref()
                        .map(|round| format!(", round {round}"))
                        .unwrap_or_default(),
                    points(u32::from(result.half_points))
                );
                div()
                    .id(SharedString::from(format!("event-result-{place}-{game}")))
                    .test_support()
                    .role(Role::Button)
                    .keyboard_focus(palette.primary)
                    .aria_label(label)
                    .px(space::XXS)
                    .rounded(radii::BOX)
                    .cursor_pointer()
                    .pressable(palette)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_game(game, white.clone(), black.clone(), window, cx)
                    }))
                    .child(mark(result))
            });
        cell.children(results).into_any_element()
    }
}

impl Render for EventTable {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let Some(report) = self.report.clone() else {
            let body = match self.loading.error() {
                Some(error) => div()
                    .text_color(palette.error)
                    .child(error.clone())
                    .into_any_element(),
                None => widgets::loading("Reading the event…", &palette).into_any_element(),
            };
            return v_flex().gap(space::M).child(body);
        };
        let summary = summary(&report);
        v_flex()
            .gap(space::L)
            .child(
                div()
                    .id("event-summary")
                    .test_support()
                    .aria_label(summary.clone())
                    .text_size(type_scale::BODY)
                    .text_color(palette.text_muted)
                    .child(summary),
            )
            .child(
                widgets::nested_scroll(
                    v_flex().id("event-tables").max_h(px(560.)),
                    &self.list_scroll,
                )
                .gap(space::L)
                .child(self.table(&report, cx, &palette)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{CROSSTABLE, crosstable, mark, points, quarters, summary, width};
    use gpui_kit::px;
    use kchess_contracts::types::{GameDbEventPlayer, GameDbEventReport, GameDbEventResult};

    #[test]
    fn an_event_shows_a_crosstable_from_two_players_to_its_most() {
        assert!(!crosstable(0) && !crosstable(1));
        assert!(crosstable(2) && crosstable(CROSSTABLE));
        assert!(!crosstable(CROSSTABLE + 1));
    }

    #[test]
    fn the_dialog_widens_with_the_crosstable_and_never_goes_under_its_least() {
        assert_eq!(width(1), px(560.));
        assert!(width(CROSSTABLE) > width(2));
        // Past the crosstable the standings alone set it, however many play.
        assert_eq!(width(CROSSTABLE + 1), width(500));
    }

    #[test]
    fn a_result_is_marked_one_half_or_nothing() {
        let result = |half_points| GameDbEventResult {
            game: 1,
            opponent: 0,
            white: true,
            half_points,
            round: None,
        };
        assert_eq!(mark(&result(2)), "1");
        assert_eq!(mark(&result(1)), "½");
        assert_eq!(mark(&result(0)), "0");
    }

    fn event(first: Option<&str>, last: Option<&str>, site: Option<&str>) -> GameDbEventReport {
        GameDbEventReport {
            name: "Hastings".into(),
            site: site.map(str::to_string),
            first_date: first.map(str::to_string),
            last_date: last.map(str::to_string),
            games: 45,
            players: vec![GameDbEventPlayer::default(); 10],
        }
    }

    #[test]
    fn an_event_reads_as_its_site_dates_games_and_players() {
        assert_eq!(
            summary(&event(
                Some("2023.12.28"),
                Some("2024.01.03"),
                Some("Hastings ENG")
            )),
            "Hastings ENG · 2023.12.28–2024.01.03 · 45 games · 10 players"
        );
    }

    #[test]
    fn an_event_of_one_day_or_an_unknown_one_names_what_it_has() {
        assert_eq!(
            summary(&event(Some("2024.01.03"), Some("2024.01.03"), None)),
            "2024.01.03 · 45 games · 10 players"
        );
        assert_eq!(
            summary(&event(None, Some("2024.01.03"), None)),
            "2024.01.03 · 45 games · 10 players"
        );
        assert_eq!(summary(&event(None, None, None)), "45 games · 10 players");
    }

    #[test]
    fn scores_read_with_halves_and_quarters() {
        assert_eq!(points(0), "0");
        assert_eq!(points(1), "½");
        assert_eq!(points(5), "2½");
        assert_eq!(points(6), "3");
        assert_eq!(quarters(0), "0");
        assert_eq!(quarters(1), "¼");
        assert_eq!(quarters(11), "2¾");
        assert_eq!(quarters(8), "2");
    }
}
