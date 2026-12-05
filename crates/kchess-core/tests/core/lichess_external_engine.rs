//! Engines registered on Lichess: an account's list, registering this computer's engine and
//! serving it, renaming and unregistering one, analysing with one, and the provider answering a
//! request with this computer's engine, streamed up as it searches.

use crate::fixtures;
use crate::signed_in;
use crate::support;

use std::sync::Arc;
use std::time::Duration;

use fixtures::{Reply, Request, serve};
use kchess_core::host::Host;
use kchess_core_engine::engine::provider::{Provider, ProviderParts};
use kchess_core_lichess::lichess::client::LichessClient;
use kchess_core_lichess::lichess::external_engine::EngineHost;
use kchess_core_lichess::lichess::policy::Policy;
use serde_json::{Value, json};
use signed_in::ALICE_LOGIN;

const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

fn engine(id: &str, name: &str) -> Value {
    json!({ "id": id, "name": name, "clientSecret": format!("ees_{id}"), "userId": "alice",
            "maxThreads": 4, "maxHash": 512, "variants": ["chess"], "providerData": null })
}

fn body(request: &Request) -> Value {
    serde_json::from_str(&request.body).expect("a JSON body")
}

/// The facade's methods reach Lichess as the account; registering starts serving with the
/// profile's own secret, which renaming reuses; deleting the last engine served stops serving;
/// an analysis with a registered engine asks the engine host with that engine's secret and its
/// reports arrive as lines.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn registered_engines_are_listed_registered_renamed_used_and_deleted() {
    let fixture = serve(|seen| match (seen.method.as_str(), seen.path()) {
        (_, "/api/stream/event") => Reply::Hang,
        (_, "/api/account/playing") => Reply::Json(200, json!({ "nowPlaying": [] }).to_string()),
        ("GET", "/api/external-engine") => {
            Reply::Json(200, json!([engine("eei_one", "Home PC")]).to_string())
        }
        ("POST", "/api/external-engine") => {
            Reply::Json(200, engine("eei_kchess", "KChess").to_string())
        }
        ("GET", "/api/external-engine/eei_one") => {
            Reply::Json(200, engine("eei_one", "Home PC").to_string())
        }
        ("PUT", "/api/external-engine/eei_one") => {
            Reply::Json(200, engine("eei_one", "Study PC").to_string())
        }
        ("DELETE", _) => Reply::Json(200, json!({ "ok": true }).to_string()),
        // The provider's long poll: nothing comes.
        (_, "/engine/api/external-engine/work") => Reply::Hang,
        (_, "/engine/api/external-engine/eei_one/analyse") => Reply::Text(
            200,
            "application/x-ndjson",
            format!(
                "{}\n",
                json!({ "time": 100, "depth": 18, "nodes": 50000,
                        "pvs": [{ "depth": 18, "cp": 31, "moves": ["e2e4", "e7e5"] }] })
            ),
        ),
        _ => Reply::Json(200, "{}".into()),
    })
    .await;
    let profile = signed_in::open(&fixture.base).await;
    let core = &profile.core;
    core.call("resumeOnline", vec![]).await.unwrap();

    let listed = core
        .call("lichessEngines", vec![json!("Alice")])
        .await
        .unwrap();
    assert_eq!(
        listed,
        json!([{ "id": "eei_one", "name": "Home PC", "maxThreads": 4, "maxHash": 512,
                 "variants": ["chess"], "here": false }])
    );
    let asked = fixture.to("/api/external-engine");
    assert_eq!(asked[0].header("Authorization"), Some(ALICE_LOGIN));
    // The client secret never leaves the core.
    assert!(!listed.to_string().contains("ees_"));
    let one = core
        .call("lichessEngine", vec![json!("Alice"), json!("eei_one")])
        .await
        .unwrap();
    assert_eq!(one, listed[0]);

    // Registering this computer's engine serves it at once.
    assert_eq!(
        core.call("lichessEngineServing", vec![]).await.unwrap(),
        json!(false)
    );
    let registered = core
        .call("registerLichessEngine", vec![json!("Alice")])
        .await
        .unwrap();
    assert_eq!(registered["id"], "eei_kchess");
    assert_eq!(registered["here"], true);
    let registration = body(
        fixture
            .requests()
            .iter()
            .find(|seen| seen.method == "POST" && seen.path() == "/api/external-engine")
            .expect("the registration"),
    );
    assert_eq!(registration["name"], "KChess");
    assert_eq!(registration["providerData"], "kchess");
    assert_eq!(registration["maxHash"], 1024);
    assert!(registration["maxThreads"].as_u64().unwrap() >= 1);
    let variants = registration["variants"].as_array().unwrap();
    assert_eq!(variants[0], "chess");
    assert!(variants.contains(&json!("3check")));
    let secret = registration["providerSecret"].as_str().unwrap().to_string();
    assert_eq!(secret.len(), 48, "{secret}");
    assert_eq!(
        core.call("lichessEngineServing", vec![]).await.unwrap(),
        json!(true)
    );
    let polled = fixture
        .requested("/engine/api/external-engine/work", 1)
        .await;
    assert_eq!(body(&polled[0]), json!({ "providerSecret": secret }));
    // The engine host carries no login: its secrets say who asks.
    assert_eq!(polled[0].header("Authorization"), None);

    // Renaming keeps the engine's limits and serves it with the same secret.
    let renamed = core
        .call(
            "renameLichessEngine",
            vec![json!("Alice"), json!("eei_one"), json!("  Study PC ")],
        )
        .await
        .unwrap();
    assert_eq!(renamed["name"], "Study PC");
    assert_eq!(renamed["here"], true);
    let update = body(
        fixture
            .to("/api/external-engine/eei_one")
            .iter()
            .find(|seen| seen.method == "PUT")
            .expect("the update"),
    );
    assert_eq!(
        update,
        json!({ "name": "Study PC", "maxThreads": 4, "maxHash": 512, "variants": ["chess"],
                "providerSecret": secret, "providerData": "kchess" })
    );
    let listed = core
        .call("lichessEngines", vec![json!("Alice")])
        .await
        .unwrap();
    assert_eq!(listed[0]["here"], true);

    // An analysis with a registered engine: its secret goes to the engine host, its report
    // comes back as a line.
    core.call(
        "startAnalysis",
        vec![
            json!({ "fen": START, "lines": 2, "rootFen": START, "moves": [],
                     "lichessEngine": { "account": "Alice", "id": "eei_one" } }),
        ],
    )
    .await
    .unwrap();
    let asked = fixture
        .requested("/engine/api/external-engine/eei_one/analyse", 1)
        .await;
    let request = body(&asked[0]);
    assert_eq!(request["clientSecret"], "ees_eei_one");
    assert_eq!(request["work"]["variant"], "chess");
    assert_eq!(request["work"]["multiPv"], 2);
    assert_eq!(request["work"]["initialFen"], START);
    assert_eq!(request["work"]["depth"], 26);
    let done = support::wait_until(Duration::from_secs(20), "the finished analysis", || {
        profile
            .events()
            .into_iter()
            .find(|(name, update)| name == "engine:analysis" && update["done"] == true)
    })
    .await;
    let update = done.1;
    assert_eq!(update["reason"], "completed");
    assert_eq!(update["engine"], "lichess:eei_one");
    assert_eq!(update["lines"][0]["cp"], 31.0);
    assert_eq!(update["lines"][0]["pv"], json!(["e2e4", "e7e5"]));

    // Deleting one engine served keeps serving the other; deleting the last stops it.
    for id in ["eei_kchess", "eei_one"] {
        assert_eq!(
            core.call("deleteLichessEngine", vec![json!("Alice"), json!(id)])
                .await
                .unwrap(),
            json!(true)
        );
    }
    let deleted: Vec<String> = fixture
        .requests()
        .iter()
        .filter(|seen| seen.method == "DELETE")
        .map(|seen| seen.path().to_string())
        .collect();
    assert_eq!(
        deleted,
        [
            "/api/external-engine/eei_kchess",
            "/api/external-engine/eei_one"
        ]
    );
    assert_eq!(
        core.call("lichessEngineServing", vec![]).await.unwrap(),
        json!(false)
    );
    // Serving can be turned on and off by hand.
    assert_eq!(
        core.call("serveLichessEngines", vec![json!(true)])
            .await
            .unwrap(),
        json!(true)
    );
    assert_eq!(
        core.call("serveLichessEngines", vec![json!(false)])
            .await
            .unwrap(),
        json!(false)
    );

    // Signed out, the account's engines ask to reconnect and nothing is sent.
    core.call("logout", vec![json!("Alice")]).await.unwrap();
    let before = fixture.requests().len();
    assert_eq!(
        core.call("lichessEngines", vec![json!("Alice")])
            .await
            .unwrap(),
        json!({ "needsReconnect": true })
    );
    assert!(
        fixture.requests()[before..]
            .iter()
            .all(|seen| seen.path() != "/api/external-engine")
    );
    core.close().await;
}

