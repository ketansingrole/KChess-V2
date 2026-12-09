//! Practice with the computer on the analysis board: from the position shown, a game against
//! Stockfish at full strength in which each of your moves is rated as you play it, with a hint
//! and a takeback. The session is `kchess_domain::games::practice`; this page sends the searches
//! it asks for (`bestLine`), adds both sides' moves to the tree as a line from the position
//! practice started in, and shows the rating on the board and in the card above the moves.

use kchess_ui::space;
use kchess_ui::type_scale;
use std::time::Instant;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::Level;
use kchess_contracts::calls;
use kchess_contracts::check::Moves;
use kchess_domain::games::Host;
use kchess_domain::games::computer::Effect;
use kchess_domain::games::practice::{Line, Practice, Rating, Request};
use kchess_domain::variant::Setup;
use shakmaty::{Color, Square};

use super::AnalysisPage;
use super::review::classification_look;
use crate::board::Badge;
use crate::core::AppCore;
use crate::theme::Palette;
use kchess_ui::icon;

pub(crate) struct ComputerPractice {
    practice: Practice,
    /// The tree's path at the start and after each move since, so a takeback goes back along
    /// the line the tree holds.
    paths: Vec<String>,
    /// The moves before practice started.
    base: usize,
    /// The search running; dropping it drops its answer.
    search: Option<Task<()>>,
    hinted: bool,
    error: Option<String>,
    /// The board's orientation before practice, given back when it stops.
    orientation: Color,
    started: Instant,
}

impl ComputerPractice {
    fn at_end(&self) -> &str {
        self.paths.last().map_or("", String::as_str)
    }

    /// The index in the moves of the move that reached `path`, when practice played it.
    fn index_of(&self, path: &str) -> Option<usize> {
        let step = self.paths.iter().skip(1).position(|kept| kept == path)?;
        Some(self.base + step)
    }
}

/// The square a UCI move starts from.
fn from_square(uci: &str) -> Option<Square> {
    uci.get(0..2)?.parse().ok()
}

impl AnalysisPage {
    fn practice_host(&self, started: Instant, cx: &App) -> Host {
        Host {
            now: started.elapsed().as_secs_f64() * 1000.,
            allowed: Self::assistance_allowed(cx),
            ready: self.engine_ready(),
        }
    }

    /// The position shown can be practised: chess or Chess960, a game still going on, the
    /// engine ready and allowed.
    #[doc(hidden)]
    pub fn can_practise_computer(&self, cx: &App) -> bool {
        self.standard_rules()
            && self.engine_ready()
            && Self::assistance_allowed(cx)
            && super::game_over(self.position().as_ref()).is_none()
    }

    /// Practise from the position shown, playing the side to move.
    pub(crate) fn start_computer_practice(&mut self, cx: &mut Context<Self>) {
        self.stop_computer_practice(cx);
        self.stop_practice(cx);
        let setup = Setup {
            variant: self.root.variant(),
            fen: self.root.fen.clone(),
        };
        let moves = super::moves_of(&self.path);
        let started = Instant::now();
        let host = self.practice_host(started, cx);
        let practice = match Practice::new(setup, moves, &host) {
            Ok(practice) => practice,
            Err(cause) => {
                crate::log::write(Level::Warn, "practice", &cause);
                return;
            }
        };
        let base = practice.moves().len();
        let orientation = self.orientation;
        self.orientation = practice.color();
        self.computer = Some(ComputerPractice {
            practice,
            paths: vec![self.path.clone()],
            base,
            search: None,
            hinted: false,
            error: None,
            orientation,
            started,
        });
        // The analysis engine would tell the moves: it rests while you practise.
        self.analyse(cx);
        self.computer_next(cx);
        self.redraw(cx);
    }

    pub(crate) fn stop_computer_practice(&mut self, cx: &mut Context<Self>) {
        let Some(computer) = self.computer.take() else {
            return;
        };
        self.orientation = computer.orientation;
        let effects = computer.practice.stop();
        if effects.contains(&Effect::StopEngine) {
            stop_engine(cx);
        }
        self.analyse(cx);
        self.redraw(cx);
    }

    /// Another game on the board, the practice line deleted or undone, or a live game starting,
    /// ends practice.
    pub(super) fn check_computer_practice(&mut self, cx: &mut Context<Self>) {
        let Some(computer) = &self.computer else {
            return;
        };
        let end = computer.at_end().to_string();
        if self.root.existing_path(&end) != end || !Self::assistance_allowed(cx) {
            self.stop_computer_practice(cx);
        }
    }

