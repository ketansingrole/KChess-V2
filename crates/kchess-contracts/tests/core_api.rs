//! The core's methods as one declaration makes them: the typed calls a frontend sends, the
//! argument check every call passes before it runs, and the dispatch that runs it.

#![allow(
    clippy::disallowed_types,
    reason = "tests write their fixtures as JSON"
)]

use std::sync::Mutex;

use kchess_contracts::CoreError;
use kchess_contracts::calls::{self, CoreCall};
use kchess_contracts::core_api::{self, Assist, METHODS, check_arguments, dispatch};
use kchess_contracts::types::Assistance::{self, Allowed, LiveGame, Unverified};
use kchess_contracts::types::ProfileArea;
use serde_json::{Value, json};

fn check(method: &str, args: &[Value]) -> Option<Result<Vec<Value>, String>> {
    check_arguments(method, args.to_vec())
}

fn passes(method: &str, args: &[Value]) -> bool {
    matches!(check(method, args), Some(Ok(_)))
}

/// A live read (`#[reads(..)]`) is read again whenever its areas change, so it may change
/// nothing itself: a method that wrote as it read would write again on every change it caused.
/// Its typed call names the same areas as its row in `METHODS`.
#[test]
fn a_live_read_writes_nothing_and_its_call_names_its_areas() {
    let live: Vec<_> = METHODS
        .iter()
        .filter(|method| !method.reads.is_empty())
        .collect();
    assert!(!live.is_empty(), "some method is a live read");
    for method in live {
        assert!(method.writes.is_empty(), "{} reads and writes", method.name);
    }
    assert_eq!(calls::Notifications::READS, [ProfileArea::Notifications]);
    assert_eq!(
        core_api::method("notifications").expect("declared").reads,
        calls::Notifications::READS
    );
    assert!(calls::RecordNotification::READS.is_empty());
}

#[test]
fn method_names_are_unique() {
    let mut names: Vec<&str> = METHODS.iter().map(|m| m.name).collect();
    names.sort_unstable();
    let total = names.len();
    names.dedup();
    assert_eq!(names.len(), total);
    let lookup = core_api::method("positionLookup").expect("declared");
    let params: Vec<(&str, bool)> = lookup.params.iter().map(|p| (p.name, p.optional)).collect();
    assert_eq!(params, [("kind", false), ("fen", false), ("options", true)]);
    assert_eq!(lookup.assist, Some(Assist::Lookups));
    assert_eq!(
        core_api::method("saveSession").expect("declared").writes,
        [ProfileArea::Sessions]
    );
}

/// A game database shows games and their moves: a live game withholds it as it withholds the
/// opening explorer.
#[test]
fn game_database_reads_are_help_a_live_game_withholds() {
    for name in ["gameDbGames", "gameDbGame"] {
        let method = core_api::method(name).expect("declared");
        assert_eq!(method.assist, Some(Assist::Lookups), "{name}");
    }
    for name in ["gameDbStatus", "gameDbCancel"] {
        assert_eq!(
            core_api::method(name).expect("declared").assist,
            None,
            "{name}"
        );
    }
    for name in [
        "gameDbImport",
        "gameDbDelete",
        "gameDbRename",
        "gameDbMasterInstall",
    ] {
        let method = core_api::method(name).expect("declared");
        assert_eq!(method.writes, [ProfileArea::GameDb], "{name}");
    }
    let import = core_api::method("gameDbImport").expect("declared");
    let params: Vec<(&str, bool)> = import.params.iter().map(|p| (p.name, p.optional)).collect();
    assert_eq!(params, [("path", false), ("into", true), ("name", true)]);
    // The broadcast games download writes a database and shows nothing of its games.
    let master = core_api::method("gameDbMasterInstall").expect("declared");
    assert_eq!(master.assist, None);
    let params: Vec<(&str, bool)> = master.params.iter().map(|p| (p.name, p.optional)).collect();
    assert_eq!(params, [("months", true)]);
}

