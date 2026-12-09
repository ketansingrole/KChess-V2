//! The offline tablebases download from a local stand-in for Lichess's mirror: each file kept only
//! when it matches its checksum, a download goes on from the files it has and stops when
//! cancelled, and the core answers a tablebase lookup from the tables on disk without asking
//! Lichess.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use kchess_contracts::types::{TablebaseCategory, TablebaseProgress, TablebaseStatus};
use kchess_core::{Config, Core, TestSwitches};
use kchess_core_store::tablebase::{FILES, TableFile, Tablebases, parse_files};
use kchess_core_store::usage::Unmetered;
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::fixtures::{self, Fixture, Reply};
use crate::support;

const KQVK_WIN: &str = "7k/8/6K1/8/8/8/8/1Q6 w - - 0 1";

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../kchess-core-store/src/tablebase/fixtures")
}

/// The four fixture tables, as the list names them.
fn listed() -> Vec<TableFile> {
    parse_files(FILES)
        .unwrap()
        .into_iter()
        .filter(|file| file.name.starts_with("KQvK.") || file.name.starts_with("KRvK."))
        .collect()
}

/// The mirror's stand-in: each table's bytes by name, served under its folder; `gate` holds back
/// `KRvK.rtbz` until it opens.
#[derive(Clone)]
struct Mirror {
    files: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    gate: watch::Receiver<bool>,
}

impl Mirror {
    fn new(gate: watch::Receiver<bool>) -> Mirror {
        let files = listed()
            .into_iter()
            .map(|file| {
                let bytes = std::fs::read(fixtures_dir().join(&file.name)).unwrap();
                (file.name, bytes)
            })
            .collect();
        Mirror {
            files: Arc::new(Mutex::new(files)),
            gate,
        }
    }

    fn damage(&self, name: &str, damaged: bool) {
        let mut bytes = std::fs::read(fixtures_dir().join(name)).unwrap();
        if damaged {
            bytes[0] ^= 0xff;
        }
        self.files.lock().unwrap().insert(name.into(), bytes);
    }

    async fn serve(&self) -> Fixture {
        let mirror = self.clone();
        fixtures::serve(move |request| {
            let path = request.path();
            let name = path.rsplit('/').next().unwrap_or_default().to_string();
            let folder = if name.ends_with(".rtbz") {
                "dtz"
            } else {
                "wdl"
            };
            let expected = format!("/tablebase/tables/standard/3-4-5-{folder}/{name}");
            let bytes = mirror.files.lock().unwrap().get(&name).cloned();
            match bytes {
                Some(bytes) if path == expected => {
                    let reply = Reply::Bytes(200, Vec::new(), bytes);
                    if name == "KRvK.rtbz" {
                        Reply::Gated(mirror.gate.clone(), Box::new(reply))
                    } else {
                        reply
                    }
                }
                _ => Reply::Text(404, "text/plain", String::new()),
            }
        })
        .await
    }
}

fn tablebases(dir: &Path, base: &str) -> (Tablebases, Arc<support::Recording>) {
    let host = support::host();
    let tables = Tablebases::new(
        host.clone(),
        Arc::new(Unmetered),
        dir.to_path_buf(),
        format!("{base}/tablebase/tables/standard"),
        listed(),
    );
    (tables, host)
}

/// What the folder holds besides the tables.
fn leftovers(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| !name.ends_with(".rtbw") && !name.ends_with(".rtbz"))
        .collect()
}

fn reports() -> (
    Arc<Mutex<Vec<TablebaseProgress>>>,
    impl Fn(TablebaseProgress) + Send + Sync + 'static,
) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    (seen, move |progress| sink.lock().unwrap().push(progress))
}

fn last_phase(seen: &Mutex<Vec<TablebaseProgress>>) -> Value {
    json!(seen.lock().unwrap().last().expect("reported").phase)
}

