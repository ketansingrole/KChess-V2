//! A review job from a request: its variant, key and positions.

use std::collections::HashSet;
use std::sync::atomic::AtomicBool;

use kchess_contracts::types::ReviewSource;
use kchess_domain::replay::replay_positions_in;
use kchess_domain::variant::Variant;

use super::{FULL_DEPTH, Job, ReviewRequest, StoredReview};
use crate::time::now_ms;
use kchess_contracts::error::Result;

/// The variant a review plays by: a variant Fairy-Stockfish reviews, or standard chess (for
/// Chess960 too).
pub(super) fn fairy_key(variant: Option<Variant>) -> Variant {
    variant
        .filter(|variant| variant.fairy_name().is_some())
        .unwrap_or_default()
}

/// The key a review of `moves` from `fen` is stored under.
pub(super) fn review_key(fen: &str, moves: &[String], variant: Variant) -> String {
    kchess_domain::records::review::review_key(fen, moves, Some(variant))
}

/// The job for a request, or None when its moves reach no position.
/// `requested` orders requests (0 for automatic reviews).
pub(super) fn job_for(
    request: &ReviewRequest,
    background: bool,
    requested: u64,
) -> Result<Option<Job>> {
    let variant = fairy_key(request.variant);
    let positions = replay_positions_in(variant, &request.fen, &request.moves);
    if positions.len() < 2 {
        return Ok(None);
    }
    let moves = request.moves[..positions.len() - 1].to_vec();
    let fen = positions[0].fen.clone();
    let mut prefixes = vec![String::new()];
    let mut acc = String::new();
    for mv in &moves {
        if acc.is_empty() {
            acc.push_str(mv);
        } else {
            acc.push(' ');
            acc.push_str(mv);
        }
        prefixes.push(format!(" moves {acc}"));
    }
    let key = review_key(&fen, &moves, variant);
    Ok(Some(Job {
        key,
        variant: (!variant.is_standard()).then_some(variant),
        fen,
        moves,
        positions,
        prefixes,
        game_id: request.game_id.clone(),
        account: request.account.clone(),
        background: AtomicBool::new(background),
        cancelled: AtomicBool::new(false),
        discarded: AtomicBool::new(false),
        requested,
    }))
}

pub(super) fn account_in(job: &Job, names: &HashSet<String>) -> bool {
    job.account
        .as_ref()
        .is_some_and(|account| names.contains(&account.to_lowercase()))
}

pub(super) fn empty_review(job: &Job) -> StoredReview {
    StoredReview {
        key: job.key.clone(),
        fen: job.fen.clone(),
        moves: job.moves.clone(),
        source: ReviewSource::Local,
        engine: None,
        evals: vec![None; job.positions.len()],
        depth: FULL_DEPTH,
        complete: false,
        updated_at: now_ms(),
        game_id: job.game_id.clone(),
        judgments: None,
        accuracy: None,
        variant: job.variant.map(|variant| variant.as_str().to_string()),
        rest: kchess_domain::records::review::Unread::default(),
    }
}
