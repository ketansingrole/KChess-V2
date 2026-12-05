//! The arguments of the review methods: a game to review, a review's key and games' ids.

use serde::{Deserialize, Serialize};

use kchess_domain::misc::patterns;
use kchess_domain::{js, replay};

use super::*;
use crate::types::ReviewRequest;

const HISTORY: &str = "Invalid game position or move history.";

/// Up to one history page of Lichess game ids.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default, schemars::JsonSchema)]
#[serde(transparent)]
pub struct GameIds(pub Vec<String>);

impl Validate for GameIds {
    fn validate(value: Value) -> Result<Self, Refusal> {
        let ids: Vec<String> = decode(value, |keys| match keys {
            [] => Some("Invalid game list."),
            _ => Some("Invalid game id."),
        })?;
        for id in &ids {
            matches(id, patterns::game_id, Some("Invalid game id."), "", "")?;
        }
        max_items(&ids, 100, Some("Too many games."), "")?;
        Ok(GameIds(ids))
    }
}

/// The request's moves replay from its position, by its variant's rules for a variant game; a
/// variant with standard rules is dropped and the account is trimmed.
pub(crate) fn review_request(mut request: ReviewRequest) -> Result<ReviewRequest, Refusal> {
    let variant = other_variant(request.variant);
    match variant {
        Some(_) => max_chars(&request.fen, 120, Some("Invalid position."), "fen")?,
        None => {
            request.variant = None;
            fen(&request.fen, None, Some("Invalid position."), "fen")?;
            engine_position(&request.fen)?;
        }
    }
    move_list(&request.moves)?;
    if let Some(id) = &request.game_id {
        matches(id, patterns::game_id, Some("Invalid game id."), "", "")?;
    }
    if let Some(account) = &request.account {
        let trimmed = js::trim(account);
        matches(
            trimmed,
            patterns::game_account,
            Some(USERNAME),
            "account",
            "",
        )?;
        request.account = Some(trimmed.to_owned());
    }
    let replayed = match variant {
        Some(variant) => {
            replay::replay_setup_count(variant, &request.fen, &request.moves)
                == Some(request.moves.len())
        }
        None => {
            replay::replay_positions_count(&request.fen, &request.moves) == request.moves.len() + 1
        }
    };
    ensure(replayed, Some(HISTORY), "", String::new)?;
    Ok(request)
}

impl Validate for ReviewRequest {
    fn validate(value: Value) -> Result<Self, Refusal> {
        let request: ReviewRequest = decode(value, |keys| match keys {
            ["fen"] => Some("Invalid position."),
            ["moves", rest @ ..] => move_list_messages(rest),
            ["gameId"] => Some("Invalid game id."),
            ["account"] => Some(USERNAME),
            ["variant"] => Some("Invalid variant."),
            _ => Some("Invalid review request."),
        })?;
        review_request(request)
    }
}

/// `reviewGet`'s position and moves: without a variant the position alone is checked first, as
/// analysis would take it; then they must make a review.
pub(crate) fn review_get(
    (Fen(fen), Moves(moves), variant): &(Fen, Moves, Option<Variant>),
) -> Result<(), Refusal> {
    if variant.is_none() {
        analysis_position(fen, None)?;
    }
    review_request(ReviewRequest {
        fen: fen.clone(),
        moves: moves.clone(),
        variant: *variant,
        game_id: None,
        account: None,
    })
    .map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_review_key_and_game_ids_are_checked() {
        assert_eq!(
            check::<ReviewKey>(Value::String("x".into())),
            Err("Invalid review.".into())
        );
        assert_eq!(
            check::<GameIds>(Value::Array(vec![Value::String("not an id!".into())])),
            Err("Invalid game id.".into())
        );
        let many = Value::Array(vec![Value::String("abcdefgh".into()); 101]);
        assert_eq!(check::<GameIds>(many), Err("Too many games.".into()));
    }

    #[test]
    fn a_review_request_is_checked_field_by_field() {
        let obj = |fields: Vec<(&str, Value)>| {
            Value::Object(fields.into_iter().map(|(k, v)| (k.into(), v)).collect())
        };
        let moves = obj(vec![
            ("fen", Value::String("x".into())),
            ("moves", Value::Array(vec![json!(1.0)])),
        ]);
        assert_eq!(check::<ReviewRequest>(moves), Err("Invalid move.".into()));
        // Black has a seventeenth piece: Stockfish quit on it ("More than 32 pieces").
        let crowded = "rnbqkbnr/pppppppp/8/8/3q3N/4K3/1PPPPPPP/RNBQ1BNR w kq - 0 1";
        let review = obj(vec![
            ("fen", Value::String(crowded.into())),
            ("moves", Value::Array(vec![])),
        ]);
        assert_eq!(
            check::<ReviewRequest>(review),
            Err("Each side can have at most 16 pieces.".into())
        );
    }

    #[test]
    fn a_review_of_moves_that_do_not_replay_is_refused() {
        let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        let asked = (Fen(start.into()), Moves(vec!["e2e5".into()]), None);
        assert_eq!(review_get(&asked), Err(HISTORY.into()));
        let asked = (
            Fen(start.into()),
            Moves(vec!["e2e4".into()]),
            Some(Variant::Chess960),
        );
        assert_eq!(review_get(&asked), Ok(()));
    }

    /// A variant KChess does not play is refused by name; one it plays reads as itself.
    #[test]
    fn a_review_s_variant_is_one_kchess_plays() {
        let request = |variant: &str| {
            json!({
                "fen": "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR[] w KQkq - 0 1",
                "moves": ["e2e4"],
                "variant": variant,
            })
        };
        assert_eq!(
            check::<ReviewRequest>(request("bughouse")).map(|r| r.variant),
            Err("Invalid variant.".into())
        );
        assert_eq!(
            check::<ReviewRequest>(request("crazyhouse")).map(|r| r.variant),
            Ok(Some(Variant::Crazyhouse))
        );
    }

    /// A game id given as `null` is refused where one left out is none, and moves sent as an
    /// object of indices are not a list.
    #[test]
    fn a_null_game_id_and_indexed_moves_are_refused() {
        let request = json!({ "fen": "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1", "moves": ["e2e4"] });
        assert!(checked::<ReviewRequest>(request.clone()).is_ok());
        let mut null = request.clone();
        null["gameId"] = Value::Null;
        assert_eq!(
            checked::<ReviewRequest>(null),
            Err("Invalid game id.".into())
        );
        let mut indexed = request;
        indexed["moves"] = json!({ "0": "e2e4" });
        assert_eq!(
            checked::<ReviewRequest>(indexed),
            Err("Invalid move list.".into())
        );
    }
}
