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
        self.label(("clock", face)).unwrap_or_default()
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

/// A move typed that is not legal is refused and said under the box, and the text stays there to
/// correct.
#[gpui_kit::test]
fn an_illegal_typed_move_is_refused(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.click_label(MOVE_BOX);
    page.type_text("Ke3");
    page.press("enter");
    assert!(page.moves().is_empty());
    assert_eq!(page.side_to_move(), "White");
    assert_eq!(
        page.label("move-box-message").as_deref(),
        Some("Enter a legal move, such as Nf3 or g1f3")
    );
    page.press("secondary-a");
    page.type_text("e4");
    page.press("enter");
    assert_eq!(page.moves(), ["e4"]);
    assert!(!page.shows("move-box-message"));
}

/// The line over the moves speaks for a check alone while the game is on; a mate ends the game,
/// says who won, and leaves nothing to resign or draw and no move to type.
#[gpui_kit::test]
fn a_check_is_said_and_a_mate_ends_the_game(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.type_moves(&["e4", "f5", "Qh5+"]);
    assert_eq!(
        page.status(),
        Some(("Black to move".into(), Some("Check".into())))
    );
    page.type_moves(&["g6"]);
    assert!(page.status().is_none());

    page.click("local-new");
    page.after_animations();
    page.start_from_form();
    // A game on asks first.
    page.click("ok");
    page.after_animations();
    assert!(page.moves().is_empty());
    page.type_moves(&SCHOLARS_MATE);
    let (title, detail) = page.status().expect("the result");
    assert_eq!(title, "White wins");
    assert!(detail.is_some_and(|detail| detail.contains("heckmate")));
    assert!(!page.shows("local-resign") && !page.shows("local-draw"));
    assert!(page.enabled("local-takeback"), "a mate can be taken back");
    assert!(!page.read(LocalPage::interactive));
    let actions = page.read_with(|page, cx| page.actions(cx));
    assert!(!actions.contains(&Action::Resign));
}

/// Take back undoes the last move, from its button and from the page's Undo, until there is none.
#[gpui_kit::test]
fn take_back_undoes_the_last_move(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    assert!(!page.enabled("local-takeback"));
    page.type_moves(&["e4", "e5", "Nf3"]);
    page.click("local-takeback");
    assert_eq!(page.moves(), ["e4", "e5"]);
    assert_eq!(page.side_to_move(), "White");
    let entity = page.page.clone();
    page.in_window(move |window, cx| {
        <LocalPage as kchess_ui_nav::page::PageView>::act(&entity, Action::TakeBack, window, cx)
    });
    assert_eq!(page.moves(), ["e4"]);
    page.click("local-takeback");
    assert!(page.moves().is_empty());
    assert!(!page.enabled("local-takeback"));
}

