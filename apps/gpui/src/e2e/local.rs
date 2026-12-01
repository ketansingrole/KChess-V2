//! Over the board: two players at one board, and the chess clock.

use super::{Harness, game_sounds, hear_sounds};

fn board(cx: &mut gpui_kit::TestAppContext) -> Harness {
    let mut app = Harness::start(cx);
    app.open("Over the board");
    app.find("chess-board");
    wait_resumed(&mut app);
    app
}

/// Until the saved game is read: the board takes no move before.
pub(super) fn wait_resumed(app: &mut Harness) {
    app.wait_for("the saved game to be read", |_, cx| {
        crate::shell::view::<crate::pages::local::LocalPage>(cx)
            .is_some_and(|page| page.read(cx).resumed())
    });
}

/// Type each move into the move box, as the players take turns at it.
pub(super) fn type_moves(app: &mut Harness, moves: &[&str]) {
    for (played, text) in moves.iter().enumerate() {
        app.click_label("Enter a chess move in SAN or UCI");
        app.type_text(text);
        app.press("enter");
        app.wait_for_moves(&moves[..=played]);
    }
}

/// A timed game's clock runs beside the board for the side to move, redrawn on its own each
/// second while the rest of the page keeps its last frame.
#[gpui_kit::test]
fn a_timed_games_clock_runs_for_the_side_to_move(cx: &mut gpui_kit::TestAppContext) {
    use crate::pages::local::LocalPage;
    let mut app = board(cx);
    app.with_window(|window, cx| {
        let local = crate::shell::view::<LocalPage>(cx).expect("the page");
        local.update(cx, |local, cx| {
            let setup = kchess_domain::variant::Setup::standard();
            let clock = Some(kchess_domain::games::local::LocalClock::even(
                kchess_domain::games::Clock {
                    minutes: 5.,
                    increment: 0.,
                },
            ));
            local.replace_game(setup, clock, window, cx);
            local.play("e2e4", cx);
        });
    });
    let label = |app: &mut Harness, face: usize| {
        app.find(("local-clock", face))
            .label()
            .map(str::to_string)
            .unwrap_or_default()
    };
    // Any second under five minutes: a loaded machine can draw 4:59 and next 4:57.
    app.wait_for_in_real_time("Black's clock to run down", |window, _| {
        use gpui_kit::test::TestWindowExt as _;
        window
            .try_find(("local-clock", 1usize))
            .and_then(|face| face.label().map(|label| label.contains("4:5")))
            == Some(true)
    });
    assert_eq!(label(&mut app, 0), "White clock, 5:00");
    assert_eq!(app.moves(), ["e4"]);
}

/// The new-game form starts the game on the clock chosen, Black's minutes as the odds give them.
#[gpui_kit::test]
fn a_new_game_starts_on_the_clock_and_odds_chosen(cx: &mut gpui_kit::TestAppContext) {
    let mut app = board(cx);
    app.click("local-new");
    app.click_label("Clock");
    app.press("down");
    app.press("enter");
    app.click_label("Black's minutes (odds)");
    app.type_text("5");
    app.click("start-local");
    app.wait_gone("start-local");
    let label = |app: &mut Harness, face: usize| {
        app.find(("local-clock", face))
            .label()
            .map(str::to_string)
            .unwrap_or_default()
    };
    assert_eq!(label(&mut app, 0), "White clock, 3:00");
    assert_eq!(label(&mut app, 1), "Black clock, 5:00");
}

const SCHOLARS_MATE: [&str; 7] = ["e4", "e5", "Qh5", "Nc6", "Bc4", "Nf6", "Qxf7#"];

#[gpui_kit::test]
fn an_empty_move_list_mentions_the_clock_only_in_a_timed_game(cx: &mut gpui_kit::TestAppContext) {
    use crate::pages::local::LocalPage;
    use gpui_kit::test::TestWindowExt as _;
    let mut app = board(cx);
    assert_eq!(app.find("moves-empty").label(), Some("No moves yet"));
    app.with_window(|window, cx| {
        let local = crate::shell::view::<LocalPage>(cx).expect("the page");
        local.update(cx, |local, cx| {
            let setup = kchess_domain::variant::Setup::standard();
            let clock = Some(kchess_domain::games::local::LocalClock::even(
                kchess_domain::games::Clock {
                    minutes: 5.,
                    increment: 0.,
                },
            ));
            local.replace_game(setup, clock, window, cx);
        });
    });
    app.wait_for("the clock's hint", |window, _| {
        window
            .try_find("moves-empty")
            .and_then(|empty| empty.label().map(str::to_string))
            .as_deref()
            == Some("The first move starts the clock")
    });
}