/// Two registrations at once, from two windows: both engines are served from here with the one
/// secret they were registered with. Each once read the saved registration before the other
/// saved it, so the last save dropped the other's engine and the secret it was registered with.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_registrations_at_once_keep_both_engines_and_one_secret() {
    let registered = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        (_, "/api/stream/event") => Reply::Hang,
        (_, "/api/account/playing") => Reply::Json(200, json!({ "nowPlaying": [] }).to_string()),
        ("POST", "/api/external-engine") => {
            let count = registered.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Reply::Json(
                200,
                engine(&format!("eei_kchess{count}"), "KChess").to_string(),
            )
        }
        ("GET", "/api/external-engine") => Reply::Json(
            200,
            json!([
                engine("eei_kchess0", "KChess"),
                engine("eei_kchess1", "KChess")
            ])
            .to_string(),
        ),
        (_, "/engine/api/external-engine/work") => Reply::Hang,
        _ => Reply::Json(200, "{}".into()),
    })
    .await;
    let profile = signed_in::open(&fixture.base).await;
    let core = &profile.core;
    core.call("resumeOnline", vec![]).await.unwrap();

    let (first, second) = tokio::join!(
        core.call("registerLichessEngine", vec![json!("Alice")]),
        core.call("registerLichessEngine", vec![json!("Alice")]),
    );
    first.unwrap();
    second.unwrap();
    let secrets: Vec<Value> = fixture
        .requests()
        .iter()
        .filter(|seen| seen.method == "POST" && seen.path() == "/api/external-engine")
        .map(|seen| body(seen)["providerSecret"].clone())
        .collect();
    assert_eq!(secrets.len(), 2);
    assert_eq!(secrets[0], secrets[1], "registered with different secrets");
    let listed = core
        .call("lichessEngines", vec![json!("Alice")])
        .await
        .unwrap();
    assert_eq!(
        (listed[0]["here"].clone(), listed[1]["here"].clone()),
        (json!(true), json!(true)),
        "{listed}"
    );
    core.close().await;
}

