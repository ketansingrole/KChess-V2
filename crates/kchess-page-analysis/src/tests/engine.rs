//! The engine panel: the search the board asks for, its lines shown and played, the engine
//! turned off and on, Stockfish missing, a failed search, the threat and Lichess's cloud
//! evaluation.

use kchess_contracts::CoreEvent;
use kchess_contracts::calls;
use kchess_contracts::types::{AnalysisReason, AnalysisUpdate, CloudEval, CloudLine, EngineLine};

use super::{Board, open, open_board, stockfish};

/// A line scored `cp` for White.
fn line(rank: u32, cp: f64, pv: &[&str]) -> EngineLine {
    EngineLine {
        rank,
        depth: 20.,
        cp: Some(cp),
        mate: None,
        pv: pv.iter().map(|uci| (*uci).to_string()).collect(),
    }
}

/// The engine answers the board's search with `lines`, `done` or still searching.
fn answer(board: &mut Board, lines: Vec<EngineLine>, done: bool, error: Option<&str>) {
    let (client, _) = board.read(|page| page.engine_search());
    let (fen, context) = board.read(|page| page.engine_target());
    let update = AnalysisUpdate {
        id: 100,
        fen,
        depth: 20.,
        nps: None,
        lines,
        done,
        context,
        client_id: client.map(|client| client as i64),
        reason: done.then_some(AnalysisReason::Completed),
        engine: "stockfish".into(),
        error: error.map(str::to_string),
    };
    board.core_event(CoreEvent::Analysis(update));
}

/// The board asks for the position shown; the lines found are shown, and a move of one pressed
/// plays the line to it.
#[gpui_kit::test]
fn the_engines_lines_are_shown_and_played(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    let asked = board.script.calls::<calls::StartAnalysis>();
    let request = &asked.last().expect("a search")[0];
    assert_eq!(request["fen"], crate::game::STANDARD_FEN);
    assert_eq!(request["lines"], 3, "three lines unless chosen");
    answer(
        &mut board,
        vec![
            line(1, 30., &["e2e4", "e7e5", "g1f3"]),
            line(2, 20., &["d2d4", "d7d5"]),
        ],
        true,
        None,
    );
    assert_eq!(
        board.read_with(|page, cx| page.engine_text(cx)),
        "Depth 20/26"
    );
    assert!(board.shows("pv-1-1"), "the second line, to its second move");
    assert!(!board.shows("pv-1-2"));
    board.click("pv-0-1");
    assert_eq!(board.san(), "e5", "played to the move pressed");
    let asked = board.script.calls::<calls::StartAnalysis>();
    let after = &asked.last().expect("a search")[0];
    assert_eq!(after["moves"], serde_json::json!(["e2e4", "e7e5"]));
    board.click("analysis-start");
    answer(
        &mut board,
        vec![line(1, 25., &["d2d4", "d7d5"])],
        true,
        None,
    );
    board.click("pv-0-0");
    assert_eq!(board.san(), "d4", "the line's first move");
}

/// Space plays the engine's best move; while the threat is shown (X) it is the other side's, and
/// is not played.
#[gpui_kit::test]
fn space_plays_the_best_move_but_not_the_threat(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    board.on_page(|page, window, cx| window.focus(&page.focus, cx));
    answer(
        &mut board,
        vec![line(1, 30., &["e2e4", "e7e5"])],
        true,
        None,
    );
    board.press("space");
    assert_eq!(board.san(), "e4");
    board.press("x");
    assert!(board.read(|page| page.threat));
    let status = board.read_with(|page, cx| page.engine_text(cx));
    assert!(status.starts_with("Threat"), "{status}");
    answer(&mut board, vec![line(1, 30., &["d2d4"])], true, None);
    board.press("space");
    assert_eq!(board.san(), "e4", "the threat's move is not played");
    board.press("x");
    assert!(!board.read(|page| page.threat));
}

/// The engine switch turns analysis off, which releases the engine, and on again, which searches
/// again; the choice is kept.
#[gpui_kit::test]
fn the_engine_switch_turns_analysis_off_and_on(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    let started = board.script.count::<calls::StartAnalysis>();
    board.click("engine-on");
    assert_eq!(
        board.read_with(|page, cx| page.engine_text(cx)),
        "Engine off"
    );
    let stops = board.script.calls::<calls::StopAnalysis>();
    assert_eq!(
        stops.last().expect("a stop")[0],
        true,
        "the engine released"
    );
    let kept = board.read_with(|_, cx| crate::prefs::get(cx).analysis_engine);
    assert_eq!(kept, Some(false), "kept for next time");
    board.click("engine-on");
    assert!(board.script.count::<calls::StartAnalysis>() > started);
    assert_ne!(
        board.read_with(|page, cx| page.engine_text(cx)),
        "Engine off"
    );
}

