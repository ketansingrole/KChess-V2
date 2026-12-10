//! Game review: Stockfish scores every position of a game, one
//! after another, in its own process (the analysis board and the computer opponent keep theirs).
//! Reviews someone asks for run at once, first a quick pass so labels show within seconds and
//! then a deeper one that refines them. Automatic reviews of synced games run one at a time on a
//! single thread, and only while nothing else needs the computer: no online game, no engine in
//! use, and (unless allowed) not on battery. A Lichess game is first looked up on Lichess, in
//! case it was already analysed there.
//!
//! Reviews are stored through `ReviewStore` and the host is reached through `ReviewHost`. Battery
//! state comes from the engine scheduler.

mod background;
mod pump;
mod request;
mod run;
mod scores;
mod search;
mod service;
mod store;

use std::collections::HashSet;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::future::BoxFuture;
use kchess_domain::named::Named;
use kchess_domain::perf::Perf;
use kchess_domain::replay::ReplayedPosition;
use kchess_domain::variant::Variant;
use serde::{Deserialize, Serialize};
use tokio::sync::watch;
use tokio::task::AbortHandle;
use tokio_util::sync::CancellationToken;

use super::EngineContext;
use super::slot::EngineSlot;
use crate::tasks::lock;
use kchess_contracts::error::Result;

/// Depth of the quick first pass, and of the review that is kept.
const QUICK_DEPTH: u32 = 10;
/// The review that is kept.
pub(crate) const FULL_DEPTH: u32 = 18;
const QUICK_MS: u64 = 400;
const FULL_MS: u64 = 5_000;
/// Positions between saves of a review in progress.
const SAVE_EVERY: usize = 6;
/// How often paused automatic reviews look again whether they may run.
const RECHECK_MS: u64 = 30_000;
/// Free the engine after this long with nothing to review.
const IDLE: Duration = Duration::from_secs(60);
/// Automatic reviews of games from this long ago (`ReviewAuto::Recent`).
const RECENT_MS: i64 = 30 * 86_400_000;
/// Principal variation moves kept per evaluation.
const PV_LENGTH: usize = 10;

/// The settings a review reads.
#[derive(Debug, Clone, PartialEq)]
pub struct ReviewSettings {
    pub review_auto: ReviewAuto,
    pub review_on_battery: bool,
    pub engine_path: String,
}

use kchess_contracts::types::ReviewAuto;
pub use kchess_contracts::types::{
    ReviewCurrent as ReviewProgress, ReviewEval, ReviewFailure, ReviewPause as Pause,
    ReviewRequest, ReviewRequestFields, ReviewStatus, ReviewUpdate, StoredReview,
};

/// A synced game that may be reviewed automatically.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameToReview {
    pub id: String,
    pub account: String,
    pub moves: String,
    pub pgn: Option<String>,
    pub perf: Named<Perf>,
    pub created_at: i64,
    /// Lichess has already been asked for its analysis.
    pub checked: bool,
}

pub use store::ReviewStore;

/// The host the review talks to: settings, the accounts, what else needs the computer, Lichess,
/// and where updates and status go (`review:update` and `review:status`).
pub trait ReviewHost: Send + Sync + 'static {
    fn settings(&self) -> BoxFuture<'_, Result<ReviewSettings>>;
    /// The accounts whose games are reviewed automatically.
    fn accounts(&self) -> BoxFuture<'_, Result<Vec<String>>>;
    /// Something in the foreground wants the computer: `Engine` (the analysis board or the
    /// computer opponent) or `Online` (a live game). `None` when nothing does.
    fn busy(&self) -> Option<Pause>;
    /// Asks Lichess for its analysis of these games of `account`; returns what it has. The host
    /// marks the games checked.
    fn fetch_lichess(
        &self,
        account: &str,
        ids: &[String],
    ) -> BoxFuture<'_, Result<Vec<StoredReview>>>;
    fn update(&self, update: ReviewUpdate);
    fn status(&self, status: ReviewStatus);
}

/// One review job: the moves of a game and where its work stands.
struct Job {
    key: String,
    /// The variant of a game Fairy-Stockfish reviews; none for standard chess and Chess960.
    variant: Option<Variant>,
    fen: String,
    moves: Vec<String>,
    positions: Vec<ReplayedPosition>,
    /// The `position` suffix per ply (`""` or `" moves …"`), precomputed so the search loop does
    /// not re-join the moves on every position. The full history is kept for repetition context.
    prefixes: Vec<String>,
    game_id: Option<String>,
    account: Option<String>,
    background: AtomicBool,
    cancelled: AtomicBool,
    discarded: AtomicBool,
    /// When someone asked for this review (a sequence number; 0 for automatic reviews). A running
    /// review gives way only to a request made after it.
    requested: u64,
}

/// The review service's state.
#[derive(Default)]
struct State {
    host: Option<Arc<dyn ReviewHost>>,
    /// Reviews someone asked for, the most recent first.
    asked: Vec<Arc<Job>>,
    /// Requests admitted before their asynchronous storage reads finish.
    pending: Vec<Arc<Job>>,
    review_epoch: u64,
    /// Requests made so far (the `requested` of the next one is this plus one).
    request_seq: u64,
    running: Option<Arc<Job>>,
    progress: Option<ReviewProgress>,
    paused: Option<Pause>,
    waiting_background: usize,
    failed: Option<ReviewFailure>,
    /// The last review stopped by `cancel_review` (`ReviewStatus::cancelled`), until asked again.
    cancelled: Option<String>,
    /// Games not to try again this session.
    skipped: HashSet<String>,
    pumping: bool,
    recheck: Option<AbortHandle>,
    /// The search in progress, with the ticket that identifies it.
    search: Option<(u64, CancellationToken)>,
    search_ticket: u64,
}

struct Shared {
    ctx: EngineContext,
    /// The endgame tablebases, which judge a position with five pieces or fewer in place of the
    /// engine (`tablebase_evals`).
    tablebases: std::sync::OnceLock<crate::tablebase::Tablebases>,
    engine: Arc<EngineSlot>,
    storage: ReviewStore,
    state: Mutex<State>,
    /// `true` while no pump runs; `stop_reviews` waits for it (`drain`).
    idle_tx: watch::Sender<bool>,
}

/// A dropped request relinquishes admission even while storage is still pending.
struct PendingReview {
    shared: Arc<Shared>,
    requested: u64,
}

impl Drop for PendingReview {
    fn drop(&mut self) {
        lock(&self.shared.state)
            .pending
            .retain(|job| job.requested != self.requested);
    }
}

/// The review queue and worker. Cloning shares the same queue and engine.
#[derive(Clone)]
pub struct Reviews {
    shared: Arc<Shared>,
}