#[tokio::test]
async fn a_file_that_fails_its_checksum_is_not_kept_and_the_next_download_fetches_only_it() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("tablebases");
    let (open, gate) = watch::channel(true);
    let mirror = Mirror::new(gate);
    mirror.damage("KRvK.rtbz", true);
    let fixture = mirror.serve().await;
    let (tables, _host) = tablebases(&folder, &fixture.base);

    let (seen, report) = reports();
    let failed = tables
        .install(report)
        .await
        .expect_err("one file is damaged");
    assert_eq!(
        failed.message,
        "A tablebase file did not download correctly. Try again."
    );
    assert_eq!(last_phase(&seen), json!("failed"));
    let status = tables.status().await;
    assert_eq!((status.files, status.total_files), (3, 4));
    assert!(!status.installed && !status.busy);
    assert!(leftovers(&folder).is_empty(), "{:?}", leftovers(&folder));

    mirror.damage("KRvK.rtbz", false);
    let (seen, report) = reports();
    let status: TablebaseStatus = tables.install(report).await.expect("downloads");
    assert!(status.installed);
    assert_eq!(status.files, 4);
    let last = seen.lock().unwrap().last().cloned().unwrap();
    assert_eq!(json!(last.phase), json!("done"));
    assert_eq!(
        (last.received, last.total),
        (status.total_bytes, status.total_bytes)
    );
    // The files kept the first time were not fetched again.
    assert_eq!(
        fixture
            .to("/tablebase/tables/standard/3-4-5-wdl/KQvK.rtbw")
            .len(),
        1
    );
    assert_eq!(
        fixture
            .to("/tablebase/tables/standard/3-4-5-dtz/KRvK.rtbz")
            .len(),
        2
    );
    let found = tables.lookup(KQVK_WIN, 1).await.expect("answered here");
    assert_eq!(found.saved.category, Some(TablebaseCategory::Win));
    drop(open);
}

/// A file the mirror does not have fails the download with the server's answer, but the files
/// still downloading finish and are kept, so the next download fetches only the one it lacks.
#[tokio::test]
async fn a_file_the_mirror_refuses_fails_the_download_and_the_others_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("tablebases");
    // `KRvK.rtbz` is held back until `KQvK.rtbw`'s refusal has had time to come in: a download
    // that gave up at the first failure dropped it.
    let (open, gate) = watch::channel(false);
    let mirror = Mirror::new(gate);
    mirror.files.lock().unwrap().remove("KQvK.rtbw");
    let fixture = mirror.serve().await;
    let (tables, _host) = tablebases(&folder, &fixture.base);

    let (seen, report) = reports();
    let install = tokio::spawn({
        let tables = tables.clone();
        async move { tables.install(report).await }
    });
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    open.send(true).unwrap();
    let failed = install.await.unwrap().expect_err("one file is missing");
    assert_eq!(
        failed.message,
        "Could not download the tablebases: Lichess did not answer as expected. Try again later."
    );
    assert_eq!(last_phase(&seen), json!("failed"));
    let status = tables.status().await;
    assert_eq!((status.files, status.total_files), (3, 4));
    assert!(folder.join("KRvK.rtbz").exists());
    assert!(!status.installed && !status.busy);
    assert!(leftovers(&folder).is_empty(), "{:?}", leftovers(&folder));
}

/// With no mirror to reach, the download says the network failed, so the person checks their
/// connection rather than trying again blindly.
#[tokio::test]
async fn an_unreachable_mirror_fails_the_download_as_a_network_error() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("tablebases");
    // A port nothing listens on: the connection is refused at once.
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", closed.local_addr().unwrap());
    drop(closed);
    let (tables, _host) = tablebases(&folder, &base);
    let failed = tables.install(|_| {}).await.expect_err("nothing answers");
    assert_eq!(
        failed.message,
        "Could not download the tablebases. Check your connection, then try again."
    );
    assert!(!tables.status().await.busy);
}

