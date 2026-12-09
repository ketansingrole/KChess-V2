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

/// The directory lists what is live, coming and finished; a card opens its tournament at its
/// live round, whose boards show as they come.
#[gpui_kit::test]
fn a_broadcast_opens_at_its_live_round(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts(cx);
    for label in ["Live Open", "Coming Cup", "Old Masters"] {
        assert!(page.shows_label(label), "{label} shown");
    }
    assert!(
        page.shows(("broadcast-card", 2usize)),
        "what is coming as a card"
    );
    assert!(
        page.shows(("broadcast-row", 3usize)),
        "finished ones as rows"
    );

    page.click(("broadcast-card", 1usize));
    assert_eq!(page.script.calls::<calls::BroadcastTour>(), [[json!(TOUR)]]);
    assert_eq!(rounds_followed(&page), [json!("round002")]);
    assert_eq!(page.read(|page| page.broadcast_round()), "round002");
    assert!(page.shows("broadcast-back"));
    assert!(
        !page.shows(("broadcast-card", 1usize)),
        "the directory left"
    );

    page.emit(round_update(ROUND, "round002", boards(), None));
    assert!(page.shows(("broadcast-cell", 1usize)));
    assert_eq!(
        page.label(("broadcast-cell", 0usize)).as_deref(),
        Some("GM Carlsen (2750) – GM Caruana (2750)")
    );
    assert!(
        page.read(|page| page.broadcasts.ticking()),
        "the live board's clock runs"
    );
    // Another feed's update is not this round's.
    page.emit(round_update(
        ROUND + 1,
        "round009",
        vec![board("other001", "A", "B", &[], true)],
        None,
    ));
    assert_eq!(page.read(|page| page.broadcasts.games.len()), 2);
    // The same boards again keep the clocks counting.
    page.emit(round_update(ROUND, "round002", boards(), None));
    assert_eq!(page.read(|page| page.broadcasts.games.len()), 2);

    page.click("broadcast-back");
    assert!(
        page.shows(("broadcast-card", 1usize)),
        "the directory again"
    );
    assert!(!page.read(|page| page.broadcasts.ticking()));
    assert!(page.script.count::<calls::StopWatching>() >= 1);
}

/// One board followed: its moves, stepping through them, Flip, Analyse at the move shown, and
/// back to all boards by its button or Escape; Escape then leaves the tournament.
#[gpui_kit::test]
fn a_board_is_followed_move_by_move(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts(cx);
    open_tour(&mut page);
    page.click(("broadcast-cell", 1usize));
    assert_eq!(page.read(|page| page.broadcast_board()), "game0002");
    assert!(page.shows("broadcast-moves"));
    assert_eq!(page.read(|page| page.broadcasts.steps()), Some((3, 3)));
    let actions = page.read_with(<WatchPage as PageView>::actions);
    assert!(actions.contains(&Action::Live(live::Action::AllBoards)));

    page.on_page(|page, window, cx| crate::game::surface::Steps::step_to(page, 1, window, cx));
    assert_eq!(page.read(|page| page.broadcasts.steps()), Some((1, 3)));
    page.on_page(|page, window, cx| crate::game::surface::Steps::step_to(page, 3, window, cx));
    assert_eq!(page.read(|page| page.broadcasts.steps()), Some((3, 3)));

    let before = page.read(|page| page.broadcasts.orientation);
    let watch = page.page.clone();
    page.in_window(move |window, cx| {
        <WatchPage as PageView>::act(&watch, Action::Live(live::Action::Flip), window, cx)
    });
    assert_ne!(page.read(|page| page.broadcasts.orientation), before);

    page.click("broadcast-analyse");
    let opened = page.opened_on_board();
    assert!(
        matches!(&opened[..], [Opened::Pgn { ply: 3, .. }]),
        "{opened:?}"
    );
    drop(opened);

    page.click("broadcast-all");
    assert!(page.shows(("broadcast-cell", 0usize)));
    page.click(("broadcast-cell", 0usize));
    page.press("escape");
    assert_eq!(page.read(|page| page.broadcast_board()), "");
    assert!(page.shows(("broadcast-cell", 0usize)));
    page.press("escape");
    assert!(page.read(|page| page.broadcasts.tour.is_none()));
    assert!(page.shows(("broadcast-card", 1usize)));
}