#[test]
fn excess_and_missing_arguments_are_refused_before_any_check() {
    assert_eq!(
        check("answerMistake", &[json!(1), json!(2), json!(3)]),
        Some(Err("Invalid argument count for answerMistake.".into()))
    );
    assert_eq!(
        check("answerMistake", &[]),
        Some(Err("Invalid argument count for answerMistake.".into()))
    );
    assert_eq!(check("unknownMethod", &[]), None);
}

/// An optional argument left out is `null` to the method; one given is checked.
#[test]
fn an_optional_argument_is_checked_only_when_given() {
    assert_eq!(
        check("stopAnalysis", &[]),
        Some(Ok(vec![Value::Null, Value::Null]))
    );
    assert_eq!(
        check("stopAnalysis", &[Value::Null]),
        Some(Ok(vec![Value::Null, Value::Null]))
    );
    assert_eq!(
        check("stopAnalysis", &[json!(true)]),
        Some(Ok(vec![json!(true), Value::Null]))
    );
    assert!(!passes("stopAnalysis", &[json!("yes")]));
    // A stop may name the client's search it ends: an analysis request's client id.
    assert_eq!(
        check("stopAnalysis", &[Value::Null, json!(7)]),
        Some(Ok(vec![Value::Null, json!(7)]))
    );
    assert!(!passes("stopAnalysis", &[Value::Null, json!(0)]));
    assert!(!passes(
        "stopAnalysis",
        &[Value::Null, json!(9_007_199_254_740_992_u64)]
    ));
    // A username is trimmed by its check.
    assert_eq!(
        check("syncGames", &[json!(" alice ")]),
        Some(Ok(vec![json!("alice")]))
    );
}

/// A variant's position is looked up by its own rules: a Crazyhouse FEN with its pockets passes
/// with its variant and is refused without one; an unknown variant is refused.
#[test]
fn a_position_lookup_checks_a_variant_position_by_its_rules() {
    let zh = json!("rnb1kbnr/ppp1pppp/8/3q4/8/8/PPPP1PPP/RNBQKBNR[Pp] w KQkq - 0 3");
    let lookup = |fen: &Value, options: Value| {
        passes("positionLookup", &[json!("opening"), fen.clone(), options])
    };
    assert!(lookup(&zh, json!({ "variant": "crazyhouse" })));
    assert!(!lookup(&zh, json!({})));
    assert!(!lookup(&zh, json!({ "variant": "bughouse" })));
    let start = json!("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1");
    assert!(lookup(&start, json!({ "variant": "standard" })));
    // The arguments reach the lookup as sent.
    assert_eq!(
        check("positionLookup", &[json!("opening"), start.clone()]),
        Some(Ok(vec![json!("opening"), start, Value::Null]))
    );
}

/// A stored review of a variant game is checked with its moves by the variant's rules.
#[test]
fn a_stored_review_checks_a_variant_game_by_its_rules() {
    let zh = json!("rnb1kbnr/ppp1pppp/8/3q4/8/8/PPPP1PPP/RNBQKBNR[Pp] w KQkq - 0 3");
    assert!(passes(
        "reviewGet",
        &[zh.clone(), json!([]), json!("crazyhouse")]
    ));
    assert!(!passes("reviewGet", &[zh, json!([])]));
    let start = json!("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1");
    assert!(passes("reviewGet", &[start.clone(), json!(["e2e4"])]));
    assert!(!passes("reviewGet", &[start, json!(["e9e4"])]));
}