#[tokio::test]
async fn a_cancelled_download_keeps_the_files_it_finished() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("tablebases");
    let (open, gate) = watch::channel(false);
    let fixture = Mirror::new(gate).serve().await;
    let (tables, _host) = tablebases(&folder, &fixture.base);

    let (seen, report) = reports();
    let running = tokio::spawn({
        let tables = tables.clone();
        async move { tables.install(report).await }
    });
    fixture
        .requested("/tablebase/tables/standard/3-4-5-dtz/KRvK.rtbz", 1)
        .await;
    assert!(tables.status().await.busy);
    let again = tables.install(|_| {}).await.expect_err("one at a time");
    assert_eq!(again.message, "The tablebases are already downloading.");
    let refused = tables.delete().await.expect_err("not while downloading");
    assert_eq!(refused.message, "The tablebases are still downloading.");

    tables.cancel();
    let status = running.await.unwrap().expect("a cancel is no failure");
    assert_eq!(last_phase(&seen), json!("cancelled"));
    assert!(!status.busy && !status.installed);
    assert!(status.files <= 3);
    assert!(leftovers(&folder).is_empty(), "{:?}", leftovers(&folder));
    drop(open);
}

#[tokio::test]
async fn the_core_answers_a_covered_tablebase_lookup_from_the_tables_on_disk() {
    let profile = tempfile::tempdir().unwrap();
    let folder = profile.path().join("tablebases");
    std::fs::create_dir_all(&folder).unwrap();
    for file in listed() {
        std::fs::copy(fixtures_dir().join(&file.name), folder.join(&file.name)).unwrap();
    }
    let lichess = fixtures::serve(|_| Reply::Text(404, "text/plain", String::new())).await;
    let host = support::host();
    let config = Config {
        test: Some(TestSwitches {
            lichess_origin: Some(lichess.base.clone()),
            ..TestSwitches::default()
        }),
        ..Config::new(profile.path().to_path_buf())
    };
    let core = Arc::new(Core::open(config, host.clone()).expect("opens"));

    let status = core.call("tablebaseStatus", vec![]).await.expect("status");
    assert_eq!(status["files"], 4);
    assert_eq!(status["totalFiles"], 290);
    assert_eq!(status["installed"], false);
    assert_eq!(status["pieces"], 5);

    core.call("resumeOnline", vec![])
        .await
        .expect("no game is live");
    let found = core
        .call("positionLookup", vec![json!("tablebase"), json!(KQVK_WIN)])
        .await
        .expect("looks up");
    assert_eq!(found["category"], "win");
    assert_eq!(found["moves"][0]["category"], "loss");
    assert!(
        lichess.requests().is_empty(),
        "asked Lichess: {:?}",
        lichess.requests()
    );
    // The same position in Antichess is not the standard tables' to answer: Lichess's
    // Antichess tablebase is asked. They once answered it as standard chess.
    core.call(
        "positionLookup",
        vec![
            json!("tablebase"),
            json!(KQVK_WIN),
            json!({ "variant": "antichess" }),
        ],
    )
    .await
    .expect_err("this Lichess has no tablebase");
    let asked: Vec<String> = lichess
        .requests()
        .iter()
        .map(|request| request.path().to_string())
        .collect();
    assert_eq!(asked, ["/tablebase/antichess"]);

    let deleted = core.call("tablebaseDelete", vec![]).await.expect("deletes");
    assert_eq!(deleted["files"], 0);
    assert!(!folder.exists());
    // With no download running, cancelling one does nothing and is no failure.
    core.call("tablebaseCancel", vec![])
        .await
        .expect("nothing to cancel");
    core.close().await;
}

