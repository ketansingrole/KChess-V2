//! The board editor over a scripted core, in a shell holding only it: pieces placed, moved and
//! cleared, the side to move, castling and en passant, a FEN typed and copied, Set the board's
//! positions, Undo and Redo, a position no game can start from refused, a picture's position
//! checked and turned around, and Analyse, Play Stockfish and Play a friend here as the analysis
//! board's open and the links they are.

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::component::input::{Redo, Undo};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    AppContext as _, ElementId, Entity, InputEvent as _, KeyBinding, Modifiers, MouseButton,
    MouseDownEvent, MouseUpEvent, Pixels, Point, WindowHandle,
};
use kchess_domain::variant::{Setup, Variant};
use kchess_ui_board::analysis::{Analysis, AnalysisBoard, Open, Saving, Shown};
use kchess_ui_board::testing::Started;
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::PageView as _;
use kchess_ui_nav::testing::OnlyPage;
use shakmaty::{Color, Square};

use super::{Action, EditorPage};

const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
const EMPTY_FEN: &str = "8/8/8/8/8/8/8/8 w - - 0 1";

/// What the analysis board was asked to open: each position set up, facing its way.
#[derive(Clone, Default)]
struct Board(Rc<RefCell<Vec<(Setup, Color)>>>);

impl AnalysisBoard for Board {
    fn open(&self, open: Open, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) {
        if let Open::Setup { setup, orientation } = open {
            self.0.borrow_mut().push((setup, orientation));
        }
    }

    fn shown(&self, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) -> Option<Shown> {
        None
    }

    fn save_study(&self, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) -> Option<Saving> {
        None
    }
}

struct Editor {
    app: Started,
    window: WindowHandle<gpui_kit::base::Root>,
    page: Entity<EditorPage>,
    shell: Rc<OnlyPage>,
    board: Board,
}

/// The page in a window of its own, in a shell holding only it, over a scripted core, with Undo
/// and Redo on their keys as the app's menu binds them.
fn open(cx: &mut gpui_kit::TestAppContext) -> Editor {
    let (mut app, _script) = Started::scripted(cx);
    let board = Board::default();
    let analysis = board.clone();
    let (window, page) = app.with_window(|_, cx| {
        cx.set_global(Analysis(Rc::new(analysis)));
        let bind = |keys: &str, action: Box<dyn gpui_kit::Action>, cx: &gpui_kit::App| {
            KeyBinding::load(keys, action, None, false, None, cx).expect("a binding")
        };
        let bindings = [
            bind("secondary-z", Box::new(Undo), cx),
            bind("shift-secondary-z", Box::new(Redo), cx),
        ];
        cx.bind_keys(bindings);
        let bounds = gpui_kit::Bounds::centered(
            None,
            gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(1100.)),
            cx,
        );
        let options = gpui_kit::WindowOptions {
            window_bounds: Some(gpui_kit::WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        let (window, page) = gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| EditorPage::new(window, cx))
        })
        .expect("a window");
        let window = window
            .downcast::<gpui_kit::base::Root>()
            .expect("the window's root");
        (window, page)
    });
    let shell = Rc::new(OnlyPage::of(page.clone()));
    app.with_window(|_, cx| cx.set_global(kchess_ui_nav::shell::Navigator(shell.clone())));
    let mut editor = Editor {
        app,
        window,
        page,
        shell,
        board,
    };
    editor.wait_for_fen(START_FEN);
    editor
}

impl Editor {
    fn drawn<R>(&mut self, read: impl FnOnce(&mut gpui_kit::Window, &mut gpui_kit::App) -> R) -> R {
        self.app.cx().run_until_parked();
        self.app
            .cx()
            .update_window(self.window.into(), |_, window, cx| {
                window.render_frame(cx);
                read(window, cx)
            })
            .expect("the window")
    }

    /// Work on the page, in its window.
    fn update<R>(
        &mut self,
        work: impl FnOnce(
            &mut EditorPage,
            &mut gpui_kit::Window,
            &mut gpui_kit::Context<EditorPage>,
        ) -> R,
    ) -> R {
        let page = self.page.clone();
        let result = self
            .app
            .cx()
            .update_window(self.window.into(), |_, window, cx| {
                page.update(cx, |page, cx| work(page, window, cx))
            })
            .expect("the window");
        self.app.cx().run_until_parked();
        result
    }