/// A registration cancelled after Lichess received it (the window closed), its answer lost: the
/// next one is made with the same secret, so the first engine is still this profile's to serve.
/// A new secret was once made, and the first engine could not be served from here.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cancelled_registration_keeps_its_secret() {
    let mut registered = 0;
    let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
        (_, "/api/stream/event") => Reply::Hang,
        (_, "/api/account/playing") => Reply::Json(200, json!({ "nowPlaying": [] }).to_string()),
        ("POST", "/api/external-engine") => {
            registered += 1;
            if registered == 1 {
                Reply::Hang
            } else {
                Reply::Json(200, engine("eei_kchess", "KChess").to_string())
            }
        }
        (_, "/engine/api/external-engine/work") => Reply::Hang,
        _ => Reply::Json(200, "{}".into()),
    })
    .await;
    let profile = signed_in::open(&fixture.base).await;
    let core = &profile.core;
    core.call("resumeOnline", vec![]).await.unwrap();
    let registrations = || {
        fixture
            .requests()
            .into_iter()
            .filter(|seen| seen.method == "POST" && seen.path() == "/api/external-engine")
            .map(|seen| body(&seen)["providerSecret"].clone())
            .collect::<Vec<Value>>()
    };
    {
        let first = core.call("registerLichessEngine", vec![json!("Alice")]);
        tokio::pin!(first);
        tokio::select! {
            biased;
            _ = &mut first => panic!("Lichess never answers it"),
            () = support::wait_until(Duration::from_secs(20), "the first registration", || {
                (!registrations().is_empty()).then_some(())
            }) => {}
        }
    }
    core.call("registerLichessEngine", vec![json!("Alice")])
        .await
        .unwrap();
    let secrets = registrations();
    assert_eq!(secrets.len(), 2);
    assert_eq!(secrets[0], secrets[1]);
    core.close().await;
}

