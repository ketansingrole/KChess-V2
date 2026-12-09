//! What the player does with the game: new game, takeback, resign, sides, the options dialog
//! and the questions asked before a game is thrown away.

use super::page::level_choices;
use super::*;

impl ComputerPage {
    /// Show the game's level in the picker (a resumed game, or one started from the options).
    pub(crate) fn select_level(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let row = self.levels.iter().position(|id| id == self.game.level());
        self.level.update(cx, |state, cx| {
            state.set_selected_index(row.map(IndexPath::new), window, cx)
        });
    }

    /// New game against Stockfish, from the options the player chose.
    pub(crate) fn open_options(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = Current {
            setup: self.game.setup().clone(),
            clock: self.game.clock(),
            color: self.user_color(),
            level: self.game.level().to_string(),
            opponent: self.game.opponent(),
        };
        let page = cx.entity().downgrade();
        let levels = level_choices(cx);
        let options = cx.new(|cx| {
            GameOptions::new(
                current,
                levels,
                move |chosen, window, cx| {
                    page.update(cx, |page, cx| page.start_chosen(chosen, window, cx))
                        .ok();
                },
                window,
                cx,
            )
        });
        options::open(options, window, cx);
    }

    /// Play Stockfish from a position (the board editor's, the analysis board's), as the side to
    /// move, at the level and clock chosen last.
    #[doc(hidden)]
    pub fn start_from(
        &mut self,
        setup: Setup,
        color: Color,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        SessionSaver::when_read(
            self,
            move |this, window, cx| {
                let chosen = Chosen {
                    setup,
                    clock: this.game.clock(),
                    color,
                    level: this.game.level().to_string(),
                    opponent: Opponent::Engine,
                };
                this.start_chosen(chosen, window, cx);
            },
            window,
            cx,
        );
    }

    /// Play Stockfish at `level` as `color` (`white`, `black` or `random`) from the start, with the
    /// clock chosen last.
    pub(crate) fn play_level(
        &mut self,
        level: &str,
        color: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let color = match kchess_games::draw_color(color) {
            Ok(color) => color,
            Err(cause) => return self.log_warn(&cause),
        };
        let level = level.to_string();
        SessionSaver::when_read(
            self,
            move |this, window, cx| {
                let chosen = Chosen {
                    setup: Setup::standard(),
                    clock: this.game.clock(),
                    color,
                    level,
                    opponent: Opponent::Engine,
                };
                this.start_chosen(chosen, window, cx);
            },
            window,
            cx,
        );
    }

    /// Like the page's own New game, a game in progress is only thrown away when confirmed.
    fn start_chosen(&mut self, chosen: Chosen, window: &mut Window, cx: &mut Context<Self>) {
        if self.in_progress() {
            self.pending = Some(chosen);
            self.ask_now(Question::Options, window, cx);
        } else {
            self.begin(chosen, window, cx);
        }
    }

    fn begin(&mut self, chosen: Chosen, window: &mut Window, cx: &mut Context<Self>) {
        self.game.set_level(&chosen.level);
        self.game.set_opponent(chosen.opponent);
        self.out_of_games = None;
        self.game.set_color(chosen.color);
        self.flipped = false;
        self.reset_archive(cx);
        let host = self.host();
        let setup = chosen.setup;
        let effects = self.game.start(Some(setup), Some(chosen.clock), &host);
        self.perform(effects, cx);
        self.select_level(window, cx);
        self.changed(cx);
        // A variant may need the other engine.
        self.check_engine(cx);
    }
    /// The finished game can be reviewed on the analysis board.
    pub(crate) fn can_review(&self) -> bool {
        self.game.result().is_some() && !self.moves().is_empty()
    }

