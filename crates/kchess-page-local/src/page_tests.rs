//! The Over the board page over a scripted core, in a shell holding only it (`PageWindow`), drawn
//! and driven as the players would: moves made on the board and typed, looked back at and taken
//! back; a game resigned, drawn, mated and lost on time; a new game chosen in its form, with its
//! variant, start, clock and odds; the game copied and analysed; a saved game resumed, a read or
//! a save that failed said on the page; and the chess clock pressed, paused, set, turned and run
//! out. The app's end-to-end tests (`apps/gpui/src/e2e/local.rs`) drive the same over a real core.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::Pixels;
use gpui_kit::component::WindowExt as _;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use kchess_contracts::calls;
use kchess_contracts::types::{ClockLayout, Library, LocalMode, SessionDocument, SessionKind};
use kchess_domain::games::Clock;
use kchess_domain::games::local::{LocalClock, LocalGame};
use kchess_domain::games::otb_clock::Side;
use kchess_domain::variant::{Setup, Variant};
use kchess_ui_board::analysis::{Analysis, AnalysisBoard, Open, Saving, Shown};
use kchess_ui_board::testing::{PageWindow, Started};
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::PageView as _;
use shakmaty::Color;

use super::{Action, LocalPage};

const MOVE_BOX: &str = "Enter a chess move in SAN or UCI";
const FEN_FIELD: &str = "Start from a FEN (optional)";
/// King and pawn against king, White to move: Kd2 is legal here and not from the usual start.
const ENDGAME: &str = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1";
const SCHOLARS_MATE: [&str; 7] = ["e4", "e5", "Qh5", "Nc6", "Bc4", "Nf6", "Qxf7#"];

/// What the analysis board was asked to open: each game's moves, from the move shown.
#[derive(Clone, Default)]
struct Board(Rc<RefCell<Vec<String>>>);

impl AnalysisBoard for Board {
    fn open(&self, open: Open, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) {
        let opened = match open {
            Open::Played { game, review } => format!(
                "{:?} {} at {:?}{}",
                game.setup.variant,
                game.moves.join(" "),
                game.ply,
                if review { ", reviewed" } else { "" }
            ),
            _ => "something else".to_string(),
        };
        self.0.borrow_mut().push(opened);
    }

    fn shown(&self, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) -> Option<Shown> {
        None
    }

    fn save_study(&self, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) -> Option<Saving> {
        None
    }
}

/// The page as its tests drive it, and the analysis board it opens games on.
struct Local {
    driver: PageWindow<LocalPage>,
    board: Board,
}

impl std::ops::Deref for Local {
    type Target = PageWindow<LocalPage>;

    fn deref(&self) -> &Self::Target {
        &self.driver
    }
}

impl std::ops::DerefMut for Local {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.driver
    }
}

fn size() -> gpui_kit::Size<Pixels> {
    gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(1000.))
}

/// The page shown in a window of `size`, over a scripted core holding no saved game whose saves
/// succeed; `script` says what else the core answers before the page is made.
fn open_sized(
    cx: &mut gpui_kit::TestAppContext,
    size: gpui_kit::Size<Pixels>,
    script: impl FnOnce(&kchess_ui_app::scripted::Script),
) -> Local {
    let (mut app, core) = Started::scripted(cx);
    core.answer::<calls::Session>(None)
        .answer::<calls::SetViewPreference>(())
        .answer::<calls::SaveSession>(())
        .answer::<calls::SaveArchivedGame>(())
        .answer::<calls::RemoveArchivedGame>(())
        .answer::<calls::PlayedGames>(Vec::new());
    script(&core);
    let board = Board::default();
    let analysis = board.clone();
    app.with_window(|_, cx| {
        kchess_ui_app::played::init(&Library::default(), cx);
        cx.set_global(Analysis(Rc::new(analysis)));
    });
    app.cx().run_until_parked();
    let mut driver = PageWindow::open(app, core, size, LocalPage::new);
    driver.show();
    driver.settle();
    Local { driver, board }
}

/// `open_sized` in the usual window, once the saved game (none) is read.
fn open(cx: &mut gpui_kit::TestAppContext) -> Local {
    let mut page = open_sized(cx, size(), |_| {});
    assert!(page.read(LocalPage::resumed), "the saved game was read");
    page
}