/// An id that is not Lichess's, or a name too short, is refused before anything is sent.
#[tokio::test]
async fn a_bad_engine_or_name_is_refused() {
    let fixture = serve(|_| Reply::Json(200, "{}".into())).await;
    let profile = signed_in::open(&fixture.base).await;
    let core = &profile.core;
    for id in [json!("../token"), json!(7)] {
        let refused = core
            .call("lichessEngine", vec![json!("Alice"), id])
            .await
            .unwrap_err();
        assert_eq!(refused.message, "Invalid engine.");
    }
    for (name, message) in [
        (json!(" ab "), "Names are 3 characters or more."),
        (json!(7), "Invalid name."),
    ] {
        let refused = core
            .call(
                "renameLichessEngine",
                vec![json!("Alice"), json!("eei_one"), name],
            )
            .await
            .unwrap_err();
        assert_eq!(refused.message, message);
    }
    assert!(
        fixture
            .requests()
            .iter()
            .all(|seen| !seen.path().starts_with("/api/external-engine"))
    );
    core.close().await;
}

/// A provider serving the fake engine, logging to `log`, from the engine host at `base`.
fn serving(base: &str, log: &std::path::Path) -> Provider {
    serving_unless(base, log, Arc::new(|| false))
}

/// `serving`, with `blocked` saying whether the person plays a live game.
fn serving_unless(
    base: &str,
    log: &std::path::Path,
    blocked: Arc<dyn Fn() -> bool + Send + Sync>,
) -> Provider {
    serving_through(base, log, blocked, policy())
}

/// A request policy of its own, as each core has.
fn policy() -> Arc<Policy> {
    Policy::new(
        support::host() as Arc<dyn Host>,
        Arc::new(kchess_core_store::usage::Unmetered) as Arc<dyn kchess_core_store::usage::Meter>,
        fixtures::http_client(),
        tokio_util::sync::CancellationToken::new(),
    )
}

/// `serving_unless`, its requests sent through `policy`.
fn serving_through(
    base: &str,
    log: &std::path::Path,
    blocked: Arc<dyn Fn() -> bool + Send + Sync>,
    policy: Arc<Policy>,
) -> Provider {
    let host = support::host();
    let ctx = support::context(&host, support::scheduler(2, false), "search", log);
    let provider = Provider::new(ctx);
    provider.start(
        "provider-secret".to_string(),
        ProviderParts {
            host: Arc::new(EngineHost::new(LichessClient::with_base(base, policy))),
            configured: Arc::new(|| Box::pin(async { Ok(support::fake_path()) })),
            blocked,
        },
    );
    assert!(provider.serving());
    provider
}