#[gpui_kit::test]
fn the_players_take_turns_at_one_board(cx: &mut gpui_kit::TestAppContext) {
    let mut app = board(cx);
    assert_eq!(app.side_to_move(), "White");
    app.click_square("e2", true);
    app.click_square("e4", true);
    app.wait_for_moves(&["e4"]);
    assert_eq!(app.side_to_move(), "Black");
    // The board does not turn: Black plays from the top.
    app.drag_square("e7", "e5", true);
    app.wait_for_moves(&["e4", "e5"]);
    assert_eq!(app.side_to_move(), "White");
}

/// The board already says whose turn it is: the panel's "White to move" line said it again on
/// every move. The line now speaks only when it adds something, as a check.
#[gpui_kit::test]
fn the_turn_line_speaks_only_for_a_check(cx: &mut gpui_kit::TestAppContext) {
    let mut app = board(cx);
    assert!(!app.shows("status-banner"));
    type_moves(&mut app, &["e4", "f5", "Qh5+"]);
    assert_eq!(app.status(), "Black to move");
    assert_eq!(app.find("status-banner").description(), Some("Check"));
    app.click_label("Enter a chess move in SAN or UCI");
    app.type_text("g6");
    app.press("enter");
    app.wait_for_moves(&["e4", "f5", "Qh5+", "g6"]);
    assert!(!app.shows("status-banner"));
}

/// Copy PGN writes the game with today's date: it was always "????.??.??", from a rules
/// method that did not exist.
#[gpui_kit::test]
fn copy_pgn_dates_the_game_today(cx: &mut gpui_kit::TestAppContext) {
    let mut app = board(cx);
    type_moves(&mut app, &["e4", "e5"]);
    app.click("copy-pgn");
    let pgn = app
        .cx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .expect("a copied PGN");
    let today = crate::dates::today("%Y.%m.%d");
    assert!(pgn.contains(&format!("[Date \"{today}\"]")), "{pgn}");
    assert!(pgn.contains("1. e4 e5"), "{pgn}");
}

#[gpui_kit::test]
fn typed_moves_play_a_game_to_checkmate(cx: &mut gpui_kit::TestAppContext) {
    let mut app = board(cx);
    hear_sounds(&mut app);
    type_moves(&mut app, &SCHOLARS_MATE);
    assert_eq!(app.status(), "White wins");
    // Both players are at this board: the mate sounds as a win, once.
    assert_eq!(game_sounds(&mut app), [crate::sound::Sound::Victory]);
    assert!(
        !app.shows("local-resign") && !app.shows("local-draw"),
        "a finished game cannot be resigned or drawn"
    );
}

#[gpui_kit::test]
fn an_illegal_typed_move_is_refused(cx: &mut gpui_kit::TestAppContext) {
    let mut app = board(cx);
    app.click_label("Enter a chess move in SAN or UCI");
    app.type_text("Ke3");
    app.press("enter");
    assert!(app.moves().is_empty());
    assert_eq!(app.side_to_move(), "White");
    assert_eq!(
        app.find("move-box-message").label(),
        Some("Enter a legal move, such as Nf3 or g1f3")
    );
    // The refused text stays in the box to correct.
    app.press("secondary-a");
    app.type_text("e4");
    app.press("enter");
    app.wait_for_moves(&["e4"]);
    app.wait_gone("move-box-message");
}

#[gpui_kit::test]
fn take_back_undoes_the_last_move(cx: &mut gpui_kit::TestAppContext) {
    let mut app = board(cx);
    assert!(!app.enabled("local-takeback"));
    type_moves(&mut app, &["e4", "e5"]);
    app.click("local-takeback");
    app.wait_for_moves(&["e4"]);
    assert_eq!(app.side_to_move(), "Black");
    app.click("local-takeback");
    app.wait_for_moves(&[]);
    assert!(!app.enabled("local-takeback"));
}

#[gpui_kit::test]
fn an_earlier_position_can_be_reviewed_but_not_played_on(cx: &mut gpui_kit::TestAppContext) {
    let mut app = board(cx);
    type_moves(&mut app, &["e4", "e5", "Nf3"]);
    app.click("chevron-left");
    assert_eq!(app.status(), "Earlier position");
    assert_eq!(app.find(("move", 1usize)).selected(), Some(true));
    app.click("skip-back");
    assert!(!app.enabled("skip-back"));
    app.click("skip-forward");
    assert_eq!(app.side_to_move(), "Black");
    assert!(!app.enabled("chevron-right"));
    assert!(!app.shows("back-to-game"));
}