impl Local {
    /// The moves in the move list, in order.
    fn moves(&mut self) -> Vec<String> {
        self.drawn(|window, _| {
            (0usize..)
                .map_while(|index| window.try_find(("move", index)))
                .filter_map(|cell| cell.label().map(str::to_string))
                .collect()
        })
    }

    /// Who is to move on the board, as it describes itself.
    fn side_to_move(&mut self) -> &'static str {
        let description = self.drawn(|window, _| {
            window
                .find("chess-board")
                .description()
                .unwrap_or_default()
                .to_string()
        });
        if description.ends_with("Black to move") {
            "Black"
        } else {
            assert!(description.ends_with("White to move"), "{description:?}");
            "White"
        }
    }

    /// The status line's title, and what it says under it.
    fn status(&mut self) -> Option<(String, Option<String>)> {
        self.drawn(|window, _| {
            window.try_find("status-banner").map(|banner| {
                (
                    banner.label().unwrap_or_default().to_string(),
                    banner.description().map(str::to_string),
                )
            })
        })
    }

    /// Each move typed into the move box and played, as the players take turns at it.
    fn type_moves(&mut self, moves: &[&str]) {
        for text in moves {
            self.click_label(MOVE_BOX);
            self.type_text(text);
            self.press("enter");
        }
        let typed: Vec<_> = moves.iter().map(|text| text.to_string()).collect();
        let shown = self.moves();
        assert_eq!(shown[shown.len() - typed.len()..], typed[..]);
    }

    /// A player's clock beside the board, as read out.
    fn game_clock(&mut self, color: Color) -> String {
        let face = usize::from(color == Color::Black);
        self.label(("local-clock", face)).unwrap_or_default()
    }

    /// The chess clock's face of Player `index`, as read out.
    fn clock_face(&mut self, index: usize) -> String {
        self.label(("clock-face", index)).unwrap_or_default()
    }

    /// Let a dialog's entrance or exit end.
    fn after_animations(&mut self) {
        self.wait(Duration::from_secs(1));
    }

    fn dialog_open(&mut self) -> bool {
        self.in_window(|window, cx| window.has_active_dialog(cx))
    }

    /// Clear the field named `label` in the open dialog and type `text` in it.
    fn fill_in(&mut self, label: &str, text: &str) {
        self.click_label(label);
        self.press("secondary-a");
        self.type_text(text);
    }

    /// The new-game form opened from its button.
    fn open_new_game(&mut self) {
        self.click("local-new");
        self.after_animations();
        assert!(self.shows("start-local"), "the new-game form");
    }

    /// Start a game from the open form, and let the form close.
    fn start_from_form(&mut self) {
        self.click("start-local");
        self.after_animations();
    }

    /// Start the game `setup` with `clock` from the page, as the form does.
    fn start(&mut self, setup: Setup, clock: Option<LocalClock>) {
        self.on_page(|page, window, cx| page.replace_game(setup, clock, window, cx));
    }

    /// As if `by` more passed on the page's own clock, which reads the time of day; then a tick
    /// of GPUI's clock, which runs the page's timers.
    fn later_by(&mut self, by: Duration) {
        self.update(|page, _, _| {
            page.started = page.started.checked_sub(by).expect("a start this long ago");
        });
        self.wait(crate::timer::TICK * 2);
    }

    /// The saves the core was asked for of `kind`'s session.
    fn session_saves(&self, kind: SessionKind) -> usize {
        self.script
            .calls::<calls::SaveSession>()
            .iter()
            .filter(|args| args.first().and_then(|arg| arg.as_str()) == Some(kind.as_str()))
            .count()
    }

    fn mode(&mut self) -> LocalMode {
        self.read_with(|page, cx| page.mode(cx))
    }
}

fn even(minutes: f64, increment: f64) -> Option<LocalClock> {
    Some(LocalClock::even(Clock { minutes, increment }))
}

