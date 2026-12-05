//! Play with computer in the whole app, against the scripted engine (it always answers `e2e4`, so
//! the computer moves only when it has White): the app's keys, Quick Pick, a restart, the game
//! databases and Lichess. The page on its own is tested in its crate
//! (`crates/kchess-page-computer/src/tests.rs`).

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
