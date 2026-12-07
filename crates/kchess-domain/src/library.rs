//! Library document decoders: semantic validation before a document reaches the library or a
//! board. Each returns the document normalized.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::decode::{Loose, Object, object, present};
use crate::js;
use crate::misc::constants::HistoryKind;
use crate::named::Named;
use crate::records::review::Judgment;
use crate::replay;
use crate::result::GameResult;
use crate::tactics::MissedTactic;
use crate::tree;

pub const MAX_STUDIES: usize = 50;
pub const MAX_CHAPTERS: usize = 64;
pub const MAX_MISTAKES: usize = 500;

use crate::variant::{Setup, Variant};

/// A string no longer than `max` UTF-16 units.
fn within(text: String, max: usize) -> Option<String> {
    (js::utf16_len(&text) <= max).then_some(text)
}

/* ── Studies ── */

/// A study's chapter: its id, name and PGN.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(expecting = "an object")]
pub struct StudyChapter {
    pub id: String,
    pub name: String,
    pub pgn: String,
}

/// The Lichess study a local one is a copy of, and the PGN as it was downloaded.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StudyCloud {
    pub account: String,
    pub id: String,
    pub downloaded_pgn: String,
    /// Chapters were added, removed or moved since the download.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub structure_changed: bool,
    /// When the study was downloaded or last uploaded, by this computer's clock, in milliseconds.
    /// Absent for a link made before it was kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub downloaded_at: Option<f64>,
    /// When Lichess said the study last changed, in milliseconds, as the download of
    /// `downloaded_pgn` said (its `Last-Modified`): a study Lichess has not changed since need not
    /// be downloaded again. Absent when Lichess did not say, after an upload, and for a link made
    /// before it was kept: such a copy is downloaded again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lichess_modified: Option<f64>,
}

/// A study as the library keeps it. Its `pgn` is its first chapter's.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Study {
    pub id: String,
    pub name: String,
    pub pgn: String,
    pub chapters: Vec<StudyChapter>,
    /// In milliseconds since the epoch, in the form it was written: whole when a command wrote
    /// it, fractional when read back from the profile.
    pub updated_at: serde_json::Number,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cloud: Option<StudyCloud>,
}

impl Study {
    pub fn chapter(&self, id: &str) -> Option<&StudyChapter> {
        self.chapters.iter().find(|chapter| chapter.id == id)
    }

    pub fn updated_at_ms(&self) -> f64 {
        self.updated_at.as_f64().unwrap_or_default()
    }
}

/// A stored or sent study as written: each key read once. The texts must be strings and the
/// time a number, or the study is not one.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredStudy {
    id: String,
    name: String,
    pgn: String,
    updated_at: f64,
    /// Absent or null: a study from before chapters. Anything but a list is no study, and so is
    /// a list holding anything but chapters.
    #[serde(default)]
    chapters: Option<Vec<Object<StoredChapter>>>,
    /// A broken link is dropped and the study kept.
    #[serde(default)]
    cloud: Object<StoredCloud>,
}