#[gpui_kit::test]
fn the_review_banner_goes_back_to_the_game(cx: &mut gpui_kit::TestAppContext) {
    let mut app = board(cx);
    type_moves(&mut app, &["e4", "e5", "Nf3"]);
    app.click("skip-back");
    assert_eq!(app.status(), "Earlier position");
    app.click("back-to-game");
    assert_eq!(app.side_to_move(), "Black");
    assert!(!app.shows("back-to-game"));
}

#[gpui_kit::test]
fn resigning_asks_first_then_the_other_side_wins(cx: &mut gpui_kit::TestAppContext) {
    let mut app = board(cx);
    assert!(
        !app.shows("local-resign"),
        "nothing to resign before a move"
    );
    type_moves(&mut app, &["e4"]);
    app.click("local-resign");
    app.click("cancel");
    assert_eq!(app.side_to_move(), "Black");

    // It is Black's turn, so Black resigns.
    app.click("local-resign");
    app.click("ok");
    assert_eq!(app.status(), "White wins");
    assert!(!app.shows("local-resign"));
}

#[gpui_kit::test]
fn a_draw_by_agreement_ends_the_game(cx: &mut gpui_kit::TestAppContext) {
    let mut app = board(cx);
    type_moves(&mut app, &["d4", "d5"]);
    hear_sounds(&mut app);
    app.click("local-draw");
    assert_eq!(app.status(), "Draw");
    assert_eq!(game_sounds(&mut app), [crate::sound::Sound::Draw]);
}

/// A capture in Atomic explodes; a quiet move there sounds as usual.
#[gpui_kit::test]
fn an_atomic_capture_explodes(cx: &mut gpui_kit::TestAppContext) {
    use crate::pages::local::LocalPage;
    use crate::sound::Sound;
    use kchess_domain::variant::{Setup, Variant};
    let mut app = board(cx);
    app.with_window(|window, cx| {
        let local = crate::shell::view::<LocalPage>(cx).expect("the page");
        local.update(cx, |local, cx| {
            let setup = Setup::of(Variant::Atomic);
            local.replace_game(setup, None, window, cx);
        });
    });
    hear_sounds(&mut app);
    type_moves(&mut app, &["e4", "d5", "exd5"]);
    assert_eq!(game_sounds(&mut app), [Sound::Explosion]);
}

#[gpui_kit::test]
fn a_new_game_needs_a_valid_start_and_asks_before_replacing_one(cx: &mut gpui_kit::TestAppContext) {
    let mut app = board(cx);
    type_moves(&mut app, &["e4"]);
    app.click("local-new");
    app.fill_in_dialog("Start from a FEN (optional)", "not-a-fen");
    app.wait_for("Start to be refused", |window, _| {
        use gpui_kit::test::TestWindowExt as _;
        window
            .try_find("start-local")
            .is_some_and(|start| start.disabled() == Some(true))
    });
    app.click("cancel-local");
    app.wait_for_moves(&["e4"]);

    // Kd2 is legal only from this position, not from the standard start.
    app.click("local-new");
    app.fill_in_dialog(
        "Start from a FEN (optional)",
        "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1",
    );
    app.click("start-local");
    app.click("cancel");
    app.wait_for_moves(&["e4"]);

    app.click("local-new");
    app.fill_in_dialog(
        "Start from a FEN (optional)",
        "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1",
    );
    app.click("start-local");
    app.click("ok");
    app.wait_for_moves(&[]);
    app.wait_for("the dialog to close", |window, _| {
        use gpui_kit::test::TestWindowExt as _;
        window.try_find("ok").is_none()
    });
    type_moves(&mut app, &["Kd2"]);
}

#[gpui_kit::test]
fn a_game_in_progress_is_kept_when_the_app_restarts(cx: &mut gpui_kit::TestAppContext) {
    let mut app = board(cx);
    type_moves(&mut app, &["e4", "c5", "Nf3"]);
    let mut app = app.restart();
    app.open("Over the board");
    app.wait_for_moves(&["e4", "c5", "Nf3"]);
    assert_eq!(app.side_to_move(), "Black");
}

