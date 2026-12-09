//! What an endgame drill and a lesson's step share as you play them out against Stockfish: the
//! board, the move box and voice under it (`Play`), taking back to your previous turn, the board
//! they draw, and their Hint, Take back and Flip board.

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::{Disableable as _, Icon, v_flex};
use gpui_kit::*;
use kchess_ui::type_scale;
use shakmaty::Color;

use super::engine_move::{EngineMove, HasEngine};
use crate::board::{Arrow, BoardEvent, BoardState, ChessBoard};
use crate::game::surface::MoveBox;
use crate::settings::{SettingsChanged, SettingsHandle};
use crate::theme::Palette;
use crate::voice::VoiceEvent;
use crate::voice::moves::{Access, BoardBar, VoiceMoves, board_bar};
use crate::widgets::{self, Tone};
use kchess_ui::icon;
use kchess_ui_nav::play_layout::{PlayLayout, tab_bar_height};

/// A page where you play a position out on a board: an endgame drill, or a lesson's step.
pub(crate) trait PlaysOut: HasEngine {
    fn voice_moves(&mut self) -> &mut VoiceMoves;
    /// A move made on the board, typed or said.
    fn on_move(&mut self, uci: &str, cx: &mut Context<Self>);
    /// Return pressed in the move box.
    fn typed_move(&mut self, window: &mut Window, cx: &mut Context<Self>);
    /// The board drawn again, as the position or the settings change.
    fn redraw(&mut self, cx: &mut Context<Self>);
    fn voice_heard(&mut self, event: &VoiceEvent, cx: &mut Context<Self>);
}

/// What a page that plays a position out is built of: its board, the move box and voice under
/// it, its layout, and what it follows (the board's moves, the move box, Settings and voice).
pub(crate) struct Play {
    pub board: Entity<ChessBoard>,
    pub move_box: MoveBox,
    pub voice: VoiceMoves,
    pub layout: PlayLayout,
    pub _subscriptions: Vec<Subscription>,
}

impl Play {
    pub(crate) fn new<V: PlaysOut>(window: &mut Window, cx: &mut Context<V>) -> Play {
        let board = cx.new(|_| ChessBoard::new(BoardState::start()));
        let (move_box, typed) = MoveBox::new(V::typed_move, window, cx);
        let settings = cx.global::<SettingsHandle>().0.clone();
        let voice = crate::voice::handle(cx);
        let subscriptions = vec![
            cx.subscribe(&board, |this, _, event: &BoardEvent, cx| {
                if let BoardEvent::Move(uci) = event {
                    this.on_move(uci, cx);
                }
            }),
            typed,
            cx.subscribe(&settings, |this, _, _: &SettingsChanged, cx| {
                this.redraw(cx)
            }),
            cx.subscribe(&voice, |this, _, event: &VoiceEvent, cx| {
                this.voice_heard(event, cx)
            }),
            cx.observe(&voice, |_, _, cx| cx.notify()),
        ];
        Play {
            board,
            move_box,
            voice: VoiceMoves::new(crate::voice::VoiceSource::Endgames, cx),
            layout: PlayLayout::under(tab_bar_height::<crate::Tab>),
            _subscriptions: subscriptions,
        }
    }
}

/// The voice button beside the move box, and the line of what it heard: `id`, saying `hint`,
/// listening while `listening`.
pub(crate) fn voice_bar<V: PlaysOut>(
    voice: &VoiceMoves,
    (id, hint): (&'static str, &'static str),
    listening: bool,
    grammar: Vec<String>,
    cx: &Context<V>,
) -> (AnyElement, Option<AnyElement>) {
    board_bar(
        voice,
        cx.entity().downgrade(),
        Access {
            write: |this: &mut V| this.voice_moves(),
            play: |this: &mut V, uci, _, cx| this.on_move(uci, cx),
        },
        BoardBar {
            id,
            hint,
            active: listening,
            listening,
            grammar,
        },
        cx,
    )
}

/// The board's column, `id`: the board, the move box (taking moves on `your_turn`) with `voice`
/// beside it, what voice heard, and what is wrong with a move typed.
pub(crate) fn board_column(
    id: &'static str,
    board_size: Pixels,
    play: &Play,
    your_turn: bool,
    (voice, voice_line): (AnyElement, Option<AnyElement>),
    palette: &Palette,
) -> impl IntoElement + use<> {
    let entry = widgets::move_entry(&play.move_box.input, your_turn, palette);
    v_flex()
        .id(id)
        .test_support()
        .w(board_size)
        .flex_none()
        .gap(widgets::STACK_GAP)
        .child(crate::board::resizable(&play.board))
        .child(widgets::input_row(entry, voice))
        .children(voice_line)
        .children(play.move_box.message(palette))
}

