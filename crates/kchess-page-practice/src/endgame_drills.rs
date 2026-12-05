//! Endgame drills: endgames you must convert (or hold) against Stockfish at
//! full strength, from positions checked to be won or drawn: the shared drills, or the endgames
//! your own games let slip (`EndgameDrills::yours`). Results are runs the core keeps.

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::Level;
use kchess_contracts::types::RunKind;
use kchess_domain::training::endgames::{self, Status};
use kchess_ui_app::runs::Records;
use shakmaty::Color;

use super::endgame_board::{Shown, taken_back};
use super::endgames::{Drill, TrainerEvent, drills, finished};
use super::engine_move::{EngineMove, HasEngine};
use super::run::{self, TrainingItem};
use crate::board::{BoardEvent, BoardState, ChessBoard};
use crate::settings::{SettingsChanged, SettingsHandle};
use crate::theme::Palette;
use crate::voice::moves::{
    Access, BoardBar, Offer, Said, Turn, VoiceMoves, board_bar, offered_grammar,
};
use crate::widgets::{self, Tone};
use kchess_domain::voice::PuzzleCommand;
use kchess_ui::icon;
use kchess_ui_nav::play_layout::{PANEL_MAX, PANEL_MIN, PlayLayout, tab_bar_height};

pub(crate) const GROUPS: [&str; 3] = ["Basic mates", "Pawn endings", "Rook endings"];

use kchess_domain::training::endgames::san_from;

/// A drill's actions, as its buttons offer them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DrillAction {
    Hint,
    TakeBack,
    Flip,
    Restart,
}

pub struct EndgameDrills {
    /// The drills listed, each in one of `groups`.
    set: Vec<Drill>,
    groups: Vec<&'static str>,
    drill: Drill,
    moves: Vec<String>,
    hint: Option<String>,
    flipped: bool,
    records: Records,
    recorded: bool,
    engine: EngineMove,
    board: Entity<ChessBoard>,
    move_box: crate::game::surface::MoveBox,
    /// Spoken moves, and the drill's Hint and Restart said aloud.
    voice: VoiceMoves,
    layout: PlayLayout,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<TrainerEvent> for EndgameDrills {}

impl HasEngine for EndgameDrills {
    fn engine(&mut self) -> &mut EngineMove {
        &mut self.engine
    }
}

impl EndgameDrills {
    /// The shared drills.
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> EndgameDrills {
        Self::of(drills().to_vec(), GROUPS.to_vec(), window, cx)
    }

    /// `set`, listed under `groups` in that order: the endgames of your games, say. Not empty.
    pub(crate) fn of(
        set: Vec<Drill>,
        groups: Vec<&'static str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> EndgameDrills {
        let board = cx.new(|_| ChessBoard::new(BoardState::start()));
        let (move_box, typed) = crate::game::surface::MoveBox::new(Self::typed_move, window, cx);
        let settings = cx.global::<SettingsHandle>().0.clone();
        let voice = crate::voice::handle(cx);
        let subscriptions = vec![
            cx.subscribe(&voice, |this, _, event: &crate::voice::VoiceEvent, cx| {
                this.voice_heard(event, cx)
            }),
            cx.observe(&voice, |_, _, cx| cx.notify()),
            cx.subscribe(&board, |this, _, event: &BoardEvent, cx| {
                if let BoardEvent::Move(uci) = event {
                    this.on_move(uci, cx);
                }
            }),
            typed,
            cx.subscribe(&settings, |this, _, _: &SettingsChanged, cx| {
                this.redraw(cx)
            }),
        ];
        let first = set.first().cloned().unwrap_or_else(|| drills()[0].clone());
        let mut page = EndgameDrills {
            set,
            groups,
            drill: first,
            moves: Vec::new(),
            hint: None,
            flipped: false,
            records: Records::default(),
            recorded: false,
            engine: EngineMove::default(),
            board,
            move_box,
            voice: VoiceMoves::new(crate::voice::VoiceSource::Endgames, cx),
            layout: PlayLayout::under(tab_bar_height::<crate::Tab>),
            _subscriptions: subscriptions,
        };
        page.records.load(
            RunKind::Endgame,
            "practice",
            |this: &mut Self| &mut this.records,
            cx,
        );
        EngineMove::check(cx);
        page.redraw(cx);
        page.engine_turn(cx);
        page
    }