/// 2026-11-24: an idle Over the board saved its game again when the app quit, over the moves the
/// command line had played on since. The quit now saves only a page changed since it was read,
/// and the core refuses a save over a session continued elsewhere.
#[gpui_kit::test]
fn quitting_an_idle_board_keeps_a_game_continued_elsewhere(cx: &mut gpui_kit::TestAppContext) {
    use kchess_contracts::calls;
    use kchess_contracts::check::{SessionBase, SessionObject};
    use kchess_contracts::types::{SessionDocument, SessionKind};
    let mut app = board(cx);
    // `kchess-cli local`: reads the game, plays on, and saves over what it read.
    let read = app.request(calls::Session {
        kind: SessionKind::Local,
    });
    let mut game = kchess_domain::games::local::LocalGame::resume(None, 0.).expect("a new game");
    game.play("e2e4", 1.);
    game.play("e7e5", 2.);
    let continued = SessionDocument::Local(game.session(3.));
    app.request(calls::SaveSession {
        kind: SessionKind::Local,
        session: SessionObject::of(&continued),
        based_on: Some(SessionBase::of(read.as_ref())),
    });

    // The window saves nothing over it: quitting asks nothing ("Some changes could not be
    // saved" when it tried).
    let saved = std::rc::Rc::new(std::cell::Cell::new(false));
    app.cx.update({
        let saved = saved.clone();
        |cx| crate::quit::prepare_quit(cx, "Quit anyway", move |_| saved.set(true), |_| {})
    });
    app.wait_for("the quit's saves to succeed", |_, _| saved.get());
    assert!(!app.cx.has_pending_prompt());

    let mut app = app.restart();
    app.open("Over the board");
    app.wait_for_moves(&["e4", "e5"]);
}

/// A save from a window that read the game before the command line continued it is refused:
/// the profile keeps the continued game, and the page says its game could not be saved.
#[gpui_kit::test]
fn a_move_over_a_game_continued_elsewhere_is_refused(cx: &mut gpui_kit::TestAppContext) {
    use kchess_contracts::calls;
    use kchess_contracts::check::{SessionBase, SessionObject};
    use kchess_contracts::types::{SessionDocument, SessionKind};
    let mut app = board(cx);
    let read = app.request(calls::Session {
        kind: SessionKind::Local,
    });
    let mut game = kchess_domain::games::local::LocalGame::resume(None, 0.).expect("a new game");
    game.play("d2d4", 1.);
    let continued = SessionDocument::Local(game.session(2.));
    app.request(calls::SaveSession {
        kind: SessionKind::Local,
        session: SessionObject::of(&continued),
        based_on: Some(SessionBase::of(read.as_ref())),
    });

    type_moves(&mut app, &["e4"]);
    app.wait_for("the stale save to be refused", |_, cx| {
        cx.global::<crate::played::PlayedHandle>()
            .0
            .read(cx)
            .error
            .is_some()
    });
    let kept = app.request(calls::Session {
        kind: SessionKind::Local,
    });
    assert_eq!(kept, Some(continued));
}

/// A moment after the window shows, Over the board and the analysis board are made ahead of
/// being opened (`shell::prewarm`, which tests call themselves): the page then opened is the one
/// made, resuming its game, and neither is shown until it is chosen.
#[gpui_kit::test]
fn a_page_made_ahead_opens_with_its_game(cx: &mut gpui_kit::TestAppContext) {
    use crate::pages::analysis::AnalysisPage;
    use crate::pages::local::LocalPage;
    let mut app = board(cx);
    type_moves(&mut app, &["e4", "c5", "Nf3"]);
    let mut app = app.restart();
    let made = |app: &mut Harness| {
        app.with_window(|_, cx| {
            (
                crate::shell::view::<LocalPage>(cx).map(|page| page.entity_id()),
                crate::shell::view::<AnalysisPage>(cx).is_some(),
            )
        })
    };
    app.with_window(crate::shell::prewarm);
    let (local, analysis) = made(&mut app);
    assert!(local.is_some() && analysis, "both pages are made");
    assert!(!app.shows("local-new"), "and neither is shown");
    app.open("Over the board");
    app.wait_for_moves(&["e4", "c5", "Nf3"]);
    assert_eq!(
        made(&mut app).0,
        local,
        "the page made ahead is the one opened"
    );
}

#[gpui_kit::test]
fn the_game_can_be_taken_to_the_analysis_board(cx: &mut gpui_kit::TestAppContext) {
    let mut app = board(cx);
    assert!(!app.enabled("local-analyse"));
    type_moves(&mut app, &["e4", "e5"]);
    app.click("local-analyse");
    // The moves are on the analysis board's tree, the second one under the first.
    app.find("tree-e2e4");
    assert_eq!(app.find("tree-e2e4 e7e5").selected(), Some(true));
}

