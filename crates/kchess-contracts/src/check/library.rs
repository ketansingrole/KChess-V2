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
    ChapterInput, Keyed, RemoteStudy, StudyChapter, StudyCommand, StudyCommandFields,
};

/* ── Single values ── */

/// A side of the board, as `"white"` or `"black"`.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct Side(
    #[serde(with = "kchess_domain::color::by_name")]
    #[schemars(with = "kchess_domain::color::ColorName")]
    pub Color,
);

impl TryFrom<Value> for Side {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let name: String = picked(value, &["white", "black"], None)?;
        color::from_name(&name)
            .map(Side)
            .ok_or_else(|| crate::said::check_invalid_value("one of white, black"))
    }
}

/// The session a save replaces, as the frontend last read or saved it (`session`, null when the
/// profile had none): the core refuses a save over a session changed elsewhere since.
#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
pub struct SessionBase {
    pub session: Option<crate::types::SessionDocument>,
}

impl SessionBase {
    /// The session last read or saved, to send.
    pub fn of(session: Option<&crate::types::SessionDocument>) -> SessionBase {
        SessionBase {
            session: session.cloned(),
        }
    }
}

impl TryFrom<Value> for SessionBase {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        ensure(is_object(&value), None, "", || "an object".into())?;
        let session = match value.get("session") {
            None | Some(Value::Null) => None,
            Some(session) => Some(check(session.clone())?),
        };
        Ok(SessionBase { session })
    }
}

/// A played game to save: an object, whose fields the core checks.
#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct ArchivedGame(Value);

impl ArchivedGame {
    /// A played game, to send.
    pub fn of(game: &kchess_domain::library::PlayedGame) -> ArchivedGame {
        ArchivedGame(serde_json::to_value(game).unwrap_or(Value::Null))
    }
}

impl TryFrom<Value> for ArchivedGame {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        if !is_object(&value) {
            return Err(crate::said::CHECK_THIS_GAME_CANNOT_BE_SAVED);
        }
        Ok(ArchivedGame(value))
    }
}

/// A repertoire's key (`studyId:color`): 1 to 200 characters.
#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct RepertoireKey(String);

impl TryFrom<Value> for RepertoireKey {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let key: String = decode(value, plain)?;
        min_chars(&key, 1, None, "")?;
        max_chars(&key, 200, None, "")?;
        Ok(RepertoireKey(key))
    }
}

/// A repertoire line: its UCI moves, as the spaced-repetition schedule names lines.
#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct RepertoireLine(String);

impl TryFrom<Value> for RepertoireLine {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let line: String = decode(value, plain)?;
        if !repetition::valid_line(&line) {
            return Err(crate::said::CHECK_A_REPERTOIRE_LINE_MUST_BE_ITS_UCI_MOVES);
        }
        Ok(RepertoireLine(line))
    }
}

/// A repertoire's missed positions to put back (Undo): how often each was missed.
#[derive(Serialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(transparent)]
pub struct MissCounts(Keyed<f64>);

