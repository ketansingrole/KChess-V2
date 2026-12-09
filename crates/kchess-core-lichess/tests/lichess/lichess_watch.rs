//! Watching Lichess over local fixtures: the spectator lifecycle, broadcasts, game details, TV
//! alignment and validation.

use crate::fixtures;
use crate::support::until;

use std::sync::atomic::{AtomicU16, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fixtures::{
    MemoryStore, MemoryTokens, Recording, Reply, Request, lichess_service,
    lichess_service_with_idle, serve,
};
use kchess_contracts::check::{BroadcastQuery, WatchSession, check};
use kchess_contracts::types::{BroadcastSection, WatchPhase};
use kchess_core_lichess::lichess::accounts::Lichess;
use kchess_core_lichess::lichess::watch::{
    BroadcastUpdate, LineUpTiming, Spectator, TvMoves, WatchFrame, WatchSink, WatchState,
    WatchTarget, align_tv_moves, broadcast_game, broadcast_summaries, parse_game_details,
    parse_tv_game, tv_moves, tv_moves_since,
};
use kchess_domain::perf::Speed;
use kchess_domain::replay;
use kchess_domain::variant::{Setup, Variant};
use serde_json::{Value, json};
use tokio::sync::mpsc;

const INITIAL: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

#[derive(Default)]
struct Sink {
    frames: Mutex<Vec<WatchFrame>>,
    states: Mutex<Vec<WatchState>>,
    broadcasts: Mutex<Vec<BroadcastUpdate>>,
}

impl WatchSink for Sink {
    fn frame(&self, frame: WatchFrame) {
        self.frames.lock().unwrap().push(frame);
    }

    fn state(&self, state: WatchState) {
        self.states.lock().unwrap().push(state);
    }

    fn broadcast(&self, update: BroadcastUpdate) {
        self.broadcasts.lock().unwrap().push(update);
    }
}

fn service(base: &str, host: &Arc<Recording>) -> Arc<Lichess> {
    lichess_service(
        base,
        host,
        MemoryStore::with_accounts(&[]),
        MemoryTokens::with(&[]),
    )
}

#[tokio::test]
async fn reports_an_initial_http_failure_after_the_start_call_has_returned() {
    let fixture = serve(|_| Reply::Json(503, String::new())).await;
    let host = Arc::new(Recording::default());
    let sink = Arc::new(Sink::default());
    let spectator = Spectator::new(
        service(&fixture.base, &host),
        Arc::clone(&sink) as Arc<dyn WatchSink>,
    );
    let session = spectator.watch(WatchTarget::Channel("rapid".into()));
    until("the error state", || {
        sink.states
            .lock()
            .unwrap()
            .last()
            .is_some_and(|state| state.phase == WatchPhase::Error)
    })
    .await;
    let last = sink.states.lock().unwrap().last().cloned().unwrap();
    assert_eq!(last.session, session);
    // The page offers a retry for an outage, and shows no status.
    assert_eq!(
        last.message.as_deref(),
        Some("Lichess isn't working right now. Try again shortly.")
    );
    assert_eq!(last.kind, Some(kchess_contracts::ErrorKind::Unavailable));
    spectator.stop();
}

#[tokio::test]
async fn a_cancelled_watch_reports_nothing_after_it_is_stopped() {
    // Both feeds never answer: the first watch is cancelled by the second, which is stopped.
    let fixture = serve(|_| Reply::Hang).await;
    let host = Arc::new(Recording::default());
    let sink = Arc::new(Sink::default());
    let spectator = Spectator::new(
        service(&fixture.base, &host),
        Arc::clone(&sink) as Arc<dyn WatchSink>,
    );
    let first = spectator.watch(WatchTarget::Game("Game0001".into()));
    until("the first connection", || !fixture.requests().is_empty()).await;
    let second = spectator.watch(WatchTarget::Game("Game0002".into()));
    until("the second connection", || fixture.requests().len() >= 2).await;
    spectator.stop();
    let reported = sink.states.lock().unwrap().len();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(sink.states.lock().unwrap().len(), reported);
    assert!(
        sink.states
            .lock()
            .unwrap()
            .iter()
            .all(|state| state.session != second || state.phase != WatchPhase::Error)
    );
    assert_ne!(first, second);
    // Stopping is not failing: the log keeps quiet about the feeds it cut.
    assert!(!host.logged().contains("failed"), "{}", host.logged());
}

#[tokio::test]
async fn a_stopped_broadcast_round_is_not_logged_as_failed() {
    let fixture = serve(|_| Reply::Hang).await;
    let host = Arc::new(Recording::default());
    let sink = Arc::new(Sink::default());
    let spectator = Spectator::new(
        service(&fixture.base, &host),
        Arc::clone(&sink) as Arc<dyn WatchSink>,
    );
    spectator.watch_round("Round001");
    until("the round's connection", || !fixture.requests().is_empty()).await;
    spectator.stop();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!host.logged().contains("failed"), "{}", host.logged());
}

#[tokio::test]
async fn a_game_described_without_its_position_is_shown_from_the_next_one() {
    // Lichess's description of a streamed game carries `initialFen` and no `fen`: the watch page
    // once waited on "Connecting…" for an arena game, every record after it dropped.
    let fixture = serve(|seen: &Request| {
        if seen.path() != "/api/stream/game/VuAqDosj" {
            return Reply::Hang;
        }
        let (tx, rx) = mpsc::unbounded_channel::<String>();
        let italian = "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/5N2/PPPP1PPP/RNBQK2R b KQkq - 0 1";
        for record in [
            json!({
                "id": "VuAqDosj",
                "variant": { "key": "fromPosition", "name": "From Position" },
                "speed": "rapid", "rated": true, "source": "arena", "initialFen": italian,
                "players": {
                    "white": { "user": { "name": "Thot_x_Thor" }, "rating": 2155 },
                    "black": { "user": { "name": "stefanoschor" }, "rating": 1766 }
                }
            }),
            json!({ "fen": italian, "wc": 600, "bc": 600 }),
            json!({
                "fen": "r1bqk1nr/pppp1ppp/2n5/2b1p3/2B1P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 1 2",
                "lm": "f8c5", "wc": 590, "bc": 598
            }),
        ] {
            tx.send(format!("{record}\n")).unwrap();
        }
        std::mem::forget(tx);
        Reply::Stream(rx)
    })
    .await;
    let host = Arc::new(Recording::default());
    let sink = Arc::new(Sink::default());
    let spectator = Spectator::new(
        service(&fixture.base, &host),
        Arc::clone(&sink) as Arc<dyn WatchSink>,
    );
    let session = spectator.watch(WatchTarget::Game("VuAqDosj".into()));
    until("the position after the first move", || {
        sink.frames.lock().unwrap().len() >= 3
    })
    .await;
    let frames = sink.frames.lock().unwrap().clone();
    let first = &frames[0];
    assert_eq!(first.session, session);
    assert_eq!(first.game_id, "VuAqDosj");
    assert!(
        first
            .fen
            .starts_with("r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/5N2/PPPP1PPP/RNBQK2R b")
    );
    assert_eq!(
        first.variant,
        kchess_domain::variant::Variant::Standard,
        "a game from a position plays standard rules"
    );
    let last = frames.last().unwrap();
    assert!(last.fen.starts_with("r1bqk1nr/pppp1ppp/2n5/2b1p3/"));
    assert_eq!(last.last_move.as_deref(), Some("f8c5"));
    assert_eq!(last.white_clock, Some(590.));
    assert_eq!(last.black_clock, Some(598.));
    assert_eq!(last.game_id, "VuAqDosj");
    spectator.stop();
}

