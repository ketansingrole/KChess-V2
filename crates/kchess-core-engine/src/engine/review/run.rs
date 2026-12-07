//! One game's review: its passes, saving as it goes, and how it ends.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use kchess_contracts::types::ReviewSource;

use super::background::background_block;
use super::pump::{close_engine, host_log, host_of, send_status};
use super::request::empty_review;
use super::scores::{has_score, settled, tablebase_evals};
use super::search::{open_engine, search};
use super::{
    FULL_DEPTH, FULL_MS, Job, Pause, QUICK_DEPTH, QUICK_MS, ReviewFailure, ReviewProgress,
    SAVE_EVERY, Shared, StoredReview,
};
use crate::host::Level;
use crate::tasks::lock;
use kchess_contracts::error::Result;

/// Saves what a job produced, unless it was discarded (`publish`).
pub(super) async fn publish(s: &Shared, job: &Job, review: StoredReview) -> Result<()> {
    if job.discarded.load(Ordering::SeqCst) {
        return Ok(());
    }
    let Some(host) = host_of(s) else {
        return Ok(());
    };
    let current = || !job.discarded.load(Ordering::SeqCst) && host_of(s).is_some();
    let Some(update) = s.storage.write_review_if(review, &current).await? else {
        return Ok(());
    };
    // A live game began meanwhile: keep what was done, but tell no window until it is over
    // (the pages read it again then).
    if host.busy() == Some(Pause::Online) {
        return Ok(());
    }
    host.update(update);
    Ok(())
}

/// Should the job in progress give way (to a game someone asked for, or to the foreground)?
pub(super) async fn should_yield(s: &Arc<Shared>, job: &Job) -> Result<bool> {
    let host = host_of(s);
    if job.cancelled.load(Ordering::SeqCst)
        || host
            .as_ref()
            .is_none_or(|host| host.busy() == Some(Pause::Online))
    {
        return Ok(true);
    }
    // A game asked for more recently goes first; this one carries on after it. Only a newer
    // request counts: a review that gave way to an older one would otherwise yield back and forth
    // with it, and neither would search.
    if lock(&s.state)
        .asked
        .iter()
        .any(|other| other.requested > job.requested)
    {
        return Ok(true);
    }
    if !job.background.load(Ordering::SeqCst) {
        return Ok(false);
    }
    Ok(background_block(s).await?.is_some())
}

/// `run(job)`: reviews one game, keeping what is done if it is interrupted.
pub(super) async fn run(s: &Arc<Shared>, job: Arc<Job>) {
    if host_of(s).is_none() {
        return;
    }
    lock(&s.state).running = Some(Arc::clone(&job));
    let mut review = match s.storage.read_review(&job.key).await {
        Ok(Some(stored)) => stored,
        Ok(None) => empty_review(&job),
        Err(cause) => {
            host_log(
                s,
                Level::Warn,
                &format!("Review failed: {} {cause}", job.key),
            );
            let mut state = lock(&s.state);
            state.running = None;
            // Someone waits for this review (`kchess-cli review`): it ends with the failure,
            // as an engine's does. Dropped unsaid, the wait never ended.
            if !job.background.load(Ordering::SeqCst) {
                state.failed = Some(ReviewFailure {
                    key: job.key.clone(),
                    message: cause.message.clone(),
                });
                drop(state);
                send_status(s);
            }
            return;
        }
    };
    if review.source == ReviewSource::Lichess && review.complete {
        lock(&s.state).running = None;
        return;
    }
    if let Err(cause) = run_job(s, &job, &mut review).await {
        let search_aborted = lock(&s.state)
            .search
            .as_ref()
            .is_some_and(|(_, token)| token.is_cancelled())
            && s.engine.healthy();
        let interrupted = job.cancelled.load(Ordering::SeqCst) || cause.aborted || search_aborted;
        if interrupted {
            host_log(
                s,
                Level::Debug,
                &format!("Review interrupted: {} {cause}", job.key),
            );
            if review.evals.iter().any(Option::is_some)
                && let Err(saved) = publish(s, &job, review.clone()).await
            {
                host_log(
                    s,
                    Level::Warn,
                    &format!("Review save failed: {} {saved}", job.key),
                );
            }
            if !job.cancelled.load(Ordering::SeqCst)
                && !job.background.load(Ordering::SeqCst)
                && host_of(s).is_some()
            {
                lock(&s.state).asked.push(Arc::clone(&job));
            }
        } else {
            host_log(
                s,
                Level::Warn,
                &format!(
                    "Review failed: {} {} {cause}",
                    job.key,
                    job.game_id.clone().unwrap_or_default()
                ),
            );
            // The engine is missing or failed: try other games, and this one again next session.
            lock(&s.state)
                .skipped
                .insert(job.game_id.clone().unwrap_or_else(|| job.key.clone()));
            if !job.background.load(Ordering::SeqCst) {
                lock(&s.state).failed = Some(ReviewFailure {
                    key: job.key.clone(),
                    message: if cause.message.is_empty() {
                        "Stockfish could not review this game.".to_string()
                    } else {
                        cause.message.clone()
                    },
                });
                // Said now, before the next job can fail in its place: the status holds one
                // failure, and the one replaced unsaid left `kchess-cli review` waiting.
                send_status(s);
            }
            close_engine(s);
            if review.evals.iter().any(Option::is_some)
                && let Err(saved) = publish(s, &job, review.clone()).await
            {
                host_log(
                    s,
                    Level::Warn,
                    &format!("Review save failed: {} {saved}", job.key),
                );
            }
        }
    }
    lock(&s.state).running = None;
}