/// A provider takes a request, searches it with this computer's engine to the limit asked, and
/// streams the engine's `info` lines and its `bestmove` up as one body.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_provider_streams_its_search_for_a_request() {
    let mut handed = false;
    let fixture = serve(move |seen| match seen.path() {
        "/api/external-engine/work" if !handed => {
            handed = true;
            Reply::Json(
                200,
                json!({ "id": "job1",
                        "work": { "sessionId": "s", "threads": 64, "hash": 99999, "multiPv": 1,
                                  "variant": "chess", "initialFen": START,
                                  "moves": ["e2e4"], "depth": 12 },
                        "engine": engine("eei_kchess", "KChess") })
                .to_string(),
            )
        }
        "/api/external-engine/work" => Reply::Hang,
        _ => Reply::Json(200, "{}".into()),
    })
    .await;
    let log = support::log_path("provider-stream");
    let provider = serving(&fixture.base, &log);
    let answered = fixture.requested("/api/external-engine/work/job1", 1).await;
    let lines: Vec<&str> = answered[0].body.lines().collect();
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("info ") && line.contains(" pv ")),
        "{lines:?}"
    );
    assert!(lines.last().unwrap().starts_with("bestmove "), "{lines:?}");
    // The engine searched the request's position, to its depth, within this computer's limits.
    let received = support::received(&log);
    assert!(
        received.contains(&format!("position fen {START} moves e2e4")),
        "{received:?}"
    );
    assert!(
        received.contains(&"go depth 12".to_string()),
        "{received:?}"
    );
    assert!(received.contains(&"setoption name Hash value 1024".to_string()));
    assert!(received.contains(&"setoption name Threads value 2".to_string()));
    assert!(received.contains(&"setoption name UCI_Chess960 value true".to_string()));
    let polls = fixture.to("/api/external-engine/work");
    assert_eq!(
        body(&polls[0]),
        json!({ "providerSecret": "provider-secret" })
    );
    provider.stop();
    assert!(!provider.serving());
}

/// A live game ends the search in progress, and an engine changed in Settings ends it and closes
/// the engine; serving goes on, and the next request opens the engine again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_live_game_or_a_new_engine_ends_the_search_and_serving_goes_on() {
    let mut handed = 0;
    let fixture = serve(move |seen| match seen.path() {
        "/api/external-engine/work" if handed < 3 => {
            handed += 1;
            // The first two search until they are stopped; the last to a depth.
            let mut work = json!({ "sessionId": "s", "variant": "chess", "initialFen": START,
                                   "moves": [] });
            if handed < 3 {
                work["movetime"] = json!(600_000);
            } else {
                work["depth"] = json!(12);
            }
            Reply::Json(
                200,
                json!({ "id": format!("job{handed}"), "work": work,
                        "engine": engine("eei_kchess", "KChess") })
                .to_string(),
            )
        }
        "/api/external-engine/work" => Reply::Hang,
        _ => Reply::Json(200, "{}".into()),
    })
    .await;
    let log = support::log_path("provider-interrupt");
    let provider = serving(&fixture.base, &log);
    let searches = |log: &std::path::Path| {
        support::received(log)
            .iter()
            .filter(|line| *line == "go movetime 600000")
            .count()
    };
    let searching = |count: usize| {
        let log = log.clone();
        move || (searches(&log) == count).then_some(())
    };

    // A live game began: the search stops, and its upload ends without a best move, so the
    // asker never takes the interrupted search for a finished one.
    support::wait_until(Duration::from_secs(20), "the first search", searching(1)).await;
    provider.interrupt();
    let answered = fixture.requested("/api/external-engine/work/job1", 1).await;
    assert!(
        !answered[0].body.contains("bestmove"),
        "{:?}",
        answered[0].body
    );
    // The upload ends at the cancel; the engine is told to stop as the search winds down.
    support::wait_until(Duration::from_secs(20), "the search stopped", || {
        support::received(&log)
            .contains(&"stop".to_string())
            .then_some(())
    })
    .await;

    // Serving went on; the engine changed in Settings: the search ends and the engine closes.
    support::wait_until(Duration::from_secs(20), "the second search", searching(2)).await;
    provider.restart_engine();
    fixture.requested("/api/external-engine/work/job2", 1).await;

    // The next request opens the engine again and is answered in full.
    let answered = fixture.requested("/api/external-engine/work/job3", 1).await;
    assert!(
        answered[0]
            .body
            .lines()
            .last()
            .unwrap()
            .starts_with("bestmove ")
    );
    let received = support::received(&log);
    assert!(
        received.contains(&"go depth 12".to_string()),
        "{received:?}"
    );
    assert_eq!(
        received.iter().filter(|line| *line == "uci").count(),
        2,
        "{received:?}"
    );
    assert!(provider.serving());
    provider.stop();
}

