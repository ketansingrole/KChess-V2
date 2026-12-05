//! The arguments of the Lichess studies, games and opening pages: ids, chapter names, PGN text
//! and lines of moves.

use serde::{Deserialize, Serialize};

use kchess_domain::js;
use kchess_domain::misc::constants::MAX_MOVES;
use kchess_domain::misc::patterns;

use super::*;
use crate::types::StudySyncRequest;

/// A Lichess study's id, or empty for a new study (or a study's first chapter).
#[derive(
    Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Hash, Default, schemars::JsonSchema,
)]
#[serde(transparent)]
pub struct StudyId(pub String);

impl Validate for StudyId {
    fn validate(value: Value) -> Result<Self, Refusal> {
        if matches!(&value, Value::String(text) if text.is_empty()) {
            return Ok(StudyId::default());
        }
        check::<LichessId>(value).map(|LichessId(id)| StudyId(id))
    }
}

/// A chapter's name, trimmed: 1 to 100 characters.
#[derive(
    Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Hash, Default, schemars::JsonSchema,
)]
#[serde(transparent)]
pub struct ChapterName(pub String);

impl Validate for ChapterName {
    fn validate(value: Value) -> Result<Self, Refusal> {
        let text: String = decode(value, plain)?;
        let text = js::trim(&text);
        min_chars(text, 1, None, "")?;
        max_chars(text, 100, None, "")?;
        Ok(ChapterName(text.to_owned()))
    }
}

/// The messages of a move list as sent: the list's own, and `Invalid move.` for an item.
pub(crate) fn move_list_messages(keys: &[&str]) -> Msg {
    match keys {
        [] => Some("Invalid move list."),
        _ => Some("Invalid move."),
    }
}

/// UCI moves, no more than a game holds.
pub(crate) fn move_list(moves: &[String]) -> Result<(), Refusal> {
    for played in moves {
        uci(played)?;
    }
    max_items(moves, MAX_MOVES, Some("Invalid move list."), "")
}

/// A line of UCI moves.
#[derive(
    Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Hash, Default, schemars::JsonSchema,
)]
#[serde(transparent)]
pub struct Moves(pub Vec<String>);

impl Validate for Moves {
    fn validate(value: Value) -> Result<Self, Refusal> {
        let moves: Vec<String> = decode(value, move_list_messages)?;
        move_list(&moves)?;
        Ok(Moves(moves))
    }
}

const STUDY_SYNC: &str = "Invalid study synchronization.";
const STUDY_TEXT: &str = "The study is empty or too large to upload.";

/// The upload as sent: every field checked for its own message.
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(expecting = "an object", rename_all = "camelCase")]
struct SentSync {
    account: Option<String>,
    study_id: Option<String>,
    baseline: Option<String>,
    pgn: Option<String>,
}

impl Validate for StudySyncRequest {
    fn validate(value: Value) -> Result<Self, Refusal> {
        if !is_object(&value) {
            return Err(STUDY_SYNC.into());
        }
        let sent: SentSync = decode(value, |keys| match keys {
            ["account"] => Some(USERNAME),
            ["studyId"] => Some("Invalid id."),
            ["baseline" | "pgn"] => Some(STUDY_TEXT),
            _ => Some(STUDY_SYNC),
        })?;
        let account = sent.account.as_deref().ok_or(USERNAME)?;
        let account = js::trim(account);
        matches(account, patterns::username, Some(USERNAME), "", "")?;
        let study_id = sent.study_id.ok_or("Invalid id.")?;
        matches(&study_id, patterns::lichess_id, Some("Invalid id."), "", "")?;
        let usable = |text: &Option<String>| {
            text.as_deref()
                .is_some_and(|t| !js::trim(t).is_empty() && js::utf16_len(t) <= 500_000)
        };
        ensure(
            usable(&sent.baseline) && usable(&sent.pgn),
            Some(STUDY_TEXT),
            "",
            String::new,
        )?;
        Ok(StudySyncRequest {
            account: account.to_owned(),
            study_id,
            baseline: sent.baseline.unwrap_or_default(),
            pgn: sent.pgn.unwrap_or_default(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_empty_study_id_is_a_new_study() {
        assert_eq!(
            check::<StudyId>(Value::String(String::new())),
            Ok(StudyId::default())
        );
        assert_eq!(
            check::<StudyId>(Value::String("not an id!".into())),
            Err("Invalid id.".into())
        );
    }

    #[test]
    fn a_move_list_is_moves() {
        assert_eq!(
            checked::<Moves>(json!(["e2e4", "e7e5"])),
            Ok(json!(["e2e4", "e7e5"]))
        );
        assert_eq!(
            checked::<Moves>(json!("e2e4")),
            Err("Invalid move list.".into())
        );
        assert_eq!(checked::<Moves>(json!([4])), Err("Invalid move.".into()));
        assert_eq!(checked::<Moves>(json!(["e2"])), Err("Invalid move.".into()));
    }

    #[test]
    fn a_study_upload_needs_both_texts() {
        let sync = json!({ "account": " Alice ", "studyId": "abcd1234", "baseline": "*", "pgn": "1. e4 *" });
        assert_eq!(
            checked::<StudySyncRequest>(sync.clone()),
            Ok(
                json!({ "account": "Alice", "studyId": "abcd1234", "baseline": "*", "pgn": "1. e4 *" })
            )
        );
        for field in ["baseline", "pgn"] {
            let mut empty = sync.clone();
            empty[field] = json!(" ");
            assert_eq!(
                checked::<StudySyncRequest>(empty),
                Err(STUDY_TEXT.into()),
                "{field}"
            );
        }
        assert_eq!(
            checked::<StudySyncRequest>(json!("x")),
            Err(STUDY_SYNC.into())
        );
    }

    #[test]
    fn a_chapter_name_is_trimmed() {
        assert_eq!(
            check::<ChapterName>(Value::String("  Rook endings ".into())),
            Ok(ChapterName("Rook endings".into()))
        );
        assert!(check::<ChapterName>(Value::String("   ".into())).is_err());
        assert!(check::<PgnText>(Value::String("  ".into())).is_err());
    }

    /// A chapter name's limit counts UTF-16 units, as JavaScript did: 50 two-unit characters
    /// fit, 51 do not. A study id not given is refused; an empty one is a new study.
    #[test]
    fn a_chapter_name_is_counted_in_utf16_units() {
        assert!(check::<ChapterName>(Value::String("♜".repeat(100))).is_ok());
        assert!(check::<ChapterName>(Value::String("😀".repeat(50))).is_ok());
        assert_eq!(
            check::<ChapterName>(Value::String("😀".repeat(51))),
            Err("invalid value, expected at most 100 characters".into())
        );
        assert_eq!(check::<StudyId>(Value::Null), Err("Invalid id.".into()));
    }

    /// A list is an object, as JavaScript's `typeof` has it: a sync sent as one is read by its
    /// fields (none), so it lacks an account, rather than not being a sync at all.
    #[test]
    fn a_sync_sent_as_a_list_lacks_an_account() {
        assert_eq!(checked::<StudySyncRequest>(json!([])), Err(USERNAME.into()));
        assert_eq!(
            checked::<StudySyncRequest>(json!(null)),
            Err(STUDY_SYNC.into())
        );
    }
}