    /// Run an action as its button does, asking first where the button asks.
    pub(crate) fn act(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            Action::TakeBack if self.can_takeback() => self.takeback(cx),
            Action::TakeBack => {}
            Action::Redo if self.game.can_redo() => self.redo(cx),
            Action::Redo => {}
            Action::Resign if self.in_progress() => self.ask(Question::Resign, window, cx),
            Action::Resign => {}
            Action::NewGame => self.ask(Question::NewGame, window, cx),
            Action::SwitchSides => self.ask(Question::SwitchSides, window, cx),
            Action::Flip => self.flip(cx),
            Action::CopyPgn => crate::export::copy_pgn(&self.game_export(), window, cx),
            Action::Review if self.can_review() => self.review_game(window, cx),
            Action::Review => {}
        }
    }

    fn new_game(&mut self, cx: &mut Context<Self>) {
        self.reset_archive(cx);
        self.out_of_games = None;
        let host = self.host();
        let effects = self.game.start(None, None, &host);
        self.perform(effects, cx);
        self.changed(cx);
        self.computer_turn(cx);
    }

    pub(crate) fn takeback(&mut self, cx: &mut Context<Self>) {
        let host = self.host();
        let effects = self.game.takeback(&host);
        self.perform(Ok(effects), cx);
        self.changed(cx);
    }

    fn redo(&mut self, cx: &mut Context<Self>) {
        let host = self.host();
        let effects = self.game.redo(&host);
        self.perform(Ok(effects), cx);
        self.changed(cx);
    }

    fn resign(&mut self, cx: &mut Context<Self>) {
        let effects = self.game.resign();
        self.perform(Ok(effects), cx);
        self.changed(cx);
    }

    pub(crate) fn switch_sides(&mut self, cx: &mut Context<Self>) {
        let other = !self.user_color();
        self.game.set_color(other);
        self.flipped = false;
        self.new_game(cx);
    }

    /// Turn the board to look at the game from the other side; the sides stay as they are.
    fn flip(&mut self, cx: &mut Context<Self>) {
        self.flipped = !self.flipped;
        self.after_change(cx);
    }

    /// Ask before a game in progress is thrown away; otherwise go ahead.
    pub(crate) fn ask(&mut self, question: Question, window: &mut Window, cx: &mut Context<Self>) {
        let needed = match question {
            Question::NewGame | Question::Options => self.in_progress(),
            Question::Resign => true,
            Question::SwitchSides => !self.moves().is_empty(),
        };
        if !needed {
            return self.answer(question, window, cx);
        }
        self.ask_now(question, window, cx);
    }

    fn ask_now(&mut self, question: Question, window: &mut Window, cx: &mut Context<Self>) {
        let other = if self.user_color() == Color::White {
            "White"
        } else {
            "Black"
        };
        let (title, description, label): (SharedString, SharedString, SharedString) = match question
        {
            Question::NewGame => (
                "Start a new game?".into(),
                "Your current game is still in progress and will be lost".into(),
                "New game".into(),
            ),
            Question::Options => (
                "Start a new game?".into(),
                "Your computer game is still in progress and will be lost".into(),
                "New game".into(),
            ),
            Question::Resign => (
                "Resign this game?".into(),
                "Stockfish wins. The game stays on the board so you can go through it.".into(),
                "Resign".into(),
            ),
            Question::SwitchSides => (
                format!(
                    "Play as {}?",
                    if other == "White" { "Black" } else { "White" }
                )
                .into(),
                if self.in_progress() {
                    "Your current game is still in progress. Switching sides starts a new game."
                        .into()
                } else {
                    "Switching sides starts a new game".into()
                },
                "New game".into(),
            ),
        };
        let page = cx.entity().downgrade();
        crate::widgets::open_alert_dialog(window, cx, move |dialog: AlertDialog, _, _| {
            let page = page.clone();
            dialog
                .title(title.clone())
                .description(description.clone())
                .ok_text(label.clone())
                .cancel_text("Cancel")
                .show_cancel(true)
                .on_ok({
                    let page = page.clone();
                    move |_, window, cx| {
                        page.update(cx, |page, cx| {
                            page.asked = None;
                            page.answer(question, window, cx)
                        })
                        .ok();
                        true
                    }
                })
                .on_cancel(move |_, _, cx| {
                    page.update(cx, |page, cx| {
                        page.asked = None;
                        cx.notify();
                    })
                    .ok();
                    true
                })
        });
        self.asked = Some(question);
        self.sync_voice(cx);
    }

    pub(crate) fn answer(
        &mut self,
        question: Question,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match question {
            Question::NewGame => self.new_game(cx),
            Question::Resign => self.resign(cx),
            Question::SwitchSides => self.switch_sides(cx),
            Question::Options => {
                if let Some(chosen) = self.pending.take() {
                    self.begin(chosen, window, cx);
                }
            }
        }
    }
}

impl kchess_ui_nav::page::PageAction for Action {
    fn info(&self) -> kchess_ui_nav::page::ActionInfo {
        use kchess_ui_nav::page::{ActionInfo, ActionRole};
        match self {
            Action::TakeBack => ActionInfo::new("computer:takeback", "Take back", "undo-2", "undo"),
            Action::Redo => {
                ActionInfo::new("computer:redo", "Redo moves", "redo-2", "again forward")
            }
            Action::Resign => ActionInfo::new("computer:resign", "Resign", "flag", "give up"),
            Action::NewGame => {
                ActionInfo::new("computer:new-game", "New game", "rotate-ccw", "restart")
                    .role(ActionRole::New)
            }
            Action::SwitchSides => ActionInfo::new(
                "computer:switch-sides",
                "Switch sides",
                "repeat",
                "colour color",
            ),
            Action::Flip => ActionInfo::flip("computer:flip"),
            Action::CopyPgn => ActionInfo::new(
                "computer:copy-pgn",
                "Copy PGN",
                "copy",
                "game moves clipboard",
            )
            .role(ActionRole::Copy),
            Action::Review => ActionInfo::new(
                "computer:review",
                "Review game",
                "microscope",
                "analyse analysis",
            ),
        }
    }
}
