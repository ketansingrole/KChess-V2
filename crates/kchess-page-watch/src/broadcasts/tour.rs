//! An open broadcast's tabs beside its boards: its players with their scores, one player's games
//! in it (each opening its board), and its team standings.

use super::*;
use kchess_contracts::check::BroadcastPlayerId;
use kchess_contracts::types::{BroadcastPlayer, BroadcastPlayerDetail, BroadcastTeam};
use kchess_ui_board::widgets::{Standing, standings_rows};

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(super) enum TourTab {
    #[default]
    Boards,
    Players,
    Standings,
}

/// What the Players and Standings tabs show, read when they open.
#[derive(Default)]
pub(super) struct TourTabs {
    pub(super) tab: TourTab,
    players: Option<Vec<BroadcastPlayer>>,
    teams: Option<Vec<BroadcastTeam>>,
    /// The player opened from Players, with their games.
    player: Option<BroadcastPlayerDetail>,
    /// The tab's read: a later one replaces it.
    reads: Loading,
}

impl TourTabs {
    /// Another tournament opens: its boards first, nothing of the last one's kept.
    pub(super) fn reset(&mut self) {
        self.tab = TourTab::Boards;
        self.players = None;
        self.teams = None;
        self.player = None;
        self.reads.stop();
    }
}

/// Points as a score sheet writes them: 4.5 of 6 is "4½/6".
fn score(points: Option<f64>, played: Option<u32>) -> SharedString {
    let Some(points) = points else {
        return SharedString::default();
    };
    let whole = points.trunc();
    let half = points - whole >= 0.5;
    let text = match (whole as i64, half) {
        (0, true) => "½".to_string(),
        (whole, true) => format!("{whole}½"),
        (whole, false) => whole.to_string(),
    };
    match played {
        Some(played) => format!("{text}/{played}").into(),
        None => text.into(),
    }
}

