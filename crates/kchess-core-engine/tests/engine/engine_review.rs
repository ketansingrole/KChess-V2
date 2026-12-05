//! Game review through the scripted engine: the quick and deep passes, automatic
//! reviews that ask Lichess first, pauses, queue order, discarding an account's reviews,
//! cancellation keeping finished work, battery throttling, game links, and a computer move
//! taking the engine from a running review.

use crate::support;
use kchess_core_engine::time::now_ms;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use kchess_core_engine::engine::review::{
    Pause, ReviewEval, ReviewRequest, ReviewStore, Reviews, StoredReview,
};
use kchess_core_engine::engine::scheduler::Scheduler;
use kchess_core_engine::engine::search::Search;
use serde_json::json;
use support::reviews::{GameRow, ReviewDb, ScriptedHost, settings};
use support::{Recording, context, fake_path, log_path, received, scheduler, wait_until};

const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
/// 3. Qh5 Nf6?? 4. Qxf7#: Black's third move loses (the scripted engine sees it as a blunder).
const SCHOLARS: [&str; 7] = ["e2e4", "e7e5", "f1c4", "b8c6", "d1h5", "g8f6", "h5f7"];
const WAIT: Duration = Duration::from_secs(30);

struct Rig {
    reviews: Reviews,
    host: Arc<ScriptedHost>,
    store: Arc<ReviewDb>,
    recording: Arc<Recording>,
    log: PathBuf,
}

/// Reviews with the engine `mode` on `scheduler`, storing into a fresh profile.
fn rig_on(scheduler: Arc<Scheduler>, mode: &str, name: &str, auto: &str, on_battery: bool) -> Rig {
    let store = ReviewDb::new();
    let recording = support::host();
    let log = log_path(name);
    let mut ctx = context(&recording, scheduler, mode, &log);
    // The scripted engine stands in for Fairy-Stockfish too (the command ignores the path).
    let mut locations = support::locations();
    locations.variant = PathBuf::from(fake_path());
    ctx.locations = Arc::new(locations);
    let reviews = Reviews::new(ctx, store.database.clone());
    let host = ScriptedHost::new(store.clone(), settings(auto, on_battery));
    reviews.setup_reviews(host.clone());
    Rig {
        reviews,
        host,
        store,
        recording,
        log,
    }
}

fn rig(mode: &str, name: &str, battery: bool, auto: &str, on_battery: bool) -> Rig {
    rig_on(scheduler(4, battery), mode, name, auto, on_battery)
}

fn moves(list: &[&str]) -> Vec<String> {
    list.iter().map(|mv| (*mv).to_string()).collect()
}

fn request(list: &[&str]) -> ReviewRequest {
    ReviewRequest {
        fen: START.to_string(),
        moves: moves(list),
        game_id: None,
        account: None,
        variant: None,
    }
}

/// The key the store and the queue give a review of these moves.
fn key_of(fen: &str, list: &[&str]) -> String {
    kchess_domain::records::review::review_key(fen, list, None)
}

fn updates_of(rig: &Rig) -> Vec<StoredReview> {
    rig.host
        .updates
        .lock()
        .expect("updates")
        .iter()
        .map(|update| update.review.clone())
        .collect()
}

#[tokio::test]
async fn a_quick_pass_shows_first_then_the_deep_pass_completes_and_finds_the_blunder() {
    let rig = rig("review", "scholar", false, "off", true);
    assert!(
        rig.reviews
            .request_review(request(&SCHOLARS))
            .await
            .expect("the request")
            .is_none()
    );
    let quick = wait_until(WAIT, "the quick pass", || {
        updates_of(&rig)
            .into_iter()
            .find(|review| !review.complete && review.evals.iter().all(Option::is_some))
    })
    .await;
    let (last, scored) = quick.evals.split_last().expect("positions");
    assert!(scored.iter().flatten().all(|eval| eval.depth == Some(10.0)));
    assert!(last.is_some());
    let full = wait_until(WAIT, "the deep pass", || {
        rig.host.complete_updates().into_iter().next()
    })
    .await;
    let (last, scored) = full.evals.split_last().expect("positions");
    assert!(scored.iter().flatten().all(|eval| eval.depth == Some(18.0)));
    // Checkmate needs no engine.
    assert_eq!(
        last,
        &Some(ReviewEval {
            mate: Some(0.0),
            ..ReviewEval::default()
        })
    );
    let analysis =
        serde_json::to_value(kchess_domain::review::analyse(&full).expect("an analysis"))
            .expect("json");
    assert_eq!(analysis["black"]["blunder"], json!(1), "Nf6 is the blunder");
    assert_eq!(
        full.evals[5]
            .as_ref()
            .and_then(|eval| eval.best.clone())
            .as_deref(),
        Some("d8e7")
    );
    rig.reviews.stop_reviews().await;
}