#[derive(Deserialize)]
struct StoredChapter {
    id: String,
    name: String,
    pgn: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredCloud {
    account: String,
    id: String,
    downloaded_pgn: String,
    #[serde(default)]
    structure_changed: Loose<bool>,
    #[serde(default)]
    downloaded_at: Loose<f64>,
    #[serde(default)]
    lichess_modified: Loose<f64>,
}

fn decode_chapters(
    chapters: Option<Vec<Object<StoredChapter>>>,
    fallback: StudyChapter,
) -> Option<Vec<StudyChapter>> {
    let Some(chapters) = chapters else {
        return tree::valid_pgn(&fallback.pgn).then(|| vec![fallback]);
    };
    if chapters.is_empty() || chapters.len() > MAX_CHAPTERS {
        return None;
    }
    chapters
        .into_iter()
        .map(|Object(chapter)| {
            let StoredChapter { id, name, pgn } = chapter?;
            tree::valid_pgn(&pgn).then_some(StudyChapter { id, name, pgn })
        })
        .collect()
}

fn cloud_id(s: &str) -> bool {
    s.len() == 8 && s.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// A stored or sent study, checked: every chapter's PGN valid. A study from before chapters is
/// its one chapter, and a broken cloud link is dropped.
pub fn decode_study(raw: &Value) -> Option<Study> {
    study_of(object(raw)?)
}

fn study_of(item: StoredStudy) -> Option<Study> {
    let chapters = decode_chapters(
        item.chapters,
        StudyChapter {
            id: item.id.clone(),
            name: item.name.clone(),
            pgn: item.pgn,
        },
    )?;
    let cloud = item.cloud.0.and_then(|cloud| {
        cloud_id(&cloud.id).then(|| StudyCloud {
            account: cloud.account,
            id: cloud.id,
            downloaded_pgn: cloud.downloaded_pgn,
            structure_changed: cloud.structure_changed.0 == Some(true),
            downloaded_at: cloud.downloaded_at.0,
            lichess_modified: cloud.lichess_modified.0,
        })
    });
    Some(Study {
        id: item.id,
        name: item.name,
        pgn: chapters[0].pgn.clone(),
        chapters,
        updated_at: float(item.updated_at),
        cloud,
    })
}

/// The studies document: its version, which JavaScript's `Number(…)` read (so `"2"` is 2), and
/// its items.
#[derive(Deserialize)]
struct StoredStudies {
    #[serde(default, deserialize_with = "present")]
    version: Option<Value>,
    #[serde(default)]
    items: Loose<Vec<Object<StoredStudy>>>,
}

/// Invalid studies are left out rather than failing the whole library.
pub fn decode_studies(raw: &Value) -> Option<Vec<Study>> {
    let doc: StoredStudies = object(raw)?;
    let version = js::to_number(doc.version.as_ref());
    if doc.version.is_none() || !(version == 1.0 || version == 2.0) {
        return None;
    }
    Some(
        doc.items
            .0?
            .into_iter()
            .take(MAX_STUDIES)
            .filter_map(|Object(study)| study_of(study?))
            .collect(),
    )
}

/* ── Played games ── */

/// A game played in KChess as Game history keeps it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlayedGame {
    pub id: String,
    pub source: HistoryKind,
    /// When its first move was played, in milliseconds since the epoch.
    pub started_at: f64,
    pub updated_at: f64,
    pub white: String,
    pub black: String,
    /// `*` while it is unfinished.
    pub result: GameResult,
    pub reason: String,
    /// It will not be played on (a resumed game's entry is open until then).
    pub finished: bool,
    pub setup: Setup,
    /// UCI moves from the setup.
    pub moves: Vec<String>,
    pub time_control: String,
    /// The clocks at the end, for a chess clock game.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock_summary: Option<String>,
}

impl PlayedGame {
    /// The player's side in a computer game: the one `computer::players` named
    /// `computer::PLAYER`. A game at the board or on the clock has none.
    pub fn player_side(&self) -> Option<shakmaty::Color> {
        use crate::games::computer::PLAYER;
        if self.source != HistoryKind::Computer {
            None
        } else if self.white == PLAYER {
            Some(shakmaty::Color::White)
        } else if self.black == PLAYER {
            Some(shakmaty::Color::Black)
        } else {
            None
        }
    }

    /// How the game ended for its player: `win`, `loss` or `draw` for the player's side, the
    /// winning colour (`white`, `black`) or `draw` at the board; `unfinished`, `ongoing` or
    /// `clock` when it has no result.
    pub fn outcome(&self) -> &'static str {
        if self.source == HistoryKind::Clock {
            return "clock";
        }
        match self.result.winner() {
            Some(winner) => match self.player_side() {
                None => crate::color::name(winner),
                Some(you) if you == winner => "win",
                Some(_) => "loss",
            },
            None if self.result == GameResult::Draw => "draw",
            None if !self.finished => "ongoing",
            None => "unfinished",
        }
    }
}

/// A stored or sent played game as written: each key read once. Every one but the clock
/// summary is needed, with its type: a game missing one, or holding another, is not one.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredGame {
    id: String,
    source: String,
    started_at: f64,
    updated_at: f64,
    result: String,
    finished: bool,
    white: String,
    black: String,
    reason: String,
    time_control: String,
    /// Optional, but a string when present (null is not).
    #[serde(default, deserialize_with = "present")]
    clock_summary: Option<String>,
    setup: Object<StoredSetup>,
    moves: Vec<String>,
}

#[derive(Deserialize)]
struct StoredSetup {
    variant: String,
    fen: String,
}

/// A stored or sent played game, checked: every field in bounds and every move legal.
pub fn decode_archived_game(raw: &Value) -> Option<PlayedGame> {
    let g: StoredGame = object(raw)?;
    let id = within(g.id, 80)?;
    let source = HistoryKind::from_key(&g.source)?;
    let result = GameResult::from_key(&g.result)?;
    let white = within(g.white, 200)?;
    let black = within(g.black, 200)?;
    let reason = within(g.reason, 200)?;
    let time_control = within(g.time_control, 200)?;
    let clock_summary = match g.clock_summary {
        None => None,
        Some(summary) => Some(within(summary, 200)?),
    };
    let setup = g.setup.0?;
    let variant = Variant::from_key(&setup.variant)?;
    let fen = within(setup.fen, 120)?;
    if g.moves.len() > 1024 || g.moves.iter().any(|m| js::utf16_len(m) > 10) {
        return None;
    }
    if replay::replay_setup_count(variant, &fen, &g.moves) != Some(g.moves.len()) {
        return None;
    }
    Some(PlayedGame {
        id,
        source,
        started_at: g.started_at,
        updated_at: g.updated_at,
        white,
        black,
        result,
        reason,
        finished: g.finished,
        setup: Setup { variant, fen },
        moves: g.moves,
        time_control,
        clock_summary,
    })
}