#[test]
fn speech_recognition_takes_a_bounded_grammar_a_sample_rate_and_base64_audio() {
    assert!(passes(
        "voiceStart",
        &[json!(["e four", "[unk]"]), json!(16_000)]
    ));
    for (grammar, rate) in [
        (json!([]), json!(16_000)),
        (json!(["e four", 4]), json!(16_000)),
        (json!(["a".repeat(201)]), json!(16_000)),
        (json!(vec!["e four"; 4097]), json!(16_000)),
        (json!(["e four"]), json!(7_999)),
        (json!(["e four"]), json!("16000")),
    ] {
        assert!(
            !passes("voiceStart", &[grammar.clone(), rate.clone()]),
            "{grammar} {rate}"
        );
    }
    assert!(passes("voiceAccept", &[json!("AAD/fw==")]));
    // The largest chunk decodes to just under the helper's 1 MiB frame; one more quad is over.
    let largest = (1 << 20) / 3 * 4;
    assert!(passes("voiceAccept", &[json!("A".repeat(largest))]));
    for audio in [
        json!("AAD"),
        json!("AA-_"),
        json!(12),
        json!("A".repeat(largest + 4)),
    ] {
        assert_eq!(
            check("voiceAccept", &[audio]),
            Some(Err("Invalid audio.".into()))
        );
    }
    for method in [
        "voiceFinish",
        "voiceStop",
        "voiceModelStatus",
        "voiceModelInstall",
    ] {
        assert!(passes(method, &[]), "{method}");
    }
}

#[test]
fn a_call_sends_its_arguments_in_order_without_trailing_ones_left_out() {
    assert!(calls::DesktopSettings {}.args().expect("args").is_empty());
    assert!(
        calls::StopAnalysis {
            kill: None,
            client: None
        }
        .args()
        .expect("args")
        .is_empty()
    );
    assert_eq!(
        calls::StopAnalysis {
            kill: Some(true),
            client: None
        }
        .args()
        .expect("args"),
        [json!(true)]
    );
    assert_eq!(
        calls::StopAnalysis {
            kill: None,
            client: Some(kchess_contracts::check::Bounded(7))
        }
        .args()
        .expect("args"),
        [Value::Null, json!(7)]
    );
    // One left out between two given is sent as `null`, which the check reads alike.
    let command = calls::StudyCommand {
        command: kchess_contracts::types::StudyCommand::Duplicate { id: "a".into() },
        incremental: None,
        based_on: Some(kchess_contracts::check::ChapterPgn("abc".into())),
    };
    assert_eq!(
        command.args().expect("args"),
        [
            json!({ "op": "duplicate", "id": "a" }),
            Value::Null,
            json!("abc")
        ]
    );
    assert_eq!(calls::ReviewGet::METHOD, "reviewGet");
}

/// A save is based on a chapter as large as a chapter may be: it was checked as a game's PGN,
/// capped at 500,000 characters, so every save of a larger chapter was refused.
#[test]
fn a_save_may_be_based_on_a_large_chapter() {
    use kchess_contracts::check::{ChapterPgn, check};
    let large = format!("1. e4 {{{}}} *", "a".repeat(600_000));
    assert_eq!(
        check::<ChapterPgn>(Value::String(large.clone())).expect("a large chapter"),
        ChapterPgn(large)
    );
    let too_large = "a".repeat(kchess_domain::misc::MAX_DOCUMENT + 1);
    assert!(check::<ChapterPgn>(Value::String(too_large)).is_err());
}

/// An argument that cannot be written as JSON fails the call with its cause; it was sent as
/// `null`, and the core refused it with a check's message that named another problem.
#[test]
fn an_argument_that_cannot_be_written_is_an_error_naming_its_method() {
    let keyed_by_pairs: std::collections::HashMap<(u8, u8), u8> = [((1, 2), 3)].into();
    let refused =
        calls::arg("saveSettings", keyed_by_pairs).expect_err("a map keyed by pairs is not JSON");
    assert!(
        refused
            .message
            .starts_with("An argument of saveSettings could not be written"),
        "{}",
        refused.message
    );
    assert!(refused.detail.is_some(), "the cause is kept for the log");
}

