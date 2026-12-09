//! Lichess studies over local fixtures: study sync and the splitting of a study into chapters.

use crate::fixtures;

use std::sync::{Arc, Mutex};

use fixtures::{MemoryStore, MemoryTokens, Recording, Reply, form_field, lichess_service, serve};
use kchess_contracts::types::StudySyncRequest;
use kchess_core_lichess::lichess::accounts::Reply as Outcome;
use kchess_core_lichess::lichess::studies::{
    delete_chapter, export_all_studies, export_to_lichess_study, lichess_studies,
    lichess_study_chapters, split_pgn, study_modified, sync_lichess_study,
};

const BASELINE: &str = "[Site \"https://lichess.org/study/Study001/Chapter1\"]\n[Event \"Example\"]\n[Result \"*\"]\n\n1. e4 {Keep} e5 (1... c5 $1) *";

/// A fixture serving the study's PGN from `cloud` on GET and answering every POST with `post`. A
/// successful import appends its chapter to `cloud`, as Lichess does.
async fn study_fixture(cloud: Arc<Mutex<String>>, post: u16) -> fixtures::Fixture {
    serve(move |seen| {
        if seen.method == "GET" {
            Reply::Text(
                200,
                "application/x-chess-pgn",
                cloud.lock().unwrap().clone(),
            )
        } else if post == 200 && seen.path().ends_with("/import-pgn") {
            let pgn = form_field(&seen.body, "pgn").unwrap_or_default();
            let mut cloud = cloud.lock().unwrap();
            let site = format!(
                "[Site \"https://lichess.org/study/Study001/Added{}\"]\n",
                cloud.matches("[Site").count()
            );
            *cloud = format!("{cloud}\n\n{site}{pgn}");
            Reply::Json(200, "{\"chapters\":[{\"id\":\"Added\"}]}".into())
        } else if post == 200 {
            Reply::Json(200, "{\"ok\":true}".into())
        } else {
            Reply::Json(post, "{}".into())
        }
    })
    .await
}

fn request(pgn: &str) -> StudySyncRequest {
    StudySyncRequest {
        account: "Alice".into(),
        study_id: "Study001".into(),
        baseline: BASELINE.into(),
        pgn: pgn.into(),
    }
}

fn service(base: &str) -> Arc<kchess_core_lichess::lichess::accounts::Lichess> {
    lichess_service(
        base,
        &Arc::new(Recording::default()),
        MemoryStore::with_accounts(&[("Alice", true)]),
        MemoryTokens::with(&[("Alice", "lip_alice")]),
    )
}

fn posts(fixture: &fixtures::Fixture) -> Vec<fixtures::Request> {
    fixture
        .requests()
        .into_iter()
        .filter(|seen| seen.method == "POST")
        .collect()
}

#[tokio::test]
async fn checks_the_cloud_baseline_before_updating_the_same_chapter_preserving_pgn_annotations() {
    let cloud = Arc::new(Mutex::new(BASELINE.to_string()));
    let fixture = study_fixture(Arc::clone(&cloud), 200).await;
    let lichess = service(&fixture.base);
    let edited = BASELINE.replace("{Keep}", "{Edited notes}");
    sync_lichess_study(&lichess, &request(&edited))
        .await
        .unwrap();
    let posts = posts(&fixture);
    let targets: Vec<&str> = posts.iter().map(|seen| seen.path()).collect();
    assert_eq!(
        targets,
        [
            "/api/study/Study001/Chapter1/moves",
            "/api/study/Study001/Chapter1/tags"
        ]
    );
    let pgn = form_field(&posts[0].body, "pgn").unwrap();
    assert!(pgn.contains("Edited notes"));
    assert!(pgn.contains("c5 $1"));
}

#[test]
fn splits_a_study_into_chapters() {
    let two = format!(
        "{BASELINE}\n\n\n{}\n",
        BASELINE.replace("Example", "Second")
    );
    assert_eq!(split_pgn(&two).len(), 2);
}

