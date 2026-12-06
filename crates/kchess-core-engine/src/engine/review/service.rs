//! What the core calls: asking for, cancelling, discarding and stopping reviews.

use std::collections::HashSet;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use kchess_contracts::types::ReviewSource;
use kchess_domain::replay::replay_positions_in;
use kchess_domain::variant::Variant;
use tokio::sync::watch;

use super::pump::{close_engine_locked, kick, review_status_of, schedule_recheck, send_status};
use super::request::{account_in, empty_review, fairy_key, job_for, review_key};
use super::{
    EngineSlot, IDLE, PendingReview, ReviewHost, ReviewRequest, ReviewStatus, ReviewStore, Reviews,
    Shared, State, StoredReview,
};
use crate::engine::{EngineContext, clear_timer};
use crate::host::Level;
use crate::store::Database;
use crate::tasks::lock;
use kchess_contracts::error::Result;

impl Reviews {
    pub fn new(ctx: EngineContext, database: Arc<Database>) -> Reviews {
        let storage = ReviewStore::new(database);
        let (idle_tx, _) = watch::channel(true);
        Reviews {
            shared: Arc::new(Shared {
                engine: EngineSlot::new(ctx.clone(), IDLE),
                tablebases: std::sync::OnceLock::new(),
                ctx,
                storage,
                state: Mutex::new(State::default()),
                idle_tx,
            }),
        }
    }

    /// Judge endgames with `tablebases` while they are on this computer.
    pub fn use_tablebases(&self, tablebases: crate::tablebase::Tablebases) {
        // Set once, as the core starts.
        if self.shared.tablebases.set(tablebases).is_err() {
            self.shared
                .ctx
                .host
                .log(Level::Warn, "review", "The tablebases were set twice.");
        }
    }

    /// Installs the host and looks for automatic work soon.
    pub fn setup_reviews(&self, host: Arc<dyn ReviewHost>) {
        lock(&self.shared.state).host = Some(host);
        schedule_recheck(&self.shared, 10_000);
    }

    pub fn review_status(&self) -> ReviewStatus {
        review_status_of(&self.shared)
    }

    /// The stored review of these moves, if any.
    pub async fn get_review(
        &self,
        fen: &str,
        moves: &[String],
        variant: Option<Variant>,
    ) -> Result<Option<StoredReview>> {
        let variant = fairy_key(variant);
        let positions = replay_positions_in(variant, fen, moves);
        if positions.is_empty() {
            return Ok(None);
        }
        let upto = (positions.len() - 1).min(moves.len());
        let key = review_key(&positions[0].fen, &moves[..upto], variant);
        self.shared.storage.read_review(&key).await
    }

    /// Reviews a game now, ahead of automatic reviews. Returns what is
    /// already stored (complete or not); updates arrive as the review goes on.
    pub async fn request_review(&self, request: ReviewRequest) -> Result<Option<StoredReview>> {
        let s = &self.shared;
        let (requested, epoch) = {
            let mut state = lock(&s.state);
            state.request_seq += 1;
            (state.request_seq, state.review_epoch)
        };
        let Some(job) = job_for(&request, false, requested)? else {
            return Ok(None);
        };
        let job = Arc::new(job);
        lock(&s.state).pending.push(Arc::clone(&job));
        let _pending = PendingReview {
            shared: Arc::clone(s),
            requested,
        };
        let current =
            || !job.cancelled.load(Ordering::SeqCst) && lock(&s.state).review_epoch == epoch;
        // A request sent just before its account was logged out or removed stores nothing.
        if let Some(account) = &job.account
            && !s.storage.has_account(account).await?
        {
            return Ok(None);
        }
        let cached = s.storage.read_review(&job.key).await?;
        if !current() {
            return Ok(None);
        }
        // Link the requesting game even when cached output is returned or its search is queued.
        let stored = match &job.game_id {
            Some(game) => {
                let mut base = cached.unwrap_or_else(|| empty_review(&job));
                base.game_id = Some(game.clone());
                match s.storage.write_review_if(base, &current).await? {
                    Some(update) => Some(update.review),
                    None => return Ok(None),
                }
            }
            None => cached,
        };
        if let Some(review) = &stored
            && review.complete
            && review.source == ReviewSource::Lichess
        {
            return Ok(Some(review.clone()));
        }
        let key = job.key.clone();
        {
            let mut state = lock(&s.state);
            if state.review_epoch != epoch || job.cancelled.load(Ordering::SeqCst) {
                return Ok(stored);
            }
            // A running job of the same line serves the request, unless it was cancelled and is
            // only winding down: it ends without queueing itself again, and the request was lost
            // with it (a command line waiting for the review waited for ever).
            if let Some(running) = state
                .running
                .clone()
                .filter(|running| running.key == key && !running.cancelled.load(Ordering::SeqCst))
            {
                running.background.store(false, Ordering::SeqCst);
                return Ok(stored);
            }
            if let Some(queued) = state.asked.iter().position(|other| other.key == key) {
                state.asked.remove(queued);
            }
            // The game asked for most recently is the one being looked at: it goes first.
            state.asked.insert(0, Arc::clone(&job));
            state.skipped.remove(&key);
            if state.cancelled.as_ref() == Some(&key) {
                state.cancelled = None;
            }
            if state
                .failed
                .as_ref()
                .is_some_and(|failed| failed.key == key)
            {
                state.failed = None;
            }
        }
        send_status(s);
        kick(s);
        Ok(stored)
    }