/// The endgames of Your games: without tables nothing is looked for; with them, each game's
/// first move that gave away a win or a draw, the newest game first. A rook left to be taken
/// draws KR vs K, with White or with Black; a rook kept safe is no slip.
#[tokio::test]
async fn your_endgames_list_the_wins_your_moves_gave_away() {
    let profile = tempfile::tempdir().unwrap();
    let host = support::host();
    let core = Core::open(Config::new(profile.path().to_path_buf()), host).expect("opens");
    core.call("gameDbStatus", vec![]).await.expect("status");
    let games = [
        (
            "white-slip",
            "8/8/8/8/8/8/1k6/R3K3 w - - 0 1",
            ["a1a2", "b2a2"].as_slice(),
            1,
        ),
        (
            "white-safe",
            "8/8/8/8/8/8/1k6/R3K3 w - - 0 1",
            ["a1a8"].as_slice(),
            2,
        ),
        (
            "black-slip",
            "8/8/8/8/8/8/1K6/r3k3 b - - 0 1",
            ["a1a2", "b2a2"].as_slice(),
            3,
        ),
    ];
    for (id, fen, moves, day) in games {
        let (white, black) = if fen.contains(" w ") {
            ("You", "Stockfish")
        } else {
            ("Stockfish", "You")
        };
        let started = 1_761_091_200_000_i64 + day * 86_400_000;
        core.call(
            "saveArchivedGame",
            vec![json!({
                "id": id, "source": "computer", "startedAt": started, "updatedAt": started,
                "white": white, "black": black, "result": "1/2-1/2", "reason": "insufficient",
                "timeControl": "-", "finished": true,
                "setup": { "variant": "standard", "fen": fen }, "moves": moves,
            })],
        )
        .await
        .expect("saves the game");
    }
    core.own_games_settled_for_tests().await;
    core.call("resumeOnline", vec![])
        .await
        .expect("no game is live");

    let none = core
        .call("gameDbYourEndgames", vec![])
        .await
        .expect("answers");
    assert_eq!(none, json!({ "tables": false, "games": 0, "endgames": [] }));

    let folder = profile.path().join("tablebases");
    std::fs::create_dir_all(&folder).unwrap();
    for file in listed() {
        std::fs::copy(fixtures_dir().join(&file.name), folder.join(&file.name)).unwrap();
    }
    let found = core
        .call("gameDbYourEndgames", vec![])
        .await
        .expect("answers");
    assert_eq!(
        (&found["tables"], &found["games"]),
        (&json!(true), &json!(3))
    );
    let read: Vec<(String, String, String, String, String, String)> = found["endgames"]
        .as_array()
        .expect("endgames")
        .iter()
        .map(|endgame| {
            let text = |key: &str| endgame[key].as_str().expect(key).to_string();
            (
                text("side"),
                text("goal"),
                text("san"),
                text("became"),
                text("material"),
                text("opponent"),
            )
        })
        .collect();
    let row = |side: &str, san: &str| {
        (
            side.to_string(),
            "win".to_string(),
            san.to_string(),
            "draw".to_string(),
            "KR vs K".to_string(),
            "Stockfish".to_string(),
        )
    };
    assert_eq!(read, [row("black", "Ra2+"), row("white", "Ra2+")]);
    assert_eq!(
        found["endgames"][1]["fen"],
        "8/8/8/8/8/8/1k6/R3K3 w - - 0 1"
    );
    assert_eq!(found["endgames"][1]["number"], 1);
    core.close().await;
}

/// Through the core, a download cancelled while the mirror holds its files back answers the
/// status as it stands, no longer busy, and is no failure.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_download_the_core_cancels_answers_its_status() {
    let profile = tempfile::tempdir().unwrap();
    let mirror = fixtures::serve(|_| Reply::Hang).await;
    let config = Config {
        test: Some(TestSwitches {
            lichess_origin: Some(mirror.base.clone()),
            ..TestSwitches::default()
        }),
        ..Config::new(profile.path().to_path_buf())
    };
    let core = Arc::new(Core::open(config, support::host()).expect("opens"));
    let running = tokio::spawn({
        let core = Arc::clone(&core);
        async move { core.call("tablebaseInstall", vec![]).await }
    });
    support::until("the first file's request", || !mirror.requests().is_empty()).await;
    core.call("tablebaseCancel", vec![]).await.expect("cancels");
    let status = running.await.unwrap().expect("a cancel is no failure");
    assert_eq!(status["busy"], false, "{status}");
    assert_eq!(status["installed"], false, "{status}");
    assert_eq!(status["totalFiles"], 290, "{status}");
    core.close().await;
}
