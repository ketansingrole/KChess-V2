//! Lichess studies: the study list of an account, the chapters of
//! a study, export of a game into a study, and the explicit cloud sync that refuses to overwrite
//! concurrent cloud edits.
//!
//! Every cloud call runs through `Lichess::as_account`, so a missing or refused login answers
//! `Reply::NeedsReconnect` instead of failing. A failed mutation is never retried.

use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::Value;

use super::decode::{Loose, Object, object, present};

use super::accounts::{Lichess, Reply, path_segment};
use super::client::{Lane, TextLimit};
use kchess_contracts::done_or_reconnect;
use kchess_contracts::error::{CoreError, Result as CoreResult};
use kchess_contracts::types::{
    ChapterInput, LichessStudy, LichessStudyCopy, LichessStudyDownload, StudySyncRequest, UsageKind,
};
use kchess_domain::{js, position};

/// The most of a study export that is read, in UTF-16 units.
const STUDY_PGN_LIMIT: TextLimit<'static> = TextLimit {
    utf16_units: 4_000_000,
    message: "That study is too large to import.",
};
/// Most chapters a study sync or import handles.
const MAX_CHAPTERS: usize = 64;
/// Most studies listed for an account.
const MAX_STUDIES: usize = 300;

/// The studies the account owns or belongs to (private ones too, with
/// `study:read`), most recently updated first.
pub async fn lichess_studies(
    lichess: &Lichess,
    account: &str,
) -> CoreResult<Reply<Vec<LichessStudy>>> {
    lichess
        .as_account(account, UsageKind::Study, |auth| async move {
            let path = format!("/api/study/by/{}", path_segment(account));
            // Each record is read as it arrives: a malformed one ends the listing at once.
            let mut studies = lichess
                .client()
                .get(&path, &auth)
                .records("study", MAX_STUDIES, |raw: Value| study_metadata(&raw))
                .await?;
            studies.sort_by_key(|a| std::cmp::Reverse(a.updated_at));
            Ok(studies)
        })
        .await
}

/// One line of `GET /api/study/by/{username}`: a study's metadata.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct StudyLine {
    id: Loose<String>,
    name: Loose<String>,
    /// Absent is no time; present, it must be a whole number (null is not).
    #[serde(deserialize_with = "present")]
    created_at: Option<Loose<Whole>>,
    #[serde(deserialize_with = "present")]
    updated_at: Option<Loose<Whole>>,
}

/// A whole number, sent as an integer or as a number with no fraction.
struct Whole(i64);

impl<'de> Deserialize<'de> for Whole {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        value
            .as_i64()
            .or_else(|| {
                value
                    .as_f64()
                    .filter(|n| n.fract() == 0.0)
                    .map(|n| n as i64)
            })
            .map(Whole)
            .ok_or_else(|| serde::de::Error::custom("not a whole number"))
    }
}

/// A study's metadata line, when it has a valid id and name (`metadata` of the schema).
fn study_metadata(raw: &Value) -> Option<LichessStudy> {
    let raw: StudyLine = object(raw)?;
    // Absent: no time; present but not a whole number: not a study.
    let optional_number = |time: Option<Loose<Whole>>| -> Option<Option<i64>> {
        match time {
            None => Some(None),
            Some(Loose(whole)) => whole.map(|Whole(n)| Some(n)),
        }
    };
    let (Some(id), Some(name)) = (raw.id.0, raw.name.0) else {
        return None;
    };
    let valid = super::is_lichess_id(&id) && js::utf16_len(&name) <= 200;
    let (Some(created), Some(updated)) = (
        optional_number(raw.created_at),
        optional_number(raw.updated_at),
    ) else {
        return None;
    };
    if !valid {
        return None;
    }
    Some(LichessStudy {
        id,
        name,
        updated_at: updated.or(created).unwrap_or(0),
    })
}

// How a downloaded study's PGN becomes its chapters is the store's (`store::studies`), which
// keeps them; the sync here reads it the same way.
use crate::store::studies::tag_value;
pub use crate::store::studies::{chapter_name, split_pgn, study_name};

/// Every chapter of a study, with variations, comments and
/// NAGs, ready for the analysis board, and the download's `Last-Modified`: Lichess's own time for
/// the study as sent, which a later check of the study (`study_modified`) is compared with. This
/// computer's clock is not: it may run ahead of Lichess's, and an edit may land between Lichess
/// writing the PGN and KChess keeping it.
pub async fn lichess_study_chapters(
    lichess: &Lichess,
    account: &str,
    id: &str,
) -> CoreResult<Reply<LichessStudyDownload>> {
    lichess
        .as_account(account, UsageKind::Study, |auth| async move {
            let path = format!("/api/study/{}.pgn", path_segment(id));
            let query = [
                ("comments", "true".to_string()),
                ("variations", "true".to_string()),
                ("clocks", "false".to_string()),
                ("orientation", "true".to_string()),
            ];
            let (text, modified) = lichess
                .client()
                .get(&path, &auth)
                .query(&query)
                .accept("application/x-chess-pgn")
                .read_text_and_header(Some(STUDY_PGN_LIMIT), "last-modified")
                .await?;
            let chapters = split_pgn(&text)
                .into_iter()
                .take(MAX_CHAPTERS)
                .enumerate()
                .map(|(index, pgn)| ChapterInput {
                    name: chapter_name(&pgn, index),
                    pgn,
                })
                .collect();
            Ok(LichessStudyDownload {
                chapters,
                modified: modified.as_deref().and_then(http_date_ms),
            })
        })
        .await
}