/// Without Stockfish the panel says so and links to where it is set up; nothing is searched.
#[gpui_kit::test]
fn without_stockfish_the_panel_says_where_to_set_it_up(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open_board(cx, Default::default(), |script| {
        script.answer::<calls::EngineStatus>(stockfish(false));
    });
    assert_eq!(
        board.read_with(|page, cx| page.engine_text(cx)),
        "Stockfish isn't set up"
    );
    assert_eq!(board.script.count::<calls::StartAnalysis>(), 0);
    assert_eq!(board.disabled("engine-on"), Some(true));
    board.click("engine-setup-choose");
    assert!(
        board.opened().contains(&"Settings:Engine".to_string()),
        "{:?}",
        board.opened()
    );
}

/// A search that failed says why in the panel's status.
#[gpui_kit::test]
fn a_failed_search_says_why(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    answer(
        &mut board,
        Vec::new(),
        true,
        Some("The engine stopped responding"),
    );
    assert_eq!(
        board.read_with(|page, cx| page.engine_text(cx)),
        "The engine stopped responding"
    );
    assert!(!board.shows("pv-0-0"), "no line");
}

/// A finished game's last position has nothing to search: the panel says how it ended.
#[gpui_kit::test]
fn a_finished_game_is_not_searched(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    board.load("1. f3 e5 2. g4 Qh4# 0-1");
    let started = board.script.count::<calls::StartAnalysis>();
    board.click("analysis-end");
    assert_eq!(board.script.count::<calls::StartAnalysis>(), started);
    let status = board.read_with(|page, cx| page.engine_text(cx));
    assert!(status.contains("mate"), "{status}");
}

/// Lichess's cloud evaluation, turned on in the engine's settings, is asked for the position
/// shown once it settles; its best move is offered to play, and a lookup that failed says why.
#[gpui_kit::test]
fn the_cloud_evaluation_is_asked_for_and_played(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    let cloud = CloudEval {
        fen: crate::game::STANDARD_FEN.into(),
        depth: 40,
        knodes: 85_400,
        lines: vec![CloudLine {
            rank: 1,
            depth: 40,
            cp: Some(25),
            mate: None,
            pv: vec!["d2d4".into(), "d7d5".into()],
        }],
    };
    board.script.answer::<calls::CloudEval>(Some(cloud));
    board.click("engine-settings-button");
    board.click("cloud");
    board.wait(std::time::Duration::from_secs(1));
    let asked = board.script.calls::<calls::CloudEval>();
    assert_eq!(asked.last().expect("asked")[0], crate::game::STANDARD_FEN);
    board.press("escape");
    assert!(board.shows_label("Play d4"), "{:?}", board.labels());
    board.click("cloud-play");
    // The move it names alone, not the rest of the cloud's line.
    assert_eq!(board.san(), "d4");
    assert!(!board.pgn().contains("d5"), "{}", board.pgn());
    // Lichess cannot be reached for the position after it: why is kept for the panel.
    board
        .script
        .fail::<calls::CloudEval>("Lichess could not be reached");
    board.click("analysis-back");
    board.wait(std::time::Duration::from_secs(1));
    assert_eq!(
        board.read(|page| page.cloud_error.clone()).as_deref(),
        Some("Lichess could not be reached")
    );
    assert!(!board.shows("cloud-play"));
}

/// The engine's settings shown, opened unless they are.
fn settings(board: &mut Board) {
    if !board.shows("infinite") {
        board.click("engine-settings-button");
    }
}

/// The engine's settings choose how many lines it shows, an endless search and its arrows; each
/// is kept, and the search follows.
#[gpui_kit::test]
fn the_engine_settings_change_the_search(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    answer(
        &mut board,
        vec![line(1, 30., &["e2e4", "e7e5"])],
        false,
        None,
    );
    let arrows =
        |board: &mut Board| board.read_with(|page, cx| page.board.read(cx).state().arrows.len());
    assert_eq!(arrows(&mut board), 1, "the best move's arrow");
    board.click("engine-settings-button");
    board.click_label("Engine lines");
    board.press("down");
    board.press("enter");
    let prefs = board.read_with(|_, cx| crate::prefs::get(cx).clone());
    assert_eq!(prefs.analysis_lines, Some(4));
    let asked = board.script.calls::<calls::StartAnalysis>();
    assert_eq!(asked.last().expect("a search")[0]["lines"], 4);

    settings(&mut board);
    board.click("infinite");
    let asked = board.script.calls::<calls::StartAnalysis>();
    assert_eq!(asked.last().expect("a search")[0]["infinite"], true);
    assert_eq!(
        board.read_with(|_, cx| crate::prefs::get(cx).analysis_infinite),
        Some(true)
    );

    answer(
        &mut board,
        vec![line(1, 30., &["e2e4", "e7e5"])],
        false,
        None,
    );
    settings(&mut board);
    board.click("arrows");
    assert_eq!(arrows(&mut board), 0, "no arrows");
    assert_eq!(
        board.read_with(|_, cx| crate::prefs::get(cx).analysis_arrows),
        Some(false)
    );
}
