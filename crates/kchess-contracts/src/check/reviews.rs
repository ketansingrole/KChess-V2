//! The arguments of the review methods: a game to review, a review's key and games' ids.

use serde::{Deserialize, Serialize};

use kchess_domain::misc::patterns;
use kchess_domain::{js, replay};

use super::*;
use crate::types::ReviewRequest;

const HISTORY: crate::said::Said = crate::said::CHECK_INVALID_GAME_POSITION_OR_MOVE_HISTORY;

/// Up to one history page of Lichess game ids.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default, schemars::JsonSchema)]
#[serde(transparent)]
pub struct GameIds(pub Vec<String>);

impl Validate for GameIds {
    fn validate(value: Value) -> Result<Self, Refusal> {
        let ids: Vec<String> = decode(value, |keys| match keys {
            [] => Some(crate::said::CHECK_INVALID_GAME_LIST),
            _ => Some(crate::said::CHECK_INVALID_GAME_ID),
        })?;
        for id in &ids {
            matches(
                id,
                patterns::game_id,
                Some(crate::said::CHECK_INVALID_GAME_ID),
                "",
                "",
            )?;
        }
        max_items(&ids, 100, Some(crate::said::CHECK_TOO_MANY_GAMES), "")?;
        Ok(GameIds(ids))
    }
}

/// The request's moves replay from its position, by its variant's rules for a variant game; a
/// variant with standard rules is dropped and the account is trimmed.
pub(crate) fn review_request(mut request: ReviewRequest) -> Result<ReviewRequest, Refusal> {
    let variant = other_variant(request.variant);
    match variant {
        Some(_) => max_chars(
            &request.fen,
            120,
            Some(crate::said::CHECK_INVALID_POSITION),
            "fen",
        )?,
        None => {
            request.variant = None;
            fen(
                &request.fen,
                None,
                Some(crate::said::CHECK_INVALID_POSITION),
                "fen",
            )?;
            engine_position(&request.fen)?;
        }
    }
    move_list(&request.moves)?;
    if let Some(id) = &request.game_id {
        matches(
            id,
            patterns::game_id,
            Some(crate::said::CHECK_INVALID_GAME_ID),
            "",
            "",
        )?;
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
            ["fen"] => Some(crate::said::CHECK_INVALID_POSITION),
            ["moves", rest @ ..] => move_list_messages(rest),
            ["gameId"] => Some(crate::said::CHECK_INVALID_GAME_ID),
            ["account"] => Some(USERNAME),
            ["variant"] => Some(crate::said::CHECK_INVALID_VARIANT),
            _ => Some(crate::said::CHECK_INVALID_REVIEW_REQUEST),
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

    #[test]
    fn a_review_of_moves_that_do_not_replay_is_refused() {
        let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        let asked = (Fen(start.into()), Moves(vec!["e2e5".into()]), None);
        assert_eq!(review_get(&asked), Err(HISTORY));
        let asked = (
            Fen(start.into()),
            Moves(vec!["e2e4".into()]),
            Some(Variant::Chess960),
        );
        assert_eq!(review_get(&asked), Ok(()));
    }
}