/// A player's line: their federation and team after the name.
fn player_standing(index: usize, player: &BroadcastPlayer) -> Standing {
    let detail = [player.federation.clone(), player.team.clone()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
    Standing {
        rank: player.rank.unwrap_or(index as u32 + 1),
        title: player.title.clone().map(SharedString::from),
        name: player.name.clone(),
        rating: player.rating,
        detail: (!detail.is_empty()).then(|| detail.into()),
        score: score(player.score, player.played),
        hot: false,
        mine: false,
        // Over-the-board players are no Lichess accounts: their names open their games here.
        team: true,
    }
}

impl WatchPage {
    /// Shows `tab` of the open tournament, reading what it lists afresh.
    pub(super) fn choose_tour_tab(&mut self, tab: TourTab, cx: &mut Context<Self>) {
        let Some(tour) = self.broadcasts.tour.as_ref() else {
            return;
        };
        let id = LichessId(tour.id.clone());
        let tabs = &mut self.broadcasts.tabs;
        tabs.tab = tab;
        tabs.player = None;
        let core = cx.global::<AppCore>().clone();
        match tab {
            TourTab::Boards => tabs.reads.stop(),
            TourTab::Players => tabs.reads.load(
                cx,
                "watch",
                |this: &mut WatchPage| &mut this.broadcasts.tabs.reads,
                core.request(calls::BroadcastPlayers { tour_id: id }),
                |this, answer, _| {
                    if let Ok(players) = answer {
                        this.broadcasts.tabs.players = Some(players);
                    }
                },
            ),
            TourTab::Standings => tabs.reads.load(
                cx,
                "watch",
                |this: &mut WatchPage| &mut this.broadcasts.tabs.reads,
                core.request(calls::BroadcastTeams { tour_id: id }),
                |this, answer, _| {
                    if let Ok(teams) = answer {
                        this.broadcasts.tabs.teams = Some(teams);
                    }
                },
            ),
        }
        cx.notify();
    }

    /// One player of the open tournament, with their games in it.
    fn open_broadcast_player(&mut self, player: String, cx: &mut Context<Self>) {
        let Some(tour) = self.broadcasts.tour.as_ref() else {
            return;
        };
        let call = cx.global::<AppCore>().request(calls::BroadcastPlayerGames {
            tour_id: LichessId(tour.id.clone()),
            player: BroadcastPlayerId(player),
        });
        self.broadcasts.tabs.reads.load(
            cx,
            "watch",
            |this: &mut WatchPage| &mut this.broadcasts.tabs.reads,
            call,
            |this, answer, _| {
                if let Ok(detail) = answer {
                    this.broadcasts.tabs.player = Some(detail);
                }
            },
        );
        cx.notify();
    }

    /// A player's game from their list: its round, with its board open.
    fn open_player_game(
        &mut self,
        round: String,
        game: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.broadcasts.tabs.tab = TourTab::Boards;
        self.broadcasts.tabs.player = None;
        self.open_round(round, game, window, cx);
    }

    /// Boards, Players and, for a team event, Standings.
    pub(super) fn tour_tab_bar(&self, cx: &mut Context<Self>, palette: &Palette) -> AnyElement {
        let Some(tour) = self.broadcasts.tour.as_ref() else {
            return div().into_any_element();
        };
        let mut tabs = vec![TourTab::Boards, TourTab::Players];
        if tour.team_table {
            tabs.push(TourTab::Standings);
        }
        let selected = tabs
            .iter()
            .position(|tab| *tab == self.broadcasts.tabs.tab)
            .unwrap_or(0);
        let pills = tabs
            .iter()
            .map(|tab| widgets::Pill {
                icon: None,
                label: SharedString::new_static(match tab {
                    TourTab::Boards => "Boards",
                    TourTab::Players => "Players",
                    TourTab::Standings => "Standings",
                }),
                badge: None,
                disabled: false,
            })
            .collect();
        let page = cx.entity().downgrade();
        widgets::header_pills(
            "broadcast-tabs",
            pills,
            selected,
            move |index, _, cx| {
                let tab = tabs[index];
                page.update(cx, |this, cx| this.choose_tour_tab(tab, cx))
                    .ok();
            },
            palette,
        )
        .into_any_element()
    }

    /// The Players or Standings tab: what it lists, or that it is being read.
    pub(super) fn tour_tab_body(&self, cx: &mut Context<Self>, palette: &Palette) -> AnyElement {
        let tabs = &self.broadcasts.tabs;
        if let Some(error) = tabs.reads.error() {
            let tab = tabs.tab;
            return widgets::retry_line(
                "broadcast-tab-retry",
                error.clone(),
                palette.error,
                cx.listener(move |this, _, _, cx| this.choose_tour_tab(tab, cx)),
            )
            .into_any_element();
        }
        if let Some(detail) = &tabs.player {
            return self.player_games(detail, cx, palette);
        }
        let empty = |text: &'static str| widgets::hint(text, palette).into_any_element();
        match tabs.tab {
            TourTab::Players => match &tabs.players {
                None => widgets::loading("Reading the players…", palette).into_any_element(),
                Some(players) if players.is_empty() => empty("No players yet"),
                Some(players) => {
                    let rows: Vec<Standing> = players
                        .iter()
                        .enumerate()
                        .map(|(index, player)| player_standing(index, player))
                        .collect();
                    let ids: Vec<(String, String)> = players
                        .iter()
                        .map(|player| (player.id.clone(), player.name.clone()))
                        .collect();
                    v_flex()
                        .gap(px(2.))
                        .children(
                            standings_rows("broadcast-player-name", &rows, palette)
                                .zip(ids)
                                .enumerate()
                                .map(|(index, (row, (id, name)))| {
                                    div()
                                        .id(("broadcast-player", index))
                                        .test_support()
                                        .role(Role::Button)
                                        .keyboard_focus(palette.primary)
                                        .aria_label(name)
                                        .rounded(radii::BOX)
                                        .cursor_pointer()
                                        .pressable(palette)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.open_broadcast_player(id.clone(), cx)
                                        }))
                                        .child(row)
                                }),
                        )
                        .into_any_element()
                }
            },
            TourTab::Standings => match &tabs.teams {
                None => widgets::loading("Reading the standings…", palette).into_any_element(),
                Some(teams) if teams.is_empty() => empty("No standings yet"),
                Some(teams) => {
                    let rows: Vec<Standing> = teams
                        .iter()
                        .enumerate()
                        .map(|(index, team)| Standing {
                            rank: index as u32 + 1,
                            name: team.name.clone(),
                            rating: team.average_rating,
                            detail: Some(
                                format!(
                                    "{} game points · {}",
                                    score(Some(team.game_points), None),
                                    widgets::format_counted(
                                        team.matches as f64,
                                        "match",
                                        "matches"
                                    )
                                )
                                .into(),
                            ),
                            score: score(Some(team.match_points), None),
                            team: true,
                            ..Standing::default()
                        })
                        .collect();
                    v_flex()
                        .id("broadcast-teams")
                        .test_support()
                        .gap(px(2.))
                        .children(standings_rows("broadcast-team", &rows, palette))
                        .into_any_element()
                }
            },
            TourTab::Boards => div().into_any_element(),
        }
    }

    /// A player's line and their games, each opening its board.
    fn player_games(
        &self,
        detail: &BroadcastPlayerDetail,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let rounds = self
            .broadcasts
            .tour
            .as_ref()
            .map(|tour| tour.rounds.clone())
            .unwrap_or_default();
        let player = &detail.player;
        let summary = [
            player.title.clone(),
            Some(player.name.clone()),
            player.rating.map(|rating| rating.to_string()),
            player.federation.clone(),
            Some(score(player.score, player.played).to_string()).filter(|s| !s.is_empty()),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
        v_flex()
            .gap(px(8.))
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(
                        Button::new("broadcast-player-back")
                            .ghost()
                            .small()
                            .icon(icon("arrow-left"))
                            .accessibility_label("Players")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.broadcasts.tabs.player = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id("broadcast-player-summary")
                            .test_support()
                            .aria_label(summary.clone())
                            .text_size(px(14.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(summary),
                    ),
            )
            .when(detail.games.is_empty(), |list| {
                list.child(widgets::hint("No games yet", palette))
            })
            .children(detail.games.iter().enumerate().map(|(index, game)| {
                let round_name = rounds
                    .iter()
                    .find(|round| round.id == game.round_id)
                    .map_or_else(String::new, |round| round.name.clone());
                let side = if game.color == Color::White {
                    "White"
                } else {
                    "Black"
                };
                let result = if game.ongoing {
                    "Live".to_string()
                } else {
                    game.points.clone().unwrap_or_default()
                };
                let opponent = [
                    game.opponent.title.clone(),
                    Some(game.opponent.name.clone()),
                    game.opponent.rating.map(|rating| format!("({rating})")),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ");
                let label = format!("{round_name}: {side} against {opponent}, {result}");
                let (round, id) = (game.round_id.clone(), game.game_id.clone());
                h_flex()
                    .id(("broadcast-player-game", index))
                    .test_support()
                    .role(Role::Button)
                    .keyboard_focus(palette.primary)
                    .aria_label(label)
                    .gap(px(12.))
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(radii::BOX)
                    .text_size(px(13.))
                    .cursor_pointer()
                    .pressable(palette)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_player_game(round.clone(), id.clone(), window, cx)
                    }))
                    .child(
                        div()
                            .w(px(96.))
                            .flex_none()
                            .truncate()
                            .text_color(palette.text_muted)
                            .child(round_name),
                    )
                    .child(
                        div()
                            .w(px(48.))
                            .flex_none()
                            .text_color(palette.text_muted)
                            .child(side),
                    )
                    .child(div().flex_1().min_w_0().truncate().child(opponent))
                    .children(game.rating_diff.map(|diff| {
                        div().text_color(palette.text_muted).child(if diff > 0 {
                            format!("+{diff}")
                        } else {
                            diff.to_string()
                        })
                    }))
                    .child(div().w(px(32.)).flex_none().text_right().child(result))
            }))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::score;

    #[test]
    fn scores_read_as_a_score_sheet_writes_them() {
        assert_eq!(score(Some(4.5), Some(6)).as_ref(), "4½/6");
        assert_eq!(score(Some(0.5), Some(1)).as_ref(), "½/1");
        assert_eq!(score(Some(3.0), None).as_ref(), "3");
        assert_eq!(score(None, Some(2)).as_ref(), "");
    }
}