#[gpui_kit::test]
fn the_game_is_exported_as_an_animated_gif(cx: &mut gpui_kit::TestAppContext) {
    let mut app = board(cx);
    assert!(
        !app.enabled("local-export"),
        "an empty game has nothing to export"
    );
    type_moves(&mut app, &SCHOLARS_MATE);
    app.click("local-export");
    app.click_label("Animated GIF of the game");

    // The save dialog opens once the frames are drawn; the GIF goes where it is pointed.
    app.wait_for_save_dialog();
    let folder = tempfile::tempdir().expect("a folder to save in");
    let path = folder.path().join("game.gif");
    let chosen = path.clone();
    app.cx.simulate_new_path_selection(move |_| Some(chosen));
    // The export is over once Export takes clicks again, the file written by then.
    app.wait_for("Export to take clicks again", |window, _| {
        use gpui_kit::test::TestWindowExt as _;
        window
            .try_find("local-export")
            .is_some_and(|button| button.disabled() != Some(true))
    });
    let gif = std::fs::read(&path).expect("the saved GIF");
    assert_eq!(&gif[..6], b"GIF89a");
}

/// Wait for the save dialog and answer it with `name` in `folder`; the path chosen.
fn save_as(app: &mut Harness, folder: &std::path::Path, name: &str) -> std::path::PathBuf {
    app.wait_for_save_dialog();
    let path = folder.join(name);
    let chosen = path.clone();
    app.cx.simulate_new_path_selection(move |_| Some(chosen));
    path
}

/// An export cancelled while its save dialog is open, and finished after the next export started,
/// leaves the next one running: its file is offered and written too.
#[gpui_kit::test]
fn a_cancelled_export_leaves_the_next_one_alone(cx: &mut gpui_kit::TestAppContext) {
    let mut app = board(cx);
    type_moves(&mut app, &SCHOLARS_MATE);
    app.click("local-export");
    app.click_label("Animated GIF of the game");
    app.wait_for_save_dialog();
    app.click_label("Cancel export");
    app.click("local-export");
    app.click_label("PNG of this position");

    let folder = tempfile::tempdir().expect("a folder to save in");
    save_as(&mut app, folder.path(), "game.gif");
    app.wait_for_save_dialog();
    // The cancelled export finishing left the running one shown as running.
    assert!(
        app.with_window(|window, _| {
            use gpui_kit::test::TestWindowExt as _;
            window.try_find(("local-export", 1usize)).is_some()
        }),
        "the PNG export can still be cancelled"
    );
    let png = save_as(&mut app, folder.path(), "position.png");
    app.wait_for("Export to take clicks again", |window, _| {
        use gpui_kit::test::TestWindowExt as _;
        window
            .try_find("local-export")
            .is_some_and(|button| button.disabled() != Some(true))
    });
    let saved = std::fs::read(&png).expect("the PNG");
    assert_eq!(&saved[..4], b"\x89PNG");
}

#[gpui_kit::test]
fn the_clock_runs_after_a_player_presses_their_side(cx: &mut gpui_kit::TestAppContext) {
    let mut app = board(cx);
    app.click(("local-mode", 1usize));
    let start = |app: &mut Harness| app.find("clock-start").label().map(str::to_string);
    assert_eq!(start(&mut app).as_deref(), Some("Start"));
    assert!(
        app.find(("clock-face", 1usize))
            .label()
            .unwrap()
            .contains("5:00")
    );

    app.click(("clock-face", 1usize));
    assert_eq!(start(&mut app).as_deref(), Some("Pause"));
    // The other player's time is the one running down.
    app.wait_for("Player 2's clock to run down", |window, _| {
        use gpui_kit::test::TestWindowExt as _;
        window
            .try_find(("clock-face", 2usize))
            .and_then(|face| face.label().map(|label| label.contains("4:5")))
            == Some(true)
    });
    assert!(
        app.find(("clock-face", 1usize))
            .label()
            .unwrap()
            .contains("5:00")
    );

    app.click("clock-start");
    assert_eq!(start(&mut app).as_deref(), Some("Start"));
}

#[gpui_kit::test]
fn the_clock_pauses_with_a_key_and_resets(cx: &mut gpui_kit::TestAppContext) {
    let mut app = board(cx);
    app.click(("local-mode", 1usize));
    app.click(("clock-face", 2usize));
    assert_eq!(app.find("clock-start").label(), Some("Pause"));
    app.press("p");
    assert_eq!(app.find("clock-start").label(), Some("Start"));

    app.click("clock-reset");
    for index in [1usize, 2] {
        assert!(
            app.find(("clock-face", index))
                .label()
                .unwrap()
                .contains("5:00"),
            "Player {index} is back at the set time"
        );
    }
}