/// An earlier position is shown from the move list and the step buttons, and played on from no
/// more; the line over the moves takes the players back to the game.
#[gpui_kit::test]
fn an_earlier_position_can_be_looked_at_but_not_played_on(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.type_moves(&["e4", "e5", "Nf3"]);
    page.click("chevron-left");
    assert_eq!(
        page.status().map(|(title, _)| title).as_deref(),
        Some("Earlier position")
    );
    assert_eq!(page.selected(("move", 1usize)), Some(true));
    assert!(
        !page.read(LocalPage::interactive),
        "no move while looking back"
    );
    page.click("skip-back");
    assert!(!page.enabled("skip-back"));
    page.click("back-to-game");
    assert!(page.status().is_none());
    assert_eq!(page.side_to_move(), "Black");
    page.click(("move", 0usize));
    assert_eq!(page.read(LocalPage::shown_ply), 1);
    page.click("skip-forward");
    assert!(page.read(LocalPage::at_live));
    assert!(!page.enabled("chevron-right"));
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

/// Draw ends the game at once, and the game ended is saved finished.
#[gpui_kit::test]
fn a_draw_by_agreement_ends_the_game(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.type_moves(&["d4", "d5"]);
    page.click("local-draw");
    let (title, _) = page.status().expect("the result");
    assert_eq!(title, "Draw");
    assert!(!page.shows("local-draw"));
    page.click_square("e2", true);
    page.click_square("e4", true);
    assert_eq!(page.moves(), ["d4", "d5"], "no move after the game ended");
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

/// The form's clock and Black's odds start a timed game: each side's clock beside its name, the
/// time control over the moves, and the empty list saying the first move starts the clock.
#[gpui_kit::test]
fn a_new_game_starts_on_the_clock_and_odds_chosen(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    assert!(!page.shows(("clock", 0usize)), "no clock without one");
    page.open_new_game();
    page.click_label("Clock");
    page.press("down");
    page.press("enter");
    page.fill_in("Black's minutes (odds)", "5");
    page.start_from_form();
    assert!(!page.dialog_open());
    assert_eq!(page.game_clock(Color::White), "White clock, 3 minutes");
    assert_eq!(page.game_clock(Color::Black), "Black clock, 5 minutes");
    assert_eq!(
        page.label("moves-empty").as_deref(),
        Some("The first move starts the clock")
    );
    assert_eq!(
        page.disabled("local-pause"),
        Some(true),
        "nothing to pause before a move"
    );
}

/// Chess960 is chosen by its number: a number out of range cannot start, one in range starts its
/// position, and the next form opens on it.
#[gpui_kit::test]
fn a_chess960_game_starts_from_its_number(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.open_new_game();
    page.click_label("Choose a variant");
    page.press("down");
    page.press("enter");
    assert!(page.shows_label("Position number (0–959)"));
    assert!(!page.shows_label(FEN_FIELD));
    page.fill_in("Position number (0–959)", "1000");
    assert_eq!(page.disabled("start-local"), Some(true));
    page.fill_in("Position number (0–959)", "0");
    page.start_from_form();
    let setup = page.read(|page| page.setup().clone());
    assert_eq!(setup.variant, Variant::Chess960);
    assert_eq!(setup.fen, crate::game::chess960(0));
    page.open_new_game();
    let number = page.drawn(|window, _| {
        window
            .find_by_label("Position number (0–959)")
            .value()
            .map(str::to_string)
    });
    assert_eq!(number.as_deref(), Some("0"));
    page.click("random-960");
    page.click("cancel-local");
    page.after_animations();
    assert_eq!(
        page.read(|page| page.setup().fen.clone()),
        crate::game::chess960(0)
    );
}

/// A timed game's clocks pause and resume after the first move, the line saying so while
/// paused; a game over stops them.
#[gpui_kit::test]
fn a_timed_game_pauses_and_resumes(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.start(Setup::standard(), even(5., 3.));
    assert!(page.read(|page| page.game.timed()));
    page.type_moves(&["e4"]);
    assert_eq!(page.label("local-pause").as_deref(), Some("Pause"));
    page.click("local-pause");
    assert!(page.read(|page| page.game.paused()));
    assert_eq!(page.label("local-pause").as_deref(), Some("Resume"));
    assert_eq!(
        page.status(),
        Some(("Black to move".into(), Some("Clock paused".into())))
    );
    let actions = page.read_with(|page, cx| page.actions(cx));
    assert!(actions.contains(&Action::Resume));
    page.click("local-pause");
    assert!(!page.read(|page| page.game.paused()));
    assert!(page.status().is_none());
    page.click("local-draw");
    assert!(page.read(|page| page.ticker.is_none()), "the clocks stop");
    assert!(!page.shows("local-pause"));
}

/// A clock that runs out ends the game for the side to move, and cannot be taken back: a takeback
/// cannot refill the clock.
#[gpui_kit::test]
fn a_flag_falls_and_the_game_is_lost_on_time(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.start(Setup::standard(), even(1., 0.));
    page.type_moves(&["e4"]);
    page.later_by(Duration::from_secs(61));
    let (title, detail) = page.status().expect("the result");
    assert_eq!(title, "White wins");
    assert!(detail.is_some_and(|detail| detail.to_lowercase().contains("time")));
    assert_eq!(page.game_clock(Color::Black), "Black clock, 0 seconds");
    assert!(!page.enabled("local-takeback"));
    assert!(page.read(|page| page.ticker.is_none()));
}

/// A game in progress resumes as it was saved; one that cannot be read leaves a fresh board.
#[gpui_kit::test]
fn a_saved_game_resumes(cx: &mut gpui_kit::TestAppContext) {
    let mut game = LocalGame::resume(None, 0.).expect("a new game");
    for uci in ["e2e4", "c7c5", "g1f3"] {
        game.play(uci, 0.);
    }
    let saved = SessionDocument::Local(game.session(0.));
    let mut page = open_sized(cx, size(), move |script| {
        script.on::<calls::Session>(move |call| {
            Ok((call.kind == SessionKind::Local).then(|| saved.clone()))
        });
    });
    assert_eq!(page.moves(), ["e4", "c5", "Nf3"]);
    assert_eq!(page.side_to_move(), "Black");
    page.type_moves(&["d6"]);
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

/// A save the core refuses is said under the board until one succeeds.
#[gpui_kit::test]
fn a_save_that_failed_is_said_on_the_page(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.script.fail::<calls::SaveSession>("the disk is full");
    page.type_moves(&["e4"]);
    page.wait(kchess_ui_board::game::session::SAVE_DELAY * 2);
    let problems = page.read_with(|page, cx| page.saver.problems(cx));
    assert_eq!(problems, ["Automatic saving: the disk is full"]);
    page.script.answer::<calls::SaveSession>(());
    page.type_moves(&["e5"]);
    page.wait(kchess_ui_board::game::session::SAVE_DELAY * 2);
    let problems = page.read_with(|page, cx| page.saver.problems(cx));
    assert!(problems.is_empty(), "{problems:?}");
}

/// Flip turns the board and stops its turning; Flip after each move turns it to the side to move.
#[gpui_kit::test]
fn the_board_turns_by_hand_or_after_each_move(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.type_moves(&["e4"]);
    let entity = page.page.clone();
    page.in_window(move |window, cx| {
        <LocalPage as kchess_ui_nav::page::PageView>::act(&entity, Action::Flip, window, cx)
    });
    assert_eq!(
        page.read_with(|page, cx| page.orientation(cx)),
        Color::Black
    );
    assert_eq!(page.side_to_move(), "Black");
    page.click("auto-flip");
    assert!(page.read_with(|page, cx| page.auto_flip(cx)));
    // Black to move: the board faces Black.
    page.click_square("e7", false);
    page.click_square("e5", false);
    assert_eq!(page.moves(), ["e4", "e5"]);
    assert_eq!(
        page.read_with(|page, cx| page.orientation(cx)),
        Color::White
    );
    page.click("auto-flip");
    assert!(!page.read_with(|page, cx| page.auto_flip(cx)));
    assert_eq!(
        page.read_with(|page, cx| page.orientation(cx)),
        Color::White,
        "as it faced"
    );
}

/// A link to play a position from starts it on the shared board, untimed; a position that cannot
/// be played only opens the page.
#[gpui_kit::test]
fn a_position_from_another_page_starts_a_game(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.update(|_, _, cx| {
        crate::prefs::set(
            cx,
            crate::prefs::ViewPreference::LocalMode(Some(LocalMode::Clock)),
        )
    });
    let unplayable = Setup::standard_at("8/8/8/8/8/8/8/8 w - - 0 1");
    page.on_page(|page, window, cx| page.follow(Link::PlayFriendFrom(unplayable), window, cx));
    assert_eq!(page.read(|page| page.setup().clone()), Setup::standard());
    assert_eq!(page.mode(), LocalMode::Clock, "only opened");
    let endgame = Setup::standard_at(ENDGAME);
    page.on_page(|page, window, cx| page.follow(Link::PlayFriendFrom(endgame.clone()), window, cx));
    assert_eq!(page.mode(), LocalMode::Board);
    assert_eq!(page.read(|page| page.setup().fen.clone()), ENDGAME);
    page.type_moves(&["Kd2"]);
}

/// In a narrow window the panel goes under the board, with every action still there.
#[gpui_kit::test]
fn a_narrow_window_stacks_the_panel_under_the_board(cx: &mut gpui_kit::TestAppContext) {
    let narrow = gpui_kit::size(gpui_kit::px(600.), gpui_kit::px(1000.));
    let mut page = open_sized(cx, narrow, |_| {});
    assert!(page.read(|page| page.layout.is_stacked()));
    page.type_moves(&["e4"]);
    for id in [
        "local-takeback",
        "local-draw",
        "local-resign",
        "local-new",
        "copy-pgn",
    ] {
        assert!(page.shows(id), "{id}");
    }
}

/// The chess clock: the tabs switch to it; a player's press starts the other's time, Pause and P
/// stop it, Reset sets both back. Its actions leave the panel's Quick Pick list.
#[gpui_kit::test]
fn the_chess_clock_runs_by_its_presses(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.click(("local-mode", 1usize));
    assert_eq!(page.mode(), LocalMode::Clock);
    assert!(page.read_with(|page, cx| page.actions(cx)).is_empty());
    assert!(
        !page.read_with(|page, cx| page.zen_key(cx)),
        "the keys are the clock's"
    );
    assert_eq!(page.label("clock-start").as_deref(), Some("Start"));
    assert!(page.clock_face(1).contains("5:00"));

    page.click(("clock-face", 1usize));
    assert_eq!(page.label("clock-start").as_deref(), Some("Pause"));
    assert_eq!(page.read(|page| page.clock.running), Some(Side::Bottom));
    page.press("space");
    assert_eq!(
        page.read(|page| page.clock.running),
        Some(Side::Top),
        "Space presses for the side whose time runs"
    );
    page.press("p");
    assert_eq!(page.read(|page| page.clock.running), None, "P pauses");
    assert_eq!(page.label("clock-start").as_deref(), Some("Start"));
    page.click("clock-start");
    assert!(page.read(|page| page.clock.running.is_some()));
    page.click("clock-start");
    assert!(page.read(|page| page.clock.running.is_none()));
    page.click("clock-reset");
    assert!(!page.read(|page| page.clock.has_play()));
    for index in [1, 2] {
        assert!(page.clock_face(index).contains("5:00"), "Player {index}");
    }
    page.click(("local-mode", 0usize));
    assert_eq!(page.mode(), LocalMode::Board);
    assert!(page.shows("chess-board"));
}

/// The clock's times are typed into its fields, its faces laid out one over the other and each
/// turned a quarter at a time for the player across the table.
#[gpui_kit::test]
fn the_chess_clock_is_set_laid_out_and_turned(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.click(("local-mode", 1usize));
    page.fill_in("Player 1 minutes", "3");
    page.fill_in("Player 2 minutes", "7");
    page.fill_in("Increment in seconds", "2");
    assert!(
        page.clock_face(1).contains("3:00"),
        "{}",
        page.clock_face(1)
    );
    assert!(
        page.clock_face(2).contains("7:00"),
        "{}",
        page.clock_face(2)
    );
    page.fill_in("Player 1 minutes", "0");
    assert!(
        page.clock_face(1).contains("3:00"),
        "under a minute keeps the time"
    );

    page.click_label("Clock layout");
    page.press("down");
    page.press("enter");
    assert_eq!(
        page.read_with(|_, cx| crate::prefs::get(cx).clock_layout),
        Some(ClockLayout::Vertical)
    );
    let faces = page.drawn(|window, _| {
        (
            window.find(("clock-face", 1usize)).bounds(),
            window.find(("clock-face", 2usize)).bounds(),
        )
    });
    assert!(
        faces.0.bottom() <= faces.1.top(),
        "one over the other: {faces:?}"
    );

    page.click(("clock-rotate", 1usize));
    assert_eq!(
        page.label(("clock-rotate", 1usize)).as_deref(),
        Some("Rotate Player 1 clock, currently 90 degrees")
    );
    assert_eq!(
        page.label(("clock-rotate", 2usize)).as_deref(),
        Some("Rotate Player 2 clock, currently 0 degrees")
    );
    page.drawn(|_, _| ());
    assert_eq!(
        page.read(LocalPage::turned_faces).len(),
        1,
        "a turned face is a picture"
    );
    for _ in 0..3 {
        page.click(("clock-rotate", 1usize));
    }
    page.drawn(|_, _| ());
    assert!(
        page.read(LocalPage::turned_faces).is_empty(),
        "upright again"
    );
}

/// A face whose time runs out says so and is saved to Game history as it ended; starting again
/// begins a new session.
#[gpui_kit::test]
fn the_chess_clock_runs_out(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.click(("local-mode", 1usize));
    page.click(("clock-face", 1usize));
    let saved = page.script.count::<calls::SaveArchivedGame>();
    page.later_by(Duration::from_secs(5 * 60 + 1));
    assert_eq!(page.read(|page| page.clock.flagged), Some(Side::Bottom));
    assert!(
        page.read(|page| page.clock_ticker.is_none()),
        "the clock stops"
    );
    assert!(
        page.clock_face(2).contains("0:00"),
        "{}",
        page.clock_face(2)
    );
    assert!(
        page.script.count::<calls::SaveArchivedGame>() > saved,
        "the session ended is kept"
    );
    page.click("clock-start");
    assert!(
        page.read(|page| page.clock.running.is_some()),
        "a new session"
    );
    assert_eq!(page.read(|page| page.clock.flagged), None);
}

/// Space after a pause resumes the clock as Start does, for the player whose time was stopped.
/// It pressed for Player 1 instead: after Player 1's time was paused, Space gave the turn to
/// Player 2 without counting Player 1's move, and after Player 2's it resumed Player 2.
#[gpui_kit::test]
fn space_after_a_pause_resumes_the_player_whose_time_was_stopped(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut page = open(cx);
    page.click(("local-mode", 1usize));
    page.press("space");
    assert_eq!(
        page.read(|page| page.clock.running),
        Some(Side::Bottom),
        "Space starts the clock as Start does"
    );
    page.press("space");
    assert_eq!(page.read(|page| page.clock.running), Some(Side::Top));
    page.press("p");
    assert_eq!(page.read(|page| page.clock.running), None);
    page.press("space");
    assert_eq!(
        page.read(|page| page.clock.running),
        Some(Side::Top),
        "Player 1's time runs on"
    );
    assert_eq!(
        page.read(|page| page.clock.moves.top),
        0,
        "Player 1 has not moved"
    );
    page.press("space");
    assert_eq!(page.read(|page| page.clock.running), Some(Side::Bottom));
    page.press("p");
    page.press("space");
    assert_eq!(
        page.read(|page| page.clock.running),
        Some(Side::Bottom),
        "Player 2's too"
    );

    // Once a flag fell, Space starts nothing: Start begins the next session.
    page.later_by(Duration::from_secs(6 * 60));
    assert_eq!(page.read(|page| page.clock.flagged), Some(Side::Bottom));
    page.press("space");
    assert_eq!(page.read(|page| page.clock.running), None);
    assert_eq!(page.read(|page| page.clock.flagged), Some(Side::Bottom));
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

/// Each move sounds as it is played, a capture as a capture; both players are at this board, so a
/// game decided sounds as a win, and a draw as a draw.
#[gpui_kit::test]
fn moves_and_endings_sound(cx: &mut gpui_kit::TestAppContext) {
    use crate::sound::Sound;
    let mut page = open(cx);
    page.hear_sounds();
    page.type_moves(&["e4", "d5", "exd5"]);
    assert_eq!(page.sounds(), [Sound::Move, Sound::Move, Sound::Capture]);
    page.click("local-draw");
    assert_eq!(page.sounds().last(), Some(&Sound::Draw));

    page.open_new_game();
    page.start_from_form();
    page.hear_sounds();
    page.type_moves(&SCHOLARS_MATE);
    assert_eq!(page.sounds().last(), Some(&Sound::Victory));
    assert_eq!(
        page.sounds()
            .iter()
            .filter(|sound| **sound == Sound::Victory)
            .count(),
        1,
        "the mate sounds as a win, once"
    );
}

/// A capture in Atomic explodes; a quiet move there sounds as usual.
#[gpui_kit::test]
fn an_atomic_capture_explodes(cx: &mut gpui_kit::TestAppContext) {
    use crate::sound::Sound;
    let mut page = open(cx);
    page.start(Setup::of(Variant::Atomic), None);
    page.hear_sounds();
    page.type_moves(&["e4", "d5", "exd5"]);
    assert_eq!(page.sounds(), [Sound::Move, Sound::Move, Sound::Explosion]);
}

/// The side to move hears its clock run low, once, before its flag falls; the flag falling
/// sounds too, and ends the game as a win for the other side.
#[gpui_kit::test]
fn a_low_clock_warns_before_its_flag_falls(cx: &mut gpui_kit::TestAppContext) {
    use crate::sound::Sound;
    let mut page = open(cx);
    page.start(Setup::standard(), even(1., 0.));
    page.type_moves(&["e4"]);
    page.hear_sounds();
    page.later_by(Duration::from_secs(55));
    assert_eq!(page.sounds(), [Sound::LowTime]);
    page.later_by(Duration::from_secs(1));
    assert_eq!(page.sounds(), [Sound::LowTime], "warned once");
    page.later_by(Duration::from_secs(5));
    assert_eq!(
        page.sounds(),
        [Sound::LowTime, Sound::LowTime, Sound::Victory]
    );
}

/// The chess clock's session ends with the app: quitting stops it and keeps it in Game history as
/// it ended, the board's game saved beside it.
#[gpui_kit::test]
fn quitting_keeps_the_chess_clock_session(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.click(("local-mode", 1usize));
    page.click(("clock-face", 1usize));
    page.press("space");
    assert_eq!(page.read(|page| page.clock.moves.bottom), 1);
    let kept = page.script.count::<calls::SaveArchivedGame>();
    let quit = Rc::new(std::cell::Cell::new(false));
    let then = quit.clone();
    page.in_window(move |_, cx| {
        kchess_ui_app::quit::prepare_quit(cx, "Quit anyway", move |_| then.set(true), |_| {})
    });
    assert!(quit.get(), "every save went through");
    assert_eq!(
        page.read(|page| page.clock.running),
        None,
        "the clock stops"
    );
    assert_eq!(
        page.script.count::<calls::SaveArchivedGame>(),
        kept + 1,
        "the session is kept"
    );
}

/// In Crazyhouse a captured piece goes to its captor's pocket and drops back onto the board.
#[gpui_kit::test]
fn a_crazyhouse_capture_drops_back(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.start(Setup::of(Variant::Crazyhouse), None);
    page.type_moves(&["e4", "d5", "exd5", "Qxd5"]);
    page.click("pocket-White-Pawn");
    page.click_square("e3", true);
    assert_eq!(page.moves(), ["e4", "d5", "exd5", "Qxd5", "P@e3"]);
    assert_eq!(page.side_to_move(), "Black");
    // Black's pawn is still in hand; White's was spent.
    assert!(
        page.label("pocket-Black-Pawn")
            .is_some_and(|label| label.ends_with(": 1"))
    );
    assert!(
        page.label("pocket-White-Pawn")
            .is_some_and(|label| label.ends_with(": 0"))
    );
}

/// A new game starts from a FEN in any variant, read by that variant's rules: a Crazyhouse
/// position's pocket pawn drops at once, and the next form opens on that variant and position.
#[gpui_kit::test]
fn a_new_game_starts_a_variant_from_a_position(cx: &mut gpui_kit::TestAppContext) {
    const POCKETS: &str = "rnb1kbnr/ppp1pppp/8/3q4/8/8/PPPP1PPP/RNBQKBNR[Pp] w KQkq - 0 3";
    let mut page = open(cx);
    page.open_new_game();
    page.click_label("Choose a variant");
    // Crazyhouse is the last of the nine.
    for _ in 0..8 {
        page.press("down");
    }
    page.press("enter");
    page.fill_in(FEN_FIELD, POCKETS);
    page.start_from_form();
    assert_eq!(page.read(|page| page.setup().variant), Variant::Crazyhouse);
    page.click("pocket-White-Pawn");
    page.click_square("e3", true);
    assert_eq!(page.moves(), ["P@e3"]);
    assert_eq!(page.side_to_move(), "Black");
    page.open_new_game();
    let typed = page.drawn(|window, _| {
        window
            .try_find_by_label(FEN_FIELD)
            .and_then(|field| field.value().map(str::to_string))
    });
    assert_eq!(typed.as_deref(), Some(POCKETS));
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

/// Each move as it is played comes into view: White's too, which starts a new row. The list
/// followed Black's moves only, leaving White's on the row below the list's edge.
#[gpui_kit::test]
fn each_move_comes_into_view_as_it_is_played(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_sized(
        cx,
        gpui_kit::size(gpui_kit::px(1320.), gpui_kit::px(720.)),
        |_| {},
    );
    for (index, uci) in OPERA.split_whitespace().enumerate() {
        page.play(uci);
        assert!(page.move_in_view(index), "move {index} in view");
    }
    assert!(!page.move_in_view(0), "the list is shorter than the game");
}

/// The move list stayed scrolled at move 1 as a long game went on, the board at the last move
/// and the list showing the first ones until scrolled by hand (2026.11.10): it keeps the move on
/// the board in view, the newest as it is played.
#[gpui_kit::test]
fn a_long_games_move_list_keeps_the_newest_move_in_view(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_sized(
        cx,
        gpui_kit::size(gpui_kit::px(1320.), gpui_kit::px(720.)),
        |_| {},
    );
    let moves: Vec<&str> = OPERA.split_whitespace().collect();
    page.update(|page, _, cx| {
        for uci in &moves {
            page.play(uci, cx);
        }
    });
    page.settle();
    page.drawn(|_, _| ());
    assert!(page.move_in_view(moves.len() - 1), "the last move in view");
    assert!(!page.move_in_view(0), "the first has scrolled out");
    page.click("skip-back");
    page.drawn(|_, _| ());
    assert!(page.move_in_view(0), "back at the start, the list follows");
}

/// The board's Undo (⌘Z outside the move box) takes back as the button does, and the mouse wheel
/// over the board steps through the moves.
#[gpui_kit::test]
fn undo_and_the_wheel_step_back(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.type_moves(&["e4", "e5"]);
    // An empty square takes the keys from the move box.
    page.click_square("a3", true);
    // The app binds ⌘Z to Undo; this window has only the page.
    page.drawn(|window, cx| window.dispatch_action(Box::new(gpui_kit::component::input::Undo), cx));
    assert_eq!(page.moves(), ["e4"]);
    page.type_moves(&["e5", "Nf3"]);
    let wheel = |page: &mut Local, by: f32| {
        page.drawn(|window, cx| {
            let by = gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(by));
            window.scroll("chess-board", gpui_kit::ScrollDelta::Pixels(by), cx);
        });
        page.settle();
    };
    wheel(&mut page, 60.);
    assert_eq!(page.read(LocalPage::shown_ply), 2);
    wheel(&mut page, 60.);
    wheel(&mut page, 60.);
    wheel(&mut page, 60.);
    assert_eq!(page.read(LocalPage::shown_ply), 0);
    assert!(!page.enabled("skip-back"));
    wheel(&mut page, -60.);
    assert_eq!(page.read(LocalPage::shown_ply), 1);
}

/// A timed game resumes with the time each side had left when it was saved, the side to move's
/// clock running on from there; a game that had ended resumes ended.
#[gpui_kit::test]
fn a_saved_timed_game_resumes_with_its_times(cx: &mut gpui_kit::TestAppContext) {
    let mut game = LocalGame::resume(None, 0.).expect("a new game");
    game.start(Setup::standard(), even(1., 0.), 0.)
        .expect("a timed game");
    game.play("e2e4", 0.);
    // Saved ten seconds into Black's turn.
    let saved = SessionDocument::Local(game.session(10_000.));
    let mut page = open_sized(cx, size(), move |script| {
        script.on::<calls::Session>(move |call| {
            Ok((call.kind == SessionKind::Local).then(|| saved.clone()))
        });
    });
    assert_eq!(page.moves(), ["e4"]);
    assert_eq!(page.game_clock(Color::White), "White clock, 1 minute");
    let black = page.game_clock(Color::Black);
    assert!(
        black.starts_with("Black clock, 5") && black.ends_with("seconds"),
        "{black}"
    );
    assert!(
        page.read(|page| page.ticker.is_some()),
        "Black's clock runs"
    );

    game.resign(Color::Black);
    let ended = SessionDocument::Local(game.session(10_000.));
    page.script.on::<calls::Session>(move |call| {
        Ok((call.kind == SessionKind::Local).then(|| ended.clone()))
    });
    page.reopen(Some(size()), LocalPage::new);
    page.show();
    page.settle();
    assert_eq!(
        page.status().map(|(title, _)| title).as_deref(),
        Some("White wins")
    );
    assert!(page.read(|page| page.ticker.is_none()));
    assert!(!page.read(LocalPage::interactive));
}

/// Zen mode keeps the board and the game's own actions, and leaves out Copy PGN, Export and
/// Analyse.
#[gpui_kit::test]
fn zen_mode_leaves_out_the_panels_extra_actions(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.type_moves(&["e4"]);
    assert!(page.shows("copy-pgn"));
    page.in_window(|_, cx| {
        crate::settings::change(cx, |settings| settings.frontend.zen_mode = true)
    });
    assert!(!page.shows("copy-pgn"));
    assert!(!page.shows("local-analyse"));
    assert!(page.shows("local-new"));
    assert!(page.shows("local-resign"));
}

/// The clock shown running is the one that runs, the live game's side to move's, whichever move is
/// looked back at: looking back at a position with White to move lit White's clock while Black's
/// ran down.
#[gpui_kit::test]
fn looking_back_leaves_the_running_clock_lit(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx);
    page.start(Setup::standard(), even(5., 0.));
    page.type_moves(&["e4", "e5", "Nf3"]);
    page.drawn(|_, _| ());
    assert_eq!(page.read(|page| page.faces_active), [false, true]);
    page.click("chevron-left");
    assert_eq!(page.side_to_move(), "White", "the position looked at");
    assert_eq!(
        page.read(|page| page.faces_active),
        [false, true],
        "Black's clock runs"
    );
    page.click("local-pause");
    assert_eq!(page.read(|page| page.faces_active), [false, false]);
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
