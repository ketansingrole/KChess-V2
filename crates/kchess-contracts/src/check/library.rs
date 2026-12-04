//! The arguments of the library methods (studies, played games, drills, sessions, repertoire
//! notes) and of the view preferences.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use kchess_domain::color::{self, Color};
use kchess_domain::library::MAX_CHAPTERS;
use kchess_domain::misc::MAX_DOCUMENT;
use kchess_domain::misc::patterns;
use kchess_domain::training::repetition;

use super::*;
use crate::types::{
    ChapterInput, Keyed, MissedTactic, RemoteStudy, SESSION_KINDS, SessionKind, StudyChapter,
    StudyCommand,
};
use kchess_domain::tactics::MISSED_TACTICS;

/* ── Single values ── */

/// A side of the board, as `"white"` or `"black"`.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct Side(
    #[serde(with = "kchess_domain::color::by_name")]
    #[schemars(with = "kchess_domain::color::ColorName")]
    pub Color,
);

impl Validate for Side {
    fn validate(value: Value) -> Result<Self, Refusal> {
        let name: String = picked(value, &["white", "black"], None)?;
        color::from_name(&name)
            .map(Side)
            .ok_or_else(|| "invalid value, expected one of white, black".into())
    }
}

impl Validate for MissedTactic {
    fn validate(value: Value) -> Result<Self, Refusal> {
        picked(value, MISSED_TACTICS, None)
    }
}

impl Validate for SessionKind {
    fn validate(value: Value) -> Result<Self, Refusal> {
        picked(value, SESSION_KINDS, None)
    }
}

/// A page's unfinished session as sent: any object, which the core reads by its kind.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct SessionObject(pub Value);

impl SessionObject {
    /// A session, to send.
    pub fn of(session: &crate::types::SessionDocument) -> SessionObject {
        SessionObject(serde_json::to_value(session).unwrap_or(Value::Null))
    }
}

impl Validate for SessionObject {
    fn validate(value: Value) -> Result<Self, Refusal> {
        ensure(is_object(&value), None, "", || "an object".into())?;
        Ok(SessionObject(value))
    }
}

/// The session a save replaces, as the frontend last read or saved it (`session`, null when the
/// profile had none): the core refuses a save over a session changed elsewhere since.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
pub struct SessionBase {
    pub session: Option<SessionObject>,
}

impl SessionBase {
    /// The session last read or saved, to send.
    pub fn of(session: Option<&crate::types::SessionDocument>) -> SessionBase {
        SessionBase {
            session: session.map(SessionObject::of),
        }
    }
}

impl Validate for SessionBase {
    fn validate(value: Value) -> Result<Self, Refusal> {
        ensure(is_object(&value), None, "", || "an object".into())?;
        let session = match value.get("session") {
            None | Some(Value::Null) => None,
            Some(session) if is_object(session) => Some(SessionObject(session.clone())),
            Some(_) => return Err("session must be an object or null".into()),
        };
        Ok(SessionBase { session })
    }
}

/// A played game to save: an object, whose fields the core checks.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct ArchivedGame(pub Value);

impl ArchivedGame {
    /// A played game, to send.
    pub fn of(game: &kchess_domain::library::PlayedGame) -> ArchivedGame {
        ArchivedGame(serde_json::to_value(game).unwrap_or(Value::Null))
    }
}

impl Validate for ArchivedGame {
    fn validate(value: Value) -> Result<Self, Refusal> {
        if !is_object(&value) {
            return Err("This game cannot be saved.".into());
        }
        Ok(ArchivedGame(value))
    }
}

/// A repertoire's key (`studyId:color`): 1 to 200 characters.
#[derive(
    Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Hash, Default, schemars::JsonSchema,
)]
#[serde(transparent)]
pub struct RepertoireKey(pub String);

