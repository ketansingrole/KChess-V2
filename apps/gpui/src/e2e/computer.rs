//! Play with computer, against the scripted engine (it always answers `e2e4`, so the computer
//! moves only when it has White).

use super::{Harness, game_sounds, hear_sounds};

/// The page, once its game takes moves: the board shows at once, but moves wait for the engine to
/// be ready. Clicks before that were ignored, and Windows CI, where each test binary's engine
/// starts cold, failed `a_clicked_move_is_played` with no move played now and then.
fn computer(cx: &mut gpui_kit::TestAppContext) -> Harness {
    let mut app = Harness::start(cx);
    app.open("Play with computer");
    app.find("chess-board");
    wait_playable(&mut app);
    app
}

/// Until the page takes moves: the saved game is restored and the engine is ready, which a new
/// game (another variant's engine) waits for again. The page itself is asked, not the move field
/// as last drawn, which can still show the game before.
pub(super) fn wait_playable(app: &mut Harness) {
    app.wait_for("the game to take moves", |_, cx| {
        crate::shell::view::<crate::pages::computer::ComputerPage>(cx)
            .is_some_and(|page| page.read(cx).takes_moves())
    });
}

/// The engine check a new game made counts, not an earlier one answered after it: the restored
/// game's check (another variant, its engine missing) could come last and leave the new game
/// waiting for an engine that was there.
#[gpui_kit::test]
fn an_earlier_engine_check_does_not_stop_a_new_game(cx: &mut gpui_kit::TestAppContext) {
    use crate::pages::computer::ComputerPage;
    let mut app = computer(cx);
    app.cx.update(|cx| {
        let page = crate::shell::view::<ComputerPage>(cx).expect("the page");
        page.update(cx, |page, cx| {
            let (earlier, later) = page.two_engine_checks();
            page.answer_engine_check(later, true, cx);
            page.answer_engine_check(earlier, false, cx);
        });
    });
    app.holds_for_a_while("the game taking moves", |_, cx| {
        crate::shell::view::<ComputerPage>(cx).is_some_and(|page| page.read(cx).takes_moves())
    });
}

#[gpui_kit::test]
fn a_clicked_move_is_played(cx: &mut gpui_kit::TestAppContext) {
    let mut app = computer(cx);
    assert!(!app.enabled("takeback"));
    app.click_square("e2", true);
    app.click_square("e4", true);
    app.wait_for_moves(&["e4"]);
    assert!(app.enabled("takeback"));
}

#[gpui_kit::test]
fn a_dragged_move_is_played(cx: &mut gpui_kit::TestAppContext) {
    let mut app = computer(cx);
    app.drag_square("d2", "d4", true);
    app.wait_for_moves(&["d4"]);
}

#[gpui_kit::test]
fn a_typed_move_is_played(cx: &mut gpui_kit::TestAppContext) {
    let mut app = computer(cx);
    app.click_label("Enter a chess move in SAN or UCI");
    app.type_text("Nf3");
    app.press("enter");
    app.wait_for_moves(&["Nf3"]);
}

/// The board from the keyboard: Tab gives it the keys, Enter picks up the pawn under its cursor,
/// the arrows walk the cursor to e4 and Enter plays the pawn there. A screen reader hears each
/// square's name and whether the pawn can go there.
#[gpui_kit::test]
fn a_move_is_played_from_the_keyboard(cx: &mut gpui_kit::TestAppContext) {
    let mut app = computer(cx);
    app.tab_to_board();
    assert_eq!(app.square_name("e2"), "e2, white pawn");
    assert_eq!(
        app.find(("square", usize::from(shakmaty::Square::E2)))
            .selected(),
        Some(false)
    );
    app.press("enter");
    assert_eq!(
        app.find(("square", usize::from(shakmaty::Square::E2)))
            .selected(),
        Some(true)
    );
    assert_eq!(app.square_name("e4"), "e4, empty, legal move");
    app.press("up");
    app.press("up");
    app.press("enter");
    app.wait_for_moves(&["e4"]);
    assert_eq!(app.square_name("e4"), "e4, white pawn");
    // The board keeps the keys: the arrows still move its cursor, not the game.
    app.press("left");
    assert!(app.enabled("skip-back"));
    // A click gives them back to the page.
    app.click(("move", 0usize));
    app.press("left");
    assert!(!app.enabled("skip-back"));
}