/// Watches one game whose stream sends `records` and closes; answers the last state reported.
async fn last_state_of_a_closed_game_stream(records: Vec<Value>) -> WatchState {
    let fixture = serve(move |seen: &Request| {
        if seen.path() != "/api/stream/game/Game0001" {
            return Reply::Hang;
        }
        let (tx, rx) = mpsc::unbounded_channel::<String>();
        for record in &records {
            tx.send(format!("{record}\n")).unwrap();
        }
        Reply::Stream(rx)
    })
    .await;
    let host = Arc::new(Recording::default());
    let sink = Arc::new(Sink::default());
    let spectator = Spectator::new(
        service(&fixture.base, &host),
        Arc::clone(&sink) as Arc<dyn WatchSink>,
    );
    spectator.watch(WatchTarget::Game("Game0001".into()));
    until("the end of the feed", || {
        sink.states
            .lock()
            .unwrap()
            .iter()
            .any(|state| state.phase == WatchPhase::Ended || state.phase == WatchPhase::Error)
    })
    .await;
    let last = sink.states.lock().unwrap().last().cloned().unwrap();
    spectator.stop();
    last
}

fn game_description(status: &str, winner: Option<&str>) -> Value {
    let mut description = json!({
        "id": "Game0001", "variant": { "key": "standard" }, "speed": "bullet",
        "status": { "name": status },
        "players": {
            "white": { "user": { "name": "donnyrules" }, "rating": 2550 },
            "black": { "user": { "name": "Solotorneos78" }, "rating": 2361 }
        }
    });
    if let Some(winner) = winner {
        description["winner"] = json!(winner);
    }
    description
}

#[tokio::test]
async fn a_game_that_ended_closes_its_feed_without_asking_to_reconnect() {
    // Lichess closes a game's stream after its result: Watch once said "The feed ended. Retry
    // to reconnect." under a game that was simply over.
    let last = last_state_of_a_closed_game_stream(vec![
        game_description("started", None),
        json!({ "fen": INITIAL, "wc": 60, "bc": 60 }),
        game_description("outoftime", Some("black")),
    ])
    .await;
    assert_eq!(last.phase, WatchPhase::Ended);
    assert_eq!(last.message, None);
}

/// 2026-11-15: the description Lichess sends again as a game ends has no `fen`, so the last
/// frame went back to the starting position and lost the last move.
#[tokio::test]
async fn a_game_that_ends_keeps_its_final_position() {
    let fixture = serve(|seen: &Request| {
        if seen.path() != "/api/stream/game/Game0001" {
            return Reply::Hang;
        }
        let (tx, rx) = mpsc::unbounded_channel::<String>();
        for record in [
            game_description("started", None),
            json!({ "fen": INITIAL, "wc": 60, "bc": 60 }),
            json!({
                "fen": "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
                "lm": "e2e4", "wc": 59, "bc": 60
            }),
            game_description("resign", Some("white")),
        ] {
            tx.send(format!("{record}\n")).unwrap();
        }
        Reply::Stream(rx)
    })
    .await;
    let host = Arc::new(Recording::default());
    let sink = Arc::new(Sink::default());
    let spectator = Spectator::new(
        service(&fixture.base, &host),
        Arc::clone(&sink) as Arc<dyn WatchSink>,
    );
    spectator.watch(WatchTarget::Game("Game0001".into()));
    until("the final frame", || {
        sink.frames
            .lock()
            .unwrap()
            .iter()
            .any(|frame| frame.status.as_ref().map(|status| status.as_str()) == Some("resign"))
    })
    .await;
    let last = sink.frames.lock().unwrap().last().cloned().unwrap();
    spectator.stop();
    assert_eq!(
        last.status.as_ref().map(|status| status.as_str()),
        Some("resign")
    );
    assert!(
        last.fen.starts_with("rnbqkbnr/pppppppp/8/8/4P3/"),
        "the board went back to the start: {}",
        last.fen
    );
    assert_eq!(last.last_move.as_deref(), Some("e2e4"));
}

#[tokio::test]
async fn a_description_with_its_own_position_keeps_none_of_the_earlier_move() {
    let mut description = game_description("resign", Some("black"));
    description["fen"] = json!(AFTER_E4_E5);
    let fixture = serve(move |seen: &Request| {
        if seen.path() != "/api/stream/game/Game0001" {
            return Reply::Hang;
        }
        let (tx, rx) = mpsc::unbounded_channel::<String>();
        for record in [
            game_description("started", None),
            json!({
                "fen": "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
                "lm": "e2e4", "wc": 59, "bc": 60
            }),
            description.clone(),
        ] {
            tx.send(format!("{record}\n")).unwrap();
        }
        Reply::Stream(rx)
    })
    .await;
    let host = Arc::new(Recording::default());
    let sink = Arc::new(Sink::default());
    let spectator = Spectator::new(
        service(&fixture.base, &host),
        Arc::clone(&sink) as Arc<dyn WatchSink>,
    );
    spectator.watch(WatchTarget::Game("Game0001".into()));
    until("the final frame", || {
        sink.frames
            .lock()
            .unwrap()
            .iter()
            .any(|frame| frame.status.as_ref().map(|status| status.as_str()) == Some("resign"))
    })
    .await;
    let last = sink.frames.lock().unwrap().last().cloned().unwrap();
    spectator.stop();
    assert!(
        last.fen.starts_with("rnbqkbnr/pppp1ppp/8/4p3/4P3/"),
        "{}",
        last.fen
    );
    assert_eq!(last.last_move, None);
}

const AFTER_E4_E5: &str = "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2";

#[tokio::test]
async fn a_game_feed_that_closes_mid_game_offers_to_reconnect() {
    let last = last_state_of_a_closed_game_stream(vec![
        game_description("started", None),
        json!({ "fen": INITIAL, "wc": 60, "bc": 60 }),
    ])
    .await;
    assert_eq!(last.phase, WatchPhase::Ended);
    assert!(last.message.unwrap().contains("Try again"));
}