pub const MAX_ARCHIVED_GAMES: usize = 500;

/* ── Mistake drills ── */

/// A position from a reviewed game to practise: the move that was missed and the line after it.
/// Its numbers keep the form they were written in (a drill answered since it was read writes
/// whole numbers, one read back from the profile fractional ones): the `*_ms`, `streak` and
/// `attempts` methods read them.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Drill {
    /// The review's key and the ply, `key:ply`.
    pub id: String,
    pub fen: String,
    /// The best move, then the line after it (UCI).
    pub solution: Vec<String>,
    /// How bad the missed move was. A judgment this release does not know is kept as it was
    /// stored.
    pub judgment: Named<Judgment>,
    pub due_at: serde_json::Number,
    /// Right answers in a row.
    pub streak: serde_json::Number,
    pub attempts: serde_json::Number,
    /// Played by this variant's rules; standard chess when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<Variant>,
    /// The tactic behind the mistake, when one is named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tactic: Option<MissedTactic>,
}

impl Drill {
    /// When it is next due, in milliseconds since the epoch.
    pub fn due_at_ms(&self) -> f64 {
        self.due_at.as_f64().unwrap_or_default()
    }

    pub fn streak(&self) -> f64 {
        self.streak.as_f64().unwrap_or_default()
    }

    pub fn attempts(&self) -> f64 {
        self.attempts.as_f64().unwrap_or_default()
    }
}

/// A finite number, written as `serde_json` writes an `f64` (with a fraction).
fn float(n: f64) -> serde_json::Number {
    serde_json::Number::from_f64(n).unwrap_or_else(|| 0.into())
}

/// The mistakes document: version 1 and its items.
#[derive(Deserialize)]
struct StoredMistakes {
    #[serde(default)]
    version: Loose<f64>,
    #[serde(default)]
    items: Loose<Vec<Object<StoredDrill>>>,
}

/// A stored drill as written: each key read once. The texts, the solution and the numbers are
/// needed, with their types: a drill missing one, or holding another, is left out.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredDrill {
    id: String,
    fen: String,
    solution: Vec<String>,
    /// Absent or null: standard chess. Any other value must name a variant.
    #[serde(default)]
    variant: Option<String>,
    due_at: f64,
    streak: f64,
    attempts: f64,
    /// A kind this release does not know is no kind, not a broken drill.
    #[serde(default)]
    tactic: Loose<String>,
    /// Kept as JavaScript's `String(…)` wrote it: absent is `undefined`.
    #[serde(default, deserialize_with = "present")]
    judgment: Option<Value>,
}

pub fn decode_mistakes(raw: &Value) -> Option<Vec<Drill>> {
    let doc: StoredMistakes = object(raw)?;
    if doc.version.0 != Some(1.0) {
        return None;
    }
    Some(
        doc.items
            .0?
            .into_iter()
            .take(MAX_MISTAKES)
            .filter_map(|Object(item)| drill_of(item?))
            .collect(),
    )
}