    /// The board shows the position practice is at.
    fn at_computer_position(&self) -> bool {
        self.computer
            .as_ref()
            .is_some_and(|computer| computer.at_end() == self.path)
    }

    /// A move made on the board at the position practised: `Some(kept)` when practice took it,
    /// `None` to play it as usual (the board shows another position).
    pub(super) fn computer_attempt(&mut self, uci: &str, cx: &mut Context<Self>) -> Option<bool> {
        if !self.at_computer_position() {
            return None;
        }
        let computer = self.computer.as_mut()?;
        let host = Host {
            now: computer.started.elapsed().as_secs_f64() * 1000.,
            allowed: Self::assistance_allowed(cx),
            ready: self.engine_ready == Some(true),
        };
        let (played, effects) = computer.practice.play(uci, &host);
        if !played {
            // Not yours to play now: the board played it at once, and it goes back off.
            self.redraw(cx);
            self.board.update(cx, |board, cx| board.undo_move(cx));
            return Some(false);
        }
        computer.hinted = false;
        computer.error = None;
        let kept = self.play_move(uci, cx);
        if let Some(computer) = &mut self.computer {
            computer.paths.push(self.path.clone());
        }
        self.computer_effects(effects, cx);
        Some(kept)
    }

    /// Carry out what the session asks, then send the search due next. A stop is sent only when
    /// no search follows: a new one supersedes the one before, and a stop the core ran after it
    /// would end the new one.
    fn computer_effects(&mut self, effects: Vec<Effect>, cx: &mut Context<Self>) {
        let mut stop = false;
        for effect in effects {
            match effect {
                Effect::StopEngine => stop = true,
                Effect::Moved { computer: true, .. } => self.computer_moved(cx),
                Effect::Failed => {
                    if let Some(computer) = &mut self.computer
                        && computer.error.is_none()
                    {
                        computer.error = Some("The engine stopped".into());
                    }
                }
                Effect::Moved { .. }
                | Effect::ComputerTurn
                | Effect::Flagged
                | Effect::Cancelled => {}
            }
        }
        if !self.computer_next(cx) && stop {
            if let Some(computer) = &mut self.computer {
                computer.search = None;
            }
            stop_engine(cx);
        }
        self.redraw(cx);
    }

    /// The engine's move, played: added to the tree after the practice line.
    fn computer_moved(&mut self, cx: &mut Context<Self>) {
        let Some(computer) = &self.computer else {
            return;
        };
        let (Some(uci), end) = (
            computer.practice.moves().last().cloned(),
            computer.at_end().to_string(),
        ) else {
            return;
        };
        let shown_end = self.path == end;
        let Some(next) = self.root.add_move(&end, &uci) else {
            return;
        };
        if let Some(computer) = &mut self.computer {
            computer.paths.push(next.clone());
        }
        // Looking elsewhere in the tree, you are brought back to the game.
        self.path = next;
        if shown_end && !self.quiet_moves {
            self.move_sound(cx);
        }
        self.changed(cx);
    }

    /// Send the search the session asks for next; whether one started.
    fn computer_next(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(computer) = &mut self.computer else {
            return false;
        };
        let host = Host {
            now: computer.started.elapsed().as_secs_f64() * 1000.,
            allowed: Self::assistance_allowed(cx),
            ready: self.engine_ready == Some(true),
        };
        let request = match computer.practice.next(&host) {
            Ok(Some(request)) => request,
            Ok(None) => return false,
            Err(cause) => {
                crate::log::write(Level::Warn, "practice", &cause);
                return false;
            }
        };
        let search = cx.global::<AppCore>().request(calls::BestLine {
            moves: Moves(request.moves.clone()),
            options: Some((&request.options).into()),
        });
        computer.search = Some(cx.spawn(async move |this, cx| {
            let reply = search.await;
            this.update(cx, |this, cx| this.computer_answer(&request, reply, cx))
                .ok();
        }));
        true
    }

    fn computer_answer(
        &mut self,
        request: &Request,
        reply: Result<kchess_contracts::types::BestLine, kchess_contracts::CoreError>,
        cx: &mut Context<Self>,
    ) {
        let Some(computer) = &mut self.computer else {
            return;
        };
        computer.search = None;
        let host = Host {
            now: computer.started.elapsed().as_secs_f64() * 1000.,
            allowed: Self::assistance_allowed(cx),
            ready: self.engine_ready == Some(true),
        };
        let effects = match reply {
            Ok(line) => computer.practice.answer(
                request,
                Line {
                    uci: line.uci,
                    score: line.score,
                },
                &host,
            ),
            Err(cause) => {
                let effects = computer.practice.failed_search(request);
                if effects.contains(&Effect::Failed) {
                    crate::log::write(
                        Level::Warn,
                        "practice",
                        &format!("The engine's search failed: {}", cause.message),
                    );
                    computer.error = Some(cause.message);
                }
                effects
            }
        };
        self.computer_effects(effects, cx);
    }

