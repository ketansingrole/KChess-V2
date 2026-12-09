//! Broadcasts: the list, a search, a tournament's rounds and boards, one board followed, the
//! engine beside it, alerts, and the tools of a broadcast's organiser.

use std::time::Duration;

use gpui_kit::ElementId;
use kchess_contracts::types::{
    AnalysisRequest, BroadcastGame, BroadcastPage, GameResult, Reply, WatchPlayer,
};
use kchess_ui_nav::page::PageView;

use super::*;
use crate::{Action, Tab, live};

/// The session the core answers a round's feed with.
const ROUND: u64 = 20;
const TOUR: &str = "tour0001";

/// A broadcast in a listing.
fn summary(id: &str, name: &str, section: &str, ongoing: bool) -> Value {
    json!({
        "tourId": id, "tourName": name, "section": section, "ongoing": ongoing,
        "roundName": "Round 2", "players": "Carlsen, Caruana",
        "startsAt": 1_900_000_000_000_i64,
    })
}

/// The listing: one broadcast live, one coming, one finished.
fn listing() -> Value {
    json!([
        summary(TOUR, "Live Open", "active", true),
        summary("tour0002", "Coming Cup", "upcoming", false),
        summary("tour0003", "Old Masters", "past", false),
    ])
}

/// A tournament: Round 1 over, Round 2 live (its default), Round 3 to come.
fn tour(id: &str, team_table: bool) -> Value {
    json!({
        "id": id, "name": "Live Open",
        "rounds": [
            { "id": "round001", "name": "Round 1", "ongoing": false, "finished": true },
            { "id": "round002", "name": "Round 2", "ongoing": true, "finished": false },
            { "id": "round003", "name": "Round 3", "ongoing": false, "finished": false },
        ],
        "defaultRoundId": "round002", "teamTable": team_table,
    })
}

/// A board of a round, `moves` played from the start.
fn board(id: &str, white: &str, black: &str, moves: &[&str], ongoing: bool) -> BroadcastGame {
    let setup = kchess_domain::variant::Setup::standard_at(kchess_domain::rules::INITIAL_FEN);
    let moves: Vec<String> = moves.iter().map(|uci| uci.to_string()).collect();
    let fen = crate::game::view::position_at(&setup, &moves, moves.len())
        .as_ref()
        .map(kchess_domain::rules::make_fen)
        .expect("a position");
    let player = |name: &str| WatchPlayer {
        name: name.into(),
        title: Some("GM".into()),
        rating: Some(2750.),
    };
    BroadcastGame {
        id: id.into(),
        name: format!("{white} - {black}"),
        white: player(white),
        black: player(black),
        result: if ongoing {
            GameResult::Unknown
        } else {
            GameResult::WhiteWins
        },
        start_fen: kchess_domain::rules::INITIAL_FEN.into(),
        last_move: moves.last().cloned(),
        moves,
        fen,
        white_clock: Some(3600.),
        black_clock: Some(3500.),
        ongoing,
        pgn: format!("[White \"{white}\"]\n[Black \"{black}\"]\n\n1. e4 e5 *"),
    }
}

/// The round's two boards: one live, one won by White.
fn boards() -> Vec<BroadcastGame> {
    vec![
        board("game0001", "Carlsen", "Caruana", &["e2e4", "e7e5"], true),
        board("game0002", "Ding", "Nepo", &["d2d4", "d7d5", "c2c4"], false),
    ]
}

/// A round's update on the feed `session`.
fn round_update(
    session: u64,
    round: &str,
    games: Vec<BroadcastGame>,
    ended: Option<&str>,
) -> CoreEvent {
    CoreEvent::WatchBroadcast(kchess_contracts::types::BroadcastUpdate {
        session,
        round_id: round.into(),
        games,
        ended: ended.map(|_| true),
        error: ended.filter(|error| !error.is_empty()).map(str::to_string),
    })
}

/// The Broadcasts tab, listing `listing()`, its tournament opening at its live round.
fn broadcasts_with(
    cx: &mut gpui_kit::TestAppContext,
    script: impl FnOnce(&kchess_ui_app::scripted::Script),
) -> Watch {
    let mut page = open_with(cx, &[], |scripted| {
        scripted
            .answer::<calls::Broadcasts>(from(listing()))
            .on::<calls::BroadcastTour>(|call| Ok(from(tour(&call.id.0, false))))
            .answer::<calls::WatchBroadcast>(ROUND)
            .answer::<calls::WatchBroadcastTour>(ROUND)
            .answer::<calls::StartAnalysis>(1);
        script(scripted);
    });
    page.show();
    page.tab(Tab::Broadcasts);
    page
}

fn broadcasts(cx: &mut gpui_kit::TestAppContext) -> Watch {
    broadcasts_with(cx, |_| {})
}

/// The tournament opened from its card, its round's boards come.
fn open_tour(page: &mut Watch) {
    page.click(("broadcast-card", 1usize));
    page.emit(round_update(ROUND, "round002", boards(), None));
}

/// The rounds the core was asked to follow, in order.
fn rounds_followed(page: &Watch) -> Vec<Value> {
    page.script
        .calls::<calls::WatchBroadcast>()
        .into_iter()
        .map(|args| args[0].clone())
        .collect()
}