fn tv_frame(id: &str, fen: &str) -> String {
    let frame = json!({
        "t": "featured",
        "d": {
            "id": id,
            "fen": fen,
            "orientation": "white",
            "players": [
                { "color": "white", "seconds": 600, "user": { "name": "Alice", "title": "IM" }, "rating": 2300 },
                { "color": "black", "seconds": 590, "user": { "name": "Bob" } }
            ]
        }
    });
    format!("{frame}\n")
}

/// A TV frame named its channel ("rapid") as its variant until the delayed export lined up,
/// so the watch page kept Analyse off, for good when the export never came.
#[tokio::test]
async fn a_tv_frame_plays_standard_chess_or_its_channels_variant_before_the_export() {
    for (channel, variant) in [("rapid", "standard"), ("crazyhouse", "crazyhouse")] {
        let (feed_tx, feed_rx) = mpsc::unbounded_channel::<String>();
        let feed_rx = Mutex::new(Some(feed_rx));
        let feed = format!("/api/tv/{channel}/feed");
        let fixture = serve(move |seen: &Request| {
            if seen.path() == feed
                && let Some(rx) = feed_rx.lock().unwrap().take()
            {
                return Reply::Stream(rx);
            }
            // The export never comes.
            Reply::Hang
        })
        .await;
        let host = Arc::new(Recording::default());
        let sink = Arc::new(Sink::default());
        let spectator = Spectator::new(
            service(&fixture.base, &host),
            Arc::clone(&sink) as Arc<dyn WatchSink>,
        );
        spectator.watch(WatchTarget::Channel(channel.into()));
        feed_tx.send(tv_frame("abcdefghijkl", INITIAL)).unwrap();
        until("the first frame", || {
            !sink.frames.lock().unwrap().is_empty()
        })
        .await;
        let first = sink.frames.lock().unwrap()[0].clone();
        assert_eq!(first.channel.as_deref(), Some(channel));
        assert_eq!(first.variant.as_str(), variant, "on the {channel} channel");
        spectator.stop();
    }
}

/// A TV frame names each player by their color and turns the board as the feed says; once the
/// channel moves on, the game it left is listed among the channel's past games.
#[tokio::test]
async fn a_tv_frame_seats_its_players_and_keeps_the_game_the_channel_left() {
    let (feed_tx, feed_rx) = mpsc::unbounded_channel::<String>();
    let feed_rx = Mutex::new(Some(feed_rx));
    let fixture = serve(move |seen: &Request| {
        if seen.path() == "/api/tv/rapid/feed"
            && let Some(rx) = feed_rx.lock().unwrap().take()
        {
            return Reply::Stream(rx);
        }
        Reply::Hang
    })
    .await;
    let host = Arc::new(Recording::default());
    let sink = Arc::new(Sink::default());
    let spectator = Spectator::new(
        service(&fixture.base, &host),
        Arc::clone(&sink) as Arc<dyn WatchSink>,
    );
    spectator.watch(WatchTarget::Channel("rapid".into()));
    // Black is listed first, and the board is turned for Black.
    let turned = json!({ "t": "featured", "d": {
        "id": "firstgame001", "fen": INITIAL, "orientation": "black",
        "players": [
            { "color": "black", "seconds": 590, "user": { "name": "Bob" } },
            { "color": "white", "seconds": 600, "user": { "name": "Alice" } }
        ]
    } });
    feed_tx.send(format!("{turned}\n")).unwrap();
    feed_tx.send(tv_frame("secondgame02", INITIAL)).unwrap();
    until("both games' frames", || {
        sink.frames.lock().unwrap().len() >= 2
    })
    .await;
    let frames = sink.frames.lock().unwrap().clone();
    spectator.stop();
    let (first, second) = (&frames[0], &frames[1]);
    assert_eq!(first.game_id, "firstgame001");
    assert_eq!(first.white.name, "Alice");
    assert_eq!(first.black.name, "Bob");
    assert_eq!(first.white_clock, Some(600.0));
    assert_eq!(first.orientation, kchess_domain::color::Color::Black);
    assert_eq!(first.previous, None);
    assert_eq!(second.game_id, "secondgame02");
    assert_eq!(second.orientation, kchess_domain::color::Color::White);
    let previous = second.previous.clone().unwrap_or_default();
    let left: Vec<(&str, &str, &str)> = previous
        .iter()
        .map(|game| {
            (
                game.game_id.as_str(),
                game.white.name.as_str(),
                game.black.name.as_str(),
            )
        })
        .collect();
    assert_eq!(left, [("firstgame001", "Alice", "Bob")]);
}

#[tokio::test]
async fn a_tv_feed_adds_its_moves_once_the_delayed_export_lines_up() {
    let after_e4 = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
    let after_e5 = "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 1";
    let (feed_tx, feed_rx) = mpsc::unbounded_channel::<String>();
    let feed_rx = Mutex::new(Some(feed_rx));
    let fixture = serve(move |seen: &Request| {
        if seen.path() == "/api/tv/rapid/feed" {
            match feed_rx.lock().unwrap().take() {
                Some(rx) => Reply::Stream(rx),
                None => Reply::Hang,
            }
        } else if seen.path() != "/api/games/export/_ids"
            || seen.header("Accept") != Some("application/x-ndjson")
        {
            // Lichess exports a game as PGN unless NDJSON is asked for; reading that as JSON
            // failed every time, so TV moves stayed "Loading moves…". Without an account,
            // `/game/export/{id}` answers a finished game with the sign-up page.
            Reply::Json(200, "[Event \"Rated rapid game\"]\n\n1. e4 *\n".into())
        } else {
            // The delayed export has only the first move so far.
            Reply::Json(
                200,
                json!({ "variant": "standard", "moves": "e4", "status": "started" }).to_string(),
            )
        }
    })
    .await;
    let host = Arc::new(Recording::default());
    let sink = Arc::new(Sink::default());
    let timing = LineUpTiming {
        delay: Duration::from_millis(10),
        attempts: 3,
    };
    let spectator = Spectator::with_timing(
        service(&fixture.base, &host),
        Arc::clone(&sink) as Arc<dyn WatchSink>,
        timing,
    );
    spectator.watch(WatchTarget::Channel("rapid".into()));
    feed_tx.send(tv_frame("abcdefghijkl", after_e4)).unwrap();
    until("the lined-up moves", || {
        sink.frames
            .lock()
            .unwrap()
            .iter()
            .any(|frame| frame.moves.is_some())
    })
    .await;
    let lined = sink
        .frames
        .lock()
        .unwrap()
        .iter()
        .find(|frame| frame.moves.is_some())
        .cloned()
        .unwrap();
    assert_eq!(lined.source, kchess_contracts::types::WatchSource::Tv);
    assert_eq!(lined.channel.as_deref(), Some("rapid"));
    assert_eq!(lined.game_id, "abcdefghijkl");
    assert_eq!(lined.white.name, "Alice");
    assert_eq!(lined.white.title.as_deref(), Some("IM"));
    assert_eq!(lined.white.rating, Some(2300.0));
    assert_eq!(lined.white_clock, Some(600.0));
    assert_eq!(lined.moves, Some(vec!["e2e4".to_string()]));
    assert_eq!(lined.start_fen.as_deref(), Some(INITIAL));
    feed_tx
        .send(format!(
            "{}\n",
            json!({ "t": "fen", "d": { "fen": after_e5, "lm": "e7e5", "wc": 599, "bc": 580 } })
        ))
        .unwrap();
    until("the second move", || {
        sink.frames
            .lock()
            .unwrap()
            .last()
            .is_some_and(|frame| frame.fen == after_e5)
    })
    .await;
    let last = sink.frames.lock().unwrap().last().cloned().unwrap();
    assert_eq!(
        last.moves,
        Some(vec!["e2e4".to_string(), "e7e5".to_string()])
    );
    assert_eq!(last.last_move.as_deref(), Some("e7e5"));
    assert_eq!(last.white_clock, Some(599.0));
    assert_eq!(last.black_clock, Some(580.0));
    // A stopped watch reports nothing more.
    spectator.stop();
    let count = sink.frames.lock().unwrap().len();
    feed_tx
        .send(format!(
            "{}\n",
            json!({ "t": "fen", "d": { "fen": INITIAL, "lm": "e2e4" } })
        ))
        .unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(sink.frames.lock().unwrap().len(), count);
}