    /// Take back your last move, and the engine's reply to it.
    pub(crate) fn computer_takeback(&mut self, cx: &mut Context<Self>) {
        let Some(computer) = &mut self.computer else {
            return;
        };
        let host = Host {
            now: computer.started.elapsed().as_secs_f64() * 1000.,
            allowed: Self::assistance_allowed(cx),
            ready: self.engine_ready == Some(true),
        };
        let effects = computer.practice.takeback(&host);
        if effects.is_empty() {
            return;
        }
        // The search taken back is not answered.
        computer.search = None;
        computer.hinted = false;
        computer.error = None;
        let kept = computer.practice.moves().len() - computer.base;
        computer.paths.truncate(kept + 1);
        let path = computer.at_end().to_string();
        self.go_to(&path, cx);
        self.computer_effects(effects, cx);
    }

    fn computer_hint(&mut self, cx: &mut Context<Self>) {
        if let Some(computer) = &mut self.computer {
            computer.hinted = true;
        }
        if !self.at_computer_position() {
            self.computer_back(cx);
        }
        self.redraw(cx);
    }

    fn computer_back(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.computer.as_ref().map(|c| c.at_end().to_string()) {
            self.go_to(&path, cx);
        }
    }

    /// What the board shows while practising: the rating of your move shown, and the piece to
    /// move once hinted.
    pub(super) fn computer_shapes(&self, dark: bool) -> Option<(Option<Badge>, Option<Square>)> {
        let computer = self.computer.as_ref()?;
        let badge = computer
            .index_of(&self.path)
            .and_then(|index| computer.practice.rating(index))
            .zip(super::now_square(&self.node().uci, 2..4))
            .map(|(rating, square)| {
                let (_, glyph, color) = classification_look(rating.classification(), dark);
                Badge {
                    square,
                    glyph,
                    color,
                }
            });
        let hint = (computer.hinted && self.at_computer_position())
            .then(|| computer.practice.hint().and_then(from_square))
            .flatten();
        Some((badge, hint))
    }

    /// A move's SAN where practice played it, by its index in the moves.
    fn practice_san(&self, index: usize, uci: &str) -> Option<String> {
        let computer = self.computer.as_ref()?;
        let path = computer.paths.get(index.checked_sub(computer.base)?)?;
        let fen = &self.root.node_at(path).fen;
        let position = kchess_domain::rules::setup_start(self.root.variant(), fen)?;
        kchess_domain::position::play_uci(&position, uci).map(|played| played.san)
    }

    /// What the card says of your latest move: its rating, and the engine's move where it was
    /// not the best.
    fn rated_line(&self, palette: &Palette) -> Option<AnyElement> {
        let computer = self.computer.as_ref()?;
        let practice = &computer.practice;
        let (index, rating) = practice.last_move()?;
        if index < computer.base {
            return None;
        }
        let rating = rating?;
        let played = practice.moves().get(index)?;
        let san = self.practice_san(index, played)?;
        let (_, glyph, tone) = classification_look(rating.classification(), palette.dark);
        let best = practice
            .best_at(index)
            .filter(|_| !matches!(rating, Rating::Best))
            .and_then(|best| self.practice_san(index, best));
        let rated = SharedString::from(format!(
            "{san}{} {}",
            glyph_after(rating, glyph),
            rating.label()
        ));
        Some(
            h_flex()
                .flex_wrap()
                .gap(space::XS)
                .text_size(type_scale::BODY)
                .child(
                    div()
                        .id("practice-rating")
                        .test_support()
                        .aria_label(rated.clone())
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(tone)
                        .child(rated),
                )
                .children(best.map(|best| {
                    div()
                        .text_color(palette.text_muted)
                        .child(format!("Best was {best}"))
                }))
                .into_any_element(),
        )
    }

