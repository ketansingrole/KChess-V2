//! One visible position's engine search, for every board that follows one with the engine, the
//! analysis board's included: a new request replaces the search running (the core cancels it when
//! the next starts), and only updates for the request asked last are kept.
//!
//! Every search and stop names its client id, which rises with each request, so the core can
//! tell a late one: it runs calls in any order, and a stop or start that lands after a newer
//! search of the window has started changes nothing (`docs/shared-core.md`, Analysis).

use kchess_contracts::calls;
use kchess_contracts::types::{AnalysisRequest, AnalysisRequestFields, AnalysisUpdate, EngineLine};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use gpui_kit::*;
use kchess_contracts::{CoreError, Level};

use crate::core::AppCore;
use crate::game::tree::analysis_context;

/// Client ids unique across every engine search in the app, the analysis board's included.
static NEXT_CLIENT: AtomicU64 = AtomicU64::new(0);

pub(crate) fn next_client() -> u64 {
    let now = crate::dates::now_millis().max(0) as u64;
    let _ = NEXT_CLIENT.compare_exchange(0, now, Ordering::Relaxed, Ordering::Relaxed);
    NEXT_CLIENT.fetch_add(1, Ordering::Relaxed) + 1
}

/// The context an update must carry to belong to a request.
fn context_of(request: &AnalysisRequestFields) -> String {
    let root = request.root_fen.as_deref().unwrap_or(&request.fen);
    analysis_context(root, request.moves.as_deref().unwrap_or_default())
}

/// Stop `client`'s search, the last one a view started (none: it started none, and has nothing to
/// stop); `release` lets the engine go too, where a pause keeps it warm. A newer search of the
/// window, from this view or another, carries on. A failure is only logged, under `source`. The
/// task ends once the core has run the stop; a view detaches it, since the core tells a late stop
/// from one in time by its client id.
pub(crate) fn stop_analysis(
    client: Option<u64>,
    release: bool,
    source: &'static str,
    cx: &mut App,
) -> Task<()> {
    let Some(client) = client else {
        return Task::ready(());
    };
    let stop = cx.global::<AppCore>().request(calls::build(|| {
        Ok(calls::StopAnalysis {
            kill: release.then_some(true),
            client: Some(kchess_contracts::check::Bounded::new(client)?),
        })
    }));
    cx.background_executor().spawn(async move {
        if let Err(cause) = stop.await {
            crate::log::write(
                Level::Warn,
                source,
                &format!("stopping analysis failed: {}", cause.message),
            );
        }
    })
}

/// What a search's failed start shows: nothing for a cancellation (another window took the
/// engine, or this one asked for something since), else why it failed.
pub(crate) fn start_error(cause: CoreError) -> Option<kchess_contracts::said::Said> {
    (!cause.aborted).then_some(cause.said)
}

#[derive(Default)]
pub struct PositionEngine {
    /// The search asked for, or none.
    wanted: Option<AnalysisRequestFields>,
    context: String,
    client_id: u64,
    /// The client id of the last search sent to the core, which a stop names.
    started: Option<u64>,
    latest_id: u64,
    /// The latest update for the search asked for.
    pub update: Option<AnalysisUpdate>,
    pub error: Option<kchess_contracts::said::Said>,
    pub busy: bool,
    _start: Option<Task<()>>,
}

