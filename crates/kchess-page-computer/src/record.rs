//! The game kept: its history entry, archive, export and review, the board's steps, and the
//! unfinished game resumed.

use super::*;

impl Steps for ComputerPage {
    fn steps(&self, _: &App) -> Option<(usize, usize)> {
        Some((self.ply(), self.game.moves().len()))
    }

    fn step_to(&mut self, ply: usize, _: &mut Window, cx: &mut Context<Self>) {
        self.show_ply(ply, cx);
    }

    fn wheel(&mut self) -> &mut view::Wheel {
        &mut self.wheel
    }
}

impl Resumes for ComputerPage {
    fn saver(&mut self) -> &mut SessionSaver<Self> {
        &mut self.saver
    }

    fn snapshot(&mut self, _: &mut Context<Self>) -> SessionDocument {
        SessionDocument::Computer(self.game.session(self.host().now))
    }

    fn resume(&mut self, saved: Option<Sessions>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(mut saved) = saved {
            if let Some(game) = saved.computer.take() {
                match ComputerGame::resume(Some(game.into()), &self.host()) {
                    Ok(game) => {
                        self.end_sound = crate::sound::EndSound::opened(game.over());
                        self.game = game;
                    }
                    Err(cause) => {
                        self.log_warn(&format!("The saved game could not be read: {cause}"))
                    }
                }
            }
            let identity = saved.take_identity(HistoryKind::Computer);
            self.keep_history(identity, cx);
        }
        self.select_level(window, cx);
        self.after_change(cx);
        self.computer_turn(cx);
    }
}

impl ComputerPage {
    /// The game keeps its place in Game history from `identity` (none: a place of its own).
    pub(crate) fn keep_history(&mut self, identity: Option<Identity>, cx: &mut Context<Self>) {
        let Some(source) = self.archive_source() else {
            return;
        };
        let has_play = !self.game.moves().is_empty();
        self.history = Some(HistoryPlace::new(
            HistoryKind::Computer,
            identity,
            true,
            source,
            has_play,
            cx,
        ));
    }

    /// The game as Game history keeps it; none, and a warning, when it cannot be described.
    pub(crate) fn archive_source(&self) -> Option<Snapshot> {
        match self.game.archive_snapshot() {
            Ok(archived) => Some(archived),
            Err(cause) => {
                self.log_warn(&format!(
                    "The game could not be kept in Game history: {cause}"
                ));
                None
            }
        }
    }

    /// The game as its Export saves it and the analysis board opens it: "You" against
    /// `engine`.
    fn played_game(&self, engine: &str) -> PlayedGame {
        let user = self.user_color();
        let (white, black) = computer::players(user, engine);
        let mut game = PlayedGame::new(
            self.game.setup().clone(),
            self.game.moves().to_vec(),
            self.orientation(),
            white,
            black,
        );
        game.ply = Some(self.ply());
        game.result = self.game.outcome();
        game.player = Some(user);
        game
    }

    /// The game an Export saves, named "You" and "Stockfish" (or the player it imitated).
    pub(crate) fn game_export(&self) -> PlayedGame {
        self.played_game(&self.opponent_name())
    }

    /// Who the computer's side is: Stockfish, the player whose openings it plays, or the people
    /// it plays like ("Players rated 1600").
    #[doc(hidden)]
    pub fn opponent_name(&self) -> SharedString {
        match self.game.opponent() {
            Opponent::Player(sparring) => sparring.player.into(),
            Opponent::People(band) => human::name(band).into(),
            Opponent::Engine => SharedString::new_static("Stockfish"),
        }
    }

    /// Who the computer plays as.
    #[doc(hidden)]
    pub fn opponent(&self) -> Opponent {
        self.game.opponent()
    }

    /// Whether the imitated player's games ran out at the move shown; none without one.
    #[doc(hidden)]
    pub fn out_of_their_games(&self) -> Option<bool> {
        self.game.opponent().sparring()?;
        Some(self.out_of_games.is_some_and(|at| at <= self.moves().len()))
    }

    /// Review the game on the analysis board, opened at the move being looked at, with the
    /// level Stockfish played at (or the people it played like).
    pub(crate) fn review_game(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let level = || {
            format!(
                "Stockfish ({})",
                crate::game::engine_level_label(self.game.level())
            )
        };
        let engine = match self.game.opponent() {
            Opponent::Player(sparring) => format!("{} as {}", level(), sparring.player),
            Opponent::People(band) => human::name(band),
            Opponent::Engine => level(),
        };
        let game = self.played_game(&engine);
        kchess_ui_board::analysis::open(
            kchess_ui_board::analysis::Open::Played { game, review: true },
            window,
            cx,
        );
    }
}