/// After a typed move, a click on the moves gives the arrow keys back to the board: they had
/// stayed with the move box, so ← moved its cursor instead of the game.
#[gpui_kit::test]
fn the_arrows_step_the_moves_after_a_typed_move(cx: &mut gpui_kit::TestAppContext) {
    let mut app = computer(cx);
    app.click_label("Enter a chess move in SAN or UCI");
    app.type_text("Nf3");
    app.press("enter");
    app.wait_for_moves(&["Nf3"]);
    app.click(("move", 0usize));
    app.press("left");
    assert!(!app.enabled("skip-back"));
    app.press("end");
    assert!(app.enabled("skip-back"));
}

/// The Export menu copies the game's PGN and the position shown as a FEN.
#[gpui_kit::test]
fn the_export_menu_copies_the_pgn_and_the_fen(cx: &mut gpui_kit::TestAppContext) {
    let mut app = computer(cx);
    app.click_label("Enter a chess move in SAN or UCI");
    app.type_text("Nf3");
    app.press("enter");
    app.wait_for_moves(&["Nf3"]);
    let copied = |app: &mut Harness, item: &str| {
        app.click("computer-export");
        app.wait_for("the menu", |window, _| {
            use gpui_kit::test::TestQueryExt as _;
            window.try_find_by_label(item).is_some()
        });
        app.click_label(item);
        app.cx.read_from_clipboard().and_then(|item| item.text())
    };
    let pgn = copied(&mut app, "Copy PGN").expect("a copied PGN");
    assert!(pgn.contains("1. Nf3"), "{pgn}");
    assert_eq!(
        copied(&mut app, "Copy FEN").as_deref(),
        Some("rnbqkbnr/pppppppp/8/8/8/5N2/PPPPPPPP/RNBQKB1R b KQkq - 1 1")
    );
}

/// Copy outside a text field copies the game's PGN here too, as on the other boards.
#[gpui_kit::test]
fn copy_copies_the_game(cx: &mut gpui_kit::TestAppContext) {
    let mut app = computer(cx);
    app.click_label("Enter a chess move in SAN or UCI");
    app.type_text("Nf3");
    app.press("enter");
    app.wait_for_moves(&["Nf3"]);
    app.click("chess-board");
    app.cx
        .write_to_clipboard(gpui_kit::ClipboardItem::new_string("kept".into()));
    app.press("secondary-c");
    app.tick();
    let pgn = app
        .cx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .unwrap_or_default();
    assert!(pgn.contains("1. Nf3"), "{pgn}");
}

#[gpui_kit::test]
fn an_illegal_move_is_not_played(cx: &mut gpui_kit::TestAppContext) {
    let mut app = computer(cx);
    app.click_square("e2", true);
    app.click_square("e5", true);
    app.with_window(|_, _| {});
    assert!(app.moves().is_empty());
}

#[gpui_kit::test]
fn the_computer_moves_first_when_you_switch_to_black(cx: &mut gpui_kit::TestAppContext) {
    let mut app = computer(cx);
    app.click("flip");
    app.wait_for_moves(&["e4"]);
    // Black at the bottom now.
    app.click_square("e7", false);
    app.click_square("e5", false);
    app.wait_for_moves(&["e4", "e5"]);
}

#[gpui_kit::test]
fn take_back_undoes_your_move(cx: &mut gpui_kit::TestAppContext) {
    let mut app = computer(cx);
    app.click_square("e2", true);
    app.click_square("e4", true);
    app.wait_for_moves(&["e4"]);
    app.click("takeback");
    app.wait_for_moves(&[]);
    assert!(!app.enabled("takeback"));
}

#[gpui_kit::test]
fn resigning_asks_first_then_ends_the_game(cx: &mut gpui_kit::TestAppContext) {
    let mut app = computer(cx);
    app.click_square("e2", true);
    app.click_square("e4", true);
    app.wait_for_moves(&["e4"]);

    app.click("resign");
    app.click("cancel");
    assert!(app.shows("resign"), "cancelling kept the game going");

    app.click("resign");
    app.click("ok");
    let status = app.status();
    assert!(!status.is_empty(), "the result is shown");
    assert!(!app.shows("resign"), "a finished game cannot be resigned");
}