/// A swipe back steps from the board to the round, then out of the tournament; forward
/// returns to each while it is still there.
#[gpui_kit::test]
fn swipes_step_out_of_a_board_and_back(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts(cx);
    assert!(!page.read(|page| page.can_step(-1)));
    open_tour(&mut page);
    page.click(("broadcast-cell", 0usize));
    let (back, forward) = (-1, 1);
    assert!(page.read(|page| page.can_step(back)));
    assert!(!page.read(|page| page.can_step(forward)));
    page.on_page(|page, window, cx| page.step(back, window, cx));
    assert_eq!(page.read(|page| page.broadcast_board()), "");
    assert!(page.read(|page| page.can_step(forward)));
    page.on_page(|page, window, cx| page.step(forward, window, cx));
    assert_eq!(page.read(|page| page.broadcast_board()), "game0001");

    page.on_page(|page, window, cx| {
        page.step(back, window, cx);
        page.step(back, window, cx);
    });
    assert!(page.read(|page| page.broadcasts.tour.is_none()));
    assert!(page.read(|page| page.can_step(forward)));
    page.on_page(|page, window, cx| page.step(forward, window, cx));
    assert_eq!(page.script.count::<calls::BroadcastTour>(), 2);
    assert!(page.read(|page| page.broadcasts.tour.is_some()));
}

/// The round list's choice follows another round, or every live round at once.
#[gpui_kit::test]
fn another_round_is_chosen(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts(cx);
    open_tour(&mut page);
    choose_round(&mut page, "up", 1);
    assert_eq!(rounds_followed(&page).last(), Some(&json!("round001")));
    choose_round(&mut page, "up", 1);
    let whole = page.script.calls::<calls::WatchBroadcastTour>();
    assert_eq!(whole.len(), 1);
    assert_eq!(whole[0][0], json!(TOUR));
    assert_eq!(page.read(|page| page.broadcast_round()), "all-live-rounds");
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

/// A round's updates that come before the core says which feed they belong to are kept; a round
/// that ends says why, or that it has no games.
#[gpui_kit::test]
fn a_rounds_feed_keeps_early_boards_and_says_when_it_ends(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts(cx);
    let held = page.script.hold::<calls::WatchBroadcast>();
    page.click(("broadcast-card", 1usize));
    page.emit(round_update(ROUND, "round002", boards(), None));
    assert!(!page.shows(("broadcast-cell", 0usize)));
    drop(held);
    page.settle();
    assert!(page.shows(("broadcast-cell", 1usize)));

    page.emit(round_update(
        ROUND,
        "round002",
        Vec::new(),
        Some("The round's feed stopped"),
    ));
    assert!(!page.read(|page| page.broadcasts.ticking()));
    assert_eq!(
        page.read(|page| page.error.clone()).as_deref(),
        Some("The round's feed stopped")
    );

    // A round with no games yet says so once its feed ends.
    choose_round(&mut page, "down", 1);
    assert_eq!(rounds_followed(&page).last(), Some(&json!("round003")));
    page.emit(round_update(ROUND, "round003", Vec::new(), Some("")));
    assert!(!page.shows(("broadcast-cell", 0usize)));
}

/// A tournament or round the core cannot read says why.
#[gpui_kit::test]
fn a_tournament_that_fails_to_open_says_why(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts_with(cx, |script| {
        script.fail::<calls::BroadcastTour>("Lichess is not answering");
    });
    page.click(("broadcast-card", 1usize));
    assert!(page.read(|page| page.broadcasts.tour.is_none()));
    assert!(page.shows("watch-error"));
}

/// A link to a round opens its tournament there with its board; a tournament's link opens it at
/// its live round; a round Lichess does not know says why.
#[gpui_kit::test]
fn a_broadcast_link_opens_its_round_and_board(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], |script| {
        script
            .on::<calls::BroadcastRound>(|call| {
                Ok(from(json!({ "tourId": TOUR, "roundId": call.id.0 })))
            })
            .on::<calls::BroadcastTour>(|call| Ok(from(tour(&call.id.0, false))))
            .answer::<calls::WatchBroadcast>(ROUND);
    });
    page.show();
    page.on_page(|page, window, cx| {
        page.open_broadcast(
            crate::game::BroadcastLink::Round {
                round: "round001".into(),
                game: "game0002".into(),
            },
            window,
            cx,
        )
    });
    assert_eq!(page.read(|page| page.tab), Tab::Broadcasts);
    assert_eq!(rounds_followed(&page), [json!("round001")]);
    page.emit(round_update(ROUND, "round001", boards(), None));
    assert_eq!(page.read(|page| page.broadcast_board()), "game0002");
    assert!(page.shows("broadcast-moves"));

    page.on_page(|page, window, cx| {
        page.open_broadcast(crate::game::BroadcastLink::Tour(TOUR.into()), window, cx)
    });
    assert_eq!(rounds_followed(&page).last(), Some(&json!("round002")));

    page.script.fail::<calls::BroadcastRound>("No such round");
    page.on_page(|page, window, cx| {
        page.open_broadcast(
            crate::game::BroadcastLink::Round {
                round: "round404".into(),
                game: String::new(),
            },
            window,
            cx,
        )
    });
    assert!(page.read(|page| page.error.is_some()));
}