/// The players take turns at one board, by the pointer, by dragging and by typing; the board
/// does not turn, and each move is saved shortly after, the game's place in Game history too.
#[gpui_kit::test]
fn the_players_take_turns_at_one_board(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    assert_eq!(page.side_to_move(), "White");
    assert_eq!(page.label("moves-empty").as_deref(), Some("No moves yet"));
    assert!(page.status().is_none(), "nothing to say before a move");
    let saved_before = page.session_saves(SessionKind::Local);
    page.click_square("e2", true);
    page.click_square("e4", true);
    assert_eq!(page.moves(), ["e4"]);
    assert_eq!(page.side_to_move(), "Black");
    page.drag_square("e7", "e5", true);
    assert_eq!(page.moves(), ["e4", "e5"]);
    page.type_moves(&["Nf3"]);
    assert_eq!(page.side_to_move(), "Black");
    page.wait(kchess_ui_board::game::session::SAVE_DELAY * 2);
    assert!(
        page.session_saves(SessionKind::Local) > saved_before,
        "the game is saved"
    );
    assert!(
        page.script.count::<calls::SaveArchivedGame>() > 0,
        "and keeps its place in Game history"
    );
}

/// Resign asks first, for the side to move; Cancel keeps the game, Resign gives it to the other
/// side.
#[gpui_kit::test]
fn resigning_asks_first_then_the_other_side_wins(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    assert!(
        !page.shows("local-resign"),
        "nothing to resign before a move"
    );
    page.type_moves(&["e4"]);
    page.click("local-resign");
    page.after_animations();
    assert!(page.shows_label("Resign for Black?"));
    page.click("cancel");
    page.after_animations();
    assert!(page.status().is_none());
    assert_eq!(page.side_to_move(), "Black");

    page.click("local-resign");
    page.after_animations();
    page.click("ok");
    page.after_animations();
    let (title, detail) = page.status().expect("the result");
    assert_eq!(title, "White wins");
    assert!(
        detail.is_some_and(|detail| detail.contains("resign")),
        "why"
    );
    assert!(!page.shows("local-resign"));
    assert!(
        page.enabled("local-takeback"),
        "a resignation can be taken back"
    );
    page.click("local-takeback");
    assert!(page.status().is_none(), "the game is on again");
}

/// Copy PGN writes the game, dated today and with its result, to the clipboard; Analyse opens it
/// on the analysis board at the move shown. Neither is offered before a move.
#[gpui_kit::test]
fn the_game_is_copied_and_analysed(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    assert!(!page.enabled("copy-pgn"));
    assert!(!page.enabled("local-analyse"));
    page.type_moves(&["e4", "e5"]);
    page.click("local-draw");
    page.click("copy-pgn");
    let pgn = page
        .app
        .cx()
        .read_from_clipboard()
        .and_then(|item| item.text())
        .expect("a copied PGN");
    let today = crate::dates::today("%Y.%m.%d");
    assert!(pgn.contains(&format!("[Date \"{today}\"]")), "{pgn}");
    assert!(pgn.contains("[Result \"1/2-1/2\"]"), "{pgn}");
    assert!(pgn.contains("1. e4 e5"), "{pgn}");

    page.click(("move", 0usize));
    page.click("local-analyse");
    assert_eq!(
        page.board.0.borrow().clone(),
        ["Standard e2e4 e7e5 at Some(1)"]
    );
}

/// The new-game form refuses a start it cannot play, asks before replacing a game on, and starts
/// the position typed once asked; the next form opens on that position.
#[gpui_kit::test]
fn a_new_game_needs_a_valid_start_and_asks_before_replacing_one(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.type_moves(&["e4"]);
    page.open_new_game();
    page.fill_in(FEN_FIELD, "not-a-fen");
    assert_eq!(page.disabled("start-local"), Some(true));
    page.click("cancel-local");
    page.after_animations();
    assert!(!page.dialog_open());
    assert_eq!(page.moves(), ["e4"]);

    page.open_new_game();
    page.fill_in(FEN_FIELD, ENDGAME);
    assert!(page.enabled("start-local"));
    page.start_from_form();
    assert!(page.shows_label("Start a new game?"));
    page.click("cancel");
    page.after_animations();
    assert_eq!(page.moves(), ["e4"], "the game on is kept");

    page.open_new_game();
    page.fill_in(FEN_FIELD, ENDGAME);
    page.start_from_form();
    page.click("ok");
    page.after_animations();
    assert!(page.moves().is_empty());
    page.type_moves(&["Kd2"]);

    page.open_new_game();
    let typed = page.drawn(|window, _| {
        window
            .try_find_by_label(FEN_FIELD)
            .and_then(|field| field.value().map(str::to_string))
    });
    assert_eq!(
        typed.as_deref(),
        Some(ENDGAME),
        "the form opens on this game's start"
    );
}