/// The game's commands said aloud: “take back” takes your move back, and “resign” asks first,
/// as its button does, then ends the game on “confirm”.
#[gpui_kit::test]
fn commands_said_aloud_take_back_and_resign(cx: &mut gpui_kit::TestAppContext) {
    use crate::pages::computer::ComputerPage;
    let mut app = computer(cx);
    let page = app.with_window(|_, cx| crate::shell::view::<ComputerPage>(cx).expect("the page"));
    let say = |app: &mut Harness, text: &str| {
        app.with_window(|window, cx| {
            page.update(cx, |page, cx| page.hear_for_test(text, window, cx))
        });
    };
    app.click_square("e2", true);
    app.click_square("e4", true);
    app.wait_for_moves(&["e4"]);
    say(&mut app, "take back");
    app.wait_for_moves(&[]);

    app.click_square("d2", true);
    app.click_square("d4", true);
    app.wait_for_moves(&["d4"]);
    say(&mut app, "resign");
    app.find("cancel");
    say(&mut app, "cancel");
    app.wait_gone("cancel");
    assert!(app.shows("resign"), "cancelling kept the game going");
    say(&mut app, "resign");
    app.find("cancel");
    say(&mut app, "confirm");
    app.wait_gone("resign");
    assert!(!app.status().is_empty(), "the result is shown");
}

#[gpui_kit::test]
fn new_game_asks_first_then_clears_the_board(cx: &mut gpui_kit::TestAppContext) {
    let mut app = computer(cx);
    app.click_square("e2", true);
    app.click_square("e4", true);
    app.wait_for_moves(&["e4"]);
    app.click("new-game");
    app.click("ok");
    app.wait_for_moves(&[]);
}

/// Quick Pick shows ⌘C and ⌘N beside the commands they run here.
#[gpui_kit::test]
fn quick_pick_shows_the_copy_and_new_keys(cx: &mut gpui_kit::TestAppContext) {
    let mut app = computer(cx);
    app.click_square("e2", true);
    app.click_square("e4", true);
    app.wait_for_moves(&["e4"]);
    let keys = app.cx.update(|cx| crate::palette::page_command_keys(cx));
    let key = |id: &str| {
        keys.iter()
            .find(|(command, _)| command == id)
            .map(|(_, keys)| keys.as_str())
    };
    let (copy, new) = if cfg!(target_os = "macos") {
        ("⌘ C", "⌘ N")
    } else {
        ("Ctrl C", "Ctrl N")
    };
    assert_eq!(key("computer:copy-pgn"), Some(copy), "{keys:?}");
    assert_eq!(key("computer:new-game"), Some(new), "{keys:?}");
}

/// ⌘N asks the same as New game does.
#[gpui_kit::test]
fn the_new_key_asks_first_then_clears_the_board(cx: &mut gpui_kit::TestAppContext) {
    let mut app = computer(cx);
    app.click_square("e2", true);
    app.click_square("e4", true);
    app.wait_for_moves(&["e4"]);
    app.press("secondary-n");
    app.click("ok");
    app.wait_for_moves(&[]);
}

#[gpui_kit::test]
fn moves_can_be_stepped_through(cx: &mut gpui_kit::TestAppContext) {
    let mut app = computer(cx);
    app.click("flip");
    app.wait_for_moves(&["e4"]);
    app.click_square("e7", false);
    app.click_square("e5", false);
    app.wait_for_moves(&["e4", "e5"]);
    assert!(!app.enabled("chevron-right"));
    app.click("skip-back");
    assert!(!app.enabled("skip-back"));
    assert_eq!(app.find(("move", 0usize)).selected(), Some(false));
    app.click("chevron-right");
    assert_eq!(app.find(("move", 0usize)).selected(), Some(true));
    app.click("skip-forward");
    assert_eq!(app.find(("move", 1usize)).selected(), Some(true));
}