impl Validate for RepertoireKey {
    fn validate(value: Value) -> Result<Self, Refusal> {
        let key: String = decode(value, plain)?;
        min_chars(&key, 1, None, "")?;
        max_chars(&key, 200, None, "")?;
        Ok(RepertoireKey(key))
    }
}

/// A repertoire line: its UCI moves, as the spaced-repetition schedule names lines.
#[derive(
    Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Hash, Default, schemars::JsonSchema,
)]
#[serde(transparent)]
pub struct RepertoireLine(pub String);

impl Validate for RepertoireLine {
    fn validate(value: Value) -> Result<Self, Refusal> {
        let line: String = decode(value, plain)?;
        if !repetition::valid_line(&line) {
            return Err("A repertoire line must be its UCI moves.".into());
        }
        Ok(RepertoireLine(line))
    }
}

/// A repertoire's missed positions to put back (Undo): how often each was missed.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(transparent)]
pub struct MissCounts(pub Keyed<f64>);

impl Validate for MissCounts {
    fn validate(value: Value) -> Result<Self, Refusal> {
        ensure(is_object(&value), None, "", || "an object".into())?;
        const COUNT: &str = "a miss count must be a positive number";
        let counts: Keyed<f64> = decode(value, |_| Some(COUNT))?;
        for (_, count) in counts.iter() {
            ensure(
                count.is_finite() && *count > 0.0,
                Some(COUNT),
                "",
                String::new,
            )?;
        }
        Ok(MissCounts(counts))
    }
}

/// A view preference set or forgotten: one this release names, with a value of its type or null.
impl Validate for crate::types::ViewPreference {
    fn validate(value: Value) -> Result<Self, Refusal> {
        // Read by serde_json itself, where a null value is the preference forgotten.
        let named = value
            .get("key")
            .and_then(Value::as_str)
            .is_some_and(|key| crate::types::VIEW_PREFERENCE_KEYS.contains(&key));
        ensure(
            named,
            Some("Invalid view preference name."),
            "",
            String::new,
        )?;
        crate::types::ViewPreference::deserialize(value).map_err(|error| format!("value: {error}"))
    }
}

/* ── Study commands ── */

fn study_name(name: &str, path: &str) -> Result<(), Refusal> {
    max_chars(name, 200, None, path)
}

/// A local study or chapter id: 1 to 80 characters.
fn local_id(id: &str, path: &str) -> Result<(), Refusal> {
    min_chars(id, 1, None, path)?;
    max_chars(id, 80, None, path)
}

fn study_pgn(pgn: &str, path: &str) -> Result<(), Refusal> {
    max_chars(pgn, MAX_DOCUMENT, None, path)
}

/// A study's or a chapter's name to give: 1 to 120 characters, trimmed, as a chapter keeps it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default, schemars::JsonSchema)]
#[serde(transparent)]
pub struct StudyName(pub String);

impl Validate for StudyName {
    fn validate(value: Value) -> Result<Self, Refusal> {
        let text: String = decode(value, plain)?;
        let text = js::trim(&text);
        min_chars(text, 1, None, "")?;
        max_chars(text, 120, None, "")?;
        Ok(StudyName(text.to_owned()))
    }
}

/// A study chapter's PGN, as large as a chapter may be (`MAX_DOCUMENT`): what a save is based
/// on. It was a game's `PgnText`, capped at 500,000 characters, so every save of a larger chapter
/// was refused, and the editor tried it again for ever.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default, schemars::JsonSchema)]
#[serde(transparent)]
pub struct ChapterPgn(pub String);

impl Validate for ChapterPgn {
    fn validate(value: Value) -> Result<Self, Refusal> {
        // A game's PGN checks but its size: some text, not all blank.
        let text: String = decode(value, plain)?;
        min_chars(&text, 1, None, "")?;
        study_pgn(&text, "")?;
        ensure(!text.trim().is_empty(), None, "", || "some text".into())?;
        Ok(ChapterPgn(text))
    }
}

fn study_account(account: &str) -> Result<(), Refusal> {
    max_chars(account, 40, None, "account")
}