    /// The drill on the board.
    #[cfg(any(test, feature = "test-support"))]
    pub fn drill(&self) -> &Drill {
        &self.drill
    }

    /// Where the drill stands, its title and detail, whose turn it is. A drill whose position
    /// cannot be read stands nowhere: nothing to play, nothing over.
    fn status_after(&self, moves: &[String]) -> Status {
        let drill = &self.drill;
        endgames::evaluate(&drill.fen, moves, &drill.player, &drill.goal).unwrap_or_else(|cause| {
            crate::log::write(
                Level::Warn,
                "endgame-drill",
                &format!("{}: {cause}", drill.id),
            );
            Status {
                over: false,
                success: None,
                title: String::new(),
                detail: None,
                turn: "",
                fen: String::new(),
            }
        })
    }

    fn status(&self) -> Status {
        self.status_after(&self.moves)
    }

    fn player(&self) -> Color {
        kchess_domain::color::from_name(&self.drill.player).unwrap_or(Color::White)
    }

    fn your_turn(&self) -> bool {
        let status = self.status();
        !status.over && status.turn == self.drill.player
    }

    fn restart(&mut self, next: Option<Drill>, cx: &mut Context<Self>) {
        self.engine.cancel(cx);
        if let Some(next) = next {
            self.drill = next;
        }
        self.moves.clear();
        self.hint = None;
        self.recorded = false;
        self.flipped = false;
        self.moved(cx);
    }

    /// After every change of the moves (`watch(moves)`): the engine's turn, and the record.
    fn moved(&mut self, cx: &mut Context<Self>) {
        self.engine_turn(cx);
        self.record(cx);
        self.redraw(cx);
    }

    /// Stockfish answers whenever it is its turn.
    fn engine_turn(&mut self, cx: &mut Context<Self>) {
        let status = self.status();
        if status.over || status.turn == self.drill.player || self.engine.thinking {
            return;
        }
        let (fen, moves) = (self.drill.fen.clone(), self.moves.clone());
        EngineMove::ask(
            self,
            &fen,
            &moves,
            350,
            true,
            |this, reply, cx| {
                this.moves.push(reply);
                let san = san_from(&this.drill.fen, &this.moves);
                crate::sound::move_sound(san.last().map_or("", String::as_str), cx);
                this.moved(cx);
            },
            cx,
        );
    }

    fn on_move(&mut self, uci: &str, cx: &mut Context<Self>) {
        if !self.your_turn() {
            self.redraw(cx);
            return;
        }
        self.hint = None;
        self.moves.push(uci.to_string());
        let san = san_from(&self.drill.fen, &self.moves);
        crate::sound::move_sound(san.last().map_or("", String::as_str), cx);
        self.moved(cx);
    }

    fn typed_move(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let variant = kchess_domain::variant::Variant::Standard;
        let position = kchess_domain::rules::setup_start(variant, &self.status().fen);
        if let Some(uci) = self.move_box.take(position.as_ref(), window, cx) {
            self.on_move(&uci, cx);
        }
    }

    /// Voice listens while the drill waits on you: your move, or the drill over.
    fn voice_listening(&self) -> bool {
        self.your_turn() || self.status().over
    }

    /// The drill's buttons voice can press: Hint, and Restart (“retry”).
    fn voice_offers(&self) -> Vec<Offer> {
        let actions = self.actions();
        vec![
            Offer::new(
                PuzzleCommand::Hint,
                actions.contains(&DrillAction::Hint),
                "Hint shown",
                "No hint now",
            ),
            Offer::new(
                PuzzleCommand::Retry,
                actions.contains(&DrillAction::Restart),
                "Drill restarted",
                "Nothing to restart",
            ),
        ]
    }