/// The position after the first `ply` moves of `line_uci`, as the TV feed sends it.
fn fen_after(ply: usize) -> String {
    let uci: Vec<String> = line_uci()[..ply].iter().map(|m| m.to_string()).collect();
    replay::replay_setup(Variant::Standard, INITIAL, &uci)
        .unwrap()
        .fen
}

/// The board, side, castling and en passant of a FEN: the feed's frames reset the counters.
fn position(fen: &str) -> String {
    fen.split(' ').take(4).collect::<Vec<_>>().join(" ")
}

fn feed_move(ply: usize) -> String {
    let record = json!({
        "t": "fen",
        "d": { "fen": fen_after(ply), "lm": line_uci()[ply - 1], "wc": 500, "bc": 500 },
    });
    format!("{record}\n")
}

/// Lichess's export of an ongoing game leaves out its last three moves. Answers the export with
/// the moves up to three plies before the feed's last one, or `failing`'s status while it is set.
fn lagging_export(feed_ply: &AtomicUsize, failing: &AtomicU16) -> Reply {
    match failing.load(Ordering::SeqCst) {
        0 => {
            let exported = feed_ply.load(Ordering::SeqCst).saturating_sub(3);
            let game = json!({
                "variant": "standard", "speed": "rapid", "rated": true, "status": "started",
                "clock": { "initial": 600, "increment": 0 },
                "moves": san()[..exported].join(" "),
            });
            Reply::Json(200, game.to_string())
        }
        status => Reply::Json(status, json!({ "error": "Server error" }).to_string()),
    }
}

/// Lichess's export trails the TV feed by three plies, so it reached the position the feed
/// started from only three moves later, and Watch → Rapid said "Loading moves…" until then: in a
/// classical game, minutes. The moves the export leaves out are found from the feed's position,
/// so the first export lines the moves up, and the moves that follow need no other.
#[tokio::test]
async fn a_tv_feed_lines_up_its_moves_with_the_first_export_however_far_it_lags() {
    let feed_ply = Arc::new(AtomicUsize::new(3));
    let exports = Arc::new(AtomicUsize::new(0));
    let failing = Arc::new(AtomicU16::new(0));
    let (feed_tx, feed_rx) = mpsc::unbounded_channel::<String>();
    let feed_rx = Mutex::new(Some(feed_rx));
    let fixture = serve({
        let (feed_ply, exports, failing) = (
            Arc::clone(&feed_ply),
            Arc::clone(&exports),
            Arc::clone(&failing),
        );
        move |seen: &Request| match seen.path() {
            "/api/tv/rapid/feed" => feed_rx
                .lock()
                .unwrap()
                .take()
                .map_or(Reply::Hang, Reply::Stream),
            "/api/games/export/_ids" => {
                exports.fetch_add(1, Ordering::SeqCst);
                lagging_export(&feed_ply, &failing)
            }
            _ => Reply::Hang,
        }
    })
    .await;
    let host = Arc::new(Recording::default());
    let sink = Arc::new(Sink::default());
    // The default timing: a timed attempt only five seconds after the first.
    let spectator = Spectator::new(
        service(&fixture.base, &host),
        Arc::clone(&sink) as Arc<dyn WatchSink>,
    );
    spectator.watch(WatchTarget::Channel("rapid".into()));
    feed_tx
        .send(tv_frame("abcdefghijkl", &fen_after(3)))
        .unwrap();
    let lined = crate::support::wait_until(Duration::from_secs(4), "the moves", || {
        let frames = sink.frames.lock().unwrap();
        frames.last().filter(|frame| frame.moves.is_some()).cloned()
    })
    .await;
    assert_eq!(exports.load(Ordering::SeqCst), 1);
    assert_eq!(
        lined.moves,
        Some(line_uci()[..3].iter().map(|m| m.to_string()).collect())
    );
    assert_eq!(lined.moves_behind, None);
    assert_eq!(lined.start_fen.as_deref(), Some(INITIAL));
    assert_eq!(lined.speed, Some(Speed::Rapid.into()));
    // The moves that follow join the list as they come, with no export.
    for ply in 4..=6 {
        feed_ply.store(ply, Ordering::SeqCst);
        feed_tx.send(feed_move(ply)).unwrap();
        until("the move", || {
            let frames = sink.frames.lock().unwrap();
            frames
                .last()
                .is_some_and(|frame| position(&frame.fen) == position(&fen_after(ply)))
        })
        .await;
    }
    let last = sink.frames.lock().unwrap().last().cloned().unwrap();
    assert_eq!(
        last.moves,
        Some(line_uci().iter().map(|m| m.to_string()).collect())
    );
    assert_eq!(last.moves_error, None);
    assert_eq!(exports.load(Ordering::SeqCst), 1);
    spectator.stop();
}