/// The round followed streams again after a lost connection, and when Broadcasts is shown again.
#[gpui_kit::test]
fn the_round_is_followed_again_after_a_reconnection(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts(cx);
    open_tour(&mut page);
    page.reconnect();
    assert_eq!(rounds_followed(&page).len(), 2);
    page.tab(Tab::Tv);
    page.tab(Tab::Broadcasts);
    assert_eq!(rounds_followed(&page).len(), 3);
}

/// A search, once typing pauses, lists what it finds; one that finds nothing says so; "@name"
/// lists a creator's broadcasts a page at a time.
#[gpui_kit::test]
fn broadcasts_are_searched(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts_with(cx, |script| {
        script
            .on::<calls::Broadcasts>(|call| {
                Ok(match call.query.map(|query| query.0) {
                    None => from(listing()),
                    Some(query) if query == "open" => {
                        from(json!([summary("tour0009", "Found Open", "active", true)]))
                    }
                    Some(_) => Vec::new(),
                })
            })
            .on::<calls::UserBroadcasts>(|call| {
                let page = call.page.map_or(1, |page| page.0);
                Ok(BroadcastPage {
                    items: from(json!([summary(
                        "tour0007",
                        &format!("Maker's {page}"),
                        "past",
                        false
                    )])),
                    page: page as u32,
                    pages: 3,
                })
            });
    });
    page.click_label("Search broadcasts");
    let listed = page.script.count::<calls::Broadcasts>();
    page.type_text("open");
    assert_eq!(
        page.script.count::<calls::Broadcasts>(),
        listed,
        "not while typing"
    );
    page.wait(Duration::from_millis(400));
    assert_eq!(
        page.script.calls::<calls::Broadcasts>().last(),
        Some(&vec![json!("open")])
    );
    assert!(page.shows_label("Found Open"));
    assert!(!page.shows_label("Old Masters"), "the directory gives way");

    page.press("secondary-a");
    page.type_text("zzz");
    page.wait(Duration::from_millis(400));
    assert!(!page.shows_label("Found Open"));
    assert!(!page.shows(("broadcast-card", 1usize)), "nothing found");

    page.click_label("Search broadcasts");
    page.press("secondary-a");
    page.type_text("@maker");
    page.wait(Duration::from_millis(400));
    assert!(page.shows_label("Maker's 1"));
    assert!(page.shows("broadcast-creator-pages-page-2"));
    page.click("broadcast-creator-pages-page-2");
    assert!(page.shows_label("Maker's 2"));

    page.click_label("Search broadcasts");
    page.press("secondary-a");
    page.press("backspace");
    page.wait(Duration::from_millis(400));
    assert!(page.shows_label("Old Masters"), "the directory again");
}

/// The list that fails to load says why, and Try again reads it again.
#[gpui_kit::test]
fn a_list_that_fails_is_tried_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts_with(cx, |script| {
        script.fail::<calls::Broadcasts>("Lichess is not answering");
    });
    assert!(page.shows("broadcasts-retry"));
    page.script.answer::<calls::Broadcasts>(from(listing()));
    page.click("broadcasts-retry");
    assert!(!page.shows("broadcasts-retry"));
    assert!(page.shows_label("Live Open"));
}

/// Official lists Lichess's official broadcasts, and says why when it cannot.
#[gpui_kit::test]
fn official_lists_lichesss_own(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts_with(cx, |script| {
        script.answer::<calls::OfficialBroadcasts>(from(json!([summary(
            "tour0005",
            "Official Open",
            "active",
            true
        )])));
    });
    page.click_label("Official");
    assert_eq!(page.script.count::<calls::OfficialBroadcasts>(), 1);
    assert!(page.shows_label("Official Open"));

    page.script
        .fail::<calls::OfficialBroadcasts>("Lichess is not answering");
    page.click_label("Top");
    page.click_label("Official");
    assert!(page.shows("broadcasts-filter-retry"));
}