    /// A spoken move belongs to this drill after these moves; another drops a choice waiting.
    fn sync_voice(&mut self, cx: &mut Context<Self>) {
        let context = format!("{}:{}", self.drill.id, self.moves.len());
        let line = san_from(&self.drill.fen, &self.moves);
        let (grammar, listening) = (
            offered_grammar(&self.voice_offers()),
            self.voice_listening(),
        );
        self.voice
            .sync(&context, Some(line), grammar, listening, cx);
    }

    fn voice_heard(&mut self, event: &crate::voice::VoiceEvent, cx: &mut Context<Self>) {
        let setup = kchess_domain::variant::Setup::standard_at(&self.status().fen);
        let Some(heard) = self.voice.heard(event, &setup.fen, self.your_turn(), cx) else {
            return;
        };
        let turn = Turn {
            taking: self.your_turn(),
            idle: self.status().over.then_some("Say “retry” to play it again"),
            immediate: false,
        };
        let offers = self.voice_offers();
        match self.voice.hear_offered(&heard, &setup, turn, &offers, cx) {
            Said::Play(uci) => self.on_move(&uci, cx),
            Said::Command(PuzzleCommand::Hint) => self.act(DrillAction::Hint, cx),
            Said::Command(PuzzleCommand::Retry) => self.act(DrillAction::Restart, cx),
            Said::Command(
                PuzzleCommand::Next
                | PuzzleCommand::Back
                | PuzzleCommand::ShowMove
                | PuzzleCommand::RestartLine,
            )
            | Said::Nothing => {}
        }
        cx.notify();
    }

    /// A finished drill is a run: solved or not, and in how many moves.
    fn record(&mut self, cx: &mut Context<Self>) {
        let status = self.status();
        if !status.over || self.recorded {
            return;
        }
        self.recorded = true;
        let success = status.success == Some(true);
        let run = run::input(
            RunKind::Endgame,
            self.drill.id.clone(),
            if success { 1. } else { 0. },
            [
                ("moves", self.moves.len().div_ceil(2).into()),
                ("success", success.into()),
            ],
        );
        self.records.save(
            run,
            "practice",
            |this: &mut Self| &mut this.records,
            |_, _, _| {},
            cx,
        );
    }

    /// What the drill's buttons can do now.
    pub(crate) fn actions(&self) -> Vec<DrillAction> {
        let thinking = self.engine.thinking;
        let mut actions = Vec::new();
        if self.your_turn() && !thinking {
            actions.push(DrillAction::Hint);
        }
        if !self.moves.is_empty() && !thinking {
            actions.push(DrillAction::TakeBack);
        }
        actions.extend([DrillAction::Flip, DrillAction::Restart]);
        actions
    }

    /// Run an action as its button does, if it is still allowed.
    pub(crate) fn act(&mut self, action: DrillAction, cx: &mut Context<Self>) {
        if !self.actions().contains(&action) {
            return;
        }
        match action {
            DrillAction::Hint => self.show_hint(cx),
            DrillAction::TakeBack => self.takeback(cx),
            DrillAction::Flip => self.flip(cx),
            DrillAction::Restart => self.restart(None, cx),
        }
    }

    fn flip(&mut self, cx: &mut Context<Self>) {
        self.flipped = !self.flipped;
        self.redraw(cx);
    }

    fn takeback(&mut self, cx: &mut Context<Self>) {
        if self.engine.thinking {
            return;
        }
        self.engine.cancel(cx);
        self.hint = None;
        self.moves = taken_back(&self.moves, |kept| {
            self.status_after(kept).turn == self.drill.player
        });
        self.recorded = false;
        self.moved(cx);
    }

    fn show_hint(&mut self, cx: &mut Context<Self>) {
        if !self.your_turn() || self.engine.thinking {
            return;
        }
        let (fen, moves) = (self.drill.fen.clone(), self.moves.clone());
        EngineMove::ask(
            self,
            &fen,
            &moves,
            600,
            false,
            |this, best, cx| {
                if this.your_turn() {
                    this.hint = Some(best);
                    this.redraw(cx);
                }
            },
            cx,
        );
    }