/// A failed export said nothing: the moves stayed "Loading moves…" with no sign of why. The
/// failure shows where the moves go, and the next move tries again.
#[tokio::test]
async fn a_tv_export_that_fails_says_why_the_moves_are_missing_and_tries_again() {
    let feed_ply = Arc::new(AtomicUsize::new(3));
    let failing = Arc::new(AtomicU16::new(500));
    let (feed_tx, feed_rx) = mpsc::unbounded_channel::<String>();
    let feed_rx = Mutex::new(Some(feed_rx));
    let fixture = serve({
        let (feed_ply, failing) = (Arc::clone(&feed_ply), Arc::clone(&failing));
        move |seen: &Request| match seen.path() {
            "/api/tv/rapid/feed" => feed_rx
                .lock()
                .unwrap()
                .take()
                .map_or(Reply::Hang, Reply::Stream),
            "/api/games/export/_ids" => lagging_export(&feed_ply, &failing),
            _ => Reply::Hang,
        }
    })
    .await;
    let host = Arc::new(Recording::default());
    let sink = Arc::new(Sink::default());
    let timing = LineUpTiming {
        delay: Duration::from_millis(10),
        attempts: 2,
    };
    let spectator = Spectator::with_timing(
        service(&fixture.base, &host),
        Arc::clone(&sink) as Arc<dyn WatchSink>,
        timing,
    );
    spectator.watch(WatchTarget::Channel("rapid".into()));
    feed_tx
        .send(tv_frame("abcdefghijkl", &fen_after(3)))
        .unwrap();
    until("the export's failure", || {
        let frames = sink.frames.lock().unwrap();
        frames
            .last()
            .is_some_and(|frame| frame.moves_error.is_some())
    })
    .await;
    let failed = sink.frames.lock().unwrap().last().cloned().unwrap();
    assert_eq!(failed.moves, None);
    failing.store(0, Ordering::SeqCst);
    for ply in 4..=6 {
        feed_ply.store(ply, Ordering::SeqCst);
        feed_tx.send(feed_move(ply)).unwrap();
    }
    until("the lined-up moves", || {
        let frames = sink.frames.lock().unwrap();
        frames.last().is_some_and(|frame| frame.moves.is_some())
    })
    .await;
    let lined = sink.frames.lock().unwrap().last().cloned().unwrap();
    assert_eq!(lined.moves_error, None);
    assert_eq!(lined.moves.map(|moves| moves.len()), Some(6));
    spectator.stop();
}

/// The TV feed reconnects after a long think and sends the game again. That featured record
/// started the game over without its moves, which went back to "Loading moves…" until the
/// export lined up once more, three moves later.
#[tokio::test]
async fn a_tv_feed_that_reconnects_keeps_the_moves_of_the_game_it_shows() {
    let feed_ply = Arc::new(AtomicUsize::new(3));
    let failing = Arc::new(AtomicU16::new(0));
    let feeds = Arc::new(Mutex::new(Vec::new()));
    let fixture = serve({
        let (feed_ply, failing, feeds) = (
            Arc::clone(&feed_ply),
            Arc::clone(&failing),
            Arc::clone(&feeds),
        );
        move |seen: &Request| match seen.path() {
            "/api/tv/rapid/feed" => {
                let (tx, rx) = mpsc::unbounded_channel::<String>();
                let ply = feed_ply.load(Ordering::SeqCst);
                tx.send(tv_frame("abcdefghijkl", &fen_after(ply))).unwrap();
                feeds.lock().unwrap().push(tx);
                Reply::Stream(rx)
            }
            "/api/games/export/_ids" => lagging_export(&feed_ply, &failing),
            _ => Reply::Hang,
        }
    })
    .await;
    let host = Arc::new(Recording::default());
    let sink = Arc::new(Sink::default());
    let lichess = lichess_service_with_idle(
        &fixture.base,
        &host,
        MemoryStore::with_accounts(&[]),
        MemoryTokens::with(&[]),
        Duration::from_millis(300),
    );
    let timing = LineUpTiming {
        delay: Duration::from_millis(10),
        attempts: 2,
    };
    let spectator =
        Spectator::with_timing(lichess, Arc::clone(&sink) as Arc<dyn WatchSink>, timing);
    spectator.watch(WatchTarget::Channel("rapid".into()));
    until("the first feed", || !feeds.lock().unwrap().is_empty()).await;
    // Ply 3 → 6 on the first connection: the export reaches the feed's start and lines up.
    for ply in 4..=6 {
        feed_ply.store(ply, Ordering::SeqCst);
        let feed = feeds.lock().unwrap().last().cloned().unwrap();
        feed.send(feed_move(ply)).unwrap();
    }
    until("the lined-up moves", || {
        let frames = sink.frames.lock().unwrap();
        frames
            .last()
            .is_some_and(|frame| frame.moves.as_ref().map(Vec::len) == Some(6))
    })
    .await;
    let lined_at = sink.frames.lock().unwrap().len();
    // The feed goes quiet past its idle deadline and reconnects to the same position.
    until("a reconnect", || feeds.lock().unwrap().len() >= 2).await;
    until("the game sent again", || {
        sink.frames.lock().unwrap().len() > lined_at
    })
    .await;
    let frames = sink.frames.lock().unwrap()[lined_at..].to_vec();
    assert!(
        frames
            .iter()
            .all(|frame| frame.moves.as_ref().map(Vec::len) == Some(6)),
        "the reconnect dropped the moves: {frames:?}"
    );
    spectator.stop();
}

#[tokio::test]
async fn a_silent_tv_feed_reconnects_instead_of_ending_the_watch() {
    // The TV feed sends no keep-alives, so a long think once ended TV with a stall error.
    let feeds = Arc::new(Mutex::new(Vec::new()));
    let senders = Arc::clone(&feeds);
    let fixture = serve(move |seen: &Request| {
        if seen.path() != "/api/tv/rapid/feed" {
            return Reply::Hang;
        }
        let (tx, rx) = mpsc::unbounded_channel::<String>();
        tx.send(tv_frame("abcdefghijkl", INITIAL)).unwrap();
        senders.lock().unwrap().push(tx);
        Reply::Stream(rx)
    })
    .await;
    let host = Arc::new(Recording::default());
    let sink = Arc::new(Sink::default());
    let lichess = lichess_service_with_idle(
        &fixture.base,
        &host,
        MemoryStore::with_accounts(&[]),
        MemoryTokens::with(&[]),
        Duration::from_millis(100),
    );
    let spectator = Spectator::new(lichess, Arc::clone(&sink) as Arc<dyn WatchSink>);
    spectator.watch(WatchTarget::Channel("rapid".into()));
    until("a reconnect", || feeds.lock().unwrap().len() >= 2).await;
    assert!(
        sink.states
            .lock()
            .unwrap()
            .iter()
            .all(|state| state.phase != WatchPhase::Error)
    );
    spectator.stop();
}