    fn read<R>(&mut self, read: impl FnOnce(&EditorPage, &gpui_kit::App) -> R) -> R {
        let page = self.page.clone();
        self.app.cx().update(|cx| read(page.read(cx), cx))
    }

    /// Work in the page's window, as another page or the app would.
    fn in_window(&mut self, work: impl FnOnce(&mut gpui_kit::Window, &mut gpui_kit::App)) {
        self.app
            .cx()
            .update_window(self.window.into(), |_, window, cx| work(window, cx))
            .expect("the window");
        self.app.cx().run_until_parked();
    }

    fn shows(&mut self, id: impl Into<ElementId>) -> bool {
        let id = id.into();
        self.drawn(|window, _| window.try_find(id).is_some_and(|element| element.visible()))
    }

    fn label(&mut self, id: impl Into<ElementId>) -> Option<String> {
        let id = id.into();
        self.drawn(|window, _| {
            window
                .try_find(id)
                .and_then(|element| element.label().map(str::to_string))
        })
    }

    fn selected(&mut self, id: impl Into<ElementId>) -> Option<bool> {
        let id = id.into();
        self.drawn(|window, _| window.try_find(id).and_then(|element| element.selected()))
    }

    fn checked(&mut self, id: impl Into<ElementId>) -> Option<bool> {
        let id = id.into();
        self.drawn(|window, _| window.try_find(id).and_then(|element| element.checked()))
    }

    fn enabled(&mut self, id: impl Into<ElementId>) -> bool {
        let id = id.into();
        self.drawn(|window, _| window.find(id).disabled() != Some(true))
    }

    /// What the banner over the panel says, if it shows.
    fn status(&mut self) -> Option<String> {
        self.label("status-banner")
    }

    fn click(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        self.drawn(|window, cx| window.click(id, cx));
        self.app.cx().run_until_parked();
    }

    fn press(&mut self, key: &str) {
        self.drawn(|window, cx| window.press(key, cx));
        self.app.cx().run_until_parked();
    }

    fn type_text(&mut self, text: &str) {
        self.drawn(|window, cx| window.input(text, cx));
        self.app.cx().run_until_parked();
    }

    /// Press where the element named `label` is drawn, as a pointer would: a field or a select.
    fn click_label(&mut self, label: &str) {
        let at: Point<Pixels> = self.drawn(|window, _| {
            window
                .try_find_by_label(label)
                .unwrap_or_else(|| panic!("an element named {label:?}"))
                .bounds()
                .center()
        });
        self.drawn(|window, cx| {
            let down = MouseDownEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            };
            let up = MouseUpEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: Modifiers::default(),
                click_count: 1,
            };
            window.dispatch_event(down.to_platform_input(), cx);
            window.dispatch_event(up.to_platform_input(), cx);
        });
        self.app.cx().run_until_parked();
    }

    /// The centre of `square` ("e2") on the board, in the window, with White at the bottom.
    fn square(&mut self, square: &str) -> Point<Pixels> {
        let board = self.drawn(|window, _| window.find("chess-board").bounds());
        let side = board.size.width / 8.;
        let column = f32::from(square.as_bytes()[0] - b'a');
        let row = 7. - f32::from(square.as_bytes()[1] - b'1');
        board.origin + gpui_kit::point(side * (column + 0.5), side * (row + 0.5))
    }

    fn click_square(&mut self, square: &str) {
        let board = self.drawn(|window, _| window.find("chess-board").bounds());
        let offset = self.square(square) - board.origin;
        self.drawn(|window, cx| window.click_at("chess-board", offset, cx));
        self.app.cx().run_until_parked();
    }

    fn drag_square(&mut self, from: &str, to: &str) {
        let (from, to) = (self.square(from), self.square(to));
        self.drawn(|window, cx| window.drag(from, to, cx));
        self.app.cx().run_until_parked();
    }

    /// The FEN box holds `expected`, and the page's position is it.
    fn wait_for_fen(&mut self, expected: &str) {
        let shown = self.drawn(|window, _| {
            window
                .try_find_by_label("FEN")
                .and_then(|fen| fen.value().map(str::to_string))
        });
        assert_eq!(shown.as_deref(), Some(expected));
        assert_eq!(self.read(|page, _| page.fen()), expected);
    }

    /// Type `fen` over what the FEN box holds, and press Enter.
    fn type_fen(&mut self, fen: &str) {
        self.click_label("FEN");
        self.press("secondary-a");
        self.type_text(fen);
        self.press("enter");
    }

    /// Set the board to the position Set the board names `name`, found by searching for it.
    fn set_board(&mut self, name: &str) {
        self.click_label("Set the board");
        self.type_text(name);
        self.press("enter");
    }

    fn act(&mut self, action: Action) {
        self.update(|page, window, cx| page.act(action, window, cx));
    }

    /// The links the page followed, as the shell recorded them.
    fn followed(&self) -> Vec<String> {
        self.shell.opened.borrow().clone()
    }
}