    fn redraw(&mut self, cx: &mut Context<Self>) {
        self.sync_voice(cx);
        let status = self.status();
        let before = self
            .moves
            .split_last()
            .map(|(last, earlier)| (self.status_after(earlier).fen, last));
        let shown = Shown {
            fen: &status.fen,
            last: before
                .as_ref()
                .map(|(fen, last)| (fen.as_str(), last.as_str())),
            player: self.player(),
            flipped: self.flipped,
            your_turn: self.your_turn(),
            hint: self.hint.as_deref(),
            // The pieces show again once the drill is over.
            reveal: status.over,
        };
        let Some(state) = shown.state(|_| {}, cx) else {
            return;
        };
        self.board
            .update(cx, |board, cx| board.set_state(state, cx));
        cx.notify();
    }
}

impl Render for EndgameDrills {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let status = self.status();
        let over = status.over;
        let thinking = self.engine.thinking;
        let missing = self.engine.ready == Some(false);
        let your_turn = self.your_turn();
        let (board_size, panel_height) = self.layout.board_and_panel(widgets::MOVE_BOX_ROW, window);
        let sans = san_from(&self.drill.fen, &self.moves);
        let (tone, glyph, title, detail) = self.banner(&status, missing, thinking);
        let groups = self.training_groups();
        let page = cx.entity().downgrade();
        let set = self.set.clone();
        let panel = widgets::side_panel(&palette)
            .h(panel_height)
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(PANEL_MAX)
            .id("endgame-drill-panel")
            .test_support()
            .overflow_y_scroll()
            .child(self.render_head(&palette, cx))
            .child(widgets::hint(
                format!(
                    "{} {}",
                    if self.drill.goal == "win" {
                        "Checkmate within 50 moves."
                    } else {
                        "Hold the draw."
                    },
                    self.drill.idea
                ),
                &palette,
            ))
            .child(
                widgets::StatusBanner::new(tone, glyph, title.into())
                    .busy(thinking && !missing && !over)
                    .announce()
                    .when_some(detail.map(SharedString::from), |banner, value| {
                        banner.detail(value)
                    }),
            )
            .children(self.engine.error.clone().map(|error| {
                div()
                    .text_size(px(12.))
                    .text_color(palette.error)
                    .child(error)
            }))
            .child(self.render_actions((over, thinking, your_turn), cx))
            .when(!self.moves.is_empty(), |panel| {
                panel.child(widgets::hint(
                    format!(
                        "{} moves · {}",
                        self.moves.len().div_ceil(2),
                        sans.join(" ")
                    ),
                    &palette,
                ))
            })
            .child(div().h(px(1.)).flex_none().bg(palette.border))
            .child(run::training_list(
                groups,
                &self.drill.id,
                move |id, _, cx| {
                    let next = set.iter().find(|drill| drill.id == id).cloned();
                    page.update(cx, |page, cx| page.restart(next, cx)).ok();
                },
                &palette,
            ));
        let entry = widgets::move_entry(&self.move_box.input, your_turn, &palette);
        let (voice, voice_line) = self.voice_bar(cx);
        let board_column = v_flex()
            .id("drill-column")
            .test_support()
            .w(board_size)
            .flex_none()
            .gap(widgets::STACK_GAP)
            .child(crate::board::resizable(&self.board))
            .child(widgets::input_row(entry, voice))
            .children(voice_line)
            .children(self.move_box.message(&palette));
        div().size_full().child(self.layout.render(
            "endgame-drills",
            board_column,
            panel,
            window,
            cx,
        ))
    }
}

impl EndgameDrills {
    /// The banner's tone, icon, title and detail: a missing engine, the end, or whose move.
    fn banner(
        &self,
        status: &Status,
        missing: bool,
        thinking: bool,
    ) -> (Tone, Icon, String, Option<String>) {
        let over = status.over;
        let success = status.success == Some(true);
        if missing {
            (
                Tone::Alert,
                icon("triangle-alert"),
                "Stockfish not found".to_string(),
                Some("Install or choose an engine in Settings to use the drills".to_string()),
            )
        } else if over {
            (
                if success { Tone::Win } else { Tone::Loss },
                if success {
                    icon("trophy")
                } else {
                    icon("flag")
                },
                status.title.clone(),
                status.detail.map(str::to_string),
            )
        } else if thinking {
            (
                Tone::Plain,
                icon("cpu"),
                "Stockfish is thinking…".to_string(),
                None,
            )
        } else {
            (
                Tone::Plain,
                icon("mouse-pointer-click"),
                status.title.clone(),
                status.detail.map(str::to_string),
            )
        }
    }