/// A saved game that could not be read is said on the page, and the board takes no move over it
/// until the players start a game of their own, which is saved from then on.
#[gpui_kit::test]
fn a_saved_game_that_could_not_be_read_is_kept(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_sized(cx, size(), |script| {
        script.fail::<calls::Session>("the profile is locked");
    });
    assert!(!page.read(LocalPage::resumed));
    let problems = page.read_with(|page, cx| page.saver.problems(cx));
    assert_eq!(
        problems,
        ["Your unfinished game could not be read: the profile is locked"]
    );
    page.click_square("e2", true);
    page.click_square("e4", true);
    assert!(page.moves().is_empty(), "no move over the saved game");
    page.wait(kchess_ui_board::game::session::SAVE_DELAY * 2);
    assert_eq!(
        page.session_saves(SessionKind::Local),
        0,
        "nothing saved over it"
    );

    page.open_new_game();
    page.start_from_form();
    page.type_moves(&["e4"]);
    page.wait(kchess_ui_board::game::session::SAVE_DELAY * 2);
    assert!(
        page.session_saves(SessionKind::Local) > 0,
        "the new game is saved"
    );
}

impl Local {
    /// The clips played from now on, as a test hears them.
    fn hear_sounds(&mut self) {
        self.app
            .cx()
            .update(|cx| cx.set_global(crate::sound::Played::default()));
    }

    /// The clips played since `hear_sounds`.
    fn sounds(&mut self) -> Vec<crate::sound::Sound> {
        self.app
            .cx()
            .update(|cx| cx.global::<crate::sound::Played>().0.clone())
    }
}

/// The Opera Game: 33 moves, more than the move list has room for.
const OPERA: &str = "e2e4 e7e5 g1f3 d7d6 d2d4 c8g4 d4e5 g4f3 d1f3 d6e5 f1c4 g8f6 f3b3 d8e7 b1c3 c7c6 \
                     c1g5 b7b5 c3b5 c6b5 c4b5 b8d7 e1c1 a8d8 d1d7 d8d7 h1d1 e7e6 b5d7 f6d7 b3b8 \
                     d7b8 d1d8";

impl Local {
    /// Whether the move list shows the move at `index` whole, inside its visible bounds.
    fn move_in_view(&mut self, index: usize) -> bool {
        self.drawn(|window, _| {
            let (Some(list), Some(cell)) = (
                window.try_find("local-moves"),
                window.try_find(("move", index)),
            ) else {
                return false;
            };
            let (list, cell) = (list.bounds(), cell.bounds());
            list.top() <= cell.top() && cell.bottom() <= list.bottom()
        })
    }

    /// Play `uci` as the players would, and let the list follow it.
    fn play(&mut self, uci: &str) {
        self.update(|page, _, cx| page.play(uci, cx));
        self.settle();
        // Scrolling into view takes the frame after the one that laid the move out.
        self.drawn(|_, _| ());
    }
}

/// A saved game holding a move the rules refuse goes on from the last legal move. The moves from
/// that one were kept and never played, and every move the players made after was refused too:
/// the board took no move at all. White resigning on its own move then gives Black the game.
#[gpui_kit::test]
fn a_saved_game_goes_on_from_its_last_legal_move(cx: &mut gpui_kit::TestAppContext) {
    let mut game = LocalGame::resume(None, 0.).expect("a new game");
    game.play("e2e4", 0.);
    game.play("e7e5", 0.);
    let mut session = game.session(0.);
    session
        .moves
        .extend(["e2e5".to_string(), "g1f3".to_string()]);
    let saved = SessionDocument::Local(session);
    let mut page = open_sized(cx, size(), move |script| {
        script.on::<calls::Session>(move |call| {
            Ok((call.kind == SessionKind::Local).then(|| saved.clone()))
        });
    });
    assert!(page.read(LocalPage::resumed));
    assert_eq!(page.moves(), ["e4", "e5"]);
    assert_eq!(page.side_to_move(), "White");
    page.type_moves(&["Nf3", "Nc6"]);
    assert_eq!(
        page.read(LocalPage::moves),
        ["e2e4", "e7e5", "g1f3", "b8c6"]
    );
    page.click("local-resign");
    page.after_animations();
    assert!(page.shows_label("Resign for White?"));
    page.click("ok");
    page.after_animations();
    assert_eq!(
        page.status().map(|(title, _)| title).as_deref(),
        Some("Black wins")
    );
}
