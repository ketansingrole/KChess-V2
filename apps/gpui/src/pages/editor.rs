//! The board editor: set up any position, as on Lichess.
//! Drag pieces anywhere (off the board removes them), drag new ones in from the spare rows, or
//! pick a spare piece (or the bin) and click squares; choose the side to move, castling rights
//! and en passant, or type a FEN, in any variant KChess plays (a Crazyhouse FEN keeps its
//! pockets, a Three-check one its checks). Then analyse the position or play it.

use crate::pages::PageView;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState, Redo, Undo};
use gpui_kit::component::searchable_list::{SearchableGroup, SearchableVec};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{
    Disableable as _, IndexPath, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui_nav::link::Link;
use shakmaty::{ByColor, ByRole, Color, Piece, RemainingChecks, Role};

use crate::assets::icon;
use crate::board::looks;
use crate::board::{BoardEvent, BoardState, ChessBoard, Circle, EditTool, PieceGhost, SparePiece};
use crate::game::surface::TakesKeys as _;
use crate::game::{STANDARD_FEN, position_problem};
use crate::play_layout::{PANEL_MAX, PANEL_MIN, PlayLayout};
use crate::settings::{SettingsChanged, SettingsHandle};
use crate::theme::{Palette, radii, tint};
use crate::voice::control::{BarSpec, Control};
use crate::voice::{Attempt, VoiceEvent, VoiceOutcome, VoiceSource};
use crate::widgets::Pressable as _;
use crate::widgets::{self, Choice, KeyboardFocus as _, Pill, Tone};
use kchess_domain::editor::{self, EditorSetup};
use kchess_domain::variant::{Setup, Variant};
use kchess_domain::voice::{self, EditorAction};

const EMPTY_BOARD: &str = "8/8/8/8/8/8/8/8";
/// The spare rows above and below the board, and the voice bar, take this much of its height.
const SPARE_ROWS: Pixels = px(56.);
const VOICE_BAR: Pixels = px(36.);
const ROLES: [Role; 6] = [
    Role::King,
    Role::Queen,
    Role::Rook,
    Role::Bishop,
    Role::Knight,
    Role::Pawn,
];
const CASTLING: [(&str, &str); 4] = [
    ("K", "White O-O"),
    ("Q", "White O-O-O"),
    ("k", "Black O-O"),
    ("q", "Black O-O-O"),
];

/// Set the board's first two choices; every other one's value is its FEN.
const PRESET_START: &str = "start";
const PRESET_EMPTY: &str = "empty";

type Presets = SearchableVec<SearchableGroup<Choice>>;

/// What Set the board offers: the starting position and an empty board, the popular openings as
/// the Openings page lists them, and the endgames Practice drills, under their groups.
fn presets() -> Presets {
    let mut endgames: Vec<SearchableGroup<Choice>> = Vec::new();
    for drill in &kchess_domain::training::data::data().endgame_drills {
        let choice = Choice::new(drill.fen.clone(), drill.title.clone());
        match endgames
            .iter_mut()
            .find(|group| group.title == drill.group.as_str())
        {
            Some(group) => group.items.push(choice),
            None => endgames.push(SearchableGroup::new(drill.group.clone()).item(choice)),
        }
    }
    SearchableVec::new(
        [
            SearchableGroup::new("").items([
                Choice::new(PRESET_START, "Starting position"),
                Choice::new(PRESET_EMPTY, "Empty board"),
            ]),
            SearchableGroup::new("Openings").items(
                crate::pages::openings::popular_positions()
                    .into_iter()
                    .map(|(name, fen)| Choice::new(fen, name)),
            ),
        ]
        .into_iter()
        .chain(endgames)
        .collect::<Vec<_>>(),
    )
}

/// The FEN of `fen` (the editor's standard one) in `variant`: Crazyhouse adds the pockets and
/// Three-check the checks left, as pasted (empty pockets, three checks each, otherwise).
fn variant_fen(
    variant: Variant,
    fen: &str,
    pockets: Option<ByColor<ByRole<u8>>>,
    checks: Option<ByColor<RemainingChecks>>,
) -> String {
    let Some(mut setup) = kchess_domain::rules::parse_fen(fen) else {
        return fen.to_string();
    };
    match variant {
        Variant::Crazyhouse => setup.pockets = Some(pockets.unwrap_or_default()),
        Variant::ThreeCheck => setup.remaining_checks = Some(checks.unwrap_or_default()),
        _ => return fen.to_string(),
    }
    kchess_domain::rules::make_setup_fen(&setup)
}

/// The files (0 = a) of the king and of the outermost rook on the side `key` castles to, on that
/// colour's back rank: what a castling right in X-FEN names.
fn castling_pieces(board: &str, key: &str) -> (Option<usize>, Option<usize>) {
    let white = key.chars().all(|c| c.is_ascii_uppercase());
    let row = if white {
        board.split('/').nth(7)
    } else {
        board.split('/').next()
    };
    let mut rank = [None; 8];
    let mut file = 0;
    for c in row.unwrap_or_default().chars() {
        match c.to_digit(10) {
            Some(skip) => file += skip as usize,
            None => {
                if let Some(slot) = rank.get_mut(file) {
                    *slot = Some(c);
                }
                file += 1;
            }
        }
    }
    let (king, rook) = if white { ('K', 'R') } else { ('k', 'r') };
    let king_file = rank.iter().position(|piece| *piece == Some(king));
    let rook_file = king_file.and_then(|king_file| {
        let rooks = (0..8).filter(|file| rank[*file] == Some(rook));
        if key.eq_ignore_ascii_case("k") {
            rooks.filter(|file| *file > king_file).max()
        } else {
            rooks.filter(|file| *file < king_file).min()
        }
    });
    (king_file, rook_file)
}

/// The king on e and the rook on h (short) or a (long), as the standard start has them.
fn standard_castling_pieces(key: &str) -> (Option<usize>, Option<usize>) {
    (
        Some(4),
        Some(if key.eq_ignore_ascii_case("k") { 7 } else { 0 }),
    )
}

/// What the editor's buttons do, for Quick Pick to offer the same.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    StartPosition,
    ClearBoard,
    Flip,
    CopyFen,
    Analyse,
    PlayStockfish,
    PlayFriend,
}