#[gpui_kit::test]
fn an_unfinished_game_is_kept_when_the_app_restarts(cx: &mut gpui_kit::TestAppContext) {
    let mut app = computer(cx);
    app.click("flip");
    app.wait_for_moves(&["e4"]);
    app.click_square("e7", false);
    app.click_square("e5", false);
    app.wait_for_moves(&["e4", "e5"]);
    let mut app = app.restart();
    app.open("Play with computer");
    app.wait_for_moves(&["e4", "e5"]);
}

/// A position whose king and rooks castle from unusual squares is played on as Chess960: its
/// castling is king takes rook, and the game is analysable.
#[gpui_kit::test]
fn a_chess960_position_is_played_from_the_analysis_board(cx: &mut gpui_kit::TestAppContext) {
    let mut app = computer(cx);
    app.with_window(|window, cx| {
        kchess_ui_nav::link::follow(
            kchess_ui_nav::link::Link::PlayComputerFrom(crate::game::setup_from_fen(
                "1rk4r/pppppppp/8/8/8/8/PPPPPPPP/1RK4R w HBhb - 0 1",
            )),
            window,
            cx,
        )
    });
    app.wait_for_moves(&[]);
    // Under a loaded full run the move was once typed before the new game took moves, and lost.
    wait_playable(&mut app);
    app.click_label("Enter a chess move in SAN or UCI");
    app.type_text("O-O-O");
    app.press("enter");
    app.wait_for_moves(&["O-O-O"]);
    let variant = app.cx.update(|cx| {
        crate::shell::view::<crate::pages::computer::ComputerPage>(cx)
            .map(|page| page.read(cx).setup_variant())
    });
    assert_eq!(variant, Some(kchess_domain::variant::Variant::Chess960));
}

/// Until the saved game is restored the board takes no move: on a slow profile (Windows CI) the
/// restore once landed between a player's two clicks and dropped the move.
#[gpui_kit::test]
fn no_move_is_taken_before_the_saved_game_is_restored(cx: &mut gpui_kit::TestAppContext) {
    let mut app = computer(cx);
    app.cx.update(|cx| {
        let page =
            crate::shell::view::<crate::pages::computer::ComputerPage>(cx).expect("the page");
        page.update(cx, |page, _| {
            crate::game::session::Resumes::saver(page).forget()
        });
    });
    app.click_square("e2", true);
    app.click_square("e4", true);
    assert_eq!(app.moves(), Vec::<String>::new());
    // The read answers, as a real one does: quitting waits for it to save what came before.
    app.with_window(|window, cx| {
        let page =
            crate::shell::view::<crate::pages::computer::ComputerPage>(cx).expect("the page");
        page.update(cx, |page, cx| {
            crate::game::session::SessionSaver::answer(page, window, cx)
        });
    });
}

/// Once the game is over, Quick Pick reviews it on the analysis board, as the banner's button does.
#[gpui_kit::test]
fn a_finished_game_is_reviewed_from_quick_pick(cx: &mut gpui_kit::TestAppContext) {
    let mut app = computer(cx);
    app.click_square("e2", true);
    app.click_square("e4", true);
    app.wait_for_moves(&["e4"]);
    app.click("resign");
    app.click("ok");
    app.find("review-game");
    super::palette::wait_until_closed(&mut app);
    app.press("secondary-k");
    app.type_text(">Review game");
    super::palette::wait_for_first(&mut app, "Review game");
    app.press("enter");
    app.wait_for_page(crate::pages::Page::Analysis);
}