#[gpui_kit::test]
fn a_clock_face_can_be_turned_for_the_player_across_the_table(cx: &mut gpui_kit::TestAppContext) {
    let mut app = board(cx);
    app.click(("local-mode", 1usize));
    app.click(("clock-rotate", 1usize));
    assert_eq!(
        app.find(("clock-rotate", 1usize)).label(),
        Some("Rotate Player 1 clock, currently 90 degrees")
    );
    assert_eq!(
        app.find(("clock-rotate", 2usize)).label(),
        Some("Rotate Player 2 clock, currently 0 degrees")
    );
}

/// Every square is a whole number of device pixels and starts on one, at any window size and
/// interface size. A 798px board (Puzzles in a 1936×1048 window on a 96 DPI display) made
/// squares of 99.75px: each piece, rasterized at 100px, was resampled into its square and blurred.
#[gpui_kit::test]
fn the_boards_squares_land_on_whole_pixels(cx: &mut gpui_kit::TestAppContext) {
    use crate::interface_zoom::{Setting, choose};
    use gpui_kit::{px, size};
    let mut app = board(cx);
    for percent in [100, 110, 125] {
        app.with_window(|window, cx| choose(Setting::Percent(percent), window, cx));
        for (width, height) in [(1920., 1017.), (1321., 877.), (1023., 769.), (641., 619.)] {
            app.cx
                .simulate_window_resize(app.window, size(px(width), px(height)));
            for _ in 0..4 {
                app.tick();
            }
            let scale = app.with_window(|window, _| window.scale_factor());
            let board = app.find("chess-board").bounds();
            let square = board.size.width.as_f32() * scale / 8.;
            let left = board.origin.x.as_f32() * scale;
            let top = board.origin.y.as_f32() * scale;
            let whole = |value: f32| (value - value.round()).abs() < 0.01;
            assert!(
                whole(square) && whole(left) && whole(top),
                "at {width}×{height}, {percent}%: squares of {square} device pixels from \
                 ({left}, {top})"
            );
        }
    }
}

/// Over the board, Crazyhouse captures fill the pockets, and a picked pocket piece drops onto a
/// square for the side to move: the move list writes a pawn drop as `@e3`.
#[gpui_kit::test]
fn a_crazyhouse_capture_can_be_dropped_back(cx: &mut gpui_kit::TestAppContext) {
    use crate::pages::local::LocalPage;
    let mut app = board(cx);
    app.with_window(|window, cx| {
        let local = crate::shell::view::<LocalPage>(cx).expect("the page");
        local.update(cx, |local, cx| {
            let fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR[] w KQkq - 0 1";
            let setup = kchess_domain::variant::Setup {
                variant: kchess_domain::variant::Variant::Crazyhouse,
                fen: fen.into(),
            };
            local.replace_game(setup, None, window, cx);
        });
    });
    type_moves(&mut app, &["e4", "d5", "exd5", "Qxd5"]);
    app.click("pocket-White-Pawn");
    app.click_square("e3", true);
    app.wait_for_moves(&["e4", "d5", "exd5", "Qxd5", "P@e3"]);
    assert_eq!(app.side_to_move(), "Black");
    // Black's pawn is still in hand; White's was spent.
    assert!(
        app.find("pocket-Black-Pawn")
            .label()
            .is_some_and(|label| label.ends_with(": 1"))
    );
    assert!(
        app.find("pocket-White-Pawn")
            .label()
            .is_some_and(|label| label.ends_with(": 0"))
    );
}

/// A new game starts from a FEN in any variant, read by that variant's rules: a Crazyhouse
/// position's pocket pawn drops at once.
#[gpui_kit::test]
fn a_new_game_starts_a_variant_from_a_position(cx: &mut gpui_kit::TestAppContext) {
    let mut app = board(cx);
    app.click("local-new");
    app.wait_for("the variant choice to stop moving", {
        use gpui_kit::test::TestQueryExt as _;
        let mut last = None;
        move |window, _| {
            let bounds = window
                .try_find_by_label("Choose a variant")
                .map(|select| select.bounds());
            let still = bounds.is_some() && bounds == last;
            last = bounds;
            still
        }
    });
    app.click_label("Choose a variant");
    // Crazyhouse is the last of the nine.
    for _ in 0..8 {
        app.press("down");
    }
    app.press("enter");
    app.fill_in_dialog(
        "Start from a FEN (optional)",
        "rnb1kbnr/ppp1pppp/8/3q4/8/8/PPPP1PPP/RNBQKBNR[Pp] w KQkq - 0 3",
    );
    app.click("start-local");
    app.click("pocket-White-Pawn");
    app.click_square("e3", true);
    app.wait_for_moves(&["P@e3"]);
    assert_eq!(app.side_to_move(), "Black");
    // The next new game opens on this one: Crazyhouse, from that position.
    app.click("local-new");
    app.wait_for("the position to come back", |window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window
            .try_find_by_label("Start from a FEN (optional)")
            .and_then(|input| input.value().map(str::to_string))
            .as_deref()
            == Some("rnb1kbnr/ppp1pppp/8/3q4/8/8/PPPP1PPP/RNBQKBNR[Pp] w KQkq - 0 3")
    });
}