    /// Stops reviewing these moves (what is done so far is kept).
    pub fn cancel_review(&self, key: &str) {
        {
            let mut state = lock(&self.shared.state);
            let mut stopped = false;
            for job in state.pending.iter().filter(|job| job.key == key) {
                job.cancelled.store(true, Ordering::SeqCst);
                stopped = true;
            }
            let asked = state.asked.len();
            state.asked.retain(|job| job.key != key);
            stopped |= state.asked.len() != asked;
            if let Some(running) = state.running.clone()
                && running.key == key
            {
                running.cancelled.store(true, Ordering::SeqCst);
                stopped = true;
                if let Some((_, token)) = &state.search {
                    token.cancel();
                }
            }
            if stopped {
                state.cancelled = Some(key.to_string());
            }
        }
        send_status(&self.shared);
    }

    /// Logout must prevent an interrupted review from restoring
    /// deleted account data. Queued reviews of these accounts go, and the one running is
    /// cancelled and its output dropped.
    pub fn discard_account_reviews(&self, accounts: &[String]) {
        let names: HashSet<String> = accounts
            .iter()
            .map(|account| account.to_lowercase())
            .collect();
        {
            let mut state = lock(&self.shared.state);
            state.review_epoch += 1;
            for job in state.pending.iter().filter(|job| account_in(job, &names)) {
                job.cancelled.store(true, Ordering::SeqCst);
                job.discarded.store(true, Ordering::SeqCst);
            }
            state.asked.retain(|job| !account_in(job, &names));
            if let Some(running) = state.running.clone()
                && account_in(&running, &names)
            {
                running.cancelled.store(true, Ordering::SeqCst);
                running.discarded.store(true, Ordering::SeqCst);
                if let Some((_, token)) = &state.search {
                    token.cancel();
                }
            }
        }
        send_status(&self.shared);
    }

    /// Settings changed or a sync finished; look again for work.
    pub fn reviews_changed(&self) {
        kick(&self.shared);
    }

    /// The engine was deleted or replaced. The review in progress stops,
    /// keeping its work, and the engine is dropped.
    #[doc(hidden)]
    pub fn restart_review_engine(&self) {
        let stopped = {
            let mut state = lock(&self.shared.state);
            let stopped = state.running.clone().inspect(|running| {
                running.cancelled.store(true, Ordering::SeqCst);
            });
            close_engine_locked(&self.shared, &state);
            // A review someone asked for is named as stopped: `kchess-cli review` waited for it.
            let asked = stopped.filter(|job| !job.background.load(Ordering::SeqCst));
            if let Some(job) = &asked {
                state.cancelled = Some(job.key.clone());
            }
            asked.is_some()
        };
        if stopped {
            send_status(&self.shared);
        }
    }

    /// The app is quitting. The queue empties, the running review stops, and this
    /// returns once no pump is running.
    pub async fn stop_reviews(&self) {
        let s = &self.shared;
        {
            let mut state = lock(&s.state);
            state.review_epoch += 1;
            state.asked.clear();
            for job in &state.pending {
                job.cancelled.store(true, Ordering::SeqCst);
            }
            if let Some(running) = &state.running {
                running.cancelled.store(true, Ordering::SeqCst);
            }
            clear_timer(&mut state.recheck);
            close_engine_locked(s, &state);
            state.host = None;
        }
        let mut idle = s.idle_tx.subscribe();
        let _ = idle.wait_for(|idle| *idle).await;
        s.engine.close();
        let mut state = lock(&s.state);
        state.skipped.clear();
        state.progress = None;
        state.paused = None;
        state.failed = None;
        state.waiting_background = 0;
    }
}