/// A variant game starts from a FEN read by that variant's rules (a Crazyhouse position with
/// its pockets), and a FEN it refuses keeps the game from starting.
#[gpui_kit::test]
fn game_options_start_a_variant_from_a_position(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::test::TestQueryExt as _;
    let mut app = computer(cx);
    app.click("game-options");
    app.click(("start", 2usize));
    let mut last = None;
    app.wait_for("the variant choice to stop moving", |window, _| {
        let bounds = window
            .try_find_by_label("Variant")
            .map(|select| select.bounds());
        let still = bounds.is_some() && bounds == last;
        last = bounds;
        still
    });
    app.click_label("Choose a variant");
    // Crazyhouse is the last of the seven Fairy-Stockfish plays.
    for _ in 0..6 {
        app.press("down");
    }
    app.press("enter");
    let fen = "rnb1kbnr/ppp1pppp/8/3q4/8/8/PPPP1PPP/RNBQKBNR[Pp] w KQkq - 0 3";
    app.click_label("Start from a FEN (optional)");
    app.type_text("not-a-fen");
    assert!(!app.enabled("start-game"));
    app.press("secondary-a");
    app.type_text(fen);
    app.click("start-game");
    app.wait_gone("start-game");
    let setup = app.cx.update(|cx| {
        crate::shell::view::<crate::pages::computer::ComputerPage>(cx).map(|page| {
            let page = page.read(cx);
            (page.setup_variant(), page.setup_fen())
        })
    });
    assert_eq!(
        setup,
        Some((kchess_domain::variant::Variant::Crazyhouse, fen.to_string()))
    );

    // The dialog opens with that position; another variant, which refuses it, clears it.
    app.click("game-options");
    let typed = |app: &mut Harness| {
        app.with_window(|window, _| {
            window
                .try_find_by_label("Start from a FEN (optional)")
                .and_then(|input| input.value().map(str::to_string))
        })
    };
    let variant = |window: &mut gpui_kit::Window| {
        window
            .try_find_by_label("Choose a variant")
            .and_then(|select| select.value().map(str::to_string))
    };
    app.wait_for("the dialog", |window, _| {
        variant(window).as_deref() == Some("Crazyhouse")
    });
    assert_eq!(typed(&mut app).as_deref(), Some(fen));
    app.click_label("Choose a variant");
    // Horde is two above Crazyhouse.
    app.press("up");
    app.press("up");
    app.press("enter");
    app.wait_for("the Horde start", |window, _| {
        variant(window).as_deref() == Some("Horde")
    });
    assert!(typed(&mut app).is_none_or(|value| value.is_empty()));
    assert!(app.enabled("start-game"));
}

/// The side picked in Game options is the one you play, and the dialog opens on it again.
#[gpui_kit::test]
fn game_options_play_the_side_picked(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::test::TestQueryExt as _;
    let side = |window: &mut gpui_kit::Window| {
        window
            .try_find_by_label("You play")
            .and_then(|select| select.value().map(str::to_string))
    };
    let mut app = computer(cx);
    app.click("game-options");
    app.wait_for("the dialog on White", |window, _| {
        side(window).as_deref() == Some("White")
    });
    app.click_label("You play");
    app.press("down");
    app.press("enter");
    app.wait_for("Black picked", |window, _| {
        side(window).as_deref() == Some("Black")
    });
    app.click("start-game");
    app.wait_gone("start-game");
    // The computer, White, moves first.
    app.wait_for_moves(&["e4"]);
    app.click("game-options");
    app.wait_for("the dialog on Black", |window, _| {
        side(window).as_deref() == Some("Black")
    });
}

/// The clock picked in Game options is the game's clock, and the dialog opens on it again.
#[gpui_kit::test]
fn game_options_play_the_clock_picked(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::test::TestQueryExt as _;
    let clock = |window: &mut gpui_kit::Window| {
        window
            .try_find_by_label("Clock")
            .and_then(|select| select.value().map(str::to_string))
    };
    let mut app = computer(cx);
    app.click("game-options");
    app.wait_for("the dialog with no clock", |window, _| {
        clock(window).as_deref() == Some("∞")
    });
    app.click_label("Clock");
    app.press("down");
    app.press("enter");
    app.wait_for("3+2 picked", |window, _| {
        clock(window).as_deref() == Some("3+2")
    });
    app.click("start-game");
    app.wait_gone("start-game");
    app.click("game-options");
    app.wait_for("the dialog on 3+2", |window, _| {
        clock(window).as_deref() == Some("3+2")
    });
}

