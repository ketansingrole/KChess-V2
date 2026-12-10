//! The review's data: the main line, the review shown and what is worked out from it, the
//! positions in practice and the players' names.

use kchess_contracts::calls;
use kchess_contracts::check::{Fen, Moves};
use kchess_contracts::types::{Drill, ReviewCurrent, StoredReview};
use kchess_domain::review::GameAnalysis;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui_kit::*;
use kchess_contracts::Level;
use shakmaty::Color;

use super::{Analysed, Chart, Marks, ReviewMark, tablebase_said};
use crate::AnalysisPage;
use crate::core::AppCore;
use crate::game::tree::{moves_of, path_of};
use crate::reviews::ReviewHandle;

impl AnalysisPage {
    /// The main line's moves.
    pub(crate) fn mainline(&self) -> Vec<String> {
        moves_of(&self.root.line_end(""))
    }

    /// The same moves from the same start (and in the same variant) share one review.
    #[doc(hidden)]
    pub fn mainline_key(&self) -> String {
        kchess_domain::records::review::review_key(
            &self.root.fen,
            &self.mainline(),
            self.fairy_variant(),
        )
    }

    /// The review shown, shared with the review store: the same `Rc` until it changes.
    pub(crate) fn review(&self, cx: &App) -> Option<Rc<StoredReview>> {
        cx.global::<ReviewHandle>()
            .0
            .read(cx)
            .shared(&self.review.shown)
    }

    /// The main line as a path: what the marks and the main line's paths are kept for.
    fn mainline_path(&self) -> String {
        self.root.line_end("")
    }

    /// Every path on the main line (`TreeView::mainline`), worked out once per main line.
    pub(crate) fn mainline_paths(&self) -> Rc<HashSet<String>> {
        let line = self.mainline_path();
        let mut memo = self.review.memo.borrow_mut();
        if let Some((known, paths)) = &memo.mainline
            && *known == line
        {
            return paths.clone();
        }
        let moves = moves_of(&line);
        let paths: Rc<HashSet<String>> = Rc::new(
            (1..=moves.len())
                .map(|count| path_of(&moves[..count]))
                .collect(),
        );
        memo.mainline = Some((line, paths.clone()));
        paths
    }

    /// How many times the review's marks were worked out.
    #[cfg(any(test, feature = "test-support"))]
    pub fn review_marks_built(&self) -> usize {
        self.review.memo.borrow().marks_built
    }

    /// Follow the main line's review: the cached one, else the stored one, once looked up.
    pub(crate) fn follow_review(&mut self, cx: &mut Context<Self>) {
        let key = self.mainline_key();
        let store = cx.global::<ReviewHandle>().0.clone();
        if store.read(cx).get(&key).is_some() {
            self.review.shown = key.clone();
        }
        // Held back, the core would refuse it: it is asked for once help is lent (the board
        // follows the online state). Asked for and refused, it was never asked for again.
        if key != self.review.looked_up && Self::assistance_allowed(cx) {
            self.review.looked_up = key.clone();
            self.review.request_error = None;
            self.review.requested.clear();
            let moves = self.mainline();
            if store.read(cx).get(&key).is_none() && !moves.is_empty() {
                let found = cx.global::<AppCore>().request(calls::build(|| {
                    Ok(calls::build(|| {
                        Ok(calls::ReviewGet {
                            fen: Fen::new(self.root.fen.clone())?,
                            moves: Moves::new(moves)?,
                            variant: self.fairy_variant(),
                        })
                    }))
                }));
                let store = store.clone();
                cx.spawn(async move |this, cx| match found.await {
                    Ok(Some(review)) => {
                        this.update(cx, |this, cx| {
                            let shown = review.key.clone();
                            store.update(cx, |store, cx| {
                                store.cache.remember(review);
                                cx.notify();
                            });
                            if this.mainline_key() == key {
                                this.review.shown = shown;
                                this.reviewed(cx);
                            }
                        })
                        .ok();
                    }
                    Ok(None) => {}
                    Err(cause) => crate::log::write(
                        Level::Warn,
                        "review",
                        &format!("loading review failed: {}", cause.message),
                    ),
                })
                .detach();
            }
        }
        let shown = self.review.shown.clone();
        store.update(cx, |store, _| store.pin(&shown));
        self.save_player_mistakes(cx);
    }

    /// The review changed (it streamed in, or another was found): the board's labels follow.
    pub(crate) fn reviewed(&mut self, cx: &mut Context<Self>) {
        self.save_player_mistakes(cx);
        self.redraw(cx);
    }

    /// How many main-line moves the review covers (it may be of a shorter or diverging line).
    pub(crate) fn reviewed_plies(&self, review: &StoredReview) -> usize {
        review
            .moves
            .iter()
            .zip(&self.mainline())
            .take_while(|(reviewed, played)| reviewed == played)
            .count()
    }

    /// The summary applies: the review is of this main line, or of the start of it.
    pub(crate) fn review_whole(&self, review: &StoredReview) -> bool {
        self.reviewed_plies(review) == review.moves.len()
    }

    /// The analysis and classifications of the review shown, worked out once per review.
    pub(crate) fn game_analysis(&self, cx: &App) -> Option<Rc<Analysed>> {
        let review = self.review(cx)?;
        if !Self::assistance_allowed(cx) || review.fen != self.root.fen {
            return None;
        }
        let mut memo = self.review.memo.borrow_mut();
        if let Some((known, analysed)) = &memo.analysed
            && Rc::ptr_eq(known, &review)
        {
            return Some(analysed.clone());
        }
        let analysis = kchess_domain::review::analyse(&review).ok()?;
        let classes = kchess_domain::review::classifications(&review).unwrap_or_default();
        let analysed = Rc::new((analysis, classes));
        memo.analysed = Some((review, analysed.clone()));
        Some(analysed)
    }

