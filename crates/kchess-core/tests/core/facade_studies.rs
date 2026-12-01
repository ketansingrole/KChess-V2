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