/// Game options start a game in another variant, which the engine plays by its rules: the
/// variant's start, and the computer's move from it.
#[gpui_kit::test]
fn game_options_start_a_variant_game(cx: &mut gpui_kit::TestAppContext) {
    let mut app = computer(cx);
    app.click("game-options");
    app.click(("start", 2usize));
    app.click("start-game");
    app.wait_gone("start-game");
    let variant = |app: &mut Harness| {
        app.cx.update(|cx| {
            crate::shell::view::<crate::pages::computer::ComputerPage>(cx)
                .map(|page| page.read(cx).setup_variant())
        })
    };
    // The first variant listed after standard chess and Chess960.
    assert_eq!(
        variant(&mut app),
        Some(kchess_domain::variant::Variant::KingOfTheHill)
    );
    // The scripted engine answers e2e4, which King of the Hill's rules allow from its start.
    app.click("flip");
    app.wait_for_moves(&["e4"]);

    // A Crazyhouse start (its FEN has pockets, which standard rules refuse) is searched in
    // Crazyhouse: the computer, White, moves.
    app.with_window(|window, cx| {
        let page =
            crate::shell::view::<crate::pages::computer::ComputerPage>(cx).expect("the page");
        page.update(cx, |page, cx| {
            page.start_from(
                kchess_domain::variant::Setup {
                    variant: kchess_domain::variant::Variant::Crazyhouse,
                    fen: "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR[] w KQkq - 0 1".into(),
                },
                shakmaty::Color::Black,
                window,
                cx,
            )
        });
    });
    // Starting over asks first.
    app.click("ok");
    app.wait_for_moves(&["e4"]);
    assert_eq!(
        variant(&mut app),
        Some(kchess_domain::variant::Variant::Crazyhouse)
    );
    // The unfinished Crazyhouse game is kept (it once could not be saved).
    let mut app = app.restart();
    app.open("Play with computer");
    app.wait_for_moves(&["e4"]);
    assert_eq!(
        variant(&mut app),
        Some(kchess_domain::variant::Variant::Crazyhouse)
    );
    // The dialog opens on the variant game being played.
    app.click("game-options");
    assert_eq!(app.find(("start", 2usize)).selected(), Some(true));
}

/// ⌘Z (Ctrl+Z) takes back as the button does, once the page has the keys.
#[gpui_kit::test]
fn undo_takes_back(cx: &mut gpui_kit::TestAppContext) {
    let mut app = computer(cx);
    app.click_square("e2", true);
    app.click_square("e4", true);
    app.wait_for_moves(&["e4"]);
    app.press("secondary-z");
    app.wait_for_moves(&[]);
}

/// Picked as the Opponent, a player whose games were downloaded plays their own moves in the
/// opening, as often as they played each, and Stockfish takes their strength for the rest: the
/// scripted engine only ever answers `e2e4`, so Black's reply can only be theirs.
#[gpui_kit::test]
fn a_downloaded_player_plays_their_own_openings(cx: &mut gpui_kit::TestAppContext) {
    use super::fake_lichess::SCOUTED;
    use gpui_kit::test::TestQueryExt as _;
    let value = |window: &mut gpui_kit::Window, label: &str| {
        window
            .try_find_by_label(label)
            .and_then(|select| select.value().map(str::to_string))
    };
    let mut app = Harness::start(cx);
    app.open("Game database");
    super::database::add_games(&mut app, "Player's games…");
    app.fill_in_dialog("Username", SCOUTED);
    app.click("player-download");
    app.wait_for_app("their games", |cx| {
        cx.global::<kchess_ui_board::game_db::GameDbHandle>()
            .0
            .read(cx)
            .databases(cx)
            .iter()
            .any(|info| info.source == kchess_contracts::types::DatabaseSource::Player)
    });
    app.open("Play with computer");
    app.find("chess-board");
    wait_playable(&mut app);
    app.click("game-options");
    app.wait_for("Stockfish as the opponent", |window, _| {
        value(window, "Opponent").as_deref() == Some("Stockfish")
    });
    // Listed after Stockfish and the rating bands.
    app.click_label("Opponent");
    for _ in 0..=kchess_domain::games::human::BANDS.len() {
        app.press("down");
    }
    app.press("enter");
    app.wait_for("their games picked", |window, _| {
        value(window, "Opponent").as_deref() == Some("Scouted_Player · Lichess")
    });
    // Rated 2210 in their games: the nearest strength offered is the FIDE Master's ~2300.
    app.wait_for("their strength", |window, _| {
        value(window, "Stockfish strength").is_some_and(|level| level.contains("2300"))
    });
    app.click("start-game");
    app.wait_gone("start-game");
    wait_playable(&mut app);
    app.drag_square("d2", "d4", true);
    app.wait_for_moves(&["d4", "Nf6"]);
    app.wait_for("their name and openings", |_, cx| {
        crate::shell::view::<crate::pages::computer::ComputerPage>(cx).is_some_and(|page| {
            let page = page.read(cx);
            page.opponent_name() == SCOUTED && page.out_of_their_games() == Some(false)
        })
    });
    // Past their games, the engine plays: it has no move for Black, so the games ran out.
    app.drag_square("c2", "c4", true);
    app.wait_for("out of their games", |_, cx| {
        crate::shell::view::<crate::pages::computer::ComputerPage>(cx)
            .is_some_and(|page| page.read(cx).out_of_their_games() == Some(true))
    });
}