#[test]
fn an_answer_is_read_in_the_call_s_shape() {
    let report = json!({ "themes": [], "dir": "/themes", "problems": ["bad.json: no name"] });
    let read = calls::decode::<calls::CustomThemes>(report).expect("a report");
    assert_eq!(read.dir, "/themes");
    let failed = calls::decode::<calls::SaveDesktopSettings>(json!(12)).expect_err("not settings");
    assert_eq!(
        failed.message,
        "The core's answer to saveDesktopSettings could not be read."
    );
    assert!(failed.detail.is_some(), "the cause is kept for the log");
}

/// A core that records what the dispatch asked of it.
#[derive(Default)]
struct Recorder {
    blocked: Mutex<Vec<Assistance>>,
    refused: Mutex<Vec<String>>,
    changed: Mutex<Vec<&'static [ProfileArea]>>,
    /// The failure the next method runs into, if any.
    failing: Mutex<Option<CoreError>>,
    failed: Mutex<Vec<String>>,
}

impl Recorder {
    fn blocked_after(&self, checks: &[Assistance]) {
        *self.blocked.lock().unwrap() = checks.iter().rev().copied().collect();
    }
}

#[test]
fn the_dispatch_refuses_unknown_methods_and_bad_arguments() {
    let api = recorder::Api::default();
    let run = |method: &str, args: Vec<Value>| futures_lite_block_on(dispatch(&api, method, args));
    assert_eq!(
        run("noSuchMethod", vec![]).unwrap_err().message,
        "Unknown core method noSuchMethod."
    );
    assert!(run("answerMistake", vec![json!(1)]).is_err());
    assert_eq!(
        api.0.refused.lock().unwrap().as_slice(),
        ["answerMistake: Invalid argument count for answerMistake."]
    );
}

#[test]
fn the_dispatch_gates_assistance_before_and_after_and_reports_writes() {
    let api = recorder::Api::default();
    let fen = json!("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1");
    // Blocked before it runs: the stored review is refused until the game status is known.
    api.0.blocked_after(&[Unverified]);
    let refused = futures_lite_block_on(dispatch(&api, "reviewGet", vec![fen.clone(), json!([])]));
    assert_eq!(
        refused.unwrap_err().message,
        "Review is unavailable until your Lichess game status is verified."
    );
    assert_eq!(api.calls(), Vec::<String>::new());
    // During a live game, the refusal says so.
    api.0.blocked_after(&[LiveGame]);
    let refused = futures_lite_block_on(dispatch(&api, "reviewGet", vec![fen.clone(), json!([])]));
    assert_eq!(
        refused.unwrap_err().message,
        "Review is unavailable during a live Lichess game."
    );
    assert_eq!(api.calls(), Vec::<String>::new());
    // A game started while it ran: the answer is held back.
    api.0.blocked_after(&[Allowed, LiveGame]);
    let held = futures_lite_block_on(dispatch(&api, "reviewGet", vec![fen.clone(), json!([])]));
    assert_eq!(
        held.unwrap_err().message,
        "Review is unavailable during a live Lichess game."
    );
    assert_eq!(api.calls(), ["reviewGet"]);
    api.0.blocked_after(&[Allowed, Allowed]);
    let answered = futures_lite_block_on(dispatch(&api, "reviewGet", vec![fen, json!([])]));
    assert_eq!(answered, Ok(Value::Null));
    assert_eq!(api.calls(), ["reviewGet"]);
    // A write reports what it changed, and only once it succeeded.
    let saved = futures_lite_block_on(dispatch(&api, "removeArchivedGame", vec![json!("game-1")]));
    assert_eq!(saved, Ok(Value::Null));
    assert_eq!(api.calls(), ["removeArchivedGame"]);
    assert_eq!(
        api.0.changed.lock().unwrap().as_slice(),
        [&[ProfileArea::PlayedGames][..]]
    );
}

