//! Play with computer over a scripted core, in a shell holding only it: a new game at a level and
//! side, your moves and the engine's replies, taking back, resigning and starting again, the game
//! saved and resumed, a position sent by link, spoken commands, and what the page does when the
//! engine is missing, fails, or a live Lichess game holds it back. The app's end-to-end tests
//! (`apps/gpui/src/e2e/computer.rs`) drive what needs the whole app: its keys, Quick Pick, a
//! restart, the game databases and Lichess.

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    AppContext as _, ElementId, Entity, InputEvent as _, Modifiers, MouseButton, MouseDownEvent,
    MouseUpEvent, WindowHandle,
};
use kchess_contracts::calls;
use kchess_contracts::types::{EngineManaged, EngineStatus, SessionDocument, SessionKind};
use kchess_domain::games::Host;
use kchess_domain::games::computer::ComputerGame;
use kchess_domain::variant::{Setup, Variant};
use kchess_ui_app::scripted::Script;
use kchess_ui_board::board::BoardEvent;
use kchess_ui_board::live_game::Pause;
use kchess_ui_board::testing::Started;
use kchess_ui_nav::link::Link;
use kchess_ui_nav::testing::OnlyPage;
use shakmaty::Color;

use super::{Action, ComputerPage, Engine};

/// The game both sides play, in order: the scripted engine answers each position with its
/// move here, whichever side it has.
const PLAN: [&str; 6] = ["e2e4", "e7e5", "d2d4", "b8c6", "g1f3", "g8f6"];

/// A Chess960 start whose king and rooks castle from unusual squares.
const CHESS960: &str = "1rk4r/pppppppp/8/8/8/8/PPPPPPPP/1RK4R w HBhb - 0 1";

fn engine_status(ready: bool) -> EngineStatus {
    EngineStatus {
        ready,
        path: String::new(),
        bundled: true,
        managed: EngineManaged {
            installed: false,
            path: String::new(),
            version: None,
            bytes: 0,
        },
        can_download: false,
        identity: ready.then(|| "stockfish".into()),
    }
}

/// An unfinished game against Stockfish, as the profile keeps it: you have White, and the
/// first `plies` moves of `PLAN` are played.
fn saved_game(plies: usize) -> SessionDocument {
    let host = Host {
        now: 0.,
        allowed: true,
        ready: true,
    };
    let mut game = ComputerGame::resume(None, &host).expect("a new game");
    for (ply, uci) in PLAN.iter().take(plies).enumerate() {
        if ply % 2 == 0 {
            let (played, _) = game.play(uci, &host);
            assert!(played, "{uci} is yours to play");
        } else {
            let request = game
                .search_start(&host)
                .expect("a search")
                .expect("the computer's turn");
            game.search_reply(&request, uci, &host);
        }
    }
    SessionDocument::Computer(game.session(0.))
}

/// The core as the page needs it: no Lichess game, the engine ready and answering as `PLAN`
/// says, saves kept, and `saved` the unfinished game the profile holds.
fn script_core(script: &Script, saved: Option<SessionDocument>) {
    script
        .on::<calls::Session>(move |call| {
            Ok(saved.clone().filter(|_| call.kind == SessionKind::Computer))
        })
        .answer::<calls::EngineStatus>(engine_status(true))
        .on::<calls::BestMove>(|call| {
            PLAN.get(call.moves.0.len())
                .map(|uci| uci.to_string())
                .ok_or_else(|| kchess_contracts::CoreError::new("no move planned"))
        })
        .answer::<calls::StopEngine>(())
        .answer::<calls::SaveSession>(())
        .answer::<calls::SaveArchivedGame>(())
        .answer::<calls::PlayedGames>(Vec::new())
        .answer::<calls::RecordNotification>(Vec::new());
}

struct Computer {
    app: Started,
    script: Script,
    window: WindowHandle<gpui_kit::base::Root>,
    page: Entity<ComputerPage>,
    shell: Rc<OnlyPage>,
}

/// `open_with`, the profile holding no unfinished game.
fn open(cx: &mut gpui_kit::TestAppContext) -> Computer {
    open_with(cx, None, |_| {})
}

