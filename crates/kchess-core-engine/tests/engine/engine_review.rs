//! Game review through the scripted engine: the quick and deep passes, automatic
//! reviews that ask Lichess first, pauses, queue order, discarding an account's reviews,
//! cancellation keeping finished work, battery throttling, game links, and a computer move
//! taking the engine from a running review.

use crate::support;
use kchess_core_base::time::now_ms;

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