/// The most of every study of an account that is read at once, in UTF-16 units.
const ALL_STUDIES_LIMIT: TextLimit<'static> = TextLimit {
    utf16_units: 40_000_000,
    message: "Your studies are too large to download at once.",
};

/// Every study `account` can read of `owner`'s, with its chapters, in one request
/// (`/api/study/by/{owner}/export.pgn`): each chapter names its study in its `Site` and
/// `StudyName`. Studies come in the order Lichess sends them; at most `MAX_STUDIES`.
pub async fn export_all_studies(
    lichess: &Lichess,
    account: &str,
    owner: &str,
) -> CoreResult<Reply<Vec<LichessStudyCopy>>> {
    lichess
        .as_account(account, UsageKind::Study, |auth| async move {
            let path = format!("/api/study/by/{}/export.pgn", path_segment(owner));
            let query = [
                ("comments", "true"),
                ("variations", "true"),
                ("clocks", "false"),
                ("orientation", "true"),
            ];
            let (text, modified) = lichess
                .client()
                .get(&path, &auth)
                .query(&query)
                .accept("application/x-chess-pgn")
                .lane(Lane::Export)
                .read_text_and_header(Some(ALL_STUDIES_LIMIT), "last-modified")
                .await?;
            // The export's time stands for each study in it: none changed after it was written.
            let modified = modified.as_deref().and_then(http_date_ms);
            Ok(group_studies(&text)
                .into_iter()
                .map(|study| LichessStudyCopy { modified, ..study })
                .collect())
        })
        .await
}

/// An account's export of every study, as studies: chapters grouped by the study their `Site`
/// names, in the order each study first appears. A chapter naming no study is left out.
fn group_studies(text: &str) -> Vec<LichessStudyCopy> {
    let mut studies: Vec<LichessStudyCopy> = Vec::new();
    for pgn in split_pgn(text) {
        let Some((study, _)) = tag_value(&pgn, "Site").and_then(|site| study_chapter_id(&site))
        else {
            continue;
        };
        let at = match studies.iter().position(|copy| copy.id == study) {
            Some(at) => at,
            None if studies.len() < MAX_STUDIES => {
                let name = study_name(&pgn).unwrap_or_else(|| study.clone());
                studies.push(LichessStudyCopy {
                    id: study,
                    name: js::slice_utf16(&name, 100).to_string(),
                    chapters: Vec::new(),
                    modified: None,
                });
                studies.len() - 1
            }
            None => continue,
        };
        let chapters = &mut studies[at].chapters;
        if chapters.len() < MAX_CHAPTERS {
            let name = chapter_name(&pgn, chapters.len());
            chapters.push(ChapterInput { name, pgn });
        }
    }
    studies
}

/// When the study `id` last changed on Lichess, in milliseconds: the `Last-Modified` of its PGN,
/// asked with `HEAD`, so nothing is downloaded. `None` when Lichess does not say.
pub async fn study_modified(
    lichess: &Lichess,
    account: &str,
    id: &str,
) -> CoreResult<Reply<Option<f64>>> {
    lichess
        .as_account(account, UsageKind::Study, |auth| async move {
            let path = format!("/api/study/{}.pgn", path_segment(id));
            let modified = lichess
                .client()
                .request(reqwest::Method::HEAD, &path, &auth)
                .read_header("last-modified")
                .await?;
            Ok(modified.as_deref().and_then(http_date_ms))
        })
        .await
}

/// An HTTP date (`Tue, 01 Dec 2026 19:58:03 GMT`, the only form Lichess sends) in milliseconds.
fn http_date_ms(text: &str) -> Option<f64> {
    let mut parts = text.split_whitespace().skip(1);
    let day: i64 = parts.next()?.parse().ok()?;
    let month = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .iter()
    .position(|name| Some(*name) == parts.clone().next())? as i64
        + 1;
    parts.next();
    let year: i64 = parts.next()?.parse().ok()?;
    let mut clock = parts
        .next()?
        .split(':')
        .map(|part| part.parse::<i64>().ok());
    let (hour, minute, second) = (clock.next()??, clock.next()??, clock.next()??);
    if parts.next()? != "GMT" || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60
    {
        return None;
    }
    // Days from 1970-01-01 to the date (the proleptic Gregorian calendar).
    let (y, m) = if month <= 2 {
        (year - 1, month + 9)
    } else {
        (year, month - 3)
    };
    let era = y.div_euclid(400);
    let of_era = y - era * 400;
    let of_year = (153 * m + 2) / 5 + day - 1;
    let of_cycle = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    let days = era * 146_097 + of_cycle - 719_468;
    Some(((days * 86_400 + hour * 3_600 + minute * 60 + second) * 1_000) as f64)
}