/// The page in a window of its own, in a shell holding only it, over a scripted core that
/// answers as `script_core` does and then as `change` says, with `saved` the profile's
/// unfinished game. Drawn, once the saved game is read.
fn open_with(
    cx: &mut gpui_kit::TestAppContext,
    saved: Option<SessionDocument>,
    change: impl FnOnce(&Script),
) -> Computer {
    let (mut app, script) = Started::scripted(cx);
    script_core(&script, saved);
    change(&script);
    let (window, page) = app.with_window(|_, cx| {
        // What the app starts beside the board that this page reads.
        kchess_ui_app::played::init(&kchess_contracts::types::Library::default(), cx);
        let bounds = gpui_kit::Bounds::centered(
            None,
            gpui_kit::size(gpui_kit::px(1200.), gpui_kit::px(1400.)),
            cx,
        );
        let options = gpui_kit::WindowOptions {
            window_bounds: Some(gpui_kit::WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        let (window, page) = gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| ComputerPage::new(window, cx))
        })
        .expect("a window");
        let window = window
            .downcast::<gpui_kit::base::Root>()
            .expect("the window's root");
        (window, page)
    });
    let shell = Rc::new(OnlyPage::of(page.clone()));
    app.with_window(|_, cx| cx.set_global(kchess_ui_nav::shell::Navigator(shell.clone())));
    app.cx().run_until_parked();
    let mut computer = Computer {
        app,
        script,
        window,
        page,
        shell,
    };
    computer.drawn(|_, _| ());
    computer
}

impl Computer {
    fn drawn<R>(&mut self, read: impl FnOnce(&mut gpui_kit::Window, &mut gpui_kit::App) -> R) -> R {
        self.app.cx().run_until_parked();
        self.app
            .cx()
            .update_window(self.window.into(), |_, window, cx| {
                window.simulate_next_frame(cx);
                window.render_frame(cx);
                read(window, cx)
            })
            .expect("the window")
    }

    fn shows(&mut self, id: impl Into<ElementId>) -> bool {
        let id = id.into();
        self.drawn(|window, _| window.try_find(id).is_some())
    }