/// Picked as the Opponent, "Players rated 1600" plays the moves people of that rating played
/// (the explorer's, asked for their band) at no Stockfish strength: the scripted engine only ever
/// answers `e2e4`, so Black's 1... d5 can only be theirs. The game resumes against them.
#[gpui_kit::test]
fn people_of_a_rating_play_the_moves_they_play(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::test::TestQueryExt as _;
    use kchess_domain::games::computer::Opponent;
    let value = |window: &mut gpui_kit::Window, label: &str| {
        window
            .try_find_by_label(label)
            .and_then(|select| select.value().map(str::to_string))
    };
    let opponent = |app: &mut Harness| {
        app.cx.update(|cx| {
            crate::shell::view::<crate::pages::computer::ComputerPage>(cx)
                .map(|page| page.read(cx).opponent())
        })
    };
    let (mut app, _lichess) = Harness::signed_in(cx, false);
    app.open("Play with computer");
    app.find("chess-board");
    wait_playable(&mut app);
    app.click("game-options");
    app.wait_for("Stockfish as the opponent", |window, _| {
        value(window, "Opponent").as_deref() == Some("Stockfish")
    });
    // 1000, 1200, 1400, 1600.
    app.click_label("Opponent");
    for _ in 0..4 {
        app.press("down");
    }
    app.press("enter");
    app.wait_for("the band picked", |window, _| {
        value(window, "Opponent").as_deref() == Some("Players rated 1600")
    });
    app.wait_for("no Stockfish strength", |window, _| {
        window.try_find_by_label("Stockfish strength").is_none()
    });
    app.click("start-game");
    app.wait_gone("start-game");
    wait_playable(&mut app);
    assert_eq!(opponent(&mut app), Some(Opponent::People(1600)));
    app.drag_square("d2", "d4", true);
    app.wait_for_moves(&["d4", "d5"]);
    app.wait_for("their name", |_, cx| {
        crate::shell::view::<crate::pages::computer::ComputerPage>(cx).is_some_and(|page| {
            let page = page.read(cx);
            page.opponent_name() == "Players rated 1600" && page.out_of_their_games().is_none()
        })
    });
    // The saved game keeps them.
    let mut app = app.restart();
    app.open("Play with computer");
    app.wait_for_moves(&["d4", "d5"]);
    assert_eq!(opponent(&mut app), Some(Opponent::People(1600)));
    app.click("game-options");
    app.wait_for("the dialog opens on them", |window, _| {
        value(window, "Opponent").as_deref() == Some("Players rated 1600")
    });
}

/// A game against the computer you resign sounds as a loss, once; opened again after a restart,
/// the finished game stays quiet.
#[gpui_kit::test]
fn a_resigned_game_sounds_as_a_loss_once(cx: &mut gpui_kit::TestAppContext) {
    use crate::sound::Sound;
    let mut app = computer(cx);
    hear_sounds(&mut app);
    app.click_square("e2", true);
    app.click_square("e4", true);
    app.wait_for_moves(&["e4"]);
    app.click("resign");
    app.click("ok");
    app.wait_gone("resign");
    assert_eq!(game_sounds(&mut app), [Sound::Defeat]);

    let mut app = app.restart();
    hear_sounds(&mut app);
    app.open("Play with computer");
    app.wait_for_moves(&["e4"]);
    app.click("flip");
    assert_eq!(game_sounds(&mut app), []);
}