pub struct EditorPage {
    setup: EditorSetup,
    /// The variant the position is played in.
    variant: Variant,
    variant_select: Entity<SelectState<Vec<SharedString>>>,
    /// Set the board: a preset position, chosen and then shown unchosen again.
    preset_select: Entity<SelectState<Presets>>,
    /// A Crazyhouse position's pockets and a Three-check one's checks left, from its FEN.
    pockets: Option<ByColor<ByRole<u8>>>,
    checks: Option<ByColor<RemainingChecks>>,
    orientation: Color,
    tool: EditTool,
    board: Entity<ChessBoard>,
    fen_input: Entity<InputState>,
    fen_error: Option<SharedString>,
    ep_select: Entity<SelectState<Vec<SharedString>>>,
    /// The en passant squares the select offers, after `None`.
    ep_squares: Vec<String>,
    layout: PlayLayout,
    /// The FEN box and the selects are to be refilled as the update under way ends, where there
    /// is a window (`refresh_fields_soon`).
    stale_fields: bool,
    focus: FocusHandle,
    /// “white knight F three”, “remove E four”, “clear board”, “black to move”.
    voice: Control,
    /// A piece said without a colour takes the colour said last.
    last_color: &'static str,
    /// Undo and redo: each position as `(variant, FEN)`, the one shown last of `undone`.
    edits: Vec<(Variant, String)>,
    undone: Vec<(Variant, String)>,
    /// The position as last recorded, which the next change is undone to.
    shown: (Variant, String),
    /// Squares of a position read from a picture that it was unsure of, ringed until a piece is
    /// put on or taken off each, or another position is set up.
    marked: Vec<shakmaty::Square>,
    /// Whether the position was read from a picture, which may have been drawn from the other
    /// side than it was read: until another position is set up, it can be turned around.
    from_picture: bool,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for EditorPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl EditorPage {
    /// The en-passant square picked is the position's.
    fn follow_ep(
        ep_select: &Entity<SelectState<Vec<SharedString>>>,
        cx: &mut Context<Self>,
    ) -> Subscription {
        cx.subscribe(
            ep_select,
            |this, state, _: &SelectEvent<Vec<SharedString>>, cx| {
                let row = state
                    .read(cx)
                    .selected_index(cx)
                    .map_or(0, |index| index.row);
                let ep = row
                    .checked_sub(1)
                    .and_then(|index| this.ep_squares.get(index))
                    .cloned()
                    .unwrap_or_default();
                this.setup.ep = ep;
                this.changed(cx);
            },
        )
    }

    /// The variant picked is the position's.
    fn follow_variant(
        variant_select: &Entity<SelectState<Vec<SharedString>>>,
        cx: &mut Context<Self>,
    ) -> Subscription {
        cx.subscribe(
            variant_select,
            |this, state, _: &SelectEvent<Vec<SharedString>>, cx| {
                let row = state
                    .read(cx)
                    .selected_index(cx)
                    .map_or(0, |index| index.row);
                if let Some(&variant) = Variant::ALL.get(row)
                    && variant != this.variant
                {
                    this.variant = variant;
                    this.changed(cx);
                }
            },
        )
    }

    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> EditorPage {
        let board = cx.new(|_| ChessBoard::new(BoardState::start()));
        let fen_input = cx.new(|cx| InputState::new(window, cx));
        let ep_select = cx.new(|cx| SelectState::new(Vec::<SharedString>::new(), None, window, cx));
        let variant_select = cx.new(|cx| {
            SelectState::new(
                Variant::ALL
                    .iter()
                    .map(|variant| SharedString::from(variant.label()))
                    .collect(),
                Some(IndexPath::new(0)),
                window,
                cx,
            )
        });
        let preset_select =
            cx.new(|cx| SelectState::new(presets(), None, window, cx).searchable(true));
        let settings = cx.global::<SettingsHandle>().0.clone();
        let subscriptions = vec![
            cx.subscribe(&board, |this, _, event: &BoardEvent, cx| {
                if let BoardEvent::Edited(placement) = event {
                    this.set_board(placement.clone(), cx);
                }
            }),
            cx.subscribe_in(&fen_input, window, |this, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    this.apply_fen(cx);
                }
            }),
            Self::follow_ep(&ep_select, cx),
            Self::follow_variant(&variant_select, cx),
            cx.subscribe_in(
                &preset_select,
                window,
                |this, select, event: &SelectEvent<Presets>, window, cx| {
                    if let SelectEvent::Confirm(Some(preset)) = event {
                        this.set_preset(preset, cx);
                        // Unchosen again, so it never names a board edited since.
                        select.update(cx, |select, cx| select.set_selected_index(None, window, cx));
                    }
                },
            ),
            cx.subscribe(&settings, |this, _, _: &SettingsChanged, cx| {
                this.redraw(cx)
            }),
            cx.subscribe_in(
                &crate::voice::handle(cx),
                window,
                |this, _, event: &VoiceEvent, window, cx| this.voice_heard(event, window, cx),
            ),
            cx.observe(&crate::voice::handle(cx), |_, _, cx| cx.notify()),
        ];
        let mut page = EditorPage {
            setup: EditorSetup::start(),
            variant: Variant::Standard,
            variant_select,
            preset_select,
            pockets: None,
            checks: None,
            orientation: Color::White,
            tool: EditTool::Pointer,
            board,
            fen_input,
            fen_error: None,
            ep_select,
            ep_squares: Vec::new(),
            layout: PlayLayout::default(),
            stale_fields: false,
            focus: cx.focus_handle(),
            voice: Control::new(true, cx),
            last_color: "white",
            edits: Vec::new(),
            undone: Vec::new(),
            shown: (Variant::Standard, String::new()),
            marked: Vec::new(),
            from_picture: false,
            _subscriptions: subscriptions,
        };
        page.shown = page.snapshot();
        page.refresh_fields(window, cx);
        page.redraw(cx);
        page
    }

    /// The editor on a position (the analysis board's, in its variant), facing
    /// the same way.
    pub fn set_position(
        &mut self,
        variant: Variant,
        fen: &str,
        orientation: Color,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.read_fen(fen) {
            self.setup = EditorSetup::start();
        }
        self.variant = variant;
        self.orientation = orientation;
        self.marked.clear();
        self.from_picture = false;
        self.changed(cx);
    }

    /// The editor on a position read from a picture, facing as the picture did, with the squares
    /// it was unsure of ringed to check.
    pub fn set_picture_position(
        &mut self,
        fen: &str,
        orientation: Color,
        marked: Vec<shakmaty::Square>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_position(Variant::Standard, fen, orientation, window, cx);
        self.marked = marked;
        self.from_picture = true;
        self.redraw(cx);
    }

    /// The squares ringed to check.
    #[cfg(test)]
    pub(crate) fn marked(&self) -> &[shakmaty::Square] {
        &self.marked
    }

    /// Take a FEN: its board, side, castling and en passant, and a variant FEN's pockets or
    /// checks, which name its variant. False when it is no FEN.
    fn read_fen(&mut self, text: &str) -> bool {
        let Some(mut parsed) = kchess_domain::rules::parse_fen(text.trim()) else {
            return false;
        };
        let (pockets, checks) = (parsed.pockets.take(), parsed.remaining_checks.take());
        let Some(setup) = EditorSetup::from_fen(&kchess_domain::rules::make_setup_fen(&parsed))
        else {
            return false;
        };
        self.setup = setup;
        self.pockets = pockets;
        self.checks = checks;
        if pockets.is_some() {
            self.variant = Variant::Crazyhouse;
        } else if checks.is_some() {
            self.variant = Variant::ThreeCheck;
        }
        true
    }

    /// The position's FEN, in its variant.
    fn fen(&self) -> String {
        variant_fen(self.variant, &self.setup.fen(), self.pockets, self.checks)
    }

    /// The position as a game starts from it.
    pub(crate) fn game_setup(&self) -> Setup {
        if self.variant.standard_rules() {
            crate::game::setup_from_fen(&self.fen())
        } else {
            Setup {
                variant: self.variant,
                fen: self.fen(),
            }
        }
    }

    /// Why the position cannot be played yet: standard chess's reasons, or another variant's
    /// rules refusing it.
    fn problem(&self) -> Option<String> {
        let fen = self.fen();
        if self.variant.standard_rules() {
            return position_problem(&fen).map(str::to_string);
        }
        kchess_domain::rules::setup_start(self.variant, &fen)
            .is_none()
            .then(|| format!("Not a legal {} position", self.variant.label()))
    }

    /// A piece placed, moved or removed. A castling right whose king or rook now stands
    /// elsewhere than the standard start is unticked: Chess960 castling is ticked on purpose, or
    /// comes with a pasted FEN.
    /// `square` holding `piece` (its colour and role), or emptied.
    fn put_piece(&mut self, square: &str, piece: Option<(&str, &str)>, cx: &mut Context<Self>) {
        match editor::with_piece(&self.setup.board, square, piece) {
            Ok(board) => self.set_board(board, cx),
            Err(cause) => crate::log::write(
                kchess_contracts::Level::Warn,
                "editor",
                &format!("could not put a piece on {square}: {cause}"),
            ),
        }
    }

    fn set_board(&mut self, board: String, cx: &mut Context<Self>) {
        for key in ["K", "Q", "k", "q"] {
            let was = castling_pieces(&self.setup.board, key);
            let now = castling_pieces(&board, key);
            if was != now && now != standard_castling_pieces(key) {
                self.setup.castling.set(key, false);
            }
        }
        if !self.marked.is_empty() {
            let before = shakmaty::Board::from_ascii_board_fen(self.setup.board.as_bytes());
            let after = shakmaty::Board::from_ascii_board_fen(board.as_bytes());
            if let (Ok(before), Ok(after)) = (before, after) {
                self.marked
                    .retain(|square| before.piece_at(*square) == after.piece_at(*square));
            }
        }
        self.setup.board = board;
        self.changed(cx);
    }

    /// The position changed: the board, the FEN box and the en passant choices follow, and Undo
    /// can go back to the one before.
    fn changed(&mut self, cx: &mut Context<Self>) {
        let now = self.snapshot();
        if now != self.shown {
            self.edits.push(std::mem::replace(&mut self.shown, now));
            self.undone.clear();
        }
        self.show_changed(cx);
    }

    fn show_changed(&mut self, cx: &mut Context<Self>) {
        self.fen_error = None;
        self.refresh_fields_soon(cx);
        self.redraw(cx);
    }

    /// Catch the FEN box and the selects up with the position once the update under way ends,
    /// once for however many changes it makes: they need the window, which a board event or a
    /// voice command does not bring.
    fn refresh_fields_soon(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.stale_fields, true) {
            return;
        }
        kchess_ui::with_window(cx, |this, window, cx| {
            this.stale_fields = false;
            this.refresh_fields(window, cx);
        });
    }

    /// The position as Undo keeps it: its variant and FEN.
    fn snapshot(&self) -> (Variant, String) {
        (self.variant, self.fen())
    }

    fn restore(&mut self, (variant, fen): (Variant, String), cx: &mut Context<Self>) {
        self.marked.clear();
        if self.read_fen(&fen) {
            self.variant = variant;
        }
        self.shown = self.snapshot();
        self.show_changed(cx);
    }

    /// Back to the position before the last change (⌘Z, Edit → Undo).
    pub(crate) fn undo(&mut self, cx: &mut Context<Self>) {
        if let Some(before) = self.edits.pop() {
            self.undone.push(self.shown.clone());
            self.restore(before, cx);
        }
    }

    /// The change Undo took back, again (⇧⌘Z, Edit → Redo).
    pub(crate) fn redo(&mut self, cx: &mut Context<Self>) {
        if let Some(after) = self.undone.pop() {
            self.edits.push(self.shown.clone());
            self.restore(after, cx);
        }
    }

    fn redraw(&mut self, cx: &mut Context<Self>) {
        let mut state = BoardState::of(
            &kchess_domain::rules::setup_start(
                kchess_domain::variant::Variant::Standard,
                STANDARD_FEN,
            )
            .unwrap_or_default(),
            self.orientation,
            None,
            None,
        );
        // An unfinished position is no legal one: the board draws the pieces as they stand.
        state.fen = self.setup.fen();
        state.edit = Some(self.tool);
        state.circles = self.marked.iter().copied().map(Circle::yellow).collect();
        self.board
            .update(cx, |board, cx| board.set_state(state, cx));
        cx.notify();
    }

    /// The FEN box shows the position; a valid FEN entered there sets the board.
    fn apply_fen(&mut self, cx: &mut Context<Self>) {
        let text = self.fen_input.read(cx).value().to_string();
        if text.trim() == self.fen() {
            return;
        }
        if !self.take_fen(&text, cx) {
            self.fen_error = Some("That is not a valid FEN".into());
            cx.notify();
        }
    }

    /// The board set up from a FEN, as typed in the FEN box. False when it is no FEN.
    fn take_fen(&mut self, fen: &str, cx: &mut Context<Self>) -> bool {
        if !self.read_fen(fen) {
            return false;
        }
        self.marked.clear();
        self.from_picture = false;
        self.changed(cx);
        true
    }

    /// The position Set the board offers as `preset`: the variant's start, an empty board, or a
    /// FEN.
    fn set_preset(&mut self, preset: &str, cx: &mut Context<Self>) {
        match preset {
            PRESET_START => self.start_position(cx),
            PRESET_EMPTY => self.clear_board(cx),
            fen => {
                if !self.take_fen(fen, cx) {
                    crate::log::write(
                        kchess_contracts::Level::Warn,
                        "editor",
                        &format!("a preset is no FEN: {fen}"),
                    );
                }
            }
        }
    }

    fn refresh_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let fen = self.fen();
        self.fen_input
            .update(cx, |input, cx| input.set_value(fen, window, cx));
        self.ep_squares = editor::en_passant_squares(&self.setup.board, self.setup.turn);
        let items: Vec<SharedString> = std::iter::once(SharedString::from("None"))
            .chain(self.ep_squares.iter().map(|square| square.clone().into()))
            .collect();
        let row = Variant::ALL
            .iter()
            .position(|variant| *variant == self.variant)
            .unwrap_or(0);
        self.variant_select.update(cx, |select, cx| {
            select.set_selected_index(Some(IndexPath::new(row)), window, cx)
        });
        let index = self
            .ep_squares
            .iter()
            .position(|square| *square == self.setup.ep)
            .map_or(0, |index| index + 1);
        self.ep_select.update(cx, |select, cx| {
            select.set_items(items, window, cx);
            select.set_selected_index(Some(IndexPath::new(index)), window, cx);
        });
    }

    fn choose_tool(&mut self, tool: EditTool, cx: &mut Context<Self>) {
        self.tool = tool;
        self.redraw(cx);
    }

    fn set_turn(&mut self, turn: Color, cx: &mut Context<Self>) {
        self.setup.turn = turn;
        self.setup.ep.clear();
        self.changed(cx);
    }

    /// Run an action as its button does, if it is still allowed.
    pub(crate) fn act(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if !self.actions(cx).contains(&action) {
            return;
        }
        match action {
            Action::StartPosition => self.start_position(cx),
            Action::ClearBoard => self.clear_board(cx),
            Action::Flip => self.flip(cx),
            Action::CopyFen => self.copy_fen(window, cx),
            Action::Analyse => self.analyse(window, cx),
            Action::PlayStockfish => {
                crate::pages::computer::play_from(self.game_setup(), window, cx)
            }
            Action::PlayFriend => crate::pages::local::play_from(self.game_setup(), window, cx),
        }
    }

    fn copy_fen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(self.fen()));
        window.push_notification("FEN copied", cx);
    }

    /// The variant's usual start (Horde's, Racing Kings'), or standard chess's.
    fn start_position(&mut self, cx: &mut Context<Self>) {
        let usual = (!self.variant.standard_rules()).then(|| self.variant.default_fen());
        let variant = self.variant;
        if !usual.is_some_and(|fen| self.read_fen(&fen)) {
            self.setup = EditorSetup::start();
            self.pockets = None;
            self.checks = None;
        }
        self.variant = variant;
        self.marked.clear();
        self.from_picture = false;
        self.changed(cx);
    }

    fn clear_board(&mut self, cx: &mut Context<Self>) {
        self.marked.clear();
        self.from_picture = false;
        self.setup.board = EMPTY_BOARD.into();
        self.setup.ep.clear();
        self.changed(cx);
    }

    fn flip(&mut self, cx: &mut Context<Self>) {
        self.orientation = !self.orientation;
        self.redraw(cx);
    }

    /// A picture read from one side was drawn from the other: each piece goes to the opposite
    /// square and the board turns with it, so it still looks as the picture did.
    fn turn_around(&mut self, cx: &mut Context<Self>) {
        self.setup = self.setup.turned_around();
        self.orientation = !self.orientation;
        for square in &mut self.marked {
            *square = square.flip_vertical().flip_horizontal();
        }
        self.changed(cx);
    }

    fn analyse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.problem().is_some() {
            return;
        }
        let (setup, orientation) = (self.game_setup(), self.orientation);
        kchess_ui_board::analysis::open(
            kchess_ui_board::analysis::Open::Setup { setup, orientation },
            window,
            cx,
        );
    }

    fn voice_heard(&mut self, event: &VoiceEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.voice.owns(event) || !self.voice.enabled {
            return;
        }
        let heard = match event {
            VoiceEvent::Missed { heard, .. } => {
                let attempt = Attempt {
                    source: VoiceSource::Editor,
                    heard,
                    outcome: VoiceOutcome::Unclear,
                    parsed: None,
                    expected: None,
                    fen: None,
                };
                crate::voice::log(&attempt, None, cx);
                return;
            }
            VoiceEvent::Heard { heard, .. } => heard,
        };
        let action = voice::spoken_edit(&heard.text, self.last_color);
        let fen = self.problem().is_none().then(|| self.fen());
        let parsed = action
            .as_ref()
            .and_then(|action| serde_json::to_string(action).ok());
        let attempt = Attempt {
            source: VoiceSource::Editor,
            heard,
            outcome: if action.is_some() {
                VoiceOutcome::Command
            } else if heard.unclear {
                VoiceOutcome::Unclear
            } else {
                VoiceOutcome::Invalid
            },
            parsed: parsed.as_deref(),
            expected: None,
            fen: fen.as_deref(),
        };
        crate::voice::log(&attempt, None, cx);
        let side = |color: &str| if color == "white" { "White" } else { "Black" };
        let feedback = match action {
            Some(EditorAction::Place {
                square,
                color,
                role,
            }) => {
                self.last_color = if color == "white" { "white" } else { "black" };
                self.put_piece(&square, Some((color.as_str(), role)), cx);
                format!("{} {role} on {}", side(&color), square.to_uppercase())
            }
            Some(EditorAction::Remove { square }) => {
                self.put_piece(&square, None, cx);
                format!("Cleared {}", square.to_uppercase())
            }
            Some(EditorAction::Clear) => {
                self.clear_board(cx);
                "Board cleared".into()
            }
            Some(EditorAction::Start) => {
                self.start_position(cx);
                "Starting position".into()
            }
            Some(EditorAction::Turn { color }) => {
                self.set_turn(
                    if color == "white" {
                        Color::White
                    } else {
                        Color::Black
                    },
                    cx,
                );
                format!("{} to move", side(&color))
            }
            Some(EditorAction::Flip) => {
                self.flip(cx);
                "Board flipped".into()
            }
            Some(EditorAction::Analyze) => match self.problem() {
                Some(problem) => format!("Can’t analyse yet: {problem}"),
                None => {
                    self.analyse(window, cx);
                    String::new()
                }
            },
            _ if heard.unclear => "Didn’t catch that. Try “white knight F three”.".into(),
            _ => format!(
                "Heard “{}”. Try “white knight F three”, “remove E four” or “clear board”.",
                heard.text
            ),
        };
        self.voice.feedback = (!feedback.is_empty()).then(|| feedback.into());
        cx.notify();
    }

    /// A spare piece: chosen by a press, or dragged onto the board.
    fn render_spare_piece(
        &self,
        piece: Piece,
        set: &str,
        (across, cell): (Pixels, Pixels),
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (color, role) = (piece.color, piece.role);
        let selected = self.tool == EditTool::Place(piece);
        let image = SharedString::from(looks::piece_path(set, piece));
        let ghost = image.clone();
        let label = format!(
            "{} {}",
            if color == Color::White {
                "White"
            } else {
                "Black"
            },
            kchess_domain::material::name(role)
        );
        div()
            .id(SharedString::from(format!("spare-{color:?}-{role:?}")))
            .test_support()
            .role(gpui_kit::Role::Button)
            .keyboard_focus(palette.primary)
            .aria_label(label.clone())
            .aria_selected(selected)
            .flex_1()
            .h(cell)
            .flex()
            .items_center()
            .justify_center()
            .rounded(radii::BOX)
            .cursor_pointer()
            .map(|spare| chosen(spare, selected, palette))
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx)
            })
            // Pressing a spare piece chooses it, and dragging it puts a new one on the board.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| this.choose_tool(EditTool::Place(piece), cx)),
            )
            // Enter or Space on the focused piece chooses it too.
            .on_click(
                cx.listener(move |this, _, _, cx| this.choose_tool(EditTool::Place(piece), cx)),
            )
            .on_drag(SparePiece(piece), move |_, _, _, cx| {
                cx.new(|_| PieceGhost {
                    image: ghost.clone(),
                })
            })
            .child(
                // A stable light square keeps both piece colors legible in every theme.
                // 86% of the cell, the piece contained in it.
                h_flex()
                    .w(across * 0.86)
                    .h(cell * 0.86)
                    .justify_center()
                    .rounded(radii::BOX)
                    .bg(rgb(0xf0d9b5))
                    .child(img(image).size(cell * 0.86)),
            )
            .into_any_element()
    }

    /// A spare row: the move tool, the six pieces of one side, and the bin.
    fn render_spares(
        &self,
        color: Color,
        set: &str,
        width: Pixels,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> impl IntoElement {
        // Eight cells across the row (4px padding and gaps, a 1px border), square up to
        // 56px tall.
        let across = (width - px(10.) - px(4.) * 7.) / 8.;
        let cell = across.min(SPARE_ROWS);
        let tool_button = |id: &'static str,
                           tool: EditTool,
                           glyph: gpui_kit::component::Icon,
                           label: &'static str,
                           cx: &mut Context<Self>| {
            let selected = self.tool == tool;
            div()
                .id(SharedString::from(format!("{id}-{color:?}")))
                .test_support()
                .role(gpui_kit::Role::Button)
                .keyboard_focus(palette.primary)
                .aria_label(label)
                .aria_selected(selected)
                .flex_1()
                .h(cell)
                .flex()
                .items_center()
                .justify_center()
                .rounded(radii::BOX)
                .text_color(if selected {
                    palette.text
                } else {
                    palette.text_muted
                })
                .cursor_pointer()
                .map(|spare| chosen(spare, selected, palette))
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(label).build(window, cx)
                })
                .on_click(cx.listener(move |this, _, _, cx| this.choose_tool(tool, cx)))
                .child(glyph.size(px(20.)))
        };
        let pieces = ROLES.map(|role| {
            self.render_spare_piece(Piece { color, role }, set, (across, cell), palette, cx)
        });
        h_flex()
            .gap(px(4.))
            .p(px(4.))
            .rounded(radii::BOX)
            .border_1()
            .border_color(palette.border)
            .bg(palette.elevated)
            .child(tool_button(
                "move-pieces",
                EditTool::Pointer,
                icon("mouse-pointer-2"),
                "Move pieces",
                cx,
            ))
            .children(pieces)
            .child(tool_button(
                "remove-pieces",
                EditTool::Trash,
                icon("trash-2"),
                "Remove pieces",
                cx,
            ))
    }

    /// The board between the spare rows of its two sides, and the voice bar.
    fn render_board_column(
        &self,
        board_size: Pixels,
        set: &str,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let (top, bottom) = if self.orientation == Color::White {
            (Color::Black, Color::White)
        } else {
            (Color::White, Color::Black)
        };
        v_flex()
            .w(board_size)
            .flex_none()
            .gap(px(8.))
            .child(self.render_spares(top, set, board_size, cx, palette))
            .child(crate::board::resizable(&self.board))
            .child(self.render_spares(bottom, set, board_size, cx, palette))
            // Voice sits at the end of its row.
            .child(
                // At the row's start, as the trainers place it: the line that appears once
                // voice is on grows away from the button, where at the end it pushed the button
                // across the row.
                h_flex().child(
                    self.voice.bar(
                        cx.entity().downgrade(),
                        |this: &mut Self| &mut this.voice,
                        BarSpec {
                            id: "editor-voice",
                            hint: "Say “white knight F three”, “remove E four” or “clear board”",
                            active: true,
                            grammar: kchess_domain::voice::grammar(
                                kchess_domain::voice::Grammar::Editor,
                            )
                            .to_vec(),
                        },
                        cx,
                    ),
                ),
            )
    }

    /// The side to move.
    fn render_turn(&self, palette: &Palette, cx: &Context<Self>) -> Div {
        let turn = self.setup.turn;
        v_flex()
            .gap(px(8.))
            .child(field_label("Side to move", palette))
            .child(widgets::pills(
                "editor-turn",
                ["White", "Black"]
                    .into_iter()
                    .map(|text| Pill {
                        icon: None,
                        label: text.into(),
                        badge: None,
                        disabled: false,
                    })
                    .collect(),
                usize::from(turn == Color::Black),
                {
                    let page = cx.entity().downgrade();
                    move |index, _, cx| {
                        let turn = if index == 1 {
                            Color::Black
                        } else {
                            Color::White
                        };
                        page.update(cx, |page, cx| page.set_turn(turn, cx)).ok();
                    }
                },
                false,
                palette,
            ))
    }

    /// The castling rights, each allowed only where the king and rook stand for it.
    fn render_castling(&self, palette: &Palette, cx: &Context<Self>) -> Div {
        let available = editor::castling_available(&self.setup.board);
        let castling = CASTLING.map(|(key, text)| {
            let allowed = available.has(key);
            Checkbox::new(SharedString::from(format!("castling-{key}")))
                .label(text)
                .min_h(px(24.))
                .items_center()
                .checked(self.setup.castling.has(key) && allowed)
                .disabled(!allowed)
                .when(!allowed, |checkbox| {
                    checkbox.tooltip("Needs the king on its back rank and a rook on that side")
                })
                .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                    this.setup.castling.set(key, *checked);
                    this.changed(cx);
                }))
                .into_any_element()
        });
        let [k, q, bk, bq] = castling;
        v_flex()
            .gap(px(8.))
            .child(field_label("Castling", palette))
            .child(
                v_flex()
                    .gap(px(8.))
                    .text_size(px(13.))
                    .child(
                        h_flex()
                            .gap(px(12.))
                            .child(div().flex_1().child(k))
                            .child(div().flex_1().child(q)),
                    )
                    .child(
                        h_flex()
                            .gap(px(12.))
                            .child(div().flex_1().child(bk))
                            .child(div().flex_1().child(bq)),
                    ),
            )
    }

    /// The position as FEN, to edit or copy, and what is wrong with what was typed.
    fn render_fen_box(&self, palette: &Palette, cx: &Context<Self>) -> Div {
        v_flex()
            .gap(px(8.))
            .child(field_label("FEN", palette))
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(
                        div().flex_1().min_w_0().child(
                            // 12px monospace, set on the input, whose size
                            // would otherwise make it 14px.
                            Input::new(&self.fen_input)
                                .small()
                                .text_size(px(12.))
                                .font_family("Menlo")
                                .aria_label("FEN"),
                        ),
                    )
                    .child(
                        Button::new("copy-fen")
                            .outline()
                            .small()
                            .icon(icon("copy"))
                            .tooltip("Copy FEN")
                            .accessibility_label("Copy FEN")
                            .on_click(cx.listener(|this, _, window, cx| this.copy_fen(window, cx))),
                    ),
            )
            .children(self.fen_error.clone().map(|error| {
                div()
                    .text_size(px(12.))
                    .text_color(palette.error)
                    .child(error)
            }))
    }

    /// What to do with the position: analyse it, or play it.
    fn render_panel_actions(&self, blocked: bool, palette: &Palette, cx: &Context<Self>) -> Div {
        v_flex()
            .flex_none()
            .pt(px(14.))
            .border_t_1()
            .border_color(palette.border)
            .gap(px(8.))
            .child(
                Button::new("analyse-position")
                    .primary()
                    .w_full()
                    .icon(icon("microscope"))
                    .label("Analyse this position")
                    .disabled(blocked)
                    .on_click(cx.listener(|this, _, window, cx| this.analyse(window, cx))),
            )
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(
                        Button::new("play-stockfish")
                            .outline()
                            .flex_1()
                            .icon(icon("cpu"))
                            .label("Play Stockfish")
                            .disabled(blocked)
                            .on_click(cx.listener(|this, _, window, cx| {
                                crate::pages::computer::play_from(
                                    crate::game::setup_from_fen(&this.fen()),
                                    window,
                                    cx,
                                )
                            })),
                    )
                    .child(
                        Button::new("play-friend")
                            .outline()
                            .flex_1()
                            .icon(icon("users"))
                            .label("Play a friend here")
                            .disabled(blocked)
                            .on_click(cx.listener(|this, _, window, cx| {
                                crate::pages::local::play_from(
                                    crate::game::setup_from_fen(&this.fen()),
                                    window,
                                    cx,
                                )
                            })),
                    ),
            )
    }

    /// Setting the board to a known position, and flipping it.
    fn render_board_tools(&self, cx: &Context<Self>) -> Div {
        h_flex()
            .flex_wrap()
            .gap(px(8.))
            .child(
                div().flex_1().min_w(px(160.)).child(
                    Select::new(&self.preset_select)
                        .placeholder("Set the board")
                        .search_placeholder("Search positions")
                        .menu_max_h(px(360.))
                        .accessibility_label("Set the board"),
                ),
            )
            .child(
                Button::new("flip-board")
                    .outline()
                    .icon(icon("arrow-up-down"))
                    .label("Flip board")
                    .on_click(cx.listener(|this, _, _, cx| this.flip(cx))),
            )
    }
}