/// A method that ran and failed is reported with its failure, detail and all, and changed
/// nothing; a refusal before it ran is not a failure of the method.
#[test]
fn the_dispatch_reports_a_failed_call_to_the_core() {
    let api = recorder::Api::default();
    *api.0.failing.lock().unwrap() =
        Some(CoreError::new("KChess could not save its data.").with_detail("disk I/O error"));
    let failed = futures_lite_block_on(dispatch(&api, "removeArchivedGame", vec![json!("game-1")]));
    let failed = failed.unwrap_err();
    assert_eq!(failed.message, "KChess could not save its data.");
    assert_eq!(failed.detail.as_deref(), Some("disk I/O error"));
    assert_eq!(
        api.0.failed.lock().unwrap().as_slice(),
        ["removeArchivedGame: KChess could not save its data."]
    );
    assert!(api.0.changed.lock().unwrap().is_empty());

    api.0.failed.lock().unwrap().clear();
    let fen = json!("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1");
    api.0.blocked_after(&[LiveGame]);
    assert!(futures_lite_block_on(dispatch(&api, "reviewGet", vec![fen, json!([])])).is_err());
    assert!(futures_lite_block_on(dispatch(&api, "answerMistake", vec![json!(1)])).is_err());
    assert!(api.0.failed.lock().unwrap().is_empty());
}

/// A typed argument is refused with its type's message, reported as a refused call.
#[test]
fn a_typed_argument_is_refused_with_its_message() {
    let api = recorder::Api::default();
    let refused = futures_lite_block_on(dispatch(&api, "removeArchivedGame", vec![json!("")]));
    assert_eq!(
        refused.unwrap_err().message,
        "invalid value, expected at least 1 character"
    );
    let kind = futures_lite_block_on(dispatch(
        &api,
        "positionLookup",
        vec![json!("bogus"), json!("8/8/8/8/8/8/8/K6k w - - 0 1")],
    ));
    assert_eq!(
        kind.unwrap_err().message,
        "invalid value, expected one of opening, masters, player, tablebase, database"
    );
    assert_eq!(api.calls(), Vec::<String>::new());
    assert_eq!(api.0.refused.lock().unwrap().len(), 2);
}

/// A lookup's player is a Lichess username for Lichess's databases, and any name for a game
/// database, which must be named.
#[test]
fn a_lookups_player_is_checked_for_its_database() {
    let api = recorder::Api::default();
    let start = json!("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1");
    let lookup = |kind: &str, options: serde_json::Value| {
        futures_lite_block_on(dispatch(
            &api,
            "positionLookup",
            vec![json!(kind), start.clone(), options],
        ))
    };
    for player in ["a", "Magnus Carlsen"] {
        assert_eq!(
            lookup("player", json!({ "player": player }))
                .unwrap_err()
                .message,
            "player: invalid value, expected a Lichess username",
            "{player}"
        );
    }
    assert_eq!(
        lookup("database", json!({ "player": "Magnus Carlsen" }))
            .unwrap_err()
            .message,
        "Choose a game database."
    );
    let long = "a".repeat(81);
    assert_eq!(
        lookup("database", json!({ "database": "tata-1", "player": long }))
            .unwrap_err()
            .message,
        "player: invalid value, expected a name"
    );
    // Checked and passed on: the stand-in answers nothing of its own.
    let _answer = lookup(
        "database",
        json!({ "database": "tata-1", "player": "Magnus Carlsen" }),
    );
    assert_eq!(api.calls(), ["positionLookup"]);
}

/// What a call's run left: its answer as JSON (or its refusal), the methods that ran, the
/// refusals reported and the profile areas reported changed.
type Outcome = (
    Result<Value, String>,
    Vec<String>,
    Vec<String>,
    Vec<&'static [ProfileArea]>,
);