/// A Chess960 game goes to the analysis board too, its castling (king takes rook) included, and
/// the position is played on from there as Chess960.
#[gpui_kit::test]
fn a_chess960_game_can_be_taken_to_the_analysis_board(cx: &mut gpui_kit::TestAppContext) {
    use crate::pages::local::LocalPage;
    let mut app = board(cx);
    app.with_window(|window, cx| {
        let local = crate::shell::view::<LocalPage>(cx).expect("the page");
        local.update(cx, |local, cx| {
            let fen = "1rk4r/pppppppp/8/8/8/8/PPPPPPPP/1RK4R w HBhb - 0 1";
            let setup = kchess_domain::variant::Setup {
                variant: kchess_domain::variant::Variant::Chess960,
                fen: fen.into(),
            };
            local.replace_game(setup, None, window, cx);
        });
    });
    type_moves(&mut app, &["O-O-O", "e5"]);
    app.click("local-analyse");
    app.find("tree-c1b1");
    assert_eq!(app.find("tree-c1b1 e7e5").selected(), Some(true));
}

/// F turns the board, as its flip button does, and the arrows and Home still step the moves.
#[gpui_kit::test]
fn f_flips_the_board(cx: &mut gpui_kit::TestAppContext) {
    let mut app = board(cx);
    type_moves(&mut app, &["e4", "e5"]);
    let before = app.white_at_bottom();
    app.click(("move", 1usize));
    app.press("f");
    assert_eq!(app.white_at_bottom(), !before);
    app.press("home");
    assert!(!app.enabled("skip-back"));
    app.press("f");
    assert_eq!(app.white_at_bottom(), before);
    // The move box still takes a click and the next move.
    app.press("end");
    app.click_label("Enter a chess move in SAN or UCI");
    app.type_text("Nf3");
    app.press("enter");
    app.wait_for_moves(&["e4", "e5", "Nf3"]);
}

/// The mouse wheel over the board steps through the moves, as on the analysis board: up goes
/// back, down goes on.
#[gpui_kit::test]
fn the_wheel_over_the_board_steps_through_the_moves(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let mut app = board(cx);
    type_moves(&mut app, &["e4", "e5"]);
    let wheel = |app: &mut Harness, by: f32| {
        app.with_window(|window, cx| {
            let by = gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(by));
            window.scroll("chess-board", gpui_kit::ScrollDelta::Pixels(by), cx);
        });
        app.cx.run_until_parked();
    };
    wheel(&mut app, 60.);
    wheel(&mut app, 60.);
    assert!(!app.enabled("skip-back"));
    wheel(&mut app, -60.);
    assert!(app.enabled("skip-back"));
    assert!(app.enabled("skip-forward"));
    wheel(&mut app, -60.);
    assert!(!app.enabled("skip-forward"));
}

/// ⌘Z (Ctrl+Z) takes back as the button does once the board has the keys; in the move box it
/// undoes the typing instead.
#[gpui_kit::test]
fn undo_takes_back_outside_the_move_box(cx: &mut gpui_kit::TestAppContext) {
    let mut app = board(cx);
    type_moves(&mut app, &["e4", "e5"]);
    // An empty square takes the keys from the move box.
    app.click_square("a3", true);
    app.press("secondary-z");
    app.wait_for_moves(&["e4"]);
    app.press("secondary-z");
    app.wait_for_moves(&[]);
    app.press("secondary-z");
    assert!(app.moves().is_empty());
}

/// The side to move hears the low-time warning as its clock runs low, before its flag falls.
#[gpui_kit::test]
fn a_low_clock_warns_before_it_runs_out(cx: &mut gpui_kit::TestAppContext) {
    use crate::pages::local::LocalPage;
    use crate::sound::{Played, Sound};
    let mut app = board(cx);
    app.cx.update(|cx| cx.set_global(Played::default()));
    let started = std::time::Instant::now();
    app.with_window(|window, cx| {
        let local = crate::shell::view::<LocalPage>(cx).expect("the page");
        local.update(cx, |local, cx| {
            let setup = kchess_domain::variant::Setup::standard();
            // Three seconds each: the warning comes under two.
            let clock = Some(kchess_domain::games::local::LocalClock::even(
                kchess_domain::games::Clock {
                    minutes: 0.05,
                    increment: 0.,
                },
            ));
            local.replace_game(setup, clock, window, cx);
            local.play("e2e4", cx);
        });
    });
    app.wait_for_in_real_time("the low-time warning", |_, cx| {
        cx.global::<Played>().0.contains(&Sound::LowTime)
    });
    assert!(started.elapsed() < std::time::Duration::from_millis(2_900));
}

