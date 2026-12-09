use kchess_core::{Config, Core};
use serde_json::json;

use crate::support;

#[tokio::test]
async fn settings_are_backed_up_and_restored() {
    let (profile, files) = (
        tempfile::tempdir().expect("profile"),
        tempfile::tempdir().expect("files"),
    );
    let core =
        Core::open(Config::new(profile.path().to_path_buf()), support::host()).expect("opens");
    let mut chosen = core.call("desktopSettings", vec![]).await.expect("reads");
    chosen["zenMode"] = json!(true);
    chosen["soundVolume"] = json!(0.25);
    core.call("saveDesktopSettings", vec![chosen.clone()])
        .await
        .expect("saves");
    let path = files.path().join("kchess-settings.json");
    core.call("settingsExport", vec![json!(path.to_string_lossy())])
        .await
        .expect("backs up");
    let mut other = chosen.clone();
    other["zenMode"] = json!(false);
    other["soundVolume"] = json!(1);
    core.call("saveDesktopSettings", vec![other])
        .await
        .expect("saves");
    let restored = core
        .call("settingsImport", vec![json!(path.to_string_lossy())])
        .await
        .expect("restores");
    assert_eq!(restored["zenMode"], json!(true));
    assert_eq!(restored["soundVolume"], json!(0.25));
    let stored = core.call("desktopSettings", vec![]).await.expect("reads");
    assert_eq!(stored, restored);

    let stranger = files.path().join("other.json");
    std::fs::write(&stranger, r#"{ "theme": "dark" }"#).expect("writes");
    let refused = core
        .call("settingsImport", vec![json!(stranger.to_string_lossy())])
        .await
        .expect_err("not a backup");
    assert_eq!(
        refused.message,
        "That file is not a KChess settings backup."
    );
    core.close().await;
}