/// `call` run typed (`CoreCall::run`) and by name (`dispatch`), each on a fresh core whose
/// assistance checks answer `blocked` in turn.
fn typed_and_by_name<C: CoreCall + Clone>(call: C, blocked: &[Assistance]) -> [Outcome; 2]
where
    C::Answer: serde::Serialize,
{
    let outcome = |api: recorder::Api, answered: Result<Value, String>| {
        (
            answered,
            api.calls(),
            std::mem::take(&mut *api.0.refused.lock().unwrap()),
            std::mem::take(&mut *api.0.changed.lock().unwrap()),
        )
    };
    let typed = recorder::Api::default();
    typed.0.blocked_after(blocked);
    let answered = futures_lite_block_on(call.clone().run(&typed))
        .map(|answer| serde_json::to_value(answer).expect("an answer as JSON"))
        .map_err(|refused| refused.message);
    let typed = outcome(typed, answered);
    let by_name = recorder::Api::default();
    by_name.0.blocked_after(blocked);
    let args = call.args().expect("args");
    let answered = futures_lite_block_on(dispatch(&by_name, C::METHOD, args))
        .map_err(|refused| refused.message);
    [typed, outcome(by_name, answered)]
}

/// A typed call runs as the same call by name: the same answer, the same refusal of its
/// arguments (each alone, and together), the same assistance gates before and after, the same
/// profile areas reported. The typed run writes no JSON, so a check, gate or report it skipped
/// would show here.
#[test]
fn a_typed_call_runs_as_the_same_call_by_name() {
    use kchess_contracts::check::{Fen, LibraryId, Moves};
    use kchess_contracts::types::{LookupOptions, PositionLookupKind, ViewPreference, WindowState};
    let start = Fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1".into());
    let review = calls::ReviewGet {
        fen: start.clone(),
        moves: Moves(vec!["e2e4".into()]),
        variant: None,
    };
    for blocked in [
        &[Unverified][..],
        &[LiveGame],
        &[Allowed, LiveGame],
        &[Allowed, Allowed],
    ] {
        let [typed, by_name] = typed_and_by_name(review.clone(), blocked);
        assert_eq!(typed, by_name, "{blocked:?}");
    }
    let [typed, by_name] = typed_and_by_name(
        calls::ReviewGet {
            fen: Fen("not a position".into()),
            ..review
        },
        &[],
    );
    assert!(typed.0.is_err() && typed.2.len() == 1, "{typed:?}");
    assert_eq!(typed, by_name);

    // A write reports its area once it succeeded, and nothing when refused.
    for id in ["game-1", ""] {
        let call = calls::RemoveArchivedGame {
            id: LibraryId(id.into()),
        };
        let [typed, by_name] = typed_and_by_name(call, &[]);
        assert_eq!(typed, by_name, "{id:?}");
    }
    let window = WindowState {
        x: 10.0,
        y: 20.5,
        width: 1320.0,
        height: 880.0,
        maximized: true,
        full_screen: false,
    };
    let [written, _] = typed_and_by_name(
        calls::SetViewPreference {
            preference: ViewPreference::WindowState(Some(window)),
        },
        &[],
    );
    assert_eq!(written.3, [&[ProfileArea::ViewPreferences][..]]);
    // Set and forgotten, of a plain value and of a shape.
    for preference in [
        ViewPreference::WindowState(Some(window)),
        ViewPreference::WindowState(None),
        ViewPreference::BookSplit(Some(vec![0.25, 0.75])),
        ViewPreference::BookSplit(None),
    ] {
        let call = calls::SetViewPreference {
            preference: preference.clone(),
        };
        let [typed, by_name] = typed_and_by_name(call, &[]);
        assert_eq!(typed, by_name, "{preference:?}");
    }

    // The arguments checked together: a Lichess username, or any name for a game database.
    for (kind, player) in [
        (PositionLookupKind::Player, "a"),
        (PositionLookupKind::Player, "DrNykterstein"),
        (PositionLookupKind::Database, "Magnus Carlsen"),
    ] {
        let call = calls::PositionLookup {
            kind,
            fen: start.clone(),
            options: Some(LookupOptions {
                player: Some(player.into()),
                ..LookupOptions::default()
            }),
        };
        for blocked in [&[][..], &[LiveGame]] {
            let [typed, by_name] = typed_and_by_name(call.clone(), blocked);
            assert_eq!(typed, by_name, "{kind:?} {player} {blocked:?}");
        }
    }
}

