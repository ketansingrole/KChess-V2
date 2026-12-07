//! Studies: the `Studies` working set, `studyCommand` and its storage (`studies` table).

use std::collections::{HashMap, HashSet};

use kchess_contracts::types::{
    ChapterInput, RemoteStudy, Study, StudyChapter, StudyCloud, StudyCommand, StudyCommandResult,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::json;

use super::documents::{DAMAGED_STUDIES, read_document_text, write_document};
use super::json_codec::{clean_name, js_json};
use super::library::{STUDIES, STUDY_LIBRARY_MAX_TEXT};
use super::library_import::{StudyBodies, migrate_studies, read_studies, read_study_rows};
use super::sql::{Sql as _, transaction};
use crate::ids::random_uuid;
use kchess_contracts::error::{CoreError, ErrorKind, Result};
use kchess_domain::js;
use kchess_domain::js::utf16_len;
use kchess_domain::library::{MAX_CHAPTERS, MAX_STUDIES, decode_study};
use kchess_domain::misc::MAX_DOCUMENT;

/* ── Studies ── */

/// A stored study as one command reads it: whole, or only its id when an incremental command
/// leaves it unread (its persisted size stands for its text).
#[derive(Clone, Debug, PartialEq)]
pub enum Stored {
    Read(Study),
    Unread(String),
}

impl Stored {
    fn id(&self) -> &str {
        match self {
            Stored::Read(study) => &study.id,
            Stored::Unread(id) => id,
        }
    }

    fn study(&self) -> Option<&Study> {
        match self {
            Stored::Read(study) => Some(study),
            Stored::Unread(_) => None,
        }
    }

    pub fn into_study(self) -> Option<Study> {
        match self {
            Stored::Read(study) => Some(study),
            Stored::Unread(_) => None,
        }
    }
}

/// A study as its row stores it: compact, whole numbers without `.0`.
pub(crate) fn study_text(study: &Study) -> String {
    js_json(&serde_json::to_value(study).unwrap_or_default())
}

/// Stores `study` at `position` with its stored size `units`: its row without its chapters, which
/// are rows of their own (`study_chapters`), so no two of them share an id.
pub(crate) fn store_study(db: &Connection, study: &Study, position: i64, units: i64) -> Result<()> {
    let mut body = serde_json::to_value(study)
        .map_err(|cause| CoreError::caused_by("Could not save the study.", cause))?;
    if let Some(fields) = body.as_object_mut() {
        fields.remove("chapters");
    }
    db.execute(
        "INSERT INTO studies (id, body, position, textUnits) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(id) DO UPDATE SET body = excluded.body, position = excluded.position,
         textUnits = excluded.textUnits",
        params![study.id, js_json(&body), position, units],
    )
    .sql()?;
    db.execute(
        "DELETE FROM study_chapters WHERE study = ?1",
        params![study.id],
    )
    .sql()?;
    for (place, chapter) in study.chapters.iter().enumerate() {
        let chapter = serde_json::to_value(chapter)
            .map_err(|cause| CoreError::caused_by("Could not save the chapter.", cause))?;
        db.execute(
            "INSERT INTO study_chapters (study, id, position, body) VALUES (?1, ?2, ?3, ?4)",
            params![
                study.id,
                chapter["id"].as_str(),
                place as i64,
                js_json(&chapter)
            ],
        )
        .sql()?;
    }
    Ok(())
}

/// The time a command stamps on a study: a whole number of milliseconds without a fraction.
fn stamp(now: f64) -> serde_json::Number {
    match js::number_to_json(now) {
        serde_json::Value::Number(n) => n,
        _ => 0.into(),
    }
}

/// The chapters as they are saved again: their names and PGNs.
fn inputs(chapters: &[StudyChapter]) -> Vec<ChapterInput> {
    chapters
        .iter()
        .map(|chapter| ChapterInput {
            name: chapter.name.clone(),
            pgn: chapter.pgn.clone(),
        })
        .collect()
}

/// The study list one command works on; `finish_studies` stores it.
struct Studies {
    items: Vec<Stored>,
    now: f64,
    sizes: HashMap<String, usize>,
}

impl Studies {
    fn text_size(&self, items: &[Stored]) -> usize {
        2 + items.len().saturating_sub(1)
            + items
                .iter()
                .map(|item| match item {
                    Stored::Read(study) => utf16_len(&study_text(study)),
                    Stored::Unread(id) => self.sizes.get(id).copied().unwrap_or(0),
                })
                .sum::<usize>()
    }

    fn find(&self, id: &str) -> Option<&Study> {
        self.items
            .iter()
            .filter_map(Stored::study)
            .find(|study| study.id == id)
    }

    /// Put `candidate` first, replacing any study with its id; the list is unchanged on failure.
    fn commit(&mut self, candidate: Study) -> Result<String> {
        let id = candidate.id.clone();
        let mut next = vec![Stored::Read(candidate)];
        next.extend(self.items.iter().filter(|item| item.id() != id).cloned());
        if next.len() > MAX_STUDIES || self.text_size(&next) > STUDY_LIBRARY_MAX_TEXT {
            return Err(CoreError::new(
                "The study library is full. Export and remove a study before saving another.",
            ));
        }
        self.items = next;
        Ok(id)
    }

    /// A study from named PGN chapters; a stored study's chapters keep their ids by place.
    fn save_chapters(
        &mut self,
        raw_name: &str,
        chapters: &[ChapterInput],
        id: Option<&str>,
    ) -> Result<String> {
        let name = clean_name(raw_name);
        let valid = !chapters.is_empty()
            && chapters.len() <= MAX_CHAPTERS
            && chapters
                .iter()
                .all(|c| kchess_domain::tree::valid_pgn(&c.pgn));
        if name.is_empty() || !valid {
            return Err(CoreError::new(
                "Name the study and use up to 64 valid chapters.",
            ));
        }
        let old = id
            .filter(|id| !id.is_empty())
            .and_then(|id| self.find(id).cloned());
        let mut saved = Vec::with_capacity(chapters.len());
        for (index, chapter) in chapters.iter().enumerate() {
            let reused = old
                .as_ref()
                .and_then(|study| study.chapters.get(index))
                .map(|c| c.id.clone());
            saved.push(StudyChapter {
                id: match reused {
                    Some(id) => id,
                    None => random_uuid()?,
                },
                name: js::slice_utf16(&chapter.name, 120).to_string(),
                pgn: chapter.pgn.clone(),
            });
        }
        let study_id = match id {
            Some(id) => id.to_string(),
            None => random_uuid()?,
        };
        self.commit(Study {
            id: study_id,
            name,
            pgn: saved[0].pgn.clone(),
            chapters: saved,
            updated_at: stamp(self.now),
            cloud: old.and_then(|study| study.cloud),
        })
    }
}

/// A non-empty string.
fn non_empty(value: Option<&str>) -> Option<&str> {
    value.filter(|s| !s.is_empty())
}

/// An incremental command loads only its target; other studies carry their order and size.
fn read_command_studies(db: &Connection, command: &StudyCommand) -> Result<Vec<Stored>> {
    let offline_id: Option<String> = match command {
        StudyCommand::Offline {
            account, remote, ..
        } => db
            .query_row("SELECT id FROM studies WHERE lower(json_extract(body, '$.cloud.account')) = lower(?1) AND json_extract(body, '$.cloud.id') = ?2 ORDER BY position LIMIT 1",
                params![account, remote.id], |row| row.get(0)).optional().sql()?,
        _ => None,
    };
    let target = offline_id.as_deref().or(command.study_id());
    read_study_rows(db, StudyBodies::Only(target))
}

/// Another window saved the study after this one read it (`docs/shared-core.md`).
pub(crate) const STALE_STUDY: &str =
    "This study was changed in another KChess window. Reload it to see the latest version.";

/// A chapter save based on the chapter as the window last read or wrote it (`based_on`, its PGN)
/// is refused once the chapter holds other moves, so two windows never overwrite each other's
/// work. Renames and other chapters do not conflict. A study or chapter removed since then is
/// refused the same way rather than created again: the window keeps its moves as a copy.
/// Answers the study's stored name, which a content save keeps (another window may have renamed
/// it); `None` for a command without a study id.
pub(crate) fn check_based_on(
    db: &Connection,
    command: &StudyCommand,
    based_on: &str,
) -> Result<Option<String>> {
    // A restored study and a restored chapter name theirs inside what they bring back.
    let (id, chapter_id) = match command {
        StudyCommand::Restore { .. } => (None, None),
        StudyCommand::RestoreChapter { id, .. } => (Some(id.as_str()), None),
        _ => (command.study_id(), command.chapter_id()),
    };
    let Some(id) = id.filter(|id| !id.is_empty()) else {
        return Ok(None);
    };
    migrate_studies(db)?;
    let study = read_command_studies(db, command)?
        .into_iter()
        .filter_map(Stored::into_study)
        .find(|study| study.id == id);
    let chapter = study
        .as_ref()
        .and_then(|study| match non_empty(chapter_id) {
            Some(chapter_id) => study.chapter(chapter_id),
            None => study.chapters.first(),
        });
    match (&study, chapter) {
        (Some(study), Some(chapter)) if chapter.pgn == based_on => Ok(Some(study.name.clone())),
        _ => Err(CoreError::new(STALE_STUDY).with_kind(ErrorKind::Conflict)),
    }
}

/// The study with its chapters changed in number or order: its PGN is its first chapter's, and
/// a cloud copy is marked as changed in structure.
fn restructured(study: Study, chapters: Vec<StudyChapter>, now: f64) -> Study {
    Study {
        pgn: chapters.first().map(|c| c.pgn.clone()).unwrap_or_default(),
        chapters,
        updated_at: stamp(now),
        cloud: study.cloud.map(|cloud| StudyCloud {
            structure_changed: true,
            ..cloud
        }),
        ..study
    }
}

/// One change to the study library, stored on success.
pub(crate) fn study_command(
    db: &Connection,
    command: &StudyCommand,
    now: f64,
    incremental: bool,
) -> Result<StudyCommandResult> {
    let restored = restored_study(command)?;
    migrate_studies(db)?;
    let sizes = stored_sizes(db)?;
    let original: Vec<Stored> = if incremental {
        read_command_studies(db, command)?
    } else {
        read_studies(db)?.into_iter().map(Stored::Read).collect()
    };
    let mut studies = Studies {
        items: original.clone(),
        now,
        sizes,
    };
    let result = apply(&mut studies, command, restored)?;
    finish_studies(db, studies, result, &original, incremental)
}

/// Applies one command to the studies read for it (`restored`: a study to restore, read as a
/// stored one is).
fn apply(
    studies: &mut Studies,
    command: &StudyCommand,
    restored: Option<Study>,
) -> Result<StudyCommandResult> {
    let now = studies.now;
    let mut result = StudyCommandResult::default();
    match command {
        StudyCommand::SaveChapters { name, chapters, id } => {
            result.id = Some(studies.save_chapters(name, chapters, id.as_deref())?);
        }
        StudyCommand::Save {
            name,
            pgn,
            id,
            chapter_id,
        } => {
            result.id = Some(studies.save(name, pgn, id.as_deref(), chapter_id.as_deref())?);
        }
        StudyCommand::AddChapter { id, name } => {
            result.id = studies.add_chapter(id, name)?;
        }
        StudyCommand::RenameChapter {
            id,
            chapter_id,
            name,
        } => studies.rename_chapter(id, chapter_id, name)?,
        StudyCommand::DuplicateChapter { id, chapter_id } => {
            result.id = Some(studies.duplicate_chapter(id, chapter_id)?);
        }
        StudyCommand::RemoveChapter { id, chapter_id } => {
            result.id = Some(studies.remove_chapter(id, chapter_id)?);
        }
        StudyCommand::MoveChapter {
            id,
            chapter_id,
            index,
        } => {
            studies.move_chapter(id, chapter_id, *index)?;
            result.id = Some(chapter_id.clone());
        }
        StudyCommand::RestoreChapter { id, chapter, index } => {
            studies.restore_chapter(id, chapter, *index)?;
            result.id = Some(chapter.id.clone());
        }
        StudyCommand::MarkCloud {
            id,
            account,
            remote_id,
            baseline,
            chapters,
        } => {
            let cloud = StudyCloud {
                account: account.clone(),
                id: remote_id.clone(),
                downloaded_pgn: baseline.clone(),
                structure_changed: studies.restructured_since(id, chapters),
                downloaded_at: Some(now),
                // The upload's own time on Lichess is not known: the next check downloads.
                lichess_modified: None,
            };
            mark_cloud(studies, id, cloud);
        }
        StudyCommand::Offline {
            account,
            remote,
            chapters,
            modified,
        } => offline(
            studies,
            now,
            account,
            remote,
            chapters,
            *modified,
            &mut result,
        )?,
        StudyCommand::Remove { id } => {
            result.removed = studies.find(id).cloned();
            studies.items.retain(|item| item.id() != id);
        }
        StudyCommand::Restore { .. } => {
            if let Some(study) = restored
                && !studies.items.iter().any(|item| item.id() == study.id)
            {
                studies.commit(study)?;
            }
        }
        StudyCommand::Rename { id, name } => studies.rename(id, name)?,
        StudyCommand::Duplicate { id } => {
            if let Some(study) = studies.find(id) {
                let name = format!("{} (copy)", js::slice_utf16(&study.name, 113));
                let chapters = inputs(&study.chapters);
                result.id = Some(studies.save_chapters(&name, &chapters, None)?);
            }
        }
    }
    Ok(result)
}

/// A study to restore read as a stored one is, or None for another command.
fn restored_study(command: &StudyCommand) -> Result<Option<Study>> {
    let StudyCommand::Restore { study } = command else {
        return Ok(None);
    };
    // Its chapters' ids must differ: a chapter is found, removed and opened by its id.
    serde_json::to_value(study)
        .ok()
        .and_then(|study| decode_study(&study))
        .filter(|study| {
            let mut ids = HashSet::new();
            study.chapters.iter().all(|chapter| ids.insert(&chapter.id))
        })
        .map(Some)
        .ok_or_else(|| CoreError::new("That study cannot be restored."))
}

/// Each stored study's size in UTF-16 units, by its id.
fn stored_sizes(db: &Connection) -> Result<HashMap<String, usize>> {
    let stored_sizes: Vec<(String, i64)> = db
        .prepare("SELECT id, textUnits FROM studies")
        .sql()?
        .query_map([], |row| Ok((row.get(0)?, row.get::<_, i64>(1)?)))
        .sql()?
        .collect::<std::result::Result<_, _>>()
        .sql()?;
    // A size no study can have (negative, or past one document) is damage: as `usize` it
    // overflowed the sums below, a panic with the database held.
    stored_sizes
        .into_iter()
        .map(|(id, units)| {
            usize::try_from(units)
                .ok()
                .filter(|units| *units <= MAX_DOCUMENT)
                .map(|units| (id, units))
                .ok_or_else(|| CoreError::new(DAMAGED_STUDIES))
        })
        .collect()
}

/// The commands that change a study's chapters.
impl Studies {
    /// A chapter's moves saved (`chapter_id`, or the first chapter), and the study renamed; a
    /// study not stored yet is made with that one chapter. Answers the study's id.
    fn save(
        &mut self,
        name: &str,
        pgn: &str,
        id: Option<&str>,
        chapter_id: Option<&str>,
    ) -> Result<String> {
        let name = clean_name(name);
        if name.is_empty() {
            return Err(CoreError::new("Name the study."));
        }
        let Some(old) = non_empty(id).and_then(|id| self.find(id).cloned()) else {
            let chapter = ChapterInput {
                name: name.clone(),
                pgn: pgn.to_string(),
            };
            return self.save_chapters(&name, &[chapter], id);
        };
        let index = match non_empty(chapter_id) {
            Some(chapter_id) => old.chapters.iter().position(|c| c.id == chapter_id),
            None => Some(0),
        };
        let Some(index) = index.filter(|_| kchess_domain::tree::valid_pgn(pgn)) else {
            return Err(CoreError::new("That chapter cannot be saved."));
        };
        let mut chapters = old.chapters.clone();
        chapters[index].pgn = pgn.to_string();
        let candidate = Study {
            name,
            pgn: chapters[0].pgn.clone(),
            chapters,
            updated_at: stamp(self.now),
            ..old
        };
        self.commit(candidate)
    }

    /// The study renamed, unless the name is blank.
    fn rename(&mut self, id: &str, name: &str) -> Result<()> {
        if let Some(study) = self.find(id).cloned()
            && !js::trim(name).is_empty()
        {
            self.commit(Study {
                name: clean_name(name),
                updated_at: stamp(self.now),
                ..study
            })?;
        }
        Ok(())
    }

    /// A chapter renamed, unless the name is blank.
    fn rename_chapter(&mut self, id: &str, chapter_id: &str, name: &str) -> Result<()> {
        if let Some(study) = self.find(id).cloned()
            && !js::trim(name).is_empty()
        {
            let new_name = clean_name(name);
            let mut chapters = study.chapters.clone();
            for chapter in chapters.iter_mut().filter(|c| c.id == *chapter_id) {
                chapter.name = new_name.clone();
            }
            self.commit(Study {
                chapters,
                updated_at: stamp(self.now),
                ..study
            })?;
        }
        Ok(())
    }

    /// Whether the study's chapters are no longer `uploaded` (their ids, in order): moved,
    /// added or removed while the upload was on its way, they are not on Lichess, so the next
    /// upload is a copy rather than writing them over these by index.
    fn restructured_since(&self, id: &str, uploaded: &[String]) -> bool {
        !uploaded.is_empty()
            && self.find(id).is_some_and(|study| {
                !study
                    .chapters
                    .iter()
                    .map(|chapter| &chapter.id)
                    .eq(uploaded.iter())
            })
    }

    /// An empty chapter added last. Answers its id.
    fn add_chapter(&mut self, id: &str, name: &str) -> Result<Option<String>> {
        let chapter_name = js::trim(name).to_string();
        let Some(study) = self.find(id).filter(|_| !chapter_name.is_empty()) else {
            return Err(CoreError::new("Name the new chapter."));
        };
        let (study_id, study_name) = (study.id.clone(), study.name.clone());
        let mut chapters = inputs(&study.chapters);
        chapters.push(ChapterInput {
            name: chapter_name,
            pgn: "*".into(),
        });
        self.save_chapters(&study_name, &chapters, Some(&study_id))?;
        Ok(self
            .find(&study_id)
            .and_then(|saved| saved.chapters.last())
            .map(|chapter| chapter.id.clone()))
    }

    /// A copy of a chapter added last. Answers its id.
    fn duplicate_chapter(&mut self, id: &str, chapter_id: &str) -> Result<String> {
        let Some((study, original)) = self
            .find(id)
            .and_then(|study| Some((study.clone(), study.chapter(chapter_id)?.clone())))
        else {
            return Err(CoreError::new("That chapter no longer exists."));
        };
        if study.chapters.len() >= MAX_CHAPTERS {
            return Err(CoreError::new("A study can contain up to 64 chapters."));
        }
        let copy_id = random_uuid()?;
        let mut chapters = study.chapters.clone();
        chapters.push(StudyChapter {
            id: copy_id.clone(),
            name: format!("{} (copy)", js::slice_utf16(&original.name, 113)),
            pgn: original.pgn,
        });
        self.commit(Study {
            chapters,
            updated_at: stamp(self.now),
            ..study
        })?;
        Ok(copy_id)
    }

    /// A chapter removed, unless it is the study's last. Answers the id of the chapter that
    /// takes its place.
    fn remove_chapter(&mut self, id: &str, chapter_id: &str) -> Result<String> {
        let Some((study, index)) = self.find(id).and_then(|study| {
            let index = study.chapters.iter().position(|c| c.id == *chapter_id)?;
            Some((study.clone(), index))
        }) else {
            return Err(CoreError::new("That chapter no longer exists."));
        };
        if study.chapters.len() == 1 {
            return Err(CoreError::new("A study must keep at least one chapter."));
        }
        let mut chapters = study.chapters.clone();
        // The chapter found alone: a stored study whose chapters share an id kept none.
        chapters.remove(index);
        let pick = index.min(chapters.len() - 1);
        let next = chapters[pick].id.clone();
        self.commit(restructured(study, chapters, self.now))?;
        Ok(next)
    }

    /// A chapter moved to `index`, or last when that is past the end.
    fn move_chapter(&mut self, id: &str, chapter_id: &str, index: u32) -> Result<()> {
        let Some(study) = self.find(id).cloned() else {
            return Err(CoreError::new("That study no longer exists."));
        };
        let mut chapters = study.chapters.clone();
        let Some(from) = chapters.iter().position(|c| c.id == *chapter_id) else {
            return Err(CoreError::new("That chapter no longer exists."));
        };
        let to = (index as usize).min(chapters.len() - 1);
        if from != to {
            let moved = chapters.remove(from);
            chapters.insert(to, moved);
            self.commit(restructured(study, chapters, self.now))?;
        }
        Ok(())
    }

    /// A removed chapter put back at `index`, unless the study has it again.
    fn restore_chapter(&mut self, id: &str, chapter: &StudyChapter, index: u32) -> Result<()> {
        let Some(study) = self.find(id).cloned() else {
            return Err(CoreError::new("That study no longer exists."));
        };
        if study.chapter(&chapter.id).is_none() {
            // The chapter comes back from the app: it must still read as a study's chapter.
            if study.chapters.len() >= MAX_CHAPTERS || !kchess_domain::tree::valid_pgn(&chapter.pgn)
            {
                return Err(CoreError::new("That chapter cannot be restored."));
            }
            let mut chapters = study.chapters.clone();
            chapters.insert((index as usize).min(chapters.len()), chapter.clone());
            self.commit(restructured(study, chapters, self.now))?;
        }
        Ok(())
    }
}

/// The stored study `id` linked to a Lichess study, in its place.
fn mark_cloud(studies: &mut Studies, id: &str, cloud: StudyCloud) {
    for item in studies.items.iter_mut() {
        if let Stored::Read(study) = item
            && study.id == id
        {
            study.cloud = Some(cloud.clone());
        }
    }
}

/// The name of a cloud study's copy kept beside a changed local one.
fn cloud_copy_name(name: &str) -> String {
    format!("{name} (cloud copy)")
}

/// A cloud copy of a study, kept beside a changed local one. `modified` is when Lichess said the
/// study as downloaded last changed.
fn offline(
    studies: &mut Studies,
    now: f64,
    account: &str,
    remote: &RemoteStudy,
    chapters: &[ChapterInput],
    modified: Option<f64>,
    result: &mut StudyCommandResult,
) -> Result<()> {
    let old = studies
        .items
        .iter()
        .filter_map(Stored::study)
        .find(|study| {
            study.cloud.as_ref().is_some_and(|cloud| {
                cloud.account.to_lowercase() == account.to_lowercase() && cloud.id == remote.id
            })
        })
        .cloned();
    let conflict = match &old {
        Some(study) => {
            let downloaded = study
                .cloud
                .as_ref()
                .map(|cloud| cloud.downloaded_pgn.as_str())
                .unwrap_or_default();
            !study_matches(study, downloaded)?
        }
        None => false,
    };
    let name = if conflict {
        cloud_copy_name(&remote.name)
    } else {
        remote.name.clone()
    };
    let old_id = old.filter(|_| !conflict).map(|study| study.id);
    let id = studies.save_chapters(&name, chapters, old_id.as_deref())?;
    let downloaded = chapters
        .iter()
        .map(|c| c.pgn.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");
    let cloud = StudyCloud {
        account: account.to_string(),
        id: remote.id.clone(),
        downloaded_pgn: downloaded,
        structure_changed: false,
        downloaded_at: Some(now),
        lichess_modified: modified,
    };
    mark_cloud(studies, &id, cloud);
    result.id = Some(id);
    result.conflict = Some(conflict);
    Ok(())
}

/// Whether a stored study's chapters match the downloaded PGN; a chapter that holds no game is an error.
fn study_matches(study: &Study, downloaded: &str) -> Result<bool> {
    // The moves' comparison leaves out the names Lichess writes into each chapter, so a chapter
    // renamed here matched and Download latest wrote the cloud's name over it. A download names
    // its chapters from their tags (`chapter_name`); without one tagged game a chapter, the
    // names were given apart from the moves and cannot be read back from them.
    let downloaded_chapters = split_pgn(downloaded);
    // The study renamed here likewise, when the download names it: by either name a download
    // gives it, the cloud's or its copy's (a copy read as renamed was copied again each time).
    let renamed = downloaded_chapters
        .first()
        .and_then(|first| study_name(first))
        .is_some_and(|name| {
            clean_name(&name) != study.name && clean_name(&cloud_copy_name(&name)) != study.name
        });
    if renamed {
        return Ok(false);
    }
    let names = downloaded_chapters
        .iter()
        .enumerate()
        .map(|(index, pgn)| chapter_name(pgn, index))
        .collect::<Vec<_>>();
    if names.len() == study.chapters.len()
        && !study.chapters.iter().map(|c| &c.name).eq(names.iter())
    {
        return Ok(false);
    }
    let pairs: Vec<(&str, &str)> = study
        .chapters
        .iter()
        .map(|c| (c.name.as_str(), c.pgn.as_str()))
        .collect();
    kchess_domain::pgn::study_matches(&pairs, downloaded)
        .ok_or_else(|| CoreError::new("A study chapter holds no game."))
}

/// A new chapter named `name` holding `pgn`: the last of the study `into`, or the only one of a
/// new study of that name. Answers what the command changed (incrementally), the study's id and
/// the chapter's.
pub fn save_chapter(
    db: &Connection,
    into: Option<&str>,
    name: &str,
    pgn: &str,
    now: f64,
) -> Result<(StudyCommandResult, String, String)> {
    let unsaved = || CoreError::new("The study could not be saved.");
    let Some(id) = non_empty(into) else {
        let command = StudyCommand::Save {
            name: name.to_string(),
            pgn: pgn.to_string(),
            id: None,
            chapter_id: None,
        };
        let result = study_command(db, &command, now, true)?;
        let id = result.id.clone().ok_or_else(unsaved)?;
        let chapter = result
            .studies
            .iter()
            .find(|study| study.id == id)
            .and_then(|study| study.chapters.first())
            .map(|chapter| chapter.id.clone())
            .ok_or_else(unsaved)?;
        return Ok((result, id, chapter));
    };
    migrate_studies(db)?;
    let study = read_study_rows(db, StudyBodies::Only(Some(id)))?
        .into_iter()
        .filter_map(Stored::into_study)
        .find(|study| study.id == id)
        .ok_or_else(|| CoreError::new("That study no longer exists."))?;
    if study.chapters.len() >= MAX_CHAPTERS {
        return Err(CoreError::new("A study can contain up to 64 chapters."));
    }
    // As `addChapter` adds one: the chapters before keep their ids by place.
    let mut chapters = inputs(&study.chapters);
    chapters.push(ChapterInput {
        name: name.to_string(),
        pgn: pgn.to_string(),
    });
    let command = StudyCommand::SaveChapters {
        name: study.name.clone(),
        chapters,
        id: Some(study.id.clone()),
    };
    let result = study_command(db, &command, now, true)?;
    let chapter = result
        .studies
        .iter()
        .find(|saved| saved.id == study.id)
        .and_then(|saved| saved.chapters.last())
        .map(|chapter| chapter.id.clone())
        .ok_or_else(unsaved)?;
    Ok((result, study.id, chapter))
}

/// Atomically update changed rows and ordering, then return a snapshot or an incremental response.
fn finish_studies(
    db: &Connection,
    studies: Studies,
    mut result: StudyCommandResult,
    original: &[Stored],
    incremental: bool,
) -> Result<StudyCommandResult> {
    // Serialize only changed studies; unrelated documents keep their bodies and row identities.
    let old: HashMap<&str, &Stored> = original.iter().map(|item| (item.id(), item)).collect();
    let changed: Vec<&Study> = studies
        .items
        .iter()
        .filter(|item| old.get(item.id()).copied() != Some(*item))
        .filter_map(Stored::study)
        .collect();
    let order: Vec<String> = studies
        .items
        .iter()
        .map(|item| item.id().to_string())
        .collect();
    let answer = |changed: Vec<&Study>, items: &[Stored]| -> Vec<Study> {
        if incremental {
            changed.into_iter().cloned().collect()
        } else {
            items.iter().filter_map(Stored::study).cloned().collect()
        }
    };
    // A command that changed nothing (empty rename, missing target) must not take the write
    // lock: skip sizing work and the transaction entirely. `migrate_studies` already ensured the
    // marker, so there is nothing to write.
    if studies.items.as_slice() == original {
        result.studies = answer(changed, &studies.items);
        result.order = incremental.then_some(order);
        return Ok(result);
    }
    // Size each full study once; unread ones reuse their persisted size. The map backs both the
    // size guard and the row writes below.
    let encoded: HashMap<&str, (&Study, i64)> = studies
        .items
        .iter()
        .filter_map(Stored::study)
        .map(|study| {
            let units = utf16_len(&study_text(study)) as i64;
            (study.id.as_str(), (study, units))
        })
        .collect();
    let mut text_units: usize = 2 + studies.items.len().saturating_sub(1);
    for item in studies.items.iter() {
        text_units += match item {
            Stored::Read(study) => encoded
                .get(study.id.as_str())
                .map_or(0, |(_, units)| *units as usize),
            Stored::Unread(id) => studies.sizes.get(id).copied().unwrap_or(0),
        };
    }
    let overhead = utf16_len("{\"version\":2,\"items\":}");
    if overhead + text_units > MAX_DOCUMENT {
        return Err(CoreError::new(
            "This study is too large to save automatically. Export a PGN copy.",
        ));
    }
    let changed_ids: HashSet<&str> = changed.iter().map(|study| study.id.as_str()).collect();
    transaction(db, || {
        if read_document_text(db, STUDIES)?.is_none() {
            write_document(db, STUDIES, &json!({ "version": 3 }), "")?;
        }
        for item in original {
            if !studies.items.iter().any(|next| next.id() == item.id()) {
                db.execute("DELETE FROM studies WHERE id = ?1", params![item.id()])
                    .sql()?;
            }
        }
        for (position, item) in studies.items.iter().enumerate() {
            match encoded.get(item.id()) {
                Some((study, units)) if changed_ids.contains(item.id()) => {
                    store_study(db, study, position as i64, *units)?;
                }
                _ => {
                    db.execute(
                        "UPDATE studies SET position = ?2 WHERE id = ?1 AND position != ?2",
                        params![item.id(), position as i64],
                    )
                    .sql()?;
                }
            }
        }
        Ok(())
    })?;
    result.studies = answer(changed, &studies.items);
    result.order = incremental.then_some(order);
    Ok(result)
}

/// A multi-game PGN split into games. Lichess separates games with blank lines
/// before a tag; each part is trimmed and kept only when it starts with a tag. A blank line
/// and a `[` inside a comment (`{…}`, `;…`) or a tag's string are the game's own text.
pub fn split_pgn(text: &str) -> Vec<String> {
    let text = text.replace("\r\n", "\n");
    let chars: Vec<char> = text.chars().collect();
    let count = chars.len();
    let mut pieces: Vec<String> = Vec::new();
    let mut start = 0;
    let mut indices = 0..count;
    // The closing character of the comment or string `index` is in.
    let mut inside: Option<char> = None;
    while let Some(index) = indices.next() {
        let at = chars[index];
        if let Some(close) = inside {
            if at == '\\' && close == '"' {
                // The escaped character is the string's own.
                indices.next();
                continue;
            }
            if at == close {
                inside = None;
            }
            // The newline ending a `;` comment may still start the blank line.
            if at != '\n' || inside.is_some() {
                continue;
            }
        }
        match at {
            '{' => inside = Some('}'),
            ';' => inside = Some('\n'),
            '"' => inside = Some('"'),
            _ => {}
        }
        if inside.is_some() {
            continue;
        }
        if at == '\n' {
            // `\n\s*\n(?=\[)`: the second newline is the last one before the tag.
            let mut end = index + 1;
            while end < count && js::is_space(chars[end]) {
                end += 1;
            }
            if end < count && chars[end] == '[' && end - 1 > index && chars[end - 1] == '\n' {
                pieces.push(chars[start..index].iter().collect());
                start = end;
                indices = end..count;
            }
        }
    }
    pieces.push(chars[start..].iter().collect());
    pieces
        .into_iter()
        .map(|piece| js::trim(&piece).to_string())
        .filter(|piece| piece.starts_with('['))
        .collect()
}

/// The study's name as a downloaded chapter names it, when it does (`StudyName`).
pub fn study_name(pgn: &str) -> Option<String> {
    tag_value(pgn, "StudyName")
}

/// The name a downloaded chapter, the `index`th of its study, is kept under.
pub fn chapter_name(pgn: &str, index: usize) -> String {
    let name = tag_value(pgn, "ChapterName")
        .or_else(|| tag_value(pgn, "Event"))
        .unwrap_or_else(|| format!("Chapter {}", index + 1));
    js::slice_utf16(&name, 120).to_string()
}

/// The value of the first tag line named `name` (`[NAME "value"]`). A quote or a backslash in
/// it comes escaped (`\"`, `\\`), as the PGN reader reads it: a reader that stopped at the
/// first quote found no title, so a study renamed here was taken for unchanged and its name
/// replaced.
pub fn tag_value(pgn: &str, name: &str) -> Option<String> {
    let prefix = format!("[{name} \"");
    pgn.lines().find_map(|line| {
        let mut chars = line.strip_prefix(&prefix)?.chars();
        let mut value = String::new();
        loop {
            match chars.next()? {
                '"' => return chars.as_str().starts_with(']').then_some(value),
                '\\' => match chars.next()? {
                    escaped @ ('"' | '\\') => value.push(escaped),
                    other => {
                        value.push('\\');
                        value.push(other);
                    }
                },
                other => value.push(other),
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn database() -> Connection {
        let db = Connection::open_in_memory().expect("database");
        super::super::migrations::migrate(&db).expect("migrate");
        db
    }

    /// A command as the window sends it, and the answer as the window reads it.
    fn run(db: &Connection, command: Value) -> Result<Value> {
        let command: StudyCommand = serde_json::from_value(command).expect("command");
        study_command(db, &command, 5.0, true).map(|answer| json!(answer))
    }

    /// Every stored study, read whole.
    fn all(db: &Connection) -> Vec<Value> {
        migrate_studies(db).expect("migrate");
        read_studies(db)
            .expect("studies")
            .into_iter()
            .map(|study| json!(study))
            .collect()
    }

    fn study(db: &Connection, id: &str) -> Value {
        all(db)
            .into_iter()
            .find(|study| study["id"] == id)
            .expect("study")
    }

    fn chapter_names(study: &Value) -> Vec<String> {
        study["chapters"]
            .as_array()
            .expect("chapters")
            .iter()
            .map(|c| c["name"].as_str().expect("name").to_string())
            .collect()
    }

    fn create(db: &Connection, name: &str, pgn: &str) -> String {
        run(db, json!({ "op": "save", "name": name, "pgn": pgn })).expect("create")["id"]
            .as_str()
            .expect("id")
            .to_string()
    }

    /// A stored size of -1 became 2^64 - 1 as `usize`, and adding it to the library's size
    /// overflowed: a panic (release builds check overflow) with the database lock held.
    #[test]
    fn an_impossible_stored_size_is_damage_not_a_panic() {
        let db = database();
        let id = create(&db, "Openings", "1. e4 *");
        create(&db, "Endgames", "1. d4 *");
        for units in [-1_i64, i64::MAX] {
            db.execute(
                "UPDATE studies SET textUnits = ?1 WHERE id = ?2",
                params![units, id],
            )
            .expect("damage");
            let error = run(
                &db,
                json!({ "op": "save", "name": "Third", "pgn": "1. c4 *" }),
            )
            .expect_err("refused");
            assert_eq!(error.message, DAMAGED_STUDIES, "{units}");
        }
    }

    /// A restore whose chapters share an id is refused: removing one of them once took both,
    /// and picking the next from none left overflowed, a panic with the database held. A
    /// study's chapters are rows keyed by their ids now, so no study is stored that way
    /// (`migrations::a_study_s_chapters_become_rows_with_ids_of_their_own`).
    #[test]
    fn a_restore_whose_chapters_share_an_id_is_refused() {
        let db = database();
        let id = create(&db, "Openings", "1. e4 *");
        let mut twice = study(&db, &id);
        let chapter = twice["chapters"][0].clone();
        twice["chapters"] = json!([chapter.clone(), chapter.clone()]);
        twice["id"] = json!("restored");
        let refused = run(&db, json!({ "op": "restore", "study": twice }))
            .expect_err("a restore with one chapter id twice");
        assert_eq!(refused.message, "That study cannot be restored.");
    }

    /// A study is a row and its chapters rows of their own, read back whole and in order; a
    /// deleted study's chapters go with it.
    #[test]
    fn a_study_reads_back_with_its_chapters_in_order() {
        let db = database();
        let id = create(&db, "Openings", "1. e4 *");
        run(
            &db,
            json!({ "op": "addChapter", "id": id, "name": "Second" }),
        )
        .expect("added");
        let stored: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM study_chapters WHERE study = ?1",
                params![id],
                |row| row.get(0),
            )
            .expect("rows");
        assert_eq!(stored, 2);
        assert_eq!(chapter_names(&study(&db, &id)).len(), 2);
        run(&db, json!({ "op": "remove", "id": id })).expect("removed");
        let left: i64 = db
            .query_row("SELECT COUNT(*) FROM study_chapters", [], |row| row.get(0))
            .expect("rows");
        assert_eq!(left, 0);
    }

    #[test]
    fn saving_creates_then_updates_the_chosen_chapter() {
        let db = database();
        let id = create(&db, "  Openings  ", "1. e4 *");
        let saved = study(&db, &id);
        assert_eq!(saved["name"], json!("Openings"));
        assert_eq!(saved["pgn"], json!("1. e4 *"));
        let second = run(
            &db,
            json!({ "op": "addChapter", "id": id, "name": " Sicilian " }),
        )
        .expect("add")["id"]
            .clone();
        run(
            &db,
            json!({ "op": "save", "id": id, "name": "Repertoire", "chapterId": second, "pgn": "1. e4 c5 *" }),
        )
        .expect("save the second chapter");
        let saved = study(&db, &id);
        assert_eq!(saved["name"], json!("Repertoire"));
        assert_eq!(chapter_names(&saved), ["Openings", "Sicilian"]);
        assert_eq!(saved["chapters"][1]["pgn"], json!("1. e4 c5 *"));
        // The study's own PGN is its first chapter's.
        assert_eq!(saved["pgn"], json!("1. e4 *"));
        assert_eq!(saved["updatedAt"].as_f64(), Some(5.0));

        for (command, message) in [
            (
                json!({ "op": "save", "id": id, "name": "  ", "pgn": "*" }),
                "Name the study.",
            ),
            (
                json!({ "op": "save", "id": id, "name": "R", "chapterId": "missing", "pgn": "*" }),
                "That chapter cannot be saved.",
            ),
            (
                json!({ "op": "save", "id": id, "name": "R", "pgn": "1. e5 *" }),
                "That chapter cannot be saved.",
            ),
            (
                json!({ "op": "addChapter", "id": "missing", "name": "X" }),
                "Name the new chapter.",
            ),
            (
                json!({ "op": "addChapter", "id": id, "name": "  " }),
                "Name the new chapter.",
            ),
        ] {
            assert_eq!(run(&db, command).expect_err("refused").message, message);
        }
    }

    /// Undo puts a removed chapter back where it was, once, and the study's PGN is its first
    /// chapter's again.
    #[test]
    fn a_removed_chapter_is_restored_at_its_place() {
        let db = database();
        let id = create(&db, "Endgames", "1. e4 *");
        let first = study(&db, &id)["chapters"][0]["id"].clone();
        let copy = run(
            &db,
            json!({ "op": "duplicateChapter", "id": id, "chapterId": first }),
        )
        .expect("duplicate")["id"]
            .clone();
        let removed = study(&db, &id)["chapters"][0].clone();
        run(
            &db,
            json!({ "op": "removeChapter", "id": id, "chapterId": first }),
        )
        .expect("remove");
        assert_eq!(study(&db, &id)["chapters"][0]["id"], copy);

        let restore = json!({ "op": "restoreChapter", "id": id, "chapter": removed, "index": 0 });
        let result = run(&db, restore.clone()).expect("restore");
        assert_eq!(result["id"], first);
        let restored = study(&db, &id);
        assert_eq!(restored["chapters"][0], removed);
        assert_eq!(restored["chapters"][1]["id"], copy);
        assert_eq!(restored["pgn"], removed["pgn"]);
        // Restoring again changes nothing.
        run(&db, restore).expect("restore again");
        assert_eq!(
            study(&db, &id)["chapters"].as_array().map(Vec::len),
            Some(2)
        );

        let mut broken = removed.clone();
        broken["id"] = json!("other");
        broken["pgn"] = json!("1. e5 *");
        assert_eq!(
            run(
                &db,
                json!({ "op": "restoreChapter", "id": id, "chapter": broken, "index": 0 })
            )
            .expect_err("refused")
            .message,
            "That chapter cannot be restored."
        );
        let gone =
            json!({ "op": "restoreChapter", "id": "missing", "chapter": removed, "index": 0 });
        assert_eq!(
            run(&db, gone).expect_err("refused").message,
            "That study no longer exists."
        );
    }

    /// A chapter moves to another place; the study's PGN is its first chapter's.
    #[test]
    fn a_chapter_moves_to_another_place() {
        let db = database();
        let id = create(&db, "Endgames", "1. e4 *");
        let first = study(&db, &id)["chapters"][0]["id"].clone();
        let copy = run(
            &db,
            json!({ "op": "duplicateChapter", "id": id, "chapterId": first }),
        )
        .expect("duplicate")["id"]
            .clone();
        run(
            &db,
            json!({ "op": "renameChapter", "id": id, "chapterId": copy, "name": "Second" }),
        )
        .expect("rename");
        let result = run(
            &db,
            json!({ "op": "moveChapter", "id": id, "chapterId": copy, "index": 0 }),
        )
        .expect("move");
        assert_eq!(result["id"], copy);
        let moved = study(&db, &id);
        assert_eq!(moved["chapters"][0]["id"], copy);
        assert_eq!(moved["chapters"][1]["id"], first);
        assert_eq!(moved["pgn"], moved["chapters"][0]["pgn"]);
        // A place past the end is the last one.
        run(
            &db,
            json!({ "op": "moveChapter", "id": id, "chapterId": copy, "index": 9 }),
        )
        .expect("move to the end");
        assert_eq!(study(&db, &id)["chapters"][1]["id"], copy);
        assert_eq!(
            run(
                &db,
                json!({ "op": "moveChapter", "id": id, "chapterId": "gone", "index": 0 })
            )
            .expect_err("refused")
            .message,
            "That chapter no longer exists."
        );
    }

    /// 2026-11-15: an upload's answer cleared "structure changed" on the study as it was by then,
    /// so chapters moved while it was on its way were later written over the Lichess chapters
    /// by index. Only the structure that was uploaded counts as unchanged.
    #[test]
    fn chapters_moved_during_an_upload_keep_the_structure_changed() {
        let db = database();
        let id = create(&db, "Openings", "1. e4 *");
        let first = study(&db, &id)["chapters"][0]["id"].clone();
        let second = run(
            &db,
            json!({ "op": "duplicateChapter", "id": id, "chapterId": first }),
        )
        .expect("duplicate")["id"]
            .clone();
        let uploaded = json!([first, second]);
        let mark = |db: &Connection| {
            run(
                db,
                json!({
                    "op": "markCloud", "id": id, "account": "Alice", "remoteId": "abcdEFGH",
                    "baseline": "1. e4 *\n\n1. e4 *", "chapters": uploaded,
                }),
            )
            .expect("mark")
        };
        mark(&db);
        let changed = |db: &Connection| {
            study(db, &id)["cloud"]["structureChanged"]
                .as_bool()
                .unwrap_or(false)
        };
        assert!(!changed(&db));
        // The chapters move while the next upload is on its way.
        run(
            &db,
            json!({ "op": "moveChapter", "id": id, "chapterId": second, "index": 0 }),
        )
        .expect("move");
        mark(&db);
        assert!(changed(&db), "the move was forgotten");
    }

    #[test]
    fn chapters_are_renamed_duplicated_and_removed() {
        let db = database();
        let id = create(&db, "Endgames", "1. e4 *");
        let first = study(&db, &id)["chapters"][0]["id"].clone();
        let copy = run(
            &db,
            json!({ "op": "duplicateChapter", "id": id, "chapterId": first }),
        )
        .expect("duplicate")["id"]
            .clone();
        run(
            &db,
            json!({ "op": "renameChapter", "id": id, "chapterId": copy, "name": " Rook endings " }),
        )
        .expect("rename");
        // An empty name changes nothing.
        run(
            &db,
            json!({ "op": "renameChapter", "id": id, "chapterId": copy, "name": " " }),
        )
        .expect("empty rename");
        let saved = study(&db, &id);
        assert_eq!(chapter_names(&saved), ["Endgames", "Rook endings"]);
        assert_eq!(saved["chapters"][1]["pgn"], json!("1. e4 *"));

        // Removing the first chapter selects the one now in its place, and the study's PGN follows.
        let next = run(
            &db,
            json!({ "op": "removeChapter", "id": id, "chapterId": first }),
        )
        .expect("remove")["id"]
            .clone();
        assert_eq!(next, copy);
        assert_eq!(chapter_names(&study(&db, &id)), ["Rook endings"]);
        for (command, message) in [
            (
                json!({ "op": "removeChapter", "id": id, "chapterId": copy }),
                "A study must keep at least one chapter.",
            ),
            (
                json!({ "op": "removeChapter", "id": id, "chapterId": "gone" }),
                "That chapter no longer exists.",
            ),
            (
                json!({ "op": "duplicateChapter", "id": id, "chapterId": "gone" }),
                "That chapter no longer exists.",
            ),
        ] {
            assert_eq!(run(&db, command).expect_err("refused").message, message);
        }
    }

    #[test]
    fn a_study_holds_at_most_its_chapter_limit() {
        let db = database();
        let chapters: Vec<Value> = (0..MAX_CHAPTERS)
            .map(|i| json!({ "name": format!("C{i}"), "pgn": "*" }))
            .collect();
        let id = run(
            &db,
            json!({ "op": "saveChapters", "name": "Full", "chapters": chapters }),
        )
        .expect("save chapters")["id"]
            .as_str()
            .expect("id")
            .to_string();
        let first = study(&db, &id)["chapters"][0]["id"].clone();
        assert_eq!(
            run(
                &db,
                json!({ "op": "duplicateChapter", "id": id, "chapterId": first })
            )
            .expect_err("full")
            .message,
            "A study can contain up to 64 chapters."
        );
    }

    #[test]
    fn studies_are_renamed_duplicated_removed_and_restored() {
        let db = database();
        let a = create(&db, "A", "1. e4 *");
        let b = create(&db, "B", "1. d4 *");
        run(&db, json!({ "op": "rename", "id": a, "name": " Alpha " })).expect("rename");
        run(&db, json!({ "op": "rename", "id": a, "name": "" })).expect("empty rename");
        run(&db, json!({ "op": "rename", "id": "missing", "name": "X" })).expect("missing");
        assert_eq!(study(&db, &a)["name"], json!("Alpha"));

        let copy = run(&db, json!({ "op": "duplicate", "id": b })).expect("duplicate")["id"]
            .as_str()
            .expect("id")
            .to_string();
        assert_eq!(study(&db, &copy)["name"], json!("B (copy)"));
        assert_eq!(study(&db, &copy)["pgn"], json!("1. d4 *"));
        assert!(
            run(&db, json!({ "op": "duplicate", "id": "missing" }))
                .expect("missing")
                .get("id")
                .is_none()
        );

        let removed =
            run(&db, json!({ "op": "remove", "id": b })).expect("remove")["removed"].clone();
        assert_eq!(removed["name"], json!("B"));
        assert_eq!(all(&db).len(), 2);
        // Restoring brings it back; restoring a study that is present changes nothing.
        run(&db, json!({ "op": "restore", "study": removed })).expect("restore");
        run(&db, json!({ "op": "restore", "study": study(&db, &a) })).expect("present");
        let ids: Vec<Value> = all(&db).iter().map(|s| s["id"].clone()).collect();
        assert_eq!(ids.len(), 3);
        assert!(ids.contains(&json!(b)));

        // An incremental answer carries only what changed, and the whole order.
        let answer = run(&db, json!({ "op": "rename", "id": a, "name": "Again" })).expect("rename");
        assert_eq!(answer["studies"].as_array().map(Vec::len), Some(1));
        assert_eq!(answer["order"].as_array().map(Vec::len), Some(3));
        let unchanged = run(&db, json!({ "op": "rename", "id": "missing", "name": "X" }))
            .expect("a study no longer there");
        assert_eq!(unchanged["studies"], json!([]));
    }

    /// A chapter renamed here since the download is a change of its own: Download latest
    /// compared the moves alone and wrote the cloud's chapter name over the new one.
    #[test]
    fn a_chapter_renamed_since_the_download_keeps_the_cloud_copy_beside_it() {
        let db = database();
        let pgn = "[Event \"Cloud: One\"]\n[ChapterName \"One\"]\n\n1. e4 *";
        let chapters = json!([{ "name": "One", "pgn": pgn }]);
        let remote = json!({ "id": "abcdEFGH", "name": "Cloud" });
        let first = run(
            &db,
            json!({ "op": "offline", "account": "Alice", "remote": remote, "chapters": chapters }),
        )
        .expect("offline");
        let id = first["id"].as_str().expect("id").to_string();
        let again = run(
            &db,
            json!({ "op": "offline", "account": "Alice", "remote": remote, "chapters": chapters }),
        )
        .expect("offline unchanged");
        assert_eq!(
            again["conflict"],
            json!(false),
            "unchanged: replaced in place"
        );
        let chapter = study(&db, &id)["chapters"][0]["id"].clone();
        run(
            &db,
            json!({ "op": "renameChapter", "id": id, "chapterId": chapter, "name": "Mine" }),
        )
        .expect("rename");
        let conflict = run(
            &db,
            json!({ "op": "offline", "account": "Alice", "remote": remote, "chapters": chapters }),
        )
        .expect("offline after the rename");
        assert_eq!(conflict["conflict"], json!(true));
        assert_eq!(study(&db, &id)["chapters"][0]["name"], json!("Mine"));
    }

    /// The offline copy keeps when Lichess said the study last changed, which Download latest
    /// compares with; an upload, whose time on Lichess is not known, leaves none, so the next
    /// check downloads. A copy kept before the time was kept reads as having none.
    #[test]
    fn an_offline_copy_keeps_when_lichess_said_it_changed() {
        let db = database();
        let pgn = "[Event \"Cloud: One\"]\n[ChapterName \"One\"]\n\n1. e4 *";
        let chapters = json!([{ "name": "One", "pgn": pgn }]);
        let remote = json!({ "id": "abcdEFGH", "name": "Cloud" });
        let kept = run(
            &db,
            json!({ "op": "offline", "account": "Alice", "remote": remote, "chapters": chapters,
                    "modified": 1_796_155_083_000_u64 }),
        )
        .expect("offline");
        let id = kept["id"].as_str().expect("id").to_string();
        assert_eq!(
            study(&db, &id)["cloud"]["lichessModified"],
            json!(1_796_155_083_000_f64)
        );
        run(
            &db,
            json!({ "op": "markCloud", "id": id, "account": "Alice", "remoteId": "abcdEFGH",
                    "baseline": pgn }),
        )
        .expect("mark cloud");
        assert_eq!(study(&db, &id)["cloud"].get("lichessModified"), None);
        let older = run(
            &db,
            json!({ "op": "offline", "account": "Alice", "remote": remote, "chapters": chapters }),
        )
        .expect("offline without a time");
        assert_eq!(older["id"].as_str(), Some(id.as_str()));
        assert_eq!(study(&db, &id)["cloud"].get("lichessModified"), None);
    }

    /// A study renamed here since the download is a change of its own: Download latest
    /// wrote the cloud's title over the new one.
    #[test]
    fn a_study_renamed_since_the_download_keeps_the_cloud_copy_beside_it() {
        let db = database();
        let pgn = "[Event \"Cloud: One\"]\n[StudyName \"Cloud\"]\n[ChapterName \"One\"]\n\n1. e4 *";
        let chapters = json!([{ "name": "One", "pgn": pgn }]);
        let remote = json!({ "id": "abcdEFGH", "name": "Cloud" });
        let first = run(
            &db,
            json!({ "op": "offline", "account": "Alice", "remote": remote, "chapters": chapters }),
        )
        .expect("offline");
        let id = first["id"].as_str().expect("id").to_string();
        let again = run(
            &db,
            json!({ "op": "offline", "account": "Alice", "remote": remote, "chapters": chapters }),
        )
        .expect("offline unchanged");
        assert_eq!(
            again["conflict"],
            json!(false),
            "unchanged: replaced in place"
        );
        run(&db, json!({ "op": "rename", "id": id, "name": "Mine" })).expect("rename");
        let conflict = run(
            &db,
            json!({ "op": "offline", "account": "Alice", "remote": remote, "chapters": chapters }),
        )
        .expect("offline after the rename");
        assert_eq!(conflict["conflict"], json!(true));
        assert_eq!(study(&db, &id)["name"], json!("Mine"));
        // The copy, unchanged, is replaced by the next download: read as renamed (its title is
        // not the cloud's), it was copied again on every download.
        let copy = conflict["id"].clone();
        let next = run(
            &db,
            json!({ "op": "offline", "account": "Alice", "remote": remote, "chapters": chapters }),
        )
        .expect("offline again");
        assert_eq!(
            (next["id"].clone(), next["conflict"].clone()),
            (copy, json!(false))
        );
    }

    #[test]
    fn a_cloud_copy_replaces_an_unchanged_study_and_sits_beside_a_changed_one() {
        let db = database();
        let chapters = json!([{ "name": "One", "pgn": "1. e4 *" }]);
        let remote = json!({ "id": "abcdEFGH", "name": "Cloud" });
        let first = run(
            &db,
            json!({ "op": "offline", "account": "Alice", "remote": remote, "chapters": chapters }),
        )
        .expect("offline");
        assert_eq!(first["conflict"], json!(false));
        let id = first["id"].as_str().expect("id").to_string();
        let stored = study(&db, &id);
        assert_eq!(stored["cloud"]["account"], json!("Alice"));
        assert_eq!(stored["cloud"]["downloadedPgn"], json!("1. e4 *"));

        // Unchanged since the download: the next download replaces it in place.
        let newer = json!([{ "name": "One", "pgn": "1. e4 e5 *" }]);
        let again = run(
            &db,
            json!({ "op": "offline", "account": "alice", "remote": remote, "chapters": newer }),
        )
        .expect("offline again");
        assert_eq!(
            (again["id"].as_str(), again["conflict"].clone()),
            (Some(id.as_str()), json!(false))
        );

        // Changed locally: the download is kept as a copy beside it.
        run(
            &db,
            json!({ "op": "save", "id": id, "name": "Cloud", "pgn": "1. d4 *" }),
        )
        .expect("edit");
        let conflict = run(
            &db,
            json!({ "op": "offline", "account": "Alice", "remote": remote, "chapters": newer }),
        )
        .expect("offline conflict");
        assert_eq!(conflict["conflict"], json!(true));
        assert_ne!(conflict["id"], json!(id));
        assert_eq!(
            study(&db, conflict["id"].as_str().expect("id"))["name"],
            json!("Cloud (cloud copy)")
        );

        // Marking a local study links it to a cloud study; removing a chapter flags the change.
        let local = create(&db, "Local", "1. c4 *");
        run(
            &db,
            json!({ "op": "markCloud", "id": local, "account": "Alice", "remoteId": "wxyzWXYZ", "baseline": "1. c4 *" }),
        )
        .expect("mark");
        assert_eq!(study(&db, &local)["cloud"]["id"], json!("wxyzWXYZ"));
        run(
            &db,
            json!({ "op": "addChapter", "id": local, "name": "Two" }),
        )
        .expect("add");
        let first_chapter = study(&db, &local)["chapters"][0]["id"].clone();
        run(
            &db,
            json!({ "op": "removeChapter", "id": local, "chapterId": first_chapter }),
        )
        .expect("remove");
        assert_eq!(study(&db, &local)["cloud"]["structureChanged"], json!(true));
    }

    /// A download replaces only the study of the same account and the same cloud study: another
    /// cloud study of the account, or the same one of another account, is a study of its own.
    #[test]
    fn a_cloud_copy_belongs_to_its_account_and_cloud_study() {
        // Both when the command reads only the study it is about and when it reads them all.
        for incremental in [true, false] {
            let db = database();
            let chapters = json!([{ "name": "One", "pgn": "1. e4 *" }]);
            let download = |account: &str, remote: &str| -> String {
                let remote = json!({ "id": remote, "name": format!("{account} {remote}") });
                let command: StudyCommand = serde_json::from_value(
                    json!({ "op": "offline", "account": account, "remote": remote, "chapters": chapters }),
                )
                .expect("command");
                study_command(&db, &command, 5.0, incremental)
                    .expect("offline")
                    .id
                    .expect("id")
            };
            let first = download("Alice", "abcdEFGH");
            let other_study = download("Alice", "wxyzWXYZ");
            let other_account = download("Bob", "abcdEFGH");
            assert_ne!(other_study, first, "{incremental}");
            assert_ne!(other_account, first, "{incremental}");
            assert_ne!(other_account, other_study, "{incremental}");
            let mut names: Vec<Value> = all(&db).iter().map(|s| s["name"].clone()).collect();
            names.sort_by_key(|name| name.to_string());
            assert_eq!(
                names,
                [
                    json!("Alice abcdEFGH"),
                    json!("Alice wxyzWXYZ"),
                    json!("Bob abcdEFGH")
                ],
                "{incremental}"
            );
        }
    }

    /// A command that reads every study writes back only the studies it changed: another
    /// study's row keeps its text as it was stored.
    #[test]
    fn a_full_read_writes_back_only_the_changed_study() {
        let db = database();
        let kept = create(&db, "Kept", "1. e4 *");
        let renamed = create(&db, "Renamed", "1. d4 *");
        let body = |id: &str| -> String {
            db.query_row(
                "SELECT body FROM studies WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .expect("body")
        };
        // The same study, stored with other spacing than the core writes.
        let parsed: Value = serde_json::from_str(&body(&kept)).expect("json");
        let spaced = serde_json::to_string_pretty(&parsed).expect("text");
        db.execute(
            "UPDATE studies SET body = ?1 WHERE id = ?2",
            params![spaced, kept],
        )
        .expect("respace");
        let command: StudyCommand =
            serde_json::from_value(json!({ "op": "rename", "id": renamed, "name": "Other" }))
                .expect("command");
        study_command(&db, &command, 5.0, false).expect("rename");
        assert_eq!(body(&kept), spaced);
        assert_eq!(study(&db, &renamed)["name"], json!("Other"));
    }

    /// The studies are one document of at most `MAX_DOCUMENT` text units, their separators and
    /// brackets included: a save that fills it exactly is kept, one unit more is refused.
    #[test]
    fn the_library_fills_its_document_to_the_last_unit() {
        let db = database();
        let big = create(&db, "Big", "1. e4 *");
        let small = create(&db, "Small", "1. d4 *");
        let units = |id: &str| -> usize {
            db.query_row(
                "SELECT textUnits FROM studies WHERE id = ?1",
                params![id],
                |row| row.get::<_, i64>(0),
            )
            .expect("units") as usize
        };
        // Linking a study to the cloud is the one change the library's own (lower) limit does
        // not check first; each link here stores a baseline of the same length.
        let link = |baseline: &str| {
            run(
                &db,
                json!({ "op": "markCloud", "id": small, "account": "Alice", "remoteId": "wxyzWXYZ", "baseline": baseline }),
            )
        };
        link("Small 1").expect("link");
        // The big study is not read by a change of the other: its stored size counts.
        let overhead = utf16_len("{\"version\":2,\"items\":}");
        let fits = MAX_DOCUMENT - overhead - 3 - units(&small);
        for (size, kept) in [(fits, true), (fits + 1, false)] {
            db.execute(
                "UPDATE studies SET textUnits = ?1 WHERE id = ?2",
                params![size as i64, big],
            )
            .expect("size");
            let answer = link(if kept { "Small 2" } else { "Small 3" });
            match answer {
                Ok(_) => assert!(kept, "{size} units are past the document"),
                Err(cause) => {
                    assert!(!kept, "{size} units fit: {}", cause.message);
                    assert_eq!(
                        cause.message,
                        "This study is too large to save automatically. Export a PGN copy."
                    );
                }
            }
        }
    }

    /// A study as the model holds it: `None` for an id the store makes up (read back after).
    #[derive(Clone, Debug)]
    struct Model {
        id: Option<String>,
        name: String,
        chapters: Vec<ModelChapter>,
    }

    #[derive(Clone, Debug)]
    struct ModelChapter {
        id: Option<String>,
        name: String,
        pgn: String,
    }

    impl ModelChapter {
        fn new(name: String, pgn: &str) -> ModelChapter {
            ModelChapter {
                id: None,
                name,
                pgn: pgn.to_string(),
            }
        }

        fn id(&self) -> &str {
            self.id.as_deref().expect("a chapter the store has saved")
        }
    }

    impl Model {
        fn id(&self) -> &str {
            self.id.as_deref().expect("a study the store has saved")
        }
    }

    /// What a command leaves: the library the model says, or refused (nothing changes).
    enum Expected {
        Library(Vec<Model>),
        Refused,
    }

    /// A copy's name, as the store makes it.
    fn copy_name(name: &str) -> String {
        format!("{} (copy)", name.chars().take(113).collect::<String>())
    }

    /// The study at `index` changed: it goes first, where the store keeps the last changed.
    fn changed(mut library: Vec<Model>, index: usize, study: Model) -> Expected {
        library.remove(index);
        library.insert(0, study);
        Expected::Library(library)
    }

    /// A random command on `library` and what it should leave. `removed` holds chapters taken
    /// out, which a later command may bring back (into any study).
    fn next_command(
        rng: &mut kchess_testkit::random::Rng,
        step: usize,
        library: &[Model],
        removed: &[ModelChapter],
    ) -> (Value, Expected) {
        const PGNS: [&str; 4] = ["*", "1. e4 *", "1. d4 d5 *", "1. e4 e5 2. Nf3 *"];
        let pgn = *rng.pick(&PGNS).expect("a game");
        let kind = if library.is_empty() { 0 } else { rng.below(11) };
        if kind == 0 || (kind == 9 && library.len() >= 6) {
            let name = format!("Study {step}");
            let mut next = library.to_vec();
            next.insert(
                0,
                Model {
                    id: None,
                    name: name.clone(),
                    chapters: vec![ModelChapter::new(name.clone(), pgn)],
                },
            );
            let command = json!({ "op": "save", "name": name, "pgn": pgn });
            return (command, Expected::Library(next));
        }
        let at = rng.below(library.len());
        let mut study = library[at].clone();
        let id = study.id().to_string();
        let count = study.chapters.len();
        let place = rng.below(count);
        // A chapter id the study has, or now and then one it does not.
        let missing = rng.chance(10);
        let chapter_id = if missing {
            "missing".to_string()
        } else {
            study.chapters[place].id().to_string()
        };
        let library = library.to_vec();
        match kind {
            1 => {
                let target = if rng.chance(30) {
                    None
                } else {
                    Some(chapter_id)
                };
                let command = json!({ "op": "save", "id": id, "name": study.name, "chapterId": target, "pgn": pgn });
                if missing && target.is_some() {
                    return (command, Expected::Refused);
                }
                study.chapters[if target.is_some() { place } else { 0 }].pgn = pgn.to_string();
                (command, changed(library, at, study))
            }
            2 => {
                let name = format!("Chapter {step}");
                study.chapters.push(ModelChapter::new(name.clone(), "*"));
                let command = json!({ "op": "addChapter", "id": id, "name": name });
                (command, changed(library, at, study))
            }
            3 => {
                let blank = rng.chance(15);
                let name = if blank {
                    "  ".to_string()
                } else {
                    format!("Renamed {step}")
                };
                let command = json!({ "op": "renameChapter", "id": id, "chapterId": chapter_id, "name": name });
                if blank {
                    return (command, Expected::Library(library));
                }
                if !missing {
                    study.chapters[place].name = name;
                }
                // Renaming a chapter the study no longer has still saves the study.
                (command, changed(library, at, study))
            }
            4 => {
                let command =
                    json!({ "op": "duplicateChapter", "id": id, "chapterId": chapter_id });
                if missing || count >= MAX_CHAPTERS {
                    return (command, Expected::Refused);
                }
                let original = study.chapters[place].clone();
                study
                    .chapters
                    .push(ModelChapter::new(copy_name(&original.name), &original.pgn));
                (command, changed(library, at, study))
            }
            5 => {
                let command = json!({ "op": "removeChapter", "id": id, "chapterId": chapter_id });
                if missing || count == 1 {
                    return (command, Expected::Refused);
                }
                study.chapters.remove(place);
                (command, changed(library, at, study))
            }
            6 => {
                let index = rng.below(count + 2);
                let command = json!({ "op": "moveChapter", "id": id, "chapterId": chapter_id, "index": index });
                if missing {
                    return (command, Expected::Refused);
                }
                let to = index.min(count - 1);
                if to == place {
                    return (command, Expected::Library(library));
                }
                let moved = study.chapters.remove(place);
                study.chapters.insert(to, moved);
                (command, changed(library, at, study))
            }
            7 if !removed.is_empty() => {
                let chapter = rng.pick(removed).expect("a removed chapter").clone();
                let index = rng.below(count + 2);
                let command = json!({
                    "op": "restoreChapter",
                    "id": id,
                    "chapter": { "id": chapter.id(), "name": chapter.name, "pgn": chapter.pgn },
                    "index": index,
                });
                if study.chapters.iter().any(|c| c.id == chapter.id) {
                    return (command, Expected::Library(library));
                }
                if count >= MAX_CHAPTERS {
                    return (command, Expected::Refused);
                }
                study.chapters.insert(index.min(count), chapter);
                (command, changed(library, at, study))
            }
            8 => {
                let blank = rng.chance(15);
                let name = if blank {
                    "  ".to_string()
                } else {
                    format!("Named {step}")
                };
                let command = json!({ "op": "rename", "id": id, "name": name });
                if blank {
                    return (command, Expected::Library(library));
                }
                study.name = name;
                (command, changed(library, at, study))
            }
            9 => {
                let copy = Model {
                    id: None,
                    name: copy_name(&study.name),
                    chapters: study
                        .chapters
                        .iter()
                        .map(|c| ModelChapter::new(c.name.clone(), &c.pgn))
                        .collect(),
                };
                let mut next = library;
                next.insert(0, copy);
                (
                    json!({ "op": "duplicate", "id": id }),
                    Expected::Library(next),
                )
            }
            _ => {
                let mut next = library;
                next.remove(at);
                (json!({ "op": "remove", "id": id }), Expected::Library(next))
            }
        }
    }

    /// The stored library is `expected`; the ids the store made up are taken into it.
    fn compare(db: &Connection, context: &str, expected: &mut [Model]) {
        let stored = all(db);
        let names: Vec<&str> = stored.iter().filter_map(|s| s["name"].as_str()).collect();
        let wanted: Vec<&str> = expected.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, wanted, "{context}: the studies in order");
        for (study, model) in stored.iter().zip(expected.iter_mut()) {
            let id = study["id"].as_str().expect("id").to_string();
            assert_eq!(*model.id.get_or_insert(id.clone()), id, "{context}");
            let chapters = study["chapters"].as_array().expect("chapters");
            assert_eq!(
                chapters.len(),
                model.chapters.len(),
                "{context}: {}",
                model.name
            );
            for (chapter, model) in chapters.iter().zip(model.chapters.iter_mut()) {
                let chapter_id = chapter["id"].as_str().expect("chapter id").to_string();
                assert_eq!(
                    *model.id.get_or_insert(chapter_id.clone()),
                    chapter_id,
                    "{context}"
                );
                assert_eq!(chapter["name"], model.name, "{context}");
                assert_eq!(chapter["pgn"], model.pgn, "{context}");
            }
            assert_eq!(
                study["pgn"], model.chapters[0].pgn,
                "{context}: its first game"
            );
            // One row per chapter, in its place.
            let rows: Vec<(String, i64)> = db
                .prepare(
                    "SELECT id, position FROM study_chapters WHERE study = ?1 ORDER BY position",
                )
                .expect("rows")
                .query_map(params![id], |row| Ok((row.get(0)?, row.get(1)?)))
                .expect("rows")
                .collect::<std::result::Result<_, _>>()
                .expect("rows");
            let places: Vec<(String, i64)> = (0_i64..)
                .zip(&model.chapters)
                .map(|(place, chapter)| (chapter.id().to_string(), place))
                .collect();
            assert_eq!(rows, places, "{context}: the chapter rows");
        }
        let orphans: i64 = db
            .query_row(
                "SELECT count(*) FROM study_chapters WHERE study NOT IN (SELECT id FROM studies)",
                [],
                |row| row.get(0),
            )
            .expect("orphans");
        assert_eq!(orphans, 0, "{context}: rows of a removed study's chapters");
    }

    /// The store against a model of it: random commands on a few studies (chapters added,
    /// renamed, saved, copied, removed, moved and brought back; studies made, renamed, copied and
    /// removed), and after each one the stored library is what a plain list says: its studies
    /// with the last changed first, each with its chapters in order (ids, names and games), one
    /// chapter row per chapter in its place, and nothing changed by a refused command.
    /// `SEED=<n>` replays a failure alone.
    #[test]
    fn random_commands_leave_the_library_its_model_expects() {
        kchess_testkit::random::check(64, |rng| {
            let db = database();
            let mut library: Vec<Model> = Vec::new();
            let mut removed: Vec<ModelChapter> = Vec::new();
            for step in 0..80 {
                let (command, expected) = next_command(rng, step, &library, &removed);
                let context = format!("step {step}, {command}");
                let answer = run(&db, command.clone());
                let mut next = match expected {
                    Expected::Refused => {
                        assert!(answer.is_err(), "{context}: refused");
                        library.clone()
                    }
                    Expected::Library(next) => {
                        if let Err(cause) = answer {
                            panic!("{context}: {}", cause.message);
                        }
                        next
                    }
                };
                compare(&db, &context, &mut next);
                if command["op"] == "removeChapter" {
                    let chapter = command["chapterId"].as_str();
                    removed.extend(
                        library
                            .iter()
                            .flat_map(|study| &study.chapters)
                            .filter(|c| c.id.as_deref() == chapter)
                            .cloned(),
                    );
                }
                library = next;
            }
        });
    }
}
