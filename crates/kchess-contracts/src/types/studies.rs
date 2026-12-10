//! Studies: Lichess's, a linked study's sync and the edits a study takes.

use super::*;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LichessStudy {
    pub id: String,
    pub name: String,
    pub updated_at: i64,
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "StudySyncRequest")]
pub struct StudySyncRequestFields {
    pub account: String,
    pub study_id: String,
    pub baseline: String,
    pub pgn: String,
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct StudySyncRequest(pub(crate) StudySyncRequestFields);

/// Where `exportToLichessStudy` added the game: the study's id.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
pub struct StudyExport {
    pub id: String,
}

/// A study chapter, as Lichess sends it or to save: its name and PGN.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(expecting = "an object")]
pub struct ChapterInput {
    pub name: String,
    pub pgn: String,
}

/// A Lichess study's chapters as downloaded, and when Lichess said the study last changed (the
/// download's `Last-Modified`, in milliseconds): what a later check of the study compares with.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LichessStudyDownload {
    pub chapters: Vec<ChapterInput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<f64>,
}

/// A Lichess study with its chapters, as an export of every study of an account has it, and the
/// export's `Last-Modified` in milliseconds, when Lichess sent one.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LichessStudyCopy {
    pub id: String,
    pub name: String,
    pub chapters: Vec<ChapterInput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<f64>,
}

/// A Lichess study a local one is a copy of.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(expecting = "an object")]
pub struct RemoteStudy {
    pub id: String,
    pub name: String,
}

/// One change to the local study library, by its `op`.
#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
#[schemars(rename = "StudyCommand")]
pub enum StudyCommandFields {
    /// A study of one chapter, or (with `id`) one chapter's moves of a stored study.
    Save {
        name: String,
        pgn: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chapter_id: Option<String>,
    },
    /// A study of these chapters, new or (with `id`) replacing a stored one.
    SaveChapters {
        name: String,
        chapters: Vec<ChapterInput>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
    },
    AddChapter {
        id: String,
        name: String,
    },
    RenameChapter {
        id: String,
        chapter_id: String,
        name: String,
    },
    DuplicateChapter {
        id: String,
        chapter_id: String,
    },
    RemoveChapter {
        id: String,
        chapter_id: String,
    },
    /// A chapter to its new place.
    MoveChapter {
        id: String,
        chapter_id: String,
        index: u32,
    },
    /// Undo of a removed chapter: it goes back at its place.
    RestoreChapter {
        id: String,
        chapter: StudyChapter,
        index: u32,
    },
    /// The study is a copy of a Lichess study, as downloaded (`baseline`). `chapters` are the
    /// ids of the chapters uploaded, in order: a study moved, added to or cut since then keeps its
    /// structure marked changed.
    MarkCloud {
        id: String,
        account: String,
        remote_id: String,
        baseline: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        chapters: Vec<String>,
    },
    /// A Lichess study kept as a local one; `modified` is when Lichess said it last changed, as
    /// the download that brought `chapters` said (`LichessStudyDownload`).
    Offline {
        account: String,
        remote: RemoteStudy,
        chapters: Vec<ChapterInput>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        modified: Option<f64>,
    },
    Remove {
        id: String,
    },
    /// Undo of a removed study: the study as `remove` answered it.
    Restore {
        study: Study,
    },
    Rename {
        id: String,
        name: String,
    },
    Duplicate {
        id: String,
    },
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct StudyCommand(pub(crate) StudyCommandFields);

impl StudyCommandFields {
    /// Its `op`, as it is sent.
    pub fn op(&self) -> &'static str {
        match self {
            StudyCommandFields::Save { .. } => "save",
            StudyCommandFields::SaveChapters { .. } => "saveChapters",
            StudyCommandFields::AddChapter { .. } => "addChapter",
            StudyCommandFields::RenameChapter { .. } => "renameChapter",
            StudyCommandFields::DuplicateChapter { .. } => "duplicateChapter",
            StudyCommandFields::RemoveChapter { .. } => "removeChapter",
            StudyCommandFields::MoveChapter { .. } => "moveChapter",
            StudyCommandFields::RestoreChapter { .. } => "restoreChapter",
            StudyCommandFields::MarkCloud { .. } => "markCloud",
            StudyCommandFields::Offline { .. } => "offline",
            StudyCommandFields::Remove { .. } => "remove",
            StudyCommandFields::Restore { .. } => "restore",
            StudyCommandFields::Rename { .. } => "rename",
            StudyCommandFields::Duplicate { .. } => "duplicate",
        }
    }

    /// The stored study the command changes, when it names one.
    pub fn study_id(&self) -> Option<&str> {
        match self {
            StudyCommandFields::Save { id, .. } | StudyCommandFields::SaveChapters { id, .. } => {
                id.as_deref()
            }
            StudyCommandFields::AddChapter { id, .. }
            | StudyCommandFields::RenameChapter { id, .. }
            | StudyCommandFields::DuplicateChapter { id, .. }
            | StudyCommandFields::RemoveChapter { id, .. }
            | StudyCommandFields::MoveChapter { id, .. }
            | StudyCommandFields::RestoreChapter { id, .. }
            | StudyCommandFields::MarkCloud { id, .. }
            | StudyCommandFields::Remove { id }
            | StudyCommandFields::Rename { id, .. }
            | StudyCommandFields::Duplicate { id } => Some(id),
            StudyCommandFields::Restore { study } => Some(&study.id),
            StudyCommandFields::Offline { .. } => None,
        }
    }

    /// The chapter the command changes, when it names one.
    pub fn chapter_id(&self) -> Option<&str> {
        match self {
            StudyCommandFields::Save { chapter_id, .. } => chapter_id.as_deref(),
            StudyCommandFields::RenameChapter { chapter_id, .. }
            | StudyCommandFields::DuplicateChapter { chapter_id, .. }
            | StudyCommandFields::RemoveChapter { chapter_id, .. }
            | StudyCommandFields::MoveChapter { chapter_id, .. } => Some(chapter_id),
            StudyCommandFields::RestoreChapter { chapter, .. } => Some(&chapter.id),
            _ => None,
        }
    }
}

/// What a study command did: the study or chapter it made or kept (`id`), a cloud copy kept
/// apart (`conflict`), the study removed, and the studies it changed (all of them, unless the
/// command was incremental: then only the changed ones, with every study's id in `order`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StudyCommandResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflict: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed: Option<Study>,
    pub studies: Vec<Study>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<Vec<String>>,
}