/// A typed call's arguments read, written from a borrowed call, as the JSON it sends does.
#[test]
fn a_typed_call_s_arguments_read_as_their_json() {
    use kchess_contracts::check::{Bounded, ChapterPgn};
    let study = calls::StudyCommand {
        command: kchess_contracts::types::StudyCommand::Duplicate { id: "a".into() },
        incremental: None,
        based_on: Some(ChapterPgn("abc".into())),
    };
    let stop = calls::StopAnalysis {
        kill: None,
        client: Some(Bounded(7)),
    };
    let unset = calls::StopAnalysis {
        kill: Some(true),
        client: None,
    };
    assert_eq!(study.checked().unwrap(), study.args().unwrap());
    assert_eq!(stop.checked().unwrap(), stop.args().unwrap());
    // An optional argument left out at the end is not sent by name, and is absent either way.
    assert_eq!(unset.checked().unwrap(), [json!(true), Value::Null]);
    assert_eq!(unset.args().unwrap(), [json!(true)]);
}

/// A call made as a Lichess account answers its result, or that the account must connect again.
#[test]
fn a_reply_crosses_as_its_result_or_needs_reconnect() {
    use kchess_contracts::types::{LichessStudy, Reply};
    let done = Reply::Done(vec![LichessStudy {
        id: "abcdEFGH".into(),
        name: "Endgames".into(),
        updated_at: 9,
    }]);
    let wire = r#"[{"id":"abcdEFGH","name":"Endgames","updatedAt":9}]"#;
    assert_eq!(serde_json::to_string(&done).unwrap(), wire);
    assert_eq!(
        serde_json::from_str::<Reply<Vec<LichessStudy>>>(wire).unwrap(),
        done
    );
    let reconnect = Reply::<Vec<LichessStudy>>::NeedsReconnect;
    let wire = r#"{"needsReconnect":true}"#;
    assert_eq!(serde_json::to_string(&reconnect).unwrap(), wire);
    assert_eq!(
        serde_json::from_str::<Reply<Vec<LichessStudy>>>(wire).unwrap(),
        reconnect
    );
}

/// Runs a future that never waits on anything outside itself.
fn futures_lite_block_on<F: std::future::Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    match future.as_mut().poll(&mut cx) {
        std::task::Poll::Ready(output) => output,
        std::task::Poll::Pending => panic!("the test core never waits"),
    }
}

#[allow(unused_variables)]
mod recorder {
    use super::*;
    use kchess_contracts::CoreError;
    use kchess_contracts::core_api::*;

    #[derive(Default)]
    pub struct Api(pub Recorder, pub Mutex<Vec<String>>);

    impl Api {
        pub fn calls(&self) -> Vec<String> {
            std::mem::take(&mut self.1.lock().unwrap())
        }

        /// Every method answers `null`, which reads as any answer that may be nothing.
        fn ran(&self, method: &str) -> Result<Value, CoreError> {
            self.1.lock().unwrap().push(method.into());
            match self.0.failing.lock().unwrap().take() {
                Some(cause) => Err(cause),
                None => Ok(Value::Null),
            }
        }
    }

    impl CoreApi for Api {
        fn assistance(&self) -> Assistance {
            self.0.blocked.lock().unwrap().pop().unwrap_or(Allowed)
        }
        fn refused_arguments(&self, method: &str, cause: &str) {
            self.0
                .refused
                .lock()
                .unwrap()
                .push(format!("{method}: {cause}"));
        }
        fn changed(&self, areas: &'static [ProfileArea]) {
            self.0.changed.lock().unwrap().push(areas);
        }
        fn failed(&self, method: &str, cause: &CoreError) {
            self.0
                .failed
                .lock()
                .unwrap()
                .push(format!("{method}: {}", cause.message));
        }
    }

    impl AnswerEveryMethod for Api {
        fn answer_method(&self, method: &'static str) -> Result<Value, CoreError> {
            self.ran(method)
        }
    }
}