impl PositionEngine {
    /// Search `request` (or nothing), replacing the search running; the same request again
    /// changes nothing. `engine` finds this engine in its owner.
    pub fn search<V: 'static>(
        &mut self,
        request: Option<AnalysisRequestFields>,
        engine: fn(&mut V) -> &mut PositionEngine,
        cx: &mut Context<V>,
    ) {
        if request == self.wanted {
            return;
        }
        self.restart(request, engine, cx);
    }

    /// Search what was asked for again from the start (a retry, or after the core reconnected).
    pub fn retry<V: 'static>(
        &mut self,
        engine: fn(&mut V) -> &mut PositionEngine,
        cx: &mut Context<V>,
    ) {
        self.restart(self.wanted.clone(), engine, cx);
    }

    /// Search `request` (or nothing) from the start, even when it is the search running.
    pub fn restart<V: 'static>(
        &mut self,
        request: Option<AnalysisRequestFields>,
        engine: fn(&mut V) -> &mut PositionEngine,
        cx: &mut Context<V>,
    ) {
        let Some(mut request) = request else {
            self.stop(false, cx);
            return;
        };
        let id = self.forget(Some(&request));
        request.client_id = Some(id);
        self.started = Some(id);
        let core = cx.global::<AppCore>().clone();
        // Dropped unsent when a newer request replaces it.
        self._start = Some(cx.spawn(async move |this, cx| {
            let start = core.request(calls::build(|| {
                Ok(calls::StartAnalysis {
                    request: AnalysisRequest::new(request)?,
                })
            }));
            let Err(cause) = start.await else {
                return;
            };
            this.update(cx, |owner, cx| {
                let engine = engine(owner);
                if engine.client_id != id {
                    return;
                }
                engine.busy = false;
                cx.notify();
                let Some(error) = start_error(cause) else {
                    return;
                };
                crate::log::write(
                    Level::Warn,
                    "position-engine",
                    &format!("starting analysis failed: {error}"),
                );
                engine.error = Some(error);
            })
            .ok();
        }));
    }

    /// Search nothing: the search running stops, and with `release` the engine goes too, where a
    /// pause keeps it warm. Cancellation reaches the core's search, not only its answers.
    pub fn stop<V: 'static>(&mut self, release: bool, cx: &mut Context<V>) {
        self.forget(None);
        self._start = None;
        stop_analysis(self.started, release, "position-engine", cx).detach();
    }

    /// What was asked for and heard goes, `request` is asked for under a new client id (its
    /// updates are numbered by the core that answers it, from 1 again after it restarts), and
    /// the id is returned.
    fn forget(&mut self, request: Option<&AnalysisRequestFields>) -> u64 {
        let id = next_client();
        self.client_id = id;
        self.latest_id = 0;
        self.context = request.map(context_of).unwrap_or_default();
        self.wanted = request.cloned();
        self.update = None;
        self.error = None;
        self.busy = request.is_some();
        id
    }

    /// The client id of the last search sent to the core, which its stop names.
    #[cfg(any(test, feature = "test-support"))]
    pub fn started(&self) -> Option<u64> {
        self.started
    }

    /// An `engine:analysis` event: kept, and true, when it is for the search asked for.
    pub fn receive(&mut self, update: &AnalysisUpdate) -> bool {
        let Some(wanted) = &self.wanted else {
            return false;
        };
        if update.client_id != i64::try_from(self.client_id).ok()
            || wanted.fen != update.fen
            || update.context != self.context
            || update.id < self.latest_id
        {
            return false;
        }
        self.latest_id = update.id;
        self.error.clone_from(&update.error);
        self.update = self.error.is_none().then(|| update.clone());
        self.busy = !update.done;
        true
    }

    /// The best line of the latest update.
    pub fn best(&self) -> Option<&EngineLine> {
        self.update.as_ref()?.lines.first()
    }

    pub fn lines(&self) -> &[EngineLine] {
        self.update
            .as_ref()
            .map_or(&[], |update| update.lines.as_slice())
    }
}

/// The longest an engine is waited for to start reporting on a look before the look ends anyway.
/// The core bounds an engine's start and answers a failed one with an error, so this only ends a
/// look whose engine went silent.
const LOOK_START: Duration = Duration::from_secs(20);

/// A look at a position that ends at a depth or after a while of the engine's own search: the
/// while counts from the engine's first report, not from the request. Counted from the request,
/// the time a loaded machine took to start the engine and hand it the position used up Guess the
/// move's two seconds, and a guess was judged with no engine lines (`d5` where the engine marks
/// `d5?!`, Windows CI, 2026-11-10 to 11-17). Same position, same verdict, however busy the machine.
#[derive(Default)]
pub struct EngineLook {
    ends: Option<Task<()>>,
    reported: bool,
    long: Duration,
}

impl EngineLook {
    /// Start a look lasting `long` of the engine's search; `done` ends it, once.
    pub fn start<V: 'static>(
        &mut self,
        long: Duration,
        done: fn(&mut V, &mut Context<V>),
        cx: &mut Context<V>,
    ) {
        self.long = long;
        self.reported = false;
        self.ends = Some(Self::end_after(LOOK_START, done, cx));
    }

    /// The engine reported on the look: its time starts now, at the first report.
    pub fn reported<V: 'static>(&mut self, done: fn(&mut V, &mut Context<V>), cx: &mut Context<V>) {
        if self.ends.is_some() && !self.reported {
            self.reported = true;
            self.ends = Some(Self::end_after(self.long, done, cx));
        }
    }

    /// No look running any more: its end is dropped unsent.
    pub fn clear(&mut self) {
        self.ends = None;
        self.reported = false;
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn running(&self) -> bool {
        self.ends.is_some()
    }

    fn end_after<V: 'static>(
        after: Duration,
        done: fn(&mut V, &mut Context<V>),
        cx: &mut Context<V>,
    ) -> Task<()> {
        kchess_ui_app::timer::after(after, cx, done)
    }
}