    /// The review's verdict on each main-line move, by path, worked out once per review and main
    /// line.
    pub(crate) fn review_marks(&self, cx: &App) -> Marks {
        let (Some(review), Some(analysed)) = (self.review(cx), self.game_analysis(cx)) else {
            return Rc::default();
        };
        let line = self.mainline_path();
        let mut memo = self.review.memo.borrow_mut();
        if let Some((known, known_line, marks)) = &memo.marks
            && Rc::ptr_eq(known, &analysed)
            && *known_line == line
        {
            return marks.clone();
        }
        #[cfg(any(test, feature = "test-support"))]
        {
            memo.marks_built += 1;
        }
        let (analysis, classes) = &*analysed;
        let mut marks = HashMap::new();
        let mainline = moves_of(&line);
        let mut path = String::new();
        for (index, uci) in mainline
            .iter()
            .enumerate()
            .take(self.reviewed_plies(&review))
        {
            if index > 0 {
                path.push(' ');
            }
            path.push_str(uci);
            let Some(verdict) = analysis.moves.get(index) else {
                break;
            };
            marks.insert(
                path.clone(),
                ReviewMark {
                    index,
                    color: verdict.color,
                    classification: classes.get(index).copied().flatten(),
                    tablebase: verdict
                        .judgment
                        .and_then(|_| tablebase_said(&review, index, verdict.color)),
                },
            );
        }
        let marks = Rc::new(marks);
        memo.marks = Some((analysed.clone(), line, marks.clone()));
        marks
    }

    /// The evaluation chart: White's chances after each reviewed move (the start first), and its
    /// labels.
    pub(crate) fn review_chart(&self, cx: &App) -> Option<Chart> {
        let review = self.review(cx)?;
        let analysed = self.game_analysis(cx)?;
        let (analysis, _) = &*analysed;
        let plies = self.reviewed_plies(&review);
        if plies == 0 {
            return None;
        }
        let moves = &analysis.moves[..plies.min(analysis.moves.len())];
        let points = std::iter::once(analysis.start_chances)
            .chain(moves.iter().map(|verdict| verdict.chances))
            .collect();
        let judgments = moves.iter().map(|verdict| verdict.judgment).collect();
        Some((points, judgments))
    }

    /// The board's position along the reviewed main line (0 is the start), or none off it.
    pub(crate) fn review_ply(&self, reviewed: usize) -> Option<usize> {
        let moves = moves_of(&self.path);
        if moves.len() > reviewed {
            return None;
        }
        let mainline = self.mainline();
        moves
            .iter()
            .zip(&mainline)
            .all(|(shown, main)| shown == main)
            .then_some(moves.len())
    }

    /// The main-line position after `ply` moves.
    pub(crate) fn go_to_ply(&mut self, ply: usize, cx: &mut Context<Self>) {
        let mainline = self.mainline();
        let path = path_of(&mainline[..ply.min(mainline.len())]);
        self.go_to(&path, cx);
    }

    /// The review queue is working on this game.
    pub(crate) fn reviewing(&self, cx: &App) -> Option<ReviewCurrent> {
        cx.global::<ReviewHandle>()
            .0
            .read(cx)
            .progress(&self.mainline_key())
            .cloned()
    }

    /// This review's positions already in practice, and the sides they are from.
    pub(super) fn saved_positions(&self, key: &str) -> (usize, HashSet<&'static str>) {
        let prefix = format!("{key}:");
        let items: Vec<&Drill> = self
            .review
            .mistakes
            .iter()
            .filter(|item| item.id.starts_with(&prefix))
            .collect();
        let sides = items
            .iter()
            .map(|item| kchess_domain::color::name(kchess_domain::rules::fen_turn(&item.fen)))
            .collect();
        (items.len(), sides)
    }

    /// The sides whose labelled moves the review puts into practice: yours, or both in a game you
    /// did not play.
    pub(super) fn practice_sides(&self, analysis: &GameAnalysis) -> Vec<&'static str> {
        let player = self.review.origin.as_ref().and_then(|origin| origin.player);
        let sides = match player {
            Some(player) => vec![player],
            None => vec![Color::White, Color::Black],
        };
        sides
            .into_iter()
            .filter(|color| {
                let side = analysis.side(*color);
                side.inaccuracy + side.mistake + side.blunder > 0
            })
            .map(kchess_domain::color::name)
            .collect()
    }

    /// The players' names: from where the game came from, or else its PGN headers.
    pub(crate) fn player_name(&self, color: Color) -> String {
        self.review
            .origin
            .as_ref()
            .and_then(|origin| origin.name(color))
            .map(str::to_string)
            .or_else(|| {
                let header = self.header(if color == Color::White {
                    "White"
                } else {
                    "Black"
                });
                (!header.is_empty()).then_some(header)
            })
            .unwrap_or_else(|| {
                if color == Color::White {
                    "White"
                } else {
                    "Black"
                }
                .into()
            })
    }

    /// Whether a review can start: with a local engine, or from Lichess's analysis of a
    /// Lichess game, which needs none.
    pub(super) fn can_review(&self) -> bool {
        self.engine_ready()
            || self
                .review
                .origin
                .as_ref()
                .and_then(|origin| origin.game_id.as_deref())
                .is_some_and(|id| !kchess_domain::chesscom::is_game_id(id))
    }

    /// Whether the reviewed game has saved positions or a side not yet practised.
    pub(super) fn mistakes_to_practice(&self, key: &str, analysis: &GameAnalysis) -> bool {
        let (count, _) = self.saved_positions(key);
        count > 0
            || self
                .practice_sides(analysis)
                .iter()
                .any(|color| !self.review.tried.contains(&format!("{key}:{color}")))
    }
}
