//! Asking for a review and stopping it, saving its mistakes and practising them, and stepping
//! through its labelled moves.

use crate::prefs::ViewPreference;
use kchess_contracts::calls;
use kchess_contracts::check::{ReviewKey, Side};
use kchess_contracts::types::{ReviewRequest, ReviewRequestFields};
use kchess_domain::review::Classification;
use kchess_ui::text;

use gpui_kit::*;
use kchess_contracts::Level;
use shakmaty::Color;

use crate::AnalysisPage;
use crate::core::AppCore;
use crate::reviews::ReviewHandle;

impl AnalysisPage {
    /// Review the main line now; the engine makes way for it.
    pub(crate) fn request_review(&mut self, cx: &mut Context<Self>) {
        crate::prefs::set(
            cx,
            ViewPreference::AnalysisTool(Some(kchess_contracts::types::AnalysisTool::Review)),
        );
        self.review.request_error = None;
        let moves = self.mainline();
        if moves.is_empty() {
            return;
        }
        self.review.requested = self.mainline_key();
        let turn = self.review.requests.start();
        self.search.stop(false, cx);
        let origin = self.review.origin.clone().unwrap_or_default();
        let request = ReviewRequestFields {
            fen: self.root.fen.clone(),
            moves,
            // Fairy-Stockfish reviews the other variants.
            variant: self.fairy_variant(),
            account: origin.game_id.as_ref().and(origin.account.clone()),
            game_id: origin.game_id,
        };
        let asked = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::ReviewRequest {
                request: ReviewRequest::new(request)?,
            })
        }));
        let fallback = self.mainline_key();
        let store = cx.global::<ReviewHandle>().0.clone();
        cx.spawn(async move |this, cx| {
            let asked = asked.await;
            this.update(cx, |this, cx| {
                let current = this.review.requests.is_current(turn);
                match asked {
                    Ok(stored) => {
                        let key = stored.as_ref().map(|stored| stored.key.clone());
                        if let Some(stored) = stored {
                            store.update(cx, |store, cx| {
                                store.cache.remember(stored);
                                cx.notify();
                            });
                        }
                        if current {
                            this.review.shown = key.unwrap_or(fallback);
                        }
                    }
                    Err(cause) => {
                        crate::log::write(
                            Level::Warn,
                            "analysis",
                            &format!("Review request failed: {}", cause.message),
                        );
                        if current {
                            this.review.requested.clear();
                            this.review.request_error = Some(cause.said);
                        }
                    }
                }
                this.reviewed(cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(super) fn cancel_review(&mut self, cx: &mut Context<Self>) {
        self.review.requested.clear();
        let cancel = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::ReviewCancel {
                key: ReviewKey::new(self.mainline_key())?,
            })
        }));
        cx.background_executor()
            .spawn(async move {
                if let Err(cause) = cancel.await {
                    crate::log::write(
                        Level::Warn,
                        "review",
                        &format!("cancelling review failed: {}", cause.message),
                    );
                }
            })
            .detach();
        cx.notify();
    }

    /// Your mistakes in a reviewed game you played are saved for practice once its review is done.
    pub(super) fn save_player_mistakes(&mut self, cx: &mut Context<Self>) {
        let Some(review) = self.review(cx) else {
            return;
        };
        let Some(player) = self
            .review
            .origin
            .as_ref()
            .and_then(|origin| origin.player)
            .map(|player| kchess_domain::color::name(player).to_string())
        else {
            return;
        };
        let key = review.key.clone();
        if !review.complete || !self.review_whole(&review) || self.review.saved_mistakes == key {
            return;
        }
        self.review.saved_mistakes = key.clone();
        let turn = self.review.mistake_answers.start();
        let added = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::AddMistakes {
                review_key: ReviewKey::new(key)?,
                color: kchess_domain::color::from_name(&player).map(Side),
            })
        }));
        cx.spawn(async move |this, cx| {
            let added = added.await;
            this.update(cx, |this, cx| match added {
                Ok(result) => {
                    if !this.review.mistake_answers.is_current(turn) {
                        return;
                    }
                    this.review.mistakes = result.items;
                    cx.notify();
                }
                Err(cause) => {
                    crate::log::write(
                        Level::Warn,
                        "analysis",
                        &format!("Saving your mistakes failed: {}", cause.message),
                    );
                    this.review.saved_mistakes.clear();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Save whichever of those sides is not in practice yet, then practise them on the board.
    pub(super) fn practice_mistakes(&mut self, cx: &mut Context<Self>) {
        let (Some(review), Some(analysed)) = (self.review(cx), self.game_analysis(cx)) else {
            return;
        };
        let (analysis, _) = &*analysed;
        let key = review.key.clone();
        self.review.practice_feedback = None;
        let (_, saved) = self.saved_positions(&key);
        let sides: Vec<&'static str> = self
            .practice_sides(analysis)
            .into_iter()
            .filter(|color| {
                !saved.contains(color) && !self.review.tried.contains(&format!("{key}:{color}"))
            })
            .collect();
        let core = cx.global::<AppCore>().clone();
        cx.spawn(async move |this, cx| {
            let mut failure = None;
            for color in sides {
                let Ok(turn) = this.update(cx, |this, _| this.review.mistake_answers.start())
                else {
                    return;
                };
                match core
                    .request(calls::build(|| {
                        Ok(calls::AddMistakes {
                            review_key: ReviewKey::new(key.clone())?,
                            color: kchess_domain::color::from_name(color).map(Side),
                        })
                    }))
                    .await
                {
                    Ok(result) => {
                        this.update(cx, |this, _| {
                            if this.review.mistake_answers.is_current(turn) {
                                this.review.mistakes = result.items;
                            }
                            if result.added == 0 {
                                this.review.tried.insert(format!("{key}:{color}"));
                            }
                        })
                        .ok();
                    }
                    Err(cause) => {
                        failure = Some(kchess_ui_app::loading::failed("review", &cause));
                        break;
                    }
                }
            }
            this.update(cx, |this, cx| {
                if let Some(cause) = failure {
                    crate::log::write(
                        Level::Warn,
                        "analysis-review",
                        &format!("Adding mistakes failed: {cause}"),
                    );
                    this.review.practice_feedback = Some(cause);
                } else if this.saved_positions(&key).0 == 0 {
                    this.review.practice_feedback =
                        Some(text::analysis::NO_VERIFIED_MISTAKES_TO_PRACTICE.into());
                } else {
                    this.start_practice(&key, cx);
                    // The move list beside the practice card shows the moves around each position.
                    crate::prefs::set(
                        cx,
                        ViewPreference::AnalysisTool(Some(
                            kchess_contracts::types::AnalysisTool::Moves,
                        )),
                    );
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Jump to the next move of `color` with this label, after the one on the board (wrapping).
    pub(super) fn next_labelled(
        &mut self,
        color: Color,
        label: Classification,
        cx: &mut Context<Self>,
    ) {
        let marks = self.review_marks(cx);
        let mut indices: Vec<usize> = marks
            .values()
            .filter(|mark| mark.color == color && mark.classification == Some(label))
            .map(|mark| mark.index)
            .collect();
        indices.sort_unstable();
        let from = self
            .review(cx)
            .and_then(|review| self.review_ply(self.reviewed_plies(&review)))
            .unwrap_or(0);
        if let Some(index) = indices
            .iter()
            .find(|index| **index + 1 > from)
            .or(indices.first())
        {
            self.go_to_ply(index + 1, cx);
        }
    }

    pub(crate) fn step_errors(&mut self, back: bool, cx: &mut Context<Self>) -> bool {
        const ERRORS: [Classification; 3] = [
            Classification::Inaccuracy,
            Classification::Mistake,
            Classification::Blunder,
        ];
        let color = self.orientation;
        let mut indices: Vec<usize> = self
            .review_marks(cx)
            .values()
            .filter(|mark| {
                mark.color == color
                    && mark
                        .classification
                        .is_some_and(|label| ERRORS.contains(&label))
            })
            .map(|mark| mark.index + 1)
            .collect();
        indices.sort_unstable();
        let from = self
            .review(cx)
            .and_then(|review| self.review_ply(self.reviewed_plies(&review)))
            .unwrap_or(0);
        let ply = if back {
            indices
                .iter()
                .rev()
                .find(|ply| **ply < from)
                .or(indices.last())
        } else {
            indices.iter().find(|ply| **ply > from).or(indices.first())
        };
        let Some(&ply) = ply else {
            return false;
        };
        self.go_to_ply(ply, cx);
        true
    }
}