/// A spare piece's or tool's cell, lit while it is the one chosen. Every cell has the border, clear
/// but on the chosen one: the chosen one's alone made it 4 px wider and slid the row under the
/// pointer that chose it.
fn chosen<E: StatefulInteractiveElement + Styled>(cell: E, selected: bool, palette: &Palette) -> E {
    let cell = cell.border_2().border_color(transparent_black());
    if selected {
        cell.bg(tint(palette.primary, 30.))
            .border_color(palette.primary)
    } else {
        cell.pressable(palette)
    }
}

impl Render for EditorPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let set = looks::piece_set(&crate::settings::frontend(cx).piece_set).to_string();
        let problem = self.problem();
        let board_size = self
            .layout
            .board_size_in(px(0.), SPARE_ROWS + VOICE_BAR, window);
        let board_column = self.render_board_column(board_size, &set, &palette, cx);
        // The position's settings scroll; what to do with it stays in view below them.
        let settings = v_flex()
            .id("editor-settings")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(16.))
            // Only what stops the analysis: a legal position needs no word, and the side to
            // move is the choice below.
            .children(problem.clone().map(|problem| {
                widgets::StatusBanner::new(
                    Tone::Alert,
                    icon("triangle-alert"),
                    "Not a legal position yet".into(),
                )
                .detail(problem.into())
            }))
            // A position read from a picture: the squares it was unsure of are ringed.
            .when(!self.marked.is_empty(), |panel| {
                panel.child(
                    div()
                        .id("editor-marked")
                        .test_support()
                        .text_size(px(12.))
                        .text_color(palette.text_muted)
                        .child(SharedString::new_static("Check the marked squares")),
                )
            })
            // Read from the wrong side, a picture's pieces are all on the opposite squares.
            .when(self.from_picture, |panel| {
                panel.child(
                    widgets::text_button("editor-turn-around")
                        .label(if self.orientation == Color::White {
                            "Picture was from Black's side"
                        } else {
                            "Picture was from White's side"
                        })
                        .on_click(cx.listener(|this, _, _, cx| this.turn_around(cx))),
                )
            })
            .child(
                v_flex()
                    .gap(px(8.))
                    .child(field_label("Variant", &palette))
                    .child(
                        Select::new(&self.variant_select)
                            .small()
                            .accessibility_label("Choose a variant"),
                    ),
            )
            .child(self.render_turn(&palette, cx))
            .child(self.render_castling(&palette, cx))
            .when(!self.ep_squares.is_empty(), |panel| {
                panel.child(
                    v_flex()
                        .gap(px(8.))
                        .child(field_label("En passant", &palette))
                        .child(
                            div().w(px(128.)).child(
                                Select::new(&self.ep_select)
                                    .small()
                                    .accessibility_label("En passant"),
                            ),
                        ),
                )
            })
            .child(self.render_fen_box(&palette, cx))
            .child(self.render_board_tools(cx));
        let panel = widgets::side_panel(&palette)
            .id("editor-panel")
            .test_support()
            .h(self
                .layout
                .fixed(self.layout.panel_height_px(board_size) + SPARE_ROWS))
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(PANEL_MAX)
            .gap(px(14.))
            .child(settings)
            .child(self.render_panel_actions(problem.is_some(), &palette, cx));
        div()
            .size_full()
            .track_focus(&self.focus)
            // The FEN box takes these for its own text first.
            .on_action(cx.listener(|this, _: &Undo, _, cx| this.undo(cx)))
            .on_action(cx.listener(|this, _: &Redo, _, cx| this.redo(cx)))
            .takes_keys(&self.focus)
            .child(
                self.layout
                    .render("editor", board_column, panel, window, cx),
            )
    }
}