#[tokio::test]
async fn broadcast_search_lists_recent_official_broadcasts() {
    let fixture = serve(|_| {
        Reply::Json(
            200,
            json!({
                "currentPageResults": [{
                    "tour": { "id": "search01", "name": "Historical Open" },
                    "round": { "id": "round001", "name": "Final", "finishedAt": 1700000000000i64 }
                }]
            })
            .to_string(),
        )
    })
    .await;
    let host = Arc::new(Recording::default());
    let lichess = service(&fixture.base, &host);
    let found = kchess_core_lichess::lichess::watch::broadcasts(&lichess, Some(" Historical "))
        .await
        .unwrap();
    crate::support::wire::assert_wire("broadcasts.search", &found);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].tour_name, "Historical Open");
    assert_eq!(found[0].section, BroadcastSection::Past);
    let search = &fixture.requests()[0];
    assert_eq!(search.path(), "/api/broadcast/search");
    assert_eq!(search.query("q").as_deref(), Some("Historical"));
    assert_eq!(search.query("page").as_deref(), Some("1"));
}

#[test]
fn validates_watch_targets_and_broadcast_queries() {
    let target = |value: Value| check::<WatchTarget>(value);
    assert_eq!(
        target(json!({ "channel": "rapid" })),
        Ok(WatchTarget::Channel("rapid".into()))
    );
    assert_eq!(
        target(json!({ "gameId": "AbCd1234" })),
        Ok(WatchTarget::Game("AbCd1234".into()))
    );
    assert!(target(json!({ "channel": "../x" })).is_err());
    let query = |value: Option<Value>| check::<Option<BroadcastQuery>>(value.unwrap_or_default());
    assert_eq!(query(None), Ok(None));
    assert_eq!(
        query(Some(json!(" Open "))),
        Ok(Some(BroadcastQuery("Open".into())))
    );
    assert!(query(Some(json!("x".repeat(101)))).is_err());
    let session = |value: Value| check::<WatchSession>(value);
    assert_eq!(session(json!(3)).map(|session| session.0), Ok(3));
    assert!(session(json!(0)).is_err());
    assert!(session(json!("3")).is_err());
}

/// Lichess's listing names its covers on `image.lichess.org` (as it did on 2026-11-22); only
/// `image.lichess1.org` was kept, so no broadcast showed its picture.
#[test]
fn broadcast_covers_on_either_lichess_picture_host_are_kept() {
    let cover = "https://image.lichess.org/display?fmt=webp&h=400&op=thumbnail&path=l8Q7G0nSOaPd.webp&w=800&sig=0f0e6de6ad747cabe47e48b0f18eb43b46ffdc95";
    let entry = |id: &str, image: &str| {
        json!({
            "tour": { "id": id, "name": "Championship", "image": image },
            "round": { "id": "round123", "name": "Game 1", "ongoing": true }
        })
    };
    let found = broadcast_summaries(
        &[
            entry("tour0001", cover),
            entry(
                "tour0002",
                "https://image.lichess1.org/display?path=old.webp",
            ),
            entry(
                "tour0003",
                "http://image.lichess.org/display?path=plain.webp",
            ),
            entry(
                "tour0004",
                "https://image.lichess.org.example.com/cover.webp",
            ),
            entry("tour0005", "https://image.lichess.org:8443/cover.webp"),
        ],
        BroadcastSection::Active,
    );
    let images: Vec<_> = found.iter().map(|found| found.image.as_deref()).collect();
    assert_eq!(
        images,
        [
            Some(cover),
            Some("https://image.lichess1.org/display?path=old.webp"),
            None,
            None,
            None
        ]
    );
}

#[test]
fn broadcast_summaries_classify_scheduled_rounds_and_keep_trusted_images() {
    let entries = [
        json!({
            "tour": { "id": "tour1234", "name": "Open", "image": "https://image.lichess1.org/example.webp" },
            "round": { "id": "round123", "name": "Round 4", "startsAt": 1800000000000i64 }
        }),
        json!({
            "tour": { "id": "tour5678", "name": "Live", "image": "https://untrusted.example/image.jpg" },
            "round": { "id": "round456", "name": "Round 1", "ongoing": true }
        }),
        json!({
            "tour": { "id": "tour9012", "name": "Finished" },
            "round": { "id": "round789", "name": "Final", "finished": true }
        }),
    ];
    let found = broadcast_summaries(&entries, BroadcastSection::Past);
    crate::support::wire::assert_wire("broadcasts.summaries", &found);
    assert_eq!(found[0].section, BroadcastSection::Upcoming);
    assert_eq!(found[0].starts_at, Some(1800000000000));
    assert_eq!(
        found[0].image.as_deref(),
        Some("https://image.lichess1.org/example.webp")
    );
    assert_eq!(found[1].section, BroadcastSection::Active);
    assert!(found[1].ongoing);
    assert!(found[1].image.is_none());
    assert_eq!(found[2].section, BroadcastSection::Past);
    assert!(
        broadcast_summaries(
            &[json!({ "tour": { "id": 123 } })],
            BroadcastSection::Active
        )
        .is_empty()
    );
}