const ALL_ACTIONS: [Action; 7] = [
    Action::StartPosition,
    Action::ClearBoard,
    Action::Flip,
    Action::CopyFen,
    Action::Analyse,
    Action::PlayStockfish,
    Action::PlayFriend,
];

/// The editor opens on the standard start: a legal position, White to move, every castling right
/// ticked, nothing to warn of and no en passant to choose.
#[gpui_kit::test]
fn the_editor_starts_from_the_standard_position(cx: &mut gpui_kit::TestAppContext) {
    let mut editor = open(cx);
    assert_eq!(editor.status(), None, "a legal position has no banner");
    assert!(editor.enabled("analyse-position"));
    assert_eq!(editor.selected(("editor-turn", 0usize)), Some(true));
    for key in ["K", "Q", "k", "q"] {
        assert_eq!(
            editor.checked(format!("castling-{key}")),
            Some(true),
            "{key}"
        );
    }
    assert!(editor.drawn(|window, _| window.try_find_by_label("En passant").is_none()));
    assert_eq!(editor.read(|page, cx| page.actions(cx)), ALL_ACTIONS);
}

/// Pieces chosen from the spare rows are put on the squares clicked; the bin takes them off, a
/// dragged piece moves, and Clear board and Starting position set the board as they say.
#[gpui_kit::test]
fn pieces_are_placed_moved_and_cleared(cx: &mut gpui_kit::TestAppContext) {
    let mut editor = open(cx);
    editor.set_board("Empty board");
    editor.wait_for_fen(EMPTY_FEN);
    for (piece, squares) in [
        ("spare-White-King", &["g1"][..]),
        ("spare-White-Rook", &["a1"]),
        ("spare-Black-King", &["g8"]),
        ("spare-Black-Pawn", &["f7", "g7", "h7"]),
    ] {
        editor.click(piece);
        for square in squares {
            editor.click_square(square);
        }
    }
    editor.wait_for_fen("6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1");
    assert_eq!(editor.status(), None, "a legal position has no banner");

    editor.click("remove-pieces-White");
    editor.click_square("h7");
    editor.wait_for_fen("6k1/5pp1/8/8/8/8/8/R5K1 w - - 0 1");
    editor.click("move-pieces-White");
    editor.drag_square("a1", "a7");
    editor.wait_for_fen("6k1/R4pp1/8/8/8/8/8/6K1 w - - 0 1");

    editor.act(Action::ClearBoard);
    editor.wait_for_fen(EMPTY_FEN);
    editor.act(Action::StartPosition);
    editor.wait_for_fen(START_FEN);
}

/// A spare piece is a button a screen reader names, chosen as the tools beside it are.
#[gpui_kit::test]
fn a_spare_piece_is_a_named_button_that_is_chosen(cx: &mut gpui_kit::TestAppContext) {
    let mut editor = open(cx);
    let queen = editor.drawn(|window, _| window.find("spare-White-Queen"));
    assert_eq!(queen.role(), Some(gpui_kit::Role::Button));
    assert_eq!(queen.label(), Some("White queen"));
    assert_eq!(queen.selected(), Some(false));
    editor.click("spare-White-Queen");
    assert_eq!(editor.selected("spare-White-Queen"), Some(true));
    assert_eq!(editor.selected("spare-Black-Queen"), Some(false));
    assert_eq!(editor.selected("move-pieces-White"), Some(false));
}