/// A card's bell alerts you to every round of its tournament; the alerts list above the
/// broadcasts, each removable; the round list's bell alerts one round to come.
#[gpui_kit::test]
fn round_alerts_are_set_and_removed(cx: &mut gpui_kit::TestAppContext) {
    // The core answers with the alert set, or with none once it is removed.
    let mut page = broadcasts_with(cx, |script| {
        script.on::<calls::SetBroadcastAlert>(|call| {
            let alert = json!({
                "tourId": call.tour_id.0, "tourName": "Live Open",
                "roundId": call.round_id.map(|round| round.0),
            });
            Ok(if call.on {
                vec![from(alert)]
            } else {
                Vec::new()
            })
        });
    });
    page.click(ElementId::NamedInteger("broadcast-bell".into(), 1));
    assert_eq!(alerts_set(&page), [(json!(TOUR), json!(true), Value::Null)]);
    assert!(page.shows(("broadcast-alert", 0usize)));
    assert_eq!(
        page.label(ElementId::NamedInteger("broadcast-bell".into(), 1))
            .as_deref(),
        Some("Stop round alerts")
    );

    // The alert's row opens its tournament.
    page.click(("broadcast-alert", 0usize));
    assert!(page.read(|page| page.broadcasts.tour.is_some()));
    page.click("broadcast-back");
    page.click(("broadcast-alert-remove", 0usize));
    assert_eq!(
        alerts_set(&page).last(),
        Some(&(json!(TOUR), json!(false), Value::Null))
    );
    assert!(!page.shows(("broadcast-alert", 0usize)));

    open_tour(&mut page);
    page.click("broadcast-alerts");
    page.click_label("Round 3");
    assert_eq!(
        alerts_set(&page).last(),
        Some(&(json!(TOUR), json!(true), json!("round003")))
    );

    // A round going live reads the alerts again.
    let reads = page.script.count::<calls::BroadcastAlerts>();
    page.emit(CoreEvent::BroadcastRoundStarted(from(json!({
        "tourId": TOUR, "tourName": "Live Open", "roundId": "round003", "roundName": "Round 3",
    }))));
    assert_eq!(page.script.count::<calls::BroadcastAlerts>(), reads + 1);
}

/// An alert the core does not set says why.
#[gpui_kit::test]
fn an_alert_that_fails_says_why(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts_with(cx, |script| {
        script.fail::<calls::SetBroadcastAlert>("The alerts are full");
    });
    page.click(ElementId::NamedInteger("broadcast-bell".into(), 1));
    assert!(page.shows("broadcast-alert-error"));
    assert_eq!(
        page.label(ElementId::NamedInteger("broadcast-bell".into(), 1))
            .as_deref(),
        Some("Alert me when a round starts"),
        "no alert set"
    );
}

