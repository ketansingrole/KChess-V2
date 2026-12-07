use super::*;

/// Lichess's play time grows with every finished game: more than at the sync means new ones.
#[test]
fn a_longer_play_time_than_at_the_sync_means_new_games() {
    let played = |total: Option<i64>| -> LichessUser {
        serde_json::from_value(serde_json::json!({ "playTime": { "total": total } }))
            .expect("a user")
    };
    assert!(played(Some(1300)).has_games_since(Some(1000)));
    assert!(!played(Some(1000)).has_games_since(Some(1000)));
    // Without a play time saved at a sync, or in the profile, nothing is claimed.
    assert!(!played(Some(1300)).has_games_since(None));
    assert!(!played(None).has_games_since(Some(1000)));
    assert!(!LichessUser::default().has_games_since(Some(1000)));
}

/// Accuracy and time use, which the recorded reports leave out, keep the numbers the core
/// wrote by hand: averages whole when they are, per-game rates always with a fraction.
#[test]
fn insights_accuracy_and_time_use_keep_their_bytes() {
    let record = r#"{"total":1,"win":1,"loss":0,"draw":0}"#;
    let text = format!(
        concat!(
            r#"{{"accuracy":{{"games":2,"average":87.5,"acpl":30,"#,
            r#""perGame":{{"inaccuracy":1.0,"mistake":0.5,"blunder":0.0}}}},"#,
            r#""timeUse":{{"games":1,"trouble":{r},"spare":{r},"#,
            r#""phases":[{{"phase":"opening","moves":3,"seconds":2,"share":12.5}},"#,
            r#"{{"phase":"endgame","moves":1,"seconds":0.5}}],"#,
            r#""clockAt":[{{"move":20,"games":1,"player":50,"opponent":41.5}}],"#,
            r#""blunders":{{"games":1,"short":{{"moves":1,"blunders":0}},"#,
            r#""spare":{{"moves":2,"blunders":1}}}}}}}}"#
        ),
        r = record
    );
    #[derive(Serialize, Deserialize, schemars::JsonSchema)]
    #[serde(rename_all = "camelCase")]
    struct Parts {
        accuracy: AccuracyReport,
        time_use: TimeUseReport,
    }
    let parts: Parts = serde_json::from_str(&text).unwrap();
    assert_eq!(serde_json::to_string(&parts).unwrap(), text);
    let phases: Vec<_> = parts
        .time_use
        .phases
        .iter()
        .map(|time| time.phase)
        .collect();
    use kchess_domain::time_use::Phase;
    assert_eq!(phases, [Phase::Opening, Phase::Endgame]);
}

/// A joined tournament keeps the bytes the core wrote by hand: its end a whole number.
#[test]
fn a_joined_tournament_keeps_its_bytes() {
    for text in [
        r#"[{"system":"arena","id":"abcd","account":"Alice","name":"Hourly","until":1700000000000}]"#,
        r#"[{"system":"swiss","id":"efgh","account":"bob","name":"Weekly","until":1.5}]"#,
    ] {
        let joined: Vec<JoinedTournament> = serde_json::from_str(text).unwrap();
        assert_eq!(serde_json::to_string(&joined).unwrap(), text);
    }
}

/// A result filter that is not a string is refused by the name the recorded checks used.
#[test]
fn a_refusal_names_a_result_filter_game_result() {
    use crate::check::decoder::decode;
    let refused = decode::<GameResultFilter>(serde_json::json!(1.0)).unwrap_err();
    assert_eq!(
        refused.to_string(),
        "invalid type: floating point `1.0`, expected enum GameResult"
    );
}

#[test]
fn a_computer_search_is_sent_as_its_options() {
    use kchess_domain::games::computer::SearchOptions;
    let options = SearchOptions {
        fen: Some("8/8/8/8/8/8/8/K6k w - - 0 1".into()),
        chess960: true,
        variant: Some(Variant::Atomic),
        movetime: Some(500.0),
    };
    assert_eq!(
        BestMoveOptions::from(&options),
        BestMoveOptions {
            fen: options.fen.clone(),
            movetime: Some(500),
            chess960: Some(true),
            variant: Some(Variant::Atomic),
        }
    );
    let plain = BestMoveOptions::from(&SearchOptions::default());
    assert_eq!(plain, BestMoveOptions::default());
}