/// The passes over one game: quick then deep when someone asked, deep only in the background.
pub(super) async fn run_job(
    s: &Arc<Shared>,
    job: &Arc<Job>,
    review: &mut StoredReview,
) -> Result<()> {
    let total = job.positions.len();
    if let Some(matched) = lichess_analysis(s, job).await {
        return publish(s, job, matched).await;
    }
    let previous_game = review.game_id.take();
    review.game_id = job.game_id.clone().or(previous_game);
    while review.evals.len() < total {
        review.evals.push(None);
    }
    let Some(host) = host_of(s) else {
        return Ok(());
    };
    let settings = host.settings().await?;
    if job.cancelled.load(Ordering::SeqCst) || host_of(s).is_none() {
        return Ok(());
    }
    if let Some(variant) = job.variant {
        review.variant = Some(variant.as_str().to_string());
    }
    let target = open_engine(s, &settings.engine_path, job.variant, &job.cancelled).await?;
    if review.engine.as_deref() != Some(target.key.as_str()) {
        review.engine = Some(target.key.clone());
        review.complete = false;
        review.evals = vec![None; total];
    }
    target.uci.write("ucinewgame")?;
    let judged = tablebase_evals(s, job).await;
    let passes: Vec<(u32, u64)> = if job.background.load(Ordering::SeqCst) {
        vec![(FULL_DEPTH, FULL_MS)]
    } else {
        vec![(QUICK_DEPTH, QUICK_MS), (FULL_DEPTH, FULL_MS)]
    };
    for (depth, ms) in passes {
        let mut since_save = 0usize;
        for index in 0..total {
            let known = review.evals[index].clone();
            if let Some(settled) = settled(job, &judged, index) {
                review.evals[index] = Some(settled);
            } else if !has_score(known.as_ref())
                || known.as_ref().and_then(|known| known.depth).unwrap_or(0.0) < f64::from(depth)
            {
                if should_yield(s, job).await? {
                    publish(s, job, review.clone()).await?;
                    if !job.cancelled.load(Ordering::SeqCst)
                        && !job.background.load(Ordering::SeqCst)
                    {
                        lock(&s.state).asked.push(Arc::clone(job));
                    }
                    return Ok(());
                }
                let score = search(s, &target, job, index, depth, ms).await?;
                if has_score(Some(&score)) {
                    review.evals[index] = Some(score);
                }
                since_save += 1;
            }
            lock(&s.state).progress = Some(ReviewProgress {
                key: job.key.clone(),
                game_id: job.game_id.clone(),
                // Positions finished so far: every position counts, searched or already known.
                done: index + 1,
                total,
                background: job.background.load(Ordering::SeqCst),
            });
            send_status(s);
            // The quick pass shows as it goes; the deep one replaces it a few positions at a time.
            if depth == QUICK_DEPTH || since_save >= SAVE_EVERY {
                publish(s, job, review.clone()).await?;
                since_save = 0;
            }
        }
    }
    review.complete = review
        .evals
        .iter()
        .all(|eval| eval.as_ref().is_some_and(|eval| has_score(Some(eval))));
    publish(s, job, review.clone()).await?;
    if !review.complete {
        left_incomplete(s, job);
    }
    Ok(())
}

/// Lichess's own analysis of a Lichess game someone opened, when it has one: then nothing is
/// searched.
pub(super) async fn lichess_analysis(s: &Shared, job: &Job) -> Option<StoredReview> {
    if job.background.load(Ordering::SeqCst) {
        return None;
    }
    let (Some(game), Some(account), Some(host)) =
        (job.game_id.as_ref(), job.account.as_ref(), host_of(s))
    else {
        return None;
    };
    let found = match host
        .fetch_lichess(account, std::slice::from_ref(game))
        .await
    {
        Ok(found) => found,
        Err(cause) => {
            host_log(
                s,
                Level::Debug,
                &format!("Lichess review fetch failed: {game} {cause}"),
            );
            Vec::new()
        }
    };
    found.into_iter().find(|found| found.key == job.key)
}

/// A review the engine left without a score for some positions: skipped from then on, and said
/// failed to whoever asked for it.
pub(super) fn left_incomplete(s: &Shared, job: &Job) {
    let mut state = lock(&s.state);
    state
        .skipped
        .insert(job.game_id.clone().unwrap_or_else(|| job.key.clone()));
    // Someone waits for this review (`kchess-cli review`): the engine left positions
    // without a score, so it never completes. Kept partial, it is said failed; unsaid,
    // the wait never ended.
    if !job.background.load(Ordering::SeqCst) {
        state.failed = Some(ReviewFailure {
            key: job.key.clone(),
            message: "The engine gave no score for some positions.".to_string(),
        });
        drop(state);
        send_status(s);
    }
}
