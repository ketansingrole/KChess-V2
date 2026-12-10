//! Practice → Repertoire → Check → Against your games: your games with the repertoire's side,
//! followed through it until they left it, and the places they left it listed, the most often
//! first: a move of yours the repertoire does not play, or your opponent's reply it has no answer
//! to. Against a player (their database from Player's games): their games with the other side,
//! and the moves they chose where the repertoire waits for theirs, those it has no answer to
//! first. A listed move opens on the analysis board, and one the repertoire lacks can join it.

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::{DatabaseId, Side};
use kchess_contracts::error::CoreError;
use kchess_contracts::types::{GameDbRepertoireGames, GameDbRepertoireGap};
use kchess_ui::text;
use shakmaty::Color;

use super::check::{
    Step, Target, add_button, add_to_repertoire, answered, line_row, open_line, pending, sent,
    with_add,
};
use crate::core::AppCore;
use crate::loading::Loading;
use crate::theme::Palette;
use crate::widgets;

/// Whose games a check follows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Whose {
    /// Yours, in Your games.
    Yours,
    /// A player's, in their database from Player's games: its id, and their name.
    Player { database: String, name: String },
}

/// A score in percent from `points` of `decided` games; none without one.
fn percent(points: f64, decided: u64) -> Option<String> {
    (decided > 0).then(|| widgets::format_percent(points * 100. / decided as f64))
}

/// Why `gap` is listed: whose move it was, how its games went, the repertoire's move instead when
/// it was yours or that it has none when it was not, and when it was last played.
pub(crate) fn reason(gap: &GameDbRepertoireGap, step: &Step, whose: &Whose) -> String {
    let games = text::games_count(text::Count::of(gap.games as f64));
    let decided = gap.won + gap.drawn + gap.lost;
    let mut parts = Vec::new();
    match whose {
        Whose::Yours => {
            parts.push(if gap.yours {
                text::practice::you_played_it_in(&games)
            } else {
                text::practice::played_against_you_in(&games)
            });
            let points = gap.won as f64 + gap.drawn as f64 / 2.;
            parts.extend(percent(points, decided).map(|score| text::practice::you_scored(&score)));
        }
        Whose::Player { name, .. } => {
            parts.push(text::practice::played_it_in(name, &games));
            // The results are the repertoire's side's: theirs the other way round.
            let points = gap.lost as f64 + gap.drawn as f64 / 2.;
            parts
                .extend(percent(points, decided).map(|score| text::practice::scored(name, &score)));
        }
    }
    if gap.yours {
        let prepared: Vec<&str> = step.moves.iter().map(|(_, san, _)| san.as_str()).collect();
        parts.push(text::practice::repertoire_2(prepared.join(", ")));
    } else if !gap.prepared {
        parts.push(text::practice::NO_ANSWER_IN_THE_REPERTOIRE.to_string());
    }
    parts.extend(gap.last.as_ref().map(text::practice::last));
    parts.join(" · ")
}

/// Checks `steps`, the repertoire of `color`, against `whose` games in a dialog.
pub(crate) fn open(
    steps: Vec<Step>,
    target: Target,
    color: Color,
    whose: Whose,
    window: &mut Window,
    cx: &mut App,
) {
    let title: SharedString = match &whose {
        Whose::Yours => text::practice::CHECK_AGAINST_YOUR_GAMES.text(),
        Whose::Player { name, .. } => text::practice::check_against(name).into(),
    };
    let view = cx.new(|cx| YourGamesCheck::new(steps, target, color, whose, cx));
    widgets::open_dialog(window, cx, move |dialog, _, _| {
        dialog.title(title.clone()).w(px(600.)).child(view.clone())
    });
}

pub(crate) struct YourGamesCheck {
    /// The scroll of the list inside it, kept to the list (`widgets::nested_scroll`).
    list_scroll: widgets::NestedScroll,
    steps: Vec<Step>,
    target: Target,
    color: Color,
    whose: Whose,
    answer: Option<GameDbRepertoireGames>,
    loading: Loading,
}