/// An absent field, a null one and a value read apart.
#[test]
fn a_field_may_be_absent_null_or_a_value() {
    let read = |text: &str| serde_json::from_str::<PuzzleSolveResult>(text).unwrap();
    assert_eq!(read("{}").rating_diff, None);
    assert_eq!(read(r#"{"ratingDiff":null}"#).rating_diff, Some(None));
    assert_eq!(read(r#"{"ratingDiff":-7}"#).rating_diff, Some(Some(-7)));
}

/// Each command names the study and the chapter it changes.
#[test]
fn a_study_command_names_what_it_changes() {
    use serde_json::json;
    let chapter = json!({ "id": "c5", "name": "n", "pgn": "*" });
    let remote = json!({ "id": "r", "name": "n" });
    for (command, study, chapter) in [
        (
            json!({ "op": "save", "name": "n", "pgn": "*", "id": "s1", "chapterId": "c1" }),
            Some("s1"),
            Some("c1"),
        ),
        (json!({ "op": "save", "name": "n", "pgn": "*" }), None, None),
        (
            json!({ "op": "saveChapters", "name": "n", "chapters": [], "id": "s1" }),
            Some("s1"),
            None,
        ),
        (
            json!({ "op": "addChapter", "id": "s1", "name": "n" }),
            Some("s1"),
            None,
        ),
        (
            json!({ "op": "renameChapter", "id": "s1", "chapterId": "c1", "name": "n" }),
            Some("s1"),
            Some("c1"),
        ),
        (
            json!({ "op": "duplicateChapter", "id": "s1", "chapterId": "c2" }),
            Some("s1"),
            Some("c2"),
        ),
        (
            json!({ "op": "removeChapter", "id": "s1", "chapterId": "c3" }),
            Some("s1"),
            Some("c3"),
        ),
        (
            json!({ "op": "moveChapter", "id": "s1", "chapterId": "c4", "index": 0 }),
            Some("s1"),
            Some("c4"),
        ),
        (
            json!({ "op": "restoreChapter", "id": "s1", "index": 0, "chapter": chapter }),
            Some("s1"),
            Some("c5"),
        ),
        (
            json!({ "op": "markCloud", "id": "s2", "account": "a", "remoteId": "r", "baseline": "*" }),
            Some("s2"),
            None,
        ),
        (
            json!({ "op": "offline", "account": "a", "remote": remote, "chapters": [] }),
            None,
            None,
        ),
        (json!({ "op": "remove", "id": "s3" }), Some("s3"), None),
        (
            json!({ "op": "restore", "study": {
                "id": "s4", "name": "n", "pgn": "*", "updatedAt": 1,
                "chapters": [{ "id": "c1", "name": "n", "pgn": "*" }],
            } }),
            Some("s4"),
            None,
        ),
        (
            json!({ "op": "rename", "id": "s5", "name": "n" }),
            Some("s5"),
            None,
        ),
        (json!({ "op": "duplicate", "id": "s6" }), Some("s6"), None),
    ] {
        let command: StudyCommand = serde_json::from_value(command).unwrap();
        assert_eq!(command.study_id(), study, "{command:?}");
        assert_eq!(command.chapter_id(), chapter, "{command:?}");
    }
}

#[test]
fn a_tournament_is_joined_by_its_account_in_any_case() {
    let joined: JoinedTournament = serde_json::from_value(serde_json::json!({
        "system": "arena", "id": "abcd", "account": "Alice", "name": "Hourly", "until": 1,
    }))
    .unwrap();
    assert!(joined.joined_by("ALICE"));
    assert!(!joined.joined_by("bob"));
}

/// A game saved before `playable` existed is one the Board API can play.
#[test]
fn an_ongoing_game_without_playable_is_playable() {
    let game: OngoingGame = serde_json::from_value(serde_json::json!({
        "gameId": "abcd1234",
        "account": "me",
        "opponent": { "name": "them" },
        "color": "white",
        "fen": "8/8/8/8/8/8/8/8 w - - 0 1",
        "isMyTurn": true,
        "variant": "standard",
        "speed": "blitz",
        "rated": false,
    }))
    .unwrap();
    assert!(game.playable);
}

/// An activity line's kind is the name the core always wrote, and only those names: the
/// app picks each one's icon by its kind, so a name it does not know is refused here
/// rather than shown with none.
#[test]
fn an_activity_line_keeps_its_kind_s_name() {
    let text = r#"{"kind":"correspondence","text":"Played 1 move in 1 correspondence game"}"#;
    let item: ActivityItem = serde_json::from_str(text).unwrap();
    assert_eq!(item.kind, ActivityKind::Correspondence);
    assert_eq!(serde_json::to_string(&item).unwrap(), text);
    let names: Vec<_> = ActivityKind::ALL.iter().map(|kind| kind.as_str()).collect();
    assert_eq!(
        names,
        [
            "games",
            "puzzles",
            "tournament",
            "follow",
            "study",
            "team",
            "post",
            "simul",
            "patron",
            "stream",
            "correspondence"
        ]
    );
    assert!(serde_json::from_str::<ActivityItem>(r#"{"kind":"other","text":"x"}"#).is_err());
}

/// A Lichess variant key reads as the variant KChess knows and writes back as it came: a known
/// key as before, and one KChess does not play (or `fromPosition`) kept as Lichess sent it.
#[test]
fn a_lichess_variant_key_keeps_its_bytes() {
    for (key, known) in [
        ("standard", Some(Variant::Standard)),
        ("kingOfTheHill", Some(Variant::KingOfTheHill)),
        ("fromPosition", None),
        ("bughouse", None),
    ] {
        let text = format!(
            concat!(
                r#"{{"id":"abcd","games":[],"variant":"{key}","rated":true,"#,
                r#""pairAt":1,"scheduledAt":2}}"#
            ),
            key = key
        );
        let bulk: BulkPairing = serde_json::from_str(&text).unwrap();
        assert_eq!(bulk.variant.known(), known, "{key}");
        assert_eq!(bulk.variant.as_str(), key);
        assert_eq!(serde_json::to_string(&bulk).unwrap(), text);
        let live = serde_json::json!({
            "id": "abcd1234",
            "white": { "name": "a" },
            "black": { "name": "b" },
            "variant": key,
            "finished": false,
        });
        let game: LiveGame = serde_json::from_value(live.clone()).unwrap();
        assert_eq!(game.variant.known(), known);
        assert_eq!(serde_json::to_value(&game).unwrap(), live);
    }
    let played = |key: &str| Named::<Variant>::from(key).played();
    assert_eq!(played("fromPosition"), Some(Variant::Standard));
    assert_eq!(played("bughouse"), None);
}

/// A variant KChess analyses is sent by the key it always had.
#[test]
fn an_analysis_variant_is_its_key() {
    let request = AnalysisRequest {
        fen: "8/8/8/8/8/8/8/K6k w - - 0 1".into(),
        lines: 1,
        infinite: None,
        root_fen: None,
        moves: None,
        client_id: None,
        variant: Some(Variant::ThreeCheck),
        lichess_engine: None,
    };
    let json = serde_json::to_value(&request).unwrap();
    assert_eq!(json["variant"], "threeCheck");
    assert_eq!(
        serde_json::from_value::<AnalysisRequest>(json).unwrap(),
        request
    );
}

/// A Storm, Streak or Rush run is saved under the kind of the same name.
#[test]
fn a_rush_mode_is_saved_under_its_kind_of_run() {
    use kchess_domain::training::rush::RushMode;
    for mode in RushMode::ALL {
        assert_eq!(RunKind::from(*mode).as_str(), mode.as_str());
    }
}

/// `map` passes an answer through and keeps "reconnect".
#[test]
fn a_mapped_reply_keeps_reconnect() {
    assert_eq!(Reply::Done(2).map(|value| value * 3), Reply::Done(6));
    assert_eq!(
        Reply::<u32>::NeedsReconnect.map(|value| value * 3),
        Reply::NeedsReconnect
    );
}

/// `try_map` returns the step's failure, and never runs it for "reconnect".
#[test]
fn a_fallible_step_runs_only_on_an_answer() {
    let parsed: Result<Reply<u32>, String> =
        Reply::Done("7").try_map(|text| text.parse::<u32>().map_err(|cause| cause.to_string()));
    assert_eq!(parsed, Ok(Reply::Done(7)));
    let failed: Result<Reply<u32>, String> =
        Reply::Done("seven").try_map(|text| text.parse::<u32>().map_err(|_| "not a number".into()));
    assert_eq!(failed, Err("not a number".to_string()));
    let skipped: Result<Reply<u32>, String> = Reply::<&str>::NeedsReconnect
        .try_map(|_| -> Result<u32, String> { panic!("the step ran for a reconnect") });
    assert_eq!(skipped, Ok(Reply::NeedsReconnect));
}

/// `done` is the answer, or `None` for "reconnect".
#[test]
fn done_is_the_answer_or_none() {
    assert_eq!(Reply::Done("a").done(), Some("a"));
    assert_eq!(Reply::<&str>::NeedsReconnect.done(), None);
}

/// `done_or_reconnect!` goes on with the answer, or answers "reconnect" at once.
#[test]
fn done_or_reconnect_returns_reconnect_early() {
    fn steps(first: Reply<u32>, ran: &mut bool) -> Result<Reply<String>, String> {
        let value = crate::done_or_reconnect!(first);
        *ran = true;
        Ok(Reply::Done(value.to_string()))
    }
    let mut ran = false;
    assert_eq!(steps(Reply::Done(4), &mut ran), Ok(Reply::Done("4".into())));
    assert!(ran);
    let mut ran = false;
    assert_eq!(
        steps(Reply::NeedsReconnect, &mut ran),
        Ok(Reply::NeedsReconnect)
    );
    assert!(!ran, "the steps after a reconnect ran");
}

/// The combinators change nothing on the wire: an answer is itself, "reconnect" its object.
#[test]
fn a_mapped_reply_keeps_its_json() {
    let done = Reply::Done(()).map(|()| true);
    assert_eq!(
        serde_json::to_value(&done).unwrap(),
        serde_json::json!(true)
    );
    let reconnect = Reply::<()>::NeedsReconnect.map(|()| true);
    assert_eq!(
        serde_json::to_value(&reconnect).unwrap(),
        serde_json::json!({ "needsReconnect": true })
    );
}