/// The side to move and the castling rights are the FEN's; a right needs its king and rook at
/// home.
#[gpui_kit::test]
fn the_side_to_move_and_castling_rights_show_in_the_fen(cx: &mut gpui_kit::TestAppContext) {
    let mut editor = open(cx);
    editor.click(("editor-turn", 1usize));
    editor.wait_for_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR b KQkq - 0 1");
    assert_eq!(editor.selected(("editor-turn", 1usize)), Some(true));
    assert_eq!(editor.status(), None, "a legal position has no banner");
    editor.click("castling-K");
    editor.click("castling-q");
    editor.wait_for_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR b Qk - 0 1");

    editor.set_board("Empty board");
    assert!(!editor.enabled("castling-K"));
    assert_eq!(editor.checked("castling-K"), Some(false));
}

/// A pasted Chess960 position keeps its castling; a king moved off e1 in a standard one loses
/// White's, rather than castling Chess960-style from d1.
#[gpui_kit::test]
fn chess960_castling_is_kept_and_a_moved_king_drops_its_own(cx: &mut gpui_kit::TestAppContext) {
    let mut editor = open(cx);
    editor.drag_square("e1", "d1");
    editor.wait_for_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBK1BNR w kq - 0 1");
    // Castling from d1 is allowed in Chess960, and offered, but not ticked for you.
    assert!(editor.enabled("castling-Q"));
    assert_eq!(editor.checked("castling-Q"), Some(false));

    editor.type_fen("bbqnnrkr/pppppppp/8/8/8/8/PPPPPPPP/BBQNNRKR w HFhf - 0 1");
    editor.wait_for_fen("bbqnnrkr/pppppppp/8/8/8/8/PPPPPPPP/BBQNNRKR w KQkq - 0 1");
    for key in ["K", "Q", "k", "q"] {
        assert_eq!(
            editor.checked(format!("castling-{key}")),
            Some(true),
            "{key}"
        );
    }
    assert_eq!(editor.status(), None, "a legal position has no banner");
}

/// A pawn that has just stepped two squares can be taken en passant: a FEN's square is kept and
/// chosen, the choice offers None too, and the other side to move has no such square.
#[gpui_kit::test]
fn an_en_passant_square_is_kept_and_chosen(cx: &mut gpui_kit::TestAppContext) {
    let mut editor = open(cx);
    let passed = "rnbqkbnr/ppp1pppp/8/3pP3/8/8/PPPP1PPP/RNBQKBNR w KQkq d6 0 1";
    editor.type_fen(passed);
    editor.wait_for_fen(passed);
    assert_eq!(editor.read(|page, _| page.ep_squares.clone()), ["d6"]);

    editor.click_label("En passant");
    editor.press("up");
    editor.press("enter");
    editor.wait_for_fen("rnbqkbnr/ppp1pppp/8/3pP3/8/8/PPPP1PPP/RNBQKBNR w KQkq - 0 1");
    editor.click_label("En passant");
    editor.press("down");
    editor.press("enter");
    editor.wait_for_fen(passed);

    // Black to move: no white pawn has just stepped two squares.
    editor.click(("editor-turn", 1usize));
    editor.wait_for_fen("rnbqkbnr/ppp1pppp/8/3pP3/8/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1");
    assert!(editor.read(|page, _| page.ep_squares.is_empty()));
    assert!(editor.drawn(|window, _| window.try_find_by_label("En passant").is_none()));
}