/// Deletes chapter `chapter` of the Lichess study `study`. Lichess refuses to delete a study's
/// only chapter.
pub async fn delete_chapter(
    lichess: &Lichess,
    account: &str,
    study: &str,
    chapter: &str,
) -> CoreResult<Reply<()>> {
    lichess
        .as_account(account, UsageKind::Study, |auth| async move {
            let path = format!(
                "/api/study/{}/{}",
                path_segment(study),
                path_segment(chapter)
            );
            lichess.client().delete(&path, &auth).send().await
        })
        .await
}

/// The cloud chapter that a linked study's chapter `index` is, read from the study as it was
/// downloaded (`baseline`, `chapters` long while the study keeps its structure): the chapter's
/// id on Lichess, and the baseline without it.
pub fn baseline_chapter(
    baseline: &str,
    study: &str,
    index: usize,
    chapters: usize,
) -> Option<(String, String)> {
    let mut games = split_pgn(baseline);
    if games.len() != chapters || index >= chapters {
        return None;
    }
    let site = tag_value(&games[index], "Site")?;
    let (of, chapter) = study_chapter_id(&site)?;
    if of != study {
        return None;
    }
    games.remove(index);
    Some((chapter, games.join("\n\n")))
}

/// One chapter of a public study, as a study link names it
/// (its first when `chapter` is empty), with variations, comments and NAGs; no login needed.
pub async fn public_study_chapter(
    lichess: &Lichess,
    id: &str,
    chapter: &str,
) -> CoreResult<ChapterInput> {
    let path = if chapter.is_empty() {
        format!("/api/study/{}.pgn", path_segment(id))
    } else {
        format!(
            "/api/study/{}/{}.pgn",
            path_segment(id),
            path_segment(chapter)
        )
    };
    let query = [
        ("comments", "true".to_string()),
        ("variations", "true".to_string()),
        ("clocks", "false".to_string()),
        ("orientation", "true".to_string()),
    ];
    let text = lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Study))
        .query(&query)
        .accept("application/x-chess-pgn")
        .read_text(Some(STUDY_PGN_LIMIT))
        .await?;
    let pgn = split_pgn(&text)
        .into_iter()
        .next()
        .ok_or_else(|| CoreError::new("That study has no chapter to open."))?;
    Ok(ChapterInput {
        name: chapter_name(&pgn, 0),
        pgn,
    })
}

/// Adds a game to a Lichess study as new
/// chapters, or to a new private study when `study_id` is empty. Returns the study id once
/// Lichess reports a chapter for every game: a full study answers success yet adds none.
pub async fn export_to_lichess_study(
    lichess: &Lichess,
    account: &str,
    study_id: &str,
    name: &str,
    pgn: &str,
) -> CoreResult<Reply<String>> {
    lichess
        .as_account(account, UsageKind::Study, |auth| async move {
            let mut id = study_id.to_string();
            if id.is_empty() {
                let created: Object<CreatedStudy> = lichess
                    .client()
                    .post("/api/study", &auth)
                    .form(&[
                        ("name", name),
                        ("visibility", "private"),
                        ("computer", "everyone"),
                        ("explorer", "everyone"),
                        ("cloneable", "owner"),
                        ("shareable", "owner"),
                        ("chat", "member"),
                    ])
                    .read_json()
                    .await?;
                id = created
                    .0
                    .and_then(|created| created.id.0)
                    .filter(|id| !id.is_empty())
                    .ok_or_else(|| CoreError::new("Lichess did not create the study."))?;
            }
            let path = format!("/api/study/{}/import-pgn", path_segment(&id));
            let imported: Object<Imported> = lichess
                .client()
                .post(&path, &auth)
                .form(&[("pgn", pgn), ("name", name)])
                .read_json()
                .await?;
            imported_all(&imported, split_pgn(pgn).len().max(1))?;
            Ok(id)
        })
        .await
}

/// `POST /api/study`'s answer: the new study's id.
#[derive(Default, Deserialize)]
#[serde(default)]
struct CreatedStudy {
    id: Loose<String>,
}

/// `POST /api/study/{id}/import-pgn`'s answer: the chapters it added (only counted).
#[derive(Default, Deserialize)]
#[serde(default)]
struct Imported {
    chapters: Loose<Vec<IgnoredAny>>,
}

