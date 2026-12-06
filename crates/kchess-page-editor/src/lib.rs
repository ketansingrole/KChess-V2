//! The board editor: set up any position, as on Lichess.
//! Drag pieces anywhere (off the board removes them), drag new ones in from the spare rows, or
//! pick a spare piece (or the bin) and click squares; choose the side to move, castling rights
//! and en passant, or type a FEN, in any variant KChess plays (a Crazyhouse FEN keeps its
//! pockets, a Three-check one its checks). Then analyse the position or play it: Play Stockfish
//! and Play a friend here open their pages through the shell (`kchess_ui_nav::link`), never
//! naming them.

// A failure is an answer, never a panic: no `unwrap` or `expect` outside tests (`check`).
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![warn(unreachable_pub)]

// Only for its features (`crates/kchess-hack`); naming it tells Cargo the dependency is used.
use kchess_hack as _;

mod draw;
mod fen;
mod spoken;
#[cfg(test)]
mod tests;

use gpui_kit::component::IndexPath;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::searchable_list::{SearchableGroup, SearchableVec};
use gpui_kit::component::select::{SelectEvent, SelectState};
use gpui_kit::*;
use kchess_contracts::Level;
use kchess_domain::editor::{self, EditorSetup};
use kchess_domain::variant::{Setup, Variant};
use kchess_ui::widgets::Choice;
use kchess_ui_app::log;
use kchess_ui_app::settings::{SettingsChanged, SettingsHandle};
use kchess_ui_audio::voice;
use kchess_ui_audio::voice::control::Control;
use kchess_ui_board::analysis;
use kchess_ui_board::board::{BoardEvent, BoardState, ChessBoard, Circle, EditTool};
use kchess_ui_board::game::{STANDARD_FEN, position_problem, setup_from_fen};
use kchess_ui_nav::link::{Link, follow};
use kchess_ui_nav::page::{ActionInfo, ActionRole, NavGroup, Page, PageAction, PageInfo, PageView};
use kchess_ui_nav::play_layout::PlayLayout;
use shakmaty::{ByColor, ByRole, Color, RemainingChecks, Role};

use fen::{castling_pieces, standard_castling_pieces, variant_fen};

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
                kchess_domain::training::openings::popular_positions()
                    .into_iter()
                    .map(|(name, fen)| Choice::new(fen, name)),
            ),
        ]
        .into_iter()
        .chain(endgames)
        .collect::<Vec<_>>(),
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

    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> EditorPage {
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
                &voice::handle(cx),
                window,
                |this, _, event: &voice::VoiceEvent, window, cx| {
                    this.voice_heard(event, window, cx)
                },
            ),
            cx.observe(&voice::handle(cx), |_, _, cx| cx.notify()),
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
    pub(crate) fn set_position(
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
    pub(crate) fn set_picture_position(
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
    #[cfg(any(test, feature = "test-support"))]
    pub fn marked(&self) -> &[shakmaty::Square] {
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
            setup_from_fen(&self.fen())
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
            Err(cause) => log::write(
                Level::Warn,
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
                    log::write(Level::Warn, "editor", &format!("a preset is no FEN: {fen}"));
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
            Action::PlayStockfish => follow(Link::PlayComputerFrom(self.game_setup()), window, cx),
            Action::PlayFriend => follow(Link::PlayFriendFrom(self.game_setup()), window, cx),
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
        analysis::open(analysis::Open::Setup { setup, orientation }, window, cx);
    }
}

impl PageAction for Action {
    fn info(&self) -> ActionInfo {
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
    const INFO: PageInfo = PageInfo {
        page: Page::Editor,
        label: "Board editor",
        short: "Board editor",
        icon: "pencil-ruler",
        group: Some(NavGroup::Review),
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
pub fn edit_position(setup: Setup, orientation: Color, window: &mut Window, cx: &mut App) {
    follow(Link::EditPosition { setup, orientation }, window, cx);
}

/// The board editor on a position read from a picture, facing as the picture did (`orientation`
/// at the bottom), with the squares it was unsure of (`marked`) ringed, to check before analysing
/// or playing it.
pub fn edit_picture(
    fen: &str,
    orientation: Color,
    marked: Vec<shakmaty::Square>,
    window: &mut Window,
    cx: &mut App,
) {
    if let Some(editor) = kchess_ui_nav::shell::made::<EditorPage>(window, cx) {
        editor.update(cx, |editor, cx| {
            editor.set_picture_position(fen, orientation, marked, window, cx)
        });
    }
    kchess_ui_nav::shell::open(Page::Editor, window, cx);
}
