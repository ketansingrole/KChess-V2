//! Practice, offline: the board-vision drills and the trainers that need no account.

use super::Harness;
use crate::game::puzzle::PuzzleStatus;
use crate::pages::Page;

fn practice(cx: &mut gpui_kit::TestAppContext) -> Harness {
    let mut app = Harness::start(cx);
    app.open("Practice");
    app
}

/// Open a tab of the page.
pub(super) fn tab(app: &mut Harness, tab: crate::pages::practice::Tab) {
    app.click(super::tab("practice-tabs", tab));
    assert_eq!(
        app.find(super::tab("practice-tabs", tab)).selected(),
        Some(true)
    );
}

/// Wait until the element's accessible label is `label`.
fn wait_for_label(app: &mut Harness, id: &'static str, label: &str) {
    use gpui_kit::test::TestWindowExt as _;
    app.wait_for(&format!("{id} to read {label:?}"), |window, _| {
        window
            .try_find(id)
            .is_some_and(|element| element.label() == Some(label))
    });
}

/// Scroll `list` until `id` is in view.
pub(super) fn reveal(app: &mut Harness, list: &'static str, id: &'static str) {
    use gpui_kit::test::TestWindowExt as _;
    for _ in 0..30 {
        if app.shows(id) {
            return;
        }
        app.with_window(|window, cx| {
            let by = gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(-300.));
            window.scroll(list, gpui_kit::ScrollDelta::Pixels(by), cx);
        });
    }
    app.find(id);
}

/// The fixture tablebases (KQ vs K and KR vs K) in `profile`, where the core finds them.
pub(super) fn with_tablebases(profile: &std::path::Path) {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/kchess-core-store/src/tablebase/fixtures");
    let folder = profile.join("tablebases");
    std::fs::create_dir_all(&folder).expect("the folder");
    for name in ["KQvK.rtbw", "KQvK.rtbz", "KRvK.rtbw", "KRvK.rtbz"] {
        std::fs::copy(fixtures.join(name), folder.join(name)).expect("a table");
    }
}

/// Practice → Endgames → Your endgames: with the tablebases on disk, the KR vs K your game drew
/// by leaving the rook to be taken is a drill from the position before that move, with White,
/// to win; the game that kept the rook safe is not one.
#[gpui_kit::test]
fn your_endgames_replay_what_your_games_let_slip(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start_with(cx, with_tablebases);
    let fen = "8/8/8/8/8/8/1k6/R3K3 w - - 0 1";
    for (id, moves) in [("slip", &["a1a2", "b2a2"][..]), ("safe", &["a1a8"][..])] {
        let game = serde_json::json!({
            "id": id, "source": "computer", "startedAt": 1_761_091_200_000_i64,
            "updatedAt": 1_761_091_260_000_i64, "white": "You", "black": "Stockfish",
            "result": "1/2-1/2", "reason": "Insufficient material", "timeControl": "-",
            "finished": true, "setup": { "variant": "standard", "fen": fen }, "moves": moves,
        });
        app.request(kchess_contracts::calls::SaveArchivedGame {
            game: kchess_contracts::check::ArchivedGame(game),
        });
    }
    app.wait_for_app("Your games", |cx| {
        cx.global::<kchess_ui_data::game_db::GameDbHandle>()
            .0
            .read(cx)
            .databases(cx)
            .iter()
            .any(|database| database.source == kchess_contracts::types::DatabaseSource::Own)
    });
    app.open("Practice");
    tab(&mut app, crate::pages::practice::Tab::Endgames);
    reveal(&mut app, "endgame-courses", "card-yours");
    assert_eq!(app.find("card-yours").label(), Some("Your endgames"));
    app.click("card-yours");
    app.find("drill-hint");
    let drill = app.with_window(|_, cx| {
        crate::shell::view::<crate::pages::practice::PracticePage>(cx)
            .and_then(|page| page.read(cx).endgame_drills(cx))
            .expect("the drills")
            .read(cx)
            .drill()
            .clone()
    });
    assert_eq!(
        (
            drill.title.as_str(),
            drill.fen.as_str(),
            kchess_domain::color::name(drill.player),
            drill.goal.as_str()
        ),
        ("KR vs K", fen, "white", "win")
    );
    assert_eq!(
        drill.idea,
        "Against Stockfish you played 1. Ra2+ here, which only draws."
    );
    // Only the game that let it slip.
    assert_eq!(
        app.find(format!("training-{}", drill.id)).label(),
        Some("KR vs K")
    );
    app.click("drills-back");
    app.find("endgame-courses");
}

/// Start guessing `pgn` as White, pasted in.
pub(super) fn guess_game(app: &mut Harness, pgn: &str) {
    tab(app, crate::pages::practice::Tab::Guess);
    app.click_label("Game PGN");
    app.type_text(pgn);
    app.click("guess-start");
    app.find("chess-board");
}

/// A guess made before the core says whether the engine is installed waits for that answer and is
/// then judged by the engine. It was judged at once as if there were no engine: Windows CI showed
/// `d5` where the engine marks `d5?!` (2026-11-10, `a_game_opened_for_guessing_starts_as_its_side`).
#[gpui_kit::test]
fn a_guess_before_the_engine_answers_waits_for_it(cx: &mut gpui_kit::TestAppContext) {
    let mut app = practice(cx);
    tab(&mut app, crate::pages::practice::Tab::Guess);
    let guess = app
        .cx
        .update(|cx| crate::shell::view::<crate::pages::practice::PracticePage>(cx))
        .and_then(|practice| app.cx.update(|cx| practice.read(cx).guess()))
        .expect("the Guess the move tab");
    app.wait_for("the engine's status", |_, cx| {
        guess.update(cx, |guess, _| guess.engine_status_known(false))
    });
    // The core's answer not in yet, as on a busy runner.
    app.cx
        .update(|cx| guess.update(cx, |guess, _| guess.engine_status_known(true)));
    app.with_window(|window, cx| {
        crate::pages::practice::guess_moves(
            "1. d4 d5 2. c4 *",
            Some(shakmaty::Color::Black),
            window,
            cx,
        )
    });
    app.wait_for_moves(&["d4"]);
    app.drag_square("d7", "d5", false);
    assert_eq!(app.moves(), ["d4"], "the guess waits for the engine");

    app.cx
        .update(|cx| guess.update(cx, |guess, cx| guess.answer_engine_status(true, cx)));
    app.wait_for_moves(&["d4", "d5?!", "c4"]);
}