/// A search interrupted while its upload still waits for its turn to connect is answered all
/// the same, without a best move. Its upload shared the search's cancellation, so a job ended
/// before the request's head was written dropped the request unsent: on a loaded CI runner
/// (2026-12-02) Lichess never heard `job2` had ended. Two requests hold the policy's places here,
/// so the upload waits as it did there.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_interrupted_search_is_answered_though_its_upload_waited_its_turn() {
    use futures_util::FutureExt as _;
    let (open, gate) = tokio::sync::watch::channel(false);
    let mut handed = false;
    let fixture = serve(move |seen| match seen.path() {
        "/api/external-engine/work" if !handed => {
            handed = true;
            let work = json!({ "sessionId": "s", "variant": "chess", "initialFen": START,
                               "moves": [], "movetime": 600_000 });
            Reply::Gated(
                gate.clone(),
                Box::new(Reply::Json(
                    200,
                    json!({ "id": "job1", "work": work,
                            "engine": engine("eei_kchess", "KChess") })
                    .to_string(),
                )),
            )
        }
        "/api/external-engine/work" => Reply::Hang,
        _ => Reply::Json(200, "{}".into()),
    })
    .await;
    let log = support::log_path("provider-queued-upload");
    let policy = policy();
    let provider = serving_through(&fixture.base, &log, Arc::new(|| false), Arc::clone(&policy));
    // The provider's poll holds one place, held open by the gate.
    fixture.requested("/api/external-engine/work", 1).await;
    // Two other requests ask for a place, polled once and then left: the first takes the other
    // place, the second queues ahead of the upload and takes the poll's place when it ends.
    let others = EngineHost::new(LichessClient::with_base(&fixture.base, policy));
    let cancel = tokio_util::sync::CancellationToken::new();
    let mut first = Box::pin(others.acquire("other", &cancel));
    let mut second = Box::pin(others.acquire("other", &cancel));
    assert!((&mut first).now_or_never().is_none());
    assert!((&mut second).now_or_never().is_none());
    open.send(true).unwrap();
    support::wait_until(Duration::from_secs(20), "the search", || {
        support::received(&log)
            .contains(&"go movetime 600000".to_string())
            .then_some(())
    })
    .await;
    provider.interrupt();
    drop((first, second));
    let answered = fixture.requested("/api/external-engine/work/job1", 1).await;
    assert!(
        !answered[0].body.contains("bestmove"),
        "{:?}",
        answered[0].body
    );
    provider.stop();
}

/// A live game that begins while the provider waits for a request finds no search to stop; the
/// request that then arrives is not searched. Once, it was, and the engine helped during the game.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_request_that_arrives_during_a_live_game_is_not_searched() {
    let game = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut handed = 0;
    let started = Arc::clone(&game);
    let fixture = serve(move |seen| match seen.path() {
        "/api/external-engine/work" if handed < 2 => {
            handed += 1;
            // The first request comes as a live game begins; the second after it ended.
            let moves = if handed == 1 {
                started.store(true, std::sync::atomic::Ordering::SeqCst);
                json!(["e2e4"])
            } else {
                json!([])
            };
            Reply::Json(
                200,
                json!({ "id": format!("job{handed}"),
                        "work": { "sessionId": "s", "variant": "chess", "initialFen": START,
                                  "moves": moves, "depth": 12 },
                        "engine": engine("eei_kchess", "KChess") })
                .to_string(),
            )
        }
        "/api/external-engine/work" => Reply::Hang,
        _ => Reply::Json(200, "{}".into()),
    })
    .await;
    let log = support::log_path("provider-blocked");
    // The game is reported once, then it ends.
    let provider = serving_unless(
        &fixture.base,
        &log,
        Arc::new(move || game.swap(false, std::sync::atomic::Ordering::SeqCst)),
    );
    fixture.requested("/api/external-engine/work/job2", 1).await;
    assert!(
        fixture.to("/api/external-engine/work/job1").is_empty(),
        "the request of the game's time was answered"
    );
    let received = support::received(&log);
    assert!(
        !received.iter().any(|line| line.ends_with("moves e2e4")),
        "{received:?}"
    );
    provider.stop();
}