/// Players lists the tournament's players; one opens their games, and a game its board; a team
/// event's Standings lists its teams; a tab that fails says why.
#[gpui_kit::test]
fn players_and_standings(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts_with(cx, |script| {
        script
            .on::<calls::BroadcastTour>(|call| Ok(from(tour(&call.id.0, true))))
            .answer::<calls::BroadcastPlayers>(from(json!([
                { "id": "1503014", "name": "Carlsen", "title": "GM", "rating": 2830,
                  "federation": "NOR", "score": 4.5, "played": 6, "rank": 1 },
                { "id": "Nobody", "name": "Nobody" },
            ])))
            .answer::<calls::BroadcastPlayerGames>(from(json!({
                "player": { "id": "1503014", "name": "Carlsen", "title": "GM", "rating": 2830,
                            "federation": "NOR", "score": 0.5, "played": 1 },
                "games": [
                    { "roundId": "round001", "gameId": "game0002", "color": "black",
                      "opponent": { "id": "x", "name": "Ding", "rating": 2780 },
                      "points": "1/2", "ratingDiff": -2, "ongoing": false },
                    { "roundId": "round002", "gameId": "game0001", "color": "white",
                      "opponent": { "id": "y", "name": "Caruana", "title": "GM" },
                      "ratingDiff": 3, "ongoing": true },
                ],
            })))
            .answer::<calls::BroadcastTeams>(from(json!([
                { "name": "Norway", "matchPoints": 6.0, "gamePoints": 10.5,
                  "averageRating": 2700, "matches": 4 },
            ])));
    });
    open_tour(&mut page);
    page.click_label("Players");
    assert_eq!(
        page.script.calls::<calls::BroadcastPlayers>(),
        [[json!(TOUR)]]
    );
    assert!(page.shows(("broadcast-player", 1usize)));
    page.click(("broadcast-player", 0usize));
    assert_eq!(
        page.label("broadcast-player-summary").as_deref(),
        Some("GM · Carlsen · 2830 · NOR · ½/1")
    );
    assert!(page.shows_label("Round 1: Black against Ding (2780), 1/2"));
    page.click(("broadcast-player-game", 0usize));
    assert_eq!(rounds_followed(&page).last(), Some(&json!("round001")));
    assert_eq!(page.read(|page| page.broadcast_board()), "game0002");

    page.click_label("Standings");
    assert_eq!(
        page.script.calls::<calls::BroadcastTeams>(),
        [[json!(TOUR)]]
    );
    assert!(page.shows("broadcast-teams"));

    page.script
        .fail::<calls::BroadcastPlayers>("Lichess is not answering");
    page.click_label("Players");
    assert!(page.shows("broadcast-tab-retry"));
    page.script.answer::<calls::BroadcastPlayers>(Vec::new());
    page.click("broadcast-tab-retry");
    assert!(!page.shows("broadcast-tab-retry"));
    assert!(!page.shows(("broadcast-player", 0usize)), "no players yet");
    // The player's game opens on its board once its round's boards come.
    page.emit(round_update(ROUND, "round001", boards(), None));
    assert!(page.shows("broadcast-moves"));
}

/// The engine on a board: off until turned on, by its switch or L; it searches the position
/// shown, shows its line and depth, explores a line and returns to the game; your own game
/// pauses it.
#[gpui_kit::test]
fn the_engine_follows_a_broadcast_board(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts(cx);
    open_tour(&mut page);
    page.on_page(|_, _, cx| {
        crate::prefs::set(
            cx,
            crate::ViewPreference::BroadcastGridEvaluations(Some(false)),
        )
    });
    let searched = page.script.count::<calls::StartAnalysis>();
    page.click(("broadcast-cell", 0usize));
    assert_eq!(
        page.script.count::<calls::StartAnalysis>(),
        searched,
        "off at first"
    );
    assert!(page.shows("broadcast-engine"));

    page.click("broadcast-engine");
    // The bar stands beside the board, as tall as it.
    let bar = page.drawn(|window, _| {
        use gpui_kit::test::TestWindowExt as _;
        window.find("broadcast-eval-bar").bounds().size.height
    });
    assert!(bar > gpui_kit::px(100.), "the bar is {bar:?} tall");
    let request = last_analysis(&page);
    assert_eq!(request.lines, 3);
    assert_eq!(
        request.moves.as_deref(),
        Some(&["e2e4".to_string(), "e7e5".to_string()][..])
    );
    page.emit(analysis(&request, 18., &["g1f3", "b8c6"], None));
    assert!(page.shows(("pv-eval", 0usize)));

    // Explore plays the line's first move over the game.
    page.click(("pv-eval", 0usize));
    let explored = last_analysis(&page);
    assert_eq!(explored.moves.as_ref().map(Vec::len), Some(3));
    assert!(page.shows("broadcast-return"));
    page.click("broadcast-return");
    assert_eq!(last_analysis(&page).moves.as_ref().map(Vec::len), Some(2));

    // An error offers Try the engine again.
    let request = last_analysis(&page);
    page.emit(analysis(&request, 1., &[], Some("Stockfish stopped")));
    assert!(page.shows("broadcast-engine-retry"));
    let asked = page.script.count::<calls::StartAnalysis>();
    page.click("broadcast-engine-retry");
    assert_eq!(page.script.count::<calls::StartAnalysis>(), asked + 1);

    // L turns it off.
    let stops = page.script.count::<calls::StopAnalysis>();
    page.press("l");
    assert!(page.script.count::<calls::StopAnalysis>() > stops);
    page.press("l");
    let asked = page.script.count::<calls::StartAnalysis>();
    assert!(asked > 0);

    // Your own game pauses it and leaves nothing explored.
    page.own_game(true);
    assert!(page.script.count::<calls::StopAnalysis>() > stops + 1);
    assert!(!page.shows(("pv-eval", 0usize)), "no line while you play");
    page.own_game(false);
    assert!(page.script.count::<calls::StartAnalysis>() > asked);
}