    fn enabled(&mut self, id: impl Into<ElementId>) -> bool {
        let id = id.into();
        self.drawn(|window, _| window.find(id).disabled() != Some(true))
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

    /// Press where the element named `label` is drawn, as a pointer would.
    fn click_label(&mut self, label: &str) {
        let at = self.drawn(|window, _| {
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

    /// Where square `square` ("e2") is drawn on the board, `white_at_bottom` or turned.
    fn square(&mut self, square: &str, white_at_bottom: bool) -> gpui_kit::Point<gpui_kit::Pixels> {
        let board = self.drawn(|window, _| window.find("chess-board").bounds());
        let side = board.size.width / 8.;
        let file = f32::from(square.as_bytes()[0] - b'a');
        let rank = f32::from(square.as_bytes()[1] - b'1');
        let (column, row) = if white_at_bottom {
            (file, 7. - rank)
        } else {
            (7. - file, rank)
        };
        board.origin + gpui_kit::point(side * (column + 0.5), side * (row + 0.5))
    }

    /// Click a square of the board, as a pointer would.
    fn click_square(&mut self, square: &str, white_at_bottom: bool) {
        let at = self.square(square, white_at_bottom);
        let origin = self.drawn(|window, _| window.find("chess-board").bounds().origin);
        self.drawn(|window, cx| window.click_at("chess-board", at - origin, cx));
        self.app.cx().run_until_parked();
    }

    /// Drag a piece from one square to another.
    fn drag_square(&mut self, from: &str, to: &str, white_at_bottom: bool) {
        let (from, to) = (
            self.square(from, white_at_bottom),
            self.square(to, white_at_bottom),
        );
        self.drawn(|window, cx| window.drag(from, to, cx));
        self.app.cx().run_until_parked();
    }

    /// A move made on the board, as the board reports it.
    fn play(&mut self, uci: &str) {
        let board = self
            .page
            .read_with(self.app.cx(), |page, _| page.board.clone());
        let uci = uci.to_string();
        self.app.cx().update(|cx| {
            board.update(cx, |_, cx| cx.emit(BoardEvent::Move(uci)));
        });
        self.app.cx().run_until_parked();
    }

    /// The moves the list shows, in SAN.
    fn moves(&mut self) -> Vec<String> {
        self.drawn(|window, _| {
            (0usize..)
                .map_while(|index| window.try_find(("move", index)))
                .filter_map(|cell| cell.label().map(str::to_string))
                .collect()
        })
    }

    fn update<R>(
        &mut self,
        work: impl FnOnce(
            &mut ComputerPage,
            &mut gpui_kit::Window,
            &mut gpui_kit::Context<ComputerPage>,
        ) -> R,
    ) -> R {
        let page = self.page.clone();
        self.app
            .cx()
            .update_window(self.window.into(), |_, window, cx| {
                page.update(cx, |page, cx| work(page, window, cx))
            })
            .expect("the window")
    }

    /// Work in the page's window, as the shell and Quick Pick act there.
    fn in_window<R>(
        &mut self,
        work: impl FnOnce(&mut gpui_kit::Window, &mut gpui_kit::App) -> R,
    ) -> R {
        let result = self
            .app
            .cx()
            .update_window(self.window.into(), |_, window, cx| work(window, cx))
            .expect("the window");
        self.app.cx().run_until_parked();
        result
    }

    fn read<R>(&mut self, read: impl FnOnce(&ComputerPage) -> R) -> R {
        self.page.read_with(self.app.cx(), |page, _| read(page))
    }

    fn act(&mut self, action: Action) {
        self.update(|page, window, cx| page.act(action, window, cx));
        self.app.cx().run_until_parked();
    }

    /// The live Lichess game holds engine help back for `pause`, or lends it.
    fn pause(&mut self, pause: Option<Pause>) {
        self.app.cx().update(|cx| {
            kchess_ui_board::live_game::handle(cx).update(cx, |live, cx| live.set(pause, false, cx))
        });
        self.app.cx().run_until_parked();
    }

    /// Let a save waiting for more changes go.
    fn saved(&mut self) {
        self.app
            .cx()
            .executor()
            .advance_clock(kchess_ui_board::game::session::SAVE_DELAY + Duration::from_millis(1));
        self.app.cx().run_until_parked();
    }

    /// The text of what the window shows, as a screen reader reads it.
    fn says(&mut self, text: &str) -> bool {
        self.drawn(|window, _| window.try_find_by_label(text).is_some())
    }
}

/// A new game from Quick Pick plays Stockfish at the level and side asked: as Black, the
/// computer moves first, at that level.
#[gpui_kit::test]
fn a_new_game_is_played_at_the_level_and_side_asked(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    let level = computer.read(|page| page.levels.last().cloned().expect("a level"));
    computer.in_window(|window, cx| {
        super::play_level(&level, "black", window, cx);
    });
    computer.app.cx().run_until_parked();
    assert_eq!(computer.moves(), ["e4"]);
    assert_eq!(computer.read(|page| page.user_color()), Color::Black);
    assert_eq!(computer.read(|page| page.game.level().to_string()), level);
    let asked = computer.script.calls::<calls::BestMove>();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!(asked[0][1].as_str(), Some(level.as_str()), "{asked:?}");
    assert!(computer.read(ComputerPage::takes_moves));
    // The sidebar's page was asked to open.
    assert_eq!(*computer.shell.opened.borrow(), ["Computer"]);
}

/// A clicked move is played and Stockfish replies; Take back is offered from then on.
#[gpui_kit::test]
fn a_clicked_move_is_played_and_the_engine_replies(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    assert!(computer.read(ComputerPage::takes_moves));
    assert!(!computer.enabled("takeback"));
    computer.click_square("e2", true);
    computer.click_square("e4", true);
    assert_eq!(computer.moves(), ["e4", "e5"]);
    let asked = computer.script.calls::<calls::BestMove>();
    assert_eq!(asked.len(), 1, "one search, after your move");
    assert_eq!(asked[0][0], serde_json::json!(["e2e4"]));
    assert!(computer.enabled("takeback"));
    assert!(computer.read(ComputerPage::takes_moves), "your move again");
}

#[gpui_kit::test]
fn a_dragged_move_is_played(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.drag_square("d2", "d4", true);
    assert_eq!(computer.moves()[0], "d4");
}

#[gpui_kit::test]
fn a_typed_move_is_played(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.click_label("Enter a chess move in SAN or UCI");
    computer.type_text("e4");
    computer.press("enter");
    assert_eq!(computer.moves(), ["e4", "e5"]);
}

#[gpui_kit::test]
fn an_illegal_move_is_not_played(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.click_square("e2", true);
    computer.click_square("e5", true);
    assert!(computer.moves().is_empty());
    computer.play("e2e5");
    assert!(computer.moves().is_empty());
    assert_eq!(computer.script.count::<calls::BestMove>(), 0);
}

/// Switching sides before a move plays Black at once: the computer, White, moves first.
#[gpui_kit::test]
fn the_computer_moves_first_when_you_switch_to_black(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.click("flip");
    assert_eq!(computer.moves(), ["e4"]);
    computer.click_square("e7", false);
    computer.click_square("e5", false);
    assert_eq!(computer.moves(), ["e4", "e5", "d4"]);
}

/// Take back undoes your move and the engine's reply to it.
#[gpui_kit::test]
fn take_back_undoes_your_move(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.play("e2e4");
    assert_eq!(computer.moves(), ["e4", "e5"]);
    computer.click("takeback");
    assert!(computer.moves().is_empty());
    assert!(!computer.enabled("takeback"));
    assert!(computer.read(ComputerPage::takes_moves));
}

/// A takeback while Stockfish thinks stops its search, and the answer that comes after is not
/// played: the cancellation reaches the engine, not only the page.
#[gpui_kit::test]
fn a_takeback_while_the_engine_thinks_stops_its_search(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    let held = computer.script.hold::<calls::BestMove>();
    computer.play("e2e4");
    assert!(computer.read(ComputerPage::thinking));
    assert_eq!(computer.script.count::<calls::StopEngine>(), 0);
    computer.act(Action::TakeBack);
    assert_eq!(computer.script.count::<calls::StopEngine>(), 1);
    drop(held);
    computer.app.cx().run_until_parked();
    assert!(computer.moves().is_empty(), "the late answer is not played");
    assert!(computer.read(ComputerPage::takes_moves));
}

#[gpui_kit::test]
fn resigning_asks_first_then_ends_the_game(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.play("e2e4");
    computer.click("resign");
    computer.click("cancel");
    assert!(computer.shows("resign"), "cancelling kept the game going");
    assert!(computer.read(|page| page.game.result().is_none()));

    computer.click("resign");
    computer.click("ok");
    assert!(computer.read(|page| page.game.result().is_some()));
    assert!(
        !computer.shows("resign"),
        "a finished game cannot be resigned"
    );
    assert!(computer.shows("review-game"));
    assert!(!computer.read(ComputerPage::takes_moves));
}

/// New game asks while a game is in progress, then clears the board.
#[gpui_kit::test]
fn new_game_asks_first_then_clears_the_board(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.play("e2e4");
    computer.click("new-game");
    computer.click("cancel");
    assert_eq!(computer.moves(), ["e4", "e5"]);
    computer.click("new-game");
    computer.click("ok");
    assert!(computer.moves().is_empty());
}

#[gpui_kit::test]
fn moves_can_be_stepped_through(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.play("e2e4");
    assert!(!computer.enabled("chevron-right"));
    computer.click("skip-back");
    assert!(!computer.enabled("skip-back"));
    assert!(
        !computer.read(ComputerPage::takes_moves),
        "not at the latest move"
    );
    computer.click("chevron-right");
    assert_eq!(computer.read(ComputerPage::ply), 1);
    computer.click("skip-forward");
    assert_eq!(computer.read(ComputerPage::ply), 2);
    assert!(computer.read(ComputerPage::takes_moves));
}

/// The game's commands said aloud: “take back” takes your move back, and “resign” asks first,
/// as its button does, then ends the game on “confirm”.
#[gpui_kit::test]
fn commands_said_aloud_take_back_and_resign(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    let say = |computer: &mut Computer, text: &str| {
        computer.update(|page, window, cx| {
            let heard = page.voice.control.hear_clearly(text);
            page.voice_heard(&heard, window, cx)
        });
        computer.app.cx().run_until_parked();
    };
    computer.play("e2e4");
    say(&mut computer, "take back");
    assert!(computer.moves().is_empty());

    computer.play("d2d4");
    say(&mut computer, "resign");
    assert!(computer.shows("cancel"));
    say(&mut computer, "cancel");
    assert!(!computer.shows("cancel"));
    assert!(computer.shows("resign"), "cancelling kept the game going");
    say(&mut computer, "resign");
    assert!(computer.shows("cancel"));
    say(&mut computer, "confirm");
    assert!(!computer.shows("resign"));
    assert!(computer.read(|page| page.game.result().is_some()));
}

/// Each change is saved shortly after it, as the profile's unfinished game, and the game keeps
/// its place in Game history.
#[gpui_kit::test]
fn the_game_is_saved_as_it_changes(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.play("e2e4");
    computer.saved();
    let sessions = computer.script.calls::<calls::SaveSession>();
    let last = sessions
        .iter()
        .rev()
        .find(|args| args[0] == "computer")
        .expect("the computer game saved");
    let saved = last[1].to_string();
    assert!(saved.contains("e2e4") && saved.contains("e7e5"), "{saved}");
    assert!(computer.script.count::<calls::SaveArchivedGame>() > 0);
    let kept = computer.app.with_window(|_, cx| {
        cx.global::<kchess_ui_app::played::PlayedHandle>()
            .0
            .read(cx)
            .games()
            .first()
            .map(|game| game.moves.clone())
    });
    assert_eq!(kept, Some(vec!["e2e4".to_string(), "e7e5".to_string()]));
}

/// The profile's unfinished game is resumed where it was left, your move.
#[gpui_kit::test]
fn an_unfinished_game_is_resumed(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open_with(cx, Some(saved_game(2)), |_| {});
    assert_eq!(computer.moves(), ["e4", "e5"]);
    assert!(computer.read(ComputerPage::takes_moves));
    assert_eq!(computer.script.count::<calls::BestMove>(), 0, "your move");
    computer.play("d2d4");
    assert_eq!(computer.moves(), ["e4", "e5", "d4", "Nc6"]);
}

/// Resumed on the computer's turn, the engine moves.
#[gpui_kit::test]
fn a_game_resumed_on_the_computers_turn_asks_the_engine(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open_with(cx, Some(saved_game(1)), |_| {});
    assert_eq!(computer.moves(), ["e4", "e5"]);
    assert_eq!(computer.script.count::<calls::BestMove>(), 1);
}

/// Until the saved game is read the board takes no move: on a slow profile (Windows CI) the read
/// once landed between a player's two clicks and dropped the move.
#[gpui_kit::test]
fn no_move_is_taken_before_the_saved_game_is_restored(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.update(|page, _, _| kchess_ui_board::game::session::Resumes::saver(page).forget());
    computer.click_square("e2", true);
    computer.click_square("e4", true);
    assert!(computer.moves().is_empty());
    assert!(!computer.read(ComputerPage::takes_moves));
    computer.update(|page, window, cx| {
        kchess_ui_board::game::session::SessionSaver::answer(page, window, cx)
    });
    computer.app.cx().run_until_parked();
    assert!(computer.read(ComputerPage::takes_moves));
}

/// A position sent by link (the board editor's, the analysis board's) is played as the side to
/// move; castling from unusual squares makes it Chess960, and its castling is played.
#[gpui_kit::test]
fn a_position_sent_by_link_is_played(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    let setup = kchess_ui_board::game::setup_from_fen(CHESS960);
    computer.in_window(|window, cx| {
        kchess_ui_nav::link::follow(Link::PlayComputerFrom(setup.clone()), window, cx)
    });
    computer.app.cx().run_until_parked();
    assert_eq!(
        *computer.shell.opened.borrow(),
        [format!("Computer:{:?}", Link::PlayComputerFrom(setup))]
    );
    assert_eq!(
        computer.read(|page| (page.setup_variant(), page.setup_fen())),
        (Variant::Chess960, CHESS960.to_string())
    );
    assert_eq!(computer.read(ComputerPage::user_color), Color::White);
    assert!(computer.read(ComputerPage::takes_moves));
    computer.click_label("Enter a chess move in SAN or UCI");
    computer.type_text("O-O-O");
    computer.press("enter");
    assert_eq!(computer.moves()[0], "O-O-O");
}

/// Sent with Black to move, the position is played as Black; a game in progress is only thrown
/// away when you say so.
#[gpui_kit::test]
fn a_position_sent_by_link_asks_before_replacing_a_game(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.play("e2e4");
    let fen = "rnbqkbnr/pppppppp/8/8/3P4/8/PPP1PPPP/RNBQKBNR b KQkq - 0 1";
    let setup = Setup {
        variant: Variant::Standard,
        fen: fen.into(),
    };
    computer.in_window(|window, cx| {
        kchess_ui_nav::link::follow(Link::PlayComputerFrom(setup), window, cx)
    });
    computer.app.cx().run_until_parked();
    computer.click("cancel");
    assert_eq!(computer.moves(), ["e4", "e5"], "the game in progress stays");
    let setup = Setup {
        variant: Variant::Standard,
        fen: fen.into(),
    };
    computer.in_window(|window, cx| {
        kchess_ui_nav::link::follow(Link::PlayComputerFrom(setup), window, cx)
    });
    computer.app.cx().run_until_parked();
    computer.click("ok");
    assert!(computer.moves().is_empty());
    assert_eq!(computer.read(|page| page.setup_fen()), fen);
    assert_eq!(computer.read(ComputerPage::user_color), Color::Black);
    assert!(computer.read(ComputerPage::takes_moves));
}

/// A position that cannot be played only opens the page: the game stays as it was.
#[gpui_kit::test]
fn a_position_that_cannot_be_played_only_opens_the_page(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.play("e2e4");
    let setup = Setup {
        variant: Variant::Standard,
        // No kings.
        fen: "8/8/8/8/8/8/8/8 w - - 0 1".into(),
    };
    computer.in_window(|window, cx| {
        kchess_ui_nav::link::follow(Link::PlayComputerFrom(setup), window, cx)
    });
    computer.app.cx().run_until_parked();
    assert!(!computer.shows("cancel"), "nothing to ask");
    assert_eq!(computer.moves(), ["e4", "e5"]);
    assert_eq!(
        computer.read(|page| page.setup_variant()),
        Variant::Standard
    );
}

/// With no engine the page says so and takes no move; Check again finds it once it is there.
#[gpui_kit::test]
fn a_missing_engine_is_said_and_checked_again(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open_with(cx, None, |script| {
        script.answer::<calls::EngineStatus>(engine_status(false));
    });
    assert!(computer.read(|page| page.engine == Engine::Missing));
    assert!(computer.says("Stockfish not found"));
    assert!(!computer.read(ComputerPage::takes_moves));
    computer.play("e2e4");
    assert!(computer.moves().is_empty());

    computer
        .script
        .answer::<calls::EngineStatus>(engine_status(true));
    computer.click("check-engine");
    assert!(computer.read(|page| page.engine == Engine::Ready));
    assert!(!computer.shows("check-engine"));
    assert!(computer.read(ComputerPage::takes_moves));
}

/// A search that fails says why and looks for the engine again; found, it searches again and
/// the game goes on.
#[gpui_kit::test]
fn a_failed_search_is_said_and_tried_again(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open_with(cx, None, |script| {
        script.fail::<calls::BestMove>("The engine stopped");
    });
    let checks = computer.script.count::<calls::EngineStatus>();
    let check = computer.script.hold::<calls::EngineStatus>();
    computer.play("e2e4");
    assert_eq!(computer.moves(), ["e4"]);
    assert!(computer.read(|page| page.error.as_deref() == Some("The engine stopped")));
    assert!(computer.read(|page| page.engine == Engine::Checking));
    assert!(!computer.read(ComputerPage::thinking));
    assert_eq!(computer.script.count::<calls::EngineStatus>(), checks + 1);

    // The engine works again by the time the check answers.
    computer
        .script
        .on::<calls::BestMove>(|_| Ok(PLAN[1].to_string()));
    drop(check);
    computer.app.cx().run_until_parked();
    assert_eq!(computer.moves(), ["e4", "e5"]);
    assert!(computer.read(|page| page.error.is_none()));
    assert!(computer.read(ComputerPage::takes_moves));
}

/// An engine that reports ready but fails every search is searched once more, then the page
/// waits for Try again: it searched again after every check, without end.
#[gpui_kit::test]
fn searches_that_keep_failing_wait_for_try_again(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open_with(cx, None, |script| {
        script.fail::<calls::BestMove>("The engine stopped");
    });
    assert!(!computer.shows("try-again"));
    computer.play("e2e4");
    computer.app.cx().run_until_parked();
    assert_eq!(computer.moves(), ["e4"]);
    assert_eq!(
        computer.script.count::<calls::BestMove>(),
        2,
        "one search, one retry"
    );
    assert!(computer.read(|page| page.engine == Engine::Ready));
    assert!(computer.read(|page| page.error.as_deref() == Some("The engine stopped")));
    assert!(computer.shows("try-again"));
    assert!(!computer.read(ComputerPage::thinking));

    // Try again searches once more; the engine works now, and the game goes on.
    computer
        .script
        .on::<calls::BestMove>(|_| Ok(PLAN[1].to_string()));
    computer.click("try-again");
    computer.app.cx().run_until_parked();
    assert_eq!(computer.moves(), ["e4", "e5"]);
    assert_eq!(computer.script.count::<calls::BestMove>(), 3);
    assert!(!computer.shows("try-again"));
    assert!(computer.read(|page| page.error.is_none()));
    assert!(computer.read(ComputerPage::takes_moves));
}

/// A search that fails because the engine is gone shows it missing, and asks no more.
#[gpui_kit::test]
fn a_failed_search_with_the_engine_gone_shows_it_missing(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open_with(cx, None, |script| {
        script.fail::<calls::BestMove>("The engine stopped");
    });
    computer
        .script
        .answer::<calls::EngineStatus>(engine_status(false));
    computer.play("e2e4");
    assert_eq!(computer.moves(), ["e4"]);
    assert!(computer.read(|page| page.engine == Engine::Missing));
    assert!(computer.shows("check-engine"));
    assert_eq!(computer.script.count::<calls::BestMove>(), 1);
    assert!(!computer.read(ComputerPage::thinking));
}

/// The engine check a new game made counts, not an earlier one answered after it: the restored
/// game's check (another variant, its engine missing) could come last and leave the new game
/// waiting for an engine that was there.
#[gpui_kit::test]
fn an_earlier_engine_check_does_not_stop_a_new_game(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.update(|page, _, cx| {
        page.engine = Engine::Checking;
        let earlier = page.engine_checks.start();
        let later = page.engine_checks.start();
        page.engine_checked(later, true, cx);
        page.engine_checked(earlier, false, cx);
    });
    assert!(computer.read(|page| page.engine == Engine::Ready));
    assert!(computer.read(ComputerPage::takes_moves));
}

/// A live Lichess game holds the engine back: no search starts and no move is taken until it
/// ends, then the engine plays its turn.
#[gpui_kit::test]
fn a_live_game_holds_the_engine_back(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.pause(Some(Pause::LiveGame));
    assert!(!computer.read(ComputerPage::takes_moves));
    computer.play("e2e4");
    assert!(computer.moves().is_empty(), "no move while a game is live");

    // Switched to Black while held: White's move waits for the live game to end.
    computer.update(|page, _, cx| page.switch_sides(cx));
    computer.app.cx().run_until_parked();
    assert_eq!(computer.script.count::<calls::BestMove>(), 0);
    computer.pause(None);
    assert_eq!(computer.script.count::<calls::BestMove>(), 1);
    assert_eq!(computer.moves(), ["e4"]);
    assert!(computer.read(ComputerPage::takes_moves));
}

/// A live game that starts while Stockfish thinks stops its search.
#[gpui_kit::test]
fn a_live_game_stops_a_search_under_way(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    let held = computer.script.hold::<calls::BestMove>();
    computer.play("e2e4");
    assert!(computer.read(ComputerPage::thinking));
    computer.pause(Some(Pause::LiveGame));
    assert_eq!(computer.script.count::<calls::StopEngine>(), 1);
    drop(held);
    computer.app.cx().run_until_parked();
    assert_eq!(
        computer.moves(),
        ["e4"],
        "the stopped search's move is not played"
    );
}

/// The side picked in Game options is the one you play, and the dialog opens on it again.
#[gpui_kit::test]
fn game_options_play_the_side_picked(cx: &mut gpui_kit::TestAppContext) {
    let side = |window: &mut gpui_kit::Window| {
        window
            .try_find_by_label("You play")
            .and_then(|select| select.value().map(str::to_string))
    };
    let mut computer = open(cx);
    computer.click("game-options");
    assert_eq!(
        computer.drawn(|window, _| side(window)).as_deref(),
        Some("White")
    );
    computer.click_label("You play");
    computer.press("down");
    computer.press("enter");
    assert_eq!(
        computer.drawn(|window, _| side(window)).as_deref(),
        Some("Black")
    );
    computer.click("start-game");
    assert!(!computer.shows("start-game"));
    // The computer, White, moves first.
    assert_eq!(computer.moves(), ["e4"]);
    computer.click("game-options");
    assert_eq!(
        computer.drawn(|window, _| side(window)).as_deref(),
        Some("Black")
    );
}

/// The clock picked in Game options is the game's clock, and the dialog opens on it again.
#[gpui_kit::test]
fn game_options_play_the_clock_picked(cx: &mut gpui_kit::TestAppContext) {
    let clock = |window: &mut gpui_kit::Window| {
        window
            .try_find_by_label("Clock")
            .and_then(|select| select.value().map(str::to_string))
    };
    let mut computer = open(cx);
    computer.click("game-options");
    assert_eq!(
        computer.drawn(|window, _| clock(window)).as_deref(),
        Some("∞")
    );
    computer.click_label("Clock");
    computer.press("down");
    computer.press("enter");
    assert_eq!(
        computer.drawn(|window, _| clock(window)).as_deref(),
        Some("3+2")
    );
    computer.click("start-game");
    assert!(!computer.shows("start-game"));
    assert!(computer.read(|page| page.game.timed()));
    computer.click("game-options");
    assert_eq!(
        computer.drawn(|window, _| clock(window)).as_deref(),
        Some("3+2")
    );
}

/// The Export menu copies the game's PGN and the position shown as a FEN.
#[gpui_kit::test]
fn the_export_menu_copies_the_pgn_and_the_fen(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.play("e2e4");
    let copied = |computer: &mut Computer, item: &str| {
        computer.click("computer-export");
        computer.click_label(item);
        computer
            .app
            .cx()
            .read_from_clipboard()
            .and_then(|item| item.text())
    };
    let pgn = copied(&mut computer, "Copy PGN").expect("a copied PGN");
    assert!(pgn.contains("1. e4 e5"), "{pgn}");
    assert_eq!(
        copied(&mut computer, "Copy FEN").as_deref(),
        Some("rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2")
    );
}

/// The computer's move is announced, leading back to this game, as Settings allow.
#[gpui_kit::test]
fn the_computers_move_is_announced(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.play("e2e4");
    let announced = computer.script.calls::<calls::RecordNotification>();
    assert_eq!(announced.len(), 1, "{announced:?}");
    let entry = &announced[0][0];
    assert_eq!(entry["title"], "Stockfish moved");
    assert_eq!(entry["body"], "e5. Your move.");
    assert_eq!(entry["link"]["kind"], "computerGame");
}

/// A variant game starts from a FEN read by that variant's rules (a Crazyhouse position with
/// its pockets), and a FEN it refuses keeps the game from starting. The dialog opens with that
/// position again; another variant, which refuses it, clears it.
#[gpui_kit::test]
fn game_options_start_a_variant_from_a_position(cx: &mut gpui_kit::TestAppContext) {
    let value = |window: &mut gpui_kit::Window, label: &str| {
        window
            .try_find_by_label(label)
            .and_then(|field| field.value().map(str::to_string))
    };
    let mut computer = open(cx);
    computer.click("game-options");
    computer.click(("start", 2usize));
    // The variant choice slides in.
    computer
        .app
        .cx()
        .executor()
        .advance_clock(Duration::from_secs(1));
    computer.click_label("Choose a variant");
    // Crazyhouse is the last of the seven Fairy-Stockfish plays.
    for _ in 0..6 {
        computer.press("down");
    }
    computer.press("enter");
    let fen = "rnb1kbnr/ppp1pppp/8/3q4/8/8/PPPP1PPP/RNBQKBNR[Pp] w KQkq - 0 3";
    computer.click_label("Start from a FEN (optional)");
    computer.type_text("not-a-fen");
    assert!(!computer.enabled("start-game"));
    computer.press("secondary-a");
    computer.type_text(fen);
    computer.click("start-game");
    // The dialog closes once its animation ends.
    computer
        .app
        .cx()
        .executor()
        .advance_clock(Duration::from_secs(1));
    assert!(!computer.shows("start-game"));
    assert_eq!(
        computer.read(|page| (page.setup_variant(), page.setup_fen())),
        (Variant::Crazyhouse, fen.to_string())
    );
    // The variant's engine is asked for.
    let asked = computer.script.calls::<calls::EngineStatus>();
    assert_eq!(
        asked.last().map(|args| args[0].clone()),
        Some(serde_json::json!("crazyhouse"))
    );

    computer.click("game-options");
    computer
        .app
        .cx()
        .executor()
        .advance_clock(Duration::from_secs(1));
    assert_eq!(
        computer
            .drawn(|window, _| value(window, "Choose a variant"))
            .as_deref(),
        Some("Crazyhouse")
    );
    assert_eq!(
        computer
            .drawn(|window, _| value(window, "Start from a FEN (optional)"))
            .as_deref(),
        Some(fen)
    );
    computer.click_label("Choose a variant");
    // Horde is two above Crazyhouse.
    computer.press("up");
    computer.press("up");
    computer.press("enter");
    assert_eq!(
        computer
            .drawn(|window, _| value(window, "Choose a variant"))
            .as_deref(),
        Some("Horde")
    );
    assert!(
        computer
            .drawn(|window, _| value(window, "Start from a FEN (optional)"))
            .is_none_or(|value| value.is_empty())
    );
    assert!(computer.enabled("start-game"));
}