/// Lichess reported a chapter for each of `games` it was sent: a full study answers success yet
/// adds none.
fn imported_all(imported: &Object<Imported>, games: usize) -> CoreResult<()> {
    let added = imported
        .0
        .as_ref()
        .and_then(|imported| imported.chapters.0.as_ref())
        .map_or(0, Vec::len);
    if added == 0 {
        return Err(CoreError::new(format!(
            "Lichess added no chapters. A study holds at most {MAX_CHAPTERS} chapters."
        )));
    }
    if added < games {
        return Err(CoreError::new(format!(
            "Lichess added only {added} of {games} chapters. A study holds at most {MAX_CHAPTERS} chapters."
        )));
    }
    Ok(())
}

/// The lock one study's uploads take turns on, whichever account uploads; kept while one is
/// held. Keyed by account too, two collaborators' uploads of one study both found the baseline,
/// and the later replaced the first's edit while both said they succeeded.
fn upload_turn(study: &str) -> std::sync::Arc<tokio::sync::Mutex<()>> {
    static TURNS: crate::tasks::KeyedLocks<String> = crate::tasks::KeyedLocks::new();
    TURNS.of(study.to_string())
}

/// What is left to upload of each chapter of the baseline (`before`), given the cloud copy
/// (`remote`) and the edit (`after`). An earlier upload may have stopped partway: chapters it
/// already wrote (and chapters it already appended) match the local edit rather than the
/// baseline, and a chapter whose moves were written before its tags were not holds the edit's
/// moves with the baseline's tags. Anything else changed on Lichess, and is never overwritten.
fn pending_chapters(
    remote: &[Chapter],
    before: &[Chapter],
    after: &[Chapter],
) -> CoreResult<Vec<Pending>> {
    let mut pending = vec![Pending::Chapter; before.len()];
    let mut changed_remotely = remote.len() < before.len() || remote.len() > after.len();
    if !changed_remotely {
        for (index, game) in remote.iter().enumerate() {
            match before.get(index) {
                Some(expected) if game.pgn == expected.pgn => {}
                Some(expected) => match interrupted(game, expected, &after[index]) {
                    Some(left) => pending[index] = left,
                    None => changed_remotely = true,
                },
                None if uploaded(game, &after[index], &[]) => {}
                _ => changed_remotely = true,
            }
        }
    }
    if changed_remotely {
        return Err(CoreError::new(
            "The cloud study changed. Download its latest copy before uploading; your offline edits are kept.",
        ));
    }
    Ok(pending)
}

/// The Lichess chapter id of each chapter, from its `Site`, which must name `study_id`.
fn chapter_ids(chapters: &[Chapter], study_id: &str) -> CoreResult<Vec<String>> {
    let mut ids = Vec::with_capacity(chapters.len());
    for game in chapters {
        let site = map_get(&game.headers, "Site").unwrap_or("");
        match study_chapter_id(site) {
            Some((study, chapter)) if study == study_id => ids.push(chapter),
            _ => {
                return Err(CoreError::new(
                    "Missing cloud chapter identity. Download the study again first.",
                ));
            }
        }
    }
    Ok(ids)
}