impl YourGamesCheck {
    fn new(
        steps: Vec<Step>,
        target: Target,
        color: Color,
        whose: Whose,
        cx: &mut Context<Self>,
    ) -> Self {
        let sent = sent(&steps);
        type Answer =
            std::pin::Pin<Box<dyn Future<Output = Result<GameDbRepertoireGames, CoreError>>>>;
        let core = cx.global::<AppCore>();
        let request: Answer = match &whose {
            Whose::Yours => Box::pin(core.lookup(calls::GameDbRepertoireGames {
                steps: sent,
                color: Side(color),
            })),
            Whose::Player { database, .. } => {
                Box::pin(core.lookup(calls::GameDbRepertoirePlayer {
                    steps: sent,
                    color: Side(color),
                    database: DatabaseId(database.clone()),
                }))
            }
        };
        let mut this = YourGamesCheck {
            list_scroll: widgets::NestedScroll::new(),
            steps,
            target,
            color,
            whose,
            answer: None,
            loading: Loading::default(),
        };
        this.loading.load(
            cx,
            "database",
            |this| &mut this.loading,
            request,
            |this, answer, _| this.answer = answer.ok(),
        );
        this
    }

    fn summary(&self, answer: &GameDbRepertoireGames) -> String {
        let side = |color: Color| {
            if color == Color::White {
                text::SIDE_WHITE
            } else {
                text::SIDE_BLACK
            }
        };
        match &self.whose {
            Whose::Yours => {
                let side = side(self.color);
                if answer.games == 0 {
                    return text::practice::none_of_your_games_as(side);
                }
                let left: u64 = answer.gaps.iter().map(|gap| gap.games).sum();
                [
                    text::practice::as_3(
                        text::games_count(text::Count::of(answer.games as f64)),
                        side,
                    ),
                    text::practice::in_the_repertoire(answer.reached),
                    widgets::format_counted(
                        left as f64,
                        text::practice::LEFT_IT.as_str(),
                        text::practice::LEFT_IT.as_str(),
                    ),
                ]
                .join(" · ")
            }
            Whose::Player { name, .. } => {
                let side = side(!self.color);
                if answer.games == 0 {
                    return text::practice::none_of_s_games_as(name, side);
                }
                let unanswered = answer.gaps.iter().filter(|gap| !gap.prepared).count();
                [
                    text::practice::as_3(
                        text::games_count(text::Count::of(answer.games as f64)),
                        side,
                    ),
                    text::practice::in_the_repertoire(answer.reached),
                    widgets::format_counted(
                        unanswered as f64,
                        text::practice::MOVE_WITHOUT_AN_ANSWER.as_str(),
                        text::practice::MOVES_WITHOUT_AN_ANSWER.as_str(),
                    ),
                ]
                .join(" · ")
            }
        }
    }
}

impl Render for YourGamesCheck {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let Some(answer) = &self.answer else {
            let waiting = match &self.whose {
                Whose::Yours => text::practice::GOING_THROUGH_YOUR_GAMES.text(),
                Whose::Player { name, .. } => text::practice::going_through_s_games(name).into(),
            };
            return pending(&self.loading, waiting, &palette);
        };
        let summary = self.summary(answer);
        let rows: Vec<AnyElement> = answer
            .gaps
            .iter()
            .enumerate()
            .filter_map(|(index, gap)| {
                let step = self.steps.get(gap.step as usize)?.clone();
                let uci = gap.uci.clone();
                let row = line_row(
                    ("repertoire-games-move", index),
                    &step,
                    &gap.san,
                    &reason(gap, &step, &self.whose),
                    &palette,
                )
                .on_click({
                    let (step, uci) = (step.clone(), uci.clone());
                    move |_, window, cx| open_line(&step, &uci, window, cx)
                })
                .test_support();
                // A move the repertoire already has needs no adding.
                let target = self.target.clone();
                let add = (!gap.prepared).then(|| {
                    add_button(("repertoire-games-add", index), &gap.san).on_click(
                        move |_, window, cx| add_to_repertoire(&target, &step, &uci, window, cx),
                    )
                });
                Some(with_add(row, add).into_any_element())
            })
            .collect();
        answered(
            ("repertoire-games-summary", "repertoire-games-moves"),
            summary,
            rows,
            &self.list_scroll,
            &palette,
        )
    }
}