/// A FEN typed sets the board, its side to move with it; text that is no FEN is refused with a
/// word and changes nothing. Copy FEN puts the position on the clipboard.
#[gpui_kit::test]
fn a_typed_fen_sets_the_board_and_the_fen_is_copied(cx: &mut gpui_kit::TestAppContext) {
    let mut editor = open(cx);
    editor.type_fen("bad-fen");
    assert_eq!(
        editor.read(|page, _| page.fen_error.clone()).as_deref(),
        Some("That is not a valid FEN")
    );
    assert_eq!(editor.read(|page, _| page.fen()), START_FEN);
    assert_eq!(editor.status(), None, "a legal position has no banner");

    let ending = "4k3/8/8/8/8/8/4P3/4K3 b - - 0 1";
    editor.type_fen(ending);
    editor.wait_for_fen(ending);
    assert_eq!(editor.read(|page, _| page.fen_error.clone()), None);
    assert_eq!(editor.selected(("editor-turn", 1usize)), Some(true));

    editor.click("copy-fen");
    let copied = editor
        .app
        .cx()
        .read_from_clipboard()
        .and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some(ending));
}

/// A position no game can start from says why, and nothing analyses or plays it: not its
/// buttons, not Quick Pick, whose actions leave them out until it is legal again.
#[gpui_kit::test]
fn an_illegal_position_is_refused(cx: &mut gpui_kit::TestAppContext) {
    let mut editor = open(cx);
    // Seventeen pieces to a side is more than Stockfish will take.
    let crowded = "rnbqkbnr/pppppppp/8/8/3q4/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    editor.type_fen(crowded);
    editor.wait_for_fen(crowded);
    assert_eq!(editor.status().as_deref(), Some("Not a legal position yet"));
    for action in ["analyse-position", "play-stockfish", "play-friend"] {
        assert!(!editor.enabled(action), "{action} needs a legal position");
    }
    assert_eq!(editor.read(|page, cx| page.actions(cx)), ALL_ACTIONS[..4]);
    for action in [Action::Analyse, Action::PlayStockfish, Action::PlayFriend] {
        editor.act(action);
    }
    assert!(editor.board.0.borrow().is_empty());
    assert!(editor.followed().is_empty(), "{:?}", editor.followed());

    // No kings at all.
    editor.act(Action::ClearBoard);
    assert_eq!(editor.status().as_deref(), Some("Not a legal position yet"));
    editor.act(Action::StartPosition);
    assert_eq!(editor.status(), None);
    assert_eq!(editor.read(|page, cx| page.actions(cx)), ALL_ACTIONS);
}

/// Analyse opens the position on the analysis board, facing as the editor does; Play Stockfish
/// and Play a friend here follow links to their pages with the position. None names the other
/// page's crate. Quick Pick runs the same.
#[gpui_kit::test]
fn the_position_is_analysed_and_played_through_links(cx: &mut gpui_kit::TestAppContext) {
    let mut editor = open(cx);
    let ending = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1";
    editor.type_fen(ending);
    editor.wait_for_fen(ending);
    editor.click("flip-board");
    editor.click("analyse-position");
    editor.click("play-stockfish");
    editor.click("play-friend");
    let setup = Setup::standard_at(ending);
    let links = [
        format!("Computer:{:?}", Link::PlayComputerFrom(setup.clone())),
        format!("Local:{:?}", Link::PlayFriendFrom(setup.clone())),
    ];
    assert_eq!(*editor.board.0.borrow(), [(setup.clone(), Color::Black)]);
    assert_eq!(editor.followed(), links);

    editor.shell.opened.borrow_mut().clear();
    for action in [Action::Analyse, Action::PlayStockfish, Action::PlayFriend] {
        editor.act(action);
    }
    assert_eq!(editor.board.0.borrow().len(), 2);
    assert_eq!(editor.followed(), links);
}