fn study_lichess_id(id: &str, path: &str) -> Result<(), Refusal> {
    matches(id, patterns::lichess_id, None, path, "a Lichess id")
}

/// 1 to `MAX_CHAPTERS` chapters, each with a name and a PGN.
fn chapters(list: &[ChapterInput]) -> Result<(), Refusal> {
    for chapter in list {
        study_name(&chapter.name, "chapters.name")?;
        study_pgn(&chapter.pgn, "chapters.pgn")?;
    }
    ensure(!list.is_empty(), None, "chapters", || {
        "at least 1 item".into()
    })?;
    max_items(list, MAX_CHAPTERS, None, "chapters")
}

/// The commands whose answers the recorded suites hold, by their `op`: an unknown one lists
/// these (the commands added since are told apart before them).
#[derive(Deserialize, Clone, Copy, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", expecting = "a study command")]
enum StudyOp {
    Save,
    SaveChapters,
    AddChapter,
    RenameChapter,
    DuplicateChapter,
    RemoveChapter,
    MarkCloud,
    Offline,
    Remove,
    Restore,
    Rename,
    Duplicate,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", expecting = "an object")]
struct SentSave {
    name: String,
    pgn: String,
    id: Option<String>,
    chapter_id: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(expecting = "an object")]
struct SentSaveChapters {
    name: String,
    chapters: Vec<ChapterInput>,
    id: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(expecting = "an object")]
struct SentNamed {
    id: String,
    name: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", expecting = "an object")]
struct SentRenameChapter {
    id: String,
    chapter_id: String,
    name: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", expecting = "an object")]
struct SentChapter {
    id: String,
    chapter_id: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(expecting = "an object")]
struct SentRestoreChapter {
    id: String,
    chapter: StudyChapter,
    index: u32,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", expecting = "an object")]
struct SentMoveChapter {
    id: String,
    chapter_id: String,
    index: u32,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", expecting = "an object")]
struct SentMarkCloud {
    id: String,
    account: String,
    remote_id: String,
    baseline: String,
    #[serde(default)]
    chapters: Vec<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(expecting = "an object")]
struct SentOffline {
    account: String,
    remote: RemoteStudy,
    chapters: Vec<ChapterInput>,
    #[serde(default)]
    modified: Option<f64>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(expecting = "an object")]
struct SentStudy {
    id: String,
}

/// Undo's restore of a removed chapter, at the index it had.
fn restore_chapter(value: Value) -> Result<StudyCommand, Refusal> {
    let sent: SentRestoreChapter = decode(value, plain)?;
    local_id(&sent.id, "id")?;
    local_id(&sent.chapter.id, "chapter.id")?;
    study_name(&sent.chapter.name, "chapter.name")?;
    study_pgn(&sent.chapter.pgn, "chapter.pgn")?;
    Ok(StudyCommand::RestoreChapter {
        id: sent.id,
        chapter: sent.chapter,
        index: sent.index,
    })
}

/// Moving a chapter to another index of its study.
fn move_chapter(value: Value) -> Result<StudyCommand, Refusal> {
    let sent: SentMoveChapter = decode(value, plain)?;
    local_id(&sent.id, "id")?;
    local_id(&sent.chapter_id, "chapterId")?;
    Ok(StudyCommand::MoveChapter {
        id: sent.id,
        chapter_id: sent.chapter_id,
        index: sent.index,
    })
}

/// Marking a study a copy of a Lichess study, as downloaded (`baseline`).
fn mark_cloud(value: Value) -> Result<StudyCommand, Refusal> {
    let sent: SentMarkCloud = decode(value, plain)?;
    local_id(&sent.id, "id")?;
    study_account(&sent.account)?;
    study_lichess_id(&sent.remote_id, "remoteId")?;
    study_pgn(&sent.baseline, "baseline")?;
    max_items(&sent.chapters, MAX_CHAPTERS, None, "chapters")?;
    for chapter in &sent.chapters {
        local_id(chapter, "chapters")?;
    }
    Ok(StudyCommand::MarkCloud {
        id: sent.id,
        account: sent.account,
        remote_id: sent.remote_id,
        baseline: sent.baseline,
        chapters: sent.chapters,
    })
}

/// Keeping a Lichess study as a local one.
fn offline(value: Value) -> Result<StudyCommand, Refusal> {
    let sent: SentOffline = decode(value, plain)?;
    study_account(&sent.account)?;
    study_lichess_id(&sent.remote.id, "remote.id")?;
    study_name(&sent.remote.name, "remote.name")?;
    chapters(&sent.chapters)?;
    if sent
        .modified
        .is_some_and(|at| !(at.is_finite() && at >= 0.))
    {
        return Err("modified must be a time in milliseconds".into());
    }
    Ok(StudyCommand::Offline {
        account: sent.account,
        remote: sent.remote,
        chapters: sent.chapters,
        modified: sent.modified,
    })
}

/// One study command, chosen by its `op`, with the fields that command takes (others are
/// dropped). A study to restore is passed on as it is; the core checks it.
impl Validate for StudyCommand {
    fn validate(value: Value) -> Result<Self, Refusal> {
        if !is_object(&value) {
            let error = decode::<SentSave>(value, plain).err();
            return Err(error.unwrap_or_else(|| "invalid type, expected an object".into()));
        }
        // Commands newer than the recorded ones (Undo's restore, moving a chapter): told apart
        // before them, so their answers (an unknown command lists theirs) stay as recorded.
        match value.get("op").and_then(Value::as_str) {
            Some("restoreChapter") => return restore_chapter(value),
            Some("moveChapter") => return move_chapter(value),
            _ => {}
        }
        let op: StudyOp = decoder::decode_property(value.get("op").cloned())
            .map_err(|error| format!("op: {error}"))?;
        Ok(match op {
            StudyOp::Save => {
                let sent: SentSave = decode(value, plain)?;
                study_name(&sent.name, "name")?;
                study_pgn(&sent.pgn, "pgn")?;
                for id in sent.id.iter().chain(&sent.chapter_id) {
                    local_id(id, "id")?;
                }
                StudyCommand::Save {
                    name: sent.name,
                    pgn: sent.pgn,
                    id: sent.id,
                    chapter_id: sent.chapter_id,
                }
            }
            StudyOp::SaveChapters => {
                let sent: SentSaveChapters = decode(value, plain)?;
                study_name(&sent.name, "name")?;
                chapters(&sent.chapters)?;
                if let Some(id) = &sent.id {
                    local_id(id, "id")?;
                }
                StudyCommand::SaveChapters {
                    name: sent.name,
                    chapters: sent.chapters,
                    id: sent.id,
                }
            }
            StudyOp::AddChapter | StudyOp::Rename => {
                let sent: SentNamed = decode(value, plain)?;
                local_id(&sent.id, "id")?;
                study_name(&sent.name, "name")?;
                let SentNamed { id, name } = sent;
                match op {
                    StudyOp::AddChapter => StudyCommand::AddChapter { id, name },
                    _ => StudyCommand::Rename { id, name },
                }
            }
            StudyOp::RenameChapter => {
                let sent: SentRenameChapter = decode(value, plain)?;
                local_id(&sent.id, "id")?;
                local_id(&sent.chapter_id, "chapterId")?;
                study_name(&sent.name, "name")?;
                StudyCommand::RenameChapter {
                    id: sent.id,
                    chapter_id: sent.chapter_id,
                    name: sent.name,
                }
            }
            StudyOp::DuplicateChapter | StudyOp::RemoveChapter => {
                let sent: SentChapter = decode(value, plain)?;
                local_id(&sent.id, "id")?;
                local_id(&sent.chapter_id, "chapterId")?;
                let SentChapter { id, chapter_id } = sent;
                match op {
                    StudyOp::DuplicateChapter => StudyCommand::DuplicateChapter { id, chapter_id },
                    _ => StudyCommand::RemoveChapter { id, chapter_id },
                }
            }
            StudyOp::MarkCloud => mark_cloud(value)?,
            StudyOp::Offline => offline(value)?,
            StudyOp::Remove | StudyOp::Duplicate => {
                let SentStudy { id } = decode(value, plain)?;
                local_id(&id, "id")?;
                match op {
                    StudyOp::Remove => StudyCommand::Remove { id },
                    _ => StudyCommand::Duplicate { id },
                }
            }
            // Read as a stored study is: every chapter's PGN valid, a broken cloud link dropped.
            StudyOp::Restore => {
                let study = value.get("study").ok_or("missing field `study`")?;
                let study = kchess_domain::library::decode_study(study)
                    .ok_or("That study cannot be restored.")?;
                StudyCommand::Restore { study }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ViewPreference;
    use serde_json::json;

    fn obj(fields: Vec<(&str, Value)>) -> Value {
        Value::Object(fields.into_iter().map(|(k, v)| (k.into(), v)).collect())
    }

    fn sent(command: StudyCommand) -> serde_json::Value {
        serde_json::to_value(command).unwrap()
    }

    /// Undo's `restoreChapter` takes the chapter whole and its place (the core reads its PGN).
    #[test]
    fn a_chapter_to_restore_is_checked() {
        let chapter = obj(vec![
            ("id", Value::String("c1".into())),
            ("name", Value::String("Rook endings".into())),
            ("pgn", Value::String("1. e4 *".into())),
        ]);
        let restore = obj(vec![
            ("op", Value::String("restoreChapter".into())),
            ("id", Value::String("s1".into())),
            ("chapter", chapter),
            ("index", json!(1.0)),
            ("extra", Value::String("dropped".into())),
        ]);
        assert_eq!(
            sent(check::<StudyCommand>(restore).unwrap()),
            json!({
                "op": "restoreChapter",
                "id": "s1",
                "chapter": { "id": "c1", "name": "Rook endings", "pgn": "1. e4 *" },
                "index": 1,
            })
        );
        let without_chapter = obj(vec![
            ("op", Value::String("restoreChapter".into())),
            ("id", Value::String("s1".into())),
            ("index", json!(0.0)),
        ]);
        assert!(check::<StudyCommand>(without_chapter).is_err());
    }

    /// `moveChapter` takes a chapter and its new place.
    #[test]
    fn a_chapter_to_move_is_checked() {
        let moved = obj(vec![
            ("op", Value::String("moveChapter".into())),
            ("id", Value::String("s1".into())),
            ("chapterId", Value::String("c1".into())),
            ("index", json!(2.0)),
            ("extra", Value::String("dropped".into())),
        ]);
        assert_eq!(
            sent(check::<StudyCommand>(moved).unwrap()),
            json!({ "op": "moveChapter", "id": "s1", "chapterId": "c1", "index": 2 })
        );
        let without_place = obj(vec![
            ("op", Value::String("moveChapter".into())),
            ("id", Value::String("s1".into())),
            ("chapterId", Value::String("c1".into())),
        ]);
        assert!(check::<StudyCommand>(without_place).is_err());
    }

    /// Each command keeps its own `op`, and a study of chapters needs one.
    #[test]
    fn each_command_is_the_one_sent() {
        for command in [
            json!({ "op": "addChapter", "id": "s1", "name": "Endings" }),
            json!({ "op": "rename", "id": "s1", "name": "Endings" }),
            json!({ "op": "duplicateChapter", "id": "s1", "chapterId": "c1" }),
            json!({ "op": "removeChapter", "id": "s1", "chapterId": "c1" }),
            json!({ "op": "remove", "id": "s1" }),
            json!({ "op": "duplicate", "id": "s1" }),
            json!({ "op": "saveChapters", "name": "S", "chapters": [{ "name": "c", "pgn": "*" }] }),
        ] {
            assert_eq!(checked::<StudyCommand>(command.clone()), Ok(command));
        }
        assert_eq!(
            checked::<StudyCommand>(json!({ "op": "saveChapters", "name": "S", "chapters": [] })),
            Err("chapters: invalid value, expected at least 1 item".into())
        );
    }

    #[test]
    fn keys_and_counts_are_kept_as_sent() {
        assert_eq!(
            checked::<RepertoireKey>(json!("abcd1234:white")),
            Ok(json!("abcd1234:white"))
        );
        assert!(checked::<RepertoireKey>(json!("")).is_err());
        assert_eq!(
            checked::<MissCounts>(json!({ "a": 2, "b": 0.5 })),
            Ok(json!({ "a": 2.0, "b": 0.5 }))
        );
        assert!(checked::<MissCounts>(json!({ "a": 0 })).is_err());
        assert_eq!(
            checked::<ViewPreference>(json!({ "key": "kchess:watch-tab", "value": "tv" })),
            Ok(json!({ "key": "kchess:watch-tab", "value": "tv" }))
        );
        assert_eq!(
            checked::<ViewPreference>(json!({ "key": "kchess:watch-tab", "value": null })),
            Ok(json!({ "key": "kchess:watch-tab", "value": null }))
        );
        for refused in [
            json!({ "key": "kchess:no-such-preference", "value": 1 }),
            json!({ "value": 1 }),
            json!("kchess:watch-tab"),
        ] {
            assert_eq!(
                checked::<ViewPreference>(refused.clone()),
                Err("Invalid view preference name.".into()),
                "{refused}"
            );
        }
        assert!(
            checked::<ViewPreference>(json!({ "key": "kchess:watch-tab", "value": 7 }))
                .is_err_and(|refusal| refusal.contains("expected a string")),
        );
    }

    #[test]
    fn single_values_keep_their_messages() {
        assert_eq!(
            check::<RepertoireLine>(Value::String("e4".into())),
            Err("A repertoire line must be its UCI moves.".into())
        );
        assert_eq!(
            check::<SessionObject>(Value::String("x".into())),
            Err("invalid value, expected an object".into())
        );
        let misses = obj(vec![("fen", json!(-1.0))]);
        assert_eq!(
            check::<MissCounts>(misses),
            Err("a miss count must be a positive number".into())
        );
        assert_eq!(
            check::<PgnText>(Value::String("  ".into())),
            Err("invalid value, expected some text".into())
        );
    }

    /// A list is an object, as JavaScript's `typeof` has it: a session or a played game sent as
    /// one is kept as sent; text, a number or `null` is refused.
    #[test]
    fn a_list_is_an_object_and_text_is_not() {
        assert_eq!(
            check::<SessionObject>(json!([1])),
            Ok(SessionObject(json!([1])))
        );
        assert_eq!(
            check::<ArchivedGame>(json!([])),
            Ok(ArchivedGame(json!([])))
        );
        for refused in [json!("x"), json!(0), Value::Null] {
            assert_eq!(
                check::<ArchivedGame>(refused.clone()),
                Err("This game cannot be saved.".into()),
                "{refused}"
            );
        }
        let base = check::<SessionBase>(json!({ "session": null })).unwrap();
        assert_eq!(base.session, None);
        assert_eq!(
            check::<SessionBase>(json!({ "session": "x" })),
            Err("session must be an object or null".into())
        );
    }

    /// A command's `op` given as `null` is refused as `null`, one left out as not given.
    #[test]
    fn a_null_op_is_null_and_a_missing_one_is_not_given() {
        let null = check::<StudyCommand>(json!({ "op": null })).unwrap_err();
        assert!(
            null.starts_with("op: invalid type: null, expected"),
            "{null}"
        );
        let missing = check::<StudyCommand>(json!({})).unwrap_err();
        assert!(
            missing.starts_with("op: invalid type: undefined, expected"),
            "{missing}"
        );
    }
}