impl TryFrom<Value> for MissCounts {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        ensure(is_object(&value), None, "", || "an object".into())?;
        const COUNT: crate::said::Said = crate::said::CHECK_A_MISS_COUNT_MUST_BE_A_POSITIVE_NUMBER;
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
impl TryFrom<Value> for crate::types::ViewPreference {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        // Read by serde_json itself, where a null value is the preference forgotten.
        let named = value
            .get("key")
            .and_then(Value::as_str)
            .is_some_and(|key| crate::types::VIEW_PREFERENCE_KEYS.contains(&key));
        ensure(
            named,
            Some(crate::said::CHECK_INVALID_VIEW_PREFERENCE_NAME),
            "",
            String::new,
        )?;
        crate::types::ViewPreference::deserialize(value)
            .map_err(|error| crate::check::serde_refusal("value", error))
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
#[derive(Serialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct StudyName(String);

impl TryFrom<Value> for StudyName {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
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
#[derive(Serialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct ChapterPgn(String);

impl TryFrom<Value> for ChapterPgn {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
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
fn restore_chapter(value: Value) -> Result<StudyCommandFields, Refusal> {
    let sent: SentRestoreChapter = decode(value, plain)?;
    local_id(&sent.id, "id")?;
    local_id(&sent.chapter.id, "chapter.id")?;
    study_name(&sent.chapter.name, "chapter.name")?;
    study_pgn(&sent.chapter.pgn, "chapter.pgn")?;
    Ok(StudyCommandFields::RestoreChapter {
        id: sent.id,
        chapter: sent.chapter,
        index: sent.index,
    })
}

/// Moving a chapter to another index of its study.
fn move_chapter(value: Value) -> Result<StudyCommandFields, Refusal> {
    let sent: SentMoveChapter = decode(value, plain)?;
    local_id(&sent.id, "id")?;
    local_id(&sent.chapter_id, "chapterId")?;
    Ok(StudyCommandFields::MoveChapter {
        id: sent.id,
        chapter_id: sent.chapter_id,
        index: sent.index,
    })
}

/// Marking a study a copy of a Lichess study, as downloaded (`baseline`).
fn mark_cloud(value: Value) -> Result<StudyCommandFields, Refusal> {
    let sent: SentMarkCloud = decode(value, plain)?;
    local_id(&sent.id, "id")?;
    study_account(&sent.account)?;
    study_lichess_id(&sent.remote_id, "remoteId")?;
    study_pgn(&sent.baseline, "baseline")?;
    max_items(&sent.chapters, MAX_CHAPTERS, None, "chapters")?;
    for chapter in &sent.chapters {
        local_id(chapter, "chapters")?;
    }
    Ok(StudyCommandFields::MarkCloud {
        id: sent.id,
        account: sent.account,
        remote_id: sent.remote_id,
        baseline: sent.baseline,
        chapters: sent.chapters,
    })
}

/// Keeping a Lichess study as a local one.
fn offline(value: Value) -> Result<StudyCommandFields, Refusal> {
    let sent: SentOffline = decode(value, plain)?;
    study_account(&sent.account)?;
    study_lichess_id(&sent.remote.id, "remote.id")?;
    study_name(&sent.remote.name, "remote.name")?;
    chapters(&sent.chapters)?;
    if sent
        .modified
        .is_some_and(|at| !(at.is_finite() && at >= 0.))
    {
        return Err(crate::said::CHECK_MODIFIED_MUST_BE_A_TIME_IN_MILLISECONDS);
    }
    Ok(StudyCommandFields::Offline {
        account: sent.account,
        remote: sent.remote,
        chapters: sent.chapters,
        modified: sent.modified,
    })
}

/// One study command, chosen by its `op`, with the fields that command takes (others are
/// dropped). A study to restore is passed on as it is; the core checks it.
impl TryFrom<Value> for StudyCommand {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        if !is_object(&value) {
            let error = decode::<SentSave>(value, plain).err();
            return Err(error.unwrap_or(crate::said::CHECK_INVALID_TYPE_EXPECTED_AN_OBJECT));
        }
        // Commands newer than the recorded ones (Undo's restore, moving a chapter): told apart
        // before them, so their answers (an unknown command lists theirs) stay as recorded.
        match value.get("op").and_then(Value::as_str) {
            Some("restoreChapter") => return restore_chapter(value).map(StudyCommand),
            Some("moveChapter") => return move_chapter(value).map(StudyCommand),
            _ => {}
        }
        let op: StudyOp = decoder::decode_property(value.get("op").cloned())
            .map_err(|error| crate::check::serde_refusal("op", error))?;
        Ok(StudyCommand(match op {
            StudyOp::Save => {
                let sent: SentSave = decode(value, plain)?;
                study_name(&sent.name, "name")?;
                study_pgn(&sent.pgn, "pgn")?;
                for id in sent.id.iter().chain(&sent.chapter_id) {
                    local_id(id, "id")?;
                }
                StudyCommandFields::Save {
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
                StudyCommandFields::SaveChapters {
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
                    StudyOp::AddChapter => StudyCommandFields::AddChapter { id, name },
                    _ => StudyCommandFields::Rename { id, name },
                }
            }
            StudyOp::RenameChapter => {
                let sent: SentRenameChapter = decode(value, plain)?;
                local_id(&sent.id, "id")?;
                local_id(&sent.chapter_id, "chapterId")?;
                study_name(&sent.name, "name")?;
                StudyCommandFields::RenameChapter {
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
                    StudyOp::DuplicateChapter => {
                        StudyCommandFields::DuplicateChapter { id, chapter_id }
                    }
                    _ => StudyCommandFields::RemoveChapter { id, chapter_id },
                }
            }
            StudyOp::MarkCloud => mark_cloud(value)?,
            StudyOp::Offline => offline(value)?,
            StudyOp::Remove | StudyOp::Duplicate => {
                let SentStudy { id } = decode(value, plain)?;
                local_id(&id, "id")?;
                match op {
                    StudyOp::Remove => StudyCommandFields::Remove { id },
                    _ => StudyCommandFields::Duplicate { id },
                }
            }
            // Read as a stored study is: every chapter's PGN valid, a broken cloud link dropped.
            StudyOp::Restore => {
                let study = value
                    .get("study")
                    .ok_or(crate::said::CHECK_MISSING_FIELD_STUDY)?;
                let study = kchess_domain::library::decode_study(study)
                    .ok_or(crate::said::CHECK_THAT_STUDY_CANNOT_BE_RESTORED)?;
                StudyCommandFields::Restore { study }
            }
        }))
    }
}

parsed!(
    Side,
    SessionBase,
    ArchivedGame,
    RepertoireKey,
    RepertoireLine,
    MissCounts,
    StudyName,
    ChapterPgn,
    StudyCommand
);
shaped!(crate::types::ViewPreference);

text!(RepertoireKey, RepertoireLine, StudyName, ChapterPgn);

value!(
    ArchivedGame: Value,
    MissCounts: Keyed<f64>,
    StudyCommand: StudyCommandFields
);