fn drill_of(item: StoredDrill) -> Option<Drill> {
    // A drill from a variant game is played by that variant's rules.
    let variant = match item.variant {
        None => None,
        Some(variant) => Some(Variant::from_key(&variant)?),
    };
    let solution = item.solution;
    let playable = match variant {
        Some(variant) => replay::replay_setup_count(variant, &item.fen, &solution)? + 1,
        None => replay::replay_positions_count(&item.fen, &solution),
    };
    if playable != solution.len() + 1 {
        return None;
    }
    let whole = |n: f64| (n.fract() == 0.0).then_some(n);
    Some(Drill {
        judgment: Named::from(js::to_string(item.judgment.as_ref())),
        id: item.id,
        fen: item.fen,
        solution,
        due_at: float(item.due_at),
        streak: float(whole(item.streak)?),
        attempts: float(whole(item.attempts)?),
        variant,
        tactic: item.tactic.0.as_deref().and_then(MissedTactic::from_key),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

    fn game(moves: &[&str]) -> Value {
        json!({
            "id": "g1", "source": "board", "startedAt": 1, "updatedAt": 2,
            "white": "A", "black": "B", "result": "*", "reason": "", "finished": false,
            "setup": { "variant": "standard", "fen": START }, "moves": moves, "timeControl": "-",
        })
    }

    /// A game Game history stored while its result was a string reads with every result, and
    /// writes back exactly as it was stored; any other result is still refused.
    #[test]
    fn stored_played_games_keep_their_result_strings() {
        for result in ["*", "1-0", "0-1", "1/2-1/2"] {
            let stored = json!({
                "id": "g1", "source": "computer", "startedAt": 1.5, "updatedAt": 2.5,
                "white": "You", "black": "Stockfish", "result": result, "reason": "Checkmate",
                "finished": true, "setup": { "variant": "standard", "fen": START },
                "moves": ["e2e4"], "timeControl": "-",
            });
            let game = decode_archived_game(&stored).unwrap();
            assert_eq!(game.result.as_str(), result);
            assert_eq!(serde_json::to_value(&game).unwrap(), stored);
            assert_eq!(serde_json::from_value::<PlayedGame>(stored).unwrap(), game);
        }
        for result in ["draw", "", "½-½", "1–0"] {
            let mut stored = game(&[]);
            stored["result"] = json!(result);
            assert_eq!(decode_archived_game(&stored), None, "{result}");
        }
    }

    #[test]
    fn played_games_end_for_their_player_or_by_colour() {
        let computer = |white: &str, black: &str, result: &str| {
            let mut game = decode_archived_game(&game(&[])).unwrap();
            game.source = HistoryKind::Computer;
            (game.white, game.black) = (white.into(), black.into());
            game.result = GameResult::from_key(result).unwrap();
            game.finished = true;
            game
        };
        assert_eq!(computer("You", "Stockfish", "1-0").outcome(), "win");
        assert_eq!(computer("You", "Stockfish", "0-1").outcome(), "loss");
        assert_eq!(computer("Stockfish", "You", "1-0").outcome(), "loss");
        assert_eq!(computer("Stockfish", "You", "0-1").outcome(), "win");
        assert_eq!(computer("You", "Stockfish", "1/2-1/2").outcome(), "draw");
        assert_eq!(computer("White", "Black", "0-1").outcome(), "black");
        assert_eq!(computer("You", "Stockfish", "*").outcome(), "unfinished");
        let board = decode_archived_game(&game(&[])).unwrap();
        assert_eq!(board.outcome(), "ongoing");
        let clock = PlayedGame {
            source: HistoryKind::Clock,
            result: GameResult::WhiteWins,
            ..board
        };
        assert_eq!(clock.outcome(), "clock");
        assert_eq!(
            computer("White", "You", "*").player_side(),
            Some(shakmaty::Color::Black)
        );
        assert_eq!(computer("White", "Black", "*").player_side(), None);
        let mut named_at_the_board = computer("You", "Black", "1-0");
        named_at_the_board.source = HistoryKind::Board;
        assert_eq!(named_at_the_board.player_side(), None);
        assert_eq!(named_at_the_board.outcome(), "white");
    }

    #[test]
    fn studies_drop_invalid_chapters_and_keep_cloud_links() {
        let doc = json!({ "version": 2, "items": [
            { "id": "s", "name": "S", "pgn": "1. e4 *", "updatedAt": 1,
              "cloud": { "account": "a", "id": "abcdEFGH", "downloadedPgn": "", "structureChanged": true } },
            { "id": "bad", "name": "B", "pgn": "1. e5 *", "updatedAt": 1 },
        ]});
        let studies = decode_studies(&doc).unwrap();
        assert_eq!(studies.len(), 1);
        assert!(studies[0].cloud.as_ref().unwrap().structure_changed);
        assert_eq!(studies[0].chapters[0].id, "s");
    }

    /// A study from before chapters is its one chapter, read back in the library's key order with
    /// its time fractional and a link without `structureChanged` written without it; a broken
    /// link is dropped and the study kept.
    #[test]
    fn a_stored_study_reads_back_as_the_library_writes_it() {
        let stored = json!({ "updatedAt": 7, "pgn": "1. e4 *", "name": "S", "id": "s",
            "cloud": { "account": "a", "id": "abcdEFGH", "downloadedPgn": "1. e4 *", "structureChanged": false } });
        assert_eq!(
            serde_json::to_string(&decode_study(&stored).unwrap()).unwrap(),
            r#"{"id":"s","name":"S","pgn":"1. e4 *","chapters":[{"id":"s","name":"S","pgn":"1. e4 *"}],"updatedAt":7.0,"cloud":{"account":"a","id":"abcdEFGH","downloadedPgn":"1. e4 *"}}"#
        );
        let broken = json!({ "id": "s", "name": "S", "pgn": "*", "updatedAt": 1, "cloud": { "id": "short" } });
        assert_eq!(decode_study(&broken).unwrap().cloud, None);
    }

    /// A drill's schedule reads back as the numbers it was stored with.
    #[test]
    fn a_drill_reads_its_schedule() {
        let doc = json!({ "version": 1, "items": [
            { "id": "m", "fen": START, "solution": ["e2e4"], "dueAt": 1234.5, "streak": 2, "attempts": 3 },
        ]});
        let drill = &decode_mistakes(&doc).unwrap()[0];
        assert_eq!(
            (drill.due_at_ms(), drill.streak(), drill.attempts()),
            (1234.5, 2.0, 3.0)
        );
    }

    /// A drill keeps the tactic behind it; one this release does not know leaves the drill
    /// without one rather than dropping it.
    #[test]
    fn a_drill_keeps_its_tactic_and_survives_an_unknown_one() {
        let tactic = |tactic: Value| {
            let doc = json!({ "version": 1, "items": [
                { "id": "m", "fen": START, "solution": ["e2e4"], "dueAt": 1, "streak": 0,
                  "attempts": 0, "tactic": tactic },
            ]});
            decode_mistakes(&doc).unwrap()[0].tactic
        };
        assert_eq!(tactic(json!("missedFork")), Some(MissedTactic::MissedFork));
        assert_eq!(tactic(json!("skewer")), None);
        assert_eq!(tactic(Value::Null), None);
    }

    /// A drill's judgment reads as the judgment it names and writes back as the same text; one
    /// this release does not know, or none, keeps the drill and its text.
    #[test]
    fn a_drill_keeps_its_judgment_text() {
        let judgment = |judgment: Value| {
            let mut item = json!({ "id": "m", "fen": START, "solution": ["e2e4"], "dueAt": 1,
                                   "streak": 0, "attempts": 0 });
            if !judgment.is_null() {
                item["judgment"] = judgment;
            }
            let drill =
                decode_mistakes(&json!({ "version": 1, "items": [item] })).unwrap()[0].clone();
            let written = serde_json::to_value(&drill).unwrap();
            let read: Drill = serde_json::from_value(written.clone()).unwrap();
            assert_eq!(read, drill);
            (drill.judgment, written["judgment"].clone())
        };
        for known in Judgment::ALL {
            let (read, written) = judgment(json!(known.as_str()));
            assert_eq!(
                (read.known(), written),
                (Some(*known), json!(known.as_str()))
            );
        }
        let (read, written) = judgment(json!("dubious"));
        assert_eq!((read.known(), written), (None, json!("dubious")));
        let (read, written) = judgment(Value::Null);
        assert_eq!((read.known(), written), (None, json!("undefined")));
    }

    /// A study finds a chapter by its id and keeps when it was last changed.
    #[test]
    fn a_study_finds_its_chapters_by_id() {
        let study = decode_study(
            &json!({ "id": "s", "name": "S", "pgn": "1. e4 *", "updatedAt": 1234.5,
            "chapters": [
                { "id": "c1", "name": "One", "pgn": "1. e4 *" },
                { "id": "c2", "name": "Two", "pgn": "1. d4 *" },
            ] }),
        )
        .unwrap();
        assert_eq!(study.updated_at_ms(), 1234.5);
        assert_eq!(study.chapter("c2").map(|c| c.name.as_str()), Some("Two"));
        assert_eq!(study.chapter("c1").map(|c| c.name.as_str()), Some("One"));
        assert_eq!(study.chapter("c3"), None);
    }

    /// A cloud link names a Lichess study by its eight-character id.
    #[test]
    fn a_cloud_link_needs_an_eight_character_id() {
        let cloud = |id: &str| {
            let stored = json!({ "id": "s", "name": "S", "pgn": "*", "updatedAt": 1,
                "cloud": { "account": "a", "id": id, "downloadedPgn": "" } });
            decode_study(&stored).unwrap().cloud.map(|cloud| cloud.id)
        };
        assert_eq!(cloud("abcdEFG1").as_deref(), Some("abcdEFG1"));
        for broken in ["abcd-FGH", "abcdEFG", "abcdEFGH1", ""] {
            assert_eq!(cloud(broken), None, "{broken:?}");
        }
    }

    /// A study library is version 1 or 2, with its items.
    #[test]
    fn a_study_library_has_a_known_version_and_its_items() {
        let study = json!({ "id": "s", "name": "S", "pgn": "1. e4 *", "updatedAt": 1 });
        let count = |doc: Value| decode_studies(&doc).map(|studies| studies.len());
        assert_eq!(count(json!({ "version": 1, "items": [study] })), Some(1));
        assert_eq!(count(json!({ "version": 2, "items": [study] })), Some(1));
        assert_eq!(count(json!({ "version": 3, "items": [study] })), None);
        assert_eq!(count(json!({ "items": [study] })), None);
        assert_eq!(count(json!({ "version": 2 })), None);
        assert_eq!(count(json!({ "version": 2, "items": {} })), None);
    }

    /// A study holds 1 to 64 chapters.
    #[test]
    fn a_study_holds_between_one_and_64_chapters() {
        let with = |count: usize| {
            let chapters: Vec<Value> = (0..count)
                .map(|i| json!({ "id": format!("c{i}"), "name": "C", "pgn": "1. e4 *" }))
                .collect();
            decode_study(&json!({ "id": "s", "name": "S", "pgn": "*", "updatedAt": 1,
                "chapters": chapters }))
            .map(|study| study.chapters.len())
        };
        assert_eq!(with(0), None);
        assert_eq!(with(1), Some(1));
        assert_eq!(with(64), Some(64));
        assert_eq!(with(65), None);
    }

    #[test]
    fn a_played_game_holds_1024_moves_at_most() {
        let shuffle = |count: usize| {
            ["g1f3", "g8f6", "f3g1", "f6g8"]
                .iter()
                .cycle()
                .take(count)
                .copied()
                .collect::<Vec<_>>()
        };
        let kept = decode_archived_game(&game(&shuffle(1024))).expect("1024 moves are kept");
        assert_eq!(kept.moves.len(), 1024);
        assert!(decode_archived_game(&game(&shuffle(1025))).is_none());
    }

    /// A drill from a variant game is replayed by that variant's rules, and kept with it.
    #[test]
    fn a_variant_drill_is_kept_when_its_solution_is_playable() {
        let drills = |solution: Value| {
            decode_mistakes(&json!({ "version": 1, "items": [
                { "id": "m", "fen": START, "variant": "atomic", "solution": solution,
                  "dueAt": 1, "streak": 0, "attempts": 0 },
            ]}))
            .unwrap()
        };
        let kept = drills(json!(["e2e4", "e7e5"]));
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].variant, Some(Variant::Atomic));
        assert!(drills(json!(["e2e4", "e2e4"])).is_empty());
    }

    /// A played game keeps the variant it was played in, and one KChess does not know is
    /// refused rather than read as standard chess.
    #[test]
    fn a_played_game_keeps_its_variant() {
        let mut atomic = game(&["e2e4"]);
        atomic["setup"]["variant"] = json!("atomic");
        assert_eq!(
            decode_archived_game(&atomic).unwrap().setup.variant,
            Variant::Atomic
        );
        atomic["setup"]["variant"] = json!("shogi");
        assert!(decode_archived_game(&atomic).is_none());
    }

    /// A text's limit counts UTF-16 units.
    #[test]
    fn a_text_is_within_its_utf16_length() {
        assert_eq!(within("abc".into(), 3).as_deref(), Some("abc"));
        assert_eq!(within("abcd".into(), 3), None);
        assert_eq!(within("a😀".into(), 2), None);
    }

    /// The readers the records replaced, picking each field from the `Value`: the oracle that
    /// the records read every stored document as they did.
    mod by_value {
        use super::super::*;
        use crate::js::string;
        use serde_json::{Map, Value};

        /// `typeof v === 'string' && v.length <= max`
        fn text(v: Option<&Value>, max: usize) -> Option<&str> {
            match v {
                Some(Value::String(s)) if js::utf16_len(s) <= max => Some(s),
                _ => None,
            }
        }

        /// `Number.isFinite(v)`: a number (JSON numbers are always finite).
        fn finite(v: Option<&Value>) -> Option<f64> {
            match v {
                Some(Value::Number(n)) => n.as_f64(),
                _ => None,
            }
        }

        /// `Number.isInteger(v)`
        fn integer(v: Option<&Value>) -> Option<f64> {
            finite(v).filter(|n| n.fract() == 0.0)
        }

        fn is_variant(v: Option<&Value>) -> Option<Variant> {
            string(v).and_then(Variant::from_key)
        }

        fn object(v: Option<&Value>) -> Option<&Map<String, Value>> {
            match v {
                Some(Value::Object(map)) => Some(map),
                _ => None,
            }
        }

        fn decode_chapters(
            raw: Option<&Value>,
            fallback: StudyChapter,
        ) -> Option<Vec<StudyChapter>> {
            let chapters = match raw {
                None | Some(Value::Null) => {
                    return tree::valid_pgn(&fallback.pgn).then(|| vec![fallback]);
                }
                Some(Value::Array(chapters)) => chapters,
                Some(_) => return None,
            };
            if chapters.is_empty() || chapters.len() > MAX_CHAPTERS {
                return None;
            }
            chapters
                .iter()
                .map(|c| {
                    let c = object(Some(c))?;
                    let (id, name, pgn) = (
                        string(c.get("id"))?,
                        string(c.get("name"))?,
                        string(c.get("pgn"))?,
                    );
                    tree::valid_pgn(pgn).then(|| StudyChapter {
                        id: id.into(),
                        name: name.into(),
                        pgn: pgn.into(),
                    })
                })
                .collect()
        }

        pub(super) fn decode_study(raw: &Value) -> Option<Study> {
            let item = object(Some(raw))?;
            let id = string(item.get("id"))?;
            let name = string(item.get("name"))?;
            let pgn = string(item.get("pgn"))?;
            let updated_at = finite(item.get("updatedAt"))?;
            let chapters = decode_chapters(
                item.get("chapters"),
                StudyChapter {
                    id: id.into(),
                    name: name.into(),
                    pgn: pgn.into(),
                },
            )?;
            let cloud = object(item.get("cloud")).and_then(|cloud| {
                let (account, cid, downloaded) = (
                    string(cloud.get("account"))?,
                    string(cloud.get("id"))?,
                    string(cloud.get("downloadedPgn"))?,
                );
                cloud_id(cid).then(|| StudyCloud {
                    account: account.into(),
                    id: cid.into(),
                    downloaded_pgn: downloaded.into(),
                    structure_changed: cloud.get("structureChanged") == Some(&Value::Bool(true)),
                    downloaded_at: cloud.get("downloadedAt").and_then(Value::as_f64),
                    lichess_modified: cloud.get("lichessModified").and_then(Value::as_f64),
                })
            });
            Some(Study {
                id: id.into(),
                name: name.into(),
                pgn: chapters[0].pgn.clone(),
                chapters,
                updated_at: float(updated_at),
                cloud,
            })
        }

        /// Invalid studies are left out rather than failing the whole library.
        pub(super) fn decode_studies(raw: &Value) -> Option<Vec<Study>> {
            let doc = object(Some(raw))?;
            let version = js::to_number(doc.get("version"));
            if !doc.contains_key("version")
                || !(version == 1.0 || version == 2.0)
                || !doc.contains_key("items")
            {
                return None;
            }
            let Value::Array(items) = doc.get("items")? else {
                return None;
            };
            Some(
                items
                    .iter()
                    .take(MAX_STUDIES)
                    .filter_map(decode_study)
                    .collect(),
            )
        }

        pub(super) fn decode_archived_game(raw: &Value) -> Option<PlayedGame> {
            let g = object(Some(raw))?;
            let id = text(g.get("id"), 80)?;
            let source = string(g.get("source")).and_then(HistoryKind::from_key)?;
            let started_at = finite(g.get("startedAt"))?;
            let updated_at = finite(g.get("updatedAt"))?;
            let result = string(g.get("result")).and_then(GameResult::from_key)?;
            let Some(Value::Bool(finished)) = g.get("finished") else {
                return None;
            };
            let white = text(g.get("white"), 200)?;
            let black = text(g.get("black"), 200)?;
            let reason = text(g.get("reason"), 200)?;
            let time_control = text(g.get("timeControl"), 200)?;
            let clock_summary = match g.get("clockSummary") {
                None => None,
                some => Some(text(some, 200)?),
            };
            if js::falsy(g.get("setup")) {
                return None;
            }
            let setup = object(g.get("setup"))?;
            let variant = is_variant(setup.get("variant"))?;
            let fen = text(setup.get("fen"), 120)?;
            let Some(Value::Array(moves)) = g.get("moves") else {
                return None;
            };
            if moves.len() > 1024 {
                return None;
            }
            let moves: Vec<&str> = moves
                .iter()
                .map(|m| text(Some(m), 10))
                .collect::<Option<_>>()?;
            if replay::replay_setup_count(variant, fen, &moves) != Some(moves.len()) {
                return None;
            }
            Some(PlayedGame {
                id: id.into(),
                source,
                started_at,
                updated_at,
                white: white.into(),
                black: black.into(),
                result,
                reason: reason.into(),
                finished: *finished,
                setup: Setup {
                    variant,
                    fen: fen.into(),
                },
                moves: moves.into_iter().map(String::from).collect(),
                time_control: time_control.into(),
                clock_summary: clock_summary.map(String::from),
            })
        }

        pub(super) fn decode_mistakes(raw: &Value) -> Option<Vec<Drill>> {
            let doc = object(Some(raw))?;
            if finite(doc.get("version")) != Some(1.0) {
                return None;
            }
            let Some(Value::Array(items)) = doc.get("items") else {
                return None;
            };
            Some(
                items
                    .iter()
                    .take(MAX_MISTAKES)
                    .filter_map(|raw| {
                        if js::falsy(Some(raw)) {
                            return None;
                        }
                        let item = object(Some(raw))?;
                        let id = string(item.get("id"))?;
                        let fen = string(item.get("fen"))?;
                        let Some(Value::Array(solution)) = item.get("solution") else {
                            return None;
                        };
                        let solution: Vec<&str> = solution
                            .iter()
                            .map(|m| string(Some(m)))
                            .collect::<Option<_>>()?;
                        // A drill from a variant game is played by that variant's rules.
                        let variant = match item.get("variant") {
                            None | Some(Value::Null) => None,
                            Some(variant) => {
                                Some(string(Some(variant)).and_then(Variant::from_key)?)
                            }
                        };
                        let playable = match variant {
                            Some(variant) => {
                                replay::replay_setup_count(variant, fen, &solution)? + 1
                            }
                            None => replay::replay_positions_count(fen, &solution),
                        };
                        if playable != solution.len() + 1 {
                            return None;
                        }
                        let due_at = finite(item.get("dueAt"))?;
                        let streak = integer(item.get("streak"))?;
                        let attempts = integer(item.get("attempts"))?;
                        // A kind this release does not know is no kind, not a broken drill.
                        let tactic = string(item.get("tactic")).and_then(MissedTactic::from_key);
                        Some(Drill {
                            id: id.into(),
                            fen: fen.into(),
                            solution: solution.into_iter().map(String::from).collect(),
                            judgment: Named::from(js::to_string(item.get("judgment"))),
                            due_at: float(due_at),
                            streak: float(streak),
                            attempts: float(attempts),
                            variant,
                            tactic,
                        })
                    })
                    .collect(),
            )
        }
    }

    /// A study, a library of them, a played game and a mistakes document as the library stores
    /// them, every field present.
    fn recorded_study() -> Value {
        json!({ "id": "s", "name": "S", "pgn": "1. e4 *", "updatedAt": 1.5,
            "chapters": [
                { "id": "c1", "name": "One", "pgn": "1. e4 *" },
                { "id": "c2", "name": "Two", "pgn": "1. d4 *" },
            ],
            "cloud": { "account": "a", "id": "abcdEFGH", "downloadedPgn": "1. e4 *",
                "structureChanged": true, "downloadedAt": 5, "lichessModified": 6.5 } })
    }

    fn recorded_game() -> Value {
        json!({
            "id": "g1", "source": "computer", "startedAt": 1.5, "updatedAt": 2,
            "white": "You", "black": "Stockfish", "result": "1-0", "reason": "Checkmate",
            "finished": true, "setup": { "variant": "atomic", "fen": START },
            "moves": ["e2e4", "e7e5"], "timeControl": "5+0", "clockSummary": "1:00 0:59",
        })
    }

    fn recorded_drill() -> Value {
        json!({ "id": "r:3", "fen": START, "solution": ["e2e4", "e7e5"], "variant": "atomic",
            "judgment": "blunder", "dueAt": 1234.5, "streak": 2, "attempts": 3,
            "tactic": "missedFork" })
    }

    #[test]
    fn studies_read_as_before() {
        let mut checked = 0;
        for case in crate::decode::cases::variants(&recorded_study()) {
            assert_eq!(decode_study(&case), by_value::decode_study(&case), "{case}");
            checked += 1;
        }
        let library = json!({ "version": 2, "items": [recorded_study(), recorded_study()] });
        for case in crate::decode::cases::variants(&library) {
            assert_eq!(
                decode_studies(&case),
                by_value::decode_studies(&case),
                "{case}"
            );
            checked += 1;
        }
        for version in [
            json!("1"),
            json!(" 2 "),
            json!([2]),
            json!(["1"]),
            json!(true),
        ] {
            let case = json!({ "version": version, "items": [recorded_study()] });
            assert_eq!(
                decode_studies(&case),
                by_value::decode_studies(&case),
                "{case}"
            );
        }
        assert!(checked > 1300, "{checked}");
        assert!(decode_study(&recorded_study()).is_some_and(|s| s.cloud.is_some()));
    }

    #[test]
    fn played_games_read_as_before() {
        let mut checked = 0;
        for case in crate::decode::cases::variants(&recorded_game()) {
            assert_eq!(
                decode_archived_game(&case),
                by_value::decode_archived_game(&case),
                "{case}"
            );
            checked += 1;
        }
        assert!(checked > 350, "{checked}");
        assert!(decode_archived_game(&recorded_game()).is_some());
    }

    #[test]
    fn mistakes_read_as_before() {
        let doc = json!({ "version": 1, "items": [recorded_drill(), recorded_drill()] });
        let mut checked = 0;
        for case in crate::decode::cases::variants(&doc) {
            assert_eq!(
                decode_mistakes(&case),
                by_value::decode_mistakes(&case),
                "{case}"
            );
            checked += 1;
        }
        assert!(checked > 500, "{checked}");
        assert_eq!(decode_mistakes(&doc).map(|drills| drills.len()), Some(2));
    }
}