/// The engine's settings: its lines, its bar, its arrows and infinite analysis, each kept.
#[gpui_kit::test]
fn the_engines_settings_change_its_search(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts(cx);
    open_tour(&mut page);
    page.on_page(|_, _, cx| {
        crate::prefs::set(cx, crate::ViewPreference::BroadcastEngine(Some(true)));
        crate::prefs::set(
            cx,
            crate::ViewPreference::BroadcastGridEvaluations(Some(false)),
        );
    });
    page.click(("broadcast-cell", 0usize));
    assert_eq!(last_analysis(&page).infinite, Some(false));
    page.click("broadcast-engine-settings-button");
    page.click("broadcast-infinite");
    assert_eq!(last_analysis(&page).infinite, Some(true));
    page.click("broadcast-arrows");
    page.click("broadcast-bar");
    let kept = page.read_with(|_, cx| {
        let prefs = crate::prefs::get(cx);
        (
            prefs.broadcast_engine_infinite,
            prefs.broadcast_engine_arrows,
            prefs.broadcast_engine_bar,
        )
    });
    assert_eq!(kept, (Some(true), Some(false), Some(false)));
    page.click_label("Broadcast engine lines");
    page.press("down");
    page.press("down");
    page.press("enter");
    assert_eq!(last_analysis(&page).lines, 5);
}

/// The round's grid estimates each live board in turn, shows its bar, and moves on once the
/// estimate is deep enough or its time is up; the bars can be turned off.
#[gpui_kit::test]
fn the_grid_estimates_each_live_board(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts(cx);
    open_tour(&mut page);
    let mut games = boards();
    games.push(board("game0003", "Gukesh", "Pragg", &["c2c4"], true));
    page.emit(round_update(ROUND, "round002", games, None));
    let first = last_analysis(&page);
    assert_eq!(first.lines, 1);
    assert_eq!(
        first.moves.as_ref().map(Vec::len),
        Some(2),
        "the first live board"
    );
    page.emit(analysis(&first, 8., &["g1f3"], None));
    assert!(page.shows(("broadcast-cell-eval", 0usize)));
    page.emit(analysis(&first, 12., &["g1f3"], None));
    let second = last_analysis(&page);
    assert_eq!(
        second.moves.as_ref().map(Vec::len),
        Some(1),
        "the next live board"
    );
    // Its time up, the estimate ends without an answer.
    let asked = page.script.count::<calls::StartAnalysis>();
    page.wait(Duration::from_secs(25));
    assert_eq!(page.script.count::<calls::StartAnalysis>(), asked);
    assert!(page.shows(("broadcast-cell-eval", 0usize)));

    page.click("broadcast-grid-evaluations");
    let kept = page.read_with(|_, cx| crate::prefs::get(cx).broadcast_grid_evaluations);
    assert_eq!(kept, Some(false));
    assert!(!page.shows(("broadcast-cell-eval", 0usize)));
}