/// A review asked for while the queue was deciding it had nothing to do found it still running
/// and left the work to it; the queue then stopped without looking again, so the review waited
/// for the five-minute recheck.
#[tokio::test]
async fn a_review_asked_for_while_the_queue_finds_nothing_still_runs() {
    let store = ReviewDb::new();
    let recording = support::host();
    let log = log_path("asked-while-idle");
    let ctx = context(&recording, scheduler(4, false), "review", &log);
    let reviews = Reviews::new(ctx, store.database.clone());
    let host = ScriptedHost::new(store.clone(), settings("recent", true));
    let (release, held) = tokio::sync::oneshot::channel();
    *host.hold_settings.lock().expect("hold") = Some(held);
    // The queue's pass starts and waits in its settings read, with no game to review.
    reviews.setup_reviews(host.clone());
    wait_until(WAIT, "the queue's pass", || {
        (host
            .settings_reads
            .load(std::sync::atomic::Ordering::SeqCst)
            > 0)
        .then_some(())
    })
    .await;
    reviews
        .request_review(request(&SCHOLARS))
        .await
        .expect("the request");
    let _ = release.send(());
    wait_until(WAIT, "the asked-for review", || {
        host.complete_updates().into_iter().next()
    })
    .await;
    reviews.stop_reviews().await;
}

/// A pass paused by a live game leaves its queue for the recheck: restarting at once for a
/// queued review would spin, pass after pass, until the game ended.
#[tokio::test]
async fn a_review_asked_for_during_a_live_game_waits_without_spinning() {
    let rig = rig("review", "asked-while-online", false, "off", true);
    *rig.host.busy.lock().expect("busy") = Some(Pause::Online);
    rig.reviews
        .request_review(request(&SCHOLARS))
        .await
        .expect("the request");
    tokio::time::sleep(Duration::from_millis(500)).await;
    let passes = rig.host.statuses.lock().expect("statuses").len();
    assert!(passes < 20, "{passes} passes in half a second");
    assert!(rig.host.complete_updates().is_empty());
    *rig.host.busy.lock().expect("busy") = None;
    rig.reviews.reviews_changed();
    wait_until(WAIT, "the review once the game is over", || {
        rig.host.complete_updates().into_iter().next()
    })
    .await;
    rig.reviews.stop_reviews().await;
}

