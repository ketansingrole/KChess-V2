//! The game as played: the player's moves, the position shown and what follows a change.

use super::*;

impl ComputerPage {
    pub(crate) fn play(&mut self, uci: &str, cx: &mut Context<Self>) {
        // Not before the saved game is restored, which would replace the move.
        if !self.saver.loaded() {
            self.after_change(cx);
            return self.board.update(cx, |board, cx| board.undo_move(cx));
        }
        let host = self.host();
        let (played, effects) = self.game.play(uci, &host);
        self.perform(Ok(effects), cx);
        if !played {
            // Put the piece back where the position says it is: the board played it at once,
            // and a refusal while it is still your turn redraws the same position.
            self.after_change(cx);
            self.board.update(cx, |board, cx| board.undo_move(cx));
        }
        self.changed(cx);
    }

    /// A move typed as SAN or UCI.
    pub(crate) fn typed_move(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.interactive() {
            return;
        }
        let position = self.position_at(self.ply());
        if let Some(uci) = self.moves.take(position.as_ref(), window, cx) {
            self.play(&uci, cx);
        }
    }

    pub(crate) fn moves(&self) -> Vec<String> {
        self.game.moves().to_vec()
    }

    pub(crate) fn ply(&self) -> usize {
        self.game.ply()
    }

    /// Sound the low-time warning as the player's clock runs low.
    fn warn_low_time(&mut self, cx: &mut Context<Self>) {
        let host = self.host();
        if self.game.over() {
            return;
        }
        let color = self.user_color();
        let initial = self.game.clock().map_or(0., |clock| clock.minutes) * 60.;
        let remaining = self.game.remaining(color, host.now);
        self.low_time.warn(color, remaining, initial, cx);
    }

    pub(crate) fn user_color(&self) -> Color {
        self.game.color()
    }

    /// The side at the bottom of the board: the player's, unless turned.
    pub(crate) fn orientation(&self) -> Color {
        if self.flipped {
            !self.user_color()
        } else {
            self.user_color()
        }
    }

    #[doc(hidden)]
    pub fn setup_variant(&self) -> Variant {
        self.game.setup().variant
    }

    /// The FEN the game started from.
    #[cfg(any(test, feature = "test-support"))]
    pub fn setup_fen(&self) -> String {
        self.game.setup().fen.clone()
    }

    pub(crate) fn thinking(&self) -> bool {
        self.game.thinking()
    }

    /// The position after the first `ply` moves.
    pub(crate) fn position_at(&self, ply: usize) -> Option<shakmaty::variant::VariantPosition> {
        view::board_position_at(self.game.board(), ply)
    }

    pub(crate) fn sans(&self) -> Vec<String> {
        self.game.board().sans().to_vec()
    }

    /// The player may move now: it is their turn at the latest position, and not before the
    /// saved game is restored, which would replace the move (and nothing is saved before then).
    pub(crate) fn interactive(&self) -> bool {
        self.saver.loaded()
            && self.engine == Engine::Ready
            && self.allowed
            && !self.game.over()
            && self.ply() == self.moves().len()
            && self
                .position_at(self.ply())
                .is_some_and(|position| shakmaty::Position::turn(&position) == self.user_color())
    }

    /// A move of the player's is on the board.
    pub(crate) fn can_takeback(&self) -> bool {
        let moves = self.moves().len();
        let user_to_move = self
            .position_at(moves)
            .is_some_and(|position| shakmaty::Position::turn(&position) == self.user_color());
        !self.game.flagged() && (moves >= 2 || (moves == 1 && !user_to_move))
    }

    pub(crate) fn in_progress(&self) -> bool {
        !self.moves().is_empty() && self.game.result().is_none()
    }

    /// The game changed: show it, keep the clocks running, save it shortly and keep its place in
    /// Game history up to date.
    pub(crate) fn changed(&mut self, cx: &mut Context<Self>) {
        let player = self.user_color();
        self.end_sound
            .changed(self.game.outcome(), Some(player), cx);
        self.after_change(cx);
        SessionSaver::changed(self, cx);
        let has_play = !self.moves().is_empty();
        if let Some(source) = self.archive_source()
            && let Some(history) = &mut self.history
        {
            history.save(false, source, has_play, cx);
        }
    }

    /// A new game starts: the one before keeps its place in history and this one gets its own.
    /// After a saved game that could not be read, this one is the player's to keep.
    pub(crate) fn reset_archive(&mut self, cx: &mut Context<Self>) {
        self.saver.open();
        if self.history.is_none() {
            return self.keep_history(None, cx);
        }
        let has_play = !self.moves().is_empty();
        if let Some(source) = self.archive_source()
            && let Some(history) = &mut self.history
        {
            history.reset(source, has_play, cx);
        }
    }

    pub(crate) fn after_change(&mut self, cx: &mut Context<Self>) {
        let interactive = self.interactive();
        let live = self.game.result().is_none();
        let mut state = view::board_state(
            self.game.setup(),
            &self.moves(),
            self.ply(),
            self.orientation(),
            interactive.then_some(self.user_color()),
        );
        // While Stockfish thinks, a move can be queued for the next turn, from the moment the
        // player's move is on the board.
        let premove = (live && self.ply() == self.moves().len()).then_some(self.user_color());
        surface::board_options(&mut state, live, premove, cx);
        self.board
            .update(cx, |board, cx| board.set_state(state, cx));
        self.sync_voice(cx);
        let running = self.game.timed() && !self.game.over();
        if running && self.ticker.is_none() {
            self.ticker = Some(crate::timer::every(crate::timer::TICK, cx, |this, cx| {
                let host = this.host();
                let effects = this.game.expire(host.now);
                let acted = !effects.is_empty();
                this.perform(Ok(effects), cx);
                this.warn_low_time(cx);
                let shown = [Color::White, Color::Black].map(|color| this.clock_text(color));
                if this.faces.changed(shown) || acted {
                    cx.notify();
                }
                if this.game.over() {
                    this.ticker = None;
                    this.changed(cx);
                    return false;
                }
                true
            }));
        } else if !running {
            self.ticker = None;
        }
        cx.notify();
    }

    pub(crate) fn show_ply(&mut self, ply: usize, cx: &mut Context<Self>) {
        self.game.show_ply(ply);
        self.changed(cx);
    }
}