/// A dialog a key opened (⌘N here) stands at once, as a command repeated all day should; one a
/// click opened settles in from just above its place. The entrance runs on the test's clock, so
/// it holds still until the test moves the clock.
#[gpui_kit::test]
fn a_dialog_opened_by_a_key_appears_at_once(cx: &mut gpui_kit::TestAppContext) {
    let mut app = board(cx);
    app.cx.update(|cx| cx.set_reduce_motion(false));
    let settle = |app: &mut Harness| {
        app.cx
            .executor()
            .advance_clock(std::time::Duration::from_secs(1));
        app.cx.run_until_parked();
    };

    app.press(if cfg!(target_os = "macos") {
        "cmd-n"
    } else {
        "ctrl-n"
    });
    let opened = app.find("start-local").bounds();
    settle(&mut app);
    assert_eq!(
        app.find("start-local").bounds(),
        opened,
        "at rest when it opened"
    );
    app.click("cancel-local");
    settle(&mut app);
    app.wait_gone("start-local");

    app.click("local-new");
    let opened = app.find("start-local").bounds();
    settle(&mut app);
    let rest = app.find("start-local").bounds();
    assert!(
        rest.origin.y > opened.origin.y && rest.origin.y - opened.origin.y < gpui_kit::px(8.),
        "settles a few pixels down: {opened:?} to {rest:?}"
    );
}

/// The Opera Game: 33 moves, more than the move list has room for.
const OPERA: &str = "e2e4 e7e5 g1f3 d7d6 d2d4 c8g4 d4e5 g4f3 d1f3 d6e5 f1c4 g8f6 f3b3 d8e7 b1c3 c7c6 \
                     c1g5 b7b5 c3b5 c6b5 c4b5 b8d7 e1c1 a8d8 d1d7 d8d7 h1d1 e7e6 b5d7 f6d7 b3b8 \
                     d7b8 d1d8";

/// Whether the move list shows the move at `index` whole, inside its visible bounds.
fn move_in_view(window: &mut gpui_kit::Window, index: usize) -> bool {
    use gpui_kit::test::TestWindowExt as _;
    let (Some(list), Some(cell)) = (
        window.try_find("local-moves"),
        window.try_find(("move", index)),
    ) else {
        return false;
    };
    let (list, cell) = (list.bounds(), cell.bounds());
    list.top() <= cell.top() && cell.bottom() <= list.bottom()
}

/// Each move as it is played comes into view: White's too, which starts a new row. The list
/// followed Black's moves only, leaving White's on the row below the list's edge.
#[gpui_kit::test]
fn each_move_comes_into_view_as_it_is_played(cx: &mut gpui_kit::TestAppContext) {
    use crate::pages::local::LocalPage;
    let mut app = board(cx);
    for (index, uci) in OPERA.split_whitespace().enumerate() {
        app.with_window(|_, cx| {
            let local = crate::shell::view::<LocalPage>(cx).expect("the page");
            local.update(cx, |local, cx| local.play(uci, cx));
        });
        app.wait_for(&format!("move {index} in view"), |window, _| {
            move_in_view(window, index)
        });
    }
}

/// The move list stayed scrolled at move 1 as a long game went on, the board at the last move
/// and the list showing the first ones until scrolled by hand (2026.11.10): it keeps the move on
/// the board in view, the newest as it is played.
#[gpui_kit::test]
fn a_long_games_move_list_keeps_the_newest_move_in_view(cx: &mut gpui_kit::TestAppContext) {
    use crate::pages::local::LocalPage;
    let mut app = board(cx);
    let moves: Vec<&str> = OPERA.split_whitespace().collect();
    app.with_window(|_, cx| {
        let local = crate::shell::view::<LocalPage>(cx).expect("the page");
        local.update(cx, |local, cx| {
            for uci in &moves {
                local.play(uci, cx);
            }
        });
    });
    let last = moves.len() - 1;
    app.wait_for("the last move in view", |window, _| {
        move_in_view(window, last)
    });
    // The list is shorter than the game: the first move has scrolled out of it.
    assert!(app.with_window(|window, _| !move_in_view(window, 0)));
    // Back at the start, the list follows it there.
    app.click("skip-back");
    app.wait_for("the first move in view", |window, _| {
        move_in_view(window, 0)
    });
}
