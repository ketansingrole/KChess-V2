//! Over the board: two players at one board, and the chess clock.

use super::Harness;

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

const SCHOLARS_MATE: [&str; 7] = ["e4", "e5", "Qh5", "Nc6", "Bc4", "Nf6", "Qxf7#"];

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
    // Left on Home, the next start opens there, with the page not shown.
    app.open("Home");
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

/// The next start opens on the page left, its game on the board; Settings is not where the
/// person was, so it opens on the page under it.
#[gpui_kit::test]
fn a_start_opens_on_the_page_left(cx: &mut gpui_kit::TestAppContext) {
    let mut app = board(cx);
    type_moves(&mut app, &["e4", "c5"]);
    app.click("settings");
    app.wait_for_page(crate::pages::Page::Settings);
    let mut app = app.restart();
    app.wait_for_page(crate::pages::Page::Local);
    app.wait_for_moves(&["e4", "c5"]);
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