/// A position set up in another variant is played in that variant: Horde's start, which has no
/// white king, goes to Stockfish and over the board as a Horde game. A pasted Crazyhouse FEN
/// brings its variant and keeps its pockets.
#[gpui_kit::test]
fn a_variant_position_is_played_in_its_variant(cx: &mut gpui_kit::TestAppContext) {
    let mut editor = open(cx);
    editor.click_label("Choose a variant");
    // Horde is sixth after standard chess.
    for _ in 0..6 {
        editor.press("down");
    }
    editor.press("enter");
    assert_eq!(editor.read(|page, _| page.variant), Variant::Horde);
    editor.set_board("Starting position");
    let horde = "rnbqkbnr/pppppppp/8/1PP2PP1/PPPPPPPP/PPPPPPPP/PPPPPPPP/PPPPPPPP w kq - 0 1";
    editor.wait_for_fen(horde);
    assert_eq!(editor.status(), None, "Horde's start is legal");
    editor.click("play-stockfish");
    editor.click("play-friend");
    let setup = Setup {
        variant: Variant::Horde,
        fen: horde.into(),
    };
    assert_eq!(
        editor.followed(),
        [
            format!("Computer:{:?}", Link::PlayComputerFrom(setup.clone())),
            format!("Local:{:?}", Link::PlayFriendFrom(setup)),
        ]
    );

    editor.type_fen("rnb1kbnr/ppp1pppp/8/q7/8/2N5/PPPP1PPP/R1BQKBNR[Pp] w KQkq - 2 4");
    // The editor starts the move counters again, as for any position.
    editor.wait_for_fen("rnb1kbnr/ppp1pppp/8/q7/8/2N5/PPPP1PPP/R1BQKBNR[Pp] w KQkq - 0 1");
    assert_eq!(editor.status(), None, "a legal position has no banner");
    assert_eq!(
        editor.read(|page, _| page.game_setup()).variant,
        Variant::Crazyhouse
    );
}

/// A link into the editor sets its position up, facing as asked.
#[gpui_kit::test]
fn a_link_sets_up_its_position(cx: &mut gpui_kit::TestAppContext) {
    let mut editor = open(cx);
    let fen = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
    editor.in_window(|window, cx| {
        super::edit_position(Setup::standard_at(fen), Color::Black, window, cx)
    });
    editor.wait_for_fen(fen);
    assert_eq!(editor.selected(("editor-turn", 1usize)), Some(true));
    assert_eq!(editor.read(|page, _| page.orientation), Color::Black);
    assert_eq!(
        editor.followed(),
        [format!(
            "Editor:{:?}",
            Link::EditPosition {
                setup: Setup::standard_at(fen),
                orientation: Color::Black,
            }
        )]
    );
}

/// Set the board sets up an opening as the Openings page lists it and an endgame Practice
/// drills, side to move and castling with them, and shows no choice after: the same one sets the
/// edited board up again.
#[gpui_kit::test]
fn set_the_board_sets_up_an_opening_and_an_endgame(cx: &mut gpui_kit::TestAppContext) {
    let mut editor = open(cx);
    editor.set_board("Ruy Lopez");
    editor.wait_for_fen("r1bqkbnr/pppp1ppp/2n5/1B2p3/4P3/5N2/PPPP1PPP/RNBQK2R b KQkq - 0 1");
    assert_eq!(editor.selected(("editor-turn", 1usize)), Some(true));
    assert_eq!(editor.status(), None, "a legal position has no banner");

    const LUCENA: &str = "1K1k4/1P6/8/8/8/8/r7/2R5 w - - 0 1";
    editor.set_board("Lucena");
    editor.wait_for_fen(LUCENA);
    // The choice is not left showing once the board is set: it would name the board after edits.
    let shown = editor.drawn(|window, _| {
        window
            .try_find_by_label("Set the board")
            .and_then(|select| select.value().map(str::to_string))
    });
    assert_eq!(shown.as_deref(), Some("Set the board"));
    assert_eq!(editor.selected(("editor-turn", 0usize)), Some(true));
    assert_eq!(editor.checked("castling-K"), Some(false));
    // Edited, the same endgame is set up again from the start.
    editor.click("remove-pieces-White");
    editor.click_square("b7");
    editor.wait_for_fen("1K1k4/8/8/8/8/8/r7/2R5 w - - 0 1");
    editor.set_board("Lucena");
    editor.wait_for_fen(LUCENA);
}