    /// The card in place of the engine's lines while practising.
    pub(super) fn render_computer_practice(
        &self,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let Some(computer) = &self.computer else {
            return div().into_any_element();
        };
        let practice = &computer.practice;
        let head = h_flex()
            .gap(space::S)
            .min_h(px(24.))
            .text_size(type_scale::BODY)
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child("Practice with the computer"),
            )
            .child(div().flex_1())
            .child(
                Button::new("stop-computer-practice")
                    .ghost()
                    .small()
                    .icon(icon("x"))
                    .tooltip("Stop practice")
                    .accessibility_label("Stop practice")
                    .on_click(cx.listener(|this, _, _, cx| this.stop_computer_practice(cx))),
            );
        let (status, color): (SharedString, Hsla) = if let Some(error) = &computer.error {
            (error.clone().into(), palette.error)
        } else if let Some(verdict) = practice.game().result() {
            (SharedString::new_static(verdict.title), palette.text)
        } else if practice.engine_turn() {
            (
                SharedString::new_static("The computer is thinking"),
                palette.text_muted,
            )
        } else {
            (SharedString::new_static("Your move"), palette.text)
        };
        let status = div()
            .id("practice-status")
            .test_support()
            .aria_label(status.clone())
            .text_size(type_scale::HEADLINE)
            .font_weight(FontWeight::MEDIUM)
            .text_color(color)
            .child(status);
        let went_wrong = practice
            .last_move()
            .and_then(|(_, rating)| rating)
            .is_some_and(Rating::went_wrong);
        let can_take_back = practice
            .last_move()
            .is_some_and(|(index, _)| index >= computer.base);
        let at_position = self.at_computer_position();
        let actions = h_flex()
            .flex_wrap()
            .gap(space::S)
            .when(!at_position, |row| {
                row.child(
                    Button::new("practice-back-to-game")
                        .primary()
                        .small()
                        .label("Back to the game")
                        .on_click(cx.listener(|this, _, _, cx| this.computer_back(cx))),
                )
            })
            .child(
                Button::new("computer-practice-hint")
                    .small()
                    .when(computer.hinted, |button| button.primary())
                    .when(!computer.hinted, |button| button.outline())
                    .label("Hint")
                    .disabled(practice.hint().is_none())
                    .on_click(cx.listener(|this, _, _, cx| this.computer_hint(cx))),
            )
            .child(
                Button::new("computer-practice-takeback")
                    .small()
                    .when(went_wrong, |button| button.primary())
                    .when(!went_wrong, |button| button.outline())
                    .label("Take back")
                    .disabled(!can_take_back)
                    .on_click(cx.listener(|this, _, _, cx| this.computer_takeback(cx))),
            );
        v_flex()
            .gap(space::S)
            .child(head)
            .child(status)
            .children(self.rated_line(palette))
            .child(actions)
            .into_any_element()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn computer_practice_for_test(&self) -> Option<(Vec<String>, Option<Rating>)> {
        let practice = &self.computer.as_ref()?.practice;
        let rating = practice.last_move().and_then(|(_, rating)| rating);
        Some((practice.moves().to_vec(), rating))
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn computer_busy_for_test(&self) -> bool {
        self.computer
            .as_ref()
            .is_some_and(|computer| computer.practice.busy())
    }
}

/// The rating's glyph after the move, as a review writes it; none for a best or good move.
fn glyph_after(rating: Rating, glyph: &'static str) -> &'static str {
    if matches!(rating, Rating::Best | Rating::Good) {
        ""
    } else {
        glyph
    }
}

/// Stop the computer's search this window asked for.
fn stop_engine(cx: &mut App) {
    let stop = cx.global::<AppCore>().request(calls::StopEngine {});
    cx.background_executor()
        .spawn(async move {
            if let Err(cause) = stop.await {
                crate::log::write(
                    Level::Warn,
                    "practice",
                    &format!("Stopping the engine failed: {}", cause.message),
                );
            }
        })
        .detach();
}

#[cfg(test)]
mod tests {
    use super::{Rating, from_square, glyph_after};
    use shakmaty::Square;

    #[test]
    fn a_best_or_good_move_gets_no_glyph() {
        assert_eq!(glyph_after(Rating::Best, "!"), "");
        assert_eq!(glyph_after(Rating::Good, "!"), "");
        for rating in [Rating::Inaccuracy, Rating::Mistake, Rating::Blunder] {
            assert_eq!(glyph_after(rating, "?"), "?", "{rating:?}");
        }
    }

    #[test]
    fn a_move_starts_from_its_first_square() {
        assert_eq!(from_square("g1f3"), Some(Square::G1));
        assert_eq!(from_square("N@f3"), None);
        assert_eq!(from_square("g"), None);
    }
}