/// An edited chapter's tags as Lichess takes them: its `Site` the baseline's (`expected`), and
/// each tag it no longer has emptied.
fn tags_pgn(game: &Chapter, expected: &Chapter) -> String {
    let mut tags = game.headers.clone();
    // Chapter identity belongs to Lichess, rather than an edited local PGN.
    let site = map_get(&expected.headers, "Site").unwrap_or("").to_string();
    map_set(&mut tags, "Site", &site);
    // Removing a local PGN tag must also remove it from the cloud chapter.
    for (key, _) in &expected.headers {
        if map_get(&tags, key).is_none() {
            map_set(&mut tags, key, "");
        }
    }
    tags.iter()
        .map(|(key, value)| {
            let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
            format!("[{key} \"{escaped}\"]")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Uploads edits to a linked study. The cloud copy must still match
/// the baseline the user downloaded; otherwise nothing is written and the user is told so. Only
/// changed chapters are updated, and new chapters are appended. Returns the study's chapters
/// after the upload, once Lichess holds every chapter of the edit; an upload Lichess accepted
/// only partly fails, and uploading again resumes it.
pub async fn sync_lichess_study(
    lichess: &Lichess,
    request: &StudySyncRequest,
) -> CoreResult<Reply<Vec<ChapterInput>>> {
    // One upload of a study at a time, from its check of the cloud copy to the copy it answers:
    // two windows' uploads both found the copy they started from and the later one replaced the
    // first, which also said it succeeded.
    let turn = upload_turn(&request.study_id);
    let _turn = turn.lock().await;
    let before = valid_chapters(&request.baseline)?;
    let after = valid_chapters(&request.pgn)?;
    let wanted = after.len();
    if before.is_empty() || before.len() > after.len() || before.len() > MAX_CHAPTERS {
        return Err(CoreError::new(
            "Chapter structure changed. Upload a new cloud copy instead.",
        ));
    }
    let current = done_or_reconnect!(
        lichess_study_chapters(lichess, &request.account, &request.study_id).await?
    )
    .chapters;
    let joined: Vec<String> = current.iter().map(|chapter| chapter.pgn.clone()).collect();
    let remote = valid_chapters(&joined.join("\n\n"))?;
    let pending = pending_chapters(&remote, &before, &after)?;
    let appended = remote.len().saturating_sub(before.len());
    let ids = chapter_ids(&before, &request.study_id)?;
    let result = lichess
        .as_account(&request.account, UsageKind::Study, |auth| async move {
            for (index, expected) in before.iter().enumerate() {
                let game = &after[index];
                if game.pgn == expected.pgn || pending[index] == Pending::Nothing {
                    continue;
                }
                let base = format!(
                    "/api/study/{}/{}",
                    path_segment(&request.study_id),
                    path_segment(&ids[index])
                );
                // Moves already written are never sent again.
                if pending[index] == Pending::Chapter {
                    let _: Value = lichess
                        .client()
                        .post(&format!("{base}/moves"), &auth)
                        .form(&[("pgn", game.pgn.as_str())])
                        .read_json()
                        .await?;
                }
                let tags_pgn = tags_pgn(game, expected);
                let _: Value = lichess
                    .client()
                    .post(&format!("{base}/tags"), &auth)
                    .form(&[("pgn", tags_pgn.as_str())])
                    .read_json()
                    .await?;
            }
            for game in after.iter().skip(before.len() + appended) {
                let name = map_get(&game.headers, "ChapterName")
                    .or_else(|| map_get(&game.headers, "Event"))
                    .unwrap_or("New chapter")
                    .to_string();
                let path = format!("/api/study/{}/import-pgn", path_segment(&request.study_id));
                let imported: Object<Imported> = lichess
                    .client()
                    .post(&path, &auth)
                    .form(&[("pgn", game.pgn.as_str()), ("name", name.as_str())])
                    .read_json()
                    .await?;
                imported_all(&imported, 1)?;
            }
            Ok(())
        })
        .await?;
    done_or_reconnect!(result);
    let chapters = done_or_reconnect!(
        lichess_study_chapters(lichess, &request.account, &request.study_id).await?
    )
    .chapters;
    if chapters.len() < wanted {
        return Err(CoreError::new(format!(
            "Lichess holds only {} of {} chapters. Upload again to finish; your offline edits are kept.",
            chapters.len(),
            wanted
        )));
    }
    Ok(Reply::Done(chapters))
}

/// The movetext of a chapter's PGN: everything after its tag pairs.
fn movetext(pgn: &str) -> &str {
    let mut rest = pgn.trim_start();
    while rest.starts_with('[') {
        rest = rest
            .split_once('\n')
            .map_or("", |(_, tail)| tail)
            .trim_start();
    }
    rest.trim_end()
}

/// What an upload still has to write to one existing chapter.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Pending {
    /// Its moves, then its tags.
    Chapter,
    /// Its tags: the moves were written before the upload stopped.
    Tags,
    Nothing,
}

/// Lichess holds `tags` of `chapter` (the chapter identity in `[Site]` stays Lichess's), and
/// none of the `removed` ones.
fn has_tags(remote: &Chapter, chapter: &Chapter, removed: &[&str]) -> bool {
    chapter
        .headers
        .iter()
        .filter(|(key, _)| key != "Site")
        .all(|(key, value)| map_get(&remote.headers, key) == Some(value.as_str()))
        && removed
            .iter()
            .all(|key| map_get(&remote.headers, key).is_none_or(str::is_empty))
}

/// Lichess already holds the local `chapter`: the same moves, every tag the upload sets, and
/// none it removes.
fn uploaded(remote: &Chapter, chapter: &Chapter, removed: &[&str]) -> bool {
    movetext(&remote.pgn) == movetext(&chapter.pgn) && has_tags(remote, chapter, removed)
}

/// A chapter an earlier upload of `edit` over `baseline` stopped partway through: what is left
/// to write, or `None` when Lichess holds something this upload never wrote.
fn interrupted(remote: &Chapter, baseline: &Chapter, edit: &Chapter) -> Option<Pending> {
    let removed: Vec<&str> = baseline
        .headers
        .iter()
        .map(|(key, _)| key.as_str())
        .filter(|key| *key != "Site" && map_get(&edit.headers, key).is_none())
        .collect();
    if uploaded(remote, edit, &removed) {
        Some(Pending::Nothing)
    } else if movetext(&remote.pgn) == movetext(&edit.pgn) && has_tags(remote, baseline, &[]) {
        Some(Pending::Tags)
    } else {
        None
    }
}

/// `[Site]` of a cloud chapter: `…/study/{study}/{chapter}`, optionally followed by `?` or `#`.
fn study_chapter_id(site: &str) -> Option<(String, String)> {
    let mut from = 0;
    while let Some(at) = site[from..].find("/study/") {
        let start = from + at + "/study/".len();
        from = start;
        let Some(study) = site.get(start..start + 8) else {
            continue;
        };
        let Some(rest) = site.get(start + 8..).and_then(|r| r.strip_prefix('/')) else {
            continue;
        };
        let Some(chapter) = rest.get(..8) else {
            continue;
        };
        let tail = &rest[8..];
        let tail_ok = tail.is_empty() || tail.starts_with('?') || tail.starts_with('#');
        let ids_ok = super::is_lichess_id(study) && super::is_lichess_id(chapter);
        if ids_ok && tail_ok {
            return Some((study.to_string(), chapter.to_string()));
        }
    }
    None
}

/// A chapter with its headers (first key order, last value).
#[derive(Clone, Debug, PartialEq)]
struct Chapter {
    headers: Vec<(String, String)>,
    pgn: String,
}

/// The games of a PGN, each replayable from its start and with legal moves.
fn valid_chapters(pgn: &str) -> CoreResult<Vec<Chapter>> {
    let games = position::pgn_games(pgn);
    if games.is_empty() || games.len() > MAX_CHAPTERS {
        return Err(CoreError::new("Use up to 64 valid chapters."));
    }
    let mut chapters = Vec::with_capacity(games.len());
    for game in games {
        match game.problem {
            Some("start") => return Err(CoreError::new("Invalid chapter starting position.")),
            Some("move") => return Err(CoreError::new("The chapter contains an illegal move.")),
            _ => {}
        }
        let mut headers = Vec::new();
        for (key, value) in &game.headers {
            map_set(&mut headers, key, value);
        }
        chapters.push(Chapter {
            headers,
            pgn: game.pgn,
        });
    }
    Ok(chapters)
}

/// `Map.prototype.get`.
fn map_get<'a>(map: &'a [(String, String)], key: &str) -> Option<&'a str> {
    map.iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.as_str())
}