/// A review step that panicked ended the queue's pass but left its game named as the running
/// review: asking for that game again joined the dead job, so it was never reviewed.
#[tokio::test]
async fn a_review_that_panicked_runs_when_asked_for_again() {
    let rig = rig("review", "panicked-review", false, "off", true);
    // The review's first update, once it runs, panics.
    rig.host
        .panic_on_update
        .store(true, std::sync::atomic::Ordering::SeqCst);
    rig.reviews
        .request_review(request(&SCHOLARS))
        .await
        .expect("the request");
    wait_until(WAIT, "the failed pass", || {
        rig.recording.logged("a review step panicked").then_some(())
    })
    .await;
    rig.reviews
        .request_review(request(&SCHOLARS))
        .await
        .expect("the second request");
    wait_until(WAIT, "the review asked for again", || {
        rig.host.complete_updates().into_iter().next()
    })
    .await;
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn a_request_for_a_finished_review_answers_from_the_store() {
    let rig = rig("review", "stored", false, "off", true);
    rig.reviews
        .request_review(request(&SCHOLARS))
        .await
        .expect("the request");
    wait_until(WAIT, "the complete review", || {
        rig.host.complete_updates().into_iter().next()
    })
    .await;
    let stored = rig
        .reviews
        .request_review(request(&SCHOLARS))
        .await
        .expect("the request")
        .expect("the stored review");
    assert!(stored.complete);
    support::wire::assert_wire_steady("reviewRequest.stored", &stored, &["updatedAt", "engine"]);
    let update = rig
        .host
        .updates
        .lock()
        .expect("updates")
        .iter()
        .find(|update| update.review.complete)
        .cloned()
        .expect("the complete update");
    support::wire::assert_wire_steady(
        "review-update.complete",
        &update,
        &["review/updatedAt", "review/engine"],
    );
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn automatic_reviews_ask_lichess_first_and_review_variants_by_their_rules() {
    let rig = rig("review", "auto", false, "recent", true);
    // One clock reading, so the games are newest first in the order they are added.
    let now = now_ms();
    rig.store.add_game(GameRow {
        id: "scholar1".into(),
        account: "tester".into(),
        moves: "e4 e5 Qh5 Nc6 Bc4 Nf6 Qxf7#".into(),
        pgn: None,
        perf: "blitz".into(),
        created_at: now,
    });
    // Crazyhouse, with a drop that standard rules would stop at; Fairy-Stockfish reviews it.
    rig.store.add_game(GameRow {
        id: "zh1".into(),
        account: "tester".into(),
        moves: "e4 d5 exd5 Qxd5 Nc3 Qa5 P@d4".into(),
        pgn: None,
        perf: "crazyhouse".into(),
        created_at: now - 1,
    });
    // Chess960, which Stockfish reviews.
    rig.store.add_game(GameRow {
        id: "c960".into(),
        account: "tester".into(),
        moves: "e4 e5".into(),
        pgn: None,
        perf: "chess960".into(),
        created_at: now - 2,
    });
    // Older than the recent games reviewed: neither reviewed nor looked up.
    rig.store.add_game(GameRow {
        id: "old1".into(),
        account: "tester".into(),
        moves: "d4 d5".into(),
        pgn: None,
        perf: "blitz".into(),
        created_at: now - 40 * 86_400_000,
    });
    // A game from a set position, which is not reviewed: Lichess is not asked for it either.
    rig.store.add_game(GameRow {
        id: "setup1".into(),
        account: "tester".into(),
        moves: "e4 e5".into(),
        pgn: None,
        perf: "fromPosition".into(),
        created_at: now - 3,
    });
    rig.reviews.reviews_changed();
    let host = rig.host.clone();
    let reviewed = |id: &'static str| {
        let host = host.clone();
        move || {
            host.complete_updates()
                .into_iter()
                .find(|review| review.game_id.as_deref() == Some(id))
        }
    };
    let done = wait_until(WAIT, "the automatic review", reviewed("scholar1")).await;
    assert!(rig.store.linked("scholar1", &done.key));
    let crazyhouse = wait_until(WAIT, "the Crazyhouse review", reviewed("zh1")).await;
    assert_eq!(crazyhouse.moves.len(), 7, "every move, the drop too");
    assert_eq!(crazyhouse.moves.last().map(String::as_str), Some("P@d4"));
    assert!(crazyhouse.fen.contains('['), "{}", crazyhouse.fen);
    support::wire::assert_wire_steady("review.crazyhouse", &crazyhouse, &["updatedAt", "engine"]);
    let chess960 = wait_until(WAIT, "the Chess960 review", reviewed("c960")).await;
    assert_eq!(chess960.moves, moves(&["e2e4", "e7e5"]));
    // Lichess is asked first, for all of them at once.
    assert_eq!(
        *rig.host.fetched.lock().expect("fetched"),
        vec![(
            "tester".to_string(),
            vec![
                "scholar1".to_string(),
                "zh1".to_string(),
                "c960".to_string()
            ]
        )]
    );
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn automatic_reviews_wait_while_the_engine_is_needed_and_stop_when_switched_off() {
    let rig = rig("review", "waiting", false, "all", true);
    rig.store.add_game(GameRow {
        id: "waiting1".into(),
        account: "tester".into(),
        moves: "d4 d5 c4".into(),
        pgn: None,
        perf: "blitz".into(),
        created_at: now_ms(),
    });
    *rig.host.busy.lock().expect("busy") = Some(Pause::Engine);
    rig.reviews.reviews_changed();
    wait_until(WAIT, "the engine pause", || {
        (rig.host.last_status()?.paused == Some(Pause::Engine)).then_some(())
    })
    .await;
    assert!(rig.host.complete_updates().is_empty());
    *rig.host.busy.lock().expect("busy") = None;
    *rig.host.settings.lock().expect("settings") = settings("off", true);
    rig.reviews.reviews_changed();
    wait_until(WAIT, "the off pause", || {
        (rig.host.last_status()?.paused == Some(Pause::Off)).then_some(())
    })
    .await;
    assert!(rig.host.complete_updates().is_empty());
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn battery_power_pauses_automatic_reviews_unless_allowed() {
    let rig = rig("review", "battery", true, "all", false);
    rig.reviews.reviews_changed();
    wait_until(WAIT, "the battery pause", || {
        (rig.host.last_status()?.paused == Some(Pause::Battery)).then_some(())
    })
    .await;
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn the_most_recent_request_is_reviewed_first() {
    let rig = rig("review", "order", false, "off", true);
    // Lichess is busy with a live game: nothing starts, so both requests queue.
    *rig.host.busy.lock().expect("busy") = Some(Pause::Online);
    rig.reviews
        .request_review(request(&SCHOLARS))
        .await
        .expect("first");
    let second = ["e2e4", "e7e5", "g1f3"];
    rig.reviews
        .request_review(request(&second))
        .await
        .expect("second");
    wait_until(WAIT, "both reviews queued", || {
        (rig.reviews.review_status().waiting == 2).then_some(())
    })
    .await;
    *rig.host.busy.lock().expect("busy") = None;
    rig.reviews.reviews_changed();
    wait_until(WAIT, "both reviews", || {
        (rig.host.complete_updates().len() >= 2).then_some(())
    })
    .await;
    let completed = rig.host.complete_updates();
    assert_eq!(
        completed[0].moves,
        moves(&second),
        "the game asked for last goes first"
    );
    assert_eq!(completed[1].moves, moves(&SCHOLARS));
    rig.reviews.stop_reviews().await;
}

/// Regression: the queue once yielded to *any* queued request, so a running review and a
/// queued one gave way to each other forever and neither finished. A review now yields only to
/// a request made after it.
#[tokio::test]
async fn two_requested_reviews_both_finish_instead_of_yielding_to_each_other() {
    let rig = rig("slow-review", "no-livelock", false, "off", true);
    rig.reviews
        .request_review(request(&SCHOLARS))
        .await
        .expect("first");
    // The quick pass is published while the deep pass still runs: the second request overlaps it.
    wait_until(WAIT, "the first review's quick pass", || {
        updates_of(&rig)
            .iter()
            .any(|review| !review.complete)
            .then_some(())
    })
    .await;
    assert!(
        rig.host.complete_updates().is_empty(),
        "the first review is still running"
    );
    let second = ["e2e4", "e7e5", "g1f3"];
    rig.reviews
        .request_review(request(&second))
        .await
        .expect("second");
    wait_until(WAIT, "both reviews", || {
        (rig.host.complete_updates().len() >= 2).then_some(())
    })
    .await;
    let completed = rig.host.complete_updates();
    assert_eq!(
        completed[0].moves,
        moves(&second),
        "the newer request goes first"
    );
    assert_eq!(
        completed[1].moves,
        moves(&SCHOLARS),
        "then the first one finishes"
    );
    rig.reviews.stop_reviews().await;
}

/// A live game starting mid-review stops it: what was done is kept, but no window is told
/// until the game is over.
#[tokio::test]
async fn a_review_interrupted_by_a_live_game_tells_no_window() {
    let rig = rig("slow-review", "live-interrupt", false, "off", true);
    rig.reviews
        .request_review(request(&SCHOLARS))
        .await
        .expect("the request");
    wait_until(WAIT, "the review to search", || {
        received(&rig.log)
            .iter()
            .any(|line| line.starts_with("go "))
            .then_some(())
    })
    .await;
    *rig.host.busy.lock().expect("busy") = Some(Pause::Online);
    let before = updates_of(&rig).len();
    wait_until(WAIT, "the review to pause", || {
        let status = rig.reviews.review_status();
        (status.current.is_none() && status.paused == Some(Pause::Online)).then_some(())
    })
    .await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        updates_of(&rig).len(),
        before,
        "no review reached a window during the live game"
    );
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn discarding_an_account_drops_its_queued_reviews() {
    let rig = rig("review", "discard-queued", false, "off", true);
    rig.store.add_account("tester");
    *rig.host.busy.lock().expect("busy") = Some(Pause::Online);
    let mut queued = request(&SCHOLARS);
    queued.account = Some("tester".into());
    queued.game_id = Some("g1".into());
    rig.reviews
        .request_review(queued)
        .await
        .expect("the request");
    wait_until(WAIT, "the queued review", || {
        (rig.reviews.review_status().waiting == 1).then_some(())
    })
    .await;
    rig.reviews.discard_account_reviews(&["TESTER".to_string()]);
    assert_eq!(rig.reviews.review_status().waiting, 0);
    *rig.host.busy.lock().expect("busy") = None;
    rig.reviews.reviews_changed();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(
        updates_of(&rig).is_empty(),
        "nothing was reviewed for the discarded account"
    );
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn discarding_an_account_while_its_review_runs_stores_nothing_more() {
    let rig = rig("stall", "discard-running", false, "off", true);
    rig.store.add_account("tester");
    let mut running = request(&SCHOLARS);
    running.account = Some("tester".into());
    running.game_id = Some("g1".into());
    rig.reviews
        .request_review(running)
        .await
        .expect("the request");
    // The quick pass finishes; the deep pass stalls in the engine.
    wait_until(WAIT, "the quick pass", || {
        updates_of(&rig)
            .into_iter()
            .find(|review| !review.complete && review.evals.iter().all(Option::is_some))
    })
    .await;
    rig.reviews.discard_account_reviews(&["tester".to_string()]);
    wait_until(WAIT, "the discarded review to end", || {
        (rig.host.last_status()?.current.is_none()).then_some(())
    })
    .await;
    let written = updates_of(&rig).len();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        updates_of(&rig).len(),
        written,
        "no output after the discard"
    );
    assert!(
        received(&rig.log).iter().any(|line| line == "stop"),
        "the engine was stopped"
    );
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn cancelling_keeps_the_finished_quick_pass_and_is_not_complete() {
    let rig = rig("stall", "cancel", false, "off", true);
    rig.reviews
        .request_review(request(&SCHOLARS))
        .await
        .expect("the request");
    let key = key_of(START, &SCHOLARS);
    wait_until(WAIT, "the quick pass", || {
        updates_of(&rig)
            .into_iter()
            .find(|review| !review.complete && review.evals.iter().all(Option::is_some))
    })
    .await;
    rig.reviews.cancel_review(&key);
    wait_until(WAIT, "the cancelled review to end", || {
        (rig.host.last_status()?.current.is_none()).then_some(())
    })
    .await;
    // Named as cancelled: a command line waiting for it (`kchess-cli review`) waited for ever.
    assert_eq!(
        rig.host.last_status().and_then(|status| status.cancelled),
        Some(key.clone())
    );
    let stored = rig.store.review(&key).expect("the partial review is kept");
    assert!(!stored.complete, "an interrupted review is never complete");
    assert!(stored.evals.iter().all(Option::is_some));
    // The last position is the mate, which needs no engine; the others keep the quick pass.
    let (_, scored) = stored.evals.split_last().expect("positions");
    assert!(scored.iter().flatten().all(|eval| eval.depth == Some(10.0)));
    assert!(received(&rig.log).iter().any(|line| line == "stop"));
    rig.reviews.stop_reviews().await;
}

/// A review asked again just after it was stopped, while its engine still winds down, runs: the
/// request joined the stopped job, which ended without queueing anything, so a command line
/// waiting for the review waited for ever.
#[tokio::test]
async fn a_review_asked_again_as_it_stops_runs_again() {
    let rig = rig("stall-late", "ask-again", false, "off", true);
    rig.reviews
        .request_review(request(&SCHOLARS))
        .await
        .expect("the request");
    let key = key_of(START, &SCHOLARS);
    wait_until(WAIT, "the quick pass", || {
        updates_of(&rig)
            .into_iter()
            .find(|review| !review.complete && review.evals.iter().all(Option::is_some))
    })
    .await;
    let searches = |rig: &Rig| {
        received(&rig.log)
            .iter()
            .filter(|line| line.starts_with("go "))
            .count()
    };
    let before = searches(&rig);
    rig.reviews.cancel_review(&key);
    rig.reviews
        .request_review(request(&SCHOLARS))
        .await
        .expect("the request again");
    wait_until(WAIT, "the review to run again", || {
        (searches(&rig) > before).then_some(())
    })
    .await;
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn battery_power_limits_the_threads_a_review_may_use() {
    let rig = rig("review", "battery-threads", true, "off", true);
    rig.reviews
        .request_review(request(&["e2e4", "e7e5"]))
        .await
        .expect("the request");
    wait_until(WAIT, "the review", || {
        rig.host.complete_updates().into_iter().next()
    })
    .await;
    assert!(
        received(&rig.log)
            .iter()
            .any(|line| line == "setoption name Threads value 2")
    );
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn a_cached_lichess_review_is_linked_to_the_requesting_game() {
    let rig = rig("review", "links", false, "off", true);
    let key = key_of(START, &["e2e4", "e7e5"]);
    rig.store.put(StoredReview {
        key: key.clone(),
        fen: START.into(),
        moves: moves(&["e2e4", "e7e5"]),
        source: kchess_contracts::types::ReviewSource::Lichess,
        engine: None,
        evals: vec![None, None, None],
        depth: 0,
        complete: true,
        updated_at: 1,
        game_id: None,
        judgments: None,
        accuracy: None,
        variant: None,
        rest: kchess_domain::records::review::Unread::default(),
    });
    let mut asking = request(&["e2e4", "e7e5"]);
    asking.game_id = Some("Game0002".into());
    let stored = rig
        .reviews
        .request_review(asking)
        .await
        .expect("the request")
        .expect("the cached review");
    assert_eq!(stored.game_id.as_deref(), Some("Game0002"));
    support::wire::assert_wire_steady("reviewRequest.linked", &stored, &["updatedAt", "engine"]);
    assert!(
        rig.store.linked("Game0002", &key),
        "linked before the cached review is returned"
    );
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn identical_queued_searches_keep_an_association_for_each_game() {
    let rig = rig("review", "associations", false, "off", true);
    *rig.host.busy.lock().expect("busy") = Some(Pause::Online);
    let key = key_of(START, &SCHOLARS);
    for game in ["Game0001", "Game0002"] {
        let mut asking = request(&SCHOLARS);
        asking.game_id = Some(game.into());
        rig.reviews
            .request_review(asking)
            .await
            .expect("the request");
    }
    assert!(rig.store.linked("Game0001", &key));
    assert!(rig.store.linked("Game0002", &key));
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn a_request_for_an_account_that_is_gone_stores_nothing() {
    let rig = rig("review", "gone", false, "off", true);
    let mut asking = request(&SCHOLARS);
    asking.account = Some("gone".into());
    asking.game_id = Some("g9".into());
    assert!(
        rig.reviews
            .request_review(asking)
            .await
            .expect("the request")
            .is_none()
    );
    assert!(rig.store.review(&key_of(START, &SCHOLARS)).is_none());
    rig.reviews.stop_reviews().await;
}

/// A pass that finds nothing to review, with no review engine open, leaves only its recheck:
/// the engine's idle countdown closes nothing then, and lived on for a minute after every
/// automatic look (the memory benchmarks counted it on loaded Windows runners, 2026-11-10).
#[tokio::test]
async fn a_pass_with_no_engine_open_leaves_no_idle_countdown() {
    let rig = rig("review", "no-idle-countdown", false, "all", true);
    let alive = || {
        tokio::runtime::Handle::current()
            .metrics()
            .num_alive_tasks()
    };
    // Only `setup_reviews`' recheck timer runs.
    assert_eq!(alive(), 1, "the recheck timer alone");
    rig.reviews.reviews_changed();
    wait_until(WAIT, "the pass to find nothing", || {
        (rig.host.last_status()?.waiting == 0).then_some(())
    })
    .await;
    // The pass ends just after its status: then only the later recheck's timer is left.
    wait_until(WAIT, "the later recheck alone, no idle countdown", || {
        (alive() == 1).then_some(())
    })
    .await;
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn a_finished_review_is_not_queued_again_automatically() {
    let rig = rig("review", "finished", false, "all", true);
    rig.store.add_game(GameRow {
        id: "done1".into(),
        account: "tester".into(),
        moves: "e4 e5".into(),
        pgn: None,
        perf: "blitz".into(),
        created_at: now_ms(),
    });
    // Reviewed by hand first (the analysis board): the game is linked to the finished review.
    let mut asking = request(&["e2e4", "e7e5"]);
    asking.game_id = Some("done1".into());
    rig.reviews
        .request_review(asking)
        .await
        .expect("the request");
    wait_until(WAIT, "the finished review", || {
        rig.host.complete_updates().into_iter().next()
    })
    .await;
    let finished = updates_of(&rig).len();
    rig.reviews.reviews_changed();
    wait_until(WAIT, "the queue to look again", || {
        (rig.host.last_status()?.waiting == 0).then_some(())
    })
    .await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        updates_of(&rig).len(),
        finished,
        "the finished game is not reviewed again"
    );
    assert!(
        rig.host.fetched.lock().expect("fetched").is_empty(),
        "nor looked up on Lichess"
    );
    rig.reviews.stop_reviews().await;
}

#[tokio::test]
async fn a_computer_move_takes_the_engine_from_a_running_review() {
    let shared = scheduler(4, false);
    let rig = rig_on(Arc::clone(&shared), "stall", "preempt", "off", true);
    rig.reviews
        .request_review(request(&SCHOLARS))
        .await
        .expect("the request");
    wait_until(WAIT, "the quick pass", || {
        updates_of(&rig)
            .into_iter()
            .find(|review| !review.complete && review.evals.iter().all(Option::is_some))
    })
    .await;
    let search_log = log_path("preempt-search");
    let search = Search::new(context(
        &rig.recording,
        Arc::clone(&shared),
        "search",
        &search_log,
    ));
    let mv = tokio::time::timeout(
        Duration::from_secs(20),
        search.best_move(json!([]), "max", &fake_path(), json!({ "movetime": 50 })),
    )
    .await
    .expect("the computer is not kept waiting")
    .expect("a move");
    assert_eq!(mv, "e2e4");
    assert!(
        received(&rig.log).iter().any(|line| line == "stop"),
        "the review was stopped"
    );
    assert!(
        rig.host.complete_updates().is_empty(),
        "the interrupted review did not complete"
    );
    rig.reviews.stop_reviews().await;
}

/// A game whose moves were reviewed already, on the analysis board without the game, is linked
/// to that review instead of being reviewed again.
#[tokio::test]
async fn a_game_already_reviewed_without_it_is_linked_to_the_review() {
    let rig = rig("review", "linked", false, "all", true);
    let key = key_of(START, &["e2e4", "e7e5"]);
    rig.store.put(stored(
        &["e2e4", "e7e5"],
        kchess_contracts::types::ReviewSource::Local,
    ));
    rig.store.add_game(GameRow {
        id: "done2".into(),
        account: "tester".into(),
        moves: "e4 e5".into(),
        pgn: None,
        perf: "blitz".into(),
        created_at: now_ms(),
    });
    rig.reviews.reviews_changed();
    wait_until(WAIT, "the game linked to its review", || {
        rig.store.linked("done2", &key).then_some(())
    })
    .await;
    assert_eq!(
        rig.store.review(&key).and_then(|review| review.game_id),
        Some("done2".to_string())
    );
    assert!(updates_of(&rig).is_empty(), "nothing is reviewed again");
    rig.reviews.stop_reviews().await;
}

/// A review of these moves as an earlier session stored it.
fn stored(list: &[&str], source: kchess_contracts::types::ReviewSource) -> StoredReview {
    StoredReview {
        key: key_of(START, list),
        fen: START.into(),
        moves: moves(list),
        source,
        engine: None,
        evals: vec![None; list.len() + 1],
        depth: 0,
        complete: true,
        updated_at: 1,
        game_id: None,
        judgments: None,
        accuracy: None,
        variant: None,
        rest: kchess_domain::records::review::Unread::default(),
    }
}

/// How many times the engine has been told a new game starts.
fn new_games(rig: &Rig) -> usize {
    received(&rig.log)
        .iter()
        .filter(|line| *line == "ucinewgame")
        .count()
}

/// Games are marked as looked up on Lichess only while the lookup is still wanted.
#[tokio::test]
async fn games_are_marked_checked_only_while_wanted() {
    let store = ReviewDb::new();
    store.add_game(GameRow {
        id: "g1".into(),
        account: "tester".into(),
        moves: "e4 e5".into(),
        pgn: None,
        perf: "blitz".into(),
        created_at: now_ms(),
    });
    let reviews = ReviewStore::new(store.database.clone());
    let ids = ["g1".to_string()];
    let checked = || async {
        reviews
            .games_to_review(&["tester".to_string()], 0)
            .await
            .expect("games")[0]
            .checked
    };
    assert!(
        !reviews
            .mark_checked_if(&ids, &|| false)
            .await
            .expect("mark")
    );
    assert!(!checked().await);
    assert!(reviews.mark_checked_if(&ids, &|| true).await.expect("mark"));
    assert!(checked().await);
}

/// Moves past the first that does not play are left out: the review of the moves before it is
/// the one found.
#[tokio::test]
async fn the_review_of_the_moves_that_play_is_found() {
    let rig = rig("review", "get-review", false, "off", true);
    rig.store.put(stored(
        &["e2e4", "e7e5"],
        kchess_contracts::types::ReviewSource::Local,
    ));
    let found = rig
        .reviews
        .get_review(START, &moves(&["e2e4", "e7e5", "e1e8", "g1f3"]), None)
        .await
        .expect("the read")
        .expect("the review of the moves that play");
    assert_eq!(found.key, key_of(START, &["e2e4", "e7e5"]));
    rig.reviews.stop_reviews().await;
}

/// A finished Lichess review is the answer: nothing is queued, so no window hears of a status.
#[tokio::test]
async fn a_finished_lichess_review_is_answered_without_queueing() {
    let rig = rig("review", "lichess-finished", false, "off", true);
    rig.store.put(stored(
        &["e2e4", "e7e5"],
        kchess_contracts::types::ReviewSource::Lichess,
    ));
    let answer = rig
        .reviews
        .request_review(request(&["e2e4", "e7e5"]))
        .await
        .expect("the request")
        .expect("the stored review");
    assert!(answer.complete);
    assert!(rig.host.statuses.lock().expect("statuses").is_empty());
    rig.reviews.stop_reviews().await;
}

/// A finished review made here, asked for again, is checked against the engine: it runs again
/// (and finds nothing to search when the engine is the same).
#[tokio::test]
async fn a_finished_review_asked_for_again_is_checked_against_the_engine() {
    let rig = rig("review", "finished-again", false, "off", true);
    rig.reviews
        .request_review(request(&["e2e4", "e7e5"]))
        .await
        .expect("the request");
    wait_until(WAIT, "the complete review", || {
        rig.host.complete_updates().into_iter().next()
    })
    .await;
    let before = new_games(&rig);
    assert!(
        rig.reviews
            .request_review(request(&["e2e4", "e7e5"]))
            .await
            .expect("the request")
            .is_some_and(|review| review.complete)
    );
    wait_until(WAIT, "the review run again", || {
        (new_games(&rig) > before).then_some(())
    })
    .await;
    rig.reviews.stop_reviews().await;
}

/// The engine being replaced stops the running review and closes its engine at once.
#[tokio::test]
async fn restarting_the_review_engine_stops_the_review_and_its_engine() {
    let rig = rig("stall", "restart", false, "off", true);
    rig.reviews
        .request_review(request(&SCHOLARS))
        .await
        .expect("the request");
    wait_until(WAIT, "the quick pass", || {
        updates_of(&rig)
            .into_iter()
            .find(|review| !review.complete && review.evals.iter().all(Option::is_some))
    })
    .await;
    assert!(!rig.recording.logged("Engine stopped"));
    rig.reviews.restart_review_engine();
    assert!(rig.recording.logged("Engine stopped"), "the engine closed");
    wait_until(WAIT, "the review to stop", || {
        (rig.host.last_status()?.current.is_none()).then_some(())
    })
    .await;
    assert!(rig.host.complete_updates().is_empty());
    // Named as stopped: a command line waiting for it waited for ever.
    assert_eq!(
        rig.host.last_status().and_then(|status| status.cancelled),
        Some(key_of(START, &SCHOLARS))
    );
    rig.reviews.stop_reviews().await;
}

/// A review that fails (here: its engine cannot be found) closes the engine left open.
#[tokio::test]
async fn a_failed_review_closes_the_engine_left_open() {
    let rig = rig("review", "failed-closes", false, "off", true);
    rig.reviews
        .request_review(request(&["e2e4", "e7e5"]))
        .await
        .expect("the request");
    wait_until(WAIT, "the complete review", || {
        rig.host.complete_updates().into_iter().next()
    })
    .await;
    rig.host.settings.lock().expect("settings").engine_path = "/no/such/engine".into();
    rig.reviews
        .request_review(request(&["d2d4", "d7d5"]))
        .await
        .expect("the request");
    wait_until(WAIT, "the failed review", || rig.host.last_status()?.failed).await;
    assert!(rig.recording.logged("Engine stopped"), "the engine closed");
    rig.reviews.stop_reviews().await;
}

/// A review whose stored copy cannot be read once its turn comes fails, said with its key, so
/// whoever waits for it (`kchess-cli review`) stops waiting: it was dropped with a log line.
#[tokio::test]
async fn a_review_whose_store_fails_as_it_starts_is_reported_failed() {
    let rig = rig("review", "store-fails", false, "off", true);
    *rig.host.busy.lock().expect("busy") = Some(Pause::Online);
    rig.reviews
        .request_review(request(&SCHOLARS))
        .await
        .expect("the request");
    wait_until(WAIT, "the review queued", || {
        (rig.reviews.review_status().waiting == 1).then_some(())
    })
    .await;
    rig.store
        .database
        .write(|c| {
            c.db.execute_batch("ALTER TABLE reviews RENAME TO reviews_gone")
                .map_err(|cause| kchess_contracts::CoreError::new(cause.to_string()))
        })
        .expect("the store breaks");
    *rig.host.busy.lock().expect("busy") = None;
    rig.reviews.reviews_changed();
    let failed = wait_until(WAIT, "the failed review", || rig.host.last_status()?.failed).await;
    assert_eq!(failed.key, key_of(START, &SCHOLARS));
    rig.reviews.stop_reviews().await;
}

/// Two requested reviews that both fail before the queue reports are each said failed, by
/// key: the status held one failure, and the second replaced the first unsaid, so whoever
/// waited for the first (`kchess-cli review`) waited for good.
#[tokio::test]
async fn each_failed_review_is_said_failed() {
    let rig = rig("review", "each-failed", false, "off", true);
    rig.host.settings.lock().expect("settings").engine_path = "/no/such/engine".into();
    *rig.host.busy.lock().expect("busy") = Some(Pause::Online);
    let second = ["d2d4", "d7d5"];
    for line in [&SCHOLARS[..], &second[..]] {
        rig.reviews
            .request_review(request(line))
            .await
            .expect("the request");
    }
    wait_until(WAIT, "both reviews queued", || {
        (rig.reviews.review_status().waiting == 2).then_some(())
    })
    .await;
    *rig.host.busy.lock().expect("busy") = None;
    rig.reviews.reviews_changed();
    let failed = || -> Vec<String> {
        let mut keys: Vec<String> = Vec::new();
        for status in rig.host.statuses.lock().expect("statuses").iter() {
            if let Some(failed) = &status.failed
                && !keys.contains(&failed.key)
            {
                keys.push(failed.key.clone());
            }
        }
        keys
    };
    // The latest request runs first, so the second fails before the first: waiting for one and
    // then looking for the other raced the other's failure (Windows CI). Each must be said; one
    // replaced unsaid never is, and the wait runs out.
    wait_until(WAIT, "both failures", || {
        let failed = failed();
        (failed.contains(&key_of(START, &second)) && failed.contains(&key_of(START, &SCHOLARS)))
            .then_some(())
    })
    .await;
    rig.reviews.stop_reviews().await;
}

/// A requested review the engine leaves without scores is said failed, by key, and what it
/// found is kept: it was only skipped, so `kchess-cli review` waited for good.
#[tokio::test]
async fn a_review_left_without_scores_is_said_failed() {
    let rig = rig("scoreless", "scoreless", false, "off", true);
    rig.reviews
        .request_review(request(&["e2e4", "e7e5"]))
        .await
        .expect("the request");
    let failed = wait_until(WAIT, "the failed review", || rig.host.last_status()?.failed).await;
    assert_eq!(failed.key, key_of(START, &["e2e4", "e7e5"]));
    assert!(
        rig.host.complete_updates().is_empty(),
        "nothing complete without scores"
    );
    rig.reviews.stop_reviews().await;
}

/// Offline, the automatic reviews mark the games looked up and review them here at once.
#[tokio::test]
async fn automatic_reviews_review_locally_when_lichess_cannot_be_reached() {
    let rig = rig("review", "offline-lookup", false, "all", true);
    rig.host
        .fail_lookups
        .store(true, std::sync::atomic::Ordering::SeqCst);
    rig.store.add_game(GameRow {
        id: "offline1".into(),
        account: "tester".into(),
        moves: "e4 e5".into(),
        pgn: None,
        perf: "blitz".into(),
        created_at: now_ms(),
    });
    rig.reviews.reviews_changed();
    let done = wait_until(WAIT, "the local review", || {
        rig.host
            .complete_updates()
            .into_iter()
            .find(|review| review.game_id.as_deref() == Some("offline1"))
    })
    .await;
    assert!(rig.store.linked("offline1", &done.key));
    assert!(rig.recording.logged("Lichess review lookup failed"));
    rig.reviews.stop_reviews().await;
}

/// A save waiting for the store when its account is discarded writes nothing once admitted.
#[tokio::test]
async fn a_save_admitted_after_its_account_is_discarded_writes_nothing() {
    let rig = rig("review", "discard-admitted", false, "off", true);
    rig.store.add_account("tester");
    // The review stops at its settings, before any search.
    let (release_settings, held_settings) = tokio::sync::oneshot::channel();
    *rig.host.hold_settings.lock().expect("hold") = Some(held_settings);
    let mut asking = request(&SCHOLARS);
    asking.account = Some("tester".into());
    rig.reviews
        .request_review(asking)
        .await
        .expect("the request");
    wait_until(WAIT, "the review to read its settings", || {
        (rig.host
            .settings_reads
            .load(std::sync::atomic::Ordering::SeqCst)
            > 0)
        .then_some(())
    })
    .await;
    // The store is busy, so the first position's save waits for it.
    let held = rig
        .store
        .database
        .hold_execution()
        .await
        .expect("hold the store");
    release_settings.send(()).expect("release the settings");
    wait_until(WAIT, "the first position's save", || {
        (rig.host.last_status()?.current?.done == 1).then_some(())
    })
    .await;
    rig.reviews.discard_account_reviews(&["tester".to_string()]);
    drop(held);
    wait_until(WAIT, "the discarded review to end", || {
        (rig.host.last_status()?.current.is_none()).then_some(())
    })
    .await;
    assert!(updates_of(&rig).is_empty(), "nothing reached a window");
    assert!(rig.store.review(&key_of(START, &SCHOLARS)).is_none());
    rig.reviews.stop_reviews().await;
}

/// Positions with five pieces or fewer are judged by the endgame tablebases, not the engine: a
/// won KR vs K is a win with the tables' move, the rook left to be taken makes it a draw, and the
/// review calls that move the blunder it is.
#[tokio::test]
async fn the_tablebases_judge_a_reviews_endgame() {
    const WON: &str = "8/8/8/8/8/8/1k6/R3K3 w - - 0 1";
    let rig = rig("review", "tablebase", false, "off", true);
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../kchess-core-store/src/tablebase/fixtures");
    let folder = tempfile::tempdir().expect("a folder");
    for name in ["KRvK.rtbw", "KRvK.rtbz"] {
        std::fs::copy(fixtures.join(name), folder.path().join(name)).expect("a table");
    }
    rig.reviews
        .use_tablebases(kchess_core_engine::tablebase::Tablebases::new(
            rig.recording.clone(),
            Arc::new(kchess_core_engine::usage::Unmetered),
            folder.path().to_path_buf(),
            "http://127.0.0.1:9/unused".to_string(),
            Vec::new(),
        ));
    let slip = ["a1a2", "b2a2"];
    rig.reviews
        .request_review(ReviewRequest {
            fen: WON.to_string(),
            moves: moves(&slip),
            game_id: None,
            account: None,
            variant: None,
        })
        .await
        .expect("the request");
    let full = wait_until(WAIT, "the review", || {
        rig.host.complete_updates().into_iter().next()
    })
    .await;
    let won = full.evals[0].clone().expect("the start's score");
    assert_eq!((won.cp, won.tablebase), (Some(1000.0), true));
    let best = won.best.expect("the tables' move");
    assert!(best.starts_with("a1") && best != "a1a2", "{best}");
    let drawn = full.evals[1].clone().expect("the score after Ra2+");
    assert_eq!((drawn.cp, drawn.tablebase), (Some(0.0), true));
    let analysis =
        serde_json::to_value(kchess_domain::review::analyse(&full).expect("an analysis"))
            .expect("json");
    assert_eq!(analysis["white"]["blunder"], json!(1), "Ra2+ draws the win");
    rig.reviews.stop_reviews().await;
}