const PGN: &str = "[Event \"Test Open\"]
[White \"Alpha\"]
[Black \"Beta\"]
[WhiteElo \"2500\"]
[WhiteTitle \"GM\"]
[Result \"*\"]
[GameURL \"https://lichess.org/broadcast/test/round-1/Nhw57KE3/2AJYiCJG\"]

1. e4 { [%clk 0:30:00] } 1... e5 { [%clk 0:29:40] } 2. Nf3 { [%eval 0.2] [%clk 0:29:10] } *";

#[test]
fn reads_a_broadcast_board_players_clocks_moves_and_its_chapter_id() {
    let game = broadcast_game(PGN).unwrap();
    assert_eq!(game.id, "2AJYiCJG");
    assert_eq!(game.white.name, "Alpha");
    assert_eq!(game.white.title.as_deref(), Some("GM"));
    assert_eq!(game.white.rating, Some(2500.0));
    assert_eq!(game.black.name, "Beta");
    assert_eq!(game.moves, ["e2e4", "e7e5", "g1f3"]);
    assert_eq!(game.white_clock, Some(1750.0));
    assert_eq!(game.black_clock, Some(1780.0));
    assert!(game.ongoing);
    assert_eq!(game.start_fen, INITIAL);
    // A text without a game has no moves.
    assert!(
        broadcast_game("not a game")
            .map(|g| g.moves)
            .unwrap_or_default()
            .is_empty()
    );
}

#[test]
fn keeps_the_time_control_and_rated_flag_the_tv_feed_leaves_out() {
    let details = parse_game_details(&json!({
        "id": "abcdefgh",
        "rated": true,
        "speed": "bullet",
        "clock": { "initial": 60, "increment": 0, "totalTime": 60 }
    }));
    assert_eq!(details.rated, Some(true));
    assert_eq!(details.speed, Some(Speed::Bullet.into()));
    assert_eq!(
        details.clock.map(|c| (c.initial, c.increment)),
        Some((60.0, 0.0))
    );
    let correspondence = parse_game_details(&json!({ "rated": false, "speed": "correspondence" }));
    assert_eq!(correspondence.rated, Some(false));
    assert!(correspondence.clock.is_none());
    assert_eq!(parse_game_details(&json!({ "rated": "yes" })).rated, None);
}

#[test]
fn reads_the_start_moves_and_result_from_a_game_export() {
    let game = parse_tv_game(&json!({
        "variant": "chess960",
        "initialFen": "bbqnnrkr/pppppppp/8/8/8/8/PPPPPPPP/BBQNNRKR w HFhf - 0 1",
        "moves": "e4 e5",
        "status": "mate",
        "winner": "black",
        "rated": true
    }));
    let setup = game.setup.clone().unwrap();
    assert_eq!(setup.variant, Variant::Chess960);
    assert_eq!(
        setup.fen,
        "bbqnnrkr/pppppppp/8/8/8/8/PPPPPPPP/BBQNNRKR w HFhf - 0 1"
    );
    assert_eq!(game.san, ["e4", "e5"]);
    assert_eq!(
        game.status.as_ref().map(|status| status.as_str()),
        Some("mate")
    );
    assert_eq!(game.winner, Some(kchess_domain::color::Color::Black));
    assert_eq!(game.details.rated, Some(true));
    // Crazyhouse replays, pockets and all; a variant KChess cannot play gets the board without a
    // move list.
    let house = parse_tv_game(&json!({ "variant": "crazyhouse", "moves": "e4" }));
    assert_eq!(house.setup.unwrap().variant, Variant::Crazyhouse);
    // A game from a position is standard chess from its start, which KChess plays and analyses.
    let italian = "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/5N2/PPPP1PPP/RNBQK2R b KQkq - 0 1";
    let from_position = parse_tv_game(&json!({
        "variant": "fromPosition",
        "initialFen": italian,
        "moves": "Bc5"
    }));
    let setup = from_position.setup.unwrap();
    assert_eq!(setup.variant, Variant::Standard);
    assert_eq!(setup.fen, italian);
    assert_eq!(from_position.san, ["Bc5"]);
    assert!(
        parse_tv_game(&json!({ "variant": "bughouse", "moves": "e4" }))
            .setup
            .is_none()
    );
}

/// `e4 e5 Nf3 Nc6 Bc4 Bc5` in UCI, with the feed's view (board and side) of each position.
fn line_uci() -> Vec<&'static str> {
    vec!["e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "f8c5"]
}

fn san() -> Vec<String> {
    ["e4", "e5", "Nf3", "Nc6", "Bc4", "Bc5"]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

fn key(ply: usize) -> String {
    let uci: Vec<String> = line_uci()[..ply].iter().map(|m| m.to_string()).collect();
    let fen = replay::replay_setup(Variant::Standard, INITIAL, &uci)
        .unwrap()
        .fen;
    fen.split(' ').take(2).collect::<Vec<_>>().join(" ")
}

fn standard_setup() -> Setup {
    Setup::standard()
}

#[test]
fn joins_a_lagging_export_to_the_moves_the_feed_sent_after_it() {
    // The feed joined after Nf3 and has since seen Nc6, Bc4 and Bc5; the export stops at Nc6.
    let feed = vec![key(3), key(4), key(5), key(6)];
    let live = vec![
        Some("b8c6".to_string()),
        Some("f1c4".to_string()),
        Some("f8c5".to_string()),
    ];
    let moves = align_tv_moves(&standard_setup(), &san()[..4], &feed, &live).unwrap();
    assert_eq!(moves, line_uci());
}

#[test]
fn waits_while_the_export_has_not_reached_anything_the_feed_showed() {
    let feed = vec![key(5), key(6)];
    assert!(
        align_tv_moves(
            &standard_setup(),
            &san()[..3],
            &feed,
            &[Some("f8c5".to_string())]
        )
        .is_none()
    );
}

#[test]
fn refuses_a_list_with_a_gap_or_that_ends_somewhere_else_than_the_board() {
    let feed = vec![key(3), key(4), key(5)];
    assert!(
        align_tv_moves(
            &standard_setup(),
            &san()[..3],
            &feed,
            &[Some("b8c6".to_string()), None]
        )
        .is_none()
    );
    assert!(
        align_tv_moves(
            &standard_setup(),
            &san()[..3],
            &feed,
            &[Some("b8c6".to_string()), Some("f1b5".to_string())]
        )
        .is_none()
    );
}

/// A round's PGN is split at the two blank lines that end each game, and each read sends the games
/// that have arrived: a game that is still arriving
/// waits for its separator.
#[tokio::test]
async fn a_round_feed_is_sent_per_chunk_with_the_games_that_have_arrived() {
    let (chunks_tx, chunks_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let mut chunks = Some(chunks_rx);
    let fixture = serve(move |_| match chunks.take() {
        Some(open) => Reply::Stream(open),
        None => Reply::Hang,
    })
    .await;
    let host = Arc::new(Recording::default());
    let sink = Arc::new(Sink::default());
    let spectator = Spectator::new(
        service(&fixture.base, &host),
        Arc::clone(&sink) as Arc<dyn WatchSink>,
    );
    spectator.watch_round("Round001");
    // The first game is complete; the second has only its first headers.
    chunks_tx
        .send(format!(
            "{PGN}\n\n\n[Event \"Test Open\"]\n[White \"Gamma\"]\n"
        ))
        .expect("the feed is open");
    until("the first game", || {
        sink.broadcasts.lock().unwrap().len() == 1
    })
    .await;
    // The rest of the second game arrives with its separator: one more update.
    chunks_tx
        .send("[Black \"Delta\"]\n\n1. d4 d5 *\n\n\n".to_string())
        .expect("the feed is open");
    until("the second game", || {
        sink.broadcasts.lock().unwrap().len() == 2
    })
    .await;
    let updates = sink.broadcasts.lock().unwrap().clone();
    assert_eq!(updates[0].games.len(), 1);
    assert_eq!(updates[0].games[0].white.name, "Alpha");
    assert_eq!(updates[1].games.len(), 1);
    assert_eq!(updates[1].games[0].white.name, "Gamma");
    assert_eq!(updates[1].games[0].black.name, "Delta");
    spectator.stop();
}

/// A page stops the round it was showing and opens another; the core handles the stop only after
/// the new round began (CI, 2026-11-07: an empty broadcast grid). The stop names its session, so
/// the new round keeps sending its games; stopping that one by its own session ends it.
#[tokio::test]
async fn a_stop_for_an_earlier_watch_leaves_the_newer_one_running() {
    let (chunks_tx, chunks_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let mut chunks = Some(chunks_rx);
    let fixture = serve(move |request| {
        if request.path().contains("Round002")
            && let Some(open) = chunks.take()
        {
            return Reply::Stream(open);
        }
        Reply::Hang
    })
    .await;
    let host = Arc::new(Recording::default());
    let sink = Arc::new(Sink::default());
    let spectator = Spectator::new(
        service(&fixture.base, &host),
        Arc::clone(&sink) as Arc<dyn WatchSink>,
    );
    let first = spectator.watch_round("Round001");
    until("the first round's connection", || {
        !fixture.requests().is_empty()
    })
    .await;
    let second = spectator.watch_round("Round002");
    until("both rounds' connections", || fixture.requests().len() >= 2).await;
    spectator.stop_session(first);
    chunks_tx
        .send(format!("{PGN}\n\n\n"))
        .expect("the feed is open");
    until("the newer round's game", || {
        sink.broadcasts
            .lock()
            .unwrap()
            .iter()
            .any(|update| update.session == second && update.games.len() == 1)
    })
    .await;
    spectator.stop_session(second);
    let sent = sink.broadcasts.lock().unwrap().len();
    let _ = chunks_tx.send(format!("{PGN}\n\n\n"));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(sink.broadcasts.lock().unwrap().len(), sent);
}

/// A host that keeps which client each event went to (None: every client).
#[derive(Default)]
struct Delivered(Mutex<Vec<(Option<u64>, String, Value)>>);

impl kchess_core_base::host::Host for Delivered {
    fn log(&self, _: kchess_core_base::host::Level, _: &str, _: &str) {}

    fn emit(&self, event: kchess_core_base::host::CoreEvent) {
        let name = event.name().to_string();
        self.0
            .lock()
            .unwrap()
            .push((None, name, event.into_payload().unwrap()));
    }

    fn emit_to(&self, connection: u64, event: kchess_core_base::host::CoreEvent) {
        let name = event.name().to_string();
        let payload = event.into_payload().unwrap();
        self.0
            .lock()
            .unwrap()
            .push((Some(connection), name, payload));
    }
}

/// The host's sink sends a watch's state, frames and broadcast updates as their events, to the
/// client watching when it has one, and to every client otherwise.
#[test]
fn the_hosts_sink_sends_each_update_as_its_event_to_the_client_watching() {
    use kchess_core_lichess::lichess::watch::HostSink;
    let player = json!({ "name": "Alice" });
    let state: WatchState =
        serde_json::from_value(json!({ "session": 3, "phase": "connected" })).expect("a state");
    let frame: WatchFrame = serde_json::from_value(json!({
        "session": 3, "source": "tv", "gameId": "Game0001", "white": player, "black": player,
        "orientation": "white", "fen": INITIAL, "variant": "standard", "finished": false,
    }))
    .expect("a frame");
    let update: BroadcastUpdate =
        serde_json::from_value(json!({ "session": 3, "roundId": "Round001", "games": [] }))
            .expect("an update");
    for connection in [None, Some(7)] {
        let host = Arc::new(Delivered::default());
        let sink = match connection {
            Some(to) => HostSink::to(host.clone(), to),
            None => HostSink::new(host.clone()),
        };
        sink.state(state.clone());
        sink.frame(frame.clone());
        sink.broadcast(update.clone());
        let sent: Vec<(Option<u64>, String, u64)> = host
            .0
            .lock()
            .unwrap()
            .iter()
            .map(|(to, name, payload)| (*to, name.clone(), payload["session"].as_u64().unwrap()))
            .collect();
        let expected: Vec<(Option<u64>, String, u64)> =
            ["watch:state", "watch:frame", "watch:broadcast"]
                .into_iter()
                .map(|name| (connection, name.to_string(), 3))
                .collect();
        assert_eq!(sent, expected);
    }
}

#[test]
fn every_listed_tv_channel_is_a_valid_watch_target() {
    // Atomic, Horde and Racing Kings were listed but refused by the watch validator.
    for (channel, _) in kchess_core_lichess::lichess::watch::TV_CHANNELS {
        assert!(
            check::<WatchTarget>(json!({ "channel": channel })).is_ok(),
            "{channel}"
        );
    }
}

/// The feed's positions after each of `plies`, as `tv_moves` takes them: keys, FENs as sent, and
/// the moves between them, unnamed where `unnamed` says.
fn feed_of(plies: &[usize], unnamed: &[usize]) -> (Vec<String>, Vec<String>, Vec<Option<String>>) {
    let keys = plies.iter().map(|ply| key(*ply)).collect();
    let raw = plies.iter().map(|ply| fen_after(*ply)).collect();
    let live = plies
        .windows(2)
        .map(|pair| {
            (pair[1] == pair[0] + 1 && !unnamed.contains(&pair[1]))
                .then(|| line_uci()[pair[1] - 1].to_string())
        })
        .collect();
    (keys, raw, live)
}

#[test]
fn the_moves_an_export_leaves_out_are_found_from_the_feeds_position() {
    // The export stops at e5; the feed started after Nf3 and has seen Nc6 since.
    let (feed, raw, live) = feed_of(&[3, 4], &[]);
    assert_eq!(
        tv_moves(&standard_setup(), &san()[..1], &feed, &raw, &live),
        TvMoves::Lined(line_uci()[..4].iter().map(|m| m.to_string()).collect())
    );
    // Nc6, Bc4 and Bc5 could have come Bc5 first: the exported moves show, three plies short.
    let (feed, raw, live) = feed_of(&[6], &[]);
    assert_eq!(
        tv_moves(&standard_setup(), &san()[..3], &feed, &raw, &live),
        TvMoves::Behind(line_uci()[..3].iter().map(|m| m.to_string()).collect(), 3)
    );
    // An export that does not lead to the feed's position is another game's: nothing shows.
    let (feed, raw, live) = feed_of(&[2], &[]);
    let other: Vec<String> = ["d4", "d5"].map(String::from).to_vec();
    assert_eq!(
        tv_moves(&standard_setup(), &other, &feed, &raw, &live),
        TvMoves::Unknown
    );
}

/// A line-up worked out just before the feed reconnected two plies on counted the reconnect as
/// one ply: the list said one move was missing where two were.
#[test]
fn moves_brought_up_to_a_feed_that_reconnected_count_the_plies_it_missed() {
    let lined = TvMoves::Lined(line_uci()[..3].iter().map(|m| m.to_string()).collect());
    let (_, raw, live) = feed_of(&[3, 5], &[]);
    assert_eq!(
        tv_moves_since(lined.clone(), 1, &raw, &live),
        TvMoves::Behind(line_uci()[..3].iter().map(|m| m.to_string()).collect(), 2)
    );
    let (_, raw, live) = feed_of(&[3, 4, 5], &[]);
    assert_eq!(
        tv_moves_since(lined, 1, &raw, &live),
        TvMoves::Lined(line_uci()[..5].iter().map(|m| m.to_string()).collect())
    );
}