/// ⌘Z takes back the editor's changes one by one, and ⇧⌘Z redoes them; a new change drops
/// what was undone.
#[gpui_kit::test]
fn the_editor_undoes_and_redoes_its_changes(cx: &mut gpui_kit::TestAppContext) {
    let mut editor = open(cx);
    editor.set_board("Empty board");
    editor.wait_for_fen(EMPTY_FEN);
    editor.click(("editor-turn", 1usize));
    editor.wait_for_fen("8/8/8/8/8/8/8/8 b - - 0 1");
    // The keys reach the page outside the FEN box, which takes them for its own text.
    editor.click("move-pieces-White");
    editor.press("secondary-z");
    editor.wait_for_fen(EMPTY_FEN);
    editor.press("secondary-z");
    editor.wait_for_fen(START_FEN);
    // Nothing more to undo: the start stays.
    editor.press("secondary-z");
    editor.wait_for_fen(START_FEN);
    editor.press("shift-secondary-z");
    editor.wait_for_fen(EMPTY_FEN);
    // A new change drops what was undone.
    editor.act(Action::StartPosition);
    editor.wait_for_fen(START_FEN);
    editor.press("shift-secondary-z");
    editor.wait_for_fen(START_FEN);
    editor.press("secondary-z");
    editor.wait_for_fen(EMPTY_FEN);
}

/// A picture's position opens the editor on it; the squares it was read with little certainty
/// are ringed with one line saying so, until a piece is put on each or the board is set up again.
#[gpui_kit::test]
fn the_squares_to_check_are_marked_until_changed(cx: &mut gpui_kit::TestAppContext) {
    let mut editor = open(cx);
    editor.in_window(|window, cx| {
        super::edit_picture(
            "4k3/8/8/8/4P3/8/8/4K3 w - - 0 1",
            Color::White,
            vec![Square::E4, Square::A3],
            window,
            cx,
        )
    });
    editor.wait_for_fen("4k3/8/8/8/4P3/8/8/4K3 w - - 0 1");
    assert_eq!(editor.followed(), ["Editor"]);
    assert!(editor.shows("editor-marked"));
    // A piece put on a marked square has been checked.
    editor.click("spare-White-Queen");
    editor.click_square("a3");
    editor.wait_for_fen("4k3/8/8/8/4P3/Q7/8/4K3 w - - 0 1");
    assert_eq!(editor.read(|page, _| page.marked().to_vec()), [Square::E4]);
    editor.set_board("Starting position");
    editor.wait_for_fen(START_FEN);
    assert!(editor.read(|page, _| page.marked().is_empty()));
    assert!(!editor.shows("editor-marked"));
}

/// A picture read from White's side that was drawn from Black's: one click puts every piece on
/// the opposite square and turns the board, the rings moving with their pieces, and back again.
/// Another position set up is no picture's, so the choice goes.
#[gpui_kit::test]
fn a_picture_read_from_the_wrong_side_is_turned_around(cx: &mut gpui_kit::TestAppContext) {
    let mut editor = open(cx);
    assert!(!editor.shows("editor-turn-around"));
    editor.update(|page, window, cx| {
        page.set_picture_position(
            "1k6/8/8/8/8/8/1P6/R3K2R w KQ - 0 1",
            Color::White,
            vec![Square::B2],
            window,
            cx,
        )
    });
    editor.wait_for_fen("1k6/8/8/8/8/8/1P6/R3K2R w KQ - 0 1");
    assert_eq!(
        editor.label("editor-turn-around").as_deref(),
        Some("Picture was from Black's side")
    );
    editor.click("editor-turn-around");
    editor.wait_for_fen("R2K3R/6P1/8/8/8/8/8/6k1 w - - 0 1");
    assert_eq!(editor.read(|page, _| page.marked().to_vec()), [Square::G7]);
    assert_eq!(
        editor.label("editor-turn-around").as_deref(),
        Some("Picture was from White's side")
    );
    editor.click("editor-turn-around");
    editor.wait_for_fen("1k6/8/8/8/8/8/1P6/R3K2R w KQ - 0 1");
    assert_eq!(editor.read(|page, _| page.marked().to_vec()), [Square::B2]);
    editor.set_board("Starting position");
    editor.wait_for_fen(START_FEN);
    assert!(!editor.shows("editor-turn-around"));
}
