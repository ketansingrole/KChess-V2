//! A linked study's chapter deleted on Lichess and here: the chapter Lichess deletes is the one
//! at its place in the study as downloaded, and the study stays linked to what Lichess then holds.
use crate::fixtures;
use crate::signed_in;

use fixtures::{Reply, serve};
use serde_json::{Value, json};

fn chapter(id: &str, moves: &str) -> Value {
    json!({
        "name": id,
        "pgn": format!("[Site \"https://lichess.org/study/Study001/{id}\"]\n[ChapterName \"{id}\"]\n\n{moves}"),
    })
}

async fn linked_study(core: &kchess_core::Core) -> (String, Vec<String>) {
    let saved = core
        .call(
            "studyCommand",
            vec![json!({
                "op": "offline", "account": "Alice",
                "remote": { "id": "Study001", "name": "Cloud" },
                "chapters": [chapter("Chapter1", "1. e4 *"), chapter("Chapter2", "1. d4 *"),
                             chapter("Chapter3", "1. c4 *")],
            })],
        )
        .await
        .unwrap();
    let id = saved["id"].as_str().unwrap().to_string();
    let chapters = study(core, &id).await["chapters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|chapter| chapter["id"].as_str().unwrap().to_string())
        .collect();
    (id, chapters)
}

async fn study(core: &kchess_core::Core, id: &str) -> Value {
    let library = core.call("library", vec![]).await.unwrap();
    library["studies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|study| study["id"] == id)
        .cloned()
        .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_linked_chapter_is_deleted_on_lichess_and_here() {
    let fixture = serve(|seen| match seen.path() {
        "/api/stream/event" => Reply::Hang,
        _ if seen.method == "DELETE" => Reply::Text(204, "text/plain", String::new()),
        _ => Reply::Json(200, "{}".into()),
    })
    .await;
    let profile = signed_in::open(&fixture.base).await;
    let core = &profile.core;
    let (id, chapters) = linked_study(core).await;

    core.call("deleteCloudChapter", vec![json!(id), json!(chapters[1])])
        .await
        .unwrap();
    let deleted = fixture.to("/api/study/Study001/Chapter2");
    assert_eq!(deleted.len(), 1);
    assert_eq!(deleted[0].method, "DELETE");
    assert_eq!(
        deleted[0].header("Authorization"),
        Some(signed_in::ALICE_LOGIN)
    );

    // The study keeps the other two chapters and stays linked to the study Lichess now holds.
    let study = study(core, &id).await;
    let names: Vec<&str> = study["chapters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|chapter| chapter["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Chapter1", "Chapter3"]);
    let cloud = &study["cloud"];
    assert_eq!(cloud.get("structureChanged"), None);
    let baseline = cloud["downloadedPgn"].as_str().unwrap();
    assert!(baseline.contains("Chapter1") && baseline.contains("Chapter3"));
    assert!(!baseline.contains("Chapter2"));
    core.close().await;
}

/// Once the chapters were moved since the download, a chapter's place no longer says which it
/// is on Lichess: nothing is deleted.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_study_moved_since_the_download_deletes_nothing() {
    let fixture = serve(|seen| match seen.path() {
        "/api/stream/event" => Reply::Hang,
        _ => Reply::Json(200, "{}".into()),
    })
    .await;
    let profile = signed_in::open(&fixture.base).await;
    let core = &profile.core;
    let (id, chapters) = linked_study(core).await;
    core.call(
        "studyCommand",
        vec![json!({ "op": "moveChapter", "id": id, "chapterId": chapters[2], "index": 0 })],
    )
    .await
    .unwrap();
    let refused = core
        .call("deleteCloudChapter", vec![json!(id), json!(chapters[1])])
        .await
        .unwrap_err();
    assert_eq!(
        refused.message,
        "Download the study again before deleting its chapters on Lichess."
    );
    assert!(
        fixture
            .requests()
            .iter()
            .all(|seen| seen.method != "DELETE")
    );
    assert_eq!(
        study(core, &id).await["chapters"].as_array().unwrap().len(),
        3
    );
    core.close().await;
}

/// Another window downloads the study again while Lichess deletes a chapter: the download took
/// the chapters' ids by place, so the deleted chapter's id now names the next one. Nothing is
/// removed here; the study stays as downloaded. The next chapter was once removed with it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_study_downloaded_again_during_the_deletion_loses_nothing() {
    let (open, gate) = tokio::sync::watch::channel(false);
    let fixture = serve(move |seen| match seen.path() {
        "/api/stream/event" => Reply::Hang,
        _ if seen.method == "DELETE" => Reply::Gated(
            gate.clone(),
            Box::new(Reply::Text(204, "text/plain", String::new())),
        ),
        _ => Reply::Json(200, "{}".into()),
    })
    .await;
    let profile = signed_in::open(&fixture.base).await;
    let core = &profile.core;
    let (id, chapters) = linked_study(core).await;

    let deleting = {
        let (core, id, chapter) = (std::sync::Arc::clone(core), id.clone(), chapters[1].clone());
        tokio::spawn(async move {
            core.call("deleteCloudChapter", vec![json!(id), json!(chapter)])
                .await
        })
    };
    fixture
        .wait_for("the deletion", |requests| {
            requests.iter().any(|seen| seen.method == "DELETE")
        })
        .await;
    core.call(
        "studyCommand",
        vec![json!({
            "op": "offline", "account": "Alice",
            "remote": { "id": "Study001", "name": "Cloud" },
            "chapters": [chapter("Chapter1", "1. e4 *"), chapter("Chapter3", "1. c4 *")],
        })],
    )
    .await
    .unwrap();
    open.send(true).unwrap();
    let refused = deleting.await.unwrap().unwrap_err();
    assert!(
        refused.message.contains("Download it again"),
        "{}",
        refused.message
    );
    let names: Vec<String> = study(core, &id).await["chapters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|chapter| chapter["name"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(names, ["Chapter1", "Chapter3"]);
    core.close().await;
}

/// A linked study's new chapter goes up through the core as the account, and the answer lists
/// the chapters Lichess then holds.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_chapter_uploads_through_the_core_as_the_account() {
    let baseline = "[Site \"https://lichess.org/study/Study001/Chapter1\"]\n[Event \"Club\"]\n[Result \"*\"]\n\n1. e4 *";
    let cloud = std::sync::Arc::new(std::sync::Mutex::new(baseline.to_string()));
    let fixture = serve({
        let cloud = std::sync::Arc::clone(&cloud);
        move |seen| match (seen.method.as_str(), seen.path()) {
            ("GET", "/api/stream/event") => Reply::Hang,
            ("GET", _) => Reply::Text(
                200,
                "application/x-chess-pgn",
                cloud.lock().unwrap().clone(),
            ),
            ("POST", "/api/study/Study001/import-pgn") => {
                let pgn = fixtures::form_field(&seen.body, "pgn").unwrap_or_default();
                let mut cloud = cloud.lock().unwrap();
                *cloud = format!(
                    "{cloud}\n\n[Site \"https://lichess.org/study/Study001/Added\"]\n{pgn}"
                );
                Reply::Json(200, json!({ "chapters": [{ "id": "Added" }] }).to_string())
            }
            _ => Reply::Json(200, json!({ "ok": true }).to_string()),
        }
    })
    .await;
    let profile = signed_in::open(&fixture.base).await;
    let edited = format!("{baseline}\n\n[ChapterName \"Second\"]\n\n1. d4 *");
    let chapters = profile
        .core
        .call(
            "syncLichessStudy",
            vec![json!({
                "account": "Alice", "studyId": "Study001",
                "baseline": baseline, "pgn": edited,
            })],
        )
        .await
        .unwrap();
    assert_eq!(chapters.as_array().map(Vec::len), Some(2), "{chapters}");
    assert!(
        chapters[1]["pgn"].as_str().unwrap().contains("1. d4"),
        "{chapters}"
    );
    let sent = &fixture.to("/api/study/Study001/import-pgn")[0];
    assert_eq!(sent.header("Authorization"), Some(signed_in::ALICE_LOGIN));
    assert_eq!(
        fixtures::form_field(&sent.body, "name").as_deref(),
        Some("Second")
    );
}