impl crate::pages::PageAction for Action {
    fn info(&self) -> crate::pages::ActionInfo {
        use crate::pages::{ActionInfo, ActionRole};
        match self {
            Action::StartPosition => {
                ActionInfo::new("editor:start", "Starting position", "rotate-ccw", "reset")
            }
            Action::ClearBoard => ActionInfo::new("editor:clear", "Clear board", "eraser", "empty"),
            Action::Flip => ActionInfo::flip("editor:flip"),
            Action::CopyFen => {
                ActionInfo::new("editor:copy-fen", "Copy FEN", "copy", "position clipboard")
                    .role(ActionRole::Copy)
            }
            Action::Analyse => ActionInfo::new(
                "editor:analyse",
                "Analyse this position",
                "microscope",
                "analysis",
            ),
            Action::PlayStockfish => {
                ActionInfo::new("editor:stockfish", "Play Stockfish", "cpu", "computer")
            }
            Action::PlayFriend => ActionInfo::new(
                "editor:friend",
                "Play a friend here",
                "users",
                "over the board local",
            ),
        }
    }
}

impl PageView for EditorPage {
    const INFO: crate::pages::PageInfo = crate::pages::PageInfo {
        page: crate::pages::Page::Editor,
        label: "Board editor",
        short: "Board editor",
        icon: "pencil-ruler",
        group: Some(crate::pages::NavGroup::Review),
        keywords: "setup position fen",
    };

