//! Following alerts: the core looks up the players on the Following list and tells each game one
//! of them starts once, never a game already under way when it first looked, and asks nothing
//! while the alert is turned off.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::fixtures::{Recording, Reply, serve};
use kchess_core::{Config, Core, TestSwitches};
use serde_json::{Value, json};

/// The game each player is playing on the stand-in Lichess, by lower-cased name.
type Playing = Arc<Mutex<HashMap<String, String>>>;

fn play(playing: &Playing, name: &str, game: Option<&str>) {
    let mut playing = playing.lock().unwrap();
    match game {
        Some(game) => playing.insert(name.into(), game.into()),
        None => playing.remove(name),
    };
}

/// The games told so far, as `(username, game)`.
fn told(host: &Recording) -> Vec<(String, String)> {
    host.events
        .lock()
        .unwrap()
        .iter()
        .filter(|(name, _)| name == "following:game-started")
        .map(|(_, payload)| {
            let text = |key: &str| payload[key].as_str().unwrap_or_default().to_string();
            (text("username"), text("gameId"))
        })
        .collect()
}

async fn look(core: &Core) {
    tokio::time::timeout(Duration::from_secs(20), core.look_at_following_for_tests())
        .await
        .expect("the Following watch looked");
}

#[tokio::test]
async fn a_game_someone_followed_starts_is_told_once() {
    let playing: Playing = Arc::default();
    let served = Arc::clone(&playing);
    let fixture = serve(move |seen| {
        if seen.path() != "/api/users/status" {
            return Reply::Json(404, "{}".into());
        }
        let asked = seen.query("ids").unwrap_or_default().replace("%2C", ",");
        let playing = served.lock().unwrap();
        let rows: Vec<Value> = asked
            .split(',')
            .filter(|id| !id.is_empty())
            .map(|id| match playing.get(id) {
                Some(game) => json!({ "id": id, "name": id, "online": true, "playing": true, "playingId": game }),
                None => json!({ "id": id, "name": id, "online": true }),
            })
            .collect();
        Reply::Json(200, json!(rows).to_string())
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    let config = Config {
        test: Some(TestSwitches {
            lichess_origin: Some(fixture.base.clone()),
            ..TestSwitches::default()
        }),
        ..Config::new(dir.path().to_path_buf())
    };
    let host = Arc::new(Recording::default());
    let core = Core::open(config, host.clone()).unwrap();

    // The core's first call starts its background work, the watch among it.
    let mut settings = core.call("desktopSettings", vec![]).await.unwrap();
    // Nobody on the list: Lichess is not asked.
    look(&core).await;
    assert!(fixture.requests().is_empty());

    // Bob is already playing when he is added: that game is not news.
    play(&playing, "bob", Some("bobgame1"));
    core.call("addFriends", vec![json!(["Bob", "Carol"])])
        .await
        .unwrap();
    look(&core).await;
    assert!(told(&host).is_empty(), "{:?}", told(&host));

    // Carol starts a game: told, by the name on the list, and only once.
    play(&playing, "carol", Some("carolgame1"));
    look(&core).await;
    look(&core).await;
    assert_eq!(told(&host), [("Carol".into(), "carolgame1".into())]);

    // Bob's next game is told.
    play(&playing, "bob", Some("bobgame2"));
    look(&core).await;
    assert_eq!(told(&host).len(), 2);
    assert_eq!(told(&host)[1], ("Bob".into(), "bobgame2".into()));

    // Turned off in Settings: Lichess is not asked, and a game started meanwhile stays untold
    // once it is turned back on.
    settings["notifyFollowing"] = json!(false);
    core.call("saveDesktopSettings", vec![settings.clone()])
        .await
        .unwrap();
    let asked = fixture.requests().len();
    play(&playing, "carol", Some("carolgame2"));
    look(&core).await;
    assert_eq!(fixture.requests().len(), asked, "nothing asked while off");
    settings["notifyFollowing"] = json!(true);
    core.call("saveDesktopSettings", vec![settings])
        .await
        .unwrap();
    look(&core).await;
    assert_eq!(told(&host).len(), 2, "{:?}", told(&host));
    play(&playing, "carol", Some("carolgame3"));
    look(&core).await;
    assert_eq!(told(&host)[2], ("Carol".into(), "carolgame3".into()));

    // Every lookup asked for the list's players alone, lower-cased.
    for request in fixture.requests() {
        assert_eq!(request.query("ids").as_deref(), Some("bob%2Ccarol"));
    }

    // Bob's alerts turned off: he is not looked up, and his next game is not told.
    let data = core
        .call("setGameAlerts", vec![json!("bob"), json!(false)])
        .await
        .unwrap();
    assert_eq!(data["accounts"][0]["gameAlerts"], json!(false));
    let asked = fixture.requests().len();
    play(&playing, "bob", Some("bobgame3"));
    look(&core).await;
    assert_eq!(told(&host).len(), 3, "{:?}", told(&host));
    let since = &fixture.requests()[asked..];
    assert!(!since.is_empty());
    for request in since {
        assert_eq!(request.query("ids").as_deref(), Some("carol"));
    }
    // On again: the game he is in by then is not news, the next one is.
    core.call("setGameAlerts", vec![json!("Bob"), json!(true)])
        .await
        .unwrap();
    look(&core).await;
    assert_eq!(told(&host).len(), 3);
    play(&playing, "bob", Some("bobgame4"));
    look(&core).await;
    assert_eq!(told(&host)[3], ("Bob".into(), "bobgame4".into()));
    // Only a player on the list has alerts to turn off.
    assert!(
        core.call("setGameAlerts", vec![json!("nobody"), json!(false)])
            .await
            .is_err()
    );

    tokio::time::timeout(Duration::from_secs(20), core.close())
        .await
        .expect("the core closed");
}