/// The alerts set, each its tournament, on or off, and its round.
fn alerts_set(page: &Watch) -> Vec<(Value, Value, Value)> {
    page.script
        .calls::<calls::SetBroadcastAlert>()
        .into_iter()
        .map(|args| {
            let arg = |index: usize| args.get(index).cloned().unwrap_or(Value::Null);
            (arg(0), arg(1), arg(2))
        })
        .collect()
}

/// The searches the core was asked for, the last one last.
fn last_analysis(page: &Watch) -> AnalysisRequest {
    let asked = page.script.calls::<calls::StartAnalysis>();
    from(asked.last().expect("an analysis asked for")[0].clone())
}

/// The engine's answer to `request`, at `depth`, its best line `pv`.
fn analysis(request: &AnalysisRequest, depth: f64, pv: &[&str], error: Option<&str>) -> CoreEvent {
    let root = request.root_fen.as_deref().unwrap_or(&request.fen);
    let context =
        crate::game::tree::analysis_context(root, request.moves.as_deref().unwrap_or_default());
    let mut update = json!({
        "id": 1, "fen": request.fen, "depth": depth, "done": false, "context": context,
        "clientId": request.client_id, "engine": "Stockfish",
        "lines": [{ "rank": 1, "depth": depth, "cp": 35, "pv": pv }],
    });
    if let Some(error) = error {
        update["error"] = json!(error);
    }
    CoreEvent::Analysis(from(update))
}

/// The round list's choice `times` steps `key` ("up" or "down") from the round shown, as the
/// keyboard chooses in it.
fn choose_round(page: &mut Watch, key: &str, times: usize) {
    page.click_label("Round");
    for _ in 0..times {
        page.press(key);
    }
    page.press("enter");
}

/// New broadcast makes one with the name typed, and opens it as the account's own; its menu
/// offers the organiser's tools, and Reset round asks first.
#[gpui_kit::test]
fn an_organiser_makes_and_runs_a_broadcast(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts_with(cx, |script| {
        script
            .on::<calls::CreateBroadcast>(|call| {
                let mut made = tour(TOUR, false);
                made["name"] = json!(call.form.name);
                Ok(Reply::Done(from(made)))
            })
            .answer::<calls::ResetBroadcastRound>(Reply::Done(true));
    });
    page.in_window(|_, cx| accounts(cx, &[], Some("me")));
    page.click("broadcast-new");
    assert!(page.in_window(|window, cx| {
        use gpui_kit::component::WindowExt as _;
        window.has_active_dialog(cx)
    }));
    page.click_label("Name");
    page.type_text("My Open");
    page.click("broadcast-event-save");
    let made = page.script.calls::<calls::CreateBroadcast>();
    assert_eq!(made.len(), 1);
    assert_eq!(made[0][0], json!("me"));
    assert_eq!(made[0][1]["name"], json!("My Open"));
    assert!(page.read(|page| page.broadcasts.tour.is_some()));
    assert!(page.read_with(|page, cx| page.organises_broadcast(cx)));

    page.click("broadcast-menu");
    for item in [
        "Download round",
        "Download event",
        "Edit event",
        "Add round",
        "Edit round",
        "Send games",
    ] {
        assert!(page.shows_label(item), "{item} offered");
    }
    page.click_label("Reset round");
    page.click_label("Reset");
    assert_eq!(
        page.script.calls::<calls::ResetBroadcastRound>(),
        [[json!("me"), json!("round002")]]
    );
}

/// The page as the account `me`, which runs the tournament, on its live round.
fn organising(
    cx: &mut gpui_kit::TestAppContext,
    script: impl FnOnce(&kchess_ui_app::scripted::Script),
) -> Watch {
    let mut page = broadcasts_with(cx, |scripted| {
        scripted.answer::<calls::UserBroadcasts>(BroadcastPage {
            items: from(json!([summary(TOUR, "Live Open", "active", true)])),
            page: 1,
            pages: 1,
        });
        script(scripted);
    });
    page.in_window(|_, cx| accounts(cx, &[], Some("me")));
    open_tour(&mut page);
    assert!(page.read_with(|page, cx| page.organises_broadcast(cx)));
    page
}

fn dialog_open(page: &mut Watch) -> bool {
    page.in_window(|window, cx| {
        use gpui_kit::component::WindowExt as _;
        window.has_active_dialog(cx)
    })
}

/// Edit event sends the event back with what was changed; Lichess wanting a new permission
/// says so in the form.
#[gpui_kit::test]
fn an_organiser_edits_the_event(cx: &mut gpui_kit::TestAppContext) {
    let mut page = organising(cx, |script| {
        script.answer::<calls::UpdateBroadcast>(Reply::NeedsReconnect);
    });
    page.click("broadcast-menu");
    page.click_label("Edit event");
    assert!(dialog_open(&mut page));
    // An edit asks again who can see it.
    assert_eq!(page.disabled("broadcast-event-save"), Some(true));
    page.click_label("Who can see it");
    for _ in 0..3 {
        page.press("down");
    }
    page.press("enter");
    page.click_label("Location");
    page.type_text("Wijk aan Zee");
    page.click("broadcast-event-save");
    let sent = page.script.calls::<calls::UpdateBroadcast>();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0][1], json!(TOUR));
    assert_eq!(sent[0][2]["info"]["location"], json!("Wijk aan Zee"));
    assert_eq!(sent[0][2]["visibility"], json!("private"));
    assert!(page.shows("broadcast-event-reconnect"));
    page.click("broadcast-event-cancel");
    assert!(!dialog_open(&mut page));
}