    /// The drills by group, each marked when finished.
    fn training_groups(&self) -> Vec<(Option<&'static str>, Vec<TrainingItem>)> {
        self.groups
            .iter()
            .map(|label| {
                (
                    Some(*label),
                    self.set
                        .iter()
                        .filter(|drill| drill.group == *label)
                        .map(|drill| TrainingItem {
                            id: drill.id.clone(),
                            title: drill.title.clone(),
                            done: finished(self.records.summary(), &drill.id),
                            aside: Some(drill.level.clone()),
                        })
                        .collect::<Vec<_>>(),
                )
            })
            // A group with nothing in it (your games let no draw slip, say) is left out.
            .filter(|(_, items)| !items.is_empty())
            .collect()
    }

    /// Back to the courses, the drill's title, and the view toggles.
    fn render_head(&self, palette: &Palette, cx: &Context<Self>) -> impl IntoElement + use<> {
        h_flex()
            .items_start()
            .justify_between()
            .gap(px(8.))
            .child(
                h_flex()
                    .gap(px(4.))
                    .min_w_0()
                    .child(
                        Button::new("drills-back")
                            .ghost()
                            .small()
                            .icon(icon("chevron-left"))
                            .accessibility_label("All courses")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.engine.cancel(cx);
                                cx.emit(TrainerEvent::Back);
                            })),
                    )
                    .child(widgets::heading(self.drill.title.clone(), palette)),
            )
            .child(widgets::view_toggles(cx))
    }

    /// Hint, Take back, Flip board and Restart.
    fn render_actions(
        &self,
        (over, thinking, your_turn): (bool, bool, bool),
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        h_flex()
            .flex_wrap()
            .gap(px(8.))
            .child(
                Button::new("drill-hint")
                    .outline()
                    .icon(icon("lightbulb"))
                    .label("Hint")
                    .disabled(!your_turn || thinking)
                    .on_click(cx.listener(|this, _, _, cx| this.show_hint(cx))),
            )
            .child(
                Button::new("drill-takeback")
                    .outline()
                    .icon(icon("undo-2"))
                    .label("Take back")
                    .disabled(self.moves.is_empty() || thinking)
                    .on_click(cx.listener(|this, _, _, cx| this.takeback(cx))),
            )
            .child(
                Button::new("drill-flip")
                    .outline()
                    .icon(icon("arrow-up-down"))
                    .tooltip(kchess_ui_board::flip_label(cx))
                    .accessibility_label("Flip board")
                    .on_click(cx.listener(|this, _, _, cx| this.flip(cx))),
            )
            .child(
                Button::new("drill-restart")
                    .when(over, |button| button.primary())
                    .when(!over, |button| button.outline())
                    .icon(icon("rotate-ccw"))
                    .label("Restart")
                    .on_click(cx.listener(|this, _, _, cx| this.restart(None, cx))),
            )
    }

    /// The voice button beside the move box, and the line of what it heard.
    fn voice_bar(&self, cx: &Context<Self>) -> (AnyElement, Option<AnyElement>) {
        board_bar(
            &self.voice,
            cx.entity().downgrade(),
            Access {
                write: |this: &mut Self| &mut this.voice,
                play: |this: &mut Self, uci, _, cx| this.on_move(uci, cx),
            },
            BoardBar {
                id: "drill-voice",
                hint: "Say “E four”, “hint” or “retry”",
                active: self.voice_listening(),
                listening: self.voice_listening(),
                grammar: offered_grammar(&self.voice_offers()),
            },
            cx,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Drill, DrillAction, EndgameDrills};
    use kchess_contracts::calls;
    use kchess_contracts::types::{RunKind, RunSaved, RunSummary};
    use serde_json::json;

    fn summary() -> RunSummary {
        serde_json::from_value(json!({
            "kind": RunKind::Endgame, "best": {}, "recent": [], "total": 0,
        }))
        .expect("a summary")
    }

    /// Queen and king against king, mate in two: the black king's one move is forced.
    fn drill() -> Drill {
        serde_json::from_value(json!({
            "id": "kq-vs-k-test", "title": "Mate in two", "group": "Basic mates",
            "fen": "7k/8/6K1/8/8/8/8/3Q4 w - - 0 1", "player": "white", "goal": "mate",
            "level": "easy", "idea": "",
        }))
        .expect("a drill")
    }

    /// Stockfish answers your move by itself; the drill offers a hint only on your turn, a
    /// takeback goes back to your move, and the mate that ends it is saved as solved once.
    #[gpui_kit::test]
    fn a_drill_is_played_against_the_engine_to_its_end(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let (mut app, script) = kchess_ui_board::testing::Started::scripted(cx);
        script.answer::<calls::RunSummary>(summary());
        script.answer::<calls::SaveRun>(RunSaved {
            summary: summary(),
            is_best: true,
        });
        crate::engine_move::testing::script_first_legal_moves(&script);
        let page = app.with_window(|window, cx| {
            cx.new(|cx| EndgameDrills::of(vec![drill()], vec!["Basic mates"], window, cx))
        });
        app.cx().run_until_parked();
        app.with_window(|_, cx| {
            page.update(cx, |page, cx| {
                assert_eq!(page.drill().id, "kq-vs-k-test");
                assert!(page.your_turn());
                assert_eq!(
                    page.actions(),
                    [DrillAction::Hint, DrillAction::Flip, DrillAction::Restart]
                );
                page.act(DrillAction::TakeBack, cx);
                assert!(page.moves.is_empty(), "nothing to take back");
                page.act(DrillAction::Hint, cx);
            })
        });
        app.cx().run_until_parked();
        app.with_window(|_, cx| {
            page.update(cx, |page, cx| {
                assert!(page.hint.is_some(), "the engine's move is shown");
                page.act(DrillAction::Flip, cx);
                assert!(page.flipped);
                page.on_move("d1d2", cx);
                assert_eq!(page.hint, None, "a move clears the hint");
                assert!(!page.your_turn(), "Stockfish to move");
                assert!(page.engine.thinking);
                page.on_move("d2d8", cx);
                assert_eq!(page.moves, ["d1d2"], "not your turn");
            })
        });
        app.cx().run_until_parked();
        app.with_window(|_, cx| {
            page.update(cx, |page, cx| {
                assert_eq!(page.moves, ["d1d2", "h8g8"], "the king's one move");
                page.act(DrillAction::TakeBack, cx);
                assert!(page.moves.is_empty(), "back to your move");
            })
        });
        app.cx().run_until_parked();
        app.with_window(|_, cx| {
            page.update(cx, |page, cx| {
                page.on_move("d1d2", cx);
            })
        });
        app.cx().run_until_parked();
        app.with_window(|_, cx| {
            page.update(cx, |page, cx| {
                page.on_move("d2d8", cx);
                let status = page.status();
                assert!(status.over);
                assert_eq!(status.success, Some(true));
                assert!(page.recorded);
                assert!(!page.actions().contains(&DrillAction::Hint), "over");
                page.on_move("d8d1", cx);
                assert_eq!(page.moves.len(), 3, "nothing after the end");
            })
        });
        app.cx().run_until_parked();
        let saved = script.calls::<calls::SaveRun>();
        assert_eq!(saved.len(), 1, "{saved:?}");
        assert_eq!(saved[0][0]["variant"], "kq-vs-k-test");
        assert_eq!(
            saved[0][0]["detail"],
            json!({ "moves": 2, "success": true })
        );
        app.with_window(|_, cx| {
            page.update(cx, |page, cx| {
                page.act(DrillAction::Restart, cx);
                assert!(page.moves.is_empty() && !page.recorded && !page.flipped);
            })
        });
    }
}