/// `Map.prototype.set`: replaces the value in place, or appends a new key.
fn map_set(map: &mut Vec<(String, String)>, key: &str, value: &str) {
    match map.iter_mut().find(|(name, _)| name == key) {
        Some(entry) => entry.1 = value.to_string(),
        None => map.push((key.to_string(), value.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_dates_read_as_milliseconds() {
        assert_eq!(http_date_ms("Thu, 01 Jan 1970 00:00:00 GMT"), Some(0.));
        assert_eq!(
            http_date_ms("Tue, 01 Dec 2026 19:58:03 GMT"),
            Some(1_796_155_083_000.)
        );
        assert_eq!(
            http_date_ms("Thu, 29 Feb 2024 12:00:00 GMT"),
            Some(1_709_208_000_000.)
        );
        assert_eq!(http_date_ms("yesterday"), None);
        assert_eq!(http_date_ms("Tue, 01 Dec 2026 19:58:03 CET"), None);
    }

    /// Every study's chapters export as one PGN: they are grouped by the study each names.
    #[test]
    fn an_export_of_every_study_is_grouped_by_study() {
        let text = [
            "[StudyName \"Openings\"]\n[ChapterName \"Italian\"]\n[Site \"https://lichess.org/study/aaaaaaaa/cccccc01\"]\n\n1. e4 *",
            "[StudyName \"Endgames\"]\n[ChapterName \"Lucena\"]\n[Site \"https://lichess.org/study/bbbbbbbb/cccccc02\"]\n\n*",
            "[StudyName \"Openings\"]\n[ChapterName \"Ruy\"]\n[Site \"https://lichess.org/study/aaaaaaaa/cccccc03\"]\n\n1. e4 e5 *",
            "[Event \"Not a study\"]\n[Site \"https://lichess.org/abcdefgh\"]\n\n*",
        ]
        .join("\n\n\n");
        let studies = group_studies(&text);
        let shape: Vec<(&str, &str, Vec<&str>)> = studies
            .iter()
            .map(|study| {
                let names = study.chapters.iter().map(|c| c.name.as_str()).collect();
                (study.id.as_str(), study.name.as_str(), names)
            })
            .collect();
        assert_eq!(
            shape,
            [
                ("aaaaaaaa", "Openings", vec!["Italian", "Ruy"]),
                ("bbbbbbbb", "Endgames", vec!["Lucena"]),
            ]
        );
    }

    /// A linked study's chapter is found on Lichess by the baseline's `Site`, never the local
    /// chapter's, which the person may have edited; a baseline of another shape finds nothing.
    #[test]
    fn a_linked_chapter_is_found_in_the_baseline() {
        let chapter =
            |id: &str| format!("[Site \"https://lichess.org/study/aaaaaaaa/{id}\"]\n\n1. e4 *");
        let baseline = [
            chapter("cccccc01"),
            chapter("cccccc02"),
            chapter("cccccc03"),
        ]
        .join("\n\n");
        assert_eq!(
            baseline_chapter(&baseline, "aaaaaaaa", 1, 3),
            Some((
                "cccccc02".to_string(),
                [chapter("cccccc01"), chapter("cccccc03")].join("\n\n")
            ))
        );
        assert_eq!(baseline_chapter(&baseline, "aaaaaaaa", 1, 4), None);
        assert_eq!(baseline_chapter(&baseline, "bbbbbbbb", 1, 3), None);
        assert_eq!(baseline_chapter(&baseline, "aaaaaaaa", 3, 3), None);
    }

    #[test]
    fn splits_a_study_into_games() {
        let pgn = "[Event \"Test Open\"]\n\n1. e4 *";
        let text = format!("{pgn}\n\n\n{}\n", pgn.replace("Test Open", "Second"));
        assert_eq!(split_pgn(&text).len(), 2);
    }

    /// A comment holding a blank line and then a tag-like line was split into chapters, so an
    /// export counted one chapter as two and reported a partial failure.
    #[test]
    fn a_comment_or_tag_value_never_starts_a_chapter() {
        let pgn = "[Event \"Test {Open\"]\n\n1. e4 { A plan:\n\n[Event \"inner\"] } e5 *";
        let text = format!(
            "{pgn}\n\n{pgn}\n\n[Event \"Third\"]\n\n1. d4 ; note {{\n\n[Event \"Fourth\"]\n\n1. c4 *"
        );
        let games = split_pgn(&text);
        assert_eq!(games.len(), 4, "{games:#?}");
        assert!(games[0].ends_with("e5 *"), "{}", games[0]);
        assert!(games[2].ends_with("; note {"), "{}", games[2]);
    }

    #[test]
    fn a_backslash_escapes_only_inside_a_tag_value() {
        let next = "\n\n[Event \"Next\"]\n\n1. d4 *";
        // An escaped quote keeps the value open, so its `{` opens no comment.
        let escaped = format!("[Event \"x\\\" {{\"]\n\n1. e4 *{next}");
        // A `{` in a value opens no comment either.
        let brace = format!("[Event \"a {{\"]\n\n1. e4 *{next}");
        // In a comment a backslash is text: `}` still closes it.
        let comment = format!("[Event \"c\"]\n\n1. e4 {{ a\\}} e5 *{next}");
        for text in [escaped, brace, comment] {
            let games = split_pgn(&text);
            assert_eq!(games.len(), 2, "{text}: {games:#?}");
            assert!(games[0].ends_with('*'), "{}", games[0]);
            assert_eq!(games[1], "[Event \"Next\"]\n\n1. d4 *");
        }
    }

    #[test]
    fn finds_chapter_site_ids_only_in_study_urls() {
        assert_eq!(
            study_chapter_id("https://lichess.org/study/Study001/Chapter1"),
            Some(("Study001".into(), "Chapter1".into()))
        );
        assert_eq!(
            study_chapter_id("https://lichess.org/study/Study001/Chapter1?x=1"),
            Some(("Study001".into(), "Chapter1".into()))
        );
        assert_eq!(study_chapter_id("https://lichess.org/study/Study001"), None);
        // Both ids must be ids, and nothing but a query or fragment may follow.
        for site in [
            "https://lichess.org/study/Study-01/Chapter1",
            "https://lichess.org/study/Study001/Chapter-",
            "https://lichess.org/study/Study001/Chapter12",
        ] {
            assert_eq!(study_chapter_id(site), None, "{site}");
        }
    }

    #[test]
    fn lists_studies_with_the_contract_field_names() {
        let study = study_metadata(
            &serde_json::json!({ "id": "Study001", "name": "Cloud", "createdAt": 1, "updatedAt": 2 }),
        )
        .expect("a valid study record");
        assert_eq!(
            serde_json::to_value(&study).expect("serializable"),
            serde_json::json!({ "id": "Study001", "name": "Cloud", "updatedAt": 2 })
        );
        let undated = study_metadata(&serde_json::json!({ "id": "Study002", "name": "Undated" }))
            .expect("a record without timestamps");
        assert_eq!(undated.updated_at, 0);
    }

    /// The reader this replaced, which picked each field from the JSON.
    fn by_value(raw: &Value) -> Option<(String, String, i64)> {
        let id = raw.get("id").and_then(Value::as_str);
        let name = raw.get("name").and_then(Value::as_str);
        let optional_number = |key: &str| -> Option<Option<i64>> {
            match raw.get(key) {
                None => Some(None),
                Some(value) => value.as_i64().map(Some).or_else(|| {
                    value
                        .as_f64()
                        .filter(|n| n.fract() == 0.0)
                        .map(|n| Some(n as i64))
                }),
            }
        };
        let (Some(id), Some(name)) = (id, name) else {
            return None;
        };
        let valid = super::super::is_lichess_id(id) && js::utf16_len(name) <= 200;
        let (Some(created), Some(updated)) =
            (optional_number("createdAt"), optional_number("updatedAt"))
        else {
            return None;
        };
        valid.then(|| (id.into(), name.into(), updated.or(created).unwrap_or(0)))
    }

    /// A study line missing a field, or with one of another shape, is kept or dropped as before.
    #[test]
    fn study_lines_keep_their_fallbacks() {
        use serde_json::json;
        // A line of `/api/study/by/{username}` as Lichess sends it.
        let recorded = json!({
            "id": "Kn5Abc12", "name": "Sicilian lines", "createdAt": 1_700_000_000_000_i64,
            "updatedAt": 1_710_000_000_000_i64, "members": { "alice": { "role": "w" } }
        });
        let mut cases = vec![
            recorded.clone(),
            json!({}),
            json!(null),
            json!(["Kn5Abc12", "x"]),
        ];
        let odd = [
            json!(null),
            json!(7),
            json!(-3),
            json!(2.5),
            json!(3.0),
            json!(1e19),
            json!(u64::MAX),
            json!("1"),
            json!("Kn5Abc12"),
            json!("x".repeat(201)),
            json!([]),
            json!({}),
        ];
        for key in ["id", "name", "createdAt", "updatedAt"] {
            let mut missing = recorded.clone();
            missing.as_object_mut().unwrap().remove(key);
            cases.push(missing);
            for value in &odd {
                let mut changed = recorded.clone();
                changed[key] = value.clone();
                cases.push(changed);
            }
        }
        for case in &cases {
            let read = study_metadata(case).map(|study| (study.id, study.name, study.updated_at));
            assert_eq!(read, by_value(case), "{case}");
        }
        assert_eq!(
            study_metadata(&recorded).map(|study| study.updated_at),
            Some(1_710_000_000_000)
        );
        // Present but null is not a time: the line is dropped. Absent, the other time is used.
        let mut created_only = recorded.clone();
        created_only.as_object_mut().unwrap().remove("updatedAt");
        assert_eq!(
            study_metadata(&created_only).map(|study| study.updated_at),
            Some(1_700_000_000_000)
        );
        let mut null_time = recorded;
        null_time["updatedAt"] = json!(null);
        assert!(study_metadata(&null_time).is_none());
    }

    /// An import answer's chapters are counted; missing or of another shape, there are none.
    #[test]
    fn imported_chapters_are_counted() {
        use serde_json::json;
        let imported = |raw: Value| {
            let raw: Object<Imported> = serde_json::from_value(raw).unwrap();
            imported_all(&raw, 2).map_err(|cause| cause.message)
        };
        let none = "Lichess added no chapters. A study holds at most 64 chapters.";
        for raw in [
            json!({}),
            json!({ "chapters": null }),
            json!({ "chapters": {} }),
            json!({ "chapters": "two" }),
            json!([{ "chapters": [1, 2] }]),
            json!(null),
        ] {
            assert_eq!(imported(raw.clone()), Err(none.into()), "{raw}");
        }
        assert_eq!(
            imported(json!({ "chapters": [{ "id": "a" }] })),
            Err("Lichess added only 1 of 2 chapters. A study holds at most 64 chapters.".into())
        );
        assert_eq!(
            imported(json!({ "chapters": [{ "id": "a", "name": "One" }, 7] })),
            Ok(())
        );
        let created = |raw: Value| {
            serde_json::from_value::<Object<CreatedStudy>>(raw)
                .unwrap()
                .0
                .and_then(|created| created.id.0)
                .filter(|id| !id.is_empty())
        };
        assert_eq!(
            created(json!({ "id": "NewStudy1", "name": "x" })).as_deref(),
            Some("NewStudy1")
        );
        for raw in [
            json!({}),
            json!({ "id": "" }),
            json!({ "id": 7 }),
            json!(["NewStudy1"]),
        ] {
            assert_eq!(created(raw.clone()), None, "{raw}");
        }
    }
}

#[cfg(test)]
mod tag_tests {
    use super::{chapter_name, study_name};

    /// A title with a quote in it comes escaped: the reader once stopped at the first quote and
    /// found no title, so a study renamed here was taken for unchanged and its name replaced.
    #[test]
    fn titles_with_quotes_are_read_whole() {
        let pgn = "[Event \"Open \\\"A\\\"\"]\n[StudyName \"My \\\"Best\\\" Lines\"]\n\
                   [ChapterName \"The \\\"Najdorf\\\"\"]\n\n1. e4 c5 *";
        assert_eq!(study_name(pgn).as_deref(), Some("My \"Best\" Lines"));
        assert_eq!(chapter_name(pgn, 0), "The \"Najdorf\"");
        let unnamed = "[Event \"Open \\\"A\\\"\"]\n\n1. e4 *";
        assert_eq!(chapter_name(unnamed, 0), "Open \"A\"");
        assert_eq!(chapter_name("1. e4 *", 2), "Chapter 3");
    }
}