    type Action = Action;

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        EditorPage::new(window, cx)
    }

    fn follow(&mut self, link: Link, window: &mut Window, cx: &mut Context<Self>) {
        if let Link::EditPosition { setup, orientation } = link {
            self.set_position(setup.variant, &setup.fen, orientation, window, cx);
        }
    }

    fn actions(&self, _: &App) -> Vec<Action> {
        let mut actions = vec![
            Action::StartPosition,
            Action::ClearBoard,
            Action::Flip,
            Action::CopyFen,
        ];
        if self.problem().is_none() {
            actions.extend([Action::Analyse, Action::PlayStockfish, Action::PlayFriend]);
        }
        actions
    }

    fn act(this: &Entity<Self>, action: Action, window: &mut Window, cx: &mut App) {
        this.update(cx, |page, cx| page.act(action, window, cx));
    }
}

/// The board editor on a setup's position.
pub fn edit_position(
    setup: Setup,
    orientation: shakmaty::Color,
    window: &mut Window,
    cx: &mut App,
) {
    kchess_ui_nav::link::follow(Link::EditPosition { setup, orientation }, window, cx);
}

/// The board editor on a position read from a picture, to check before analysing or playing it.
pub fn edit_recognised(
    recognised: &kchess_ui_reader::picture::Recognised,
    window: &mut Window,
    cx: &mut App,
) {
    let orientation = if recognised.white_at_bottom {
        Color::White
    } else {
        Color::Black
    };
    if let Some(editor) = crate::shell::made::<EditorPage>(window, cx) {
        let marked = recognised.doubtful.clone();
        editor.update(cx, |editor, cx| {
            editor.set_picture_position(&recognised.fen, orientation, marked, window, cx)
        });
    }
    crate::shell::open(crate::pages::Page::Editor, window, cx);
}

/// A settings field's label.
fn field_label(text: &'static str, palette: &Palette) -> Div {
    div()
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(palette.text_muted)
        .child(text)
}

#[cfg(test)]
mod tests {
    use super::{castling_pieces, standard_castling_pieces};

    /// What a castling right names: the king's file and the outermost rook's on that side.
    #[test]
    fn a_castling_right_names_its_king_and_rook() {
        let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR";
        for key in ["K", "Q", "k", "q"] {
            assert_eq!(
                castling_pieces(start, key),
                standard_castling_pieces(key),
                "{key}"
            );
        }
        // Chess960 start 0: king on g, rooks on f and h.
        let shuffled = "bbqnnrkr/pppppppp/8/8/8/8/PPPPPPPP/BBQNNRKR";
        assert_eq!(castling_pieces(shuffled, "K"), (Some(6), Some(7)));
        assert_eq!(castling_pieces(shuffled, "q"), (Some(6), Some(5)));
        // The king stepped to d1: no longer the standard pieces, so that tick is cleared.
        let moved = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBK1BNR";
        assert_ne!(castling_pieces(moved, "Q"), standard_castling_pieces("Q"));
    }
}