/// Why Stockfish could not answer, if it could not.
pub(crate) fn engine_error(engine: &EngineMove, palette: &Palette) -> Option<Div> {
    engine.error.clone().map(|error| {
        div()
            .text_size(type_scale::CALLOUT)
            .text_color(palette.error)
            .child(error)
    })
}

/// The banner's tone, icon, title and detail without Stockfish: install one `to` do what.
pub(crate) fn engine_missing(to: &str) -> (Tone, Icon, String, Option<String>) {
    (
        Tone::Alert,
        icon("triangle-alert"),
        "Stockfish not found".to_string(),
        Some(format!("Install or choose an engine in Settings {to}")),
    )
}

/// Hint, `id`, while `enabled`.
pub(crate) fn hint_button(id: &'static str, enabled: bool) -> Button {
    Button::new(id)
        .outline()
        .icon(icon("lightbulb"))
        .label("Hint")
        .disabled(!enabled)
}

/// Take back, `id`, while `enabled`.
pub(crate) fn takeback_button(id: &'static str, enabled: bool) -> Button {
    Button::new(id)
        .outline()
        .icon(icon("undo-2"))
        .label("Take back")
        .disabled(!enabled)
}

/// Flip board, `id`, its key in its tooltip.
pub(crate) fn flip_button(id: &'static str, cx: &App) -> Button {
    Button::new(id)
        .outline()
        .icon(icon("arrow-up-down"))
        .tooltip(kchess_ui_board::flip_label(cx))
        .accessibility_label("Flip board")
}

/// The last of `moves` and the position before it, as `fen_after` reads the moves before it.
pub(crate) fn last_move(
    moves: &[String],
    fen_after: impl FnOnce(&[String]) -> String,
) -> Option<(String, &str)> {
    moves
        .split_last()
        .map(|(last, earlier)| (fen_after(earlier), last.as_str()))
}

/// A move's squares as the board marks them (castling king to its square).
pub(crate) fn move_squares(fen: &str, uci: &str) -> Option<(shakmaty::Square, shakmaty::Square)> {
    let squares = kchess_domain::training::puzzle::move_squares(fen, uci)?;
    Some((
        squares.first()?.parse().ok()?,
        squares.get(1)?.parse().ok()?,
    ))
}

/// The moves left once taken back to your previous turn: the last move, then each reply before it
/// until `yours` says you are to move after what is left.
pub(crate) fn taken_back(moves: &[String], yours: impl Fn(&[String]) -> bool) -> Vec<String> {
    let mut kept = moves.to_vec();
    kept.pop();
    while !kept.is_empty() && !yours(&kept) {
        kept.pop();
    }
    kept
}

/// The board as you play a position out.
pub(crate) struct Shown<'a> {
    pub fen: &'a str,
    /// The position before the last move, and that move.
    pub last: Option<(&'a str, &'a str)>,
    /// Your side: at the bottom unless `flipped`, and movable on your turn.
    pub player: Color,
    pub flipped: bool,
    pub your_turn: bool,
    pub hint: Option<&'a str>,
    /// The pieces show in blindfold play too.
    pub reveal: bool,
}

impl Shown<'_> {
    /// The board's state, with `marks` drawn under the hint's arrow; none for a position that
    /// cannot be read.
    pub(crate) fn state(
        &self,
        marks: impl FnOnce(&mut BoardState),
        cx: &App,
    ) -> Option<BoardState> {
        let position =
            kchess_domain::rules::setup_start(kchess_domain::variant::Variant::Standard, self.fen)?;
        let last = self
            .last
            .and_then(|(before, uci)| move_squares(before, uci));
        let orientation = if self.flipped {
            !self.player
        } else {
            self.player
        };
        let movable = self.your_turn.then_some(self.player);
        let mut state = BoardState::of(&position, orientation, movable, last);
        marks(&mut state);
        if let Some((from, to)) = self.hint.and_then(|hint| move_squares(self.fen, hint)) {
            state.arrows.push(Arrow::hint(from, to));
        }
        state.blindfold = crate::settings::frontend(cx).blindfold && !self.reveal;
        Some(state)
    }
}

#[cfg(test)]
mod tests {
    use super::taken_back;

    /// Taking back undoes your last move and the reply after it, so it is your turn again.
    #[test]
    fn a_takeback_goes_back_to_your_previous_turn() {
        let moves: Vec<String> = ["e2e4", "e7e5", "g1f3", "b8c6"].map(String::from).to_vec();
        let yours = |kept: &[String]| kept.len().is_multiple_of(2);
        assert_eq!(taken_back(&moves, yours), ["e2e4", "e7e5"]);
        assert_eq!(taken_back(&moves[..3], yours), ["e2e4", "e7e5"]);
        assert!(taken_back(&moves[..1], yours).is_empty());
        assert!(taken_back(&[], yours).is_empty());
    }
}