/// With an account, Mine lists its broadcasts, says when it has none, and asks it to connect
/// again when Lichess wants a new permission.
#[gpui_kit::test]
fn mine_lists_the_accounts_broadcasts(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts_with(cx, |script| {
        script.answer::<calls::UserBroadcasts>(BroadcastPage {
            items: from(json!([summary(TOUR, "My Open", "past", false)])),
            page: 1,
            pages: 2,
        });
    });
    page.in_window(|_, cx| accounts(cx, &[], Some("me")));
    page.click_label("Mine");
    assert_eq!(
        page.script
            .calls::<calls::UserBroadcasts>()
            .last()
            .map(|args| args[0].clone()),
        Some(json!("me"))
    );
    assert!(page.shows_label("My Open"));
    assert!(page.shows("broadcast-mine-pages-page-2"));
    assert!(page.shows("broadcast-new"));

    page.script
        .answer::<calls::UserBroadcasts>(BroadcastPage::default())
        .answer::<calls::MyBroadcastRounds>(Reply::NeedsReconnect);
    page.click_label("Top");
    page.click_label("Mine");
    assert!(page.shows("broadcast-mine-reconnect"));

    page.script
        .answer::<calls::MyBroadcastRounds>(Reply::Done(Vec::new()));
    page.click_label("Top");
    page.click_label("Mine");
    assert!(!page.shows_label("My Open"), "no broadcasts yet");
    assert!(page.shows("broadcast-new"));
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

/// Add round checks what is typed before it can be saved, then adds the round and opens it.
#[gpui_kit::test]
fn an_organiser_adds_a_round(cx: &mut gpui_kit::TestAppContext) {
    let mut page = organising(cx, |script| {
        script.answer::<calls::CreateBroadcastRound>(Reply::Done(from(json!({
            "id": "round004", "name": "Round 4", "ongoing": false, "finished": false,
        }))));
    });
    page.click("broadcast-menu");
    page.click_label("Add round");
    assert!(dialog_open(&mut page));
    page.click_label("Name");
    page.type_text("Round 4");
    page.click_label("Starts");
    page.type_text("tomorrow");
    page.click_label("Delay");
    page.type_text("4000");
    assert_eq!(
        page.disabled("broadcast-round-save"),
        Some(true),
        "neither can be read"
    );
    page.press("backspace");
    assert_eq!(
        page.disabled("broadcast-round-save"),
        Some(true),
        "the start cannot"
    );
    page.click_label("Starts");
    page.press("secondary-a");
    page.type_text("2027-01-02 15:00");
    assert!(page.enabled("broadcast-round-save"));
    page.click("broadcast-round-save");
    let added = page.script.calls::<calls::CreateBroadcastRound>();
    assert_eq!(added.len(), 1);
    assert_eq!(
        (added[0][0].clone(), added[0][1].clone()),
        (json!("me"), json!(TOUR))
    );
    assert_eq!(added[0][2]["name"], json!("Round 4"));
    assert_eq!(added[0][2]["delay"], json!(400));
    assert!(!dialog_open(&mut page));
    assert_eq!(rounds_followed(&page).last(), Some(&json!("round002")));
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

/// Reset round that Lichess refuses says why; Download round asks where to put its games.
#[gpui_kit::test]
fn an_organiser_resets_and_downloads_a_round(cx: &mut gpui_kit::TestAppContext) {
    let mut page = organising(cx, |script| {
        script.fail::<calls::ResetBroadcastRound>("Lichess is not answering");
    });
    page.click("broadcast-menu");
    page.click_label("Reset round");
    assert!(dialog_open(&mut page));
    page.click_label("Reset");
    assert_eq!(page.script.count::<calls::ResetBroadcastRound>(), 1);
    assert_eq!(
        rounds_followed(&page).len(),
        1,
        "the round is not opened again"
    );

    page.click("broadcast-menu");
    page.click_label("Download round");
    assert!(dialog_open(&mut page));
}

/// A swipe back from a board whose engine is on stops its search, and a swipe forward to the
/// board starts it again. The swipe changed the board shown without telling the engine: back,
/// it searched a board no longer shown (for good, with infinite analysis); forward, the panel
/// said "Starting…" over no search at all.
#[gpui_kit::test]
fn a_swipe_takes_the_engine_with_the_board(cx: &mut gpui_kit::TestAppContext) {
    let mut page = broadcasts(cx);
    open_tour(&mut page);
    page.on_page(|_, _, cx| {
        crate::prefs::set(cx, crate::ViewPreference::BroadcastEngine(Some(true)));
        crate::prefs::set(
            cx,
            crate::ViewPreference::BroadcastGridEvaluations(Some(false)),
        );
    });
    page.click(("broadcast-cell", 1usize));
    let board = last_analysis(&page);
    assert_eq!(board.moves.as_ref().map(Vec::len), Some(3));
    let (started, stopped) = (
        page.script.count::<calls::StartAnalysis>(),
        page.script.count::<calls::StopAnalysis>(),
    );

    page.on_page(|page, window, cx| page.step(-1, window, cx));
    assert_eq!(page.read(|page| page.broadcast_board()), "");
    assert_eq!(
        page.script.count::<calls::StopAnalysis>(),
        stopped + 1,
        "the board left is no longer searched"
    );

    page.on_page(|page, window, cx| page.step(1, window, cx));
    assert_eq!(page.read(|page| page.broadcast_board()), "game0002");
    assert_eq!(page.script.count::<calls::StartAnalysis>(), started + 1);
    assert_eq!(last_analysis(&page).moves, board.moves);
}
